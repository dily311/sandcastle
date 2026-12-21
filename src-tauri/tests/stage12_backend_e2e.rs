//! Comprehensive Schema v8 end-to-end integration tests for Stage 1 & Stage 2 backend features:
//! 1. 00:00 Delayed Reply Proactive Lock (`pending_reply_scheduled` until delivered/cancelled)
//! 2. Missing CRUD (person/story/profile/era/thread read+delete/routine list+delete/annotation delete)
//! 3. Timeline cursor pagination (`before_seq` / `after_seq`) & swipe append/list + CoW isolation
//! 4. SillyTavern `.jsonl` chat import/export round-trip with swipes
//! 5. Global App Settings & Utility Prompts atomic persistence
//! 6. Entity avatar/background/expression SHA-256 asset helpers
//! 7. Slash command catalog & parsing

use provider_core::{
    delete_profile, list_profiles, upsert_profile, InMemorySecretStore, UpsertProviderProfileInput,
};
use sha2::{Digest, Sha256};
use story_core::{
    self as s, read_view as rv, schedule as q, AppendEventInput, CreatePersonInput,
    CreateStoryInput, EntityAssets, EventMutationHook, MutationContext, SchemaMigration,
    StoryDbActor, StoryTransaction, ThreadInput, UpdatePersonInput, UpdateStoryInput,
};
use tavern as t;

struct NoopHook;
impl EventMutationHook for NoopHook {
    fn before_event_mutated(
        &self,
        _: &StoryTransaction<'_>,
        _: &MutationContext<'_>,
    ) -> s::Result<()> {
        Ok(())
    }
}

fn open_full_v8_db(path: &std::path::Path) -> StoryDbActor {
    s::install_pair_digest(|bytes| Sha256::digest(bytes).into());
    let migrations = vec![
        s::STORY_MIGRATION,
        SchemaMigration {
            needs_fk_rebuild: false,
            id: 2,
            name: "0002_memory_v1",
            sql: memory_core::SCHEMA_V1_SQL,
        },
        SchemaMigration {
            needs_fk_rebuild: false,
            id: 3,
            name: "0003_provider_meta_v1",
            sql: provider_core::SCHEMA_V1_SQL,
        },
        s::GENERATION_MIGRATION,
        s::LIBRARY_MIGRATION,
        s::MEMORY_OPS_MIGRATION,
        s::SURFACES_MIGRATION,
        s::SYNC_BACKUP_MIGRATION,
    ];
    StoryDbActor::open_file(path.to_path_buf(), migrations).expect("open v8 db")
}

#[tokio::test]
async fn delayed_reply_at_midnight_blocks_proactive_until_delivered_or_cancelled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_full_v8_db(&dir.path().join("proactive_lock.db"));
    let secrets = InMemorySecretStore::default();

    db.execute_write(move |tx| {
        let me = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("me".into()),
                kind: "persona".into(),
                name: "User".into(),
                card_json: None,
                meta_json: None,
            },
        )?;
        let yuna = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("yuna".into()),
                kind: "character".into(),
                name: "Yuna".into(),
                card_json: None,
                meta_json: None,
            },
        )?;
        let prof = upsert_profile(
            tx,
            &secrets,
            UpsertProviderProfileInput {
                id: Some("prof-fake".into()),
                name: "Fake".into(),
                provider_kind: "fake".into(),
                base_url: None,
                default_model: "fake-v1".into(),
                max_context_tokens: 8192,
                max_output_tokens: 1024,
                enabled: true,
            },
        )
        .unwrap();

        let t_2300 = 1_766_271_600_000i64; // 23:00:00 UTC
        let t_2330 = t_2300 + 30 * 60_000;
        let t_2359 = t_2300 + 59 * 60_000;
        let t_0000 = t_2300 + 60 * 60_000; // 00:00:00 UTC (midnight)
        let t_0100 = t_0000 + 60 * 60_000; // 01:00:00 UTC (after cooldown)

        let st = s::create_story(
            tx,
            CreateStoryInput {
                id: Some("s-proactive".into()),
                title: "Midnight Reply Test".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: t_2300,
                clock_cap_hours: None,
                meta_json: None,
            },
        )?;
        s::add_cast_member(tx, &st.id, &yuna.id)?;
        let dm = s::canonical_pair_channel("dm", &me.id, &yuna.id)?;
        s::upsert_thread(
            tx,
            ThreadInput {
                id: None,
                story_id: st.id.clone(),
                channel: dm.clone(),
                kind: "dm".into(),
                title: "Yuna DM".into(),
                participants: vec![me.id.clone(), yuna.id.clone()],
                muted: false,
            },
        )?;
        // Enable proactive with NO quiet hours and 100% chattiness, 30-min cooldown
        q::set_policy(
            tx,
            &st.id,
            &q::Policy {
                enabled: true,
                start: 0,
                end: 0,
                cooldown: 1_800_000,
                debounce: 300_000,
                max: 5,
                chat: 1000,
            },
        )?;

        let utc = |now| q::WallClock { now, utc_offset_ms: 0 };
        let make_ev = |kind: &str| q::Event {
            id: s::new_id(),
            story: st.id.clone(),
            channel: dm.clone(),
            kind: kind.into(),
            actor: yuna.id.clone(),
            audience: vec![me.id.clone(), yuna.id.clone()],
            profile: prof.id.clone(),
            model: None,
            due: t_0000,
            real_due: t_0000,
            status: String::new(),
            reason: String::new(),
            task: None,
            seq: None,
            nudges: 0,
            created: t_2300,
            updated: t_2300,
        };

        // 1) Schedule delayed reply for 00:00
        let scheduled_reply = q::schedule_delayed_reply(tx, make_ev("delayed_reply"), t_0000, t_2300)?;
        assert_eq!(scheduled_reply.kind, "delayed_reply");
        assert_eq!(scheduled_reply.status, "pending");
        assert_eq!(scheduled_reply.real_due, t_0000);

        // 2) At 23:30 and 23:59, proactive MUST be blocked with "pending_reply_scheduled"
        let eval_2330 = q::evaluate(tx, make_ev("proactive_dm"), false, utc(t_2330), 0)?;
        assert_eq!(eval_2330.decision, "pending_reply_scheduled");
        assert!(eval_2330.event.is_none());
        assert!(eval_2330.claims.is_empty());

        let eval_2359 = q::evaluate(tx, make_ev("proactive_dm"), false, utc(t_2359), 0)?;
        assert_eq!(eval_2359.decision, "pending_reply_scheduled");
        assert!(eval_2359.claims.is_empty());

        // Not due yet at 23:59
        assert!(q::list_due_story_ids(tx, t_2359)?.is_empty());

        // 3) At 00:00, delayed reply becomes due and is claimed & delivered
        assert_eq!(q::list_due_story_ids(tx, t_0000)?, vec![st.id.clone()]);
        let claims = q::claim(tx, &st.id, t_0000, None)?;
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].id, scheduled_reply.id);

        // Even while the delayed reply is `dispatched` (in-flight), proactive stays blocked!
        let eval_inflight = q::evaluate(tx, make_ev("proactive_dm"), false, utc(t_0000 + 1_000), 0)?;
        assert_eq!(eval_inflight.decision, "pending_reply_scheduled");

        // Mark delayed reply delivered at 00:00
        assert!(q::live_gate(tx, &claims[0], utc(t_0000))?.is_none());
        assert!(q::terminal(
            tx,
            &claims[0].id,
            &claims[0].request(),
            "delivered",
            "",
            Some(1),
        )?);
        // Backdate delivered_at_ms to t_0000 so cooldown calculation at t_0100 is deterministic
        tx.execute(
            "UPDATE scheduled_events SET delivered_at_ms = ?1 WHERE id = ?2",
            s::rusqlite::params![t_0000, claims[0].id],
        )?;

        // 4) After 00:00 delivery & cooldown elapsed (01:00), proactive is unblocked again!
        let eval_0100 = q::evaluate(tx, make_ev("proactive_dm"), false, utc(t_0100), 0)?;
        assert_eq!(eval_0100.decision, "allowed_scheduled");
        assert!(eval_0100.event.is_some());

        // 5) Quiet hours and the daily cap follow the device's local day, not UTC (Seoul, UTC+9)
        let seoul = |now| q::WallClock { now, utc_offset_ms: 9 * 3_600_000 };
        let local_midnight = t_0000 + 15 * 3_600_000;
        let decide = |now| Ok::<_, s::StoryCoreError>(q::evaluate(tx, make_ev("proactive_dm"), false, seoul(now), 0)?.decision);
        tx.execute_batch("UPDATE proactive_policies SET quiet_start_minute = 1380, quiet_end_minute = 420, min_cooldown_ms = 0")?;
        assert_eq!(decide(local_midnight - 3_600_000)?, "quiet_hours");
        assert_eq!(decide(local_midnight + 7 * 3_600_000 - 1)?, "quiet_hours");
        assert_eq!(decide(local_midnight - 3_600_000 - 1)?, "allowed_scheduled");
        tx.execute_batch("UPDATE proactive_policies SET quiet_start_minute = 0, quiet_end_minute = 0, max_daily_proactive = 1;
            UPDATE scheduled_events SET status = 'cancelled' WHERE status = 'dispatched'")?;
        assert_eq!(decide(local_midnight - 1)?, "daily_cap");
        assert_eq!(decide(local_midnight)?, "allowed_scheduled");

        Ok(())
    })
    .await
    .expect("midnight delayed reply lock test passed");
}

#[tokio::test]
async fn stage12_crud_pagination_swipes_assets_and_chat_jsonl_end_to_end() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_full_v8_db(&dir.path().join("stage12.db"));
    let secrets = InMemorySecretStore::default();

    // Verify AppSettingsService atomic persistence & reset
    let settings = sandcastle_lib::app_settings::AppSettingsService::open(dir.path());
    assert_eq!(settings.get().language, "ko");
    let updated_settings = settings
        .update(sandcastle_lib::app_settings::AppSettingsPatchV1 {
            language: Some("en".into()),
            default_profile_id: Some("p1".into()),
            proactive_poll_interval_secs: Some(45),
            utility_prompts: Some(sandcastle_lib::app_settings::UtilityPromptsPatchV1 {
                ghostwrite: Some("Custom ghostwrite prompt".into()),
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(updated_settings.language, "en");
    assert_eq!(updated_settings.proactive_poll_interval_secs, 45);
    assert_eq!(
        updated_settings.utility_prompts.ghostwrite,
        "Custom ghostwrite prompt"
    );
    let reopened = sandcastle_lib::app_settings::AppSettingsService::open(dir.path());
    assert_eq!(reopened.get().language, "en");
    assert_eq!(
        reopened.get().utility_prompts.ghostwrite,
        "Custom ghostwrite prompt"
    );
    let reset = reopened.reset_utility_prompts().unwrap();
    assert_ne!(reset.utility_prompts.ghostwrite, "Custom ghostwrite prompt");

    db.execute_write(move |tx| {
        let me = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("me".into()),
                kind: "persona".into(),
                name: "Player".into(),
                card_json: None,
                meta_json: None,
            },
        )?;
        let yuna = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("yuna".into()),
                kind: "character".into(),
                name: "Yuna".into(),
                card_json: None,
                meta_json: None,
            },
        )?;

        // 1) Update Person & Story + SHA-256 Asset Helpers
        let yuna_u = s::update_person(
            tx,
            UpdatePersonInput {
                id: yuna.id.clone(),
                name: Some("Yuna Han".into()),
                card_json: None,
                meta_json: Some(r#"{"tags":["harbor"]}"#.into()),
            },
        )?;
        assert_eq!(yuna_u.name, "Yuna Han");
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let yuna_assets = s::set_person_assets(
            tx,
            &yuna.id,
            &EntityAssets {
                avatar_blob_sha256: Some(sha_a.clone()),
                background_blob_sha256: None,
                expressions: vec![("smile".into(), sha_b.clone())],
            },
        )?;
        let meta_val: serde_json::Value = serde_json::from_str(&yuna_assets.meta_json).unwrap();
        assert_eq!(meta_val["assets"]["avatarBlobSha256"], sha_a);
        assert_eq!(meta_val["assets"]["expressions"]["smile"], sha_b);
        assert_eq!(meta_val["tags"][0], "harbor"); // preserved existing meta!

        let st = s::create_story(
            tx,
            CreateStoryInput {
                id: Some("st-1".into()),
                title: "Original Title".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: 1_766_210_400_000,
                clock_cap_hours: None,
                meta_json: None,
            },
        )?;
        let st_u = s::update_story(
            tx,
            UpdateStoryInput {
                id: st.id.clone(),
                title: Some("Updated Title".into()),
                persona_id: None,
                clear_persona: false,
                meta_json: None,
            },
        )?;
        assert_eq!(st_u.title, "Updated Title");
        let st_assets = s::set_story_assets(
            tx,
            &st.id,
            &EntityAssets {
                avatar_blob_sha256: None,
                background_blob_sha256: Some(sha_b.clone()),
                expressions: vec![],
            },
        )?;
        assert!(st_assets.meta_json.contains(&sha_b));

        // 2) Provider Profile Delete (unreferenced -> deleted)
        let p_temp = upsert_profile(
            tx,
            &secrets,
            UpsertProviderProfileInput {
                id: Some("prof-temp".into()),
                name: "Temp".into(),
                provider_kind: "fake".into(),
                base_url: None,
                default_model: "fake-v1".into(),
                max_context_tokens: 4096,
                max_output_tokens: 512,
                enabled: true,
            },
        )
        .unwrap();
        let del_res = delete_profile(tx, &secrets, &p_temp.id).unwrap();
        assert!(del_res.deleted);
        assert!(list_profiles(tx, &secrets).unwrap().is_empty());

        // 3) Era get, Thread mark_read & delete, Routine list & delete, Annotation delete
        assert_eq!(s::get_era(tx, &st.id)?.era_skin, "modern");
        s::set_era(tx, &st.id, "historical_letter", r#"{"dm":"Letter"}"#)?;
        assert_eq!(s::get_era(tx, &st.id)?.era_skin, "historical_letter");

        s::add_cast_member(tx, &st.id, &yuna.id)?;
        let dm = s::canonical_pair_channel("dm", &me.id, &yuna.id)?;
        let thread = s::upsert_thread(
            tx,
            ThreadInput {
                id: None,
                story_id: st.id.clone(),
                channel: dm.clone(),
                kind: "dm".into(),
                title: "DM".into(),
                participants: vec![me.id.clone(), yuna.id.clone()],
                muted: false,
            },
        )?;
        let dm_ev = s::append_event(
            tx,
            AppendEventInput {
                story_id: st.id.clone(),
                uid: None,
                channel: dm.clone(),
                kind: "assistant".into(),
                actor_id: Some(yuna.id.clone()),
                place: None,
                body: "Unread message!".into(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                at_ms: None,
                meta_json: None,
            },
        )?;
        let listed = s::list_threads(tx, &st.id, &me.id)?;
        assert_eq!(listed[0].unread, 1);
        let read_thread = s::mark_thread_read(
            tx,
            &st.id,
            thread.input.id.as_deref().unwrap(),
            &me.id,
            None,
        )?;
        assert_eq!(read_thread.unread, 0);
        assert_eq!(read_thread.last, dm_ev.seq);
        s::delete_thread(tx, &st.id, thread.input.id.as_deref().unwrap())?;
        assert!(s::list_threads(tx, &st.id, &me.id)?.is_empty());

        q::upsert_routine(
            tx,
            &st.id,
            &yuna.id,
            &q::Routine {
                id: "r1".into(),
                precedence: "r1".into(),
                scope: "*".into(),
                mask: 0b111_1111,
                start: 540,
                end: 1080,
                status: "busy".into(),
                place: "Harbor".into(),
                label: "Work".into(),
            },
        )?;
        assert_eq!(q::list_routines(tx, &st.id, Some(&yuna.id))?.len(), 1);
        q::delete_routine(tx, &st.id, "r1")?;
        assert!(q::list_routines(tx, &st.id, None)?.is_empty());

        let ann = rv::annotate(
            tx,
            rv::Annotation {
                id: "ann-1".into(),
                story: st.id.clone(),
                viewer: me.id.clone(),
                seq: dm_ev.seq,
                kind: "bookmark".into(),
                start: None,
                end: None,
                color: "amber".into(),
                note: "Important".into(),
                created: 0,
                updated: 0,
            },
        )?;
        assert_eq!(rv::snapshot(tx, &st.id, &me.id)?.annotations.len(), 1);
        rv::delete_annotation(tx, &st.id, &me.id, &ann.id)?;
        assert!(rv::snapshot(tx, &st.id, &me.id)?.annotations.is_empty());

        // 4) Timeline Cursor Pagination & Swipe Append/List + CoW Fork Isolation
        let mut scene_seqs = Vec::new();
        for i in 1..=12 {
            let ev = s::append_event(
                tx,
                AppendEventInput {
                    story_id: st.id.clone(),
                    uid: None,
                    channel: "scene".into(),
                    kind: if i % 2 == 0 { "assistant" } else { "user" }.into(),
                    actor_id: Some(if i % 2 == 0 { yuna.id.clone() } else { me.id.clone() }),
                    place: None,
                    body: format!("Scene line #{i}"),
                    audience_ids: vec![me.id.clone(), yuna.id.clone()],
                    at_ms: Some(1_766_210_400_000 + i * 60_000),
                    meta_json: None,
                },
            )?;
            scene_seqs.push(ev.seq);
        }
        let p1 = s::timeline_page(
            tx,
            &st.id,
            Some("scene"),
            std::slice::from_ref(&me.id),
            None,
            None,
            5,
        )?;
        assert_eq!(p1.events.len(), 5);
        assert!(p1.has_more);
        assert_eq!(p1.events.last().unwrap().body, "Scene line #12");

        let p2 = s::timeline_page(
            tx,
            &st.id,
            Some("scene"),
            std::slice::from_ref(&me.id),
            p1.next_before_seq,
            None,
            5,
        )?;
        assert_eq!(p2.events.len(), 5);
        assert!(p2.has_more);
        assert_eq!(p2.events.last().unwrap().body, "Scene line #7");

        let p3 = s::timeline_page(
            tx,
            &st.id,
            Some("scene"),
            std::slice::from_ref(&me.id),
            p2.next_before_seq,
            None,
            5,
        )?;
        assert_eq!(p3.events.len(), 2);
        assert!(!p3.has_more);
        assert_eq!(p3.events.first().unwrap().body, "Scene line #1");

        // Forward cursor check
        let fwd = s::timeline_page(
            tx,
            &st.id,
            Some("scene"),
            std::slice::from_ref(&me.id),
            None,
            Some(scene_seqs[4]),
            4,
        )?;
        assert_eq!(fwd.events.len(), 4);
        assert!(fwd.has_more);
        assert_eq!(fwd.events.first().unwrap().body, "Scene line #6");

        // Append swipe on last scene event & verify fork isolation
        let target_seq = *scene_seqs.last().unwrap();
        let fork = s::fork_story(tx, &st.id, target_seq, "Swipe Fork")?;
        let (swiped_fork, idx) = s::append_swipe(
            tx,
            &NoopHook,
            &fork.id,
            target_seq,
            "Alternative Scene line #12".into(),
        )?;
        assert_eq!(idx, 1);
        assert_eq!(swiped_fork.body, "Alternative Scene line #12");
        assert_eq!(s::list_swipes(tx, &fork.id, target_seq)?.len(), 2);
        // Parent remains untouched!
        assert_eq!(s::winner(tx, &st.id, target_seq)?.body, "Scene line #12");

        // 5) Chat JSONL round-trip with swipes
        let fork_tl = s::timeline(tx, &fork.id, Some("scene"), std::slice::from_ref(&me.id), 50)?;
        let export_log = t::TavernChatLog {
            header: t::TavernChatHeader {
                user_name: "Player".into(),
                character_name: "Yuna Han".into(),
                create_date: None,
                chat_metadata: serde_json::json!({}),
            },
            messages: fork_tl
                .events
                .into_iter()
                .map(|ev| {
                    let sw = s::list_swipes(tx, &fork.id, ev.seq).unwrap_or_default();
                    let active = sw.iter().position(|x| x.is_active).unwrap_or(0);
                    t::TavernChatMessage {
                        name: ev.actor_name.unwrap_or_default(),
                        is_user: ev.kind == "user",
                        is_system: ev.kind == "system",
                        send_date: Some(ev.at_ms.to_string()),
                        mes: ev.body,
                        swipes: sw.into_iter().map(|x| x.body).collect(),
                        swipe_id: active,
                        at_ms: Some(ev.at_ms),
                    }
                })
                .collect(),
        };
        let jsonl = t::export_chat_jsonl(&export_log).unwrap();
        let reparsed = t::parse_chat_jsonl(jsonl.as_bytes()).unwrap();
        assert_eq!(reparsed.messages.len(), 12);
        assert_eq!(reparsed.messages.last().unwrap().swipes.len(), 2);
        assert_eq!(reparsed.messages.last().unwrap().swipe_id, 1);

        // 6) Slash catalog sanity
        assert!(t::slash_command_catalog().len() >= 16);
        assert_eq!(
            t::parse_slash_command("/clock +2h").unwrap().name,
            "clock"
        );

        Ok(())
    })
    .await
    .expect("stage 1 & 2 backend e2e pass");
}
