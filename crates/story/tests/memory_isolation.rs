//! Automated integration tests for Phase 3.5:
//! 3-Layer / 3-Tier Memory Branch CoW Isolation & Short-Term Note Witness Isolation (S10-A1 ~ S10-A7).

use story::{ClockDriver, MemoryOp, NewArcBlock, NewEvent, Result, Store, StoryInfo};

const NOW: &str = "2026-12-01T12:00:00Z";

fn msg<'a>(body: &'a str, audience: &'a [&'a str]) -> NewEvent<'a> {
    NewEvent::new(NOW, "scene", "message", body, audience).actor("a")
}

fn setup_story() -> Result<Store> {
    let mut db = Store::in_memory()?;
    db.add_person("a", "persona", "User")?;
    db.add_person("yuna", "character", "Yuna")?;
    db.add_person("minji", "character", "Minji")?;
    db.create_scene_story(
        &StoryInfo {
            id: "A".into(),
            title: "Main Story".into(),
            pinned: false,
            persona: Some("a".into()),
            people: vec!["yuna".into(), "minji".into()],
            preset: None,
            profile: None,
        },
        NOW,
    )?;
    db.set_clock_driver("A", ClockDriver::Manual, NOW)?;
    Ok(db)
}

struct SeedIds {
    note_id: String,
    ep_id: String,
    fact_id: String,
    belief_id: String,
    char_mem_id: String,
    arc_id: String,
    block_id: String,
}

fn seed_all_seven_memories(db: &mut Store, story: &str) -> Result<SeedIds> {
    for i in 1..=5 {
        db.append(story, msg(&format!("Event {i}"), &["a", "yuna"]))?;
    }
    let note = db
        .upsert_short_term_note(story, "goal", "g_trip", "Original goal body", "active", Some(3), Some(1), false)?
        .unwrap();
    let ep = db.record_episode(story, 1, 3, "2026-12-01", "Ep1", "Original episode summary", &[], &["a", "yuna"], "ep1h", false)?;
    let fact = db
        .upsert_world_fact(
            story,
            "promise",
            "k_cafe",
            "Cafe Promise",
            "ongoing",
            "Original fact detail",
            Some(3),
            "2026-12-01",
            false,
            &["a", "yuna"],
            false,
        )?
        .unwrap();
    let belief = db
        .upsert_character_belief(
            story,
            "yuna",
            "k_time",
            "Original belief value",
            "detail",
            "witnessed",
            Some(&fact.id),
            Some(3),
            false,
            false,
        )?
        .unwrap();
    let char_mem = db
        .apply_character_memory_op(
            story,
            "yuna",
            "k_feel",
            MemoryOp::Create,
            "Original memory summary",
            "warm",
            "",
            Some(3),
            "2026-12-01",
            false,
            false,
        )?
        .unwrap();
    let arc = db.record_arc(
        story,
        2,
        1,
        3,
        "2026-12-01",
        "2026-12-01",
        "Arc 1",
        &[NewArcBlock {
            witnesses: &["a", "yuna"],
            summary: "Original arc block summary",
            quotes: &[],
            source_hash: "a1h",
            source_edges: &[("episode", &ep.id)],
            event_seqs: &[3],
        }],
        false,
    )?;
    Ok(SeedIds {
        note_id: note.id,
        ep_id: ep.id,
        fact_id: fact.id,
        belief_id: belief.id,
        char_mem_id: char_mem.id,
        arc_id: arc.id,
        block_id: arc.blocks[0].id.clone(),
    })
}

fn assert_original_state(db: &Store, branch: &str) -> Result<()> {
    let notes = db.list_short_term_notes(branch, false)?;
    assert_eq!(notes.len(), 1, "{branch}: short_term_note count");
    assert_eq!(notes[0].body, "Original goal body", "{branch}: note body");
    assert!(!notes[0].pinned, "{branch}: note pinned");

    let eps = db.list_episodes(branch, Some(&["a", "yuna"]))?;
    assert_eq!(eps.len(), 1, "{branch}: episode count");
    assert_eq!(eps[0].summary, "Original episode summary", "{branch}: ep summary");
    assert!(!eps[0].pinned, "{branch}: ep pinned");

    let facts = db.list_world_facts(branch, Some(&["a", "yuna"]))?;
    assert_eq!(facts.len(), 1, "{branch}: fact count");
    assert_eq!(facts[0].detail, "Original fact detail", "{branch}: fact detail");
    assert!(!facts[0].pinned, "{branch}: fact pinned");

    let beliefs = db.list_character_beliefs(branch, "yuna")?;
    assert_eq!(beliefs.len(), 1, "{branch}: belief count");
    assert_eq!(beliefs[0].value, "Original belief value", "{branch}: belief value");
    assert!(!beliefs[0].pinned, "{branch}: belief pinned");

    let mems = db.list_character_memories(branch, "yuna", false)?;
    assert_eq!(mems.len(), 1, "{branch}: char_mem count");
    assert_eq!(mems[0].summary, "Original memory summary", "{branch}: char_mem summary");
    assert!(!mems[0].pinned, "{branch}: char_mem pinned");

    let arcs = db.list_arcs(branch, Some(2), Some(&["a", "yuna"]), false)?;
    assert_eq!(arcs.len(), 1, "{branch}: arc count");
    assert!(!arcs[0].pinned, "{branch}: arc pinned");
    assert_eq!(arcs[0].blocks.len(), 1, "{branch}: arc_block count");
    assert_eq!(arcs[0].blocks[0].summary, "Original arc block summary", "{branch}: arc_block summary");
    assert!(!arcs[0].blocks[0].pinned, "{branch}: arc_block pinned");
    Ok(())
}

/// S10-A1: Child branch B edits, pins, and suppresses all 7 inherited memory kinds.
/// Parent A and sibling B2 must observe ZERO changes.
#[test]
fn s10_a1_child_branch_edit_pin_suppress_all_7_types_zero_parent_or_sibling_pollution() -> Result<()> {
    let mut db = setup_story()?;
    let ids = seed_all_seven_memories(&mut db, "A")?;

    let b = db.fork("A", 5, NOW)?;
    let b2 = db.fork("A", 5, NOW)?;

    // Edit & pin all 7 memory tables on child B.
    db.edit_memory_item(&b, "short_term_notes", &ids.note_id, "B edited goal")?;
    db.pin_memory(&b, "short_term_notes", &ids.note_id, true)?;

    db.edit_memory_item(&b, "episodes", &ids.ep_id, "B edited episode")?;
    db.pin_memory(&b, "episodes", &ids.ep_id, true)?;

    db.edit_memory_item(&b, "world_facts", &ids.fact_id, "B edited fact")?;
    db.pin_memory(&b, "world_facts", &ids.fact_id, true)?;

    db.edit_memory_item(&b, "character_beliefs", &ids.belief_id, "B edited belief")?;
    db.pin_memory(&b, "character_beliefs", &ids.belief_id, true)?;

    db.edit_memory_item(&b, "character_memories", &ids.char_mem_id, "B edited char_mem")?;
    db.pin_memory(&b, "character_memories", &ids.char_mem_id, true)?;

    db.pin_memory(&b, "arcs", &ids.arc_id, true)?;
    db.edit_arc_block(&b, &ids.block_id, "B edited arc_block")?;
    db.pin_memory(&b, "arc_blocks", &ids.block_id, true)?;

    // Verify B sees all edits & pins.
    assert_eq!(db.list_short_term_notes(&b, false)?[0].body, "B edited goal");
    assert!(db.list_short_term_notes(&b, false)?[0].pinned);
    assert_eq!(db.list_episodes(&b, Some(&["a", "yuna"]))?[0].summary, "B edited episode");
    assert!(db.list_episodes(&b, Some(&["a", "yuna"]))?[0].pinned);
    assert_eq!(db.list_world_facts(&b, Some(&["a", "yuna"]))?[0].detail, "B edited fact");
    assert!(db.list_world_facts(&b, Some(&["a", "yuna"]))?[0].pinned);
    assert_eq!(db.list_character_beliefs(&b, "yuna")?[0].value, "B edited belief");
    assert!(db.list_character_beliefs(&b, "yuna")?[0].pinned);
    assert_eq!(db.list_character_memories(&b, "yuna", false)?[0].summary, "B edited char_mem");
    assert!(db.list_character_memories(&b, "yuna", false)?[0].pinned);
    let b_arcs = db.list_arcs(&b, Some(2), Some(&["a", "yuna"]), false)?;
    assert!(b_arcs[0].pinned);
    assert_eq!(b_arcs[0].blocks[0].summary, "B edited arc_block");
    assert!(b_arcs[0].blocks[0].pinned);

    // Parent A and sibling B2 have ZERO changes!
    assert_original_state(&db, "A")?;
    assert_original_state(&db, &b2)?;

    // Now suppress all 7 memory tables on child B.
    db.suppress_memory(&b, "short_term_notes", &ids.note_id)?;
    db.suppress_memory(&b, "episodes", &ids.ep_id)?;
    db.suppress_memory(&b, "world_facts", &ids.fact_id)?;
    db.suppress_memory(&b, "character_beliefs", &ids.belief_id)?;
    db.suppress_memory(&b, "character_memories", &ids.char_mem_id)?;
    db.suppress_memory(&b, "arc_blocks", &ids.block_id)?;
    db.suppress_memory(&b, "arcs", &ids.arc_id)?;

    assert!(db.list_short_term_notes(&b, false)?.is_empty());
    assert!(db.list_episodes(&b, Some(&["a", "yuna"]))?.is_empty());
    assert!(db.list_world_facts(&b, Some(&["a", "yuna"]))?.is_empty());
    assert!(db.list_character_beliefs(&b, "yuna")?.is_empty());
    assert!(db.list_character_memories(&b, "yuna", false)?.is_empty());
    assert!(db.list_arcs(&b, Some(2), Some(&["a", "yuna"]), false)?.is_empty());

    // Parent A and sibling B2 are STILL 100% intact!
    assert_original_state(&db, "A")?;
    assert_original_state(&db, &b2)?;
    Ok(())
}

/// S10-A2: Parent branch A edits, pins, and suppresses all 7 memory kinds AFTER child B forked at seq=5.
/// Child B must keep 100% of the original memories intact.
#[test]
fn s10_a2_parent_edit_pin_suppress_all_7_types_preserves_forked_child() -> Result<()> {
    let mut db = setup_story()?;
    let ids = seed_all_seven_memories(&mut db, "A")?;

    let b = db.fork("A", 5, NOW)?;

    // Edit & pin all 7 on parent A.
    db.edit_memory_item("A", "short_term_notes", &ids.note_id, "A mutated goal")?;
    db.pin_memory("A", "short_term_notes", &ids.note_id, true)?;
    db.edit_memory_item("A", "episodes", &ids.ep_id, "A mutated episode")?;
    db.pin_memory("A", "episodes", &ids.ep_id, true)?;
    db.edit_memory_item("A", "world_facts", &ids.fact_id, "A mutated fact")?;
    db.pin_memory("A", "world_facts", &ids.fact_id, true)?;
    db.edit_memory_item("A", "character_beliefs", &ids.belief_id, "A mutated belief")?;
    db.pin_memory("A", "character_beliefs", &ids.belief_id, true)?;
    db.edit_memory_item("A", "character_memories", &ids.char_mem_id, "A mutated char_mem")?;
    db.pin_memory("A", "character_memories", &ids.char_mem_id, true)?;
    db.pin_memory("A", "arcs", &ids.arc_id, true)?;
    db.edit_arc_block("A", &ids.block_id, "A mutated arc_block")?;
    db.pin_memory("A", "arc_blocks", &ids.block_id, true)?;

    // Child B keeps 100% original state!
    assert_original_state(&db, &b)?;

    // Suppress all 7 on parent A.
    db.suppress_memory("A", "short_term_notes", &ids.note_id)?;
    db.suppress_memory("A", "episodes", &ids.ep_id)?;
    db.suppress_memory("A", "world_facts", &ids.fact_id)?;
    db.suppress_memory("A", "character_beliefs", &ids.belief_id)?;
    db.suppress_memory("A", "character_memories", &ids.char_mem_id)?;
    db.suppress_memory("A", "arc_blocks", &ids.block_id)?;
    db.suppress_memory("A", "arcs", &ids.arc_id)?;

    assert!(db.list_short_term_notes("A", false)?.is_empty());
    assert!(db.list_episodes("A", Some(&["a", "yuna"]))?.is_empty());
    assert!(db.list_world_facts("A", Some(&["a", "yuna"]))?.is_empty());
    assert!(db.list_character_beliefs("A", "yuna")?.is_empty());
    assert!(db.list_character_memories("A", "yuna", false)?.is_empty());
    assert!(db.list_arcs("A", Some(2), Some(&["a", "yuna"]), false)?.is_empty());

    // Child B STILL keeps 100% original state!
    assert_original_state(&db, &b)?;
    Ok(())
}

/// S10-A3: After child B forks at seq=5, parent A advances to seq=8 and executes:
/// - AI upserts (updating existing keys & creating new keys)
/// - chapter/turn expirations
/// - manual note (`origin_seq = None`)
///
/// Child B must observe ZERO evaporation of existing memories and ZERO backflow of future values/expirations/notes.
#[test]
fn s10_a3_post_fork_parent_upsert_expiration_and_manual_note_zero_backflow_or_evaporation() -> Result<()> {
    let mut db = setup_story()?;
    for i in 1..=5 {
        db.append("A", msg(&format!("Pre-fork {i}"), &["a", "yuna"]))?;
    }
    db.upsert_short_term_note("A", "goal", "g1", "Pre-fork goal", "active", Some(3), Some(1), false)?;
    db.upsert_short_term_note("A", "intent", "i1", "Pre-fork intent", "active", Some(3), Some(1), false)?;
    db.upsert_short_term_note("A", "turn", "t1", "Pre-fork turn", "active", Some(3), Some(1), false)?;
    db.upsert_world_fact(
        "A",
        "promise",
        "p1",
        "Promise",
        "ongoing",
        "Pre-fork detail",
        Some(3),
        "2026-12-01",
        false,
        &["a", "yuna"],
        false,
    )?;
    db.upsert_character_belief("A", "yuna", "b1", "Pre-fork belief", "", "witnessed", None, Some(3), false, false)?;
    db.apply_character_memory_op(
        "A",
        "yuna",
        "m1",
        MemoryOp::Create,
        "Pre-fork impression",
        "calm",
        "",
        Some(3),
        "2026-12-01",
        false,
        false,
    )?;

    // Fork B at seq=5.
    let b = db.fork("A", 5, NOW)?;

    // Parent A advances to seq=8.
    let s6 = db.append("A", msg("Post-fork 6", &["a", "yuna"]))?;
    let s7 = db.append("A", msg("Post-fork 7", &["a", "yuna"]))?;
    let s8 = db.append("A", msg("Post-fork 8", &["a", "yuna"]))?;
    assert_eq!((s6, s7, s8), (6, 7, 8));

    // Parent A overwrites existing keys at seq=8.
    db.upsert_short_term_note("A", "goal", "g1", "Future seq=8 goal", "active", Some(s8), Some(2), false)?;
    db.upsert_world_fact(
        "A",
        "promise",
        "p1",
        "Promise",
        "done",
        "Future seq=8 detail",
        Some(s8),
        "2026-12-02",
        false,
        &["a", "yuna"],
        false,
    )?;
    db.upsert_character_belief("A", "yuna", "b1", "Future seq=8 belief", "", "witnessed", None, Some(s8), false, false)?;
    db.apply_character_memory_op(
        "A",
        "yuna",
        "m1",
        MemoryOp::Update,
        "Future seq=8 impression",
        "excited",
        "",
        Some(s8),
        "2026-12-02",
        false,
        false,
    )?;

    // Parent A expires chapter 1 (`intent`) and turns through seq 8 (`turn`).
    db.expire_short_term_on_chapter("A", 1)?;
    db.expire_turns_through("A", s8)?;

    // Parent A creates a brand-new MANUAL note with `origin_seq = None` (like UI save_short_term_note).
    let manual = db
        .upsert_short_term_note("A", "goal", "manual_future", "Secret future manual note", "active", None, None, true)?
        .unwrap();
    assert_eq!(manual.origin_seq, Some(8), "manual note must pin origin_seq to tip_seq(A)=8");

    // Verify Parent A sees all future updates & expirations & manual note.
    let a_notes = db.list_short_term_notes("A", false)?;
    assert!(a_notes.iter().any(|n| n.note_key == "g1" && n.body == "Future seq=8 goal"));
    assert!(a_notes.iter().any(|n| n.note_key == "manual_future"));
    assert!(a_notes.iter().all(|n| n.note_key != "i1" && n.note_key != "t1"));

    // Verify Child B (`fork_seq = 5`):
    // - ZERO evaporation of g1, i1, t1, p1, b1, m1!
    // - ZERO backflow of future values, expirations, or manual_future!
    let b_notes = db.list_short_term_notes(&b, false)?;
    assert_eq!(b_notes.len(), 3, "B must still have all 3 pre-fork active notes");
    assert!(b_notes.iter().any(|n| n.note_key == "g1" && n.body == "Pre-fork goal"));
    assert!(b_notes.iter().any(|n| n.note_key == "i1" && n.body == "Pre-fork intent"));
    assert!(b_notes.iter().any(|n| n.note_key == "t1" && n.body == "Pre-fork turn"));
    assert!(b_notes.iter().all(|n| n.note_key != "manual_future"));

    let b_facts = db.list_world_facts(&b, Some(&["a", "yuna"]))?;
    assert_eq!(b_facts.len(), 1);
    assert_eq!(b_facts[0].detail, "Pre-fork detail");
    assert_eq!(b_facts[0].status, "ongoing");

    let b_beliefs = db.list_character_beliefs(&b, "yuna")?;
    assert_eq!(b_beliefs.len(), 1);
    assert_eq!(b_beliefs[0].value, "Pre-fork belief");

    let b_mems = db.list_character_memories(&b, "yuna", false)?;
    assert_eq!(b_mems.len(), 1);
    assert_eq!(b_mems[0].summary, "Pre-fork impression");
    Ok(())
}

/// S10-A4: Nested branches A -> B -> C. Middle branch B edits (and in a sibling branch deletes)
/// inherited event seq=3. Only B must cascade stale/expired across episodes, Tier 2/3 arcs,
/// world_facts, character_beliefs, character_memories, and short_term_notes.
/// Both parent A and grandchild C must stay 100% active.
#[test]
fn s10_a4_nested_middle_branch_edit_and_delete_invalidates_only_middle_branch() -> Result<()> {
    let mut db = setup_story()?;
    let ids = seed_all_seven_memories(&mut db, "A")?;
    // Also add a Tier 3 Chronicle on top of the Tier 2 Arc!
    db.record_arc(
        "A",
        3,
        1,
        3,
        "2026-12-01",
        "2026-12-01",
        "Chronicle 1",
        &[NewArcBlock {
            witnesses: &["a", "yuna"],
            summary: "Original chronicle summary",
            quotes: &[],
            source_hash: "c1h",
            source_edges: &[("arc_block", &ids.block_id)],
            event_seqs: &[],
        }],
        false,
    )?;

    let b_edit = db.fork("A", 5, NOW)?;
    let c_edit = db.fork(&b_edit, 5, NOW)?;

    let b_del = db.fork("A", 5, NOW)?;
    let c_del = db.fork(&b_del, 5, NOW)?;

    // Edit seq=3 on middle branch b_edit.
    db.edit(&b_edit, 3, "B edited event 3")?;

    // Delete seq=3 on middle branch b_del.
    db.delete(&b_del, 3)?;

    for middle in [&b_edit, &b_del] {
        assert!(db.list_episodes(middle, Some(&["a", "yuna"]))?.is_empty(), "{middle}: episode must be stale");
        assert!(
            db.list_arcs(middle, Some(2), Some(&["a", "yuna"]), false)?.is_empty(),
            "{middle}: tier 2 arc must be stale"
        );
        assert!(
            db.list_arcs(middle, Some(3), Some(&["a", "yuna"]), false)?.is_empty(),
            "{middle}: tier 3 chron must be stale"
        );
        assert!(
            db.list_world_facts(middle, Some(&["a", "yuna"]))?.is_empty(),
            "{middle}: world_fact must be stale"
        );
        assert!(db.list_character_beliefs(middle, "yuna")?.is_empty(), "{middle}: belief must be stale");
        assert!(
            db.list_character_memories(middle, "yuna", false)?.is_empty(),
            "{middle}: char_mem must be stale"
        );
        assert!(db.list_short_term_notes(middle, false)?.is_empty(), "{middle}: short_term_note must be expired");
    }

    // Parent A and both grandchildren C must keep ALL memories active!
    for intact in ["A", c_edit.as_str(), c_del.as_str()] {
        assert_original_state(&db, intact)?;
        let chrons = db.list_arcs(intact, Some(3), Some(&["a", "yuna"]), false)?;
        assert_eq!(chrons.len(), 1, "{intact}: tier 3 chronicle must remain active");
        assert_eq!(chrons[0].blocks[0].summary, "Original chronicle summary");
    }
    Ok(())
}

/// S10-A5: `character_beliefs` invalidation sets `status='stale'` on AI-derived beliefs
/// while protecting `user_override = 1` beliefs.
#[test]
fn s10_a5_character_beliefs_stale_invalidation_and_user_override_protection() -> Result<()> {
    let mut db = setup_story()?;
    let s1 = db.append("A", msg("Yuna promised to meet at 3pm at bookstore", &["a", "yuna"]))?;

    let ai_belief = db
        .upsert_character_belief("A", "yuna", "meeting_time", "3pm", "", "witnessed", None, Some(s1), false, false)?
        .unwrap();
    let user_belief = db
        .upsert_character_belief("A", "yuna", "meeting_place", "bookstore", "", "user", None, Some(s1), false, true)?
        .unwrap();
    assert_eq!(ai_belief.status, "active");
    assert_eq!(user_belief.status, "active");
    assert!(user_belief.user_override);

    db.edit("A", s1, "Yuna actually cancelled the meeting")?;

    let beliefs = db.list_character_beliefs("A", "yuna")?;
    assert_eq!(beliefs.len(), 1, "AI belief must be excluded as stale; user belief must survive");
    assert_eq!(beliefs[0].topic_key, "meeting_place");
    assert_eq!(beliefs[0].value, "bookstore");
    assert_eq!(beliefs[0].status, "active");
    Ok(())
}

/// S10-A6: Editing an inherited arc block on a child branch via CoW must preserve
/// `lineage_id`-based episode coverage in `effective_story_history` (ZERO duplicate Tier 1 episodes).
#[test]
fn s10_a6_cow_edited_arc_block_preserves_episode_coverage_without_duplicates() -> Result<()> {
    let mut db = setup_story()?;
    let s1 = db.append("A", msg("Day 1 event", &["a", "yuna"]))?;
    let s2 = db.append("A", msg("Day 2 event", &["a", "yuna"]))?;

    let ep1 = db.record_episode("A", s1, s1, "2026-12-01", "Ep1", "Ep1 sum", &[], &["a", "yuna"], "h1", false)?;
    let ep2 = db.record_episode("A", s2, s2, "2026-12-02", "Ep2", "Ep2 sum", &[], &["a", "yuna"], "h2", false)?;
    let arc = db.record_arc(
        "A",
        2,
        s1,
        s2,
        "2026-12-01",
        "2026-12-02",
        "Arc 1",
        &[NewArcBlock {
            witnesses: &["a", "yuna"],
            summary: "Original combined arc summary",
            quotes: &[],
            source_hash: "ah",
            source_edges: &[("episode", &ep1.id), ("episode", &ep2.id)],
            event_seqs: &[s1, s2],
        }],
        false,
    )?;

    let b = db.fork("A", s2, NOW)?;
    // CoW-edit both the arc block AND one underlying episode in child B!
    db.edit_arc_block(&b, &arc.blocks[0].id, "B edited combined arc summary")?;
    db.edit_memory_item(&b, "episodes", &ep1.id, "B edited ep1 summary")?;

    let b_hist = db.effective_story_history(&b, &["a", "yuna"], None)?;
    assert_eq!(
        b_hist.len(),
        1,
        "Tier 1 episodes must stay covered by CoW-edited Tier 2 arc block (0 duplicates)"
    );
    assert_eq!(b_hist[0].tier, 2);
    assert_eq!(b_hist[0].summary, "B edited combined arc summary");

    let a_hist = db.effective_story_history("A", &["a", "yuna"], None)?;
    assert_eq!(a_hist.len(), 1);
    assert_eq!(a_hist[0].tier, 2);
    assert_eq!(a_hist[0].summary, "Original combined arc summary");
    Ok(())
}

/// S10-A7: Short-term `<note>` created in a 1:1 DM with Yuna (`audience = [a, yuna]`) must have
/// ZERO exposure when assembling context for Minji (`viewers = [a, minji]`), and prompt tag must
/// carry `status="background_context_never_speak_for_persona"`. Also verifies normalized unanimous
/// comparison in strict group filter and clean FK purge.
#[test]
fn s10_a7_short_term_note_witness_isolation_guardrail_tag_and_purge_fk() -> Result<()> {
    let mut db = setup_story()?;

    // 1:1 secret DM with Yuna (audience = [a, yuna]).
    let s1 = db.append(
        "A",
        NewEvent::new(NOW, "dm:yuna", "message", "Let's plan a surprise birthday gift for Minji", &["a", "yuna"]).actor("a"),
    )?;
    let secret_note = db
        .upsert_short_term_note(
            "A",
            "goal",
            "surprise_minji",
            "User wants to secretly buy a cake for Minji",
            "active",
            Some(s1),
            None,
            false,
        )?
        .unwrap();
    assert_eq!(secret_note.witnesses, vec!["a", "yuna"]);

    // Shared scene with everyone (audience = [a, yuna, minji]).
    let s2 = db.append("A", msg("Everyone agreed to meet on Sunday", &["a", "yuna", "minji"]))?;
    let public_note = db
        .upsert_short_term_note("A", "goal", "sunday_meetup", "Meet on Sunday afternoon", "active", Some(s2), None, false)?
        .unwrap();
    assert_eq!(public_note.witnesses, vec!["a", "minji", "yuna"]);

    // Minji 1:1 scene (`viewers = [a, minji]`): ZERO exposure of Yuna's secret DM note!
    let minji_notes = db.list_short_term_notes_for("A", Some(&["a", "minji"]), false)?;
    assert_eq!(minji_notes.len(), 1);
    assert_eq!(minji_notes[0].note_key, "sunday_meetup");

    let minji_ctx = db
        .build_three_layer_context("A", &["minji"], &["a", "minji"], false, None, 4000)?
        .render_zone2();
    assert!(!minji_ctx.contains("surprise_minji"), "secret DM note must NOT leak to Minji");
    assert!(!minji_ctx.contains("buy a cake"), "secret DM note body must NOT leak to Minji");
    assert!(minji_ctx.contains("sunday_meetup"), "shared note must still appear for Minji");
    assert!(
        minji_ctx.contains("<short_term_notes status=\"background_context_never_speak_for_persona\">"),
        "short_term_notes tag must include persona anti-hijack status attribute"
    );

    // Group scene (`viewers = [a, yuna, minji]`): STILL zero exposure of Yuna's 1:1 secret note!
    let group_ctx = db
        .build_three_layer_context("A", &["yuna", "minji"], &["a", "yuna", "minji"], false, None, 4000)?
        .render_zone2();
    assert!(!group_ctx.contains("buy a cake"), "1:1 secret DM note must NOT leak into group chat");
    assert!(group_ctx.contains("sunday_meetup"));

    // Yuna 1:1 scene (`viewers = [a, yuna]`): sees BOTH notes.
    let yuna_ctx = db.build_three_layer_context("A", &["yuna"], &["a", "yuna"], false, None, 4000)?.render_zone2();
    assert!(yuna_ctx.contains("buy a cake"));
    assert!(yuna_ctx.contains("sunday_meetup"));

    // Strict group_secret_filter normalizes whitespace & case for unanimous beliefs.
    db.upsert_character_belief("A", "yuna", "weather", "  Sunny ", "", "witnessed", None, Some(s2), false, false)?;
    db.upsert_character_belief("A", "minji", "weather", "sunny", "", "witnessed", None, Some(s2), false, false)?;
    let strict_group = db
        .build_three_layer_context("A", &["yuna", "minji"], &["a", "yuna", "minji"], true, None, 4000)?
        .render_zone2();
    assert!(strict_group.contains("<shared_beliefs>"), "normalized unanimous beliefs must be shared");
    assert!(strict_group.contains("weather"));

    // Purging story cleans short_term_note_witnesses with zero FK errors.
    let trash = db.trash_story("A")?;
    db.purge(&trash.id)?;
    Ok(())
}
