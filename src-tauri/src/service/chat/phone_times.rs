//! 메신저 보낸 시각 (M61): 폰 대화 기록의 메시지마다 보낸 시각 `[HH:MM]`을 붙여 AI에게 건넨다.
//! 날짜가 바뀌는 곳(기록의 첫 메시지 포함)에는 그 앞 줄에 `[2026년 12월 11일 금요일]` 날짜 줄을 둔다.
//! 늘 켜져 있다. 화면 말풍선과 같은 시각(늦게 온 답은 도착 시각)을 쓰고, 폰 시계를 직접 고정했으면 실제 시각과
//! 이야기 시각이 어긋나므로 붙이지 않는다. AI가 따라 쓴 시각 머리·날짜 줄은 저장 전에 뗀다.
use std::collections::HashMap;

use chrono::{Datelike, NaiveDate, TimeZone};

use crate::models::ai_service::HistoryItem;

/// 폰 시계를 고정하지 않았을 때만
pub fn enabled() -> bool {
    !crate::service::prompt::prompt_manager::is_phone_clock_fixed()
}

/// 날짜 줄 `[2026년 12월 11일 금요일]`
pub fn date_line(d: NaiveDate) -> String {
    const DAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    format!(
        "[{}년 {}월 {}일 {}요일]",
        d.year(),
        d.month(),
        d.day(),
        DAYS[d.weekday().num_days_from_monday() as usize]
    )
}

/// 기록 항목 앞에 보낸 시각을 붙이고, 날짜가 바뀌면 날짜 줄을 먼저 둔다 (`times`: 메시지 id → 밀리초). DB에서 온 항목만
pub fn apply(history: &mut [HistoryItem], times: &HashMap<String, i64>) {
    let mut last_day: Option<NaiveDate> = None;
    for h in history.iter_mut() {
        let Some(at) = h
            .message_id
            .as_ref()
            .and_then(|id| times.get(id))
            .and_then(|ms| chrono::Local.timestamp_millis_opt(*ms).single())
        else {
            continue;
        };
        let day = at.date_naive();
        let stamp = at.format("[%H:%M]");
        h.content = if last_day == Some(day) {
            format!("{stamp} {}", h.content)
        } else {
            format!("{}\n{stamp} {}", date_line(day), h.content)
        };
        last_day = Some(day);
    }
}

/// 기록의 메시지들이 화면에 보인 시각 (늦게 온 답은 `meta.info.deliverAt`, 아니면 `created_at`)
pub async fn load_times(db: &crate::db::conn::DbPool, history: &[HistoryItem]) -> HashMap<String, i64> {
    let ids: Vec<&str> = history.iter().filter_map(|h| h.message_id.as_deref()).collect();
    if ids.is_empty() {
        return HashMap::new();
    }
    let json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
    let rows: Vec<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT id, created_at, CAST(json_extract(CASE WHEN json_valid(meta) THEN meta ELSE '{}' END, '$.info.deliverAt') AS INTEGER)
         FROM messages WHERE id IN (SELECT value FROM json_each(?))",
    )
    .bind(json)
    .fetch_all(db)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .filter_map(|(id, created, deliver)| deliver.or(created).filter(|t| *t > 0).map(|t| (id, t)))
        .collect()
}

/// 켜져 있으면 기록에 시각을 붙이고 지시를 돌려준다 (규칙에 넣을 글)
pub async fn stamp_history(db: &crate::db::conn::DbPool, history: &mut [HistoryItem], preset: &crate::service::app_prompts::PresetPrompts) -> Option<String> {
    if !enabled() {
        return None;
    }
    let times = load_times(db, history).await;
    apply(history, &times);
    Some(crate::service::app_prompts::phone_message_times(preset))
}

/// AI가 기록을 따라 줄 앞에 쓴 `[MM-DD HH:MM]`·`[HH:MM]` 시각 머리와 `[2026년 12월 11일 금요일]` 날짜 줄을 뗀다
pub fn strip_echo(text: &str) -> String {
    text.lines()
        .filter(|l| !is_date_line(l))
        .map(strip_line)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn is_date_line(line: &str) -> bool {
    let Some(inner) = line.trim().strip_prefix('[').and_then(|r| r.strip_suffix(']')) else {
        return false;
    };
    let parts: Vec<&str> = inner.split_whitespace().collect();
    let num = |s: &str, suffix: &str| s.strip_suffix(suffix).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    parts.len() == 4 && num(parts[0], "년") && num(parts[1], "월") && num(parts[2], "일") && parts[3].ends_with("요일")
}

fn strip_line(line: &str) -> &str {
    let Some(rest) = line.trim_start().strip_prefix('[') else {
        return line;
    };
    let Some((inner, after)) = rest.split_once(']') else {
        return line;
    };
    let (date, time) = match inner.split_once(' ') {
        Some((d, t)) => (Some(d), t),
        None => (None, inner),
    };
    let digits = |s: &str, lo: usize| (lo..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let pair = |s: &str, sep: char, lo_last: usize| s.split_once(sep).is_some_and(|(a, b)| digits(a, 1) && digits(b, lo_last));
    if pair(time, ':', 2) && date.is_none_or(|d| pair(d, '-', 1)) {
        after.trim_start()
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: Option<&str>, content: &str) -> HistoryItem {
        HistoryItem {
            role: "user".into(),
            content: content.into(),
            images: vec![],
            source: None,
            message_id: id.map(str::to_string),
        }
    }

    #[test]
    fn stamps_db_messages_only() {
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 10, 14, 32, 0).unwrap().timestamp_millis();
        let mut h = vec![item(Some("a"), "hi"), item(None, "[memory]"), item(Some("b"), "yo")];
        let times = HashMap::from([("a".to_string(), at)]);
        apply(&mut h, &times);
        assert_eq!(h[0].content, "[2026년 12월 10일 목요일]\n[14:32] hi");
        assert_eq!(h[1].content, "[memory]");
        assert_eq!(h[2].content, "yo");
    }

    #[test]
    fn date_line_only_when_the_day_changes() {
        let t = |d, h, m| chrono::Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap().timestamp_millis();
        let mut h = vec![item(Some("a"), "밤이야"), item(Some("b"), "자?"), item(Some("c"), "좋은 아침")];
        let times = HashMap::from([
            ("a".to_string(), t(10, 23, 50)),
            ("b".to_string(), t(10, 23, 55)),
            ("c".to_string(), t(11, 8, 1)),
        ]);
        apply(&mut h, &times);
        assert_eq!(h[0].content, "[2026년 12월 10일 목요일]\n[23:50] 밤이야");
        assert_eq!(h[1].content, "[23:55] 자?");
        assert_eq!(h[2].content, "[2026년 12월 11일 금요일]\n[08:01] 좋은 아침");
    }

    #[tokio::test]
    async fn loads_arrival_time_before_created_time() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE messages (id TEXT PRIMARY KEY, meta TEXT, created_at INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO messages VALUES ('a', NULL, 100), ('b', '{\"info\":{\"deliverAt\":500}}', 200), ('c', 'oops', 300)")
            .execute(&pool)
            .await
            .unwrap();
        let h = vec![item(Some("a"), ""), item(Some("b"), ""), item(Some("c"), ""), item(None, "")];
        let t = load_times(&pool, &h).await;
        assert_eq!(t.get("a"), Some(&100));
        assert_eq!(t.get("b"), Some(&500));
        assert_eq!(t.get("c"), Some(&300));
        assert_eq!(t.len(), 3);
    }

    #[test]
    fn strips_echoed_stamps_per_line() {
        assert_eq!(strip_echo("[12-10 14:35] 응 알았어\n[14:36] 이따 봐"), "응 알았어\n이따 봐");
        assert_eq!(strip_echo("[메모] 그대로"), "[메모] 그대로");
        assert_eq!(strip_echo("시간은 [14:00]이야"), "시간은 [14:00]이야");
        assert_eq!(strip_echo("[2026년 12월 11일 금요일]\n[08:02] 잘 잤어?"), "잘 잤어?");
        assert_eq!(strip_echo("[내 일기 3월 2일 기록]"), "[내 일기 3월 2일 기록]");
    }
}
