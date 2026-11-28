use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::{db::conversation as conv, models::conversation::ConversationInput};

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    for (id, name) in [("t", "T"), ("u", "U")] {
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES (?, ?, 0, 0)")
            .bind(id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool
}

async fn new_conv(pool: &SqlitePool, character: &str, mode: &str, meta: Option<serde_json::Value>) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            title: "x".into(),
            character_id: character.into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: mode.into(),
            meta,
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn get(pool: &SqlitePool, id: &str) -> Conversation {
    conv::get_conversation(pool, id).await.unwrap()
}

async fn partner_id(pool: &SqlitePool, id: &str) -> Option<String> {
    partner(pool, &get(pool, id).await).await.unwrap().map(|c| c.id)
}

#[tokio::test]
async fn link_is_off_by_default_and_both_sides_point_at_each_other() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = new_conv(&pool, "t", "phone", None).await;
    assert_eq!(link_of(get(&pool, &chat).await.meta.as_ref()), PhoneLink::default());
    assert_eq!(partner_id(&pool, &chat).await, None);

    link(&pool, &chat, &phone).await.unwrap();
    assert_eq!(partner_id(&pool, &chat).await.as_deref(), Some(phone.as_str()));
    assert_eq!(partner_id(&pool, &phone).await.as_deref(), Some(chat.as_str()));
}

#[tokio::test]
async fn option_off_keeps_the_choice_but_mixes_nothing() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = new_conv(&pool, "t", "phone", None).await;
    link(&pool, &chat, &phone).await.unwrap();

    set_on(&pool, &chat, false).await.unwrap();
    assert_eq!(partner_id(&pool, &chat).await, None);
    assert_eq!(partner_id(&pool, &phone).await, None);
    assert_eq!(link_of(get(&pool, &chat).await.meta.as_ref()).id.as_deref(), Some(phone.as_str()));

    set_on(&pool, &phone, true).await.unwrap();
    assert_eq!(partner_id(&pool, &chat).await.as_deref(), Some(phone.as_str()));
}

#[tokio::test]
async fn unlink_clears_both_sides_and_keeps_other_meta() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", Some(json!({ "authorNote": "비" }))).await;
    let phone = new_conv(&pool, "t", "phone", None).await;
    link(&pool, &chat, &phone).await.unwrap();

    unlink(&pool, &phone).await.unwrap();
    // 푼 쪽은 옵션만 남고(켜 둔 채 다시 고름), 상대 쪽은 처음 상태
    assert_eq!(link_of(get(&pool, &phone).await.meta.as_ref()), PhoneLink { on: true, id: None });
    assert!(get(&pool, &chat).await.meta.unwrap().get(KEY).is_none());
    assert_eq!(get(&pool, &chat).await.meta.unwrap()["authorNote"], "비");
    assert_eq!(partner_id(&pool, &phone).await, None);
    // 꺼진 채로 풀면 아무것도 남지 않음
    link(&pool, &chat, &phone).await.unwrap();
    set_on(&pool, &chat, false).await.unwrap();
    unlink(&pool, &chat).await.unwrap();
    for id in [&chat, &phone] {
        assert!(get(&pool, id).await.meta.unwrap().get(KEY).is_none());
    }
}

#[tokio::test]
async fn deleting_one_side_leaves_no_partner() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = new_conv(&pool, "t", "phone", None).await;
    link(&pool, &chat, &phone).await.unwrap();

    conv::delete_conversation(&pool, &phone).await.unwrap();
    assert_eq!(partner_id(&pool, &chat).await, None);
    // 지워진 상대를 가리킨 채로 풀기·끄기도 된다
    set_on(&pool, &chat, false).await.unwrap();
    unlink(&pool, &chat).await.unwrap();
}

#[tokio::test]
async fn relinking_is_one_to_one() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone1 = new_conv(&pool, "t", "phone", None).await;
    let phone2 = new_conv(&pool, "t", "phone", None).await;
    link(&pool, &chat, &phone1).await.unwrap();
    link(&pool, &chat, &phone2).await.unwrap();

    assert_eq!(partner_id(&pool, &chat).await.as_deref(), Some(phone2.as_str()));
    assert!(get(&pool, &phone1).await.meta.unwrap().get(KEY).is_none());
}

#[tokio::test]
async fn only_chat_and_phone_with_the_same_character_can_link() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let chat2 = new_conv(&pool, "t", "chat", None).await;
    let other_phone = new_conv(&pool, "u", "phone", None).await;
    // U의 폰이지만 T가 연락처 → 후보
    let char_phone = new_conv(
        &pool,
        "u",
        "phone",
        Some(json!({ "phone": { "owner": { "kind": "character", "id": "u" }, "contact": { "kind": "character", "id": "t" } } })),
    )
    .await;
    let own_phone = new_conv(&pool, "t", "phone", None).await;

    assert!(link(&pool, &chat, &chat2).await.is_err());
    assert!(link(&pool, &chat, &other_phone).await.is_err());
    let mut ids: Vec<String> = candidates(&pool, &chat).await.unwrap().into_iter().map(|c| c.id).collect();
    ids.sort();
    let mut want = vec![char_phone.clone(), own_phone];
    want.sort();
    assert_eq!(ids, want);

    let back: Vec<String> = candidates(&pool, &char_phone).await.unwrap().into_iter().map(|c| c.id).collect();
    assert!(back.contains(&chat) && back.contains(&chat2) && !back.contains(&other_phone));
}
