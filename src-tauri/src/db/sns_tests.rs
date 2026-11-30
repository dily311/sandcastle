use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::service::data::trash::{self, TrashKind};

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

    let list = get_all_sns_posts(&db, "instagram", "persona", "min").await.unwrap();
    assert_eq!(list.iter().map(|p| p.caption.as_str()).collect::<Vec<_>>(), ["new", "old"]);
    assert_eq!(list[0].comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
    assert!(list[1].comments.is_empty() && list[1].id == a);
    assert!(get_all_sns_posts(&db, "x", "persona", "min").await.unwrap().is_empty());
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
    assert!(get_all_sns_posts(&db, "instagram", "persona", "min").await.unwrap().is_empty());

    trash::restore(&db, dir.path(), &item.id).await.unwrap();
    let back = get_all_sns_posts(&db, "instagram", "persona", "min").await.unwrap();
    assert_eq!((back.len(), back[0].comments.len()), (1, 1));
}
