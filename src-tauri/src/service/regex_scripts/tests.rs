use super::*;
use serde_json::json;

#[test]
fn scoped_scripts_are_ordered_filtered_and_editable_without_a_preset() -> story::Result<()> {
    let mut db = Store::in_memory()?;
    db.add_person("y", "character", "Yuna")?;
    db.add_person("m", "character", "Minji")?;
    db.create_story("s", "Title", story::ClockDriver::Realtime, "2026-12-01T12:00:00Z")?;
    let script = |scope: &str, owner: Option<&str>, order: i32, find: &str, replacement: &str| {
        json!({
            "name":find,"findRegex":find,"replaceString":replacement,"scope":scope,"scopeId":owner,
            "placement":["user_input"],"target":"prompt","sortOrder":order
        })
    };
    let save = |db: &mut Store, value: Value| upsert(db, serde_json::from_value(value).unwrap());
    let last = save(&mut db, script("story", Some("s"), -20, "C", "D"))?;
    save(&mut db, script("character", Some("y"), -10, "B", "C"))?;
    save(&mut db, script("character", Some("m"), -11, "B", "BAD"))?;
    save(&mut db, script("global", None, 10, "A", "B"))?;
    save(&mut db, script("global", None, 0, "/start/ig", "A"))?;
    let run = |db: &Store| {
        let scripts = list(db, None).unwrap();
        let processor = Processor::new(&scripts, None, "s", &["y".into()], "Yuna", "Me");
        processor.history("Start START", RegexPlacement::UserInput, 0)
    };
    assert_eq!(run(&db), "D A");
    let mut edit = json!(last);
    edit["enabled"] = json!(false);
    let disabled = save(&mut db, edit)?;
    assert_eq!(last.created_at, disabled.created_at);
    assert_eq!(run(&db), "C A");
    assert_eq!(list(&db, Some(RegexScope::Story))?.len(), 1);
    delete(&mut db, &last.id)?;
    assert!(delete(&mut db, &last.id).is_err());
    assert!(list(&db, Some(RegexScope::Story))?.is_empty());
    assert!(save(&mut db, script("story", Some("bad"), 0, "A", "B")).is_err());
    assert!(save(&mut db, script("global", None, 0, "[", "B")).is_err());
    Ok(())
}

#[test]
fn imported_scripts_have_stable_ids_and_do_not_run_twice_after_edit() -> story::Result<()> {
    let mut db = Store::in_memory()?;
    let bytes = br#"[{"scriptName":"one","findRegex":"a","placement":[2]},{"scriptName":"two","findRegex":"b","placement":[2]}]"#;
    crate::service::import::import_file(&mut db, std::path::Path::new("."), "test.json", bytes).unwrap();
    let items = list(&db, None)?;
    assert_eq!(items.len(), 2);
    delete(&mut db, &items[0].id)?;
    let mut edit = json!(items[1]);
    edit["replaceString"] = json!("bb");
    upsert(&mut db, serde_json::from_value(edit).unwrap())?;
    let scripts = list(&db, None)?;
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].id, items[1].id);
    let engine = Processor::new(&scripts, None, "s", &[], "", "");
    assert_eq!(engine.stored("ab", RegexPlacement::AiOutput, false), "abb");
    assert_eq!(engine.history("abb", RegexPlacement::AiOutput, 0), "abb");
    Ok(())
}
