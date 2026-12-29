use super::*;
use crate::ipc::{ArchiveProgressV1, TaskEventV1};
use axum::response::{
    sse::{Event, Sse},
    IntoResponse, Response,
};
use serde_json::{json, Value};
use tauri::Emitter;
use tokio::sync::broadcast;

#[derive(Clone)]
pub(super) struct LinkStreamEvent {
    pub(super) name: &'static str,
    pub(super) data: Value,
}
pub(super) type Events = broadcast::Sender<LinkStreamEvent>;

impl DeviceLinkManager {
    pub(crate) fn watch(&self, store: &crate::story_store::StoryStore, app: Option<tauri::AppHandle>) {
        let _ = self.db.set(store.db.clone());
        let (feed, tasks) = tokio::sync::mpsc::unbounded_channel();
        if self.task_feed.set(feed).is_ok() {
            let store = store.clone();
            let lookup = move |id: String| {
                let store = store.clone();
                async move {
                    let Some(engine) = store.task_manager() else { return false };
                    engine
                        .get_task(&id)
                        .await
                        .ok()
                        .flatten()
                        .is_some_and(|t| crate::ipc::remote_task_visible(&t.task_type, &t.scope_key))
                }
            };
            tauri::async_runtime::spawn(forward_tasks(tasks, self.events.clone(), lookup));
        }
        let events = self.events.clone();
        let epoch = store.visibility_epoch.clone();
        store.db.observe_commits(move |commit| {
            epoch.fetch_max(commit.visibility_epoch, std::sync::atomic::Ordering::SeqCst);
            let emit = |name, kind: &str| {
                let data = json!({"kind":kind,"visibilityEpoch":commit.visibility_epoch.to_string(),"restoreGeneration":commit.restore_generation.to_string()});
                if let Some(app) = &app {
                    let _ = app.emit("link://story-event", &data);
                }
                let _ = events.send(LinkStreamEvent { name, data });
            };
            if commit.restore_changed {
                emit("restore_changed", "restoreChanged");
            }
            if commit.visibility_changed {
                emit("visibility_changed", "visibilityChanged");
            }
            emit("story_changed", "storyChanged");
        });
    }

    pub(crate) fn task_event(&self, event: &TaskEventV1) {
        if let (true, Some(feed)) = (self.events.receiver_count() > 0, self.task_feed.get()) {
            let _ = feed.send(event.clone());
        }
    }
}

/// Passes on, in order, the events of tasks a remote peer may see. A task never seen is asked about once.
pub(super) async fn forward_tasks<F, Fut>(mut tasks: tokio::sync::mpsc::UnboundedReceiver<TaskEventV1>, events: Events, visible: F)
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let mut known = std::collections::HashMap::<String, bool>::new();
    while let Some(event) = tasks.recv().await {
        let id = match &event {
            TaskEventV1::LifecycleChanged { task_id, .. } => task_id,
            TaskEventV1::ProgressUpdated { progress, .. } => &progress.task_id,
        };
        let open = match known.get(id) {
            Some(open) => *open,
            None => {
                if known.len() >= 4096 {
                    known.clear();
                }
                let open = visible(id.clone()).await;
                known.insert(id.clone(), open);
                open
            }
        };
        if let (true, Ok(data)) = (open, serde_json::to_value(&event)) {
            let _ = events.send(LinkStreamEvent { name: "task_event", data });
        }
    }
}

pub(super) struct Subscription {
    events: broadcast::Receiver<LinkStreamEvent>,
    progress: broadcast::Receiver<ArchiveProgressV1>,
    cancelled: watch::Receiver<()>,
    heartbeat: tokio::time::Interval,
    manage: bool,
}
impl Subscription {
    pub(super) fn new(events: &Events, peer: &PeerSessionData, cancelled: watch::Receiver<()>) -> Self {
        let period = Duration::from_secs(15);
        Self {
            events: events.subscribe(),
            progress: peer.progress.subscribe(),
            cancelled,
            heartbeat: tokio::time::interval_at(tokio::time::Instant::now() + period, period),
            manage: peer.role == LinkRole::Manage,
        }
    }

    // Poll directly from the HTTP body. Closed and lagged receivers both
    // terminate the stream; resynchronization requires a fresh snapshot.
    pub(super) async fn next(&mut self) -> Option<Event> {
        let LinkStreamEvent { name, mut data } = tokio::select! {
            biased;
            _=self.cancelled.changed()=>return None,
            _=self.heartbeat.tick()=>LinkStreamEvent{name:"heartbeat",data:json!({})},
            progress=self.progress.recv()=>LinkStreamEvent{name:"archive_progress",data:serde_json::to_value(progress.ok()?).ok()?},
            event=self.events.recv()=>event.ok()?,
        };
        if !self.manage && name != "archive_progress" {
            rpc::redact(&mut data)
        }
        Event::default().event(name).json_data(data).ok()
    }
    pub(super) fn response(self) -> Response {
        Sse::new(task_core::unfold(self, |mut sub| async move {
            let frame = sub.next().await?;
            Some((Ok::<_, std::convert::Infallible>(frame), sub))
        }))
        .into_response()
    }
}
