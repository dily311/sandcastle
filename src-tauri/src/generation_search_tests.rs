use super::*;
use crate::app_settings::{AppSettingsPatchV1, MemoryModelV1};
use memory_core as m;
use std::net::TcpListener;

const SAID: &str = "저번에 비 맞을 뻔했을 때 고마웠어";
const LENT: &str = "Lent an umbrella to the traveler in front of the station.";

/// Yuna remembers one old kindness under more than a prompt can hold.
async fn full(count: usize) -> (Env, TcpListener) {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(move |tx| {
            for body in ["안녕", "오랜만이야"] {
                s::append_event(tx, event(&input("before"), body.into(), None))?;
            }
            let remember = |topic: String, summary: String, seq| {
                m::upsert_character_memory(
                    tx,
                    m::CharacterMemoryInput {
                        story_id: "s".into(),
                        owner_id: "y".into(),
                        topic_key: topic,
                        summary,
                        origin_seq: Some(seq),
                        is_private: true,
                        ..Default::default()
                    },
                )
            };
            // As long as the others, or it would slip into what is left of the room.
            remember("kindness".into(), format!("{LENT} {}", "It rained the whole night there. ".repeat(12)), 1)?;
            for i in 0..count {
                remember(format!("day{i}"), format!("Sold {i} books. {}", "The shop was busy until late. ".repeat(12)), 2)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
                 VALUES('small','small','openai',?,'demo',100000,100,0,0)",
                [url],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    choose(&env, "small");
    (env, server)
}
fn choose(env: &Env, profile: &str) {
    let patch = AppSettingsPatchV1 {
        memory_model: Some(MemoryModelV1 {
            profile_id: profile.into(),
            model: String::new(),
        }),
        ..Default::default()
    };
    env.store.settings.update(patch).unwrap();
}
fn said(body: &str) -> GenerateTaskSpecV1 {
    let mut spec = input("ask");
    spec.user_message_body = Some(body.into());
    spec
}
async fn told(env: &Env, spec: GenerateTaskSpecV1) -> String {
    prepare(&env.store, spec).await.unwrap().request.zones.dynamic_context
}
const PAID: &str = "SELECT count(*) FROM budget_ledger";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_search_checks_consent_before_reserving() {
    let env = Env::new(None).await;
    for revoke in 0..3 {
        choose(&env, "p");
        let choice = env.store.settings.get().memory_model.unwrap();
        let chosen = crate::media::choose_unasked(&env.store, choice).await.unwrap();
        let calls = tokio::sync::Semaphore::new(0);
        let pending = crate::media::write_text_with(&env.store, &chosen, "query".into(), "rain".into(), &calls, None);
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _ = &mut pending => panic!("search skipped the queue"),
            _ = tokio::task::yield_now() => {}
        }
        match revoke {
            0 => choose(&env, ""),
            1 => {
                env.store
                    .settings
                    .update(AppSettingsPatchV1 {
                        memory_model: Some(MemoryModelV1 {
                            profile_id: "p".into(),
                            model: "changed".into(),
                        }),
                        ..Default::default()
                    })
                    .unwrap();
            }
            _ => {
                env.store
                    .settings
                    .update(AppSettingsPatchV1 {
                        memory_summaries: Some(false),
                        ..Default::default()
                    })
                    .unwrap();
            }
        }
        calls.add_permits(1);
        let result = pending.await;
        assert_eq!(env.count(PAID).await, 0);
        assert!(matches!(result, Err(Domain("FEATURE_DISABLED"))));
    }
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn what_is_said_another_way_is_found_and_paid_once() {
    let (env, server) = full(60).await;
    let peek = preview_prompt(&env.store, said(SAID)).await.unwrap();
    assert!(!peek.zone2_dynamic_summary.contains(LENT));
    assert_eq!(env.count(PAID).await, 0, "looking costs nothing");

    let (prompt, request) = tokio::join!(told(&env, said(SAID)), phase4::reply(&server, 200, "rain, umbrellas, lending, 유나"));
    assert!(prompt.contains(LENT), "{prompt}");
    assert!(request.contains(SAID) && request.contains("오랜만이야"));
    assert!(!request.contains("Sold"), "memories stay here");
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE status='settled' AND input_tokens=12").await,
        1
    );

    // The preview now shows what is sent, and another reply is asked for with the same words.
    assert!(preview_prompt(&env.store, said(SAID)).await.unwrap().zone2_dynamic_summary.contains(LENT));
    let reply = env
        .store
        .db
        .execute_write(|tx| {
            ensure(tx, &said(SAID))?;
            Ok(s::append_event(tx, event(&said(SAID), "응?".into(), Some("a")))?.seq)
        })
        .await
        .unwrap();
    let base = input("again");
    let again = ipc::GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: base.request_id,
        story_id: base.story_id,
        channel: base.channel,
        profile_id: base.profile_id,
        speaker_ids: base.speaker_ids,
        audience_ids: base.audience_ids,
        group_secret_filter: false,
        model_override: None,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action: ipc::GenerateActionModeV1::Regenerate {
            target_event_seq: reply.to_string(),
        },
    };
    let direction = actions::direct(&env.store, &again).await.unwrap();
    let prepared = prompt::prepare_directed(&env.store, actions::to_base_spec(&again), direction).await.unwrap();
    assert!(prepared.request.zones.dynamic_context.contains(LENT));
    assert!(server.accept().is_err());
    assert_eq!(env.count(PAID).await, 1);

    // Other words are another question.
    let (_, request) = tokio::join!(told(&env, said("오늘 뭐 했어?")), phase4::reply(&server, 200, "today"));
    assert!(request.contains("오늘 뭐 했어?"));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_small_model_that_fails_or_is_late_does_not_hold_the_reply() {
    let (env, server) = full(60).await;
    let (prompt, _) = tokio::join!(told(&env, said(SAID)), phase4::reply(&server, 500, ""));
    assert!(prompt.contains("Sold") && !prompt.contains(LENT));
    assert!(server.accept().is_err(), "it is asked once");

    let began = std::time::Instant::now();
    let prompt = told(&env, said("그때 그 역 기억나?")).await;
    assert!(prompt.contains("Sold"));
    assert!(began.elapsed() < Duration::from_secs(4));
    // The answer is kept when it comes after all.
    phase4::reply(&server, 200, "umbrella, station").await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while !told(&env, said("그때 그 역 기억나?")).await.contains(LENT) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn it_is_asked_only_when_it_can_change_something() {
    let (env, server) = full(60).await;
    choose(&env, "");
    assert_eq!(env.store.settings.get().memory_model, None);
    assert!(told(&env, said(SAID)).await.contains("Sold"));
    choose(&env, "gone");
    told(&env, said(SAID)).await;
    // This service forbids calls nobody asked for.
    env.sql("INSERT INTO provider_profiles(id,name,provider_kind,default_model,max_context_tokens,max_output_tokens,created_at,updated_at) VALUES('n','n','novelai','kayra',8000,100,0,0)").await;
    choose(&env, "n");
    told(&env, said(SAID)).await;
    choose(&env, "small");
    let mut silent = said(SAID);
    silent.user_message_body = None;
    env.sql("UPDATE event SET kind='assistant' WHERE seq=2").await;
    told(&env, silent).await;

    // Out-of-story actions and proactive contacts never ask even when a user entry stands last.
    env.sql("UPDATE event SET kind='user', body='저번에 비 맞을 뻔했을 때 고마웠어' WHERE seq=2")
        .await;
    let base = input("act");
    for action in [
        ipc::GenerateActionModeV1::Ghostwrite { hint: None },
        ipc::GenerateActionModeV1::UtilityGen {
            prompt: "무슨 장면이야?".into(),
            raw: false,
        },
        ipc::GenerateActionModeV1::Continue { target_event_seq: "1".into() },
    ] {
        let act = ipc::GenerateActionInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            request_id: base.request_id.clone(),
            story_id: base.story_id.clone(),
            channel: base.channel.clone(),
            profile_id: base.profile_id.clone(),
            speaker_ids: base.speaker_ids.clone(),
            audience_ids: base.audience_ids.clone(),
            group_secret_filter: false,
            model_override: None,
            temperature_milli: None,
            thinking_level: None,
            narrator: None,
            retry_of_attempt_id: None,
            acknowledge_unresolved_dispatch: None,
            action,
        };
        let dir = actions::direct(&env.store, &act).await.unwrap();
        prompt::prepare_directed(&env.store, actions::to_base_spec(&act), dir).await.unwrap();
    }
    let proactive_dir = proactive::direction(&env.store, "s", "proactive_dm").await.unwrap();
    prompt::prepare_directed(&env.store, input("proactive"), proactive_dir).await.unwrap();

    let off = AppSettingsPatchV1 {
        memory_summaries: Some(false),
        ..Default::default()
    };
    env.store.settings.update(off).unwrap();
    told(&env, said(SAID)).await;
    assert!(server.accept().is_err());
    assert_eq!(env.count(PAID).await, 0);
    env.close().await;

    let (few, server) = full(3).await;
    assert!(told(&few, said(SAID)).await.contains(LENT));
    assert!(server.accept().is_err());
    few.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn words_do_not_open_what_someone_did_not_live_through() {
    let (env, server) = full(0).await;
    env.store
        .db
        .execute_write(|tx| {
            for i in 0..60 {
                m::upsert_character_memory(
                    tx,
                    m::CharacterMemoryInput {
                        story_id: "s".into(),
                        owner_id: "m".into(),
                        topic_key: format!("day{i}"),
                        summary: format!("Read {i} pages. {}", "The tea went cold again. ".repeat(12)),
                        origin_seq: Some(2),
                        is_private: true,
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = said(SAID);
    spec.channel = "group:g".into();
    spec.speaker_ids = vec!["m".into()];
    spec.audience_ids = vec!["m".into()];
    let mut scene = said(SAID);
    let answer = "umbrella, station";
    let (prompt, _) = tokio::join!(told(&env, spec), async {
        // A room where only shared things are told may leave nothing out, and then nothing is asked.
        tokio::time::timeout(Duration::from_secs(1), phase4::reply(&server, 200, answer)).await
    });
    assert!(!prompt.contains(LENT));
    scene.request_id = "scene".into();
    let (prompt, _) = tokio::join!(told(&env, scene), async {
        tokio::time::timeout(Duration::from_secs(4), phase4::reply(&server, 200, answer)).await
    });
    assert!(prompt.contains(LENT), "the author reads it");
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn simultaneous_asks_for_the_same_talk_share_one_paid_call() {
    let (env, server) = full(60).await;
    let (first, second, _) = tokio::join!(
        told(&env, said(SAID)),
        told(&env, said(SAID)),
        phase4::reply(&server, 200, "rain, umbrella, station"),
    );
    assert!(first.contains(LENT) && second.contains(LENT));
    assert!(server.accept().is_err());
    assert_eq!(env.count(PAID).await, 1);
    env.close().await;
}
