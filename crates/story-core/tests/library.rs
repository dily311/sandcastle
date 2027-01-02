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
#[test]
fn search_and_recall_return_only_visible_body() -> Result<()> {
    let mut db = setup()?;
    let tx = db.transaction()?;
    let body = "hi{{ SetVar ::hidden::secret}}{{addvar::hidden::3}}<note>secret</note>{{incvar::hidden}}{{DECVAR::hidden}}<bgm>rain</bgm>!";
    assert_eq!(strip_hidden_tags(body), "hi!");
    assert_eq!(
        strip_hidden_tags("{{getvar::a}}{{setvar::k::secret"),
        "{{getvar::a}}"
    );
    mutate_event(
        &tx,
        &Hook(false),
        "a",
        1,
        EventMutation::EditBody(body.into()),
    )?;
    let recall = |q: &str| {
        scan_events_for_recall(&tx, "a", &Default::default(), &[], &[], None, |b| {
            b.contains(q)
        })
    };
    for q in ["hidden", "secret", "incvar", "decvar", "rain", "bgm"] {
        assert!(search(&tx, "a", q, &[], 10)?.is_empty());
        assert!(search_global(&tx, q, &[], 10)?.is_empty());
        assert!(recall(q)?.is_empty());
    }
    assert_eq!(search(&tx, "a", "hi", &[], 10)?[0].body, "hi!");
    assert_eq!(search_global(&tx, "hi", &[], 10)?[0].event.body, "hi!");
    assert_eq!(recall("hi")?[0].body, "hi!");
    let open = "hi <bgm>still visible";
    mutate_event(
        &tx,
        &Hook(false),
        "a",
        1,
        EventMutation::EditBody(open.into()),
    )?;
    assert_eq!(search(&tx, "a", "visible", &[], 10)?[0].body, open);
    assert_eq!(recall("visible")?[0].body, open);
    let long = format!("<bgm>{}</bgm>", "가".repeat(86));
    assert_eq!(strip_hidden_tags(&long), long);
    assert_eq!(
        strip_hidden_tags(&format!("<BGM>{}a</bgm>", "가".repeat(85))),
        ""
    );
    Ok(())
}

#[test]
fn bridge_metadata_is_typed_bounded_and_internal() {
    use serde_json::json;
    let valid = |m: serde_json::Value| {
        validate_reserved_event_meta("scene", "assistant", &m.to_string()).is_ok()
    };
    for k in ["bridgeEffects", "otherBridgeEffects"] {
        assert!(RESERVED_EVENT_META_KEYS.contains(&k) && INTERNAL_EVENT_META_KEYS.contains(&k));
    }
    let good = json!([{"key":"a","value":true},{"key":"b","value":1},{"key":"c","value":"v"}]);
    assert!(valid(
        json!({"bridgeEffects":good,"otherBridgeEffects":{"0":good}})
    ));
    assert!(!valid(json!({"otherBridgeEffects":{"bad":good}})));
    assert!(!valid(
        json!({"bridgeEffects":[{"key":"k","value":"x".repeat(1024*1024)}]})
    ));
    for bad in [
        json!(1),
        json!([{}]),
        json!([{"key":"","value":2}]),
        json!([{"key":"a","value":null}]),
        json!([{"key":"a","value":[] }]),
        json!([{"key":"a","value":{} }]),
        json!([{"key":"a","value":1,"trusted":true}]),
        json!(vec![good[0].clone(); 101]),
    ] {
        let journal = json!([{"bodyEndByte":2,"bridgeEffects":bad}]);
        assert!(!valid(json!({"bridgeEffects":bad})));
        assert!(!valid(json!({"otherBridgeEffects":{"1":bad}})));
        assert!(!valid(json!({"continuationJournal":journal})));
        assert!(!valid(json!({"otherContinuationJournal":{"1":journal}})));
    }
}

#[test]
fn invalid_audience_never_becomes_scene() -> Result<()> {
    use serde_json::json;
    let mut db = setup()?;
    let tx = db.transaction()?;
    let mut e = winner(&tx, "a", 1)?;
    e.channel = "notice:variables".into();
    e.kind = "variables".into();
    for channel in [
        None,
        Some("scene"),
        Some("notice:x"),
        Some("bad"),
        Some("dm:"),
    ] {
        let mut m = json!({"varScope":"audience"});
        if let Some(c) = channel {
            m["varChannel"] = json!(c);
        }
        e.meta_json = m.to_string();
        assert!(validate_reserved_event_meta(&e.channel, &e.kind, &e.meta_json).is_err());
        assert!(!Sight::scene_all(None).sees(&e));
    }
    validate_reserved_event_meta(
        &e.channel,
        &e.kind,
        r#"{"varScope":"audience","varChannel":"dm:x"}"#,
    )
}

#[test]
fn bridges_follow_the_active_swipe_and_survive_continuation_edits() -> Result<()> {
    use serde_json::{json, Value};
    use EventMutation::*;
    let mut db = setup()?;
    let tx = db.transaction()?;
    let change = |op| -> Result<Value> {
        let e = mutate_event(&tx, &Hook(false), "a", 1, op)?;
        Ok(serde_json::from_str(&e.meta_json).unwrap())
    };
    let a = json!([{"key":"hp","value":1}]);
    let b = json!([{"key":"hp","value":2}]);
    tx.execute(
        "UPDATE event SET kind='assistant',meta_json=?",
        [json!({"bridgeEffects":a,"otherBridgeEffects":{"1":b}})],
    )?;
    let swapped = change(SelectSwipe(1))?;
    assert_eq!(swapped["bridgeEffects"], b);
    assert_eq!(swapped["otherBridgeEffects"]["0"], a);
    change(SelectSwipe(0))?;
    let append = |body: &str| {
        change(AppendContinuation {
            combined_body: body.into(),
            trim_prev_bytes: 0,
        })
    };
    let mut m = append("one밤")?;
    assert!(m.get("bridgeEffects").is_none());
    assert_eq!(m["continuationJournal"][0]["bridgeEffects"], a);
    assert_eq!(m["continuationJournal"][1]["bridgeEffects"], json!([]));
    m["continuationJournal"][1]["bridgeEffects"] = b.clone();
    change(EditMeta(m.to_string()))?;
    append("one밤!")?;
    change(SelectSwipe(1))?;
    assert_eq!(
        change(SelectSwipe(0))?["continuationJournal"][1]["bridgeEffects"],
        b
    );
    let edited = change(EditBody("edited".into()))?;
    assert!(edited.get("continuationJournal").is_none());
    assert_eq!(edited["bridgeEffects"], json!([a[0], b[0]]));
    // Isolate the metadata predicate: even an empty scriptEffects array would qualify.
    change(EditMeta(
        json!({"bridgeEffects":edited["bridgeEffects"]}).to_string(),
    ))?;
    tx.execute("CREATE TABLE local_visibility_state(id INTEGER)", [])?;
    let candidates = |upto| events_mentioning(&tx, "a", "setvar", upto, &Sight::scene_all(None));
    assert!(candidates(0)?.is_empty());
    assert_eq!(candidates(1)?.len(), 1);
    change(EditMeta(json!({"otherBridgeEffects":{"1":b}}).to_string()))?;
    assert!(candidates(1)?.is_empty());
    Ok(())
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
fn fork_status_displays_remap_only_enabled_applicable_panels() -> Result<()> {
    use serde_json::{json, Value};
    let mut db = setup()?;
    db.execute_batch(WRITINGS_MIGRATION.sql)?;
    db.execute_batch("CREATE TABLE story_cast(story_id TEXT NOT NULL,person_id TEXT NOT NULL,added_at INTEGER NOT NULL,PRIMARY KEY(story_id,person_id))")?;
    let tx = db.transaction()?;
    for (id, scope, owner, enabled) in [
        ("global-panel", "global", None, true),
        ("story-panel", "story", Some("a"), true),
        ("disabled-panel", "story", Some("a"), false),
        ("char-panel", "character", Some("p"), true),
    ] {
        library_upsert(
            &tx,
            LibraryInput {
                id: Some(id.into()),
                kind: "status_panel".into(),
                name: id.into(),
                scope: scope.into(),
                scope_id: owner.map(Into::into),
                enabled,
                sort_order: 0,
                data_json: json!({"template":"<p>status</p>"}).to_string(),
                raw_json: None,
            },
        )?;
    }
    add_cast_member(&tx, "a", "p")?;
    let config = json!({"statusDisplays":[{"panelId":"global-panel","place":"top"},{"panelId":"story-panel","place":"frame","emoji":"🌱"},{"panelId":"disabled-panel","place":"inline"},{"panelId":"missing-panel","place":"sticker"},{"panelId":"char-panel","place":"sticker"}]});
    tx.execute(
        "UPDATE story SET meta_json=? WHERE id='a'",
        [config.to_string()],
    )?;
    let child = fork_story(&tx, "a", Some(1), "B")?;
    let data: Value = serde_json::from_str(&child.meta_json).unwrap();
    let copy = library_list(&tx, Some("status_panel"), false)?
        .into_iter()
        .find(|x| x.scope_id.as_ref() == Some(&child.id) && x.name == "story-panel")
        .unwrap();
    assert_ne!(copy.id, "story-panel");
    assert_eq!(
        data["statusDisplays"],
        json!([{"panelId":"global-panel","place":"top"},{"panelId":copy.id,"place":"frame","emoji":"🌱"},{"panelId":"char-panel","place":"sticker"}])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&story(&tx, "a")?.meta_json).unwrap(),
        config
    );
    assert_eq!(
        serde_json::from_str::<Value>(&story(&tx, &child.id)?.meta_json).unwrap(),
        data
    );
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
