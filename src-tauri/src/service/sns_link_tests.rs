//! SNS ↔ 메신저 기억 나누기 (M48-12)
use sqlx::SqlitePool;

use super::*;
use crate::models::{
    conversation::{ConversationInput, MessageInput},
    sns::{SnsCommentInput, SnsPostInput},
};

async fn app_db() -> (tempfile::TempDir, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::conn::init_pool(dir.path().join("appdata")).await.unwrap();
    (dir, db)
}

fn post(author_id: &str, author: &str, caption: &str, at: i64) -> SnsPostInput {
    SnsPostInput {
        id: None,
        app: "instagram".into(),
        owner_kind: "persona".into(),
        owner_id: "min".into(),
        author_kind: "character".into(),
        author_id: Some(author_id.into()),
        author_name: author.into(),
        handle: String::new(),
        caption: caption.into(),
        image_prompt: String::new(),
        image_path: None,
        location: String::new(),
        likes: 0,
        liked: false,
        meta: None,
        created_at: Some(at),
        host_conversation_id: None,
    }
}

async fn comment(db: &SqlitePool, post_id: &str, kind: &str, id: &str, name: &str, text: &str) {
    db::sns::upsert_sns_comments(
        db,
        &SnsCommentInput {
            id: None,
            post_id: post_id.into(),
            author_kind: kind.into(),
            author_id: Some(id.into()),
            author_name: name.into(),
            text: text.into(),
            created_at: None,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn messenger_sees_contact_sns_and_feed_sees_recent_chats() {
    let (_dir, db) = app_db().await;
    for sql in [
        "INSERT INTO characters (id, name, created_at, updated_at) VALUES ('sera', 'Seraphina', 0, 0)",
        "INSERT INTO characters (id, name, created_at, updated_at) VALUES ('aria', 'Aria', 0, 0)",
        "INSERT INTO personas (id, name, created_at, updated_at) VALUES ('min', 'Min', 0, 0)",
    ] {
        sqlx::query(sql).execute(&db).await.unwrap();
    }
    let conv = db::conversation::create_conversation(
        &db,
        ConversationInput {
            title: "Seraphina".into(),
            character_id: "sera".into(),
            persona_id: "min".into(),
            world_info_ids: vec![],
            mode: "phone".into(),
            meta: None,
            images_enabled: None,
            host_conversation_id: None,
        },
    )
    .await
    .unwrap();
    for (i, (role, text)) in [("user", "Did you see my photo?"), ("assistant", "The sunset one? Lovely.")].iter().enumerate() {
        db::conversation::insert_message_at(
            &db,
            MessageInput {
                conversation_id: conv.id.clone(),
                seq: i as i64,
                role: (*role).into(),
                name: None,
                content: (*text).into(),
                character_id: None,
                meta: None,
            },
            10 + i as i64,
        )
        .await
        .unwrap();
    }

    let own = db::sns::upsert_sns_posts(&db, &post("sera", "Seraphina", "Forest walk", 1)).await.unwrap();
    comment(&db, &own, "persona", "min", "Min", "Take me next time").await;
    comment(&db, &own, "character", "aria", "Aria", "not shared").await;
    let other = db::sns::upsert_sns_posts(&db, &post("aria", "Aria", "Sword practice", 2)).await.unwrap();
    comment(&db, &other, "character", "sera", "Seraphina", "Nice form").await;
    db::sns::upsert_sns_posts(&db, &post("aria", "Aria", "Unrelated", 3)).await.unwrap();

    let block = messenger_block(&db, &conv, "Min", "Seraphina", &PresetPrompts::default()).await.unwrap();
    assert!(block.starts_with("[Recent SNS activity of Seraphina and Min"));
    assert!(block.contains("Seraphina: \"Forest walk\" — comments: Min: \"Take me next time\""));
    assert!(block.contains("Aria: \"Sword practice\" — comments: Seraphina: \"Nice form\""));
    assert!(!block.contains("not shared") && !block.contains("Unrelated"));
    assert!(block.find("Forest walk") < block.find("Sword practice"), "오래된 것부터");

    let accounts = crate::service::sns::accounts(&db, "persona", "min").await.unwrap();
    assert!(accounts.is_empty(), "연락처가 없으면 계정도 없음");
    let sera = Account {
        kind: "character".into(),
        id: "sera".into(),
        name: "Seraphina".into(),
        description: String::new(),
    };
    let aria = Account {
        id: "aria".into(),
        name: "Aria".into(),
        ..sera.clone()
    };
    let who = Who { kind: "persona", id: "min" };
    let digest = feed_digest(&db, who, "Min", None, &[sera, aria.clone()]).await.unwrap();
    assert!(digest.contains("<chat with=\"Seraphina\">\nMin: Did you see my photo?\nSeraphina: The sunset one? Lovely.\n</chat>"));
    assert!(!digest.contains("with=\"Aria\""));
    assert!(feed_digest(&db, who, "Min", None, &[aria]).await.is_none());

    let mut chat = db::conversation::get_conversation(&db, &conv.id).await.unwrap();
    chat.mode = "chat".into();
    assert!(messenger_block(&db, &chat, "Min", "Seraphina", &PresetPrompts::default()).await.is_none());
}
