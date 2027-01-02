use super::phase4::{loopback, reply};
use super::*;
use crate::{ipc::HeldDraftActionV1 as Action, script_runtime::TargetEventBinding, variables};
use ipc::{stage12_contract::GenerateActionInputV1, GenerateActionModeV1 as Mode};
use script_core::{ScriptHook, ScriptLanguage, ScriptPermissions, StoryScriptData};
use serde_json::{json, Value};
use std::net::TcpListener;

pub(super) async fn add_script(store: &StoryStore, story: &'static str, hook: ScriptHook, code: &'static str, watch: &'static [&'static str]) {
    add_script_in(store, story, hook, ScriptLanguage::Stscript, code, watch).await;
}

async fn add_script_in(
    store: &StoryStore,
    story: &'static str,
    hook: ScriptHook,
    language: ScriptLanguage,
    code: &'static str,
    watch: &'static [&'static str],
) {
    store
        .db
        .execute_write(move |tx| {
            let data = StoryScriptData {
                schema_version: 1,
                logical_id: s::new_id(),
                language,
                code: code.into(),
                hooks: vec![hook],
                channels: vec!["*".into()],
                watch_vars: watch.iter().map(|k| k.to_string()).collect(),
                permissions: ScriptPermissions {
                    read_vars: vec!["*".into()],
                    write_vars: vec!["*".into()],
                    ..Default::default()
                },
            };
            let input = s::StoryScriptInput {
                id: None,
                name: "Test".into(),
                enabled: true,
                sort_order: 0,
                data,
            };
            let item = s::insert_initial_script(tx, story, input, s::new_id(), s::now_ms())?;
            s::set_script_approval(tx, story, &item.id, true, &item.current_sha256)
        })
        .await
        .unwrap();
}
fn var(tx: &Tx<'_>, story: &str, key: &str) -> Option<Value> {
    let replay = variables::replay_for_viewers(tx, story, &[], variables::VisibilityScope::SceneAll, None).unwrap();
    replay.state.get(key)
}
fn meta(tx: &Tx<'_>, seq: i64) -> Value {
    serde_json::from_str(&s::winner(tx, "s", seq).unwrap().meta_json).unwrap()
}
pub(super) async fn act(env: &Env, server: &TcpListener, id: &str, action: Mode, content: &str) -> TaskRecord {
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
    if !content.is_empty() {
        reply(server, 200, content).await;
    }
    env.wait(id).await
}
async fn first_reply(env: &Env, server: &TcpListener, content: &str) -> i64 {
    env.start("first").await;
    reply(server, 200, content).await;
    assert_eq!(env.wait("first").await.status, TaskStatus::Completed);
    env.count("SELECT max(seq) FROM event WHERE kind='assistant'").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn javascript_after_reply_restores_the_original_swipe_without_running_again() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    add_script_in(
        &env.store,
        "s",
        ScriptHook::AfterReply,
        ScriptLanguage::Javascript,
        r#"function run(ctx) {
            if (ctx.replyAddedText !== ctx.replyText || !ctx.causeSeq) throw Error();
            return [{type:"set",key:"last",value:ctx.replyText}];
        }"#,
        &[],
    )
    .await;
    let seq = first_reply(&env, &server, "Hello.").await;
    let regen = Mode::Regenerate {
        target_event_seq: seq.to_string(),
    };
    assert_eq!(act(&env, &server, "again", regen, "Again.").await.status, TaskStatus::Completed);
    let runs = env.store.db.execute_read(|tx| s::list_script_runs(tx, "s", None, 10)).await.unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert_eq!(
            run.status,
            script_core::ScriptRunStatus::Ok,
            "{} ms, {:?}",
            run.duration_ms,
            run.summary.error_code
        );
    }
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            assert_eq!(var(tx, "s", "last"), Some(json!("Again.")));
            s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(0))?;
            assert_eq!(var(tx, "s", "last"), Some(json!("Hello.")));
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='ok'").await, 2);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn reply_regenerate_and_continue_keep_their_effects_with_the_try() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/incvar replies", &[]).await;
    add_script(&env.store, "s", ScriptHook::VariablesChanged, "/incvar seen", &["replies"]).await;
    let seq = first_reply(&env, &server, "Hello.").await;
    let regen = || Mode::Regenerate {
        target_event_seq: seq.to_string(),
    };
    let more = || Mode::Continue {
        target_event_seq: seq.to_string(),
    };
    env.store
        .db
        .execute_read(move |tx| {
            let m = meta(tx, seq);
            let effects = m["scriptEffects"].as_array().unwrap();
            assert_eq!(effects.len(), 2);
            assert!(effects[0]["triggerKey"].as_str().unwrap().starts_with("reply:gen:"));
            assert!(effects[0]["triggerKey"].as_str().unwrap().ends_with(":swipe:0"));
            assert_eq!(effects[1]["hook"], "variables_changed");
            assert_eq!(var(tx, "s", "replies"), Some(json!(1)));
            assert_eq!(var(tx, "s", "seen"), Some(json!(1)));
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims WHERE status='committed'").await, 1);

    assert_eq!(act(&env, &server, "again", regen(), "Again.").await.status, TaskStatus::Completed);
    assert_eq!(act(&env, &server, "more", more(), "More.").await.status, TaskStatus::Completed);
    env.store
        .db
        .execute_read(move |tx| {
            let m = meta(tx, seq);
            assert!(m["otherScriptEffects"]["0"].is_array());
            let journal = m["continuationJournal"].as_array().unwrap();
            assert_eq!(journal.len(), 2);
            let swipe = journal[0]["scriptEffects"][0]["triggerKey"].as_str().unwrap();
            assert!(swipe.starts_with("reply:gen:") && swipe.ends_with(":swipe:1"), "{swipe}");
            let added = journal[1]["scriptEffects"][0]["triggerKey"].as_str().unwrap();
            assert!(added.starts_with("continue:") && added.contains(":swipe:1:rev:"), "{added}");
            let body = s::winner(tx, "s", seq)?.body;
            assert_eq!(journal[1]["bodyEndByte"], body.len());
            assert_eq!(body, "Again. More.");
            assert_eq!(var(tx, "s", "replies"), Some(json!(2)));
            Ok(())
        })
        .await
        .unwrap();
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| s::mutate_event(tx, hook.as_ref(), "s", seq, s::EventMutation::SelectSwipe(0)))
        .await
        .unwrap();
    env.store
        .db
        .execute_read(move |tx| {
            assert_eq!(var(tx, "s", "replies"), Some(json!(1)));
            assert!(meta(tx, seq)["otherContinuationJournal"]["1"].is_array());
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='ok'").await, 6);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_failing_effect_write_rolls_back_only_its_savepoint() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/incvar replies", &[]).await;
    let seq = first_reply(&env, &server, "Hello.").await;
    env.sql("CREATE TRIGGER reject_runs BEFORE INSERT ON user_script_runs BEGIN SELECT RAISE(ABORT,'fault'); END")
        .await;
    let more = Mode::Continue {
        target_event_seq: seq.to_string(),
    };
    assert_eq!(act(&env, &server, "more", more, "More.").await.status, TaskStatus::Completed);
    env.store
        .db
        .execute_read(move |tx| {
            let e = s::winner(tx, "s", seq)?;
            assert_eq!(e.body, "Hello. More.");
            let m = meta(tx, seq);
            let journal = m["continuationJournal"].as_array().unwrap();
            assert_eq!(journal.len(), 2);
            assert_eq!(journal[0]["scriptEffects"].as_array().unwrap().len(), 1);
            assert!(journal[1]["scriptEffects"].as_array().unwrap().is_empty());
            assert_eq!(var(tx, "s", "replies"), Some(json!(1)));
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM generation_receipts WHERE outcome_kind='committed'").await, 2);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 2);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn pausing_scripts_while_writing_keeps_the_paid_reply() {
    let (hook, signal, release) = super::pause("before_generation_finalize");
    let env = Env::new(Some(hook)).await;
    let server = loopback(&env).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/incvar replies", &[]).await;
    env.start("paused").await;
    reply(&server, 200, "Hello.").await;
    super::entered(&signal).await;
    env.store.db.execute_write(|tx| s::set_story_scripts_paused(tx, "s", true)).await.unwrap();
    release.send(()).unwrap();
    assert_eq!(env.wait("paused").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE uid LIKE 'gen:%'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM held_drafts").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='stale'").await, 1);
    assert_eq!(
        env.count("SELECT count(*) FROM event WHERE json_extract(meta_json,'$.scriptEffects') IS NOT NULL")
            .await,
        0
    );
    env.close().await;
}

fn ops(effects: &Value) -> Vec<Value> {
    effects
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| e["ops"].as_array().cloned().unwrap_or_default())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regeneration_reads_variables_before_the_replaced_try_and_rolls_over_without_holding() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/setvar key=last {{getvar::hp}}", &[]).await;
    let seq = first_reply(&env, &server, "Hi {{setvar::hp::5}}").await;
    env.store
        .db
        .execute_write(|tx| {
            for n in 0..24 {
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: "s".into(),
                        uid: None,
                        channel: "scene".into(),
                        kind: if n % 2 == 0 { "user" } else { "assistant" }.into(),
                        actor_id: Some("y".into()),
                        place: None,
                        body: format!("filler {n}"),
                        audience_ids: vec!["m".into(), "y".into()],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let t = act(
        &env,
        &server,
        "again",
        Mode::Regenerate {
            target_event_seq: seq.to_string(),
        },
        "Hey.",
    )
    .await;
    assert_eq!(t.status, TaskStatus::Completed, "{:?}", t.error);
    assert!(t.result_text.unwrap().contains("swipeAppended"));
    assert_eq!(env.count("SELECT count(*) FROM story_library_links WHERE zone1_cutoff_seq>0").await, 1);
    env.store
        .db
        .execute_read(move |tx| {
            let m = meta(tx, seq);
            let five = |op: &Value| op["value"] == json!(5) || op["value"] == json!("5");
            assert!(ops(&m["otherScriptEffects"]["0"]).iter().any(five), "{m}");
            assert!(!ops(&m["scriptEffects"]).iter().any(five), "{m}");
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM held_drafts").await, 0);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_widened_audience_or_a_literal_draft_may_not_be_redone() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let seq = first_reply(&env, &server, "Hello.").await;
    let spec = |id: &str, audience: Vec<String>, action: Mode| {
        let base = input(id);
        GenerateActionInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            request_id: base.request_id,
            story_id: base.story_id,
            channel: base.channel,
            profile_id: base.profile_id,
            model_override: None,
            speaker_ids: vec!["y".into()],
            audience_ids: audience,
            group_secret_filter: false,
            temperature_milli: None,
            thinking_level: None,
            narrator: None,
            retry_of_attempt_id: None,
            acknowledge_unresolved_dispatch: None,
            action,
        }
    };
    let narrow = spec(
        "narrow",
        vec!["y".into()],
        Mode::Regenerate {
            target_event_seq: seq.to_string(),
        },
    );
    assert_eq!(actions::admit_action(&env.store, &env.mgr, narrow).await.unwrap_err().code, "EVENT_NOT_FOUND");
    env.sql("UPDATE event SET meta_json='{\"literalDraft\":true}' WHERE kind='assistant'").await;
    let literal = spec(
        "literal",
        vec!["m".into(), "y".into()],
        Mode::Continue {
            target_event_seq: seq.to_string(),
        },
    );
    assert_eq!(actions::admit_action(&env.store, &env.mgr, literal).await.unwrap_err().code, "EVENT_NOT_FOUND");
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_paid_draft_survives_a_crash_and_reaches_only_its_persona() {
    let env = Env::new(Some(Arc::new(|point| {
        if point == "after_generation_receipt" {
            panic!("crash after settlement")
        }
    })))
    .await;
    let server = loopback(&env).await;
    env.sql(
        "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('a','A','persona',0,0),('b','B','persona',0,0);
         UPDATE story SET persona_id='a'",
    )
    .await;
    let t = act(&env, &server, "ghost", Mode::Ghostwrite { hint: None }, "Draft words").await;
    assert_eq!(t.status, TaskStatus::Completed);
    assert_eq!(
        env.count("SELECT count(*) FROM generation_receipts WHERE outcome_kind='draft' AND delivered_at IS NULL")
            .await,
        1
    );
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims WHERE status='committed'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM event").await, 0);
    let pending = |persona: &'static str| {
        env.store.db.execute_write(move |tx| {
            tx.execute("UPDATE story SET persona_id=?", [persona])?;
            ipc::phase2_commands::pending_drafts(tx, "s", "scene")
        })
    };
    let found = pending("a").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Draft words");
    assert!(pending("b").await.unwrap().is_empty());
    pending("a").await.unwrap();
    let fence = env.store.db.execute_read(s::VisibilityFence::capture).await.unwrap();
    env.sql("UPDATE story SET persona_id='b'").await;
    let ack = |request: &'static str| {
        env.store
            .db
            .execute_write(move |tx| ipc::phase2_commands::ack_draft(tx, request, s::VisibilityFence::capture(tx)?))
    };
    assert_eq!(ack("ghost").await.unwrap_err().code(), "DRAFT_NOT_FOUND");
    env.sql("UPDATE story SET persona_id='a'").await;
    let stale = env
        .store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE local_visibility_state SET visibility_epoch=visibility_epoch+1", [])?;
            ipc::phase2_commands::ack_draft(tx, "ghost", fence)
        })
        .await;
    assert!(stale.is_err());
    ack("ghost").await.unwrap();
    assert!(pending("a").await.unwrap().is_empty());
    let t = act(
        &env,
        &server,
        "ghost2",
        Mode::UtilityGen {
            prompt: "write".into(),
            raw: true,
        },
        "Raw words",
    )
    .await;
    assert_eq!(t.status, TaskStatus::Completed);
    assert_eq!(pending("a").await.unwrap().len(), 1);
    env.sql("UPDATE story_meta SET restore_generation=restore_generation+1").await;
    assert!(pending("a").await.unwrap().is_empty());
    env.close().await;
}

/// A reply event with one try, its binding, and a held continuation for it.
async fn held(
    env: &Env,
    mode: &'static str,
    content: &'static str,
    edit: impl FnOnce(&Tx<'_>, &dyn s::EventMutationHook) -> s::Result<()> + Send + 'static,
) -> String {
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let input = |uid: Option<&str>, kind: &str, body: &str| s::AppendEventInput {
                story_id: "s".into(),
                uid: uid.map(Into::into),
                channel: "scene".into(),
                kind: kind.into(),
                actor_id: Some("y".into()),
                place: None,
                body: body.into(),
                audience_ids: vec!["m".into(), "y".into()],
                at_ms: None,
                meta_json: None,
            };
            let seq = match s::latest_channel_seq(tx, "s", "scene")? {
                0 => s::append_event(tx, input(Some("base"), "assistant", "Base {{setvar::hp::1}}"))?.seq,
                n => n,
            };
            let (binding, _) = TargetEventBinding::capture(tx, "s", seq)?;
            edit(tx, hook.as_ref())?;
            let json = serde_json::to_string(&binding).unwrap();
            let mode = s::HeldMode {
                action_mode: mode,
                target_binding_json: Some(&json),
                consumed_prev_prefix_bytes: 0,
            };
            let draft = input(Some("gen:held"), "assistant", content);
            let id = s::insert_held_draft(tx, &s::new_id(), &draft, "channel_advanced", seq, seq, mode)?;
            tx.execute("INSERT INTO held_draft_memory_usages VALUES(?,0,'short_term_note','heldmem','held','')", [&id])?;
            s::claim_generation_group(tx, &id, "s", &id, &id, "held")?;
            s::insert_receipt(tx, &id, &id, &id, s::GenerationTarget::Held(&id), "{}")?;
            Ok(id)
        })
        .await
        .unwrap()
}
async fn resolve(env: &Env, id: &str, action: Action) -> s::Result<(s::HeldDraft, Option<s::EventRecord>)> {
    held::resolve(&env.store, id.into(), action, Default::default()).await
}

#[tokio::test]
async fn held_continuation_commits_once_and_merges_first_memories() {
    let env = Env::new(None).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/incvar replies", &[]).await;
    let id = held(&env, "continue", "More.", |tx, _| {
        tx.execute(
            "INSERT INTO memory_generation_usages VALUES('s',1,0,'short_term_note','original','first','')",
            [],
        )?;
        Ok(())
    })
    .await;
    let (draft, event) = resolve(&env, &id, Action::CommitAnyway).await.unwrap();
    assert_eq!(draft.status, "committed");
    let event = event.unwrap();
    assert_eq!(event.body, "Base {{setvar::hp::1}} More.");
    assert_eq!(
        resolve(&env, &id, Action::CommitAnyway).await.unwrap_err().code(),
        "HELD_DRAFT_ALREADY_RESOLVED"
    );
    env.store
        .db
        .execute_read(move |tx| {
            let used = memory_core::recall::used_for_event(tx, "s", 1)?;
            let ids: Vec<_> = used.iter().map(|r| (r.position, r.memory_id.as_str())).collect();
            assert_eq!(ids, [(0, "original"), (1, "heldmem")]);
            let m = meta(tx, 1);
            assert_eq!(m["continuationJournal"][1]["scriptEffects"][0]["hook"], "after_reply");
            assert_eq!(var(tx, "s", "replies"), Some(json!(1)));
            assert_eq!(var(tx, "s", "hp"), Some(json!(1)));
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM generation_receipts").await, 1);
    assert_eq!(
        env.count("SELECT count(*) FROM generation_receipts WHERE outcome_kind='committed' AND event_seq=1")
            .await,
        1
    );
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims WHERE status='committed'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.close().await;
}

#[tokio::test]
async fn a_changed_try_is_never_continued_silently() {
    let env = Env::new(None).await;
    let id = held(&env, "continue", "More.", |tx, hook| {
        s::mutate_event(tx, hook, "s", 1, s::EventMutation::EditBody("Edited".into()))?;
        Ok(())
    })
    .await;
    assert_eq!(resolve(&env, &id, Action::CommitAnyway).await.unwrap_err().code(), "SWIPE_CHANGED");
    assert_eq!(env.count("SELECT count(*) FROM held_drafts WHERE status='pending'").await, 1);
    assert_eq!(
        resolve(&env, &id, Action::SwitchToOriginalSwipeAndContinue).await.unwrap_err().code(),
        "ORIGINAL_SWIPE_MODIFIED"
    );
    let (_, event) = resolve(&env, &id, Action::CommitAsNewReply).await.unwrap();
    let event = event.unwrap();
    assert_eq!((event.seq, event.body.as_str()), (2, "More."));
    assert_eq!(env.count("SELECT count(*) FROM memory_generation_usages WHERE event_seq=2").await, 1);
    env.close().await;
}

#[tokio::test]
async fn switching_back_to_the_original_try_scores_scripts_against_it() {
    let env = Env::new(None).await;
    add_script(&env.store, "s", ScriptHook::AfterReply, "/setvar key=seen {{getvar::hp}}", &[]).await;
    let id = held(&env, "continue", "More.", |tx, hook| {
        s::append_swipe(tx, hook, "s", 1, "Other {{setvar::hp::7}}".into())?;
        Ok(())
    })
    .await;
    env.store
        .db
        .execute_read(|tx| {
            assert_eq!(var(tx, "s", "hp"), Some(json!(7)));
            Ok(())
        })
        .await
        .unwrap();
    let (_, event) = resolve(&env, &id, Action::SwitchToOriginalSwipeAndContinue).await.unwrap();
    assert_eq!(event.unwrap().body, "Base {{setvar::hp::1}} More.");
    env.store
        .db
        .execute_read(|tx| {
            assert_eq!(var(tx, "s", "hp"), Some(json!(1)));
            assert_eq!(var(tx, "s", "seen"), Some(json!(1)));
            assert_eq!(s::list_swipes(tx, "s", 1)?.iter().find(|w| w.is_active).unwrap().swipe_index, 0);
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='ok'").await, 1);
    env.close().await;
}

#[tokio::test]
async fn held_regeneration_adds_a_try_or_finds_its_target_gone() {
    let env = Env::new(None).await;
    let id = held(&env, "regenerate", "Again.", |_, _| Ok(())).await;
    let (_, event) = resolve(&env, &id, Action::CommitAnyway).await.unwrap();
    assert_eq!(event.unwrap().body, "Again.");
    assert_eq!(env.count("SELECT count(*) FROM event_swipes WHERE seq=1").await, 2);
    let gone = held(&env, "regenerate", "Third.", |tx, hook| {
        s::mutate_event(tx, hook, "s", 1, s::EventMutation::SoftDelete)?;
        Ok(())
    })
    .await;
    assert_eq!(resolve(&env, &gone, Action::CommitAnyway).await.unwrap_err().code(), "TARGET_UNAVAILABLE");
    assert_eq!(
        resolve(&env, &gone, Action::SwitchToOriginalSwipeAndContinue).await.unwrap_err().code(),
        "VALIDATION_ERROR"
    );
    let (draft, event) = resolve(&env, &gone, Action::Discard).await.unwrap();
    assert_eq!((draft.status.as_str(), event.is_none()), ("discarded", true));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_retry_writes_the_first_message_once_even_after_relocation() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("first").await;
    reply(&server, 200, "Hello.").await;
    assert_eq!(env.wait("first").await.status, TaskStatus::Completed);
    env.sql("UPDATE event SET uid='syncevt-moved',origin_uid='user:first' WHERE uid='user:first'")
        .await;
    let mut retry = input("retry");
    retry.user_message_request_id = Some("first".into());
    let prepared = prepare(&env.store, retry.clone()).await.unwrap();
    let sent = super::phase3::everything(&prepared.request.zones);
    assert_eq!(sent.matches("hello").count(), 1, "{sent}");
    admit(&env.store, &env.mgr, retry).await.unwrap();
    reply(&server, 200, "Again.").await;
    assert_eq!(env.wait("retry").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='user'").await, 1);
    env.close().await;
}

#[path = "generation_bridge_tests.rs"]
mod bridge;

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn android_reservation_holds_paid_replies_and_keeps_ghost_drafts() {
    use std::sync::atomic::Ordering;
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = Env::new(Some(hook)).await;
    let server = loopback(&env).await;
    let epoch = || env.store.pending_drafts_epoch.load(Ordering::SeqCst);
    release.send(()).unwrap();
    let seq = first_reply(&env, &server, "Original").await;
    entered(&signal).await;
    for (id, mode) in [
        (
            "continue",
            Some(Mode::Continue {
                target_event_seq: seq.to_string(),
            }),
        ),
        (
            "regen",
            Some(Mode::Regenerate {
                target_event_seq: seq.to_string(),
            }),
        ),
        ("ghost", Some(Mode::Ghostwrite { hint: None })),
        ("reply", None),
    ] {
        let before = epoch();
        let paid = env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await;
        let generate = async {
            if let Some(mode) = mode {
                act(&env, &server, id, mode, "Paid text").await
            } else {
                env.start(id).await;
                reply(&server, 200, "Paid text").await;
                env.wait(id).await
            }
        };
        let reserve = async {
            entered(&signal).await;
            let events = env.count("SELECT count(*) FROM event").await;
            let slot = env.store.begin_export().await.unwrap();
            let lease = env.store.reserve_android(slot, |_| Ok(())).await.unwrap();
            release.send(()).unwrap();
            (lease, events)
        };
        let (task, (lease, events)) = tokio::join!(generate, reserve);
        assert_eq!(task.status, TaskStatus::Completed, "{id} {:?}", task.error);
        assert_eq!(env.count("SELECT count(*) FROM event").await, events);
        assert_eq!(env.count("SELECT count(*) FROM event WHERE body='Original'").await, 1);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, paid + 1);
        assert!(epoch() > before);
        drop(lease);
        if id == "ghost" {
            let before = epoch();
            env.store
                .db
                .execute_write(|tx| ipc::phase2_commands::ack_draft(tx, "ghost", s::VisibilityFence::capture(tx)?))
                .await
                .unwrap();
            assert!(epoch() > before);
        }
    }
    assert_eq!(
        env.count("SELECT count(*) FROM held_drafts WHERE conflict_reason='epub_write_in_progress'")
            .await,
        3
    );
    env.close().await;
}
