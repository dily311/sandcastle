use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;

use super::{internal, validation, Result};
use crate::commands::AppState;
use story::{LibraryItem, Store};
use tavern::{Preset, PromptBlock};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptPresets {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub preset_type: String,
    pub source_format: String,
    #[specta(type = specta_typescript::Unknown)]
    pub config_json: Value,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub settings_json: Option<Value>,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub compatibility_json: Option<Value>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptPresetsInput {
    pub id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub preset_type: String,
    pub source_format: String,
    #[specta(type = specta_typescript::Unknown)]
    pub config_json: Value,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub settings_json: Option<Value>,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub compatibility_json: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptBlocks {
    pub id: String,
    pub preset_id: String,
    pub name: String,
    pub identifier: String,
    pub block_type: String,
    pub role: String,
    pub content: String,
    pub enabled: bool,
    pub position: String,
    #[specta(type = f64)]
    pub depth: i64,
    #[specta(type = f64)]
    pub sort_order: i64,
    #[specta(type = specta_typescript::Unknown)]
    pub triggers_json: Value,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub extra_json: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptBlocksInput {
    pub id: Option<String>,
    pub preset_id: String,
    pub name: String,
    pub identifier: String,
    pub block_type: String,
    pub role: String,
    pub content: String,
    pub enabled: bool,
    pub position: String,
    #[specta(type = f64)]
    pub depth: i64,
    #[specta(type = f64)]
    pub sort_order: i64,
    #[specta(type = specta_typescript::Unknown)]
    pub triggers_json: Value,
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub extra_json: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptPresetDetail {
    pub preset: PromptPresets,
    pub blocks: Vec<PromptBlocks>,
}

fn parsed(item: &LibraryItem) -> Result<Preset> {
    serde_json::from_value(item.data.clone()).map_err(internal)
}

fn summary(item: &LibraryItem, preset: &Preset) -> PromptPresets {
    PromptPresets {
        id: item.id.clone(),
        name: item.name.clone(),
        description: preset.settings.get("description").and_then(Value::as_str).map(str::to_owned),
        preset_type: "chat_completion".into(),
        source_format: if item.raw.is_null() || item.raw == json!({}) {
            "native"
        } else {
            "sillytavern"
        }
        .into(),
        config_json: preset.settings.clone(),
        settings_json: None,
        compatibility_json: None,
        created_at: item.created_at.clone(),
        updated_at: item.created_at.clone(),
    }
}

fn block_view(preset_id: &str, index: usize, block: &PromptBlock) -> PromptBlocks {
    let marker = block.raw.get("marker").and_then(Value::as_bool).unwrap_or(false);
    PromptBlocks {
        id: format!("{preset_id}:{index}"),
        preset_id: preset_id.into(),
        name: block.name.clone(),
        identifier: block.identifier.clone(),
        block_type: if marker { "marker" } else { "text" }.into(),
        role: block.role.clone(),
        content: block.content.clone(),
        enabled: block.enabled,
        position: block.position.clone(),
        depth: block.depth,
        sort_order: block.sort_order,
        triggers_json: block.triggers.clone(),
        extra_json: block.extra.clone(),
    }
}

fn block_from(input: PromptBlocksInput, previous: Option<&PromptBlock>) -> PromptBlock {
    let mut raw = previous.map(|b| b.raw.clone()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    raw["marker"] = json!(input.block_type == "marker");
    PromptBlock {
        name: input.name,
        identifier: input.identifier,
        role: input.role,
        content: input.content,
        enabled: input.enabled,
        position: input.position,
        depth: input.depth,
        sort_order: input.sort_order,
        triggers: input.triggers_json,
        extra: input.extra_json,
        raw,
    }
}

fn detail(item: &LibraryItem) -> Result<PromptPresetDetail> {
    let preset = parsed(item)?;
    Ok(PromptPresetDetail {
        preset: summary(item, &preset),
        blocks: preset.blocks.iter().enumerate().map(|(i, b)| block_view(&item.id, i, b)).collect(),
    })
}

pub fn list(db: &Store) -> Result<Vec<PromptPresets>> {
    let mut list = db
        .list_library(Some("preset"))
        .map_err(internal)?
        .iter()
        .map(|item| parsed(item).map(|p| summary(item, &p)))
        .collect::<Result<Vec<_>>>()?;
    list.sort_by_key(|p| p.name.to_lowercase());
    Ok(list)
}

pub fn get(db: &Store, id: &str) -> Result<PromptPresetDetail> {
    let item = db
        .library_item(id)
        .map_err(internal)?
        .filter(|item| item.kind == "preset")
        .ok_or_else(|| validation(format!("Unknown preset: {id}")))?;
    detail(&item)
}

/// 블록 목록의 순서가 실행 순서다. 목록에 없는 블록은 지운다(1.0과 같다).
pub fn save(db: &mut Store, input: PromptPresetsInput, blocks: Vec<PromptBlocksInput>) -> Result<PromptPresetDetail> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(validation("Preset name is empty"));
    }
    let existing = match input.id.as_deref() {
        Some(id) => Some(
            db.library_item(id)
                .map_err(internal)?
                .filter(|item| item.kind == "preset")
                .ok_or_else(|| validation(format!("Unknown preset: {id}")))?,
        ),
        None => None,
    };
    let previous = existing.as_ref().map(parsed).transpose()?;
    let previous_blocks = previous.as_ref().map(|p| p.blocks.as_slice()).unwrap_or(&[]);
    let mut settings = if input.config_json.is_object() { input.config_json } else { json!({}) };
    if let (Some(base), Some(Value::Object(overlay))) = (settings.as_object_mut(), input.settings_json) {
        for (key, value) in overlay {
            base.insert(key, value);
        }
    }
    match input.description.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => settings["description"] = json!(d),
        None => {
            if let Some(map) = settings.as_object_mut() {
                map.remove("description");
            }
        }
    }
    let new_blocks = blocks
        .into_iter()
        .map(|b| {
            let index = b.id.as_deref().and_then(|id| id.rsplit(':').next()).and_then(|i| i.parse::<usize>().ok());
            let prev = index.and_then(|i| previous_blocks.get(i));
            block_from(b, prev)
        })
        .collect();
    let preset = Preset {
        name: name.to_owned(),
        settings,
        blocks: new_blocks,
        regex: previous.as_ref().map(|p| p.regex.clone()).unwrap_or_default(),
        quick_replies: previous.as_ref().map(|p| p.quick_replies.clone()).unwrap_or_default(),
        warnings: vec![],
        raw: previous.as_ref().map(|p| p.raw.clone()).unwrap_or(Value::Null),
    };
    let data = serde_json::to_value(&preset).map_err(internal)?;
    let item = match existing {
        Some(mut item) => {
            item.name = name.to_owned();
            item.data = data;
            db.update_library_item(&item).map_err(internal)?;
            item
        }
        None => {
            let item = LibraryItem {
                id: uuid::Uuid::new_v4().to_string(),
                kind: "preset".into(),
                name: name.to_owned(),
                data,
                raw: json!({}),
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            db.save_library_item(&item).map_err(internal)?;
            item
        }
    };
    detail(&item)
}

pub fn delete(db: &mut Store, id: &str) -> Result<()> {
    get(db, id)?;
    let used = db.preset_story_count(id).map_err(internal)?;
    if used > 0 {
        return Err(validation(format!("This preset is used by {used} stories")));
    }
    db.delete_library_item(id).map_err(internal)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_prompt_presets(state: State<'_, AppState>) -> Result<Vec<PromptPresets>> {
    let db = state.db.lock().map_err(internal)?;
    list(&db)
}

#[tauri::command]
#[specta::specta]
pub fn get_prompt_preset(state: State<'_, AppState>, id: String) -> Result<PromptPresetDetail> {
    let db = state.db.lock().map_err(internal)?;
    get(&db, &id)
}

#[tauri::command]
#[specta::specta]
pub fn save_prompt_preset(state: State<'_, AppState>, preset: PromptPresetsInput, blocks: Vec<PromptBlocksInput>) -> Result<PromptPresetDetail> {
    let mut db = state.db.lock().map_err(internal)?;
    save(&mut db, preset, blocks)
}

#[tauri::command]
#[specta::specta]
pub fn delete_prompt_preset(state: State<'_, AppState>, id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    delete(&mut db, &id)
}

#[cfg(test)]
mod tests;
