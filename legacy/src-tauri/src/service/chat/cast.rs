//! 다인봇 출연진 (M46, ADR-023): 캐릭터 또는 대화방이 갖는 등장인물.
//!
//! 대화방의 출연진 = 그 대화방 캐릭터의 출연진(대화방에서 끈 것 빼고) + 대화방 출연진. 보낼 때마다 다시 모은다(실시간 합집합).
//! 다인봇 스위치(캐릭터 값, 대화방이 덮어쓸 수 있음)가 켜져 있을 때만
//! - 다인봇 지시(`{{multi_char}}`)에 켜진 출연진의 이름·감정을 알리고,
//! - 출연진 설명을 월드인포 항목처럼 넣는다(`always_active`면 늘, 아니면 `keys`가 최근 기록에 나올 때 — 로어북과 같은 규칙·예산),
//! - 대필은 그 이름들에서 자른다(5-D-1).
//!
//! 출연진의 감정 그림은 대화방 캐릭터의 에셋에 있다 (M47-4): 키가 `이름_감정`·`이름-감정`·`이름`이면 그 사람의 것 (`split_asset_key`).

use crate::{
    db::{cast as db_cast, conn::DbPool},
    error::{AppError, Result},
    models::{
        cast::{CastCandidate, CastMember, CastMemberInput, CastMemberRow, RoomCast, RoomCastMember},
        conversation::WorldInfoEntry,
    },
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

/// 지금 대화방에 나오는 출연진: 폰 대화면 없음. 켜진 것만, 대화방에서 끈 것 빼고, 같은 이름은 한 번 (있으면 다인봇, M48-3)
pub async fn active_cast(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<Vec<CastMemberRow>> {
    if is_phone(db, conversation_id).await? {
        return Ok(vec![]);
    }
    let (rows, off) = room_rows(db, conversation_id, character_id).await?;
    Ok(dedupe_by_name(rows.into_iter().filter(|m| m.enabled != 0 && !off.contains(&m.id)).collect()))
}

/// 대화방 폰의 출연진 연락처: 켜진 것만, 대화방에서 끈 것 빼고 (이름이 같아도 다른 출연진이면 모두 표시)
pub async fn phone_cast(db: &DbPool, conversation_id: &str, character_id: &str) -> Result<Vec<CastMemberRow>> {
    let (rows, off) = room_rows(db, conversation_id, character_id).await?;
    Ok(rows.into_iter().filter(|m| m.enabled != 0 && !off.contains(&m.id)).collect())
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

/// 에셋 키에서 이 사람으로 볼 이름들: 이름과 별칭 (M48-4)
pub fn asset_names(m: &CastMemberRow) -> Vec<String> {
    let mut out = vec![m.name.trim().to_string()];
    out.extend(
        serde_json::from_str::<Vec<String>>(&m.aliases)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.trim().to_string()),
    );
    out.retain(|n| !n.is_empty());
    out
}

/// 사람마다 여러 이름(이름·별칭)일 때 에셋 키에서 사람 떼기: (사람 순번, 감정)
pub fn split_person(key: &str, people: &[Vec<String>]) -> Option<(usize, String)> {
    let mut names = vec![];
    let mut owner = vec![];
    for (i, p) in people.iter().enumerate() {
        for n in p {
            names.push(n.clone());
            owner.push(i);
        }
    }
    split_asset_key(key, &names).map(|(i, e)| (owner[i], e))
}

/// 감정 목록 글: 비었으면 빈 글, 있으면 ` (emotions: smile, cry)`
pub fn emotions_text(emotions: &[String]) -> String {
    match emotions.is_empty() {
        true => String::new(),
        false => format!(" (emotions: {})", emotions.join(", ")),
    }
}

/// 에셋 키에서 사람 이름 떼기 (M47-4): `이름_감정`·`이름-감정`·`이름 감정` → (이름 순번, 감정), `이름`만 → (순번, 빈 감정 = 기본 그림).
/// 대소문자를 무시하고 긴 이름부터 맞춘다. 이름 바로 뒤가 끝이거나 글자·숫자가 아닐 때만 (그래야 "민"이 `민수_smile`에 걸리지 않음).
/// 프런트 `castLook.ts`의 `splitAssetKey`와 같은 규칙
pub fn split_asset_key(key: &str, names: &[String]) -> Option<(usize, String)> {
    let mut order: Vec<usize> = (0..names.len()).filter(|&i| !names[i].trim().is_empty()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(names[i].trim().chars().count()));
    let key = key.trim();
    'names: for i in order {
        let mut rest = key.char_indices();
        for nc in names[i].trim().chars() {
            match rest.next() {
                Some((_, kc)) if kc.to_lowercase().eq(nc.to_lowercase()) => {}
                _ => continue 'names,
            }
        }
        let tail = rest.next().map(|(at, _)| &key[at..]).unwrap_or("");
        if tail.chars().next().is_some_and(char::is_alphanumeric) {
            continue;
        }
        return Some((i, tail.trim_start_matches(|c: char| !c.is_alphanumeric()).trim().to_string()));
    }
    None
}

/// 감정 목록 넣기 (대소문자만 다른 것은 한 번)
fn push_emotion(list: &mut Vec<String>, e: String) {
    if !e.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
        list.push(e);
    }
}

/// 다인봇 지시 (프리셋 블록의 `{{multi_char}}` 자리, 5-F-2-1·5-F-2-3). 나오는 출연진이 없으면 None — 지시를 보내지 않는다.
/// `asset_keys`는 메인 캐릭터의 에셋 키(지금 판의 켜진 것): 출연진 이름이 붙은 키는 그 사람의 감정(`{{names}}`),
/// 나머지는 메인 캐릭터의 감정(`{{char_emotions}}`, `메인이름_감정`이면 이름을 뗀 것)
pub fn multi_char_prompt(
    members: &[CastMemberRow],
    char_name: &str,
    asset_keys: &[String],
    preset: &crate::service::app_prompts::PresetPrompts,
) -> Option<String> {
    if members.is_empty() {
        return None;
    }
    let mut people: Vec<Vec<String>> = vec![vec![char_name.trim().to_string()]];
    people.extend(members.iter().map(asset_names));
    let mut emotions: Vec<Vec<String>> = vec![vec![]; people.len()];
    for key in asset_keys {
        match split_person(key, &people) {
            Some((i, e)) => push_emotion(&mut emotions[i], e),
            None => push_emotion(&mut emotions[0], key.trim().to_string()),
        }
    }
    let list: Vec<String> = members
        .iter()
        .enumerate()
        .map(|(i, m)| format!("{}{}", m.name.trim(), emotions_text(&emotions[i + 1])))
        .collect();
    Some(crate::service::app_prompts::multi_char(&list.join(", "), &emotions_text(&emotions[0]), preset))
}

/// 대화방 출연진 에셋인지 (`<cg>` 목록에서 뺄 것): 출연진 이름이 붙은 키. 메인 캐릭터 이름이 더 길게 맞으면 메인 것
pub fn is_cast_asset(key: &str, char_name: &str, cast_names: &[String]) -> bool {
    if cast_names.is_empty() {
        return false;
    }
    let mut names = vec![char_name.to_string()];
    names.extend(cast_names.iter().cloned());
    matches!(split_asset_key(key, &names), Some((i, _)) if i > 0)
}

/// 대화방에 있는 모든 출연진 이름과 별칭 (꺼진 것 포함 — 그 사람의 에셋은 메인 캐릭터 `<cg>`가 아님)
pub async fn room_cast_names(db: &DbPool, conversation_id: &str, character_id: &str) -> Vec<String> {
    room_rows(db, conversation_id, character_id)
        .await
        .map(|(rows, _)| rows.iter().flat_map(asset_names).collect())
        .unwrap_or_default()
}

/// 보내기·대필이 함께 쓰는 다인봇 블록: 나오는 출연진이 있으면 `{{multi_char}}` 자리에 이름·감정을 넣는다.
/// `asset_keys`는 메인 캐릭터의 에셋 키(지금 판의 켜진 것). 출연진 목록을 돌려준다 (대필이 그 이름에서 자름)
pub async fn insert_multi_char(
    db: &DbPool,
    conv: &crate::models::conversation::Conversation,
    asset_keys: &[String],
    preset: &crate::service::app_prompts::PresetPrompts,
    context: &mut crate::models::ai_service::ChatContext,
) -> Vec<CastMemberRow> {
    let cast = active_cast(db, &conv.id, &conv.character_id).await.unwrap_or_default();
    let char_name = context.char_name.clone().unwrap_or_default();
    if let Some(rule) = multi_char_prompt(&cast, &char_name, asset_keys, preset) {
        context.util_prompts.insert("multi_char".into(), rule);
    }
    cast
}

/// 화면용: 대화방의 다인봇 상태와 출연진(꺼진 것·대화방에서 끈 것 포함)
pub async fn room_cast(db: &DbPool, conversation_id: &str) -> Result<RoomCast> {
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await?;
    let enabled = !active_cast(db, conversation_id, &conv.character_id).await?.is_empty();
    let (rows, off) = room_rows(db, conversation_id, &conv.character_id).await?;
    let members = rows
        .into_iter()
        .map(|m| RoomCastMember {
            off_here: off.contains(&m.id),
            member: CastMember::from(m),
        })
        .collect();
    Ok(RoomCast { enabled, members })
}

// ---------------------------------------------------------------------------
// 출연진 만들기·고치기·지우기
// ---------------------------------------------------------------------------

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
    input.aliases = input.aliases.iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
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

/// 지우면 같이 지워질 폰 대화 수 (지우기 확인 창에 보임, M47-5)
pub async fn phone_chat_count(db: &DbPool, id: &str) -> Result<u32> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM conversations WHERE mode = 'phone' AND json_valid(meta)
         AND json_extract(meta, '$.phone.contact.kind') = 'cast' AND json_extract(meta, '$.phone.contact.id') = ?",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(n as u32)
}

/// 지우기: 행과 그 사람과의 폰 대화
pub async fn delete_member(db: &DbPool, id: &str) -> Result<()> {
    db_cast::get_cast_member(db, id)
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
    Ok(())
}

/// 대화방 분기: 대화방 출연진과 대화방에서 끈 캐릭터 출연진, 대화방 몫 일과를 새 대화방으로 복사.
/// 돌려주는 값은 (옛 id → 새 id): 딸린 폰 대화의 상대를 새 출연진으로 바꿀 때 쓴다
pub async fn copy_room_cast(conn: &mut sqlx::SqliteConnection, src: &str, dst: &str) -> Result<std::collections::HashMap<String, String>> {
    let mut map = std::collections::HashMap::new();
    let now = chrono::Utc::now().timestamp_millis();
    for off in db_cast::list_cast_off(&mut *conn, src).await? {
        db_cast::set_cast_off(&mut *conn, dst, &off, true, now).await?;
    }
    for m in db_cast::list_conversation_cast(&mut *conn, src).await? {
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
            aliases: serde_json::from_str(&m.aliases).unwrap_or_default(),
            enabled: m.enabled != 0,
        };
        db_cast::upsert_cast_member(&mut *conn, &new_id, &input, m.sort_order, now).await?;
        // 대화방 출연진의 일과가 있으면 새 id로 복사
        let old_key = format!("cast:{}", m.id);
        let new_key = format!("cast:{new_id}");
        sqlx::query(
            "INSERT OR IGNORE INTO phone_schedules (character_id, slots_json, updated_at, override_json, prev_slots_json)
             SELECT ?, slots_json, ?, override_json, prev_slots_json FROM phone_schedules WHERE character_id = ?",
        )
        .bind(&new_key)
        .bind(now)
        .bind(&old_key)
        .execute(&mut *conn)
        .await?;
        map.insert(m.id, new_id);
    }
    // 캐릭터 출연진의 이 대화방 몫 일과(`cast:<id>@<대화방>`, M97-12)도 새 대화방 몫으로
    let (src_tail, dst_tail) = (format!("@{src}"), format!("@{dst}"));
    sqlx::query(
        "INSERT OR IGNORE INTO phone_schedules (character_id, slots_json, updated_at, override_json, prev_slots_json)
         SELECT substr(character_id, 1, length(character_id) - length(?)) || ?, slots_json, ?, override_json, prev_slots_json
         FROM phone_schedules WHERE character_id LIKE 'cast:%' AND substr(character_id, -length(?)) = ?",
    )
    .bind(&src_tail)
    .bind(&dst_tail)
    .bind(now)
    .bind(&src_tail)
    .bind(&src_tail)
    .execute(&mut *conn)
    .await?;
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
        aliases: vec![],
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

#[cfg(test)]
#[path = "cast_tests.rs"]
mod tests;
