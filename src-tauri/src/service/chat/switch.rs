//! 대화 ↔ 폰 넘나들기 (5-M-6, ADR-034 추가 5-M-6).
//!
//! - 이어진 짝 대화로 넘어갈 때(사용자가 누를 때만) 떠나는 쪽에서 그사이 일을 AI로 한 번 요약한다.
//!   범위는 그 대화로 넘어온 때·그 대화에서 떠난 때 중 늦은 것 뒤의 메시지(최근 `WINDOW_MAX`개 안).
//! - 요약은 도착하는 쪽 meta `phoneHandoff = { text, from, at }`에 두고, 연결 글 앞에 앱 프롬프트 슬롯 `switchHandoff` 틀로 넣는다.
//!   떠나는 쪽에는 meta `phoneSwitchedAt`(떠난 시각). meta라서 동기화·백업·휴지통 복원에 그대로 따라간다.
//! - 그사이 대화가 없으면 AI를 부르지 않는다. 요약이 실패해도 넘어가기는 막지 않는다(화면이 알림만).
use std::future::Future;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use sqlx::SqlitePool;

use crate::{
    db::conversation::get_messages,
    error::{AppError, Result},
    models::conversation::{Conversation, Message},
    service::{
        app_prompts::{self, PresetPrompts},
        chat::{context_manager::is_hidden, link::is_peek},
    },
};

pub const HANDOFF_KEY: &str = "phoneHandoff";
pub const SWITCHED_KEY: &str = "phoneSwitchedAt";
/// 요약에 넣을 수 있는 최근 메시지 수 (요약 지시는 이 대화의 맥락 끝에 붙으므로 범위의 첫 줄만 알려 준다)
pub const WINDOW_MAX: i64 = 60;
/// 요약 지시에 넣을 범위 첫 메시지의 글자 수
const FIRST_CHARS: usize = 80;

/// 도착한 쪽이 받은 넘어가기 요약
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Handoff {
    pub text: String,
    /// 떠나온 쪽: "phone" / "chat"
    pub from: String,
    /// 넘어온 시각 (ms)
    pub at: i64,
}

pub fn handoff_of(meta: Option<&Value>) -> Option<Handoff> {
    meta?
        .get(HANDOFF_KEY)
        .and_then(|v| serde_json::from_value::<Handoff>(v.clone()).ok())
        .filter(|h| !h.text.trim().is_empty())
}

pub fn kind(c: &Conversation) -> &'static str {
    if c.mode == "phone" {
        "phone"
    } else {
        "chat"
    }
}

/// 요약 범위의 시작: 이 대화로 넘어온 때와 이 대화에서 떠난 때 중 늦은 것 (둘 다 없으면 처음부터)
pub fn since_of(meta: Option<&Value>) -> Option<i64> {
    let arrived = handoff_of(meta).map(|h| h.at);
    let left = meta.and_then(|m| m.get(SWITCHED_KEY)).and_then(Value::as_i64);
    arrived.max(left)
}

/// 요약할 메시지: 범위 안의 보이는 대화 줄 (숨김·빈 글·system·엿보기 원문은 뺌 — ADR-034 ⑤)
pub fn window(msgs: &[Message], since: Option<i64>) -> Vec<&Message> {
    msgs.iter()
        .filter(|m| since.is_none_or(|s| m.created_at > s))
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant"))
        .filter(|m| !m.content.trim().is_empty() && !is_hidden(m.meta.as_ref()) && !is_peek(m.meta.as_ref()))
        .collect()
}

/// 요약 지시 (도착할 쪽 `to`, 범위의 첫 메시지 `first`)
pub fn instruction(to: &str, first: &str, preset: &PresetPrompts) -> String {
    let first: String = super::illust::strip(first)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(FIRST_CHARS)
        .collect();
    app_prompts::switch_summary(to, &first, preset)
}

async fn patch(db: &SqlitePool, id: &str, patch: Value) -> Result<()> {
    sqlx::query("UPDATE conversations SET meta = json_patch(COALESCE(meta, '{}'), ?), updated_at = ? WHERE id = ?")
        .bind(patch.to_string())
        .bind(chrono::Utc::now().timestamp_millis())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 넘어가기 요약을 두거나(Some) 지운다(None)
pub async fn set_handoff(db: &SqlitePool, id: &str, h: Option<&Handoff>) -> Result<()> {
    patch(db, id, json!({ HANDOFF_KEY: h })).await
}

/// 사용자가 고친 요약 글 (빈 글이면 지움). 받은 요약이 없으면 아무 일도 없다
pub async fn edit_handoff(db: &SqlitePool, conv: &Conversation, text: &str) -> Result<()> {
    let Some(mut h) = handoff_of(conv.meta.as_ref()) else { return Ok(()) };
    if text.trim().is_empty() {
        return set_handoff(db, &conv.id, None).await;
    }
    h.text = text.trim().to_string();
    set_handoff(db, &conv.id, Some(&h)).await
}

/// 넘어가기 요약 (5-M-6-1): `gen`(지시 → AI 글, 호출자가 TaskManager 작업 안에서 부름)으로 `from`의 그사이 일을 요약해
/// `to`에 두고 `from`에 떠난 시각을 적는다. 그사이 대화가 없으면 AI를 부르지 않고 떠난 시각만 적어 None.
/// 실패하면 아무것도 적지 않는다(다음에 같은 범위를 다시 요약할 수 있게).
pub async fn summarize<F, Fut>(db: &SqlitePool, from: &Conversation, to: &Conversation, preset: &PresetPrompts, now: i64, gen: F) -> Result<Option<Handoff>>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let msgs = get_messages(db, &from.id, WINDOW_MAX, None).await?;
    let win = window(&msgs, since_of(from.meta.as_ref()));
    let Some(first) = win.first() else {
        patch(db, &from.id, json!({ SWITCHED_KEY: now })).await?;
        return Ok(None);
    };
    let text = crate::service::summary::sanitize(&gen(instruction(kind(to), &first.content, preset)).await?);
    if text.trim().is_empty() {
        return Err(AppError::validation("넘어가기 요약이 비어 있음", None));
    }
    let h = Handoff {
        text,
        from: kind(from).into(),
        at: now,
    };
    set_handoff(db, &to.id, Some(&h)).await?;
    patch(db, &from.id, json!({ SWITCHED_KEY: now })).await?;
    Ok(Some(h))
}

/// AI 제안 태그 (5-M-6-3): `<switch/>`(대소문자·빈칸·여닫는 꼴 상관없이)를 모두 떼고, 하나라도 있었는가
pub fn take_offer(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len());
    let mut found = false;
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i + 1..];
        let end = tail.find('>');
        let inner = end.map(|e| tail[..e].trim().trim_start_matches('/').trim_end_matches('/').trim().to_ascii_lowercase());
        match (end, inner.as_deref()) {
            (Some(e), Some("switch")) => {
                found = true;
                out.push_str(&rest[..i]);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    if found {
        (out.trim_end().to_string(), true)
    } else {
        (text.to_string(), false)
    }
}

/// 연결 글 앞에 넣을 한 줄: 이 대화가 받은 요약이 지금 이어진 상대 쪽(`partner_kind`)에서 온 것일 때만
pub fn handoff_line(meta: Option<&Value>, partner_kind: &str, preset: &PresetPrompts) -> Option<String> {
    let h = handoff_of(meta).filter(|h| h.from == partner_kind)?;
    Some(app_prompts::switch_handoff(&h.from, h.text.trim(), preset))
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
