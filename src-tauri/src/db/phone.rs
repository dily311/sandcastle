//! 폰 화면: 주인(페르소나·캐릭터)별 연락처
use sqlx::{Error, SqlitePool};

use crate::models::conversation::{ChatPhoneContact, PhoneContact, PhoneCustomContact, PhoneCustomContactInput};

/// 주인이나 연락처 하나 (종류 + id)
#[derive(Debug, Clone, Copy)]
pub struct Who<'a> {
    pub kind: &'a str,
    pub id: &'a str,
}

pub fn valid_kind(kind: &str) -> bool {
    matches!(kind, "persona" | "character")
}

pub async fn list_contacts(pool: &SqlitePool, owner: Who<'_>) -> Result<Vec<PhoneContact>, Error> {
    sqlx::query_as::<_, PhoneContact>("SELECT * FROM phone_links WHERE owner_kind = ? AND owner_id = ? ORDER BY sort_order, created_at")
        .bind(owner.kind)
        .bind(owner.id)
        .fetch_all(pool)
        .await
}

/// 이미 있으면 그대로 둔다
pub async fn add_contact(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>) -> Result<PhoneContact, Error> {
    let next: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM phone_links WHERE owner_kind = ? AND owner_id = ?")
        .bind(owner.kind)
        .bind(owner.id)
        .fetch_one(pool)
        .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO phone_links (owner_kind, owner_id, contact_kind, contact_id, status, sort_order, created_at)
         VALUES (?, ?, ?, ?, '', ?, ?)",
    )
    .bind(owner.kind)
    .bind(owner.id)
    .bind(contact.kind)
    .bind(contact.id)
    .bind(next)
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(pool)
    .await?;
    sqlx::query_as::<_, PhoneContact>("SELECT * FROM phone_links WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .fetch_one(pool)
        .await
}

pub async fn remove_contact(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>) -> Result<bool, Error> {
    let r = sqlx::query("DELETE FROM phone_links WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 캐릭터의 수다스러움 (ADR-038 ③, 0~100, 기본 50). 캐릭터가 없으면 50
pub async fn get_character_talkativeness(pool: &SqlitePool, character_id: &str) -> Result<i64, Error> {
    Ok(sqlx::query_scalar("SELECT talkativeness FROM characters WHERE id = ?")
        .bind(character_id)
        .fetch_optional(pool)
        .await?
        .unwrap_or(50))
}

/// 수다스러움 정하기 (0~100으로 자름)
pub async fn set_character_talkativeness(pool: &SqlitePool, character_id: &str, value: i64) -> Result<bool, Error> {
    let r = sqlx::query("UPDATE characters SET talkativeness = ? WHERE id = ?")
        .bind(value.clamp(0, 100))
        .bind(character_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 선톡 허용 (연락처마다, 기본 꺼짐)
pub async fn set_proactive(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>, on: bool) -> Result<bool, Error> {
    let r = sqlx::query("UPDATE phone_links SET proactive = ? WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(on)
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 캐릭터의 스케줄 칸 (없으면 빈 목록)
pub async fn get_phone_schedules(pool: &SqlitePool, character_id: &str) -> Result<Vec<crate::service::chat::schedule::ScheduleSlot>, Error> {
    let raw: Option<String> = sqlx::query_scalar("SELECT slots_json FROM phone_schedules WHERE character_id = ?")
        .bind(character_id)
        .fetch_optional(pool)
        .await?;
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default())
}

/// 스케줄 저장 (빈 목록이면 지움 — 스케줄 없는 캐릭터)
pub async fn upsert_phone_schedules(pool: &SqlitePool, character_id: &str, slots: &[crate::service::chat::schedule::ScheduleSlot]) -> Result<(), Error> {
    if slots.is_empty() {
        sqlx::query("DELETE FROM phone_schedules WHERE character_id = ?")
            .bind(character_id)
            .execute(pool)
            .await?;
        return Ok(());
    }
    let json = serde_json::to_string(slots).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO phone_schedules (character_id, slots_json, updated_at) VALUES (?, ?, ?)
         ON CONFLICT(character_id) DO UPDATE SET slots_json = excluded.slots_json, updated_at = excluded.updated_at",
    )
    .bind(character_id)
    .bind(json)
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_status(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>, status: &str) -> Result<bool, Error> {
    let r = sqlx::query("UPDATE phone_links SET status = ? WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(status)
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 선톡 후보 연락처 (5-A-7): 선톡을 켠 페르소나 폰의 캐릭터 연락처 (일과는 없어도 됨 — ADR-038)
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProactiveLinkRow {
    pub owner_id: String,
    pub contact_id: String,
    /// 상대 캐릭터의 수다스러움
    pub talkativeness: i64,
    pub last_proactive_at: Option<i64>,
}

pub async fn get_all_proactive_links(pool: &SqlitePool) -> Result<Vec<ProactiveLinkRow>, Error> {
    sqlx::query_as(
        "SELECT l.owner_id, l.contact_id, c.talkativeness, l.last_proactive_at FROM phone_links l
         JOIN characters c ON c.id = l.contact_id
         WHERE l.proactive = 1 AND l.owner_kind = 'persona' AND l.contact_kind = 'character'",
    )
    .fetch_all(pool)
    .await
}

/// 선톡을 보낸(또는 보내려 한) 시각 — 실패해도 남겨 같은 연락처에 곧바로 다시 보내지 않는다
pub async fn set_last_proactive_at(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>, at: i64) -> Result<(), Error> {
    sqlx::query("UPDATE phone_links SET last_proactive_at = ? WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(at)
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .execute(pool)
        .await?;
    Ok(())
}

/// [since, until) 사이에 보이는(보일) 선톡 메시지 수를 캐릭터별로 (하루 상한). 미리 쓴 선톡은 보일 시각(`deliverAt`)의 날에 센다
pub async fn get_proactive_counts_since(pool: &SqlitePool, since: i64, until: i64) -> Result<Vec<(String, i64)>, Error> {
    sqlx::query_as(
        "SELECT c.character_id, COUNT(*) FROM messages m JOIN conversations c ON c.id = m.conversation_id
         WHERE m.role = 'assistant' AND COALESCE(json_extract(m.meta, '$.info.deliverAt'), m.created_at) >= ?
           AND COALESCE(json_extract(m.meta, '$.info.deliverAt'), m.created_at) < ?
           AND json_extract(m.meta, '$.info.proactive') = 1 AND c.character_id IS NOT NULL
         GROUP BY c.character_id",
    )
    .bind(since)
    .bind(until)
    .fetch_all(pool)
    .await
}

/// 아직 보이지 않은 미리 쓴 선톡 (5-A-6): (메시지 id, 대화 id, 캐릭터 id, 보일 시각). 보일 시각 순
pub async fn get_all_pending_proactive(pool: &SqlitePool, now: i64) -> Result<Vec<(String, String, Option<String>, i64)>, Error> {
    sqlx::query_as(
        "SELECT m.id, m.conversation_id, c.character_id, json_extract(m.meta, '$.info.deliverAt') AS at
         FROM messages m JOIN conversations c ON c.id = m.conversation_id
         WHERE m.role = 'assistant' AND json_extract(m.meta, '$.info.proactive') = 1 AND json_extract(m.meta, '$.info.deliverAt') > ?
         ORDER BY at",
    )
    .bind(now)
    .fetch_all(pool)
    .await
}

/// 캐릭터와의 페르소나 폰 대화 (캐릭터 폰·읽기 모드 제외): (대화 id, 대화의 페르소나 id, 마지막 메시지가 답을 받지 못한 선톡인가). 최근 대화부터
pub async fn get_phone_conversations_of(pool: &SqlitePool, character_id: &str) -> Result<Vec<(String, Option<String>, bool)>, Error> {
    sqlx::query_as(
        "SELECT c.id, c.persona_id,
                COALESCE((SELECT m.role = 'assistant' AND json_extract(m.meta, '$.info.proactive') = 1
                          FROM messages m WHERE m.conversation_id = c.id ORDER BY m.seq DESC LIMIT 1), 0)
         FROM conversations c
         WHERE c.mode = 'phone' AND c.character_id = ? AND c.read_mode = 0 AND json_extract(c.meta, '$.phone.owner') IS NULL
           AND c.host_conversation_id IS NULL
         ORDER BY c.updated_at DESC",
    )
    .bind(character_id)
    .fetch_all(pool)
    .await
}

/// 오늘 잠깐 바꾼 일과 (5-J-5)
pub async fn get_phone_schedule_override(pool: &SqlitePool, character_id: &str) -> Result<Option<crate::service::chat::schedule::ScheduleOverride>, Error> {
    let raw: Option<Option<String>> = sqlx::query_scalar("SELECT override_json FROM phone_schedules WHERE character_id = ?")
        .bind(character_id)
        .fetch_optional(pool)
        .await?;
    Ok(raw.flatten().and_then(|j| serde_json::from_str(&j).ok()))
}

/// 오늘 잠깐 바꾸기 저장 (일과가 있을 때만 — 없으면 false)
pub async fn set_phone_schedule_override(
    pool: &SqlitePool,
    character_id: &str,
    over: Option<&crate::service::chat::schedule::ScheduleOverride>,
) -> Result<bool, Error> {
    let json = over.map(|o| serde_json::to_string(o).unwrap_or_default());
    let r = sqlx::query("UPDATE phone_schedules SET override_json = ?, updated_at = ? WHERE character_id = ?")
        .bind(json)
        .bind(chrono::Utc::now().timestamp_millis())
        .bind(character_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// AI가 주간 일과를 바꿈: 이전 일과를 남긴다 (한 단계 되돌리기). 일과가 없으면 false
pub async fn replace_phone_schedules_keep_prev(
    pool: &SqlitePool,
    character_id: &str,
    slots: &[crate::service::chat::schedule::ScheduleSlot],
) -> Result<bool, Error> {
    let json = serde_json::to_string(slots).unwrap_or_else(|_| "[]".into());
    let r = sqlx::query("UPDATE phone_schedules SET prev_slots_json = slots_json, slots_json = ?, updated_at = ? WHERE character_id = ?")
        .bind(json)
        .bind(chrono::Utc::now().timestamp_millis())
        .bind(character_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 이전 일과로 되돌리기 (남은 것이 있을 때만)
pub async fn restore_phone_schedules_prev(pool: &SqlitePool, character_id: &str) -> Result<bool, Error> {
    let r = sqlx::query(
        "UPDATE phone_schedules SET slots_json = prev_slots_json, prev_slots_json = NULL, updated_at = ? WHERE character_id = ? AND prev_slots_json IS NOT NULL",
    )
    .bind(chrono::Utc::now().timestamp_millis())
    .bind(character_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// 되돌릴 이전 일과가 있는가
pub async fn has_phone_schedule_prev(pool: &SqlitePool, character_id: &str) -> Result<bool, Error> {
    let v: Option<i64> = sqlx::query_scalar("SELECT 1 FROM phone_schedules WHERE character_id = ? AND prev_slots_json IS NOT NULL")
        .bind(character_id)
        .fetch_optional(pool)
        .await?;
    Ok(v.is_some())
}

// ---------------------------------------------------------------------------
// 커스텀 연락처 (캐릭터 카드가 아닌 인물)
// ---------------------------------------------------------------------------

pub async fn get_custom_contact(pool: &SqlitePool, id: &str) -> Result<PhoneCustomContact, Error> {
    sqlx::query_as::<_, PhoneCustomContact>("SELECT * FROM phone_custom_contacts WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
}

/// 대화방 소속 커스텀 연락처
pub async fn list_custom_contacts_of_host(pool: &SqlitePool, host_conversation_id: &str) -> Result<Vec<PhoneCustomContact>, Error> {
    sqlx::query_as::<_, PhoneCustomContact>("SELECT * FROM phone_custom_contacts WHERE host_conversation_id = ? ORDER BY sort_order, created_at")
        .bind(host_conversation_id)
        .fetch_all(pool)
        .await
}

/// 전역 폰 주인의 커스텀 연락처 (대화방 소속 제외)
pub async fn list_custom_contacts_of_owner(pool: &SqlitePool, owner: Who<'_>) -> Result<Vec<PhoneCustomContact>, Error> {
    sqlx::query_as::<_, PhoneCustomContact>(
        "SELECT * FROM phone_custom_contacts WHERE host_conversation_id IS NULL AND owner_kind = ? AND owner_id = ? ORDER BY sort_order, created_at",
    )
    .bind(owner.kind)
    .bind(owner.id)
    .fetch_all(pool)
    .await
}

/// 만들기(id 없음) 또는 고치기. 고칠 때 소속(대화방·주인)은 바꾸지 않는다
pub async fn upsert_custom_contact(pool: &SqlitePool, input: &PhoneCustomContactInput, owner: Who<'_>) -> Result<PhoneCustomContact, Error> {
    let now = chrono::Utc::now().timestamp_millis();
    let id = match input.id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => {
            sqlx::query("UPDATE phone_custom_contacts SET name = ?, description = ?, avatar = ?, avatar_fit = ?, color = ?, status = ? WHERE id = ?")
                .bind(&input.name)
                .bind(&input.description)
                .bind(&input.avatar)
                .bind(&input.avatar_fit)
                .bind(&input.color)
                .bind(&input.status)
                .bind(id)
                .execute(pool)
                .await?;
            id.to_string()
        }
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            let next: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM phone_custom_contacts
                 WHERE host_conversation_id IS ?1 AND (?1 IS NOT NULL OR (owner_kind = ?2 AND owner_id = ?3))",
            )
            .bind(&input.host_conversation_id)
            .bind(owner.kind)
            .bind(owner.id)
            .fetch_one(pool)
            .await?;
            sqlx::query(
                "INSERT INTO phone_custom_contacts
                 (id, host_conversation_id, owner_kind, owner_id, name, description, avatar, avatar_fit, color, status, sort_order, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(&input.host_conversation_id)
            .bind(owner.kind)
            .bind(owner.id)
            .bind(&input.name)
            .bind(&input.description)
            .bind(&input.avatar)
            .bind(&input.avatar_fit)
            .bind(&input.color)
            .bind(&input.status)
            .bind(next)
            .bind(now)
            .execute(pool)
            .await?;
            id
        }
    };
    get_custom_contact(pool, &id).await
}

/// 지우면 그 연락처와의 폰 대화도 지운다 (meta.phone.contact가 이 연락처인 대화)
pub async fn delete_custom_contact(pool: &SqlitePool, id: &str) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "DELETE FROM conversations WHERE mode = 'phone'
         AND json_extract(meta, '$.phone.contact.kind') = 'custom' AND json_extract(meta, '$.phone.contact.id') = ?",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let r = sqlx::query("DELETE FROM phone_custom_contacts WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// 대화방 폰에 더한 캐릭터
// ---------------------------------------------------------------------------

pub async fn list_chat_contacts(pool: &SqlitePool, host_conversation_id: &str) -> Result<Vec<ChatPhoneContact>, Error> {
    sqlx::query_as::<_, ChatPhoneContact>(
        "SELECT host_conversation_id, character_id, status, sort_order, created_at FROM chat_phone_contacts
         WHERE host_conversation_id = ? ORDER BY sort_order, created_at",
    )
    .bind(host_conversation_id)
    .fetch_all(pool)
    .await
}

/// 이미 있으면 그대로 둔다
pub async fn add_chat_contact(pool: &SqlitePool, host_conversation_id: &str, character_id: &str) -> Result<ChatPhoneContact, Error> {
    let next: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM chat_phone_contacts WHERE host_conversation_id = ?")
        .bind(host_conversation_id)
        .fetch_one(pool)
        .await?;
    sqlx::query("INSERT OR IGNORE INTO chat_phone_contacts (host_conversation_id, character_id, status, sort_order, created_at) VALUES (?, ?, '', ?, ?)")
        .bind(host_conversation_id)
        .bind(character_id)
        .bind(next)
        .bind(chrono::Utc::now().timestamp_millis())
        .execute(pool)
        .await?;
    sqlx::query_as::<_, ChatPhoneContact>(
        "SELECT host_conversation_id, character_id, status, sort_order, created_at FROM chat_phone_contacts
         WHERE host_conversation_id = ? AND character_id = ?",
    )
    .bind(host_conversation_id)
    .bind(character_id)
    .fetch_one(pool)
    .await
}

pub async fn remove_chat_contact(pool: &SqlitePool, host_conversation_id: &str, character_id: &str) -> Result<bool, Error> {
    let r = sqlx::query("DELETE FROM chat_phone_contacts WHERE host_conversation_id = ? AND character_id = ?")
        .bind(host_conversation_id)
        .bind(character_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn set_chat_contact_status(pool: &SqlitePool, host_conversation_id: &str, character_id: &str, status: &str) -> Result<bool, Error> {
    let r = sqlx::query("UPDATE chat_phone_contacts SET status = ? WHERE host_conversation_id = ? AND character_id = ?")
        .bind(status)
        .bind(host_conversation_id)
        .bind(character_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 대화방 소속 폰 대화 중 이 연락처와의 것 (없으면 None)
pub async fn find_hosted_phone_conversation(pool: &SqlitePool, host_conversation_id: &str, contact: Who<'_>) -> Result<Option<String>, Error> {
    // 캐릭터 연락처: 전역 페르소나 폰처럼 대화의 character_id가 상대 (meta.phone 없음)
    // 커스텀 연락처: meta.phone.contact = {kind: "custom", id}
    let sql = if contact.kind == "custom" {
        "SELECT id FROM conversations WHERE mode = 'phone' AND host_conversation_id = ?
         AND json_extract(meta, '$.phone.contact.kind') = 'custom' AND json_extract(meta, '$.phone.contact.id') = ?
         ORDER BY created_at LIMIT 1"
    } else {
        "SELECT id FROM conversations WHERE mode = 'phone' AND host_conversation_id = ?
         AND character_id = ? AND json_extract(meta, '$.phone.contact') IS NULL
         ORDER BY created_at LIMIT 1"
    };
    sqlx::query_scalar(sql).bind(host_conversation_id).bind(contact.id).fetch_optional(pool).await
}

/// 대화방에 딸린 폰 대화 id (최근 것부터)
pub async fn list_hosted_phone_conversations(pool: &SqlitePool, host_conversation_id: &str) -> Result<Vec<String>, Error> {
    sqlx::query_scalar("SELECT id FROM conversations WHERE host_conversation_id = ? ORDER BY updated_at DESC")
        .bind(host_conversation_id)
        .fetch_all(pool)
        .await
}
