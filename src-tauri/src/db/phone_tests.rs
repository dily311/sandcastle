//! 대화방 폰 (폰 개편 1단계): host_conversation_id · 커스텀 연락처 · 대화방 폰 연락처
use sqlx::SqlitePool;

use super::{
    conversation::{create_conversation, get_conversation},
    phone::{self, Who},
};
use crate::{
    models::conversation::{ConversationInput, PhoneCustomContactInput},
    service::data::trash::{self, TrashKind},
};

async fn app_db() -> (tempfile::TempDir, std::path::PathBuf, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("appdata");
    let db = super::conn::init_pool(base.clone()).await.unwrap();
    (dir, base, db)
}

async fn character(db: &SqlitePool, id: &str, name: &str) {
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES (?, ?, 0, 0)")
        .bind(id)
        .bind(name)
        .execute(db)
        .await
        .unwrap();
}

fn conv(character_id: &str, mode: &str, host: Option<&str>, meta: Option<serde_json::Value>) -> ConversationInput {
    ConversationInput {
        host_conversation_id: host.map(str::to_string),
        title: "t".into(),
        character_id: character_id.into(),
        persona_id: String::new(),
        world_info_ids: vec![],
        mode: mode.into(),
        meta,
        images_enabled: None,
    }
}

fn custom(host: Option<&str>, name: &str) -> PhoneCustomContactInput {
    PhoneCustomContactInput {
        id: None,
        host_conversation_id: host.map(str::to_string),
        owner_kind: None,
        owner_id: None,
        name: name.into(),
        description: "barista at the corner cafe".into(),
        avatar: None,
        avatar_fit: None,
        color: None,
        status: String::new(),
    }
}

const ME: Who<'static> = Who {
    kind: "persona",
    id: "default",
};

async fn count(db: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).fetch_one(db).await.unwrap()
}

#[tokio::test]
async fn hosted_phone_conversation_keeps_its_host() {
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    assert_eq!(host.host_conversation_id, None);
    let p = create_conversation(&db, conv("sera", "phone", Some(&host.id), None)).await.unwrap();
    assert_eq!(p.host_conversation_id.as_deref(), Some(host.id.as_str()));
    // 뷰로 읽어도 그대로
    let read = get_conversation(&db, &p.id).await.unwrap();
    assert_eq!(read.host_conversation_id.as_deref(), Some(host.id.as_str()));
    assert_eq!(phone::list_hosted_phone_conversations(&db, &host.id).await.unwrap(), vec![p.id.clone()]);
    // 캐릭터 연락처는 character_id로 찾는다
    let found = phone::find_hosted_phone_conversation(&db, &host.id, Who { kind: "character", id: "sera" })
        .await
        .unwrap();
    assert_eq!(found.as_deref(), Some(p.id.as_str()));
    let none = phone::find_hosted_phone_conversation(
        &db,
        &host.id,
        Who {
            kind: "character",
            id: "other",
        },
    )
    .await
    .unwrap();
    assert!(none.is_none());
}

#[tokio::test]
async fn custom_contacts_by_host_and_by_owner() {
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let a = phone::upsert_custom_contact(&db, &custom(Some(&host.id), "Mina"), ME).await.unwrap();
    let b = phone::upsert_custom_contact(&db, &custom(Some(&host.id), "Joon"), ME).await.unwrap();
    let g = phone::upsert_custom_contact(&db, &custom(None, "Global"), ME).await.unwrap();
    assert_eq!((a.sort_order, b.sort_order, g.sort_order), (0, 1, 0));
    let in_room: Vec<String> = phone::list_custom_contacts_of_host(&db, &host.id)
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(in_room, vec!["Mina", "Joon"]);
    let global: Vec<String> = phone::list_custom_contacts_of_owner(&db, ME)
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(global, vec!["Global"], "대화방 소속은 전역 목록에 섞이지 않음");

    // 고치기: 소속은 그대로
    let mut edit = custom(None, "Mina Park");
    edit.id = Some(a.id.clone());
    edit.status = "on shift".into();
    let a2 = phone::upsert_custom_contact(&db, &edit, ME).await.unwrap();
    assert_eq!((a2.name.as_str(), a2.status.as_str()), ("Mina Park", "on shift"));
    assert_eq!(a2.host_conversation_id.as_deref(), Some(host.id.as_str()));

    // 커스텀 연락처와의 폰 대화: meta.phone.contact로 찾고, 연락처를 지우면 대화도 지워진다
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "custom", "id": a.id } } });
    let p = create_conversation(&db, conv("sera", "phone", Some(&host.id), Some(meta))).await.unwrap();
    let found = phone::find_hosted_phone_conversation(&db, &host.id, Who { kind: "custom", id: &a.id })
        .await
        .unwrap();
    assert_eq!(found.as_deref(), Some(p.id.as_str()));
    // 같은 대화방의 호스트 캐릭터 폰 대화로 잘못 잡히지 않음
    let as_char = phone::find_hosted_phone_conversation(&db, &host.id, Who { kind: "character", id: "sera" })
        .await
        .unwrap();
    assert!(as_char.is_none());
    assert!(phone::delete_custom_contact(&db, &a.id).await.unwrap());
    assert_eq!(count(&db, &format!("SELECT COUNT(*) FROM conversations WHERE id = '{}'", p.id)).await, 0);
    assert!(!phone::delete_custom_contact(&db, &a.id).await.unwrap());
}

#[tokio::test]
async fn chat_contacts_follow_character_and_host_deletes() {
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    character(&db, "kai", "Kai").await;
    character(&db, "lin", "Lin").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    phone::add_chat_contact(&db, &host.id, "lin").await.unwrap();
    // 두 번 더해도 하나
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    assert!(phone::set_chat_contact_status(&db, &host.id, "kai", "busy").await.unwrap());
    let list = phone::list_chat_contacts(&db, &host.id).await.unwrap();
    assert_eq!(list.iter().map(|c| c.character_id.as_str()).collect::<Vec<_>>(), vec!["kai", "lin"]);
    assert_eq!(list[0].status, "busy");

    // 캐릭터를 지우면 그 연락처만 빠진다 (FK CASCADE)
    sqlx::query("DELETE FROM characters WHERE id = 'lin'").execute(&db).await.unwrap();
    assert_eq!(phone::list_chat_contacts(&db, &host.id).await.unwrap().len(), 1);
    assert!(phone::remove_chat_contact(&db, &host.id, "kai").await.unwrap());
    assert!(phone::list_chat_contacts(&db, &host.id).await.unwrap().is_empty());

    // 호스트 대화방을 지우면 소속 폰 대화·커스텀 연락처·대화방 연락처가 같이 지워진다
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    phone::upsert_custom_contact(&db, &custom(Some(&host.id), "Mina"), ME).await.unwrap();
    create_conversation(&db, conv("kai", "phone", Some(&host.id), None)).await.unwrap();
    sqlx::query("DELETE FROM conversations WHERE id = ?").bind(&host.id).execute(&db).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM phone_custom_contacts").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM chat_phone_contacts").await, 0);
}

#[tokio::test]
async fn trashing_host_takes_and_restores_its_phone() {
    let (_d, base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    character(&db, "kai", "Kai").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    let mina = phone::upsert_custom_contact(&db, &custom(Some(&host.id), "Mina"), ME).await.unwrap();
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "custom", "id": mina.id } } });
    let p1 = create_conversation(&db, conv("kai", "phone", Some(&host.id), None)).await.unwrap();
    let p2 = create_conversation(&db, conv("sera", "phone", Some(&host.id), Some(meta))).await.unwrap();
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES ('m1', ?, 1, 'user', 'hi', 1, 1)")
        .bind(&p1.id)
        .execute(&db)
        .await
        .unwrap();

    let item = trash::move_to_trash(&db, &base, TrashKind::Conversation, &host.id).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM messages").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM phone_custom_contacts").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM chat_phone_contacts").await, 0);

    trash::restore(&db, &base, &item.id).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations").await, 3);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM messages WHERE id = 'm1'").await, 1);
    assert_eq!(phone::list_chat_contacts(&db, &host.id).await.unwrap().len(), 1);
    assert_eq!(phone::list_custom_contacts_of_host(&db, &host.id).await.unwrap().len(), 1);
    for id in [&p1.id, &p2.id] {
        let c = get_conversation(&db, id).await.unwrap();
        assert_eq!(c.host_conversation_id.as_deref(), Some(host.id.as_str()));
    }
}

#[tokio::test]
async fn custom_contact_is_the_other_side_of_the_prompt() {
    use crate::service::chat::phone::sides;
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let mina = phone::upsert_custom_contact(&db, &custom(Some(&host.id), "Mina"), ME).await.unwrap();
    let ch = super::conversation::get_character(&db, "sera").await.unwrap();
    let persona = super::conversation::get_persona(&db, "default").await.unwrap();
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "custom", "id": mina.id } } });
    let (me, other, swap) = sides(&db, Some(&meta), &ch, &persona).await.unwrap();
    assert_eq!((me.kind.as_str(), me.id.as_str()), ("persona", "default"));
    assert_eq!((other.kind.as_str(), other.name.as_str()), ("custom", "Mina"));
    assert_eq!(other.description, "barista at the corner cafe");
    assert!(other.character_id().is_none(), "캐릭터 이미지 에셋은 쓰지 않음");
    assert!(swap, "{{char}}를 커스텀 인물로 바꿔야 함");
    // 캐릭터 연락처(meta.phone 없음)는 그대로
    let (_, other, swap) = sides(&db, None, &ch, &persona).await.unwrap();
    assert_eq!(other.name, "Seraphina");
    assert!(!swap);
    // 지운 연락처면 알기 쉬운 오류
    phone::delete_custom_contact(&db, &mina.id).await.unwrap();
    assert!(sides(&db, Some(&meta), &ch, &persona).await.is_err());
}
