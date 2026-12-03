use crate::models::game::*;
use sqlx::{Error, Executor, Sqlite};
use uuid::Uuid;

// ---------------------------------------------------------
// 게임 맵
// ---------------------------------------------------------
pub async fn get_all_game_maps<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameMaps>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMapsRow>(
        "SELECT id, game_id, name, danger_level, default_weather_pool_id, settings_json, created_at, updated_at 
    FROM game_maps WHERE game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_map<'e, E>(executor: E, id: &str) -> Result<GameMaps, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMapsRow>(
        "SELECT id, game_id, name, danger_level, default_weather_pool_id, settings_json, created_at, updated_at 
    FROM game_maps WHERE id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_map<'e, E>(executor: E, game_id: &str, input: GameMapsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let settings_json = serde_json::to_string(&input.settings_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_maps ( id, game_id, name, danger_level, default_weather_pool_id, settings_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id, 
            name=excluded.name, 
            danger_level=excluded.danger_level, 
            default_weather_pool_id=excluded.default_weather_pool_id, 
            settings_json=excluded.settings_json, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.name)
    .bind(input.danger_level)
    .bind(&input.default_weather_pool_id)
    .bind(settings_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_map<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_maps WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_map_zones<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameMapsZone>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMapsZoneRow>(
        "SELECT z.id, z.map_id, z.name, z.tags, z.settings_json, z.created_at, z.updated_at
    FROM game_map_zones z
    INNER JOIN game_maps m ON z.map_id = m.id 
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_zone<'e, E>(executor: E, id: &str) -> Result<GameMapsZone, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMapsZoneRow>(
        "SELECT z.id, z.map_id, z.name, z.tags, z.settings_json, z.created_at, z.updated_at 
    FROM game_map_zones z
    WHERE id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_zone<'e, E>(executor: E, map_id: &str, input: GameMapsZoneInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let tags = serde_json::to_string(&input.tags).unwrap_or_default();
    let settings_json = serde_json::to_string(&input.settings_json).unwrap_or_default();

    sqlx::query(
        r#"
        INSERT INTO game_map_zones ( id, map_id, name, tags, settings_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            map_id=excluded.map_id, 
            name=excluded.name, 
            tags=excluded.tags, 
            settings_json=excluded.settings_json, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(map_id)
    .bind(&input.name)
    .bind(tags)
    .bind(settings_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_zone<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_map_zones WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_locations<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameLocations>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameLocationsRow>(
        "SELECT l.id, l.zone_id, l.name, l.description, l.settings_json
    FROM game_locations l
    INNER JOIN game_map_zones z ON l.zone_id = z.id 
    INNER JOIN game_maps m ON z.map_id = m.id 
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_locations<'e, E>(executor: E, id: &str) -> Result<GameLocations, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameLocationsRow>(
        "SELECT l.id, l.zone_id, l.name, l.description, l.settings_json
    FROM game_locations l
    WHERE id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_locations<'e, E>(executor: E, zone_id: &str, input: GameLocationsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let settings_json = serde_json::to_string(&input.settings_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_locations ( id, zone_id, name, description, settings_json )
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            zone_id=excluded.zone_id, 
            name=excluded.name, 
            description=excluded.description, 
            settings_json=excluded.settings_json
        "#,
    )
    .bind(&id)
    .bind(zone_id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(settings_json)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_locations<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_locations WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_location_connections<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameLocationConnections>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameLocationConnectionsRow>(
        "SELECT c.from_id, c.to_id, c.travel_seconds, c.condition, c.settings_json
    FROM game_location_connections c
    JOIN game_locations l ON c.from_id = l.id
    JOIN game_map_zones z ON l.zone_id = z.id
    JOIN game_maps m ON z.map_id = m.id
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_location_connection<'e, E>(executor: E, from_id: &str, to_id: &str) -> Result<GameLocationConnections, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameLocationConnectionsRow>(
        "SELECT from_id, to_id, travel_seconds, condition, settings_json
    FROM game_location_connections
    WHERE from_id = ? AND to_id = ?",
    )
    .bind(from_id)
    .bind(to_id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}

pub async fn upsert_game_location_connections<'e, E>(executor: E, input: GameLocationConnectionsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let settings_json = serde_json::to_string(&input.settings_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_location_connections ( from_id, to_id, travel_seconds, condition, settings_json )
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(from_id, to_id) DO UPDATE SET
            travel_seconds=excluded.travel_seconds,
            condition=excluded.condition,
            settings_json=excluded.settings_json
        "#,
    )
    .bind(&input.from_id)
    .bind(&input.to_id)
    .bind(input.travel_seconds)
    .bind(&input.condition)
    .bind(settings_json)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_game_location_connection<'e, E>(executor: E, from_id: &str, to_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_location_connections WHERE from_id = ? AND to_id = ?")
        .bind(from_id)
        .bind(to_id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 시간
// ---------------------------------------------------------
pub async fn get_all_game_time_periods<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameTimePeriods>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result =
        sqlx::query_as::<_, GameTimePeriods>("SELECT id, game_id, name, sort_order, start_minute, end_minute FROM game_time_periods WHERE game_id = ?")
            .bind(game_id)
            .fetch_all(executor)
            .await?;
    Ok(result.into_iter().collect())
}
pub async fn get_game_time_period<'e, E>(executor: E, id: &str) -> Result<GameTimePeriods, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameTimePeriods>("SELECT id, game_id, name, sort_order, start_minute, end_minute FROM game_time_periods WHERE id = ?")
        .bind(id)
        .fetch_one(executor)
        .await?;
    Ok(result)
}

pub async fn upsert_game_time_period<'e, E>(executor: E, game_id: &str, input: GameTimePeriodsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    sqlx::query(
        r#"
        INSERT INTO game_time_periods ( id, game_id, name, sort_order, start_minute, end_minute)
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id, 
            name=excluded.name, 
            sort_order=excluded.sort_order,
            start_minute=excluded.start_minute,
            end_minute=excluded.end_minute
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.name)
    .bind(input.sort_order)
    .bind(input.start_minute)
    .bind(input.end_minute)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_time_period<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_time_periods WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 날씨
// ---------------------------------------------------------
pub async fn get_all_game_weather_types<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameWeatherTypes>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherTypesRow>(
        "SELECT id, game_id, name, encounter_rate_modifier, visibility_modifier, created_at, updated_at 
    FROM game_weather_types 
    WHERE game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_weather_type<'e, E>(executor: E, id: &str) -> Result<GameWeatherTypes, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherTypesRow>(
        "SELECT id, game_id, name, encounter_rate_modifier, visibility_modifier, created_at, updated_at 
    FROM game_weather_types 
    WHERE id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_weather_type<'e, E>(executor: E, game_id: &str, input: GameWeatherTypesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();

    sqlx::query(
        r#"
        INSERT INTO game_weather_types ( id, game_id, name, encounter_rate_modifier, visibility_modifier, created_at, updated_at )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(game_id, id) DO UPDATE SET
            game_id=excluded.game_id, 
            name=excluded.name, 
            encounter_rate_modifier=excluded.encounter_rate_modifier, 
            visibility_modifier=excluded.visibility_modifier, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.name)
    .bind(input.encounter_rate_modifier)
    .bind(input.visibility_modifier)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_weather_type<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_weather_types WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// --- GameWeatherPools ---
pub async fn get_all_game_weather_pools<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameWeatherPools>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherPoolsRow>(
        "SELECT id, game_id, name, created_at, updated_at
    FROM game_weather_pools 
    WHERE game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_weather_pool<'e, E>(executor: E, id: &str) -> Result<GameWeatherPools, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherPoolsRow>(
        "SELECT id, game_id, name, created_at, updated_at 
    FROM game_weather_pools 
    WHERE id = ?",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_weather_pool<'e, E>(executor: E, game_id: &str, input: GameWeatherPoolsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();

    sqlx::query(
        r#"
        INSERT INTO game_weather_pools ( id, game_id, name, created_at, updated_at )
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(game_id, id) DO UPDATE SET
            game_id=excluded.game_id, 
            name=excluded.name, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.name)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_weather_pool<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_weather_pools WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// --- GameWeatherPoolEntries ---
pub async fn get_all_game_weather_pool_entries<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameWeatherPoolEntries>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherPoolEntriesRow>(
        "SELECT e.pool_id, e.weather_id, e.weight
    FROM game_weather_pool_entries e 
    INNER JOIN game_weather_pools p ON e.pool_id = p.id 
    WHERE p.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn upsert_game_weather_pool_entry<'e, E>(executor: E, input: GameWeatherPoolEntriesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_weather_pool_entries ( pool_id, weather_id, weight )
        VALUES (?, ?, ?)
        ON CONFLICT(pool_id, weather_id) DO UPDATE SET
            weight=excluded.weight
        "#,
    )
    .bind(&input.pool_id)
    .bind(&input.weather_id)
    .bind(input.weight)
    .execute(executor)
    .await?;
    Ok(())
}

// --- GameWeatherTransitions ---
pub async fn get_all_game_weather_transitions<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameWeatherTransitions>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameWeatherTransitionsRow>(
        "SELECT t.from_weather_id, t.to_weather_id, t.map_id, t.probability
    FROM game_weather_transitions t
    INNER JOIN game_maps m ON t.map_id = m.id 
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn upsert_game_weather_transition<'e, E>(executor: E, input: GameWeatherTransitionsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_weather_transitions ( from_weather_id, to_weather_id, map_id, probability )
        VALUES (?, ?, ?, ?)
        ON CONFLICT(from_weather_id, to_weather_id, map_id) DO UPDATE SET
            probability=excluded.probability
        "#,
    )
    .bind(&input.from_weather_id)
    .bind(&input.to_weather_id)
    .bind(&input.map_id)
    .bind(input.probability)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_weather_transition<'e, E>(executor: E, from_weather_id: &str, to_weather_id: &str, map_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_weather_transitions WHERE from_weather_id = ? AND to_weather_id = ? AND map_id = ?")
        .bind(from_weather_id)
        .bind(to_weather_id)
        .bind(map_id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
