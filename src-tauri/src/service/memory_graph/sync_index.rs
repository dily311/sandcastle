//! 크로스-DB(`app.db` ↔ `memory.db`) 비동기 동기화 Outbox 처리 및 전체 인덱스 재구축 (5-P-4, ADR-042).
//!
//! - `app.db`와 `memory.db`는 서로 다른 SQLite 파일이므로 단일 트랜잭션으로 원자성을 묶을 수 없다.
//! - 대신 `app.db`의 쓰기 트랜잭션 안에서 `memory_vector_outbox`에 작업을 원자적으로 적재하고,
//!   별도 동기화 단계에서 `memory.db`에 반영한다. 실패 시 `status = 'failed'`, `attempts += 1`로 남겨 재시도한다.
//! - `memory.db`는 파생 검색 인덱스이므로 언제든 `reset_and_enqueue_full_rebuild`로 `app.db`에서 완전 재구축할 수 있다.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::{error::Result, service::memory::store::MemoryStore};

use super::{normalized_content_hash, OutboxEntry, OutboxOp};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OutboxFlushReport {
    pub processed: u32,
    pub deferred_upserts: u32,
    pub failed: u32,
}

/// 현재 대기/실패 상태의 Outbox 항목 목록 조회
pub async fn list_outbox(db: &SqlitePool, limit: i64) -> Result<Vec<OutboxEntry>> {
    let rows = sqlx::query(
        "SELECT id, node_id, op, content_hash, status, attempts, last_error, created_at, updated_at
         FROM memory_vector_outbox
         ORDER BY id ASC
         LIMIT ?",
    )
    .bind(limit.max(1))
    .fetch_all(db)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let op_s: String = r.try_get("op")?;
        let Some(op) = OutboxOp::parse(&op_s) else { continue };
        out.push(OutboxEntry {
            id: r.try_get("id")?,
            node_id: r.try_get("node_id")?,
            op,
            content_hash: r.try_get("content_hash")?,
            status: r.try_get("status")?,
            attempts: r.try_get("attempts")?,
            last_error: r.try_get("last_error")?,
            created_at: r.try_get("created_at")?,
            updated_at: r.try_get("updated_at")?,
        });
    }
    Ok(out)
}

/// Outbox 항목 실패 기록 (재시도 가능 상태로 유지)
pub async fn mark_outbox_failed(db: &SqlitePool, entry_id: i64, error: &str) -> Result<()> {
    let now = Utc::now().timestamp_millis();
    sqlx::query(
        "UPDATE memory_vector_outbox
         SET status = 'failed', attempts = attempts + 1, last_error = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(error)
    .bind(now)
    .bind(entry_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Outbox 항목 완료 처리 (큐에서 제거)
pub async fn complete_outbox_entry(db: &SqlitePool, entry_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM memory_vector_outbox WHERE id = ?").bind(entry_id).execute(db).await?;
    Ok(())
}

/// 임베딩 API 호출 없이 즉시 처리 가능한 메타데이터 Outbox(`delete` · `mark_tombstone` · `mark_node`)를 `memory.db`에 반영한다.
/// `upsert` 항목은 임베딩 워커가 처리하도록 남겨 두고 카운트만 반환한다.
pub async fn flush_metadata_outbox(db: &SqlitePool, store: &MemoryStore) -> Result<OutboxFlushReport> {
    let entries = list_outbox(db, 500).await?;
    let mut report = OutboxFlushReport::default();
    if entries.is_empty() {
        return Ok(report);
    }

    let pool_opt = match store.pool_if_exists().await {
        Ok(p) => p,
        Err(e) => {
            for entry in &entries {
                if entry.op != OutboxOp::Upsert {
                    let _ = mark_outbox_failed(db, entry.id, &e.to_string()).await;
                    report.failed += 1;
                } else {
                    report.deferred_upserts += 1;
                }
            }
            return Ok(report);
        }
    };

    for entry in entries {
        match entry.op {
            OutboxOp::Upsert => {
                report.deferred_upserts += 1;
            }
            OutboxOp::Delete => {
                let Some(pool) = pool_opt.as_ref() else {
                    complete_outbox_entry(db, entry.id).await?;
                    report.processed += 1;
                    continue;
                };
                match sqlx::query("DELETE FROM node_vectors WHERE node_id = ?")
                    .bind(&entry.node_id)
                    .execute(pool)
                    .await
                {
                    Ok(_) => {
                        complete_outbox_entry(db, entry.id).await?;
                        report.processed += 1;
                    }
                    Err(e) => {
                        let _ = mark_outbox_failed(db, entry.id, &e.to_string()).await;
                        report.failed += 1;
                    }
                }
            }
            OutboxOp::MarkTombstone => {
                let Some(pool) = pool_opt.as_ref() else {
                    complete_outbox_entry(db, entry.id).await?;
                    report.processed += 1;
                    continue;
                };
                match sqlx::query("UPDATE node_vectors SET kind = 'tombstone' WHERE node_id = ?")
                    .bind(&entry.node_id)
                    .execute(pool)
                    .await
                {
                    Ok(_) => {
                        complete_outbox_entry(db, entry.id).await?;
                        report.processed += 1;
                    }
                    Err(e) => {
                        let _ = mark_outbox_failed(db, entry.id, &e.to_string()).await;
                        report.failed += 1;
                    }
                }
            }
            OutboxOp::MarkNode => {
                let Some(pool) = pool_opt.as_ref() else {
                    complete_outbox_entry(db, entry.id).await?;
                    report.processed += 1;
                    continue;
                };
                match sqlx::query("UPDATE node_vectors SET kind = 'node' WHERE node_id = ?")
                    .bind(&entry.node_id)
                    .execute(pool)
                    .await
                {
                    Ok(_) => {
                        complete_outbox_entry(db, entry.id).await?;
                        report.processed += 1;
                    }
                    Err(e) => {
                        let _ = mark_outbox_failed(db, entry.id, &e.to_string()).await;
                        report.failed += 1;
                    }
                }
            }
        }
    }

    Ok(report)
}

/// `memory.db`의 `node_vectors`를 비우고(기존 ADR-015 `chunks`는 보존!), `app.db`의 모든 `active`/`tombstoned` 노드를
/// Outbox에 재적재해 언제든 파생 검색 인덱스를 완전 재구축할 수 있게 한다.
pub async fn reset_and_enqueue_full_rebuild(db: &SqlitePool, store: &MemoryStore) -> Result<u64> {
    if let Some(pool) = store.pool_if_exists().await? {
        sqlx::query("DELETE FROM node_vectors").execute(&pool).await?;
        let _ = crate::service::memory::purge(store, db, None, false).await;
    }

    let now = Utc::now().timestamp_millis();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM memory_vector_outbox").execute(&mut *tx).await?;

    let rows = sqlx::query("SELECT id, lifecycle, content FROM memory_nodes WHERE lifecycle IN ('active', 'tombstoned')")
        .fetch_all(&mut *tx)
        .await?;

    let mut count = 0u64;
    for r in rows {
        let id: String = r.try_get("id")?;
        let lifecycle: String = r.try_get("lifecycle")?;
        let content: String = r.try_get("content")?;
        let hash = normalized_content_hash(&content);
        let op = if lifecycle == "tombstoned" {
            OutboxOp::MarkTombstone
        } else {
            OutboxOp::Upsert
        };
        sqlx::query(
            "INSERT INTO memory_vector_outbox (node_id, op, content_hash, status, attempts, last_error, created_at, updated_at)
             VALUES (?, ?, ?, 'pending', 0, NULL, ?, ?)",
        )
        .bind(&id)
        .bind(op.as_str())
        .bind(&hash)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}
