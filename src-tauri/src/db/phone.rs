//! 폰 화면: 주인(페르소나·캐릭터)별 연락처
use sqlx::{Error, SqlitePool};

use crate::models::conversation::PhoneContact;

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

/// 호감도 (0~100으로 자름)
pub async fn set_affection(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>, value: i64) -> Result<bool, Error> {
    let r = sqlx::query("UPDATE phone_links SET affection = ? WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(value.clamp(0, 100))
        .bind(owner.kind)
        .bind(owner.id)
        .bind(contact.kind)
        .bind(contact.id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// 호감도를 조금 바꿈 (AI의 `<affection>` — 한 번에 ±3까지, 0~100). 바뀐 값을 돌려준다
pub async fn add_affection(pool: &SqlitePool, owner: Who<'_>, contact: Who<'_>, delta: i64) -> Result<Option<i64>, Error> {
    let d = delta.clamp(-3, 3);
    sqlx::query_scalar(
        "UPDATE phone_links SET affection = MAX(0, MIN(100, affection + ?))
         WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ? RETURNING affection",
    )
    .bind(d)
    .bind(owner.kind)
    .bind(owner.id)
    .bind(contact.kind)
    .bind(contact.id)
    .fetch_optional(pool)
    .await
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
