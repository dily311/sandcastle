use super::phase3::everything;
use super::phase4::{loopback, reply};
use super::*;
use crate::app_settings::{AppSettingsPatchV1, ReasoningFormatV1, ReasoningSettingsV1, ReasoningViewV1};
use ipc::{stage12_contract::GenerateActionInputV1, GenerateActionModeV1 as Mode};
use std::net::TcpListener;

async fn act(env: &Env, server: &TcpListener, id: &str, action: Mode, content: &str) -> String {
    let base = input(id);
    let spec = GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: base.request_id,
        story_id: base.story_id,
        channel: base.channel,
        profile_id: base.profile_id,
        model_override: None,
        speaker_ids: base.speaker_ids,
        audience_ids: base.audience_ids,
        group_secret_filter: false,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action,
    };
    actions::admit_action(&env.store, &env.mgr, spec).await.unwrap();
    let sent = reply(server, 200, content).await;
    assert_eq!(env.wait(id).await.status, TaskStatus::Completed);
    sent
}
async fn last(env: &Env) -> s::EventRecord {
    let read = env.store.db.execute_read(|tx| Ok(s::timeline(tx, "s", None, &[], 1)?.events.pop().unwrap()));
    read.await.unwrap()
}
async fn shown(env: &Env) -> (String, Option<String>) {
    let event = last(env).await;
    (event.body, reasoning_of(&event.meta_json))
}
async fn written(env: &Env) -> Written {
    Making::of(&last(env).await.meta_json).written.unwrap()
}
fn set(env: &Env, reasoning: ReasoningSettingsV1) {
    let patch = AppSettingsPatchV1 {
        reasoning: Some(reasoning),
        ..Default::default()
    };
    env.store.settings.update(patch).unwrap();
}
fn both(body: &str, thought: &str) -> (String, Option<String>) {
    (body.into(), Some(thought.into()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn continued_reply_keeps_original_and_new_memories_once() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("first").await;
    reply(&server, 200, "Part one").await;
    assert_eq!(env.wait("first").await.status, TaskStatus::Completed);
    let seq = last(&env).await.seq;
    let new_id = env
        .store
        .db
        .execute_write(move |tx| {
            tx.execute(
                "INSERT INTO memory_generation_usages VALUES('s',?,0,'short_term_note','original','first','')",
                [seq],
            )?;
            tx.execute(
                "UPDATE event SET meta_json=json_set(meta_json,'$.recalled',json_array(1)) WHERE story_id='s' AND seq=?",
                [seq],
            )?;
            let note = memory_core::upsert_short_term(
                tx,
                memory_core::UpsertShortTermNoteInput {
                    story_id: "s".into(),
                    kind: "intent".into(),
                    note_key: "plan".into(),
                    body: "Meet at the lighthouse".into(),
                    origin_seq: Some(1),
                    witness_ids: Some(vec!["m".into(), "y".into()]),
                    pinned: Some(true),
                },
            )?;
            Ok(note.id)
        })
        .await
        .unwrap();
    for id in ["more", "again"] {
        let sent = act(
            &env,
            &server,
            id,
            Mode::Continue {
                target_event_seq: seq.to_string(),
            },
            "More",
        )
        .await;
        assert!(sent.contains("lighthouse"));
    }
    let used = env
        .store
        .db
        .execute_read(move |tx| memory_core::recall::used_for_event(tx, "s", seq))
        .await
        .unwrap();
    let ids: Vec<_> = used.iter().map(|r| (r.position, r.memory_id.as_str())).collect();
    assert_eq!(ids, [(0, "original"), (1, new_id.as_str()), (2, "1")]);
    env.close().await;
}

/// Every answer of the server starts with `<think>hidden</think>`.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn each_try_keeps_what_was_thought_for_it() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("once").await;
    reply(&server, 200, "<think>first</think>One.").await;
    assert_eq!(env.wait("once").await.status, TaskStatus::Completed);
    assert_eq!(shown(&env).await, both("One.", "hidden\n\nfirst"));
    let seq = last(&env).await.seq;
    let target = || seq.to_string();

    let again = Mode::Regenerate { target_event_seq: target() };
    let sent = act(&env, &server, "again", again, "<think>second</think>Two.").await;
    assert!(!sent.contains("first"));
    assert_eq!(shown(&env).await, both("Two.", "hidden\n\nsecond"));
    let more = Mode::Continue { target_event_seq: target() };
    let sent = act(&env, &server, "more", more, "<think>third</think>Three.").await;
    assert!(sent.contains("Two.") && !sent.contains("second"));
    let (body, thought) = shown(&env).await;
    assert!(body.starts_with("Two.") && body.ends_with("Three."));
    assert_eq!(thought.unwrap(), "hidden\n\nsecond\n\nhidden\n\nthird");

    for (index, words, thought) in [(0, "One.", "first"), (1, "Three.", "third")] {
        let hook = env.store.hook.clone();
        let select = move |tx: &Tx<'_>| s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(index));
        env.store.db.execute_write(select).await.unwrap();
        let (body, now) = shown(&env).await;
        assert!(body.ends_with(words) && now.unwrap().ends_with(thought));
    }

    // It is there to be read by the person and by nobody else.
    let next = everything(&prepare(&env.store, input("next")).await.unwrap().request.zones);
    assert!(next.contains("Three.") && !next.contains("hidden") && !next.contains("third"));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn each_try_keeps_its_model_and_its_time() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let model = prepare(&env.store, input("look")).await.unwrap().request.model;
    env.start("once").await;
    reply(&server, 200, "One.").await;
    assert_eq!(env.wait("once").await.status, TaskStatus::Completed);
    let (seq, first) = (last(&env).await.seq, written(&env).await);
    assert_eq!(first.model, model);
    assert!(first.ms.is_some());
    let target = || seq.to_string();
    let edit = |json: &'static str| {
        let hook = env.store.hook.clone();
        let change = move |tx: &Tx<'_>| {
            let mut meta: serde_json::Value = serde_json::from_str(&s::winner(tx, "s", seq)?.meta_json).unwrap();
            meta["written"] = serde_json::from_str(json).unwrap();
            s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::EditMeta(meta.to_string()))
        };
        env.store.db.execute_write(change)
    };
    edit(r#"{"model":"old","ms":500000}"#).await.unwrap();

    act(&env, &server, "again", Mode::Regenerate { target_event_seq: target() }, "Two.").await;
    let second = written(&env).await;
    assert!(second.model == model && second.ms.unwrap() < 500_000);
    let select = |index| {
        let hook = env.store.hook.clone();
        let change = move |tx: &Tx<'_>| s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(index));
        env.store.db.execute_write(change)
    };
    select(0).await.unwrap();
    assert_eq!(written(&env).await.model, "old");

    // More of a reply takes longer, and is by whoever wrote last.
    act(&env, &server, "more", Mode::Continue { target_event_seq: target() }, "Three.").await;
    let longer = written(&env).await;
    assert!(longer.model == model && longer.ms.unwrap() >= 500_000);
    // Where the first part has no time, a part would pass for the whole.
    edit(r#"{"model":"old"}"#).await.unwrap();
    act(&env, &server, "most", Mode::Continue { target_event_seq: target() }, "Four.").await;
    assert_eq!(written(&env).await.ms, None);
    select(1).await.unwrap();
    assert_eq!(written(&env).await.ms, second.ms);

    let next = everything(&prepare(&env.store, input("next")).await.unwrap().request.zones);
    assert!(next.contains("Two.") && !next.contains(&model));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_model_with_its_own_marks_and_a_person_who_wants_none() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let marks = |open: &str, close: &str| ReasoningFormatV1 {
        open: open.into(),
        close: close.into(),
    };
    let model = prepare(&env.store, input("look")).await.unwrap().request.model;
    let own = ReasoningSettingsV1 {
        view: ReasoningViewV1::Closed,
        formats: [(model, marks(" ◁think▷ ", "◁/think▷")), ("half".into(), marks("◁think▷", " "))].into(),
    };
    set(&env, own.clone());
    assert_eq!(env.store.settings.get().reasoning.formats.len(), 1);
    env.start("own").await;
    reply(&server, 200, "◁think▷흠◁/think▷안녕").await;
    assert_eq!(env.wait("own").await.status, TaskStatus::Completed);
    assert_eq!(shown(&env).await, both("안녕", "hidden\n\n흠"));

    let hidden = ReasoningSettingsV1 {
        view: ReasoningViewV1::Hidden,
        ..own
    };
    set(&env, hidden);
    env.start("none").await;
    reply(&server, 200, "◁think▷흠◁/think▷잘 가").await;
    assert_eq!(env.wait("none").await.status, TaskStatus::Completed);
    assert_eq!(shown(&env).await, ("잘 가".into(), None));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regression_hidden_thoughts_are_never_saved_as_a_failed_reply() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    set(
        &env,
        ReasoningSettingsV1 {
            view: ReasoningViewV1::Hidden,
            ..Default::default()
        },
    );
    for (id, body) in [("cut", "<think>unfinished"), ("tags", "<think>thinking</think><recall>rain</recall>")] {
        env.start(id).await;
        reply(&server, 200, body).await;
        let task = env.wait(id).await;
        assert_eq!(task.error.unwrap().code, "REPLY_UNANSWERED");
        assert!(task.attempts[0].checkpoint_text.as_deref().unwrap_or_default().is_empty());
    }
    env.close().await;
}

#[test]
fn long_reasoning_keeps_its_end() {
    let long = format!("{}끝", "가".repeat(MAX_REASONING_BYTES));
    let meta = reasoning_meta(long).unwrap();
    let kept = reasoning_of(&meta).unwrap();
    assert!(kept.len() <= MAX_REASONING_BYTES && kept.ends_with("가끝"));
}
