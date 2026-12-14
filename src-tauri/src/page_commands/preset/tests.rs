use super::*;
use serde_json::json;
use story::Store;

fn store_with_imported_preset() -> (Store, String) {
    let mut db = Store::in_memory().unwrap();
    let preset = Preset {
        name: "청사과".into(),
        settings: json!({"temperature": 0.9}),
        blocks: vec![
            PromptBlock {
                name: "Main".into(),
                identifier: "main".into(),
                role: "system".into(),
                content: "Write vividly.".into(),
                enabled: true,
                position: "relative".into(),
                depth: 4,
                sort_order: 0,
                triggers: json!([]),
                extra: None,
                raw: json!({"identifier": "main", "keep": "original field"}),
            },
            PromptBlock {
                name: "Chat History".into(),
                identifier: "chatHistory".into(),
                role: "system".into(),
                content: String::new(),
                enabled: true,
                position: "relative".into(),
                depth: 4,
                sort_order: 1,
                triggers: json!([]),
                extra: None,
                raw: json!({"identifier": "chatHistory", "marker": true}),
            },
        ],
        regex: vec![],
        quick_replies: vec![],
        warnings: vec![],
        raw: json!({"prompts": []}),
    };
    let item = LibraryItem {
        id: "p1".into(),
        kind: "preset".into(),
        name: "청사과".into(),
        data: serde_json::to_value(&preset).unwrap(),
        raw: json!({"prompts": []}),
        created_at: "2026-12-14T00:00:00Z".into(),
    };
    db.save_library_item(&item).unwrap();
    (db, "p1".into())
}

fn input(view: &PromptBlocks) -> PromptBlocksInput {
    PromptBlocksInput {
        id: Some(view.id.clone()),
        preset_id: view.preset_id.clone(),
        name: view.name.clone(),
        identifier: view.identifier.clone(),
        block_type: view.block_type.clone(),
        role: view.role.clone(),
        content: view.content.clone(),
        enabled: view.enabled,
        position: view.position.clone(),
        depth: view.depth,
        sort_order: view.sort_order,
        triggers_json: view.triggers_json.clone(),
        extra_json: view.extra_json.clone(),
    }
}

fn preset_input(detail: &PromptPresetDetail) -> PromptPresetsInput {
    PromptPresetsInput {
        id: Some(detail.preset.id.clone()),
        name: detail.preset.name.clone(),
        description: detail.preset.description.clone(),
        preset_type: detail.preset.preset_type.clone(),
        source_format: detail.preset.source_format.clone(),
        config_json: detail.preset.config_json.clone(),
        settings_json: None,
        compatibility_json: None,
    }
}

#[test]
fn imported_preset_reads_in_the_1_0_shape_with_markers() {
    let (db, id) = store_with_imported_preset();
    let list = list(&db).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].source_format, "sillytavern");
    let detail = get(&db, &id).unwrap();
    assert_eq!(detail.preset.config_json["temperature"], 0.9);
    assert_eq!(detail.blocks.iter().map(|b| b.block_type.as_str()).collect::<Vec<_>>(), ["text", "marker"]);
}

#[test]
fn editing_and_reordering_blocks_keeps_their_original_fields() {
    let (mut db, id) = store_with_imported_preset();
    let detail = get(&db, &id).unwrap();
    let mut blocks: Vec<_> = detail.blocks.iter().map(input).collect();
    blocks.reverse();
    blocks[1].content = "Write tersely.".into();
    let saved = save(&mut db, preset_input(&detail), blocks).unwrap();
    assert_eq!(saved.blocks[0].identifier, "chatHistory");
    assert_eq!(saved.blocks[1].content, "Write tersely.");

    let stored: Preset = serde_json::from_value(db.library_item(&id).unwrap().unwrap().data).unwrap();
    assert_eq!(stored.blocks[1].raw["keep"], "original field", "1.0처럼 고쳐도 원본의 다른 칸은 남는다");
    assert_eq!(stored.blocks[0].raw["marker"], true);
    assert_eq!(stored.regex.len(), 0);
}

#[test]
fn a_new_preset_is_created_and_dropped_blocks_are_removed() {
    let (mut db, id) = store_with_imported_preset();
    let detail = get(&db, &id).unwrap();
    let only_first = vec![input(&detail.blocks[0])];
    let saved = save(&mut db, preset_input(&detail), only_first).unwrap();
    assert_eq!(saved.blocks.len(), 1);

    let mut fresh = preset_input(&detail);
    fresh.id = None;
    fresh.name = "새 프리셋".into();
    let created = save(&mut db, fresh, vec![]).unwrap();
    assert_ne!(created.preset.id, id);
    assert_eq!(list(&db).unwrap().len(), 2);
}

#[test]
fn empty_names_refused_and_in_use_preset_falls_back_via_trash() {
    let (mut db, id) = store_with_imported_preset();
    let detail = get(&db, &id).unwrap();
    let mut blank = preset_input(&detail);
    blank.name = "  ".into();
    assert!(save(&mut db, blank, vec![]).is_err());

    db.add_person("me", "persona", "Me").unwrap();
    db.add_person("yuna", "character", "Yuna").unwrap();
    let story = story::StoryInfo {
        id: "s".into(),
        title: "Story".into(),
        pinned: false,
        persona: Some("me".into()),
        people: vec!["yuna".into()],
        preset: Some(id.clone()),
        profile: None,
    };
    db.create_scene_story(&story, "2026-12-01T12:00:00Z").unwrap();
    delete(&mut db, &id).unwrap();
    assert!(list(&db).unwrap().is_empty());
    let defaults = db.scene_defaults("s").unwrap();
    assert!(defaults.preset.is_none());
    assert_eq!(defaults.broken.len(), 1);
    assert_eq!(defaults.broken[0].kind, "preset");
    assert_eq!(defaults.broken[0].id, id);

    let trash_id = db.list_trash().unwrap()[0].id.clone();
    db.restore(&trash_id).unwrap();
    let restored = db.scene_defaults("s").unwrap();
    assert_eq!(restored.preset.as_deref(), Some(id.as_str()));
    assert!(restored.broken.is_empty());
}

#[test]
fn values_from_the_editor_override_the_imported_settings() {
    let (mut db, id) = store_with_imported_preset();
    let detail = get(&db, &id).unwrap();
    let mut edited = preset_input(&detail);
    edited.settings_json = Some(json!({"temperature": 1.2, "max_tokens": 500}));
    let saved = save(&mut db, edited, detail.blocks.iter().map(input).collect()).unwrap();
    assert_eq!(saved.preset.config_json["temperature"], 1.2);
    assert_eq!(saved.preset.config_json["max_tokens"], 500);
}
