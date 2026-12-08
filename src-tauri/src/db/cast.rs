//! 다인봇 출연진 (M46) — `cast_members`·`cast_member_images`·`conversation_cast_off`
use sqlx::{Error, Executor, Sqlite};

use crate::models::cast::{CastMemberImageRow, CastMemberInput, CastMemberRow};

const COLS: &str =
    "id, character_id, conversation_id, name, description, avatar, avatar_fit, color, status, always_active, keys, enabled, sort_order, created_at, updated_at";
const IMG_COLS: &str = "id, cast_member_id, emotion, file_path, thumb_path, sort_order, created_at, updated_at";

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
        "INSERT INTO cast_members (id, character_id, conversation_id, name, description, avatar, avatar_fit, color, status, always_active, keys, enabled, sort_order, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, avatar = excluded.avatar,
           avatar_fit = excluded.avatar_fit, color = excluded.color, status = excluded.status, always_active = excluded.always_active,
           keys = excluded.keys, enabled = excluded.enabled",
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

/// (캐릭터 스위치, 대화방 덮어쓰기). 대화방이 없으면 캐릭터 값만
pub async fn multi_char_flags<'e, E>(executor: E, conversation_id: &str, character_id: &str) -> Result<(bool, Option<bool>), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row: Option<(Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT (SELECT multi_char_enabled FROM characters WHERE id = ?),
                (SELECT multi_char_enabled FROM conversations WHERE id = ?)",
    )
    .bind(character_id)
    .bind(conversation_id)
    .fetch_optional(executor)
    .await?;
    let (ch, conv) = row.unwrap_or_default();
    Ok((ch.unwrap_or(0) != 0, conv.map(|v| v != 0)))
}

pub async fn set_character_multi_char<'e, E>(executor: E, character_id: &str, on: bool) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query("UPDATE characters SET multi_char_enabled = ? WHERE id = ?")
        .bind(on as i64)
        .bind(character_id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

pub async fn set_conversation_multi_char<'e, E>(executor: E, conversation_id: &str, on: Option<bool>) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query("UPDATE conversations SET multi_char_enabled = ? WHERE id = ?")
        .bind(on.map(|v| v as i64))
        .bind(conversation_id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

// ---------------------------------------------------------------------------
// 그림
// ---------------------------------------------------------------------------

/// 출연진들의 그림 (출연진 → 순서)
pub async fn get_cast_images<'e, E>(executor: E, member_ids: &[String]) -> Result<Vec<CastMemberImageRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    if member_ids.is_empty() {
        return Ok(vec![]);
    }
    let marks = vec!["?"; member_ids.len()].join(",");
    let sql = format!("SELECT {IMG_COLS} FROM cast_member_images WHERE cast_member_id IN ({marks}) ORDER BY cast_member_id, sort_order, created_at");
    let mut q = sqlx::query_as::<_, CastMemberImageRow>(sqlx::AssertSqlSafe(sql));
    for id in member_ids {
        q = q.bind(id);
    }
    q.fetch_all(executor).await
}

pub async fn get_cast_image<'e, E>(executor: E, id: &str) -> Result<CastMemberImageRow, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, CastMemberImageRow>(sqlx::AssertSqlSafe(format!("SELECT {IMG_COLS} FROM cast_member_images WHERE id = ?")))
        .bind(id)
        .fetch_one(executor)
        .await
}

/// 넣거나 고친다 (id가 같으면 감정·파일·순서를 바꿈)
pub async fn upsert_cast_image<'e, E>(executor: E, r: &CastMemberImageRow) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO cast_member_images (id, cast_member_id, emotion, file_path, thumb_path, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET emotion = excluded.emotion, file_path = excluded.file_path, thumb_path = excluded.thumb_path,
           sort_order = excluded.sort_order, updated_at = excluded.updated_at",
    )
    .bind(&r.id)
    .bind(&r.cast_member_id)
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

pub async fn delete_cast_image<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    Ok(sqlx::query("DELETE FROM cast_member_images WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?
        .rows_affected()
        > 0)
}

/// 같은 출연진에 이 감정 이름(대소문자 무시)이 이미 있나
pub async fn cast_emotion_exists<'e, E>(executor: E, member_id: &str, emotion: &str, except_id: Option<&str>) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cast_member_images WHERE cast_member_id = ? AND emotion = ? COLLATE NOCASE AND id != ?")
        .bind(member_id)
        .bind(emotion)
        .bind(except_id.unwrap_or_default())
        .fetch_one(executor)
        .await?;
    Ok(n > 0)
}

pub async fn next_cast_image_order<'e, E>(executor: E, member_id: &str) -> Result<i64, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM cast_member_images WHERE cast_member_id = ?")
        .bind(member_id)
        .fetch_one(executor)
        .await
}
