//! 폰 ↔ 대화 연결 (ADR-034, 폰 개편 2단계): 대화방 폰과 호스트 대화방 사이의 자동 연결.
//!
//! - 일반 대화방에 딸린 폰 대화(`conversations.host_conversation_id`)는 호스트 대화방과 저절로 이어진다.
//!   사용자가 고르는 수동 연결(옛 `meta.phoneLink`)은 없다.
//! - 전역 폰 대화(`host_conversation_id` 없음)는 일반 대화와 이어지지 않는다.
//! - 프롬프트(5-H-2): 상대 쪽 최근 메시지 원문을 `{{phone_link}}` 자리에만 넣는다(ADR-034 ⓓ·ⓔ). 새 AI 호출은 없다.
use serde_json::Value;
use sqlx::SqlitePool;

use crate::{
    db::{
        conversation::{get_character, get_character_var_defs, get_conversation, get_messages, get_persona, resolve_conv_persona},
        phone::list_hosted_phone_conversations,
    },
    error::Result,
    models::conversation::Conversation,
    service::{
        app_prompts::{self, PresetPrompts},
        chat::{
            context_manager::is_hidden,
            phone::sides,
            vars::{any_visible, current_vars, story_clock},
        },
        prompt::{prompt_manager::current_phone_datetime, token::count_tokens},
    },
};

fn is_phone(c: &Conversation) -> bool {
    c.mode == "phone"
}

/// 이 대화와 자동으로 이어진 대화들.
/// - 같은 이야기와 페르소나에서 동일한 상대에게 공개할 수 있는 방만 연결한다.
/// - 전역 폰 대화 → 없음 (일반 대화와 완전히 나뉜다)
pub async fn related(db: &SqlitePool, conv: &Conversation) -> Result<Vec<Conversation>> {
    let eligible = |c: &Conversation| {
        c.meta.as_ref().and_then(|m| m.get("memoryPrivate")).and_then(Value::as_bool) != Some(true)
            && crate::service::memory::is_eligible(c.meta.as_ref().map(Value::to_string).as_deref())
    };
    if !eligible(conv) || crate::service::timeline::policy_pending(db, &conv.id).await? {
        return Ok(vec![]);
    }
    let root = if is_phone(conv) {
        let Some(host) = conv.host_conversation_id.as_deref() else {
            return Ok(vec![]);
        };
        host
    } else {
        &conv.id
    };
    let mut out = Vec::new();
    let actor = crate::service::timeline::actor(conv);
    if actor.is_none() {
        return Ok(out);
    }
    let mut rooms = list_hosted_phone_conversations(db, root).await?;
    if is_phone(conv) {
        rooms.insert(0, root.to_owned());
    }
    for room in rooms {
        if room == conv.id {
            continue;
        }
        let other = match get_conversation(db, &room).await {
            Ok(c) => c,
            Err(sqlx::Error::RowNotFound) => continue,
            Err(e) => return Err(e.into()),
        };
        if eligible(&other) && actor == crate::service::timeline::actor(&other) && other.persona_id == conv.persona_id {
            out.push(other)
        }
    }
    Ok(out)
}

/// 이어진 대화 id들 (`related`의 id만, 읽지 못하면 빈 목록)
pub async fn related_ids(db: &SqlitePool, conversation_id: &str) -> Vec<String> {
    let Ok(conv) = get_conversation(db, conversation_id).await else {
        return vec![];
    };
    related(db, &conv).await.unwrap_or_default().into_iter().map(|c| c.id).collect()
}

/// `{{phone_link}}` 자리에 들어갈 글과 그 출처(상대가 폰이면 "phone", 일반 대화면 "chat")
#[derive(Debug, Clone, PartialEq)]
pub struct LinkBlock {
    pub sources: Vec<String>,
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
    /// Only one authorized destination. No room ID is sent to the model.
    pub scene_target: Option<String>,
    /// `{{phone_link}}` 글
    pub block: Option<LinkBlock>,
    /// 두 쪽이 함께 쓰는 이야기 시각 (`ChatContext.phone_clock`)
    pub clock: Option<String>,
}

/// 보낼 때 섞을 연결 글과 시각 (ADR-034, 폰 개편 2단계). 이어진 대화가 없으면(전역 폰 등) 읽지 않고 None.
/// - 대화방 폰: 호스트 대화방의 요약·최근 메시지
/// - 일반 대화방: 딸린 폰 대화들의 요약·최근 메시지 (최근 대화부터 예산 안에서, 메시지가 없는 폰은 건너뜀)
/// - 시각(ⓑ): AI 변수가 켜져 있고(`ai_vars`) 호스트 대화방 캐릭터에 `datetime` 변수가 있으면 그 값이 두 쪽의 폰 시각.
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
    let others = related(db, conv).await?;
    if others.is_empty() {
        return Ok(None);
    }
    let chat = others.iter().find(|o| !is_phone(o)).unwrap_or(conv);
    let clock = match ai_vars {
        true => {
            let defs = get_character_var_defs(db, &chat.character_id).await.unwrap_or_default();
            any_visible(&defs).then(|| story_clock(&defs, &current_vars(chat.meta.as_ref()))).flatten()
        }
        false => None,
    };
    // 이야기 시각을 맞추지 못하면 일반 대화 쪽 글에 지금 폰 시각 ({{link_clock}}) — 첫 블록에만
    let mut phone_clock = (clock.is_none() && !is_phone(conv)).then(current_phone_datetime);
    let mut rest = budget;
    let mut texts = vec![];
    let mut sources = vec![];
    let mut from = "chat";
    if let Some(scene) = crate::service::timeline::scene(db, &conv.id, &others).await? {
        let cost = count_tokens(&scene);
        if cost <= rest {
            rest -= cost;
            texts.push(scene);
        }
    }
    for other in &others {
        // 메시지 없는 폰 대화는 건너뜀 (시각 줄을 아직 넣지 않았으면 그것만 넣으러 읽는다)
        if is_phone(other) && other.message_count == 0 && phone_clock.is_none() {
            continue;
        }
        let Some(b) = block_for(db, other, recent, rest, with_summary, phone_clock.as_deref(), preset).await? else {
            continue;
        };
        rest = rest.saturating_sub(count_tokens(&b.text));
        from = b.from;
        phone_clock = None;
        sources.extend(b.sources);
        texts.push(b.text);
        if rest == 0 {
            break;
        }
    }
    let block = (!texts.is_empty()).then(|| LinkBlock {
        sources,
        text: texts.join("\n\n"),
        from,
    });
    let mut destinations = others.iter().filter(|other| is_phone(other) != is_phone(conv));
    let scene_target = destinations.next().filter(|_| destinations.next().is_none()).map(|c| c.id.clone());
    Ok(Some(LinkPrompt { block, clock, scene_target }))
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
    let mut sources = vec![];
    let mut last_at = None;
    let timed = is_phone(other) && super::phone_times::enabled();
    for m in msgs.iter().rev() {
        if is_hidden(m.meta.as_ref())
            || m.meta.as_ref().and_then(|v| v.get("seenOnly")).and_then(Value::as_bool) == Some(true)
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
        // 예산 때문에 앞부분이 잘려도 연결된 폰 기록의 날짜와 실제 도착 시각을 알 수 있게 한다.
        let at = m
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/info/deliverAt"))
            .and_then(serde_json::Value::as_i64)
            .filter(|at| *at > 0)
            .unwrap_or(m.created_at);
        let line = match chrono::DateTime::from_timestamp_millis(at).filter(|_| timed) {
            Some(t) => format!("{} {line}", t.with_timezone(&chrono::Local).format("[%Y-%m-%d %H:%M]")),
            None => line,
        };
        let t = count_tokens(&line);
        if used + t > budget {
            break;
        }
        used += t;
        last_at.get_or_insert(at);
        sources.push(m.id.clone());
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
        sources,
        text: render(&summary, &lines.join("\n"), &when),
        from,
    }))
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
