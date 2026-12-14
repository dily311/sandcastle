//! Thin 1.0 command adapters over the v2 person/library/file model.
//!
//! The page ports intentionally keep their old wire contracts.  The adapter
//! owns the lossy field mapping; the story crate remains the source of truth.

pub mod cast;
pub mod files;
pub mod preset;

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::service::images::{avatars_dir, save_webp};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::{Emitter, State};

use crate::{
    commands::AppState,
    error::{AppError, AppErrorResponse},
};
use story::{ImageAsset, LibraryItem, Person, Store};

type Result<T> = std::result::Result<T, AppErrorResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AvatarFit {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Persona {
    pub id: String,
    pub name: String,
    pub alias: Option<String>,
    pub avatar: Option<String>,
    pub description: String,
    pub world_info_ids: Vec<String>,
    pub tags: Vec<String>,
    pub color: String,
    pub is_system_default: bool,
    pub created_at: f64,
    pub updated_at: f64,
    pub avatar_fit: Option<AvatarFit>,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonaInput {
    pub name: String,
    #[serde(default)]
    pub alias: Option<String>,
    pub avatar: Option<String>,
    pub description: String,
    #[serde(default)]
    pub world_info_ids: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub is_system_default: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonaUsage {
    pub character_count: f64,
    pub is_system_default: bool,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterInput {
    pub name: String,
    pub avatar: Option<String>,
    pub description: String,
    #[serde(default)]
    pub alternate_descriptions: Vec<String>,
    pub first_message: Option<String>,
    #[serde(default)]
    pub alternate_first_message: Vec<String>,
    pub example_dialogue: Option<String>,
    pub system_prompt_override: Option<String>,
    #[serde(default)]
    pub creator_notes: Option<String>,
    #[serde(default)]
    pub world_info_ids: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub color: Option<String>,
    pub category: Option<String>,
    pub default_persona_id: Option<String>,
    pub default_prompt_preset_id: Option<String>,
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub cover: Option<String>,
    pub cover_y: f64,
    pub avatar_fit: Option<AvatarFit>,
    pub profile_images: Vec<String>,
    pub description: String,
    pub alternate_descriptions: Vec<String>,
    pub first_message: Option<String>,
    pub alternate_first_message: Vec<String>,
    pub example_dialogue: Option<String>,
    pub system_prompt_override: Option<String>,
    pub creator_notes: Option<String>,
    pub world_info_ids: Vec<String>,
    pub color: Option<String>,
    pub tags: Vec<String>,
    pub category: Option<String>,
    pub default_persona_id: Option<String>,
    pub default_prompt_preset_id: Option<String>,
    pub favorite: bool,
    pub message_count: f64,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterImage {
    pub id: String,
    pub character_id: String,
    pub key: String,
    pub path: String,
    pub thumbnail_path: Option<String>,
    pub enabled: bool,
    pub sort_order: f64,
    pub created_at: f64,
    pub updated_at: f64,
    pub folder: String,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterImageUpdate {
    pub key: String,
    pub enabled: bool,
    pub sort_order: f64,
    #[serde(default)]
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterStats {
    pub conversations: f64,
    pub messages: f64,
    pub chat_seconds: f64,
    pub weekdays: Vec<f64>,
    pub first_at: Option<f64>,
    pub last_at: Option<f64>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    pub kind: String,
    pub item_id: String,
    pub label: String,
    pub deleted_at: f64,
    pub rows: u32,
    pub files: u32,
    pub size: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfoBook {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfoBookInput {
    pub id: Option<String>,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfoEntry {
    pub id: String,
    pub book_id: String,
    pub keys: Vec<String>,
    pub secondary_keys: Vec<String>,
    pub content: String,
    pub enabled: bool,
    pub priority: f64,
    pub constant: bool,
    pub comment: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfoEntryInput {
    pub id: Option<String>,
    pub book_id: String,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub secondary_keys: Vec<String>,
    pub content: String,
    pub enabled: bool,
    pub priority: f64,
    pub constant: bool,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub category: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfoBookCount {
    pub book_id: String,
    pub entries: u32,
    pub enabled: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneratedImage {
    pub path: String,
    pub source: String,
    pub message_id: Option<String>,
    pub conversation_id: Option<String>,
    pub created_at: f64,
    #[specta(type = Vec<specta_typescript::Unknown>)]
    pub meta: Vec<Value>,
    pub album: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub readonly: bool,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeColors {
    pub light: std::collections::HashMap<String, String>,
    pub dark: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CssThemeMeta {
    pub filename: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub colors: ThemeColors,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeChatSetting {
    pub show_timestamps: bool,
    pub show_avatars: bool,
    pub show_multi_char_avatars: bool,
    pub message_style: String,
    pub show_model_name: bool,
    pub show_tokens: bool,
    pub char_avatar_frame: String,
    pub char_avatar_frame_image: Option<String>,
    pub user_avatar_frame: String,
    pub user_avatar_frame_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CssSnippet {
    pub id: String,
    pub name: String,
    pub css: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CssTheme {
    pub filename: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub css_content: String,
    pub colors: ThemeColors,
    pub accent_color: Option<String>,
    pub gray_tone: Option<String>,
    pub chat: Option<ThemeChatSetting>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSetting {
    pub mode: String,
    pub select_theme: String,
    pub is_frameless: bool,
    pub accent_color: String,
    pub font_size: f64,
    pub gray_tone: String,
    pub snippets: Vec<CssSnippet>,
    pub background_image: Option<String>,
    pub backgrounds: Vec<String>,
    pub background_opacity: f32,
    #[specta(type = Vec<specta_typescript::Unknown>)]
    pub fonts: Vec<Value>,
    pub app_font: Option<String>,
    pub text_font: Option<String>,
    pub mono_font: Option<String>,
    pub chat: ThemeChatSetting,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TimeSetting {
    #[serde(default = "default_time_driver")]
    pub default_driver: story::ClockDriver,
    #[serde(default = "default_clock_cap_hours")]
    pub clock_cap_hours: u32,
    #[serde(default = "default_narrative_step_seconds")]
    pub narrative_step_seconds: u32,
}

fn default_time_driver() -> story::ClockDriver {
    story::ClockDriver::Realtime
}
fn default_clock_cap_hours() -> u32 {
    story::clock::DEFAULT_CLOCK_CAP_HOURS as u32
}
fn default_narrative_step_seconds() -> u32 {
    story::clock::DEFAULT_NARRATIVE_STEP_SECONDS as u32
}

impl Default for TimeSetting {
    fn default() -> Self {
        Self {
            default_driver: default_time_driver(),
            clock_cap_hours: default_clock_cap_hours(),
            narrative_step_seconds: default_narrative_step_seconds(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSetting {
    pub language: String,
    pub selected_preset: String,
    pub send_on_enter: bool,
    pub allow_external_media: bool,
    pub selected_api_profile: Option<String>,
    pub selected_model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub selected_character_id: Option<String>,
    pub selected_persona_id: String,
    pub check_updates_on_start: bool,
    #[serde(default)]
    pub ai_call_log: bool,
    #[specta(type = specta_typescript::Unknown)]
    pub typing: Value,
    #[serde(default)]
    pub time: TimeSetting,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConvSettings {
    pub default_persona_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SetImageResult {
    pub path: String,
    pub name: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(transparent)]
pub struct JsonPatch(#[specta(type = specta_typescript::Unknown)] pub Value);

fn internal<T: std::fmt::Display>(e: T) -> AppErrorResponse {
    AppError::internal(e.to_string()).to_response()
}
fn validation(message: impl Into<String>) -> AppErrorResponse {
    AppError::validation(message, None).to_response()
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !["avatars", "covers"].iter().any(|s| id.eq_ignore_ascii_case(s)) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
fn path_ext(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "avif"].contains(&ext.as_str()).then_some(ext)
}
fn copy_media(src: &str, dir: &Path, prefix: &str) -> Result<String> {
    let source = Path::new(src);
    let ext = path_ext(source).ok_or_else(|| validation("png, jpg, webp, gif, or avif images are supported"))?;
    if !source.is_file() {
        return Err(validation("Image file does not exist"));
    }
    fs::create_dir_all(dir).map_err(internal)?;
    let id = uuid::Uuid::new_v4();
    let dest = dir.join(if prefix.is_empty() {
        format!("{id}.{ext}")
    } else {
        format!("{prefix}-{id}.{ext}")
    });
    fs::copy(source, &dest).map_err(|e| internal(format!("Could not copy image: {e}")))?;
    Ok(dest.to_string_lossy().into_owned())
}
fn obj(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}
fn string(meta: &Value, key: &str) -> Option<String> {
    meta.get(key).and_then(Value::as_str).map(str::to_owned)
}
fn strings(meta: &Value, key: &str) -> Vec<String> {
    meta.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}
fn fit(meta: &Value) -> Option<AvatarFit> {
    serde_json::from_value(meta.get("avatarFit")?.clone()).ok()
}
fn int(meta: &Value, key: &str) -> f64 {
    meta.get(key)
        .and_then(Value::as_f64)
        .or_else(|| meta.get(key).and_then(Value::as_i64).map(|v| v as f64))
        .unwrap_or_default()
}
fn current_person(db: &Store, id: &str, kind: &str) -> Result<Person> {
    let p = db.person(id).map_err(internal)?.ok_or_else(|| validation(format!("Unknown {kind}: {id}")))?;
    (p.kind == kind).then_some(p).ok_or_else(|| validation(format!("Unknown {kind}: {id}")))
}
fn save_person(db: &mut Store, p: &Person) -> Result<()> {
    db.upsert_person(p).map_err(internal)
}

fn delete_person_with_files(db: &mut Store, _root: &Path, id: &str, kind: &str) -> Result<TrashItem> {
    let p = current_person(db, id, kind)?;
    if p.meta.get("isSystemDefault").and_then(Value::as_bool).unwrap_or(false) {
        return Err(validation("The default persona cannot be deleted"));
    }
    if !valid_id(id) {
        return Err(validation("Invalid person id"));
    }
    let entry = db.trash_person(id, false).map_err(internal)?;
    Ok(TrashItem {
        id: entry.id,
        kind: entry.kind,
        item_id: entry.item_id,
        label: entry.label,
        deleted_at: entry.deleted_at * 1000.0,
        rows: 1,
        files: 0,
        size: 0.0,
    })
}

pub fn purge_trash_with_files(db: &mut Store, root: &Path, trash_id: &str) -> Result<()> {
    let entry = db
        .list_trash()
        .map_err(internal)?
        .into_iter()
        .find(|e| e.id == trash_id)
        .ok_or_else(|| validation("Trash entry not found"))?;
    let person_before = if matches!(entry.kind.as_str(), "character" | "persona" | "cast") {
        db.person(&entry.item_id).map_err(internal)?
    } else {
        None
    };
    db.purge(trash_id).map_err(internal)?;
    if let Some(p) = person_before {
        if valid_id(&p.id) {
            let dir = root.join("characters").join(&p.id);
            if dir.exists() {
                fs::remove_dir_all(dir).map_err(internal)?;
            }
        }
        for (field, dir) in [("avatar", avatars_dir(root)), ("cover", root.join("characters/covers"))] {
            if let Some(path) = string(&p.meta, field) {
                remove_unused_media(db, &dir, &path)?;
            }
        }
        for path in strings(&p.meta, "profileImages") {
            remove_unused_media(db, &avatars_dir(root), &path)?;
        }
    }
    Ok(())
}

fn remove_unused_media(db: &Store, dir: &Path, path: &str) -> Result<()> {
    if Path::new(path).parent() == Some(dir) && !db.media_in_use(path).map_err(internal)? {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn copy_person(db: &mut Store, root: &Path, source_id: &str, source_kind: &str, target_kind: &str) -> Result<Person> {
    let source = current_person(db, source_id, source_kind)?;
    let id = uuid::Uuid::new_v4().to_string();
    let mut meta = obj(&source.meta);
    for key in ["host", "contentHash", "isSystemDefault", "characterImages", "cover", "profileImages"] {
        meta.remove(key);
    }
    if source_kind == "cast" {
        if let Some(fit) = string(&source.meta, "avatarFit").and_then(|s| serde_json::from_str::<AvatarFit>(&s).ok()) {
            meta.insert("avatarFit".into(), json!(fit));
        }
    }
    if let Some(avatar) = string(&source.meta, "avatar") {
        let copied = copy_media(&avatar, &avatars_dir(root), target_kind)?;
        meta.insert("avatar".into(), json!(copied));
    }
    let at = now();
    meta.insert("createdAt".into(), json!(at));
    meta.insert("updatedAt".into(), json!(at));
    let copied = Person {
        id,
        kind: target_kind.into(),
        name: source.name,
        card: source.card,
        meta: Value::Object(meta),
    };
    save_person(db, &copied)?;
    Ok(copied)
}
fn person_meta(p: &Person) -> Map<String, Value> {
    obj(&p.meta)
}
fn set_meta(p: &mut Person, meta: Map<String, Value>) {
    p.meta = Value::Object(meta);
}

fn linked_books(meta: &Value) -> Vec<String> {
    let mut ids = strings(meta, "worldInfoIds");
    if ids.is_empty() {
        if let Some(id) = string(meta, "lorebook") {
            ids.push(id);
        }
    }
    ids
}
fn persona_from(p: Person) -> Persona {
    let meta = p.meta;
    Persona {
        id: p.id,
        name: p.name,
        alias: string(&meta, "alias"),
        avatar: string(&meta, "avatar"),
        description: string(&p.card, "description").unwrap_or_default(),
        world_info_ids: linked_books(&meta),
        tags: strings(&meta, "tags"),
        color: string(&meta, "color").unwrap_or_default(),
        is_system_default: meta.get("isSystemDefault").and_then(Value::as_bool).unwrap_or(false),
        created_at: int(&meta, "createdAt"),
        updated_at: int(&meta, "updatedAt"),
        avatar_fit: fit(&meta),
    }
}
pub(crate) fn character_from(db: &Store, p: Person) -> Result<Character> {
    let meta = p.meta;
    let card = p.card;
    let message_count = db.person_message_count(&p.id).map_err(internal)? as f64;
    Ok(Character {
        id: p.id,
        name: p.name,
        avatar: string(&meta, "avatar"),
        cover: string(&meta, "cover"),
        cover_y: meta.get("coverY").and_then(Value::as_f64).unwrap_or(50.0),
        avatar_fit: fit(&meta),
        profile_images: strings(&meta, "profileImages"),
        description: string(&card, "description").unwrap_or_default(),
        alternate_descriptions: strings(&card, "alternate_descriptions"),
        first_message: string(&card, "first_mes")
            .or_else(|| string(&card, "first_message"))
            .or_else(|| string(&card, "firstMessage")),
        alternate_first_message: strings(
            &card,
            if card["alternate_greetings"].is_array() {
                "alternate_greetings"
            } else {
                "alternate_first_message"
            },
        ),
        example_dialogue: string(&card, "mes_example").or_else(|| string(&card, "example_dialogue")),
        system_prompt_override: string(&card, "system_prompt"),
        creator_notes: string(&card, "creator_notes"),
        world_info_ids: linked_books(&meta),
        color: string(&meta, "color"),
        tags: strings(&card, "tags"),
        category: string(&meta, "category"),
        default_persona_id: string(&meta, "defaultPersonaId"),
        default_prompt_preset_id: string(&meta, "defaultPromptPresetId"),
        favorite: meta.get("favorite").and_then(Value::as_bool).unwrap_or(false),
        message_count,
        created_at: int(&meta, "createdAt"),
        updated_at: int(&meta, "updatedAt"),
    })
}

fn person_card(input: &CharacterInput) -> Value {
    json!({"name": input.name, "description": input.description, "alternate_descriptions": input.alternate_descriptions, "first_mes": input.first_message, "alternate_greetings": input.alternate_first_message, "mes_example": input.example_dialogue, "system_prompt": input.system_prompt_override, "creator_notes": input.creator_notes, "tags": input.tags, "character_version": "2.0"})
}
fn character_person(id: String, input: &CharacterInput, at: i64) -> Person {
    let mut meta = Map::new();
    meta.insert("createdAt".into(), json!(at));
    meta.insert("updatedAt".into(), json!(at));
    meta.insert("avatar".into(), json!(input.avatar));
    meta.insert("worldInfoIds".into(), json!(input.world_info_ids));
    meta.insert("favorite".into(), json!(input.favorite));
    meta.insert("color".into(), json!(input.color));
    meta.insert("category".into(), json!(input.category));
    meta.insert("defaultPersonaId".into(), json!(input.default_persona_id));
    meta.insert("defaultPromptPresetId".into(), json!(input.default_prompt_preset_id));
    Person {
        id,
        kind: "character".into(),
        name: input.name.clone(),
        card: person_card(input),
        meta: Value::Object(meta),
    }
}
fn persona_person(id: String, input: &PersonaInput, at: i64) -> Person {
    let mut meta = Map::new();
    meta.insert("createdAt".into(), json!(at));
    meta.insert("updatedAt".into(), json!(at));
    meta.insert("alias".into(), json!(input.alias));
    meta.insert("avatar".into(), json!(input.avatar));
    meta.insert("worldInfoIds".into(), json!(input.world_info_ids));
    meta.insert("tags".into(), json!(input.tags));
    meta.insert("color".into(), json!(input.color));
    meta.insert("isSystemDefault".into(), json!(input.is_system_default));
    Person {
        id,
        kind: "persona".into(),
        name: input.name.clone(),
        card: json!({"name": input.name, "description": input.description}),
        meta: Value::Object(meta),
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_all_characters(state: State<'_, AppState>) -> Result<Vec<Character>> {
    let db = state.db.lock().map_err(internal)?;
    db.list_people()
        .map_err(internal)?
        .into_iter()
        .filter(|p| p.kind == "character")
        .map(|p| character_from(&db, p))
        .collect()
}

#[tauri::command]
#[specta::specta]
pub fn create_character(state: State<'_, AppState>, input: CharacterInput) -> Result<Character> {
    if input.name.trim().is_empty() {
        return Err(validation("Character name cannot be empty"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = character_person(uuid::Uuid::new_v4().to_string(), &input, now());
    copy_input_avatar(&mut p, &state.app_data, None)?;
    save_person(&mut db, &p)?;
    character_from(&db, p)
}

#[tauri::command]
#[specta::specta]
pub fn update_character(state: State<'_, AppState>, id: String, input: CharacterInput) -> Result<Character> {
    if input.name.trim().is_empty() {
        return Err(validation("Character name cannot be empty"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "character")?;
    let old = p.meta;
    let at = now();
    p.name = input.name.clone();
    p.card = person_card(&input);
    p.meta = character_person(id, &input, at).meta;
    let mut m = obj(&p.meta);
    for key in [
        "avatar",
        "cover",
        "coverY",
        "avatarFit",
        "profileImages",
        "characterImages",
        "assetVersion",
        "contentHash",
    ] {
        if let Some(v) = old.get(key) {
            m.insert(key.to_owned(), v.clone());
        }
    }
    m.insert("createdAt".into(), old.get("createdAt").cloned().unwrap_or(json!(at)));
    p.meta = Value::Object(m);
    save_person(&mut db, &p)?;
    character_from(&db, p)
}

#[tauri::command]
#[specta::specta]
pub fn toggle_favorite_character(state: State<'_, AppState>, id: String, is_favorite: bool) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "character")?;
    let mut m = person_meta(&p);
    m.insert("favorite".into(), json!(is_favorite));
    m.insert("updatedAt".into(), json!(now()));
    set_meta(&mut p, m);
    save_person(&mut db, &p)
}

#[tauri::command]
#[specta::specta]
pub fn delete_character(state: State<'_, AppState>, id: String) -> Result<TrashItem> {
    let mut db = state.db.lock().map_err(internal)?;
    delete_person_with_files(&mut db, &state.app_data, &id, "character")
}

#[tauri::command]
#[specta::specta]
pub fn get_all_personas(state: State<'_, AppState>) -> Result<Vec<Persona>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(db
        .list_people()
        .map_err(internal)?
        .into_iter()
        .filter(|p| p.kind == "persona")
        .map(persona_from)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn create_persona(state: State<'_, AppState>, input: PersonaInput) -> Result<Persona> {
    if input.name.trim().is_empty() {
        return Err(validation("Persona name cannot be empty"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = persona_person(uuid::Uuid::new_v4().to_string(), &input, now());
    copy_input_avatar(&mut p, &state.app_data, None)?;
    save_person(&mut db, &p)?;
    Ok(persona_from(p))
}

#[tauri::command]
#[specta::specta]
pub fn update_persona(state: State<'_, AppState>, id: String, input: PersonaInput) -> Result<()> {
    if input.name.trim().is_empty() {
        return Err(validation("Persona name cannot be empty"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "persona")?;
    let old = string(&p.meta, "avatar");
    let previous_fit = p.meta["avatarFit"].clone();
    let created = int(&p.meta, "createdAt");
    p.name = input.name.clone();
    p.card = json!({"name": input.name, "description": input.description});
    p.meta = persona_person(id, &input, now()).meta;
    let mut m = obj(&p.meta);
    m.insert("createdAt".into(), json!(created));
    m.insert("avatarFit".into(), previous_fit);
    p.meta = Value::Object(m);
    copy_input_avatar(&mut p, &state.app_data, old.as_deref())?;
    save_person(&mut db, &p)?;
    if let Some(path) = old {
        remove_unused_media(&db, &avatars_dir(&state.app_data), &path)?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn delete_persona(state: State<'_, AppState>, id: String) -> Result<TrashItem> {
    let mut db = state.db.lock().map_err(internal)?;
    delete_person_with_files(&mut db, &state.app_data, &id, "persona")
}

#[tauri::command]
#[specta::specta]
pub fn get_persona_usage(state: State<'_, AppState>, id: String) -> Result<PersonaUsage> {
    let db = state.db.lock().map_err(internal)?;
    let p = current_person(&db, &id, "persona")?;
    let count = db.person_story_count(&id).map_err(internal)? as f64;
    Ok(PersonaUsage {
        character_count: count,
        is_system_default: p.meta.get("isSystemDefault").and_then(Value::as_bool).unwrap_or(false),
    })
}

#[tauri::command]
#[specta::specta]
pub fn get_character_stats(state: State<'_, AppState>, character_id: String, _tz_offset_min: f64) -> Result<CharacterStats> {
    let db = state.db.lock().map_err(internal)?;
    current_person(&db, &character_id, "character")?;
    let conversations = db.person_story_count(&character_id).map_err(internal)? as f64;
    let messages = db.person_message_count(&character_id).map_err(internal)? as f64;
    Ok(CharacterStats {
        conversations,
        messages,
        chat_seconds: 0.0,
        weekdays: vec![0.0; 7],
        first_at: None,
        last_at: None,
    })
}

#[tauri::command]
#[specta::specta]
pub fn copy_persona_to_character(state: State<'_, AppState>, persona_id: String) -> Result<Character> {
    let mut db = state.db.lock().map_err(internal)?;
    let new = copy_person(&mut db, &state.app_data, &persona_id, "persona", "character")?;
    character_from(&db, new)
}

#[tauri::command]
#[specta::specta]
pub fn copy_character_to_persona(state: State<'_, AppState>, character_id: String) -> Result<Persona> {
    let mut db = state.db.lock().map_err(internal)?;
    let new = copy_person(&mut db, &state.app_data, &character_id, "character", "persona")?;
    Ok(persona_from(new))
}

fn copy_input_avatar(p: &mut Person, root: &Path, old: Option<&str>) -> Result<()> {
    if let Some(path) = string(&p.meta, "avatar").filter(|s| !s.is_empty() && Some(s.as_str()) != old) {
        p.meta["avatar"] = json!(copy_media(&path, &avatars_dir(root), &p.kind)?);
    }
    Ok(())
}

fn set_person_image_for_store(db: &mut Store, root: &Path, id: &str, person_kind: &str, field: &str, path: Option<String>) -> Result<Person> {
    if !valid_id(id) {
        return Err(validation("Invalid person id"));
    }
    let (dir, prefix) = match field {
        "cover" => (root.join("characters/covers"), "cover"),
        _ => (avatars_dir(root), person_kind),
    };
    let mut p = current_person(db, id, person_kind)?;
    let old = string(&p.meta, field);
    let copied = path.map(|p| copy_media(&p, &dir, prefix)).transpose()?;
    let mut m = person_meta(&p);
    m.insert(field.into(), json!(copied));
    m.insert("updatedAt".into(), json!(now()));
    set_meta(&mut p, m);
    save_person(&mut *db, &p)?;
    if let Some(old) = old {
        remove_unused_media(db, &dir, &old)?;
    }
    Ok(p)
}

#[tauri::command]
#[specta::specta]
pub async fn set_character_avatar(state: State<'_, AppState>, id: String, path: Option<String>) -> Result<Character> {
    let db = state.db.clone();
    let root = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = db.lock().map_err(internal)?;
        let p = set_person_image_for_store(&mut guard, &root, &id, "character", "avatar", path)?;
        character_from(&guard, p)
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub async fn set_persona_avatar(state: State<'_, AppState>, id: String, path: Option<String>) -> Result<Persona> {
    let db = state.db.clone();
    let root = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = db.lock().map_err(internal)?;
        let p = set_person_image_for_store(&mut guard, &root, &id, "persona", "avatar", path)?;
        Ok(persona_from(p))
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub async fn set_character_cover(state: State<'_, AppState>, id: String, path: Option<String>) -> Result<Character> {
    let db = state.db.clone();
    let root = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = db.lock().map_err(internal)?;
        let p = set_person_image_for_store(&mut guard, &root, &id, "character", "cover", path)?;
        character_from(&guard, p)
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub fn set_character_cover_position(state: State<'_, AppState>, id: String, y: f64) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "character")?;
    let mut m = person_meta(&p);
    m.insert("coverY".into(), json!(y.clamp(0.0, 100.0)));
    set_meta(&mut p, m);
    save_person(&mut db, &p)
}

#[tauri::command]
#[specta::specta]
pub fn set_avatar_fit(state: State<'_, AppState>, owner: String, id: String, value: Option<AvatarFit>) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, &owner)?;
    let mut m = person_meta(&p);
    m.insert("avatarFit".into(), serde_json::to_value(value).map_err(internal)?);
    set_meta(&mut p, m);
    save_person(&mut db, &p)
}

fn profile_dir(state: &AppState, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err(validation("Invalid person id"));
    }
    Ok(state.app_data.join("characters").join(id))
}
#[tauri::command]
#[specta::specta]
pub async fn add_character_profile_images(state: State<'_, AppState>, id: String, paths: Vec<String>) -> Result<Character> {
    let dir = profile_dir(&state, &id)?.join("photos");
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut list = {
            let guard = db.lock().map_err(internal)?;
            let p = current_person(&guard, &id, "character")?;
            strings(&p.meta, "profileImages")
        };
        for path in paths {
            let copied = copy_media(&path, &dir, "photo")?;
            files::cleanup_dropped_path(Path::new(&path));
            if !list.contains(&copied) {
                list.push(copied);
            }
        }
        let mut guard = db.lock().map_err(internal)?;
        let mut p = current_person(&guard, &id, "character")?;
        let mut m = person_meta(&p);
        if string(&p.meta, "avatar").is_none() {
            if let Some(first) = list.first() {
                m.insert("avatar".into(), json!(first));
            }
        }
        m.insert("profileImages".into(), json!(list));
        set_meta(&mut p, m);
        save_person(&mut guard, &p)?;
        character_from(&guard, p)
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub fn remove_character_profile_image(state: State<'_, AppState>, id: String, path: String) -> Result<Character> {
    let dir = profile_dir(&state, &id)?.join("photos");
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "character")?;
    let mut list = strings(&p.meta, "profileImages");
    if !list.contains(&path) {
        return Err(validation("Unknown profile photo"));
    }
    list.retain(|x| x != &path);
    let mut m = person_meta(&p);
    if string(&p.meta, "avatar").as_deref() == Some(path.as_str()) {
        m.insert("avatar".into(), json!(list.first()));
    }
    m.insert("profileImages".into(), json!(list));
    set_meta(&mut p, m);
    save_person(&mut db, &p)?;
    remove_unused_media(&db, &dir, &path)?;
    remove_unused_media(&db, &avatars_dir(&state.app_data), &path)?;
    character_from(&db, p)
}

#[tauri::command]
#[specta::specta]
pub fn set_character_avatar_from_profile_image(state: State<'_, AppState>, id: String, path: String) -> Result<Character> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut p = current_person(&db, &id, "character")?;
    if string(&p.meta, "avatar").as_deref() != Some(path.as_str()) && !strings(&p.meta, "profileImages").contains(&path) {
        return Err(validation("Image is not registered for this character"));
    }
    let mut m = person_meta(&p);
    let mut photos = strings(&p.meta, "profileImages");
    if let Some(old) = string(&p.meta, "avatar").filter(|s| *s != path && !photos.contains(s)) {
        photos.insert(0, old);
        m.insert("profileImages".into(), json!(photos));
    }
    m.insert("avatar".into(), json!(path));
    set_meta(&mut p, m);
    save_person(&mut db, &p)?;
    character_from(&db, p)
}

fn character_assets(meta: &Value, character_id: &str) -> Vec<CharacterImage> {
    meta.get("characterImages")
        .and_then(Value::as_array)
        .and_then(|v| serde_json::from_value::<Vec<CharacterImage>>(Value::Array(v.clone())).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|mut image: CharacterImage| {
            image.character_id = character_id.into();
            image
        })
        .collect()
}

fn save_character_assets(db: &mut Store, person: &mut Person, images: &[CharacterImage]) -> Result<()> {
    let mut meta = person_meta(person);
    meta.insert("characterImages".into(), serde_json::to_value(images).map_err(internal)?);
    set_meta(person, meta);
    save_person(db, person)
}

#[tauri::command]
#[specta::specta]
pub fn list_character_images(state: State<'_, AppState>, character_id: String) -> Result<Vec<CharacterImage>> {
    let db = state.db.lock().map_err(internal)?;
    let p = current_person(&db, &character_id, "character")?;
    Ok(character_assets(&p.meta, &character_id))
}

#[tauri::command]
#[specta::specta]
pub async fn add_character_images(state: State<'_, AppState>, character_id: String, paths: Vec<String>) -> Result<Vec<CharacterImage>> {
    let db = state.db.clone();
    let app_data = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = character_images_dir(&app_data, &character_id)?;
        {
            let guard = db.lock().map_err(internal)?;
            let _ = current_person(&guard, &character_id, "character")?;
        }
        let mut all_added = Vec::with_capacity(paths.len());
        for chunk in paths.chunks(files::ASSET_ZIP_CHUNK) {
            let mut encoded = Vec::with_capacity(chunk.len());
            for source in chunk {
                encoded.push(encode_character_image_item(&dir, source, String::new())?);
                files::cleanup_dropped_path(Path::new(source));
            }
            let mut guard = db.lock().map_err(internal)?;
            all_added.extend(commit_character_image_chunk(&mut guard, &character_id, encoded)?);
        }
        Ok(all_added)
    })
    .await
    .map_err(internal)?
}

/// (원본 경로, 에셋 판 폴더) 목록을 캐릭터 에셋으로 넣는다. 폴더가 비면 공통
pub(crate) struct EncodedCharacterImage {
    pub id: String,
    pub stem: String,
    pub folder: String,
    pub path: String,
    pub thumbnail_path: String,
}

pub(crate) fn character_images_dir(app_data: &Path, character_id: &str) -> Result<PathBuf> {
    if !valid_id(character_id) {
        return Err(validation("Invalid character id"));
    }
    Ok(app_data.join("characters").join(character_id).join("images"))
}

pub(crate) fn encode_character_image_bytes(dir: &Path, bytes: &[u8], file_name: &str, folder: String) -> Result<EncodedCharacterImage> {
    let id = uuid::Uuid::new_v4().to_string();
    let image = image::load_from_memory(bytes).map_err(internal)?;
    let copied = save_webp(dir, &id, &image).map_err(internal)?;
    let thumbnail = save_webp(&dir.join("thumb"), &id, &image.thumbnail(256, 256)).map_err(internal)?;
    let stem = Path::new(file_name).file_stem().and_then(|v| v.to_str()).unwrap_or("image").trim().to_owned();
    Ok(EncodedCharacterImage {
        id,
        stem,
        folder,
        path: copied,
        thumbnail_path: thumbnail,
    })
}

pub(crate) fn encode_character_image_item(dir: &Path, source: &str, folder: String) -> Result<EncodedCharacterImage> {
    let bytes = fs::read(source).map_err(internal)?;
    encode_character_image_bytes(dir, &bytes, source, folder)
}

pub(crate) fn commit_character_image_chunk(db: &mut Store, character_id: &str, encoded: Vec<EncodedCharacterImage>) -> Result<Vec<CharacterImage>> {
    if encoded.is_empty() {
        return Ok(Vec::new());
    }
    let mut person = current_person(db, character_id, "character")?;
    let mut images = character_assets(&person.meta, character_id);
    let mut added = Vec::with_capacity(encoded.len());
    for item in encoded {
        let mut key = if item.stem.is_empty() { "image".into() } else { item.stem.clone() };
        let mut suffix = 2;
        while images.iter().any(|image| image.folder == item.folder && image.key == key) {
            key = format!("{} {suffix}", if item.stem.is_empty() { "image" } else { &item.stem });
            suffix += 1;
        }
        let image = CharacterImage {
            id: item.id,
            character_id: character_id.to_owned(),
            key,
            path: item.path,
            thumbnail_path: Some(item.thumbnail_path),
            enabled: true,
            sort_order: images.len() as f64,
            created_at: now() as f64,
            updated_at: now() as f64,
            folder: item.folder,
        };
        images.push(image.clone());
        added.push(image);
    }
    save_character_assets(db, &mut person, &images)?;
    Ok(added)
}

#[tauri::command]
#[specta::specta]
pub fn update_character_image(state: State<'_, AppState>, id: String, input: CharacterImageUpdate) -> Result<CharacterImage> {
    let mut db = state.db.lock().map_err(internal)?;
    for person in db.list_people().map_err(internal)?.into_iter().filter(|p| p.kind == "character") {
        let mut images = character_assets(&person.meta, &person.id);
        if let Some(image) = images.iter_mut().find(|image| image.id == id) {
            image.key = input.key.trim().to_owned();
            image.enabled = input.enabled;
            image.sort_order = input.sort_order;
            if let Some(folder) = input.folder {
                image.folder = folder.trim().chars().take(40).collect();
            }
            image.updated_at = now() as f64;
            let result = image.clone();
            let mut person = person;
            save_character_assets(&mut db, &mut person, &images)?;
            return Ok(result);
        }
    }
    Err(validation(format!("Character image not found: {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn delete_character_image(state: State<'_, AppState>, id: String) -> Result<()> {
    let root = state.app_data.clone();
    let mut db = state.db.lock().map_err(internal)?;
    for person in db.list_people().map_err(internal)?.into_iter().filter(|p| p.kind == "character") {
        let images = character_assets(&person.meta, &person.id);
        if let Some(image) = images.iter().find(|image| image.id == id) {
            let paths = [Some(image.path.clone()), image.thumbnail_path.clone()];
            let mut person = person;
            let remaining = images.into_iter().filter(|candidate| candidate.id != id).collect::<Vec<_>>();
            save_character_assets(&mut db, &mut person, &remaining)?;
            let dir = root.join("characters").join(&person.id).join("images");
            for path in paths.into_iter().flatten().map(PathBuf::from) {
                if path.parent() == Some(&dir) || path.parent() == Some(&dir.join("thumb")) {
                    let _ = fs::remove_file(path);
                }
            }
            return Ok(());
        }
    }
    Err(validation(format!("Character image not found: {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn get_character_asset_version(state: State<'_, AppState>, character_id: String) -> Result<Option<String>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(string(&current_person(&db, &character_id, "character")?.meta, "assetVersion"))
}

#[tauri::command]
#[specta::specta]
pub fn set_character_asset_version(state: State<'_, AppState>, character_id: String, version: Option<String>) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut person = current_person(&db, &character_id, "character")?;
    let mut meta = person_meta(&person);
    meta.insert("assetVersion".into(), json!(version));
    set_meta(&mut person, meta);
    save_person(&mut db, &person)
}

fn image_result(db: &Store, path: PathBuf, root: &Path) -> Result<GeneratedImage> {
    let path_string = path.to_string_lossy().into_owned();
    let meta = db.image_asset(&path_string).map_err(internal)?;
    let relative = path.strip_prefix(root).ok().and_then(|p| p.to_str()).unwrap_or_default().replace('\\', "/");
    let story_image = relative.starts_with("images/") && !relative.starts_with("images/gallery/");
    let person_image = relative.starts_with("characters/");
    let (name, tags, source, created_at) = meta.map(|a| (a.name, a.tags, a.source, a.created_at)).unwrap_or_else(|| {
        let created = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64);
        (
            None,
            vec![],
            if story_image {
                "message".into()
            } else if person_image {
                "character".into()
            } else {
                "upload".into()
            },
            created,
        )
    });
    Ok(GeneratedImage {
        path: path_string,
        source,
        message_id: None,
        conversation_id: None,
        created_at: created_at as f64,
        meta: vec![],
        album: None,
        name,
        description: None,
        tags,
        readonly: story_image || person_image,
        folder: Some(relative),
    })
}

fn image_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_dir() {
            if entry.file_name() != "thumb" {
                image_files(&p, out)?;
            }
        } else if path_ext(&p).is_some() {
            out.push(p);
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_all_images(state: State<'_, AppState>) -> Result<Vec<GeneratedImage>> {
    let root = state.app_data.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut files = vec![];
        image_files(&root.join("images"), &mut files).map_err(internal)?;
        image_files(&root.join("characters"), &mut files).map_err(internal)?;
        files.sort();
        let guard = db.lock().map_err(internal)?;
        files.into_iter().map(|p| image_result(&guard, p, &root)).collect()
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub async fn import_gallery_images(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<GeneratedImage>> {
    let root = state.app_data.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = root.join("images").join("gallery");
        fs::create_dir_all(&dir).map_err(internal)?;
        // Copy files on disk WITHOUT holding Mutex<Store>.
        let mut copied_items = Vec::with_capacity(paths.len());
        for source in paths {
            let copied = copy_media(&source, &dir, "upload")?;
            let name = Path::new(&source).file_stem().and_then(|s| s.to_str()).map(str::to_owned);
            files::cleanup_dropped_path(Path::new(&source));
            copied_items.push((copied, name));
        }
        let mut guard = db.lock().map_err(internal)?;
        let mut result = Vec::with_capacity(copied_items.len());
        for (copied, name) in copied_items {
            guard
                .upsert_image_asset(&ImageAsset {
                    path: copied.clone(),
                    name,
                    tags: vec![],
                    source: "upload".into(),
                    created_at: now(),
                })
                .map_err(internal)?;
            result.push(image_result(&guard, PathBuf::from(copied), &root)?);
        }
        Ok(result)
    })
    .await
    .map_err(internal)?
}

fn image_owned(root: &Path, path: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path);
    p.starts_with(root.join("images").join("gallery")).then_some(p)
}

fn delete_gallery_images_for_store(db: &mut Store, root: &Path, paths: &[String]) -> Result<u32> {
    let mut count = 0;
    for path in paths {
        if let Some(p) = image_owned(root, path) {
            if p.is_file() {
                fs::remove_file(&p).map_err(internal)?;
                count += 1;
            }
            db.delete_image_asset(path).map_err(internal)?;
        }
    }
    Ok(count)
}

fn update_gallery_asset(db: &mut Store, root: &Path, path: &str, name: Option<String>, tags: Option<Vec<String>>) -> Result<GeneratedImage> {
    if !Path::new(path).starts_with(root.join("images")) {
        return Err(validation("Image path is outside the image library"));
    }
    let mut asset = db.image_asset(path).map_err(internal)?.unwrap_or(ImageAsset {
        path: path.into(),
        name: None,
        tags: vec![],
        source: "upload".into(),
        created_at: now(),
    });
    if let Some(name) = name {
        asset.name = Some(name.trim().into());
    }
    if let Some(tags) = tags {
        asset.tags = tags.into_iter().map(|t| t.trim().into()).filter(|t: &String| !t.is_empty()).collect();
    }
    db.upsert_image_asset(&asset).map_err(internal)?;
    image_result(db, PathBuf::from(path), root)
}

#[tauri::command]
#[specta::specta]
pub fn delete_gallery_images(state: State<'_, AppState>, paths: Vec<String>) -> Result<u32> {
    let root = state.app_data.clone();
    let mut db = state.db.lock().map_err(internal)?;
    delete_gallery_images_for_store(&mut db, &root, &paths)
}

#[tauri::command]
#[specta::specta]
pub fn rename_gallery_image(state: State<'_, AppState>, path: String, name: String) -> Result<GeneratedImage> {
    let root = state.app_data.clone();
    let mut db = state.db.lock().map_err(internal)?;
    update_gallery_asset(&mut db, &root, &path, Some(name), None)
}

#[tauri::command]
#[specta::specta]
pub fn set_image_tags(state: State<'_, AppState>, path: String, tags: Vec<String>) -> Result<GeneratedImage> {
    let root = state.app_data.clone();
    let mut db = state.db.lock().map_err(internal)?;
    update_gallery_asset(&mut db, &root, &path, None, Some(tags))
}

#[tauri::command]
#[specta::specta]
pub fn delete_generated_image(state: State<'_, AppState>, path: String) -> Result<()> {
    let root = state.app_data.clone();
    let p = image_owned(&root, &path).ok_or_else(|| validation("Only gallery-owned images can be deleted"))?;
    if p.is_file() {
        fs::remove_file(p).map_err(internal)?;
    }
    state.db.lock().map_err(internal)?.delete_image_asset(&path).map_err(internal)
}

fn book_item(db: &Store, id: &str) -> Result<LibraryItem> {
    db.list_library(Some("lorebook"))
        .map_err(internal)?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| validation(format!("Lorebook not found: {id}")))
}
fn book_value(item: &LibraryItem) -> Value {
    item.data.clone()
}
fn book_output(item: &LibraryItem) -> WorldInfoBook {
    let description = item.data.get("description").and_then(Value::as_str).map(str::to_owned);
    let updated = item.data.get("_updatedAt").and_then(Value::as_i64).unwrap_or_else(now) as f64;
    WorldInfoBook {
        id: item.id.clone(),
        name: item.name.clone(),
        description,
        created_at: chrono::DateTime::parse_from_rfc3339(&item.created_at)
            .map(|d| d.timestamp_millis() as f64)
            .unwrap_or(updated),
        updated_at: updated,
    }
}
fn book_entries(book_id: &str, data: &Value) -> Vec<WorldInfoEntry> {
    data.get("entries")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .enumerate()
                .map(|(i, e)| WorldInfoEntry {
                    id: e
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("{book_id}-{i}")),
                    book_id: book_id.into(),
                    keys: strings(e, "keys"),
                    secondary_keys: strings(e, "secondary_keys"),
                    content: string(e, "content").unwrap_or_default(),
                    enabled: e.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    priority: e
                        .get("priority")
                        .and_then(Value::as_f64)
                        .or_else(|| e.get("priority").and_then(Value::as_i64).map(|v| v as f64))
                        .unwrap_or(100.0),
                    constant: e.get("constant").and_then(Value::as_bool).unwrap_or(false),
                    comment: string(e, "comment").unwrap_or_default(),
                    category: string(e, "category").unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub fn get_all_worldinfo_books(state: State<'_, AppState>) -> Result<Vec<WorldInfoBook>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(db.list_library(Some("lorebook")).map_err(internal)?.iter().map(book_output).collect())
}

#[tauri::command]
#[specta::specta]
pub fn create_worldinfo_book(state: State<'_, AppState>, input: WorldInfoBookInput) -> Result<WorldInfoBook> {
    if input.name.trim().is_empty() {
        return Err(validation("Lorebook name cannot be empty"));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let at = now();
    let data = json!({"name": input.name, "description": input.description, "entries": [], "warnings": [], "raw": {}, "_updatedAt": at});
    let mut db = state.db.lock().map_err(internal)?;
    let item = LibraryItem {
        id: id.clone(),
        kind: "lorebook".into(),
        name: input.name,
        data: data.clone(),
        raw: data.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    db.save_library_item(&item).map_err(internal)?;
    Ok(book_output(&item))
}

#[tauri::command]
#[specta::specta]
pub fn update_worldinfo_book(state: State<'_, AppState>, id: String, input: WorldInfoBookInput) -> Result<()> {
    if input.name.trim().is_empty() {
        return Err(validation("Lorebook name cannot be empty"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut item = book_item(&db, &id)?;
    item.name = input.name;
    let mut data = book_value(&item);
    data["name"] = json!(item.name);
    data["description"] = json!(input.description);
    data["_updatedAt"] = json!(now());
    item.data = data;
    db.update_library_item(&item)
        .map_err(internal)?
        .then_some(())
        .ok_or_else(|| validation("Lorebook not found"))
}

#[tauri::command]
#[specta::specta]
pub fn delete_worldinfo_book(state: State<'_, AppState>, id: String) -> Result<TrashItem> {
    let mut db = state.db.lock().map_err(internal)?;
    let _ = book_item(&db, &id)?;
    let entry = db.trash_library_item(&id).map_err(internal)?;
    Ok(TrashItem {
        id: entry.id,
        kind: "worldinfo_book".into(),
        item_id: entry.item_id,
        label: entry.label,
        deleted_at: entry.deleted_at * 1000.0,
        rows: 1,
        files: 0,
        size: 0.0,
    })
}

#[tauri::command]
#[specta::specta]
pub fn get_worldinfo_entries(state: State<'_, AppState>, book_id: String) -> Result<Vec<WorldInfoEntry>> {
    let db = state.db.lock().map_err(internal)?;
    let item = book_item(&db, &book_id)?;
    Ok(book_entries(&book_id, &item.data))
}

#[tauri::command]
#[specta::specta]
pub fn upsert_worldinfo_entry(state: State<'_, AppState>, input: WorldInfoEntryInput) -> Result<WorldInfoEntry> {
    if input.keys.is_empty() && !input.constant {
        return Err(validation("A non-constant lorebook entry needs at least one keyword"));
    }
    let mut db = state.db.lock().map_err(internal)?;
    let mut item = book_item(&db, &input.book_id)?;
    let mut data = book_value(&item);
    let entries = data["entries"].as_array_mut().ok_or_else(|| validation("Lorebook entries are invalid"))?;
    let id = input.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let row = json!({"id": id, "raw": {}, "keys": input.keys, "secondary_keys": input.secondary_keys, "content": input.content, "enabled": input.enabled, "priority": input.priority.round() as i64, "constant": input.constant, "comment": input.comment, "category": input.category});
    if let Some(existing) = entries.iter_mut().find(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())) {
        *existing = row;
    } else {
        entries.push(row);
    }
    data["_updatedAt"] = json!(now());
    item.data = data;
    db.update_library_item(&item).map_err(internal)?;
    Ok(book_entries(&input.book_id, &item.data)
        .into_iter()
        .find(|e| e.id == id)
        .expect("entry just stored"))
}

#[tauri::command]
#[specta::specta]
pub fn delete_worldinfo_entry(state: State<'_, AppState>, id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    for mut item in db.list_library(Some("lorebook")).map_err(internal)? {
        let entries = item.data.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
        if entries.iter().any(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())) {
            let mut data = item.data;
            data["entries"] = Value::Array(
                entries
                    .into_iter()
                    .filter(|e| e.get("id").and_then(Value::as_str) != Some(id.as_str()))
                    .collect(),
            );
            data["_updatedAt"] = json!(now());
            item.data = data;
            db.update_library_item(&item).map_err(internal)?;
            return Ok(());
        }
    }
    Err(validation(format!("Lorebook entry not found: {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn worldinfo_entry_counts(state: State<'_, AppState>) -> Result<Vec<WorldInfoBookCount>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(db
        .list_library(Some("lorebook"))
        .map_err(internal)?
        .iter()
        .map(|b| {
            let entries = book_entries(&b.id, &b.data);
            WorldInfoBookCount {
                book_id: b.id.clone(),
                entries: entries.len() as u32,
                enabled: entries.iter().filter(|e| e.enabled).count() as u32,
            }
        })
        .collect())
}

fn default_app_setting() -> AppSetting {
    AppSetting {
        language: "en".into(),
        selected_preset: String::new(),
        send_on_enter: true,
        allow_external_media: false,
        selected_api_profile: None,
        selected_model: None,
        reasoning_effort: None,
        selected_character_id: None,
        selected_persona_id: String::new(),
        check_updates_on_start: false,
        ai_call_log: false,
        typing: json!({"style":"blink","text":"","image":null}),
        time: TimeSetting::default(),
    }
}
fn default_theme_setting() -> ThemeSetting {
    ThemeSetting {
        mode: "system".into(),
        select_theme: "default".into(),
        is_frameless: true,
        accent_color: "#8b85f9".into(),
        font_size: 16.0,
        gray_tone: "slate".into(),
        snippets: vec![],
        background_image: None,
        backgrounds: vec![],
        background_opacity: 0.82,
        fonts: vec![],
        app_font: None,
        text_font: None,
        mono_font: None,
        chat: ThemeChatSetting {
            show_timestamps: true,
            show_avatars: true,
            show_multi_char_avatars: false,
            message_style: "document".into(),
            show_model_name: false,
            show_tokens: false,
            char_avatar_frame: "circle".into(),
            char_avatar_frame_image: None,
            user_avatar_frame: "circle".into(),
            user_avatar_frame_image: None,
        },
    }
}
fn settings_root(db: &Store) -> Result<Value> {
    Ok(db.app_setting().map_err(internal)?.unwrap_or_else(|| json!({})))
}
fn setting_from_root<T: for<'de> Deserialize<'de>>(root: &Value, key: &str, default: T) -> T {
    root.get(key).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or(default)
}
fn merge_object(target: &mut Value, patch: Value) {
    if let (Some(dst), Some(src)) = (target.as_object_mut(), patch.as_object()) {
        for (key, value) in src {
            dst.insert(key.clone(), value.clone());
        }
    }
}
fn save_root(db: &mut Store, root: &Value) -> Result<()> {
    db.set_app_setting(root).map_err(internal)
}

use crate::service::lint::LintSetting;

#[tauri::command]
#[specta::specta]
pub fn get_lint_setting(state: State<'_, AppState>) -> Result<LintSetting> {
    let db = state.db.lock().map_err(internal)?;
    crate::service::lint::settings(&db).map_err(internal)
}

fn update_lint_value(db: &mut Store, patch: Value) -> Result<LintSetting> {
    let mut root = settings_root(db)?;
    let mut current = serde_json::to_value(crate::service::lint::settings(db).map_err(internal)?).map_err(internal)?;
    merge_object(&mut current, patch);
    let mut value: LintSetting = serde_json::from_value(current).map_err(|e| validation(format!("Invalid lint setting: {e}")))?;
    let mut seen = std::collections::HashSet::new();
    value.banned_words = value
        .banned_words
        .into_iter()
        .map(|w| w.trim().to_owned())
        .filter(|w| !w.is_empty() && seen.insert(w.clone()))
        .take(100)
        .collect();
    root["lint"] = serde_json::to_value(&value).map_err(internal)?;
    save_root(db, &root)?;
    Ok(value)
}

#[tauri::command]
#[specta::specta]
pub fn update_lint_setting(state: State<'_, AppState>, patch: JsonPatch) -> Result<LintSetting> {
    let mut db = state.db.lock().map_err(internal)?;
    update_lint_value(&mut db, patch.0)
}

fn update_app_setting_value(db: &mut Store, patch: Value) -> Result<AppSetting> {
    let mut root = settings_root(db)?;
    let mut current = serde_json::to_value(setting_from_root(&root, "app", default_app_setting())).map_err(internal)?;
    merge_object(&mut current, patch);
    let value: AppSetting = serde_json::from_value(current).map_err(|e| validation(format!("Invalid app setting: {e}")))?;
    root["app"] = serde_json::to_value(&value).map_err(internal)?;
    save_root(db, &root)?;
    Ok(value)
}

fn set_system_default_persona_for_store(db: &mut Store, id: &str) -> Result<AppSetting> {
    current_person(db, id, "persona")?;
    update_app_setting_value(db, json!({"selectedPersonaId": id}))
}

#[tauri::command]
#[specta::specta]
pub fn get_app_setting(state: State<'_, AppState>) -> Result<AppSetting> {
    let db = state.db.lock().map_err(internal)?;
    let root = settings_root(&db)?;
    Ok(setting_from_root(&root, "app", default_app_setting()))
}

#[tauri::command]
#[specta::specta]
pub fn update_app_setting(state: State<'_, AppState>, patch: JsonPatch) -> Result<AppSetting> {
    let mut db = state.db.lock().map_err(internal)?;
    let value = update_app_setting_value(&mut db, patch.0)?;
    let _ = state.app.emit("app_setting::changed", &value);
    Ok(value)
}

#[tauri::command]
#[specta::specta]
pub fn set_typing_image(state: State<'_, AppState>, path: Option<String>) -> Result<AppSetting> {
    let copied = path.map(|p| copy_media(&p, &state.app_data.join("themes").join("typing"), "")).transpose()?;
    let mut db = state.db.lock().map_err(internal)?;
    let mut root = settings_root(&db)?;
    let mut value: Value = serde_json::to_value(setting_from_root(&root, "app", default_app_setting())).map_err(internal)?;
    value["typing"]["image"] = json!(copied);
    let setting: AppSetting = serde_json::from_value(value.clone()).map_err(internal)?;
    root["app"] = value;
    save_root(&mut db, &root)?;
    let _ = state.app.emit("app_setting::changed", &setting);
    Ok(setting)
}

#[tauri::command]
#[specta::specta]
pub fn get_conv_settings(state: State<'_, AppState>) -> Result<ConvSettings> {
    let setting = get_app_setting(state)?;
    Ok(ConvSettings {
        default_persona_id: (!setting.selected_persona_id.is_empty()).then_some(setting.selected_persona_id),
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_system_default_persona(state: State<'_, AppState>, id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let value = set_system_default_persona_for_store(&mut db, &id)?;
    let _ = state.app.emit("app_setting::changed", &value);
    Ok(())
}

fn themes_dir(state: &AppState) -> Result<PathBuf> {
    let dir = state.app_data.join("themes");
    fs::create_dir_all(&dir).map_err(internal)?;
    Ok(dir)
}
fn safe_theme(dir: &Path, filename: &str) -> Result<PathBuf> {
    let name = Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| *n == filename && n.ends_with(".json"))
        .ok_or_else(|| validation("Invalid theme filename"))?;
    Ok(dir.join(name))
}

fn list_themes(dir: &Path) -> Result<Vec<CssThemeMeta>> {
    let mut out = vec![];
    for entry in fs::read_dir(dir).map_err(internal)? {
        let path = entry.map_err(internal)?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") || path.file_stem().and_then(|s| s.to_str()) == Some("typing") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let Ok(mut theme) = serde_json::from_str::<CssTheme>(&text) else { continue };
        theme.filename = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().into();
        out.push(CssThemeMeta {
            filename: theme.filename,
            name: theme.name,
            author: theme.author,
            version: theme.version,
            colors: theme.colors,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn load_theme_from(dir: &Path, filename: &str) -> Result<CssTheme> {
    let path = safe_theme(dir, filename)?;
    let text = fs::read_to_string(path).map_err(internal)?;
    let mut theme: CssTheme = serde_json::from_str(&text).map_err(internal)?;
    theme.filename = filename.into();
    Ok(theme)
}

fn save_theme_to(dir: &Path, filename: &str, mut content: CssTheme) -> Result<()> {
    let path = safe_theme(dir, filename)?;
    content.filename = filename.into();
    let text = serde_json::to_string_pretty(&content).map_err(internal)?;
    fs::write(path, text).map_err(internal)
}

fn delete_theme_from(dir: &Path, filename: &str) -> Result<()> {
    let path = safe_theme(dir, filename)?;
    fs::remove_file(path).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn get_theme_list(state: State<'_, AppState>) -> Result<Vec<CssThemeMeta>> {
    let dir = themes_dir(&state)?;
    list_themes(&dir)
}

#[tauri::command]
#[specta::specta]
pub fn load_theme(state: State<'_, AppState>, filename: String) -> Result<CssTheme> {
    load_theme_from(&themes_dir(&state)?, &filename)
}

#[tauri::command]
#[specta::specta]
pub fn save_theme(state: State<'_, AppState>, filename: String, content: CssTheme) -> Result<()> {
    save_theme_to(&themes_dir(&state)?, &filename, content)
}

#[tauri::command]
#[specta::specta]
pub fn delete_theme(state: State<'_, AppState>, filename: String) -> Result<()> {
    delete_theme_from(&themes_dir(&state)?, &filename)
}

#[tauri::command]
#[specta::specta]
pub async fn add_backgrounds(state: State<'_, AppState>, paths: Vec<String>, select: bool) -> Result<ThemeSetting> {
    let dir = state.app_data.join("backgrounds");
    let added = tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for path in paths.into_iter().take(50) {
            let copied = copy_media(&path, &dir, "")?;
            files::cleanup_dropped_path(Path::new(&path));
            out.push(copied);
        }
        Ok::<_, crate::error::AppErrorResponse>(out)
    })
    .await
    .map_err(internal)??;
    let mut theme = get_theme_setting(state.clone())?;
    if let Some(path) = added.last().filter(|_| select) {
        theme.background_image = Some(path.clone());
    }
    theme.backgrounds.extend(added);
    update_theme_setting(
        state,
        JsonPatch(json!({"backgrounds":theme.backgrounds,"backgroundImage":theme.background_image})),
    )
}

#[tauri::command]
#[specta::specta]
pub fn remove_background(state: State<'_, AppState>, path: String) -> Result<ThemeSetting> {
    let dir = state.app_data.join("backgrounds");
    let mut theme = get_theme_setting(state.clone())?;
    if !theme.backgrounds.contains(&path) {
        return Err(validation("Unknown background"));
    }
    theme.backgrounds.retain(|p| p != &path);
    if theme.background_image.as_ref() == Some(&path) {
        theme.background_image = None;
    }
    let updated = update_theme_setting(
        state,
        JsonPatch(json!({"backgrounds":theme.backgrounds,"backgroundImage":theme.background_image})),
    )?;
    if Path::new(&path).parent() == Some(&dir) {
        let _ = fs::remove_file(path);
    }
    Ok(updated)
}

#[tauri::command]
#[specta::specta]
pub fn get_theme_setting(state: State<'_, AppState>) -> Result<ThemeSetting> {
    let db = state.db.lock().map_err(internal)?;
    let root = settings_root(&db)?;
    Ok(setting_from_root(&root, "theme", default_theme_setting()))
}

#[tauri::command]
#[specta::specta]
pub fn update_theme_setting(state: State<'_, AppState>, patch: JsonPatch) -> Result<ThemeSetting> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut root = settings_root(&db)?;
    let mut current = serde_json::to_value(setting_from_root(&root, "theme", default_theme_setting())).map_err(internal)?;
    merge_object(&mut current, patch.0);
    let value: ThemeSetting = serde_json::from_value(current).map_err(|e| validation(format!("Invalid theme setting: {e}")))?;
    root["theme"] = serde_json::to_value(&value).map_err(internal)?;
    save_root(&mut db, &root)?;
    let _ = state.app.emit("theme_setting::changed", &value);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::generate::{assemble_request, GenerateRequest};
    use serde_json::json;
    use std::{fs, path::Path};
    use tempfile::tempdir;

    fn person(id: &str, kind: &str, card: Value, meta: Value) -> Person {
        Person {
            id: id.into(),
            kind: kind.into(),
            name: id.into(),
            card,
            meta,
        }
    }

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    fn page_ok<T>(result: Result<T>) -> T {
        result.unwrap_or_else(|error| panic!("page operation failed: {error:?}"))
    }

    #[test]
    fn deleting_a_person_in_a_story_hides_them_and_their_stories_and_keeps_events() -> TestResult {
        let root = tempdir().unwrap();
        let mut db = Store::in_memory().unwrap();
        db.upsert_person(&person("me", "persona", json!({}), json!({})))?;
        db.upsert_person(&person("char", "character", json!({}), json!({})))?;
        db.create_scene_story(
            &story::StoryInfo {
                pinned: false,
                id: "story".into(),
                title: "Story".into(),
                persona: Some("me".into()),
                people: vec!["char".into()],
                preset: None,
                profile: None,
            },
            "2026-12-01T12:00:00Z",
        )?;
        db.append(
            "story",
            story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "hello", &["me", "char"]).actor("char"),
        )?;
        let mut cast = person("cast-a", "cast", json!({}), json!({"host": "char"}));
        cast.name = "Cast".into();
        db.upsert_person(&cast)?;
        let dir = root.path().join("characters").join("char");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("avatar.png"), b"keep").unwrap();
        let events_before = db.line("story")?.len();
        delete_person_with_files(&mut db, root.path(), "char", "character").expect("사용자가 지우면 휴지통으로 간다");
        let listed = db.list_people()?.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert!(
            !listed.contains(&"char".to_string()) && !listed.contains(&"cast-a".to_string()),
            "목록에서 사라진다"
        );
        assert_eq!(db.list_stories()?.len(), 1, "기본 삭제는 기존 이야기를 유지하고 발신자 이름을 보존한다");
        assert!(db.person("char")?.is_some(), "사건이 가리키는 사람 줄은 남는다");
        assert_eq!(db.line("story")?.len(), events_before, "사건은 지우지 않는다");
        assert!(dir.join("avatar.png").exists(), "복원할 수 있게 휴지통 기간에는 파일은 둔다");
        delete_person_with_files(&mut db, root.path(), "me", "persona").expect("페르소나도 지워진다");
        assert!(!db.list_people()?.iter().any(|p| p.id == "me"));

        for (id, kind) in [("free-me", "persona"), ("free-char", "character")] {
            db.upsert_person(&person(id, kind, json!({}), json!({})))?;
            let dir = root.path().join("characters").join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("avatar.png"), b"remove").unwrap();
            let trashed = page_ok(delete_person_with_files(&mut db, root.path(), id, kind));
            assert!(dir.exists(), "휴지통에 있는 동안에는 파일이 유지된다");
            page_ok(purge_trash_with_files(&mut db, root.path(), &trashed.id));
            assert!(db.person(id)?.is_none());
            assert!(!dir.exists());
        }
        Ok(())
    }

    #[test]
    fn person_copies_preserve_cards_and_copy_avatar_bytes() -> TestResult {
        let root = tempdir().unwrap();
        let source_file = root.path().join("source.png");
        fs::write(&source_file, b"avatar-bytes").unwrap();
        let mut db = Store::in_memory().unwrap();
        let persona = person(
            "persona",
            "persona",
            json!({"description":"A card", "extra":"kept"}),
            json!({"avatar": source_file, "tags":["one"]}),
        );
        db.upsert_person(&persona)?;
        let character = page_ok(copy_person(&mut db, root.path(), "persona", "persona", "character"));
        assert_eq!(character.card, persona.card);
        assert_ne!(character.id, persona.id);
        let copied_avatar = Path::new(character.meta["avatar"].as_str().unwrap());
        assert_ne!(copied_avatar, source_file);
        assert_eq!(fs::read(copied_avatar).unwrap(), b"avatar-bytes");
        assert_eq!(db.person("persona")?.unwrap(), persona);

        let character_source = person(
            "character",
            "character",
            json!({"description":"Character card", "first_mes":"Hi"}),
            json!({"avatar": source_file}),
        );
        db.upsert_person(&character_source)?;
        let copied_persona = page_ok(copy_person(&mut db, root.path(), "character", "character", "persona"));
        assert_eq!(copied_persona.card, character_source.card);
        assert_ne!(copied_persona.meta["avatar"], character_source.meta["avatar"]);
        assert_eq!(fs::read(copied_persona.meta["avatar"].as_str().unwrap()).unwrap(), b"avatar-bytes");
        assert_eq!(db.person("character")?.unwrap(), character_source);
        Ok(())
    }

    #[test]
    fn story_creation_and_default_persona_reject_characters() -> TestResult {
        let mut db = Store::in_memory().unwrap();
        db.add_person("character", "character", "Character")?;
        db.add_person("persona", "persona", "Persona")?;
        assert!(crate::commands::create_story_for_store(&mut db, "bad".into(), "character".into(), vec![], None, None).is_err());
        assert!(db.list_stories()?.is_empty());
        assert!(set_system_default_persona_for_store(&mut db, "character").is_err());
        let story = crate::commands::create_story_for_store(&mut db, "good".into(), "persona".into(), vec!["character".into()], None, None)
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(story.persona.as_deref(), Some("persona"));
        let setting = page_ok(set_system_default_persona_for_store(&mut db, "persona"));
        assert_eq!(setting.selected_persona_id, "persona");
        Ok(())
    }

    #[test]
    fn shared_avatar_survives_replacement_until_its_last_reference_is_removed() -> TestResult {
        let root = tempdir()?;
        let source = root.path().join("new.PNG");
        fs::write(&source, b"image")?;
        let mut db = Store::in_memory()?;
        db.add_person("one", "character", "One")?;
        let set = |db: &mut Store, field: &str| {
            page_ok(set_person_image_for_store(
                db,
                root.path(),
                "one",
                "character",
                field,
                Some(source.to_string_lossy().into()),
            ))
        };
        let first = set(&mut db, "avatar");
        let avatar = Path::new(first.meta["avatar"].as_str().unwrap());
        assert!(avatar.file_name().unwrap().to_string_lossy().starts_with("character-"));
        db.upsert_person(&person("two", "character", json!({}), json!({"profileImages":[avatar]})))?;
        let second = set(&mut db, "avatar");
        let cover = set(&mut db, "cover");
        let cover = Path::new(cover.meta["cover"].as_str().unwrap());
        assert_eq!(cover.parent(), Some(root.path().join("characters/covers").as_path()));
        assert!(cover.file_name().unwrap().to_string_lossy().starts_with("cover-"));
        let t1 = page_ok(delete_person_with_files(&mut db, root.path(), "one", "character"));
        page_ok(purge_trash_with_files(&mut db, root.path(), &t1.id));
        assert!(!cover.exists());
        assert!(!Path::new(second.meta["avatar"].as_str().unwrap()).exists());
        assert!(avatar.is_file());
        let t2 = page_ok(delete_person_with_files(&mut db, root.path(), "two", "character"));
        page_ok(purge_trash_with_files(&mut db, root.path(), &t2.id));
        assert!(!avatar.exists());
        assert!(source.is_file());
        Ok(())
    }

    #[test]
    fn avatar_replacement_and_gallery_metadata_are_file_and_row_safe() -> TestResult {
        let root = tempdir().unwrap();
        let first = root.path().join("first.png");
        let second = root.path().join("second.png");
        fs::write(&first, b"first").unwrap();
        fs::write(&second, b"second").unwrap();
        let mut db = Store::in_memory().unwrap();
        db.add_person("char", "character", "Character")?;
        let first_person = page_ok(set_person_image_for_store(
            &mut db,
            root.path(),
            "char",
            "character",
            "avatar",
            Some(first.to_string_lossy().into()),
        ));
        let old_path = first_person.meta["avatar"].as_str().unwrap().to_owned();
        assert!(Path::new(&old_path).exists());
        let second_person = page_ok(set_person_image_for_store(
            &mut db,
            root.path(),
            "char",
            "character",
            "avatar",
            Some(second.to_string_lossy().into()),
        ));
        let new_path = second_person.meta["avatar"].as_str().unwrap();
        assert!(!Path::new(&old_path).exists());
        assert!(Path::new(new_path).starts_with(root.path().join("characters/avatars")));
        assert_eq!(fs::read(new_path).unwrap(), b"second");

        let gallery = root.path().join("images/gallery/item.png");
        fs::create_dir_all(gallery.parent().unwrap()).unwrap();
        fs::write(&gallery, b"gallery").unwrap();
        let gallery_path = gallery.to_string_lossy().into_owned();
        db.upsert_image_asset(&ImageAsset {
            path: gallery_path.clone(),
            name: None,
            tags: vec![],
            source: "upload".into(),
            created_at: 1,
        })?;
        page_ok(update_gallery_asset(
            &mut db,
            root.path(),
            &gallery_path,
            Some("Renamed".into()),
            Some(vec![" hero ".into(), "".into()]),
        ));
        let asset = db.image_asset(&gallery_path)?.unwrap();
        assert_eq!(asset.name.as_deref(), Some("Renamed"));
        assert_eq!(asset.tags, ["hero"]);
        page_ok(delete_gallery_images_for_store(&mut db, root.path(), std::slice::from_ref(&gallery_path)));
        assert!(!gallery.exists());
        assert!(db.image_asset(&gallery_path)?.is_none());
        Ok(())
    }

    #[test]
    fn linked_lorebook_is_keyword_triggered_and_edits_change_prompt_content() -> TestResult {
        let mut db = Store::in_memory().unwrap();
        db.add_person("me", "persona", "Me")?;
        db.upsert_person(&person("hero", "character", json!({"description":"Hero"}), json!({"worldInfoIds":["book"]})))?;
        db.create_scene_story(
            &story::StoryInfo {
                pinned: false,
                id: "story".into(),
                title: "Story".into(),
                persona: Some("me".into()),
                people: vec!["hero".into()],
                preset: None,
                profile: None,
            },
            "2026-12-01T12:00:00Z",
        )?;
        let book = LibraryItem {
            id: "book".into(),
            kind: "lorebook".into(),
            name: "Book".into(),
            data: json!({"name":"Book","description":null,"entries":[{"id":"entry","keys":["blue key"],"secondary_keys":[],"content":"Old secret","enabled":true,"priority":1,"constant":false,"comment":"","category":"","raw":{}}],"warnings":[],"raw":{}}),
            raw: json!({}),
            created_at: "2026-12-01T12:00:00Z".into(),
        };
        db.save_library_item(&book)?;
        let request = GenerateRequest {
            request_id: "preview".into(),
            story: "story".into(),
            channel: "scene".into(),
            speakers: vec!["hero".into()],
            viewer_persona: "me".into(),
            variant: None,
        };
        let no_match = assemble_request(&db, &request)?;
        assert!(!no_match.messages[0].content.contains("Old secret"));
        db.append(
            "story",
            story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "The blue key is here", &["me", "hero"]).actor("me"),
        )?;
        let all_text = |p: &crate::models::ai_service::PromptMessage| p.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        let matched = assemble_request(&db, &request)?;
        assert!(all_text(&matched).contains("Old secret"));
        assert!(!matched.messages[0].content.contains("Old secret"));
        let mut edited = db.list_library(Some("lorebook"))?.pop().unwrap();
        edited.data["entries"][0]["content"] = json!("New secret");
        db.update_library_item(&edited)?;
        let changed = assemble_request(&db, &request)?;
        assert!(all_text(&changed).contains("New secret"));
        assert!(!all_text(&changed).contains("Old secret"));
        Ok(())
    }

    #[test]
    fn themes_round_trip_list_delete_and_reject_traversal() -> TestResult {
        let dir = tempdir().unwrap();
        let theme = CssTheme {
            name: "Sunrise".into(),
            author: "Test".into(),
            ..CssTheme::default()
        };
        page_ok(save_theme_to(dir.path(), "sunrise.json", theme.clone()));
        assert_eq!(page_ok(load_theme_from(dir.path(), "sunrise.json")).name, "Sunrise");
        assert_eq!(page_ok(list_themes(dir.path()))[0].filename, "sunrise.json");
        assert!(save_theme_to(dir.path(), "../x.json", theme.clone()).is_err());
        assert!(load_theme_from(dir.path(), "../sunrise.json").is_err());
        page_ok(delete_theme_from(dir.path(), "sunrise.json"));
        assert!(page_ok(list_themes(dir.path())).is_empty());
        Ok(())
    }

    #[test]
    fn lint_patches_validate_modes_and_keep_other_settings() -> TestResult {
        let mut db = Store::in_memory()?;
        page_ok(update_app_setting_value(&mut db, json!({"aiCallLog":true})));
        let defaults = crate::service::lint::settings(&db)?;
        assert!(!defaults.enabled);
        page_ok(update_lint_value(&mut db, json!({"enabled":true,"unclosed":"off"})));
        let settings = page_ok(update_lint_value(&mut db, json!({"bannedWords":[" bad ","bad"," "],"banned":"fix"})));
        assert_eq!(settings.banned_words, ["bad"]);
        assert_eq!(settings.unclosed, crate::service::lint::LintMode::Off);
        assert!(update_lint_value(&mut db, json!({"reasoning":"invalid"})).is_err());
        assert!(crate::service::lint::settings(&db)?.enabled);
        assert_eq!(db.app_setting()?.unwrap()["app"]["aiCallLog"], true);
        Ok(())
    }

    #[test]
    fn app_setting_patch_merges_and_ignores_unknown_keys() -> TestResult {
        let mut db = Store::in_memory().unwrap();
        let value = page_ok(update_app_setting_value(
            &mut db,
            json!({"language":"ko", "sendOnEnter":false, "unknownKey":"ignored"}),
        ));
        assert_eq!(value.language, "ko");
        assert!(!value.send_on_enter);
        let stored = db.app_setting()?.unwrap();
        assert_eq!(stored["app"]["language"], "ko");
        assert!(stored["app"].get("unknownKey").is_none());
        Ok(())
    }
}
