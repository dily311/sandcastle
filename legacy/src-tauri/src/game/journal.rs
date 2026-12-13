//! 턴이 끝난 뒤 "무슨 일이 있었는지"를 DB에 남기는 공용 함수. dispatch_command(커맨드)와
//! npc_say(AI가 바꾼 변수)가 같이 쓴다.
//!   - game_journal: 커맨드 한 줄 + 결과 이벤트들 (세션 전체 seq 순서)
//!   - game_event_log(+_characters): 발동된 이벤트. 앱을 다시 켰을 때 쿨다운/once가 이어지려면 DB에 있어야 한다.
//!   - 세션 저장: 위치/시간/날씨/씬/대기열/head_seq
//! 전부 한 트랜잭션이다 — 분기 복사가 일지를 믿고 seq로 자르기 때문에, 일부만 남은 턴이 있으면 안 된다.
//! (실패하면 메모리의 head_seq만 앞서가는데, 번호에 구멍이 생길 뿐이라 무해하다.)
use crate::db::game::{
    upsert_game_character_state, upsert_game_event_log, upsert_game_event_log_character, upsert_game_journal, upsert_game_player_sessions,
    upsert_game_relationship_snapshot,
};
use crate::error::AppError;
use crate::game::runtime::{GameCommand, GameEvent, GameRuntime};
use crate::models::game::{GameCharacterStatesSnapshotsInput, GameEventLogCharactersInput, GameEventLogInput, GameJournalInput, GameRelationshipSnapshots};
use sqlx::SqlitePool;

pub fn journal_input<T: serde::Serialize>(session_id: &str, seq: u32, kind: &str, payload: &T, game_time: i64) -> GameJournalInput {
    GameJournalInput {
        session_id: session_id.to_string(),
        seq,
        kind: kind.to_string(),
        payload_json: serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        game_time,
    }
}

/// 턴 끝의 상태 스냅샷이 일지에 쓰이는 kind. 이 항목이 "분기할 수 있는 시점"이다 (session::fork_at_seq).
pub const STATE_KIND: &str = "state";

/// 일지에 지금 상태를 남긴다 (새 seq를 하나 쓴다). 세션 저장과 같은 트랜잭션에서 부른다.
pub fn state_input(runtime: &mut GameRuntime) -> GameJournalInput {
    let seq = runtime.next_seq();
    let st = runtime.state();
    journal_input(&st.session_id.clone(), seq, STATE_KIND, st, st.game_time)
}

/// 턴 끝 스냅샷만 따로 남길 때 (일지에 쓸 이벤트가 없는 NPC 대화 등)
pub async fn checkpoint(db: &SqlitePool, runtime: &mut GameRuntime, game_id: &str) -> Result<(), AppError> {
    let snapshot = state_input(runtime);
    let mut tx = db.begin().await?;
    upsert_game_player_sessions(&mut *tx, runtime.state().to_session_input(game_id.to_string())).await?;
    upsert_game_journal(&mut *tx, snapshot).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn record(db: &SqlitePool, runtime: &mut GameRuntime, game_id: &str, command: Option<&GameCommand>, events: &[GameEvent]) -> Result<(), AppError> {
    let session_id = runtime.state().session_id.clone();
    let weather_id = runtime.state().weather_id.clone();
    let game_time = runtime.state().game_time;

    let mut journal = Vec::new();
    if let Some(cmd) = command {
        journal.push(journal_input(&session_id, runtime.next_seq(), "command", cmd, game_time));
    }
    let mut event_logs = Vec::new();
    let mut npc_rows = Vec::new();
    let mut rel_rows = Vec::new();
    for event in events {
        let seq = runtime.next_seq();
        journal.push(journal_input(&session_id, seq, "event", event, game_time));
        if let GameEvent::EventTriggered { event_id, npc_id, .. } = event {
            event_logs.push((seq, event_id.clone(), npc_id.clone()));
        }
        // NPC 위치는 변화량만 쌓는다 (바뀐 NPC 한 명당 한 행). 최신 상태는 캐릭터별 가장 큰 seq의 행이다.
        // 관계도는 변화량만 쌓는다 (바뀐 축 하나당 한 행: {"from>to": {축: 변화량}}). 현재 값은 세션의 relationships_json이 가진다.
        if let GameEvent::RelationChanged { from, to, axis, old, new } = event {
            rel_rows.push((seq, format!("{from}>{to}"), axis.clone(), new - old));
        }
        if let GameEvent::NpcMoved { game_character_id, to, .. } = event {
            npc_rows.push((seq, game_character_id.clone(), to.clone()));
        }
    }

    // 턴 끝의 상태: 이 시점으로 분기할 수 있게 일지에 남긴다 (seq를 발급하므로 세션 저장보다 먼저)
    journal.push(state_input(runtime));

    let mut tx = db.begin().await?;
    // 세션 행을 가장 먼저 쓴다: 새 게임의 첫 기록은 세션이 아직 없는 상태라, 아래 행들의 session_id FK가 걸리려면 먼저 있어야 한다.
    upsert_game_player_sessions(&mut *tx, runtime.state().to_session_input(game_id.to_string())).await?;
    for j in journal {
        upsert_game_journal(&mut *tx, j).await?;
    }
    for (seq, event_id, npc_id) in event_logs {
        upsert_game_event_log(
            &mut *tx,
            GameEventLogInput {
                seq,
                session_id: session_id.clone(),
                event_id,
                weather_id: weather_id.clone(),
                triggered_at: game_time as f32,
                result_json: serde_json::json!({}),
            },
        )
        .await?;
        if let Some(npc) = npc_id {
            // game_event_log에 id가 없어서 로그는 (session_id, seq)로 가리킨다.
            upsert_game_event_log_character(
                &mut *tx,
                GameEventLogCharactersInput {
                    session_id: session_id.clone(),
                    seq,
                    game_character_id: npc,
                    role: None,
                    sort_order: 0,
                },
            )
            .await?;
        }
    }
    for (seq, game_character_id, to) in npc_rows {
        let status = if to.is_some() { "active" } else { "absent" };
        upsert_game_character_state(
            &mut *tx,
            GameCharacterStatesSnapshotsInput {
                session_id: session_id.clone(),
                seq,
                game_character_id,
                current_location_id: to,
                status: status.to_string(),
                state_json: serde_json::json!({}),
            },
        )
        .await?;
    }
    for (seq, key, axis, delta) in rel_rows {
        upsert_game_relationship_snapshot(
            &mut *tx,
            GameRelationshipSnapshots {
                session_id: session_id.clone(),
                seq,
                relationships_json: serde_json::json!({ key: { axis: delta } }),
                created_at: chrono::Utc::now().timestamp_millis(),
            },
        )
        .await?;
    }
    tx.commit().await?;
    thin_snapshots(db, &session_id).await?;
    Ok(())
}

/// 일지 성장 정책 (4-A): 턴마다 쌓이는 상태 스냅샷은 최근 KEEP_RECENT개는 모두, 그보다 오래된 것은 seq 구간(SEQ_BUCKET)마다 마지막 하나만 남긴다.
/// 스냅샷은 "여기서 갈라지기"에만 쓰이므로 일반 플레이 분기 이력이 조기에 지워지지 않도록 최근 2,000턴을 보존한다.
pub const KEEP_RECENT: i64 = 2000;
pub const SEQ_BUCKET: i64 = 50;

pub async fn thin_snapshots(db: &SqlitePool, session_id: &str) -> Result<(), AppError> {
    thin_snapshots_with(db, session_id, KEEP_RECENT, SEQ_BUCKET).await
}

pub async fn thin_snapshots_with(db: &SqlitePool, session_id: &str, keep_recent: i64, seq_bucket: i64) -> Result<(), AppError> {
    sqlx::query(
        "WITH snaps AS (SELECT rowid AS rid, seq FROM game_journal WHERE session_id = ?1 AND kind = ?2),
              cutoff AS (SELECT seq FROM snaps ORDER BY seq DESC LIMIT 1 OFFSET ?3),
              old AS (SELECT rid, seq FROM snaps WHERE seq <= (SELECT seq FROM cutoff))
         DELETE FROM game_journal WHERE rowid IN (
           SELECT rid FROM old o WHERE seq < (SELECT MAX(seq) FROM old o2 WHERE o2.seq / ?4 = o.seq / ?4)
         )",
    )
    .bind(session_id)
    .bind(STATE_KIND)
    .bind(keep_recent)
    .bind(seq_bucket)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeps_recent_snapshots_and_thins_old_ones() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF").execute(&pool).await.unwrap();
        // 250턴: 턴마다 명령 하나 + 스냅샷 하나
        for turn in 1..=250u32 {
            for (seq, kind) in [(turn * 2 - 1, "command"), (turn * 2, STATE_KIND)] {
                sqlx::query("INSERT INTO game_journal (session_id, seq, kind, payload_json, game_time, created_at) VALUES ('s', ?, ?, '{}', 0, 0)")
                    .bind(seq)
                    .bind(kind)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }
        thin_snapshots_with(&pool, "s", 200, 100).await.unwrap();
        let count = |kind: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM game_journal WHERE session_id = 's' AND kind = ?")
                    .bind(kind)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        // 스냅샷 seq는 2,4,…,500. 최근 200개 = seq 102..500, 그보다 오래된 2..100은 구간(0..99, 100)마다 마지막 하나 → 98, 100
        assert_eq!(count(STATE_KIND).await, 200 + 2, "최근 200개 + 오래된 것은 구간마다 하나");
        assert_eq!(count("command").await, 250, "스냅샷이 아닌 기록은 그대로");
        // 최근 스냅샷(마지막 턴)은 남아 있다
        let last: i64 = sqlx::query_scalar("SELECT MAX(seq) FROM game_journal WHERE kind = 'state'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(last, 500);
        // 다시 돌려도 더 지우지 않는다
        thin_snapshots_with(&pool, "s", 200, 100).await.unwrap();
        assert_eq!(count(STATE_KIND).await, 202);
    }
}
