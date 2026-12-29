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
    name: &'static str,
    data: Value,
}
pub(super) type Events = broadcast::Sender<LinkStreamEvent>;

impl DeviceLinkManager {
    pub(crate) fn watch(&self, store: &crate::story_store::StoryStore, app: Option<tauri::AppHandle>) {
        let _ = self.db.set(store.db.clone());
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
        if self.events.receiver_count() > 0 {
            if let Ok(data) = serde_json::to_value(event) {
                let _ = self.events.send(LinkStreamEvent { name: "task_event", data });
            }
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
