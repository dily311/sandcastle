use memory_core::*;
use rusqlite::{Connection, Transaction};
use story_core::{self as s, Result};

fn db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(s::SCHEMA_V1_SQL).unwrap();
    db.execute_batch(SCHEMA_V1_SQL).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;
 INSERT INTO story_meta VALUES(1,'db',2,0);
 INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0),('y','Yuna','character',0,0),('m','Minji','character',0,0);
 INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('A','Book',0,0,0);").unwrap();
    db
}
fn append(tx: &Transaction<'_>, story: &str, dm: bool) {
    s::append_event(
        tx,
        s::AppendEventInput {
            story_id: story.into(),
            uid: None,
            channel: if dm { "dm:y" } else { "scene" }.into(),
            kind: "talk".into(),
            actor_id: None,
            place: None,
            body: "hi".into(),
            audience_ids: if dm {
                vec!["me".into(), "y".into()]
            } else {
                everyone()
            },
            at_ms: None,
            meta_json: None,
        },
    )
    .unwrap();
}
fn everyone() -> Vec<String> {
    vec!["me".into(), "y".into(), "m".into()]
}
fn fork(tx: &Transaction<'_>, parent: &str, seq: i64) -> String {
    s::fork_story(tx, parent, Some(seq), "child").unwrap().id
}
fn all(tx: &Transaction<'_>, story: &str) -> MemorySnapshot {
    list_memories(tx, story, &[], false, true).unwrap()
}
fn belief(story: &str, owner: &str, seq: i64, value: &str) -> UpsertBeliefInput {
    UpsertBeliefInput {
        story_id: story.into(),
        owner_id: owner.into(),
        topic_key: "K".into(),
        value: value.into(),
        detail: if owner == "y" { "secret gift" } else { "" }.into(),
        source_kind: "witnessed".into(),
        origin_fact_id: None,
        origin_seq: Some(seq),
        is_private: false,
    }
}
fn character(owner: &str, seq: i64) -> CharacterMemoryInput {
    CharacterMemoryInput {
        story_id: "A".into(),
        owner_id: owner.into(),
        topic_key: format!("topic{seq}"),
        origin_seq: Some(seq),
        summary: "sensitive".into(),
        ..Default::default()
    }
}
fn note(seq: i64) -> UpsertShortTermNoteInput {
    UpsertShortTermNoteInput {
        story_id: "A".into(),
        kind: "goal".into(),
        note_key: "key".into(),
        body: "note".into(),
        origin_seq: Some(seq),
        witness_ids: None,
        pinned: None,
    }
}
fn fact(seq: i64) -> UpsertWorldFactInput {
    UpsertWorldFactInput {
        story_id: "A".into(),
        kind: "item".into(),
        fact_key: "K".into(),
        title: "fact".into(),
        detail: "secret".into(),
        origin_seq: Some(seq),
        witness_ids: Some(everyone()),
        status: None,
        story_date: None,
        volatile: None,
    }
}
fn summary(lineage: &str, end: i64, seqs: Vec<i64>) -> SummaryInput {
    SummaryInput {
        story_id: "A".into(),
        lineage_id: lineage.into(),
        start_seq: 1,
        end_seq: end,
        summary: format!("until {end}"),
        source_seqs: seqs,
        witness_ids: Some(everyone()),
    }
}
fn block(tier: u8, parents: Vec<(&str, &str)>) -> ArcBlockInput {
    ArcBlockInput {
        arc_lineage_id: format!("arc{tier}"),
        witness_key: "scope".into(),
        tier,
        title: "Arc".into(),
        parents: parents
            .into_iter()
            .map(|(k, l)| (k.into(), l.into()))
            .collect(),
    }
}

#[test]
fn existing_and_future_forks_bypass_intermediate_shadow() -> Result<()> {
    for existing in [false, true] {
        let mut conn = db();
        let tx = conn.transaction()?;
        append(&tx, "A", false);
        let orig = upsert_belief(&tx, belief("A", "y", 1, "orig"))?;
        let b = fork(&tx, "A", 1);
        append(&tx, &b, false);
        upsert_belief(&tx, belief(&b, "y", 2, "B_val"))?;
        let child = existing.then(|| fork(&tx, &b, 1));
        mutate_item(
            &tx,
            "A",
            "character_belief",
            &orig.id,
            Mutation::Edit("A_edit".into()),
        )?;
        upsert_world_fact(&tx, fact(1))?;
        let c = child.unwrap_or_else(|| fork(&tx, &b, 1));
        assert_eq!(all(&tx, &c).beliefs, [orig]);
        assert_eq!(all(&tx, &b).beliefs[0].value, "B_val");
        assert_eq!(all(&tx, "A").beliefs[0].value, "A_edit");
        assert!(all(&tx, &b).world_facts.is_empty() && all(&tx, &c).world_facts.is_empty());
    }
    Ok(())
}

#[test]
fn future_fork_keeps_invalidation_of_shadowed_version() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    append(&tx, "A", false);
    let orig = upsert_belief(&tx, belief("A", "y", 1, "orig"))?;
    let b = fork(&tx, "A", 1);
    append(&tx, &b, false);
    upsert_belief(&tx, belief(&b, "y", 2, "new"))?;
    let old = fork(&tx, &b, 1);
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        &b,
        1,
        s::EventMutation::SoftDelete,
    )?;
    let future = fork(&tx, &b, 1);
    let stale = &all(&tx, &future).beliefs[0];
    assert_eq!(stale.id, orig.id);
    assert_eq!(stale.status, "stale");
    for story in ["A", &old, &b] {
        assert_eq!(all(&tx, story).beliefs[0].status, "active");
    }
    Ok(())
}
#[test]
fn child_metadata_is_isolated_and_same_seq_parent_updates_are_frozen() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    append(&tx, "A", false);
    let original = upsert_short_term(&tx, note(1))?;
    let b = fork(&tx, "A", 1);
    let sibling = fork(&tx, "A", 1);
    let mut id = original.id.clone();
    for action in [
        Mutation::Pin,
        Mutation::Suppress,
        Mutation::Edit("new".into()),
    ] {
        id = mutate_item(&tx, &b, "short_term_note", &id, action)?.0.id;
    }
    assert!(list_memories(&tx, &b, &[], false, false)?
        .short_term_notes
        .is_empty());
    let changed = &all(&tx, &b).short_term_notes[0];
    assert!(changed.pinned && changed.suppressed && changed.user_override);
    assert_eq!(changed.witness_ids, original.witness_ids);
    assert_eq!(changed.body, "new");
    for story in ["A", &sibling] {
        assert_eq!(all(&tx, story).short_term_notes[0], original);
    }
    upsert_world_fact(&tx, fact(1))?;
    upsert_short_term(
        &tx,
        UpsertShortTermNoteInput {
            body: "replacement".into(),
            ..note(1)
        },
    )?;
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "A",
        1,
        s::EventMutation::SoftDelete,
    )?;
    assert_eq!(all(&tx, "A").short_term_notes[0].status, "expired");
    assert_eq!(all(&tx, &sibling).short_term_notes, [original]);
    assert!(all(&tx, &sibling).world_facts.is_empty());
    assert_eq!(all(&tx, &b).short_term_notes[0], *changed);
    Ok(())
}
#[test]
fn delete_pin_and_flags_never_resurrect_but_edit_overrides() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    append(&tx, "A", false);
    let f = upsert_world_fact(&tx, fact(1))?;
    let n = upsert_short_term(&tx, note(1))?;
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "A",
        1,
        s::EventMutation::SoftDelete,
    )?;
    assert_eq!(
        upsert_world_fact(&tx, fact(1)).unwrap_err().code(),
        "EVENT_NOT_FOUND"
    );
    for (kind, mut id, status, restored) in [
        ("world_fact", f.id, "stale", "ongoing"),
        ("short_term_note", n.id, "expired", "active"),
    ] {
        for action in [
            Mutation::Pin,
            Mutation::Unpin,
            Mutation::Suppress,
            Mutation::Unsuppress,
        ] {
            let v = mutate_item(&tx, "A", kind, &id, action)?.0;
            assert_eq!(v.status, status);
            id = v.id;
            let snapshot = list_memories(&tx, "A", &[], false, false)?;
            if kind == "world_fact" {
                assert!(snapshot.world_facts.is_empty())
            } else {
                assert!(snapshot.short_term_notes.is_empty())
            }
        }
        let v = mutate_item(&tx, "A", kind, &id, Mutation::Edit("author".into()))?.0;
        assert!(v.user_override);
        assert_eq!(v.status, restored);
    }
    assert_eq!(all(&tx, "A").world_facts[0].witness_ids, f.witness_ids);
    assert!(!tx
        .prepare("SELECT 1 FROM memory_sources WHERE memory_kind='short_term_note'")?
        .exists([])?);
    Ok(())
}

#[test]
fn same_key_private_replacement_owner_and_group_scope() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    append(&tx, "A", false);
    append(&tx, "A", true);
    upsert_world_fact(&tx, fact(1))?;
    let private = upsert_world_fact(&tx, fact(2))?;
    assert_eq!(private.witness_ids, ["me", "y"]);
    assert_eq!(
        tx.query_row(
            "SELECT sum(event_seq) FROM memory_sources WHERE memory_id=?",
            [private.id],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    upsert_short_term(&tx, note(2))?;
    assert_eq!(
        upsert_belief(&tx, belief("A", "m", 2, "absent"))
            .unwrap_err()
            .code(),
        "VALIDATION_ERROR"
    );
    assert_eq!(
        upsert_character_memory(&tx, character("m", 2))
            .unwrap_err()
            .code(),
        "VALIDATION_ERROR"
    );
    upsert_character_memory(&tx, character("y", 2))?;
    upsert_character_memory(&tx, character("y", 0))?;
    upsert_character_memory(
        &tx,
        CharacterMemoryInput {
            is_private: true,
            ..character("y", 1)
        },
    )?;
    upsert_belief(
        &tx,
        UpsertBeliefInput {
            is_private: true,
            ..belief("A", "y", 2, "private")
        },
    )?;
    let m = list_memories(&tx, "A", &["m".into()], false, true)?;
    assert!(
        m.world_facts.is_empty()
            && m.short_term_notes.is_empty()
            && m.beliefs.is_empty()
            && m.character_memories.is_empty()
    );
    let viewers = ["y".to_owned(), "m".to_owned()];
    let group = list_memories(&tx, "A", &viewers, true, true)?;
    assert!(
        group.character_memories.is_empty()
            && group.beliefs.is_empty()
            && group.shared_beliefs.is_empty()
    );
    assert_eq!(
        list_memories(&tx, "A", &viewers[..1], false, true)?
            .character_memories
            .len(),
        3
    );
    upsert_belief(&tx, belief("A", "y", 1, " 5PM "))?;
    let minji = upsert_belief(&tx, belief("A", "m", 1, "5pm"))?;
    let group = list_memories(&tx, "A", &viewers, true, true)?;
    assert!(group.beliefs.is_empty());
    assert_eq!(
        group.shared_beliefs,
        [SharedBeliefProjection {
            topic_key: "K".into(),
            value: "5pm".into(),
            speaker_ids: viewers.to_vec()
        }]
    );
    assert!(!format!("{group:?}").contains("secret gift"));
    mutate_item(&tx, "A", "character_belief", &minji.id, Mutation::Suppress)?;
    assert!(list_memories(&tx, "A", &viewers, true, true)?
        .shared_beliefs
        .is_empty());
    Ok(())
}
#[test]
fn summary_intersection_all_sources_and_successive_arc_boundaries() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    for n in 1..=5 {
        append(&tx, "A", n == 2);
    }
    for seqs in [vec![], vec![0], vec![1, 3]] {
        assert!(append_episode(&tx, summary("ep", 2, seqs), "title", "").is_err());
    }
    let ep = append_episode(&tx, summary("ep", 2, vec![1, 2]), "title", "")?;
    assert_eq!(
        tx.query_row(
            "SELECT count(*) FROM memory_sources WHERE memory_id=?",
            [ep],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    let v1 = append_arc_block(&tx, summary("L", 2, vec![1, 2]), block(2, vec![]))?;
    append_arc_block(&tx, summary("L", 5, vec![1, 5]), block(2, vec![]))?;
    let c = fork(&tx, "A", 2);
    let visible = all(&tx, &c);
    assert_eq!(visible.arc_blocks[0].version.id, v1);
    assert_eq!(visible.arc_blocks[0].end_seq, 2);
    assert_eq!(all(&tx, "A").arc_blocks[0].end_seq, 5);
    let absent = list_memories(&tx, &c, &["m".into()], false, false)?;
    assert!(absent.episodes.is_empty() && absent.arc_blocks.is_empty());
    s::mutate_event(&tx, &MemoryMutationHook, &c, 2, s::EventMutation::Purge)?;
    assert_eq!(all(&tx, &c).episodes[0].version.status, "stale");
    assert_eq!(all(&tx, &c).arc_blocks[0].version.status, "stale");
    assert_eq!(
        append_episode(
            &tx,
            SummaryInput {
                story_id: c,
                ..summary("e", 2, vec![2])
            },
            "",
            ""
        )
        .unwrap_err()
        .code(),
        "EVENT_NOT_FOUND"
    );
    Ok(())
}
#[test]
fn mid_branch_all_eligible_statuses_and_transitive_cascade() -> Result<()> {
    let mut conn = db();
    let tx = conn.transaction()?;
    append(&tx, "A", false);
    append(&tx, "A", false);
    for status in ["ongoing", "done", "cancelled"] {
        upsert_world_fact(
            &tx,
            UpsertWorldFactInput {
                fact_key: status.into(),
                status: Some(status.into()),
                ..fact(1)
            },
        )?;
    }
    upsert_short_term(&tx, note(1))?;
    upsert_character_memory(&tx, character("y", 1))?;
    // Seed non-default terminal statuses as independent immutable versions.
    tx.execute_batch("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,status,origin_seq,created_rev,created_at,updated_at)
 SELECT 'done','A','goal','finished','note','done',1,revision,0,0 FROM story_meta;
 INSERT INTO character_memories(id,story_id,owner_id,topic_key,summary,origin_seq,created_rev,status,created_at,updated_at)
 SELECT 'resolved','A','y','past','old',1,revision,'resolved',0,0 FROM story_meta;
 INSERT INTO memory_sources VALUES('character_memory','resolved','A',1);")?;
    upsert_belief(&tx, belief("A", "y", 1, "normal"))?;
    let manual = upsert_belief(&tx, belief("A", "m", 1, "old"))?;
    mutate_item(
        &tx,
        "A",
        "character_belief",
        &manual.id,
        Mutation::Edit("protected".into()),
    )?;
    append_episode(&tx, summary("e", 1, vec![1]), "title", "")?;
    append_arc_block(
        &tx,
        summary("tier2", 2, vec![2]),
        block(2, vec![("episode", "e")]),
    )?;
    append_arc_block(
        &tx,
        summary("tier3", 2, vec![2]),
        block(3, vec![("arc_block", "tier2")]),
    )?;
    let b = fork(&tx, "A", 2);
    let c = fork(&tx, &b, 2);
    let inherited_arc = &all(&tx, &b).arcs[0];
    mutate_item(&tx, &b, "arc", &inherited_arc.id, Mutation::Pin)?;
    let before = all(&tx, &b).revision;
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        &b,
        1,
        s::EventMutation::EditBody("changed".into()),
    )?;
    let changed = all(&tx, &b);
    assert_eq!(changed.revision, before + 1);
    assert_eq!(changed.short_term_notes.len(), 2);
    assert!(changed
        .short_term_notes
        .iter()
        .all(|v| v.status == "expired"));
    assert_eq!(changed.world_facts.len(), 3);
    assert!(changed.world_facts.iter().all(|v| v.status == "stale"));
    assert_eq!(changed.character_memories.len(), 2);
    assert!(changed
        .character_memories
        .iter()
        .all(|v| v.status == "stale"));
    assert_eq!(changed.episodes[0].version.status, "stale");
    assert_eq!(changed.arc_blocks.len(), 2);
    assert_eq!(changed.arcs.len(), 2);
    assert!(changed
        .arc_blocks
        .iter()
        .all(|v| v.version.status == "stale"));
    assert!(changed.arcs.iter().all(|v| v.status == "stale"));
    assert_eq!(changed.beliefs[0].status, "stale");
    assert_eq!(changed.beliefs[1].status, "active");
    assert!(changed.beliefs[1].user_override);
    for id in ["A", &c] {
        let ok = all(&tx, id);
        assert!(ok.world_facts.iter().all(|v| v.status != "stale"));
        assert!(ok.arc_blocks.iter().all(|v| v.version.status == "active"));
        assert!(ok.short_term_notes.iter().all(|v| v.status != "expired"));
    }
    Ok(())
}

#[test]
fn deep_fork_authorized_memories_leapfrog_private_sources_and_origin_dates() -> Result<()> {
    let mut conn = db();
    conn.execute_batch(s::GENERATION_MIGRATION.sql).unwrap();
    conn.execute_batch(s::MEMORY_OPS_MIGRATION.sql).unwrap();
    let tx = conn.transaction()?;

    // Seed 10 events on root 'A' across multiple days and channels (scene + dm:y)
    let day_ms = 86_400_000_i64;
    for seq in 1..=10_i64 {
        let is_dm = seq == 3 || seq == 7;
        s::append_event(
            &tx,
            s::AppendEventInput {
                story_id: "A".into(),
                uid: None,
                channel: if is_dm { "dm:y" } else { "scene" }.into(),
                kind: "talk".into(),
                actor_id: Some("y".into()),
                place: None,
                body: format!("ev-{seq}"),
                audience_ids: if is_dm {
                    vec!["me".into(), "y".into()]
                } else {
                    everyone()
                },
                at_ms: Some(seq * day_ms),
                meta_json: None,
            },
        )?;
    }

    // Seed > 4 distinct belief anchors (1, 3, 5, 6, 7, 9, 10) to exercise Leapfrog seeks
    for &seq in &[1_i64, 3, 5, 6, 7, 9, 10] {
        upsert_belief(
            &tx,
            UpsertBeliefInput {
                story_id: "A".into(),
                owner_id: "y".into(),
                topic_key: format!("t{seq}"),
                value: format!("v{seq}"),
                detail: String::new(),
                source_kind: "witnessed".into(),
                origin_fact_id: None,
                origin_seq: Some(seq),
                is_private: false,
            },
        )?;
    }

    // Build an 8-level fork chain; shadow event 4 (non-target) and soft-delete DM event 7 on mid-branch
    let mut tip_branch = "A".to_owned();
    for depth in 1..=8 {
        tip_branch = fork(&tx, &tip_branch, 10);
        if depth == 4 {
            s::mutate_event(
                &tx,
                &MemoryMutationHook,
                &tip_branch,
                4,
                s::EventMutation::EditBody("shadow-non-target".into()),
            )?;
            s::mutate_event(
                &tx,
                &MemoryMutationHook,
                &tip_branch,
                7,
                s::EventMutation::SoftDelete,
            )?;
        }
    }
    // User-override belief t7 on tip_branch so it stays active despite event 7 deletion,
    // testing that check_private_sources still hides it because DM event 7 is deleted on lineage!
    let t7_id = winners_including_deleted(&tx, &tip_branch, Some("character_belief"))?
        .into_iter()
        .find(|v| v.key2.as_deref() == Some("t7"))
        .unwrap()
        .id;
    mutate_item(
        &tx,
        &tip_branch,
        "character_belief",
        &t7_id,
        Mutation::Edit("manual-t7".into()),
    )?;

    // Destination ['me', 'y', 'm'] excludes Minji from dm:y (events 3 and 7):
    // both t3 (DM missing 'm') and t7 (deleted DM) must be hidden, AND neither 3 nor 7 may leak into origin_dates!
    let public_dest = everyone();
    let snap_public = list_authorized_memories(
        &tx,
        &tip_branch,
        &["y".into()],
        false,
        false,
        &public_dest,
        true,
    )?;
    let keys_public: Vec<&str> = snap_public
        .beliefs
        .iter()
        .map(|b| b.topic_key.as_str())
        .collect();
    assert_eq!(keys_public, ["t1", "t5", "t6", "t9", "t10"]);
    assert!(!snap_public.origin_dates.contains_key(&3));
    assert!(!snap_public.origin_dates.contains_key(&7));
    assert_eq!(
        snap_public.origin_dates.keys().copied().collect::<Vec<_>>(),
        vec![1, 5, 6, 9, 10]
    );

    // Destination ['me', 'y'] authorizes live dm:y (event 3), while deleted dm:y (event 7) stays hidden!
    let pair_dest = vec!["me".into(), "y".into()];
    let snap_pair = list_authorized_memories(
        &tx,
        &tip_branch,
        &["y".into()],
        false,
        false,
        &pair_dest,
        true,
    )?;
    let keys_pair: Vec<&str> = snap_pair
        .beliefs
        .iter()
        .map(|b| b.topic_key.as_str())
        .collect();
    assert_eq!(keys_pair, ["t1", "t3", "t5", "t6", "t9", "t10"]);
    assert!(snap_pair.origin_dates.contains_key(&3));
    assert!(!snap_pair.origin_dates.contains_key(&7));
    Ok(())
}
