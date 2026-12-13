use crate::models::game::*;
use sqlx::{Error, Executor, Sqlite};
use uuid::Uuid;

// =========================================================
// 게임 런타임
// =========================================================
// ---------------------------------------------------------
// 게임 플레이 세션
// ---------------------------------------------------------
pub async fn get_all_game_player_sessions<'e, E>(executor: E, game_id: &str) -> Result<Vec<GamePlayerSessions>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GamePlayerSessionsRow>(
    "SELECT 
        id, game_id, player_id, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, flags_json, parent_session_id, pending_scenes_json, inventory_json, relationships_json, stage_json, zone_weather_json, forked_from_seq, head_seq, updated_at
    FROM game_player_sessions WHERE game_id = ?"
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_player_sessions<'e, E>(executor: E, id: &str) -> Result<GamePlayerSessions, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GamePlayerSessionsRow>(
    "SELECT 
        id, game_id, player_id, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, flags_json, parent_session_id, pending_scenes_json, inventory_json, relationships_json, stage_json, zone_weather_json, forked_from_seq, head_seq, updated_at
    FROM game_player_sessions 
    WHERE id = ?"
    )
    .bind(id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn upsert_game_player_sessions<'e, E>(executor: E, input: GamePlayerSessionsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    let flags_json = serde_json::to_string(&input.flags_json).unwrap_or_default();
    let pending_scenes_json = serde_json::to_string(&input.pending_scenes_json).unwrap_or_default();
    let inventory_json = serde_json::to_string(&input.inventory_json).unwrap_or_default();
    let relationships_json = serde_json::to_string(&input.relationships_json).unwrap_or_default();
    let stage_json = serde_json::to_string(&input.stage_json).unwrap_or_default();
    let zone_weather_json = serde_json::to_string(&input.zone_weather_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_player_sessions ( id, game_id, player_id, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, flags_json, parent_session_id,  pending_scenes_json, inventory_json, relationships_json, stage_json, zone_weather_json, forked_from_seq, head_seq, updated_at )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            game_id=excluded.game_id, 
            player_id=excluded.player_id, 
            current_scene_id=excluded.current_scene_id, 
            current_map_id=excluded.current_map_id, 
            current_zone_id=excluded.current_zone_id, 
            current_location_id=excluded.current_location_id, 
            current_weather_id=excluded.current_weather_id, 
            game_time=excluded.game_time, 
            flags_json=excluded.flags_json,
            parent_session_id=excluded.parent_session_id,
            pending_scenes_json=excluded.pending_scenes_json,
            inventory_json=excluded.inventory_json,
            relationships_json=excluded.relationships_json,
            stage_json=excluded.stage_json,
            zone_weather_json=excluded.zone_weather_json,
            head_seq=excluded.head_seq,
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(&input.game_id)
    .bind(&input.player_id)
    .bind(&input.current_scene_id)
    .bind(&input.current_map_id)
    .bind(&input.current_zone_id)
    .bind(&input.current_location_id)
    .bind(&input.current_weather_id)
    .bind(input.game_time)
    .bind(flags_json)
    .bind(&input.parent_session_id)
    .bind(pending_scenes_json)
    .bind(inventory_json)
    .bind(relationships_json)
    .bind(stage_json)
    .bind(zone_weather_json)
    .bind(input.forked_from_seq)
    .bind(input.head_seq)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_player_sessions<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_player_sessions WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 세이브
// ---------------------------------------------------------
pub async fn get_all_game_save<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameSave>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameSaveRow>(
        r#"
        SELECT
            s.name,
            s.seq, 
            s.session_id,
            s.slot_number,
            s.current_scene_id,
            s.current_map_id,
            s.current_zone_id,
            s.current_location_id,
            s.current_weather_id,
            s.game_time,
            s.state_snapshot,
            s.updated_at
        FROM game_saves s
        INNER JOIN game_player_sessions ps ON ps.id = s.session_id
        WHERE ps.game_id = ?
        "#,
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn get_session_game_saves<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameSave>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, GameSaveRow>(
        r#"
        SELECT 
            name, seq, session_id, slot_number, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, state_snapshot, updated_at
        FROM game_saves
        WHERE session_id = ?
        "#,
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(row.into_iter().map(Into::into).collect())
}
pub async fn get_game_save<'e, E>(executor: E, session_id: &str, slot_number: i64) -> Result<GameSave, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, GameSaveRow>(
        r#"
        SELECT
            name,
            seq, 
            session_id,
            slot_number,
            current_scene_id,
            current_map_id,
            current_zone_id,
            current_location_id,
            current_weather_id,
            game_time,
            state_snapshot,
            updated_at
        FROM game_saves
        WHERE session_id = ?
            AND slot_number = ?
        "#,
    )
    .bind(session_id)
    .bind(slot_number)
    .fetch_optional(executor)
    .await?
    .ok_or_else(|| Error::RowNotFound)?;
    Ok(row.into())
}
pub async fn forked_game_save<'e, E>(executor: E, session_id: &str, new_session_id: &str, slot_number: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        r#"
        INSERT INTO game_saves (
            name, seq,  session_id, slot_number, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, state_snapshot, updated_at
        )
        SELECT 
            name, seq,  ?, slot_number, current_scene_id, current_map_id, current_zone_id, current_location_id, current_weather_id, game_time, state_snapshot, updated_at
        FROM game_saves
        WHERE session_id = ?
            AND slot_number = ?
        "#,
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(slot_number)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn upsert_game_save<'e, E>(executor: E, _game_id: &str, input: &GameSaveInput, snapshot: &str) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_saves (
            name,
            seq, 
            session_id,
            slot_number,
            current_scene_id,
            current_map_id,
            current_zone_id,
            current_location_id,
            current_weather_id,
            game_time,
            state_snapshot,
            updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(session_id, slot_number) DO UPDATE SET
            name = excluded.name,
            seq = excluded.seq,
            current_scene_id = excluded.current_scene_id,
            current_map_id = excluded.current_map_id,
            current_zone_id = excluded.current_zone_id,
            current_location_id = excluded.current_location_id,
            current_weather_id = excluded.current_weather_id,
            game_time = excluded.game_time,
            state_snapshot = excluded.state_snapshot,
            updated_at = excluded.updated_at
        "#,
    )
    // 같은 슬롯에 덮어쓰면 위치(seq)와 상태도 새 시점으로 바뀌어야 분기가 올바른 지점에서 갈라진다
    .bind(&input.name)
    .bind(input.seq)
    .bind(&input.session_id)
    .bind(input.slot_number)
    .bind(&input.current_scene_id)
    .bind(&input.current_map_id)
    .bind(&input.current_zone_id)
    .bind(&input.current_location_id)
    .bind(&input.current_weather_id)
    .bind(input.game_time)
    .bind(snapshot)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}

/// 특정 세이브 삭제
/// return true: 삭제됨
///        false: 해당 칼럼을 찾을 수 없음
pub async fn delete_game_save<'e, E>(executor: E, session_id: &str, slot_number: i64) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_saves WHERE session_id = ? AND slot_number = ?")
        .bind(session_id)
        .bind(slot_number)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 세션 기록
// ---------------------------------------------------------
pub async fn get_all_game_journals<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameJournal>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameJournalRow>(
        "SELECT 
        j.session_id,
        j.seq,
        j.kind,
        j.payload_json,
        j.game_time,
        j.created_at
    FROM game_journal j
    INNER JOIN game_player_sessions s ON s.id = j.session_id
    WHERE ps.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
pub async fn get_session_game_journals<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameJournal>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameJournalRow>(
        "SELECT 
        session_id, seq, kind, payload_json, game_time, created_at
    FROM game_journal 
    WHERE session_id = ? 
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
pub async fn get_game_journal_lookup<'e, E>(executor: E, session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<Vec<GameJournal>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameJournalRow>(
        "SELECT 
        session_id, seq, kind, payload_json, game_time, created_at
    FROM game_journal 
    WHERE session_id = ? 
        AND (seq BETWEEN ? and ?)
    ",
    )
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
pub async fn get_game_journal<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameJournal>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameJournalRow>(
        "SELECT 
        session_id, seq, kind, payload_json, game_time, created_at
    FROM game_journal 
    WHERE session_id = ?
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
pub async fn forked_game_journal<'e, E>(executor: E, session_id: &str, new_session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        "
    INSERT INTO game_journal (
        session_id, seq, kind, payload_json, game_time, created_at
    )
    SELECT 
        ?, seq, kind, payload_json, game_time, created_at
    FROM game_journal 
    WHERE session_id = ? 
        AND (seq BETWEEN ? and ?)
    ",
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_journal<'e, E>(executor: E, input: GameJournalInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let payload_json = serde_json::to_string(&input.payload_json).unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_journal (session_id, seq, kind, payload_json, game_time, created_at) 
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(session_id, seq) DO UPDATE SET
            kind=excluded.kind, 
            payload_json=excluded.payload_json, 
            game_time=excluded.game_time
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&input.kind)
    .bind(payload_json)
    .bind(input.game_time)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
// ---------------------------------------------------------
// 게임 세션 내 스토리 계획
// ---------------------------------------------------------
pub async fn get_all_game_story_plans<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameStoryPlans>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameStoryPlansRow>(
        "SELECT 
        p.session_id, p.seq, p.plan_json, p.reason
    FROM game_story_plans p
        INNER JOIN game_player_sessions s ON p.session_id = s.id
        WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_story_plans<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameStoryPlans>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameStoryPlansRow>(
        "SELECT 
        session_id, seq, plan_json, reason
    FROM game_story_plans 
    WHERE session_id = ?
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_story_plans_lookup<'e, E>(executor: E, session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<Vec<GameStoryPlans>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameStoryPlansRow>(
        "SELECT 
        session_id, seq, plan_json, reason
    FROM game_story_plans 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_story_plan<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<GameStoryPlans, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameStoryPlansRow>(
        "SELECT 
        session_id, seq, plan_json, reason
    FROM game_story_plans 
    WHERE session_id = ? AND seq = ?",
    )
    .bind(session_id)
    .bind(seq)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn forked_game_story_plans<'e, E>(executor: E, session_id: &str, new_session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        "
    INSERT INTO game_story_plans (
        session_id, seq, plan_json, reason
    )
    SELECT 
        ?, seq, plan_json, reason
    FROM game_story_plans 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_story_plan<'e, E>(executor: E, input: GameStoryPlansInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let plan_json = serde_json::to_string(&input.plan_json).unwrap_or_default();
    let reason = serde_json::to_string(&input.reason).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_story_plans ( session_id, seq, plan_json, reason ) 
        VALUES (?, ?, ?, ?)
        ON CONFLICT(seq, session_id) DO UPDATE SET
            plan_json=excluded.plan_json, 
            reason=excluded.reason
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&plan_json)
    .bind(&reason)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_story_plans<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_story_plans WHERE session_id = ? AND seq = ?")
        .bind(session_id)
        .bind(seq)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
// ---------------------------------------------------------
// 게임 세션 내 캐릭터 관계도
// ---------------------------------------------------------
pub async fn get_all_game_relationship_snapshots<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameRelationshipSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameRelationshipSnapshotsRow>(
        "SELECT rs.session_id, rs.seq, rs.relationships_json, rs.created_at
    FROM game_relationship_snapshots rs
        INNER JOIN game_player_sessions s ON rs.session_id = s.id
        WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_session_game_relationship_snapshots<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameRelationshipSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameRelationshipSnapshotsRow>(
        "SELECT session_id, seq, relationships_json, created_at
    FROM game_relationship_snapshots 
    WHERE session_id = ?
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_relationship_snapshots_lookup<'e, E>(
    executor: E,
    session_id: &str,
    from_seq: Option<u32>,
    to_seq: u32,
) -> Result<Vec<GameRelationshipSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameRelationshipSnapshotsRow>(
        "SELECT session_id, seq, relationships_json, created_at
    FROM game_relationship_snapshots 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_relationship_snapshot<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<GameRelationshipSnapshots, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameRelationshipSnapshotsRow>(
        "SELECT session_id, seq, relationships_json, created_at
    FROM game_relationship_snapshots 
    WHERE session_id = ? AND seq = ?",
    )
    .bind(session_id)
    .bind(seq)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn forked_game_relationship_snapshots<'e, E>(
    executor: E,
    session_id: &str,
    new_session_id: &str,
    from_seq: Option<u32>,
    to_seq: u32,
) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        "
    INSERT INTO game_relationship_snapshots (
        session_id, seq, relationships_json, created_at
    )
    SELECT 
        ?, seq, relationships_json, created_at
    FROM game_relationship_snapshots 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_relationship_snapshot<'e, E>(executor: E, input: GameRelationshipSnapshots) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let now = chrono::Utc::now().timestamp_millis();
    let relationships_json = serde_json::to_string(&input.relationships_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_relationship_snapshots ( session_id, seq, relationships_json, created_at ) 
        VALUES (?, ?, ?, ?)
        ON CONFLICT(seq, session_id) DO UPDATE SET
            relationships_json=excluded.relationships_json
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&relationships_json)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_relationship_snapshot<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_relationship_snapshots WHERE session_id = ? AND seq = ?")
        .bind(session_id)
        .bind(seq)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 세션 내 캐릭터 상태
// ---------------------------------------------------------
pub async fn get_all_game_character_state_snapshots<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameCharacterStatesSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterStatesSnapshotsRow>(
        "SELECT 
        cs.session_id, cs.seq, cs.game_character_id, cs.current_location_id, cs.status, cs.state_json, cs.updated_at
    FROM game_character_state_snapshots cs
        INNER JOIN game_player_sessions s ON cs.session_id = s.id
        WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_session_game_character_state_snapshots<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameCharacterStatesSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterStatesSnapshotsRow>(
        "SELECT 
        session_id, seq, game_character_id, current_location_id, status, state_json, updated_at
    FROM game_character_state_snapshots 
    WHERE session_id = ?
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_character_state_snapshots_lookup<'e, E>(
    executor: E,
    session_id: &str,
    from_seq: Option<u32>,
    to_seq: u32,
) -> Result<Vec<GameCharacterStatesSnapshots>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterStatesSnapshotsRow>(
        "SELECT 
        session_id, seq, game_character_id, current_location_id, status, state_json, updated_at
    FROM game_character_state_snapshots 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_character_state<'e, E>(executor: E, session_id: &str, seq: u32, game_character_id: &str) -> Result<GameCharacterStatesSnapshots, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameCharacterStatesSnapshotsRow>(
        "SELECT 
        session_id, seq, game_character_id, current_location_id, status, state_json, updated_at
    FROM game_character_state_snapshots 
    WHERE session_id = ? AND seq = ? AND game_character_id=?",
    )
    .bind(session_id)
    .bind(seq)
    .bind(game_character_id)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn forked_game_character_states<'e, E>(executor: E, session_id: &str, new_session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        "
    INSERT INTO game_character_state_snapshots (
        session_id, seq, game_character_id, current_location_id, status, state_json, updated_at
    )
    SELECT 
        ?, seq, game_character_id, current_location_id, status, state_json, updated_at
    FROM game_character_state_snapshots 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_character_state<'e, E>(executor: E, input: GameCharacterStatesSnapshotsInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let now = chrono::Utc::now().timestamp_millis();
    let state_json = serde_json::to_string(&input.state_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_character_state_snapshots ( session_id, seq, game_character_id, current_location_id, status, state_json, updated_at ) 
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(session_id, seq, game_character_id) DO UPDATE SET
            current_location_id=excluded.current_location_id, 
            status=excluded.status, 
            state_json=excluded.state_json, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&input.game_character_id)
    .bind(&input.current_location_id)
    .bind(&input.status)
    .bind(&state_json)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_character_state_snapshot<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_character_state_snapshots WHERE session_id = ? AND seq = ?")
        .bind(session_id)
        .bind(seq)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

// ---------------------------------------------------------
// 게임 이벤트 로그
// ---------------------------------------------------------
pub async fn get_all_game_event_logs<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEventLog>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogRow>(
        "SELECT l.session_id, l.seq, l.event_id, l.weather_id, l.triggered_at, l.result_json  
    FROM game_event_log l
        INNER JOIN game_player_sessions s ON l.session_id = s.id
        WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_session_game_event_logs<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameEventLog>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogRow>(
        "SELECT 
        session_id, seq, event_id, weather_id, triggered_at, result_json 
    FROM game_event_log 
    WHERE session_id = ?
    ",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_event_logs_lookup<'e, E>(executor: E, session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<Vec<GameEventLog>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogRow>(
        "SELECT 
        session_id, seq, event_id, weather_id, triggered_at, result_json  
    FROM game_event_log 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_event_log<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<GameEventLog, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogRow>(
        "SELECT 
        session_id, seq, event_id, weather_id, triggered_at, result_json 
    FROM game_event_log 
    WHERE session_id = ? AND seq = ?",
    )
    .bind(session_id)
    .bind(seq)
    .fetch_one(executor)
    .await?;
    Ok(result.into())
}
pub async fn forked_game_event_logs<'e, E>(executor: E, session_id: &str, new_session_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let _result = sqlx::query(
        "
    INSERT INTO game_event_log (
        session_id, seq, event_id, weather_id, triggered_at, result_json
    )
    SELECT 
        ?, seq, event_id, weather_id, triggered_at, result_json  
    FROM game_event_log 
    WHERE session_id = ?
        AND seq BETWEEN ? and ?",
    )
    .bind(new_session_id)
    .bind(session_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_event_log<'e, E>(executor: E, input: GameEventLogInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result_json = serde_json::to_string(&input.result_json).unwrap_or_default();
    sqlx::query(
        r#"
        INSERT INTO game_event_log ( session_id, seq, event_id, weather_id, triggered_at, result_json ) 
        VALUES (?, ?, ?, ?, ?, ?)
        ON CONFLICT(session_id, seq) DO UPDATE SET
            event_id=excluded.event_id, 
            weather_id=excluded.weather_id, 
            triggered_at=excluded.triggered_at, 
            result_json=excluded.result_json
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&input.event_id)
    .bind(&input.weather_id)
    .bind(input.triggered_at)
    .bind(&result_json)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn delete_game_event_log<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_event_log WHERE session_id = ? AND seq = ?")
        .bind(session_id)
        .bind(seq)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}

pub async fn get_all_game_event_log_characters<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameEventLogCharacters>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogCharacters>(
        "SELECT c.session_id, c.seq, c.game_character_id, c.role, c.sort_order
    FROM game_event_log_characters c
        INNER JOIN game_player_sessions s ON c.session_id = s.id
        WHERE s.game_id = ?
    ",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result)
}
pub async fn get_game_event_log_characters<'e, E>(executor: E, session_id: &str, seq: u32) -> Result<Vec<GameEventLogCharacters>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameEventLogCharacters>(
        "SELECT session_id, seq, game_character_id, role, sort_order 
    FROM game_event_log_characters 
    WHERE session_id = ? AND seq = ?",
    )
    .bind(session_id)
    .bind(seq)
    .fetch_all(executor)
    .await?;
    Ok(result)
}
pub async fn upsert_game_event_log_character<'e, E>(executor: E, input: GameEventLogCharactersInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_event_log_characters ( session_id, seq, game_character_id, role, sort_order ) 
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT(session_id, seq, game_character_id) DO UPDATE SET
            role=excluded.role, 
            sort_order=excluded.sort_order
        "#,
    )
    .bind(&input.session_id)
    .bind(input.seq)
    .bind(&input.game_character_id)
    .bind(&input.role)
    .bind(input.sort_order)
    .execute(executor)
    .await?;
    Ok(())
}
