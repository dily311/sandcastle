use super::*;
use ipc::{EvaluateProactiveInputV1 as Eval, ProactiveEvalModeV1 as Mode};
use memory_core as m;
use s::{read_view as rv, schedule as q};

async fn setup(hook: Option<FailpointHook>) -> Env {
    seed(Env::new(hook).await).await
}
async fn seed(env: Env) -> Env {
    env.sql(
        "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0),('other','Other','character',0,0);
    UPDATE story SET persona_id='me';
    INSERT INTO story_cast VALUES('s','me',0),('s','y',0),('s','m',0);
    INSERT INTO proactive_policies VALUES('s',1,0,0,60000,100,5,1000,0);",
    )
    .await;
    env
}
fn channel(prefix: &str, p: &str) -> String {
    s::canonical_pair_channel(prefix, p, "me").unwrap()
}
fn pair_spec(id: &str) -> GenerateTaskSpecV1 {
    let mut x = input(id);
    x.speaker_ids = vec!["y".into()];
    x.audience_ids = vec!["y".into(), "me".into()];
    x.user_actor_id = Some("me".into());
    x
}
fn append(tx: &Tx<'_>, channel: &str, body: &str, people: &[&str], at: i64) -> s::Result<s::EventRecord> {
    let mut x = event(&pair_spec("append"), body.into(), None);
    x.actor_id = Some(people[0].into());
    x.channel = channel.into();
    x.audience_ids = people.iter().map(|p| p.to_string()).collect();
    x.at_ms = Some(at);
    x.kind = "assistant".into();
    s::append_event(tx, x)
}

#[tokio::test]
async fn canonical_pairs_reject_spoofing_before_registration_and_filter_history() {
    let env = setup(None).await;
    let dm = channel("dm", "y");
    assert_eq!(dm, s::canonical_pair_channel("dm", "me", "y").unwrap());
    assert_ne!(dm, channel("dm", "m"));
    assert_ne!(
        s::canonical_pair_channel("dm", "a\0b", "c").unwrap(),
        s::canonical_pair_channel("dm", "a", "b\0c").unwrap()
    );
    env.store
        .db
        .execute_write(|tx| {
            let dm = channel("dm", "y");
            assert!(matches!(append(tx, &dm, "bad", &["y", "other"], 0), Err(Domain("VALIDATION_ERROR"))));
            assert!(s::require_cast(tx, "s", "other").is_err());
            tx.execute(
                "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('s',1,'bad',0,0,?,'user','spoof')",
                [dm],
            )?;
            tx.execute_batch("INSERT INTO event_audience VALUES('s',1,'y'),('s',1,'me'),('s',1,'m')")?;
            Ok(())
        })
        .await
        .unwrap();
    let mut x = pair_spec("invalid");
    x.channel = dm;
    for actor in [true, false] {
        let mut bad = x.clone();
        if actor {
            bad.user_actor_id = Some("other".into())
        } else {
            bad.audience_ids.push("m".into())
        }
        assert_eq!(admit(&env.store, &env.mgr, bad.clone()).await.unwrap_err().code, "VALIDATION_ERROR");
        assert_eq!(preview_prompt(&env.store, bad).await.unwrap_err().code(), "VALIDATION_ERROR");
    }
    let prepared = prepare(&env.store, x).await.unwrap();
    assert!(!prepared.request.zones.zone2_messages.iter().any(|m| m.text.contains("spoof")));
    assert_eq!(env.count("SELECT count(*) FROM story_cast WHERE person_id='other'").await, 0);
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scene_dispatches_are_atomic_and_viewer_scoped() {
    #[derive(Default)]
    struct Progress(Mutex<Vec<String>>);
    impl task_core::TaskEventSink for Progress {
        fn emit(&self, event: task_core::TaskEvent) {
            if let task_core::TaskEvent::ProgressUpdated { progress, .. } = event {
                self.0.lock().unwrap().push(progress.cumulative_text);
            }
        }
    }
    let progress = Arc::new(Progress::default());
    let env = seed(Env::with_sink(None, progress.clone()).await).await;
    let server = phase4::loopback(&env).await;
    let mut spec = pair_spec("send");
    spec.audience_ids.push("m".into());
    admit(&env.store, &env.mgr, spec).await.unwrap();
    phase4::reply(
        &server,
        200,
        "start<sms to='me'>private</sms><letter to='me'>letter</letter><sms to='other'>outsider</sms>end",
    )
    .await;
    let t = env.wait("send").await;
    {
        let publications = progress.0.lock().unwrap();
        assert!(!publications.is_empty());
        assert!(publications.iter().all(|s| "startend".starts_with(s)));
    }
    assert_eq!(t.status, TaskStatus::Completed, "{:?}", t.error);
    env.store
        .db
        .execute_write(|tx| {
            assert_eq!(s::winner(tx, "s", 2)?.body, "startend");
            assert_eq!(s::winner(tx, "s", 3)?.audience_ids, ["me", "y"]);
            assert_eq!(s::winner(tx, "s", 4)?.channel, channel("letter", "y"));
            assert_eq!(s::tip_seq(tx, "s")?, 4);
            assert!(s::list_threads(tx, "s", "m")?.is_empty());
            s::Dispatch {
                sender: "m".into(),
                recipient: "me".into(),
                kind: "sms".into(),
                body: "second".into(),
            }
            .save(tx, "s", None, 0)?;
            assert_eq!(s::list_threads(tx, "s", "me")?.len(), 3);
            assert_eq!(s::list_threads(tx, "s", "m")?.len(), 1);
            rv::set_progress(tx, "s", "me", 3, 0)?;
            let thread = |viewer| {
                s::list_threads(tx, "s", viewer)
                    .unwrap()
                    .into_iter()
                    .find(|t| t.input.channel == channel("dm", "y"))
                    .unwrap()
            };
            assert_eq!(thread("me").unread, 0);
            assert_eq!(thread("y").unread, 1);
            let child = s::fork_story(tx, "s", Some(2), "fork")?;
            let fork = s::list_threads(tx, &child.id, "me")?;
            let cloned = fork.iter().find(|t| t.input.channel == channel("dm", "y")).unwrap();
            assert_ne!(cloned.input.id, thread("me").input.id);
            assert_eq!(cloned.last, 2);
            assert_eq!(cloned.unread, 0);
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 3, s::EventMutation::Purge)?;
            assert_eq!(thread("y").unread, 0);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn held_dispatches_transfer_revalidate_or_discard() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = setup(Some(hook)).await;
    let server = phase4::loopback(&env).await;
    for (id, commit, remove) in [("discard", false, false), ("commit", true, false), ("removed", true, true)] {
        admit(&env.store, &env.mgr, pair_spec(id)).await.unwrap();
        phase4::reply(&server, 200, "scene<sms to='m'>private</sms>").await;
        entered(&signal).await;
        env.sql("UPDATE story SET cache_epoch=cache_epoch+1").await;
        release.send(()).unwrap();
        assert_eq!(env.wait(id).await.status, TaskStatus::Completed);
        assert_eq!(env.count("SELECT count(*) FROM held_draft_dispatches").await, 1);
        if remove {
            env.sql("DELETE FROM story_cast WHERE person_id='m'").await;
        }
        env.store
            .db
            .execute_write(move |tx| {
                let draft = s::list_held_drafts(tx, "s", false)?.pop().unwrap();
                assert_eq!(draft.content, "scene");
                let before = s::tip_seq(tx, "s")?;
                s::resolve_held_draft(tx, &draft.id, commit)?;
                assert_eq!(s::tip_seq(tx, "s")? - before, i64::from(commit) + i64::from(commit && !remove));
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(env.count("SELECT count(*) FROM held_draft_dispatches").await, 0);
    }
    env.close().await
}

fn handoff(channel: String, confirm: bool) -> s::Handoff {
    s::Handoff {
        story_id: "s".into(),
        from: channel,
        speakers: vec!["y".into()],
        audience: vec!["y".into()],
        place: None,
        note: None,
        limit: 6,
        confirm,
    }
}
#[tokio::test]
async fn handoff_and_pinned_compressed_recall_enforce_destination_and_live_digest() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let hidden = s::canonical_pair_channel("dm", "y", "m")?;
            append(tx, &hidden, "HIDDEN", &["y", "m"], 0)?;
            let dm = channel("dm", "y");
            append(tx, &dm, "BRIDGED", &["y", "me"], 1)?;
            let before = tx.total_changes();
            assert!(s::handoff(tx, handoff(hidden.clone(), false))?.0.is_empty());
            assert_eq!(s::handoff(tx, handoff(dm, false))?.0.len(), 1);
            assert_eq!(tx.total_changes(), before);
            m::upsert_short_term(
                tx,
                m::UpsertShortTermNoteInput {
                    story_id: "s".into(),
                    note_key: "rule".into(),
                    kind: "rule".into(),
                    body: "HIDDEN".into(),
                    origin_seq: Some(1),
                    witness_ids: None,
                    pinned: Some(true),
                },
            )?;
            m::upsert_world_fact(
                tx,
                m::UpsertWorldFactInput {
                    story_id: "s".into(),
                    kind: "promise".into(),
                    fact_key: "promise".into(),
                    title: "HIDDEN".into(),
                    detail: "HIDDEN".into(),
                    status: None,
                    origin_seq: Some(1),
                    story_date: None,
                    volatile: None,
                    witness_ids: None,
                },
            )?;
            m::upsert_character_memory(
                tx,
                m::CharacterMemoryInput {
                    story_id: "s".into(),
                    owner_id: "y".into(),
                    topic_key: "secret".into(),
                    summary: "HIDDEN".into(),
                    origin_seq: Some(1),
                    ..Default::default()
                },
            )?;
            m::append_episode(
                tx,
                m::SummaryInput {
                    story_id: "s".into(),
                    lineage_id: "episode".into(),
                    start_seq: 1,
                    end_seq: 1,
                    summary: "HIDDEN".into(),
                    source_seqs: vec![1],
                    witness_ids: None,
                },
                "HIDDEN",
                "1970-01-01",
            )?;
            let plan = m::compress::plan(
                tx,
                m::compress::Scope {
                    story: "s".into(),
                    tier: 2,
                    start: 1,
                    end: 1,
                    channel: Some(hidden),
                },
            );
            // A room the persona as played now was never in is not summarized at all.
            assert_eq!(plan.err().map(|e| e.code()), Some("MEMORY_NOTHING_TO_COMPRESS"));
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = pair_spec("recap");
    spec.audience_ids.pop();
    let before = preview_prompt(&env.store, spec.clone()).await.unwrap();
    env.store
        .db
        .execute_write(|tx| {
            let transition = s::handoff(tx, handoff(channel("dm", "y"), true))?.2.unwrap();
            assert_eq!(transition.audience_ids, ["me", "y"]);
            assert!(!transition.body.contains("BRIDGED") && !transition.meta_json.contains("BRIDGED"));
            Ok(())
        })
        .await
        .unwrap();
    let scene = prepare(&env.store, pair_spec("author")).await.unwrap();
    assert!(scene.request.zones.dynamic_context.contains("HIDDEN"));
    for c in [channel("dm", "y"), channel("letter", "y")] {
        let mut x = pair_spec("dest");
        x.channel = c;
        let a = prepare(&env.store, x).await.unwrap();
        assert!(a.snapshot.recall.used_memories.is_empty());
        assert!(!a.request.zones.dynamic_context.contains("HIDDEN"));
    }
    let after = preview_prompt(&env.store, spec.clone()).await.unwrap();
    assert_eq!(before.prefix_hash, after.prefix_hash);
    assert!(after.zone2_dynamic_summary.contains("BRIDGED"));
    let snap = prepare(&env.store, spec.clone()).await.unwrap().snapshot;
    env.store
        .db
        .execute_write(move |tx| {
            let stage = s::EventMutation::EditMeta(r#"{"stage":{"expression":"joy"}}"#.into());
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 2, stage)?;
            assert_eq!(snap.conflict(tx, &Default::default())?.0, None);
            tx.execute("UPDATE event SET body='updated' WHERE seq=2", [])?;
            assert_eq!(snap.conflict(tx, &Default::default())?.0, Some("handoff_changed"));
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 2, s::EventMutation::Purge)?;
            assert!(s::search(tx, "s", "updated", &[], 10)?.is_empty());
            assert_eq!(rv::snapshot(tx, "s", "me")?.chapters.concat().len(), 1);
            Ok(())
        })
        .await
        .unwrap();
    assert!(!preview_prompt(&env.store, spec).await.unwrap().zone2_dynamic_summary.contains("updated"));
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.close().await
}

#[tokio::test]
async fn read_view_chapters_swipes_owner_and_branch_progress() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            s::set_era(tx, "s", "fantasy_scroll", "{}")?;
            append(tx, "scene", "abc", &["y", "me"], 0)?;
            append(tx, "notice:g", "note", &["me", "y"], 14_400_000)?;
            append(tx, "feed", "invisible", &["m"], 1)?;
            append(tx, "board:t", "board", &["me"], 86_400_001)?;
            append(tx, "call:g", "call", &["me", "y"], 86_400_000)?;
            let mut bridge = event(&pair_spec("x"), "next".into(), None);
            bridge.kind = "transition".into();
            bridge.at_ms = Some(86_400_002);
            s::append_event(tx, bridge)?;
            let a = |who: &str, seq, end| {
                rv::annotate(
                    tx,
                    rv::Annotation {
                        id: "a".into(),
                        story: "s".into(),
                        viewer: who.into(),
                        seq,
                        kind: "highlight".into(),
                        start: Some(0),
                        end: Some(end),
                        color: "blue".into(),
                        note: String::new(),
                        created: 0,
                        updated: 0,
                    },
                )
            };
            assert!(a("me", 3, 1).is_err());
            assert!(a("me", 1, 4).is_err());
            a("me", 1, 3)?;
            assert!(a("y", 1, 1).is_err());
            assert!(rv::set_progress(tx, "s", "me", 3, 0).is_err());
            rv::set_progress(tx, "s", "me", 6, 99)?;
            let view = rv::snapshot(tx, "s", "me")?;
            assert_eq!(view.chapters.len(), 4);
            assert_eq!(view.chapters[2][0].seq, 5);
            assert_eq!(view.progress.unwrap().chapter, 3);
            assert_eq!(rv::style(&view.era, "notice:g"), "fantasy_scroll_notice");
            assert!(rv::snapshot(tx, "s", "y")?.annotations.is_empty());
            let fork = s::fork_story(tx, "s", Some(3), "branch")?;
            let branch = rv::snapshot(tx, &fork.id, "me")?;
            assert_eq!(branch.progress.unwrap().seq, 2);
            assert_ne!(branch.annotations[0].id, "a");
            tx.execute_batch("INSERT INTO event_swipes VALUES('w','s',1,1,'different',0,0)")?;
            for op in [s::EventMutation::SelectSwipe(1), s::EventMutation::EditBody("changed".into())] {
                s::mutate_event(tx, &m::MemoryMutationHook, "s", 1, op)?;
                assert!(rv::snapshot(tx, "s", "me")?.annotations.is_empty());
                a("me", 1, 2)?;
            }
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 6, s::EventMutation::SoftDelete)?;
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 5, s::EventMutation::Purge)?;
            s::mutate_event(tx, &m::MemoryMutationHook, "s", 1, s::EventMutation::Purge)?;
            let p = rv::snapshot(tx, "s", "me")?.progress.unwrap();
            assert_eq!((p.seq, p.chapter), (4, 1));
            assert_eq!(rv::snapshot(tx, &fork.id, "me")?.annotations.len(), 1);
            assert!(!tx.prepare("SELECT 1 FROM read_annotations WHERE story_id='s'")?.exists([])?);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await
}

/// In Korea a chapter ended at nine in the morning instead of at midnight.
#[tokio::test]
async fn chapters_end_with_the_days_on_the_screens() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            for at in ["23T08:50", "23T09:10", "23T23:50", "24T00:10"] {
                append(tx, "scene", at, &["y", "me"], shown(&format!("2026-12-{at}:00")))?;
            }
            let read = rv::snapshot(tx, "s", "me")?.chapters;
            assert_eq!(read.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1, 1]);
            let (made, _) = s::auto_split_chapters(tx, &m::MemoryMutationHook, "s", &["me".into()], 6, 40)?;
            let titles: Vec<_> = made.into_iter().map(|c| c.title).collect();
            assert_eq!(titles, ["Chapter 1 — 2026-12-23", "Chapter 2 — 2026-12-24"]);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await
}

fn eval(mode: Mode) -> Eval {
    Eval {
        story_id: "s".into(),
        mode,
        channel: Some(channel("dm", "y")),
        actor_id: Some("y".into()),
        audience_ids: vec!["y".into(), "me".into()],
        profile_id: Some("p".into()),
        model_override: None,
        kind: None,
        now_real_ms: None,
        deterministic_roll_milli: None,
    }
}
async fn evaluate(env: &Env, mode: Mode) -> ipc::ProactiveEvalResultV1 {
    proactive::evaluate(&env.store, &env.mgr, eval(mode)).await.unwrap()
}
async fn send(env: &Env) -> String {
    evaluate(env, Mode::EvaluateProactive).await.submitted_tasks[0].task.request_id.clone()
}
#[tokio::test]
async fn conservative_routines_fork_policy_and_overrides() {
    let env = setup(None).await;
    let mut x = eval(Mode::EvaluateProactive);
    x.now_real_ms = Some("0".into());
    assert!(proactive::validate_overrides(&x, false).is_err());
    x.now_real_ms = None;
    x.deterministic_roll_milli = Some(0);
    assert!(proactive::validate_overrides(&x, false).is_err());
    let utc = |now| q::WallClock { now, utc_offset_ms: 0 };
    assert!(q::in_quiet_hours(utc(0), 1380, 420));
    assert!(!q::in_quiet_hours(utc(0), 0, 0));
    assert!(q::in_quiet_hours(utc(60000), 1, 2));
    evaluate(&env, Mode::BusyWake).await;
    env.store
        .db
        .execute_write(|tx| {
            let mut routines = vec![];
            for (id, status, scope) in [("a", "free", channel("dm", "y")), ("b", "sleep", "*".into()), ("c", "sleep", "*".into())] {
                let r = q::Routine {
                    id: id.into(),
                    precedence: id.into(),
                    status: status.into(),
                    scope,
                    mask: 8,
                    start: 0,
                    end: 60,
                    place: id.into(),
                    label: "".into(),
                };
                q::upsert_routine(tx, "s", "y", &r)?;
                routines.push(r);
            }
            let thursday = shown("2026-12-24T00:00:00");
            assert_eq!(q::evaluate_routine_at(&routines, thursday, &channel("dm", "y")).unwrap().id, "b");
            assert!(q::evaluate_routine_at(&routines, thursday + q::DAY, &channel("dm", "y")).is_none());
            tx.execute("UPDATE story SET clock_at=? WHERE id='s'", [thursday])?;
            append(tx, "scene", "hello", &["y"], 0)?;
            let child = s::fork_story(tx, "s", Some(1), "fork")?;
            assert!(q::list(tx, &child.id, true)?.is_empty());
            assert_eq!(
                tx.query_row(
                    "SELECT count(*) FROM character_routines WHERE story_id=? AND id<>precedence_key AND precedence_key=place",
                    [&child.id],
                    |r| r.get::<_, i64>(0)
                )?,
                3
            );
            assert!(tx.prepare("SELECT 1 FROM proactive_policies WHERE story_id=?")?.exists([&child.id])?);
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.routine_status, ipc::RoutineStatusV1::Sleep);
    env.close().await
}

#[tokio::test]
async fn concurrent_wakes_coalesce_and_dispatch_day_survives_midnight() {
    let env = setup(None).await;
    let (a, b) = tokio::join!(evaluate(&env, Mode::BusyWake), evaluate(&env, Mode::BusyWake));
    assert_eq!(a.scheduled_event.unwrap().id, b.scheduled_event.unwrap().id);
    assert_eq!(env.count("SELECT sum(nudge_count) FROM scheduled_events").await, 1);
    let day = Utc::now().timestamp_millis().div_euclid(q::DAY);
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE scheduled_events SET real_due_at_ms=?", [day * q::DAY - 120001])?;
            let claims = q::claim(tx, "s", day * q::DAY - 120000, None)?;
            assert_eq!(claims.len(), 1);
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(evaluate(&env, Mode::BusyWake).await.decision, "cooldown_active");
    let e = env.store.db.execute_read(|tx| Ok(q::dispatched(tx)?.pop().unwrap())).await.unwrap();
    let id = e.request();
    env.mgr
        .submit_custom(
            id.clone(),
            proactive::PROACTIVE_DELIVER.into(),
            "test".into(),
            1,
            serde_json::json!({"scheduled_event_id":e.id}).to_string(),
        )
        .await
        .unwrap();
    assert_eq!(env.wait(&id).await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='delivered' AND delivered_at_ms>=dispatched_at_ms AND dispatched_at_ms-claimed_at_ms>60000 AND quota_day_utc=dispatched_at_ms/86400000 AND quota_day_utc>claimed_at_ms/86400000").await,1);
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.decision, "cooldown_active");
    env.sql("UPDATE proactive_policies SET min_cooldown_ms=0,max_daily_proactive=1").await;
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.decision, "daily_cap");
    env.close().await
}

#[tokio::test]
async fn live_budget_skip_preparation_failure_and_rollover() {
    let env = setup(None).await;
    env.sql(
        "UPDATE budget_policy SET daily_limit_microusd=0;
         INSERT INTO budget_ledger(id,request_id,profile_id,call_kind,status,estimated_microusd,created_at)
         SELECT 'spent','spent',id,'main_generate','reserved',1,unixepoch()*1000 FROM provider_profiles LIMIT 1",
    )
    .await;
    let req = send(&env).await;
    assert_eq!(env.wait(&req).await.status, TaskStatus::Completed);
    assert_eq!(
        env.count("SELECT count(*) FROM proactive_job_receipts WHERE result_json LIKE '%BUDGET_EXCEEDED%'")
            .await,
        1
    );
    env.sql("UPDATE budget_policy SET daily_limit_microusd=NULL; DELETE FROM budget_ledger; UPDATE provider_profiles SET max_context_tokens=101")
        .await;
    let req = send(&env).await;
    assert_eq!(env.wait(&req).await.status, TaskStatus::Failed);
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='failed'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.sql("UPDATE provider_profiles SET max_context_tokens=100000").await;
    env.store
        .db
        .execute_write(|tx| {
            for n in 0..21 {
                append(tx, &channel("dm", "y"), "history", &["me", "y"], n)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let req = send(&env).await;
    let t = env.wait(&req).await;
    assert_eq!(t.status, TaskStatus::Completed, "{:?}", t.error);
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='delivered' AND delivered_event_seq=22")
            .await,
        1
    );
    assert_eq!(env.count("SELECT cache_epoch FROM story").await, 2);
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE call_kind='proactive_contact' AND status='settled'")
            .await,
        1
    );
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn queued_cancel_and_queue_full_never_strand_claims() {
    let (hook, signal, release) = pause("after_dispatch_auth_before_send");
    let env = setup(Some(hook)).await;
    env.start("blocking").await;
    entered(&signal).await;
    let queued = evaluate(&env, Mode::EvaluateProactive).await.submitted_tasks.remove(0).task;
    let mut x = eval(Mode::EvaluateProactive);
    x.channel = Some(channel("letter", "y"));
    x.kind = Some(ipc::ScheduledEventKindV1::LetterDelivery);
    assert_eq!(proactive::evaluate(&env.store, &env.mgr, x).await.unwrap_err().code, "TASK_QUEUE_FULL");
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='failed' AND trigger_reason='admission_failed'")
            .await,
        1
    );
    {
        let _guard = guard_transition(&env.store, &env.mgr, &queued.id).await.unwrap();
        let task_core::CancelOutcome::Cancelled { task, .. } = env.mgr.cancel(&queued.id, queued.version.parse().unwrap()).await.unwrap() else {
            panic!()
        };
        proactive::cancelled(&env.store, &task).await.unwrap();
    }
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='cancelled'").await, 1);
    release.send(()).unwrap();
    env.wait("blocking").await;
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn unrelated_request_collision_is_never_cancelled_or_promoted() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = setup(Some(hook)).await;
    let e = evaluate(&env, Mode::BusyWake).await.scheduled_event.unwrap();
    let key = format!("proactive:{}", e.id);
    let t = env.start(&key).await;
    entered(&signal).await;
    env.sql("UPDATE scheduled_events SET real_due_at_ms=0").await;
    assert_eq!(
        proactive::evaluate(&env.store, &env.mgr, eval(Mode::PollDue)).await.unwrap_err().code,
        "TASK_IDEMPOTENCY_CONFLICT"
    );
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='failed' AND trigger_reason='admission_failed'")
            .await,
        1
    );
    {
        let _lock = env.store.coordinator.lock(&key).await;
        let _guard = tokio::time::timeout(Duration::from_secs(1), guard_transition(&env.store, &env.mgr, &t.id))
            .await
            .unwrap()
            .unwrap();
        let held = env.store.coordinator.0.lock().unwrap()[&t.id].upgrade().unwrap();
        assert!(held.try_lock().is_err());
    }
    env.sql("UPDATE scheduled_events SET status='dispatched'").await;
    let cancelled = proactive::cancel(&env.store, &env.mgr, e.id).await.unwrap();
    assert_eq!(cancelled.reason, "admission_conflict");
    env.sql("UPDATE scheduled_events SET status='dispatched'").await;
    proactive::initialize(&env.mgr, &env.store).await.unwrap();
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='failed' AND trigger_reason='admission_interrupted'")
            .await,
        1
    );
    assert_eq!(env.mgr.snapshot().await.unwrap().tasks[0].status, TaskStatus::Running);
    release.send(()).unwrap();
    assert_eq!(env.wait(&key).await.status, TaskStatus::Completed);
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn proactive_snapshot_conflict_or_cancel_after_dispatch_never_appends() {
    for op in ["advance", "edit", "purge", "cancel"] {
        let (hook, signal, release) = pause("before_proactive_finalize");
        let env = setup(Some(hook)).await;
        env.store
            .db
            .execute_write(|tx| {
                append(tx, &channel("dm", "y"), "first", &["me", "y"], 0)?;
                Ok(())
            })
            .await
            .unwrap();
        let req = send(&env).await;
        entered(&signal).await;
        if op == "cancel" {
            let e = proactive::cancel(&env.store, &env.mgr, req[10..].into()).await.unwrap();
            assert_eq!(e.status, "cancelled");
        } else {
            env.store
                .db
                .execute_write(move |tx| {
                    match op {
                        "advance" => append(tx, &channel("dm", "y"), "second", &["me", "y"], 1)?,
                        "edit" => s::mutate_event(tx, &m::MemoryMutationHook, "s", 1, s::EventMutation::EditBody("edited".into()))?,
                        _ => s::mutate_event(tx, &m::MemoryMutationHook, "s", 1, s::EventMutation::Purge)?,
                    };
                    Ok(())
                })
                .await
                .unwrap();
        }
        release.send(()).unwrap();
        let t = env.wait(&req).await;
        assert_eq!(t.attempts.len(), 1);
        if op != "cancel" {
            assert_eq!(t.status, TaskStatus::Completed);
            assert!(t.result_text.unwrap().contains("skipped"));
            assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
        } else {
            assert_eq!(t.status, TaskStatus::Cancelled)
        }
        assert_eq!(env.count("SELECT count(*) FROM event WHERE uid LIKE 'gen:%'").await, 0);
        assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='dispatched'").await, 0);
        env.close().await;
    }
}

#[tokio::test]
async fn proactive_crash_before_submit_and_after_receipt_no_replay() {
    let env = setup(Some(Arc::new(|p| {
        if p == "after_proactive_receipt" {
            panic!("crash at finalization")
        }
    })))
    .await;
    let req = send(&env).await;
    assert_eq!(env.wait(&req).await.status, TaskStatus::Completed);
    env.sql("UPDATE proactive_policies SET min_cooldown_ms=0").await;
    evaluate(&env, Mode::BusyWake).await;
    env.store
        .db
        .execute_write(|tx| {
            assert_eq!(q::claim(tx, "s", i64::MAX, None)?.len(), 1);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
    let mgr = TaskManager::open_file_default(env.dir.path().join("tasks.db")).unwrap();
    let store = StoryStore::open_file(env.dir.path()).unwrap();
    initialize(&mgr, &store).await.unwrap();
    assert_eq!(mgr.snapshot().await.unwrap().tasks.len(), 1);
    store
        .db
        .execute_read(|tx| {
            assert!(tx
                .prepare("SELECT 1 FROM scheduled_events WHERE status='failed' AND trigger_reason='admission_interrupted'")?
                .exists([])?);
            assert_eq!(s::tip_seq(tx, "s")?, 1);
            Ok(())
        })
        .await
        .unwrap();
    mgr.shutdown(Duration::from_secs(3)).await;
    assert!(store.db.drain_and_close(Duration::from_secs(3)).await)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn proactive_429_is_never_retried() {
    let env = setup(None).await;
    let server = phase4::loopback(&env).await;
    let req = send(&env).await;
    phase4::reply(&server, 429, "busy").await;
    let task = env.wait(&req).await;
    assert_eq!(task.status, TaskStatus::Failed);
    assert_eq!(task.attempts.len(), 1);
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='failed'").await, 1);
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE status IN ('released','unresolved')").await,
        1
    );
    env.close().await
}

#[tokio::test]
async fn budget_exhaustion_is_receipted_without_another_reservation() {
    let env = setup(None).await;
    env.sql(
        "UPDATE budget_policy SET daily_limit_microusd=0;
        INSERT INTO budget_ledger(id,request_id,profile_id,call_kind,status,estimated_microusd,settled_microusd,created_at)
        VALUES('old','old','p','utility','settled',1,1,unixepoch()*1000)",
    )
    .await;
    let task = env.wait(&send(&env).await).await;
    assert_eq!(task.status, TaskStatus::Completed);
    assert!(task.result_text.unwrap().contains("BUDGET_EXCEEDED"));
    assert_eq!(task.attempts[0].dispatch_state, DispatchState::NotDispatched);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE call_kind='proactive_contact'").await, 0);
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='skipped' AND quota_day_utc IS NULL")
            .await,
        1
    );
    env.close().await
}

#[tokio::test]
async fn startup_promotes_receipt_even_beyond_recent_task_history() {
    let env = setup(None).await;
    env.sql("UPDATE provider_profiles SET max_context_tokens=101").await;
    let req = send(&env).await;
    let failed = env.wait(&req).await;
    assert_eq!(failed.status, TaskStatus::Failed);
    let task_id = failed.id.clone();
    env.store
        .db
        .execute_control_write(move |tx| {
            let mut e = q::list(tx, "s", true)?.pop().unwrap();
            e.task = Some(failed.id);
            tx.execute("UPDATE scheduled_events SET status='skipped',task_id=? WHERE id=?", (&e.task, &e.id))?;
            q::save_receipt(tx, &e, &failed.attempts[0].id, "{}")
        })
        .await
        .unwrap();
    env.close().await;
    let path = env.dir.path().join("tasks.db");
    // Offline fixture simulates many newer completions following a failed finalizer.
    s::rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<201)
         INSERT INTO tasks(id,request_id,task_type,scope_key,spec_version,spec_json,input_fingerprint,status,version,result_json,created_at,updated_at)
         SELECT i,i,'fake','',1,'{}','fp','completed',3,'{}',9000000000000+i,9000000000000+i FROM n;
         INSERT INTO task_attempts(id,task_id,attempt_no,status,dispatch_state,started_at,finished_at)
         SELECT id,id,1,'completed','confirmed',created_at,updated_at FROM tasks WHERE task_type='fake';",
        )
        .unwrap();
    let mgr = TaskManager::open_file_default(path.clone()).unwrap();
    assert!(!mgr.snapshot().await.unwrap().tasks.iter().any(|t| t.id == task_id));
    let store = StoryStore::open_file(env.dir.path()).unwrap();
    initialize(&mgr, &store).await.unwrap();
    mgr.shutdown(Duration::from_secs(3)).await;
    assert!(store.db.drain_and_close(Duration::from_secs(3)).await);
    let status: String = s::rusqlite::Connection::open(path)
        .unwrap()
        .query_row("SELECT status FROM tasks WHERE id=?", [task_id], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "completed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dispatch_failure_rolls_back_scene_thread_and_receipt() {
    let env = setup(None).await;
    env.sql("CREATE TRIGGER fail_link BEFORE INSERT ON event WHEN new.channel GLOB 'dm:*' BEGIN SELECT RAISE(ABORT,'test'); END;")
        .await;
    let server = phase4::loopback(&env).await;
    admit(&env.store, &env.mgr, pair_spec("rollback")).await.unwrap();
    phase4::reply(&server, 200, "scene<sms to='me'>secret</sms>").await;
    assert_eq!(env.wait("rollback").await.status, TaskStatus::Failed);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM story_threads").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM generation_receipts").await, 0);
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn mismatched_proactive_spec_is_not_the_scheduled_task() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let env = setup(Some(hook)).await;
    env.start("block").await;
    entered(&signal).await;
    let e = evaluate(&env, Mode::BusyWake).await.scheduled_event.unwrap();
    env.store
        .db
        .execute_write(|tx| {
            q::claim(tx, "s", i64::MAX, None)?;
            Ok(())
        })
        .await
        .unwrap();
    let t = env
        .mgr
        .submit_custom(
            format!("proactive:{}", e.id),
            proactive::PROACTIVE_DELIVER.into(),
            "test".into(),
            1,
            r#"{"scheduled_event_id":"different"}"#.into(),
        )
        .await
        .unwrap()
        .task;
    let cancelled = proactive::cancel(&env.store, &env.mgr, e.id).await.unwrap();
    assert_eq!(cancelled.reason, "admission_conflict");
    env.sql("UPDATE scheduled_events SET status='dispatched'").await;
    proactive::initialize(&env.mgr, &env.store).await.unwrap();
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE trigger_reason='admission_interrupted'")
            .await,
        1
    );
    assert!(matches!(
        env.mgr.cancel(&t.id, t.version).await.unwrap(),
        task_core::CancelOutcome::Cancelled { .. }
    ));
    release.send(()).unwrap();
    env.wait("block").await;
    env.close().await
}

#[tokio::test]
async fn registered_thread_membership_and_live_gate_revalidate_before_spending() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let row = s::upsert_thread(
                tx,
                s::ThreadInput {
                    id: None,
                    story_id: "s".into(),
                    kind: "board".into(),
                    channel: "board:town".into(),
                    title: "Town".into(),
                    participants: vec!["y".into(), "other".into()],
                    muted: false,
                },
            )?;
            s::require_cast(tx, "s", "other")?;
            assert_eq!(row.input.participants, ["other", "y"]);
            assert!(append(tx, "board:town", "bad", &["y", "me"], 0).is_err());
            append(tx, "board:town", "ok", &["y", "other"], 0)?;
            Ok(())
        })
        .await
        .unwrap();
    evaluate(&env, Mode::BusyWake).await;
    env.sql("UPDATE scheduled_events SET real_due_at_ms=0; UPDATE proactive_policies SET max_daily_proactive=0")
        .await;
    let poll = evaluate(&env, Mode::PollDue).await;
    let task = env.wait(&poll.submitted_tasks[0].task.request_id).await;
    assert_eq!(task.status, TaskStatus::Completed);
    assert!(task.result_text.unwrap().contains("daily_cap"));
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    assert!(evaluate(&env, Mode::PollDue).await.submitted_tasks.is_empty());
    env.close().await
}

#[tokio::test]
async fn deleting_skips_the_trash_only_while_the_option_is_on() {
    use crate::{app_settings::AppSettingsPatchV1, ipc::phase1_commands::delete};
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            append(tx, "scene", "secret", &["y", "me"], 0)?;
            tx.execute_batch("INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('b','B',0,0,0),('c','C',0,0,0)")?;
            Ok(())
        })
        .await
        .unwrap();
    let option = |on| AppSettingsPatchV1 {
        delete_permanently: Some(on),
        ..Default::default()
    };
    let trashed = "SELECT count(*) FROM story WHERE deleted_at IS NOT NULL AND NOT purged";

    assert!(!delete(&env.store, "story", &["c".into()], Default::default()).await.unwrap().1);
    assert_eq!(env.count(trashed).await, 1);

    env.store.settings.update(option(true)).unwrap();
    // One wrong pick still deletes nothing.
    assert!(delete(&env.store, "story", &["s".into(), "ghost".into()], Default::default()).await.is_err());
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='secret'").await, 1);
    assert!(delete(&env.store, "story", &["s".into(), "b".into()], Default::default()).await.unwrap().1);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='secret'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM story WHERE purged").await, 2);
    // What was already in the trash stays recoverable.
    assert_eq!(env.count(trashed).await, 1);
    env.close().await
}

#[tokio::test]
async fn stickers_are_offered_only_in_phone_rooms() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let pack = |name: &str, label: &str, owner: Option<&str>| s::LibraryInput {
                id: None,
                kind: "sticker_pack".into(),
                name: name.into(),
                scope: if owner.is_some() { "character" } else { "global" }.into(),
                scope_id: owner.map(Into::into),
                enabled: true,
                sort_order: 0,
                data_json: serde_json::json!({"stickers":[{"label":label,"description":"happy","blobSha256":"a".repeat(64)}]}).to_string(),
                raw_json: None,
            };
            s::library_upsert(tx, pack("Sea", "wave", None))?;
            s::library_upsert(tx, pack("Mine", "yuna", Some("y")))?;
            s::library_upsert(tx, pack("Other", "minji", Some("m")))?;
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = pair_spec("room");
    spec.channel = channel("dm", "y");
    let phone = preview_prompt(&env.store, spec.clone()).await.unwrap().zone1_system;
    assert!(phone.contains("Sea/wave — happy, Mine/yuna — happy"), "{phone}");
    assert!(!phone.contains("Other/minji"));
    spec.channel = "scene".into();
    assert!(!preview_prompt(&env.store, spec).await.unwrap().zone1_system.contains("Sea/wave"));
    env.close().await;
}

#[tokio::test]
async fn a_call_knows_the_texts_and_texts_know_the_call() {
    let env = setup(None).await;
    let (dm, call) = (channel("dm", "y"), channel("dm", "y").replace("dm:", "call:"));
    let rooms = (dm.clone(), call.clone(), channel("dm", "m"));
    env.store
        .db
        .execute_write(move |tx| {
            append(tx, &rooms.0, "see you at noon", &["me", "y"], 1)?;
            append(tx, &rooms.1, "I can hear the sea", &["me", "y"], 2)?;
            append(tx, &rooms.2, "only for minji", &["me", "m"], 3)?;
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = pair_spec("room");
    for (here, told) in [(&call, "(dm) Me: see you at noon"), (&dm, "(call) Me: I can hear the sea")] {
        spec.channel = here.clone();
        let prompt = serde_json::to_string(&preview_prompt(&env.store, spec.clone()).await.unwrap()).unwrap();
        assert!(prompt.contains(told), "{prompt}");
        assert!(!prompt.contains("only for minji"));
        assert_eq!(prompt.contains("This is a voice call"), here == &call);
        assert_eq!(prompt.contains("<transfer amount"), here == &dm);
    }
    env.close().await;
}

#[tokio::test]
async fn prompts_carry_current_values_instead_of_old_blocks() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let item = |kind: &str, data: serde_json::Value| s::LibraryInput {
                id: Some(kind.into()),
                kind: kind.into(),
                name: kind.into(),
                scope: "global".into(),
                scope_id: None,
                enabled: true,
                sort_order: 0,
                data_json: data.to_string(),
                raw_json: None,
            };
            let panel = serde_json::json!({"variables":[{"key":"hp","kind":"number","default":50,"aiWrite":true}]});
            s::library_upsert(tx, item("status_panel", panel))?;
            let preset =
                serde_json::json!({"prompts":[{"identifier":"a","content":"{{setvar::tone::calm}}Tone {{getvar::tone}}, hp {{getvar::hp}}, {{char}}."}]});
            s::library_upsert(tx, item("preset", preset))?;
            s::story_bind_library(tx, "s", Some("preset"), &[])?;
            append(tx, "scene", "ouch <updateVar>{\"add\":{\"hp\":-8}}</updateVar>", &["y", "me"], 0)?;
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = pair_spec("vars");
    spec.user_message_body = Some("rest {{setvar::hp::44}}".into());
    let zones = prepare(&env.store, spec).await.unwrap().request.zones;
    assert!(zones.fixed_system.contains("Tone calm, hp 42, Yuna."), "{}", zones.fixed_system);
    assert!(zones.dynamic_context.contains("- hp (number, writable): 42"));
    let messages: Vec<_> = zones.zone1_history.iter().chain(&zones.zone2_messages).map(|m| m.text.as_str()).collect();
    assert_eq!(messages.len(), 2);
    assert!(messages[0].ends_with(": ouch") && messages[1] == "rest ", "{messages:?}");
    // Values set while building a prompt are not story values.
    env.store
        .db
        .execute_read(|tx| {
            assert!(ipc::view(tx, "s", None, crate::variables::VisibilityScope::SceneAll)?
                .variables
                .iter()
                .all(|v| v.key != "tone"));
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn story_cards_reach_the_model_only_when_on() {
    let env = setup(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let card = |id: &str, owner: Option<&str>, tag: &str, about: &str| s::LibraryInput {
                id: Some(id.into()),
                kind: "story_card".into(),
                name: id.into(),
                scope: if owner.is_some() { "character" } else { "global" }.into(),
                scope_id: owner.map(Into::into),
                enabled: true,
                sort_order: 0,
                data_json: serde_json::json!({"tag":tag,"description":about,"attributes":[{"name":"name"}],"template":"<Box>{{name}}</Box>"}).to_string(),
                raw_json: None,
            };
            s::add_cast_member(tx, "s", "y")?;
            tx.execute(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('stranger','Stranger','character',0,0)",
                [],
            )?;
            s::library_upsert(tx, card("mine", Some("y"), "Item", "her own item"))?;
            s::library_upsert(tx, card("ticket", None, "Ticket", "a train ticket"))?;
            s::library_upsert(tx, card("other", Some("stranger"), "Spell", "not in this story"))?;
            append(tx, "scene", "here <Item name=\"Old key\">cold</Item><Choice>take it</Choice>", &["y", "me"], 0)?;
            Ok(())
        })
        .await
        .unwrap();
    let words = |zones: &p::PromptZones| {
        zones
            .zone1_history
            .iter()
            .chain(&zones.zone2_messages)
            .map(|m| m.text.clone())
            .collect::<Vec<_>>()
    };
    let spec = pair_spec("cards");
    let off = prepare(&env.store, spec.clone()).await.unwrap().request.zones;
    assert!(!off.fixed_system.contains("<Item"));
    assert!(words(&off)[0].ends_with(": here Item (name: Old key): cold"), "{:?}", words(&off));

    let patch = crate::app_settings::AppSettingsPatchV1 {
        story_cards: Some(true),
        ..Default::default()
    };
    env.store.settings.update(patch).unwrap();
    let on = prepare(&env.store, spec).await.unwrap().request.zones;
    for line in ["<Item name=\"…\" /> — her own item", "<Ticket name=\"…\" /> — a train ticket", "<Grid columns="] {
        assert!(on.fixed_system.contains(line), "{line}: {}", on.fixed_system);
    }
    // The built-in ones are only drawn.
    for never in ["Spell", "{{cards}}", "{{images}}", "<Letter to="] {
        assert!(!on.fixed_system.contains(never), "{never}");
    }
    assert!(on.fixed_system.contains("as person (labels): none"));
    assert!(words(&on)[0].contains("<Item name=\"Old key\">cold</Item>"));
    env.close().await;
}

/// Counts what is really sent, and compares it with what the budget was asked for.
fn assert_counted(prepared: &Prepared) {
    let counter = p::TokenCounter::new(&prepared.profile.provider_kind, &prepared.request.model);
    let z = &prepared.request.zones;
    let sent = z
        .zone2_messages
        .iter()
        .fold(counter.count(&z.dynamic_context) + 16, |n, m| n + m.tokens(counter));
    assert_eq!(sent, prepared.snapshot.diag.dynamic_tokens);
}
#[tokio::test]
async fn whatever_is_asked_for_is_counted_before_it_is_paid_for() {
    use ipc::{stage12_contract::GenerateActionInputV1, GenerateActionModeV1 as Mode};
    let env = setup(None).await;
    let long = "A very long wish. ".repeat(500);
    let last = env
        .store
        .db
        .execute_write(|tx| {
            append(tx, "scene", "what they said", &["me", "y"], 1)?;
            Ok(append(tx, "scene", &"the reply ".repeat(400), &["y", "me"], 2)?.seq.to_string())
        })
        .await
        .unwrap();
    let ask = |action| {
        let base = pair_spec("ask");
        GenerateActionInputV1 {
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
        }
    };
    let target_event_seq = last.clone();
    let gen = |raw| Mode::UtilityGen { prompt: long.clone(), raw };
    for action in [
        Mode::Regenerate {
            target_event_seq: last.clone(),
        },
        Mode::Continue { target_event_seq },
        Mode::Ghostwrite { hint: Some(long.clone()) },
        gen(false),
        gen(true),
    ] {
        let spec = ask(action);
        let direction = actions::direct(&env.store, &spec).await.unwrap();
        let prepared = prompt::prepare_directed(&env.store, actions::to_base_spec(&spec), direction).await.unwrap();
        assert_counted(&prepared);
        let sent = phase3::everything(&prepared.request.zones);
        match &spec.action {
            Mode::Regenerate { .. } => assert!(sent.contains("what they said") && !sent.contains("the reply the reply")),
            Mode::Continue { .. } => assert!(prepared.request.zones.zone2_messages.last().unwrap().text.contains("the reply the reply")),
            Mode::UtilityGen { raw: true, .. } => assert!(!sent.contains("what they said")),
            _ => assert!(sent.contains("what they said") && sent.contains("A very long wish.")),
        }
        assert!(!sent.contains("Continue the story."));
    }

    // The words that come with the app are sent too, and longer ones cost more.
    let mut costs = vec![];
    for text in [None, Some(long)] {
        let prompts = crate::app_settings::UtilityPromptsPatchV1 {
            proactive_dm: text.clone(),
            ..Default::default()
        };
        let patch = crate::app_settings::AppSettingsPatchV1 {
            utility_prompts: Some(prompts),
            ..Default::default()
        };
        let now = env.store.settings.update(patch).unwrap().utility_prompts.proactive_dm;
        let direction = proactive::direction(&env.store, "s", "proactive_dm").await.unwrap();
        let mut spec = pair_spec("first");
        (spec.user_message_body, spec.user_actor_id) = (None, None);
        let prepared = prompt::prepare_directed(&env.store, spec, direction).await.unwrap();
        assert_counted(&prepared);
        assert_eq!(prepared.request.zones.zone2_messages.last().unwrap().text, now.trim());
        costs.push(prepared.snapshot.diag.dynamic_tokens);
    }
    assert!(costs[1] > costs[0] + 1000);
    assert!(proactive::direction(&env.store, "s", "delayed_reply").await.unwrap().input.is_none());
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn first_messages_wait_out_a_lost_connection() {
    let env = setup(None).await;
    // The address is real, but nobody listens there any more.
    drop(phase4::loopback(&env).await);
    for _ in 0..4 {
        let req = send(&env).await;
        assert_eq!(env.wait(&req).await.status, TaskStatus::Completed);
    }
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events WHERE status='skipped' AND trigger_reason='offline'")
            .await,
        4
    );
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status!='released'").await, 0);
    let server = phase4::loopback(&env).await;
    let req = send(&env).await;
    phase4::reply(&server, 200, "hi").await;
    assert_eq!(env.wait(&req).await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE status='delivered'").await, 1);
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn failed_first_messages_count_and_stop_after_three_in_a_row() {
    let env = setup(None).await;
    let server = phase4::loopback(&env).await;
    let fail = || async {
        let req = send(&env).await;
        phase4::reply(&server, 500, "broken").await;
        assert_eq!(env.wait(&req).await.status, TaskStatus::Failed);
    };
    fail().await;
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.decision, "cooldown_active");
    env.sql("UPDATE proactive_policies SET min_cooldown_ms=0,max_daily_proactive=1").await;
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.decision, "daily_cap");
    env.sql("UPDATE proactive_policies SET max_daily_proactive=100").await;
    fail().await;
    fail().await;
    let stopped = || async { env.store.db.execute_read(|tx| q::failing(tx, "s")).await.unwrap() };
    assert!(stopped().await);
    assert_eq!(evaluate(&env, Mode::EvaluateProactive).await.decision, "failing");
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events").await, 3);

    // Turning it on again gives it another chance.
    env.store
        .db
        .execute_write(|tx| {
            let (policy, _) = q::policy(tx, "s")?;
            q::set_policy(tx, "s", &policy)
        })
        .await
        .unwrap();
    assert!(!stopped().await);
    let req = send(&env).await;
    phase4::reply(&server, 200, "hi").await;
    assert_eq!(env.wait(&req).await.status, TaskStatus::Completed);
    env.close().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn proactive_reply_effects_follow_delivery_and_never_cost_it() {
    use script_core::ScriptHook;
    for op in ["deliver", "pause", "advance"] {
        let (hook, signal, release) = pause("before_proactive_finalize");
        let env = setup(Some(hook)).await;
        super::scripts_flow::add_script(&env.store, "s", ScriptHook::AfterReply, "/incvar replies", &[]).await;
        let req = send(&env).await;
        entered(&signal).await;
        env.store
            .db
            .execute_write(move |tx| {
                match op {
                    "pause" => s::set_story_scripts_paused(tx, "s", true)?,
                    "advance" => {
                        append(tx, &channel("dm", "y"), "second", &["me", "y"], 1)?;
                    }
                    _ => {}
                }
                Ok(())
            })
            .await
            .unwrap();
        release.send(()).unwrap();
        let t = env.wait(&req).await;
        assert_eq!(t.status, TaskStatus::Completed);
        let result = t.result_text.unwrap();
        let effects = "SELECT count(*) FROM event WHERE uid LIKE 'gen:%' AND json_extract(meta_json,'$.scriptEffects[0].hook')='after_reply'";
        match op {
            "deliver" => {
                assert!(result.contains("delivered"));
                assert_eq!(env.count(effects).await, 1);
                assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='ok'").await, 1);
            }
            "pause" => {
                assert!(result.contains("delivered"));
                assert_eq!(env.count("SELECT count(*) FROM event WHERE uid LIKE 'gen:%'").await, 1);
                assert_eq!(env.count(effects).await, 0);
                assert_eq!(env.count("SELECT count(*) FROM user_script_runs WHERE status='stale'").await, 1);
            }
            _ => {
                assert!(result.contains("skipped"));
                assert_eq!(env.count("SELECT count(*) FROM event WHERE uid LIKE 'gen:%'").await, 0);
                assert_eq!(env.count("SELECT count(*) FROM user_script_runs").await, 0);
            }
        }
        assert_eq!(env.count("SELECT count(*) FROM proactive_job_receipts").await, 1);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
        env.close().await;
    }
}
