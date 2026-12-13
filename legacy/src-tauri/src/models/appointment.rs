//! 약속 (5-O-6, ADR-041 ⑥)
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

pub const STATUSES: &[&str] = &["planned", "done", "cancelled"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Appointment {
    pub id: String,
    pub character_id: String,
    pub persona_id: String,
    /// 약속 시각 (ms)
    pub at: i64,
    pub title: String,
    /// planned / done / cancelled
    pub status: String,
    /// user / ai
    pub source: String,
    pub conversation_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentInput {
    /// 없으면 새로
    pub id: Option<String>,
    pub character_id: String,
    pub persona_id: String,
    pub at: i64,
    pub title: String,
    pub status: String,
    pub source: String,
    pub conversation_id: Option<String>,
}
