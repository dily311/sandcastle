//! 다인봇 출연진 (M46) — `cast_members`·`conversation_cast_off` (그림은 캐릭터 에셋, M47-4)
use sqlx::{Error, Executor, Sqlite};

use crate::models::cast::{CastMemberInput, CastMemberRow};

const COLS: &str =
    "id, character_id, conversation_id, name, description, avatar, avatar_fit, color, status, always_active, keys, aliases, enabled, sort_order, created_at, updated_at";

pub async fn get_cast_member<'e, E>(executor: E, id: &str) -> Result<CastMemberRow, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, CastMemberRow>(sqlx::AssertSqlSafe(format!("SELECT {COLS} FROM cast_members WHERE id = ?")))
        .bind(id)
        .fetch_one(executor)
        .await
}

/// 캐릭터의 출연진 (꺼진 것 포함, 순서대로)
pub async fn list_character_cast<'e, E>(executor: E, character_id: &str) -> Result<Vec<CastMemberRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, CastMemberRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM cast_members WHERE character_id = ? ORDER BY sort_order, created_at"
    )))
    .bind(character_id)
    .fetch_all(executor)
    .await
}

/// 대화방의 출연진 (꺼진 것 포함, 순서대로)
pub async fn list_conversation_cast<'e, E>(executor: E, conversation_id: &str) -> Result<Vec<CastMemberRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, CastMemberRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM cast_members WHERE conversation_id = ? ORDER BY sort_order, created_at"
    )))
    .bind(conversation_id)
    .fetch_all(executor)
    .await
}

/// 새 출연진의 순서 (주인의 맨 뒤)
pub async fn next_cast_order<'e, E>(executor: E, character_id: Option<&str>, conversation_id: Option<&str>) -> Result<i64, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM cast_members WHERE character_id IS ? AND conversation_id IS ?")
        .bind(character_id)
        .bind(conversation_id)
        .fetch_one(executor)
        .await
}

/// 넣거나 고친다. 주인·순서·만든 시각은 고칠 때 그대로
pub async fn upsert_cast_member<'e, E>(executor: E, id: &str, input: &CastMemberInput, sort_order: i64, now: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO cast_members (id, character_id, conversation_id, name, description, avatar, avatar_fit, color, status, always_active, keys, aliases, enabled, sort_order, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, avatar = excluded.avatar,
           avatar_fit = excluded.avatar_fit, color = excluded.color, status = excluded.status, always_active = excluded.always_active,
           keys = excluded.keys, aliases = excluded.aliases, enabled = excluded.enabled",
    )
    .bind(id)
    .bind(&input.character_id)
    .bind(&input.conversation_id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(&input.avatar)
    .bind(&input.avatar_fit)
    .bind(&input.color)
    .bind(&input.status)
    .bind(input.always_active as i64)
    .bind(serde_json::to_string(&input.keys).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&input.aliases).unwrap_or_else(|_| "[]".into()))
    .bind(input.enabled as i64)
    .bind(sort_order)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn set_cast_order<'e, E>(executor: E, id: &str, sort_order: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("UPDATE cast_members SET sort_order = ? WHERE id = ?")
        .bind(sort_order)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn delete_cast_member<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query("DELETE FROM cast_members WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

/// 대화방에서 끈 캐릭터 출연진 id
pub async fn list_cast_off<'e, E>(executor: E, conversation_id: &str) -> Result<Vec<String>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar("SELECT cast_member_id FROM conversation_cast_off WHERE conversation_id = ?")
        .bind(conversation_id)
        .fetch_all(executor)
        .await
}

pub async fn set_cast_off<'e, E>(executor: E, conversation_id: &str, cast_member_id: &str, off: bool, now: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let q = if off {
        sqlx::query("INSERT OR IGNORE INTO conversation_cast_off (conversation_id, cast_member_id, created_at) VALUES (?, ?, ?)")
            .bind(conversation_id)
            .bind(cast_member_id)
            .bind(now)
    } else {
        sqlx::query("DELETE FROM conversation_cast_off WHERE conversation_id = ? AND cast_member_id = ?")
            .bind(conversation_id)
            .bind(cast_member_id)
    };
    q.execute(executor).await?;
    Ok(())
}

