//! 약속 (5-O-6-2, ADR-041 ⑥)
use sqlx::{Error, SqlitePool};
use uuid::Uuid;

use crate::models::appointment::{Appointment, AppointmentInput};

const COLUMNS: &str = "id, character_id, persona_id, at, title, status, source, conversation_id, created_at, updated_at";

/// 그 캐릭터 × 페르소나의 약속 (시각 순)
pub async fn get_all_appointments(db: &SqlitePool, character_id: &str, persona_id: &str) -> Result<Vec<Appointment>, Error> {
    let sql = format!("SELECT {COLUMNS} FROM appointments WHERE character_id = ? AND persona_id = ? ORDER BY at, rowid");
    sqlx::query_as::<_, Appointment>(sqlx::AssertSqlSafe(sql))
        .bind(character_id)
        .bind(persona_id)
        .fetch_all(db)
        .await
}

/// 폰 주인의 모든 약속 (시각 순, 일정 앱 M57): 페르소나 폰은 그 페르소나의 약속, 캐릭터 폰은 그 캐릭터의 약속
pub async fn get_owner_appointments(db: &SqlitePool, owner_kind: &str, owner_id: &str) -> Result<Vec<Appointment>, Error> {
    let column = if owner_kind == "character" { "character_id" } else { "persona_id" };
    let sql = format!("SELECT {COLUMNS} FROM appointments WHERE {column} = ? ORDER BY at, rowid");
    sqlx::query_as::<_, Appointment>(sqlx::AssertSqlSafe(sql)).bind(owner_id).fetch_all(db).await
}

pub async fn get_appointment(db: &SqlitePool, id: &str) -> Result<Appointment, Error> {
    let sql = format!("SELECT {COLUMNS} FROM appointments WHERE id = ?");
    sqlx::query_as::<_, Appointment>(sqlx::AssertSqlSafe(sql)).bind(id).fetch_one(db).await
}

/// 넣거나 고친다. 저장한 id
pub async fn upsert_appointments(db: &SqlitePool, input: &AppointmentInput) -> Result<String, Error> {
    let id = input.id.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        "INSERT INTO appointments (id, character_id, persona_id, at, title, status, source, conversation_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET at = excluded.at, title = excluded.title, status = excluded.status, updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(&input.character_id)
    .bind(&input.persona_id)
    .bind(input.at)
    .bind(input.title.trim())
    .bind(&input.status)
    .bind(&input.source)
    .bind(&input.conversation_id)
    .bind(now)
    .bind(now)
    .execute(db)
    .await?;
    Ok(id)
}

pub async fn delete_appointments(db: &SqlitePool, id: &str) -> Result<bool, Error> {
    Ok(sqlx::query("DELETE FROM appointments WHERE id = ?").bind(id).execute(db).await?.rows_affected() > 0)
}
