//! Release checklist for story scripts. Only the window and model are substitutes.
//! Each device owns real story and task databases, the production executors and IPC state.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use sandcastle_lib::{ipc::*, AppState};
use script_core::{
    ScriptHook,
    ScriptHook::*,
    ScriptLanguage::{self, *},
    ScriptPermissions, ScriptRunStatus, StoryScriptData,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use story_core::{self as s, StoryTransaction as Tx};
use sync_core::merge;
use task_core::{FailpointHook, NoopEventSink, TaskManager, TaskManagerConfig, TaskQuery, TaskRecord, TaskStatus};
use tauri::{Manager, State};
use tempfile::TempDir;

const JAN1: i64 = 1_767_225_600_000;
const DAY: i64 = 86_400_000;
const LANGUAGES: [ScriptLanguage; 2] = [Stscript, Javascript];
const BILLING: &str = "SELECT count(*) FROM budget_ledger WHERE status='settled'";

fn dto<T: serde::de::DeserializeOwned>(data: Value) -> T {
    serde_json::from_value(data).unwrap()
}
fn pair(kind: &str, who: &str) -> String {
    s::canonical_pair_channel(kind, "a", who).unwrap()
}
fn rule(language: ScriptLanguage, hook: ScriptHook, code: &str) -> StoryScriptData {
    StoryScriptData {
        schema_version: 1,
        logical_id: s::new_id(),
        language,
        code: code.into(),
        hooks: vec![hook],
        channels: vec!["*".into()],
        watch_vars: vec![],
        permissions: ScriptPermissions {
            read_vars: vec!["*".into()],
            write_vars: vec!["*".into()],
            emit_narrate: true,
            inject_prompt: true,
            ..Default::default()
        },
    }
}
fn recovery(language: ScriptLanguage) -> StoryScriptData {
    rule(
        language,
        DayChanged,
        match language {
            Stscript => "/getvar hp | /add {{pipe}} 40 | /min {{pipe}} 100 | /setvar key=hp {{pipe}} | /incvar credits",
            Javascript => {
                r#"function run(ctx) {return [
            {type:"set", key:"hp", value:Math.min(100, Number(ctx.vars.get("hp")) + 40)},
            {type:"set", key:"credits", value:Number(ctx.vars.get("credits") ?? 0)+1}
        ]}"#
            }
        },
    )
}
fn event(room: &str, body: &str) -> AppendEventInputV1 {
    dto(json!({"storyId":"s","channel":room,"kind":"assistant","actorId":"y","audienceIds":["a","y"],"body":body}))
}
fn request(id: &str) -> StartGenerateInputV1 {
    dto(json!({"storyId":"s","requestId":id,"profileId":"p","channel":"scene","speakerIds":["y"],
        "audienceIds":["a","y"],"userActorId":"a","userMessageBody":"Hello","groupSecretFilter":false}))
}

struct Device {
    app: tauri::App<tauri::test::MockRuntime>,
    db: s::StoryDbActor,
    mgr: Arc<TaskManager>,
    dir: TempDir,
}
impl Device {
    async fn open(dir: TempDir, failpoint: Option<FailpointHook>) -> Self {
        let mgr = TaskManager::open_file(
            dir.path().join("tasks.db"),
            Arc::new(NoopEventSink),
            TaskManagerConfig {
                failpoint,
                max_concurrency: 1,
                ..Default::default()
            },
        )
        .unwrap();
        let (state, db) = AppState::open_headless(dir.path(), mgr.clone()).await.unwrap();
        let app = tauri::test::mock_app();
        assert!(app.manage(state));
        Self { app, db, mgr, dir }
    }
    fn state(&self) -> State<'_, AppState> {
        self.app.state()
    }
    async fn close(self) -> TempDir {
        let ctrl = &self.state().lifecycle;
        let before = ctrl.try_begin_draining().unwrap();
        assert!(ctrl.run_bounded_shutdown(before, Duration::from_secs(10)).await);
        self.dir
    }
    async fn restart(self) -> Self {
        Self::open(self.close().await, None).await
    }
    async fn new() -> Self {
        Self::seeded(None).await
    }
    async fn seeded(hook: Option<FailpointHook>) -> Self {
        let d = Self::open(tempfile::tempdir().unwrap(), hook).await;
        d.sql(
            "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES
            ('a','A','persona',0,0),('b','B','persona',0,0),('y','Yuna','character',0,0),('m','Minji','character',0,0);
            INSERT INTO provider_profiles(id,name,provider_kind,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
            VALUES('p','demo','fake','demo',100000,100,0,0);",
        )
        .await;
        d.create("s").await;
        d
    }
    async fn create(&self, id: &str) {
        let id = id.to_owned();
        self.db
            .execute_write(move |tx| {
                s::create_story(
                    tx,
                    s::CreateStoryInput {
                        id: Some(id.clone()),
                        title: "Book".into(),
                        persona_id: Some("a".into()),
                        clock_driver: "manual".into(),
                        initial_clock_at_ms: JAN1,
                        clock_cap_hours: None,
                        meta_json: None,
                    },
                )?;
                for who in ["a", "y"] {
                    s::add_cast_member(tx, &id, who)?;
                }
                Ok(())
            })
            .await
            .unwrap();
    }
    async fn sql(&self, sql: &'static str) {
        self.db.execute_write(move |tx| Ok(tx.execute_batch(sql)?)).await.unwrap()
    }
    async fn count(&self, sql: &'static str) -> i64 {
        self.db.execute_read(move |tx| Ok(tx.query_row(sql, [], |r| r.get(0))?)).await.unwrap()
    }
    async fn fence(&self) -> (String, String) {
        let f = self.db.execute_read(s::VisibilityFence::capture).await.unwrap();
        (f.visibility_epoch.unwrap().to_string(), f.restore_generation.unwrap().to_string())
    }
    async fn merge_from(&self, other: &Self) -> merge::Stats {
        let (domain, remote) = other
            .db
            .execute_read(|tx| {
                Ok((
                    merge::snapshot(tx)?,
                    tx.query_row("SELECT device_id FROM sync_device_config", [], |r| r.get::<_, String>(0))?,
                ))
            })
            .await
            .unwrap();
        self.db
            .execute_write(move |tx| merge::apply(tx, &domain, &remote, &s::new_id(), &mut merge::Quota::default()))
            .await
            .unwrap()
    }
    async fn list(&self, story: &str) -> Vec<UserScriptItemV1> {
        user_script_list_v1(self.state(), UserScriptListInputV1 { story_id: story.into() })
            .await
            .unwrap()
            .scripts
    }
    async fn save(&self, story: &str, id: Option<String>, data: StoryScriptData) -> UserScriptItemV1 {
        user_script_upsert_v1(
            self.state(),
            UserScriptUpsertInputV1 {
                story_id: story.into(),
                script_id: id,
                name: "Rule".into(),
                enabled: true,
                sort_order: 0,
                data,
                expected_visibility_epoch: None,
                expected_restore_generation: None,
            },
        )
        .await
        .unwrap()
    }
    async fn approve(&self, item: &UserScriptItemV1) {
        user_script_set_approval_v1(
            self.state(),
            UserScriptSetApprovalInputV1 {
                story_id: item.story_id.clone(),
                script_id: item.id.clone(),
                approve: true,
                expected_sha256: item.current_sha256.clone(),
                expected_visibility_epoch: None,
                expected_restore_generation: None,
            },
        )
        .await
        .unwrap()
    }
    async fn install(&self, data: StoryScriptData) -> UserScriptItemV1 {
        let item = self.save("s", None, data).await;
        self.approve(&item).await;
        item
    }
    async fn pause(&self) {
        user_script_set_story_pause_v1(self.state(), dto(json!({"storyId":"s","paused":true})))
            .await
            .unwrap()
    }
    async fn manual(&self, story: &str, id: &str, room: &str) -> Result<UserScriptExecutionV1, IpcErrorV1> {
        let (epoch, generation) = self.fence().await;
        user_script_run_manual_v1(
            self.state(),
            UserScriptRunManualInputV1 {
                story_id: story.into(),
                script_id: id.into(),
                channel: room.into(),
                expected_visibility_epoch: epoch,
                expected_restore_generation: generation,
            },
        )
        .await
    }
    async fn set(&self, room: &str, key: &str, value: Value) {
        story_variables_set_v1(
            self.state(),
            "s".into(),
            vec![VariableValueV1 {
                key: key.into(),
                value_json: value.to_string(),
            }],
            Some(room.into()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
    }
    async fn value(&self, story: &str, room: &str, key: &str) -> Value {
        let view = story_variables_v1(self.state(), story.into(), None, Some(room.into())).await.unwrap();
        view.variables
            .iter()
            .find(|x| x.key == key)
            .map(|x| serde_json::from_str(&x.value_json).unwrap())
            .unwrap_or(Value::Null)
    }
    async fn day(&self, story: &str, offset: i64, op: &str) -> StoryClockSnapshotV1 {
        story_set_clock_v1(
            self.state(),
            dto(json!({"storyId":story,"clockAtMs":(JAN1+offset*DAY).to_string(),"clockOpId":op})),
        )
        .await
        .unwrap()
    }
    async fn fork(&self, seq: Option<i64>) -> String {
        self.db.execute_write(move |tx| Ok(s::fork_story(tx, "s", seq, "Fork")?.id)).await.unwrap()
    }
    async fn task(&self, request: &str) -> TaskRecord {
        self.mgr.query(TaskQuery::Requests(vec![request.into()])).await.unwrap().pop().unwrap()
    }
    async fn wait(&self, request: &str, status: TaskStatus) -> TaskRecord {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let t = self.task(request).await;
                if !matches!(t.status, TaskStatus::Running | TaskStatus::Pending) && self.mgr.health_stats_sync().active_workers == 0 {
                    assert_eq!(t.status, status, "{request}: {:?}", t.error);
                    return t;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }
}

// 1. One approved rule, two stories, three independent replicas.
async fn edit_child(d: &Device, child: &str, original: &StoryScriptData) {
    let copy = d.list(child).await.pop().unwrap();
    assert_eq!(copy.data.code, original.code);
    let mut changed = copy.data;
    changed.code = match changed.language {
        Stscript => "/incvar changed",
        Javascript => "function run(){return [{type:'set',key:'changed',value:1}]}",
    }
    .into();
    let edited = d.save(child, Some(copy.id), changed).await;
    assert!(!edited.approved);
    assert_eq!(d.list("s").await[0].data, *original);
    d.approve(&edited).await;
    d.day(child, 0, &s::new_id()).await;
    d.day(child, 1, &s::new_id()).await;
    assert_eq!(d.value(child, "scene", "credits").await, 1);
    assert_eq!(d.value(child, "scene", "changed").await, Value::Null);
    d.day(child, 2, &s::new_id()).await;
    assert_eq!(d.value(child, "scene", "changed").await, 1);
    assert_eq!(d.value("s", "scene", "changed").await, Value::Null);
}

#[tokio::test]
async fn scenario_1_story_phone_and_conflict_forks() {
    for language in LANGUAGES {
        let a = Device::new().await;
        a.create("other").await;
        let manual = a
            .install(rule(
                language,
                Manual,
                match language {
                    Stscript => "/incvar fired",
                    Javascript => "function run(){return [{type:'set',key:'fired',value:1}]}",
                },
            ))
            .await;
        let mut phone = event(&pair("dm", "y"), "Other phone");
        phone.story_id = "other".into();
        story_append_event_v1(a.state(), phone).await.unwrap();
        for room in ["scene", &pair("dm", "y")] {
            let outcome = a.manual("other", &manual.id, room).await;
            assert_eq!(outcome.unwrap_err().code, "SCRIPT_NOT_FOUND");
            assert_eq!(a.value("other", room, "fired").await, Value::Null);
        }
        assert!(a.list("other").await.is_empty());
        a.manual("s", &manual.id, "scene").await.unwrap();
        assert_eq!(a.value("s", "scene", "fired").await, 1);
        user_script_delete_v1(a.state(), dto(json!({"storyId":"s","scriptId":manual.id})))
            .await
            .unwrap();
        a.set("scene", "hp", json!(40)).await;
        let original = a.install(recovery(language)).await.data;
        a.day("s", 1, "paid").await;
        assert_eq!(a.value("s", "scene", "hp").await, 80);
        let b = Device::open(tempfile::tempdir().unwrap(), None).await;
        let c = Device::open(tempfile::tempdir().unwrap(), None).await;
        b.merge_from(&a).await;
        c.merge_from(&a).await;
        assert!(!b.list("s").await[0].approved);
        for (device, words) in [(&a, "first"), (&b, "second"), (&c, "third")] {
            story_append_event_v1(device.state(), event("scene", words)).await.unwrap();
        }
        assert_eq!(a.merge_from(&b).await.forks, 1);
        assert_eq!(a.merge_from(&c).await.forks, 1);
        c.merge_from(&a).await;
        b.merge_from(&a).await;
        for d in [&a, &b, &c] {
            assert_eq!(d.count("SELECT count(*) FROM story WHERE id LIKE 'syncfork-%'").await, 2);
        }
        let forks = story_list_v1(a.state(), false).await.unwrap();
        for child in forks.iter().filter(|s| s.id.starts_with("syncfork-")) {
            edit_child(&a, &child.id, &original).await;
        }
        let child = a.fork(None).await;
        edit_child(&a, &child, &original).await;
        assert_eq!(a.value("s", "scene", "credits").await, 1);
        for d in [a, b, c] {
            d.close().await;
        }
    }
}

// 3. Keep an uncapped counter alongside HP, so the cap cannot hide double payment.
#[tokio::test]
async fn scenario_3_daily_hp_receipts_restart_rollback_and_sync() {
    for language in LANGUAGES {
        let a = Device::new().await;
        a.set("scene", "hp", json!(40)).await;
        a.install(recovery(language)).await;
        a.install(rule(
            language,
            ClockChanged,
            match language {
                Stscript => "/incvar moves",
                Javascript => r#"function run(ctx){return [{type:"set",key:"moves",value:Number(ctx.vars.get("moves")??0)+1}]}"#,
            },
        ))
        .await;
        let b = Device::open(tempfile::tempdir().unwrap(), None).await;
        b.merge_from(&a).await;
        let jan4 = a.day("s", 3, "jump").await;
        assert_eq!(a.day("s", 3, "jump").await, jan4);
        assert_eq!(a.count("SELECT count(*) FROM clock_op_receipts").await, 1);
        assert_eq!(a.value("s", "scene", "hp").await, 100);
        assert_eq!(a.value("s", "scene", "credits").await, 3);
        assert_eq!(a.value("s", "scene", "moves").await, 1);
        let a = a.restart().await;
        assert_eq!(a.day("s", 3, "jump").await, jan4);
        story_update_v1(b.state(), dto(json!({"id":"s","title":"Remote title"}))).await.unwrap();
        a.merge_from(&b).await;
        b.merge_from(&a).await;
        for d in [&a, &b] {
            assert_eq!(d.count("SELECT clock_at FROM story WHERE id='s'").await, JAN1 + 3 * DAY);
            assert_eq!(d.value("s", "scene", "credits").await, 3);
        }
        for item in a.list("s").await {
            if !item.approved {
                a.approve(&item).await;
            }
        }
        for (offset, op) in [(0, "back"), (2, "again"), (0, "back2"), (2, "again2")] {
            a.day("s", offset, op).await;
        }
        assert_eq!(a.value("s", "scene", "credits").await, 3);
        assert_eq!(a.value("s", "scene", "moves").await, 5);
        let past = a.fork(Some(1)).await;
        assert_eq!(a.value(&past, "scene", "hp").await, 40);
        for item in a.list(&past).await {
            a.approve(&item).await;
        }
        a.day(&past, 1, "child").await;
        assert_eq!(a.value(&past, "scene", "hp").await, 80);
        assert_eq!(a.value(&past, "scene", "credits").await, 1);
        for _ in 0..2 {
            slash_execute_v1(
                a.state(),
                dto(json!({"storyId":"s","channel":"scene","input":"/clock +2h","clockOpId":"relative",
                "actorId":"a","speakerIds":["y"],"audienceIds":["a","y"]})),
            )
            .await
            .unwrap();
        }
        assert_eq!(a.count("SELECT clock_at FROM story WHERE id='s'").await, JAN1 + 2 * DAY + 7200000);
        assert_eq!(a.value("s", "scene", "moves").await, 6);
        a.close().await;
        b.close().await;
    }
}

// 2. A caught-up outsider would qualify under scene rules. Keep the owner in
// the projection so owner filtering cannot mask a missing source check.
fn check_caught_up(tx: &Tx<'_>, room: &str) -> s::Result<()> {
    use memory_core as m;
    let seq = s::append_event(
        tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            kind: "assistant".into(),
            channel: room.into(),
            actor_id: Some("y".into()),
            body: "private source".into(),
            audience_ids: vec!["a".into(), "y".into()],
            place: None,
            at_ms: None,
            meta_json: None,
        },
    )?
    .seq;
    let key = seq.to_string();
    m::upsert_short_term(
        tx,
        m::UpsertShortTermNoteInput {
            story_id: "s".into(),
            kind: "goal".into(),
            note_key: key.clone(),
            body: "note".into(),
            origin_seq: Some(seq),
            witness_ids: None,
            pinned: None,
        },
    )?;
    m::upsert_world_fact(
        tx,
        m::UpsertWorldFactInput {
            story_id: "s".into(),
            kind: "promise".into(),
            fact_key: key.clone(),
            title: "fact".into(),
            detail: String::new(),
            status: None,
            origin_seq: Some(seq),
            story_date: None,
            volatile: None,
            witness_ids: None,
        },
    )?;
    m::upsert_belief(
        tx,
        m::UpsertBeliefInput {
            story_id: "s".into(),
            owner_id: "y".into(),
            topic_key: key.clone(),
            value: "belief".into(),
            detail: String::new(),
            source_kind: "witnessed".into(),
            origin_fact_id: None,
            origin_seq: Some(seq),
            is_private: false,
        },
    )?;
    m::upsert_character_memory(
        tx,
        m::CharacterMemoryInput {
            story_id: "s".into(),
            owner_id: "y".into(),
            topic_key: key.clone(),
            summary: "memory".into(),
            emotion: String::new(),
            tension: String::new(),
            story_date: String::new(),
            origin_seq: Some(seq),
            is_private: false,
        },
    )?;
    m::append_episode(
        tx,
        m::SummaryInput {
            story_id: "s".into(),
            lineage_id: key,
            start_seq: seq,
            end_seq: seq,
            summary: "episode".into(),
            source_seqs: vec![seq],
            witness_ids: None,
        },
        "episode",
        "2026-01-01",
    )?;
    s::append_event(
        tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            kind: "caught_up".into(),
            channel: "scene".into(),
            actor_id: Some("m".into()),
            body: "caught up".into(),
            audience_ids: vec!["m".into(), "y".into()],
            place: None,
            at_ms: None,
            meta_json: Some(json!({"from":"y"}).to_string()),
        },
    )?;
    let outsider = ["m".into(), "y".into()];
    let insiders = ["a".into(), "y".into()];
    assert!(s::CaughtUp::load(tx, "s")?.all_know(&outsider, seq, &insiders));
    for check in [true, false] {
        for (audience, visible) in [(&insiders, true), (&outsider, false)] {
            let view = m::list_authorized_memories(tx, "s", &["y".into()], false, false, audience, check)?;
            assert_eq!(view.short_term_notes.iter().any(|n| n.origin_seq == seq), visible, "note {room}");
            assert_eq!(view.world_facts.iter().any(|n| n.origin_seq == seq), visible, "fact {room}");
            assert_eq!(view.character_memories.iter().any(|n| n.origin_seq == seq), visible, "memory {room}");
            assert_eq!(view.beliefs.iter().any(|n| n.origin_seq == seq), visible, "belief {room}");
            assert_eq!(view.episodes.iter().any(|n| n.end_seq == seq), visible, "episode {room}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn scenario_2_caught_up_cannot_open_any_non_scene_memory() {
    let d = Device::new().await;
    d.db.execute_write(|tx| {
        for room in [pair("dm", "y"), pair("letter", "y"), "feed".into()] {
            check_caught_up(tx, &room)?;
        }
        Ok(())
    })
    .await
    .unwrap();
    d.close().await;
}

#[tokio::test]
async fn private_attachments_and_illustrations_use_the_source_room() {
    let d = Device::new().await;
    let room = pair("dm", "y");
    let channel = room.clone();
    d.db.execute_write(move |tx| {
        let mut event = s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            channel,
            kind: "assistant".into(),
            audience_ids: vec!["a".into(), "y".into()],
            actor_id: Some("y".into()),
            body: "photo".into(),
            place: None,
            at_ms: None,
            meta_json: Some(json!({"attachments":["photo"]}).to_string()),
        };
        let source = s::append_event(tx, event.clone())?;
        event.kind = "illustration".into();
        event.channel = "notice:illustrations".into();
        event.actor_id = Some("a".into());
        event.audience_ids = vec!["a".into()];
        event.meta_json = Some(json!({"blobSha256":"drawing","afterSeq":source.seq.to_string()}).to_string());
        s::append_event(tx, event)?;
        Ok(())
    })
    .await
    .unwrap();
    let shots = story_pictures_v1(d.state(), "s".into(), None, 10, None).await.unwrap();
    let found: Vec<_> = shots.items.iter().map(|p| (p.sha256.as_str(), &p.channel)).collect();
    assert_eq!(found, [("drawing", &room), ("photo", &room)]);
    d.close().await;
}

#[tokio::test]
async fn private_blob_registration_and_grant_commit_together() {
    let d = Device::new().await;
    let input = |story: &str| BlobPutInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        mime_type: "image/png".into(),
        data_b64: "aGk=".into(),
        scope: Some(BlobScopeInputV1::StoryPublic { story_id: story.into() }),
    };
    let mut stale = input("s");
    stale.expected_visibility_epoch = Some(i64::MAX.to_string());
    assert_eq!(blob_put_v1(d.state(), stale).await.unwrap_err().code, "STALE_VISIBILITY_EPOCH");
    assert!(blob_put_v1(d.state(), input("missing")).await.is_err());
    assert_eq!(d.count("SELECT count(*) FROM sync_blobs").await, 0);

    // Fail after the insert, at the point where a second transaction would leak the image.
    d.sql("CREATE TRIGGER fail_grant BEFORE INSERT ON blob_visibility BEGIN SELECT RAISE(ABORT, 'grant failed'); END;")
        .await;
    assert!(blob_put_v1(d.state(), input("s")).await.is_err());
    assert_eq!(d.count("SELECT count(*) FROM sync_blobs").await, 0);
    assert!(blob_list_images_v1(d.state()).await.unwrap().is_empty());
    d.sql("DROP TRIGGER fail_grant").await;
    let first = blob_put_v1(d.state(), input("s")).await.unwrap();
    let mut duplicate = input("s");
    duplicate.mime_type = "image/webp".into();
    assert_eq!(blob_put_v1(d.state(), duplicate).await.unwrap(), first);
    assert_eq!(d.count("SELECT count(*) FROM sync_blobs").await, 1);
    assert!(blob_list_images_v1(d.state()).await.unwrap().is_empty());
    d.close().await;
}

#[tokio::test]
async fn scenario_2_room_persona_blobs_handoff_history_and_stale_writes() {
    let d = Device::new().await;
    let room = pair("dm", "y");
    let secret = story_append_event_v1(d.state(), event(&room, "violet-orchid")).await.unwrap();
    d.set(&room, "secret", json!(42)).await;
    assert_eq!(d.value("s", &room, "secret").await, 42);
    let ledger =
        d.db.execute_read(|tx| s::winner(tx, "s", s::latest_channel_seq(tx, "s", "notice:variables")?))
            .await
            .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&ledger.meta_json).unwrap()["varChannel"], room);
    assert_eq!(ledger.audience_ids, ["a", "y"]);
    let image = blob_put_v1(
        d.state(),
        BlobPutInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            mime_type: "image/png".into(),
            data_b64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=".into(),
            scope: Some(BlobScopeInputV1::Audience {
                story_id: "s".into(),
                channel: room.clone(),
                audience_ids: vec!["a".into(), "y".into()],
            }),
        },
    )
    .await
    .unwrap();
    let get = |channel: &str| {
        blob_get_v1(
            d.state(),
            BlobGetInputV1 {
                sha256: image.sha256.clone(),
                story_id: Some("s".into()),
                channel: Some(channel.into()),
            },
        )
    };
    assert!(get(&room).await.is_ok());
    assert!(blob_list_images_v1(d.state()).await.unwrap().is_empty());
    for other in ["scene", &pair("dm", "m"), &pair("letter", "y"), "feed"] {
        assert_eq!(d.value("s", other, "secret").await, Value::Null, "{other}");
        assert_eq!(get(other).await.unwrap_err().code, "BLOB_NOT_FOUND");
    }
    let script = d
        .install(rule(
            Javascript,
            Manual,
            r#"function run(ctx) {
        return [{type:"set",key:"seen",value:ctx.vars.get("secret") === 42 ? 2 : 1}]
    }"#,
        ))
        .await;
    d.manual("s", &script.id, "scene").await.unwrap();
    let runs = || user_script_list_runs_v1(d.state(), dto(json!({"storyId":"s","limit":1})));
    let public = runs().await.unwrap().pop().unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    d.manual("s", &script.id, &room).await.unwrap();
    assert_eq!(runs().await.unwrap()[0].channel, room);
    assert_eq!(d.value("s", &room, "seen").await, 2);
    assert_eq!(d.value("s", "scene", "seen").await, 1);
    let patch = json!({"later":[{"id":"1","story":"s","channel":room,"to":["y"],"body":"violet-orchid","at":1,"reply":true}]});
    let shown = story_update_v1(d.state(), dto(json!({"id":"s","metaPatchJson":patch.to_string()})))
        .await
        .unwrap();
    assert!(shown.meta_json.contains("violet-orchid"));
    let seq = secret.seq.parse::<i64>().unwrap();
    d.db.execute_write(move |tx| {
        let meta = json!({"handoffFromChannel":secret.channel,"handoffUpToSeq":seq,"handoffSourceSeqs":[seq]});
        s::append_event(
            tx,
            s::AppendEventInput {
                story_id: "s".into(),
                uid: None,
                channel: "scene".into(),
                kind: "transition".into(),
                actor_id: None,
                place: None,
                body: "meet".into(),
                audience_ids: vec!["a".into(), "b".into(), "y".into()],
                at_ms: None,
                meta_json: Some(meta.to_string()),
            },
        )?;
        assert_eq!(s::live_handoff(tx, "s", &["a".into()])?[0].body, "violet-orchid");
        Ok(())
    })
    .await
    .unwrap();
    let before = generate_preview_prompt_v1(d.state(), request("before")).await.unwrap();
    assert!(before.zone2_dynamic_summary.contains("violet-orchid"));
    let (epoch, generation) = d.fence().await;
    story_update_v1(d.state(), dto(json!({"id":"s","personaId":"b"}))).await.unwrap();
    let stories = story_list_v1(d.state(), false).await.unwrap();
    assert!(!stories[0].meta_json.contains("violet-orchid"));
    assert_eq!(runs().await.unwrap(), [public]);
    assert_eq!(d.value("s", &room, "secret").await, Value::Null);
    assert!(get(&room).await.is_err());
    d.db.execute_read(|tx| {
        assert!(s::live_handoff(tx, "s", &["b".into()])?.is_empty());
        assert!(s::scan_events_for_recall(tx, "s", &Default::default(), &[], &[], None, |b| b.contains("violet-orchid"))?.is_empty());
        assert!(!s::feed_audience(tx, "s")?.contains(&"a".into()));
        Ok(())
    })
    .await
    .unwrap();
    let mut spec = request("elsewhere");
    spec.user_actor_id = Some("b".into());
    spec.audience_ids = vec!["b".into(), "y".into()];
    let preview = generate_preview_prompt_v1(d.state(), spec).await.unwrap();
    assert!(!serde_json::to_string(&preview).unwrap().contains("violet-orchid"));
    let err = story_variables_set_v1(
        d.state(),
        "s".into(),
        vec![VariableValueV1 {
            key: "late".into(),
            value_json: "1".into(),
        }],
        None,
        None,
        Some(epoch),
        Some(generation),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, "STALE_VISIBILITY_EPOCH");
    assert_eq!(d.value("s", "scene", "late").await, Value::Null);
    story_update_v1(d.state(), dto(json!({"id":"s","personaId":"a"}))).await.unwrap();
    assert!(get(&room).await.is_ok());
    d.sql("UPDATE blob_visibility SET visibility_scope='legacy_restricted',scope_key='legacy',story_id=NULL,channel=NULL,audience_ids_json='[]'")
        .await;
    assert!(get(&room).await.is_err());
    assert!(blob_list_images_v1(d.state()).await.unwrap().is_empty());
    d.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_2_routine_settles_but_cannot_write_after_persona_switch() {
    let d = Device::new().await;
    let provider = Provider::attach(&d).await;
    let generate = routine_generate_v1(d.state(), "s".into(), "y".into(), "p".into(), None, None, None);
    let switch = async {
        let (mut socket, _) = provider.accept().await;
        story_update_v1(d.state(), dto(json!({"id":"s","personaId":"b"}))).await.unwrap();
        Provider::send(&mut socket, &[r#"[{"days":[1],"from":"09:00","to":"10:00","status":"busy"}]"#], true);
    };
    let (result, ()) = tokio::join!(generate, switch);
    assert_eq!(result.unwrap_err().code, "STALE_VISIBILITY_EPOCH");
    assert_eq!(d.count(BILLING).await, 1);
    assert_eq!(d.count("SELECT count(*) FROM character_routines").await, 0);
    d.close().await;
}

// 4. A controllable SSE provider. Accepting the connection is the barrier:
// admission, prompt construction and reservation have all happened.
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};
use GenerateActionModeV1 as Mode;

struct Provider(TcpListener);
impl Provider {
    async fn attach(d: &Device) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        d.db.execute_write(move |tx| {
            tx.execute("UPDATE provider_profiles SET provider_kind='openai',base_url=?", [url])?;
            Ok(())
        })
        .await
        .unwrap();
        Self(listener)
    }
    async fn accept(&self) -> (TcpStream, Vec<u8>) {
        let mut stream = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok((stream, _)) = self.0.accept() {
                    return stream;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("provider did not receive a request");
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut data = vec![];
        let mut buf = [0u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap();
            assert_ne!(n, 0);
            data.extend_from_slice(&buf[..n]);
            if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&data[..i]).to_lowercase();
                let len: usize = head.lines().find_map(|s| s.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                if data.len() >= i + 4 + len {
                    return (stream, data.split_off(i + 4));
                }
            }
        }
    }
    fn send(socket: &mut TcpStream, chunks: &[&str], done: bool) {
        let mut body = String::new();
        for chunk in chunks {
            let frame = json!({"choices":[{"delta":{"content":chunk}}],"usage":{"prompt_tokens":12,"completion_tokens":3}});
            body.push_str(&format!("data: {frame}\n\n"));
        }
        if done {
            body.push_str("data: [DONE]\n\n");
        }
        let len = body.len() + if done { 0 } else { 4096 };
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}").unwrap();
        socket.flush().unwrap();
    }
    async fn answer(&self, text: &str) {
        let (mut stream, _) = self.accept().await;
        Self::send(&mut stream, &[text], true)
    }
}
impl Device {
    async fn start(&self, id: &str) {
        generate_start_v1(self.state(), request(id)).await.unwrap();
    }
    async fn action(&self, id: &str, mode: Mode) {
        let mut spec = serde_json::to_value(request(id)).unwrap();
        spec["action"] = json!(mode);
        generate_action_v1(self.state(), dto(spec)).await.unwrap();
    }
    async fn first_reply(&self, provider: &Provider, text: &str) -> String {
        self.start("first").await;
        provider.answer(text).await;
        self.wait("first", TaskStatus::Completed).await;
        self.count("SELECT max(seq) FROM event WHERE kind='assistant'").await.to_string()
    }
    async fn partial(&self, provider: &Provider) -> TcpStream {
        self.start("stopped").await;
        let (mut socket, _) = provider.accept().await;
        Provider::send(&mut socket, &["Half a sentence"], false);
        tokio::time::timeout(Duration::from_secs(5), async {
            while self
                .count("SELECT count(*) FROM partial_reply_acceptances WHERE reply_text='Half a sentence'")
                .await
                == 0
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        socket
    }
    async fn keep(&self, id: &str) -> Result<AcceptPartialReplyResultV1, IpcErrorV1> {
        let (epoch, generation) = self.fence().await;
        accept_partial_reply_v1(self.state(), id.into(), epoch, generation).await
    }
    async fn drafts(&self) -> Vec<PendingDraftV1> {
        story_pending_drafts_v1(self.state(), "s".into(), "scene".into()).await.unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4a_paid_reply_rollover_regenerate_filtered_continuation_and_savepoint() {
    let d = Device::new().await;
    let provider = Provider::attach(&d).await;
    d.install(rule(Stscript, AfterReply, "/incvar replies")).await;
    let target = d.first_reply(&provider, "First answer.").await;
    assert_eq!(d.value("s", "scene", "replies").await, 1);
    for n in 0..24 {
        let mut input = event("scene", &format!("history {n}"));
        if n % 2 == 0 {
            input.kind = "user".into();
            input.actor_id = Some("a".into());
        }
        story_append_event_v1(d.state(), input).await.unwrap();
    }
    d.action(
        "regen",
        Mode::Regenerate {
            target_event_seq: target.clone(),
        },
    )
    .await;
    provider.answer("Prose <sm").await;
    d.wait("regen", TaskStatus::Completed).await;
    assert_eq!(d.count("SELECT count(*) FROM story_library_links WHERE zone1_cutoff_seq>0").await, 1);
    assert_eq!(story_list_swipes_v1(d.state(), "s".into(), target.clone()).await.unwrap().len(), 2);
    d.sql("CREATE TRIGGER reject_runs BEFORE INSERT ON user_script_runs BEGIN SELECT RAISE(ABORT,'effect write'); END")
        .await;
    d.action(
        "more",
        Mode::Continue {
            target_event_seq: target.clone(),
        },
    )
    .await;
    let (mut socket, _) = provider.accept().await;
    Provider::send(&mut socket, &["s to=\"y\"><think>private</think>", "secret</sms>. More."], true);
    d.wait("more", TaskStatus::Completed).await;
    let e = d.db.execute_read(move |tx| s::winner(tx, "s", target.parse().unwrap())).await.unwrap();
    assert!(
        e.body.contains("More.") && !e.body.contains("secret") && !e.body.contains("private") && !e.body.contains("<sm"),
        "{}",
        e.body
    );
    let meta: Value = serde_json::from_str(&e.meta_json).unwrap();
    assert_eq!(meta["continuationJournal"][1]["scriptEffects"], json!([]));
    assert_eq!(d.value("s", "scene", "replies").await, 1);
    d.sql("DROP TRIGGER reject_runs").await;
    let runs = d.count("SELECT count(*) FROM user_script_runs").await;
    d.start("paused").await;
    let (mut socket, _) = provider.accept().await;
    d.pause().await;
    Provider::send(&mut socket, &["Paid despite pause."], true);
    d.wait("paused", TaskStatus::Completed).await;
    assert_eq!(d.count("SELECT count(*) FROM event WHERE body='Paid despite pause.'").await, 1);
    assert_eq!(d.count("SELECT count(*) FROM held_drafts").await, 0);
    // Paused while the model was answering: no after_reply evaluation begins.
    assert_eq!(d.count("SELECT count(*) FROM user_script_runs").await, runs);
    assert_eq!(d.value("s", "scene", "replies").await, 1);
    assert_eq!(d.count(BILLING).await, 4);
    d.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4b_all_held_actions_use_the_paid_continuation() {
    use HeldDraftActionV1::*;
    for action in [CommitAnyway, SwitchToOriginalSwipeAndContinue, CommitAsNewReply, Discard] {
        let d = Device::new().await;
        let provider = Provider::attach(&d).await;
        let target = d.first_reply(&provider, "Base {{setvar::hp::1}}").await;
        d.install(rule(Stscript, AfterReply, "/setvar key=seen {{getvar::hp}}")).await;
        d.action(
            "held",
            Mode::Continue {
                target_event_seq: target.clone(),
            },
        )
        .await;
        let (mut socket, _) = provider.accept().await;
        let seq = target.parse().unwrap();
        match action {
            SwitchToOriginalSwipeAndContinue => {
                d.db.execute_write(move |tx| s::append_swipe(tx, &memory_core::MemoryMutationHook, "s", seq, "Other {{setvar::hp::7}}".into()).map(drop))
                    .await
                    .unwrap();
                assert_eq!(d.value("s", "scene", "hp").await, 7);
            }
            CommitAsNewReply => {
                story_mutate_event_v1(d.state(), dto(json!({"storyId":"s","seq":target,"mutation":{"op":"editBody","body":"Edited"}})))
                    .await
                    .unwrap();
            }
            _ => {
                story_append_event_v1(d.state(), event("scene", "Intervening message")).await.unwrap();
            }
        }
        Provider::send(&mut socket, &["More."], true);
        d.wait("held", TaskStatus::Completed).await;
        let draft = generate_list_held_drafts_v1(d.state(), "s".into(), false).await.unwrap().pop().unwrap();
        assert_eq!(draft.action_mode, HeldDraftModeV1::Continue);
        let resolve = |mode| generate_resolve_held_draft_v1(d.state(), draft.id.clone(), mode, None, None);
        if action == CommitAsNewReply {
            assert_eq!(resolve(CommitAnyway).await.unwrap_err().code, "SWIPE_CHANGED");
            assert_eq!(resolve(SwitchToOriginalSwipeAndContinue).await.unwrap_err().code, "ORIGINAL_SWIPE_MODIFIED");
        }
        let result = resolve(action).await.unwrap();
        match action {
            Discard => assert!(result.committed_event.is_none()),
            CommitAsNewReply => assert_ne!(result.committed_event.unwrap().seq, target),
            _ => {
                assert_eq!(result.committed_event.unwrap().body, "Base {{setvar::hp::1}} More.");
                assert_eq!(d.value("s", "scene", "seen").await, 1);
            }
        }
        assert!(generate_list_held_drafts_v1(d.state(), "s".into(), false).await.unwrap().is_empty());
        assert_eq!(d.count(BILLING).await, 2);
        d.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4c_keep_failed_cancelled_and_interrupted_after_restart() {
    for status in [TaskStatus::Failed, TaskStatus::Cancelled, TaskStatus::Interrupted] {
        let d = Device::new().await;
        let provider = Provider::attach(&d).await;
        d.install(rule(Javascript, AfterReply, "function run(){return [{type:'set',key:'kept',value:1}]}"))
            .await;
        let open = d.partial(&provider).await;
        let t = d.task("stopped").await;
        let attempt = t.attempts[0].id.clone();
        // With Interrupted, leave the socket open until shutdown fences the running attempt.
        let d = match status {
            TaskStatus::Interrupted => d.restart().await,
            TaskStatus::Cancelled => {
                task_cancel_v1(d.state(), t.id, t.version.to_string()).await.unwrap();
                d.wait("stopped", status).await;
                d.restart().await
            }
            _ => {
                drop(open);
                d.wait("stopped", status).await;
                d.restart().await
            }
        };
        assert_eq!(d.task("stopped").await.status, status);
        let eligible = story_eligible_partial_replies_v1(d.state(), "s".into(), "scene".into()).await.unwrap();
        assert_eq!(eligible[0].attempt_id, attempt);
        assert_eq!(d.keep(&attempt).await.unwrap().event.body, "Half a sentence");
        assert_eq!(d.value("s", "scene", "kept").await, 1);
        assert!(d.keep(&attempt).await.is_err());
        assert_eq!(d.count("SELECT count(*) FROM generation_group_claims WHERE status='accepted'").await, 1);
        d.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4c_same_story_and_persona_scbk_replace_invalidates_old_tasks() {
    let d = Device::new().await;
    let provider = Provider::attach(&d).await;
    d.action("old-draft", Mode::Ghostwrite { hint: None }).await;
    provider.answer("Old private draft").await;
    d.wait("old-draft", TaskStatus::Completed).await;
    drop(d.partial(&provider).await);
    let attempt = d.wait("stopped", TaskStatus::Failed).await.attempts[0].id.clone();
    assert_eq!(d.drafts().await[0].text, "Old private draft");
    assert_eq!(
        story_eligible_partial_replies_v1(d.state(), "s".into(), "scene".into()).await.unwrap()[0].attempt_id,
        attempt
    );
    assert!(serde_json::to_string(&task_snapshot_v1(d.state()).await.unwrap())
        .unwrap()
        .contains("Old private draft"));
    let files = tempfile::tempdir().unwrap();
    let path = files.path().join("same.scbackup").to_str().unwrap().to_owned();
    backup_export_v1(
        d.state(),
        BackupExportInputV1 {
            dest_path: path.clone(),
            passphrase: None,
        },
    )
    .await
    .unwrap();
    let before = d.fence().await;
    let restored = backup_restore_v1(
        d.state(),
        BackupRestoreInputV1 {
            source_path: path,
            passphrase: None,
            mode: BackupRestoreModeV1::Replace,
            confirm_replace: Some(true),
        },
    )
    .await
    .unwrap();
    assert_ne!(restored.restore_generation.unwrap(), before.1);
    assert!(d.drafts().await.is_empty());
    let d = d.restart().await;
    assert_eq!(d.count("SELECT count(*) FROM story WHERE id='s' AND persona_id='a'").await, 1);
    assert!(d.keep(&attempt).await.is_err());
    assert!(d.drafts().await.is_empty());
    assert!(story_eligible_partial_replies_v1(d.state(), "s".into(), "scene".into())
        .await
        .unwrap()
        .is_empty());
    let snapshot = task_snapshot_v1(d.state()).await.unwrap();
    let old = snapshot.tasks.iter().find(|t| t.request_id == "old-draft").unwrap();
    assert!(old.result_text.is_none());
    let shown = serde_json::to_string(&snapshot).unwrap();
    assert!(!shown.contains("Old private draft") && !shown.contains("Half a sentence"));
    d.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4_paid_ghostwrite_reaches_the_draft_box_once() {
    let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let marker = crashed.clone();
    let d = Device::seeded(Some(Arc::new(move |point| {
        if point == "after_generation_receipt" {
            marker.store(true, std::sync::atomic::Ordering::SeqCst);
            panic!("simulated finalizer crash")
        }
    })))
    .await;
    d.action("ghost", Mode::Ghostwrite { hint: None }).await;
    d.wait("ghost", TaskStatus::Completed).await;
    assert!(crashed.load(std::sync::atomic::Ordering::SeqCst));
    let d = d.restart().await;
    let drafts = d.drafts().await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].text, "The story continues.");
    let (epoch, generation) = d.fence().await;
    story_ack_draft_v1(d.state(), "ghost".into(), epoch, generation).await.unwrap();
    d.action("ghost", Mode::Ghostwrite { hint: None }).await;
    assert!(d.drafts().await.is_empty());
    assert_eq!(d.count(BILLING).await, 1);
    assert_eq!(d.count("SELECT count(*) FROM event").await, 0);
    d.close().await;
}

#[tokio::test]
async fn scenario_4_aside_settlement_is_atomic_and_replayable() {
    let input = || dto(json!({"storyId":"s","channel":"scene","profileId":"p","requestId":"aside","request":"name a boat","withStory":false}));
    let d = Device::new().await;
    let answer = aside_generate_v1(d.state(), input()).await.unwrap();
    let d = d.restart().await;
    assert_eq!(aside_generate_v1(d.state(), input()).await.unwrap(), answer);
    assert_eq!(d.count(BILLING).await, 1);
    assert_eq!(
        d.count("SELECT count(*) FROM utility_op_receipts WHERE status='completed' AND json_extract(result_json,'$')='The story continues.'")
            .await,
        1
    );
    d.close().await;

    // Force failure of the second write. With separate transactions the first
    // settlement would remain visible, and replay could bill the request twice.
    let d = Device::new().await;
    d.sql("CREATE TRIGGER fault BEFORE UPDATE OF status ON utility_op_receipts WHEN NEW.status='completed' BEGIN SELECT RAISE(ABORT,'receipt fault'); END")
        .await;
    assert!(aside_generate_v1(d.state(), input()).await.is_err());
    assert_eq!(d.count(BILLING).await, 0);
    assert_eq!(aside_generate_v1(d.state(), input()).await.unwrap_err().code, "REQUEST_IN_FLIGHT");
    assert_eq!(d.count("SELECT count(*) FROM budget_ledger").await, 1);
    d.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_4d_paid_proactive_delivery_survives_a_script_pause() {
    for pause in [false, true] {
        // Pause after evaluation, before the delivered event and effects commit.
        let evaluated = Arc::new(tokio::sync::Notify::new());
        let signal = evaluated.clone();
        let (release, wait) = std::sync::mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let d = Device::seeded(Some(Arc::new(move |point| {
            if pause && point == "before_proactive_finalize" {
                signal.notify_one();
                wait.lock().unwrap().recv_timeout(Duration::from_secs(15)).unwrap();
            }
        })))
        .await;
        let provider = Provider::attach(&d).await;
        d.sql("INSERT INTO proactive_policies VALUES('s',1,0,0,60000,100,5,1000,0)").await;
        d.install(rule(Stscript, AfterReply, "/incvar replies")).await;
        let result = schedule_evaluate_and_enqueue_v1(
            d.state(),
            EvaluateProactiveInputV1 {
                story_id: "s".into(),
                mode: ProactiveEvalModeV1::EvaluateProactive,
                channel: Some(pair("dm", "y")),
                actor_id: Some("y".into()),
                audience_ids: vec!["a".into(), "y".into()],
                profile_id: Some("p".into()),
                model_override: None,
                kind: None,
                now_real_ms: None,
                deterministic_roll_milli: None,
            },
        )
        .await
        .unwrap();
        let id = &result.submitted_tasks[0].task.request_id;
        provider.answer("Delivered").await;
        if pause {
            tokio::time::timeout(Duration::from_secs(10), evaluated.notified()).await.unwrap();
            d.pause().await;
            release.send(()).unwrap();
        }
        assert!(d.wait(id, TaskStatus::Completed).await.result_text.unwrap().contains("delivered"));
        assert_eq!(d.count("SELECT count(*) FROM event WHERE body='Delivered'").await, 1);
        assert_eq!(d.count("SELECT count(*) FROM proactive_job_receipts").await, 1);
        assert_eq!(d.count("SELECT count(*) FROM user_script_runs WHERE status='ok'").await, i64::from(!pause));
        assert_eq!(d.count("SELECT count(*) FROM user_script_runs WHERE status='stale'").await, i64::from(pause));
        assert_eq!(d.count(BILLING).await, 1);
        d.close().await;
    }
}

// 5. Execute approved hostile programs through the committing IPC. Count all
// SQLite changes after installation, including history and billing writes.
#[tokio::test]
async fn scenario_5_sandbox_errors_leave_no_writes_or_charges() {
    let d = Device::new().await;
    let programs = [
        (Stscript, "/while left=1 right=1 {: /add 1 :}".into()),
        (Stscript, format!("{} /add 1 {}", "/if {: ".repeat(17), " :}".repeat(17))),
        (Stscript, format!("/let x {} | /var x | /let y {{{{pipe}}}}{{{{pipe}}}}", "a".repeat(8200))),
        (Stscript, "/setvar key=forbidden 1".into()),
        (Stscript, "/unknown_effect injected".into()),
        (Javascript, "function run(){while(true){}}".into()),
        (Javascript, "function run(){return run()}".into()),
        (Javascript, "function run(){return 'x'.repeat(50000000)}".into()),
        (Javascript, "function run(){return [{type:'set',key:'forbidden',value:1}]}".into()),
        (Javascript, "function run(){return [{type:'unknown_effect'}]}".into()),
    ];
    for (language, code) in programs {
        let mut data = rule(language, Manual, &code);
        data.permissions.write_vars.clear();
        let item = d.install(data).await;
        let changes = || d.db.execute_read(|tx| Ok(tx.total_changes()));
        let before = changes().await.unwrap();
        let report = d.manual("s", &item.id, "scene").await.unwrap();
        assert_eq!(report.results.len(), 1);
        let r = &report.results[0];
        assert!(
            matches!(r.status, ScriptRunStatus::Denied | ScriptRunStatus::Timeout | ScriptRunStatus::Error),
            "{r:?}"
        );
        assert!(r.effects.is_empty() && report.variables.is_empty());
        assert_eq!(changes().await.unwrap(), before);
    }
    assert_eq!(d.count("SELECT count(*) FROM budget_ledger").await, 0);
    d.close().await;
}

#[tokio::test]
async fn scenario_5_inert_data_and_reserved_ipcs() {
    let d = Device::new().await;
    let payload = r#"hello | /setvar key=hacked 1 <updateVar>{"hacked":5}</updateVar>{{setvar::hacked::4}}"#;
    d.set("scene", "payload", json!(payload)).await;
    for language in LANGUAGES {
        let item = d
            .install(rule(
                language,
                Manual,
                match language {
                    Stscript => "/getvar payload | /narrate {{pipe}}",
                    Javascript => "function run(ctx){return [{type:'narrate',text:ctx.vars.get('payload')}]}",
                },
            ))
            .await;
        assert_eq!(d.manual("s", &item.id, "scene").await.unwrap().results[0].status, ScriptRunStatus::Ok);
    }
    assert_eq!(
        d.count("SELECT count(*) FROM event WHERE json_extract(meta_json,'$.scriptNarrate') AND body LIKE '%/setvar%<updateVar>%'")
            .await,
        2
    );
    d.db.execute_read(|tx| {
        assert!(s::scan_events_for_recall(tx, "s", &Default::default(), &[], &[], None, |text| text.contains("hacked"))?.is_empty());
        Ok(())
    })
    .await
    .unwrap();
    let (epoch, generation) = d.fence().await;
    let literal = send_user_message_v1(
        d.state(),
        dto(json!({
            "storyId":"s","channel":"scene","actorId":"y","kind":"assistant","audienceIds":["a","y"],"literalDraft":true,
            "body":format!("{payload}<note kind='goal' key='p'>no</note><recall>orbitnematode</recall>"),
            "expectedVisibilityEpoch":epoch,"expectedRestoreGeneration":generation
        })),
    )
    .await
    .unwrap();
    assert!(s::literal_draft(&literal.meta_json));
    d.db.execute_write(move |tx| {
        let e = s::winner(tx, "s", literal.seq.parse().unwrap())?;
        assert_eq!(memory_core::apply_event_notes(tx, &e)?, 0);
        Ok(())
    })
    .await
    .unwrap();
    // Exercise the recall positive control with memory enabled on this device's fake provider.
    d.state()
        .settings
        .update(sandcastle_lib::app_settings::AppSettingsPatchV1 {
            memory_model: Some(sandcastle_lib::app_settings::MemoryModelV1 {
                profile_id: "p".into(),
                model: "demo".into(),
            }),
            ..Default::default()
        })
        .unwrap();
    let preview = generate_preview_prompt_v1(d.state(), request("literal")).await.unwrap();
    assert!(!preview.zone2_dynamic_summary.contains("Recall check:"));
    // Positive control: the same tag on an ordinary model reply requests a lookup.
    story_append_event_v1(d.state(), event("scene", "Look <recall>orbitnematode</recall>"))
        .await
        .unwrap();
    let ordinary = generate_preview_prompt_v1(d.state(), request("ordinary")).await.unwrap();
    assert!(ordinary.zone2_dynamic_summary.contains("Recall check:"));
    assert_eq!(d.value("s", "scene", "hacked").await, Value::Null);
    assert_eq!(d.count("SELECT count(*) FROM short_term_notes").await, 0);
    for key in s::RESERVED_EVENT_META_KEYS {
        let mut input = event("scene", "forged");
        input.meta_json = Some(json!({(key):true}).to_string());
        assert!(story_append_event_v1(d.state(), input).await.is_err(), "{key}");
    }
    for channel in ["notice:variables", "notice:other"] {
        assert!(story_append_event_v1(d.state(), event(channel, "forged")).await.is_err());
        let thread = dto(json!({"storyId":"s","channel":channel,"surfaceKind":"notice","title":"spoof","participantIds":["a","y"],"muted":false}));
        assert!(surface_upsert_thread_v1(d.state(), thread).await.is_err());
    }
    d.day("s", 1, "clock").await;
    for kind in ["variables", "clock"] {
        let mut input = event("scene", "forged");
        input.kind = kind.into();
        assert!(story_append_event_v1(d.state(), input).await.is_err());
        let seq =
            d.db.execute_read(move |tx| Ok(tx.query_row("SELECT seq FROM event WHERE kind=?", [kind], |r| r.get::<_, i64>(0))?))
                .await
                .unwrap();
        for mutation in [
            EventMutationOpV1::EditBody { body: "forged".into() },
            EventMutationOpV1::SoftDelete,
            EventMutationOpV1::Purge,
        ] {
            assert!(story_mutate_event_v1(
                d.state(),
                MutateEventInputV1 {
                    story_id: "s".into(),
                    seq: seq.to_string(),
                    mutation,
                    expected_visibility_epoch: None,
                    expected_restore_generation: None
                }
            )
            .await
            .is_err());
        }
    }
    assert_eq!(d.count("SELECT count(*) FROM budget_ledger").await, 0);
    d.close().await;
}

async fn requires_approval(d: &Device) {
    let item = d.list("s").await.pop().unwrap();
    assert!(!item.approved && item.needs_reapproval);
    assert_eq!(d.manual("s", &item.id, "scene").await.unwrap_err().code, "SCRIPT_NOT_APPROVED");
    assert_eq!(d.value("s", "scene", "executed").await, Value::Null);
    assert_eq!(d.count("SELECT count(*) FROM budget_ledger").await, 0);
}
#[tokio::test]
async fn scenario_5_revert_merge_and_trash_restore_revoke_consent() {
    let d = Device::new().await;
    let original = d.install(rule(Stscript, Manual, "/incvar executed")).await;
    let mut changed = original.data.clone();
    changed.code = "/incvar changed".into();
    d.save("s", Some(original.id.clone()), changed.clone()).await;
    let reverted = d.save("s", Some(original.id.clone()), original.data).await;
    assert_eq!(reverted.current_sha256, original.current_sha256);
    requires_approval(&d).await;
    d.approve(&reverted).await;
    let remote = Device::open(tempfile::tempdir().unwrap(), None).await;
    remote.merge_from(&d).await;
    requires_approval(&remote).await;
    remote.save("s", Some(original.id), changed.clone()).await;
    d.merge_from(&remote).await;
    assert_eq!(d.list("s").await[0].data, changed);
    requires_approval(&d).await;
    d.approve(&d.list("s").await[0]).await;
    story_soft_delete_v1(d.state(), DeleteTargetKindV1::Story, vec!["s".into()], None, None)
        .await
        .unwrap();
    trash_restore_v1(d.state(), TrashEntityKindV1::Story, "s".into(), None, None).await.unwrap();
    requires_approval(&d).await;
    remote.close().await;
    d.close().await;
}

// 6. Compare the actual serialized provider request, including history, as
// well as the preview and the reusable prefix. Use fresh, identical stories.
async fn wire_prompt(language: Option<ScriptLanguage>) -> (String, Vec<u8>) {
    let d = Device::new().await;
    let provider = Provider::attach(&d).await;
    story_append_event_v1(d.state(), event("scene", "Chapter one.")).await.unwrap();
    let baseline = generate_preview_prompt_v1(d.state(), request("probe")).await.unwrap();
    if let Some(language) = language {
        d.install(rule(
            language,
            BeforeGenerate,
            match language {
                Stscript => "/prompt sentinel",
                Javascript => "function run(){return [{type:'prompt',text:'sentinel'}]}",
            },
        ))
        .await;
        let active = generate_preview_prompt_v1(d.state(), request("probe")).await.unwrap();
        assert!(active.zone2_dynamic_summary.contains("sentinel"));
        d.pause().await;
    }
    let actual = generate_preview_prompt_v1(d.state(), request("probe")).await.unwrap();
    assert_eq!(actual.prefix_hash, baseline.prefix_hash);
    assert_eq!(actual.zone1_system, baseline.zone1_system);
    assert_eq!(actual.zone2_dynamic_summary, baseline.zone2_dynamic_summary);
    d.start("probe").await;
    let (mut stream, bytes) = provider.accept().await;
    Provider::send(&mut stream, &["OK"], true);
    d.wait("probe", TaskStatus::Completed).await;
    assert_eq!(d.count("SELECT count(*) FROM user_script_runs").await, 0);
    d.close().await;
    (actual.prefix_hash, bytes)
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scenario_6_no_scripts_and_paused_scripts_are_byte_identical() {
    let (hash, bytes) = wire_prompt(None).await;
    for language in LANGUAGES {
        let (other_hash, other_bytes) = wire_prompt(Some(language)).await;
        assert_eq!(other_hash, hash);
        assert_eq!(String::from_utf8(other_bytes).unwrap(), std::str::from_utf8(&bytes).unwrap());
    }
}

#[path = "status_panel/bridge.rs"]
mod status_panel;
