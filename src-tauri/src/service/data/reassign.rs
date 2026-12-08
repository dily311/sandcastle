//! 대화를 다른 캐릭터로 옮기기 (5-O-3, ADR-041 ③). 주인 없는 대화 다시 잇기(설정 > 데이터)와 대화 메뉴가 같이 쓴다.
//!
//! 옮기기만 한다: 대화의 캐릭터를 바꾸고, 지난 메시지의 이름·캐릭터는 그대로(기록으로 남김).
//! 폴더는 캐릭터마다라 비우고, 폰 ↔ 대화 연결은 "같은 캐릭터" 조건이 깨지므로 푼다(상대 쪽도).
use sqlx::SqlitePool;

use crate::{
    db::conversation::{char_exists, get_conversation},
    error::{AppError, Result},
    service::chat::link,
};

/// 옮긴 대화 수
pub async fn move_to_character(db: &SqlitePool, ids: &[String], character_id: &str) -> Result<u64> {
    if !char_exists(db, character_id).await? {
        return Err(AppError::validation("존재하지 않는 캐릭터입니다", None));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut n = 0u64;
    for id in ids {
        let Ok(conv) = get_conversation(db, id).await else { continue };
        if conv.character_id == character_id {
            continue;
        }
        if link::link_of(conv.meta.as_ref()).id.is_some() {
            link::unlink(db, id).await?;
        }
        n += sqlx::query("UPDATE conversations SET character_id = ?, folder_id = NULL, updated_at = ? WHERE id = ?")
            .bind(character_id)
            .bind(now)
            .bind(id)
            .execute(db)
            .await?
            .rows_affected();
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;
    use crate::{db::conversation as conv, models::conversation::ConversationInput};

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
        sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('a', 'A', 0, 0), ('b', 'B', 0, 0)")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    async fn new_conv(pool: &SqlitePool, character: &str, mode: &str) -> String {
        conv::create_conversation(
            pool,
            ConversationInput {
                host_conversation_id: None,
                title: "x".into(),
                character_id: character.into(),
                persona_id: "default".into(),
                world_info_ids: vec![],
                mode: mode.into(),
                meta: None,
                images_enabled: None,
            },
        )
        .await
        .unwrap()
        .id
    }

    #[tokio::test]
    async fn moves_character_clears_folder_and_link_keeps_messages() {
        let db = pool().await;
        let chat = new_conv(&db, "a", "chat").await;
        let phone = new_conv(&db, "a", "phone").await;
        link::link(&db, &chat, &phone).await.unwrap();
        sqlx::query("INSERT INTO conversation_folders (id, character_id, name, sort_order, created_at, updated_at) VALUES ('f', 'a', 'F', 0, 0, 0)")
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE conversations SET folder_id = 'f' WHERE id = ?")
            .bind(&chat)
            .execute(&db)
            .await
            .unwrap();
        conv::insert_message_at(
            &db,
            crate::models::conversation::MessageInput {
                conversation_id: chat.clone(),
                seq: 1,
                role: "assistant".into(),
                name: Some("A".into()),
                content: "hi".into(),
                character_id: Some("a".into()),
                meta: Some(json!({})),
            },
            1,
        )
        .await
        .unwrap();

        assert_eq!(move_to_character(&db, std::slice::from_ref(&chat), "b").await.unwrap(), 1);
        let c = get_conversation(&db, &chat).await.unwrap();
        assert_eq!((c.character_id.as_str(), c.folder_id), ("b", None));
        assert!(link::link_of(c.meta.as_ref()).id.is_none());
        assert!(
            link::link_of(get_conversation(&db, &phone).await.unwrap().meta.as_ref()).id.is_none(),
            "상대 쪽 연결도 풀림"
        );
        let m = conv::get_messages(&db, &chat, 10, None).await.unwrap();
        assert_eq!(
            (m[0].name.as_deref(), m[0].character_id.as_deref()),
            (Some("A"), Some("a")),
            "지난 메시지는 그대로"
        );

        assert_eq!(
            move_to_character(&db, std::slice::from_ref(&chat), "b").await.unwrap(),
            0,
            "이미 그 캐릭터면 그대로"
        );
        assert!(move_to_character(&db, &[chat], "nope").await.is_err());
    }
}
