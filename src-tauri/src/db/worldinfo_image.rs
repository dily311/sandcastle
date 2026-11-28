//! 등장인물 그림 (5-F-2-2) — `worldinfo_entry_images`
use sqlx::{Error, Executor, Sqlite};

use crate::models::worldinfo_image::WorldinfoEntryImageRow;

const COLS: &str = "id, entry_id, emotion, file_path, thumb_path, sort_order, created_at, updated_at";

/// 항목들의 그림 (항목 순서와 상관없이 항목 → 순서)
pub async fn get_all_worldinfo_entry_images<'e, E>(executor: E, entry_ids: &[String]) -> Result<Vec<WorldinfoEntryImageRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    if entry_ids.is_empty() {
        return Ok(vec![]);
    }
    let marks = vec!["?"; entry_ids.len()].join(",");
    let sql = format!("SELECT {COLS} FROM worldinfo_entry_images WHERE entry_id IN ({marks}) ORDER BY entry_id, sort_order, created_at");
    let mut q = sqlx::query_as::<_, WorldinfoEntryImageRow>(sqlx::AssertSqlSafe(sql));
    for id in entry_ids {
        q = q.bind(id);
    }
    q.fetch_all(executor).await
}

pub async fn get_worldinfo_entry_image<'e, E>(executor: E, id: &str) -> Result<WorldinfoEntryImageRow, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, WorldinfoEntryImageRow>(sqlx::AssertSqlSafe(format!("SELECT {COLS} FROM worldinfo_entry_images WHERE id = ?")))
        .bind(id)
        .fetch_one(executor)
        .await
}

/// 넣거나 고친다 (id가 같으면 감정·파일·순서를 바꿈)
pub async fn upsert_worldinfo_entry_image<'e, E>(executor: E, r: &WorldinfoEntryImageRow) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO worldinfo_entry_images (id, entry_id, emotion, file_path, thumb_path, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET emotion = excluded.emotion, file_path = excluded.file_path, thumb_path = excluded.thumb_path,
           sort_order = excluded.sort_order, updated_at = excluded.updated_at",
    )
    .bind(&r.id)
    .bind(&r.entry_id)
    .bind(&r.emotion)
    .bind(&r.file_path)
    .bind(&r.thumb_path)
    .bind(r.sort_order)
    .bind(r.created_at)
    .bind(r.updated_at)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_worldinfo_entry_image<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query("DELETE FROM worldinfo_entry_images WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

/// 같은 항목에 이 감정 이름(대소문자 무시)이 이미 있나
pub async fn worldinfo_entry_emotion_exists<'e, E>(executor: E, entry_id: &str, emotion: &str, except_id: Option<&str>) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM worldinfo_entry_images WHERE entry_id = ? AND emotion = ? COLLATE NOCASE AND id != ?")
        .bind(entry_id)
        .bind(emotion)
        .bind(except_id.unwrap_or_default())
        .fetch_one(executor)
        .await?;
    Ok(n > 0)
}

pub async fn next_worldinfo_entry_image_order<'e, E>(executor: E, entry_id: &str) -> Result<i64, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM worldinfo_entry_images WHERE entry_id = ?")
        .bind(entry_id)
        .fetch_one(executor)
        .await
}
