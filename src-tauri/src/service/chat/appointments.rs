//! 약속을 프롬프트에 (5-O-6-2, ADR-041 ⑥): 스케줄 기능이 켜졌을 때, 대화 캐릭터 × 페르소나의 다가오는 약속을 앱 규칙 끝에.
//! 지난 지 조금 된(아직 끝냈다고 하지 않은) 약속도 넣어 AI가 "오늘 만나기로 했잖아"를 알게 한다.
use sqlx::SqlitePool;

use crate::{db::appointment::get_all_appointments, models::appointment::Appointment};

/// 넣을 범위: 지금부터 앞으로 14일, 지난 것은 3시간까지
const AHEAD_MS: i64 = 14 * 24 * 3600 * 1000;
const PAST_MS: i64 = 3 * 3600 * 1000;
/// 넣을 개수
const MAX: usize = 6;

fn when(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d (%a) %H:%M").to_string())
        .unwrap_or_default()
}

/// 넣을 약속 (시각 순)
pub fn upcoming(list: &[Appointment], now: i64) -> Vec<&Appointment> {
    list.iter()
        .filter(|a| a.status == "planned" && a.at >= now - PAST_MS && a.at <= now + AHEAD_MS)
        .take(MAX)
        .collect()
}

/// 앱 규칙 한 덩어리 (없으면 None)
pub fn rule(list: &[Appointment], now: i64, char_name: &str, user_name: &str) -> Option<String> {
    let items = upcoming(list, now);
    if items.is_empty() {
        return None;
    }
    let mut s = format!(
        "[Appointments between {char_name} and {user_name} — they both remember these. Now: {}]",
        when(now)
    );
    for a in items {
        let past = if a.at < now { " (already time)" } else { "" };
        s.push_str(&format!("\n- {} — {}{past}", when(a.at), a.title.trim()));
    }
    Some(s)
}

/// 대화 캐릭터 × 페르소나의 약속 규칙
pub async fn rule_for(db: &SqlitePool, character_id: &str, persona_id: &str, char_name: &str, user_name: &str) -> Option<String> {
    let list = get_all_appointments(db, character_id, persona_id).await.ok()?;
    rule(&list, chrono::Utc::now().timestamp_millis(), char_name, user_name)
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;
    use crate::{
        db::appointment::{delete_appointments, upsert_appointments},
        models::appointment::AppointmentInput,
    };

    const H: i64 = 3600 * 1000;

    fn input(at: i64, title: &str, status: &str) -> AppointmentInput {
        AppointmentInput {
            id: None,
            character_id: "sera".into(),
            persona_id: "min".into(),
            at,
            title: title.into(),
            status: status.into(),
            source: "user".into(),
            conversation_id: None,
        }
    }

    #[tokio::test]
    async fn rule_lists_upcoming_planned_only() {
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON").execute(&db).await.unwrap();
        sqlx::migrate!("src/db/migrations").run(&db).await.unwrap();
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('sera', 'Seraphina', 0, 0)")
            .execute(&db)
            .await
            .unwrap();
        let now = 1_800_000_000_000;
        upsert_appointments(&db, &input(now + 48 * H, "역 앞에서 만나기", "planned")).await.unwrap();
        upsert_appointments(&db, &input(now - H, "약초 시장", "planned")).await.unwrap();
        upsert_appointments(&db, &input(now + 2 * H, "끝난 약속", "done")).await.unwrap();
        upsert_appointments(&db, &input(now + 30 * 24 * H, "너무 먼 약속", "planned")).await.unwrap();
        let old = upsert_appointments(&db, &input(now - 10 * H, "오래 지난 약속", "planned")).await.unwrap();
        let other = AppointmentInput {
            persona_id: "other".into(),
            ..input(now + H, "다른 페르소나", "planned")
        };
        upsert_appointments(&db, &other).await.unwrap();

        let list = get_all_appointments(&db, "sera", "min").await.unwrap();
        assert_eq!(list.len(), 5);
        let r = rule(&list, now, "Seraphina", "Min").unwrap();
        assert!(r.starts_with("[Appointments between Seraphina and Min"), "{r}");
        assert!(r.contains("약초 시장 (already time)") && r.contains("역 앞에서 만나기"), "{r}");
        assert!(
            !r.contains("끝난 약속") && !r.contains("너무 먼") && !r.contains("오래 지난") && !r.contains("다른 페르소나"),
            "{r}"
        );
        assert!(r.find("약초 시장").unwrap() < r.find("역 앞에서").unwrap(), "시각 순");

        assert!(delete_appointments(&db, &old).await.unwrap());
        assert!(rule(&[], now, "S", "M").is_none());
    }
}
