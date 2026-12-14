use serde::{Deserialize, Serialize};
use story::{Event, Store};

use super::{GenerateRequest, Variant};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationSnapshot {
    pub story: String,
    pub channel: String,
    pub speakers: Vec<String>,
    pub viewer_persona: String,
    pub variant: Option<(i64, String)>,
    pub max_seq: i64,
    pub window: Vec<(i64, i64)>,
    pub clock_at: String,
    pub driver: String,
    pub paused: bool,
    pub target: Option<(i64, i64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stale {
    SameThread,
    SpeakerElsewhere,
    ClockJump,
    EarlierEdited,
    StoryGone,
}

impl Stale {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SameThread => "SameThread",
            Self::SpeakerElsewhere => "SpeakerElsewhere",
            Self::ClockJump => "ClockJump",
            Self::EarlierEdited => "EarlierEdited",
            Self::StoryGone => "StoryGone",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionSaved {
    Saved(Option<i64>),
    Held(Stale),
}

impl GenerationSnapshot {
    pub fn to_request(&self, request_id: String) -> GenerateRequest {
        let variant = self.variant.as_ref().and_then(|(seq, kind)| {
            let v = match kind.as_str() {
                "regenerate" => Variant::Regenerate,
                "swipe" => Variant::Swipe,
                "continue" => Variant::Continue,
                _ => return None,
            };
            Some((*seq, v))
        });
        GenerateRequest {
            request_id,
            story: self.story.clone(),
            channel: self.channel.clone(),
            speakers: self.speakers.clone(),
            viewer_persona: self.viewer_persona.clone(),
            variant,
        }
    }
}

pub fn capture(store: &Store, request: &GenerateRequest, window_events: &[Event], now_real: &str) -> story::Result<GenerationSnapshot> {
    let line = store.line(&request.story)?;
    let max_seq = line.last().map_or(0, |e| e.seq);
    let clock = store.effective_clock(&request.story, now_real)?;
    let window = window_events.iter().map(|e| (e.seq, e.rev)).collect();
    let (variant, target) = match request.variant {
        Some((seq, v)) => {
            let kind = match v {
                Variant::Regenerate => "regenerate",
                Variant::Swipe => "swipe",
                Variant::Continue => "continue",
            };
            let rev = line.iter().find(|e| e.seq == seq).map_or(1, |e| e.rev);
            (Some((seq, kind.to_owned())), Some((seq, rev)))
        }
        None => (None, None),
    };
    Ok(GenerationSnapshot {
        story: request.story.clone(),
        channel: request.channel.clone(),
        speakers: request.speakers.clone(),
        viewer_persona: request.viewer_persona.clone(),
        variant,
        max_seq,
        window,
        clock_at: clock.at,
        driver: clock.driver.as_str().to_owned(),
        paused: clock.paused,
        target,
    })
}

pub fn check(store: &Store, snap: &GenerationSnapshot, now_real: &str) -> story::Result<Option<Stale>> {
    if store.story_info(&snap.story)?.is_none() {
        return Ok(Some(Stale::StoryGone));
    }
    let line = store.line(&snap.story)?;
    let clock = store.effective_clock(&snap.story, now_real)?;

    for ev in line.iter().filter(|e| e.seq > snap.max_seq && !e.deleted) {
        if ev.channel == snap.channel && ev.kind == "message" {
            return Ok(Some(Stale::SameThread));
        }
        if ev.channel != snap.channel && ev.kind == "message" && ev.actor.as_ref().is_some_and(|a| snap.speakers.contains(a)) {
            return Ok(Some(Stale::SpeakerElsewhere));
        }
        if ev.kind == "clock" {
            return Ok(Some(Stale::ClockJump));
        }
    }

    if clock.driver.as_str() != snap.driver || clock.paused != snap.paused {
        return Ok(Some(Stale::ClockJump));
    }

    for &(seq, rev) in snap.window.iter().chain(snap.target.iter()) {
        match line.iter().find(|e| e.seq == seq) {
            Some(ev) if !ev.deleted && ev.rev == rev => {}
            _ => return Ok(Some(Stale::EarlierEdited)),
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use story::{ClockDriver, NewEvent, Store, TaskState};
    use tokio::sync::Notify;

    use super::*;
    use crate::{
        adapter::{AiProvider, Generation, OnDelta, ProviderCall},
        error::AppError,
        models::ai_service::{ApiProfiles, PromptMessage},
        service::generate::{self, GenerateContext},
        task::TaskManager,
    };

    struct GatedProvider {
        calls: std::sync::atomic::AtomicUsize,
        started: Arc<Notify>,
        release: Arc<Notify>,
        reply: String,
    }

    #[async_trait]
    impl AiProvider for GatedProvider {
        async fn generate(&self, _call: &ProviderCall<'_>, _prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation, AppError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            on_delta("partial ");
            self.started.notify_one();
            self.release.notified().await;
            on_delta("done");
            Ok(Generation {
                content: self.reply.clone(),
                usage: Some((10, 5)),
                cached_tokens: None,
                cache_write_tokens: None,
                input_excludes_cache: false,
                finish_reason: Some("stop".into()),
            })
        }

        async fn list_models(&self, _call: &ProviderCall<'_>) -> Result<Vec<String>, AppError> {
            unreachable!()
        }
    }

    fn test_profile() -> ApiProfiles {
        ApiProfiles {
            id: "p1".into(),
            name: "Test".into(),
            provider: "openai".into(),
            format_type: "openai".into(),
            base_url: "http://127.0.0.1".into(),
            model: "fake-model".into(),
            custom_models: vec![],
            verified: true,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn setup_story_db(path: Option<&std::path::Path>) -> (Arc<Mutex<Store>>, Arc<Mutex<Store>>) {
        let mut store = match path {
            Some(p) => Store::open(p).unwrap(),
            None => Store::in_memory().unwrap(),
        };
        store.add_person("me", "persona", "Me").unwrap();
        store.add_person("yuna", "character", "Yuna").unwrap();
        store
            .create_scene_story(
                &story::StoryInfo {
                    id: "s".into(),
                    title: "Story".into(),
                    pinned: false,
                    persona: Some("me".into()),
                    people: vec!["yuna".into()],
                    preset: None,
                    profile: None,
                },
                "2026-12-01T12:00:00Z",
            )
            .unwrap();
        store.set_clock_driver("s", ClockDriver::Manual, "2026-12-01T12:00:00Z").unwrap();
        store
            .append(
                "s",
                NewEvent::new("2026-12-01T12:00:00Z", "dm:yuna", "message", "hey yuna", &["me", "yuna"]).actor("me"),
            )
            .unwrap();
        let db = Arc::new(Mutex::new(store));
        let task_db = match path {
            Some(p) => Arc::new(Mutex::new(Store::open_secondary(p).unwrap())),
            None => db.clone(),
        };
        (db, task_db)
    }

    #[tokio::test]
    async fn s10b_speaker_elsewhere_holds_draft_and_commits_with_zero_extra_calls_and_lock_separation() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("s10b.sqlite");
        let (db, task_db) = setup_story_db(Some(&db_path));
        let tasks = TaskManager::with_task_db(db.clone(), task_db.clone()).unwrap();

        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let provider: &'static GatedProvider = Box::leak(Box::new(GatedProvider {
            calls: std::sync::atomic::AtomicUsize::new(0),
            started: started.clone(),
            release: release.clone(),
            reply: "I am resting at home.".into(),
        }));

        let request = GenerateRequest {
            request_id: "req-dm".into(),
            story: "s".into(),
            channel: "dm:yuna".into(),
            speakers: vec!["yuna".into()],
            viewer_persona: "me".into(),
            variant: None,
        };
        let http = reqwest::Client::new();
        let profile = test_profile();
        let (handle, _) = generate::generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &profile,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();

        started.notified().await;

        // Lock separation proof: while streaming is active on task_db, app `db` is NOT locked!
        {
            let guard = db.try_lock().expect("app db lock must be free while streaming");
            drop(guard);
        }

        // Concurrent event in `scene` with actor=yuna invalidates `dm:yuna` snapshot.
        db.lock()
            .unwrap()
            .append(
                "s",
                NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Yuna leaves the house.", &["me", "yuna"]).actor("yuna"),
            )
            .unwrap();

        release.notify_one();
        let task = handle.wait().await.unwrap();
        assert_eq!(task.state, TaskState::Completed);

        let dm_before = db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap().len();
        let outcome = generate::save_completion_checked(&mut db.lock().unwrap(), &request, &task, "2026-12-01T12:05:00Z").unwrap();
        assert_eq!(outcome, CompletionSaved::Held(Stale::SpeakerElsewhere));
        let stored_task = db.lock().unwrap().task("req-dm").unwrap().unwrap();
        assert_eq!(stored_task.held_reason.as_deref(), Some("SpeakerElsewhere"));
        assert_eq!(
            db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap().len(),
            dm_before,
            "held draft must not append automatically"
        );
        assert_eq!(provider.calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Explicitly committing held draft appends 1 message with 0 extra provider calls.
        let committed_seq = generate::commit_held_draft(&mut db.lock().unwrap(), "req-dm", "2026-12-01T12:06:00Z").unwrap();
        assert!(committed_seq.is_some());
        assert_eq!(db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap().len(), dm_before + 1);
        assert!(db.lock().unwrap().task("req-dm").unwrap().unwrap().held_reason.is_none());
        assert_eq!(provider.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn s10b_detects_same_thread_clock_jump_earlier_edited_story_gone_and_clean() {
        let (db, _) = setup_story_db(None);
        let req = GenerateRequest {
            request_id: "r1".into(),
            story: "s".into(),
            channel: "dm:yuna".into(),
            speakers: vec!["yuna".into()],
            viewer_persona: "me".into(),
            variant: None,
        };
        let now = "2026-12-01T12:00:00Z";

        // 1. Clean: no changes -> None
        let window = db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap();
        let snap = capture(&db.lock().unwrap(), &req, &window, now).unwrap();
        assert_eq!(check(&db.lock().unwrap(), &snap, now).unwrap(), None);

        // 2. SameThread
        db.lock()
            .unwrap()
            .append("s", NewEvent::new(now, "dm:yuna", "message", "another dm", &["me", "yuna"]).actor("me"))
            .unwrap();
        assert_eq!(check(&db.lock().unwrap(), &snap, now).unwrap(), Some(Stale::SameThread));

        // 3. ClockJump (next_day)
        let window2 = db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap();
        let snap2 = capture(&db.lock().unwrap(), &req, &window2, now).unwrap();
        db.lock().unwrap().next_day("s", now, &["me", "yuna"]).unwrap();
        assert_eq!(check(&db.lock().unwrap(), &snap2, now).unwrap(), Some(Stale::ClockJump));

        // 4. EarlierEdited (edit inside window)
        let window3 = db.lock().unwrap().channel("s", &["me", "yuna"], "dm:yuna").unwrap();
        let snap3 = capture(&db.lock().unwrap(), &req, &window3, now).unwrap();
        db.lock().unwrap().edit("s", 1, "edited hey yuna").unwrap();
        assert_eq!(check(&db.lock().unwrap(), &snap3, now).unwrap(), Some(Stale::EarlierEdited));

        // 5. StoryGone
        db.lock().unwrap().trash_story("s").unwrap();
        assert_eq!(check(&db.lock().unwrap(), &snap3, now).unwrap(), Some(Stale::StoryGone));
    }
}
