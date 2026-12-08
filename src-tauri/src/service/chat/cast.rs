//! 다인봇 출연진 (M46, ADR-023): 캐릭터 또는 대화방이 갖는 등장인물.
//!
//! 대화방의 출연진 = 그 대화방 캐릭터의 출연진(대화방에서 끈 것 빼고) + 대화방 출연진. 보낼 때마다 다시 모은다(실시간 합집합).
//! 다인봇 스위치(캐릭터 값, 대화방이 덮어쓸 수 있음)가 켜져 있을 때만
//! - 다인봇 지시(`{{multi_char}}`)에 켜진 출연진의 이름·감정을 알리고,
//! - 출연진 설명을 월드인포 항목처럼 넣는다(`always_active`면 늘, 아니면 `keys`가 최근 기록에 나올 때 — 로어북과 같은 규칙·예산),
//! - 대필은 그 이름들에서 자른다(5-D-1).

use std::path::{Path, PathBuf};

use crate::{
    db::{cast as db_cast, conn::DbPool},
    error::{AppError, Result},
    models::{
        cast::{CastCandidate, CastMember, CastMemberImage, CastMemberImageRow, CastMemberInput, CastMemberRow, RoomCast, RoomCastMember},
        conversation::WorldInfoEntry,
    },
    service::chat::chat_images::{key_from_path, remove_image_files, store_image_in},
};

/// 출연진 설명을 넣는 월드인포 항목의 책 id (진짜 로어북이 아님)
pub const CAST_BOOK_ID: &str = "cast";

/// 이름이 같은 출연진은 한 사람: 대화방 출연진이 캐릭터 출연진보다 먼저
fn dedupe_by_name(mut members: Vec<CastMemberRow>) -> Vec<CastMemberRow> {
    members.sort_by_key(|m| m.conversation_id.is_none()); // 안정 정렬: 대화방 것 먼저, 각자의 순서는 그대로
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<CastMemberRow> = members.into_iter().filter(|m| seen.insert(m.name.trim().to_lowercase())).collect();
    // 보여 주는 순서는 캐릭터 출연진 → 대화방 출연진
    out.sort_by_key(|m| m.conversation_id.is_some());
    out
}

/// 대화방의 다인봇 스위치 (캐릭터 값, 대화방 덮어쓰기, 실제 값)
pub async fn flags(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<(bool, Option<bool>, bool)> {
    let (ch, conv) = db_cast::multi_char_flags(db, conversation_id, character_id).await?;
    Ok((ch, conv, conv.unwrap_or(ch)))
}

/// 대화방에 보이는 모든 출연진 (꺼진 것 포함)과 대화방에서 끈 캐릭터 출연진 id
async fn room_rows(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<(Vec<CastMemberRow>, Vec<String>)> {
    let mut rows = if character_id.is_empty() {
        vec![]
    } else {
        db_cast::list_character_cast(db, character_id).await?
    };
    let off = if conversation_id.is_empty() {
        vec![]
    } else {
        rows.extend(db_cast::list_conversation_cast(db, conversation_id).await?);
        db_cast::list_cast_off(db, conversation_id).await?
    };
    Ok((rows, off))
}

/// 폰 대화인지 (폰은 1:1 문자라 다인봇 지시·출연진 설명을 넣지 않는다 — 상대 설명은 `phone::apply_sides`가 넣음)
async fn is_phone(db: &DbPool, conversation_id: &str) -> Result<bool> {
    if conversation_id.is_empty() {
        return Ok(false);
    }
    let mode: Option<String> = sqlx::query_scalar("SELECT mode FROM conversations WHERE id = ?")
        .bind(conversation_id)
        .fetch_optional(db)
        .await?;
    Ok(mode.as_deref() == Some("phone"))
}

/// 지금 대화방에 나오는 출연진: 폰 대화이거나 스위치가 꺼졌으면 없음. 켜진 것만, 대화방에서 끈 것 빼고, 같은 이름은 한 번
pub async fn active_cast(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<Vec<CastMemberRow>> {
    if is_phone(db, conversation_id).await? {
        return Ok(vec![]);
    }
    let (_, _, on) = flags(db, conversation_id, character_id).await?;
    if !on {
        return Ok(vec![]);
    }
    let (rows, off) = room_rows(db, conversation_id, character_id).await?;
    Ok(dedupe_by_name(rows.into_iter().filter(|m| m.enabled != 0 && !off.contains(&m.id)).collect()))
}

/// 대화방 폰의 출연진 연락처: 다인봇 스위치와 상관없이 켜진 것만, 대화방에서 끈 것 빼고, 같은 이름은 한 번
pub async fn phone_cast(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<Vec<CastMemberRow>> {
    let (rows, off) = room_rows(db, conversation_id, character_id).await?;
    Ok(dedupe_by_name(rows.into_iter().filter(|m| m.enabled != 0 && !off.contains(&m.id)).collect()))
}

/// 출연진 설명을 월드인포 항목으로: 상시면 constant, 아니면 키워드(비었으면 이름)로 켜진다. 설명이 없으면 넣지 않는다
pub fn cast_world_info(members: &[CastMemberRow]) -> Vec<WorldInfoEntry> {
    members
        .iter()
        .filter(|m| !m.description.trim().is_empty())
        .map(|m| {
            let mut keys: Vec<String> = serde_json::from_str::<Vec<String>>(&m.keys)
                .unwrap_or_default()
                .into_iter()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect();
            if keys.is_empty() {
                keys.push(m.name.trim().to_string());
            }
            WorldInfoEntry {
                id: format!("{CAST_BOOK_ID}:{}", m.id),
                book_id: CAST_BOOK_ID.into(),
                keys,
                secondary_keys: vec![],
                content: format!("{}: {}", m.name.trim(), m.description.trim()),
                enabled: true,
                priority: 0,
                constant: m.always_active != 0,
                comment: m.name.clone(),
                category: String::new(),
            }
        })
        .collect()
}

/// 출연진 이름 (대필이 자르는 곳)
pub fn cast_names(members: &[CastMemberRow]) -> Vec<String> {
    members.iter().map(|m| m.name.trim().to_string()).filter(|n| !n.is_empty()).collect()
}

/// 감정 목록 글: 비었으면 빈 글, 있으면 ` (emotions: smile, cry)`
pub fn emotions_text(emotions: &[String]) -> String {
    match emotions.is_empty() {
        true => String::new(),
        false => format!(" (emotions: {})", emotions.join(", ")),
    }
}

/// 다인봇 지시 (프리셋 블록의 `{{multi_char}}` 자리, 5-F-2-1·5-F-2-3). 나오는 출연진이 없으면 None — 지시를 보내지 않는다.
/// 사람마다 그림이 있는 감정 이름을 붙이고(`{{names}}`), 메인 캐릭터는 `char_emotions`(지금 판의 켜진 에셋 키, `{{char_emotions}}`)
pub async fn multi_char_prompt(
    db: &DbPool,
    members: &[CastMemberRow],
    char_emotions: &[String],
    preset: &crate::service::app_prompts::PresetPrompts,
) -> Option<String> {
    if members.is_empty() {
        return None;
    }
    let ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
    let images = db_cast::get_cast_images(db, &ids).await.unwrap_or_default();
    let names: Vec<String> = members
        .iter()
        .map(|m| {
            let mut emotions: Vec<String> = vec![];
            for r in images.iter().filter(|r| r.cast_member_id == m.id && !r.emotion.is_empty()) {
                if !emotions.iter().any(|e| e.eq_ignore_ascii_case(&r.emotion)) {
                    emotions.push(r.emotion.clone());
                }
            }
            format!("{}{}", m.name.trim(), emotions_text(&emotions))
        })
        .collect();
    Some(crate::service::app_prompts::multi_char(
        &names.join(", "),
        &emotions_text(char_emotions),
        preset,
    ))
}

/// 보내기·대필이 함께 쓰는 다인봇 블록: 나오는 출연진이 있으면 `{{multi_char}}` 자리에 이름·감정을 넣는다.
/// `char_emotions`는 메인 캐릭터의 감정(지금 판의 켜진 에셋 키). 출연진 목록을 돌려준다 (대필이 그 이름에서 자름)
pub async fn insert_multi_char(
    db: &DbPool,
    conv: &crate::models::conversation::Conversation,
    char_emotions: &[String],
    preset: &crate::service::app_prompts::PresetPrompts,
    context: &mut crate::models::ai_service::ChatContext,
) -> Vec<CastMemberRow> {
    let cast = active_cast(db, &conv.id, &conv.character_id).await.unwrap_or_default();
    if let Some(rule) = multi_char_prompt(db, &cast, char_emotions, preset).await {
        context.util_prompts.insert("multi_char".into(), rule);
    }
    cast
}

/// 화면용: 대화방의 다인봇 상태와 출연진(꺼진 것·대화방에서 끈 것 포함)·그림
pub async fn room_cast(db: &DbPool, base: &Path, conversation_id: &str) -> Result<RoomCast> {
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await?;
    let (character_enabled, conversation_enabled, enabled) = flags(db, conversation_id, &conv.character_id).await?;
    let (rows, off) = room_rows(db, conversation_id, &conv.character_id).await?;
    let ids: Vec<String> = rows.iter().map(|m| m.id.clone()).collect();
    let images = db_cast::get_cast_images(db, &ids).await?;
    let members = rows
        .into_iter()
        .map(|m| RoomCastMember {
            off_here: off.contains(&m.id),
            images: images
                .iter()
                .filter(|r| r.cast_member_id == m.id)
                .cloned()
                .map(|r| CastMemberImage::from_row(r, base))
                .collect(),
            member: CastMember::from(m),
        })
        .collect();
    Ok(RoomCast {
        character_enabled,
        conversation_enabled,
        enabled,
        members,
    })
}

// ---------------------------------------------------------------------------
// 출연진 만들기·고치기·지우기
// ---------------------------------------------------------------------------

/// 출연진 그림 폴더 (앱 데이터 폴더 기준): 캐릭터 것은 캐릭터 폴더 안(캐릭터와 같이 휴지통·팩으로), 대화방 것은 characters/cast/<대화방 id>/.
/// id에 경로 문자가 있으면 None
pub fn member_dir(m: &CastMemberRow) -> Option<PathBuf> {
    let safe = |s: &str| !s.is_empty() && !s.contains(['/', '\\', '.']);
    if !safe(&m.id) {
        return None;
    }
    match (m.character_id.as_deref(), m.conversation_id.as_deref()) {
        (Some(c), _) if safe(c) => Some(PathBuf::from("characters").join(c).join("cast").join(&m.id)),
        (None, Some(v)) if safe(v) => Some(conversation_dir(v)?.join(&m.id)),
        _ => None,
    }
}

/// 대화방 출연진 그림 폴더 (대화방을 지우면 같이 휴지통으로)
pub fn conversation_dir(conversation_id: &str) -> Option<PathBuf> {
    (!conversation_id.is_empty() && !conversation_id.contains(['/', '\\', '.'])).then(|| PathBuf::from("characters").join("cast").join(conversation_id))
}

fn clean_input(input: &mut CastMemberInput) -> Result<()> {
    input.name = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if input.name.is_empty() {
        return Err(AppError::validation("이름을 적어 주세요", None));
    }
    // 이름은 말머리(`이름|감정:`)에 쓰이므로 형식을 깨는 문자는 못 씀
    if input.name.chars().any(|c| matches!(c, '|' | ':' | '：' | '<' | '>' | '\n')) {
        return Err(AppError::validation("이름에는 | : < > 를 쓸 수 없습니다", None));
    }
    input.description = input.description.trim().to_string();
    input.status = input.status.trim().to_string();
    input.keys = input.keys.iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
    input.character_id = input.character_id.take().filter(|s| !s.is_empty());
    input.conversation_id = input.conversation_id.take().filter(|s| !s.is_empty());
    Ok(())
}

/// 만들기(id 없음)·고치기. 고칠 때 주인은 바꾸지 않는다
pub async fn upsert_member(db: &DbPool, mut input: CastMemberInput) -> Result<CastMember> {
    clean_input(&mut input)?;
    let now = chrono::Utc::now().timestamp_millis();
    let (id, order) = match input.id.clone().filter(|s| !s.is_empty()) {
        Some(id) => {
            let old = db_cast::get_cast_member(db, &id)
                .await
                .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
            input.character_id = old.character_id;
            input.conversation_id = old.conversation_id;
            (id, old.sort_order)
        }
        None => {
            if input.character_id.is_some() == input.conversation_id.is_some() {
                return Err(AppError::validation("출연진은 캐릭터 또는 대화방 하나에 속해야 합니다", None));
            }
            let order = db_cast::next_cast_order(db, input.character_id.as_deref(), input.conversation_id.as_deref()).await?;
            (uuid::Uuid::new_v4().to_string(), order)
        }
    };
    db_cast::upsert_cast_member(db, &id, &input, order, now).await?;
    Ok(db_cast::get_cast_member(db, &id).await?.into())
}

/// 주인 안에서 순서 바꾸기 (주어진 id 순서대로)
pub async fn reorder_members(db: &DbPool, ids: &[String]) -> Result<()> {
    let mut tx = db.begin().await?;
    for (i, id) in ids.iter().enumerate() {
        db_cast::set_cast_order(&mut *tx, id, i as i64).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 지우기: 행(그림 행은 FK로 같이), 그 사람과의 폰 대화, 그림 폴더
pub async fn delete_member(db: &DbPool, base: &Path, id: &str) -> Result<()> {
    let row = db_cast::get_cast_member(db, id)
        .await
        .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
    let mut tx = db.begin().await?;
    sqlx::query(
        "DELETE FROM conversations WHERE mode = 'phone' AND json_valid(meta)
         AND json_extract(meta, '$.phone.contact.kind') = 'cast' AND json_extract(meta, '$.phone.contact.id') = ?",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    db_cast::delete_cast_member(&mut *tx, id).await?;
    tx.commit().await?;
    if let Some(d) = member_dir(&row) {
        let _ = std::fs::remove_dir_all(base.join(d));
    }
    Ok(())
}

/// 대화방 분기: 대화방 출연진(그림 파일째)과 대화방에서 끈 캐릭터 출연진을 새 대화방으로 복사.
/// 돌려주는 값은 (옛 id → 새 id): 딸린 폰 대화의 상대를 새 출연진으로 바꿀 때 쓴다
pub async fn copy_room_cast(db: &DbPool, base: &Path, src: &str, dst: &str) -> Result<std::collections::HashMap<String, String>> {
    let mut map = std::collections::HashMap::new();
    let now = chrono::Utc::now().timestamp_millis();
    for off in db_cast::list_cast_off(db, src).await? {
        db_cast::set_cast_off(db, dst, &off, true, now).await?;
    }
    let members = db_cast::list_conversation_cast(db, src).await?;
    let ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
    let images = db_cast::get_cast_images(db, &ids).await?;
    for m in members {
        let new_id = uuid::Uuid::new_v4().to_string();
        let input = CastMemberInput {
            id: None,
            character_id: None,
            conversation_id: Some(dst.to_string()),
            name: m.name.clone(),
            description: m.description.clone(),
            avatar: m.avatar.clone(),
            avatar_fit: m.avatar_fit.clone(),
            color: m.color.clone(),
            status: m.status.clone(),
            always_active: m.always_active != 0,
            keys: serde_json::from_str(&m.keys).unwrap_or_default(),
            enabled: m.enabled != 0,
        };
        db_cast::upsert_cast_member(db, &new_id, &input, m.sort_order, now).await?;
        map.insert(m.id.clone(), new_id.clone());
        let new_row = db_cast::get_cast_member(db, &new_id).await?;
        let (Some(from_dir), Some(to_dir)) = (member_dir(&m), member_dir(&new_row)) else {
            continue;
        };
        for img in images.iter().filter(|r| r.cast_member_id == m.id) {
            let moved = |p: &str| -> Option<String> {
                let rel = Path::new(p).strip_prefix(&from_dir).ok()?;
                let to = to_dir.join(rel);
                std::fs::create_dir_all(base.join(&to).parent()?).ok()?;
                std::fs::copy(base.join(p), base.join(&to)).ok()?;
                Some(to.to_string_lossy().replace('\\', "/"))
            };
            let Some(file_path) = moved(&img.file_path) else { continue };
            db_cast::upsert_cast_image(
                db,
                &CastMemberImageRow {
                    id: uuid::Uuid::new_v4().to_string(),
                    cast_member_id: new_id.clone(),
                    file_path,
                    thumb_path: img.thumb_path.as_deref().and_then(moved),
                    ..img.clone()
                },
            )
            .await?;
        }
    }
    Ok(map)
}

// ---------------------------------------------------------------------------
// 로어북 → 출연진 가져오기
// ---------------------------------------------------------------------------

/// (id, 책 id, 책 이름, 키워드 JSON, 내용, 상시, 켜짐, 제목, 분류)
type CandidateRow = (String, String, String, Option<String>, String, i64, i64, String, String);

/// 가져올 수 있는 로어북 항목: 캐릭터면 그 캐릭터의 로어북, 대화방이면 보낼 때와 같은 범위(대화·캐릭터·페르소나 로어북). 꺼진 항목도
pub async fn lorebook_candidates(db: &DbPool, character_id: Option<&str>, conversation_id: Option<&str>) -> Result<Vec<CastCandidate>> {
    let (conv, character, persona) = match (conversation_id, character_id) {
        (Some(c), _) => {
            let conv = crate::db::conversation::get_conversation(db, c).await?;
            let persona = crate::db::conversation::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
            (c.to_string(), conv.character_id, persona)
        }
        (None, Some(ch)) => (String::new(), ch.to_string(), String::new()),
        (None, None) => return Err(AppError::validation("출연진은 캐릭터 또는 대화방 하나에 속해야 합니다", None)),
    };
    let rows: Vec<CandidateRow> = sqlx::query_as(
        r#"
        SELECT e.id, e.book_id, b.name, e.keys, e.content, e.constant, e.enabled, COALESCE(e.comment, ''), e.category
        FROM worldinfo_entries e JOIN worldinfo_books b ON b.id = e.book_id
        WHERE e.book_id IN (
            SELECT j.value FROM conversations c,
                 json_each(CASE WHEN json_valid(c.world_info_ids) THEN c.world_info_ids ELSE '[]' END) j
            WHERE c.id = ?
            UNION SELECT book_id FROM character_worldinfo WHERE character_id = ?
            UNION SELECT book_id FROM persona_worldinfo WHERE persona_id = ?
        )
        ORDER BY b.name, e.priority DESC, e.rowid
        "#,
    )
    .bind(&conv)
    .bind(&character)
    .bind(&persona)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, book_id, book_name, keys, content, constant, enabled, comment, category)| {
            let keys: Vec<String> = keys.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default();
            CastCandidate {
                name: candidate_name(&comment, &keys),
                category,
                id,
                book_id,
                book_name,
                keys,
                content,
                constant: constant != 0,
                enabled: enabled != 0,
            }
        })
        .collect())
}

/// 로어북 항목 → 출연진 이름: 제목 → 첫 키워드, 말머리를 깨는 문자는 빼고
pub fn candidate_name(comment: &str, keys: &[String]) -> String {
    let raw = [comment.trim(), keys.first().map(|k| k.trim()).unwrap_or_default()]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    let cleaned: String = raw
        .chars()
        .map(|c| if matches!(c, '|' | ':' | '：' | '<' | '>' | '\n') { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect()
}

/// 가져온 뒤 원본 로어북 항목을 어떻게 할지
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum CastSourceAction {
    /// 그대로 둠 (설명이 두 번 들어갈 수 있음)
    Keep,
    /// 끔
    Disable,
    /// 지움
    Delete,
}

/// 로어북 항목들을 출연진으로: 이름 = 제목 → 첫 키워드, 설명 = 내용, 키워드·상시는 그대로. 한 트랜잭션
pub async fn import_from_lorebook(
    db: &DbPool,
    character_id: Option<String>,
    conversation_id: Option<String>,
    entry_ids: &[String],
    action: CastSourceAction,
) -> Result<Vec<CastMember>> {
    let owner = CastMemberInput {
        id: None,
        character_id: character_id.filter(|s| !s.is_empty()),
        conversation_id: conversation_id.filter(|s| !s.is_empty()),
        name: String::new(),
        description: String::new(),
        avatar: None,
        avatar_fit: None,
        color: None,
        status: String::new(),
        always_active: false,
        keys: vec![],
        enabled: true,
    };
    if owner.character_id.is_some() == owner.conversation_id.is_some() {
        return Err(AppError::validation("출연진은 캐릭터 또는 대화방 하나에 속해야 합니다", None));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut tx = db.begin().await?;
    let mut order = db_cast::next_cast_order(&mut *tx, owner.character_id.as_deref(), owner.conversation_id.as_deref()).await?;
    let mut ids = vec![];
    for entry_id in entry_ids {
        let Some(row) = sqlx::query_as::<_, crate::models::conversation::WorldInfoEntryRow>(
            "SELECT id, book_id, keys, secondary_keys, content, enabled, priority, constant, comment, category FROM worldinfo_entries WHERE id = ?",
        )
        .bind(entry_id)
        .fetch_optional(&mut *tx)
        .await?
        else {
            continue;
        };
        let e = WorldInfoEntry::from(row);
        let name = candidate_name(&e.comment, &e.keys);
        if name.is_empty() {
            continue;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let input = CastMemberInput {
            name: name.clone(),
            description: e.content.trim().to_string(),
            always_active: e.constant,
            // 이름과 같은 키워드 하나뿐이면 비워 둔다 (비면 이름이 키워드)
            keys: if e.keys.len() == 1 && e.keys[0].trim() == name {
                vec![]
            } else {
                e.keys.clone()
            },
            ..owner.clone()
        };
        db_cast::upsert_cast_member(&mut *tx, &id, &input, order, now).await?;
        order += 1;
        ids.push(id);
        match action {
            CastSourceAction::Keep => {}
            CastSourceAction::Disable => {
                sqlx::query("UPDATE worldinfo_entries SET enabled = 0 WHERE id = ?")
                    .bind(&e.id)
                    .execute(&mut *tx)
                    .await?;
            }
            CastSourceAction::Delete => {
                crate::db::conversation::delete_worldinfo_entry(&mut *tx, &e.id).await?;
            }
        }
    }
    tx.commit().await?;
    let mut out = vec![];
    for id in ids {
        out.push(db_cast::get_cast_member(db, &id).await?.into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 출연진 그림: 감정 이름별
// ---------------------------------------------------------------------------

/// 감정 이름 정리: 빈 글 = 기본 그림. `|`·`:`·태그 문자는 형식(`이름|감정:`)을 깨므로 못 씀
pub fn normalize_emotion(raw: &str) -> Result<String> {
    let e = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if e.chars().any(|c| matches!(c, '|' | ':' | '：' | '<' | '>' | '/' | '\\' | ',')) {
        return Err(AppError::validation("감정 이름에는 | : < > / \\ , 를 쓸 수 없습니다", None));
    }
    if e.chars().count() > 40 {
        return Err(AppError::validation("감정 이름은 40자 이하로 정해 주세요", None));
    }
    Ok(e)
}

pub async fn list_images(db: &DbPool, base: &Path, member_ids: &[String]) -> Result<Vec<CastMemberImage>> {
    Ok(db_cast::get_cast_images(db, member_ids)
        .await?
        .into_iter()
        .map(|r| CastMemberImage::from_row(r, base))
        .collect())
}

/// 그림 넣기: 감정 이름은 파일 이름(SillyTavern 표정 스프라이트처럼 `smile.png` → smile). 같은 감정이 있으면 그 그림을 바꿈
pub async fn add_images(db: &DbPool, base: &Path, member_id: &str, paths: &[PathBuf]) -> Result<Vec<CastMemberImage>> {
    let member = db_cast::get_cast_member(db, member_id)
        .await
        .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
    let dir = member_dir(&member).ok_or_else(|| AppError::validation("잘못된 출연진 id", None))?;
    let mut existing_rows = db_cast::get_cast_images(db, &[member_id.to_string()]).await?;
    let mut next_order = db_cast::next_cast_image_order(db, member_id).await?;
    let mut out = vec![];
    for source in paths {
        let emotion = normalize_emotion(&key_from_path(source)).unwrap_or_default();
        let existing_idx = existing_rows.iter().position(|r| r.emotion.eq_ignore_ascii_case(&emotion));
        let existing = existing_idx.map(|i| existing_rows[i].clone());
        let id = existing.as_ref().map(|r| r.id.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let (file_path, thumb_path) = {
            let (base, dir, id, source) = (base.to_path_buf(), dir.clone(), id.clone(), source.clone());
            tokio::task::spawn_blocking(move || store_image_in(&base, &dir, &id, &source))
                .await
                .map_err(|e| AppError::internal(e.to_string()))??
        };
        let now = chrono::Utc::now().timestamp_millis();
        let sort_order = match &existing {
            Some(r) => r.sort_order,
            None => {
                let o = next_order;
                next_order += 1;
                o
            }
        };
        let row = CastMemberImageRow {
            id,
            cast_member_id: member_id.to_string(),
            // 바꿀 때는 원래 감정 이름(대소문자 포함)을 그대로
            emotion: existing.as_ref().map(|r| r.emotion.clone()).unwrap_or(emotion),
            file_path,
            thumb_path: Some(thumb_path),
            sort_order,
            created_at: existing.as_ref().map(|r| r.created_at).unwrap_or(now),
            updated_at: now,
        };
        if let Some(i) = existing_idx {
            existing_rows[i] = row.clone();
        } else {
            existing_rows.push(row.clone());
        }
        db_cast::upsert_cast_image(db, &row).await?;
        out.push(CastMemberImage::from_row(row, base));
    }
    Ok(out)
}

/// 감정 이름 바꾸기 (같은 출연진에 같은 이름이 있으면 거절)
pub async fn set_image_emotion(db: &DbPool, base: &Path, id: &str, emotion: &str) -> Result<CastMemberImage> {
    let mut row = db_cast::get_cast_image(db, id).await?;
    let emotion = normalize_emotion(emotion)?;
    if db_cast::cast_emotion_exists(db, &row.cast_member_id, &emotion, Some(id)).await? {
        return Err(AppError::validation(format!("이 인물에 이미 같은 감정이 있습니다: {emotion}"), None));
    }
    row.emotion = emotion;
    row.updated_at = chrono::Utc::now().timestamp_millis();
    db_cast::upsert_cast_image(db, &row).await?;
    Ok(CastMemberImage::from_row(row, base))
}

pub async fn delete_image(db: &DbPool, base: &Path, id: &str) -> Result<()> {
    let row = db_cast::get_cast_image(db, id).await?;
    db_cast::delete_cast_image(db, id).await?;
    remove_image_files(base, &[&row.file_path, row.thumb_path.as_deref().unwrap_or_default()]);
    Ok(())
}

#[cfg(test)]
#[path = "cast_tests.rs"]
mod tests;
