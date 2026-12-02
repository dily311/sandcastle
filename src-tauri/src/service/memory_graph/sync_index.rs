//! 크로스-DB(`app.db` ↔ `memory.db`) 비동기 동기화 Outbox 처리, 배치 임베딩 워커 및 전체 인덱스 재구축 (5-P-4, 5-P-7, ADR-042).
//!
//! - `app.db`와 `memory.db`는 서로 다른 SQLite 파일이므로 단일 트랜잭션으로 원자성을 묶을 수 없다.
//! - `app.db` 쓰기 트랜잭션 안에서 `memory_vector_outbox`에 작업을 원자적으로 적재하고,
//!   1) 무비용 메타데이터 연산(`delete` · `mark_tombstone` · `mark_node`)은 쓰기 직후 best-effort 즉시 반영,
//!   2) `upsert` 항목은 먼저 `memory.db.vectors(model_key, 'doc', text_hash)` 캐시 히트를 무료 연결한 뒤,
//!      캐시 미스만 배치 임베딩(`ai.embed`)해 `node_vectors`에 저장한다.
//! - 추출 중 이미 계산한 후보 벡터는 `save_precomputed_node_vector`로 즉시 저장해 이중 API 호출을 제거한다.
//! - `memory.db`는 파생 검색 인덱스이므로 언제든 `reset_and_enqueue_full_rebuild`로 `app.db`에서 완전 재구축할 수 있다.

use std::collections::HashMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use tokio_util::sync::CancellationToken;

use crate::{
    adapter::EmbedTask,
    error::Result,
    models::settings::MemorySetting,
    service::{
        ai::{AiService, EmbedInput},
        memory::{
            self,
            store::{self, normalize, MemoryStore, NodeVectorKind},
        },
    },
};

use super::{node_embed_hash, node_embed_text, OutboxEntry, OutboxIndexReport, OutboxOp};

/// 배치 임베딩 청크 크기
const EMBED_BATCH_SIZE: usize = 32;
/// Outbox 최대 재시도 횟수 (초과 시 다음 수동 재구축 전까지 보류)
const MAX_OUTBOX_ATTEMPTS: i64 = 5;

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

/// 추출 단계 등에서 이미 계산한 정규화 벡터를 `memory.db.node_vectors`에 즉시 저장하고 해당 노드의 대기 `upsert` Outbox를 완료 처리한다.
pub async fn save_precomputed_node_vector(
    db: &SqlitePool,
    store: &MemoryStore,
    node_id: &str,
    model_key: &str,
    text_hash: &str,
    vec: &[f32],
    is_tombstone: bool,
) -> Result<()> {
    let pool = store.pool().await?;
    let now = Utc::now().timestamp_millis();
    let kind = if is_tombstone { NodeVectorKind::Tombstone } else { NodeVectorKind::Node };
    store::upsert_node_vector(&pool, node_id, model_key, text_hash, vec, kind, now).await?;
    sqlx::query("DELETE FROM memory_vector_outbox WHERE node_id = ? AND op = 'upsert'")
        .bind(node_id)
        .execute(db)
        .await?;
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

/// Outbox 전체 드레이너 (`5-P-7`):
/// 1) 무비용 메타데이터 Outbox 즉시 반영
/// 2) `upsert` 항목 중 `vectors(model_key, 'doc', text_hash)` 캐시에 이미 있는 것은 무료 연결
/// 3) 캐시 미스만 배치 임베딩(`ai.embed`, 청크 32)해 `node_vectors`에 저장
pub async fn index_pending_outbox(
    db: &SqlitePool,
    store: &MemoryStore,
    ai: &AiService,
    mem_cfg: &MemorySetting,
    cancel: &CancellationToken,
) -> Result<OutboxIndexReport> {
    let mut report = OutboxIndexReport::default();
    let meta = flush_metadata_outbox(db, store).await?;
    report.metadata_processed = meta.processed;
    report.failed += meta.failed;

    if meta.deferred_upserts == 0 {
        return Ok(report);
    }
    let Ok(profile_id) = memory::check_config(mem_cfg) else {
        return Ok(report);
    };
    let Ok(profile) = ai.load_profile(&profile_id).await else {
        return Ok(report);
    };
    let model_key = memory::model_key(&profile, mem_cfg);
    let pool = store.pool().await?;

    let entries: Vec<OutboxEntry> = list_outbox(db, 500)
        .await?
        .into_iter()
        .filter(|e| e.op == OutboxOp::Upsert && e.attempts < MAX_OUTBOX_ATTEMPTS)
        .collect();
    if entries.is_empty() {
        return Ok(report);
    }

    struct PendingItem {
        entry_id: i64,
        node_id: String,
        embed_text: String,
        text_hash: String,
        kind: NodeVectorKind,
    }

    let mut to_embed: Vec<PendingItem> = Vec::new();
    let now = Utc::now().timestamp_millis();

    for entry in entries {
        if cancel.is_cancelled() {
            break;
        }
        let row = sqlx::query("SELECT lifecycle, content, keywords_json FROM memory_nodes WHERE id = ?")
            .bind(&entry.node_id)
            .fetch_optional(db)
            .await?;
        let Some(r) = row else {
            let _ = store::delete_node_vector(&pool, &entry.node_id).await;
            complete_outbox_entry(db, entry.id).await?;
            report.skipped_deleted += 1;
            continue;
        };
        let lifecycle: String = r.try_get("lifecycle")?;
        if lifecycle == "superseded" {
            let _ = store::delete_node_vector(&pool, &entry.node_id).await;
            complete_outbox_entry(db, entry.id).await?;
            report.skipped_deleted += 1;
            continue;
        }
        let kind = if lifecycle == "tombstoned" {
            NodeVectorKind::Tombstone
        } else {
            NodeVectorKind::Node
        };
        let content: String = r.try_get("content")?;
        let kw_raw: String = r.try_get("keywords_json")?;
        let keywords: Vec<String> = serde_json::from_str(&kw_raw).unwrap_or_default();
        let embed_text = node_embed_text(&content, &keywords);
        let text_hash = node_embed_hash(&content, &keywords);

        // 캐시 히트 확인 (이미 동일 (model_key, 'doc', text_hash) 벡터가 있으면 API 호출 없이 무료 연결)
        let cached: Option<i64> = sqlx::query_scalar("SELECT dim FROM vectors WHERE model_key = ?1 AND role = 'doc' AND text_hash = ?2")
            .bind(&model_key)
            .bind(&text_hash)
            .fetch_optional(&pool)
            .await?;
        if cached.is_some() {
            sqlx::query(
                "INSERT INTO node_vectors (node_id, model_key, text_hash, kind, updated_at)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(node_id, model_key) DO UPDATE SET
                   text_hash = excluded.text_hash,
                   kind = excluded.kind,
                   updated_at = excluded.updated_at",
            )
            .bind(&entry.node_id)
            .bind(&model_key)
            .bind(&text_hash)
            .bind(kind.as_str())
            .bind(now)
            .execute(&pool)
            .await?;
            complete_outbox_entry(db, entry.id).await?;
            report.cache_hits += 1;
            continue;
        }

        to_embed.push(PendingItem {
            entry_id: entry.id,
            node_id: entry.node_id,
            embed_text,
            text_hash,
            kind,
        });
    }

    // 중복 text_hash는 한 번만 임베딩하도록 청크별로 묶어 처리
    for chunk in to_embed.chunks(EMBED_BATCH_SIZE) {
        if cancel.is_cancelled() {
            break;
        }
        let mut unique_texts: Vec<(String, String)> = Vec::new();
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for item in chunk {
            if !seen.contains_key(item.text_hash.as_str()) {
                let idx = unique_texts.len();
                seen.insert(item.text_hash.as_str(), idx);
                let prefixed = if mem_cfg.doc_prefix.is_empty() {
                    item.embed_text.clone()
                } else {
                    format!("{}{}", mem_cfg.doc_prefix, item.embed_text)
                };
                unique_texts.push((item.text_hash.clone(), prefixed));
            }
        }

        let inputs: Vec<String> = unique_texts.iter().map(|(_, t)| t.clone()).collect();
        match ai
            .embed(
                EmbedInput {
                    profile_id: profile_id.clone(),
                    model: mem_cfg.model.clone(),
                    inputs,
                    task: EmbedTask::Document,
                    dimensions: mem_cfg.dimensions,
                },
                cancel,
            )
            .await
        {
            Ok(out) => {
                let mut hash_to_vec: HashMap<String, Vec<f32>> = HashMap::new();
                for ((hash, _), mut vec) in unique_texts.into_iter().zip(out.vectors) {
                    if normalize(&mut vec) {
                        hash_to_vec.insert(hash, vec);
                    }
                }
                let ts = Utc::now().timestamp_millis();
                for item in chunk {
                    if let Some(vec) = hash_to_vec.get(&item.text_hash) {
                        match store::upsert_node_vector(&pool, &item.node_id, &model_key, &item.text_hash, vec, item.kind, ts).await {
                            Ok(()) => {
                                complete_outbox_entry(db, item.entry_id).await?;
                                report.embedded += 1;
                            }
                            Err(e) => {
                                let _ = mark_outbox_failed(db, item.entry_id, &e.to_string()).await;
                                report.failed += 1;
                            }
                        }
                    } else {
                        let _ = mark_outbox_failed(db, item.entry_id, "임베딩 응답 벡터가 비어 있거나 정규화 실패").await;
                        report.failed += 1;
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                for item in chunk {
                    let _ = mark_outbox_failed(db, item.entry_id, &msg).await;
                    report.failed += 1;
                }
                break;
            }
        }
    }

    Ok(report)
}

/// `memory.db`의 `node_vectors`를 비우고(기존 ADR-015 `chunks`는 보존!), `app.db`의 모든 `active`/`tombstoned` 노드를
/// `upsert` Outbox에 재적재해 언제든 파생 검색 인덱스를 완전 재구축할 수 있게 한다.
pub async fn reset_and_enqueue_full_rebuild(db: &SqlitePool, store: &MemoryStore) -> Result<u64> {
    if let Some(pool) = store.pool_if_exists().await? {
        sqlx::query("DELETE FROM node_vectors").execute(&pool).await?;
        let _ = crate::service::memory::purge(store, db, None, false).await;
    }

    let now = Utc::now().timestamp_millis();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM memory_vector_outbox").execute(&mut *tx).await?;

    let rows = sqlx::query("SELECT id, content, keywords_json FROM memory_nodes WHERE lifecycle IN ('active', 'tombstoned')")
        .fetch_all(&mut *tx)
        .await?;

    let mut count = 0u64;
    for r in rows {
        let id: String = r.try_get("id")?;
        let content: String = r.try_get("content")?;
        let kw_raw: String = r.try_get("keywords_json")?;
        let keywords: Vec<String> = serde_json::from_str(&kw_raw).unwrap_or_default();
        let hash = node_embed_hash(&content, &keywords);
        // node_vectors가 방금 비워졌으므로 active와 tombstoned 모두 Upsert로 재적재한다 (워커가 lifecycle로 kind 판별)
        sqlx::query(
            "INSERT INTO memory_vector_outbox (node_id, op, content_hash, status, attempts, last_error, created_at, updated_at)
             VALUES (?, 'upsert', ?, 'pending', 0, NULL, ?, ?)",
        )
        .bind(&id)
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
