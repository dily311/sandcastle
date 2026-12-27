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
