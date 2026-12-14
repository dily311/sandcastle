use std::{
    collections::HashMap,
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use story::{LibraryItem, Store};

const MAX_CHARX_CARD_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CHARX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_CHARX_ASSETS: usize = 500;
const CHARX_IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub kind: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("unsupported SillyTavern file: {0}")]
    Tavern(#[from] tavern::Error),
    #[error("database error: {0}")]
    Store(#[from] story::Error),
    #[error("avatar file error: {0}")]
    Image(#[from] image::ImageError),
    #[error("invalid charx archive: {0}")]
    Charx(String),
    #[error("internal error: {0}")]
    Internal(String),
}

struct CharxAssetMeta {
    asset_type: String,
    name: String,
}

struct CharxImageAsset {
    stem: String,
    folder: String,
    bytes: Vec<u8>,
}

struct ParsedCharx {
    card: tavern::Card,
    icon_bytes: Option<Vec<u8>>,
    assets: Vec<CharxImageAsset>,
}

fn is_charx(file_name: &str, bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || file_name.to_ascii_lowercase().ends_with(".charx")
}

fn normalize_zip_path(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .strip_prefix("embeded://")
        .or_else(|| raw.trim().strip_prefix("embedded://"))
        .unwrap_or(raw.trim());
    trimmed.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase()
}

fn is_charx_image_name(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    if base.is_empty() || base.starts_with('.') {
        return false;
    }
    let ext = base.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    CHARX_IMAGE_EXTS.contains(&ext.as_str())
}

fn read_zip_entry_capped<R: Read>(entry: &mut R, limit: u64) -> Result<Vec<u8>, ImportError> {
    let mut buf = Vec::new();
    entry
        .take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| ImportError::Charx(format!("failed to read archive entry: {e}")))?;
    if buf.len() as u64 > limit {
        return Err(ImportError::Charx(format!("archive entry exceeds {limit} bytes")));
    }
    Ok(buf)
}

fn parse_charx(bytes: &[u8]) -> Result<ParsedCharx, ImportError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ImportError::Charx(format!("not a valid ZIP/charx archive: {e}")))?;

    // Locate card.json (prefer root `card.json`, fallback to single-folder `*/card.json`).
    let mut card_index: Option<usize> = None;
    for i in 0..archive.len() {
        let Some(name) = archive.name_for_index(i) else {
            continue;
        };
        let norm = normalize_zip_path(name);
        if norm.starts_with("__macosx/") {
            continue;
        }
        if norm == "card.json" {
            card_index = Some(i);
            break;
        }
        if card_index.is_none() && norm.ends_with("/card.json") && norm.matches('/').count() == 1 {
            card_index = Some(i);
        }
    }
    let card_idx = card_index.ok_or_else(|| ImportError::Charx("card.json not found in charx archive".into()))?;
    let card_bytes = {
        let mut entry = archive
            .by_index(card_idx)
            .map_err(|e| ImportError::Charx(format!("cannot open card.json: {e}")))?;
        read_zip_entry_capped(&mut entry, MAX_CHARX_CARD_BYTES)?
    };
    let card = tavern::parse_card(&card_bytes)?;

    // Build declared asset metadata lookup and locate preferred icon path from CCv3 `data.assets`.
    let mut meta_by_path: HashMap<String, CharxAssetMeta> = HashMap::new();
    let mut main_icon_path: Option<String> = None;
    let mut fallback_icon_path: Option<String> = None;
    if let Some(items) = card.raw["data"]["assets"].as_array() {
        for item in items {
            let Some(uri) = item["uri"].as_str() else {
                continue;
            };
            if !(uri.starts_with("embeded://") || uri.starts_with("embedded://")) {
                continue;
            }
            let norm = normalize_zip_path(uri);
            let asset_type = item["type"].as_str().unwrap_or_default().trim().to_ascii_lowercase();
            let name = item["name"].as_str().unwrap_or_default().trim().to_owned();
            if asset_type == "icon" {
                if name.eq_ignore_ascii_case("main") && main_icon_path.is_none() {
                    main_icon_path = Some(norm.clone());
                } else if fallback_icon_path.is_none() {
                    fallback_icon_path = Some(norm.clone());
                }
            }
            meta_by_path.insert(norm, CharxAssetMeta { asset_type, name });
        }
    }
    let declared_icon = main_icon_path.or(fallback_icon_path);

    let mut icon_bytes: Option<Vec<u8>> = None;
    let mut chosen_icon_norm: Option<String> = None;
    let mut candidate_images: Vec<(usize, String)> = Vec::new();

    for i in 0..archive.len() {
        let Some(name) = archive.name_for_index(i) else {
            continue;
        };
        if name.ends_with('/') {
            continue;
        }
        let norm = normalize_zip_path(name);
        if norm.starts_with("__macosx/") || norm.starts_with("x_meta/") || norm == "card.json" {
            continue;
        }
        if !is_charx_image_name(&norm) {
            continue;
        }
        if declared_icon.as_deref() == Some(norm.as_str()) {
            let mut entry = archive.by_index(i).map_err(|e| ImportError::Charx(format!("cannot open icon asset: {e}")))?;
            if entry.size() <= MAX_CHARX_IMAGE_BYTES {
                icon_bytes = Some(read_zip_entry_capped(&mut entry, MAX_CHARX_IMAGE_BYTES)?);
                chosen_icon_norm = Some(norm);
                continue;
            }
        }
        candidate_images.push((i, norm));
    }

    // Fallback icon lookup: first image under `assets/icon/` if none was declared or found.
    if icon_bytes.is_none() {
        if let Some(pos) = candidate_images
            .iter()
            .position(|(_, norm)| norm.starts_with("assets/icon/") || norm.contains("/assets/icon/"))
        {
            let (idx, norm) = candidate_images.remove(pos);
            if let Ok(mut entry) = archive.by_index(idx) {
                if entry.size() <= MAX_CHARX_IMAGE_BYTES {
                    if let Ok(buf) = read_zip_entry_capped(&mut entry, MAX_CHARX_IMAGE_BYTES) {
                        icon_bytes = Some(buf);
                        chosen_icon_norm = Some(norm);
                    }
                }
            }
        }
    }

    // Extract remaining embedded image assets (capped at MAX_CHARX_ASSETS).
    let mut assets = Vec::new();
    for (idx, norm) in candidate_images.into_iter().take(MAX_CHARX_ASSETS) {
        if chosen_icon_norm.as_deref() == Some(norm.as_str()) {
            continue;
        }
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        if entry.size() > MAX_CHARX_IMAGE_BYTES {
            continue;
        }
        let Ok(buf) = read_zip_entry_capped(&mut entry, MAX_CHARX_IMAGE_BYTES) else {
            continue;
        };
        let declared = meta_by_path.get(&norm);
        let stem = declared
            .map(|m| m.name.as_str())
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| Path::new(&norm).file_stem().and_then(|s| s.to_str()).unwrap_or("asset").to_owned());
        let folder = declared
            .map(|m| match m.asset_type.as_str() {
                "background" => "background".to_owned(),
                _ => String::new(),
            })
            .unwrap_or_default();
        assets.push(CharxImageAsset { stem, folder, bytes: buf });
    }

    Ok(ParsedCharx { card, icon_bytes, assets })
}

fn card_avatar(root: &Path, bytes: &[u8]) -> Result<String, ImportError> {
    let image = image::load_from_memory(bytes)?;
    let id = uuid::Uuid::new_v4().to_string();
    Ok(super::images::save_webp(&super::images::avatars_dir(root), &id, &image)?)
}

fn encode_charx_assets(app_data: &Path, character_id: &str, assets: Vec<CharxImageAsset>) -> Vec<crate::page_commands::EncodedCharacterImage> {
    let Ok(dir) = crate::page_commands::character_images_dir(app_data, character_id) else {
        return Vec::new();
    };
    let mut encoded = Vec::with_capacity(assets.len());
    for asset in assets {
        let synthetic_name = format!("{}.png", asset.stem);
        if let Ok(item) = crate::page_commands::encode_character_image_bytes(&dir, &asset.bytes, &synthetic_name, asset.folder) {
            encoded.push(item);
        }
    }
    encoded
}

fn needs_avatar_restore(person: &story::Person, app_data: &Path) -> bool {
    person.meta["avatar"].as_str().is_some_and(|path| {
        let path = Path::new(path);
        !path.is_file() || !path.starts_with(app_data.join("characters"))
    })
}

fn commit_character_card(
    store: &mut Store,
    id: String,
    card: tavern::Card,
    hash: String,
    avatar: Option<String>,
    encoded_assets: Vec<crate::page_commands::EncodedCharacterImage>,
) -> Result<Imported, ImportError> {
    let name = card.name.clone();
    let lorebook_id = if let Some(book) = &card.book {
        let book_data = serde_json::to_value(book).expect("lorebook serializes");
        Some(save_library(store, "lorebook", book.name.clone(), book_data, book.raw.clone())?.id)
    } else {
        None
    };
    let meta = json!({ "contentHash": hash, "avatar": avatar, "lorebook": lorebook_id });
    store.save_person_card(&id, &name, &serde_json::to_value(card).expect("card serializes"), &meta)?;
    if !encoded_assets.is_empty() {
        crate::page_commands::commit_character_image_chunk(store, &id, encoded_assets).map_err(|e| ImportError::Internal(e.message))?;
    }
    Ok(Imported {
        kind: "character".into(),
        id,
        name,
    })
}

/// Imports a card/preset/lorebook/regex/quick-reply/charx file while keeping all CPU/disk work
/// (ZIP parsing, JSON decoding, WebP avatar & asset encoding) outside `db.lock()`.
pub fn import_file_detached(db: &Arc<Mutex<Store>>, app_data: &Path, file_name: &str, bytes: &[u8]) -> Result<Imported, ImportError> {
    let hash = content_hash(bytes);
    let fallback = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported");

    if is_charx(file_name, bytes) {
        let existing = {
            let store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            store.person_by_hash(&hash)?
        };
        if let Some(mut person) = existing {
            if needs_avatar_restore(&person, app_data) {
                let parsed = parse_charx(bytes)?;
                if let Some(icon) = parsed.icon_bytes.as_deref() {
                    let restored = card_avatar(app_data, icon)?;
                    let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
                    person.meta["avatar"] = json!(restored);
                    store.upsert_person(&person)?;
                }
            }
            return Ok(Imported {
                kind: "character".into(),
                id: person.id,
                name: person.name,
            });
        }
        let parsed = parse_charx(bytes)?;
        let id = uuid::Uuid::new_v4().to_string();
        let avatar = parsed.icon_bytes.as_deref().map(|b| card_avatar(app_data, b)).transpose()?;
        let encoded_assets = encode_charx_assets(app_data, &id, parsed.assets);
        let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
        return commit_character_card(&mut store, id, parsed.card, hash, avatar, encoded_assets);
    }

    let detected = tavern::detect(bytes)?;
    match detected {
        tavern::Kind::Character => {
            let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
            let existing = {
                let store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
                store.person_by_hash(&hash)?
            };
            if let Some(mut person) = existing {
                if png && needs_avatar_restore(&person, app_data) {
                    let restored = card_avatar(app_data, bytes)?;
                    let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
                    person.meta["avatar"] = json!(restored);
                    store.upsert_person(&person)?;
                }
                return Ok(Imported {
                    kind: "character".into(),
                    id: person.id,
                    name: person.name,
                });
            }
            let card = tavern::parse_card(bytes)?;
            let id = uuid::Uuid::new_v4().to_string();
            let avatar = png.then(|| card_avatar(app_data, bytes)).transpose()?;
            let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            commit_character_card(&mut store, id, card, hash, avatar, Vec::new())
        }
        tavern::Kind::Preset => {
            let mut parsed = tavern::parse_preset(bytes, fallback)?;
            let name = parsed.name.clone();
            let raw = parsed.sanitized_raw();
            parsed.raw = raw.clone();
            let data = serde_json::to_value(&parsed).expect("preset serializes");
            let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            save_library(&mut store, "preset", name, data, raw)
        }
        tavern::Kind::WorldInfo => {
            let parsed = tavern::parse_lorebook(bytes, fallback)?;
            let (name, data, raw) = (
                parsed.name.clone(),
                serde_json::to_value(&parsed).expect("lorebook serializes"),
                parsed.raw.clone(),
            );
            let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            save_library(&mut store, "lorebook", name, data, raw)
        }
        tavern::Kind::Regex => {
            let parsed = tavern::parse_regex_scripts(bytes)?;
            let raw = parsed.raw.clone();
            let name = fallback.to_owned();
            let data = serde_json::to_value(parsed).expect("regex scripts serialize");
            let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            save_library(&mut store, "regex", name, data, raw)
        }
        tavern::Kind::QuickReply => {
            let parsed = tavern::parse_quick_replies(bytes, fallback)?;
            let raw = parsed.raw.clone();
            let name = parsed.sets.first().map(|set| set.name.clone()).unwrap_or_else(|| fallback.to_owned());
            let data = serde_json::to_value(parsed).expect("quick replies serialize");
            let mut store = db.lock().map_err(|e| ImportError::Internal(e.to_string()))?;
            save_library(&mut store, "quick_reply", name, data, raw)
        }
    }
}

pub fn import_file(store: &mut Store, app_data: &Path, file_name: &str, bytes: &[u8]) -> Result<Imported, ImportError> {
    let hash = content_hash(bytes);
    let fallback = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported");

    if is_charx(file_name, bytes) {
        if let Some(mut person) = store.person_by_hash(&hash)? {
            if needs_avatar_restore(&person, app_data) {
                let parsed = parse_charx(bytes)?;
                if let Some(icon) = parsed.icon_bytes.as_deref() {
                    person.meta["avatar"] = json!(card_avatar(app_data, icon)?);
                    store.upsert_person(&person)?;
                }
            }
            return Ok(Imported {
                kind: "character".into(),
                id: person.id,
                name: person.name,
            });
        }
        let parsed = parse_charx(bytes)?;
        let id = uuid::Uuid::new_v4().to_string();
        let avatar = parsed.icon_bytes.as_deref().map(|b| card_avatar(app_data, b)).transpose()?;
        let encoded_assets = encode_charx_assets(app_data, &id, parsed.assets);
        return commit_character_card(store, id, parsed.card, hash, avatar, encoded_assets);
    }

    let detected = tavern::detect(bytes)?;
    match detected {
        tavern::Kind::Character => {
            let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
            if let Some(mut person) = store.person_by_hash(&hash)? {
                if png && needs_avatar_restore(&person, app_data) {
                    person.meta["avatar"] = json!(card_avatar(app_data, bytes)?);
                    store.upsert_person(&person)?;
                }
                return Ok(Imported {
                    kind: "character".into(),
                    id: person.id,
                    name: person.name,
                });
            }
            let card = tavern::parse_card(bytes)?;
            let id = uuid::Uuid::new_v4().to_string();
            let avatar = png.then(|| card_avatar(app_data, bytes)).transpose()?;
            commit_character_card(store, id, card, hash, avatar, Vec::new())
        }
        tavern::Kind::Preset => {
            let mut parsed = tavern::parse_preset(bytes, fallback)?;
            let name = parsed.name.clone();
            let raw = parsed.sanitized_raw();
            parsed.raw = raw.clone();
            let data = serde_json::to_value(&parsed).expect("preset serializes");
            save_library(store, "preset", name, data, raw)
        }
        tavern::Kind::WorldInfo => {
            let parsed = tavern::parse_lorebook(bytes, fallback)?;
            let (name, data, raw) = (
                parsed.name.clone(),
                serde_json::to_value(&parsed).expect("lorebook serializes"),
                parsed.raw.clone(),
            );
            save_library(store, "lorebook", name, data, raw)
        }
        tavern::Kind::Regex => {
            let parsed = tavern::parse_regex_scripts(bytes)?;
            let raw = parsed.raw.clone();
            let name = fallback.to_owned();
            save_library(store, "regex", name, serde_json::to_value(parsed).expect("regex scripts serialize"), raw)
        }
        tavern::Kind::QuickReply => {
            let parsed = tavern::parse_quick_replies(bytes, fallback)?;
            let raw = parsed.raw.clone();
            let name = parsed.sets.first().map(|set| set.name.clone()).unwrap_or_else(|| fallback.to_owned());
            save_library(store, "quick_reply", name, serde_json::to_value(parsed).expect("quick replies serialize"), raw)
        }
    }
}

fn save_library(store: &mut Store, kind: &str, name: String, data: Value, raw: Value) -> Result<Imported, ImportError> {
    if let Some(existing) = store.library_item_by_raw(kind, &raw)? {
        return Ok(Imported {
            kind: kind.into(),
            id: existing.id,
            name: existing.name,
        });
    }
    let id = uuid::Uuid::new_v4().to_string();
    let mut data = data;
    if kind == "lorebook" {
        if let Some(entries) = data["entries"].as_array_mut() {
            for entry in entries {
                entry["id"] = json!(uuid::Uuid::new_v4().to_string());
            }
        }
    }
    store.save_library_item(&LibraryItem {
        id: id.clone(),
        kind: kind.into(),
        name: name.clone(),
        data,
        raw,
        created_at: chrono::Utc::now().to_rfc3339(),
    })?;
    Ok(Imported { kind: kind.into(), id, name })
}

fn content_hash(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    mod fixtures {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/tavern/tests/fixtures/mod.rs"));
    }

    fn store() -> Store {
        Store::in_memory().unwrap()
    }

    #[test]
    fn imported_card_and_editor_share_the_same_greetings() {
        let mut db = store();
        let root = tempfile::tempdir().unwrap();
        let mut card = fixtures::card_json();
        card["data"]["first_mes"] = json!("{{Char}} meets {{user}}");
        card["data"]["alternate_greetings"] = json!(["<BOT> meets <USER> again"]);
        card["data"]["mes_example"] = json!("{{char}} waves");
        let imported = import_file(&mut db, root.path(), "card.json", &serde_json::to_vec(&card).unwrap()).unwrap();
        db.add_person("me", "persona", "Alice").unwrap();
        let editor = crate::page_commands::character_from(&db, db.person(&imported.id).unwrap().unwrap()).unwrap();
        assert_eq!(editor.first_message.as_deref(), Some("{{Char}} meets {{user}}"));
        assert_eq!(editor.alternate_first_message, ["<BOT> meets <USER> again"]);
        assert_eq!(editor.example_dialogue.as_deref(), Some("{{char}} waves"));
        let info = crate::commands::create_story_for_store(&mut db, "Test".into(), "me".into(), vec![imported.id], None, None).unwrap();
        let first = crate::commands::SceneEvent::from(db.story_events(&info.id, "me").unwrap().remove(0));
        assert_eq!(first.body, "Seraphina meets Alice");
        assert_eq!((first.candidate_count, first.chosen_index), (2, 0));
        db.choose_candidate(&info.id, 1, 1).unwrap();
        assert_eq!(db.story_events(&info.id, "me").unwrap()[0].body, "Seraphina meets Alice again");
    }

    #[test]
    fn imports_png_card_and_links_embedded_lorebook() {
        let mut db = store();
        let dir = tempfile::tempdir().unwrap();
        let card = fixtures::card_png();
        let imported = import_file(&mut db, dir.path(), "seraphina.png", &card).unwrap();
        assert_eq!((imported.kind.as_str(), imported.name.as_str()), ("character", "Seraphina"));

        let person = db.list_people().unwrap().remove(0);

        assert_eq!(person.kind, "character");
        let character = crate::page_commands::character_from(&db, person.clone()).unwrap();
        let path = Path::new(character.avatar.as_deref().unwrap());
        let config: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let protocol = &config["app"]["security"]["assetProtocol"];
        assert_eq!(protocol["enable"], true);
        assert!(protocol["scope"].as_array().unwrap().contains(&json!("$APPDATA/**/*")));
        assert!(path.is_file());
        assert!(path.canonicalize().unwrap().starts_with(dir.path().canonicalize().unwrap()));
        assert_eq!(path.parent().unwrap(), dir.path().join("characters/avatars"));
        assert_eq!(image::ImageFormat::from_path(path).unwrap(), image::ImageFormat::WebP);
        assert_eq!(image::open(path).unwrap().width(), 1);

        assert_eq!(person.meta["lorebook"].as_str().unwrap(), db.list_library(Some("lorebook")).unwrap()[0].id);
        assert_eq!(import_file(&mut db, dir.path(), "again.png", &card).unwrap().id, imported.id);
        let other = serde_json::to_vec(&fixtures::v2_card()).unwrap();
        let other_import = import_file(&mut db, dir.path(), "aria.json", &other).unwrap();
        assert_eq!(other_import.name, "Aria");
        assert_ne!(other_import.id, imported.id);
    }

    #[test]
    fn explicit_reimport_restores_a_missing_avatar_without_duplicating_the_card() {
        let mut db = store();
        let root = tempfile::tempdir().unwrap();
        let bytes = fixtures::card_png();
        let imported = import_file(&mut db, root.path(), "card.png", &bytes).unwrap();
        let person = db.person(&imported.id).unwrap().unwrap();
        std::fs::remove_file(person.meta["avatar"].as_str().unwrap()).unwrap();
        let reimported = import_file(&mut db, root.path(), "card.png", &bytes).unwrap();
        assert_eq!(reimported.id, imported.id);
        let person = db.person(&imported.id).unwrap().unwrap();
        assert!(Path::new(person.meta["avatar"].as_str().unwrap()).is_file());
        assert_eq!(db.list_people().unwrap().len(), 1);
    }

    #[test]
    fn imports_preset_with_credentials_removed() {
        let mut db = store();
        let bytes = fixtures::preset_json().to_string().into_bytes();
        let imported = import_file(&mut db, Path::new("."), "default.json", &bytes).unwrap();
        assert_eq!(imported.kind, "preset");
        let item = db.list_library(Some("preset")).unwrap().remove(0);
        assert!(item.raw.get("proxy_password").is_none());
        assert_eq!(item.raw["temperature"], 1);
    }

    #[test]
    fn imports_lorebook_regex_and_quick_replies() {
        let mut db = store();
        let dir = tempfile::tempdir().unwrap();
        for (name, json, expected) in [
            ("book.json", json!({"name":"Book", "entries":[{"keys":["key"],"content":"text"}]}), "lorebook"),
            ("regex.json", json!([{"scriptName":"hide", "findRegex":"/x/", "placement":[2]}]), "regex"),
            (
                "replies.json",
                json!({"name":"Hello", "qrList":[{"label":"Hi", "message":"hello"}]}),
                "quick_reply",
            ),
        ] {
            let result = import_file(&mut db, dir.path(), name, json.to_string().as_bytes()).unwrap();
            assert_eq!(result.kind, expected);
        }
        assert_eq!(db.list_library(None).unwrap().len(), 3);
    }

    #[test]
    fn changed_import_creates_new_row_and_unknown_file_errors() {
        let mut db = store();
        let dir = tempfile::tempdir().unwrap();
        let one = br#"{"name":"Set","qrList":[{"label":"A","message":"a"}]}"#;
        let two = br#"{"name":"Set","qrList":[{"label":"B","message":"b"}]}"#;
        let a = import_file(&mut db, dir.path(), "set.json", one).unwrap();
        let duplicate = import_file(&mut db, dir.path(), "set.json", one).unwrap();
        let changed = import_file(&mut db, dir.path(), "set.json", two).unwrap();
        assert_eq!(a.id, duplicate.id);
        assert_ne!(a.id, changed.id);
        assert!(import_file(&mut db, dir.path(), "unknown.bin", b"not json").is_err());
    }

    #[test]
    fn imports_charx_v3_card_with_icon_assets_and_lorebook() {
        use std::io::Write as _;

        let db = Arc::new(Mutex::new(store()));
        let dir = tempfile::tempdir().unwrap();

        // Build 1x1 and 2x2 PNG payloads in memory.
        let mut icon_png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255])))
            .write_to(&mut Cursor::new(&mut icon_png), image::ImageFormat::Png)
            .unwrap();
        let mut emotion_png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255])))
            .write_to(&mut Cursor::new(&mut emotion_png), image::ImageFormat::Png)
            .unwrap();

        let mut card = fixtures::card_json();
        card["data"]["assets"] = json!([
            { "type": "icon", "uri": "embeded://assets/icon/images/main.png", "name": "main", "ext": "png" },
            { "type": "emotion", "uri": "embeded://assets/other/images/001.png", "name": "happy", "ext": "png" }
        ]);

        let mut zip_bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(Cursor::new(&mut zip_bytes));
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("card.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&card).unwrap()).unwrap();
            zip.start_file("assets/icon/images/main.png", opts).unwrap();
            zip.write_all(&icon_png).unwrap();
            zip.start_file("assets/other/images/001.png", opts).unwrap();
            zip.write_all(&emotion_png).unwrap();
            zip.finish().unwrap();
        }

        let imported = import_file_detached(&db, dir.path(), "seraphina.charx", &zip_bytes).unwrap();
        assert_eq!((imported.kind.as_str(), imported.name.as_str()), ("character", "Seraphina"));

        let person = db.lock().unwrap().person(&imported.id).unwrap().unwrap();
        let avatar_path = Path::new(person.meta["avatar"].as_str().unwrap());
        assert!(avatar_path.is_file());
        assert_eq!(image::ImageFormat::from_path(avatar_path).unwrap(), image::ImageFormat::WebP);
        assert_eq!(
            person.meta["lorebook"].as_str().unwrap(),
            db.lock().unwrap().list_library(Some("lorebook")).unwrap()[0].id
        );

        let assets = person.meta["characterImages"].as_array().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0]["key"].as_str().unwrap(), "happy");
        assert!(Path::new(assets[0]["path"].as_str().unwrap()).is_file());
        assert!(Path::new(assets[0]["thumbnailPath"].as_str().unwrap()).is_file());

        // Re-importing after avatar deletion restores avatar without duplicating person.
        std::fs::remove_file(avatar_path).unwrap();
        let reimported = import_file_detached(&db, dir.path(), "seraphina.charx", &zip_bytes).unwrap();
        assert_eq!(reimported.id, imported.id);
        let refreshed = db.lock().unwrap().person(&imported.id).unwrap().unwrap();
        assert!(Path::new(refreshed.meta["avatar"].as_str().unwrap()).is_file());
        assert_eq!(db.lock().unwrap().list_people().unwrap().len(), 1);
    }
}
