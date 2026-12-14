use super::*;

const NOW: &str = "2026-12-01T12:00:00Z";

#[test]
fn persisted_locks_and_greeting_audience_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let id = {
        let mut db = Store::open(&path).unwrap();
        db.add_person("a", "persona", "Alice").unwrap();
        db.add_person("b", "persona", "Bob").unwrap();
        db.set_app_setting(&json!({"app":{"selectedPersonaId":"b"}})).unwrap();
        db.save_person_card("host", "Host", &json!({"first_message":"Hi {{user}}"}), &json!({}))
            .unwrap();
        let info = crate::commands::create_story_for_store(
            &mut db,
            "Title".into(),
            String::new(),
            vec!["host".into()],
            Some(String::new()),
            Some(String::new()),
        )
        .unwrap();
        assert!(!db.story_settings(&info.id).unwrap().locks.persona);
        db.update_story_settings(&info.id, serde_json::from_value(json!({"persona":"a","memo":"private"})).unwrap())
            .unwrap();
        info.id
    };
    let db = Store::open(&path).unwrap();
    let settings = db.story_settings(&id).unwrap();
    assert!(settings.locks.persona);
    assert_eq!(settings.persona, "a");
    assert_eq!(settings.memo, "private");
    assert_eq!(db.story_events(&id, "b").unwrap()[0].body, "Hi Bob");
    assert!(db.story_events(&id, "a").unwrap().is_empty());
}

#[test]
fn regex_order_and_targets_are_shared_by_preview_save_and_edit_without_a_call() {
    let mut db = store();
    let request = req("local", "yuna");
    for (scope, id, find, replace, target) in [
        ("story", Some("s"), "beta", "{{char}} + {{user}}", "prompt"),
        ("character", Some("yuna"), "alpha", "beta", "prompt"),
        ("character", Some("minji"), "alpha", "wrong", "prompt"),
        ("global", None, "word", "alpha", "prompt"),
        ("global", None, "raw", "word", "stored"),
        ("global", None, "word", "wrong", "display"),
    ] {
        regex_scripts::upsert(
            &mut db,
            serde_json::from_value(json!({
                "name":find,"findRegex":find,"replaceString":replace,"placement":["user_input","ai_output"],
                "scope":scope,"scopeId":id,"target":target
            }))
            .unwrap(),
        )
        .unwrap();
    }
    let processor = resources(&db, &request).unwrap().scripts;
    let input = processor.stored("raw", RegexPlacement::UserInput, false);
    let seq = db.append_user_message("s", "me", &request.speakers, &input, NOW).unwrap();
    let task = story::Task {
        id: "local".into(),
        story: "s".into(),
        kind: "scene".into(),
        state: story::TaskState::Completed,
        draft: "raw".into(),
        created_at: 0,
        updated_at: 0,
        error: None,
        held_reason: None,
        snapshot: None,
    };
    save_completion(&mut db, &request, &task, NOW).unwrap();
    assert!(db.line("s").unwrap().iter().all(|e| e.body == "word"));
    let preview = assemble_request(&db, &request).unwrap();
    assert_eq!(preview.messages.len(), 3);
    assert!(preview.messages[1..].iter().all(|m| m.content == "Yuna + Me"));
    edit_scene_message(&mut db, "s", seq, "raw changed").unwrap();
    assert_eq!(db.line("s").unwrap()[0].body, "word changed");
    assert!(db.list_task_history(10).unwrap().is_empty());
}

fn patch(db: &mut Store, patch: Value) {
    db.update_story_settings("s", serde_json::from_value(patch).unwrap()).unwrap();
}

fn add_item(db: &mut Store, id: &str, kind: &str, data: Value) {
    db.save_library_item(&LibraryItem {
        id: id.into(),
        name: id.into(),
        kind: kind.into(),
        data,
        raw: json!({}),
        created_at: NOW.into(),
    })
    .unwrap();
}

#[test]
fn note_is_a_system_message_with_macros_and_memo_is_never_in_the_prompt() {
    let mut db = store();
    let request = req("preview", "yuna");
    db.set_app_setting(&json!({"globalVariables":{"weather":"rain"}})).unwrap();
    let mut host = db.person("yuna").unwrap().unwrap();
    host.card["variables"] = json!({"place":"cafe"});
    db.upsert_person(&host).unwrap();
    db.append_user_message("s", "me", &request.speakers, "first", NOW).unwrap();
    db.append("s", story::NewEvent::new(NOW, "scene", "message", "second", &["me", "yuna"]).actor("yuna"))
        .unwrap();
    patch(
        &mut db,
        json!({"memo":"NEVER_SEND", "authorNote":" {{char}} / {{user}} / {{getvar::place}} / {{getglobalvar::weather}} ","authorNoteDepth":1}),
    );
    for (depth, index) in [(1, 2), (0, 3), (90, 1)] {
        patch(&mut db, json!({"authorNoteDepth":depth}));
        let prompt = assemble_request(&db, &request).unwrap();
        assert_eq!(prompt.messages[index].role, PromptRole::System);
        assert_eq!(prompt.messages[index].content, "[Author's note]\nYuna / Me / cafe / rain");
        assert!(!serde_json::to_string(&prompt).unwrap().contains("NEVER_SEND"));
    }
    db.append_user_message("s", "me", &request.speakers, "this turn", NOW).unwrap();
    patch(&mut db, json!({"authorNoteDepth":0}));
    let prompt = assemble_request(&db, &request).unwrap();
    assert_eq!(prompt.messages[3].role, PromptRole::System);
    assert_eq!(prompt.messages[4].content, "this turn");
    patch(&mut db, json!({"authorNote":"  "}));
    assert_eq!(assemble_request(&db, &request).unwrap().messages.len(), 4);
    assert!(db.list_task_history(10).unwrap().is_empty());
}

#[test]
fn usage_counts_preview_sections_and_story_books_coexist_with_character_books() {
    let mut db = store();
    db.set_plugin_enabled("phone", true).unwrap();
    for id in ["story lore", "character lore", "unlinked"] {
        let raw = json!({"entries":[{"keys":["blue key"],"content":id}]});
        let book = tavern::parse_lorebook(raw.to_string().as_bytes(), id).unwrap();
        add_item(&mut db, id, "lorebook", json!(book));
    }
    let mut host = db.person("yuna").unwrap().unwrap();
    host.meta = json!({"worldInfoIds":["character lore"]});
    db.upsert_person(&host).unwrap();
    patch(&mut db, json!({"lorebooks":["story lore"],"authorNote":"direction","memo":"blue key"}));
    let request = GenerateRequest::scene(&db, &db.story_info("s").unwrap().unwrap(), String::new()).unwrap();
    assert_eq!(context_usage(&db, &request).unwrap().system_parts.world_info, 0);
    db.append_user_message("s", "me", &request.speakers, "blue key", NOW).unwrap();
    let preview = assemble_request(&db, &request).unwrap();
    let full = prompt_text(&preview);
    assert!(full.contains("story lore") && full.contains("character lore") && !full.contains("unlinked"));
    assert!(
        !preview.messages[0].content.contains("story lore"),
        "키워드 로어는 Zone 1 시스템이 아닌 Zone 2에 배치"
    );
    let usage = context_usage(&db, &request).unwrap();
    assert_eq!(usage.used, Some(preview.total_tokens() as u32));
    assert_eq!(usage.history_count, 1);
    assert_eq!(
        usage.history,
        preview.messages.iter().find(|m| m.role != PromptRole::System).unwrap().token as u32
    );
    assert_eq!(usage.system + usage.history, usage.used.unwrap());
    assert_eq!(
        usage.system,
        usage.system_parts.base + usage.system_parts.world_info + usage.system_parts.plugins
    );
    assert!(usage.system_parts.world_info > 0 && usage.system_parts.plugins > 0 && usage.system_parts.base > 0);
    assert!(db.list_task_history(10).unwrap().is_empty());
}

fn prompt_text(prompt: &crate::models::ai_service::PromptMessage) -> String {
    prompt.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n")
}

#[test]
fn story_overrides_are_used_by_all_turns_and_clearing_restores_defaults() {
    let mut db = store();
    for id in ["app", "character", "story"] {
        let data = json!({"prompts":[{"identifier":"main","content":format!("{id} prompt")}],"openai_max_tokens":333,"openai_max_context":4096});
        add_item(&mut db, id, "preset", json!(tavern::parse_preset(data.to_string().as_bytes(), id).unwrap()));
        db.save_profile(&story::ProviderProfile {
            id: id.into(),
            name: id.into(),
            provider: "openai".into(),
            model: "profile-model".into(),
            base_url: Some(id.into()),
            is_default: id == "character",
            meta: json!({}),
        })
        .unwrap();
    }
    db.set_app_setting(&json!({"app":{"selectedPreset":"app","selectedApiProfile":"app","selectedModel":"app-model"}}))
        .unwrap();
    let mut request = req("local", "yuna");
    assert!(prompt_text(&assemble_request(&db, &request).unwrap()).contains("app prompt"));
    let mut host = db.person("yuna").unwrap().unwrap();
    host.meta = json!({"defaultPromptPresetId":"character"});
    db.upsert_person(&host).unwrap();
    patch(&mut db, json!({"profile":"story","model":"other-model","preset":"story"}));
    for variant in [None, Some((1, Variant::Regenerate)), Some((1, Variant::Swipe))] {
        request.variant = variant;
        let profile = db.scene_defaults(&request.story).unwrap().profile.unwrap();
        assert_eq!(profile.id, "story");
        assert_eq!(profile.model, "other-model");
        let prompt = assemble_request(&db, &request).unwrap();
        assert!(prompt_text(&prompt).contains("story prompt"));
        let usage = context_usage(&db, &request).unwrap();
        assert_eq!(usage.preset_id.as_deref(), Some("story"));
        assert_eq!((usage.limit, usage.reserved), (4096, 333));
        assert_eq!(usage.base_url.as_deref(), Some("story"));
    }
    patch(&mut db, json!({"profile":"","preset":"","model":""}));
    let profile = db.scene_defaults("s").unwrap().profile.unwrap();
    assert_eq!(profile.id, "app");
    assert_eq!(profile.model, "app-model");
    assert!(prompt_text(&assemble_request(&db, &request).unwrap()).contains("character prompt"));
    assert_eq!(db.profile("story").unwrap().unwrap().model, "profile-model");
    assert!(db.list_task_history(10).unwrap().is_empty());
}

#[test]
fn persona_change_cannot_reclassify_an_old_user_message_or_rewrite_an_old_reply() {
    let mut db = store();
    db.add_person("next", "persona", "Next").unwrap();
    db.append("s", story::NewEvent::new(NOW, "scene", "message", "old reply", &["me", "yuna"]).actor("yuna"))
        .unwrap();
    db.append_user_message("s", "me", &["yuna".into()], "old secret", NOW).unwrap();
    patch(&mut db, json!({"persona":"next"}));
    let request = GenerateRequest::scene(&db, &db.story_info("s").unwrap().unwrap(), String::new()).unwrap();
    assert!(latest_ai_event(&db, "s", "next", 1).is_err());
    assert!(latest_ai_event(&db, "s", "next", 2).is_err());
    db.append_user_message("s", &request.viewer_persona, &request.speakers, "new text", NOW)
        .unwrap();
    let prompt = assemble_request(&db, &request).unwrap();
    assert_eq!(prompt.messages.len(), 2);
    assert_eq!(prompt.messages[1].content, "new text");
    assert_eq!(db.story_events("s", "me").unwrap().len(), 2);
    assert!(db.list_task_history(10).unwrap().is_empty());
}

#[test]
fn a_small_context_size_sends_only_the_newest_lines_that_fit() {
    let mut db = store();
    for i in 0..40 {
        db.append(
            "s",
            story::NewEvent::new(NOW, "scene", "message", &format!("line {i} {}", "word ".repeat(60)), &["me", "yuna"]),
        )
        .unwrap();
    }
    let preset = json!({"prompts":[{"identifier":"main","content":"main"},{"identifier":"chatHistory","marker":true}],"openai_max_context":2000,"openai_max_tokens":500});
    add_item(
        &mut db,
        "small",
        "preset",
        json!(tavern::parse_preset(preset.to_string().as_bytes(), "small").unwrap()),
    );
    patch(&mut db, json!({"preset":"small"}));
    let prompt = assemble_request(&db, &req("local", "yuna")).unwrap();
    let text = prompt_text(&prompt);
    assert!(text.contains("line 39"), "가장 최근 줄은 들어간다");
    assert!(!text.contains("line 0 "), "예산을 넘는 오래된 줄은 빠진다");
    assert!(prompt.total_tokens() <= 2000 - 500 + 16);
}
