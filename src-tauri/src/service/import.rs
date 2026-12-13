use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use story::{LibraryItem, Store};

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
}

fn card_avatar(root: &Path, bytes: &[u8]) -> Result<String, ImportError> {
    let image = image::load_from_memory(bytes)?;
    let id = uuid::Uuid::new_v4().to_string();
    Ok(super::images::save_webp(&super::images::avatars_dir(root), &id, &image)?)
}

pub fn import_file(store: &mut Store, app_data: &Path, file_name: &str, bytes: &[u8]) -> Result<Imported, ImportError> {
    let detected = tavern::detect(bytes)?;
    let hash = content_hash(bytes);
    let fallback = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported");
    match detected {
        tavern::Kind::Character => {
            let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
            if let Some(mut person) = store.person_by_hash(&hash)? {
                if png
                    && person.meta["avatar"].as_str().is_some_and(|path| {
                        let path = Path::new(path);
                        !path.is_file() || !path.starts_with(app_data.join("characters"))
                    })
                {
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
            let name = card.name.clone();
            let lorebook_id = if let Some(book) = &card.book {
                let book_data = serde_json::to_value(book).expect("lorebook serializes");
                Some(save_library(store, "lorebook", book.name.clone(), book_data, book.raw.clone())?.id)
            } else {
                None
            };
            let id = uuid::Uuid::new_v4().to_string();
            let avatar = png.then(|| card_avatar(app_data, bytes)).transpose()?;
            let meta = json!({ "contentHash": hash, "avatar": avatar, "lorebook": lorebook_id });
            store.save_person_card(&id, &name, &serde_json::to_value(card).expect("card serializes"), &meta)?;
            Ok(Imported {
                kind: "character".into(),
                id,
                name,
            })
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
}
