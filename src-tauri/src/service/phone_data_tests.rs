//! 폰 데이터 내보내기·불러오기·초기화 (M48-11)
use sqlx::SqlitePool;

use super::*;
use crate::models::conversation::ConversationInput;

async fn app_db() -> (tempfile::TempDir, std::path::PathBuf, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("appdata");
    let db = crate::db::conn::init_pool(base.clone()).await.unwrap();
    (dir, base, db)
}

async fn exec(db: &SqlitePool, sql: &'static str) {
    sqlx::query(sql).execute(db).await.unwrap();
}

fn post(owner: &str, caption: &str, image: Option<String>) -> SnsPostInput {
    SnsPostInput {
        id: None,
        app: "instagram".into(),
        owner_kind: "persona".into(),
        owner_id: owner.into(),
        author_kind: "character".into(),
        author_id: Some("sera".into()),
        author_name: "Seraphina".into(),
        handle: "sera".into(),
        caption: caption.into(),
        image_prompt: String::new(),
        image_path: image,
        location: String::new(),
        likes: 2,
        liked: true,
        meta: None,
        created_at: Some(5),
        host_conversation_id: None,
    }
}

#[tokio::test]
async fn phone_round_trips_into_another_owner_and_resets() {
    let (dir, base, db) = app_db().await;
    exec(
        &db,
        "INSERT INTO characters (id, name, created_at, updated_at) VALUES ('sera', 'Seraphina', 0, 0)",
    )
    .await;
    exec(&db, "INSERT INTO personas (id, name, created_at, updated_at) VALUES ('min', 'Min', 0, 0)").await;
    exec(&db, "INSERT INTO personas (id, name, created_at, updated_at) VALUES ('ha', 'Ha', 0, 0)").await;
    let min = Who { kind: "persona", id: "min" };
    let ha = Who { kind: "persona", id: "ha" };
    let sera = Who { kind: "character", id: "sera" };

    db::phone::add_contact(&db, min, sera).await.unwrap();
    db::phone::set_status(&db, min, sera, "busy").await.unwrap();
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
    for (i, text) in ["hi", "hello"].iter().enumerate() {
        db::conversation::insert_message_at(
            &db,
            MessageInput {
                conversation_id: conv.id.clone(),
                seq: i as i64,
                role: if i == 0 { "user" } else { "assistant" }.into(),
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
    let img = dir.path().join("photo.png");
    std::fs::write(&img, b"png-bytes").unwrap();
    let pid = db::sns::upsert_sns_posts(&db, &post("min", "sunset", Some(img.to_string_lossy().into_owned())))
        .await
        .unwrap();
    db::sns::upsert_sns_comments(
        &db,
        &SnsCommentInput {
            id: None,
            post_id: pid,
            author_kind: "persona".into(),
            author_id: Some("min".into()),
            author_name: "Min".into(),
            text: "pretty".into(),
            created_at: Some(6),
        },
    )
    .await
    .unwrap();

    let file = dir.path().join("phone.json");
    let out = export_phone(&db, min, serde_json::json!({ "wallpaper": "sea" }), &file).await.unwrap();
    assert_eq!((out.chats, out.messages, out.posts, out.contacts), (1, 2, 1, 1));

    // 같은 주인에게 다시 불러오면 같은 상대 대화는 건너뛴다
    let again = import_phone(&db, &base, min, &file).await.unwrap();
    assert_eq!((again.chats, again.skipped, again.posts), (0, 1, 1));

    let got = import_phone(&db, &base, ha, &file).await.unwrap();
    assert_eq!((got.chats, got.messages, got.posts, got.contacts), (1, 2, 1, 1));
    assert_eq!(got.prefs, Some(serde_json::json!({ "wallpaper": "sea" })));
    assert_eq!(db::phone::list_contacts(&db, ha).await.unwrap()[0].status, "busy");
    let feed = db::sns::get_all_sns_posts(&db, "instagram", "persona", "ha", None).await.unwrap();
    assert_eq!(feed[0].comments[0].text, "pretty");
    let copied = feed[0].image_path.clone().unwrap();
    assert!(copied.contains(SNS_IMAGE_DIR) && std::fs::read(&copied).unwrap() == b"png-bytes");
    let chats = phone_chats(&db, ha).await.unwrap();
    assert_eq!(db::conversation::get_messages(&db, &chats[0].0, 10, None).await.unwrap().len(), 2);

    // 캐릭터 폰에는 불러오지 않는다
    assert!(import_phone(&db, &base, sera, &file).await.is_err());

    // 피드 하나만
    let sns_file = dir.path().join("feed.json");
    let feed_min = Feed {
        app: "instagram",
        owner_kind: "persona",
        owner_id: "min",
        host: None,
    };
    assert_eq!(export_sns(&db, &feed_min, &sns_file).await.unwrap(), 2);
    let feed_x = Feed {
        app: "x",
        owner_kind: "persona",
        owner_id: "ha",
        host: None,
    };
    assert_eq!(import_sns(&db, &base, &feed_x, &sns_file).await.unwrap(), 2);
    assert!(import_sns(&db, &base, &feed_x, &file).await.is_err(), "폰 파일은 SNS 파일이 아님");

    let (chats, posts) = reset_targets(&db, ha).await.unwrap();
    assert_eq!((chats.len(), posts.len()), (1, 3));
}
