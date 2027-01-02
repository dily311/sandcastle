use super::*;

fn panel(id: &str, owner: Option<&str>, key: &str) -> s::LibraryInput {
    let data = json!({
        "variables":[{"key":key,"kind":"number","default":10,"maxStep":5,"aiWrite":true,"updateMode":"regex_bridge"}],
        "bridges":[{"id":"meter","findRegex":format!(r"{key}:(\d+)"),"captures":[{"groupIndex":1,"key":key}]}],
    });
    s::LibraryInput {
        id: Some(id.into()),
        kind: "status_panel".into(),
        name: id.into(),
        scope: if owner.is_some() { "character" } else { "global" }.into(),
        scope_id: owner.map(Into::into),
        enabled: true,
        sort_order: 0,
        data_json: data.to_string(),
        raw_json: None,
    }
}

async fn setup_bridge(hook: Option<FailpointHook>) -> (Env, TcpListener) {
    let env = Env::new(hook).await;
    let server = loopback(&env).await;
    env.store
        .db
        .execute_write(|tx| s::library_upsert(tx, panel("meter", None, "hp")))
        .await
        .unwrap();
    add_script(&env.store, "s", ScriptHook::AfterReply, "/setvar key=seen {{getvar::hp}}", &[]).await;
    (env, server)
}

fn assert_values(tx: &Tx<'_>, n: i32) -> s::Result<()> {
    let replay = variables::replay_for_viewers(tx, "s", &variables::panels(tx, "s")?, variables::VisibilityScope::SceneAll, None)?;
    assert_eq!(replay.state.get("hp"), Some(json!(n)));
    assert!(replay.origins["hp"].tainted);
    assert_eq!(tavern::text(&replay.state.get("seen").unwrap()), n.to_string());
    assert!(replay.steps.iter().all(|step| step.excerpt.is_none()));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn reply_swipe_continue_and_scripts_use_the_same_event_baseline() {
    let (env, server) = setup_bridge(None).await;
    let seq = first_reply(&env, &server, "Hello hp:11").await;
    env.store
        .db
        .execute_read(move |tx| {
            assert_eq!(s::winner(tx, "s", seq)?.body.trim(), "Hello");
            assert_eq!(meta(tx, seq)["bridgeEffects"][0]["value"], 11);
            assert_values(tx, 11)
        })
        .await
        .unwrap();
    let regen = Mode::Regenerate {
        target_event_seq: seq.to_string(),
    };
    assert_eq!(act(&env, &server, "regen", regen, "hp:14").await.status, TaskStatus::Completed);
    env.store
        .db
        .execute_read(move |tx| {
            assert_eq!(s::winner(tx, "s", seq)?.body, "hp:14");
            assert_eq!(meta(tx, seq)["otherBridgeEffects"]["0"][0]["value"], 11);
            assert_values(tx, 14)
        })
        .await
        .unwrap();
    let more = Mode::Continue {
        target_event_seq: seq.to_string(),
    };
    assert_eq!(act(&env, &server, "more", more, "Later hp:25").await.status, TaskStatus::Completed);
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let m = meta(tx, seq);
            let journal = &m["continuationJournal"];
            assert_eq!(journal[0]["bridgeEffects"][0]["value"], 14);
            assert_eq!(journal[1]["bridgeEffects"][0]["value"], 25);
            assert_values(tx, 15)?;
            s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(0))?;
            assert_values(tx, 11)?;
            s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(1))?;
            assert_values(tx, 15)
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn frozen_effects_move_from_held_drafts_without_matching_again() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let (env, server) = setup_bridge(Some(hook)).await;
    for (id, mode, action, n) in [
        ("reply", None, Action::CommitAnyway, 11),
        ("regen", Some(Mode::Regenerate { target_event_seq: "2".into() }), Action::CommitAnyway, 12),
        (
            "continue",
            Some(Mode::Continue { target_event_seq: "2".into() }),
            Action::SwitchToOriginalSwipeAndContinue,
            13,
        ),
        ("new", Some(Mode::Continue { target_event_seq: "2".into() }), Action::CommitAsNewReply, 14),
    ] {
        let content = format!("Text hp:{n}");
        let generate = async {
            if let Some(mode) = mode {
                act(&env, &server, id, mode, &content).await
            } else {
                env.start(id).await;
                reply(&server, 200, &content).await;
                env.wait(id).await
            }
        };
        let conflict = async {
            entered(&signal).await;
            if id == "continue" {
                let hook = env.store.hook.clone();
                env.store
                    .db
                    .execute_write(move |tx| s::mutate_event(tx, hook.as_ref(), "s", 2, s::EventMutation::SelectSwipe(0)))
                    .await
                    .unwrap();
            } else {
                env.sql("UPDATE story SET cache_epoch=cache_epoch+1").await;
            }
            release.send(()).unwrap();
        };
        let (task, ()) = tokio::join!(generate, conflict);
        assert_eq!(task.status, TaskStatus::Completed, "{id} {:?}", task.error);
        let draft = env.store.db.execute_read(|tx| s::list_held_drafts(tx, "s", false)).await.unwrap().remove(0);
        assert_eq!(draft.content.trim(), "Text");
        let draft_meta: Value = serde_json::from_str(&draft.meta_json).unwrap();
        assert_eq!(draft_meta["bridgeEffects"][0]["value"], n);
        let (_, event) = resolve(&env, &draft.id, action).await.unwrap();
        let event = event.unwrap();
        let m: Value = serde_json::from_str(&event.meta_json).unwrap();
        let slot = if id == "continue" { &m["continuationJournal"][1] } else { &m };
        assert_eq!(slot["bridgeEffects"], draft_meta["bridgeEffects"]);
        env.store.db.execute_read(move |tx| assert_values(tx, n)).await.unwrap();
    }
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 4);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn private_generation_uses_only_its_owners_and_drafts_skip_bridges() {
    let (env, server) = setup_bridge(None).await;
    env.sql(
        "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0);
        UPDATE story SET persona_id='me'; INSERT INTO story_cast VALUES('s','me',0),('s','y',0),('s','m',0);",
    )
    .await;
    env.store
        .db
        .execute_write(|tx| {
            s::library_upsert(tx, panel("one", Some("y"), "mana"))?;
            s::library_upsert(tx, panel("two", Some("m"), "secret"))?;
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = input("dm");
    spec.channel = s::canonical_pair_channel("dm", "me", "y").unwrap();
    spec.speaker_ids = vec!["y".into()];
    spec.audience_ids = vec!["y".into(), "me".into()];
    spec.user_actor_id = Some("me".into());
    admit(&env.store, &env.mgr, spec).await.unwrap();
    reply(&server, 200, "Hi hp:11 mana:12 secret:13").await;
    assert_eq!(env.wait("dm").await.status, TaskStatus::Completed);
    env.store
        .db
        .execute_read(|tx| {
            assert_eq!(s::winner(tx, "s", 2)?.body.trim(), "Hi   secret:13");
            assert_eq!(meta(tx, 2)["bridgeEffects"], json!([{"key":"hp","value":11},{"key":"mana","value":12}]));
            Ok(())
        })
        .await
        .unwrap();
    for (id, mode) in [
        ("ghost", Mode::Ghostwrite { hint: None }),
        (
            "utility",
            Mode::UtilityGen {
                prompt: "test".into(),
                raw: true,
            },
        ),
    ] {
        assert_eq!(act(&env, &server, id, mode, "Draft hp:13").await.status, TaskStatus::Completed);
    }
    let pending = env
        .store
        .db
        .execute_read(|tx| ipc::phase2_commands::pending_drafts(tx, "s", "scene"))
        .await
        .unwrap();
    assert_eq!(pending.len(), 2);
    assert!(pending.iter().all(|p| p.text == "Draft hp:13"));
    env.close().await;
}

#[tokio::test]
async fn oversized_held_metadata_rolls_back_resolution_and_swipe_changes() {
    let env = Env::new(None).await;
    let id = held(&env, "regenerate", "Replacement", |_, _| Ok(())).await;
    let draft_id = id.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let meta = json!({"bridgeEffects":[{"key":"hp","value":12}],"padding":"x".repeat(1024 * 1024)});
            tx.execute("UPDATE held_drafts SET meta_json=? WHERE id=?", (meta.to_string(), draft_id))?;
            Ok(())
        })
        .await
        .unwrap();
    for action in [Action::CommitAnyway, Action::CommitAsNewReply] {
        assert_eq!(resolve(&env, &id, action).await.unwrap_err().code(), s::INVALID.code());
    }
    assert_eq!(env.count("SELECT count(*) FROM held_drafts WHERE status='pending'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='Replacement'").await, 0);
    env.close().await;
}
