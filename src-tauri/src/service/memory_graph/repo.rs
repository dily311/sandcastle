//! 기억 그래프 SQLite 저장소 CRUD 및 원자적 CAS 트랜잭션 (5-P-1, ADR-042).
//!
//! - 모든 의미적 변경은 `BEGIN IMMEDIATE` 트랜잭션 안에서 단일
//!   `UPDATE memory_nodes SET ..., rev = rev + 1 WHERE id = ?1 AND rev = ?2` (`rows_affected() == 1`)로 CAS를 수행한다.
//! - `reinforce_node`는 `rev`를 올리지 않으므로 잠긴 노드의 대기 중인 `memory_proposals.target_rev` CAS를 깨지 않는다.
//! - `filter_verified_active_nodes`는 `memory.db` 후보를 반환하기 직전 `app.db`에서 `lifecycle = 'active'`를 최종 확인한다.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

use crate::error::{AppError, ErrorCode, Result};

use super::EventStatus;
use super::{
    node_embed_hash, normalized_content_hash, state,
    static_block::{self, StaticMemoryChangeReason},
    ConfidenceLevel, EdgeKind, ExtractCursor, MemoryEdge, MemoryFrame, MemoryNode, MemoryNodeRevision, MemoryProposal, MemoryScope, MemorySubjectType,
    MemoryTombstone, MemoryType, NodeLifecycle, NodeOrigin, OutboxOp, PromotionState, ProposalKind, ProposalStatus, RestoreConflictPolicy, RevisionActor,
    RevisionEventKind, SourceRef, TombstoneReason,
};

async fn notify_static_if_relevant(db: &SqlitePool, node: &MemoryNode, was_static: bool, reason: StaticMemoryChangeReason) {
    let is_shared =
        node.promotion == PromotionState::Shared || matches!(reason, StaticMemoryChangeReason::SharedPromoted | StaticMemoryChangeReason::SharedDemoted);
    let is_pinned = node.pinned || reason == StaticMemoryChangeReason::PinnedChanged;
    if is_shared {
        static_block::invalidate_conversation_and_partner(db, node.conversation_id.as_deref(), reason).await;
    } else if is_pinned || was_static {
        static_block::invalidate_conversation(node.conversation_id.as_deref(), reason);
    }
}

fn validate_validity_window(valid_from_real: Option<i64>, valid_until_real: Option<i64>) -> Result<()> {
    if let (Some(from), Some(until)) = (valid_from_real, valid_until_real) {
        if until < from {
            return Err(AppError::validation(
                "사실 유효 종료 시각(valid_until_real)은 시작 시각(valid_from_real)보다 빠를 수 없음",
                None,
            ));
        }
    }
    Ok(())
}

fn validate_seq_window(from: Option<i64>, until: Option<i64>) -> Result<()> {
    if let (Some(f), Some(u)) = (from, until) {
        if u < f {
            return Err(AppError::validation(
                "끝난 턴(valid_until_seq)은 시작 턴(valid_from_seq)보다 앞설 수 없음",
                None,
            ));
        }
    }
    Ok(())
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

#[derive(Debug, Clone)]
pub struct CreateNodeInput {
    pub character_id: String,
    pub persona_id: String,
    pub conversation_id: Option<String>,
    pub game_session_id: Option<String>,
    pub origin_scope: MemoryScope,
    pub frame: MemoryFrame,
    pub dedupe_key: Option<String>,
    pub promotion: PromotionState,
    pub node_type: MemoryType,
    pub subject_type: MemorySubjectType,
    pub content: String,
    pub keywords: Vec<String>,
    pub source_refs: Vec<SourceRef>,
    pub created_source_seq: Option<i64>,
    pub importance: f64,
    pub confidence_level: ConfidenceLevel,
    pub valid_from_real: Option<i64>,
    pub valid_until_real: Option<i64>,
    pub valid_from_story: Option<String>,
    pub valid_until_story: Option<String>,
    pub expires_at_real: Option<i64>,
    /// 턴 기준 시작·끝·만료 (M75)
    pub valid_from_seq: Option<i64>,
    pub valid_until_seq: Option<i64>,
    pub expires_at_seq: Option<i64>,
    /// 진행 중·끝남 (M71)
    pub event_status: Option<EventStatus>,
    pub decay: f64,
    pub pinned: bool,
    pub locked: bool,
    pub origin: NodeOrigin,
}

#[derive(Debug, Clone, Default)]
pub struct ListNodesFilter {
    pub character_id: String,
    pub persona_id: Option<String>,
    pub conversation_id: Option<String>,
    pub game_session_id: Option<String>,
    pub lifecycle: Option<NodeLifecycle>,
    pub promotion: Option<PromotionState>,
    pub frame: Option<MemoryFrame>,
    pub subject_type: Option<MemorySubjectType>,
}

#[derive(Debug, Clone, Default)]
pub struct EditNodeInput {
    pub node_id: String,
    pub expected_rev: i64,
    pub content: String,
    pub node_type: Option<MemoryType>,
    pub subject_type: Option<MemorySubjectType>,
    pub keywords: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
    /// true일 때만 아래 4개 사실 유효 시간 필드를 갱신한다 (기록 시간 `created_at`/`updated_at`과 분리)
    pub update_validity: bool,
    pub valid_from_real: Option<i64>,
    pub valid_until_real: Option<i64>,
    pub valid_from_story: Option<String>,
    pub valid_until_story: Option<String>,
    /// `update_validity`일 때 함께 갱신 (M71)
    pub event_status: Option<EventStatus>,
    /// `update_validity`일 때 함께 갱신 (M75, 턴 기준)
    pub valid_from_seq: Option<i64>,
    pub valid_until_seq: Option<i64>,
    pub expires_at_seq: Option<i64>,
}

/// 같은 사건의 진행을 제자리에서 고친다 (M75): 자동 추출의 사건·약속 갱신.
/// 카드 id·시작 턴·근거·회상 통계를 그대로 두고 내용·상태·끝 턴을 바꾸며, 예전 내용은 변경 이력에 남는다
#[derive(Debug, Clone)]
pub struct ProgressNodeInput {
    pub node_id: String,
    pub expected_rev: i64,
    pub content: String,
    pub node_type: Option<MemoryType>,
    pub subject_type: Option<MemorySubjectType>,
    /// 비었으면 그대로
    pub keywords: Vec<String>,
    pub importance: Option<f64>,
    pub confidence_level: ConfidenceLevel,
    pub event_status: Option<EventStatus>,
    /// None이면 그대로 (시작 턴은 비어 있을 때만 채운다)
    pub valid_from_seq: Option<i64>,
    pub valid_until_seq: Option<i64>,
    pub expires_at_seq: Option<i64>,
    pub valid_from_story: Option<String>,
    pub valid_until_story: Option<String>,
    /// 덧붙일 근거 (기존 근거는 남긴다)
    pub source_refs: Vec<SourceRef>,
    /// 이번 갱신의 턴 (변경 이력 시간축)
    pub source_seq: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SupersedeInput {
    pub target_node_id: String,
    pub expected_rev: i64,
    pub edge_kind: ProposalKind,
    pub new_node: CreateNodeInput,
    pub valid_until_real: Option<i64>,
    pub valid_until_story: Option<String>,
    /// 옛 노드가 끝난 턴 (M75, 이야기 기억)
    pub valid_until_seq: Option<i64>,
    /// 자동 추출 경로면 `locked == true` 노드 직접 대체 금지
    pub by_user: bool,
}

#[derive(Debug, Clone)]
pub struct ProposeUpdateInput {
    pub target_node_id: String,
    pub kind: ProposalKind,
    pub proposed_content: String,
    pub proposed_subject_type: Option<MemorySubjectType>,
    pub proposed_keywords: Vec<String>,
    pub confidence_level: ConfidenceLevel,
    pub source_refs: Vec<SourceRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DedupeUpsertOutcome {
    Created(MemoryNode),
    Updated(MemoryNode),
    Reinforced(MemoryNode),
    Proposed(MemoryProposal),
    SkippedByUserDelete,
}

fn rev_conflict_err(node_id: &str, expected: i64, actual: Option<i64>) -> AppError {
    match actual {
        None => AppError::not_found(format!("기억 노드를 찾을 수 없음: {node_id}")),
        Some(actual_rev) => AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: format!("기억 노드가 그사이 변경되었습니다 (expected rev={expected}, actual rev={actual_rev})"),
            details: Some(serde_json::json!({
                "reason": "revision_conflict",
                "nodeId": node_id,
                "expectedRev": expected,
                "actualRev": actual_rev,
            })),
        },
    }
}

async fn load_sources(tx: &mut Transaction<'_, Sqlite>, node_id: &str) -> Result<Vec<SourceRef>> {
    let rows = sqlx::query(
        "SELECT source_kind, container_id, source_id, source_seq, content_hash
         FROM memory_node_sources
         WHERE node_id = ?
         ORDER BY created_at ASC, id ASC",
    )
    .bind(node_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let kind: String = r.try_get("source_kind")?;
        let container_id: String = r.try_get("container_id")?;
        let source_id: String = r.try_get("source_id")?;
        let source_seq: Option<i64> = r.try_get("source_seq")?;
        let content_hash: String = r.try_get("content_hash")?;
        if let Some(sr) = SourceRef::from_db_parts(&kind, container_id, source_id, source_seq, content_hash) {
            out.push(sr);
        }
    }
    Ok(out)
}

/// 여러 노드의 `memory_node_sources`를 1회 배치 쿼리(청크 400개)로 일괄 로드해 N+1 쿼리를 해소한다.
async fn load_sources_batch(tx: &mut Transaction<'_, Sqlite>, node_ids: &[String]) -> Result<HashMap<String, Vec<SourceRef>>> {
    let mut map: HashMap<String, Vec<SourceRef>> = HashMap::new();
    if node_ids.is_empty() {
        return Ok(map);
    }
    for chunk in node_ids.chunks(400) {
        let placeholders = std::iter::repeat_n("?", chunk.len()).collect::<Vec<_>>().join(", ");
        let sql = format!(
            "SELECT node_id, source_kind, container_id, source_id, source_seq, content_hash
             FROM memory_node_sources
             WHERE node_id IN ({placeholders})
             ORDER BY created_at ASC, id ASC"
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for id in chunk {
            q = q.bind(id);
        }
        let rows = q.fetch_all(&mut **tx).await?;
        for r in rows {
            let nid: String = r.try_get("node_id")?;
            let kind: String = r.try_get("source_kind")?;
            let container_id: String = r.try_get("container_id")?;
            let source_id: String = r.try_get("source_id")?;
            let source_seq: Option<i64> = r.try_get("source_seq")?;
            let content_hash: String = r.try_get("content_hash")?;
            if let Some(sr) = SourceRef::from_db_parts(&kind, container_id, source_id, source_seq, content_hash) {
                map.entry(nid).or_default().push(sr);
            }
        }
    }
    Ok(map)
}

async fn insert_sources(tx: &mut Transaction<'_, Sqlite>, node_id: &str, refs: &[SourceRef], now: i64) -> Result<()> {
    for sr in refs {
        let (kind, container_id, source_id, source_seq, content_hash) = sr.db_parts();
        sqlx::query(
            "INSERT OR IGNORE INTO memory_node_sources
             (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, meta_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, '{}', ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(node_id)
        .bind(kind)
        .bind(container_id)
        .bind(source_id)
        .bind(source_seq)
        .bind(content_hash)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

fn row_to_node(r: &sqlx::sqlite::SqliteRow, source_refs: Vec<SourceRef>) -> Result<MemoryNode> {
    let scope_s: String = r.try_get("origin_scope")?;
    let frame_s: String = r.try_get("frame")?;
    let lifecycle_s: String = r.try_get("lifecycle")?;
    let promo_s: String = r.try_get("promotion")?;
    let type_s: String = r.try_get("node_type")?;
    let subject_s: String = r.try_get("subject_type")?;
    let conf_s: String = r.try_get("confidence_level")?;
    let origin_s: String = r.try_get("origin")?;
    let kw_raw: String = r.try_get("keywords_json")?;
    let keywords: Vec<String> = serde_json::from_str(&kw_raw).unwrap_or_default();

    Ok(MemoryNode {
        id: r.try_get("id")?,
        character_id: r.try_get("character_id")?,
        persona_id: r.try_get("persona_id")?,
        conversation_id: r.try_get("conversation_id")?,
        game_session_id: r.try_get("game_session_id")?,
        origin_scope: MemoryScope::parse(&scope_s).ok_or_else(|| AppError::internal(format!("알 수 없는 scope: {scope_s}")))?,
        frame: MemoryFrame::parse(&frame_s).ok_or_else(|| AppError::internal(format!("알 수 없는 frame: {frame_s}")))?,
        dedupe_key: r.try_get("dedupe_key")?,
        lifecycle: NodeLifecycle::parse(&lifecycle_s).ok_or_else(|| AppError::internal(format!("알 수 없는 lifecycle: {lifecycle_s}")))?,
        superseded_by: r.try_get("superseded_by")?,
        promotion: PromotionState::parse(&promo_s).ok_or_else(|| AppError::internal(format!("알 수 없는 promotion: {promo_s}")))?,
        source_stale: r.try_get::<i64, _>("source_stale")? != 0,
        node_type: MemoryType::parse(&type_s).ok_or_else(|| AppError::internal(format!("알 수 없는 node_type: {type_s}")))?,
        subject_type: MemorySubjectType::parse(&subject_s).ok_or_else(|| AppError::internal(format!("알 수 없는 subject_type: {subject_s}")))?,
        content: r.try_get("content")?,
        keywords,
        source_refs,
        created_source_seq: r.try_get("created_source_seq")?,
        importance: r.try_get("importance")?,
        confidence_level: ConfidenceLevel::parse(&conf_s).ok_or_else(|| AppError::internal(format!("알 수 없는 confidence_level: {conf_s}")))?,
        confidence: r.try_get("confidence")?,
        reinforce_count: r.try_get("reinforce_count")?,
        valid_from_real: r.try_get("valid_from_real")?,
        valid_until_real: r.try_get("valid_until_real")?,
        valid_from_story: r.try_get("valid_from_story")?,
        valid_until_story: r.try_get("valid_until_story")?,
        expires_at_real: r.try_get("expires_at_real")?,
        valid_from_seq: r.try_get("valid_from_seq")?,
        valid_until_seq: r.try_get("valid_until_seq")?,
        expires_at_seq: r.try_get("expires_at_seq")?,
        event_status: r.try_get::<Option<String>, _>("event_status")?.as_deref().and_then(EventStatus::parse),
        decay: r.try_get("decay")?,
        pinned: r.try_get::<i64, _>("pinned")? != 0,
        locked: r.try_get::<i64, _>("locked")? != 0,
        origin: NodeOrigin::parse(&origin_s).ok_or_else(|| AppError::internal(format!("알 수 없는 origin: {origin_s}")))?,
        rev: r.try_get("rev")?,
        prev_content: r.try_get("prev_content")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        last_recalled_at: r.try_get("last_recalled_at")?,
        recall_count: r.try_get("recall_count")?,
        canvas_x: r.try_get("canvas_x")?,
        canvas_y: r.try_get("canvas_y")?,
        origin_node_id: r.try_get("origin_node_id")?,
    })
}

async fn fetch_node_tx(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<Option<MemoryNode>> {
    let row = sqlx::query("SELECT * FROM memory_nodes WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(r) = row else { return Ok(None) };
    let sources = load_sources(tx, id).await?;
    Ok(Some(row_to_node(&r, sources)?))
}

pub(crate) async fn fetch_node_tx_pub(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<Option<MemoryNode>> {
    fetch_node_tx(tx, id).await
}

/// 리비전 `before_json`/`after_json`용 정식 노드 스냅샷 직렬화 (`baseline_backfill` SQL과 동일한 camelCase 키 구조)
pub fn node_snapshot_json(n: &MemoryNode) -> String {
    serde_json::json!({
        "id": n.id,
        "characterId": n.character_id,
        "personaId": n.persona_id,
        "conversationId": n.conversation_id,
        "gameSessionId": n.game_session_id,
        "originScope": n.origin_scope.as_str(),
        "frame": n.frame.as_str(),
        "dedupeKey": n.dedupe_key,
        "lifecycle": n.lifecycle.as_str(),
        "supersededBy": n.superseded_by,
        "promotion": n.promotion.as_str(),
        "nodeType": n.node_type.as_str(),
        "subjectType": n.subject_type.as_str(),
        "content": n.content,
        "keywords": n.keywords,
        "createdSourceSeq": n.created_source_seq,
        "importance": n.importance,
        "confidenceLevel": n.confidence_level.as_str(),
        "confidence": n.confidence,
        "validFromReal": n.valid_from_real,
        "validUntilReal": n.valid_until_real,
        "validFromStory": n.valid_from_story,
        "validUntilStory": n.valid_until_story,
        "expiresAtReal": n.expires_at_real,
        "validFromSeq": n.valid_from_seq,
        "validUntilSeq": n.valid_until_seq,
        "expiresAtSeq": n.expires_at_seq,
        "eventStatus": n.event_status.map(EventStatus::as_str),
        "decay": n.decay,
        "pinned": n.pinned,
        "locked": n.locked,
        "origin": n.origin.as_str(),
        "rev": n.rev,
        "prevContent": n.prev_content,
    })
    .to_string()
}

/// 변경 이력 4컬럼 시간축 계산: 수동 편집/핀/잠금도 노드가 속한 대화/게임 세션의 현재 최신 `seq`와 `timeline_epoch`를 상속한다.
async fn resolve_time_axis_tx(
    tx: &mut Transaction<'_, Sqlite>,
    node: &MemoryNode,
    explicit_seq: Option<i64>,
) -> Result<(MemoryScope, String, i64, Option<i64>)> {
    match node.origin_scope {
        MemoryScope::Chat | MemoryScope::PhoneMsg => {
            let cid = node.conversation_id.clone().unwrap_or_default();
            let epoch: i64 = sqlx::query_scalar("SELECT timeline_epoch FROM memory_extract_cursors WHERE scope = ?1 AND owner_key = ?2")
                .bind(node.origin_scope.as_str())
                .bind(&cid)
                .fetch_optional(&mut **tx)
                .await?
                .unwrap_or(0);
            let seq = match explicit_seq {
                Some(s) => s.max(0),
                None => {
                    let max_msg_seq: Option<i64> = sqlx::query_scalar("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
                        .bind(&cid)
                        .fetch_optional(&mut **tx)
                        .await?
                        .flatten();
                    max_msg_seq.or(node.created_source_seq).unwrap_or(0).max(0)
                }
            };
            Ok((node.origin_scope, cid, epoch, Some(seq)))
        }
        MemoryScope::Game => {
            let sid = node.game_session_id.clone().unwrap_or_default();
            let epoch: i64 = sqlx::query_scalar("SELECT timeline_epoch FROM memory_extract_cursors WHERE scope = 'game' AND owner_key = ?1")
                .bind(&sid)
                .fetch_optional(&mut **tx)
                .await?
                .unwrap_or(0);
            let seq = match explicit_seq {
                Some(s) => s.max(0),
                None => {
                    let head_seq: Option<i64> = sqlx::query_scalar("SELECT head_seq FROM game_player_sessions WHERE id = ?")
                        .bind(&sid)
                        .fetch_optional(&mut **tx)
                        .await?;
                    head_seq.or(node.created_source_seq).unwrap_or(0).max(0)
                }
            };
            Ok((MemoryScope::Game, sid, epoch, Some(seq)))
        }
        MemoryScope::PhoneSns => Ok((MemoryScope::PhoneSns, String::new(), 0, None)),
    }
}

async fn record_revision_tx(
    tx: &mut Transaction<'_, Sqlite>,
    before: Option<&MemoryNode>,
    after: &MemoryNode,
    event_kind: RevisionEventKind,
    actor: RevisionActor,
    explicit_seq: Option<i64>,
    reason: Option<&str>,
    now: i64,
) -> Result<()> {
    let (scope, container_id, timeline_epoch, source_seq) = resolve_time_axis_tx(tx, after, explicit_seq).await?;
    let before_json = before.map(node_snapshot_json);
    let after_json = node_snapshot_json(after);
    sqlx::query(
        "INSERT INTO memory_node_revisions (
           id, node_id, rev, event_kind, actor,
           source_scope, source_container_id, timeline_epoch, rolled_back, source_seq,
           before_json, after_json, reason, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&after.id)
    .bind(after.rev)
    .bind(event_kind.as_str())
    .bind(actor.as_str())
    .bind(scope.as_str())
    .bind(&container_id)
    .bind(timeline_epoch)
    .bind(source_seq)
    .bind(before_json)
    .bind(&after_json)
    .bind(reason)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn enqueue_outbox_tx(tx: &mut Transaction<'_, Sqlite>, node_id: &str, op: OutboxOp, content_hash: Option<&str>, now: i64) -> Result<()> {
    // 동일 node_id의 이전 미처리 Outbox 항목을 최신 연산으로 압축해 무한 증식을 방지한다 (5-P-7)
    sqlx::query("DELETE FROM memory_vector_outbox WHERE node_id = ?")
        .bind(node_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO memory_vector_outbox (node_id, op, content_hash, status, attempts, last_error, created_at, updated_at)
         VALUES (?, ?, ?, 'pending', 0, NULL, ?, ?)",
    )
    .bind(node_id)
    .bind(op.as_str())
    .bind(content_hash)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn copy_sources_to_tombstone_tx(tx: &mut Transaction<'_, Sqlite>, tombstone_id: &str, node_id: &str, now: i64) -> Result<()> {
    let rows = sqlx::query(
        "SELECT source_kind, container_id, source_id, source_seq, content_hash
         FROM memory_node_sources
         WHERE node_id = ?",
    )
    .bind(node_id)
    .fetch_all(&mut **tx)
    .await?;
    for r in rows {
        let kind: String = r.try_get("source_kind")?;
        let container_id: String = r.try_get("container_id")?;
        let source_id: String = r.try_get("source_id")?;
        let source_seq: Option<i64> = r.try_get("source_seq")?;
        let content_hash: String = r.try_get("content_hash")?;
        sqlx::query(
            "INSERT INTO memory_tombstone_sources
             (id, tombstone_id, source_kind, container_id, source_id, source_seq, content_hash, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(tombstone_id)
        .bind(&kind)
        .bind(&container_id)
        .bind(&source_id)
        .bind(source_seq)
        .bind(&content_hash)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn insert_node_tx(tx: &mut Transaction<'_, Sqlite>, input: &CreateNodeInput, now: i64) -> Result<MemoryNode> {
    insert_node_tx_with_id(tx, None, input, now).await
}

async fn insert_node_tx_with_id(tx: &mut Transaction<'_, Sqlite>, explicit_id: Option<String>, input: &CreateNodeInput, now: i64) -> Result<MemoryNode> {
    let id = explicit_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let content = input.content.trim();
    if content.is_empty() {
        return Err(AppError::validation("기억 내용은 비어 있을 수 없음", None));
    }
    validate_validity_window(input.valid_from_real, input.valid_until_real)?;
    validate_seq_window(input.valid_from_seq, input.valid_until_seq)?;
    let kw_json = serde_json::to_string(&input.keywords).unwrap_or_else(|_| "[]".into());
    let confidence = input.confidence_level.score();
    let importance = input.importance.clamp(0.0, 1.0);

    sqlx::query(
        "INSERT INTO memory_nodes (
           id, character_id, persona_id, conversation_id, game_session_id,
           origin_scope, frame, dedupe_key,
           lifecycle, superseded_by, promotion, source_stale,
           node_type, subject_type, content, keywords_json, created_source_seq,
           importance, confidence_level, confidence, reinforce_count,
           valid_from_real, valid_until_real, valid_from_story, valid_until_story, expires_at_real, decay,
           pinned, locked, origin, rev, prev_content,
           created_at, updated_at, last_recalled_at, recall_count, canvas_x, canvas_y, origin_node_id, event_status,
           valid_from_seq, valid_until_seq, expires_at_seq
         ) VALUES (
           ?, ?, ?, ?, ?,
           ?, ?, ?,
           'active', NULL, ?, 0,
           ?, ?, ?, ?, ?,
           ?, ?, ?, 0,
           ?, ?, ?, ?, ?, ?,
           ?, ?, ?, 0, NULL,
           ?, ?, NULL, 0, NULL, NULL, NULL, ?,
           ?, ?, ?
         )",
    )
    .bind(&id)
    .bind(&input.character_id)
    .bind(&input.persona_id)
    .bind(&input.conversation_id)
    .bind(&input.game_session_id)
    .bind(input.origin_scope.as_str())
    .bind(input.frame.as_str())
    .bind(&input.dedupe_key)
    .bind(input.promotion.as_str())
    .bind(input.node_type.as_str())
    .bind(input.subject_type.as_str())
    .bind(content)
    .bind(&kw_json)
    .bind(input.created_source_seq)
    .bind(importance)
    .bind(input.confidence_level.as_str())
    .bind(confidence)
    .bind(input.valid_from_real)
    .bind(input.valid_until_real)
    .bind(&input.valid_from_story)
    .bind(&input.valid_until_story)
    .bind(input.expires_at_real)
    .bind(input.decay.max(0.0))
    .bind(i64::from(input.pinned))
    .bind(i64::from(input.locked))
    .bind(input.origin.as_str())
    .bind(now)
    .bind(now)
    .bind(input.event_status.map(EventStatus::as_str))
    .bind(input.valid_from_seq)
    .bind(input.valid_until_seq)
    .bind(input.expires_at_seq)
    .execute(&mut **tx)
    .await?;

    insert_sources(tx, &id, &input.source_refs, now).await?;
    let created = fetch_node_tx(tx, &id)
        .await?
        .ok_or_else(|| AppError::internal("방금 생성한 기억 노드를 읽지 못함"))?;
    let actor = match input.origin {
        NodeOrigin::User => RevisionActor::User,
        NodeOrigin::Auto => RevisionActor::Auto,
    };
    record_revision_tx(tx, None, &created, RevisionEventKind::Created, actor, input.created_source_seq, None, now).await?;
    let hash = node_embed_hash(&created.content, &created.keywords);
    enqueue_outbox_tx(tx, &created.id, OutboxOp::Upsert, Some(&hash), now).await?;
    Ok(created)
}

/// 대상 노드의 의미적 버전이 바뀌었을 때 대기 중인 제안들을 `stale`로 전환한다
async fn mark_pending_proposals_stale(tx: &mut Transaction<'_, Sqlite>, target_node_id: &str, now: i64) -> Result<()> {
    sqlx::query("UPDATE memory_proposals SET status = 'stale', updated_at = ? WHERE target_node_id = ? AND status = 'pending'")
        .bind(now)
        .bind(target_node_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// 새 기억 노드 생성 (`rev = 0`)
pub async fn create_node(db: &SqlitePool, input: CreateNodeInput) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let node = insert_node_tx(&mut tx, &input, now_ms()).await?;
    tx.commit().await?;
    if node.pinned || node.promotion == PromotionState::Shared {
        let reason = if node.pinned {
            StaticMemoryChangeReason::PinnedChanged
        } else {
            StaticMemoryChangeReason::SharedPromoted
        };
        notify_static_if_relevant(db, &node, false, reason).await;
    }
    Ok(node)
}

pub async fn get_node(db: &SqlitePool, id: &str) -> Result<Option<MemoryNode>> {
    let mut tx = db.begin().await?;
    let node = fetch_node_tx(&mut tx, id).await?;
    tx.commit().await?;
    Ok(node)
}

pub async fn list_nodes(db: &SqlitePool, filter: &ListNodesFilter) -> Result<Vec<MemoryNode>> {
    let mut tx = db.begin().await?;
    let rows = sqlx::query(
        "SELECT * FROM memory_nodes
         WHERE character_id = ?1
           AND (?2 IS NULL OR persona_id = ?2)
           AND (?3 IS NULL OR conversation_id = ?3)
           AND (?4 IS NULL OR game_session_id = ?4)
           AND (?5 IS NULL OR lifecycle = ?5)
           AND (?6 IS NULL OR promotion = ?6)
           AND (?7 IS NULL OR frame = ?7)
           AND (?8 IS NULL OR subject_type = ?8)
         ORDER BY created_at ASC, id ASC",
    )
    .bind(&filter.character_id)
    .bind(filter.persona_id.as_deref())
    .bind(filter.conversation_id.as_deref())
    .bind(filter.game_session_id.as_deref())
    .bind(filter.lifecycle.map(NodeLifecycle::as_str))
    .bind(filter.promotion.map(PromotionState::as_str))
    .bind(filter.frame.map(MemoryFrame::as_str))
    .bind(filter.subject_type.map(MemorySubjectType::as_str))
    .fetch_all(&mut *tx)
    .await?;

    let ids: Vec<String> = rows.iter().filter_map(|r| r.try_get::<String, _>("id").ok()).collect();
    let mut sources_map = load_sources_batch(&mut tx, &ids).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.try_get("id")?;
        let sources = sources_map.remove(&id).unwrap_or_default();
        out.push(row_to_node(&r, sources)?);
    }
    tx.commit().await?;
    Ok(out)
}

/// `list_nodes` + 이어진 대화(대화방 폰 ↔ 호스트)의 공유(shared) 노드 (M70).
/// 이어진 대화의 캐릭터가 달라도 들어온다 — 대화방 폰의 다른 캐릭터·출연진·단체 채팅방도 호스트 대화방의 공유 기억을 안다.
/// 필터의 lifecycle·promotion·frame·subject_type은 이어진 쪽에도 같이 적용 (캐릭터·페르소나·대화 필터는 빼고)
pub async fn list_nodes_with_linked_shared(db: &SqlitePool, filter: &ListNodesFilter, linked: &[String]) -> Result<Vec<MemoryNode>> {
    let mut out = list_nodes(db, filter).await?;
    if linked.is_empty() || filter.promotion.is_some_and(|p| p != PromotionState::Shared) {
        return Ok(out);
    }
    let have: HashSet<String> = out.iter().map(|n| n.id.clone()).collect();
    let mut tx = db.begin().await?;
    let mut qb = sqlx::QueryBuilder::<Sqlite>::new("SELECT * FROM memory_nodes WHERE promotion = 'shared' AND conversation_id IN (");
    let mut sep = qb.separated(", ");
    for id in linked {
        sep.push_bind(id);
    }
    qb.push(")");
    if let Some(l) = filter.lifecycle {
        qb.push(" AND lifecycle = ").push_bind(l.as_str());
    }
    if let Some(f) = filter.frame {
        qb.push(" AND frame = ").push_bind(f.as_str());
    }
    if let Some(s) = filter.subject_type {
        qb.push(" AND subject_type = ").push_bind(s.as_str());
    }
    qb.push(" ORDER BY created_at ASC, id ASC");
    let rows = qb.build().fetch_all(&mut *tx).await?;
    let ids: Vec<String> = rows
        .iter()
        .filter_map(|r| r.try_get::<String, _>("id").ok())
        .filter(|id| !have.contains(id))
        .collect();
    let mut sources_map = load_sources_batch(&mut tx, &ids).await?;
    for r in rows {
        let id: String = r.try_get("id")?;
        if have.contains(&id) {
            continue;
        }
        let sources = sources_map.remove(&id).unwrap_or_default();
        out.push(row_to_node(&r, sources)?);
    }
    tx.commit().await?;
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}

/// 대화에서 사용자가 볼 수 있는 모든 기억 노드 조회 (5-P-9):
/// - 현재 대화 소속 노드 전체
/// - `phoneLink` 상대 대화의 `shared` 노드
/// - `phone` 대화이거나 `phoneLink`로 연결된 경우 동일 캐릭터·페르소나의 `phone.sns` 노드
pub async fn list_visible_nodes_for_conversation(
    db: &SqlitePool,
    conversation_id: &str,
    lifecycle: Option<NodeLifecycle>,
    promotion: Option<PromotionState>,
    frame: Option<MemoryFrame>,
    subject_type: Option<MemorySubjectType>,
) -> Result<Vec<MemoryNode>> {
    let ctx = super::extract::load_conversation_context(db, conversation_id).await?;
    let linked = static_block::linked_ids(db, conversation_id).await;
    let include_sns = static_block::include_global_sns(ctx.scope, &linked);

    let all = list_nodes_with_linked_shared(
        db,
        &ListNodesFilter {
            character_id: ctx.character_id,
            persona_id: Some(ctx.persona_id),
            lifecycle,
            promotion,
            frame,
            subject_type,
            ..Default::default()
        },
        &linked,
    )
    .await?;

    Ok(all
        .into_iter()
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(conversation_id);
            let in_partner_shared = n.promotion == PromotionState::Shared && n.conversation_id.as_ref().is_some_and(|c| linked.contains(c));
            let in_sns = include_sns && n.origin_scope == MemoryScope::PhoneSns;
            in_self || in_partner_shared || in_sns
        })
        .collect())
}

/// 사용자 내용 편집: 원자적 CAS(`WHERE id = ? AND rev = ?`), `origin = user`, `confidence = 1.0`, `locked = true`, `prev_content` 저장, `pending` 제안 `stale` 처리
pub async fn edit_node(db: &SqlitePool, input: EditNodeInput) -> Result<MemoryNode> {
    let content = input.content.trim();
    if content.is_empty() {
        return Err(AppError::validation("기억 내용은 비어 있을 수 없음", None));
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, &input.node_id).await? else {
        return Err(rev_conflict_err(&input.node_id, input.expected_rev, None));
    };
    if cur.lifecycle == NodeLifecycle::Tombstoned {
        return Err(AppError::validation("삭제된 노드는 편집할 수 없음 — 먼저 복원하세요", None));
    }
    let now = now_ms();
    let next_node_type = input.node_type.unwrap_or(cur.node_type);
    let next_subject_type = input.subject_type.unwrap_or(cur.subject_type);
    let next_keywords = input.keywords.as_ref().unwrap_or(&cur.keywords);
    let kw_json = serde_json::to_string(next_keywords).unwrap_or_else(|_| "[]".into());
    let pinned = input.pinned.unwrap_or(cur.pinned);
    let locked = input.locked.unwrap_or(true);
    let next_prev_content = if content != cur.content {
        Some(cur.content.clone())
    } else {
        cur.prev_content.clone()
    };
    let (v_from_real, v_until_real, v_from_story, v_until_story) = if input.update_validity {
        validate_validity_window(input.valid_from_real, input.valid_until_real)?;
        (
            input.valid_from_real,
            input.valid_until_real,
            input.valid_from_story.clone(),
            input.valid_until_story.clone(),
        )
    } else {
        (
            cur.valid_from_real,
            cur.valid_until_real,
            cur.valid_from_story.clone(),
            cur.valid_until_story.clone(),
        )
    };
    let next_event_status = if input.update_validity { input.event_status } else { cur.event_status };
    let (v_from_seq, mut v_until_seq, exp_seq) = if input.update_validity {
        validate_seq_window(input.valid_from_seq, input.valid_until_seq)?;
        (input.valid_from_seq, input.valid_until_seq, input.expires_at_seq)
    } else {
        (cur.valid_from_seq, cur.valid_until_seq, cur.expires_at_seq)
    };
    // 사용자가 끝남으로 바꾸면 끝 턴은 지금 턴, 다시 진행 중으로 바꾸면 끝 턴을 지운다 (M75)
    if input.update_validity && next_event_status != cur.event_status {
        match next_event_status {
            Some(EventStatus::Done) if v_until_seq.is_none() => {
                if let Some(cid) = cur.conversation_id.as_deref() {
                    v_until_seq = sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
                        .bind(cid)
                        .fetch_one(&mut *tx)
                        .await?
                        .map(|h| h.max(v_from_seq.unwrap_or(h)));
                }
            }
            Some(EventStatus::Ongoing) => v_until_seq = None,
            _ => {}
        }
    }

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET node_type = ?,
             subject_type = ?,
             content = ?,
             prev_content = ?,
             keywords_json = ?,
             origin = 'user',
             confidence_level = 'user',
             confidence = 1.0,
             valid_from_real = ?,
             valid_until_real = ?,
             valid_from_story = ?,
             valid_until_story = ?,
             event_status = ?,
             valid_from_seq = ?,
             valid_until_seq = ?,
             expires_at_seq = ?,
             pinned = ?,
             locked = ?,
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(next_node_type.as_str())
    .bind(next_subject_type.as_str())
    .bind(content)
    .bind(&next_prev_content)
    .bind(&kw_json)
    .bind(v_from_real)
    .bind(v_until_real)
    .bind(&v_from_story)
    .bind(&v_until_story)
    .bind(next_event_status.map(EventStatus::as_str))
    .bind(v_from_seq)
    .bind(v_until_seq)
    .bind(exp_seq)
    .bind(i64::from(pinned))
    .bind(i64::from(locked))
    .bind(now)
    .bind(&input.node_id)
    .bind(input.expected_rev)
    .execute(&mut *tx)
    .await?;

    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(&input.node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(&input.node_id, input.expected_rev, actual));
    }

    mark_pending_proposals_stale(&mut tx, &input.node_id, now).await?;
    let updated = fetch_node_tx(&mut tx, &input.node_id)
        .await?
        .ok_or_else(|| AppError::internal("수정한 기억 노드를 읽지 못함"))?;
    let only_reclassified =
        cur.content == updated.content && cur.keywords == updated.keywords && cur.pinned == updated.pinned && cur.subject_type != updated.subject_type;
    let rev_reason = if only_reclassified { Some("reclassified") } else { None };
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Edited,
        RevisionActor::User,
        None,
        rev_reason,
        now,
    )
    .await?;
    // subjectType은 임베딩 본문에 삽입하지 않으므로, 임베딩 해시(content+keywords)가 바뀐 경우에만 벡터 재생성을 적재한다.
    let prev_hash = node_embed_hash(&cur.content, &cur.keywords);
    let next_hash = node_embed_hash(&updated.content, &updated.keywords);
    if prev_hash != next_hash {
        enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&next_hash), now).await?;
    }
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    let reason = if cur.pinned != updated.pinned {
        StaticMemoryChangeReason::PinnedChanged
    } else if only_reclassified {
        StaticMemoryChangeReason::NodeReclassified
    } else {
        StaticMemoryChangeReason::NodeEdited
    };
    notify_static_if_relevant(db, &updated, was_static, reason).await;
    Ok(updated)
}

/// 같은 사건의 진행을 제자리에서 고친다 (M75, 자동 추출). 잠긴 노드는 거부 — 호출 쪽이 제안으로 돌린다
pub async fn progress_node(db: &SqlitePool, input: ProgressNodeInput) -> Result<MemoryNode> {
    let content = input.content.trim();
    if content.is_empty() {
        return Err(AppError::validation("기억 내용은 비어 있을 수 없음", None));
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, &input.node_id).await? else {
        return Err(rev_conflict_err(&input.node_id, input.expected_rev, None));
    };
    if cur.lifecycle != NodeLifecycle::Active {
        return Err(AppError::validation("활성 노드만 진행을 고칠 수 있음", None));
    }
    state::assert_unlocked_for_auto(cur.locked)?;
    let now = now_ms();
    let keywords = if input.keywords.is_empty() {
        cur.keywords.clone()
    } else {
        input.keywords.clone()
    };
    let kw_json = serde_json::to_string(&keywords).unwrap_or_else(|_| "[]".into());
    let from_seq = cur.valid_from_seq.or(input.valid_from_seq);
    let mut until_seq = input.valid_until_seq.or(cur.valid_until_seq);
    let status = input.event_status.or(cur.event_status);
    // 다시 진행 중이 되면 끝 턴을 지운다
    if status == Some(EventStatus::Ongoing) && input.valid_until_seq.is_none() {
        until_seq = None;
    }
    if let (Some(f), Some(u)) = (from_seq, until_seq) {
        if u < f {
            until_seq = Some(f);
        }
    }
    let prev_content = if content != cur.content {
        Some(cur.content.clone())
    } else {
        cur.prev_content.clone()
    };
    // 사용자가 쓴 신뢰도는 낮추지 않는다
    let conf = if cur.confidence_level == ConfidenceLevel::User {
        cur.confidence_level
    } else {
        input.confidence_level
    };
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET node_type = ?, subject_type = ?, content = ?, prev_content = ?, keywords_json = ?,
             importance = ?, confidence_level = ?, confidence = ?,
             event_status = ?, valid_from_seq = ?, valid_until_seq = ?, expires_at_seq = COALESCE(?, expires_at_seq),
             valid_from_story = COALESCE(valid_from_story, ?), valid_until_story = COALESCE(?, valid_until_story),
             reinforce_count = reinforce_count + 1,
             rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'active'",
    )
    .bind(input.node_type.unwrap_or(cur.node_type).as_str())
    .bind(input.subject_type.unwrap_or(cur.subject_type).as_str())
    .bind(content)
    .bind(&prev_content)
    .bind(&kw_json)
    .bind(input.importance.unwrap_or(cur.importance).clamp(0.0, 1.0).max(cur.importance))
    .bind(conf.as_str())
    .bind(conf.score())
    .bind(status.map(EventStatus::as_str))
    .bind(from_seq)
    .bind(until_seq)
    .bind(input.expires_at_seq)
    .bind(&input.valid_from_story)
    .bind(&input.valid_until_story)
    .bind(now)
    .bind(&input.node_id)
    .bind(input.expected_rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(&input.node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(&input.node_id, input.expected_rev, actual));
    }
    insert_sources(&mut tx, &input.node_id, &input.source_refs, now).await?;
    mark_pending_proposals_stale(&mut tx, &input.node_id, now).await?;
    let updated = fetch_node_tx(&mut tx, &input.node_id)
        .await?
        .ok_or_else(|| AppError::internal("진행을 고친 기억 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Edited,
        RevisionActor::Auto,
        input.source_seq,
        Some("progress"),
        now,
    )
    .await?;
    let prev_hash = node_embed_hash(&cur.content, &cur.keywords);
    let next_hash = node_embed_hash(&updated.content, &updated.keywords);
    if prev_hash != next_hash {
        enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&next_hash), now).await?;
    }
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &updated, was_static, StaticMemoryChangeReason::NodeEdited).await;
    Ok(updated)
}

/// 1단계 되돌리기 (`prev_content` 스냅샷 복원, 원자적 CAS로 `rev += 1`)
pub async fn undo_edit(db: &SqlitePool, node_id: &str, expected_rev: i64) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    let Some(prev) = cur.prev_content.clone() else {
        return Err(AppError::validation("되돌릴 직전 내용이 없음", None));
    };
    let now = now_ms();
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET content = ?, prev_content = NULL, rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(&prev)
    .bind(now)
    .bind(node_id)
    .bind(expected_rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }
    mark_pending_proposals_stale(&mut tx, node_id, now).await?;
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("되돌린 기억 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Reverted,
        RevisionActor::User,
        None,
        Some("undo_edit"),
        now,
    )
    .await?;
    let hash = node_embed_hash(&updated.content, &updated.keywords);
    enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&hash), now).await?;
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &updated, was_static, StaticMemoryChangeReason::NodeEdited).await;
    Ok(updated)
}

/// 반복 언급 강화 (`reinforce`): 근거 추가 + `reinforce_count += 1` + 중요도 포화 증가.
/// `rev`를 올리지 않으므로 잠긴 노드의 대기 중인 `memory_proposals.target_rev` CAS를 깨뜨리지 않는다.
pub async fn reinforce_node(db: &SqlitePool, node_id: &str, new_sources: &[SourceRef]) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(AppError::not_found(format!("기억 노드를 찾을 수 없음: {node_id}")));
    };
    if cur.lifecycle != NodeLifecycle::Active {
        return Err(AppError::validation("활성 노드만 reinforce할 수 없음", None));
    }
    let now = now_ms();
    let next_imp = state::reinforced_importance(cur.importance);
    sqlx::query(
        "UPDATE memory_nodes
         SET reinforce_count = reinforce_count + 1, importance = ?, updated_at = ?
         WHERE id = ? AND lifecycle = 'active'",
    )
    .bind(next_imp)
    .bind(now)
    .bind(node_id)
    .execute(&mut *tx)
    .await?;
    insert_sources(&mut tx, node_id, new_sources, now).await?;
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("강화한 기억 노드를 읽지 못함"))?;
    tx.commit().await?;
    Ok(updated)
}

/// 비파괴 대체 (`Active -> Superseded`): 기존 노드 원자적 CAS 전이 후 새 노드 생성 + 엣지 연결.
/// 동일 `dedupe_key`로 새 버전을 만들 때 부분 UNIQUE(`lifecycle = 'active'`) 충돌이 나지 않도록
/// `PRAGMA defer_foreign_keys = ON`으로 기존 노드를 먼저 `superseded`로 내린 뒤 새 노드를 삽입한다.
pub async fn supersede_node(db: &SqlitePool, input: SupersedeInput) -> Result<(MemoryNode, MemoryNode, MemoryEdge)> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await?;
    let Some(old) = fetch_node_tx(&mut tx, &input.target_node_id).await? else {
        return Err(rev_conflict_err(&input.target_node_id, input.expected_rev, None));
    };
    if !input.by_user {
        state::assert_unlocked_for_auto(old.locked)?;
    }
    let now = now_ms();
    let new_id = Uuid::new_v4().to_string();
    // 기존 노드의 승격 상태(특히 Shared)를 새 노드가 승계하도록 보장한다 (5-P-8 3.1)
    let mut new_node_input = input.new_node;
    if new_node_input.promotion == PromotionState::Local && old.promotion != PromotionState::Local {
        new_node_input.promotion = old.promotion;
    }
    // 턴으로 끝을 적은 이야기 기억은 현실 시각을 남기지 않는다 (M75)
    let until_real = if old.frame == MemoryFrame::Story && input.valid_until_seq.is_some() {
        input.valid_until_real
    } else {
        input.valid_until_real.or(Some(now))
    };
    let snap = state::transition_supersede(&old.id, old.lifecycle, &new_id, until_real, input.valid_until_story)?;

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = 'superseded',
             superseded_by = ?,
             valid_until_real = ?,
             valid_until_story = ?,
             valid_until_seq = COALESCE(?, valid_until_seq),
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'active'",
    )
    .bind(&snap.superseded_by)
    .bind(snap.valid_until_real)
    .bind(&snap.valid_until_story)
    .bind(input.valid_until_seq)
    .bind(now)
    .bind(&old.id)
    .bind(input.expected_rev)
    .execute(&mut *tx)
    .await?;

    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(&old.id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(&old.id, input.expected_rev, actual));
    }

    let created = insert_node_tx_with_id(&mut tx, Some(new_id), &new_node_input, now).await?;

    let edge = insert_edge_tx(
        &mut tx,
        &created.id,
        &old.id,
        input.edge_kind.to_edge_kind(),
        1.0,
        if input.by_user { NodeOrigin::User } else { NodeOrigin::Auto },
        now,
    )
    .await?;
    mark_pending_proposals_stale(&mut tx, &old.id, now).await?;
    let old_after = fetch_node_tx(&mut tx, &old.id)
        .await?
        .ok_or_else(|| AppError::internal("대체된 노드를 읽지 못함"))?;
    let actor = if input.by_user { RevisionActor::User } else { RevisionActor::Auto };
    record_revision_tx(
        &mut tx,
        Some(&old),
        &old_after,
        RevisionEventKind::Superseded,
        actor,
        new_node_input.created_source_seq,
        Some(input.edge_kind.as_str()),
        now,
    )
    .await?;
    enqueue_outbox_tx(&mut tx, &old_after.id, OutboxOp::Delete, None, now).await?;
    tx.commit().await?;
    let was_static = old.pinned || old.promotion == PromotionState::Shared || created.pinned || created.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &old_after, was_static, StaticMemoryChangeReason::NodeEdited).await;
    Ok((old_after, created, edge))
}

/// 잠긴 노드 대상 변경 제안 생성 (생성 시점 `target_node.rev`를 `target_rev`로 캡처)
pub async fn propose_update(db: &SqlitePool, input: ProposeUpdateInput) -> Result<MemoryProposal> {
    let content = input.proposed_content.trim();
    if content.is_empty() {
        return Err(AppError::validation("제안 내용은 비어 있을 수 없음", None));
    }
    if input.confidence_level == ConfidenceLevel::User {
        return Err(AppError::validation("자동 제안의 confidence_level은 user일 수 없음", None));
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(target) = fetch_node_tx(&mut tx, &input.target_node_id).await? else {
        return Err(AppError::not_found(format!("제안 대상 노드를 찾을 수 없음: {}", input.target_node_id)));
    };
    if target.lifecycle != NodeLifecycle::Active {
        return Err(AppError::validation("활성 노드에 대해서만 변경 제안을 남길 수 있음", None));
    }
    let id = Uuid::new_v4().to_string();
    let now = now_ms();
    let kw_json = serde_json::to_string(&input.proposed_keywords).unwrap_or_else(|_| "[]".into());
    let src_json = serde_json::to_string(&input.source_refs).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO memory_proposals
         (id, target_node_id, target_rev, kind, proposed_content, proposed_subject_type, proposed_keywords_json, confidence_level, source_refs_json, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
    )
    .bind(&id)
    .bind(&target.id)
    .bind(target.rev)
    .bind(input.kind.as_str())
    .bind(content)
    .bind(input.proposed_subject_type.map(MemorySubjectType::as_str))
    .bind(&kw_json)
    .bind(input.confidence_level.as_str())
    .bind(&src_json)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let prop = fetch_proposal_tx(&mut tx, &id)
        .await?
        .ok_or_else(|| AppError::internal("생성한 제안을 읽지 못함"))?;
    tx.commit().await?;
    Ok(prop)
}

async fn fetch_proposal_tx(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<Option<MemoryProposal>> {
    let row = sqlx::query("SELECT * FROM memory_proposals WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(r) = row else { return Ok(None) };
    let kind_s: String = r.try_get("kind")?;
    let conf_s: String = r.try_get("confidence_level")?;
    let status_s: String = r.try_get("status")?;
    let kw_raw: String = r.try_get("proposed_keywords_json")?;
    let src_raw: String = r.try_get("source_refs_json")?;
    let subj_raw: Option<String> = r.try_get("proposed_subject_type")?;
    let proposed_subject_type = match subj_raw {
        Some(s) => Some(MemorySubjectType::parse(&s).ok_or_else(|| AppError::internal(format!("알 수 없는 proposed_subject_type: {s}")))?),
        None => None,
    };
    Ok(Some(MemoryProposal {
        id: r.try_get("id")?,
        target_node_id: r.try_get("target_node_id")?,
        target_rev: r.try_get("target_rev")?,
        kind: ProposalKind::parse(&kind_s).ok_or_else(|| AppError::internal(format!("알 수 없는 proposal kind: {kind_s}")))?,
        proposed_content: r.try_get("proposed_content")?,
        proposed_subject_type,
        proposed_keywords: serde_json::from_str(&kw_raw).unwrap_or_default(),
        confidence_level: ConfidenceLevel::parse(&conf_s).ok_or_else(|| AppError::internal(format!("알 수 없는 confidence: {conf_s}")))?,
        source_refs: serde_json::from_str(&src_raw).unwrap_or_default(),
        status: ProposalStatus::parse(&status_s).ok_or_else(|| AppError::internal(format!("알 수 없는 status: {status_s}")))?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    }))
}

pub async fn get_proposal(db: &SqlitePool, id: &str) -> Result<Option<MemoryProposal>> {
    let mut tx = db.begin().await?;
    let p = fetch_proposal_tx(&mut tx, id).await?;
    tx.commit().await?;
    Ok(p)
}

/// 잠긴 노드 변경 제안 수락: `target_node.rev == proposal.target_rev` 원자적 CAS 검증 후 새 노드 생성 + 기존 노드 `superseded` + 엣지 연결
pub async fn accept_proposal(db: &SqlitePool, proposal_id: &str) -> Result<(MemoryProposal, MemoryNode, MemoryNode, MemoryEdge)> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(prop) = fetch_proposal_tx(&mut tx, proposal_id).await? else {
        return Err(AppError::not_found(format!("제안을 찾을 수 없음: {proposal_id}")));
    };
    let Some(target) = fetch_node_tx(&mut tx, &prop.target_node_id).await? else {
        return Err(AppError::not_found(format!("제안 대상 노드를 찾을 수 없음: {}", prop.target_node_id)));
    };
    let next_status = state::transition_accept_proposal(prop.status, prop.target_rev, target.rev, target.lifecycle)?;
    let now = now_ms();

    // 새 노드의 생성 시점은 과거 target.created_source_seq가 아니라 제안 근거(source_refs)의 최신 seq 또는 현재 대화 MAX(seq) (5-P-8 3.2)
    let prop_seq = prop
        .source_refs
        .iter()
        .filter_map(|sr| match sr {
            SourceRef::Message { seq, .. } | SourceRef::GameJournal { seq, .. } => Some(*seq),
            _ => None,
        })
        .max();
    let effective_seq = match prop_seq {
        Some(s) => Some(s),
        None => match target.conversation_id.as_deref() {
            Some(cid) => {
                sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
                    .bind(cid)
                    .fetch_one(&mut *tx)
                    .await?
            }
            None => target.created_source_seq,
        },
    };

    let new_input = CreateNodeInput {
        character_id: target.character_id.clone(),
        persona_id: target.persona_id.clone(),
        conversation_id: target.conversation_id.clone(),
        game_session_id: target.game_session_id.clone(),
        origin_scope: target.origin_scope,
        frame: target.frame,
        dedupe_key: None,
        promotion: target.promotion,
        node_type: target.node_type,
        subject_type: prop.proposed_subject_type.unwrap_or(target.subject_type),
        content: prop.proposed_content.clone(),
        keywords: if prop.proposed_keywords.is_empty() {
            target.keywords.clone()
        } else {
            prop.proposed_keywords.clone()
        },
        source_refs: prop.source_refs.clone(),
        created_source_seq: effective_seq,
        importance: target.importance,
        confidence_level: prop.confidence_level,
        valid_from_real: (target.frame == MemoryFrame::Real).then_some(now),
        valid_until_real: None,
        valid_from_story: None,
        valid_until_story: None,
        expires_at_real: target.expires_at_real,
        // 턴 기준 (M75): 같은 사건이면 시작 턴을 잇고, 새 사실이면 이번 턴부터
        valid_from_seq: if target.event_status.is_some() {
            target.valid_from_seq.or(effective_seq)
        } else {
            effective_seq
        },
        valid_until_seq: None,
        expires_at_seq: target.expires_at_seq,
        event_status: target.event_status,
        decay: target.decay,
        pinned: target.pinned,
        locked: target.locked,
        origin: NodeOrigin::User,
    };
    let created = insert_node_tx(&mut tx, &new_input, now).await?;
    let snap = state::transition_supersede(&target.id, target.lifecycle, &created.id, Some(now), None)?;

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = 'superseded',
             superseded_by = ?,
             valid_until_real = ?,
             valid_until_seq = COALESCE(?, valid_until_seq),
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'active'",
    )
    .bind(&snap.superseded_by)
    .bind(snap.valid_until_real)
    .bind(effective_seq)
    .bind(now)
    .bind(&target.id)
    .bind(prop.target_rev)
    .execute(&mut *tx)
    .await?;

    if r.rows_affected() == 0 {
        return Err(AppError::Validation {
            code: ErrorCode::InvalidInput,
            message: "대상 노드가 그사이 변경되어 이 제안은 오래되었습니다 (StaleProposal)".into(),
            details: Some(serde_json::json!({ "reason": "stale_proposal" })),
        });
    }

    sqlx::query("UPDATE memory_proposals SET status = ?, updated_at = ? WHERE id = ?")
        .bind(next_status.as_str())
        .bind(now)
        .bind(&prop.id)
        .execute(&mut *tx)
        .await?;
    // 같은 대상에 남아 있던 다른 대기 제안도 stale 전환
    sqlx::query("UPDATE memory_proposals SET status = 'stale', updated_at = ? WHERE target_node_id = ? AND id != ? AND status = 'pending'")
        .bind(now)
        .bind(&target.id)
        .bind(&prop.id)
        .execute(&mut *tx)
        .await?;

    let edge = insert_edge_tx(&mut tx, &created.id, &target.id, prop.kind.to_edge_kind(), 1.0, NodeOrigin::User, now).await?;
    let prop_after = fetch_proposal_tx(&mut tx, &prop.id)
        .await?
        .ok_or_else(|| AppError::internal("수락한 제안을 읽지 못함"))?;
    let target_after = fetch_node_tx(&mut tx, &target.id)
        .await?
        .ok_or_else(|| AppError::internal("대체된 대상 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&target),
        &target_after,
        RevisionEventKind::Superseded,
        RevisionActor::User,
        effective_seq,
        Some("proposal_accepted"),
        now,
    )
    .await?;
    enqueue_outbox_tx(&mut tx, &target_after.id, OutboxOp::Delete, None, now).await?;
    tx.commit().await?;
    let was_static = target.pinned || target.promotion == PromotionState::Shared || created.pinned || created.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &target_after, was_static, StaticMemoryChangeReason::NodeEdited).await;
    Ok((prop_after, target_after, created, edge))
}

pub async fn reject_proposal(db: &SqlitePool, proposal_id: &str) -> Result<MemoryProposal> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(prop) = fetch_proposal_tx(&mut tx, proposal_id).await? else {
        return Err(AppError::not_found(format!("제안을 찾을 수 없음: {proposal_id}")));
    };
    let next = state::transition_reject_proposal(prop.status)?;
    let now = now_ms();
    sqlx::query("UPDATE memory_proposals SET status = ?, updated_at = ? WHERE id = ?")
        .bind(next.as_str())
        .bind(now)
        .bind(proposal_id)
        .execute(&mut *tx)
        .await?;
    let updated = fetch_proposal_tx(&mut tx, proposal_id)
        .await?
        .ok_or_else(|| AppError::internal("거절한 제안을 읽지 못함"))?;
    tx.commit().await?;
    Ok(updated)
}

/// 승격 상태 전이 (원자적 CAS, `rev += 1`)
pub async fn set_promotion(db: &SqlitePool, node_id: &str, expected_rev: i64, target: PromotionState, by_user: bool) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    if cur.lifecycle == NodeLifecycle::Tombstoned {
        return Err(AppError::validation("삭제된 노드의 승격 상태는 바꿀 수 없음", None));
    }
    let next = match target {
        PromotionState::Candidate => state::transition_mark_candidate(cur.promotion)?,
        PromotionState::Shared => state::transition_promote_shared(cur.promotion, by_user)?,
        PromotionState::Demoted => state::transition_demote(cur.promotion),
        PromotionState::Local => PromotionState::Local,
    };
    let now = now_ms();
    let r = sqlx::query("UPDATE memory_nodes SET promotion = ?, rev = rev + 1, updated_at = ? WHERE id = ? AND rev = ?")
        .bind(next.as_str())
        .bind(now)
        .bind(node_id)
        .bind(expected_rev)
        .execute(&mut *tx)
        .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("승격 변경 노드를 읽지 못함"))?;
    let ev = match next {
        PromotionState::Demoted | PromotionState::Local if cur.promotion == PromotionState::Shared => RevisionEventKind::Demoted,
        PromotionState::Demoted => RevisionEventKind::Demoted,
        _ => RevisionEventKind::Promoted,
    };
    let actor = if by_user { RevisionActor::User } else { RevisionActor::Auto };
    record_revision_tx(&mut tx, Some(&cur), &updated, ev, actor, None, Some(next.as_str()), now).await?;
    tx.commit().await?;
    if next == PromotionState::Shared && cur.promotion != PromotionState::Shared {
        notify_static_if_relevant(db, &updated, true, StaticMemoryChangeReason::SharedPromoted).await;
    } else if cur.promotion == PromotionState::Shared && next != PromotionState::Shared {
        notify_static_if_relevant(db, &updated, true, StaticMemoryChangeReason::SharedDemoted).await;
    }
    Ok(updated)
}

/// 삭제 (`Active | Superseded -> Tombstoned`): 직전 상태(`prev_lifecycle`, `prev_superseded_by`, `prev_rev`, `dedupe_key`)를 `memory_tombstones`에 보존
pub async fn tombstone_node(db: &SqlitePool, node_id: &str, expected_rev: i64, reason: TombstoneReason) -> Result<(MemoryNode, MemoryTombstone)> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    let (prev_lifecycle, prev_superseded_by) = state::transition_tombstone(cur.lifecycle, cur.superseded_by.as_deref())?;
    let now = now_ms();
    let r = sqlx::query("UPDATE memory_nodes SET lifecycle = 'tombstoned', superseded_by = NULL, rev = rev + 1, updated_at = ? WHERE id = ? AND rev = ?")
        .bind(now)
        .bind(node_id)
        .bind(expected_rev)
        .execute(&mut *tx)
        .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }

    let tomb_id = Uuid::new_v4().to_string();
    let hash = normalized_content_hash(&cur.content);
    let preview: String = cur.content.chars().take(120).collect();
    sqlx::query(
        "INSERT INTO memory_tombstones (
           id, node_id, character_id, persona_id, dedupe_key,
           prev_lifecycle, prev_superseded_by, prev_valid_until_real, prev_valid_until_story, prev_rev,
           content_hash, content_preview, reason, active, restored_at, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, NULL, ?, ?)",
    )
    .bind(&tomb_id)
    .bind(&cur.id)
    .bind(&cur.character_id)
    .bind(&cur.persona_id)
    .bind(&cur.dedupe_key)
    .bind(prev_lifecycle.as_str())
    .bind(&prev_superseded_by)
    .bind(cur.valid_until_real)
    .bind(&cur.valid_until_story)
    .bind(cur.rev)
    .bind(&hash)
    .bind(&preview)
    .bind(reason.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    copy_sources_to_tombstone_tx(&mut tx, &tomb_id, node_id, now).await?;
    mark_pending_proposals_stale(&mut tx, node_id, now).await?;
    let node_after = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("삭제한 노드를 읽지 못함"))?;
    let actor = match reason {
        TombstoneReason::UserDelete => RevisionActor::User,
        TombstoneReason::SourceDeletedAuto | TombstoneReason::GameRollback => RevisionActor::System,
    };
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &node_after,
        RevisionEventKind::Tombstoned,
        actor,
        None,
        Some(reason.as_str()),
        now,
    )
    .await?;
    enqueue_outbox_tx(&mut tx, &node_after.id, OutboxOp::MarkTombstone, Some(&hash), now).await?;
    let tomb = MemoryTombstone {
        id: tomb_id,
        node_id: cur.id,
        character_id: cur.character_id,
        persona_id: cur.persona_id,
        dedupe_key: cur.dedupe_key,
        prev_lifecycle,
        prev_superseded_by,
        prev_valid_until_real: cur.valid_until_real,
        prev_valid_until_story: cur.valid_until_story,
        prev_rev: cur.rev,
        content_hash: hash,
        content_preview: preview,
        reason,
        active: true,
        restored_at: None,
        created_at: now,
        updated_at: now,
    };
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &node_after, was_static, StaticMemoryChangeReason::NodeDeleted).await;
    Ok((node_after, tomb))
}

/// Active 전환(복원/재활성화) 시 동일 스코프 `dedupe_key` 활성 충돌을 정책에 따라 처리한다 (5-P-8 3.4).
async fn resolve_active_dedupe_conflict_tx(
    tx: &mut Transaction<'_, Sqlite>,
    cur: &MemoryNode,
    node_id: &str,
    conflict_policy: RestoreConflictPolicy,
    reason_tag: &str,
    now: i64,
) -> Result<()> {
    let Some(dk) = cur.dedupe_key.as_deref() else { return Ok(()) };
    let existing: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, rev FROM memory_nodes
         WHERE character_id = ?1
           AND persona_id = ?2
           AND origin_scope = ?3
           AND COALESCE(conversation_id, '') = COALESCE(?4, '')
           AND COALESCE(game_session_id, '') = COALESCE(?5, '')
           AND dedupe_key = ?6
           AND lifecycle = 'active'
           AND id != ?7",
    )
    .bind(&cur.character_id)
    .bind(&cur.persona_id)
    .bind(cur.origin_scope.as_str())
    .bind(&cur.conversation_id)
    .bind(&cur.game_session_id)
    .bind(dk)
    .bind(node_id)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some((existing_id, _existing_rev)) = existing {
        match conflict_policy {
            RestoreConflictPolicy::RejectWithConflict => {
                return Err(AppError::Validation {
                    code: ErrorCode::InvalidInput,
                    message: format!("같은 dedupe_key('{dk}')의 활성 기억이 이미 존재합니다 (DedupeConflict)"),
                    details: Some(serde_json::json!({
                        "reason": "dedupe_conflict",
                        "dedupeKey": dk,
                        "existingNodeId": existing_id,
                    })),
                });
            }
            RestoreConflictPolicy::ReplaceExisting => {
                let existing_before = fetch_node_tx(tx, &existing_id).await?;
                sqlx::query(
                    "UPDATE memory_nodes
                     SET lifecycle = 'superseded',
                         superseded_by = ?,
                         valid_until_real = ?,
                         rev = rev + 1,
                         updated_at = ?
                     WHERE id = ? AND lifecycle = 'active'",
                )
                .bind(node_id)
                .bind(now)
                .bind(now)
                .bind(&existing_id)
                .execute(&mut **tx)
                .await?;
                insert_edge_tx(tx, node_id, &existing_id, EdgeKind::Updates, 1.0, NodeOrigin::User, now).await?;
                if let (Some(eb), Some(ea)) = (existing_before.as_ref(), fetch_node_tx(tx, &existing_id).await?.as_ref()) {
                    record_revision_tx(
                        tx,
                        Some(eb),
                        ea,
                        RevisionEventKind::Superseded,
                        RevisionActor::User,
                        None,
                        Some(reason_tag),
                        now,
                    )
                    .await?;
                    enqueue_outbox_tx(tx, &ea.id, OutboxOp::Delete, None, now).await?;
                }
            }
        }
    }
    Ok(())
}

/// 복원 (`Tombstoned -> prev_lifecycle`):
/// - `Superseded`였던 노드는 `Superseded` + `superseded_by` 그대로 복원(부활 금지).
///   단 `prev_superseded_by`가 이미 영구 삭제된 경우 외래키 위반을 막기 위해 `Active`로 안전 전환한다.
/// - `Active` 복원 시 동일 `dedupe_key`의 활성 노드가 이미 존재하면 `conflict_policy`에 따라 거부(`DedupeConflict`) 또는 기존 노드 `superseded` 처리.
pub async fn restore_node(db: &SqlitePool, node_id: &str, expected_rev: i64, conflict_policy: RestoreConflictPolicy) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    let tomb_row = sqlx::query(
        "SELECT id, prev_lifecycle, prev_superseded_by, prev_valid_until_real, prev_valid_until_story
         FROM memory_tombstones
         WHERE node_id = ? AND active = 1",
    )
    .bind(node_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(tr) = tomb_row else {
        return Err(AppError::validation("활성 tombstone 기록이 없어 복원할 수 없음", None));
    };
    let tomb_id: String = tr.try_get("id")?;
    let prev_lc_s: String = tr.try_get("prev_lifecycle")?;
    let mut prev_lc = NodeLifecycle::parse(&prev_lc_s).ok_or_else(|| AppError::internal(format!("알 수 없는 prev_lifecycle: {prev_lc_s}")))?;
    let mut prev_sup: Option<String> = tr.try_get("prev_superseded_by")?;
    let mut prev_until_real: Option<i64> = tr.try_get("prev_valid_until_real")?;
    let mut prev_until_story: Option<String> = tr.try_get("prev_valid_until_story")?;

    // prev_superseded_by가 이미 사라진 경우 외래키 제약 위반 대신 Active 복원으로 안전 전환 (5-P-8 3.4)
    if prev_lc == NodeLifecycle::Superseded {
        let sup_exists = match prev_sup.as_deref() {
            Some(sid) => {
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM memory_nodes WHERE id = ?")
                    .bind(sid)
                    .fetch_one(&mut *tx)
                    .await?
                    > 0
            }
            None => false,
        };
        if !sup_exists {
            prev_lc = NodeLifecycle::Active;
            prev_sup = None;
            prev_until_real = None;
            prev_until_story = None;
        }
    }

    let snap = state::transition_restore(cur.lifecycle, prev_lc, prev_sup, prev_until_real, prev_until_story)?;
    let now = now_ms();

    // Active 복원 시 동일 스코프 dedupe_key 충돌 검사
    if snap.lifecycle == NodeLifecycle::Active {
        resolve_active_dedupe_conflict_tx(&mut tx, &cur, node_id, conflict_policy, "restore_replace_existing", now).await?;
    }

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = ?,
             superseded_by = ?,
             valid_until_real = ?,
             valid_until_story = ?,
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'tombstoned'",
    )
    .bind(snap.lifecycle.as_str())
    .bind(&snap.superseded_by)
    .bind(snap.valid_until_real)
    .bind(&snap.valid_until_story)
    .bind(now)
    .bind(node_id)
    .bind(expected_rev)
    .execute(&mut *tx)
    .await?;

    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }

    sqlx::query("UPDATE memory_tombstones SET active = 0, restored_at = ?, updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(now)
        .bind(&tomb_id)
        .execute(&mut *tx)
        .await?;

    let restored = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("복원한 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &restored,
        RevisionEventKind::Restored,
        RevisionActor::User,
        None,
        None,
        now,
    )
    .await?;
    let op = if restored.lifecycle == NodeLifecycle::Active {
        OutboxOp::MarkNode
    } else {
        OutboxOp::Delete
    };
    let hash = node_embed_hash(&restored.content, &restored.keywords);
    enqueue_outbox_tx(&mut tx, &restored.id, op, Some(&hash), now).await?;
    tx.commit().await?;
    if restored.lifecycle == NodeLifecycle::Active && (restored.pinned || restored.promotion == PromotionState::Shared) {
        notify_static_if_relevant(db, &restored, true, StaticMemoryChangeReason::SnapshotChanged).await;
    }
    Ok(restored)
}

/// 명시적 재활성화 (`Superseded -> Active`, 사용자 요청 전용, 기본 충돌 정책: RejectWithConflict)
pub async fn reactivate_superseded(db: &SqlitePool, node_id: &str, expected_rev: i64) -> Result<MemoryNode> {
    reactivate_superseded_with_policy(db, node_id, expected_rev, RestoreConflictPolicy::RejectWithConflict).await
}

/// 명시적 재활성화 (`Superseded -> Active`, `dedupe_key` 충돌 정책 지원, 5-P-8 3.4)
pub async fn reactivate_superseded_with_policy(
    db: &SqlitePool,
    node_id: &str,
    expected_rev: i64,
    conflict_policy: RestoreConflictPolicy,
) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    let snap = state::transition_reactivate_superseded(cur.lifecycle)?;
    let now = now_ms();
    resolve_active_dedupe_conflict_tx(&mut tx, &cur, node_id, conflict_policy, "reactivate_replace_existing", now).await?;
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = ?, superseded_by = NULL, valid_until_real = NULL, valid_until_story = NULL, valid_until_seq = NULL, rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'superseded'",
    )
    .bind(snap.lifecycle.as_str())
    .bind(now)
    .bind(node_id)
    .bind(expected_rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("재활성화한 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Restored,
        RevisionActor::User,
        None,
        Some("reactivated"),
        now,
    )
    .await?;
    let hash = node_embed_hash(&updated.content, &updated.keywords);
    enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&hash), now).await?;
    tx.commit().await?;
    if updated.pinned || updated.promotion == PromotionState::Shared {
        notify_static_if_relevant(db, &updated, true, StaticMemoryChangeReason::SnapshotChanged).await;
    }
    Ok(updated)
}

/// 규칙 기반 멱등 Upsert (`dedupe_key` 필수):
/// - `memory_tombstones`에 `active = 1 AND reason = 'user_delete'`가 있으면 스킵(사용자 삭제 존중).
/// - `reason = 'game_rollback'` 등 시스템 정리는 재생성 허용.
/// - 동일 스코프 활성 노드가 이미 있고 내용이 같으면 `reinforce`(`rev` 불변), 다르고 열려 있으면 갱신(`rev += 1`), 잠겨 있으면 `memory_proposals` 생성.
pub async fn upsert_dedupe_node(db: &SqlitePool, input: CreateNodeInput) -> Result<DedupeUpsertOutcome> {
    let Some(dk) = input.dedupe_key.clone().filter(|s| !s.trim().is_empty()) else {
        return Err(AppError::validation("upsert_dedupe_node에는 dedupe_key가 필요함", None));
    };
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT t.id
         FROM memory_tombstones t
         JOIN memory_nodes n ON n.id = t.node_id
         WHERE t.character_id = ?1
           AND t.persona_id = ?2
           AND n.origin_scope = ?3
           AND COALESCE(n.conversation_id, '') = COALESCE(?4, '')
           AND COALESCE(n.game_session_id, '') = COALESCE(?5, '')
           AND t.dedupe_key = ?6
           AND t.active = 1
           AND t.reason = 'user_delete'
         LIMIT 1",
    )
    .bind(&input.character_id)
    .bind(&input.persona_id)
    .bind(input.origin_scope.as_str())
    .bind(&input.conversation_id)
    .bind(&input.game_session_id)
    .bind(&dk)
    .fetch_optional(&mut *tx)
    .await?;
    if blocked.is_some() {
        tx.commit().await?;
        return Ok(DedupeUpsertOutcome::SkippedByUserDelete);
    }

    let existing_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM memory_nodes
         WHERE character_id = ?1
           AND persona_id = ?2
           AND origin_scope = ?3
           AND COALESCE(conversation_id, '') = COALESCE(?4, '')
           AND COALESCE(game_session_id, '') = COALESCE(?5, '')
           AND dedupe_key = ?6
           AND lifecycle = 'active'
         LIMIT 1",
    )
    .bind(&input.character_id)
    .bind(&input.persona_id)
    .bind(input.origin_scope.as_str())
    .bind(&input.conversation_id)
    .bind(&input.game_session_id)
    .bind(&dk)
    .fetch_optional(&mut *tx)
    .await?;

    let now = now_ms();
    let Some(eid) = existing_id else {
        let created = insert_node_tx(&mut tx, &input, now).await?;
        tx.commit().await?;
        if created.pinned {
            notify_static_if_relevant(db, &created, false, StaticMemoryChangeReason::PinnedChanged).await;
        }
        return Ok(DedupeUpsertOutcome::Created(created));
    };

    let cur = fetch_node_tx(&mut tx, &eid)
        .await?
        .ok_or_else(|| AppError::internal("기존 dedupe 노드를 읽지 못함"))?;

    if normalized_content_hash(&cur.content) == normalized_content_hash(&input.content) {
        let next_imp = state::reinforced_importance(cur.importance);
        sqlx::query("UPDATE memory_nodes SET reinforce_count = reinforce_count + 1, importance = ?, updated_at = ? WHERE id = ?")
            .bind(next_imp)
            .bind(now)
            .bind(&eid)
            .execute(&mut *tx)
            .await?;
        insert_sources(&mut tx, &eid, &input.source_refs, now).await?;
        let updated = fetch_node_tx(&mut tx, &eid)
            .await?
            .ok_or_else(|| AppError::internal("강화한 dedupe 노드를 읽지 못함"))?;
        tx.commit().await?;
        return Ok(DedupeUpsertOutcome::Reinforced(updated));
    }

    if cur.locked {
        let pid = Uuid::new_v4().to_string();
        let conf = if input.confidence_level == ConfidenceLevel::User {
            ConfidenceLevel::Explicit
        } else {
            input.confidence_level
        };
        let kw_json = serde_json::to_string(&input.keywords).unwrap_or_else(|_| "[]".into());
        let src_json = serde_json::to_string(&input.source_refs).unwrap_or_else(|_| "[]".into());
        let prop_subject = (input.subject_type != cur.subject_type).then_some(input.subject_type);
        sqlx::query(
            "INSERT INTO memory_proposals
             (id, target_node_id, target_rev, kind, proposed_content, proposed_subject_type, proposed_keywords_json, confidence_level, source_refs_json, status, created_at, updated_at)
             VALUES (?, ?, ?, 'updates', ?, ?, ?, ?, ?, 'pending', ?, ?)",
        )
        .bind(&pid)
        .bind(&cur.id)
        .bind(cur.rev)
        .bind(input.content.trim())
        .bind(prop_subject.map(MemorySubjectType::as_str))
        .bind(&kw_json)
        .bind(conf.as_str())
        .bind(&src_json)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let prop = fetch_proposal_tx(&mut tx, &pid)
            .await?
            .ok_or_else(|| AppError::internal("생성한 dedupe 제안을 읽지 못함"))?;
        tx.commit().await?;
        return Ok(DedupeUpsertOutcome::Proposed(prop));
    }

    let kw_json = serde_json::to_string(&input.keywords).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "UPDATE memory_nodes
         SET subject_type = ?, content = ?, prev_content = ?, keywords_json = ?, importance = ?, confidence_level = ?, confidence = ?, rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(input.subject_type.as_str())
    .bind(input.content.trim())
    .bind(&cur.content)
    .bind(&kw_json)
    .bind(input.importance.clamp(0.0, 1.0))
    .bind(input.confidence_level.as_str())
    .bind(input.confidence_level.score())
    .bind(now)
    .bind(&cur.id)
    .bind(cur.rev)
    .execute(&mut *tx)
    .await?;
    insert_sources(&mut tx, &cur.id, &input.source_refs, now).await?;
    mark_pending_proposals_stale(&mut tx, &cur.id, now).await?;
    let updated = fetch_node_tx(&mut tx, &cur.id)
        .await?
        .ok_or_else(|| AppError::internal("갱신한 dedupe 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Edited,
        RevisionActor::Auto,
        input.created_source_seq,
        Some("dedupe_upsert"),
        now,
    )
    .await?;
    let hash = node_embed_hash(&updated.content, &updated.keywords);
    enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&hash), now).await?;
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(db, &updated, was_static, StaticMemoryChangeReason::NodeEdited).await;
    Ok(DedupeUpsertOutcome::Updated(updated))
}

async fn insert_edge_tx(
    tx: &mut Transaction<'_, Sqlite>,
    from_id: &str,
    to_id: &str,
    kind: EdgeKind,
    weight: f64,
    origin: NodeOrigin,
    now: i64,
) -> Result<MemoryEdge> {
    if from_id == to_id {
        return Err(AppError::validation("자기 자신으로 엣지를 연결할 수 없음", None));
    }
    let id = Uuid::new_v4().to_string();
    let w = weight.clamp(0.0, 1.0);
    sqlx::query(
        "INSERT INTO memory_edges (id, from_id, to_id, kind, weight, origin, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(from_id, to_id, kind) DO UPDATE SET
           weight = excluded.weight,
           origin = excluded.origin,
           updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(from_id)
    .bind(to_id)
    .bind(kind.as_str())
    .bind(w)
    .bind(origin.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    let row = sqlx::query("SELECT * FROM memory_edges WHERE from_id = ? AND to_id = ? AND kind = ?")
        .bind(from_id)
        .bind(to_id)
        .bind(kind.as_str())
        .fetch_one(&mut **tx)
        .await?;
    let k: String = row.try_get("kind")?;
    let o: String = row.try_get("origin")?;
    Ok(MemoryEdge {
        id: row.try_get("id")?,
        from_id: row.try_get("from_id")?,
        to_id: row.try_get("to_id")?,
        kind: EdgeKind::parse(&k).ok_or_else(|| AppError::internal(format!("알 수 없는 edge kind: {k}")))?,
        weight: row.try_get("weight")?,
        origin: NodeOrigin::parse(&o).ok_or_else(|| AppError::internal(format!("알 수 없는 origin: {o}")))?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn upsert_edge(db: &SqlitePool, from_id: &str, to_id: &str, kind: EdgeKind, weight: f64, origin: NodeOrigin) -> Result<MemoryEdge> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let edge = insert_edge_tx(&mut tx, from_id, to_id, kind, weight, origin, now_ms()).await?;
    tx.commit().await?;
    Ok(edge)
}

pub async fn get_cursor(db: &SqlitePool, scope: MemoryScope, owner_key: &str) -> Result<Option<ExtractCursor>> {
    let row = sqlx::query("SELECT * FROM memory_extract_cursors WHERE scope = ? AND owner_key = ?")
        .bind(scope.as_str())
        .bind(owner_key)
        .fetch_optional(db)
        .await?;
    let Some(r) = row else { return Ok(None) };
    let s: String = r.try_get("scope")?;
    Ok(Some(ExtractCursor {
        scope: MemoryScope::parse(&s).ok_or_else(|| AppError::internal(format!("알 수 없는 scope: {s}")))?,
        owner_key: r.try_get("owner_key")?,
        timeline_epoch: r.try_get("timeline_epoch")?,
        last_extracted_seq: r.try_get("last_extracted_seq")?,
        last_extracted_id: r.try_get("last_extracted_id")?,
        last_extracted_at: r.try_get("last_extracted_at")?,
        updated_at: r.try_get("updated_at")?,
    }))
}

pub async fn advance_cursor(db: &SqlitePool, scope: MemoryScope, owner_key: &str, seq: i64, message_id: Option<&str>) -> Result<ExtractCursor> {
    let now = now_ms();
    sqlx::query(
        "INSERT INTO memory_extract_cursors (scope, owner_key, timeline_epoch, last_extracted_seq, last_extracted_id, last_extracted_at, updated_at)
         VALUES (?, ?, 0, ?, ?, ?, ?)
         ON CONFLICT(scope, owner_key) DO UPDATE SET
           last_extracted_seq = excluded.last_extracted_seq,
           last_extracted_id = excluded.last_extracted_id,
           last_extracted_at = excluded.last_extracted_at,
           updated_at = excluded.updated_at",
    )
    .bind(scope.as_str())
    .bind(owner_key)
    .bind(seq)
    .bind(message_id)
    .bind(now)
    .bind(now)
    .execute(db)
    .await?;
    get_cursor(db, scope, owner_key)
        .await?
        .ok_or_else(|| AppError::internal("갱신한 커서를 읽지 못함"))
}

/// Read-Side 최종 진실 검증 (`memory.db` 후보를 반환하기 직전 `app.db`에서 `lifecycle = 'active'`만 통과시킨다).
/// 입력 순서를 그대로 유지하며, `app.db`에 없거나 `superseded`/`tombstoned`된 유령 ID를 배치 조회로 걸러낸다(N+1 제거).
pub async fn filter_verified_active_nodes(db: &SqlitePool, candidate_ids: &[String]) -> Result<Vec<MemoryNode>> {
    if candidate_ids.is_empty() {
        return Ok(vec![]);
    }
    let mut unique_ids: Vec<String> = Vec::with_capacity(candidate_ids.len());
    let mut seen = HashSet::new();
    for id in candidate_ids {
        if seen.insert(id.as_str()) {
            unique_ids.push(id.clone());
        }
    }

    let mut tx = db.begin().await?;
    let mut active_map: HashMap<String, MemoryNode> = HashMap::new();
    for chunk in unique_ids.chunks(400) {
        let placeholders = std::iter::repeat_n("?", chunk.len()).collect::<Vec<_>>().join(", ");
        let sql = format!("SELECT * FROM memory_nodes WHERE lifecycle = 'active' AND id IN ({placeholders})");
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for id in chunk {
            q = q.bind(id);
        }
        let rows = q.fetch_all(&mut *tx).await?;
        let found_ids: Vec<String> = rows.iter().filter_map(|r| r.try_get::<String, _>("id").ok()).collect();
        let mut sources_map = load_sources_batch(&mut tx, &found_ids).await?;
        for r in rows {
            let id: String = r.try_get("id")?;
            let sources = sources_map.remove(&id).unwrap_or_default();
            active_map.insert(id, row_to_node(&r, sources)?);
        }
    }
    tx.commit().await?;

    let mut out = Vec::with_capacity(active_map.len());
    for id in unique_ids {
        if let Some(node) = active_map.remove(&id) {
            out.push(node);
        }
    }
    Ok(out)
}

/// 핀(`pinned`)·잠금(`locked`) 플래그 변경 (의미적 상태 변경 → 원자적 CAS `rev += 1`)
pub async fn set_flags(db: &SqlitePool, node_id: &str, expected_rev: i64, pinned: Option<bool>, locked: Option<bool>) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    if cur.lifecycle == NodeLifecycle::Tombstoned {
        return Err(AppError::validation("삭제된 노드의 플래그는 바꿀 수 없음", None));
    }
    let next_pinned = pinned.unwrap_or(cur.pinned);
    let next_locked = locked.unwrap_or(cur.locked);
    let now = now_ms();
    let r = sqlx::query("UPDATE memory_nodes SET pinned = ?, locked = ?, rev = rev + 1, updated_at = ? WHERE id = ? AND rev = ?")
        .bind(i64::from(next_pinned))
        .bind(i64::from(next_locked))
        .bind(now)
        .bind(node_id)
        .bind(expected_rev)
        .execute(&mut *tx)
        .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("플래그를 바꾼 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Edited,
        RevisionActor::User,
        None,
        Some("flags_changed"),
        now,
    )
    .await?;
    tx.commit().await?;
    if cur.pinned != updated.pinned {
        notify_static_if_relevant(db, &updated, cur.pinned, StaticMemoryChangeReason::PinnedChanged).await;
    }
    Ok(updated)
}

/// 원본 변경됨(`source_stale`) 표시만 해제 (`rev`를 올리지 않음)
pub async fn clear_source_stale(db: &SqlitePool, node_id: &str) -> Result<MemoryNode> {
    let now = now_ms();
    sqlx::query("UPDATE memory_nodes SET source_stale = 0, updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(node_id)
        .execute(db)
        .await?;
    get_node(db, node_id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("기억 노드를 찾을 수 없음: {node_id}")))
}

/// 특정 대화에 속한 노드들의 대기 중(`pending`) 제안 목록 조회
pub async fn list_pending_proposals_for_conversation(db: &SqlitePool, conversation_id: &str) -> Result<Vec<MemoryProposal>> {
    let mut tx = db.begin().await?;
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT p.id
         FROM memory_proposals p
         JOIN memory_nodes n ON n.id = p.target_node_id
         WHERE n.conversation_id = ? AND p.status = 'pending'
         ORDER BY p.created_at DESC",
    )
    .bind(conversation_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut out = Vec::with_capacity(ids.len());
    for pid in ids {
        if let Some(p) = fetch_proposal_tx(&mut tx, &pid).await? {
            out.push(p);
        }
    }
    tx.commit().await?;
    Ok(out)
}

/// 특정 노드의 전체 변경 이력(`memory_node_revisions`)을 `rev ASC` 순으로 조회
pub async fn list_revisions(db: &SqlitePool, node_id: &str) -> Result<Vec<MemoryNodeRevision>> {
    let rows = sqlx::query("SELECT * FROM memory_node_revisions WHERE node_id = ? ORDER BY rev ASC")
        .bind(node_id)
        .fetch_all(db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let ev_s: String = r.try_get("event_kind")?;
        let actor_s: String = r.try_get("actor")?;
        let scope_s: String = r.try_get("source_scope")?;
        out.push(MemoryNodeRevision {
            id: r.try_get("id")?,
            node_id: r.try_get("node_id")?,
            rev: r.try_get("rev")?,
            event_kind: RevisionEventKind::parse(&ev_s).ok_or_else(|| AppError::internal(format!("알 수 없는 event_kind: {ev_s}")))?,
            actor: RevisionActor::parse(&actor_s).ok_or_else(|| AppError::internal(format!("알 수 없는 actor: {actor_s}")))?,
            source_scope: MemoryScope::parse(&scope_s).ok_or_else(|| AppError::internal(format!("알 수 없는 source_scope: {scope_s}")))?,
            source_container_id: r.try_get("source_container_id")?,
            timeline_epoch: r.try_get("timeline_epoch")?,
            rolled_back: r.try_get::<i64, _>("rolled_back")? != 0,
            source_seq: r.try_get("source_seq")?,
            before_json: r.try_get("before_json")?,
            after_json: r.try_get("after_json")?,
            reason: r.try_get("reason")?,
            created_at: r.try_get("created_at")?,
            updated_at: r.try_get("updated_at")?,
        });
    }
    Ok(out)
}

/// 특정 과거 리비전(`target_rev`)의 스냅샷 내용으로 되돌리기 (원자적 CAS로 `rev += 1`, `event_kind = 'reverted'`)
pub async fn revert_to_revision(db: &SqlitePool, node_id: &str, expected_rev: i64, target_rev: i64) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    if cur.lifecycle == NodeLifecycle::Tombstoned {
        return Err(AppError::validation("삭제된 노드는 되돌릴 수 없음 — 먼저 복원하세요", None));
    }
    let after_json: Option<String> = sqlx::query_scalar("SELECT after_json FROM memory_node_revisions WHERE node_id = ?1 AND rev = ?2")
        .bind(node_id)
        .bind(target_rev)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(after_json) = after_json else {
        return Err(AppError::not_found(format!("리비전 rev={target_rev}을 찾을 수 없음")));
    };
    let v: serde_json::Value = serde_json::from_str(&after_json).map_err(|e| AppError::internal(format!("리비전 스냅샷 파싱 실패: {e}")))?;
    let content = v
        .get("content")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::internal("리비전 스냅샷에 content가 없음"))?;
    let kw_json = if let Some(arr) = v.get("keywords").and_then(serde_json::Value::as_array) {
        serde_json::to_string(arr).unwrap_or_else(|_| "[]".into())
    } else if let Some(raw) = v.get("keywordsJson").and_then(serde_json::Value::as_str) {
        raw.to_string()
    } else {
        "[]".into()
    };
    let node_type = v
        .get("nodeType")
        .or_else(|| v.get("node_type"))
        .and_then(serde_json::Value::as_str)
        .and_then(MemoryType::parse)
        .unwrap_or(cur.node_type);
    let subject_type = v
        .get("subjectType")
        .or_else(|| v.get("subject_type"))
        .and_then(serde_json::Value::as_str)
        .and_then(MemorySubjectType::parse)
        .unwrap_or(cur.subject_type);
    let pinned = match v.get("pinned") {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => cur.pinned,
    };
    let locked = match v.get("locked") {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => cur.locked,
    };

    let now = now_ms();
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET node_type = ?, subject_type = ?, content = ?, prev_content = ?, keywords_json = ?, pinned = ?, locked = ?, rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(node_type.as_str())
    .bind(subject_type.as_str())
    .bind(content)
    .bind(&cur.content)
    .bind(&kw_json)
    .bind(i64::from(pinned))
    .bind(i64::from(locked))
    .bind(now)
    .bind(node_id)
    .bind(expected_rev)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        let actual: Option<i64> = sqlx::query_scalar("SELECT rev FROM memory_nodes WHERE id = ?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await?;
        return Err(rev_conflict_err(node_id, expected_rev, actual));
    }
    mark_pending_proposals_stale(&mut tx, node_id, now).await?;
    let updated = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("되돌린 노드를 읽지 못함"))?;
    record_revision_tx(
        &mut tx,
        Some(&cur),
        &updated,
        RevisionEventKind::Reverted,
        RevisionActor::User,
        None,
        Some(&format!("revert_to_rev:{target_rev}")),
        now,
    )
    .await?;
    let prev_hash = node_embed_hash(&cur.content, &cur.keywords);
    let next_hash = node_embed_hash(&updated.content, &updated.keywords);
    if prev_hash != next_hash {
        enqueue_outbox_tx(&mut tx, &updated.id, OutboxOp::Upsert, Some(&next_hash), now).await?;
    }
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    let reason = if cur.pinned != updated.pinned {
        StaticMemoryChangeReason::PinnedChanged
    } else if prev_hash == next_hash && cur.subject_type != updated.subject_type {
        StaticMemoryChangeReason::NodeReclassified
    } else {
        StaticMemoryChangeReason::NodeEdited
    };
    notify_static_if_relevant(db, &updated, was_static, reason).await;
    Ok(updated)
}
