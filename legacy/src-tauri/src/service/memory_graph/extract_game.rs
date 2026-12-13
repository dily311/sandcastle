//! 게임 모드 규칙 기반 멱등 기억 추출기 & 세이브 롤백·분기 처리 (5-P-6, ADR-042).
//!
//! - **LLM 호출 없음 (0원)**: `game_journal`의 `kind = 'event'` 레코드를 읽어 결정적 `dedupe_key`
//!   (`event:{id}`, `rel:{from}>{to}:{axis}`, `var:{key}`, `scene:{id}`, `item:{id}`, `ending:{id}`)로
//!   `repo::upsert_dedupe_node`를 수행한다.
//! - **사용자 삭제 존중**: 동일 세션·동일 `dedupe_key`에 `reason = 'user_delete'` 활성 tombstone이 있으면
//!   `SkippedByUserDelete`로 건너뛴다.
//! - **세이브 로드/되감기 롤백(`on_game_rollback`)**:
//!   - `timeline_epoch += 1` + `rewind_seq` 이후 리비전 `rolled_back = 1` 표시.
//!   - 근거가 전부 `rewind_seq` 이후인 자동·비잠금·비핀 노드는 `TombstoneReason::GameRollback`으로 전이
//!     (재진행 시 `upsert_dedupe_node`가 다시 생성할 수 있도록 허용).
//!   - 잠금/핀/사용자 편집 노드이거나 `rewind_seq` 이전 근거도 가진 노드는 삭제하지 않고 `source_stale = 1`만 표시.
//! - **세션 분기(`clone_game_session_for_fork`)**:
//!   - `game::session::fork_from` 시 `to_seq` 시점의 게임 기억을 새 세션으로 자립 복제(`promotion = 'local'`,
//!     `game_journal` 출처 `<= to_seq` 재매핑, `last_extracted_id = NULL`).

use std::collections::HashMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::error::Result;

use super::{
    normalized_content_hash,
    repo::{self, node_snapshot_json, CreateNodeInput, DedupeUpsertOutcome},
    sources, ConfidenceLevel, MemoryFrame, MemoryNode, MemoryScope, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin, OutboxOp, PromotionState,
    RevisionActor, RevisionEventKind, SourceRef, TombstoneReason,
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GameExtractReport {
    pub scanned_events: u32,
    pub created: u32,
    pub updated: u32,
    pub reinforced: u32,
    pub proposed: u32,
    pub skipped_user_delete: u32,
    pub cursor_seq: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GameRollbackReport {
    pub rolled_back_revisions: u64,
    pub tombstoned_nodes: u32,
    pub staled_nodes: u32,
}

#[derive(Debug, Clone)]
struct GameMemoryFact {
    dedupe_key: String,
    node_type: MemoryType,
    subject_type: MemorySubjectType,
    content: String,
    keywords: Vec<String>,
    importance: f64,
}

/// `GameEvent` JSON 1건을 규칙 기반 기억 사실(`dedupe_key` 포함)로 변환한다.
/// 일상 이동/시간 흐름 등 잡음 이벤트는 `None`을 반환해 기억 그래프가 오염되지 않게 한다.
fn extract_fact_from_event(payload: &Value) -> Option<GameMemoryFact> {
    let kind = payload.get("type").and_then(Value::as_str)?;
    match kind {
        "eventTriggered" => {
            let event_id = payload.get("eventId").and_then(Value::as_str)?.trim();
            if event_id.is_empty() {
                return None;
            }
            let event_type = payload.get("eventType").and_then(Value::as_str).unwrap_or("event");
            let npc_part = payload
                .get("npcId")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|n| format!(" (인물: {n})"))
                .unwrap_or_default();
            Some(GameMemoryFact {
                dedupe_key: format!("event:{event_id}"),
                node_type: MemoryType::Event,
                subject_type: MemorySubjectType::Event,
                content: format!("게임 이벤트 '{event_id}' [{event_type}] 발생{npc_part}"),
                keywords: vec![event_id.to_string(), event_type.to_string()],
                importance: 0.75,
            })
        }
        "relationChanged" => {
            let from = payload.get("from").and_then(Value::as_str)?.trim();
            let to = payload.get("to").and_then(Value::as_str)?.trim();
            let axis = payload.get("axis").and_then(Value::as_str)?.trim();
            let old = payload.get("old").and_then(Value::as_i64)?;
            let new = payload.get("new").and_then(Value::as_i64)?;
            if from.is_empty() || to.is_empty() || axis.is_empty() || old == new {
                return None;
            }
            Some(GameMemoryFact {
                dedupe_key: format!("rel:{from}>{to}:{axis}"),
                node_type: MemoryType::Relationship,
                subject_type: MemorySubjectType::Person,
                content: format!("{from}→{to} 관계({axis}): {new} (이전 {old})"),
                keywords: vec![from.to_string(), to.to_string(), axis.to_string()],
                importance: 0.72,
            })
        }
        "variableChanged" => {
            let key = payload.get("key").and_then(Value::as_str)?.trim();
            if key.is_empty() {
                return None;
            }
            let new_val = payload.get("new")?;
            if payload.get("old") == Some(new_val) {
                return None;
            }
            let val_s = match new_val {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let dk_prefix = if key.starts_with("quest") { "quest" } else { "var" };
            let subject_type = if key.starts_with("quest") {
                MemorySubjectType::Event
            } else {
                MemorySubjectType::Unknown
            };
            Some(GameMemoryFact {
                dedupe_key: format!("{dk_prefix}:{key}"),
                node_type: MemoryType::Fact,
                subject_type,
                content: format!("게임 상태 '{key}' = {val_s}"),
                keywords: vec![key.to_string()],
                importance: 0.65,
            })
        }
        "sceneExited" => {
            let scene_id = payload.get("sceneId").and_then(Value::as_str)?.trim();
            if scene_id.is_empty() {
                return None;
            }
            Some(GameMemoryFact {
                dedupe_key: format!("scene:{scene_id}"),
                node_type: MemoryType::Event,
                subject_type: MemorySubjectType::Event,
                content: format!("게임 씬 '{scene_id}' 완료"),
                keywords: vec![scene_id.to_string()],
                importance: 0.68,
            })
        }
        "itemAdded" => {
            let item_id = payload.get("itemId").and_then(Value::as_str)?.trim();
            let qty = payload.get("quantity").and_then(Value::as_i64).unwrap_or(1);
            if item_id.is_empty() || qty <= 0 {
                return None;
            }
            Some(GameMemoryFact {
                dedupe_key: format!("item:{item_id}"),
                node_type: MemoryType::Fact,
                subject_type: MemorySubjectType::Item,
                content: format!("아이템 '{item_id}' 획득 (+{qty})"),
                keywords: vec![item_id.to_string()],
                importance: 0.55,
            })
        }
        "gameEnded" => {
            let ending_id = payload.get("endingId").and_then(Value::as_str)?.trim();
            if ending_id.is_empty() {
                return None;
            }
            Some(GameMemoryFact {
                dedupe_key: format!("ending:{ending_id}"),
                node_type: MemoryType::Event,
                subject_type: MemorySubjectType::Event,
                content: format!("엔딩 '{ending_id}' 도달"),
                keywords: vec![ending_id.to_string(), "엔딩".into()],
                importance: 0.9,
            })
        }
        _ => None,
    }
}

/// 게임 세션의 `game_journal`에서 커서 이후 이벤트를 읽어 LLM 없이 멱등 규칙 추출을 실행한다.
/// `character_id`는 호출 측(세션/프로젝트 매핑 캐릭터 ID)이 넘기고, `persona_id`는 세션 `player_id`를 우선 사용한다.
pub async fn sync_game_session_memories(db: &SqlitePool, session_id: &str, character_id: &str, fallback_persona_id: &str) -> Result<GameExtractReport> {
    let sess_row = sqlx::query("SELECT player_id, head_seq FROM game_player_sessions WHERE id = ?")
        .bind(session_id)
        .fetch_one(db)
        .await?;
    let player_id: Option<String> = sess_row.try_get("player_id")?;
    let head_seq: i64 = sess_row.try_get("head_seq")?;
    let persona_id = player_id.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| fallback_persona_id.to_string());

    let cursor_seq = repo::get_cursor(db, MemoryScope::Game, session_id).await?.map_or(0, |c| c.last_extracted_seq);

    let rows = sqlx::query(
        "SELECT seq, payload_json, game_time, created_at
         FROM game_journal
         WHERE session_id = ?1 AND kind = 'event' AND seq > ?2 AND seq <= ?3
         ORDER BY seq ASC",
    )
    .bind(session_id)
    .bind(cursor_seq)
    .bind(head_seq)
    .fetch_all(db)
    .await?;

    let mut report = GameExtractReport {
        cursor_seq,
        ..Default::default()
    };
    let mut max_seq = cursor_seq;

    for r in rows {
        let seq: i64 = r.try_get("seq")?;
        let raw_payload: Option<String> = r.try_get("payload_json")?;
        let game_time: i64 = r.try_get("game_time")?;
        max_seq = max_seq.max(seq);
        report.scanned_events += 1;

        let Some(raw) = raw_payload else { continue };
        let Ok(payload) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(fact) = extract_fact_from_event(&payload) else { continue };

        let content_hash = normalized_content_hash(&fact.content);
        let input = CreateNodeInput {
            character_id: character_id.to_string(),
            persona_id: persona_id.clone(),
            conversation_id: None,
            game_session_id: Some(session_id.to_string()),
            origin_scope: MemoryScope::Game,
            frame: MemoryFrame::Story,
            dedupe_key: Some(fact.dedupe_key),
            promotion: PromotionState::Local,
            node_type: fact.node_type,
            subject_type: fact.subject_type,
            content: fact.content,
            keywords: fact.keywords,
            source_refs: vec![SourceRef::GameJournal {
                session_id: session_id.to_string(),
                seq,
                content_hash,
            }],
            created_source_seq: Some(seq),
            importance: fact.importance,
            confidence_level: ConfidenceLevel::Explicit,
            valid_from_real: None,
            valid_until_real: None,
            valid_from_story: Some(format!("t={game_time}")),
            valid_until_story: None,
            expires_at_real: None,
            valid_from_seq: Some(seq),
            valid_until_seq: None,
            expires_at_seq: None,
            event_status: None,
            decay: 0.01,
            pinned: false,
            locked: false,
            origin: NodeOrigin::Auto,
        };

        match repo::upsert_dedupe_node(db, input).await? {
            DedupeUpsertOutcome::Created(_) => report.created += 1,
            DedupeUpsertOutcome::Updated(_) => report.updated += 1,
            DedupeUpsertOutcome::Reinforced(_) => report.reinforced += 1,
            DedupeUpsertOutcome::Proposed(_) => report.proposed += 1,
            DedupeUpsertOutcome::SkippedByUserDelete => report.skipped_user_delete += 1,
        }
    }

    if max_seq > cursor_seq {
        let _ = repo::advance_cursor(db, MemoryScope::Game, session_id, max_seq, None).await?;
    }
    report.cursor_seq = max_seq;
    Ok(report)
}

/// 게임 세이브 로드/되감기 롤백 처리:
/// 1. `timeline_epoch += 1` + `source_seq > rewind_seq` 리비전 `rolled_back = 1`
/// 2. 근거가 모두 `rewind_seq` 이후인 자동·비잠금·비핀 노드는 `TombstoneReason::GameRollback` (재진행 시 재생성 허용!)
/// 3. 잠금/핀/사용자 노드 또는 `rewind_seq` 이전 근거가 섞인 노드는 `source_stale = 1` 표시
pub async fn on_game_rollback(db: &SqlitePool, session_id: &str, rewind_seq: i64) -> Result<GameRollbackReport> {
    let rolled_back_revisions = sources::on_tail_rollback(db, MemoryScope::Game, session_id, rewind_seq).await?;
    let now = Utc::now().timestamp_millis();

    let rows = sqlx::query(
        "SELECT n.id, n.rev, n.origin, n.locked, n.pinned,
                MIN(s.source_seq) AS min_seq,
                MAX(s.source_seq) AS max_seq
         FROM memory_nodes n
         JOIN memory_node_sources s ON s.node_id = n.id
         WHERE n.game_session_id = ?1
           AND n.lifecycle = 'active'
           AND s.source_kind = 'game_journal'
           AND s.container_id = ?1
         GROUP BY n.id
         HAVING MAX(s.source_seq) > ?2",
    )
    .bind(session_id)
    .bind(rewind_seq)
    .fetch_all(db)
    .await?;

    let mut tombstoned_nodes = 0u32;
    let mut staled_nodes = 0u32;

    for r in rows {
        let id: String = r.try_get("id")?;
        let rev: i64 = r.try_get("rev")?;
        let origin: String = r.try_get("origin")?;
        let locked: i64 = r.try_get("locked")?;
        let pinned: i64 = r.try_get("pinned")?;
        let min_seq: i64 = r.try_get("min_seq")?;

        if min_seq > rewind_seq && origin == "auto" && locked == 0 && pinned == 0 {
            if repo::tombstone_node(db, &id, rev, TombstoneReason::GameRollback).await.is_ok() {
                tombstoned_nodes += 1;
                continue;
            }
        }

        sqlx::query("UPDATE memory_nodes SET source_stale = 1, updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(&id)
            .execute(db)
            .await?;
        staled_nodes += 1;
    }

    Ok(GameRollbackReport {
        rolled_back_revisions,
        tombstoned_nodes,
        staled_nodes,
    })
}

/// 게임 세션 분기(`game::session::fork_from`) 시 `to_seq` 시점까지의 게임 기억 노드를 새 세션으로 자립 복제한다.
pub async fn clone_game_session_for_fork(db: &SqlitePool, parent_session_id: &str, new_session_id: &str, to_seq: i64) -> Result<u32> {
    let now = Utc::now().timestamp_millis();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await?;

    let parent_ids: Vec<String> = sqlx::query_scalar("SELECT id FROM memory_nodes WHERE game_session_id = ?1 ORDER BY created_at ASC, id ASC")
        .bind(parent_session_id)
        .fetch_all(&mut *tx)
        .await?;

    if parent_ids.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }

    let mut id_map: HashMap<String, String> = HashMap::new();
    let mut to_clone: Vec<(MemoryNode, String)> = Vec::new();

    for old_id in parent_ids {
        let rev_after: Option<String> = sqlx::query_scalar(
            "SELECT after_json FROM memory_node_revisions
             WHERE node_id = ?1
               AND rolled_back = 0
               AND source_scope = 'game'
               AND source_container_id = ?2
               AND source_seq IS NOT NULL
               AND source_seq <= ?3
             ORDER BY timeline_epoch DESC, source_seq DESC, rev DESC
             LIMIT 1",
        )
        .bind(&old_id)
        .bind(parent_session_id)
        .bind(to_seq)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(after_json) = rev_after else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&after_json) else { continue };
        if v.get("lifecycle").and_then(Value::as_str) == Some("tombstoned") {
            continue;
        }
        let Some(orig) = repo::fetch_node_tx_pub(&mut tx, &old_id).await? else {
            continue;
        };
        let new_id = Uuid::new_v4().to_string();
        id_map.insert(old_id, new_id.clone());
        to_clone.push((orig, after_json));
    }

    let mut count = 0u32;
    for (orig, after_json) in &to_clone {
        let new_id = &id_map[&orig.id];
        let v: Value = serde_json::from_str(after_json).unwrap_or(Value::Null);
        let content = v.get("content").and_then(Value::as_str).unwrap_or(&orig.content).to_string();
        let lifecycle = v
            .get("lifecycle")
            .and_then(Value::as_str)
            .and_then(NodeLifecycle::parse)
            .unwrap_or(NodeLifecycle::Active);
        let mapped_sup = v.get("supersededBy").and_then(Value::as_str).and_then(|sid| id_map.get(sid).cloned());
        let (final_lc, final_sup) = match (lifecycle, mapped_sup) {
            (NodeLifecycle::Superseded, Some(s)) => (NodeLifecycle::Superseded, Some(s)),
            (NodeLifecycle::Superseded, None) => (NodeLifecycle::Active, None),
            (lc, _) => (lc, None),
        };
        let kw_json = serde_json::to_string(&orig.keywords).unwrap_or_else(|_| "[]".into());
        let created_seq = orig.created_source_seq.map(|s| s.min(to_seq)).or(Some(to_seq));
        let subject_type = v
            .get("subjectType")
            .or_else(|| v.get("subject_type"))
            .and_then(Value::as_str)
            .and_then(MemorySubjectType::parse)
            .unwrap_or(orig.subject_type);

        sqlx::query(
            "INSERT INTO memory_nodes (
               id, character_id, persona_id, conversation_id, game_session_id,
               origin_scope, frame, dedupe_key,
               lifecycle, superseded_by, promotion, source_stale,
               node_type, subject_type, content, keywords_json, created_source_seq,
               importance, confidence_level, confidence, reinforce_count,
               valid_from_real, valid_until_real, valid_from_story, valid_until_story, expires_at_real, decay,
               pinned, locked, origin, rev, prev_content,
               created_at, updated_at, last_recalled_at, recall_count, canvas_x, canvas_y, origin_node_id,
               event_status, valid_from_seq, valid_until_seq, expires_at_seq
             ) VALUES (
               ?, ?, ?, NULL, ?,
               'game', ?, ?,
               ?, ?, 'local', 0,
               ?, ?, ?, ?, ?,
               ?, ?, ?, 0,
               ?, ?, ?, ?, ?, ?,
               ?, ?, ?, 0, NULL,
               ?, ?, NULL, 0, NULL, NULL, ?,
               ?, ?, ?, ?
             )",
        )
        .bind(new_id)
        .bind(&orig.character_id)
        .bind(&orig.persona_id)
        .bind(new_session_id)
        .bind(orig.frame.as_str())
        .bind(&orig.dedupe_key)
        .bind(final_lc.as_str())
        .bind(&final_sup)
        .bind(orig.node_type.as_str())
        .bind(subject_type.as_str())
        .bind(&content)
        .bind(&kw_json)
        .bind(created_seq)
        .bind(orig.importance)
        .bind(orig.confidence_level.as_str())
        .bind(orig.confidence)
        .bind(orig.valid_from_real)
        .bind(orig.valid_until_real)
        .bind(&orig.valid_from_story)
        .bind(&orig.valid_until_story)
        .bind(orig.expires_at_real)
        .bind(orig.decay)
        .bind(i64::from(orig.pinned))
        .bind(i64::from(orig.locked))
        .bind(orig.origin.as_str())
        .bind(now)
        .bind(now)
        .bind(&orig.id)
        .bind(orig.event_status.map(super::EventStatus::as_str))
        .bind(orig.valid_from_seq.map(|s| s.min(to_seq)))
        .bind(orig.valid_until_seq.filter(|s| *s <= to_seq))
        .bind(orig.expires_at_seq)
        .execute(&mut *tx)
        .await?;

        // game_journal 출처(source_seq <= to_seq) 재매핑
        let src_rows = sqlx::query(
            "SELECT source_seq, content_hash
             FROM memory_node_sources
             WHERE node_id = ?1 AND source_kind = 'game_journal' AND container_id = ?2 AND source_seq IS NOT NULL AND source_seq <= ?3",
        )
        .bind(&orig.id)
        .bind(parent_session_id)
        .bind(to_seq)
        .fetch_all(&mut *tx)
        .await?;
        let mut cloned_refs = Vec::new();
        for sr in src_rows {
            let seq: i64 = sr.try_get("source_seq")?;
            let ch: String = sr.try_get("content_hash")?;
            sqlx::query(
                "INSERT OR IGNORE INTO memory_node_sources
                 (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, meta_json, created_at, updated_at)
                 VALUES (?, ?, 'game_journal', ?, '', ?, ?, '{}', ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(new_id)
            .bind(new_session_id)
            .bind(seq)
            .bind(&ch)
            .bind(now)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            cloned_refs.push(SourceRef::GameJournal {
                session_id: new_session_id.to_string(),
                seq,
                content_hash: ch,
            });
        }

        let mut cloned_node = orig.clone();
        cloned_node.id = new_id.clone();
        cloned_node.game_session_id = Some(new_session_id.to_string());
        cloned_node.lifecycle = final_lc;
        cloned_node.superseded_by = final_sup;
        cloned_node.promotion = PromotionState::Local;
        cloned_node.subject_type = subject_type;
        cloned_node.content = content.clone();
        cloned_node.source_refs = cloned_refs;
        cloned_node.created_source_seq = created_seq;
        cloned_node.rev = 0;
        cloned_node.origin_node_id = Some(orig.id.clone());

        let cloned_after = node_snapshot_json(&cloned_node);
        sqlx::query(
            "INSERT INTO memory_node_revisions (
               id, node_id, rev, event_kind, actor,
               source_scope, source_container_id, timeline_epoch, rolled_back, source_seq,
               before_json, after_json, reason, created_at, updated_at
             ) VALUES (?, ?, 0, ?, ?, 'game', ?, 0, 0, ?, NULL, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(new_id)
        .bind(RevisionEventKind::ClonedForBranch.as_str())
        .bind(RevisionActor::System.as_str())
        .bind(new_session_id)
        .bind(to_seq)
        .bind(&cloned_after)
        .bind(format!("game_fork:{parent_session_id}@{to_seq}"))
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        if final_lc == NodeLifecycle::Active {
            let hash = normalized_content_hash(&content);
            sqlx::query(
                "INSERT INTO memory_vector_outbox (node_id, op, content_hash, status, attempts, last_error, created_at, updated_at)
                 VALUES (?, ?, ?, 'pending', 0, NULL, ?, ?)",
            )
            .bind(new_id)
            .bind(OutboxOp::Upsert.as_str())
            .bind(&hash)
            .bind(now)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        count += 1;
    }

    // 게임 커서 복사: last_extracted_seq = min(parent_cursor, to_seq), last_extracted_id = NULL
    let parent_cur: Option<i64> = sqlx::query_scalar("SELECT last_extracted_seq FROM memory_extract_cursors WHERE scope = 'game' AND owner_key = ?1")
        .bind(parent_session_id)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(pseq) = parent_cur {
        sqlx::query(
            "INSERT INTO memory_extract_cursors (scope, owner_key, timeline_epoch, last_extracted_seq, last_extracted_id, last_extracted_at, updated_at)
             VALUES ('game', ?, 0, ?, NULL, ?, ?)
             ON CONFLICT(scope, owner_key) DO UPDATE SET
               timeline_epoch = 0,
               last_extracted_seq = excluded.last_extracted_seq,
               last_extracted_id = NULL,
               last_extracted_at = excluded.last_extracted_at,
               updated_at = excluded.updated_at",
        )
        .bind(new_session_id)
        .bind(pseq.min(to_seq))
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(count)
}
