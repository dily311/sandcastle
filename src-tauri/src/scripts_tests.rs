use crate::{ipc::*, story_store::StoryStore};
use script_core::{ScriptHook, ScriptLanguage, ScriptPermissions, ScriptRunStatus, StoryScriptData};
use serde_json::{json, Value};
use story_core::{self as s, StoryTransaction as Tx};

fn run(item: &UserScriptItemV1, room: &str, time: i64, key: &str) -> s::ScriptRun {
    s::ScriptRun {
        id: s::new_id(),
        script_id: item.id.clone(),
        logical_script_id: item.data.logical_id.clone(),
        script_version: i64::MAX,
        hook: ScriptHook::VariablesChanged,
        channel: room.into(),
        trigger_key: Some(key.into()),
        cause_seq: Some(i64::MAX),
        status: ScriptRunStatus::Ok,
        duration_ms: 10,
        summary: s::ScriptRunSummary {
            changed_keys: vec![key.into()],
            effect_count: if room == "scene" { 1 } else { 29 },
            ..Default::default()
        },
        created_at: time,
    }
}

fn history(tx: &Tx<'_>, room: Option<&str>, limit: u32) -> s::Result<Vec<UserScriptRunV1>> {
    UserScriptListRunsInputV1 {
        story_id: "s".into(),
        channel: room.map(Into::into),
        limit,
    }
    .execute(tx)
}

#[tokio::test]
async fn history_and_preview_authorize_before_selecting_the_latest_run() {
    with_stories(|tx| {
        let mut save = input();
        let item = save.clone().execute(tx)?;
        let private_only = input().execute(tx)?;
        let public = run(&item, "scene", 1, "hp");
        s::insert_script_run(tx, "s", &public, &[])?;
        let room = s::canonical_pair_channel("dm", "a", "y")?;
        let secret = run(&item, &room, 2, "gift");
        let audience = ["a".into(), "y".into()];
        s::insert_script_run(tx, "s", &secret, &audience)?;
        s::insert_script_run(tx, "s", &run(&private_only, &room, 3, "surprise"), &audience)?;
        assert_eq!(history(tx, Some(&room), 2)?.len(), 2);
        assert_eq!(history(tx, Some("scene"), 1)?[0].id, public.id);
        for other in [
            s::canonical_pair_channel("dm", "a", "m")?,
            s::canonical_pair_channel("letter", "a", "y")?,
            "feed".into(),
        ] {
            assert!(history(tx, Some(&other), 1)?.is_empty());
        }
        let before = list(tx, "s")?;
        let latest = before.scripts.iter().find(|v| v.id == item.id).unwrap().last_run.as_ref().unwrap();
        assert_eq!(latest.id, secret.id);
        assert!(latest.summary_json.contains("gift"));
        assert_eq!(latest.script_version, i64::MAX.to_string());
        assert_eq!(latest.cause_seq, Some(i64::MAX.to_string()));

        s::update_story(
            tx,
            s::UpdateStoryInput {
                id: "s".into(),
                title: None,
                persona_id: Some("b".into()),
                clear_persona: false,
                meta_json: None,
                meta_patch: None,
            },
        )?;
        assert!(history(tx, Some(&room), 50)?.is_empty());
        assert!(history(tx, None, 0)?.is_empty());
        let visible = history(tx, None, 1)?;
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, public.id);
        assert_eq!(history(tx, None, 200)?, visible);
        let after = list(tx, "s")?;
        for script in &after.scripts {
            if script.id == item.id {
                assert_eq!(script.last_run.as_ref(), visible.first());
            } else {
                assert!(script.last_run.is_none());
            }
        }
        save.script_id = Some(item.id.clone());
        assert_eq!(save.execute(tx)?.last_run.as_ref(), visible.first());
        let wire = json!([after, visible]).to_string();
        for hidden in ["gift", "surprise", &secret.id, &room, "effectCount\\\":29"] {
            assert!(!wire.contains(hidden), "{hidden}");
        }
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn retention_keeps_the_latest_two_hundred_per_story_even_on_timestamp_ties() {
    with_stories(|tx| {
        let item = input().execute(tx)?;
        let other = UserScriptUpsertInputV1 {
            story_id: "other".into(),
            ..input()
        }
        .execute(tx)?;
        s::insert_script_run(tx, "other", &run(&other, "scene", 0, "keep"), &[])?;
        for n in 0..202 {
            s::insert_script_run(tx, "s", &run(&item, "scene", 1, &n.to_string()), &[])?;
        }
        let rows = history(tx, None, 500)?;
        assert_eq!(rows.len(), 200);
        assert_eq!(rows[0].trigger_key.as_deref(), Some("201"));
        assert_eq!(rows[199].trigger_key.as_deref(), Some("2"));
        assert_eq!(s::list_script_runs(tx, "other", None, 10)?.len(), 1);
        Ok(())
    })
    .await;
}

/// Exercise the IPC input handlers against the fully migrated store in a write transaction.
async fn with_stories(test: impl FnOnce(&Tx<'_>) -> s::Result<()> + Send + 'static) {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(move |tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES
                ('a','A','persona',0,0),('b','B','persona',0,0),('y','Yuna','character',0,0),('m','Minji','character',0,0);
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at,meta_json) VALUES
                ('s','Story','a',0,0,0,'{\"keep\":42}'),('other','Other','a',0,0,0,'{}');",
            )?;
            for who in ["a", "y", "m"] {
                s::add_cast_member(tx, "s", who)?;
            }
            test(tx)
        })
        .await
        .unwrap();
}

fn input() -> UserScriptUpsertInputV1 {
    UserScriptUpsertInputV1 {
        story_id: "s".into(),
        script_id: None,
        name: "Daily".into(),
        enabled: true,
        sort_order: 1,
        data: StoryScriptData {
            schema_version: 1,
            logical_id: s::new_id(),
            language: ScriptLanguage::Stscript,
            code: "/echo A".into(),
            hooks: vec![ScriptHook::Manual],
            channels: vec!["*".into()],
            watch_vars: vec![],
            permissions: ScriptPermissions::default(),
        },
        expected_visibility_epoch: None,
        expected_restore_generation: None,
    }
}

fn list(tx: &Tx<'_>, story: &str) -> s::Result<UserScriptListV1> {
    UserScriptListInputV1 { story_id: story.into() }.execute(tx)
}

fn approval(item: &UserScriptItemV1) -> UserScriptSetApprovalInputV1 {
    UserScriptSetApprovalInputV1 {
        story_id: item.story_id.clone(),
        script_id: item.id.clone(),
        expected_sha256: item.current_sha256.clone(),
        approve: true,
        expected_visibility_epoch: None,
        expected_restore_generation: None,
    }
}

fn pause() -> UserScriptSetStoryPauseInputV1 {
    UserScriptSetStoryPauseInputV1 {
        story_id: "s".into(),
        paused: true,
        expected_visibility_epoch: None,
        expected_restore_generation: None,
    }
}

fn delete(item: &UserScriptItemV1) -> UserScriptDeleteInputV1 {
    UserScriptDeleteInputV1 {
        story_id: item.story_id.clone(),
        script_id: item.id.clone(),
        expected_visibility_epoch: None,
        expected_restore_generation: None,
    }
}

#[tokio::test]
async fn definitions_are_story_local_and_do_not_invalidate_prompt_cache() {
    with_stories(|tx| {
        let epoch = s::story(tx, "s")?.cache_epoch;
        let mut save = input();
        let item = save.clone().execute(tx)?;
        assert_eq!(s::story(tx, "s")?.cache_epoch, epoch);
        assert_eq!(list(tx, "s")?.scripts.as_slice(), std::slice::from_ref(&item));
        assert!(list(tx, "other")?.scripts.is_empty());
        assert!(s::library_list(tx, None, false)?.is_empty());
        assert_eq!(
            tx.query_row("SELECT kind FROM library_items WHERE id=?", [&item.id], |row| row.get::<_, String>(0))?,
            s::STORY_SCRIPT
        );
        assert!(!item.approved);
        approval(&item).execute(tx)?;
        assert_eq!(s::story(tx, "s")?.cache_epoch, epoch);
        save.script_id = Some(item.id.clone());
        save.enabled = false;
        save.sort_order = 3;
        save.name = "Renamed".into();
        let edited = save.clone().execute(tx)?;
        assert!(edited.approved && !edited.needs_reapproval);
        assert_eq!(edited.current_sha256, item.current_sha256);
        save.story_id = "other".into();
        assert!(save.execute(tx).is_err());
        assert!(UserScriptSetApprovalInputV1 {
            story_id: "other".into(),
            ..approval(&item)
        }
        .execute(tx)
        .is_err());
        assert!(UserScriptDeleteInputV1 {
            story_id: "other".into(),
            ..delete(&item)
        }
        .execute(tx)
        .is_err());
        pause().execute(tx)?;
        assert!(list(tx, "s")?.scripts_paused);
        assert!(!list(tx, "other")?.scripts_paused);
        let record = s::story(tx, "s")?;
        assert_eq!(record.cache_epoch, epoch);
        assert_eq!(
            serde_json::from_str::<Value>(&record.meta_json).unwrap(),
            json!({"keep":42,"scriptsPaused":true})
        );
        UserScriptSetStoryPauseInputV1 { paused: false, ..pause() }.execute(tx)?;
        assert!(!list(tx, "s")?.scripts_paused);
        delete(&item).execute(tx)?;
        assert_eq!(s::story(tx, "s")?.cache_epoch, epoch);
        assert!(list(tx, "s")?.scripts.is_empty());
        assert!(approval(&item).execute(tx).is_err());
        assert_eq!(tx.query_row("SELECT count(*) FROM user_script_approvals", [], |row| row.get::<_, i64>(0))?, 0);
        s::restore_trash(tx, "library_item", &item.id)?;
        assert!(!list(tx, "s")?.scripts[0].approved);
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn reverting_an_edit_does_not_resurrect_consent() {
    with_stories(|tx| {
        let mut save = input();
        let original = save.clone().execute(tx)?;
        save.script_id = Some(original.id.clone());
        approval(&original).execute(tx)?;
        assert!(list(tx, "s")?.scripts[0].approved);
        let mut changed = save.clone();
        changed.data.code = "/echo B".into();
        let edited = changed.execute(tx)?;
        assert!(!edited.approved);
        assert_eq!(approval(&original).execute(tx).unwrap_err().code(), "SCRIPT_HASH_MISMATCH");
        let reverted = save.execute(tx)?;
        assert_eq!(original.current_sha256, reverted.current_sha256);
        assert!(!reverted.approved && reverted.needs_reapproval);
        approval(&reverted).execute(tx)?;
        UserScriptSetApprovalInputV1 {
            approve: false,
            expected_sha256: edited.current_sha256,
            ..approval(&original)
        }
        .execute(tx)?;
        assert!(!list(tx, "s")?.scripts[0].approved);
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn invalid_or_stale_writes_leave_the_story_unchanged() {
    with_stories(|tx| {
        let mut save = input();
        let item = save.clone().execute(tx)?;
        save.script_id = Some(item.id.clone());
        let mut invalid = save.clone();
        invalid.data.logical_id = s::new_id();
        assert!(invalid.execute(tx).is_err());
        let mut invalid = save.clone();
        invalid.data.watch_vars.push("missing".into());
        assert!(invalid.execute(tx).is_err());
        let mut invalid = save.clone();
        invalid.data.channels = vec!["notice:*".into()];
        assert!(invalid.execute(tx).is_err());

        let epoch = Some(s::current_visibility_epoch(tx)?.to_string());
        s::bump_visibility_epoch(tx)?;
        save.expected_visibility_epoch = epoch.clone();
        save.data.code.clear();
        let stale = "STALE_VISIBILITY_EPOCH";
        assert_eq!(save.execute(tx).unwrap_err().code(), stale);
        assert_eq!(
            UserScriptSetApprovalInputV1 {
                expected_visibility_epoch: epoch.clone(),
                ..approval(&item)
            }
            .execute(tx)
            .unwrap_err()
            .code(),
            stale
        );
        assert_eq!(
            UserScriptDeleteInputV1 {
                expected_visibility_epoch: epoch.clone(),
                ..delete(&item)
            }
            .execute(tx)
            .unwrap_err()
            .code(),
            stale
        );
        assert_eq!(
            UserScriptSetStoryPauseInputV1 {
                expected_visibility_epoch: epoch,
                ..pause()
            }
            .execute(tx)
            .unwrap_err()
            .code(),
            stale
        );
        let generation = Some((s::current_restore_generation(tx)? + 1).to_string());
        assert_eq!(
            UserScriptSetStoryPauseInputV1 {
                expected_restore_generation: generation,
                ..pause()
            }
            .execute(tx)
            .unwrap_err()
            .code(),
            stale
        );
        assert_eq!(
            list(tx, "s")?,
            UserScriptListV1 {
                scripts_paused: false,
                scripts: vec![item]
            }
        );
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn scripts_preview_approval_realtime_commit_and_visibility() {
    use crate::script_runtime::{manual, test_run};
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let (item, call) = store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('a','A','persona',0,0),('y','Y','character',0,0);
        INSERT INTO story(id,title,persona_id,clock_driver,clock_at,clock_anchor_real_at,clock_paused,created_at,updated_at,meta_json)
        VALUES('s','Test','a','realtime',0,0,0,0,0,'{\"calendarOffsetMinutes\":540}');",
            )?;
            s::add_cast_member(tx, "s", "y")?;
            let mut edit = input();
            edit.data.code = "/setvar key=hp 4 | /incvar hp | /draft /echo {{pipe}} | /echo hello | /narrate {{setvar::hp::90}}".into();
            edit.data.permissions = ScriptPermissions {
                read_vars: vec!["hp".into()],
                write_vars: vec!["hp".into()],
                emit_notice: true,
                suggest_draft: true,
                emit_narrate: true,
                ..Default::default()
            };
            let item = edit.execute(tx)?;
            let fence = s::VisibilityFence::capture(tx)?;
            let call = UserScriptRunManualInputV1 {
                story_id: "s".into(),
                script_id: item.id.clone(),
                channel: "scene".into(),
                expected_visibility_epoch: fence.visibility_epoch.unwrap().to_string(),
                expected_restore_generation: fence.restore_generation.unwrap().to_string(),
            };
            Ok((item, call))
        })
        .await
        .unwrap();
    let changes = || {
        store
            .db
            .execute_read(|tx| Ok(tx.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0))?))
    };
    let before = changes().await.unwrap();
    let preview: UserScriptTestRunInputV1 =
        serde_json::from_value(json!({"storyId":"s","scriptId":item.id,"hook":"manual","vars":{"hp":2},"clockAtMs":"0","place":"pier","seed":"fixed"}))
            .unwrap();
    let r = test_run(&store, preview.clone()).await.unwrap();
    assert_eq!(r.variables[0].before, Some(json!(2)));
    assert_eq!(r.variables[0].after, Some(json!(5)));
    let mut prompt = item.data.clone();
    prompt.hooks = vec![ScriptHook::BeforeGenerate];
    prompt.permissions.inject_prompt = true;
    prompt.code = "/prompt {{date}} {{time}} {{place}} {{getvar::hp}}".into();
    let r = test_run(
        &store,
        UserScriptTestRunInputV1 {
            data: Some(prompt),
            hook: ScriptHook::BeforeGenerate,
            ..preview
        },
    )
    .await
    .unwrap();
    assert_eq!(r.prompt_preview, "1970-01-01 09:00 pier 2");
    assert!(r.estimated_tokens > 0);
    assert_eq!(changes().await.unwrap(), before);
    assert_eq!(manual(&store, call.clone()).await.unwrap_err().code(), "SCRIPT_NOT_APPROVED");
    store
        .db
        .execute_write(move |tx| {
            approval(&item).execute(tx)?;
            tx.execute_batch("CREATE TEMP TRIGGER fail_narrate BEFORE INSERT ON event WHEN new.kind='system' BEGIN SELECT RAISE(ABORT,'no'); END;")?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(manual(&store, call.clone()).await.is_err());
    store
        .db
        .execute_write(|tx| {
            assert!(history(tx, None, 10)?.is_empty());
            assert_eq!(s::tip_seq(tx, "s")?, 0);
            tx.execute_batch("DROP TRIGGER fail_narrate")?;
            Ok(())
        })
        .await
        .unwrap();
    let r = manual(&store, call.clone()).await.unwrap();
    assert!(matches!(&r.results[0].effects[2],script_core::ScriptEffect::Draft{text,literal:true} if text=="/echo 5"));
    store
        .db
        .execute_write(|tx| {
            let vars = s::winner(tx, "s", 1)?;
            assert_eq!(vars.channel, "notice:variables");
            assert!(vars.body.is_empty());
            assert!(s::is_script_narration(&s::winner(tx, "s", 2)?.meta_json));
            let replay = crate::variables::replay_for_viewers(tx, "s", &[], crate::variables::VisibilityScope::SceneAll, None)?;
            assert_eq!(replay.state.get("hp"), Some(json!(5)));
            assert!(replay.origins["hp"].tainted);
            assert_eq!(history(tx, None, 10)?.len(), 1);
            s::bump_visibility_epoch(tx)?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(manual(&store, call.clone()).await.unwrap_err().code(), "STALE_VISIBILITY_EPOCH");
    let dm = store
        .db
        .execute_write(move |tx| {
            let channel = s::canonical_pair_channel("dm", "a", "y")?;
            s::ensure_thread(tx, "s", &channel, &["a".into(), "y".into()])?;
            Ok(UserScriptRunManualInputV1 {
                channel,
                expected_visibility_epoch: s::current_visibility_epoch(tx)?.to_string(),
                ..call
            })
        })
        .await
        .unwrap();
    manual(&store, dm.clone()).await.unwrap();
    store
        .db
        .execute_read(move |tx| {
            let e = s::winner(tx, "s", 3)?;
            assert_eq!(s::origin_channel(&e), dm.channel);
            assert_eq!(e.audience_ids, ["a", "y"]);
            let m: Value = serde_json::from_str(&e.meta_json).unwrap();
            assert_eq!(m["varScope"], "audience");
            assert_eq!(s::winner(tx, "s", 4)?.audience_ids, e.audience_ids);
            let (scope, ids): (String, String) = tx.query_row(
                "SELECT visibility_scope,audience_ids_json FROM user_script_runs WHERE channel=?",
                [dm.channel],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_eq!(scope, "audience");
            assert_eq!(serde_json::from_str::<Value>(&ids).unwrap(), json!(["a", "y"]));
            let replay = crate::variables::replay_for_viewers(tx, "s", &[], crate::variables::VisibilityScope::SceneAll, None)?;
            assert_eq!(replay.origins["hp"].var_scope, "story_public");
            Ok(())
        })
        .await
        .unwrap();
}

#[path = "scripts_hooks_tests.rs"]
mod hooks;
