//! Staging a reply never disturbs what is being written, and a place stays with what happened there.
use super::keep_flow::accept;
use super::phase3::everything;
use super::phase4::{loopback, reply};
use super::scripts_flow::act;
use super::*;
use crate::{ipc::HeldDraftActionV1 as Action, script_runtime::TargetEventBinding};
use ipc::GenerateActionModeV1 as Mode;
use serde_json::{json, Value};

fn at(id: &str, place: &str) -> GenerateTaskSpecV1 {
    GenerateTaskSpecV1 {
        place: Some(place.into()),
        ..input(id)
    }
}
async fn stage(env: &Env, seq: i64, stage: Value) {
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let mut meta: Value = serde_json::from_str(&s::winner(tx, "s", seq)?.meta_json).unwrap();
            meta["stage"] = stage;
            s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::EditMeta(meta.to_string())).map(drop)
        })
        .await
        .unwrap();
}
async fn places(env: &Env) -> Vec<(String, Option<String>)> {
    env.store
        .db
        .execute_read(|tx| {
            Ok(s::timeline(tx, "s", Some("scene"), &[], 50)?
                .events
                .into_iter()
                .map(|e| (e.kind, e.place))
                .collect())
        })
        .await
        .unwrap()
}
fn told(kind: &str, place: &str) -> (String, Option<String>) {
    (kind.into(), Some(place.into()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn staging_during_a_regeneration_does_not_hold_the_reply() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = Env::new(Some(hook)).await;
    let server = loopback(&env).await;
    env.start("first").await;
    reply(&server, 200, "Hello.").await;
    entered(&signal).await;
    release.send(()).unwrap();
    env.wait("first").await;
    let regenerate = Mode::Regenerate { target_event_seq: "2".into() };
    let (staged, done) = tokio::join!(
        async {
            entered(&signal).await;
            stage(&env, 2, json!({"cues": []})).await;
            release.send(()).unwrap();
        },
        act(&env, &server, "again", regenerate, "Again.")
    );
    let () = staged;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM held_drafts").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM event_swipes WHERE seq=2").await, 2);
    env.close().await;
}

#[tokio::test]
async fn each_try_keeps_its_own_staging() {
    let env = Env::new(None).await;
    env.start("first").await;
    env.wait("first").await;
    stage(&env, 2, json!({"swipe": 0})).await;
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let (e, _) = s::append_swipe(tx, hook.as_ref(), "s", 2, "Another.".into())?;
            let meta: Value = serde_json::from_str(&e.meta_json).unwrap();
            assert_eq!((&meta["stage"], &meta["otherStages"]["0"]["swipe"]), (&Value::Null, &json!(0)));
            let e = s::mutate_event(tx, hook.as_ref(), "s", 2, s::EventMutation::SelectSwipe(0))?;
            let meta: Value = serde_json::from_str(&e.meta_json).unwrap();
            assert_eq!((&meta["stage"]["swipe"], &meta["otherStages"]), (&json!(0), &Value::Null));
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn only_what_is_told_changes_what_a_reply_is_bound_to() {
    let env = Env::new(None).await;
    env.start("first").await;
    env.wait("first").await;
    let bound = |env: &Env| {
        let db = env.store.db.clone();
        async move { db.execute_read(|tx| Ok(TargetEventBinding::capture(tx, "s", 2)?.0)).await.unwrap() }
    };
    let before = bound(&env).await;
    stage(&env, 2, json!({"cues": [1]})).await;
    assert!(bound(&env).await == before);
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| s::mutate_event(tx, hook.as_ref(), "s", 2, s::EventMutation::EditBody("Edited.".into())).map(drop))
        .await
        .unwrap();
    assert!(bound(&env).await != before);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_place_reaches_the_prompt_and_both_events_and_is_remembered() {
    let env = Env::new(None).await;
    admit(&env.store, &env.mgr, at("first", " cafe ")).await.unwrap();
    env.wait("first").await;
    assert_eq!(places(&env).await, [told("user", "cafe"), told("assistant", "cafe")]);
    let sent = everything(&prepare(&env.store, input("next")).await.unwrap().request.zones);
    assert!(sent.contains("Place: cafe"), "{sent}");
    let mut moved = at("first", "harbor");
    moved.request_id = "retry".into();
    moved.user_message_request_id = Some("first".into());
    assert_eq!(admit(&env.store, &env.mgr, moved).await.unwrap_err().code, "VALIDATION_ERROR");
    let mut phone = at("phone", "cafe");
    phone.channel = "dm:y".into();
    assert_eq!(admit(&env.store, &env.mgr, phone).await.unwrap_err().code, "VALIDATION_ERROR");
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_held_reply_and_a_kept_part_stay_where_they_were_asked_for() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = Env::new(Some(hook)).await;
    admit(&env.store, &env.mgr, at("first", "cafe")).await.unwrap();
    entered(&signal).await;
    env.sql("UPDATE story SET cache_epoch=cache_epoch+1").await;
    release.send(()).unwrap();
    env.wait("first").await;
    let id = env
        .store
        .db
        .execute_read(|tx| Ok(s::list_held_drafts(tx, "s", false)?.remove(0).id))
        .await
        .unwrap();
    let (_, event) = held::resolve(&env.store, id, Action::CommitAnyway, Default::default()).await.unwrap();
    let event = event.unwrap();
    assert_eq!(event.place.as_deref(), Some("cafe"));
    assert!(!event.meta_json.contains("heldContext"));

    let server = loopback(&env).await;
    admit(&env.store, &env.mgr, at("second", "harbor")).await.unwrap();
    super::keep_flow::break_off(&server, "Partly").await;
    let stopped = env.wait("second").await;
    let (kept, _) = accept(&env, &stopped.attempts[0].id).await.unwrap();
    assert_eq!((kept.body.as_str(), kept.place.as_deref()), ("Partly", Some("harbor")));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn turning_games_off_stops_their_values_and_turning_them_on_changes_nothing_back() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.sql(
        r#"UPDATE story SET meta_json='{"game":{"version":1,"variables":[{"key":"love","type":"number","initial":"1","visibility":"public"}]}}' WHERE id='s'"#,
    )
    .await;
    let play = |on| {
        let patch = crate::app_settings::AppSettingsPatchV1 {
            game_enabled: Some(on),
            ..Default::default()
        };
        env.store.settings.update(patch).unwrap();
    };
    let love = || async {
        env.store
            .db
            .execute_read(|tx| Ok(crate::variables::compute(tx, "s", &[], None, None)?.state.get("love")))
            .await
            .unwrap()
            .unwrap()
    };
    let say = "Hi. <updateVar>{\"add\":{\"love\":1}}</updateVar>";
    let sent = |id: &str| {
        let spec = input(id);
        let store = env.store.clone();
        async move { everything(&prepare(&store, spec).await.unwrap().request.zones) }
    };
    assert!(!sent("off").await.contains("love"));
    env.start("off").await;
    reply(&server, 200, say).await;
    env.wait("off").await;
    assert_eq!(love().await, json!(1));
    play(true);
    assert_eq!(love().await, json!(1));
    assert!(sent("on").await.contains("- love (number, writable): 1"));
    let go_on = |seq: i64| Mode::Continue {
        target_event_seq: seq.to_string(),
    };
    act(&env, &server, "more", go_on(2), say).await;
    assert_eq!(love().await, json!(2));
    play(false);
    act(&env, &server, "again", go_on(2), say).await;
    assert_eq!(love().await, json!(2));
    env.close().await;
}
