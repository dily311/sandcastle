//! 폰 ↔ 대화 연결 (5-H-1, ADR-034 ⓐ).
//!
//! - 사용자가 일반 대화 하나와 폰 대화 하나를 직접 잇는다(1:1). 자동으로 짝을 찾지 않는다.
//! - 두 대화 meta에 같은 모양으로 둔다: `phoneLink = { on: bool, id: 상대 대화 id | null }`.
//!   meta라서 동기화·백업·휴지통 복원에 그대로 따라간다.
//! - `on`은 대화 옵션 "폰과 연결"(기본 꺼짐). 끄면 고른 상대는 남기되 상대 대화를 읽지 않는다.
//! - 상대가 지워졌거나(휴지통 포함 — 행이 없음) 상대가 다른 대화를 가리키면 연결은 없는 것으로 본다.
//! - 프롬프트(5-H-2): 상대 쪽 최근 메시지 원문을 `{{phone_link}}` 자리에만 넣는다(ADR-034 ⓓ·ⓔ). 새 AI 호출은 없다.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use sqlx::SqlitePool;

use crate::{
    db::conversation::{get_all_conversations, get_character, get_character_var_defs, get_conversation, get_messages, get_persona, resolve_conv_persona},
    error::{AppError, Result},
    models::conversation::Conversation,
    service::{
        app_prompts::{self, PresetPrompts},
        chat::{
            context_manager::is_hidden,
            phone::{phone_meta, sides},
            vars::{any_visible, current_vars, story_clock},
        },
        prompt::{prompt_manager::current_phone_datetime, token::count_tokens},
    },
};

const KEY: &str = "phoneLink";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct PhoneLink {
    pub on: bool,
    pub id: Option<String>,
}

/// meta.phoneLink (없거나 모양이 틀리면 기본 = 꺼짐·상대 없음)
pub fn link_of(meta: Option<&Value>) -> PhoneLink {
    meta.and_then(|m| m.get(KEY))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

fn is_phone(c: &Conversation) -> bool {
    c.mode == "phone"
}

/// 이 폰 대화에 캐릭터가 등장하는가 (주인·연락처·대화 캐릭터)
fn phone_has_character(phone: &Conversation, character_id: &str) -> bool {
    if phone.character_id == character_id {
        return true;
    }
    phone_meta(phone.meta.as_ref())
        .is_some_and(|m| (m.owner_kind == "character" && m.owner_id == character_id) || (m.contact_kind == "character" && m.contact_id == character_id))
}

/// 일반 대화 쪽 캐릭터 (폰 대화라면 상대 쪽 일반 대화에서 본다)
fn check_pair(a: &Conversation, b: &Conversation) -> Result<()> {
    let (chat, phone) = match (is_phone(a), is_phone(b)) {
        (false, true) => (a, b),
        (true, false) => (b, a),
        _ => return Err(AppError::validation("폰과 연결은 일반 대화와 폰 대화 사이에만 할 수 있음", None)),
    };
    if !phone_has_character(phone, &chat.character_id) {
        return Err(AppError::validation("이 캐릭터가 등장하지 않는 폰 대화", None));
    }
    Ok(())
}

async fn put(tx: &mut sqlx::SqliteConnection, id: &str, link: Option<&PhoneLink>) -> Result<()> {
    let patch = json!({ KEY: link });
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query("UPDATE conversations SET meta = json_patch(COALESCE(meta, '{}'), ?), updated_at = ? WHERE id = ?")
        .bind(patch.to_string())
        .bind(now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// 상대가 나를 가리킬 때만 그 상대의 연결을 지운다
async fn drop_back_link(tx: &mut sqlx::SqliteConnection, me: &str, other: Option<&str>) -> Result<()> {
    let Some(other) = other else { return Ok(()) };
    if let Ok(o) = get_conversation(&mut *tx, other).await {
        if link_of(o.meta.as_ref()).id.as_deref() == Some(me) {
            put(tx, other, None).await?;
        }
    }
    Ok(())
}

/// 두 대화를 잇고 옵션을 켠다. 두 쪽이 전에 이어 둔 다른 대화와의 연결은 푼다(1:1)
pub async fn link(db: &SqlitePool, conv_id: &str, other_id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let a = get_conversation(&mut *tx, conv_id).await?;
    let b = get_conversation(&mut *tx, other_id).await?;
    check_pair(&a, &b)?;
    for (c, new_other) in [(&a, other_id), (&b, conv_id)] {
        let old = link_of(c.meta.as_ref()).id;
        if old.as_deref() != Some(new_other) {
            drop_back_link(&mut tx, &c.id, old.as_deref()).await?;
        }
    }
    put(
        &mut tx,
        conv_id,
        Some(&PhoneLink {
            on: true,
            id: Some(other_id.into()),
        }),
    )
    .await?;
    put(
        &mut tx,
        other_id,
        Some(&PhoneLink {
            on: true,
            id: Some(conv_id.into()),
        }),
    )
    .await?;
    tx.commit().await?;
    crate::service::memory_graph::static_block::invalidate_all_with_reason(
        crate::service::memory_graph::static_block::StaticMemoryChangeReason::PhoneLinkChanged,
    );
    Ok(())
}

/// 연결을 푼다. 상대 쪽은 처음 상태로, 내 쪽은 옵션만 남긴다(켜 둔 채 다른 대화를 고를 수 있게)
pub async fn unlink(db: &SqlitePool, conv_id: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let c = get_conversation(&mut *tx, conv_id).await?;
    let link = link_of(c.meta.as_ref());
    drop_back_link(&mut tx, conv_id, link.id.as_deref()).await?;
    let keep = PhoneLink { on: link.on, id: None };
    put(&mut tx, conv_id, keep.on.then_some(&keep)).await?;
    tx.commit().await?;
    crate::service::memory_graph::static_block::invalidate_all_with_reason(
        crate::service::memory_graph::static_block::StaticMemoryChangeReason::PhoneLinkChanged,
    );
    Ok(())
}

/// 옵션 "폰과 연결" 켜기/끄기. 고른 상대는 남기고, 이어진 상대 쪽도 같이 바꾼다
pub async fn set_on(db: &SqlitePool, conv_id: &str, on: bool) -> Result<()> {
    let mut tx = db.begin().await?;
    let c = get_conversation(&mut *tx, conv_id).await?;
    let mut link = link_of(c.meta.as_ref());
    link.on = on;
    if let Some(other) = link.id.clone() {
        if let Ok(o) = get_conversation(&mut *tx, &other).await {
            let mut back = link_of(o.meta.as_ref());
            if back.id.as_deref() == Some(conv_id) {
                back.on = on;
                put(&mut tx, &other, Some(&back)).await?;
            }
        }
    }
    put(&mut tx, conv_id, Some(&link)).await?;
    tx.commit().await?;
    crate::service::memory_graph::static_block::invalidate_all_with_reason(
        crate::service::memory_graph::static_block::StaticMemoryChangeReason::PhoneLinkChanged,
    );
    Ok(())
}

/// 이어진 상대 대화. 옵션이 꺼졌으면 상대를 읽지 않는다(Lazy). 상대가 없거나 나를 가리키지 않으면 None
pub async fn partner(db: &SqlitePool, conv: &Conversation) -> Result<Option<Conversation>> {
    let link = link_of(conv.meta.as_ref());
    let (true, Some(other)) = (link.on, link.id) else { return Ok(None) };
    let o = match get_conversation(db, &other).await {
        Ok(o) => o,
        Err(sqlx::Error::RowNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok((link_of(o.meta.as_ref()).id.as_deref() == Some(conv.id.as_str()) && check_pair(conv, &o).is_ok()).then_some(o))
}

/// 고를 수 있는 상대: 일반 대화면 그 캐릭터가 등장하는 폰 대화, 폰 대화면 등장 캐릭터의 일반 대화
pub async fn candidates(db: &SqlitePool, conv_id: &str) -> Result<Vec<Conversation>> {
    let me = get_conversation(db, conv_id).await?;
    let all = get_all_conversations(db).await?;
    Ok(all.into_iter().filter(|c| c.id != me.id && check_pair(&me, c).is_ok()).collect())
}

/// `{{phone_link}}` 자리에 들어갈 글과 그 출처(상대가 폰이면 "phone", 일반 대화면 "chat")
#[derive(Debug, Clone, PartialEq)]
pub struct LinkBlock {
    pub text: String,
    pub from: &'static str,
}

/// 상대 대화의 (나, 상대) 이름. 상대 대화 쪽에서 본 이름이다
async fn names_of(db: &SqlitePool, c: &Conversation) -> Result<(String, String)> {
    let character = get_character(db, &c.character_id).await?;
    let persona_id = resolve_conv_persona(db, &c.persona_id, &c.character_id).await;
    let persona = match get_persona(db, &persona_id).await {
        Ok(p) => p,
        Err(_) => return Ok(("User".into(), character.name)),
    };
    let (me, them, _) = sides(db, c.meta.as_ref(), &character, &persona).await?;
    Ok((me.name, them.name))
}

/// 엿보기로 만든 메시지인가 (meta.info.peek)
pub(crate) fn is_peek(meta: Option<&Value>) -> bool {
    meta.and_then(|m| m.pointer("/info/peek")).and_then(Value::as_bool).unwrap_or(false)
}

/// 엿보기 턴의 요약 (그 턴의 마지막 메시지 meta.peekSummary)
fn peek_summary_of(meta: Option<&Value>) -> Option<&str> {
    meta?.get("peekSummary")?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// 보낼 때 이 대화에 섞을 것 (연결이 켜진 짝이 있을 때만)
#[derive(Debug, Clone, PartialEq)]
pub struct LinkPrompt {
    /// `{{phone_link}}` 글
    pub block: Option<LinkBlock>,
    /// 두 쪽이 함께 쓰는 이야기 시각 (`ChatContext.phone_clock`)
    pub clock: Option<String>,
}

/// 보낼 때 섞을 연결 글과 시각 (ADR-034). 옵션이 꺼졌거나 짝이 없으면 상대를 읽지 않고 None.
/// - 시각(ⓑ): AI 변수가 켜져 있고(`ai_vars`) 일반 대화 캐릭터에 `datetime` 변수가 있으면 일반 대화의 그 값이 두 쪽의 폰 시각.
///   아니면 앱 전체 폰 시각을 쓰고, 일반 대화 쪽 연결 글에 그 시각 한 줄을 넣는다
pub async fn prompt_for(
    db: &SqlitePool,
    conv: &Conversation,
    recent: u32,
    budget: usize,
    with_summary: bool,
    ai_vars: bool,
    preset: &PresetPrompts,
) -> Result<Option<LinkPrompt>> {
    let Some(other) = partner(db, conv).await? else { return Ok(None) };
    let chat = if is_phone(conv) { &other } else { conv };
    let clock = match ai_vars {
        true => {
            let defs = get_character_var_defs(db, &chat.character_id).await.unwrap_or_default();
            any_visible(&defs).then(|| story_clock(&defs, &current_vars(chat.meta.as_ref()))).flatten()
        }
        false => None,
    };
    // 이야기 시각을 맞추지 못하면 일반 대화 쪽 글에 지금 폰 시각 ({{link_clock}})
    let phone_clock = (clock.is_none() && !is_phone(conv)).then(current_phone_datetime);
    // 넘어가기 요약 (5-M-6-1): 이 대화가 상대 쪽에서 넘어올 때 받은 요약을 연결 글 맨 앞에. 예산을 먼저 쓰고 넘치면 뺀다
    let from = if is_phone(&other) { "phone" } else { "chat" };
    let handoff = super::switch::handoff_line(conv.meta.as_ref(), from, preset).filter(|h| count_tokens(h) <= budget);
    let rest = budget.saturating_sub(handoff.as_deref().map(count_tokens).unwrap_or(0));
    let block = block_for(db, &other, recent, rest, with_summary, phone_clock.as_deref(), preset).await?;
    let block = match (handoff, block) {
        (Some(h), Some(b)) => Some(LinkBlock {
            text: format!("{h}\n{}", b.text),
            from: b.from,
        }),
        (Some(h), None) => Some(LinkBlock { text: h, from }),
        (None, b) => b,
    };
    Ok(Some(LinkPrompt { block, clock }))
}

/// 상대(`other`) 쪽 최근 메시지 `recent`개 원문(가장 최근 것부터 `budget` 토큰 안)을 연결 글 틀(5-H-8, 사용자가 고칠 수 있음)에 채운다.
/// `with_summary`(요약 플러그인이 켜짐)면 상대 쪽에 이미 만든 요약도 — 새 요약 호출은 없다(5-H-3).
/// `clock`은 틀의 `{{link_clock}}` (일반 대화 쪽, 이야기 시각을 맞추지 못할 때 지금 폰 시각).
/// 건넬 것(메시지·요약·시각)이 하나도 없으면 None
pub async fn block_for(
    db: &SqlitePool,
    other: &Conversation,
    recent: u32,
    budget: usize,
    with_summary: bool,
    clock: Option<&str>,
    preset: &PresetPrompts,
) -> Result<Option<LinkBlock>> {
    if budget == 0 {
        return Ok(None);
    }
    let msgs = if recent == 0 {
        vec![]
    } else {
        get_messages(db, &other.id, i64::from(recent), None).await?
    };
    let (me, them) = names_of(db, other).await?;
    let from = if is_phone(other) { "phone" } else { "chat" };
    let template = app_prompts::phone_link(from, preset);
    let clock = clock.unwrap_or_default();
    let render = |summary: &str, messages: &str, last: &str| {
        app_prompts::fill_lines(
            &template,
            &[
                ("{{link_me}}", me.as_str()),
                ("{{link_them}}", them.as_str()),
                ("{{link_summary}}", summary),
                ("{{link_messages}}", messages),
                ("{{link_last}}", last),
                ("{{link_clock}}", clock),
            ],
        )
    };
    // 틀(머리말·시각 줄 등)과 요약이 먼저 예산을 쓴다. 요약이 넘치면 요약만 뺀다
    const LAST_SAMPLE: &str = "0000-00-00 00:00";
    let summary = match with_summary {
        true => crate::service::summary::get(db, &other.id)
            .await
            .ok()
            .flatten()
            .map(|r| crate::service::summary::linked_text(&r.text))
            .filter(|t| !t.trim().is_empty())
            .filter(|t| count_tokens(&render(t, "", LAST_SAMPLE)) <= budget),
        false => None,
    };
    let summary = summary.unwrap_or_default();
    let mut used = count_tokens(&render(&summary, "", LAST_SAMPLE));
    if used > budget {
        return Ok(None);
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut lines = vec![];
    let mut last_at = None;
    for m in msgs.iter().rev() {
        if is_hidden(m.meta.as_ref())
            || super::phone_life::pending_delivery(m.meta.as_ref(), now)
            || m.content.trim().is_empty()
            || !matches!(m.role.as_str(), "user" | "assistant")
        {
            continue;
        }
        // 엿보기(AI가 두 사람 몫을 쓴 캐릭터끼리의 대화)는 원문을 건네지 않는다(ADR-034 ⑤).
        // 요약이 켜져 있으면 그 턴의 요약(peekSummary)만 (5-H-5)
        let line = if is_peek(m.meta.as_ref()) {
            match peek_summary_of(m.meta.as_ref()).filter(|_| with_summary) {
                Some(s) => app_prompts::peek_summary_line(s, preset),
                None => continue,
            }
        } else {
            let who = match m.role.as_str() {
                "user" => me.as_str(),
                _ => m.name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&them),
            };
            format!("{who}: {}", super::illust::strip(&m.content).trim())
        };
        let t = count_tokens(&line);
        if used + t > budget {
            break;
        }
        used += t;
        last_at.get_or_insert(m.created_at);
        lines.push(line);
    }
    if last_at.is_none() && summary.is_empty() && clock.is_empty() {
        return Ok(None);
    }
    lines.reverse();
    let when = last_at
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    Ok(Some(LinkBlock {
        text: render(&summary, &lines.join("\n"), &when),
        from,
    }))
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
