//! 대화방 폰 (폰 개편 2단계): 호스트 대화방을 분기하면 딸린 폰도 분기 시점까지 같이 복제한다.
//!
//! - 대화방 출연진은 `cast::copy_room_cast`가 새 id로 복제하고, 여기서는 폰 대화의 `meta.phone.contact.id`를 새 id로 바꾼다
//! - 대화방 폰에 더한 캐릭터(`chat_phone_contacts`)도 새 대화방으로
//! - 폰 대화는 분기점 메시지의 작성 시각 이전 메시지만 복사한다 (그 시각까지 메시지가 없던 폰 대화는 복제하지 않음)
//! - 요약·AI 변수·기억 그래프·기억 요약 조각은 일반 분기와 같은 방식으로 각 폰 대화마다 옮긴다
//! - 대화방 SNS 피드(SNS·X·인터넷)도 분기 시각까지의 글과 댓글을 새 id로 복사한다 (M47-5, 좋아요·반응은 글에 있어 같이)
use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqlitePool;

use crate::{db::chat_ui, error::Result};

/// 복제한 폰 대화 수
/// `cast_map`: 새 대화방으로 복사한 대화방 출연진의 (옛 id → 새 id) (`cast::copy_room_cast`). 캐릭터 출연진은 id가 그대로다
pub async fn branch_room_phones(db: &SqlitePool, src_host: &str, new_host: &str, cutoff_ts: i64, cast_map: &HashMap<String, String>) -> Result<u32> {
    let now = chrono::Utc::now().timestamp_millis();
    // 1) 대화방 폰에 더한 캐릭터
    sqlx::query(
        "INSERT OR IGNORE INTO chat_phone_contacts (host_conversation_id, character_id, status, sort_order, created_at)
         SELECT ?, character_id, status, sort_order, ? FROM chat_phone_contacts WHERE host_conversation_id = ?",
    )
    .bind(new_host)
    .bind(now)
    .bind(src_host)
    .execute(db)
    .await?;

    // 2) 폰 대화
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
        remap_cast_contact(db, &new_phone, cast_map).await?;
        crate::service::summary::copy_for_branch(db, &phone_id, &new_phone).await?;
        crate::service::chat::vars::branch_vars(db, &phone_id, &new_phone, last_seq).await?;
        crate::service::memory_graph::branch::clone_for_branch(db, &phone_id, &new_phone, last_seq, false).await?;
        crate::service::memory_graph::summarize::copy_for_branch(db, &phone_id, &new_phone, last_seq).await?;
        n += 1;
    }
    Ok(n)
}

/// 대화방 출연진과의 폰 대화면 연락처 id를 새 것으로
async fn remap_cast_contact(db: &SqlitePool, conv_id: &str, map: &HashMap<String, String>) -> Result<()> {
    let meta: Option<String> = sqlx::query_scalar("SELECT meta FROM conversations WHERE id = ?")
        .bind(conv_id)
        .fetch_one(db)
        .await?;
    let Some(mut meta) = meta.and_then(|m| serde_json::from_str::<Value>(&m).ok()) else {
        return Ok(());
    };
    let Some(contact) = meta.pointer_mut("/phone/contact") else { return Ok(()) };
    if contact.get("kind").and_then(Value::as_str) != Some("cast") {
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

/// 대화방 SNS 피드 분기 (M47-5): 분기 시각까지의 글과 그때까지의 댓글을 새 대화방으로. 출연진 글쓴이는 새 출연진 id로.
/// 한 트랜잭션. 그림 파일은 글을 지워도 남으므로 같은 경로를 쓴다. 복사한 글 수
pub async fn branch_room_sns(db: &SqlitePool, src_host: &str, new_host: &str, cutoff_ts: i64, cast_map: &HashMap<String, String>) -> Result<u32> {
    let remap = |kind: &str, id: Option<String>| -> Option<String> {
        match (kind, id) {
            ("cast", Some(id)) => Some(cast_map.get(&id).cloned().unwrap_or(id)),
            (_, id) => id,
        }
    };
    let mut tx = db.begin().await?;
    let posts: Vec<(String, String)> =
        sqlx::query_as("SELECT id, author_kind FROM sns_posts WHERE host_conversation_id = ? AND created_at <= ? ORDER BY created_at")
            .bind(src_host)
            .bind(cutoff_ts)
            .fetch_all(&mut *tx)
            .await?;
    for (old_id, kind) in &posts {
        let new_id = uuid::Uuid::new_v4().to_string();
        let author: Option<String> = sqlx::query_scalar("SELECT author_id FROM sns_posts WHERE id = ?")
            .bind(old_id)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, handle, caption, image_prompt, image_path,
                                    location, likes, liked, meta, created_at, host_conversation_id)
             SELECT ?, app, owner_kind, owner_id, author_kind, ?, author_name, handle, caption, image_prompt, image_path,
                    location, likes, liked, meta, created_at, ?
             FROM sns_posts WHERE id = ?",
        )
        .bind(&new_id)
        .bind(remap(kind, author))
        .bind(new_host)
        .bind(old_id)
        .execute(&mut *tx)
        .await?;
        let comments: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT id, author_kind, author_id FROM sns_comments WHERE post_id = ? AND created_at <= ? ORDER BY created_at")
                .bind(old_id)
                .bind(cutoff_ts)
                .fetch_all(&mut *tx)
                .await?;
        for (cid, ckind, cauthor) in comments {
            sqlx::query(
                "INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at)
                 SELECT ?, ?, author_kind, ?, author_name, text, created_at FROM sns_comments WHERE id = ?",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(&new_id)
            .bind(remap(&ckind, cauthor))
            .bind(&cid)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(posts.len() as u32)
}
