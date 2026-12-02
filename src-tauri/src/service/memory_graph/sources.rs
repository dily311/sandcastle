//! 원본 메시지 편집·스와이프 전환·삭제 시 기억 그래프 노드 동기화 (5-P-2, ADR-042).
//!
//! - 원본 편집/스와이프 전환: `memory_node_sources` 해시 비교 후 달라진 노드에 `source_stale = 1` 표시 (자동 LLM 재호출 없음).
//! - 원본 삭제: 기본은 `source_stale = 1` 표시만 남기고, 사용자가 `auto_delete_on_source_delete`를 명시적으로 켠 경우에만
//!   유일 근거 + `origin = 'auto'` + `!locked && !pinned` + `lifecycle = 'active'` 노드를 `tombstoned(source_deleted_auto)`로 전이한다.

use chrono::Utc;
use sqlx::{Row, SqlitePool};

use crate::error::Result;

use super::{normalized_content_hash, repo, TombstoneReason};

/// 원본 메시지 수정/스와이프 전환 후 호출: 참조하는 노드 중 내용 해시가 달라진 노드에 `source_stale = 1` 표시.
pub async fn on_message_edited(db: &SqlitePool, conversation_id: &str, message_id: &str, new_content: &str) -> Result<u64> {
    let new_hash = normalized_content_hash(new_content);
    let now = Utc::now().timestamp_millis();
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET source_stale = 1, updated_at = ?1
         WHERE id IN (
           SELECT node_id FROM memory_node_sources
           WHERE source_kind = 'message'
             AND container_id = ?2
             AND source_id = ?3
             AND content_hash != ?4
         )",
    )
    .bind(now)
    .bind(conversation_id)
    .bind(message_id)
    .bind(&new_hash)
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

/// 원본 메시지 삭제 후 호출:
/// - 항상 참조 노드에 `source_stale = 1` 표시.
/// - `auto_delete_enabled == true`일 때만 유일 근거·자동 추출·비잠금·비핀 활성 노드를 `tombstoned(source_deleted_auto)`로 전이.
pub async fn on_message_deleted(db: &SqlitePool, conversation_id: &str, message_id: &str, auto_delete_enabled: bool) -> Result<(u64, u64)> {
    let now = Utc::now().timestamp_millis();
    let rows = sqlx::query(
        "SELECT DISTINCT n.id, n.rev, n.origin, n.locked, n.pinned, n.lifecycle,
                (SELECT COUNT(*) FROM memory_node_sources s2 WHERE s2.node_id = n.id) AS total_sources
         FROM memory_nodes n
         JOIN memory_node_sources s ON s.node_id = n.id
         WHERE s.source_kind = 'message'
           AND s.container_id = ?1
           AND s.source_id = ?2",
    )
    .bind(conversation_id)
    .bind(message_id)
    .fetch_all(db)
    .await?;

    if rows.is_empty() {
        return Ok((0, 0));
    }

    let mut staled = 0u64;
    let mut deleted = 0u64;

    for r in rows {
        let node_id: String = r.try_get("id")?;
        let rev: i64 = r.try_get("rev")?;
        let origin: String = r.try_get("origin")?;
        let locked: i64 = r.try_get("locked")?;
        let pinned: i64 = r.try_get("pinned")?;
        let lifecycle: String = r.try_get("lifecycle")?;
        let total_sources: i64 = r.try_get("total_sources")?;

        sqlx::query("UPDATE memory_nodes SET source_stale = 1, updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(&node_id)
            .execute(db)
            .await?;
        staled += 1;

        if auto_delete_enabled && total_sources <= 1 && origin == "auto" && locked == 0 && pinned == 0 && lifecycle == "active" {
            if repo::tombstone_node(db, &node_id, rev, TombstoneReason::SourceDeletedAuto).await.is_ok() {
                deleted += 1;
            }
        }
    }

    Ok((staled, deleted))
}

/// 대화 꼬리 메시지 삭제(또는 게임 세션 롤백)로 `seq` 재사용 가능성이 생겼을 때 호출 (5-P-4, ADR-042):
/// - `memory_extract_cursors.timeline_epoch += 1` (중간 메시지 삭제에서는 호출하지 않는다!)
/// - `last_extracted_seq`가 `new_max_seq`보다 크면 `new_max_seq`로 내리고 `last_extracted_id = NULL` 초기화.
/// - `memory_node_revisions`에서 `source_container_id = container_id AND source_seq > new_max_seq`인 이력을 `rolled_back = 1` 표시.
pub async fn on_tail_rollback(db: &SqlitePool, scope: super::MemoryScope, container_id: &str, new_max_seq: i64) -> Result<u64> {
    let now = Utc::now().timestamp_millis();
    let clamped = new_max_seq.max(0);
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;

    // 커서가 있으면 epoch + 1, 없으면 epoch = 1로 생성
    sqlx::query(
        "INSERT INTO memory_extract_cursors (scope, owner_key, timeline_epoch, last_extracted_seq, last_extracted_id, last_extracted_at, updated_at)
         VALUES (?1, ?2, 1, 0, NULL, ?3, ?3)
         ON CONFLICT(scope, owner_key) DO UPDATE SET
           timeline_epoch = memory_extract_cursors.timeline_epoch + 1,
           last_extracted_seq = CASE WHEN memory_extract_cursors.last_extracted_seq > ?4 THEN ?4 ELSE memory_extract_cursors.last_extracted_seq END,
           last_extracted_id = CASE WHEN memory_extract_cursors.last_extracted_seq > ?4 THEN NULL ELSE memory_extract_cursors.last_extracted_id END,
           updated_at = ?3",
    )
    .bind(scope.as_str())
    .bind(container_id)
    .bind(now)
    .bind(clamped)
    .execute(&mut *tx)
    .await?;

    let r = sqlx::query(
        "UPDATE memory_node_revisions
         SET rolled_back = 1, updated_at = ?1
         WHERE source_scope = ?2
           AND source_container_id = ?3
           AND source_seq IS NOT NULL
           AND source_seq > ?4
           AND rolled_back = 0",
    )
    .bind(now)
    .bind(scope.as_str())
    .bind(container_id)
    .bind(clamped)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(r.rows_affected())
}
