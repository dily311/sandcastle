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

/// AI가 약속을 기록하는 지시 (5-O-6-3): 옵션이 켜졌을 때 응답 규칙 끝에. 상대적인 날("내일")을 풀 수 있게 지금 시각을 같이
pub fn ai_rule(char_name: &str, user_name: &str, now: i64) -> String {
    format!(
        "[Recording appointments]\nIf in this reply {char_name} and {user_name} clearly agree to meet or do something at a specific time, add at the very end: <appointment at=\"YYYY-MM-DD HH:MM\">short description</appointment>. Now is {}; resolve words like \"tomorrow\" from it. Only for a clear agreement, at most once. Never mention the tag.",
        when(now)
    )
}

/// 응답에서 약속 태그를 뗀다 (본문, [(시각 ms, 내용)]). 시각을 읽지 못한 태그는 버린다
pub fn take_tags(text: &str) -> (String, Vec<(i64, String)>) {
    const OPEN: &str = "<appointment";
    const CLOSE: &str = "</appointment>";
    let mut out = String::with_capacity(text.len());
    let mut found = vec![];
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(i) = lower.find(OPEN) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let lower_after = &lower[i..];
        let Some(gt) = after.find('>') else { break };
        let head = &after[..gt];
        let (body, next) = match lower_after.find(CLOSE) {
            Some(j) if j > gt => (&after[gt + 1..j], &after[j + CLOSE.len()..]),
            _ => (&after[gt + 1..], ""),
        };
        let at = head
            .split("at=")
            .nth(1)
            .map(|v| {
                v.trim()
                    .trim_start_matches(['"', '\''])
                    .split(['"', '\''])
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
            .and_then(|v| chrono::NaiveDateTime::parse_from_str(&v, "%Y-%m-%d %H:%M").ok())
            .and_then(|t| chrono::TimeZone::from_local_datetime(&chrono::Local, &t).single())
            .map(|t| t.timestamp_millis());
        let title = body.trim();
        if let (Some(at), false) = (at, title.is_empty()) {
            found.push((at, title.to_string()));
        }
        rest = next;
    }
    if found.is_empty() && !text.to_ascii_lowercase().contains(OPEN) {
        return (text.to_string(), found);
    }
    (out.trim_end().to_string(), found)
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

    /// 5-O-6-3: AI 약속 태그 떼기
    #[test]
    fn takes_appointment_tags() {
        let (body, found) = take_tags("좋아, 내일 7시에 역 앞에서!\n<appointment at=\"2026-12-01 19:00\">역 앞에서 만나기</appointment>");
        assert_eq!(body, "좋아, 내일 7시에 역 앞에서!");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "역 앞에서 만나기");
        let t = chrono::DateTime::from_timestamp_millis(found[0].0).unwrap().with_timezone(&chrono::Local);
        assert_eq!(t.format("%Y-%m-%d %H:%M").to_string(), "2026-12-01 19:00");
        // 시각을 못 읽으면 버리되 태그는 뗌
        assert_eq!(take_tags("응 <APPOINTMENT at='언젠가'>뭔가</APPOINTMENT>"), ("응".to_string(), vec![]));
        assert_eq!(take_tags("태그 없음"), ("태그 없음".to_string(), vec![]));
        assert!(ai_rule("Sera", "Min", 1_800_000_000_000).contains("<appointment at="));
    }
}
