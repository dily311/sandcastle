//! 대화방 폰 (폰 개편 1단계): host_conversation_id · 출연진 연락처(M46) · 대화방 폰 연락처
use sqlx::SqlitePool;

use super::{
    conversation::{create_conversation, get_conversation},
    phone::{self, Who},
};
use crate::{
    models::{
        cast::{CastMember, CastMemberInput},
        conversation::ConversationInput,
    },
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

/// 대화방 출연진 (대화방 폰의 출연진 연락처)
async fn room_cast(db: &SqlitePool, host: &str, name: &str) -> CastMember {
    crate::service::chat::cast::upsert_member(
        db,
        CastMemberInput {
            id: None,
            character_id: None,
            conversation_id: Some(host.into()),
            name: name.into(),
            description: "barista at the corner cafe".into(),
            avatar: None,
            avatar_fit: None,
            color: None,
            status: String::new(),
            always_active: false,
            keys: vec![],
            aliases: vec![],
            enabled: true,
        },
    )
    .await
    .unwrap()
}

/// 대화방 출연진 이름 (순서대로)
async fn room_cast_names(db: &SqlitePool, host: &str) -> Vec<(String, String)> {
    super::cast::list_conversation_cast(db, host)
        .await
        .unwrap()
        .into_iter()
        .map(|m| (m.id, m.name))
        .collect()
}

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
    let found = phone::find_hosted_phone_conversation(&db, &host.id, "default", Who { kind: "character", id: "sera" })
        .await
        .unwrap();
    assert_eq!(found.as_deref(), Some(p.id.as_str()));
    let none = phone::find_hosted_phone_conversation(
        &db,
        &host.id,
        "default",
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
async fn cast_contact_phone_conversation_is_found_and_goes_with_the_member() {
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let a = room_cast(&db, &host.id, "Mina").await;
    // 출연진과의 폰 대화: meta.phone.contact로 찾고, 출연진을 지우면 대화도 지워진다
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": a.id } } });
    let p = create_conversation(&db, conv("sera", "phone", Some(&host.id), Some(meta))).await.unwrap();
    let found = phone::find_hosted_phone_conversation(&db, &host.id, "default", Who { kind: "cast", id: &a.id })
        .await
        .unwrap();
    assert_eq!(found.as_deref(), Some(p.id.as_str()));
    // 같은 대화방의 호스트 캐릭터 폰 대화로 잘못 잡히지 않음
    let as_char = phone::find_hosted_phone_conversation(&db, &host.id, "default", Who { kind: "character", id: "sera" })
        .await
        .unwrap();
    assert!(as_char.is_none());
    crate::service::chat::cast::delete_member(&db, &a.id).await.unwrap();
    assert_eq!(count(&db, &format!("SELECT COUNT(*) FROM conversations WHERE id = '{}'", p.id)).await, 0);
    assert_eq!(count(&db, &format!("SELECT COUNT(*) FROM conversations WHERE id = '{}'", host.id)).await, 1);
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

    // 호스트 대화방을 지우면 소속 폰 대화·대화방 출연진·대화방 연락처가 같이 지워진다
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    room_cast(&db, &host.id, "Mina").await;
    create_conversation(&db, conv("kai", "phone", Some(&host.id), None)).await.unwrap();
    sqlx::query("DELETE FROM conversations WHERE id = ?").bind(&host.id).execute(&db).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM cast_members").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM chat_phone_contacts").await, 0);
}

#[tokio::test]
async fn trashing_host_takes_and_restores_its_phone() {
    let (_d, base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    character(&db, "kai", "Kai").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    let mina = room_cast(&db, &host.id, "Mina").await;
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": mina.id } } });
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
    assert_eq!(count(&db, "SELECT COUNT(*) FROM cast_members").await, 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM chat_phone_contacts").await, 0);

    trash::restore(&db, &base, &item.id).await.unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM conversations").await, 3);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM messages WHERE id = 'm1'").await, 1);
    assert_eq!(phone::list_chat_contacts(&db, &host.id).await.unwrap().len(), 1);
    assert_eq!(room_cast_names(&db, &host.id).await.len(), 1);
    for id in [&p1.id, &p2.id] {
        let c = get_conversation(&db, id).await.unwrap();
        assert_eq!(c.host_conversation_id.as_deref(), Some(host.id.as_str()));
    }
}

#[tokio::test]
async fn cast_contact_is_the_other_side_of_the_prompt() {
    use crate::service::chat::phone::sides;
    let (_d, base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let mina = room_cast(&db, &host.id, "Mina").await;
    let ch = super::conversation::get_character(&db, "sera").await.unwrap();
    let persona = super::conversation::get_persona(&db, "default").await.unwrap();
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": mina.id } } });
    let (me, other, swap) = sides(&db, Some(&meta), &ch, &persona).await.unwrap();
    assert_eq!((me.kind.as_str(), me.id.as_str()), ("persona", "default"));
    assert_eq!((other.kind.as_str(), other.name.as_str()), ("cast", "Mina"));
    assert_eq!(other.description, "barista at the corner cafe");
    assert!(other.character_id().is_none(), "캐릭터 이미지 에셋은 쓰지 않음");
    assert!(swap, "{{char}}를 출연진 인물로 바꿔야 함");
    // 캐릭터 연락처(meta.phone 없음)는 그대로
    let (_, other, swap) = sides(&db, None, &ch, &persona).await.unwrap();
    assert_eq!(other.name, "Seraphina");
    assert!(!swap);
    // 지운 연락처면 알기 쉬운 오류
    sqlx::query("DELETE FROM cast_members WHERE id = ?").bind(&mina.id).execute(&db).await.unwrap();
    let _ = &base;
    assert!(sides(&db, Some(&meta), &ch, &persona).await.is_err());
}
#[tokio::test]
async fn group_room_sides_are_all_members() {
    use crate::service::chat::phone::{group_members, group_rule, sides};
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    character(&db, "aria", "Aria").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let mina = room_cast(&db, &host.id, "Mina").await;
    let ch = super::conversation::get_character(&db, "sera").await.unwrap();
    let persona = super::conversation::get_persona(&db, "default").await.unwrap();
    let meta = serde_json::json!({ "phone": {
        "owner": { "kind": "persona", "id": "default" },
        "contact": { "kind": "group", "id": "g1" },
        "group": { "members": [{ "kind": "character", "id": "aria" }, { "kind": "cast", "id": mina.id }, { "kind": "character", "id": "gone" }] },
    } });
    assert_eq!(group_members(Some(&meta)).unwrap().len(), 3);
    let (me, other, swap) = sides(&db, Some(&meta), &ch, &persona).await.unwrap();
    assert_eq!(me.kind, "persona");
    assert_eq!((other.kind.as_str(), other.name.as_str()), ("group", "Aria, Mina"), "지워진 멤버는 건너뜀");
    assert!(other.description.contains("Mina: barista at the corner cafe"));
    assert!(swap);
    let preset = crate::service::app_prompts::PresetPrompts::default();
    let rule = group_rule(Some(&meta), &me, &other, &preset).unwrap();
    assert!(rule.contains("Aria, Mina") && !rule.contains("{{"));
    // 나를 뺀 방은 멤버끼리 대화하는 지시
    let mut watch = meta.clone();
    watch["phone"]["group"]["withOwner"] = serde_json::json!(false);
    let w = group_rule(Some(&watch), &me, &other, &preset).unwrap();
    assert!(w != rule && w.contains("only reads along"));
    // 1:1 폰 대화는 단체가 아님
    assert!(group_members(None).is_none());
    let (me, other, _) = sides(&db, None, &ch, &persona).await.unwrap();
    assert!(group_rule(None, &me, &other, &preset).is_none());
}

async fn msg(db: &SqlitePool, conv: &str, id: &str, seq: i64, at: i64) {
    sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, ?, ?, 'user', ?, ?, ?)")
        .bind(id)
        .bind(conv)
        .bind(seq)
        .bind(id)
        .bind(at)
        .bind(at)
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn branching_host_copies_its_phone_up_to_the_branch_time() {
    use crate::service::chat::room_phone::branch_room_phones;
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    character(&db, "kai", "Kai").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    msg(&db, &host.id, "h1", 1, 100).await;
    msg(&db, &host.id, "h2", 2, 300).await;
    phone::add_chat_contact(&db, &host.id, "kai").await.unwrap();
    let mina = room_cast(&db, &host.id, "Mina").await;
    let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": mina.id } } });
    let with_mina = create_conversation(&db, conv("sera", "phone", Some(&host.id), Some(meta))).await.unwrap();
    msg(&db, &with_mina.id, "m1", 1, 150).await;
    msg(&db, &with_mina.id, "m2", 2, 250).await;
    msg(&db, &with_mina.id, "m3", 3, 350).await;
    // 분기 시각 뒤에만 문자가 있는 폰은 복제하지 않음
    let later = create_conversation(&db, conv("kai", "phone", Some(&host.id), None)).await.unwrap();
    msg(&db, &later.id, "k1", 1, 400).await;

    // h2(300)에서 분기
    let new_host = super::chat_ui::copy_conversation(&db, &host.id, "branch", Some("h2")).await.unwrap();
    assert_eq!(get_conversation(&db, &new_host).await.unwrap().host_conversation_id, None);
    let cast_map = crate::service::chat::cast::copy_room_cast(&mut db.acquire().await.unwrap(), &host.id, &new_host)
        .await
        .unwrap();
    assert_eq!(branch_room_phones(&db, &host.id, &new_host, 300, &cast_map).await.unwrap(), 1);

    let phones = phone::list_hosted_phone_conversations(&db, &new_host).await.unwrap();
    assert_eq!(phones.len(), 1);
    let copied = get_conversation(&db, &phones[0]).await.unwrap();
    let ids: Vec<String> = sqlx::query_scalar("SELECT content FROM messages WHERE conversation_id = ? ORDER BY seq")
        .bind(&copied.id)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ids, vec!["m1", "m2"], "분기 시각 이후 문자는 빠짐");
    // 대화방 출연진은 새 대화방 소속 새 id로, 폰 대화도 그 id를 가리킴
    let new_customs = room_cast_names(&db, &new_host).await;
    assert_eq!(new_customs.len(), 1);
    assert_ne!(new_customs[0].0, mina.id);
    let contact_id = copied
        .meta
        .as_ref()
        .and_then(|m| m.pointer("/phone/contact/id"))
        .and_then(|v| v.as_str())
        .unwrap();
    assert_eq!(contact_id, new_customs[0].0);
    assert_eq!(phone::list_chat_contacts(&db, &new_host).await.unwrap().len(), 1);
    // 원래 대화방은 그대로
    assert_eq!(phone::list_hosted_phone_conversations(&db, &host.id).await.unwrap().len(), 2);
    assert_eq!(room_cast_names(&db, &host.id).await[0].0, mina.id);

    // 폰 대화를 분기하면 같은 대화방에 남는다
    let phone_branch = super::chat_ui::copy_conversation(&db, &with_mina.id, "pb", Some("m2")).await.unwrap();
    assert_eq!(
        get_conversation(&db, &phone_branch).await.unwrap().host_conversation_id.as_deref(),
        Some(host.id.as_str())
    );
}

/// M47-5: 대화방 SNS 피드도 분기 시각까지 (글·그때까지의 댓글, 출연진 글쓴이는 새 id로)
#[tokio::test]
async fn branching_host_copies_its_sns_up_to_the_branch_time() {
    use crate::service::chat::room_phone::branch_room_sns;
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    msg(&db, &host.id, "h1", 1, 100).await;
    let mina = room_cast(&db, &host.id, "Mina").await;
    for (id, at, kind, author) in [
        ("p1", 100, "cast", mina.id.as_str()),
        ("p2", 200, "character", "sera"),
        ("p3", 400, "character", "sera"),
    ] {
        sqlx::query(
            "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, caption, likes, liked, created_at, host_conversation_id)
             VALUES (?, 'instagram', 'persona', 'default', ?, ?, 'x', ?, 3, 1, ?, ?)",
        )
        .bind(id)
        .bind(kind)
        .bind(author)
        .bind(id)
        .bind(at)
        .bind(&host.id)
        .execute(&db)
        .await
        .unwrap();
    }
    for (id, at) in [("c1", 150), ("c2", 500)] {
        sqlx::query("INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at) VALUES (?, 'p1', 'cast', ?, 'Mina', ?, ?)")
            .bind(id)
            .bind(&mina.id)
            .bind(id)
            .bind(at)
            .execute(&db)
            .await
            .unwrap();
    }

    let new_host = super::chat_ui::copy_conversation(&db, &host.id, "branch", Some("h1")).await.unwrap();
    let cast_map = crate::service::chat::cast::copy_room_cast(&mut db.acquire().await.unwrap(), &host.id, &new_host)
        .await
        .unwrap();
    assert_eq!(branch_room_sns(&db, &host.id, &new_host, 300, &cast_map).await.unwrap(), 2);

    let posts: Vec<(String, String, Option<String>, i64, i64)> =
        sqlx::query_as("SELECT id, caption, author_id, likes, liked FROM sns_posts WHERE host_conversation_id = ? ORDER BY created_at")
            .bind(&new_host)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(posts.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["p1", "p2"], "분기 시각 뒤 글은 빠짐");
    assert!(posts.iter().all(|p| p.0 != "p1" && p.0 != "p2"), "새 id");
    assert_eq!(posts[0].2.as_deref(), cast_map.get(&mina.id).map(String::as_str), "출연진 글쓴이는 새 출연진");
    assert_eq!((posts[0].3, posts[0].4), (3, 1), "좋아요도 같이");
    let comments: Vec<(String, Option<String>)> = sqlx::query_as("SELECT text, author_id FROM sns_comments WHERE post_id = ?")
        .bind(&posts[0].0)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(comments.len(), 1, "분기 시각 뒤 댓글은 빠짐");
    assert_eq!(comments[0].1.as_deref(), cast_map.get(&mina.id).map(String::as_str));
    assert_eq!(count(&db, "SELECT COUNT(*) FROM sns_posts").await, 5, "원래 피드는 그대로");
}

#[tokio::test]
async fn global_sns_memory_is_only_for_global_phone() {
    use crate::service::memory_graph::{
        static_block::{include_global_sns, linked_ids},
        MemoryScope,
    };
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let room = create_conversation(&db, conv("sera", "phone", Some(&host.id), None)).await.unwrap();
    let global = create_conversation(&db, conv("sera", "phone", None, None)).await.unwrap();
    let (h, r, g) = (
        linked_ids(&db, &host.id).await,
        linked_ids(&db, &room.id).await,
        linked_ids(&db, &global.id).await,
    );
    assert_eq!((h, r.clone(), g.clone()), (vec![room.id.clone()], vec![host.id.clone()], vec![]));
    assert!(include_global_sns(MemoryScope::PhoneMsg, &g), "전역 폰은 전역 SNS 기억을 씀");
    assert!(!include_global_sns(MemoryScope::PhoneMsg, &r), "대화방 폰은 안 씀");
    assert!(!include_global_sns(MemoryScope::Chat, std::slice::from_ref(&room.id)), "일반 대화는 안 씀");
}

/// 대화별 일과 (M97-12): 캐릭터 출연진은 대화방 몫이 있으면 그것, 없으면 공통. 분기하면 따라가고 대화방·출연진을 지우면 같이 지워진다
#[tokio::test]
async fn cast_schedule_can_differ_per_conversation() {
    use crate::service::chat::schedule::ScheduleSlot;
    let (_dir, _base, db) = app_db().await;
    character(&db, "sera", "Sera").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let other = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let yuna = crate::service::chat::cast::upsert_member(
        &db,
        CastMemberInput {
            id: None,
            character_id: Some("sera".into()),
            conversation_id: None,
            name: "Yuna".into(),
            description: String::new(),
            avatar: None,
            avatar_fit: None,
            color: None,
            status: String::new(),
            always_active: false,
            keys: vec![],
            aliases: vec![],
            enabled: true,
        },
    )
    .await
    .unwrap();
    let slot = |activity: &str| ScheduleSlot {
        days: vec![1],
        start: "09:00".into(),
        end: "18:00".into(),
        activity: activity.into(),
        busy: 50,
        sleep: false,
    };
    let base = format!("cast:{}", yuna.id);
    phone::upsert_phone_schedules(&db, &base, &[slot("공통")]).await.unwrap();
    // 대화방 몫이 없으면 공통
    assert_eq!(phone::schedule_key_in(&db, &base, Some(&host.id)).await.unwrap(), base);
    let own = phone::schedule_override_key(&base, &host.id);
    phone::upsert_phone_schedules(&db, &own, &[slot("이 대화")]).await.unwrap();
    assert_eq!(phone::schedule_key_in(&db, &base, Some(&host.id)).await.unwrap(), own);
    assert_eq!(phone::schedule_key_in(&db, &base, Some(&other.id)).await.unwrap(), base, "다른 대화는 공통");
    assert_eq!(phone::schedule_key_in(&db, &base, None).await.unwrap(), base);
    assert_eq!(phone::schedule_base_key(&own), base);
    assert_eq!(phone::list_schedule_overrides(&db, &host.id).await.unwrap(), vec![own.clone()]);
    assert!(phone::list_schedule_overrides(&db, &other.id).await.unwrap().is_empty());

    // 분기하면 새 대화방 몫으로 복사
    let new_host = super::chat_ui::copy_conversation(&db, &host.id, "branch", None).await.unwrap();
    crate::service::chat::cast::copy_room_cast(&mut db.acquire().await.unwrap(), &host.id, &new_host)
        .await
        .unwrap();
    let copied = phone::schedule_override_key(&base, &new_host);
    assert_eq!(phone::get_phone_schedules(&db, &copied).await.unwrap(), vec![slot("이 대화")]);

    // 대화방을 지우면 그 몫만 지워짐
    super::conversation::delete_conversation(&db, &host.id).await.unwrap();
    assert!(phone::get_phone_schedules(&db, &own).await.unwrap().is_empty());
    assert_eq!(phone::get_phone_schedules(&db, &base).await.unwrap(), vec![slot("공통")]);
    // 출연진을 지우면 공통과 남은 대화방 몫 모두
    crate::service::chat::cast::delete_member(&db, &yuna.id).await.unwrap();
    assert!(phone::get_phone_schedules(&db, &copied).await.unwrap().is_empty());
    assert!(phone::get_phone_schedules(&db, &base).await.unwrap().is_empty());
}

#[tokio::test]
async fn timeline_phone_fork_skips_pending_and_keeps_its_own_head() {
    use crate::service::timeline::{fork, transition};
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Sera").await;
    let h = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let p = create_conversation(&db, conv("sera", "phone", Some(&h.id), None)).await.unwrap();
    msg(&db, &h.id, "start", 1, 100).await;
    msg(&db, &p.id, "a", 1, 100).await;
    sqlx::query("INSERT INTO messages(id,conversation_id,seq,role,content,meta,created_at,updated_at) VALUES('pending',?,2,'assistant','later',json_object('info',json_object('deliverAt',9000000000000)),100,100)").bind(&p.id).execute(&db).await.unwrap();
    msg(&db, &p.id, "b", 3, 100).await;
    msg(&db, &h.id, "future", 2, 100).await;
    let f = fork(&db, &p.id, Some("b"), "op").await.unwrap();
    assert_eq!(fork(&db, &p.id, Some("b"), "op").await.unwrap().id, f.id);
    assert!(fork(&db, &p.id, Some("a"), "op").await.is_err());
    let child = f.host_conversation_id.as_ref().unwrap();
    assert_ne!(child, &h.id);
    let seq: Vec<i64> = sqlx::query_scalar("SELECT seq FROM messages WHERE conversation_id=? ORDER BY seq")
        .bind(&f.id)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(seq, vec![1, 3]);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE conversation_id=?")
        .bind(child)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert!(transition(&db, &p.id, child, "cross", "bad").await.is_err());
    for _ in 0..2 {
        transition(&db, &f.id, child, "meet", "same").await.unwrap();
    }
    sqlx::query("DELETE FROM conversations WHERE id=?").bind(&h.id).execute(&db).await.unwrap();
    let (parent, cut, head): (Option<String>, i64, i64) =
        sqlx::query_as("SELECT parent_timeline_id,fork_event_seq,head_event_seq FROM conversation_timelines WHERE id=?")
            .bind(child)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(parent.is_none());
    assert_eq!(head, cut + 1);
    assert_eq!(cut, 4);
}

#[tokio::test]
async fn timeline_global_phone_fork_keeps_branch_without_joining_a_host() {
    use crate::service::timeline::fork;
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Sera").await;
    let p = create_conversation(&db, conv("sera", "phone", None, None)).await.unwrap();
    msg(&db, &p.id, "first", 1, 100).await;
    msg(&db, &p.id, "second", 2, 100).await;
    let f = fork(&db, &p.id, Some("first"), "global").await.unwrap();
    assert_eq!(fork(&db, &p.id, Some("first"), "global").await.unwrap().id, f.id);
    assert!(f.host_conversation_id.is_none());
    assert_eq!(f.meta.as_ref().unwrap()["branch"]["parentId"], p.id);
    let counts: (i64, i64) = sqlx::query_as("SELECT COUNT(*),(SELECT COUNT(*) FROM timeline_channels WHERE room=?1) FROM messages WHERE conversation_id=?1")
        .bind(&f.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(counts, (1, 0));
}

#[tokio::test]
async fn hosted_phone_conversation_belongs_to_one_persona() {
    let (_d, _base, db) = app_db().await;
    character(&db, "sera", "Seraphina").await;
    let host = create_conversation(&db, conv("sera", "chat", None, None)).await.unwrap();
    let sera = || Who { kind: "character", id: "sera" };
    // 페르소나를 저장하지 않은 예전 방은 누가 써도 그 방
    let legacy = create_conversation(&db, conv("sera", "phone", Some(&host.id), None)).await.unwrap();
    let found = phone::find_hosted_phone_conversation(&db, &host.id, "default", sera()).await.unwrap();
    assert_eq!(found.as_deref(), Some(legacy.id.as_str()));
    // 그 페르소나의 방이 있으면 그 방이 먼저이고, 다른 페르소나에게는 보이지 않는다
    let mut input = conv("sera", "phone", Some(&host.id), None);
    input.persona_id = "default".into();
    let mine = create_conversation(&db, input).await.unwrap();
    let found = phone::find_hosted_phone_conversation(&db, &host.id, "default", sera()).await.unwrap();
    assert_eq!(found.as_deref(), Some(mine.id.as_str()));
    let other = phone::find_hosted_phone_conversation(&db, &host.id, "jun", sera()).await.unwrap();
    assert_eq!(other.as_deref(), Some(legacy.id.as_str()));
}
