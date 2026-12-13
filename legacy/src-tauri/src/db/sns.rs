//! 폰 SNS 앱 (5-M-2-1, ADR-040): 게시물·댓글. 지우기는 휴지통(`TrashKind::SnsPost`)을 거친다
use std::collections::HashMap;

use sqlx::{Error, SqlitePool};
use uuid::Uuid;

use crate::models::sns::*;

const POST_COLUMNS: &str =
    "id, app, owner_kind, owner_id, author_kind, author_id, author_name, handle, caption, image_prompt, image_path, location, likes, liked, meta, created_at, updated_at, host_conversation_id";
const COMMENT_COLUMNS: &str = "id, post_id, author_kind, author_id, author_name, text, created_at, updated_at";

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 그 앱·폰 주인의 게시물 (새것부터, 댓글은 오래된 것부터 붙여서).
/// `host`가 있으면 그 대화방 폰의 피드, 없으면 전역 폰 피드 (둘은 섞이지 않는다)
pub async fn get_all_sns_posts(db: &SqlitePool, app: &str, owner_kind: &str, owner_id: &str, host: Option<&str>) -> Result<Vec<SnsPost>, Error> {
    // 대화방 폰은 대화방에 귀속된다. 기본 페르소나가 달라져도 생성 당시의 글과 댓글을 함께 읽는다.
    let scope = "p.app = ?1 AND p.host_conversation_id IS ?4 AND (?4 IS NOT NULL OR (p.owner_kind = ?2 AND p.owner_id = ?3))";
    let sql = format!("SELECT {POST_COLUMNS} FROM sns_posts p WHERE {scope} ORDER BY p.created_at DESC, p.rowid DESC");
    let mut posts: Vec<SnsPost> = sqlx::query_as::<_, SnsPostRow>(sqlx::AssertSqlSafe(sql))
        .bind(app)
        .bind(owner_kind)
        .bind(owner_id)
        .bind(host)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    let sql = format!(
        "SELECT c.{} FROM sns_comments c JOIN sns_posts p ON p.id = c.post_id WHERE {scope} ORDER BY c.created_at, c.rowid",
        COMMENT_COLUMNS.replace(", ", ", c.")
    );
    let comments: Vec<SnsComment> = sqlx::query_as::<_, SnsCommentRow>(sqlx::AssertSqlSafe(sql))
        .bind(app)
        .bind(owner_kind)
        .bind(owner_id)
        .bind(host)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    let mut by_post: HashMap<String, Vec<SnsComment>> = HashMap::new();
    for c in comments {
        by_post.entry(c.post_id.clone()).or_default().push(c);
    }
    for p in &mut posts {
        p.comments = by_post.remove(&p.id).unwrap_or_default();
    }
    Ok(posts)
}

pub async fn get_sns_post(db: &SqlitePool, id: &str) -> Result<SnsPost, Error> {
    let sql = format!("SELECT {POST_COLUMNS} FROM sns_posts WHERE id = ?");
    let mut post: SnsPost = sqlx::query_as::<_, SnsPostRow>(sqlx::AssertSqlSafe(sql)).bind(id).fetch_one(db).await?.into();
    let sql = format!("SELECT {COMMENT_COLUMNS} FROM sns_comments WHERE post_id = ? ORDER BY created_at, rowid");
    post.comments = sqlx::query_as::<_, SnsCommentRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(post)
}

/// 넣거나 고친다. 저장한 id를 돌려준다 (고칠 때 만든 시각은 그대로)
pub async fn upsert_sns_posts(db: &SqlitePool, input: &SnsPostInput) -> Result<String, Error> {
    let id = input.id.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = now();
    sqlx::query(
        "INSERT INTO sns_posts (id, app, owner_kind, owner_id, author_kind, author_id, author_name, handle, caption, image_prompt, image_path, location, likes, liked, meta, created_at, updated_at, host_conversation_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET author_kind = excluded.author_kind, author_id = excluded.author_id, author_name = excluded.author_name,
           handle = excluded.handle, caption = excluded.caption, image_prompt = excluded.image_prompt, image_path = excluded.image_path,
           location = excluded.location, likes = excluded.likes, liked = excluded.liked, meta = excluded.meta, updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(&input.app)
    .bind(&input.owner_kind)
    .bind(&input.owner_id)
    .bind(&input.author_kind)
    .bind(&input.author_id)
    .bind(&input.author_name)
    .bind(&input.handle)
    .bind(&input.caption)
    .bind(&input.image_prompt)
    .bind(&input.image_path)
    .bind(&input.location)
    .bind(input.likes.max(0))
    .bind(input.liked)
    .bind(input.meta.as_ref().map(|m| m.to_string()))
    .bind(input.created_at.unwrap_or(now))
    .bind(now)
    .bind(&input.host_conversation_id)
    .execute(db)
    .await?;
    Ok(id)
}

/// 좋아요 켜기·끄기 (수도 하나 늘리거나 줄임). 바뀌었으면 true
pub async fn update_sns_post_liked(db: &SqlitePool, id: &str, liked: bool) -> Result<bool, Error> {
    let delta = if liked { 1 } else { -1 };
    Ok(
        sqlx::query("UPDATE sns_posts SET liked = ?, likes = MAX(0, likes + ?) WHERE id = ? AND liked != ?")
            .bind(liked)
            .bind(delta)
            .bind(id)
            .bind(liked)
            .execute(db)
            .await?
            .rows_affected()
            > 0,
    )
}

pub async fn upsert_sns_comments(db: &SqlitePool, input: &SnsCommentInput) -> Result<String, Error> {
    let id = input.id.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = now();
    sqlx::query(
        "INSERT INTO sns_comments (id, post_id, author_kind, author_id, author_name, text, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET text = excluded.text, updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(&input.post_id)
    .bind(&input.author_kind)
    .bind(&input.author_id)
    .bind(&input.author_name)
    .bind(&input.text)
    .bind(input.created_at.unwrap_or(now))
    .bind(now)
    .execute(db)
    .await?;
    Ok(id)
}

pub async fn delete_sns_comments(db: &SqlitePool, id: &str) -> Result<bool, Error> {
    Ok(sqlx::query("DELETE FROM sns_comments WHERE id = ?").bind(id).execute(db).await?.rows_affected() > 0)
}

#[cfg(test)]
#[path = "sns_tests.rs"]
mod tests;
