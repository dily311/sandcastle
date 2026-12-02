use crate::models::{
    conversation::{WorldInfoEntry, WorldInfoEntryRow},
    game::*,
};
use sqlx::{Error, Executor, Sqlite};
use uuid::Uuid;

// ---------------------------------------------------------
// 게임 캐릭터
// ---------------------------------------------------------
pub async fn get_all_game_characters<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameCharacters>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharactersRow>(
        "SELECT 
        c.id, 
        c.game_id, 
        c.character_id, 
        c.name, 
        c.avatar, 
        c.description, 
        c.first_message, 
        c.example_dialogue, 
        c.system_prompt_override, 
        c.behavior_type, 
        (
            SELECT json_group_array(book_id) 
            FROM game_character_worldinfo cw 
            WHERE cw.game_character_id = c.id
        ) AS world_info_ids,
        c.tags, 
        c.settings_json, 
        c.created_at, 
        c.updated_at
    FROM game_characters c
    WHERE c.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_character<'e, E>(executor: E, id: &str) -> Result<GameCharacters, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharactersRow>(
        "SELECT 
        c.id, 
        c.game_id, 
        c.character_id, 
        c.name, 
        c.avatar, 
        c.description, 
        c.first_message, 
        c.example_dialogue, 
        c.system_prompt_override, 
        c.behavior_type, 
        (
            SELECT json_group_array(book_id) 
            FROM game_character_worldinfo cw 
            WHERE cw.game_character_id = c.id
        ) AS world_info_ids,
        c.tags, 
        c.settings_json, 
        c.created_at, 
        c.updated_at
    FROM game_characters c
    WHERE c.id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_character<'e, E>(executor: E, game_id: &str, input: GameCharactersInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();

    sqlx::query(
        r#"
        INSERT INTO game_characters ( id, game_id, character_id, name, avatar, description, first_message, example_dialogue, system_prompt_override, behavior_type, tags, settings_json, created_at, updated_at )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id = excluded.game_id,
            character_id = excluded.character_id,
            name = excluded.name,
            avatar = excluded.avatar,
            description = excluded.description,
            first_message = excluded.first_message,
            example_dialogue = excluded.example_dialogue,
            system_prompt_override = excluded.system_prompt_override,
            behavior_type = excluded.behavior_type,
            tags = excluded.tags,
            settings_json = excluded.settings_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.character_id)
    .bind(&input.name)
    .bind(&input.avatar)
    .bind(&input.description)
    .bind(&input.first_message)
    .bind(&input.example_dialogue)
    .bind(&input.system_prompt_override)
    .bind(&input.behavior_type)
    .bind(&input.tags)
    .bind(&input.settings_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_character<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_characters WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_character_worldinfo<'e, E>(executor: E, game_id: &str) -> Result<Vec<WorldInfoEntry>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, WorldInfoEntryRow>(
        r#"
        SELECT we.id, we.book_id, we.keys, we.secondary_keys, we.content, we.enabled, we.priority, we.constant
        FROM worldinfo_entries we
        WHERE we.enabled = 1
        AND we.book_id IN (
            SELECT DISTINCT cw.book_id 
            FROM game_character_worldinfo cw
            INNER JOIN game_characters c 
            ON cw.game_character_id = c.id
            WHERE c.game_id = ?
        )
        "#,
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;

    Ok(rows.into_iter().map(Into::into).collect())
}
pub async fn get_game_character_worldinfo<'e, E>(executor: E, game_character_id: &str) -> Result<Vec<WorldInfoEntry>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, WorldInfoEntryRow>(
        r#"
        SELECT id, book_id, keys, secondary_keys, content, enabled, priority, constant
        FROM worldinfo_entries
        WHERE enabled = 1
        AND book_id IN (
            SELECT book_id FROM game_character_worldinfo WHERE game_character_id = ?
        )
        "#,
    )
    .bind(game_character_id)
    .fetch_all(executor)
    .await?;

    Ok(rows.into_iter().map(Into::into).collect())
}

// game_character_spawn_locations
pub async fn get_all_game_character_spawn_locations<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameCharacterSpawnLocations>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterSpawnLocationsRow>(
        "SELECT 
        cs.id,
        cs.game_character_id,
        cs.location_id,
        cs.spawn_weight,
        cs.condition_json,
        cs.created_at,
        cs.updated_at
    FROM game_character_spawn_locations cs
    INNER JOIN game_characters c ON c.id = cs.game_character_id 
    WHERE c.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_character_spawn_location<'e, E>(executor: E, id: &str) -> Result<GameCharacterSpawnLocations, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterSpawnLocationsRow>(
        "SELECT 
        cs.id,
        cs.game_character_id,
        cs.location_id,
        cs.spawn_weight,
        cs.condition_json,
        cs.created_at,
        cs.updated_at
    FROM game_character_spawn_locations cs
    WHERE cs.id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_character_spawn_location<'e, E>(executor: E, input: GameCharacterSpawnLocationsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let condition_json = serde_json::to_string(&input.condition_json).unwrap_or_default();

    sqlx::query(
        r#"
        INSERT INTO game_character_spawn_locations (id, game_character_id, location_id, spawn_weight, condition_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_character_id=excluded.game_character_id,
            location_id=excluded.location_id,
            spawn_weight=excluded.spawn_weight,
            condition_json=excluded.condition_json,
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(&input.game_character_id)
    .bind(&input.location_id)
    .bind(input.spawn_weight)
    .bind(condition_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_character_spawn_location<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_character_spawn_locations WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
