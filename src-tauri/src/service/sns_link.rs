//! SNS ↔ 메신저 기억 나누기 (M48-12). 새 AI 호출 없이 글만 건넨다. 폰 설정 `sns_link`(기본 꺼짐)가 켜졌을 때만.
//!
//! - 메신저 답장: 이 폰 피드에서 상대가 쓴 글과 상대가 댓글을 단 글(최근 몇 개)을 기억 블록으로 (`messenger_block`).
//!   댓글은 두 사람 것만 보인다. 전역 폰은 그 주인의 피드, 대화방 폰은 그 대화방 피드.
//! - SNS 새로고침: 계정마다 폰 주인과의 최근 메신저 대화를 사용자 메시지 앞에 (`feed_digest`).
use sqlx::SqlitePool;

use crate::{
    db::{self, phone::Who},
    models::conversation::Conversation,
    service::{app_prompts::PresetPrompts, sns::Account},
};

/// 메신저 답장에 넣는 SNS 글 수
const RECENT_POSTS: i64 = 6;
/// SNS 새로고침에 넣는 계정마다 메신저 메시지 수
const RECENT_MESSAGES: i64 = 6;
/// 글 하나를 자르는 길이
const CUT: usize = 200;

fn cut(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > CUT {
        format!("{}…", one.chars().take(CUT).collect::<String>())
    } else {
        one
    }
}

/// 폰 대화의 (피드 주인, 상대, 대화방). 폰 대화가 아니면 None
async fn sides(db: &SqlitePool, conv: &Conversation) -> Option<((String, String), (String, String), Option<String>)> {
    if conv.mode != "phone" {
        return None;
    }
    let phone = conv.meta.as_ref().and_then(|m| m.get("phone"));
    let pair = |v: Option<&serde_json::Value>| -> Option<(String, String)> {
        let v = v?;
        Some((v.get("kind")?.as_str()?.to_string(), v.get("id")?.as_str()?.to_string()))
    };
    let contact = pair(phone.and_then(|p| p.get("contact"))).unwrap_or_else(|| ("character".into(), conv.character_id.clone()));
    let host = conv.host_conversation_id.clone();
    let owner = match (&host, pair(phone.and_then(|p| p.get("owner")))) {
        (Some(h), _) => ("persona".into(), crate::service::sns::room_owner(db, h).await.ok()?),
        (None, Some(o)) => o,
        (None, None) => (
            "persona".into(),
            db::conversation::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await,
        ),
    };
    Some((owner, contact, host))
}

/// 메신저 답장에 넣을 상대의 최근 SNS 활동 (없으면 None)
pub async fn messenger_block(db: &SqlitePool, conv: &Conversation, me: &str, them: &str, preset: &PresetPrompts) -> Option<String> {
    let ((ok, oid), (ck, cid), host) = sides(db, conv).await?;
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT p.id FROM sns_posts p
         WHERE p.owner_kind = ? AND p.owner_id = ? AND p.host_conversation_id IS ?
           AND ((p.author_kind = ? AND p.author_id = ?)
             OR EXISTS (SELECT 1 FROM sns_comments c WHERE c.post_id = p.id AND c.author_kind = ? AND c.author_id = ?))
         ORDER BY p.created_at DESC, p.rowid DESC LIMIT ?",
    )
    .bind(&ok)
    .bind(&oid)
    .bind(&host)
    .bind(&ck)
    .bind(&cid)
    .bind(&ck)
    .bind(&cid)
    .bind(RECENT_POSTS)
    .fetch_all(db)
    .await
    .ok()?;
    if ids.is_empty() {
        return None;
    }
    let is_side = |kind: &str, id: Option<&str>| (kind == ck && id == Some(cid.as_str())) || (kind == ok && id == Some(oid.as_str()));
    let mut lines = vec![];
    for id in ids.iter().rev() {
        let Ok(p) = db::sns::get_sns_post(db, id).await else { continue };
        let body = if p.caption.trim().is_empty() { &p.image_prompt } else { &p.caption };
        let mut line = format!("- [{}] {}: \"{}\"", p.app, p.author_name, cut(body));
        let comments: Vec<String> = p
            .comments
            .iter()
            .filter(|c| is_side(&c.author_kind, c.author_id.as_deref()))
            .map(|c| format!("{}: \"{}\"", c.author_name, cut(&c.text)))
            .collect();
        if !comments.is_empty() {
            line.push_str(&format!(" — comments: {}", comments.join("; ")));
        }
        lines.push(line);
    }
    Some(format!(
        "{}\n{}",
        crate::service::app_prompts::sns_link_messenger(me, them, preset),
        lines.join("\n")
    ))
}

/// 계정 하나와 폰 주인의 메신저 대화 id
pub(crate) async fn chat_with(db: &SqlitePool, owner: Who<'_>, host: Option<&str>, account: &Account) -> Option<String> {
    match host {
        Some(h) => db::phone::find_hosted_phone_conversation(
            db,
            h,
            owner.id,
            Who {
                kind: &account.kind,
                id: &account.id,
            },
        )
        .await
        .ok()
        .flatten(),
        None => crate::service::phone_data::phone_chats(db, owner)
            .await
            .ok()?
            .into_iter()
            .find(|(_, k, c)| *k == account.kind && *c == account.id)
            .map(|(id, _, _)| id),
    }
}

/// SNS 새로고침에 넣을 계정별 최근 메신저 대화 (없으면 None)
pub async fn feed_digest(db: &SqlitePool, owner: Who<'_>, owner_name: &str, host: Option<&str>, accounts: &[Account]) -> Option<String> {
    let mut parts = vec![];
    for a in accounts {
        let Some(conv_id) = chat_with(db, owner, host, a).await else { continue };
        let Ok(msgs) = db::conversation::get_messages(db, &conv_id, RECENT_MESSAGES, None).await else {
            continue;
        };
        let lines: Vec<String> = msgs
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .filter(|m| !m.content.trim().is_empty())
            .map(|m| {
                let who = if m.role == "user" { owner_name } else { a.name.as_str() };
                format!("{who}: {}", cut(&m.content))
            })
            .collect();
        if !lines.is_empty() {
            parts.push(format!("<chat with=\"{}\">\n{}\n</chat>", a.name, lines.join("\n")));
        }
    }
    (!parts.is_empty()).then(|| format!("{}\n{}", crate::service::app_prompts::sns_link_feed(owner_name), parts.join("\n")))
}

#[cfg(test)]
#[path = "sns_link_tests.rs"]
mod tests;
