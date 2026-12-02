//! 게임 DB 쿼리 모듈 (감사 A-01 책임별 분리 — 기존 `crate::db::game::*` 공개 API 100% 유지).

pub mod assets;
pub mod characters;
pub mod conversations;
pub mod events;
pub mod runtime;
pub mod world;

pub use assets::*;
pub use characters::*;
pub use conversations::*;
pub use events::*;
pub use runtime::*;
pub use world::*;

use crate::models::{
    conversation::{WorldInfoEntry, WorldInfoEntryRow},
    game::*,
};
use sqlx::{Error, Executor, Sqlite};
use uuid::Uuid;

// ---------------------------------------------------------
// 게임 프로젝트
// ---------------------------------------------------------
/** 게임 프로젝트들 모두 불러오기 */
pub async fn get_all_game_projects<'e, E>(executor: E) -> Result<Vec<GameProject>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameProjectRow>(
        r#"
        SELECT 
            p.id, 
            p.title, 
            p.description, 
            p.template_id, 
            p.version, 
            p.api_version, 
            p.cover_image, 
            (
                SELECT json_group_array(book_id) 
                FROM game_worldinfo gw 
                WHERE gw.game_id = p.id
            ) AS world_info_ids,
            p.custom_css, 
            p.start_scene_key,
            p.start_map_id,
            p.start_location_id,
            p.settings_json, 
            p.created_at, 
            p.updated_at
        FROM game_projects p
        ORDER BY updated_at DESC
        "#,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
/** 게임 프로젝트 불러오기 */
pub async fn get_game_project<'e, E>(executor: E, id: &str) -> Result<GameProject, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, GameProjectRow>(
        r#"
        SELECT
            p.id, 
            p.title, 
            p.description, 
            p.template_id, 
            p.version, 
            p.api_version, 
            p.cover_image, 
            (
                SELECT json_group_array(book_id) 
                FROM game_worldinfo gw 
                WHERE gw.game_id = p.id
            ) AS world_info_ids,
            p.custom_css, 
            p.start_scene_key,
            p.start_map_id,
            p.start_location_id,
            p.settings_json, 
            p.created_at, 
            p.updated_at
        FROM game_projects p
        WHERE p.id = ?
        "#,
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(row.into())
}

/** 게임 프로젝트 생성/업데이트 */
pub async fn upsert_game_project<'e, E>(executor: E, input: &GameProjectInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_projects ( id, title, description, template_id, version, api_version, cover_image, start_scene_key, start_map_id, start_location_id, custom_css, settings_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,?)
        ON CONFLICT(id) DO UPDATE SET
            title = excluded.title,
            description = excluded.description,
            template_id = excluded.template_id,
            version = excluded.version,
            api_version = excluded.api_version,
            cover_image = excluded.cover_image,
            start_scene_key = excluded.start_scene_key,
            start_map_id = excluded.start_map_id,
            start_location_id = excluded.start_location_id,
            custom_css = excluded.custom_css,
            settings_json = excluded.settings_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(id)
    .bind(&input.title)
    .bind(&input.description)
    .bind(&input.template_id)
    .bind(&input.version)
    .bind(&input.api_version)
    .bind(&input.cover_image)
    .bind(&input.start_scene_key)
    .bind(&input.start_map_id)
    .bind(&input.start_location_id)
    .bind(&input.custom_css)
    .bind(&input.settings_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

/// 게임 프로젝트 삭제
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
///
pub async fn delete_game_project<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_projects WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_game_worldinfo<'e, E>(executor: E, game_id: &str) -> Result<Vec<WorldInfoEntry>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, WorldInfoEntryRow>(
        r#"
        SELECT id, book_id, keys, secondary_keys, content, enabled, priority, constant
        FROM worldinfo_entries
        WHERE enabled = 1
        AND book_id IN (
            SELECT book_id FROM game_worldinfo WHERE game_id = ?
        )
        "#,
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;

    Ok(rows.into_iter().map(Into::into).collect())
}
// ---------------------------------------------------------
// 게임 변수
// ---------------------------------------------------------
/** 특정 게임 state 모두 가져오기 */
pub async fn get_all_game_state_defs<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameStateDef>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let state_defs = sqlx::query_as::<_, GameStateDefRow>(
        r#"
        SELECT id, game_id, description, key, type, default_value, config_json, created_at, updated_at 
        FROM game_state_defs 
        WHERE game_id = ? 
        ORDER BY key
        "#,
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(state_defs.into_iter().map(Into::into).collect())
}

/** 특정 게임 state 모두 업데이트 */
pub async fn upsert_game_state_defs<'e, E>(executor: E, game_id: &str, state_def: &GameStateDefInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = state_def.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_state_defs ( id, game_id, key, type, default_value, config_json, description, created_at, updated_at )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(game_id, key) DO UPDATE SET
            game_id = excluded.game_id,
            key = excluded.key,
            default_value = excluded.default_value,
            config_json=excluded.config_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&state_def.key)
    .bind(&state_def.def_type)
    .bind(&state_def.default_value)
    .bind(&state_def.config_json)
    .bind(&state_def.description)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

/// 특정 state 제거
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_state_def<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_state_defs WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

/// 한 게임에 관련된 state들을 모두 제거
///  return true: 삭제됨
///         false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_all_state_defs<'e, E>(executor: E, game_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_state_defs WHERE game_id = ?")
        .bind(game_id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
