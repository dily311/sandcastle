//! 대화방 폰 (폰 개편 2단계): 호스트 대화방을 분기하면 딸린 폰도 분기 시점까지 같이 복제한다.
//!
//! - 커스텀 연락처는 새 id로 복제해 새 대화방에 붙이고, 폰 대화의 `meta.phone.contact.id`도 새 id로 바꾼다
//! - 대화방 폰에 더한 캐릭터(`chat_phone_contacts`)도 새 대화방으로
//! - 폰 대화는 분기점 메시지의 작성 시각 이전 메시지만 복사한다 (그 시각까지 메시지가 없던 폰 대화는 복제하지 않음)
//! - 요약·AI 변수·기억 그래프·기억 요약 조각은 일반 분기와 같은 방식으로 각 폰 대화마다 옮긴다
use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqlitePool;

use crate::{db::chat_ui, error::Result};

/// 복제한 폰 대화 수
pub async fn branch_room_phones(db: &SqlitePool, src_host: &str, new_host: &str, cutoff_ts: i64) -> Result<u32> {
    let now = chrono::Utc::now().timestamp_millis();
    // 1) 커스텀 연락처
    let customs: Vec<String> = sqlx::query_scalar("SELECT id FROM phone_custom_contacts WHERE host_conversation_id = ? ORDER BY sort_order, created_at")
        .bind(src_host)
        .fetch_all(db)
        .await?;
    let mut custom_map: HashMap<String, String> = HashMap::new();
    for old in customs {
        let new_id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO phone_custom_contacts (id, host_conversation_id, owner_kind, owner_id, name, description, avatar, avatar_fit, color, status, sort_order, created_at)
             SELECT ?, ?, owner_kind, owner_id, name, description, avatar, avatar_fit, color, status, sort_order, ? FROM phone_custom_contacts WHERE id = ?",
        )
        .bind(&new_id)
        .bind(new_host)
        .bind(now)
        .bind(&old)
        .execute(db)
        .await?;
        custom_map.insert(old, new_id);
    }
    // 2) 대화방 폰에 더한 캐릭터
    sqlx::query(
        "INSERT OR IGNORE INTO chat_phone_contacts (host_conversation_id, character_id, status, sort_order, created_at)
         SELECT ?, character_id, status, sort_order, ? FROM chat_phone_contacts WHERE host_conversation_id = ?",
    )
    .bind(new_host)
    .bind(now)
    .bind(src_host)
    .execute(db)
    .await?;

    // 3) 폰 대화
    let phones: Vec<(String, String)> =
        sqlx::query_as("SELECT id, COALESCE(title, '') FROM conversations WHERE host_conversation_id = ? AND mode = 'phone' ORDER BY created_at")
            .bind(src_host)
            .fetch_all(db)
            .await?;
    let mut n = 0;
    for (phone_id, title) in phones {
        let last: Option<(String, i64)> =
            sqlx::query_as("SELECT id, seq FROM messages WHERE conversation_id = ? AND created_at <= ? ORDER BY created_at DESC, rowid DESC LIMIT 1")
                .bind(&phone_id)
                .bind(cutoff_ts)
                .fetch_optional(db)
                .await?;
        let Some((last_id, last_seq)) = last else { continue };
        let new_phone = chat_ui::copy_conversation(db, &phone_id, &title, Some(&last_id)).await?;
        sqlx::query("UPDATE conversations SET host_conversation_id = ? WHERE id = ?")
            .bind(new_host)
            .bind(&new_phone)
            .execute(db)
            .await?;
        remap_custom_contact(db, &new_phone, &custom_map).await?;
        crate::service::summary::copy_for_branch(db, &phone_id, &new_phone).await?;
        crate::service::chat::vars::branch_vars(db, &phone_id, &new_phone, last_seq).await?;
        crate::service::memory_graph::branch::clone_for_branch(db, &phone_id, &new_phone, last_seq, false).await?;
        crate::service::memory_graph::summarize::copy_for_branch(db, &phone_id, &new_phone, last_seq).await?;
        n += 1;
    }
    Ok(n)
}

/// 커스텀 연락처와의 폰 대화면 연락처 id를 새 것으로
async fn remap_custom_contact(db: &SqlitePool, conv_id: &str, map: &HashMap<String, String>) -> Result<()> {
    let meta: Option<String> = sqlx::query_scalar("SELECT meta FROM conversations WHERE id = ?")
        .bind(conv_id)
        .fetch_one(db)
        .await?;
    let Some(mut meta) = meta.and_then(|m| serde_json::from_str::<Value>(&m).ok()) else {
        return Ok(());
    };
    let Some(contact) = meta.pointer_mut("/phone/contact") else { return Ok(()) };
    if contact.get("kind").and_then(Value::as_str) != Some("custom") {
        return Ok(());
    }
    let Some(new_id) = contact.get("id").and_then(Value::as_str).and_then(|id| map.get(id)) else {
        return Ok(());
    };
    contact["id"] = Value::String(new_id.clone());
    sqlx::query("UPDATE conversations SET meta = ? WHERE id = ?")
        .bind(meta.to_string())
        .bind(conv_id)
        .execute(db)
        .await?;
    Ok(())
}
