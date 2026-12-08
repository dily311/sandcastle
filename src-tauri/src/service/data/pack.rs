//! 캐릭터 팩 (.scpack): 고른 캐릭터와 그 채팅을 통째로 옮기기
//!
//! ```text
//! manifest.json          형식/버전/개수
//! data.json              캐릭터(+이미지 목록, 정규식), 로어북(+항목), 대화(+메시지)
//! files/avatars/<캐릭터id>.<확장자>
//! files/images/<캐릭터id>/<이미지id>.webp
//! files/cast/<출연진id>/avatar.<확장자>, files/cast/<출연진id>/<그림id>.webp   다인봇 출연진 (M46)
//! ```
//!
//! 가져올 때는 모든 id를 새로 발급해서 기존 데이터와 섞여도 덮어쓰지 않는다(병합).
//! 대화의 페르소나가 이 앱에 없으면 기본 페르소나로 붙인다.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    db::{self, conn::DbPool},
    error::{AppError, ErrorCode, Result},
    models::{
        character_image::CharacterImageRow,
        conversation::{CharacterInput, ConversationInput, MessageInput, WorldInfoBookInput, WorldInfoEntryInput},
        quick_reply::{QuickReplySet, QuickReplySetInput},
        regex::{RegexScope, RegexScript, RegexScriptInput},
    },
    service::{
        chat::chat_images::{remove_character_dir, store_image_file},
        import::sillytavern::ImportConflictMode,
    },
};

use super::archive::{extract_file, open_archive, read_json, safe_relative, write_file, write_json, zip_err};

pub const PACK_FORMAT: &str = "sandcastle-pack";
pub const PACK_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PackManifest {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    pub created_at: i64,
    pub character_count: usize,
    pub conversation_count: usize,
    pub message_count: usize,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackData {
    characters: Vec<PackCharacter>,
    world_info_books: Vec<PackBook>,
    conversations: Vec<PackConversation>,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackCharacter {
    /// Character JSON 그대로 (id 포함)
    character: Value,
    avatar_file: Option<String>,
    /// 캐릭터 페이지 다중 프로필 이미지 (5-Q-2, 예전 팩에는 없음)
    #[serde(default)]
    profile_image_files: Vec<String>,
    images: Vec<PackImage>,
    regex: Vec<RegexScript>,
    #[serde(default)]
    quick_replies: Vec<QuickReplySet>,
    /// 다인봇 스위치와 출연진 (M46)
    #[serde(default)]
    multi_char_enabled: bool,
    #[serde(default)]
    cast: Vec<PackCast>,
}

/// 다인봇 출연진 (M46). id는 팩 안에서 대화방이 끈 출연진을 가리킬 때만 쓴다
#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackCast {
    id: String,
    name: String,
    description: String,
    avatar_file: Option<String>,
    avatar_fit: Option<String>,
    color: Option<String>,
    status: String,
    always_active: bool,
    keys: Vec<String>,
    enabled: bool,
    sort_order: i64,
    images: Vec<PackCastImage>,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackCastImage {
    emotion: String,
    sort_order: i64,
    file: String,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackImage {
    key: String,
    enabled: bool,
    sort_order: i64,
    file: String,
    /// 판 폴더 (예전 팩에는 없음 = 공통)
    #[serde(default)]
    folder: String,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackBook {
    id: String,
    name: String,
    description: Option<String>,
    entries: Vec<PackEntry>,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackEntry {
    keys: Vec<String>,
    secondary_keys: Vec<String>,
    content: String,
    enabled: bool,
    priority: i64,
    constant: bool,
    /// 제목·분류 (예전 팩에는 없음)
    #[serde(default)]
    comment: String,
    #[serde(default)]
    category: String,
}

#[derive(Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
struct PackConversation {
    /// Conversation JSON 그대로
    conversation: Value,
    /// Message JSON 목록 (createdAt 포함)
    messages: Vec<Value>,
    /// 다인봇 스위치 덮어쓰기·대화방 출연진·대화방에서 끈 캐릭터 출연진(팩 안 id) (M46)
    #[serde(default)]
    multi_char_enabled: Option<bool>,
    #[serde(default)]
    cast: Vec<PackCast>,
    #[serde(default)]
    cast_off: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PackExportSummary {
    pub path: String,
    pub bytes: u64,
    pub character_count: usize,
    pub conversation_count: usize,
    pub message_count: usize,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCharacterRef {
    pub old_id: String,
    pub new_id: String,
    pub name: String,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PackImportSummary {
    pub characters: Vec<ImportedCharacterRef>,
    pub conversation_count: usize,
    pub message_count: usize,
    pub warnings: Vec<String>,
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "png".into())
}

// =======================================
// 내보내기
// =======================================

/// 캐릭터들과 그 대화를 팩으로 내보낸다.
/// `conversation_ids`가 있으면 그 대화만 (고른 캐릭터의 대화여야 함), 없으면 고른 캐릭터의 모든 대화.
pub async fn export_pack(
    db: &DbPool,
    app_data_dir: &Path,
    character_ids: &[String],
    conversation_ids: Option<&[String]>,
    out: &Path,
) -> Result<PackExportSummary> {
    if character_ids.is_empty() {
        return Err(AppError::validation("내보낼 캐릭터를 골라 주세요", None));
    }
    // (zip 이름, 원본 파일)
    let mut files: Vec<(String, PathBuf)> = vec![];
    let mut characters = vec![];
    let mut book_ids: Vec<String> = vec![];
    let all_qr_sets = db::quick_reply::get_all_quick_reply_sets(db).await.unwrap_or_default();

    for cid in character_ids {
        let character = db::conversation::get_character(db, cid)
            .await
            .map_err(|_| AppError::not_found(format!("캐릭터를 찾을 수 없습니다: {cid}")))?;
        for b in &character.world_info_ids {
            if !book_ids.contains(b) {
                book_ids.push(b.clone());
            }
        }
        let avatar_file = character.avatar.as_deref().map(PathBuf::from).filter(|p| p.is_file()).map(|p| {
            let name = format!("files/avatars/{cid}.{}", ext_of(&p));
            files.push((name.clone(), p));
            name
        });
        let profile_image_files: Vec<String> = character
            .profile_images
            .iter()
            .enumerate()
            .filter_map(|(idx, raw)| {
                let p = PathBuf::from(raw);
                p.is_file().then(|| {
                    let name = format!("files/photos/{cid}/{idx}.{}", ext_of(&p));
                    files.push((name.clone(), p));
                    name
                })
            })
            .collect();
        let images = db::character_image::get_character_images(db, cid, false)
            .await?
            .into_iter()
            .filter_map(|r| {
                let src = app_data_dir.join(&r.file_path);
                src.is_file().then(|| {
                    let name = format!("files/images/{cid}/{}.webp", r.id);
                    files.push((name.clone(), src));
                    PackImage {
                        key: r.key,
                        enabled: r.enabled,
                        sort_order: r.sort_order,
                        file: name,
                        folder: r.folder.clone(),
                    }
                })
            })
            .collect();
        let regex = db::regex::get_regex_scripts_for(db, Some(cid), None)
            .await?
            .into_iter()
            .filter(|s| s.scope == RegexScope::Character)
            .collect();
        let quick_replies = all_qr_sets
            .iter()
            .filter(|s| s.scope == "character" && s.scope_id.as_deref() == Some(cid.as_str()))
            .cloned()
            .collect();
        // 변수 정의 (5-F-4-3)는 캐릭터 칸이 아니라 따로 읽어 캐릭터 JSON에 싣는다 (예전 팩에는 없음)
        let mut character_json = serde_json::to_value(&character)?;
        let var_defs = db::conversation::get_character_var_defs(db, cid).await.unwrap_or_default();
        if !var_defs.is_empty() {
            character_json["varDefs"] = serde_json::to_value(&var_defs)?;
        }
        if let Some(t) = db::conversation::get_character_status_template(db, cid).await.ok().flatten() {
            character_json["statusTemplate"] = serde_json::Value::String(t);
        }
        let multi_char_enabled = db::cast::multi_char_flags(db, "", cid).await?.0;
        let cast = export_cast(db, app_data_dir, db::cast::list_character_cast(db, cid).await?, &mut files).await?;
        characters.push(PackCharacter {
            character: character_json,
            avatar_file,
            profile_image_files,
            images,
            regex,
            quick_replies,
            multi_char_enabled,
            cast,
        });
    }

    let mut books = vec![];
    for id in &book_ids {
        let Ok(book) = db::conversation::get_worldinfo_book(db, id).await else {
            continue;
        };
        let entries = db::conversation::get_all_worldinfo_entries(db, id)
            .await?
            .into_iter()
            .map(|e| PackEntry {
                comment: e.comment,
                category: e.category,
                keys: e.keys,
                secondary_keys: e.secondary_keys,
                content: e.content,
                enabled: e.enabled,
                priority: e.priority,
                constant: e.constant,
            })
            .collect();
        books.push(PackBook {
            id: book.id,
            name: book.name,
            description: book.description,
            entries,
        });
    }

    let summaries = super::overview::conversation_summaries(db).await?;
    let mut conv_ids: Vec<String> = summaries
        .iter()
        .filter(|c| c.character_id.as_ref().is_some_and(|id| character_ids.contains(id)))
        .map(|c| c.id.clone())
        .collect();
    if let Some(only) = conversation_ids {
        if let Some(bad) = only.iter().find(|id| !conv_ids.contains(id)) {
            return Err(AppError::validation(format!("고른 캐릭터의 대화가 아닙니다: {bad}"), None));
        }
        conv_ids.retain(|id| only.contains(id));
    }

    let mut conversations = vec![];
    let mut message_count = 0;
    for id in &conv_ids {
        let conv = db::conversation::get_conversation(db, id).await?;
        let messages = db::conversation::get_messages(db, id, i64::MAX, None).await?;
        message_count += messages.len();
        let multi_char_enabled = db::cast::multi_char_flags(db, id, "").await?.1;
        let cast = export_cast(db, app_data_dir, db::cast::list_conversation_cast(db, id).await?, &mut files).await?;
        conversations.push(PackConversation {
            conversation: serde_json::to_value(&conv)?,
            messages: messages.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>()?,
            multi_char_enabled,
            cast,
            cast_off: db::cast::list_cast_off(db, id).await?,
        });
    }

    let manifest = PackManifest {
        format: PACK_FORMAT.into(),
        version: PACK_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        created_at: chrono::Utc::now().timestamp_millis(),
        character_count: characters.len(),
        conversation_count: conversations.len(),
        message_count,
    };
    let data = PackData {
        characters,
        world_info_books: books,
        conversations,
    };

    let out_path = out.to_path_buf();
    let summary_manifest = manifest.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::File::create(&out_path)?;
        let mut zip = zip::ZipWriter::new(file);
        write_json(&mut zip, "manifest.json", &manifest)?;
        write_json(&mut zip, "data.json", &data)?;
        for (name, src) in &files {
            write_file(&mut zip, name, src)?;
        }
        zip.finish().map_err(zip_err)?;
        Ok(())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;

    Ok(PackExportSummary {
        bytes: std::fs::metadata(out).map(|m| m.len()).unwrap_or(0),
        path: out.to_string_lossy().to_string(),
        character_count: summary_manifest.character_count,
        conversation_count: summary_manifest.conversation_count,
        message_count,
    })
}

// =======================================
// 가져오기
// =======================================

pub fn check_manifest(m: &PackManifest) -> Result<()> {
    if m.format != PACK_FORMAT {
        return Err(AppError::archive(ErrorCode::ArchiveInvalid, "Sandcastle 캐릭터 팩이 아닙니다"));
    }
    if m.version > PACK_VERSION {
        return Err(AppError::archive(
            ErrorCode::ArchiveInvalid,
            "더 새 버전의 앱에서 만든 팩입니다. 앱을 업데이트해 주세요",
        ));
    }
    Ok(())
}

/// 캐릭터 팩 가져오기 전 충돌 검사 결과
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PackConflictInfo {
    pub characters: Vec<String>,
    pub books: Vec<String>,
}

pub async fn check_pack_conflicts(db: &DbPool, path: &Path) -> Result<PackConflictInfo> {
    let p = path.to_path_buf();
    let (manifest, data): (PackManifest, PackData) = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut a = open_archive(&p)?;
        Ok((read_json(&mut a, "manifest.json")?, read_json(&mut a, "data.json")?))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    check_manifest(&manifest)?;

    let mut characters = vec![];
    for pc in &data.characters {
        if let Some(name) = pc.character.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            let exists: Option<String> = sqlx::query_scalar("SELECT id FROM characters WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(db)
                .await?;
            if exists.is_some() && !characters.iter().any(|x| x == name) {
                characters.push(name.to_string());
            }
        }
    }
    let mut books = vec![];
    for b in &data.world_info_books {
        let exists: Option<String> = sqlx::query_scalar("SELECT id FROM worldinfo_books WHERE name = ? LIMIT 1")
            .bind(&b.name)
            .fetch_optional(db)
            .await?;
        if exists.is_some() && !books.iter().any(|x| x == &b.name) {
            books.push(b.name.clone());
        }
    }
    Ok(PackConflictInfo { characters, books })
}

pub async fn import_pack(db: &DbPool, app_data_dir: &Path, path: &Path) -> Result<PackImportSummary> {
    import_pack_with_conflict(db, app_data_dir, path, ImportConflictMode::KeepBoth).await
}

pub async fn import_pack_with_conflict(db: &DbPool, app_data_dir: &Path, path: &Path, conflict: ImportConflictMode) -> Result<PackImportSummary> {
    let p = path.to_path_buf();
    let (manifest, data): (PackManifest, PackData) = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut a = open_archive(&p)?;
        Ok((read_json(&mut a, "manifest.json")?, read_json(&mut a, "data.json")?))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    check_manifest(&manifest)?;

    // 실패하면 지울 것들
    let mut created_dirs: Vec<String> = vec![];
    let mut created_files: Vec<PathBuf> = vec![];
    let mut obsolete_files: Vec<PathBuf> = vec![];
    let tmp = tempdir_in(app_data_dir)?;
    let result = import_pack_inner(
        db,
        app_data_dir,
        path,
        &tmp,
        data,
        conflict,
        &mut created_dirs,
        &mut created_files,
        &mut obsolete_files,
    )
    .await;
    let _ = std::fs::remove_dir_all(&tmp);
    match result {
        Ok(summary) => {
            for f in obsolete_files {
                // 출연진 그림은 폴더째 (M46)
                let _ = if f.is_dir() { std::fs::remove_dir_all(f) } else { std::fs::remove_file(f) };
            }
            Ok(summary)
        }
        Err(e) => {
            for f in &created_files {
                let _ = std::fs::remove_file(f);
            }
            for cid in &created_dirs {
                remove_character_dir(app_data_dir, cid);
            }
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn import_pack_inner(
    db: &DbPool,
    app_data_dir: &Path,
    pack_path: &Path,
    tmp: &Path,
    data: PackData,
    conflict: ImportConflictMode,
    created_dirs: &mut Vec<String>,
    created_files: &mut Vec<PathBuf>,
    obsolete_files: &mut Vec<PathBuf>,
) -> Result<PackImportSummary> {
    let mut warnings = vec![];
    let mut archive = open_archive(pack_path)?;
    let extract = |name: &str, archive: &mut zip::ZipArchive<std::fs::File>| -> Result<PathBuf> {
        let out = tmp.join(safe_relative(name)?);
        extract_file(archive, name, &out)?;
        Ok(out)
    };

    let mut tx = db.begin().await?;

    // 로어북
    let mut book_map: HashMap<String, String> = HashMap::new();
    for b in data.world_info_books {
        let existing_book_id = if conflict == ImportConflictMode::Overwrite {
            sqlx::query_scalar::<_, String>("SELECT id FROM worldinfo_books WHERE name = ? ORDER BY updated_at DESC LIMIT 1")
                .bind(&b.name)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };
        let book_id = if let Some(eid) = existing_book_id {
            db::conversation::update_worldinfo_book(
                &mut *tx,
                &eid,
                &WorldInfoBookInput {
                    id: Some(eid.clone()),
                    name: b.name,
                    description: b.description,
                },
            )
            .await?;
            sqlx::query("DELETE FROM worldinfo_entries WHERE book_id = ?")
                .bind(&eid)
                .execute(&mut *tx)
                .await?;
            eid
        } else {
            let book = db::conversation::create_worldinfo_book(
                &mut *tx,
                WorldInfoBookInput {
                    id: None,
                    name: b.name,
                    description: b.description,
                },
            )
            .await?;
            book.id
        };
        for e in b.entries {
            db::conversation::upsert_worldinfo_entry(
                &mut *tx,
                WorldInfoEntryInput {
                    comment: e.comment,
                    category: e.category,
                    id: None,
                    book_id: book_id.clone(),
                    keys: e.keys,
                    secondary_keys: e.secondary_keys,
                    content: e.content,
                    enabled: e.enabled,
                    priority: e.priority,
                    constant: e.constant,
                },
            )
            .await?;
        }
        book_map.insert(b.id, book_id);
    }

    // 캐릭터
    let mut char_map: HashMap<String, String> = HashMap::new();
    // 팩 안 출연진 id → 새 id (대화방에서 끈 출연진을 잇기)
    let mut cast_map: HashMap<String, String> = HashMap::new();
    let mut refs = vec![];
    for pc in data.characters {
        let old_id = pc.character["id"].as_str().unwrap_or_default().to_string();
        let favorite = pc.character["favorite"].as_bool().unwrap_or(false);
        // 프로필 그림 확대·위치 (5-E-17-3, 예전 팩에는 없음)
        let avatar_fit = serde_json::from_value::<crate::models::conversation::AvatarFit>(pc.character["avatarFit"].clone()).ok();
        // 변수 정의 (5-F-4-3, 예전 팩에는 없음). 확인을 거쳐 넣고, 읽을 수 없으면 경고만
        let status_template = pc.character.get("statusTemplate").and_then(|v| v.as_str()).map(str::to_string);
        let var_defs = match pc.character.get("varDefs") {
            Some(v) => serde_json::from_value::<Vec<crate::models::conversation::VarDef>>(v.clone())
                .map_err(|e| e.to_string())
                .and_then(|d| crate::service::chat::vars::normalize(d).map_err(|e| e.to_response().message)),
            None => Ok(vec![]),
        };
        let mut input: CharacterInput =
            serde_json::from_value(pc.character).map_err(|e| AppError::validation(format!("캐릭터 데이터를 읽을 수 없습니다: {e}"), None))?;

        input.avatar = match &pc.avatar_file {
            Some(name) => {
                let src = extract(name, &mut archive)?;
                let dir = app_data_dir.join("characters").join("avatars");
                std::fs::create_dir_all(&dir)?;
                let dest = dir.join(format!("{}.{}", Uuid::new_v4(), ext_of(&src)));
                std::fs::copy(&src, &dest)?;
                created_files.push(dest.clone());
                Some(dest.to_string_lossy().to_string())
            }
            // 다른 PC의 파일 경로는 쓸 수 없다. 경로가 아닌 값(data URL 등)만 유지
            None => input.avatar.filter(|a| !looks_like_path(a)),
        };
        let old_books = std::mem::take(&mut input.world_info_ids);
        let char_name = input.name.clone();
        let existing_char_id = if conflict == ImportConflictMode::Overwrite {
            sqlx::query_scalar::<_, String>("SELECT id FROM characters WHERE name = ? ORDER BY updated_at DESC LIMIT 1")
                .bind(&char_name)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };

        let (new_id, has_avatar, overwriting) = if let Some(eid) = existing_char_id {
            let existing = db::conversation::get_character(&mut *tx, &eid).await?;
            if input.avatar.is_some() {
                if let Some(old_av) = existing.avatar.as_ref().filter(|a| Some(*a) != input.avatar.as_ref()) {
                    let p = PathBuf::from(old_av);
                    if p.starts_with(app_data_dir.join("characters").join("avatars")) {
                        obsolete_files.push(p);
                    }
                }
            } else {
                input.avatar = existing.avatar.clone();
            }
            if input.default_persona_id.is_none() {
                input.default_persona_id = existing.default_persona_id.clone();
            }
            if input.default_prompt_preset_id.is_none() {
                input.default_prompt_preset_id = existing.default_prompt_preset_id.clone();
            }
            input.favorite = favorite || existing.favorite;
            db::conversation::update_character(&mut *tx, &eid, &input).await?;
            (eid, input.avatar.is_some(), true)
        } else {
            let character = db::conversation::create_character(&mut *tx, input).await?;
            let id = character.id.clone();
            if favorite {
                db::conversation::update_character_is_favorite(&mut *tx, &id, true).await?;
            }
            (id, character.avatar.is_some(), false)
        };
        if has_avatar && avatar_fit.is_some() {
            db::conversation::set_avatar_fit(&mut *tx, "characters", &new_id, avatar_fit).await?;
        }
        if let Some(t) = status_template.as_deref() {
            db::conversation::upsert_character_status_template(&mut *tx, &new_id, Some(t)).await?;
        }
        match var_defs {
            Ok(defs) if !defs.is_empty() => {
                db::conversation::upsert_character_var_defs(&mut *tx, &new_id, &defs).await?;
            }
            Ok(_) => {}
            Err(why) => warnings.push(format!("'{}'의 변수 정의를 읽지 못해 뺌: {why}", char_name)),
        }
        if overwriting && !old_books.is_empty() {
            let mut mapped_books = vec![];
            for b in old_books {
                match book_map.get(&b) {
                    Some(nb) => mapped_books.push(nb.clone()),
                    None => warnings.push(format!("'{}'의 로어북 하나가 팩에 없어 연결하지 못함", char_name)),
                }
            }
            db::conversation::replace_character_worldinfo(&mut tx, &new_id, &mapped_books).await?;
        } else {
            for b in old_books {
                match book_map.get(&b) {
                    Some(nb) => db::conversation::create_character_worldinfo_ids(&mut *tx, &new_id, nb).await?,
                    None => warnings.push(format!("'{}'의 로어북 하나가 팩에 없어 연결하지 못함", char_name)),
                }
            }
        }

        if !overwriting && (!pc.images.is_empty() || !pc.profile_image_files.is_empty()) {
            created_dirs.push(new_id.clone());
        }
        if !pc.profile_image_files.is_empty() {
            if overwriting {
                let existing = db::conversation::get_character(&mut *tx, &new_id).await?;
                let photos_dir = app_data_dir.join("characters").join(&new_id).join("photos");
                for old_p in existing.profile_images {
                    let p = PathBuf::from(&old_p);
                    if p.starts_with(&photos_dir) {
                        obsolete_files.push(p);
                    }
                }
            }
            let photos_dir = app_data_dir.join("characters").join(&new_id).join("photos");
            std::fs::create_dir_all(&photos_dir)?;
            let mut imported_photos = Vec::with_capacity(pc.profile_image_files.len());
            for name in &pc.profile_image_files {
                let src = extract(name, &mut archive)?;
                let dest = photos_dir.join(format!("photo-{}.{}", Uuid::new_v4(), ext_of(&src)));
                std::fs::copy(&src, &dest)?;
                created_files.push(dest.clone());
                imported_photos.push(dest.to_string_lossy().to_string());
            }
            db::conversation::set_character_profile_images(&mut *tx, &new_id, &imported_photos).await?;
        }
        if overwriting && !pc.images.is_empty() {
            let old_imgs = db::character_image::get_character_images(&mut *tx, &new_id, false).await?;
            for old_img in old_imgs {
                obsolete_files.push(PathBuf::from(&old_img.file_path));
                if let Some(th) = old_img.thumb_path {
                    obsolete_files.push(PathBuf::from(th));
                }
            }
            sqlx::query("DELETE FROM character_images WHERE character_id = ?")
                .bind(&new_id)
                .execute(&mut *tx)
                .await?;
        }
        for img in pc.images {
            let src = extract(&img.file, &mut archive)?;
            let image_id = Uuid::new_v4().to_string();
            let (file_path, thumb_path) = {
                let (base, cid, iid) = (app_data_dir.to_path_buf(), new_id.clone(), image_id.clone());
                tokio::task::spawn_blocking(move || store_image_file(&base, &cid, &iid, &src))
                    .await
                    .map_err(|e| AppError::internal(e.to_string()))??
            };
            if overwriting {
                created_files.push(PathBuf::from(&file_path));
                created_files.push(PathBuf::from(&thumb_path));
            }
            let now = chrono::Utc::now().timestamp_millis();
            db::character_image::insert_character_image(
                &mut *tx,
                &CharacterImageRow {
                    id: image_id,
                    character_id: new_id.clone(),
                    key: img.key,
                    file_path,
                    thumb_path: Some(thumb_path),
                    enabled: img.enabled,
                    sort_order: img.sort_order,
                    created_at: now,
                    updated_at: now,
                    folder: img.folder,
                },
            )
            .await?;
        }

        if overwriting && !pc.cast.is_empty() {
            for old in db::cast::list_character_cast(&mut *tx, &new_id).await? {
                if let Some(d) = crate::service::chat::cast::member_dir(&old) {
                    obsolete_files.push(app_data_dir.join(d));
                }
                db::cast::delete_cast_member(&mut *tx, &old.id).await?;
            }
        }
        db::cast::set_character_multi_char(&mut *tx, &new_id, pc.multi_char_enabled).await?;
        let owner = (Some(new_id.clone()), None);
        cast_map.extend(import_cast(&mut tx, app_data_dir, owner, pc.cast, &mut |n| extract(n, &mut archive), created_files).await?);

        if overwriting && !pc.regex.is_empty() {
            sqlx::query("DELETE FROM regex_scripts WHERE scope = 'character' AND scope_id = ?")
                .bind(&new_id)
                .execute(&mut *tx)
                .await?;
        }
        for s in pc.regex {
            let input = RegexScriptInput {
                id: None,
                name: s.name,
                find_regex: s.find_regex,
                replace_string: s.replace_string,
                trim_strings: s.trim_strings,
                placement: s.placement,
                target: s.target,
                scope: RegexScope::Character,
                scope_id: Some(new_id.clone()),
                substitute_macros: s.substitute_macros,
                run_on_edit: s.run_on_edit,
                min_depth: s.min_depth,
                max_depth: s.max_depth,
                enabled: s.enabled,
                sort_order: s.sort_order,
                source_format: Some(s.source_format),
                extra_json: s.extra_json,
            };
            db::regex::upsert_regex_script(&mut *tx, &input).await?;
        }
        if overwriting && !pc.quick_replies.is_empty() {
            sqlx::query("DELETE FROM quick_reply_sets WHERE scope = 'character' AND scope_id = ?")
                .bind(&new_id)
                .execute(&mut *tx)
                .await?;
        }
        for q in pc.quick_replies {
            let input = QuickReplySetInput {
                id: None,
                name: q.name,
                scope: "character".into(),
                scope_id: Some(new_id.clone()),
                enabled: q.enabled,
                auto_send: q.auto_send,
                items: q.items,
                sort_order: q.sort_order,
            };
            db::quick_reply::upsert_quick_reply_set(&mut *tx, &input).await?;
        }

        char_map.insert(old_id.clone(), new_id.clone());
        refs.push(ImportedCharacterRef {
            old_id,
            new_id,
            name: char_name,
        });
    }

    // 대화
    let default_persona = db::conversation::get_system_default_persona(&mut *tx)
        .await
        .unwrap_or_else(|_| "default".into());
    let mut conversation_count = 0;
    let mut message_count = 0;
    for pc in data.conversations {
        let mut input: ConversationInput =
            serde_json::from_value(pc.conversation).map_err(|e| AppError::validation(format!("대화 데이터를 읽을 수 없습니다: {e}"), None))?;
        let Some(new_char) = char_map.get(&input.character_id).cloned() else {
            warnings.push(format!("캐릭터가 팩에 없는 대화 '{}'를 건너뜀", input.title));
            continue;
        };
        let old_char = std::mem::replace(&mut input.character_id, new_char.clone());
        if !persona_exists(&mut tx, &input.persona_id).await? {
            input.persona_id = default_persona.clone();
        }
        let dropped = input.world_info_ids.len();
        input.world_info_ids = input.world_info_ids.iter().filter_map(|b| book_map.get(b).cloned()).collect();
        if input.world_info_ids.len() < dropped {
            warnings.push(format!("대화 '{}'에 붙은 로어북 일부는 팩에 없어 빠짐", input.title));
        }
        let existing_conv_id = if conflict == ImportConflictMode::Overwrite {
            sqlx::query_scalar::<_, String>("SELECT id FROM conversations WHERE character_id = ? AND title = ? ORDER BY updated_at DESC LIMIT 1")
                .bind(&new_char)
                .bind(&input.title)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };
        let (conv_id, conv_created_at) = if let Some(eid) = existing_conv_id {
            sqlx::query("DELETE FROM messages WHERE conversation_id = ?")
                .bind(&eid)
                .execute(&mut *tx)
                .await?;
            let now = chrono::Utc::now().timestamp_millis();
            let wi_json = serde_json::to_string(&input.world_info_ids).unwrap_or_else(|_| "[]".into());
            let meta_str = input.meta.as_ref().map(|v| v.to_string());
            sqlx::query("UPDATE conversations SET world_info_ids = ?, meta = ?, updated_at = ? WHERE id = ?")
                .bind(wi_json)
                .bind(meta_str)
                .bind(now)
                .bind(&eid)
                .execute(&mut *tx)
                .await?;
            (eid, now)
        } else {
            let conv = db::conversation::create_conversation(&mut *tx, input).await?;
            (conv.id, conv.created_at)
        };

        if let Some(on) = pc.multi_char_enabled {
            db::cast::set_conversation_multi_char(&mut *tx, &conv_id, Some(on)).await?;
        }
        if !pc.cast.is_empty() {
            for old in db::cast::list_conversation_cast(&mut *tx, &conv_id).await? {
                if let Some(d) = crate::service::chat::cast::member_dir(&old) {
                    obsolete_files.push(app_data_dir.join(d));
                }
                db::cast::delete_cast_member(&mut *tx, &old.id).await?;
            }
        }
        let owner = (None, Some(conv_id.clone()));
        import_cast(&mut tx, app_data_dir, owner, pc.cast, &mut |n| extract(n, &mut archive), created_files).await?;
        for old in pc.cast_off {
            if let Some(new) = cast_map.get(&old) {
                db::cast::set_cast_off(&mut *tx, &conv_id, new, true, chrono::Utc::now().timestamp_millis()).await?;
            }
        }

        for (i, mv) in pc.messages.into_iter().enumerate() {
            let created_at = mv["createdAt"].as_i64().unwrap_or(conv_created_at + i as i64);
            let mut m: MessageInput = serde_json::from_value(mv).map_err(|e| AppError::validation(format!("메시지 데이터를 읽을 수 없습니다: {e}"), None))?;
            m.conversation_id = conv_id.clone();
            m.character_id = m.character_id.and_then(|c| char_map.get(&c).cloned());
            if let Some(sender) = m.meta.as_mut().and_then(|v| v.get_mut("sender")).and_then(Value::as_object_mut) {
                if sender.get("id").and_then(Value::as_str) == Some(old_char.as_str()) {
                    sender.insert("id".into(), Value::String(new_char.clone()));
                }
            }
            db::conversation::insert_message_at(&mut *tx, m, created_at).await?;
            message_count += 1;
        }
        conversation_count += 1;
    }

    tx.commit().await?;
    Ok(PackImportSummary {
        characters: refs,
        conversation_count,
        message_count,
        warnings,
    })
}

/// 출연진과 그 그림·프사를 팩에 (파일은 `files`에 더함)
async fn export_cast(
    db: &DbPool,
    app_data_dir: &Path,
    rows: Vec<crate::models::cast::CastMemberRow>,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<Vec<PackCast>> {
    let ids: Vec<String> = rows.iter().map(|m| m.id.clone()).collect();
    let images = db::cast::get_cast_images(db, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|m| {
            let avatar_file = m.avatar.as_deref().map(PathBuf::from).filter(|p| p.is_file()).map(|p| {
                let name = format!("files/cast/{}/avatar.{}", m.id, ext_of(&p));
                files.push((name.clone(), p));
                name
            });
            let images = images
                .iter()
                .filter(|r| r.cast_member_id == m.id)
                .filter_map(|r| {
                    let src = app_data_dir.join(&r.file_path);
                    src.is_file().then(|| {
                        let name = format!("files/cast/{}/{}.webp", m.id, r.id);
                        files.push((name.clone(), src));
                        PackCastImage {
                            emotion: r.emotion.clone(),
                            sort_order: r.sort_order,
                            file: name,
                        }
                    })
                })
                .collect();
            PackCast {
                keys: serde_json::from_str(&m.keys).unwrap_or_default(),
                always_active: m.always_active != 0,
                enabled: m.enabled != 0,
                id: m.id,
                name: m.name,
                description: m.description,
                avatar_file,
                avatar_fit: m.avatar_fit,
                color: m.color,
                status: m.status,
                sort_order: m.sort_order,
                images,
            }
        })
        .collect())
}

/// 팩의 출연진을 주인(캐릭터, 대화방) 아래 새 id로 넣는다. (팩 안 id → 새 id)
async fn import_cast(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    app_data_dir: &Path,
    owner: (Option<String>, Option<String>),
    cast: Vec<PackCast>,
    extract: &mut (dyn FnMut(&str) -> Result<PathBuf> + Send),
    created_files: &mut Vec<PathBuf>,
) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    let now = chrono::Utc::now().timestamp_millis();
    for c in cast {
        let id = Uuid::new_v4().to_string();
        let avatar = match &c.avatar_file {
            Some(name) => {
                let src = extract(name)?;
                let dir = app_data_dir.join("characters").join("avatars");
                std::fs::create_dir_all(&dir)?;
                let dest = dir.join(format!("cast-{}.{}", Uuid::new_v4(), ext_of(&src)));
                std::fs::copy(&src, &dest)?;
                created_files.push(dest.clone());
                Some(dest.to_string_lossy().to_string())
            }
            None => None,
        };
        let input = crate::models::cast::CastMemberInput {
            id: None,
            character_id: owner.0.clone(),
            conversation_id: owner.1.clone(),
            name: c.name,
            description: c.description,
            avatar,
            avatar_fit: c.avatar_fit,
            color: c.color,
            status: c.status,
            always_active: c.always_active,
            keys: c.keys,
            enabled: c.enabled,
        };
        db::cast::upsert_cast_member(&mut **tx, &id, &input, c.sort_order, now).await?;
        let row = db::cast::get_cast_member(&mut **tx, &id).await?;
        let dir = crate::service::chat::cast::member_dir(&row).ok_or_else(|| AppError::validation("잘못된 출연진 id", None))?;
        for img in c.images {
            let src = extract(&img.file)?;
            let image_id = Uuid::new_v4().to_string();
            let (file_path, thumb_path) = {
                let (base, dir, iid) = (app_data_dir.to_path_buf(), dir.clone(), image_id.clone());
                tokio::task::spawn_blocking(move || crate::service::chat::chat_images::store_image_in(&base, &dir, &iid, &src))
                    .await
                    .map_err(|e| AppError::internal(e.to_string()))??
            };
            created_files.push(app_data_dir.join(&file_path));
            created_files.push(app_data_dir.join(&thumb_path));
            db::cast::upsert_cast_image(
                &mut **tx,
                &crate::models::cast::CastMemberImageRow {
                    id: image_id,
                    cast_member_id: id.clone(),
                    emotion: img.emotion,
                    file_path,
                    thumb_path: Some(thumb_path),
                    sort_order: img.sort_order,
                    created_at: now,
                    updated_at: now,
                },
            )
            .await?;
        }
        map.insert(c.id, id);
    }
    Ok(map)
}

async fn persona_exists(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, id: &str) -> Result<bool> {
    Ok(db::conversation::persona_exists(&mut **tx, id).await?)
}

/// 파일 경로처럼 보이는 문자열 (data:/http: URL이 아닌 것)
fn looks_like_path(s: &str) -> bool {
    let s = s.trim();
    !(s.is_empty() || s.starts_with("data:") || s.starts_with("http://") || s.starts_with("https://"))
}

/// 앱 데이터 폴더 아래 임시 폴더 (같은 드라이브라 복사가 빠르고, 끝나면 지운다)
fn tempdir_in(base: &Path) -> Result<PathBuf> {
    let dir = base.join("tmp").join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
