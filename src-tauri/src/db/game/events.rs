use crate::models::game::*;
use sqlx::{Error, Executor, Sqlite};
use uuid::Uuid;

// ---------------------------------------------------------
// 게임 이벤트
// ---------------------------------------------------------
pub async fn get_all_game_events<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEvents>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventsRow>(
    "SELECT id, game_id, event_type, trigger_type, repeat_policy, name, description, requires_npc, config_json, effect_json, cooldown_seconds, created_at, updated_at 
    FROM game_events 
    WHERE game_id = ?"
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_event<'e, E>(executor: E, id: &str) -> Result<GameEvents, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventsRow>(
    "SELECT id, game_id, event_type, trigger_type, repeat_policy, name, description, requires_npc, config_json, effect_json, cooldown_seconds, created_at, updated_at  FROM game_events WHERE id = ?"
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_event<'e, E>(executor: E, game_id: &str, input: GameEventsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let config_json = serde_json::to_string(&input.config_json).unwrap_or_default();
    let effect_json = serde_json::to_string(&input.effect_json).unwrap_or_default();

    sqlx::query(
        r#"
        INSERT INTO game_events ( id, game_id, event_type, trigger_type, repeat_policy, name, description, requires_npc, config_json, effect_json, cooldown_seconds, created_at, updated_at )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id, 
            event_type=excluded.event_type, 
            trigger_type=excluded.trigger_type, 
            repeat_policy=excluded.repeat_policy, 
            name=excluded.name, 
            description=excluded.description, 
            requires_npc=excluded.requires_npc, 
            config_json=excluded.config_json, 
            effect_json=excluded.effect_json, 
            cooldown_seconds=excluded.cooldown_seconds, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(game_id)
    .bind(&input.event_type)
    .bind(&input.trigger_type)
    .bind(&input.repeat_policy)
    .bind(&input.name)
    .bind(&input.description)
    .bind(input.requires_npc)
    .bind(&config_json)
    .bind(&effect_json)
    .bind(input.cooldown_seconds)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_event<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_events WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// --- GameEventConditions ---
pub async fn get_all_event_conditions<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEventConditions>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventConditionsRow>(
        "SELECT c.id, c.event_id, c.condition_type, c.condition_value 
    FROM game_event_conditions c
    INNER JOIN game_events e ON c.event_id = e.id 
    WHERE e.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_event_condition<'e, E>(executor: E, id: &str) -> Result<GameEventConditions, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventConditionsRow>("SELECT id, event_id, condition_type, condition_value  FROM game_event_conditions WHERE id = ?")
        .bind(id)
        .fetch_one(executor)
        .await?;
    Ok(result.into())
}
pub async fn upsert_game_event_condition<'e, E>(executor: E, event_id: &str, input: GameEventConditionsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    sqlx::query(
        r#"
        INSERT INTO game_event_conditions ( id, event_id, condition_type, condition_value ) 
        VALUES (?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            event_id=excluded.event_id, 
            condition_type=excluded.condition_type, 
            condition_value=excluded.condition_value
        "#,
    )
    .bind(&id)
    .bind(event_id)
    .bind(&input.condition_type)
    .bind(&input.condition_value)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_event_conditions<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_event_conditions WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// --- game_interactables ---
pub async fn get_all_game_interactables<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameInteractables>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameInteractablesRow>(
        "SELECT i.id, i.location_id, i.name, i.event_id 
    FROM game_interactables i
    INNER JOIN game_locations l ON i.location_id = l.id 
    INNER JOIN game_map_zones z ON l.zone_id = z.id 
    INNER JOIN game_maps m ON z.map_id = m.id 
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_location_game_interactables<'e, E>(executor: E, location_id: &str) -> Result<Vec<GameInteractables>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameInteractablesRow>("SELECT id, location_id, name, event_id FROM game_interactables WHERE location_id = ?")
        .bind(location_id)
        .fetch_all(executor)
        .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_interactables<'e, E>(executor: E, id: &str) -> Result<GameInteractables, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameInteractablesRow>("SELECT id, location_id, name, event_id FROM game_interactables WHERE id = ?")
        .bind(id)
        .fetch_one(executor)
        .await?;
    Ok(result.into())
}
pub async fn upsert_game_interactables<'e, E>(executor: E, input: GameInteractablesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    sqlx::query(
        r#"
        INSERT INTO game_interactables ( id, location_id, name, event_id ) 
        VALUES (?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            location_id=excluded.location_id, 
            name=excluded.name, 
            event_id=excluded.event_id
        "#,
    )
    .bind(&id)
    .bind(&input.location_id)
    .bind(&input.name)
    .bind(&input.event_id)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_interactables<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_interactables WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// --- GameEventCharacterPool ---
pub async fn get_all_event_characters<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEventCharacterPool>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventCharacterPoolRow>(
        "SELECT c.event_id, c.game_character_id, c.spawn_weight 
    FROM game_event_character_pool c
    INNER JOIN game_events e ON c.event_id = e.id
    WHERE e.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn upsert_game_event_character<'e, E>(executor: E, event_id: &str, input: GameEventCharacterPoolInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_event_character_pool ( event_id, game_character_id, spawn_weight ) 
        VALUES (?, ?, ?)
        ON CONFLICT (event_id, game_character_id) DO UPDATE SET
            spawn_weight=excluded.spawn_weight
        "#,
    )
    .bind(event_id)
    .bind(&input.game_character_id)
    .bind(input.spawn_weight)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete_game_event_character<'e, E>(executor: E, event_id: &str, game_character_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(
        "
        DELETE FROM game_event_character_pool WHERE event_id = ? AND game_character_id = ?
    ",
    )
    .bind(event_id)
    .bind(game_character_id)
    .execute(executor)
    .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 인카운트 테이블
// ---------------------------------------------------------
pub async fn get_all_game_encounter_tables<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEncounterTables>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEncounterTables>(
        "SELECT t.id, t.map_id, t.zone_id, location_id, t.base_trigger_chance 
    FROM game_encounter_tables t
    INNER JOIN game_maps m ON t.map_id = m.id
    WHERE m.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result)
}
pub async fn get_game_encounter_tables<'e, E>(executor: E, id: &str) -> Result<GameEncounterTables, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result =
        sqlx::query_as::<_, GameEncounterTables>("SELECT id, map_id, zone_id, location_id, base_trigger_chance  FROM game_encounter_tables WHERE id = ?")
            .bind(id)
            .fetch_one(executor)
            .await?;
    Ok(result)
}
pub async fn upsert_game_encounter_table<'e, E>(executor: E, input: GameEncounterTablesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    sqlx::query(
        r#"
        INSERT INTO game_encounter_tables ( id, map_id, zone_id, location_id, base_trigger_chance ) 
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            map_id=excluded.map_id, 
            zone_id=excluded.zone_id, 
            location_id=excluded.location_id, 
            base_trigger_chance=excluded.base_trigger_chance
        "#,
    )
    .bind(&id)
    .bind(&input.map_id)
    .bind(&input.zone_id)
    .bind(&input.location_id)
    .bind(input.base_trigger_chance)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_encounter_table<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_encounter_tables WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_encounter_table_entries<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEncounterEntries>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEncounterEntriesRow>(
        "SELECT c.id, c.encounter_table_id, c.event_id, c.weight, c.time_period_id, c.weather_id  
    FROM game_encounter_entries c
    INNER JOIN game_events e ON c.event_id = e.id
    WHERE e.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_encounter_table_entry<'e, E>(executor: E, id: &str) -> Result<GameEncounterEntries, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEncounterEntriesRow>(
        "
    SELECT id, encounter_table_id, event_id, weight, time_period_id, weather_id  
    FROM game_encounter_entries 
    WHERE id = ?
    ",
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_encounter_table_entry<'e, E>(executor: E, input: GameEncounterEntriesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    sqlx::query(
        r#"
        INSERT INTO game_encounter_entries ( id, encounter_table_id, event_id, weight, time_period_id, weather_id ) 
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            encounter_table_id=excluded.encounter_table_id, 
            event_id=excluded.event_id, 
            weight=excluded.weight,
            time_period_id=excluded.time_period_id,
            weather_id=excluded.weather_id
        "#,
    )
    .bind(&id)
    .bind(&input.encounter_table_id)
    .bind(&input.event_id)
    .bind(input.weight)
    .bind(&input.time_period_id)
    .bind(&input.weather_id)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_encounter_table_entry<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_encounter_entries WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 씬
// ---------------------------------------------------------
/** 특정 게임의 씬 모두 불러오기 */
pub async fn get_all_game_scenes<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameSceneRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameSceneRow>(
        "SELECT id, game_id, scene_name, description, scene_key, is_ending, ending_id, settings_json, script, sort_order, created_at, updated_at
    FROM game_scenes WHERE game_id = ? 
    ORDER BY sort_order, id
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/** 게임 씬 생성/업데이트 */
pub async fn upsert_game_scene<'e, E>(executor: E, game_id: &str, scene: &GameSceneInput, scene_index: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_scenes ( id, game_id, scene_name, description, scene_key, is_ending, ending_id, settings_json, script, sort_order, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
                game_id = excluded.game_id,
                scene_name = excluded.scene_name,
                description = excluded.description,
                scene_key = excluded.scene_key,
                is_ending = excluded.is_ending,
                ending_id = excluded.ending_id,
                settings_json = excluded.settings_json,
                script = excluded.script,
                sort_order = excluded.sort_order,
                updated_at = excluded.updated_at
        "#,
    )
    .bind(&scene.id)
    .bind(game_id)
    .bind(&scene.scene_name)
    .bind(&scene.description)
    .bind(&scene.scene_key)
    .bind(scene.is_ending)
    .bind(&scene.ending_id)
    .bind(&scene.settings_json)
    .bind(&scene.script)
    .bind(scene_index)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

/// 특정 게임의 씬 모두 삭제
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_all_scene<'e, E>(executor: E, game_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_scenes WHERE game_id = ?").bind(game_id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

/// 특정 씬 삭제
///  return true: 삭제됨
///         false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_scene<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_scenes WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// Game choices
// ---------------------------------------------------------
/** 특정 씬의 선택지 모두 불러오기 */
pub async fn get_all_game_choices<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameChoiceRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameChoiceRow>(
        "
        SELECT ch.id, ch.scene_id, ch.text, ch.next_scene_id, ch.condition, ch.effect, ch.sort_order
        FROM game_choices ch
            INNER JOIN game_scenes s ON s.id = ch.scene_id
            WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/** 게임 선택지 생성/업데이트 */
pub async fn upsert_game_choice<'e, E>(executor: E, input: &GameChoiceInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_choices ( id, scene_id, text, next_scene_id, condition, effect, sort_order )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            scene_id = excluded.scene_id,
            text = excluded.text,
            next_scene_id = excluded.next_scene_id,
            condition = excluded.condition,
            effect = excluded.effect,
            sort_order = excluded.sort_order
        "#,
    )
    .bind(&input.id)
    .bind(&input.scene_id)
    .bind(&input.text)
    .bind(&input.next_scene_id)
    .bind(&input.condition)
    .bind(&input.effect)
    .bind(input.sort_order)
    .execute(executor)
    .await?;
    Ok(())
}

/** 게임 선택지 생성/업데이트 (다음 노드 제외) */
pub async fn upsert_game_choice_without_links<'e, E>(executor: E, input: &GameChoiceInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_choices ( id, scene_id, text, next_scene_id, condition, effect, sort_order )
        VALUES (?, ?, ?, NULL, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            scene_id=excluded.scene_id, 
            text=excluded.text, 
            condition=excluded.condition, 
            effect=excluded.effect, 
            sort_order=excluded.sort_order
        "#,
    )
    .bind(&input.id)
    .bind(&input.scene_id)
    .bind(&input.text)
    .bind(&input.condition)
    .bind(&input.effect)
    .bind(input.sort_order)
    .execute(executor)
    .await?;
    Ok(())
}

/** 게임 선택지에서 다음노드만 업데이트 */
pub async fn upsert_game_choice_next<'e, E>(executor: E, next_scene_id: &str, choice_id: &str) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(r#"UPDATE game_choices SET next_scene_id =? WHERE id = ?"#)
        .bind(next_scene_id)
        .bind(choice_id)
        .execute(executor)
        .await?;
    Ok(())
}

/// 특정 선택지 삭제
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_choice<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_choices WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// Game branches
// ---------------------------------------------------------
/** 특정 씬의 브런치 모두 불러오기 */
pub async fn get_all_game_branches<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameBranchRow>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameBranchRow>(
        "
        SELECT cb.id, cb.scene_id, cb.condition, cb.next_scene_id, cb.sort_order
        FROM game_branches cb
            INNER JOIN game_scenes s ON s.id = cb.scene_id
            WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/** 게임 브런치 생성/업데이트 */
pub async fn upsert_game_branches<'e, E>(executor: E, input: &GameBranchInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_branches (
            id,
            scene_id,
            condition,
            next_scene_id,
            sort_order
        )
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            scene_id=excluded.scene_id, 
            condition=excluded.condition, 
            next_scene_id=excluded.next_scene_id, 
            sort_order=excluded.sort_order
        "#,
    )
    .bind(&input.id)
    .bind(&input.scene_id)
    .bind(&input.condition)
    .bind(&input.next_scene_id)
    .bind(input.sort_order)
    .execute(executor)
    .await?;
    Ok(())
}
/** 게임 브런치 생성/업데이트 (다음 노드 제외) */
pub async fn upsert_game_branch_without_links<'e, E>(executor: E, input: &GameBranchInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_branches (
            id,
            scene_id,
            condition,
            next_scene_id,
            sort_order
        )
        VALUES (?, ?, ?, NULL, ?)
        "#,
    )
    .bind(&input.id)
    .bind(&input.scene_id)
    .bind(&input.condition)
    .bind(input.sort_order)
    .execute(executor)
    .await?;
    Ok(())
}

/** 게임 브런치에서 다음노드만 업데이트 */
pub async fn upsert_game_branch_next<'e, E>(executor: E, next_scene_id: &str, id: &str) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(r#"UPDATE game_branches SET next_scene_id =? WHERE id = ?"#)
        .bind(next_scene_id)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(())
}

///  특정 브런치 삭제
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_branches<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_branches WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 엔딩
// ---------------------------------------------------------
pub async fn get_all_game_endings<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEndings>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEndings>("SELECT id, game_id, ending_key, title, description  FROM game_endings WHERE game_id = ?")
        .bind(game_id)
        .fetch_all(executor)
        .await?;
    Ok(result)
}
pub async fn get_game_ending<'e, E>(executor: E, id: &str) -> Result<GameEndings, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEndings>("SELECT id, game_id, ending_key, title, description  FROM game_endings WHERE id = ?")
        .bind(id)
        .fetch_one(executor)
        .await?;
    Ok(result)
}
pub async fn upsert_game_ending<'e, E>(executor: E, input: GameEndingsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    sqlx::query(
        r#"
        INSERT INTO game_endings ( id, game_id, ending_key, title, description ) 
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id, 
            ending_key=excluded.ending_key, 
            title=excluded.title,
            description=excluded.description
        "#,
    )
    .bind(&id)
    .bind(&input.game_id)
    .bind(&input.ending_key)
    .bind(&input.title)
    .bind(&input.description)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_ending<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_endings WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}
// ---------------------------------------------------------
// 아이템
// ---------------------------------------------------------
pub async fn get_all_game_items<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameItems>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameItemsRow>("
        SELECT 
            id, game_id, name, description, icon, kind, max_stack, is_unique, is_key, consumable, use_effect, use_condition, on_acquire_event_id, settings_json, created_at, updated_at
        FROM game_items
        WHERE game_id = ?
    ")
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn upsert_game_item<'e, E>(executor: E, input: GameItemsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let _result = sqlx::query("
        INSERT INTO game_items (id, game_id, name, description, icon, kind, max_stack, is_unique, is_key, consumable, use_effect, use_condition, on_acquire_event_id, settings_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id,
            name=excluded.name,
            description=excluded.description,
            icon=excluded.icon,
            kind=excluded.kind,
            max_stack=excluded.max_stack,
            is_unique=excluded.is_unique,
            is_key=excluded.is_key,
            consumable=excluded.consumable,
            use_effect=excluded.use_effect,
            use_condition=excluded.use_condition,
            on_acquire_event_id=excluded.on_acquire_event_id,
            settings_json=excluded.settings_json,
            updated_at=excluded.updated_at
    ")
    .bind(id)
    .bind(&input.game_id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(&input.icon)
    .bind(&input.kind)
    .bind(input.max_stack)
    .bind(input.is_unique)
    .bind(input.is_key)
    .bind(input.consumable)
    .bind(&input.use_effect)
    .bind(&input.use_condition)
    .bind(&input.on_acquire_event_id)
    .bind(&input.settings_json)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_item<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_items WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}
// ---------------------------------------------------------
// 관계도
// ---------------------------------------------------------
pub async fn get_all_game_relationship_defs<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameRelationshipDefs>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameRelationshipDefsRow>(
        "
        SELECT 
            id, game_id, from_id, to_id, values_json, tags
        FROM game_relationship_defs
        WHERE game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn upsert_game_relationship_def<'e, E>(executor: E, input: GameRelationshipDefsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let values_json = serde_json::to_string(&input.values_json).unwrap_or_default();
    let tags = serde_json::to_string(&input.tags).unwrap_or_default();

    let _result = sqlx::query(
        "
        INSERT INTO game_relationship_defs (
            id, game_id, from_id, to_id, values_json, tags
        )
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id,
            from_id=excluded.from_id,
            to_id=excluded.to_id,
            values_json=excluded.values_json,
            tags=excluded.tags
    ",
    )
    .bind(id)
    .bind(&input.game_id)
    .bind(&input.from_id)
    .bind(&input.to_id)
    .bind(values_json)
    .bind(tags)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_relationship_def<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_relationship_defs WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
