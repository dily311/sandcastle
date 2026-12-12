use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::service::{
    data::trash::{self, TrashKind},
    sns::*,
};
async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    pool
}

fn post(owner: &str, caption: &str, at: i64) -> SnsPostInput {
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
        image_prompt: "a cottage in the forest".into(),
        image_path: None,
        location: String::new(),
        likes: 3,
        liked: false,
        meta: None,
        created_at: Some(at),
        host_conversation_id: None,
    }
}

fn comment(post_id: &str, text: &str, at: i64) -> SnsCommentInput {
    SnsCommentInput {
        id: None,
        post_id: post_id.into(),
        author_kind: "persona".into(),
        author_id: Some("min".into()),
        author_name: "Min".into(),
        text: text.into(),
        created_at: Some(at),
    }
}

#[tokio::test]
async fn posts_are_per_owner_newest_first_with_comments_oldest_first() {
    let db = pool().await;
    let a = upsert_sns_posts(&db, &post("min", "old", 1)).await.unwrap();
    let b = upsert_sns_posts(&db, &post("min", "new", 2)).await.unwrap();
    upsert_sns_posts(&db, &post("other", "not mine", 3)).await.unwrap();
    upsert_sns_comments(&db, &comment(&b, "second", 20)).await.unwrap();
    upsert_sns_comments(&db, &comment(&b, "first", 10)).await.unwrap();

    let list = get_all_sns_posts(&db, "instagram", "persona", "min", None).await.unwrap();
    assert_eq!(list.iter().map(|p| p.caption.as_str()).collect::<Vec<_>>(), ["new", "old"]);
    assert_eq!(list[0].comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
    assert!(list[1].comments.is_empty() && list[1].id == a);
    assert!(get_all_sns_posts(&db, "x", "persona", "min", None).await.unwrap().is_empty());
}

#[tokio::test]
async fn edit_keeps_created_at_and_like_toggles_count_once() {
    let db = pool().await;
    let id = upsert_sns_posts(&db, &post("min", "hi", 5)).await.unwrap();
    let mut edit = post("min", "edited", 999);
    edit.id = Some(id.clone());
    upsert_sns_posts(&db, &edit).await.unwrap();
    let p = get_sns_post(&db, &id).await.unwrap();
    assert_eq!((p.caption.as_str(), p.created_at, p.likes), ("edited", 5, 3));

    assert!(update_sns_post_liked(&db, &id, true).await.unwrap());
    assert!(!update_sns_post_liked(&db, &id, true).await.unwrap(), "이미 눌렀으면 그대로");
    let p = get_sns_post(&db, &id).await.unwrap();
    assert_eq!((p.liked, p.likes), (true, 4));
    update_sns_post_liked(&db, &id, false).await.unwrap();
    assert_eq!(get_sns_post(&db, &id).await.unwrap().likes, 3);
}

#[tokio::test]
async fn delete_goes_to_trash_with_comments_and_restores() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let id = upsert_sns_posts(&db, &post("min", "숲 속 오두막에서", 1)).await.unwrap();
    upsert_sns_comments(&db, &comment(&id, "예쁘다", 2)).await.unwrap();

    let item = trash::move_to_trash(&db, dir.path(), TrashKind::SnsPost, &id).await.unwrap();
    assert_eq!((item.label.as_str(), item.rows), ("숲 속 오두막에서", 2));
    assert!(get_all_sns_posts(&db, "instagram", "persona", "min", None).await.unwrap().is_empty());

    trash::restore(&db, dir.path(), &item.id).await.unwrap();
    let back = get_all_sns_posts(&db, "instagram", "persona", "min", None).await.unwrap();
    assert_eq!((back.len(), back[0].comments.len()), (1, 1));
}

#[tokio::test]
async fn worldinfo_filters_attached_books_and_always_adds_character_cast() {
    let db = pool().await;
    for sql in [
        // 1) 페르소나·캐릭터·연락처 등록
        "INSERT INTO personas (id, name, created_at, updated_at) VALUES ('min', 'Min', 1, 1)",
        "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('sera', 'Seraphina', '숲의 수호자', 1, 1)",
        "INSERT INTO phone_links (owner_kind, owner_id, contact_kind, contact_id, created_at) VALUES ('persona', 'min', 'character', 'sera', 1)",
        // 2) "약초 시장" 키워드가 있는 폰 대화 (SNS는 대화를 읽지 않으므로 그 키워드 항목은 켜지지 않아야 함)
        "INSERT INTO conversations (id, character_id, persona_id, title, mode, created_at, updated_at) VALUES ('c1', 'sera', 'min', '폰 대화', 'phone', 1, 1)",
        "INSERT INTO messages (id, conversation_id, seq, role, content, created_at) VALUES ('m1', 'c1', 1, 'user', '내일 약초 시장 같이 갈래?', 1)",
        // 3) 로어북 및 항목
        "INSERT INTO worldinfo_books (id, name, description) VALUES ('b1', '세계관', '')",
        "INSERT INTO worldinfo_books (id, name, description) VALUES ('b2', 'test', '')",
        "INSERT INTO character_worldinfo (character_id, book_id) VALUES ('sera', 'b1')",
        r#"INSERT INTO worldinfo_entries (id, book_id, keys, content, constant) VALUES
         ('e1', 'b1', '[]', 'Eldoria is a quiet forest kingdom.', 1)"#,
        r#"INSERT INTO worldinfo_entries (id, book_id, keys, content, constant) VALUES
         ('e2', 'b1', '["약초 시장"]', 'The herb market opens on Sundays.', 0)"#,
        r#"INSERT INTO worldinfo_entries (id, book_id, keys, content, constant) VALUES
         ('e3', 'b1', '["용"]', 'Dragons sleep in the north.', 0)"#,
        r#"INSERT INTO worldinfo_entries (id, book_id, keys, content, constant) VALUES
         ('e4', 'b2', '[]', 'Not attached to anyone.', 1)"#,
        // 4) 캐릭터 출연진 (M46, 상시가 아니고 키워드가 없어도 상시 포함되어야 함)
        r#"INSERT INTO cast_members (id, character_id, name, description, keys, created_at) VALUES
         ('m5', 'sera', 'Rina', 'Rina hates rain.', '["안나오는키워드"]', 1)"#,
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&db)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let parts = feed_parts("instagram", "Min", 10, &accounts, &HashMap::new());
    let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
    let wi = world_info(&db, "persona", "min", &ids, true).await.unwrap();

    assert_eq!(wi.len(), 4, "붙은 로어북(b1)의 켜진 항목(e1, e2, e3)과 출연진");
    assert!(wi.iter().find(|e| e.id == "cast:m5").unwrap().constant, "출연진 설명은 constant=true로");

    let prompt = assemble(&db, DEFAULT_PRESET, "Min", parts, wi).await.unwrap();
    let all: Vec<&str> = prompt.messages.iter().map(|m| m.content.as_str()).collect();
    let joined = all.join("\n---\n");

    assert!(all[0].contains("10 new posts"), "지시가 맨 앞 블록: {joined}");
    assert!(
        joined.contains("Eldoria is a quiet forest kingdom.") && joined.contains("Rina: Rina hates rain."),
        "{joined}"
    );
    assert!(
        !joined.contains("The herb market") && !joined.contains("Dragons sleep") && !joined.contains("Not attached"),
        "대화 기록을 넣지 않으므로 키워드 항목은 켜지지 않고, 안 붙은 로어북은 빠짐: {joined}"
    );
    assert!(joined.contains("[Accounts]\n- Seraphina") && joined.contains("Write the feed now."), "{joined}");
}

/// 대화방 폰 피드 (2026-12-08 결정): 대화방마다 따로, 전역 피드와 섞이지 않고, 대화방을 지우면 같이 지워진다
#[tokio::test]
async fn room_feed_is_separate_and_goes_with_its_host() {
    let db = pool().await;
    for sql in [
        "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('sera', 'Seraphina', 'forest guardian', 0, 0), ('aria', 'Aria', 'knight', 0, 0)",
        "INSERT INTO personas (id, name, created_at, updated_at) VALUES ('min', 'Min', 0, 0)",
        "INSERT INTO conversations (id, title, character_id, persona_id, created_at, updated_at) VALUES ('room', 't', 'sera', 'min', 0, 0), ('other', 't', 'sera', 'min', 0, 0)",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&db).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    upsert_sns_posts(&db, &post("min", "global", 1)).await.unwrap();
    let in_room = |caption: &str, host: &str| SnsPostInput {
        host_conversation_id: Some(host.into()),
        ..post("min", caption, 2)
    };
    let room_post = upsert_sns_posts(&db, &in_room("room", "room")).await.unwrap();
    upsert_sns_comments(&db, &comment(&room_post, "still here", 3)).await.unwrap();
    upsert_sns_posts(&db, &in_room("other room", "other")).await.unwrap();
    let reopened = get_all_sns_posts(&db, "instagram", "persona", "new", Some("room")).await.unwrap();
    assert_eq!(reopened.len(), 1);
    assert_eq!(reopened[0].id, room_post);
    assert_eq!(reopened[0].comments[0].text, "still here");
    assert!(get_all_sns_posts(&db, "instagram", "persona", "new", None).await.unwrap().is_empty());

    let caps = |l: Vec<SnsPost>| l.into_iter().map(|p| p.caption).collect::<Vec<_>>();
    assert_eq!(caps(get_all_sns_posts(&db, "instagram", "persona", "min", None).await.unwrap()), ["global"]);
    assert_eq!(
        caps(get_all_sns_posts(&db, "instagram", "persona", "min", Some("room")).await.unwrap()),
        ["room"]
    );

    // 대화방 폰 계정: 대화방 캐릭터 + 더한 캐릭터 + 출연진(캐릭터 출연진 중 여기서 끈 것 빼고 + 대화방 출연진)
    crate::db::phone::add_chat_contact(&db, "room", "aria").await.unwrap();
    sqlx::query(
        "INSERT INTO cast_members (id, character_id, conversation_id, name, description, sort_order, created_at) VALUES
         ('rina', 'sera', NULL, 'Rina', 'sister', 0, 0),
         ('off', 'sera', NULL, 'Off Here', 'hidden here', 1, 0),
         ('cafe', NULL, 'room', 'Cafe Owner', 'kind barista', 0, 0)",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO conversation_cast_off (conversation_id, cast_member_id, created_at) VALUES ('room', 'off', 0)")
        .execute(&db)
        .await
        .unwrap();
    let accs = room_accounts(&db, "room").await.unwrap();
    assert_eq!(
        accs.iter().map(|a| (a.kind.as_str(), a.id.as_str())).collect::<Vec<_>>(),
        [("character", "sera"), ("character", "aria"), ("cast", "rina"), ("cast", "cafe")]
    );
    assert_eq!(room_owner(&db, "room").await.unwrap(), "min");
    // 피드 로어북의 출연진 설명도 계정과 같은 집합: 여기서 끈 출연진은 넣지 않는다 (M47-2)
    let wi = crate::service::sns::feed_world_info(&db, "persona", "min", &accs, Some("room")).await.unwrap();
    let cast_ids: Vec<&str> = wi.iter().filter(|e| e.book_id == "cast").map(|e| e.id.as_str()).collect();
    assert_eq!(cast_ids, ["cast:rina", "cast:cafe"]);

    // 출연진이 쓴 글은 author_kind = cast
    let text = r#"{"posts":[{"author":"Cafe Owner","caption":"new latte","image":"","likes":2,"minutesAgo":5,"comments":[{"author":"Aria","text":"yum"}]}]}"#;
    let items = parse_posts(text, "instagram", "persona", "min", "Min", &accs, 1_000_000).unwrap();
    assert_eq!((items[0].0.author_kind.as_str(), items[0].0.author_id.as_deref()), ("cast", Some("cafe")));
    assert_eq!(items[0].1[0].author_kind, "character");

    sqlx::query("DELETE FROM conversations WHERE id = 'room'").execute(&db).await.unwrap();
    assert!(get_all_sns_posts(&db, "instagram", "persona", "min", Some("room")).await.unwrap().is_empty());
    assert_eq!(caps(get_all_sns_posts(&db, "instagram", "persona", "min", None).await.unwrap()), ["global"]);
}
