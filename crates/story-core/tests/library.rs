use rusqlite::{Connection, Transaction};
use story_core::*;
struct Hook(bool);
impl EventMutationHook for Hook {
    fn before_event_mutated(&self, _: &Transaction<'_>, _: &MutationContext<'_>) -> Result<()> {
        if self.0 {
            Err(INVALID)
        } else {
            Ok(())
        }
    }
}
fn setup() -> Result<Connection> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(
        "INSERT INTO story_meta VALUES(1,'db',5,0);CREATE TABLE provider_profiles(id TEXT);",
    )?;
    db.execute_batch(LIBRARY_MIGRATION.sql)?;
    let tx = db.transaction()?;
    create_person(
        &tx,
        CreatePersonInput {
            id: Some("p".into()),
            kind: "character".into(),
            name: "P".into(),
            card_json: None,
            meta_json: None,
        },
    )?;
    story_create_with_greeting(
        &tx,
        CreateStoryInput {
            id: Some("a".into()),
            title: "A".into(),
            persona_id: None,
            clock_driver: "manual".into(),
            initial_clock_at_ms: 0,
            clock_cap_hours: None,
            meta_json: None,
        },
        "p".into(),
        vec!["p".into()],
        "one".into(),
        vec!["two".into()],
    )?;
    tx.commit()?;
    Ok(db)
}
#[test]
fn nested_swipes() -> Result<()> {
    use EventMutation::*;
    let mut db = setup()?;
    let tx = db.transaction()?;
    let b = fork_story(&tx, "a", Some(1), "B")?.id;
    let c = fork_story(&tx, &b, Some(1), "C")?.id;
    tx.commit()?;
    {
        let tx = db.transaction()?;
        assert!(mutate_event(&tx, &Hook(true), &b, 1, SelectSwipe(1)).is_err());
    }
    let tx = db.transaction()?;
    assert_eq!(
        tx.query_row("SELECT count(*) FROM event_swipes", [], |r| r
            .get::<_, i32>(0))?,
        2
    );
    let change = |id: &str, op| mutate_event(&tx, &Hook(false), id, 1, op);
    assert_eq!(
        change(&b, SelectSwipe(99)).unwrap_err().code(),
        "SWIPE_NOT_FOUND"
    );
    assert_eq!(change(&b, SelectSwipe(1))?.body, "two");
    assert_eq!(change(&b, SelectSwipe(0))?.body, "one");
    change(&b, EditBody("edited".into()))?;
    change(&b, SelectSwipe(1))?;
    assert_eq!(change(&b, SelectSwipe(0))?.body, "edited");
    change(&b, SoftDelete)?;
    change(&b, Purge)?;
    assert_eq!(
        tx.query_row(
            "SELECT count(*) FROM event_swipes WHERE story_id=?",
            [&b],
            |r| r.get::<_, i32>(0)
        )?,
        0
    );
    for id in [&c, "a"] {
        assert_eq!(change(id, SelectSwipe(1))?.body, "two");
        assert_eq!(change(id, SelectSwipe(0))?.body, "one");
    }
    Ok(())
}
#[test]
fn remap_and_scope() -> Result<()> {
    let mut db = setup()?;
    let tx = db.transaction()?;
    let item = |kind: &str| LibraryInput {
        id: Some(kind.into()),
        kind: kind.into(),
        name: kind.into(),
        scope: "story".into(),
        scope_id: Some("a".into()),
        enabled: true,
        sort_order: 1,
        data_json: "{}".into(),
        raw_json: None,
    };
    for k in ["preset", "regex", "quick_reply", "lorebook"] {
        library_upsert(&tx, item(k))?;
    }
    story_bind_library(&tx, "a", Some("preset"), &["lorebook".into()])?;
    tx.execute("UPDATE story_library_links SET zone1_cutoff_seq=9", [])?;
    let b = fork_story(&tx, "a", Some(1), "B")?.id;
    assert!(story_bind_library(&tx, &b, Some("preset"), &[]).is_err());
    let mut moved = item("regex");
    moved.scope_id = Some(b.clone());
    assert!(library_upsert(&tx, moved).is_err());
    let bind = library_binding(&tx, &b)?;
    assert_eq!(bind.cutoff, 1);
    assert_ne!(bind.preset_id.as_deref(), Some("preset"));
    assert_ne!(bind.lorebook_ids, ["lorebook"]);
    for k in ["preset", "regex", "quick_reply", "lorebook"] {
        library_soft_delete(&tx, k)?;
    }
    assert!(library_binding(&tx, "a")?.fallback);
    assert!(!library_binding(&tx, &b)?.fallback);
    let copies = library_list(&tx, None, false)?;
    assert_eq!(copies.len(), 4);
    assert!(copies
        .iter()
        .all(|x| x.order_key == x.kind && x.scope_id.as_ref() == Some(&b)));
    assert_eq!(story(&tx, &b)?.cache_epoch, 1);
    Ok(())
}
#[test]
fn writings_leave_the_prompt_alone_and_questions_stay_behind() -> Result<()> {
    let mut db = setup()?;
    db.execute_batch(WRITINGS_MIGRATION.sql)?;
    let tx = db.transaction()?;
    let epoch = |tx: &Transaction<'_>| story(tx, "a").map(|s| s.cache_epoch);
    let before = epoch(&tx)?;
    let add = |kind: &str| {
        library_upsert(
            &tx,
            LibraryInput {
                id: None,
                kind: kind.into(),
                name: kind.into(),
                scope: "story".into(),
                scope_id: Some("a".into()),
                enabled: true,
                sort_order: 0,
                data_json: "{}".into(),
                raw_json: None,
            },
        )
    };
    for kind in ["document", "user_script", "agent_chat"] {
        add(kind)?;
    }
    assert_eq!(epoch(&tx)?, before);
    add("status_panel")?;
    assert_eq!(epoch(&tx)?, before + 1);
    let branch = fork_story(&tx, "a", Some(1), "B")?.id;
    let mut kinds: Vec<_> = library_list(&tx, None, false)?
        .into_iter()
        .filter(|x| x.scope_id.as_deref() == Some(branch.as_str()))
        .map(|x| x.kind)
        .collect();
    kinds.sort();
    assert_eq!(kinds, ["document", "status_panel", "user_script"]);
    Ok(())
}
