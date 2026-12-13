use super::*;
use crate::{
    fixture::{store, NOW},
    LibraryItem, StoryInfo,
};
use serde_json::json;

fn scene() -> Result<Store> {
    let mut db = store()?;
    db.add_person("c", "persona", "Carol")?;
    db.create_scene_story(
        &StoryInfo {
            id: "s".into(),
            title: "Scene".into(),
            pinned: false,
            persona: Some("a".into()),
            people: vec!["b".into()],
            preset: None,
            profile: None,
        },
        NOW,
    )?;
    for kind in ["preset", "lorebook"] {
        db.save_library_item(&LibraryItem {
            id: kind.into(),
            kind: kind.into(),
            name: kind.into(),
            data: json!({}),
            raw: json!({}),
            created_at: NOW.into(),
        })?;
    }
    db.save_profile(&ProviderProfile {
        id: "p".into(),
        name: "Profile".into(),
        provider: "openai".into(),
        model: "profile-model".into(),
        base_url: None,
        is_default: true,
        meta: json!({}),
    })?;
    db.set_app_setting(&json!({"app":{"selectedPersonaId":"c","selectedModel":"app-model","selectedPreset":"preset"}}))?;
    Ok(db)
}

fn patch(db: &mut Store, value: Value) -> Result<StorySettings> {
    db.update_story_settings("s", serde_json::from_value(value).unwrap())
}

#[test]
fn partial_updates_validate_before_writing_and_preserve_other_metadata() -> Result<()> {
    let mut db = scene()?;
    let initial = db.story_settings("s")?;
    assert_eq!(initial.author_note_depth, 4);
    assert!(initial.locks.persona && !initial.locks.profile);
    let settings = patch(
        &mut db,
        json!({"profile":"p","model":" custom ","preset":"preset","persona":"c","memo":"private","authorNote":"note","authorNoteDepth":0,"lorebooks":["lorebook"]}),
    )?;
    assert_eq!(settings, db.story_settings("s")?);
    assert_eq!(settings.model.as_deref(), Some("custom"));
    assert!(settings.locks.model && settings.locks.profile && settings.locks.preset);
    assert_eq!(db.get_presence("s")?, ["b"]);
    for bad in [
        json!({"persona":"b"}),
        json!({"persona":"missing"}),
        json!({"profile":"missing"}),
        json!({"preset":"lorebook"}),
        json!({"lorebooks":["lorebook","preset"],"memo":"oops"}),
    ] {
        assert!(patch(&mut db, bad).is_err());
        assert_eq!(db.story_settings("s")?, settings);
    }
    let cleared = patch(&mut db, json!({"model":"","preset":null,"profile":"","lorebooks":[]}))?;
    assert_eq!(cleared.memo, "private");
    assert_eq!(cleared.author_note_depth, 0);
    assert_eq!(cleared.author_note, "note");
    assert!(cleared.lorebooks.is_empty());
    assert!(!cleared.locks.model && !cleared.locks.preset && !cleared.locks.profile);
    assert!(db.story_settings("missing").is_err());
    Ok(())
}

#[test]
fn independent_locks_capture_defaults_and_releasing_persona_follows_global_without_rewriting_history() -> Result<()> {
    let mut db = scene()?;
    let old = db.append_user_message("s", "a", &["b".into()], "Alice only", NOW)?;
    let unlocked = patch(&mut db, json!({"persona":"","locks":{"model":true,"preset":true,"profile":true}}))?;
    assert_eq!(unlocked.persona, "c");
    assert!(!unlocked.locks.persona);
    assert_eq!(unlocked.model.as_deref(), Some("app-model"));
    assert_eq!(unlocked.preset.as_deref(), Some("preset"));
    assert_eq!(unlocked.profile.as_deref(), Some("p"));
    let info = db.story_info("s")?.unwrap();
    let new = db.append_user_message("s", info.persona.as_deref().unwrap(), &info.people, "Carol only", NOW)?;
    assert_eq!(db.event_audience("s", old)?.len(), 2);
    assert_eq!(db.story_events("s", "a")?[0].body, "Alice only");
    assert_eq!(db.story_events("s", "c")?[0].seq, new);
    assert!(!db.event_audience("s", old)?.contains(&"c".into()));
    assert!(!db.event_audience("s", new)?.contains(&"a".into()));
    db.set_app_setting(&json!({"app":{"selectedPersonaId":"a","selectedModel":"changed"}}))?;
    assert_eq!(db.story_info("s")?.unwrap().persona.as_deref(), Some("a"));
    assert_eq!(db.list_stories()?[0].persona.as_deref(), Some("a"));
    assert_eq!(db.scene_defaults("s")?.profile.unwrap().model, "app-model");
    patch(&mut db, json!({"locks":{"model":false,"persona":true}}))?;
    assert_eq!(db.scene_defaults("s")?.profile.unwrap().model, "changed");
    assert_eq!(db.story_settings("s")?.persona, "a");
    Ok(())
}
