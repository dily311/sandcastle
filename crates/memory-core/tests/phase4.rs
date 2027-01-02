use memory_core::*;
use rusqlite::{params, Connection, Transaction};
use serde_json::json;
use story_core::{self as s, EventMutation, EventMutationHook, Result};

fn db(ops: bool) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    for sql in [s::SCHEMA_V1_SQL, SCHEMA_V1_SQL, s::GENERATION_MIGRATION.sql] {
        c.execute_batch(sql).unwrap();
    }
    c.execute_batch(
        "PRAGMA foreign_keys=ON;
        INSERT INTO story_meta VALUES(1,'db',6,0);
        INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('s','Book',0,0,0);",
    )
    .unwrap();
    for id in ["a", "b", "c", "d", "a\0b"] {
        c.execute("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES(?,'Name','character',0,0)",[id]).unwrap();
    }
    if ops {
        c.execute_batch(s::MEMORY_OPS_MIGRATION.sql).unwrap();
        c.execute_batch(s::MEMORY_ASSISTANT_PROVENANCE_MIGRATION.sql)
            .unwrap();
    }
    c
}
fn append(tx: &Transaction<'_>, ids: &[&str]) -> Result<i64> {
    Ok(s::append_event(
        tx,
        s::AppendEventInput {
            story_id: "s".into(),
            channel: "scene".into(),
            kind: "talk".into(),
            uid: None,
            actor_id: None,
            place: None,
            body: "story".into(),
            at_ms: None,
            meta_json: None,
            audience_ids: ids.iter().map(|s| s.to_string()).collect(),
        },
    )?
    .seq)
}
const ALL: &str = r#"{
"short_term_notes":[{"kind":"goal","note_key":"n","body":"buy it","origin_seq":1}],
"world_facts":[{"kind":"item","fact_key":"f","title":"scarf","witness_ids":["a","c"]}],
"character_beliefs":[{"owner_id":"a","topic_key":"t","value":"blue"},{"owner_id":"c","topic_key":"t","value":"never"}],
"character_memories":[{"owner_id":"a","topic_key":"m","summary":"gift"},{"owner_id":"ghost","topic_key":"m","summary":"bad"}],
"episode":{"title":"day","summary":"shop","start_seq":7,"end_seq":8,"witness_ids":["c"],"source_seqs":[8]}}"#;
fn apply(tx: &Transaction<'_>, start: i64, end: i64, text: &str) -> Result<extract::Counts> {
    let span = extract::select_span(tx, "s", "scene", Some(start), Some(end))?;
    extract::apply(tx, &span, extract::parse_extraction_json(text)?, true)
}
fn snapshot(tx: &Transaction<'_>, id: &str) -> MemorySnapshot {
    list_memories(tx, id, &[], false, true).unwrap()
}
fn mark(tx: &Transaction<'_>, story: &str) -> (i64, i64) {
    let (a, b, _) = watermarks(tx, story, "scene").unwrap();
    (a, b)
}
fn change(tx: &Transaction<'_>, kind: &str, id: &str, action: Mutation) -> String {
    mutate_item(tx, "s", kind, id, action).unwrap().0.id
}
#[test]
fn bounds_and_audience_homogeneity() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a", "b"])?;
    append(&tx, &["b", "a"])?;
    append(&tx, &["a"])?;
    append(&tx, &[])?;
    let span = extract::select_span(&tx, "s", "scene", None, None)?;
    assert_eq!((span.start, span.end), (1, 2));
    assert_eq!(span.audience, ["a", "b"]);
    for (a, b) in [(1, 3), (4, 4), (5, 6)] {
        assert_eq!(
            extract::select_span(&tx, "s", "scene", Some(a), Some(b))
                .err()
                .unwrap()
                .code(),
            "VALIDATION_ERROR"
        );
    }
    let note = json!({"kind":"rule","note_key":"k","body":"ok"});
    let kept =
        extract::parse_extraction_json(&json!({"short_term_notes":vec![note;33]}).to_string())?;
    assert_eq!(kept.dropped(), 1, "the ones over the limit");
    for bad in [
        json!({"world_facts":[{"kind":"wrong","fact_key":"f","title":"a"}]}),
        json!({"episode":{"title":"ok","summary":"é".repeat(2049)}}),
        json!({"character_memories":[{"owner_id":"a","topic_key":" ","summary":"a"}]}),
    ] {
        assert_eq!(
            extract::parse_extraction_json(&bad.to_string())
                .err()
                .unwrap()
                .code(),
            "MEMORY_EXTRACT_PARSE_ERROR"
        );
    }
    assert!(extract::parse_extraction_json(&" ".repeat(262145)).is_err());
    Ok(())
}
fn failed(text: &str) -> bool {
    match extract::parse_extraction_json(text) {
        Ok(_) => false,
        Err(e) => e.code() == "MEMORY_EXTRACT_PARSE_ERROR",
    }
}
#[test]
fn an_answer_is_read_through_what_a_model_puts_around_it() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a", "b"])?;
    for (i, text) in [
        format!("```json\n{ALL}\n```"),
        format!("Here are the {{memories}} you asked for:\n{ALL}\nAnything else? {{}}"),
        format!("If nothing changed I would return {{}}, otherwise:\n```json\n{ALL}\n```"),
        format!("For {{\"a\", \"b\"}}:\n```json\n{ALL}\n```"),
        ALL.replacen('{', r#"{"comment":"three of them","confidence":0.9,"#, 1),
        ALL.replace(
            r#""kind":"item","#,
            r#""kind":"item","mood":"calm","detail":null,"#,
        ),
    ]
    .iter()
    .enumerate()
    {
        let counts = apply(&tx, 1, 1, text)?;
        assert_eq!(
            (
                counts.notes,
                counts.facts,
                counts.beliefs,
                counts.memories,
                counts.episode,
                counts.dropped
            ),
            (1, 1, 1, 1, true, 0),
            "{i}"
        );
    }
    Ok(())
}
#[test]
fn one_wrong_item_does_not_take_the_others_with_it() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a", "b"])?;
    let mut facts: Vec<_> = (0..9)
        .map(|i| json!({"kind":"item","fact_key":format!("f{i}"),"title":"scarf"}))
        .collect();
    facts.insert(4, json!({"kind":"feeling","fact_key":"x","title":"sad"}));
    let text = json!({
        "world_facts": facts,
        "character_beliefs": "none",
        "character_memories": [7, {"owner_id":"a","topic_key":"m","summary":"x".repeat(4097)}],
        "episode": {"title":"day","summary":"shop","quotes":["kept",null,3]},
    });
    let counts = apply(&tx, 1, 1, &text.to_string())?;
    assert_eq!((counts.facts, counts.episode, counts.dropped), (9, true, 4));
    Ok(())
}
#[test]
fn an_answer_with_nothing_to_keep_fails_and_an_empty_one_does_not() -> Result<()> {
    for bad in [
        "",
        "I cannot help with that.",
        &ALL[..ALL.len() - 40],
        &format!("Instead of {{}}, here:\n{}", &ALL[..ALL.len() - 40]),
        r#"```json
{"short_term_notes":[{"kind":"goal","note_key":"n","body":"buy"#,
        r#"{"error":"too long"}"#,
        r#"{"world_facts":[{"kind":"feeling","fact_key":"x","title":"sad"}]}"#,
    ] {
        assert!(failed(bad), "{bad}");
    }
    for nothing in [
        "{}",
        "```\n{ }\n```",
        r#"{"world_facts":[],"episode":null}"#,
    ] {
        assert!(!failed(nothing), "{nothing}");
    }
    let joined =
        compress::parse("Sure!\n```json\n{\"title\":null,\"summary\":\"ok\",\"n\":1}\n```");
    assert!(joined.is_ok());
    for bad in [
        r#"{"title":"only"}"#,
        r#"{"summary":" "}"#,
        r#"{"summary":"cut"#,
    ] {
        assert!(compress::parse(bad).is_err(), "{bad}");
    }
    Ok(())
}
fn asked(tx: &Transaction<'_>, seq: i64) -> Result<serde_json::Value> {
    let span = extract::select_span(tx, "s", "scene", Some(seq), Some(seq))?;
    let known = span.known(tx)?;
    Ok(serde_json::from_str(&span.prompt(false, &known)).unwrap())
}
fn promise(key: &str, title: &str, status: &str) -> String {
    json!({"world_facts":[{"kind":"promise","fact_key":key,"title":title,"status":status}]})
        .to_string()
}
fn open_facts(tx: &Transaction<'_>, who: &str) -> Result<Vec<String>> {
    let m = list_memories(tx, "s", &[who.into()], false, false)?;
    Ok(m.world_facts.into_iter().map(|f| f.title).collect())
}
#[test]
fn a_kept_or_cancelled_promise_is_closed_under_the_key_it_was_given() -> Result<()> {
    for status in ["done", "cancelled"] {
        let mut c = db(true);
        let tx = c.transaction()?;
        append(&tx, &["a", "b"])?;
        append(&tx, &["a", "b"])?;
        apply(&tx, 1, 1, &promise("cafe", "Meet at the cafe", "ongoing"))?;
        assert_eq!(open_facts(&tx, "a")?, ["Meet at the cafe"]);
        let known = &asked(&tx, 2)?["known"];
        assert_eq!(known[0]["layer"], "world_facts");
        assert_eq!(
            (&known[0]["kind"], &known[0]["key"]),
            (&json!("promise"), &json!("cafe"))
        );
        assert_eq!(known[0]["text"], "Meet at the cafe");
        apply(&tx, 2, 2, &promise("cafe", "Meet at the cafe", status))?;
        assert!(open_facts(&tx, "a")?.is_empty());
        assert!(asked(&tx, 2)?["known"].as_array().unwrap().is_empty());
    }
    Ok(())
}
#[test]
fn a_talk_is_gathered_with_names_and_without_what_someone_in_it_does_not_know() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    tx.execute("UPDATE person SET name='유나' WHERE id='a'", [])?;
    append(&tx, &["a"])?;
    append(&tx, &["b"])?;
    append(&tx, &["a", "b"])?;
    append(&tx, &["a"])?;
    apply(
        &tx,
        1,
        1,
        &json!({
            "short_term_notes":[{"kind":"goal","note_key":"SECRET","body":"SECRET"}],
            "world_facts":[{"kind":"promise","fact_key":"SECRET","title":"SECRET"}],
            "character_beliefs":[{"owner_id":"a","topic_key":"SECRET","value":"SECRET"}],
            "character_memories":[{"owner_id":"a","topic_key":"SECRET","summary":"SECRET"}],
            "episode":{"title":"SECRET","summary":"SECRET"},
        })
        .to_string(),
    )?;
    for others in [2, 3] {
        assert!(!asked(&tx, others)?.to_string().contains("SECRET"));
    }
    let alone = asked(&tx, 4)?;
    assert_eq!(alone["people"], json!([{"id":"a","name":"유나"}]));
    let layers: Vec<_> = alone["known"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| &k["layer"])
        .collect();
    assert_eq!(layers.len(), 4);
    // The one who plays the story is there in every talk.
    tx.execute("UPDATE story SET persona_id='b' WHERE id='s'", [])?;
    let known = asked(&tx, 3)?["known"].clone();
    let mut layers: Vec<_> = known
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["layer"].as_str().unwrap())
        .collect();
    layers.sort_unstable();
    assert_eq!(layers, ["character_beliefs", "character_memories"]);
    // What the persona learned with someone else does not enter this talk.
    let secret_with_c = append(&tx, &["b", "c"])?;
    apply(
        &tx,
        secret_with_c,
        secret_with_c,
        &json!({
            "character_beliefs":[{"owner_id":"b","topic_key":"C_SECRET","value":"C_SECRET"}],
            "character_memories":[{"owner_id":"b","topic_key":"C_SECRET","summary":"C_SECRET"}],
        })
        .to_string(),
    )?;
    assert!(!asked(&tx, 3)?.to_string().contains("C_SECRET"));
    Ok(())
}
#[test]
fn episode_flag_and_expired_notes_keep_their_boundaries() -> Result<()> {
    assert!(extract::parse_extraction(
        r#"{"world_facts":[{"kind":"wrong","fact_key":"f","title":"a"}],"episode":{"title":"ok","summary":"ok"}}"#,
        false,
    )
    .is_err());
    let empty = extract::parse_extraction(r#"{"world_facts":[],"episode":{}}"#, false)?;
    assert_eq!(empty.dropped(), 0);

    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a"])?;
    append(&tx, &["c"])?;
    apply(
        &tx,
        1,
        1,
        r#"{"short_term_notes":[{"kind":"intent","note_key":"plan","body":"Yuna's"}]}"#,
    )?;
    let yuna_note = snapshot(&tx, "s").short_term_notes[0].id.clone();
    change(&tx, "short_term_note", &yuna_note, Mutation::Suppress);
    MemoryMutationHook.chapter_split(&tx, "s", 1, 2)?;
    apply(
        &tx,
        2,
        2,
        r#"{"short_term_notes":[{"kind":"intent","note_key":"plan","body":"Minji's"}]}"#,
    )?;
    let minji_notes = list_memories(&tx, "s", &["c".into()], false, false)?.short_term_notes;
    assert_eq!(minji_notes.len(), 1);
    assert_eq!(minji_notes[0].body, "Minji's");
    Ok(())
}
#[test]
fn a_key_made_up_twice_does_not_replace_what_others_know() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a"])?;
    append(&tx, &["b"])?;
    append(&tx, &["b"])?;
    apply(&tx, 1, 1, &promise("cafe", "Yuna's", "ongoing"))?;
    apply(&tx, 2, 2, &promise("cafe", "Minji's", "ongoing"))?;
    assert_eq!(open_facts(&tx, "a")?, ["Yuna's"]);
    assert_eq!(open_facts(&tx, "b")?, ["Minji's"]);
    let key = asked(&tx, 3)?["known"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(key, "cafe");
    let nobody = r#"{"world_facts":[{"kind":"promise","fact_key":"cafe","title":"Minji's, too","witness_ids":["ghost"]}]}"#;
    apply(&tx, 3, 3, nobody)?;
    assert_eq!(open_facts(&tx, "b")?, ["Minji's, too"]);
    assert_eq!(open_facts(&tx, "a")?, ["Yuna's"]);
    // By the key it was told, or by the one it made up again.
    apply(&tx, 3, 3, &promise("cafe", "Minji's, later", "ongoing"))?;
    assert_eq!(open_facts(&tx, "b")?, ["Minji's, later"]);
    apply(&tx, 3, 3, &promise(&key, "Minji's", "done"))?;
    assert!(open_facts(&tx, "b")?.is_empty());
    assert_eq!(open_facts(&tx, "a")?, ["Yuna's"]);
    Ok(())
}
#[test]
fn what_three_know_is_not_taken_from_the_one_who_was_away() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a", "b", "c"])?;
    append(&tx, &["a", "b"])?;
    append(&tx, &["a", "b"])?;
    apply(&tx, 1, 1, &promise("trip", "Go on a trip", "ongoing"))?;
    apply(
        &tx,
        2,
        2,
        &promise("trip", "Go on a trip by train", "ongoing"),
    )?;
    assert_eq!(open_facts(&tx, "c")?, ["Go on a trip"]);
    // Over is over for everyone.
    apply(&tx, 3, 3, &promise("trip", "Go on a trip", "done"))?;
    assert!(open_facts(&tx, "c")?.is_empty());
    Ok(())
}
#[test]
fn only_so_much_of_what_is_known_is_sent() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a"])?;
    append(&tx, &["a"])?;
    let facts = |from: usize| -> Vec<_> {
        (from..from + 30)
            .map(|i| json!({"kind":"item","fact_key":format!("f{i}"),"title":"가".repeat(300)}))
            .collect()
    };
    apply(&tx, 1, 1, &json!({"world_facts":facts(0)}).to_string())?;
    apply(&tx, 1, 1, &json!({"world_facts":facts(30)}).to_string())?;
    apply(&tx, 1, 1, &promise("p", "Keep it", "ongoing"))?;
    let known = asked(&tx, 2)?["known"].clone();
    let known = known.as_array().unwrap();
    assert_eq!(known.len(), extract::MAX_KNOWN);
    assert_eq!(known[0]["key"], "p");
    assert!(known
        .iter()
        .all(|k| k["text"].as_str().unwrap().chars().count() <= 100));
    Ok(())
}
#[test]
fn metadata_keeps_extracted_memories_and_pending_reads_across_forks() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let seq = append(&tx, &["a", "c"])?;
    apply(&tx, seq, seq, ALL)?;
    let child = s::fork_story(&tx, "s", Some(seq), "copy")?.id;
    let pending = |id| extract::select_span(&tx, id, "scene", Some(seq), Some(seq));
    let parent_read = pending("s")?;
    let child_read = pending(&child)?;
    let active = |id| -> Result<_> {
        let m = list_memories(&tx, id, &[], false, false)?;
        Ok((
            m.episodes[0].version.id.clone(),
            m.world_facts[0].id.clone(),
            m.character_memories[0].id.clone(),
            m.short_term_notes[0].id.clone(),
            m.beliefs[0].id.clone(),
        ))
    };
    let before = active("s")?;
    let edit = |meta: &str| {
        s::mutate_event(
            &tx,
            &MemoryMutationHook,
            "s",
            seq,
            EventMutation::EditMeta(meta.into()),
        )
    };
    let epoch = s::story(&tx, "s")?.cache_epoch;
    let original = s::winner(&tx, "s", seq)?;
    let updated = edit(r#"{"stage":{"expression":"happy"}}"#)?;
    assert_eq!(updated.rev, original.rev + 1);
    assert_eq!(updated.body, original.body);
    assert_ne!(updated.meta_json, original.meta_json);
    assert!(parent_read.unchanged(&tx)? && child_read.unchanged(&tx)?);
    edit(
        r#"{"reactions":[],"reasoning":{},"written":{},"otherWritten":{},"recalled":[],"otherReasoning":{},"otherRecalled":{},"otherMemoryUsages":{}}"#,
    )?;
    edit("{}")?;
    assert_eq!(s::story(&tx, "s")?.cache_epoch, epoch);
    // Attachments and future prompt keys are not extraction text.
    edit(r#"{"attachments":["photo"]}"#)?;
    assert_eq!(s::story(&tx, "s")?.cache_epoch, epoch + 1);
    edit(r#"{"attachments":["photo"],"gameState":{"turn":2}}"#)?;
    assert_eq!(s::story(&tx, "s")?.cache_epoch, epoch + 2);
    for id in ["s", &child] {
        assert_eq!(mark(&tx, id), (seq, 0));
        assert_eq!(active(id)?, before);
    }
    assert!(parent_read.unchanged(&tx)?);
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        seq,
        EventMutation::EditBody("changed".into()),
    )?;
    assert!(!parent_read.unchanged(&tx)?);
    assert_eq!(mark(&tx, "s"), (0, 0));
    assert!(list_memories(&tx, "s", &[], false, false)?
        .episodes
        .is_empty());
    assert!(child_read.unchanged(&tx)?);
    assert_eq!(active(&child)?, before);
    Ok(())
}

#[test]
fn extraction_checks_attribution_even_without_a_revision_change() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a", "c"])?;
    let span = extract::select_span(&tx, "s", "scene", Some(1), Some(1))?;
    for sql in [
        "UPDATE event SET actor_id='c'",
        "UPDATE event SET at_ms=at_ms+1",
        "UPDATE event SET kind='user'",
        "DELETE FROM event_audience WHERE person_id='a'",
    ] {
        tx.execute_batch("SAVEPOINT attribution")?;
        tx.execute(sql, [])?;
        assert!(!span.unchanged(&tx)?, "{sql}");
        tx.execute_batch("ROLLBACK TO attribution; RELEASE attribution")?;
    }
    Ok(())
}

#[test]
fn hidden_controls_update_reply_notes_without_reextracting_the_story() -> Result<()> {
    let mut c = db(true);
    c.execute_batch("CREATE TABLE provider_profiles(id TEXT PRIMARY KEY);")?;
    c.execute_batch(s::LIBRARY_MIGRATION.sql)?;
    let tx = c.transaction()?;
    let seq = append(&tx, &["a", "c"])?;
    tx.execute("UPDATE event SET kind='assistant'", [])?;
    apply(&tx, seq, seq, ALL)?;
    let span = extract::select_span(&tx, "s", "scene", Some(seq), Some(seq))?;
    let edit = |text: &str| {
        s::mutate_event(
            &tx,
            &MemoryMutationHook,
            "s",
            seq,
            EventMutation::EditBody(text.into()),
        )
    };
    let note_id = snapshot(&tx, "s").short_term_notes[0].id.clone();
    edit("story <updateVar>{}</updateVar><recall>yesterday</recall>")?;
    assert!(span.unchanged(&tx)?);
    let (_, index) = s::append_swipe(
        &tx,
        &MemoryMutationHook,
        "s",
        seq,
        "story <note kind='goal' key='plan'>go</note>".into(),
    )?;
    let active = || list_memories(&tx, "s", &[], false, false);
    let m = active()?;
    let plan = m.short_term_notes.iter().find(|n| n.body == "go").unwrap();
    assert!(m.short_term_notes.iter().any(|n| n.id == note_id));
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        seq,
        EventMutation::EditMeta(r#"{"recalled":[1]}"#.into()),
    )?;
    assert!(active()?.short_term_notes.iter().any(|n| n.id == plan.id));
    for (swipe, has_plan) in [(0, false), (index, true)] {
        s::mutate_event(
            &tx,
            &MemoryMutationHook,
            "s",
            seq,
            EventMutation::SelectSwipe(swipe),
        )?;
        assert_eq!(
            active()?.short_term_notes.iter().any(|n| n.body == "go"),
            has_plan
        );
        assert!(span.unchanged(&tx)?);
        assert_eq!(mark(&tx, "s"), (seq, 0));
    }
    edit("story")?;
    let m = active()?;
    assert_eq!(m.short_term_notes.len(), 1);
    assert_eq!(m.short_term_notes[0].id, note_id);
    assert_eq!(m.episodes.len(), 1);
    assert_eq!(mark(&tx, "s"), (seq, 0));
    assert!(span.unchanged(&tx)?);
    Ok(())
}

#[test]
fn full_span_dependencies_anchor_and_branch_local_coverage() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    for _ in 1..=15 {
        append(&tx, &["a", "b"])?;
    }
    let counts = apply(&tx, 1, 15, ALL)?;
    assert_eq!(
        (
            counts.notes,
            counts.facts,
            counts.beliefs,
            counts.memories,
            counts.episode,
            counts.invalid_owners
        ),
        (1, 1, 1, 1, true, 2)
    );
    let m = snapshot(&tx, "s");
    assert_eq!(m.world_facts[0].witness_ids, ["a"]);
    let ep = &m.episodes[0];
    assert_eq!((ep.start_seq, ep.end_seq), (1, 15));
    assert_eq!(ep.witness_ids, ["a", "b"]);
    assert_eq!(
        tx.query_row("SELECT count(*) FROM memory_sources", [], |r| r
            .get::<_, i64>(0))?,
        60
    );
    assert_eq!(
        tx.query_row(
            "SELECT count(*) FROM memory_versions WHERE anchor=15",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        5
    );
    let early = s::fork_story(&tx, "s", Some(10), "early")?.id;
    let e = snapshot(&tx, &early);
    assert!(
        e.episodes.is_empty()
            && e.world_facts.is_empty()
            && e.beliefs.is_empty()
            && e.character_memories.is_empty()
            && e.short_term_notes.is_empty()
    );
    assert_eq!(mark(&tx, &early), (0, 0));
    let id = change(
        &tx,
        "short_term_note",
        &m.short_term_notes[0].id,
        Mutation::Pin,
    );
    assert_eq!(
        tx.query_row(
            "SELECT count(*) FROM short_term_note_sources WHERE note_id=?",
            [id],
            |r| r.get::<_, i64>(0)
        )?,
        15
    );
    let full = s::fork_story(&tx, "s", Some(15), "full")?.id;
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        &full,
        3,
        EventMutation::EditBody("new".into()),
    )?;
    assert_eq!(mark(&tx, &full), (0, 0));
    let m = snapshot(&tx, &full);
    assert_eq!(m.short_term_notes[0].status, "expired");
    assert_eq!(m.episodes[0].version.status, "stale");
    assert_eq!(mark(&tx, "s"), (15, 0));
    apply(&tx, 1, 4, "{}")?;
    for action in [
        EventMutation::SoftDelete,
        EventMutation::Purge,
        EventMutation::EditBody("x".into()),
    ] {
        let child = s::fork_story(&tx, "s", Some(15), "child")?.id;
        s::mutate_event(&tx, &MemoryMutationHook, &child, 5, action)?;
        assert_eq!(mark(&tx, &child), (4, 0));
    }
    assert_eq!(mark(&tx, "s"), (15, 0));
    Ok(())
}
#[test]
fn contiguous_out_of_order_and_protected_writes() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    for _ in 1..=100 {
        append(&tx, &["a", "b"])?;
    }
    assert_eq!(extract::select_span(&tx, "s", "scene", None, None)?.end, 50);
    assert!(extract::select_span(&tx, "s", "scene", Some(1), Some(51)).is_err());
    apply(&tx, 51, 100, ALL)?;
    assert_eq!(mark(&tx, "s"), (0, 0));
    let m = snapshot(&tx, "s");
    let note = change(
        &tx,
        "short_term_note",
        &m.short_term_notes[0].id,
        Mutation::Pin,
    );
    change(&tx, "short_term_note", &note, Mutation::Suppress);
    change(
        &tx,
        "world_fact",
        &m.world_facts[0].id,
        Mutation::Edit("edited".into()),
    );
    upsert_character_memory(
        &tx,
        CharacterMemoryInput {
            story_id: "s".into(),
            owner_id: "a".into(),
            topic_key: "m".into(),
            summary: "manual".into(),
            ..Default::default()
        },
    )?;
    for _ in 0..2 {
        let count = apply(&tx, 1, 50, ALL)?;
        assert_eq!((count.overrides, count.older), (2, 2));
        assert_eq!(mark(&tx, "s"), (100, 0));
    }
    let count = apply(&tx, 51, 100, ALL)?;
    assert_eq!(count.overrides, 2);
    let m = snapshot(&tx, "s");
    let n = &m.short_term_notes[0];
    assert!(n.pinned && n.suppressed);
    assert_ne!(n.id, note);
    assert_eq!(m.character_memories[0].summary, "manual");
    assert_eq!(m.world_facts[0].title, "edited");
    Ok(())
}

fn episode(tx: &Transaction<'_>, seq: i64, ids: &[&str]) -> Result<String> {
    append_episode(
        tx,
        SummaryInput {
            story_id: "s".into(),
            lineage_id: format!("e{seq}"),
            start_seq: seq,
            end_seq: seq,
            summary: format!("secret{seq}"),
            source_seqs: vec![seq],
            witness_ids: Some(ids.iter().map(|s| s.to_string()).collect()),
        },
        "title",
        "1970-01-01",
    )
}
fn plan(tx: &Transaction<'_>, story: &str, tier: u8) -> Result<compress::Plan> {
    compress::plan(
        tx,
        compress::Scope {
            story: story.into(),
            tier,
            channel: None,
            start: 1,
            end: s::tip_seq(tx, story)?,
        },
    )
}
fn run(tx: &Transaction<'_>, story: &str, tier: u8, expected: (u32, u32)) -> Result<()> {
    let plan = plan(tx, story, tier)?;
    let prompts = plan.prompts(None);
    assert_eq!(prompts.len(), expected.0 as usize);
    assert!(plan.unchanged(tx)?);
    let outputs = prompts
        .iter()
        .map(|_| compress::parse(r#"{"title":"private","summary":"compressed"}"#).unwrap())
        .collect();
    assert_eq!(plan.apply(tx, outputs)?, expected);
    Ok(())
}
#[test]
fn migration_backfills_and_protects_legacy_rows() -> Result<()> {
    let mut c = db(false);
    let tx = c.transaction()?;
    append(&tx, &["a", "b"])?;
    let id = upsert_short_term(
        &tx,
        UpsertShortTermNoteInput {
            story_id: "s".into(),
            kind: "goal".into(),
            note_key: "n".into(),
            body: "legacy".into(),
            origin_seq: None,
            witness_ids: None,
            pinned: None,
        },
    )?
    .id;
    let key = compress::witness_key(&["a".into(), "b".into()])?;
    let block = append_arc_block(
        &tx,
        SummaryInput {
            story_id: "s".into(),
            lineage_id: format!("blk:t2:*:1-1:{}", &key[..16]),
            start_seq: 1,
            end_seq: 1,
            summary: "legacy".into(),
            source_seqs: vec![1],
            witness_ids: None,
        },
        ArcBlockInput {
            arc_lineage_id: "arc:t2:*:1-1".into(),
            witness_key: key,
            tier: 2,
            title: "old".into(),
            parents: vec![],
        },
    )?;
    tx.execute_batch(s::MEMORY_OPS_MIGRATION.sql)?;
    assert_eq!(apply(&tx, 1, 1, ALL)?.overrides, 1);
    assert_eq!(snapshot(&tx, "s").short_term_notes[0].id, id);
    tx.execute(
        "UPDATE arc_blocks SET suppressed=1,status='stale' WHERE id=?",
        [&block],
    )?;
    run(&tx, "s", 2, (0, 1))?;
    assert_eq!(snapshot(&tx, "s").arc_blocks[0].version.id, block);
    tx.execute("DELETE FROM arc_block_witnesses WHERE person_id='b'", [])?;
    assert_eq!(plan(&tx, "s", 2).unwrap_err().code(), "VALIDATION_ERROR");
    Ok(())
}
#[test]
fn exact_witness_partitions_and_cap() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let a = compress::witness_key(&["a".into(), "b".into()])?;
    assert_eq!(a.len(), 64);
    assert_ne!(a, compress::witness_key(&["a\0b".into()])?);
    append(&tx, &["a", "b"])?;
    assert_eq!(
        plan(&tx, "s", 2).unwrap_err().code(),
        "MEMORY_NOTHING_TO_COMPRESS"
    );
    episode(&tx, 1, &[])?;
    assert_eq!(plan(&tx, "s", 2).unwrap_err().code(), "VALIDATION_ERROR");
    episode(&tx, 1, &["a", "b"])?;
    let groups: &[&[&str]] = &[
        &["a\0b"],
        &["a"],
        &["b"],
        &["c"],
        &["d"],
        &["a", "c"],
        &["a", "d"],
        &["b", "d"],
    ];
    for (i, ids) in groups.iter().enumerate() {
        let n = append(&tx, ids)?;
        episode(&tx, n, ids)?;
        if i == 0 {
            let prompts = plan(&tx, "s", 2)?.prompts(None);
            assert_eq!(prompts.len(), 2);
            assert!(prompts
                .iter()
                .all(|p| p.contains("secret1") ^ p.contains("secret2")));
        }
    }
    assert_eq!(plan(&tx, "s", 2).unwrap_err().code(), "VALIDATION_ERROR");
    Ok(())
}
fn pair(tx: &Transaction<'_>) -> Result<(String, String)> {
    append(tx, &["a"])?;
    append(tx, &["b"])?;
    let one = episode(tx, 1, &["a"])?;
    let two = episode(tx, 2, &["b"])?;
    run(tx, "s", 2, (2, 0))?;
    Ok((one, two))
}
fn block(tx: &Transaction<'_>, who: &str) -> String {
    list_memories(tx, "s", &[who.into()], false, true)
        .unwrap()
        .arc_blocks[0]
        .version
        .id
        .clone()
}
#[test]
fn protected_block_survives_excluded_source_and_arc_replacement() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let (one, two) = pair(&tx)?;
    let arc = snapshot(&tx, "s").arcs[0].id.clone();
    let arc = change(&tx, "arc", &arc, Mutation::Pin);
    let arc = change(&tx, "arc", &arc, Mutation::Suppress);
    change(&tx, "arc", &arc, Mutation::Edit("manual title".into()));
    let b1 = change(
        &tx,
        "arc_block",
        &block(&tx, "a"),
        Mutation::Edit("protected".into()),
    );
    let one = change(&tx, "episode", &one, Mutation::Suppress);
    change(&tx, "episode", &two, Mutation::Edit("changed".into()));
    run(&tx, "s", 2, (1, 0))?;
    let arc = snapshot(&tx, "s").arcs.remove(0);
    assert!(arc.pinned && arc.suppressed && arc.user_override);
    assert!(tx.prepare("SELECT 1 FROM arcs WHERE id=? AND title='manual title' AND id NOT IN(SELECT memory_id FROM memory_auto_origins)")?.exists([&arc.id])?);
    assert!(tx
        .prepare("SELECT 1 FROM arc_block_memberships WHERE arc_id=? AND block_id=?")?
        .exists([&arc.id, &b1])?);
    change(&tx, "episode", &one, Mutation::Unsuppress);
    run(&tx, "s", 2, (0, 2))?;
    let b1 = change(&tx, "arc_block", &b1, Mutation::Suppress);
    run(&tx, "s", 2, (0, 2))?;
    assert_eq!(block(&tx, "a"), b1);
    Ok(())
}
#[test]
fn partial_reuse_membership_and_fork_isolated_cascade() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let (_, two) = pair(&tx)?;
    let b1 = block(&tx, "a");
    let child = s::fork_story(&tx, "s", Some(2), "child")?.id;
    run(&tx, &child, 2, (0, 2))?;
    change(&tx, "episode", &two, Mutation::Edit("changed".into()));
    run(&tx, "s", 2, (1, 1))?;
    let arc = snapshot(&tx, "s").arcs.remove(0);
    assert_eq!(block(&tx, "a"), b1);
    for id in [&b1, &block(&tx, "b")] {
        assert!(tx
            .prepare("SELECT 1 FROM arc_block_memberships WHERE arc_id=? AND block_id=?")?
            .exists([&arc.id, id])?);
    }
    assert_eq!(mark(&tx, "s").1, 2);
    let rev = s::bump_revision(&tx)?;
    tx.execute(
        "INSERT INTO memory_version_edges VALUES('episode',?,'arc_block',?,'s',?)",
        params![two, b1, rev],
    )?;
    mutate_item(&tx, &child, "episode", &two, Mutation::Suppress)?;
    let inherited = snapshot(&tx, &child);
    assert_eq!(
        inherited
            .arc_blocks
            .iter()
            .find(|b| b.version.id == b1)
            .unwrap()
            .version
            .status,
        "active"
    );
    assert_eq!(mark(&tx, &child).1, 1);
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        1,
        EventMutation::EditBody("changed".into()),
    )?;
    assert_eq!(mark(&tx, "s").1, 0);
    let m = snapshot(&tx, "s");
    assert_eq!(m.arcs[0].id, arc.id);
    assert_eq!(m.arcs[0].status, "stale");
    assert_eq!(
        m.arc_blocks
            .iter()
            .find(|b| b.version.id == b1)
            .unwrap()
            .version
            .status,
        "stale"
    );
    Ok(())
}
#[test]
fn no_tier_three_recursion_and_mutation_edges() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a"])?;
    let episode = episode(&tx, 1, &["a"])?;
    run(&tx, "s", 2, (1, 0))?;
    run(&tx, "s", 3, (1, 0))?;
    run(&tx, "s", 3, (0, 1))?;
    let child = s::fork_story(&tx, "s", Some(1), "child")?.id;
    let mut id = block(&tx, "a");
    for action in [
        Mutation::Pin,
        Mutation::Suppress,
        Mutation::Unsuppress,
        Mutation::Edit("manual".into()),
    ] {
        let edited = matches!(action, Mutation::Edit(_));
        id = change(&tx, "arc_block", &id, action);
        assert!(tx
            .prepare("SELECT 1 FROM arc_blocks WHERE id=? AND title='private'")?
            .exists([&id])?);
        assert_eq!(
            tx.prepare("SELECT 1 FROM memory_auto_origins WHERE memory_id=?")?
                .exists([&id])?,
            !edited
        );
        for sql in [
            "SELECT 1 FROM memory_version_edges WHERE parent_id=?",
            "SELECT 1 FROM memory_version_edges WHERE child_id=?",
            "SELECT 1 FROM arc_block_memberships WHERE block_id=?",
        ] {
            assert!(tx.prepare(sql)?.exists([&id])?);
        }
    }
    assert!(snapshot(&tx, "s")
        .arc_blocks
        .iter()
        .any(|b| b.version.status == "stale"));
    assert!(snapshot(&tx, &child)
        .arc_blocks
        .iter()
        .all(|b| b.version.status == "active"));
    let (new, _) = mutate_item(&tx, &child, "episode", &episode, Mutation::Pin)?;
    mutate_item(
        &tx,
        &child,
        "episode",
        &new.id,
        Mutation::Edit("new".into()),
    )?;
    assert!(snapshot(&tx, &child)
        .arc_blocks
        .iter()
        .all(|b| b.version.status == "stale"));
    Ok(())
}

#[test]
fn deleting_an_uncovered_gap_advances_at_the_post_update_hook() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    for _ in 0..3 {
        append(&tx, &["a"])?;
    }
    apply(&tx, 1, 1, "{}")?;
    apply(&tx, 3, 3, "{}")?;
    assert_eq!(mark(&tx, "s"), (1, 0));
    s::mutate_event(&tx, &MemoryMutationHook, "s", 2, EventMutation::SoftDelete)?;
    assert_eq!(mark(&tx, "s"), (3, 0));
    Ok(())
}

#[test]
fn replacing_episode_and_mutating_tier_two_invalidate_descendants() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    append(&tx, &["a"])?;
    episode(&tx, 1, &["a"])?;
    run(&tx, "s", 2, (1, 0))?;
    run(&tx, "s", 3, (1, 0))?;
    let b = block(&tx, "a");
    for action in [Mutation::Edit("edited".into()), Mutation::Suppress] {
        let child = s::fork_story(&tx, "s", Some(1), "child")?.id;
        let (changed, _) = mutate_item(&tx, &child, "arc_block", &b, action)?;
        let snap = snapshot(&tx, &child);
        assert!(snap
            .arc_blocks
            .iter()
            .any(|b| b.version.id != changed.id && b.version.status == "stale"));
        assert!(snapshot(&tx, "s")
            .arc_blocks
            .iter()
            .all(|b| b.version.status == "active"));
    }
    episode(&tx, 1, &["a"])?;
    assert!(snapshot(&tx, "s")
        .arc_blocks
        .iter()
        .all(|b| b.version.status == "stale"));
    assert_eq!(mark(&tx, "s").1, 0);
    Ok(())
}

#[test]
fn a_chapter_ends_notes_only_in_its_own_branch() -> Result<()> {
    for split_parent in [true, false] {
        let mut c = db(true);
        let tx = c.transaction()?;
        for _ in 0..4 {
            append(&tx, &["a", "b"])?;
        }
        for (key, kind, pinned) in [
            ("plan", "intent", false),
            ("pin", "rule", true),
            ("aim", "goal", false),
        ] {
            upsert_short_term(
                &tx,
                UpsertShortTermNoteInput {
                    story_id: "s".into(),
                    kind: kind.into(),
                    note_key: key.into(),
                    body: "promise".into(),
                    origin_seq: Some(1),
                    witness_ids: None,
                    pinned: Some(pinned),
                },
            )?;
        }
        let child = s::fork_story(&tx, "s", Some(4), "child")?.id;
        let (split, other) = if split_parent {
            ("s", child.as_str())
        } else {
            (child.as_str(), "s")
        };
        let audience = vec!["a".into(), "b".into()];
        let (chapter, ended) =
            s::split_chapter(&tx, &MemoryMutationHook, split, 4, "Two", audience, false)?;
        assert_eq!(ended, 1);
        let expired = |story: &str| {
            snapshot(&tx, story)
                .short_term_notes
                .into_iter()
                .filter(|n| n.status == "expired")
                .map(|n| n.note_key)
                .collect::<Vec<_>>()
        };
        assert_eq!(expired(split), ["plan"]);
        assert!(expired(other).is_empty());
        let after = s::fork_story(&tx, split, Some(chapter.seq), "after")?.id;
        assert_eq!(expired(&after), ["plan"]);
        let before = s::fork_story(&tx, split, Some(4), "before")?.id;
        assert!(expired(&before).is_empty());
    }
    Ok(())
}

#[test]
fn regression_editing_an_old_reply_does_not_revive_its_chapter_notes() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let body = "Wait. <note kind='intent' key='plan'>Old plan</note><note kind='rule' key='time'>Noon</note>";
    let ev = s::append_event(
        &tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            actor_id: Some("a".into()),
            channel: "scene".into(),
            kind: "assistant".into(),
            body: body.into(),
            audience_ids: vec!["a".into()],
            at_ms: None,
            place: None,
            meta_json: None,
        },
    )?;
    assert_eq!(apply_event_notes(&tx, &ev)?, 2);
    let (_, ended) = s::split_chapter(
        &tx,
        &MemoryMutationHook,
        "s",
        ev.seq,
        "Next",
        vec!["a".into()],
        false,
    )?;
    assert_eq!(ended, 2);
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        ev.seq,
        EventMutation::EditBody(body.replace("Wait.", "Wait!")),
    )?;
    assert!(list_memories(&tx, "s", &[], false, false)?
        .short_term_notes
        .is_empty());
    Ok(())
}

#[test]
fn regression_swipes_restore_structured_memory_usage() -> Result<()> {
    let mut c = db(true);
    c.execute_batch("CREATE TABLE provider_profiles(id TEXT PRIMARY KEY);")?;
    c.execute_batch(s::LIBRARY_MIGRATION.sql)?;
    let tx = c.transaction()?;
    let seq = append(&tx, &["a"])?;
    let used = |key: &str| {
        vec![recall::UsedMemoryRef {
            position: 0,
            memory_kind: "short_term_note".into(),
            memory_id: key.into(),
            label: key.into(),
            story_date: "today".into(),
        }]
    };
    let ev = s::winner(&tx, "s", seq)?;
    recall::record(&tx, &s::GenerationTarget::Event(&ev), &used("original"))?;
    let (new, _) = s::append_swipe(&tx, &MemoryMutationHook, "s", seq, "Other".into())?;
    recall::replace_for_event(&tx, &new, &used("new"))?;
    s::append_swipe(&tx, &MemoryMutationHook, "s", seq, "Empty".into())?;
    for (index, expected) in [
        (0, used("original")),
        (1, used("new")),
        (2, vec![]),
        (0, used("original")),
    ] {
        s::mutate_event(
            &tx,
            &MemoryMutationHook,
            "s",
            seq,
            EventMutation::SelectSwipe(index),
        )?;
        assert_eq!(recall::used_for_event(&tx, "s", seq)?, expected);
    }
    Ok(())
}

#[test]
fn recall_preserves_literal_bgm_shortened_by_a_long_hidden_note() -> Result<()> {
    let mut c = db(true);
    let tx = c.transaction()?;
    let seq = append(&tx, &[])?;
    let raw = format!(
        "<bgm>lantern<note>{}</note> dusk</bgm>",
        "hidden".repeat(50)
    );
    tx.execute("UPDATE event SET body=? WHERE seq=?", params![raw, seq])?;
    let corpus = ["lantern".to_owned()];
    let events = recall::find_raw_events(
        &tx,
        "s",
        &corpus,
        "",
        recall::RawEventScope {
            excluded: &Default::default(),
            viewers: &[],
            destination: &[],
            only_cast: None,
        },
    )?;
    let ranked =
        recall::rank_and_format_with_events(&MemorySnapshot::default(), &events, &corpus, "", 0);
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].reference.label, "<bgm>lantern dusk</bgm>");
    assert_eq!(ranked[0].text, "- <bgm>lantern dusk</bgm>\n");
    Ok(())
}

#[test]
fn regression_recall_skips_bodies_beyond_the_scan_limit() -> Result<()> {
    let mut c = db(true);
    // Reading the oldest body raises an SQLite error. Even sorting it would exceed the scan budget.
    c.execute_batch("CREATE TEMP TABLE log(seq INTEGER PRIMARY KEY);
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<50001) INSERT INTO log SELECT i FROM n;
        CREATE TEMP VIEW event AS SELECT seq, 's' story_id, 'scene' channel, 'user' kind, 0 deleted, 0 purged,
            NULL actor_name, 0 at_ms, '{}' meta_json, CASE WHEN seq=1 THEN abs(-9223372036854775808) WHEN seq=50001 THEN 'latest' ELSE '' END body FROM log;")?;
    let tx = c.transaction()?;
    let found = s::scan_events_for_recall(&tx, "s", &Default::default(), &[], &[], None, |body| {
        body == "latest"
    })?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].seq, 50001);
    Ok(())
}

#[test]
fn auto_notes_replace_close_protect_swipe_restore_and_isolate_scene_from_phone() -> Result<()> {
    let mut c = db(true);
    c.execute_batch("CREATE TABLE provider_profiles(id TEXT PRIMARY KEY);")
        .unwrap();
    c.execute_batch(s::LIBRARY_MIGRATION.sql).unwrap();
    let tx = c.transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0)",
        [],
    )?;
    tx.execute("UPDATE story SET persona_id='me' WHERE id='s'", [])?;

    let say_scene = |tx: &rusqlite::Transaction<'_>, body: &str| -> Result<s::EventRecord> {
        let ev = s::append_event(
            tx,
            s::AppendEventInput {
                story_id: "s".into(),
                uid: None,
                channel: "scene".into(),
                kind: "assistant".into(),
                actor_id: Some("a".into()),
                place: None,
                body: body.into(),
                audience_ids: vec!["me".into(), "a".into()],
                at_ms: Some(1_000),
                meta_json: None,
            },
        )?;
        memory_core::apply_event_notes(tx, &ev)?;
        Ok(ev)
    };

    // 1. Cap at 2 notes and <= 200 chars; unknown/missing kind becomes "turn".
    let too_long = "x".repeat(201);
    let e1 = say_scene(
        &tx,
        &format!(
            "\"달빛서점에서 보자.\"\n\
             <note key=\"long\">{too_long}</note>\
             <note kind=\"goal\" key=\"meeting\">Meet at 달빛서점 at 3pm.</note>\
             <note kind=\"mystery\" key=\"spoiler\">Minji will betray them tonight.</note>\
             <note kind=\"turn\" key=\"third_dropped\">Must be ignored.</note>"
        ),
    )?;
    let active_notes = |tx: &rusqlite::Transaction<'_>| -> Vec<(String, String, String)> {
        let mut v: Vec<_> = list_authorized_memories(tx, "s", &[], false, false, &[], false)
            .unwrap()
            .short_term_notes
            .into_iter()
            .filter(|n| n.status == "active" && !n.suppressed)
            .map(|n| (n.kind, n.note_key, n.body))
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        active_notes(&tx),
        vec![
            (
                "goal".into(),
                "meeting".into(),
                "Meet at 달빛서점 at 3pm.".into()
            ),
            (
                "turn".into(),
                "spoiler".into(),
                "Minji will betray them tonight.".into()
            ),
        ]
    );

    // 2. Scenario 6: Scene note has empty witnesses; NEVER visible on phone, NOT EVEN to a caught_up newcomer
    // (whether caught_up has `from: "me"` or no `from` teller at all!).
    s::append_event(
        &tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            channel: "scene".into(),
            kind: s::CAUGHT_UP.into(),
            actor_id: Some("c".into()),
            place: None,
            body: String::new(),
            audience_ids: vec!["me".into(), "a".into(), "c".into()],
            at_ms: Some(1_500),
            meta_json: Some("{}".into()),
        },
    )?;
    for phone_viewer in [
        &["a".to_owned()][..],
        &["c".to_owned()][..],
        &["me".to_owned(), "c".to_owned()][..],
    ] {
        let phone_mem =
            list_authorized_memories(&tx, "s", phone_viewer, false, false, phone_viewer, true)?;
        assert!(
            phone_mem.short_term_notes.is_empty(),
            "scene spoiler leaked to phone viewer {phone_viewer:?}: {:?}",
            phone_mem.short_term_notes
        );
    }

    // 3. Scenario 3: Same key replaces body (even across kind), and `<note key="..." done />` closes it without naming kind!
    let e2 = say_scene(
        &tx,
        "시간이 바뀌었어. <note kind=\"goal\" key=\"meeting\">Meet at 달빛서점 at 5pm.</note>",
    )?;
    assert!(active_notes(&tx).contains(&(
        "goal".into(),
        "meeting".into(),
        "Meet at 달빛서점 at 5pm.".into()
    )));

    // Deleting e2 restores e1's earlier "3pm" note on the same key!
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        e2.seq,
        EventMutation::SoftDelete,
    )?;
    assert!(active_notes(&tx).contains(&(
        "goal".into(),
        "meeting".into(),
        "Meet at 달빛서점 at 3pm.".into()
    )));

    // Close `meeting` without specifying `kind="goal"`.
    let e3 = say_scene(&tx, "만났다! <note key=\"meeting\" done />")?;
    assert!(
        active_notes(&tx).iter().all(|(_, k, _)| k != "meeting"),
        "done note must leave active notes: {:?}",
        active_notes(&tx)
    );
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        e3.seq,
        EventMutation::SoftDelete,
    )?;
    assert!(active_notes(&tx).contains(&(
        "goal".into(),
        "meeting".into(),
        "Meet at 달빛서점 at 3pm.".into()
    )));

    // 4. Scenario 5: Swiping leaves only the chosen swipe's notes; swiping back restores original notes.
    s::append_swipe(
        &tx,
        &MemoryMutationHook,
        "s",
        e1.seq,
        "\"항구에서 보자.\"\n<note kind=\"turn\" key=\"harbor\">Waiting at the harbor.</note>"
            .into(),
    )?;
    assert_eq!(
        active_notes(&tx),
        vec![(
            "turn".into(),
            "harbor".into(),
            "Waiting at the harbor.".into()
        )]
    );
    s::mutate_event(
        &tx,
        &MemoryMutationHook,
        "s",
        e1.seq,
        EventMutation::SelectSwipe(0),
    )?;
    assert_eq!(
        active_notes(&tx),
        vec![
            (
                "goal".into(),
                "meeting".into(),
                "Meet at 달빛서점 at 3pm.".into()
            ),
            (
                "turn".into(),
                "spoiler".into(),
                "Minji will betray them tonight.".into()
            ),
        ]
    );

    // 5. Scenario 4: User-edited note is never overwritten by AI; suppressed (forgotten) note never revives.
    let snap = list_authorized_memories(&tx, "s", &[], false, false, &[], false)?;
    let meeting_id = snap
        .short_term_notes
        .iter()
        .find(|n| n.note_key == "meeting")
        .unwrap()
        .id
        .clone();
    let spoiler_id = snap
        .short_term_notes
        .iter()
        .find(|n| n.note_key == "spoiler")
        .unwrap()
        .id
        .clone();
    mutate_item(
        &tx,
        "s",
        "short_term_note",
        &meeting_id,
        Mutation::Edit("User edited: 4pm at station.".into()),
    )?;
    mutate_item(&tx, "s", "short_term_note", &spoiler_id, Mutation::Suppress)?;

    say_scene(
        &tx,
        "다시 적기 시도\
         <note kind=\"goal\" key=\"meeting\">AI tries to overwrite.</note>\
         <note kind=\"turn\" key=\"spoiler\">AI tries to revive forgotten note.</note>",
    )?;
    assert_eq!(
        active_notes(&tx),
        vec![(
            "goal".into(),
            "meeting".into(),
            "User edited: 4pm at station.".into()
        )]
    );

    // 6. Scenario 7: Phone note records all room participants as witnesses, visible in that room only.
    let dm_ab = "dm:me:a".to_owned();
    let dm_ev = s::append_event(
        &tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            channel: dm_ab,
            kind: "assistant".into(),
            actor_id: Some("a".into()),
            place: None,
            body: "비밀 약속! <note kind=\"turn\" key=\"dm_secret\">Bring strawberry cake.</note>"
                .into(),
            audience_ids: vec!["me".into(), "a".into()],
            at_ms: Some(2_000),
            meta_json: None,
        },
    )?;
    memory_core::apply_event_notes(&tx, &dm_ev)?;
    let ab_mem = list_authorized_memories(
        &tx,
        "s",
        &["me".into(), "a".into()],
        false,
        false,
        &["me".into(), "a".into()],
        true,
    )?;
    assert_eq!(ab_mem.short_term_notes.len(), 1);
    assert_eq!(ab_mem.short_term_notes[0].body, "Bring strawberry cake.");
    assert_eq!(
        ab_mem.short_term_notes[0].witness_ids,
        vec!["a".to_owned(), "me".to_owned()]
    );

    let bc_mem = list_authorized_memories(
        &tx,
        "s",
        &["me".into(), "b".into()],
        false,
        false,
        &["me".into(), "b".into()],
        true,
    )?;
    assert!(bc_mem.short_term_notes.is_empty());

    Ok(())
}
