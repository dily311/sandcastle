use super::*;
use crate::app_settings::AppSettingsPatchV1;

const DAY_MS: i64 = 86_400_000;

#[allow(clippy::too_many_arguments)]
fn append_at(
    tx: &s::StoryTransaction<'_>,
    story_id: &str,
    channel: &str,
    kind: &str,
    actor_id: Option<&str>,
    audience: &[&str],
    body: &str,
    at_ms: i64,
) -> s::Result<s::EventRecord> {
    s::append_event(
        tx,
        s::AppendEventInput {
            story_id: story_id.into(),
            uid: None,
            channel: channel.into(),
            kind: kind.into(),
            actor_id: actor_id.map(str::to_owned),
            place: None,
            body: body.into(),
            audience_ids: audience.iter().map(|s| (*s).to_owned()).collect(),
            at_ms: Some(at_ms),
            meta_json: None,
        },
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage1_old_unextracted_talk_and_two_syllable_words_are_recalled_without_duplicating_recent() {
    let env = Env::new(None).await;
    let day1 = 10 * DAY_MS;
    let day301 = 310 * DAY_MS;

    let hook = env.store.hook.clone();
    let (shop_seq, lighthouse_seq, recent_seq) = env
        .store
        .db
        .execute_write(move |tx| {
            // Tighten context so old history rolls out of zone1/zone2, leaving room for recall.
            tx.execute("UPDATE provider_profiles SET max_context_tokens=4500, max_output_tokens=200 WHERE id='p'", [])?;
            tx.execute("UPDATE story SET clock_at=? WHERE id='s'", [day301])?;
            let shop = append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["m", "y"],
                "달빛서점 구석 자리에서 처음 만났잖아.",
                day1,
            )?
            .seq;
            let lighthouse = append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["m", "y"],
                "등대에서 만난 일은 평생 못 잊을 거야.",
                day1 + 1_000,
            )?
            .seq;
            // Deleted event must never be recalled.
            let deleted = append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["m", "y"],
                "폐업한 비밀서점 이야기는 지웠다.",
                day1 + 2_000,
            )?
            .seq;
            s::mutate_event(tx, hook.as_ref(), "s", deleted, s::EventMutation::SoftDelete)?;

            let mut last_recent = 0;
            for i in 0..45 {
                last_recent = append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!(
                        "오늘 항구 산책 {i}번째 이야기. 바람이 잔잔하고 갈매기가 날아다녔다. {}",
                        "잔잔한 파도 소리가 이어졌다. ".repeat(6)
                    ),
                    day301 - (50 - i) * 1_000,
                )?
                .seq;
            }
            // A recent message still sitting inside the prompt window.
            let recent = append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["m", "y"],
                "방금 무지개빵집 앞을 지나왔어.",
                day301 - 1_000,
            )?
            .seq;
            let _ = last_recent;
            Ok((shop, lighthouse, recent))
        })
        .await
        .unwrap();

    // Scenario 1: 300 days ago shop name, never extracted, recalled with "300 days ago".
    let mut ask_shop = input("ask-shop");
    ask_shop.user_message_body = Some("우리 처음 만났던 서점 이름이 뭐였지?".into());
    let prepared = prepare(&env.store, ask_shop.clone()).await.unwrap();
    let dynamic = &prepared.request.zones.dynamic_context;
    assert!(
        prepared
            .request
            .zones
            .zone1_history
            .iter()
            .chain(&prepared.request.zones.zone2_messages)
            .all(|m| !m.text.contains("달빛서점")),
        "old event was pushed out of prompt history"
    );
    assert!(dynamic.contains("달빛서점"), "recalled into dynamic: {dynamic}");
    assert!(dynamic.contains("300 days ago"), "includes relative date: {dynamic}");
    assert!(!dynamic.contains("비밀서점"), "deleted event excluded");

    // Scenario 2: two-syllable Korean word with different particle ("등대 기억나?" -> "등대에서 만난 일").
    let mut ask_lh = input("ask-lh");
    ask_lh.user_message_body = Some("등대 기억나?".into());
    let lh_prepared = prepare(&env.store, ask_lh).await.unwrap();
    assert!(
        lh_prepared.request.zones.dynamic_context.contains("등대에서 만난 일"),
        "{}",
        lh_prepared.request.zones.dynamic_context
    );
    assert!(lh_prepared
        .snapshot
        .recall
        .used_memories
        .iter()
        .any(|u| u.memory_kind == "event" && u.memory_id == lighthouse_seq.to_string()));

    // Scenario 4: recent message already in the prompt window is NOT duplicated into dynamic recall.
    let mut ask_recent = input("ask-recent");
    ask_recent.user_message_body = Some("무지개빵집 어땠어?".into());
    let recent_prepared = prepare(&env.store, ask_recent).await.unwrap();
    assert!(
        !recent_prepared.request.zones.dynamic_context.contains("무지개빵집"),
        "already in prompt window, must not duplicate into Memory: {}",
        recent_prepared.request.zones.dynamic_context
    );
    assert!(recent_prepared
        .snapshot
        .recall
        .used_memories
        .iter()
        .all(|u| u.memory_id != recent_seq.to_string()));

    // Scenario 5: committing a reply records metaJson.recalled and memory_core::recall::used_for_event returns it.
    admit(&env.store, &env.mgr, ask_shop).await.unwrap();
    let task = env.wait("ask-shop").await;
    assert_eq!(task.status, TaskStatus::Completed);
    let (reply_seq, meta_json, used) = env
        .store
        .db
        .execute_read(move |tx| {
            let seq = s::latest_channel_seq(tx, "s", "scene")?;
            let ev = s::winner(tx, "s", seq)?;
            let used = memory_core::recall::used_for_event(tx, "s", seq)?;
            Ok((seq, ev.meta_json, used))
        })
        .await
        .unwrap();
    assert!(reply_seq > recent_seq);
    let meta: serde_json::Value = serde_json::from_str(&meta_json).unwrap();
    assert!(
        meta["recalled"].as_array().unwrap().contains(&serde_json::json!(shop_seq)),
        "metaJson.recalled holds shop_seq: {meta_json}"
    );
    assert!(
        used.iter()
            .any(|u| u.memory_kind == "event" && u.memory_id == shop_seq.to_string() && u.label.contains("달빛서점")),
        "used_for_event exposes recalled event: {used:?}"
    );

    // Common rule: memorySummaries = false disables raw event recall.
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_summaries: Some(false),
            ..Default::default()
        })
        .unwrap();
    let mut ask_off = input("ask-off");
    ask_off.user_message_body = Some("등대 기억나?".into());
    let off_prepared = prepare(&env.store, ask_off).await.unwrap();
    assert!(!off_prepared.request.zones.dynamic_context.contains("등대에서 만난 일"));

    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage1_phone_and_branch_boundaries_never_leak_unwitnessed_events() {
    let env = Env::new(None).await;
    let dm_minji = env
        .store
        .db
        .execute_write(|tx| {
            tx.execute("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0)", [])?;
            tx.execute("UPDATE story SET persona_id='me' WHERE id='s'", [])?;
            s::add_cast_member(tx, "s", "me")?;
            s::add_cast_member(tx, "s", "y")?;
            s::add_cast_member(tx, "s", "m")?;
            // Scene with ONLY me and Yuna (Minji was not there).
            append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["me", "y"],
                "유나와 둘이서만 간 비밀온천 이야기.",
                1_000,
            )?;
            // Scene where Minji WAS present too.
            append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("m"),
                &["me", "m", "y"],
                "셋이 함께 갔던 남산타워 전망대.",
                2_000,
            )?;
            // Fork another branch and write an event only in that other branch.
            let fork = s::fork_story(tx, "s", Some(2), "Other branch")?;
            append_at(
                tx,
                &fork.id,
                "scene",
                "assistant",
                Some("m"),
                &["me", "m"],
                "다른 분기에만 있는 유령박물관.",
                3_000,
            )?;
            let dm = s::canonical_pair_channel("dm", "me", "m")?;
            s::ensure_thread(tx, "s", &dm, &["me".into(), "m".into()])?;
            Ok(dm)
        })
        .await
        .unwrap();

    // Scenario 3: In Minji's DM, asking about Yuna's secret hot spring or another branch's event recalls nothing.
    let ask_dm = |id: &str, text: &str| GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: id.into(),
        story_id: "s".into(),
        channel: dm_minji.clone(),
        profile_id: "p".into(),
        speaker_ids: vec!["m".into()],
        audience_ids: vec!["me".into(), "m".into()],
        user_message_literal: false,
        user_message_body: Some(text.into()),
        group_secret_filter: false,
        model_override: None,
        user_actor_id: Some("me".into()),
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
    };
    let secret = prepare(&env.store, ask_dm("dm-secret", "비밀온천 기억나?")).await.unwrap();
    assert!(!secret.request.zones.dynamic_context.contains("비밀온천"));

    let other_branch = prepare(&env.store, ask_dm("dm-fork", "유령박물관 기억나?")).await.unwrap();
    assert!(!other_branch.request.zones.dynamic_context.contains("유령박물관"));

    // What Minji DID witness in the scene IS recalled on Minji's phone!
    let shared = prepare(&env.store, ask_dm("dm-shared", "남산타워 기억나?")).await.unwrap();
    assert!(
        shared.request.zones.dynamic_context.contains("남산타워"),
        "{}",
        shared.request.zones.dynamic_context
    );

    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage1_ten_thousand_events_two_syllable_scan_stays_fast() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            tx.execute("UPDATE provider_profiles SET max_context_tokens=4500, max_output_tokens=200 WHERE id='p'", [])?;
            append_at(tx, "s", "scene", "assistant", Some("y"), &["m", "y"], "오래전 등대에서 약속했잖아.", 1_000)?;
            for i in 0..10_000 {
                append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("평범한 일상 대화 {i}번째 줄입니다."),
                    2_000 + i * 10,
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();

    let mut ask = input("ten-k");
    ask.user_message_body = Some("등대 기억나?".into());
    let began = std::time::Instant::now();
    let prepared = prepare(&env.store, ask).await.unwrap();
    let elapsed = began.elapsed();
    println!("[STAGE 1 10K SCAN] elapsed={elapsed:?}");
    assert!(
        prepared.request.zones.dynamic_context.contains("오래전 등대에서 약속했잖아"),
        "{}",
        prepared.request.zones.dynamic_context
    );
    assert!(elapsed < Duration::from_millis(500), "10k raw scan took too long: {elapsed:?}");
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage2_deferred_recall_finds_next_turn_once_regenerates_swipes_and_respects_phone_privacy() {
    let env = Env::new(None).await;
    let day1 = 10 * DAY_MS;
    let day30 = 40 * DAY_MS;

    let (dm_minji, hook) = {
        let hook = env.store.hook.clone();
        let dm = env
            .store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE provider_profiles SET max_context_tokens=7500, max_output_tokens=200 WHERE id='p'", [])?;
                tx.execute("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0)", [])?;
                tx.execute("UPDATE story SET persona_id='me', clock_at=? WHERE id='s'", [day30])?;
                s::add_cast_member(tx, "s", "me")?;
                s::add_cast_member(tx, "s", "y")?;
                s::add_cast_member(tx, "s", "m")?;

                // Old raw talk known only to Me and Yuna, pushed out of prompt history.
                append_at(
                    tx,
                    "s",
                    "scene",
                    "assistant",
                    Some("y"),
                    &["me", "y"],
                    "달빛서점 창가 자리에서 비를 피했지.",
                    day1,
                )?;
                append_at(
                    tx,
                    "s",
                    "scene",
                    "assistant",
                    Some("y"),
                    &["me", "y"],
                    "유나와 둘만 아는 비밀온실 열쇠는 화분 밑에 있어.",
                    day1 + 500,
                )?;

                // Structured English memory pushed out by filler memories unless matched by recall words.
                memory_core::upsert_character_memory(
                    tx,
                    memory_core::CharacterMemoryInput {
                        story_id: "s".into(),
                        owner_id: "y".into(),
                        topic_key: "umbrella_kindness".into(),
                        summary: format!(
                            "Lent a blue umbrella in front of the station. {}",
                            "Rain drummed on the roof all evening. ".repeat(10)
                        ),
                        origin_seq: Some(1),
                        is_private: false,
                        ..Default::default()
                    },
                )?;
                for i in 0..40 {
                    memory_core::upsert_character_memory(
                        tx,
                        memory_core::CharacterMemoryInput {
                            story_id: "s".into(),
                            owner_id: "y".into(),
                            topic_key: format!("filler_{i}"),
                            summary: format!(
                                "Arranged shelf {i} in the afternoon. {}",
                                "Customers browsed quietly until closing time. ".repeat(10)
                            ),
                            origin_seq: Some(1),
                            is_private: false,
                            ..Default::default()
                        },
                    )?;
                }

                for i in 0..45 {
                    append_at(
                        tx,
                        "s",
                        "scene",
                        if i % 2 == 0 { "user" } else { "assistant" },
                        Some(if i % 2 == 0 { "me" } else { "y" }),
                        &["me", "y"],
                        &format!("오늘 해변 산책 {i}번째 대화. {}", "잔잔한 파도 소리가 들렸다. ".repeat(14)),
                        day30 - (60 - i) * 1_000,
                    )?;
                }
                let dm = s::canonical_pair_channel("dm", "me", "m")?;
                s::ensure_thread(tx, "s", &dm, &["me".into(), "m".into()])?;
                Ok(dm)
            })
            .await
            .unwrap();
        (dm, hook)
    };

    // System prompt includes `recall` instruction for normal in-story replies, but NOT for Ghostwrite or `/genraw`.
    let normal = prepare(&env.store, input("normal-check")).await.unwrap();
    assert!(
        normal.request.zones.fixed_system.contains("<recall>"),
        "system prompt teaches <recall>: {}",
        normal.request.zones.fixed_system
    );
    let base = input("ghost");
    for action in [
        ipc::GenerateActionModeV1::Ghostwrite { hint: None },
        ipc::GenerateActionModeV1::UtilityGen {
            prompt: "요약해줘".into(),
            raw: true,
        },
        ipc::GenerateActionModeV1::UtilityGen {
            prompt: "요약해줘".into(),
            raw: false,
        },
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
        let p = prompt::prepare_directed(&env.store, actions::to_base_spec(&act), dir).await.unwrap();
        assert!(!p.request.zones.fixed_system.contains("<recall>"));
    }

    // Scenario 1: Assistant hesitates and emits `<recall>...</recall>`. Next turn gets both the English memory and Korean raw talk.
    let hesitate_seq = env
        .store
        .db
        .execute_write(move |tx| {
            append_at(
                tx,
                "s",
                "scene",
                "user",
                Some("me"),
                &["me", "y"],
                "비 오던 날 어디서 만났고 뭘 빌려줬는지 기억나?",
                day30 - 5_000,
            )?;
            Ok(append_at(
                tx,
                "s",
                "scene",
                "assistant",
                Some("y"),
                &["me", "y"],
                "\"잠깐, 어디였더라…\" 유나가 고개를 갸웃했다.\n<recall>blue umbrella, station, 달빛서점</recall>",
                day30 - 4_000,
            )?
            .seq)
        })
        .await
        .unwrap();

    // Hidden tag text is NEVER matched by conversation search or shown in outline/export!
    let (search_hits, plain_outline, chat_exported) = env
        .store
        .db
        .execute_read(move |tx| {
            let hits = s::search(tx, "s", "blue umbrella", &[], 10)?;
            let ev = s::winner(tx, "s", hesitate_seq)?;
            let story = s::story(tx, "s")?;
            let log = crate::tavern_io::chat_log(tx, &story, vec![ev.clone()], false)?;
            Ok((hits.len(), crate::outline::plain(&ev.body, 200), log.messages[0].mes.clone()))
        })
        .await
        .unwrap();
    assert_eq!(search_hits, 0, "hidden <recall> words must not match story search");
    assert!(!plain_outline.contains("umbrella") && !plain_outline.contains("recall"), "{plain_outline}");
    assert!(!chat_exported.contains("<recall>"), "{chat_exported}");

    let mut next_turn = input("after-hesitate");
    next_turn.user_message_body = Some("천천히 생각해 봐.".into());
    let next_prepared = prepare(&env.store, next_turn).await.unwrap();
    let dyn1 = &next_prepared.request.zones.dynamic_context;
    assert!(dyn1.contains("Lent a blue umbrella"), "English memory recalled: {dyn1}");
    assert!(dyn1.contains("달빛서점 창가 자리"), "Korean raw event recalled: {dyn1}");
    assert!(
        next_prepared.request.zones.zone2_messages.iter().all(|m| !m.text.contains("<recall>")),
        "previous assistant message in prompt stripped <recall>"
    );

    // Scenario 3: Regenerating the hesitating reply itself reads its `<recall>` and injects the found memories right away!
    let regen = ipc::GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: "regen-hesitate".into(),
        story_id: "s".into(),
        channel: "scene".into(),
        profile_id: "p".into(),
        speaker_ids: vec!["y".into()],
        audience_ids: vec!["me".into(), "y".into()],
        group_secret_filter: false,
        model_override: None,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action: ipc::GenerateActionModeV1::Regenerate {
            target_event_seq: hesitate_seq.to_string(),
        },
    };
    let regen_dir = actions::direct(&env.store, &regen).await.unwrap();
    let regen_prepared = prompt::prepare_directed(&env.store, actions::to_base_spec(&regen), regen_dir).await.unwrap();
    assert!(regen_prepared.request.zones.dynamic_context.contains("Lent a blue umbrella"));
    assert!(regen_prepared.request.zones.dynamic_context.contains("달빛서점 창가 자리"));

    // Scenario 4: Swiping to an alternative reply uses only the chosen swipe's `<recall>`; deleting removes it.
    let hook2 = hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::append_swipe(tx, hook2.as_ref(), "s", hesitate_seq, "아, 그냥 배고프다.".into())?;
            Ok(())
        })
        .await
        .unwrap();
    let mut after_swipe = input("after-swipe-1");
    after_swipe.user_message_body = Some("응?".into());
    let swiped_prepared = prepare(&env.store, after_swipe).await.unwrap();
    assert!(!swiped_prepared.request.zones.dynamic_context.contains("Lent a blue umbrella"));
    assert!(!swiped_prepared.request.zones.dynamic_context.contains("달빛서점 창가 자리"));

    // Swipe back to swipe 0 -> `<recall>` is active again!
    let hook3 = hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::mutate_event(tx, hook3.as_ref(), "s", hesitate_seq, s::EventMutation::SelectSwipe(0))?;
            Ok(())
        })
        .await
        .unwrap();
    let mut after_swipe_back = input("after-swipe-0");
    after_swipe_back.user_message_body = Some("응?".into());
    let back_prepared = prepare(&env.store, after_swipe_back).await.unwrap();
    assert!(back_prepared.request.zones.dynamic_context.contains("달빛서점 창가 자리"));

    // Scenario 2: Once another assistant reply finishes the turn, the earlier `<recall>` is NOT used again!
    let follow_reply = env
        .store
        .db
        .execute_write(move |tx| {
            append_at(tx, "s", "scene", "user", Some("me"), &["me", "y"], "기억났지?", day30 - 3_000)?;
            Ok(append_at(tx, "s", "scene", "assistant", Some("y"), &["me", "y"], "맞아, 이제 다 떠올랐어!", day30 - 2_000)?.seq)
        })
        .await
        .unwrap();
    let mut third_turn = input("third-turn");
    third_turn.user_message_body = Some("그럼 저녁 먹으러 가자.".into());
    let third_prepared = prepare(&env.store, third_turn).await.unwrap();
    assert!(!third_prepared.request.zones.dynamic_context.contains("달빛서점 창가 자리"));
    assert!(!third_prepared.request.zones.dynamic_context.contains("Lent a blue umbrella"));

    // Deleting the follow-up reply AND deleting hesitate_seq leaves no `<recall>` either.
    let hook4 = hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            for seq in [follow_reply, follow_reply - 1, hesitate_seq] {
                s::mutate_event(tx, hook4.as_ref(), "s", seq, s::EventMutation::SoftDelete)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let mut after_del = input("after-del");
    after_del.user_message_body = Some("천천히 생각해 봐.".into());
    let del_prepared = prepare(&env.store, after_del).await.unwrap();
    assert!(!del_prepared.request.zones.dynamic_context.contains("달빛서점 창가 자리"));

    // Scenario 5: On Minji's phone, `<recall>` for an unwitnessed secret finds nothing AND puts the exact same
    // "not found" notice as a nonexistent event (never revealing that an unwitnessed event exists).
    let dm1 = dm_minji.clone();
    let unwitnessed_seq = env
        .store
        .db
        .execute_write(move |tx| {
            append_at(tx, "s", &dm1, "user", Some("me"), &["me", "m"], "온실 열쇠 알아?", day30 - 1_500)?;
            Ok(append_at(
                tx,
                "s",
                &dm1,
                "assistant",
                Some("m"),
                &["me", "m"],
                "잠깐만… <recall>비밀온실 열쇠</recall>",
                day30 - 1_400,
            )?
            .seq)
        })
        .await
        .unwrap();
    let dm_spec = |id: &str, text: &str| GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: id.into(),
        story_id: "s".into(),
        channel: dm_minji.clone(),
        profile_id: "p".into(),
        speaker_ids: vec!["m".into()],
        audience_ids: vec!["me".into(), "m".into()],
        user_message_literal: false,
        user_message_body: Some(text.into()),
        group_secret_filter: false,
        model_override: None,
        user_actor_id: Some("me".into()),
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
    };
    let secret_dm = prepare(&env.store, dm_spec("dm-unwitnessed", "생각났어?")).await.unwrap();
    assert!(!secret_dm.request.zones.dynamic_context.contains("비밀온실"));
    assert!(!secret_dm.request.zones.dynamic_context.contains("화분"));

    let hook5 = hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::mutate_event(
                tx,
                hook5.as_ref(),
                "s",
                unwitnessed_seq,
                s::EventMutation::EditBody("잠깐만… <recall>화성우주정거장</recall>".into()),
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let missing_dm = prepare(&env.store, dm_spec("dm-missing", "생각났어?")).await.unwrap();
    let not_found_lines = |ctx: &str| -> Vec<String> {
        ctx.lines()
            .filter(|l| l.to_lowercase().contains("no matching") || l.to_lowercase().contains("not found") || l.to_lowercase().contains("record"))
            .map(str::to_owned)
            .collect()
    };
    let secret_notice = not_found_lines(&secret_dm.request.zones.dynamic_context);
    let missing_notice = not_found_lines(&missing_dm.request.zones.dynamic_context);
    assert_eq!(
        secret_notice.len(),
        1,
        "expected 1 not-found notice: {}",
        secret_dm.request.zones.dynamic_context
    );
    assert_eq!(
        secret_notice, missing_notice,
        "unwitnessed and nonexistent recall must produce identical wording"
    );

    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn stage2_streaming_hides_partial_tags_and_tag_only_reply_is_treated_as_empty() {
    use std::io::{Read, Write};
    use std::sync::Mutex;
    use task_core::{TaskEvent, TaskEventSink};

    struct ProgressLog(Mutex<Vec<String>>);
    impl TaskEventSink for ProgressLog {
        fn emit(&self, event: TaskEvent) {
            if let TaskEvent::ProgressUpdated { progress, .. } = event {
                self.0.lock().unwrap().push(progress.cumulative_text);
            }
        }
    }

    let log = Arc::new(ProgressLog(Mutex::new(Vec::new())));
    let env = Env::with_sink(None, log.clone()).await;
    let server = phase4::loopback(&env).await;

    // 1. Streaming split across `<recall>` and truncated mid-tag never leaks `<recall` or its inner words.
    env.start("stream-split").await;
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(pair) = server.accept() {
                return pair;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    socket.set_nonblocking(false).unwrap();
    assert_ne!(socket.read(&mut [0; 4096]).unwrap(), 0);
    write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
    for chunk in [
        "잠깐만, 거기 이름이… ",
        "<re",
        "call>달빛서점, first meeting</re",
        "call>",
        " <note kind=\"turn\"",
    ] {
        let frame = serde_json::json!({"choices":[{"delta":{"content":chunk}}]});
        write!(socket, "data: {frame}\n\n").unwrap();
        socket.flush().unwrap();
        tokio::time::sleep(Duration::from_millis(65)).await;
    }
    write!(socket, "data: [DONE]\n\n").unwrap();
    drop(socket);

    assert_eq!(env.wait("stream-split").await.status, TaskStatus::Completed);
    let seen = log.0.lock().unwrap().clone();
    assert!(!seen.is_empty());
    for frame in &seen {
        assert!(
            !frame.contains("<re") && !frame.contains("달빛서점") && !frame.contains("<note"),
            "hidden tag leaked during stream: {frame:?}"
        );
    }

    // 2. Tag-only reply without visible prose is treated as an empty reply (0 events committed).
    env.start("tag-only").await;
    phase4::reply(&server, 200, "<recall>달빛서점</recall>").await;
    let tag_only = env.wait("tag-only").await;
    assert_eq!(tag_only.status, TaskStatus::Failed);
    assert_eq!(
        env.count("SELECT count(*) FROM event WHERE kind='assistant' AND body='<recall>달빛서점</recall>'")
            .await,
        0
    );

    // 3. Thought + tag-only reply is treated as REPLY_UNANSWERED (keeps thought checkpoint, 0 events committed).
    env.start("thought-and-tag-only").await;
    phase4::reply(&server, 200, "<think>찾아봐야겠다</think><recall>달빛서점</recall>").await;
    let thought_tag = env.wait("thought-and-tag-only").await;
    assert_eq!(thought_tag.status, TaskStatus::Failed);
    assert_eq!(thought_tag.error.unwrap().code, "REPLY_UNANSWERED");

    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn stage3_auto_notes_single_call_persist_across_turns_held_drafts_and_memory_off() {
    let env = Env::new(None).await;
    let server = phase4::loopback(&env).await;

    env.store
        .db
        .execute_write(|tx| {
            tx.execute("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0)", [])?;
            tx.execute("UPDATE story SET persona_id='me' WHERE id='s'", [])?;
            s::add_cast_member(tx, "s", "me")?;
            s::add_cast_member(tx, "s", "y")?;
            s::add_cast_member(tx, "s", "m")?;
            Ok(())
        })
        .await
        .unwrap();

    // System prompt teaches `<note>` on normal replies, NOT on Ghostwrite / UtilityGen, and NOT when memorySummaries = false.
    let normal = prepare(&env.store, input("note-prompt-check")).await.unwrap();
    assert!(
        normal.request.zones.fixed_system.contains("<note"),
        "system prompt teaches <note>: {}",
        normal.request.zones.fixed_system
    );

    // Scenario 1 & 2: Single generation call writes `<note>` into `short_term_notes`, enters next prompt without searching,
    // and costs only 1 paid call (`main_generate`).
    let mut turn1 = input("note-turn-1");
    turn1.user_message_body = Some("달빛서점에서 만났던 거 잊지 마.".into());
    admit(&env.store, &env.mgr, turn1).await.unwrap();
    phase4::reply(
        &server,
        200,
        "\"응, 절대 안 잊어!\"\n<note kind=\"turn\" key=\"first_meeting_place\">They first met at 달빛서점.</note>",
    )
    .await;
    assert_eq!(env.wait("note-turn-1").await.status, TaskStatus::Completed);
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await,
        1,
        "only 1 paid call for the reply itself"
    );

    // Scenario 8: Rendered entries never show the `<note>` spoiler, while Memory tab (`list_authorized_memories`) has it.
    let (rendered_plain, saved_notes) = env
        .store
        .db
        .execute_read(|tx| {
            let seq = s::latest_channel_seq(tx, "s", "scene")?;
            let ev = s::winner(tx, "s", seq)?;
            let nodes = crate::cards::look(tx, "s")?.draw(&ev.body, true, 0, false);
            let mem = memory_core::list_authorized_memories(tx, "s", &[], false, false, &[], false)?;
            Ok((format!("{nodes:?}"), mem.short_term_notes))
        })
        .await
        .unwrap();
    assert!(!rendered_plain.contains("first_meeting_place") && !rendered_plain.contains("They first met"));
    assert_eq!(saved_notes.len(), 1);
    assert_eq!(saved_notes[0].note_key, "first_meeting_place");

    // Next turn with completely unrelated words STILL includes the note in `dynamic_context` (`Notes:`).
    let mut turn2 = input("note-turn-2");
    turn2.user_message_body = Some("오늘 날씨 참 좋다.".into());
    let p2 = prepare(&env.store, turn2).await.unwrap();
    assert!(
        p2.request.zones.dynamic_context.contains("first_meeting_place: They first met at 달빛서점."),
        "{}",
        p2.request.zones.dynamic_context
    );

    // Held draft does NOT write `<note>` while pending; writes `<note>` only when resolved with `commit = true`.
    let draft_id = env
        .store
        .db
        .execute_write(|tx| {
            s::insert_held_draft(
                tx,
                "att-held",
                &s::AppendEventInput {
                    story_id: "s".into(),
                    uid: None,
                    channel: "scene".into(),
                    kind: "assistant".into(),
                    actor_id: Some("y".into()),
                    place: None,
                    body: "보류된 답 <note kind=\"goal\" key=\"held_goal\">Buy train tickets.</note>".into(),
                    audience_ids: vec!["me".into(), "y".into()],
                    at_ms: None,
                    meta_json: None,
                },
                "channel_advanced",
                1,
                2,
                s::HeldMode::REPLY,
            )
        })
        .await
        .unwrap();
    let count_key = |key: &'static str| {
        let store = env.store.clone();
        async move {
            store
                .db
                .execute_read(move |tx| {
                    let m = memory_core::list_authorized_memories(tx, "s", &[], false, false, &[], false)?;
                    Ok(m.short_term_notes.into_iter().filter(|n| n.status == "active" && n.note_key == key).count())
                })
                .await
                .unwrap()
        }
    };
    assert_eq!(count_key("held_goal").await, 0, "pending held draft must not write notes yet");
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let (_, ev) = s::resolve_held_draft(tx, &draft_id, true)?;
            if let Some(ev) = &ev {
                hook.note_committed(tx, ev)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(count_key("held_goal").await, 1, "accepted held draft writes its note");

    // Common rule: `memorySummaries = false` stops auto-note creation (including on edit) and omits `<note>` instruction.
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_summaries: Some(false),
            ..Default::default()
        })
        .unwrap();
    let off_p = prepare(&env.store, input("note-off-prompt")).await.unwrap();
    assert!(!off_p.request.zones.fixed_system.contains("<note"));

    let mut turn_off = input("note-turn-off");
    turn_off.user_message_body = Some("메모 꺼진 상태.".into());
    admit(&env.store, &env.mgr, turn_off).await.unwrap();
    phase4::reply(&server, 200, "알겠어! <note kind=\"turn\" key=\"while_off\">Should not be saved.</note>").await;
    assert_eq!(env.wait("note-turn-off").await.status, TaskStatus::Completed);

    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_summaries: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(count_key("while_off").await, 0, "no note saved while memorySummaries was off");

    env.close().await;
}

async fn enable_extraction(env: &Env) {
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_auto_extract: Some(true),
            memory_extract_every: Some(5),
            ..Default::default()
        })
        .unwrap();
    env.store
        .db
        .execute_write(|tx| {
            for i in 1..=5 {
                append_at(tx, "s", "scene", "user", Some("m"), &["m", "y"], "hello", i)?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regression_queued_auto_extract_obeys_opt_out() {
    let (hook, signal, release) = pause("after_generation_receipt");
    let env = Env::new(Some(hook)).await;
    enable_extraction(&env).await;
    env.start("busy").await;
    entered(&signal).await;
    memory_jobs::maybe_auto_extract(&env.store, "s", "scene", Some("p"), None).await;
    let queued = env
        .mgr
        .snapshot()
        .await
        .unwrap()
        .tasks
        .into_iter()
        .find(|t| memory_jobs::is_auto_extract(&t.request_id))
        .unwrap();
    assert_eq!(queued.status, TaskStatus::Pending);
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_auto_extract: Some(false),
            ..Default::default()
        })
        .unwrap();
    release.send(()).unwrap();
    let done = env.wait(&queued.request_id).await;
    assert_eq!(done.status, TaskStatus::Cancelled);
    assert_eq!(done.attempts[0].dispatch_state, DispatchState::NotDispatched);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE call_kind='memory_extract'").await, 0);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regression_auto_extract_opt_out_after_authorization_releases_reservation() {
    let (hook, signal, release) = pause("after_dispatch_auth_before_send");
    let env = Env::new(Some(hook)).await;
    enable_extraction(&env).await;
    memory_jobs::maybe_auto_extract(&env.store, "s", "scene", Some("p"), None).await;
    entered(&signal).await;
    let task = env.mgr.snapshot().await.unwrap().tasks.into_iter().next().unwrap();
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_auto_extract: Some(false),
            ..Default::default()
        })
        .unwrap();
    release.send(()).unwrap();
    assert_eq!(env.wait(&task.request_id).await.status, TaskStatus::Cancelled);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='released'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM auto_extract_failures").await, 0);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regression_failed_auto_extract_waits_for_new_messages_after_restart() {
    let env = Env::new(None).await;
    enable_extraction(&env).await;
    let server = phase4::loopback(&env).await;
    memory_jobs::maybe_auto_extract(&env.store, "s", "scene", Some("p"), None).await;
    phase4::reply(&server, 200, "invalid").await;
    let task = env.mgr.snapshot().await.unwrap().tasks.into_iter().next().unwrap();
    assert_eq!(env.wait(&task.request_id).await.status, TaskStatus::Failed);
    env.close().await;

    let store = StoryStore::open_file(env.dir.path()).unwrap();
    let mgr = TaskManager::open_file_default(env.dir.path().join("tasks.db")).unwrap();
    initialize(&mgr, &store).await.unwrap();
    assert!(store.settings.get().memory_auto_extract);
    for i in 6..=10 {
        store
            .db
            .execute_write(move |tx| {
                append_at(tx, "s", "scene", "user", Some("m"), &["m", "y"], "another", i)?;
                Ok(())
            })
            .await
            .unwrap();
        memory_jobs::maybe_auto_extract(&store, "s", "scene", Some("p"), None).await;
        assert_eq!(mgr.snapshot().await.unwrap().tasks.len(), if i < 10 { 1 } else { 2 });
    }
    phase4::reply(&server, 200, r#"{"episode":{"title":"day","summary":"test"}}"#).await;
    let env = Env { store, mgr, dir: env.dir };
    let next = env.mgr.snapshot().await.unwrap().tasks.into_iter().find(|t| t.id != task.id).unwrap();
    assert_eq!(env.wait(&next.request_id).await.status, TaskStatus::Completed);
    env.close().await;
}

async fn stage4_env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('y','Yuna','character',0,0),('m','Minji','character',0,0);
                 INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('s','Book',0,0,0);
                 INSERT INTO provider_profiles(id,name,provider_kind,default_model,max_context_tokens,max_output_tokens,created_at,updated_at) VALUES('p','demo','fake','demo',100000,100,0,0);",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    initialize(&mgr, &store).await.unwrap();
    Env { mgr, store, dir }
}

async fn wait_task(env: &Env, request_id: &str) -> TaskRecord {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(t) = env
                .mgr
                .snapshot()
                .await
                .unwrap()
                .tasks
                .into_iter()
                .find(|t| t.request_id == request_id && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending))
            {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage4_auto_extract_runs_at_adjustable_threshold_falls_back_to_story_model_and_caps_at_one_per_reply() {
    let env = stage4_env().await;
    let server = phase4::loopback(&env).await;
    let aux_server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    aux_server.set_nonblocking(true).unwrap();
    let aux_url = format!("http://{}", aux_server.local_addr().unwrap());

    // Default settings: auto-extract is off (`false`) and threshold is `30`.
    let defaults = env.store.settings.get();
    assert!(!defaults.memory_auto_extract);
    assert_eq!(defaults.memory_extract_every, 30);

    // Seed 35 unextracted messages + another profile `aux` for optional auxiliary model testing.
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,enabled,created_at,updated_at)
                 VALUES('aux','Aux','openai',?1,'aux-mini',16000,1000,1,0,0)",
                [aux_url],
            )?;
            for i in 0..35 {
                append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("예전 산책 대화 {i}"),
                    DAY_MS + i * 1_000,
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();

    let extract_tasks = || async {
        env.mgr
            .snapshot()
            .await
            .unwrap()
            .tasks
            .into_iter()
            .filter(|t| t.task_type == "memory_extract_v1")
            .collect::<Vec<_>>()
    };

    // With `memory_auto_extract = false` (default), 35+ unextracted messages + a reply trigger 0 extract tasks.
    let mut off_turn = input("s4-off");
    off_turn.user_message_body = Some("자동 정리가 꺼진 상태.".into());
    admit(&env.store, &env.mgr, off_turn).await.unwrap();
    phase4::reply(&server, 200, "응, 정리 안 돌아가.").await;
    assert_eq!(wait_task(&env, "s4-off").await.status, TaskStatus::Completed);
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert!(extract_tasks().await.is_empty(), "off by default -> 0 auto-extract tasks");

    // Scenario 6: Even when 150 unextracted messages sit in an old story, turning auto-extract on
    // or previewing prompt triggers 0 calls, and one reply triggers AT MOST ONE extraction (50 messages).
    env.store
        .db
        .execute_write(|tx| {
            for i in 35..150 {
                append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("밀린 옛 대화 {i}"),
                    DAY_MS + i * 1_000,
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let updated = env
        .store
        .settings
        .update(AppSettingsPatchV1 {
            memory_auto_extract: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(updated.memory_auto_extract);
    assert_eq!(updated.memory_extract_every, 30);

    let _ = prepare(&env.store, input("s4-preview")).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(extract_tasks().await.is_empty(), "opening/previewing old story triggers 0 calls");

    // Fallback when `memory_model` is None: uses the conversation's own profile (`p`) and `model_override`!
    let mut backlog_turn = input("s4-backlog-1");
    backlog_turn.model_override = Some("story-custom-model".into());
    backlog_turn.user_message_body = Some("오랜만에 말을 건다.".into());
    admit(&env.store, &env.mgr, backlog_turn).await.unwrap();
    phase4::reply(&server, 200, "오랜만이야!").await;
    assert_eq!(wait_task(&env, "s4-backlog-1").await.status, TaskStatus::Completed);

    // Wait for the single auto-extract request on `server` (same provider as conversation, with `story-custom-model`).
    let extract_req = phase4::reply(
        &server,
        200,
        r#"{"world_facts":[{"kind":"event","fact_key":"harbor_walk","title":"Harbor walk","detail":"They walked by the harbor."}]}"#,
    )
    .await;
    assert!(
        extract_req.contains("\"model\":\"story-custom-model\""),
        "fallback must use the conversation's model_override when memoryModel is unset: {extract_req}"
    );
    let tasks = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list.len() == 1 && list[0].status == TaskStatus::Completed {
                return list;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(tasks.len(), 1);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(extract_tasks().await.len(), 1, "at most 1 extraction per reply even when 100+ remain");
    let wm_after_first = env.store.db.execute_read(|tx| Ok(memory_core::watermarks(tx, "s", "scene")?.0)).await.unwrap();
    assert_eq!(wm_after_first, 50, "first auto-extract read oldest 50 events");

    // Advance watermark to tip so we can test adjustable threshold (`memory_extract_every = 6`)
    // AND auxiliary `memoryModel` preference AND Scenario 5 (`memorySummaries = false`).
    let tip = env
        .store
        .db
        .execute_write(|tx| {
            let tip = s::latest_channel_seq(tx, "s", "scene")?;
            tx.execute(
                "UPDATE memory_extraction_watermarks SET last_extracted_seq=? WHERE story_id='s' AND channel='scene'",
                [tip],
            )?;
            Ok(tip)
        })
        .await
        .unwrap();
    assert!(tip > 150);

    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_extract_every: Some(6),
            memory_model: Some(crate::app_settings::MemoryModelV1 {
                profile_id: "aux".into(),
                model: "aux-fast".into(),
            }),
            ..Default::default()
        })
        .unwrap();

    // 2 turns = 4 new messages (< 6) -> 0 new extract tasks.
    for n in 1..=2 {
        let id = format!("s4-under-{n}");
        let mut t = input(&id);
        t.user_message_body = Some(format!("짧은 대화 {n}"));
        admit(&env.store, &env.mgr, t).await.unwrap();
        phase4::reply(&server, 200, "응!").await;
        assert_eq!(wait_task(&env, &id).await.status, TaskStatus::Completed);
    }
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(extract_tasks().await.len(), 1, "4 < 6 threshold -> still 1 extract task total");

    // Scenario 5: If `memory_summaries` is turned off, reaching threshold 6 makes 0 extract calls.
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_summaries: Some(false),
            ..Default::default()
        })
        .unwrap();
    let mut s5 = input("s4-summaries-off");
    s5.user_message_body = Some("여섯 개째 대화지만 메모리 요약 끔.".into());
    admit(&env.store, &env.mgr, s5).await.unwrap();
    phase4::reply(&server, 200, "아무 호출 없음.").await;
    assert_eq!(wait_task(&env, "s4-summaries-off").await.status, TaskStatus::Completed);
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(extract_tasks().await.len(), 1, "memorySummaries=false -> 0 auto-extract calls");

    // Re-enable `memory_summaries`: next reply has >= 6 unextracted messages and calls `aux_server` (`aux-fast`)!
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_summaries: Some(true),
            ..Default::default()
        })
        .unwrap();
    let mut s_aux = input("s4-with-aux");
    s_aux.user_message_body = Some("다시 켠 뒤 대화.".into());
    // `memory_search` won't fire because total memories fit easily inside recall budget.
    admit(&env.store, &env.mgr, s_aux).await.unwrap();
    phase4::reply(&server, 200, "보조 모델이 정리할 거야.").await;
    assert_eq!(wait_task(&env, "s4-with-aux").await.status, TaskStatus::Completed);

    let aux_req = phase4::reply(&aux_server, 200, r#"{}"#).await;
    assert!(aux_req.contains("\"model\":\"aux-fast\""), "used configured memoryModel: {aux_req}");
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list.len() == 2 && list.iter().all(|t| t.status == TaskStatus::Completed) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage4_auto_extract_yields_to_active_reply_discards_changed_source_backs_off_on_failure_and_skips_over_budget() {
    let env = stage4_env().await;
    let reply_server = phase4::loopback(&env).await;
    let aux_server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    aux_server.set_nonblocking(true).unwrap();
    let aux_url = format!("http://{}", aux_server.local_addr().unwrap());

    env.store
        .db
        .execute_write(move |tx| {
            tx.execute(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,enabled,created_at,updated_at)
                 VALUES('aux','Aux','openai',?1,'aux-mini',16000,1000,1,0,0)",
                [aux_url],
            )?;
            for i in 0..4 {
                append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("초기 대화 {i}"),
                    DAY_MS + i * 1_000,
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();

    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_auto_extract: Some(true),
            memory_extract_every: Some(6),
            memory_model: Some(crate::app_settings::MemoryModelV1 {
                profile_id: "aux".into(),
                model: "aux-mini".into(),
            }),
            ..Default::default()
        })
        .unwrap();

    let extract_tasks = || async {
        let mut list = env
            .mgr
            .snapshot()
            .await
            .unwrap()
            .tasks
            .into_iter()
            .filter(|t| t.task_type == "memory_extract_v1")
            .collect::<Vec<_>>();
        list.sort_by_key(|t| t.created_at_ms);
        list
    };

    // Scenario 2a: Trigger auto-extract #1 (reaching 6 messages). While auto-extract #1 is in flight,
    // user sends a new message (`s4-concurrent-reply`). The user's reply MUST finish first as `Committed`
    // (NOT `HeldDraft` `"memory_changed"`!), and auto-extract #1 then commits cleanly!
    let mut trigger1 = input("s4-trigger-1");
    trigger1.user_message_body = Some("여섯 개를 채우는 말.".into());
    admit(&env.store, &env.mgr, trigger1).await.unwrap();
    phase4::reply(&reply_server, 200, "정리가 뒤에서 시작돼.").await;
    assert_eq!(wait_task(&env, "s4-trigger-1").await.status, TaskStatus::Completed);

    // Wait until auto-extract #1 is Running (waiting on `aux_server`).
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list.len() == 1 && list[0].status == TaskStatus::Running {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();

    // User speaks while auto-extract #1 is running!
    let mut concurrent = input("s4-concurrent-reply");
    concurrent.user_message_body = Some("정리 도는 중에 말을 건다!".into());
    admit(&env.store, &env.mgr, concurrent).await.unwrap();

    // Wait until `s4-concurrent-reply` is Running, then let `aux_server` return new memories FIRST!
    // Auto-extract #1 must yield finalization until `s4-concurrent-reply` commits so it doesn't cause `HeldDraft`!
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if let Some(t) = env
                .mgr
                .snapshot()
                .await
                .unwrap()
                .tasks
                .into_iter()
                .find(|t| t.request_id == "s4-concurrent-reply")
            {
                if t.status == TaskStatus::Running {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    phase4::reply(
        &aux_server,
        200,
        r#"{"world_facts":[{"kind":"event","fact_key":"concurrent_fact","title":"Concurrent","detail":"Saved without blocking reply."}]}"#,
    )
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    phase4::reply(&reply_server, 200, "내 답이 막히지 않고 바로 나간다!").await;
    let reply_done = wait_task(&env, "s4-concurrent-reply").await;
    assert_eq!(reply_done.status, TaskStatus::Completed);
    let outcome: GenerateOutcomePayloadV1 = serde_json::from_str(reply_done.result_text.as_deref().unwrap()).unwrap();
    assert!(
        matches!(outcome, GenerateOutcomePayloadV1::Committed { .. }),
        "concurrent user reply must commit cleanly, not become HeldDraft: {outcome:?}"
    );

    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list[0].status == TaskStatus::Completed {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();

    // Scenario 2b + Scenario 3: Add 4 more messages so with `s4-concurrent-reply` (2 messages) we reach 6 again.
    // While auto-extract #2 is in flight, mutate an event inside its span -> discards with `MEMORY_SOURCE_CHANGED`,
    // AND backs off for `memory_extract_every` (6) MORE messages before retrying automatically!
    let span2_event_seq = env
        .store
        .db
        .execute_write(|tx| {
            let mut last = 0;
            for i in 0..3 {
                last = append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("두 번째 구간 대화 {i}"),
                    DAY_MS + (20 + i) * 1_000,
                )?
                .seq;
            }
            Ok(last)
        })
        .await
        .unwrap();

    let mut trigger2 = input("s4-trigger-2");
    trigger2.user_message_body = Some("두 번째 자동 정리 시작.".into());
    admit(&env.store, &env.mgr, trigger2).await.unwrap();
    phase4::reply(&reply_server, 200, "정리 시작!").await;
    assert_eq!(wait_task(&env, "s4-trigger-2").await.status, TaskStatus::Completed);

    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list.len() == 2 && list[1].status == TaskStatus::Running {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();

    // Mutate an event inside the in-flight span!
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::mutate_event(tx, hook.as_ref(), "s", span2_event_seq, s::EventMutation::EditBody("원문이 중간에 바뀜".into()))?;
            Ok(())
        })
        .await
        .unwrap();

    phase4::reply(
        &aux_server,
        200,
        r#"{"world_facts":[{"kind":"event","fact_key":"stale_fact","title":"Stale","detail":"Must be discarded."}]}"#,
    )
    .await;

    let failed = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let mut list = extract_tasks().await;
            if list[1].status == TaskStatus::Failed {
                return list.remove(1);
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(failed.error.as_ref().unwrap().code, "MEMORY_SOURCE_CHANGED");

    // Scenario 3: Next 2 turns (4 messages < 6 backoff) must NOT retry auto-extract!
    for n in 1..=2 {
        let id = format!("s4-backoff-{n}");
        let mut t = input(&id);
        t.user_message_body = Some(format!("실패 뒤 대화 {n}"));
        admit(&env.store, &env.mgr, t).await.unwrap();
        phase4::reply(&reply_server, 200, "아직 재시도 안 함.").await;
        assert_eq!(wait_task(&env, &id).await.status, TaskStatus::Completed);
    }
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert_eq!(extract_tasks().await.len(), 2, "must not retry until 6 MORE messages accumulate");

    // 3rd turn reaches 6 MORE messages -> retries once! Let this one fail with HTTP 500, then verify
    // manual `memory_jobs::admit` works immediately and clears the backoff!
    let mut retry_turn = input("s4-backoff-3");
    retry_turn.user_message_body = Some("여섯 개 더 쌓여서 재시도.".into());
    admit(&env.store, &env.mgr, retry_turn).await.unwrap();
    phase4::reply(&reply_server, 200, "이제 한 번 더 시도해.").await;
    assert_eq!(wait_task(&env, "s4-backoff-3").await.status, TaskStatus::Completed);

    phase4::reply(&aux_server, 500, "server error").await;
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let list = extract_tasks().await;
            if list.len() == 3 && list[2].status == TaskStatus::Failed {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();

    // Manual extraction still works right away even during backoff!
    let manual = memory_jobs::admit(
        &env.store,
        &env.mgr,
        memory_jobs::Job::Extract(ipc::StartMemoryExtractInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            request_id: "manual-after-fail".into(),
            story_id: "s".into(),
            channel: "scene".into(),
            profile_id: "aux".into(),
            model_override: Some("aux-mini".into()),
            start_seq: None,
            end_seq: None,
            include_episode: true,
        }),
    )
    .await
    .unwrap()
    .task;
    phase4::reply(&aux_server, 200, r#"{}"#).await;
    assert_eq!(wait_task(&env, &manual.request_id).await.status, TaskStatus::Completed);

    // Scenario 4: Budget limit exceeded -> auto-extract does NOT enqueue a doomed task,
    // while manual `memory_jobs::admit` can still be submitted!
    // Switch `aux` to priced OpenAI endpoint (`gpt-4o-mini`, > 0 microusd) with daily_limit = 0
    // while `reply_server` stays free `http://127.0.0.1` so user's reply succeeds!
    let secrets = env.store.secrets.clone();
    env.store
        .db
        .execute_write(move |tx| {
            p::upsert_profile(
                tx,
                secrets.as_ref(),
                p::UpsertProviderProfileInput {
                    id: Some("aux-paid".into()),
                    name: "Aux Paid".into(),
                    provider_kind: "openai".into(),
                    base_url: Some("https://api.openai.com/v1".into()),
                    default_model: "gpt-4o-mini".into(),
                    max_context_tokens: 16_000,
                    max_output_tokens: 1_000,
                    enabled: true,
                },
            )
            .map_err(provider_error)?;
            p::set_secret(tx, secrets.as_ref(), "aux-paid", Some("sk-test-budget")).map_err(provider_error)?;
            BudgetLedger::set_policy(
                tx,
                p::BudgetPolicy {
                    daily_limit_microusd: Some(0),
                    monthly_limit_microusd: None,
                    updated_at_ms: s::now_ms(),
                },
            )
            .map_err(provider_error)?;
            for i in 0..6 {
                append_at(
                    tx,
                    "s",
                    "scene",
                    if i % 2 == 0 { "user" } else { "assistant" },
                    Some(if i % 2 == 0 { "m" } else { "y" }),
                    &["m", "y"],
                    &format!("예산 초과 구간 대화 {i}"),
                    DAY_MS + (60 + i) * 1_000,
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    env.store
        .settings
        .update(AppSettingsPatchV1 {
            memory_model: Some(crate::app_settings::MemoryModelV1 {
                profile_id: "aux-paid".into(),
                model: "gpt-4o-mini".into(),
            }),
            ..Default::default()
        })
        .unwrap();

    let before_budget_count = extract_tasks().await.len();
    let mut over_budget_turn = input("s4-over-budget");
    over_budget_turn.user_message_body = Some("예산 한도가 0일 때 대화.".into());
    admit(&env.store, &env.mgr, over_budget_turn).await.unwrap();
    phase4::reply(&reply_server, 200, "답은 나가고 자동 정리는 안 불러.").await;
    assert_eq!(wait_task(&env, "s4-over-budget").await.status, TaskStatus::Completed);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(
        extract_tasks().await.len(),
        before_budget_count,
        "over budget -> auto-extract must not enqueue or fail in background"
    );

    // Manual button submission (`memory_jobs::admit`) is still callable ("직접 누를 수는 있다").
    let manual_over = memory_jobs::admit(
        &env.store,
        &env.mgr,
        memory_jobs::Job::Extract(ipc::StartMemoryExtractInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            request_id: "manual-when-over-budget".into(),
            story_id: "s".into(),
            channel: "scene".into(),
            profile_id: "p".into(),
            model_override: None,
            start_seq: None,
            end_seq: None,
            include_episode: true,
        }),
    )
    .await
    .unwrap()
    .task;
    phase4::reply(&reply_server, 200, r#"{}"#).await;
    assert_eq!(wait_task(&env, &manual_over.request_id).await.status, TaskStatus::Completed);

    env.close().await;
}
