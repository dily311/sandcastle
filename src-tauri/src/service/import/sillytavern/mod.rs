//! SillyTavern 가져오기.
//!
//! 파일 하나를 받아 종류를 판별하고, 각 형식의 변환기(순수 함수)로 바꾼 뒤 한 트랜잭션에 저장한다.
//!
//! | 파일                                   | 결과                                         |
//! |---------------------------------------|---------------------------------------------|
//! | 캐릭터 카드 (.png / .json, V1~V3)        | 캐릭터 + 아바타 + 로어북(연결) + 캐릭터 정규식      |
//! | Chat Completion 프리셋 (.json)          | 프롬프트 프리셋 + 블록 + 프리셋 정규식              |
//! | 정규식 스크립트 (.json, 하나 또는 배열)      | 전역 정규식                                    |
//! | 월드인포 (.json)                        | 로어북                                        |
//! | 채팅 기록 (.jsonl)                       | 대화 + 메시지 (스와이프·숨김·생성 정보 포함)        |
//!
//! 지원하지 않는 필드는 버리지 않고 원본(compatibility_json / extra_json)에 남기거나 경고로 알린다.
pub mod card;
pub mod chat;
pub mod data;
pub mod data_export;
pub mod export;
pub mod preset;
pub mod quick_reply;
pub mod regex;
pub mod worldinfo;

#[cfg(test)]
pub(crate) mod fixtures;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    db::{self, conn::DbPool},
    error::{AppError, Result},
    models::{
        conversation::{Character, Conversation, ConversationInput, MessageInput, WorldInfoBook, WorldInfoBookInput},
        regex::{RegexScope, RegexScript, RegexScriptInput},
    },
    service::chat::regex_processor::validate_script,
};

/// 가져올 파일 최대 크기
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// SillyTavern 가져오기·내보내기 실시간 진행률 (`st::progress` 이벤트 페이로드, 1-J-6)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StProgress {
    /// `"import"` | `"export"`
    pub kind: String,
    /// `"preparing"` | `"extracting"` | `"books"` | `"characters"` | `"chats"` | `"presets"` | `"regex"` | `"personas"` | `"finishing"` | `"done"`
    pub phase: String,
    pub current: Option<u32>,
    pub total: Option<u32>,
}

impl StProgress {
    pub fn step(kind: &str, phase: &str) -> Self {
        Self {
            kind: kind.to_string(),
            phase: phase.to_string(),
            current: None,
            total: None,
        }
    }

    pub fn counted(kind: &str, phase: &str, current: u32, total: u32) -> Self {
        Self {
            kind: kind.to_string(),
            phase: phase.to_string(),
            current: Some(current),
            total: Some(total),
        }
    }

    pub fn done(kind: &str) -> Self {
        Self::step(kind, "done")
    }
}

/// 수천 개 항목 반복 시 IPC·모바일 알림 과부하를 막는 진행률 스로틀 (단계 전환·시작·완료는 즉시 전달)
pub struct StProgressThrottle<'a> {
    cb: &'a (dyn Fn(StProgress) + Send + Sync),
    last: Mutex<Option<(String, Instant)>>,
}

impl<'a> StProgressThrottle<'a> {
    pub fn new(cb: &'a (dyn Fn(StProgress) + Send + Sync)) -> Self {
        Self { cb, last: Mutex::new(None) }
    }

    pub fn emit(&self, p: StProgress) -> bool {
        let now = Instant::now();
        let force = p.current.is_none() || p.current == Some(0) || p.current == Some(1) || (p.current.is_some() && p.current == p.total);
        if let Ok(mut guard) = self.last.lock() {
            let phase_changed = guard.as_ref().is_none_or(|(prev_phase, _)| prev_phase != &p.phase);
            let elapsed_ok = guard.as_ref().is_none_or(|(_, t)| now.duration_since(*t) >= Duration::from_millis(80));
            if !force && !phase_changed && !elapsed_ok {
                return false;
            }
            *guard = Some((p.phase.clone(), now));
        }
        (self.cb)(p);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SillyTavernKind {
    Character,
    Preset,
    Regex,
    QuickReply,
    WorldInfo,
    Chat,
}

/// 같은 이름의 항목이 이미 있을 때의 처리 방식
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ImportConflictMode {
    /// 기존 항목을 두고 새로 추가 (기본값)
    #[default]
    KeepBoth,
    /// 같은 이름의 기존 항목을 덮어쓰기 (ID·연결 유지)
    Overwrite,
}

/// 가져오기 전 충돌 검사 결과
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportConflictInfo {
    pub kind: SillyTavernKind,
    /// 기존에 같은 이름으로 이미 존재하는 항목 이름 목록 (비어 있으면 충돌 없음)
    pub conflicting_names: Vec<String>,
}

/// 가져오기 옵션
#[derive(Clone, Default)]
pub struct ImportOptions {
    /// 프리셋/로어북/대화 이름 (없으면 파일 이름)
    pub name: Option<String>,
    /// 채팅을 붙일 캐릭터. 없으면 메시지의 캐릭터 이름으로 찾는다.
    pub character_id: Option<String>,
    /// 정규식 파일을 이 프리셋에 묶어서 가져온다 (프리셋과 함께 받은 정규식). 없으면 전역.
    pub preset_id: Option<String>,
    /// 카드 안의 character_book을 만들지 않는다 (이미 worlds 폴더에서 가져온 로어북을 연결할 때 중복 방지)
    pub skip_character_book: bool,
    /// 같은 이름의 항목이 있을 때 처리 방식 (기본: 새로 추가)
    pub conflict: ImportConflictMode,
    /// 단일 대용량 파일(.jsonl 채팅·월드인포 등) 진행률 콜백
    pub progress: Option<Arc<dyn Fn(StProgress) + Send + Sync>>,
}

impl std::fmt::Debug for ImportOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportOptions")
            .field("name", &self.name)
            .field("character_id", &self.character_id)
            .field("preset_id", &self.preset_id)
            .field("skip_character_book", &self.skip_character_book)
            .field("conflict", &self.conflict)
            .field("has_progress", &self.progress.is_some())
            .finish()
    }
}

#[derive(Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SillyTavernImport {
    #[serde(rename_all = "camelCase")]
    Character {
        character: Character,
        world_info_book_id: Option<String>,
        regex_count: usize,
        quick_reply_count: usize,
        warnings: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Preset {
        preset_id: String,
        name: String,
        block_count: usize,
        regex_count: usize,
        quick_reply_count: usize,
        warnings: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Regex { scripts: Vec<RegexScript>, warnings: Vec<String> },
    #[serde(rename_all = "camelCase")]
    QuickReply {
        sets: Vec<crate::models::quick_reply::QuickReplySet>,
        warnings: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    WorldInfo {
        book: WorldInfoBook,
        entry_count: usize,
        warnings: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Chat {
        conversation: Conversation,
        message_count: usize,
        hidden_count: usize,
        warnings: Vec<String>,
    },
}

/// 파일 내용으로 종류 판별
pub fn detect(bytes: &[u8]) -> Result<(SillyTavernKind, Value)> {
    if card::is_png(bytes) {
        return Ok((SillyTavernKind::Character, card::card_json_from_png(bytes)?));
    }
    // .jsonl 채팅은 파일 전체가 JSON 하나가 아니므로 먼저 본다 (내용은 import_chat에서 다시 읽음)
    if chat::looks_like_chat(bytes) {
        return Ok((SillyTavernKind::Chat, Value::Null));
    }
    let json: Value = serde_json::from_slice(bytes).map_err(|e| AppError::validation(format!("JSON 파일을 읽을 수 없습니다: {e}"), None))?;
    let has = |k: &str| json.get(k).is_some();
    let kind = if as_str(&json, "spec").is_some_and(|s| s.starts_with("chara_card"))
        || (has("name") && (has("first_mes") || has("mes_example") || has("personality")))
    {
        SillyTavernKind::Character
    } else if has("prompts") || has("prompt_order") {
        SillyTavernKind::Preset
    } else if has("findRegex") || json.as_array().is_some_and(|a| !a.is_empty() && a.iter().any(|v| v.get("findRegex").is_some())) {
        SillyTavernKind::Regex
    } else if json.get("qrList").is_some_and(Value::is_array)
        || quick_reply::is_single_qr(&json)
        || json
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(|v| v.get("qrList").is_some_and(Value::is_array) || quick_reply::is_single_qr(v)))
    {
        SillyTavernKind::QuickReply
    } else if has("entries") {
        SillyTavernKind::WorldInfo
    } else {
        return Err(AppError::validation(
            "SillyTavern 캐릭터 카드·프리셋·정규식·빠른 답장·월드인포 중 어느 것도 아닙니다",
            None,
        ));
    };
    Ok((kind, json))
}

/// 파일을 읽어 가져온다. `name`은 프리셋/로어북 이름 (없으면 파일 이름)
pub async fn import_file(db: &DbPool, app_data_dir: &Path, path: &Path, name: Option<String>) -> Result<SillyTavernImport> {
    import_file_with(db, app_data_dir, path, ImportOptions { name, ..Default::default() }).await
}

/// 가져오지 않고 종류만 본다 (여러 파일을 함께 가져올 때 순서를 정하려고: 프리셋 먼저, 그다음 정규식을 그 프리셋에)
pub fn detect_file(path: &Path) -> Result<SillyTavernKind> {
    let meta = std::fs::metadata(path).map_err(|e| AppError::io(format!("파일을 열 수 없습니다: {e}")))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(AppError::validation("파일이 너무 큽니다 (50MB 이하)", None));
    }
    Ok(detect(&std::fs::read(path)?)?.0)
}

fn push_unique(list: &mut Vec<String>, name: String) {
    if !list.iter().any(|x| x == &name) {
        list.push(name);
    }
}

/// 가져오기 전, 같은 이름의 기존 항목이 있는지 검사한다 (DB를 수정하지 않음).
pub async fn check_file_conflicts(
    db: &DbPool,
    path: &Path,
    name: Option<String>,
    character_id: Option<String>,
    preset_id: Option<String>,
) -> Result<ImportConflictInfo> {
    let meta = std::fs::metadata(path).map_err(|e| AppError::io(format!("파일을 열 수 없습니다: {e}")))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(AppError::validation("파일이 너무 큽니다 (50MB 이하)", None));
    }
    let bytes = std::fs::read(path)?;
    let (kind, json) = detect(&bytes)?;
    let file_name = name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "가져온 항목".into());

    let mut conflicting_names = vec![];
    match kind {
        SillyTavernKind::Character => {
            let char_name = card::card_name(&json)?;
            let exists: Option<String> = sqlx::query_scalar("SELECT id FROM characters WHERE name = ? LIMIT 1")
                .bind(&char_name)
                .fetch_optional(db)
                .await?;
            if exists.is_some() {
                conflicting_names.push(char_name);
            }
        }
        SillyTavernKind::WorldInfo => {
            let book_name = as_str(&json, "name").filter(|s| !s.trim().is_empty()).unwrap_or(&file_name);
            let exists: Option<String> = sqlx::query_scalar("SELECT id FROM worldinfo_books WHERE name = ? LIMIT 1")
                .bind(book_name)
                .fetch_optional(db)
                .await?;
            if exists.is_some() {
                conflicting_names.push(book_name.to_string());
            }
        }
        SillyTavernKind::Preset => {
            let exists: Option<String> = sqlx::query_scalar("SELECT id FROM prompt_presets WHERE name = ? LIMIT 1")
                .bind(&file_name)
                .fetch_optional(db)
                .await?;
            if exists.is_some() {
                conflicting_names.push(file_name);
            }
        }
        SillyTavernKind::Regex => {
            let mut warnings = vec![];
            let scope_id = preset_id.filter(|s| !s.is_empty());
            let scope = if scope_id.is_some() { RegexScope::Preset } else { RegexScope::Global };
            let scripts = regex::map_regex_scripts(&json, scope, scope_id.clone(), &mut warnings);
            let scope_str = scope.to_string();
            for s in scripts {
                let exists: Option<String> = match &scope_id {
                    Some(sid) => {
                        sqlx::query_scalar("SELECT id FROM regex_scripts WHERE scope = ? AND scope_id = ? AND name = ? LIMIT 1")
                            .bind(&scope_str)
                            .bind(sid)
                            .bind(&s.name)
                            .fetch_optional(db)
                            .await?
                    }
                    None => {
                        sqlx::query_scalar("SELECT id FROM regex_scripts WHERE scope = ? AND scope_id IS NULL AND name = ? LIMIT 1")
                            .bind(&scope_str)
                            .bind(&s.name)
                            .fetch_optional(db)
                            .await?
                    }
                };
                if exists.is_some() {
                    push_unique(&mut conflicting_names, s.name);
                }
            }
        }
        SillyTavernKind::QuickReply => {
            let mut warnings = vec![];
            let (scope, scope_id) = if let Some(pid) = preset_id.filter(|s| !s.is_empty()) {
                ("preset", Some(pid))
            } else if let Some(cid) = character_id.filter(|s| !s.is_empty()) {
                ("character", Some(cid))
            } else {
                ("global", None)
            };
            let inputs = quick_reply::map_qr_sets(&json, &file_name, scope, scope_id.clone(), &mut warnings);
            for input in inputs {
                let exists: Option<String> = match &scope_id {
                    Some(sid) => {
                        sqlx::query_scalar("SELECT id FROM quick_reply_sets WHERE scope = ? AND scope_id = ? AND name = ? LIMIT 1")
                            .bind(scope)
                            .bind(sid)
                            .bind(&input.name)
                            .fetch_optional(db)
                            .await?
                    }
                    None => {
                        sqlx::query_scalar("SELECT id FROM quick_reply_sets WHERE scope = ? AND scope_id IS NULL AND name = ? LIMIT 1")
                            .bind(scope)
                            .bind(&input.name)
                            .fetch_optional(db)
                            .await?
                    }
                };
                if exists.is_some() {
                    push_unique(&mut conflicting_names, input.name);
                }
            }
        }
        SillyTavernKind::Chat => {
            // 채팅의 대상 캐릭터가 결정될 때만 같은 제목의 대화를 확인한다
            let resolved_char = if let Some(cid) = character_id.filter(|s| !s.is_empty()) {
                Some(cid)
            } else if let Ok((_, raw)) = chat::parse_jsonl(&bytes) {
                let mut warnings = vec![];
                let messages = chat::map_messages(&raw, &mut warnings);
                let mut counts: Vec<(String, usize)> = vec![];
                for m in messages.iter().filter(|m| m.role == "assistant" && !m.name.is_empty()) {
                    match counts.iter_mut().find(|(n, _)| *n == m.name) {
                        Some((_, c)) => *c += 1,
                        None => counts.push((m.name.clone(), 1)),
                    }
                }
                counts.sort_by_key(|a| std::cmp::Reverse(a.1));
                let mut found = None;
                for (speaker, _) in counts {
                    let ids = db::conversation::find_character_ids_by_name(db, &speaker).await?;
                    if ids.len() == 1 {
                        found = Some(ids[0].clone());
                        break;
                    }
                }
                found
            } else {
                None
            };
            if let Some(cid) = resolved_char {
                let exists: Option<String> = sqlx::query_scalar("SELECT id FROM conversations WHERE character_id = ? AND title = ? LIMIT 1")
                    .bind(&cid)
                    .bind(&file_name)
                    .fetch_optional(db)
                    .await?;
                if exists.is_some() {
                    conflicting_names.push(file_name);
                }
            }
        }
    }

    Ok(ImportConflictInfo { kind, conflicting_names })
}

pub async fn import_file_with(db: &DbPool, app_data_dir: &Path, path: &Path, options: ImportOptions) -> Result<SillyTavernImport> {
    let name = options.name;
    let conflict = options.conflict;
    let meta = std::fs::metadata(path).map_err(|e| AppError::io(format!("파일을 열 수 없습니다: {e}")))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(AppError::validation("파일이 너무 큽니다 (50MB 이하)", None));
    }
    let bytes = std::fs::read(path)?;
    let (kind, json) = detect(&bytes)?;
    let file_name = name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "가져온 항목".into());

    match kind {
        SillyTavernKind::Character => {
            let avatar_bytes = card::is_png(&bytes).then_some(bytes.as_slice());
            import_character(db, app_data_dir, &json, avatar_bytes, options.skip_character_book, conflict).await
        }
        SillyTavernKind::Preset => import_preset(db, &json, &file_name, conflict).await,
        SillyTavernKind::Regex => import_regex(db, &json, options.preset_id, conflict).await,
        SillyTavernKind::QuickReply => import_quick_reply(db, &json, &file_name, options.character_id, options.preset_id, conflict).await,
        SillyTavernKind::WorldInfo => import_worldinfo(db, &json, &file_name, conflict, options.progress.as_deref()).await,
        SillyTavernKind::Chat => import_chat(db, &bytes, &file_name, options.character_id, conflict, options.progress.as_deref()).await,
    }
}

async fn import_chat(
    db: &DbPool,
    bytes: &[u8],
    title: &str,
    character_id: Option<String>,
    conflict: ImportConflictMode,
    progress: Option<&(dyn Fn(StProgress) + Send + Sync)>,
) -> Result<SillyTavernImport> {
    let (header, raw) = chat::parse_jsonl(bytes)?;
    if raw.is_empty() {
        return Err(AppError::validation("채팅에 메시지가 없습니다", None));
    }
    let mut warnings = vec![];
    let messages = chat::map_messages(&raw, &mut warnings);

    // 말한 캐릭터 이름 (많이 말한 순)
    let mut counts: Vec<(String, usize)> = vec![];
    for m in messages.iter().filter(|m| m.role == "assistant" && !m.name.is_empty()) {
        match counts.iter_mut().find(|(n, _)| *n == m.name) {
            Some((_, c)) => *c += 1,
            None => counts.push((m.name.clone(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    let speakers: Vec<String> = counts.into_iter().map(|(n, _)| n).collect();

    // 이름 → 캐릭터 id (동명이인이 없을 때만)
    let mut by_name: HashMap<String, Option<String>> = HashMap::new();
    for s in &speakers {
        let ids = db::conversation::find_character_ids_by_name(db, s).await?;
        by_name.insert(s.clone(), (ids.len() == 1).then(|| ids[0].clone()));
    }

    let main_character = match character_id.filter(|s| !s.is_empty()) {
        Some(id) => {
            if !db::conversation::char_exists(db, &id).await? {
                return Err(AppError::not_found("존재하지 않는 캐릭터입니다"));
            }
            id
        }
        None => speakers
            .iter()
            .find_map(|s| by_name.get(s).cloned().flatten())
            .ok_or_else(|| AppError::Validation {
                code: crate::error::ErrorCode::InvalidInput,
                message: "어떤 캐릭터의 채팅인지 찾지 못했습니다. 캐릭터를 먼저 가져오거나 직접 골라 주세요".into(),
                details: Some(serde_json::json!({ "speakers": speakers })),
            })?,
    };
    // 1:1 채팅이면 이름이 달라도 그 캐릭터의 말로 본다
    if speakers.len() == 1 {
        by_name.insert(speakers[0].clone(), Some(main_character.clone()));
    }
    let unmatched: Vec<&str> = speakers
        .iter()
        .filter(|s| by_name.get(*s).cloned().flatten().is_none())
        .map(String::as_str)
        .collect();
    if !unmatched.is_empty() {
        warnings.push(format!("캐릭터를 찾지 못한 화자: {} (이름만 표시됨)", unmatched.join(", ")));
    }

    // 페르소나: 사용자 메시지 이름별로 매칭 (동명 페르소나가 여럿이면 대상 캐릭터의 기본 페르소나를 우선, 없으면 기본 페르소나)
    let char_default_persona = db::conversation::get_character(db, &main_character)
        .await
        .ok()
        .and_then(|c| c.default_persona_id);
    let fallback_persona = db::conversation::get_system_default_persona(db).await.unwrap_or_else(|_| "default".into());
    let mut user_persona_by_name: HashMap<String, String> = HashMap::new();
    for m in messages.iter().filter(|m| m.is_user()) {
        let key = m.name.trim().to_string();
        if user_persona_by_name.contains_key(&key) {
            continue;
        }
        let resolved = if key.is_empty() {
            char_default_persona.clone().unwrap_or_else(|| fallback_persona.clone())
        } else {
            let ids = db::conversation::find_persona_ids_by_name(db, &key).await?;
            if ids.len() == 1 {
                ids[0].clone()
            } else if ids.len() > 1 {
                if let Some(def) = char_default_persona.as_ref().filter(|d| ids.iter().any(|id| id == *d)) {
                    def.clone()
                } else {
                    fallback_persona.clone()
                }
            } else {
                fallback_persona.clone()
            }
        };
        user_persona_by_name.insert(key, resolved);
    }

    // 작가 노트 (Author's Note): 글·깊이는 대화의 작가 노트로. 빈도·위치(대화 밖)는 없어서 "대화 안 깊이"로 가져온다
    let author_note = chat::author_note(&header["chat_metadata"], &mut warnings);

    let start = chrono::Utc::now().timestamp_millis() - messages.len() as i64;
    let times = chat::monotonic_times(&messages, start);
    let hidden_count = messages.iter().filter(|m| m.hidden).count();
    let message_count = messages.len();

    let conv_meta = {
        let mut meta = serde_json::json!({
            "importedFrom": "sillytavern",
            "sillytavern": {
                "chatMetadata": header["chat_metadata"],
                "userName": header["user_name"],
                "characterName": header["character_name"],
            }
        });
        if let Some(n) = author_note {
            meta["authorNote"] = n;
        }
        meta
    };

    let mut tx = db.begin().await?;
    let existing_conv_id = if conflict == ImportConflictMode::Overwrite {
        sqlx::query_scalar::<_, String>("SELECT id FROM conversations WHERE character_id = ? AND title = ? ORDER BY updated_at DESC LIMIT 1")
            .bind(&main_character)
            .bind(title)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    };

    let conversation_id = if let Some(existing_id) = existing_conv_id {
        sqlx::query("DELETE FROM messages WHERE conversation_id = ?")
            .bind(&existing_id)
            .execute(&mut *tx)
            .await?;
        let now = chrono::Utc::now().timestamp_millis();
        sqlx::query("UPDATE conversations SET meta = ?, updated_at = ? WHERE id = ?")
            .bind(conv_meta.to_string())
            .bind(now)
            .bind(&existing_id)
            .execute(&mut *tx)
            .await?;
        existing_id
    } else {
        let conversation = db::conversation::create_conversation(
            &mut *tx,
            ConversationInput {
                host_conversation_id: None,
                title: title.to_string(),
                character_id: main_character.clone(),
                // 빈 값 = 대화에 고정하지 않고 전역 페르소나를 따름 (ADR-028). 고정은 chat_metadata.persona가 있을 때 가져오기 후속 단계에서 건다
                persona_id: String::new(),
                world_info_ids: vec![],
                mode: "chat".into(),
                meta: Some(conv_meta),
                images_enabled: None,
            },
        )
        .await?;
        conversation.id
    };

    let throttle = progress.map(StProgressThrottle::new);
    if let Some(t) = &throttle {
        t.emit(StProgress::counted("import", "chats", 0, message_count as u32));
        tokio::task::yield_now().await;
    }

    for (i, (m, at)) in messages.into_iter().zip(times).enumerate() {
        let character_id = match m.role.as_str() {
            "assistant" => by_name.get(&m.name).cloned().flatten(),
            _ => None,
        };
        let mut meta = m.meta;
        let sender_id = if m.role == "user" {
            user_persona_by_name.get(m.name.trim()).cloned().or_else(|| Some(fallback_persona.clone()))
        } else {
            character_id.clone()
        };
        if let (Some(id), Some(sender)) = (sender_id, meta.get_mut("sender").and_then(Value::as_object_mut)) {
            sender.insert("id".into(), Value::String(id));
        }
        db::conversation::insert_message_at(
            &mut *tx,
            MessageInput {
                conversation_id: conversation_id.clone(),
                seq: i as i64 + 1,
                role: m.role,
                name: Some(m.name).filter(|n| !n.is_empty()),
                content: m.content,
                character_id,
                meta: Some(meta),
            },
            at,
        )
        .await?;
        if let Some(t) = &throttle {
            if t.emit(StProgress::counted("import", "chats", (i + 1) as u32, message_count as u32)) {
                tokio::task::yield_now().await;
            }
        }
    }
    tx.commit().await?;

    let conversation = db::conversation::get_conversation(db, &conversation_id).await?;
    Ok(SillyTavernImport::Chat {
        conversation,
        message_count,
        hidden_count,
        warnings,
    })
}

async fn import_character(
    db: &DbPool,
    app_data_dir: &Path,
    card_json: &Value,
    avatar_png: Option<&[u8]>,
    skip_character_book: bool,
    conflict: ImportConflictMode,
) -> Result<SillyTavernImport> {
    let mut imported = card::map_card(card_json)?;
    if skip_character_book {
        imported.book = None;
    }

    // 아바타는 DB 저장 전에 파일로 (실패하면 경고만)
    let mut avatar_file = None;
    if let Some(png) = avatar_png {
        let dir = app_data_dir.join("characters").join("avatars");
        match crate::sys::image::save_image_to_origin(dir, &Uuid::new_v4().to_string(), png) {
            Ok(path) => avatar_file = Some(path),
            Err(e) => imported.warnings.push(format!("아바타 이미지를 저장하지 못함: {e}")),
        }
    }
    imported.character.avatar = avatar_file.clone();

    let result: Result<_> = async {
        let mut tx = db.begin().await?;
        let existing_id = if conflict == ImportConflictMode::Overwrite {
            sqlx::query_scalar::<_, String>("SELECT id FROM characters WHERE name = ? ORDER BY updated_at DESC LIMIT 1")
                .bind(&imported.character.name)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };

        let mut old_avatar_to_remove: Option<String> = None;
        let (char_id, overwriting) = if let Some(existing_id) = existing_id {
            let existing = db::conversation::get_character(&mut *tx, &existing_id).await?;
            let mut updated = imported.character;
            if updated.avatar.is_some() {
                if existing.avatar != updated.avatar {
                    old_avatar_to_remove = existing.avatar.clone();
                }
            } else {
                // JSON 카드 등으로 덮어쓸 때는 기존 아바타를 유지한다
                updated.avatar = existing.avatar.clone();
            }
            updated.favorite = existing.favorite;
            if updated.default_persona_id.is_none() {
                updated.default_persona_id = existing.default_persona_id.clone();
            }
            if updated.default_prompt_preset_id.is_none() {
                updated.default_prompt_preset_id = existing.default_prompt_preset_id.clone();
            }
            db::conversation::update_character(&mut *tx, &existing_id, &updated).await?;
            (existing_id, true)
        } else {
            let character = db::conversation::create_character(&mut *tx, imported.character).await?;
            (character.id, false)
        };

        let mut book_id = None;
        if let Some((book_input, entries)) = imported.book {
            let existing_book_id = if overwriting {
                sqlx::query_scalar::<_, String>(
                    "SELECT w.id FROM worldinfo_books w
                     JOIN character_worldinfo cw ON cw.book_id = w.id
                     WHERE cw.character_id = ? AND w.name = ?
                     ORDER BY w.updated_at DESC LIMIT 1",
                )
                .bind(&char_id)
                .bind(&book_input.name)
                .fetch_optional(&mut *tx)
                .await?
            } else {
                None
            };
            let target_book_id = if let Some(existing_bid) = existing_book_id {
                db::conversation::update_worldinfo_book(&mut *tx, &existing_bid, &book_input).await?;
                sqlx::query("DELETE FROM worldinfo_entries WHERE book_id = ?")
                    .bind(&existing_bid)
                    .execute(&mut *tx)
                    .await?;
                existing_bid
            } else {
                let created = db::conversation::create_worldinfo_book(&mut *tx, book_input).await?;
                db::conversation::create_character_worldinfo_ids(&mut *tx, &char_id, &created.id).await?;
                created.id
            };
            for mut e in entries {
                e.book_id = target_book_id.clone();
                db::conversation::upsert_worldinfo_entry(&mut *tx, e).await?;
            }
            book_id = Some(target_book_id);
        }

        let mut regex = imported.regex;
        if overwriting && !regex.is_empty() {
            sqlx::query("DELETE FROM regex_scripts WHERE scope = 'character' AND scope_id = ?")
                .bind(&char_id)
                .execute(&mut *tx)
                .await?;
        }
        for r in regex.iter_mut() {
            r.scope_id = Some(char_id.clone());
        }
        let saved = save_regex(&mut tx, regex, &mut imported.warnings).await?;

        if overwriting && !imported.quick_replies.is_empty() {
            sqlx::query("DELETE FROM quick_reply_sets WHERE scope = 'character' AND scope_id = ?")
                .bind(&char_id)
                .execute(&mut *tx)
                .await?;
        }
        let mut qr_count = 0usize;
        for mut q in imported.quick_replies {
            q.scope = "character".into();
            q.scope_id = Some(char_id.clone());
            db::quick_reply::upsert_quick_reply_set(&mut *tx, &q).await?;
            qr_count += 1;
        }
        tx.commit().await?;
        let character = db::conversation::get_character(db, &char_id).await?;
        Ok((character, book_id, saved.len(), qr_count, old_avatar_to_remove))
    }
    .await;

    match result {
        Ok((character, world_info_book_id, regex_count, quick_reply_count, old_avatar_to_remove)) => {
            if let Some(old_path) = old_avatar_to_remove {
                let avatars_dir = app_data_dir.join("characters").join("avatars");
                let p = PathBuf::from(&old_path);
                if p.starts_with(&avatars_dir) {
                    let _ = std::fs::remove_file(p);
                }
            }
            Ok(SillyTavernImport::Character {
                character,
                world_info_book_id,
                regex_count,
                quick_reply_count,
                warnings: imported.warnings,
            })
        }
        Err(e) => {
            if let Some(path) = avatar_file {
                let _ = std::fs::remove_file(path);
            }
            Err(e)
        }
    }
}

async fn import_preset(db: &DbPool, json: &Value, name: &str, conflict: ImportConflictMode) -> Result<SillyTavernImport> {
    let mut tx = db.begin().await?;
    let existing_id = if conflict == ImportConflictMode::Overwrite {
        sqlx::query_scalar::<_, String>("SELECT id FROM prompt_presets WHERE name = ? ORDER BY updated_at DESC LIMIT 1")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    };
    let overwriting = existing_id.is_some();
    let preset_id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let mut imported = preset::map_preset(json, &preset_id, name);
    let block_count = imported.blocks.len();

    db::ai_service::upsert_prompt_preset(&mut *tx, imported.preset).await?;
    if overwriting {
        sqlx::query("DELETE FROM prompt_blocks WHERE preset_id = ?")
            .bind(&preset_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM regex_scripts WHERE scope = 'preset' AND scope_id = ?")
            .bind(&preset_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM quick_reply_sets WHERE scope = 'preset' AND scope_id = ?")
            .bind(&preset_id)
            .execute(&mut *tx)
            .await?;
    }
    for b in imported.blocks {
        db::ai_service::upsert_prompt_block(&mut *tx, &preset_id, b).await?;
    }
    let saved = save_regex(&mut tx, imported.regex, &mut imported.warnings).await?;
    let mut quick_reply_count = 0usize;
    for mut q in imported.quick_replies {
        q.scope = "preset".into();
        q.scope_id = Some(preset_id.clone());
        db::quick_reply::upsert_quick_reply_set(&mut *tx, &q).await?;
        quick_reply_count += 1;
    }
    tx.commit().await?;

    Ok(SillyTavernImport::Preset {
        preset_id,
        name: name.to_string(),
        block_count,
        regex_count: saved.len(),
        quick_reply_count,
        warnings: imported.warnings,
    })
}

async fn import_quick_reply(
    db: &DbPool,
    json: &Value,
    name: &str,
    character_id: Option<String>,
    preset_id: Option<String>,
    conflict: ImportConflictMode,
) -> Result<SillyTavernImport> {
    let mut warnings = vec![];
    let (scope, scope_id) = if let Some(pid) = preset_id.filter(|s| !s.is_empty()) {
        ("preset", Some(pid))
    } else if let Some(cid) = character_id.filter(|s| !s.is_empty()) {
        ("character", Some(cid))
    } else {
        ("global", None)
    };
    let inputs = quick_reply::map_qr_sets(json, name, scope, scope_id.clone(), &mut warnings);
    if inputs.is_empty() {
        return Err(AppError::Validation {
            code: crate::error::ErrorCode::InvalidInput,
            message: "가져올 수 있는 빠른 답장이 없습니다".into(),
            details: Some(serde_json::json!({ "warnings": warnings })),
        });
    }
    let mut tx = db.begin().await?;
    let mut ids = vec![];
    let mut used_ids: HashSet<String> = HashSet::new();
    for mut input in inputs {
        if conflict == ImportConflictMode::Overwrite {
            let candidates: Vec<(String, i64)> = match &scope_id {
                Some(sid) => {
                    sqlx::query_as("SELECT id, sort_order FROM quick_reply_sets WHERE scope = ? AND scope_id = ? AND name = ? ORDER BY updated_at DESC")
                        .bind(scope)
                        .bind(sid)
                        .bind(&input.name)
                        .fetch_all(&mut *tx)
                        .await?
                }
                None => {
                    sqlx::query_as("SELECT id, sort_order FROM quick_reply_sets WHERE scope = ? AND scope_id IS NULL AND name = ? ORDER BY updated_at DESC")
                        .bind(scope)
                        .bind(&input.name)
                        .fetch_all(&mut *tx)
                        .await?
                }
            };
            if let Some((existing_id, sort_order)) = candidates.into_iter().find(|(id, _)| !used_ids.contains(id)) {
                used_ids.insert(existing_id.clone());
                input.id = Some(existing_id);
                input.sort_order = sort_order;
            }
        }
        ids.push(db::quick_reply::upsert_quick_reply_set(&mut *tx, &input).await?);
    }
    tx.commit().await?;

    let mut sets = vec![];
    for id in ids {
        sets.push(db::quick_reply::get_quick_reply_set(db, &id).await?);
    }
    Ok(SillyTavernImport::QuickReply { sets, warnings })
}

async fn import_regex(db: &DbPool, json: &Value, preset_id: Option<String>, conflict: ImportConflictMode) -> Result<SillyTavernImport> {
    let mut warnings = vec![];
    let scope_id = preset_id.filter(|s| !s.is_empty());
    let scope = if scope_id.is_some() { RegexScope::Preset } else { RegexScope::Global };
    let mut scripts = regex::map_regex_scripts(json, scope, scope_id.clone(), &mut warnings);
    let mut tx = db.begin().await?;
    if conflict == ImportConflictMode::Overwrite {
        let scope_str = scope.to_string();
        let mut used_ids: HashSet<String> = HashSet::new();
        for s in &mut scripts {
            let candidates: Vec<(String, i64)> = match &scope_id {
                Some(sid) => {
                    sqlx::query_as("SELECT id, sort_order FROM regex_scripts WHERE scope = ? AND scope_id = ? AND name = ? ORDER BY updated_at DESC")
                        .bind(&scope_str)
                        .bind(sid)
                        .bind(&s.name)
                        .fetch_all(&mut *tx)
                        .await?
                }
                None => {
                    sqlx::query_as("SELECT id, sort_order FROM regex_scripts WHERE scope = ? AND scope_id IS NULL AND name = ? ORDER BY updated_at DESC")
                        .bind(&scope_str)
                        .bind(&s.name)
                        .fetch_all(&mut *tx)
                        .await?
                }
            };
            if let Some((existing_id, sort_order)) = candidates.into_iter().find(|(id, _)| !used_ids.contains(id)) {
                used_ids.insert(existing_id.clone());
                s.id = Some(existing_id);
                s.sort_order = sort_order;
            }
        }
    }
    let ids = save_regex(&mut tx, scripts, &mut warnings).await?;
    tx.commit().await?;

    let mut saved = vec![];
    for id in ids {
        saved.push(db::regex::get_regex_script(db, &id).await?);
    }
    if saved.is_empty() {
        return Err(AppError::Validation {
            code: crate::error::ErrorCode::InvalidInput,
            message: "가져올 수 있는 정규식이 없습니다".into(),
            details: Some(serde_json::json!({ "warnings": warnings })),
        });
    }
    Ok(SillyTavernImport::Regex { scripts: saved, warnings })
}

async fn import_worldinfo(
    db: &DbPool,
    json: &Value,
    name: &str,
    conflict: ImportConflictMode,
    progress: Option<&(dyn Fn(StProgress) + Send + Sync)>,
) -> Result<SillyTavernImport> {
    let mut warnings = vec![];
    let entries = worldinfo::map_entries(json, &mut warnings);
    let book_name = as_str(json, "name").filter(|s| !s.trim().is_empty()).unwrap_or(name);
    let description = as_str(json, "description").map(str::to_string);

    let mut tx = db.begin().await?;
    let existing_id = if conflict == ImportConflictMode::Overwrite {
        sqlx::query_scalar::<_, String>("SELECT id FROM worldinfo_books WHERE name = ? ORDER BY updated_at DESC LIMIT 1")
            .bind(book_name)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    };

    let book_id = if let Some(existing_id) = existing_id {
        db::conversation::update_worldinfo_book(
            &mut *tx,
            &existing_id,
            &WorldInfoBookInput {
                id: Some(existing_id.clone()),
                name: book_name.to_string(),
                description,
            },
        )
        .await?;
        sqlx::query("DELETE FROM worldinfo_entries WHERE book_id = ?")
            .bind(&existing_id)
            .execute(&mut *tx)
            .await?;
        existing_id
    } else {
        let created = db::conversation::create_worldinfo_book(
            &mut *tx,
            WorldInfoBookInput {
                id: None,
                name: book_name.to_string(),
                description,
            },
        )
        .await?;
        created.id
    };

    let entry_count = entries.len();
    let throttle = progress.map(StProgressThrottle::new);
    if let Some(t) = &throttle {
        t.emit(StProgress::counted("import", "books", 0, entry_count as u32));
        tokio::task::yield_now().await;
    }
    for (i, mut e) in entries.into_iter().enumerate() {
        e.book_id = book_id.clone();
        db::conversation::upsert_worldinfo_entry(&mut *tx, e).await?;
        if let Some(t) = &throttle {
            if t.emit(StProgress::counted("import", "books", (i + 1) as u32, entry_count as u32)) {
                tokio::task::yield_now().await;
            }
        }
    }
    tx.commit().await?;
    let book = db::conversation::get_worldinfo_book(db, &book_id).await?;
    Ok(SillyTavernImport::WorldInfo { book, entry_count, warnings })
}

/// 정규식 저장. 패턴이 우리 엔진에서 컴파일되지 않으면 그 스크립트만 건너뛰고 경고.
async fn save_regex(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, scripts: Vec<RegexScriptInput>, warnings: &mut Vec<String>) -> Result<Vec<String>> {
    let mut ids = vec![];
    for s in scripts {
        if let Err(e) = validate_script(&s.to_script(String::new(), 0)) {
            warnings.push(format!("정규식 '{}'을(를) 건너뜀: {}", s.name, e.to_response().message));
            continue;
        }
        ids.push(db::regex::upsert_regex_script(&mut **tx, &s).await?);
    }
    Ok(ids)
}

// =======================================
// JSON 도우미
// =======================================

pub(crate) fn as_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// 문자열 배열 (문자열 하나면 그 하나, 그 외 무시)
pub(crate) fn str_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests;
