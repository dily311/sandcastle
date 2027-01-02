use super::*;
use crate::{ipc::stage12_commands::slash_clock, script_runtime as runtime, variables};
use ScriptHook::*;

const JAN1: i64 = 1_767_225_600_000;
const DAY: i64 = 86_400_000;

fn initial(hook: ScriptHook, code: &str, watch: &[&str]) -> InitialStoryScriptInputV1 {
    let mut data = input().data;
    data.hooks = vec![hook];
    data.code = code.into();
    data.watch_vars = watch.iter().map(|k| k.to_string()).collect();
    data.permissions = ScriptPermissions {
        read_vars: vec!["*".into()],
        write_vars: vec!["*".into()],
        emit_notice: true,
        emit_narrate: true,
        block_send: true,
        suggest_draft: true,
        inject_prompt: true,
    };
    InitialStoryScriptInputV1 {
        name: "Test".into(),
        enabled: true,
        sort_order: 0,
        approved_sha256: Some(data.approval_sha256()),
        data,
    }
}
fn story(id: &str) -> s::CreateStoryInput {
    s::CreateStoryInput {
        id: Some(id.into()),
        title: "Book".into(),
        persona_id: Some("a".into()),
        clock_driver: "manual".into(),
        initial_clock_at_ms: JAN1,
        clock_cap_hours: None,
        meta_json: None,
    }
}
async fn setup(scripts: Vec<InitialStoryScriptInputV1>) -> (tempfile::TempDir, StoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('a','A','persona',0,0),('y','Y','character',0,0)")?;
            Ok(())
        })
        .await
        .unwrap();
    runtime::create(&store, story("s"), scripts).await.unwrap();
    (dir, store)
}
fn vars(tx: &Tx<'_>, id: &str) -> s::Result<variables::Replay> {
    variables::replay_for_viewers(tx, id, &[], variables::VisibilityScope::SceneAll, None)
}
fn metadata(tx: &Tx<'_>, id: &str, seq: i64) -> Value {
    serde_json::from_str(&s::winner(tx, id, seq).unwrap().meta_json).unwrap()
}
fn clock(id: &str, day: i64) -> s::SetClockInput {
    s::SetClockInput {
        story_id: id.into(),
        driver: None,
        clock_at_ms: Some(JAN1 + day * DAY),
        paused: None,
        story_cap_hours: None,
        clear_story_cap: None,
    }
}
async fn advance(store: &StoryStore, id: &str, day: i64, op: &str) -> s::Result<s::StoryClockSnapshot> {
    runtime::change_clock(store, clock(id, day), None, Some(op.into()), Default::default()).await
}
async fn changes(store: &StoryStore) -> u64 {
    store.db.execute_read(|tx| Ok(tx.total_changes())).await.unwrap()
}

#[tokio::test]
async fn javascript_preview_is_read_only_and_daily_recovery_survives_restart_and_fork() {
    let mut daily = initial(
        DayChanged,
        r#"function run(ctx) {
            const hp = Number(ctx.vars.get("체력") ?? 0);
            return [{type:"set", key:"체력", value:Math.min(100, hp+40)}];
        }"#,
        &[],
    );
    daily.data.language = ScriptLanguage::Javascript;
    daily.approved_sha256 = Some(daily.data.approval_sha256());
    let preview = serde_json::from_value(json!({"storyId":"s","data":daily.data,"hook":"day_changed"})).unwrap();
    let (dir, store) = setup(vec![initial(StoryCreated, "/setvar key=체력 40", &[]), daily]).await;
    let before = changes(&store).await;
    let report = runtime::test_run(&store, preview).await.unwrap();
    assert_eq!(report.results[0].status, ScriptRunStatus::Ok);
    assert_eq!(report.variables[0].before, Some(json!(40)));
    assert_eq!(report.variables[0].after, Some(json!(80)));
    assert_eq!(changes(&store).await, before);
    advance(&store, "s", 1, "next").await.unwrap();
    assert!(store.db.drain_and_close(crate::lifecycle::SHUTDOWN_DEADLINE).await);
    drop(store);
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            let replay = vars(tx, "s")?;
            assert_eq!(replay.state.get("체력"), Some(json!(80)));
            assert_eq!(replay.credited_days.len(), 1);
            assert_eq!(metadata(tx, "s", 2)["scriptEffects"][0]["triggerKey"], "day:2026-01-02");
            let fork = s::fork_story(tx, "s", Some(1), "past")?;
            assert_eq!(vars(tx, &fork.id)?.state.get("체력"), Some(json!(40)));
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn creation_requires_explicit_consent_and_never_fires_on_fork_or_import() {
    let mut unsigned = initial(StoryCreated, "/incvar denied", &[]);
    unsigned.approved_sha256 = None;
    let (_dir, store) = setup(vec![
        initial(StoryCreated, "/incvar hp", &[]),
        unsigned,
        initial(VariablesChanged, "/incvar hits", &["hp"]),
    ])
    .await;
    let mut bad = initial(StoryCreated, "/incvar hp", &[]);
    bad.data.code = "/incvar altered".into();
    assert_eq!(
        runtime::create(&store, story("bad"), vec![bad]).await.unwrap_err().code(),
        "SCRIPT_HASH_MISMATCH"
    );
    let empty = runtime::create(&store, story("empty"), vec![]).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&empty.meta_json).unwrap()["initialClockSnapshot"]["clockAtMs"],
        JAN1
    );
    store
        .db
        .execute_write(|tx| {
            assert!(s::story(tx, "bad").is_err());
            assert_eq!(s::tip_seq(tx, "empty")?, 0);
            assert_eq!(s::tip_seq(tx, "s")?, 1);
            let replay = vars(tx, "s")?;
            assert_eq!(replay.state.get("hp"), Some(json!(1)));
            assert_eq!(replay.state.get("hits"), Some(json!(1)));
            assert_eq!(replay.state.get("denied"), None);
            assert_eq!(history(tx, None, 20)?.len(), 2);
            let fork = s::fork_story(tx, "s", None, "B")?;
            assert_eq!(vars(tx, &fork.id)?.state.get("hp"), Some(json!(1)));
            assert!(s::list_script_runs(tx, &fork.id, None, 10)?.is_empty());
            let log = tavern::parse_chat_jsonl(
                br#"{"user_name":"A","character_name":"Y"}
{"name":"Y","is_user":false,"is_system":false,"send_date":1766210400000,"mes":"First"}
{"name":"A","is_user":true,"is_system":false,"send_date":1766210460000,"mes":"Last"}
"#,
            )
            .unwrap();
            let imported = crate::tavern_io::import_chat(
                tx,
                &memory_core::MemoryMutationHook,
                log,
                crate::tavern_io::ChatTarget {
                    story_id: None,
                    title: None,
                    persona_id: "a".into(),
                    character_id: "y".into(),
                    channel: "scene".into(),
                },
            )?;
            let imported = s::story(tx, &imported.story_id)?;
            assert_eq!(
                serde_json::from_str::<Value>(&imported.meta_json).unwrap()["initialClockSnapshot"]["clockAtMs"],
                1766210460000_i64
            );
            assert_eq!(s::tip_seq(tx, &imported.id)?, 2);
            assert!(s::list_script_runs(tx, &imported.id, None, 10)?.is_empty());
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn before_send_is_read_only_and_cancel_wins() {
    for (code, decision) in [
        ("/echo hi", BeforeSendDecisionV1::Allow),
        ("/draft {{input}}", BeforeSendDecisionV1::Draft),
        ("/draft text | /abort stop", BeforeSendDecisionV1::CancelSend),
        ("/incvar hp", BeforeSendDecisionV1::Allow),
    ] {
        let (_dir, store) = setup(vec![initial(BeforeSend, code, &[])]).await;
        let fence = store.db.execute_read(s::VisibilityFence::capture).await.unwrap();
        let input = UserScriptBeforeSendInputV1 {
            story_id: "s".into(),
            channel: "scene".into(),
            body: "/setvar key=hp 9".into(),
            expected_visibility_epoch: fence.visibility_epoch.unwrap().to_string(),
            expected_restore_generation: fence.restore_generation.unwrap().to_string(),
        };
        let before = changes(&store).await;
        let out = runtime::before_send(&store, input.clone()).await.unwrap();
        assert_eq!(changes(&store).await, before);
        assert_eq!(out.decision, decision);
        assert_eq!(out.literal_draft, decision == BeforeSendDecisionV1::Draft);
        match decision {
            BeforeSendDecisionV1::Draft => assert_eq!(out.draft_text, Some(input.body)),
            BeforeSendDecisionV1::CancelSend => {
                assert_eq!(out.cancel_reason.as_deref(), Some("stop"));
                assert!(out.draft_text.is_none());
            }
            _ if code.starts_with("/echo") => assert_eq!(out.notices, ["hi"]),
            _ => assert_eq!(out.results[0].status, ScriptRunStatus::Denied),
        }
    }
}

#[tokio::test]
async fn clock_receipts_cover_relative_and_absolute_causes_and_rollback() {
    let (_dir, store) = setup(vec![
        initial(ClockChanged, "/incvar moves | /narrate moved {{deltaMs}}", &[]),
        initial(VariablesChanged, "/incvar seen", &["moves"]),
    ])
    .await;
    let first = advance(&store, "s", 1, "a").await.unwrap();
    let before = changes(&store).await;
    assert_eq!(advance(&store, "s", 1, "a").await.unwrap(), first);
    assert_eq!(advance(&store, "s", 2, "a").await.unwrap_err().code(), "IDEMPOTENCY_CONFLICT");
    assert_eq!(advance(&store, "other", 1, "a").await.unwrap_err().code(), "IDEMPOTENCY_CONFLICT");
    assert_eq!(changes(&store).await, before);
    advance(&store, "s", 0, "b").await.unwrap();
    advance(&store, "s", 1, "c").await.unwrap();
    for _ in 0..2 {
        let snap = slash_clock(&store, "s".into(), "+2h", Some("rel".into()), Default::default()).await.unwrap();
        assert_eq!(snap.stored_clock_at_ms, JAN1 + DAY + 7200000);
    }
    assert_eq!(
        slash_clock(&store, "s".into(), "+3h", Some("rel".into()), Default::default())
            .await
            .unwrap_err()
            .code(),
        "IDEMPOTENCY_CONFLICT"
    );
    assert_eq!(advance(&store, "s", 1, "a").await.unwrap(), first);
    store
        .db
        .execute_write(|tx| {
            assert_eq!(s::tip_seq(tx, "s")?, 8);
            let replay = vars(tx, "s")?;
            assert_eq!(replay.state.get("moves"), Some(json!(4)));
            assert_eq!(replay.state.get("seen"), Some(json!(4)));
            assert_eq!(metadata(tx, "s", 7)["scriptEffects"][0]["triggerKey"], "clock:rel");
            assert_eq!(metadata(tx, "s", 7)["clockSnapshot"]["clockAtMs"], JAN1 + DAY + 7200000);
            assert_eq!(s::winner(tx, "s", 8)?.body, "moved 7200000");
            assert!(memory_core::extract::select_span(tx, "s", "scene", Some(1), Some(8)).is_err());
            assert!(memory_core::extract::select_span(tx, "s", "notice:variables", Some(1), Some(8)).is_err());
            tx.execute_batch("CREATE TEMP TRIGGER reject_receipt BEFORE INSERT ON clock_op_receipts BEGIN SELECT RAISE(ABORT,'fault'); END")?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(advance(&store, "s", 3, "fault").await.is_err());
    store
        .db
        .execute_read(|tx| {
            assert_eq!(s::tip_seq(tx, "s")?, 8);
            assert_eq!(history(tx, None, 100)?.len(), 8);
            assert_eq!(s::story(tx, "s")?.clock.stored_clock_at_ms, JAN1 + DAY + 7200000);
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn daily_credits_are_lineage_local_ordered_and_capped() {
    let (_dir, store) = setup(vec![
        initial(StoryCreated, "/setvar key=hp 40", &[]),
        initial(DayChanged, "/incvar hp | /setvar key=jump {{jumpDays}} | /setvar key=last {{date}}", &[]),
        initial(VariablesChanged, "/incvar days", &["hp"]),
    ])
    .await;
    advance(&store, "s", 3, "jan4").await.unwrap();
    advance(&store, "s", 0, "back").await.unwrap();
    advance(&store, "s", 2, "jan3").await.unwrap();
    let fork = store
        .db
        .execute_write(|tx| {
            let r = vars(tx, "s")?;
            assert_eq!(r.credited_days.len(), 3);
            assert_eq!(r.state.get("hp"), Some(json!(43)));
            assert_eq!(r.state.get("days"), Some(json!(4)));
            assert_eq!(r.state.get("jump"), Some(json!(3)));
            assert_eq!(r.state.get("last"), Some(json!("2026-01-04")));
            let meta = metadata(tx, "s", 2);
            for i in 0..3 {
                assert_eq!(meta["scriptEffects"][2 * i]["triggerKey"], format!("day:2026-01-0{}", i + 2));
            }
            let fork = s::fork_story(tx, "s", Some(1), "past")?;
            assert_eq!(fork.clock.stored_clock_at_ms, JAN1);
            assert_eq!(vars(tx, &fork.id)?.state.get("hp"), Some(json!(40)));
            Ok(fork.id)
        })
        .await
        .unwrap();
    advance(&store, &fork, 3, "fork").await.unwrap();
    advance(&store, "s", 60, "big").await.unwrap();
    store
        .db
        .execute_read(move |tx| {
            assert_eq!(vars(tx, &fork)?.state.get("hp"), Some(json!(43)));
            let r = vars(tx, "s")?;
            assert_eq!(r.credited_days.len(), 34);
            assert_eq!(r.state.get("hp"), Some(json!(74)));
            assert_eq!(r.state.get("jump"), Some(json!(31)));
            assert_eq!(metadata(tx, "s", 5)["scriptEffects"][0]["triggerKey"], "day:2026-01-31");
            assert!(history(tx, None, 200)?.iter().any(|r| r.summary_json.contains("day_jump_limit")));
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn legacy_checkpoint_is_invisible_and_offset_is_canonical() {
    let (_dir, store) = setup(vec![initial(DayChanged, "/incvar days", &[])]).await;
    store
        .db
        .execute_write(|tx| {
            tx.execute(
                "UPDATE story SET meta_json='{\"calendarOffsetMinutes\":540,\"scriptsPaused\":true}' WHERE id='s'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    advance(&store, "s", 1, "paused").await.unwrap();
    store
        .db
        .execute_write(|tx| {
            let row = s::winner(tx, "s", 1)?;
            assert_eq!((row.kind.as_str(), row.channel.as_str(), row.body.as_str()), ("clock", "notice:variables", ""));
            let m = metadata(tx, "s", 1);
            assert_eq!(m["clockSnapshot"]["prevClockSnapshot"]["clockAtMs"], JAN1);
            assert_eq!(m["clockSnapshot"]["calendarOffsetMinutes"], 540);
            assert!(s::timeline(tx, "s", None, &[], 10)?.events.is_empty());
            assert!(s::timeline_page(tx, "s", None, &[], None, None, 10)?.events.is_empty());
            assert_eq!(crate::previews::length(tx, "s")?.0, 0);
            assert_eq!(crate::previews::last_words(tx, "s")?, "");
            assert_eq!(crate::outline::outline(tx, "s", &Default::default())?.total, 0);
            assert!(memory_core::extract::select_span(tx, "s", "notice:variables", Some(1), Some(1)).is_err());
            assert_eq!(tx.query_row("SELECT count(*) FROM event_fts_map", [], |r| r.get::<_, i64>(0))?, 0);
            assert!(history(tx, None, 10)?.is_empty());
            s::set_story_scripts_paused(tx, "s", false)
        })
        .await
        .unwrap();
    slash_clock(&store, "s".into(), "+15h", Some("midnight".into()), Default::default())
        .await
        .unwrap();
    store
        .db
        .execute_read(|tx| {
            let m = metadata(tx, "s", 2);
            assert!(m["clockSnapshot"].get("prevClockSnapshot").is_none());
            assert_eq!(m["scriptEffects"][0]["triggerKey"], "day:2026-01-03");
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn confirmed_places_and_manual_writes_share_one_depth_of_watchers() {
    let mut primary = initial(PlaceChanged, "/incvar hp", &["hp"]);
    primary.data.hooks.push(Manual);
    primary.approved_sha256 = Some(primary.data.approval_sha256());
    let (_dir, store) = setup(vec![
        primary,
        initial(VariablesChanged, "/incvar seen", &["hp", "seen"]),
        initial(VariablesChanged, "/incvar cascade", &["seen"]),
    ])
    .await;
    for place in ["port", "port", "home"] {
        runtime::place_event(&store, "s".into(), "scene".into(), Some(place.into()), Default::default(), move |tx| {
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "s".into(),
                    uid: None,
                    channel: "scene".into(),
                    kind: "user".into(),
                    actor_id: Some("a".into()),
                    place: Some(place.into()),
                    body: "walk".into(),
                    at_ms: None,
                    audience_ids: vec!["a".into()],
                    meta_json: None,
                },
            )
        })
        .await
        .unwrap();
    }
    let call = store
        .db
        .execute_read(|tx| {
            assert_eq!(s::tip_seq(tx, "s")?, 5);
            assert_eq!(vars(tx, "s")?.state.get("seen"), Some(json!(2)));
            assert!(metadata(tx, "s", 5)["scriptEffects"][0]["triggerKey"].as_str().unwrap().starts_with("place:4:"));
            let fence = s::VisibilityFence::capture(tx)?;
            let script_id = list(tx, "s")?.scripts.into_iter().find(|i| i.data.matches_hook(Manual)).unwrap().id;
            Ok(UserScriptRunManualInputV1 {
                story_id: "s".into(),
                script_id,
                channel: "scene".into(),
                expected_visibility_epoch: fence.visibility_epoch.unwrap().to_string(),
                expected_restore_generation: fence.restore_generation.unwrap().to_string(),
            })
        })
        .await
        .unwrap();
    runtime::manual(&store, call).await.unwrap();
    for _ in 0..2 {
        runtime::set_variables(
            &store,
            "s".into(),
            "scene".into(),
            serde_json::Map::from_iter([("hp".into(), json!(9))]),
            vec![],
            Default::default(),
        )
        .await
        .unwrap();
    }
    store
        .db
        .execute_read(|tx| {
            let r = vars(tx, "s")?;
            assert_eq!(r.state.get("hp"), Some(json!(9)));
            assert_eq!(r.state.get("seen"), Some(json!(4)));
            assert_eq!(r.state.get("cascade"), None);
            assert_eq!(s::tip_seq(tx, "s")?, 8);
            assert_eq!(metadata(tx, "s", 7)["scriptEffects"].as_array().unwrap().len(), 1);
            assert!(metadata(tx, "s", 8).get("scriptEffects").is_none());
            Ok(())
        })
        .await
        .unwrap();
}
