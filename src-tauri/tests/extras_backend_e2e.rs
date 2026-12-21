//! End-to-end Schema v8 integration tests for the 6 extended v3 backend features:
//! 1. Global cross-story FTS5 + 1–2 char search (with viewer isolation & CoW forks)
//! 2. Trash listing, restore, and 30-day permanent purge (FK- & CoW-safe, PII scrubbing)
//! 3. SillyTavern character JSON/PNG, lorebook JSON, and bundle export round-trips
//! 4. Direct multi-bot cast (`story_cast`) management
//! 5. Structured SNS feed posts, comments, reaction toggles, and fork isolation
//! 6. Persisted chapters, short-term intent/rule expiry, ReadView integration, and idempotent auto-split

use memory_core::{
    list_authorized_memories, upsert_short_term, MemoryMutationHook,
    UpsertShortTermNoteInput,
};
use sha2::{Digest, Sha256};
use story_core::{
    self as s, read_view as rv, AppendEventInput, CreatePersonInput, CreateStoryInput,
    EventMutationHook, LibraryInput, MutationContext, SchemaMigration, SnsCommentInput,
    SnsPostInput, StoryDbActor, StoryTransaction,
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
async fn extras_all_six_features_end_to_end_on_schema_v8() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_full_v8_db(&dir.path().join("extras_e2e.db"));

    db.execute_write(|tx| {
        // Seed persona + 2 characters + 1 disposable character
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
        let yuna_card = t::Card {
            name: "Yuna".into(),
            description: "Harbor lighthouse keeper".into(),
            personality: "Calm and observant".into(),
            scenario: "Foggy autumn night at Pier 7".into(),
            first_mes: "The beacon flickers in the mist.".into(),
            alternate_greetings: vec!["Did you hear the foghorn?".into()],
            mes_example: String::new(),
            system_prompt: "Stay grounded.".into(),
            post_history_instructions: String::new(),
            creator_notes: "v3 export test".into(),
            tags: vec!["harbor".into(), "mystery".into()],
            character_book: None,
            regex_scripts: Vec::new(),
        };
        let yuna = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("yuna".into()),
                kind: "character".into(),
                name: "Yuna".into(),
                card_json: Some(serde_json::to_string(&yuna_card).unwrap()),
                meta_json: None,
            },
        )?;
        let minji = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("minji".into()),
                kind: "character".into(),
                name: "Minji".into(),
                card_json: None,
                meta_json: None,
            },
        )?;
        let disposable = s::create_person(
            tx,
            CreatePersonInput {
                id: Some("disp".into()),
                kind: "character".into(),
                name: "Temporary NPC".into(),
                card_json: None,
                meta_json: None,
            },
        )?;

        // Seed lorebook owned by Yuna + global lorebook
        let lore_data = t::Lorebook {
            entries: vec![
                t::LoreEntry {
                    uid: "10".into(),
                    keys: vec!["등대".into(), "beacon".into()],
                    secondary_keys: vec![],
                    comment: "Lighthouse".into(),
                    content: "Built in 1894 above the shoals.".into(),
                    constant: false,
                    selective: false,
                    selective_logic: 0,
                    order: 100,
                    enabled: true,
                    position: serde_json::Value::Null,
                    depth: None,
                },
                t::LoreEntry {
                    uid: "2".into(),
                    keys: vec!["harbor".into()],
                    secondary_keys: vec![],
                    comment: "Harbor".into(),
                    content: "Fog rolls in every evening.".into(),
                    constant: true,
                    selective: false,
                    selective_logic: 0,
                    order: 100,
                    enabled: true,
                    position: serde_json::Value::Null,
                    depth: None,
                },
            ],
        };
        let char_lore = s::library_upsert(
            tx,
            LibraryInput {
                id: Some("lore-yuna".into()),
                kind: "lorebook".into(),
                name: "Harbor Lore".into(),
                scope: "character".into(),
                scope_id: Some(yuna.id.clone()),
                enabled: true,
                sort_order: 0,
                data_json: serde_json::to_string(&lore_data).unwrap(),
                raw_json: None,
            },
        )?;

        // 1) Tavern Character (JSON v2/v3, PNG v2/v3), Lorebook, and Bundle Export round-trip
        let lore_json = t::export_lorebook_json(&lore_data).unwrap();
        let parsed_lore = t::parse_lorebook(lore_json.as_bytes()).unwrap();
        assert_eq!(parsed_lore.entries.len(), 2);

        let mut exported_card = yuna_card;
        exported_card.character_book = Some(lore_data);
        let png_v3 = t::export_card_png(&exported_card, None, true).unwrap();
        let parsed_png = t::parse_card(&png_v3).unwrap();
        assert_eq!(parsed_png.name, "Yuna");
        assert_eq!(parsed_png.character_book.as_ref().unwrap().entries.len(), 2);
        // Numeric UID tie-breaker order: uid "2" comes before uid "10" at equal order=100
        assert_eq!(parsed_png.character_book.as_ref().unwrap().entries[0].uid, "2");

        let bundle = t::TavernBundle {
            format: "sandcastle_tavern_bundle_v1".into(),
            format_version: 1,
            exported_at_ms: s::now_ms(),
            character_card: t::export_card_value(&exported_card, true).unwrap(),
            character_png_b64: Some(t::encode_base64(&png_v3)),
            lorebooks: vec![t::ExportedLorebookEntry {
                id: char_lore.id.clone(),
                name: char_lore.name.clone(),
                data: serde_json::from_str(&lore_json).unwrap(),
            }],
            regex_scripts: vec![],
        };
        let bundle_str = t::export_bundle_json(&bundle).unwrap();
        let bundle_parsed: t::TavernBundle = serde_json::from_str(&bundle_str).unwrap();
        assert_eq!(bundle_parsed.format, "sandcastle_tavern_bundle_v1");
        assert_eq!(bundle_parsed.lorebooks.len(), 1);

        // 2) Stories + Direct Multi-Bot Cast Management
        let t0 = 1_766_210_400_000i64;
        let s1 = s::create_story(
            tx,
            CreateStoryInput {
                id: Some("story-1".into()),
                title: "Harbor Watch".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: t0,
                clock_cap_hours: None,
                meta_json: None,
            },
        )?;
        let s2 = s::create_story(
            tx,
            CreateStoryInput {
                id: Some("story-2".into()),
                title: "Citadel Echo".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: t0,
                clock_cap_hours: None,
                meta_json: None,
            },
        )?;

        let cast = s::add_cast_member(tx, &s1.id, &yuna.id)?;
        assert_eq!(cast.len(), 2);
        let cast = s::add_cast_member(tx, &s1.id, &minji.id)?;
        assert_eq!(cast.len(), 3);
        assert!(s::remove_cast_member(tx, &s1.id, &me.id).is_err());
        let cast = s::remove_cast_member(tx, &s1.id, &minji.id)?;
        assert_eq!(cast.len(), 2);

        // 3) Global Cross-Story Search (2-char Korean + 3+ char FTS5 + viewer isolation)
        let e1 = s::append_event(
            tx,
            AppendEventInput {
                story_id: s1.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "user".into(),
                actor_id: Some(me.id.clone()),
                place: Some("Pier 7".into()),
                body: "등대 불빛이 안개 너머로 보였다".into(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                at_ms: Some(t0),
                meta_json: None,
            },
        )?;
        s::append_event(
            tx,
            AppendEventInput {
                story_id: s2.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "user".into(),
                actor_id: Some(me.id.clone()),
                place: None,
                body: "먼 등대 신호가 반짝였다".into(),
                audience_ids: vec![me.id.clone()],
                at_ms: Some(t0),
                meta_json: None,
            },
        )?;
        let hits_me = s::search_global(tx, "등대", std::slice::from_ref(&me.id), 20)?;
        assert_eq!(hits_me.len(), 2);
        // Yuna only witnessed story-1, so viewer isolation blocks story-2 hit
        let hits_yuna = s::search_global(tx, "등대", std::slice::from_ref(&yuna.id), 20)?;
        assert_eq!(hits_yuna.len(), 1);
        assert_eq!(hits_yuna[0].story_id, s1.id);

        // 4) Structured SNS Feed + CoW Fork Isolation
        let post = s::sns_create_post(
            tx,
            SnsPostInput {
                story_id: s1.id.clone(),
                channel: "feed".into(),
                actor_id: yuna.id.clone(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                body: "Harbor fog cleared at sunrise!".into(),
                tags: vec!["harbor".into(), "sunrise".into()],
                repost_of_seq: None,
                at_ms: Some(t0 + 60_000),
            },
        )?;
        s::sns_create_comment(
            tx,
            SnsCommentInput {
                story_id: s1.id.clone(),
                channel: "feed".into(),
                parent_event_seq: post.seq,
                actor_id: me.id.clone(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                body: "On my way with coffee.".into(),
                at_ms: Some(t0 + 120_000),
            },
        )?;
        s::sns_toggle_reaction(tx, &NoopHook, &s1.id, post.seq, &me.id, "heart")?;
        let fork = s::fork_story(tx, &s1.id, post.seq + 1, "Harbor Fork")?;
        // Toggle reaction OFF only on the fork; parent must keep its "heart"!
        s::sns_toggle_reaction(tx, &NoopHook, &fork.id, post.seq, &me.id, "heart")?;
        let parent_feed = s::sns_list_feed(tx, &s1.id, "feed", std::slice::from_ref(&me.id), 20)?;
        let fork_feed = s::sns_list_feed(tx, &fork.id, "feed", std::slice::from_ref(&me.id), 20)?;
        assert_eq!(parent_feed[0].reactions.get("heart"), Some(&vec!["me".to_owned()]));
        assert!(!fork_feed[0].reactions.contains_key("heart"));

        // 5) Persisted Chapters + Short-Term `intent`/`rule` Expiry + ReadView Chapter Break
        upsert_short_term(
            tx,
            UpsertShortTermNoteInput {
                note_key: "st.intent".into(),
                story_id: s1.id.clone(),
                origin_seq: Some(e1.seq),
                kind: "intent".into(),
                body: "Meet Yuna before fog thickens".into(),
                witness_ids: Some(vec![me.id.clone(), yuna.id.clone()]),
                pinned: Some(false),
            },
        )
        .unwrap();
        upsert_short_term(
            tx,
            UpsertShortTermNoteInput {
                note_key: "st.pinned".into(),
                story_id: s1.id.clone(),
                origin_seq: Some(e1.seq),
                kind: "rule".into(),
                body: "Never extinguish the main lantern".into(),
                witness_ids: Some(vec![me.id.clone(), yuna.id.clone()]),
                pinned: Some(true),
            },
        )
        .unwrap();

        s::append_event(
            tx,
            AppendEventInput {
                story_id: s1.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "assistant".into(),
                actor_id: Some(yuna.id.clone()),
                place: Some("Lighthouse Top".into()),
                body: "Eight hours later, the storm finally broke.".into(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                at_ms: Some(t0 + 8 * 3_600_000),
                meta_json: None,
            },
        )?;

        let (auto_chapters, expired_count) =
            s::auto_split_chapters(tx, &MemoryMutationHook, &s1.id, &[me.id.clone(), yuna.id.clone()], 6, 40)?;
        assert_eq!(auto_chapters.len(), 1);
        assert_eq!(expired_count, 1, "unpinned intent should expire while pinned rule survives");
        let auth_mem =
            list_authorized_memories(tx, &s1.id, std::slice::from_ref(&me.id), false, false, &[], false)
                .unwrap();
        assert_eq!(auth_mem.short_term_notes.len(), 1);
        assert_eq!(auth_mem.short_term_notes[0].note_key, "st.pinned");

        // Second auto_split_chapters must be strictly idempotent
        let (auto_again, _) =
            s::auto_split_chapters(tx, &MemoryMutationHook, &s1.id, &[me.id.clone(), yuna.id.clone()], 6, 40)?;
        assert!(auto_again.is_empty());

        // Rename chapter and confirm ReadView breaks on it
        let renamed = s::rename_chapter(
            tx,
            &NoopHook,
            &s1.id,
            auto_chapters[0].seq,
            "Chapter 2 — After the Storm",
        )?;
        assert_eq!(renamed.title, "Chapter 2 — After the Storm");
        let rv_snap = rv::snapshot(tx, &s1.id, &me.id)?;
        assert!(rv_snap.chapters.len() >= 2);
        assert!(rv_snap.chapters.iter().any(|ch| {
            ch.first()
                .is_some_and(|ev| ev.kind == "chapter" && ev.body == "Chapter 2 — After the Storm")
        }));

        // 6) Trash list, restore, and 30-day permanent purge (referenced vs unreferenced + CoW child survival)
        let d_disp = s::soft_delete(tx, "person", &disposable.id)?;
        s::soft_delete(tx, "person", &yuna.id)?; // referenced by events -> must scrub, not break FK!
        s::soft_delete(tx, "story", &s1.id)?; // parent of `fork` -> must preserve fork integrity!
        s::soft_delete(tx, "story", &s2.id)?;
        s::library_soft_delete(tx, &char_lore.id)?;

        let trash_before = s::list_trash(tx, s::DEFAULT_TRASH_RETENTION_DAYS, d_disp)?;
        assert_eq!(trash_before.len(), 5);

        // Restore s2 before purge
        s::restore_trash(tx, "story", &s2.id)?;
        assert!(s::story(tx, &s2.id).is_ok());

        let after_31d = d_disp + 31 * 86_400_000;
        let expired = s::PurgeScope::Expired { retention_days: s::DEFAULT_TRASH_RETENTION_DAYS, now: after_31d };
        let mut purge_res = s::TrashPurgeResult::default();
        for item in s::trash_in_scope(tx, expired)? {
            purge_res += s::purge_trash_item(tx, &MemoryMutationHook, &item)?;
        }
        assert_eq!(purge_res.purged_stories, 1); // s1
        assert_eq!(purge_res.purged_people, 1); // disposable hard-deleted
        assert_eq!(purge_res.scrubbed_referenced_people, 1); // yuna PII-scrubbed cleanly
        assert_eq!(purge_res.purged_library_items, 1); // char_lore hard-deleted
        // Live child fork must still read cleanly!
        let fork_tl = s::timeline(tx, &fork.id, None, std::slice::from_ref(&me.id), 50)?;
        assert!(!fork_tl.events.is_empty());

        Ok(())
    })
    .await
    .expect("all 6 extended features e2e pass");
}
