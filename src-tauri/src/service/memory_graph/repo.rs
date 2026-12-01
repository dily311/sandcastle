//! 기억 그래프 SQLite 저장소 CRUD 및 원자적 CAS 트랜잭션 (5-P-1, ADR-042).
//!
//! - 모든 의미적 변경은 `BEGIN IMMEDIATE` 트랜잭션 안에서 단일
//!   `UPDATE memory_nodes SET ..., rev = rev + 1 WHERE id = ?1 AND rev = ?2` (`rows_affected() == 1`)로 CAS를 수행한다.
//! - `reinforce_node`는 `rev`를 올리지 않으므로 잠긴 노드의 대기 중인 `memory_proposals.target_rev` CAS를 깨지 않는다.
//! - `filter_verified_active_nodes`는 `memory.db` 후보를 반환하기 직전 `app.db`에서 `lifecycle = 'active'`를 최종 확인한다.

use std::collections::HashSet;

use chrono::Utc;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

use crate::error::{AppError, ErrorCode, Result};

use super::{
    normalized_content_hash, state,
    static_block::{self, StaticMemoryChangeReason},
    ConfidenceLevel, EdgeKind, ExtractCursor, MemoryEdge, MemoryFrame, MemoryNode, MemoryProposal, MemoryScope, MemoryTombstone, MemoryType, NodeLifecycle,
    NodeOrigin, PromotionState, ProposalKind, ProposalStatus, RestoreConflictPolicy, SourceRef, TombstoneReason,
};

fn notify_static_if_relevant(node: &MemoryNode, was_static: bool, reason: StaticMemoryChangeReason) {
    let is_shared =
        node.promotion == PromotionState::Shared || matches!(reason, StaticMemoryChangeReason::SharedPromoted | StaticMemoryChangeReason::SharedDemoted);
    let is_pinned = node.pinned || reason == StaticMemoryChangeReason::PinnedChanged;
    if is_shared {
        static_block::invalidate_all_with_reason(reason);
    } else if is_pinned || was_static {
        static_block::invalidate_conversation(node.conversation_id.as_deref(), reason);
    }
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
    pub node_type: MemoryType,
    pub content: String,
    pub keywords: Vec<String>,
    pub source_refs: Vec<SourceRef>,
    pub created_source_seq: Option<i64>,
    pub importance: f64,
    pub confidence_level: ConfidenceLevel,
    pub valid_from_real: Option<i64>,
    pub valid_from_story: Option<String>,
    pub expires_at_real: Option<i64>,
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
}

#[derive(Debug, Clone)]
pub struct EditNodeInput {
    pub node_id: String,
    pub expected_rev: i64,
    pub content: String,
    pub keywords: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct SupersedeInput {
    pub target_node_id: String,
    pub expected_rev: i64,
    pub edge_kind: ProposalKind,
    pub new_node: CreateNodeInput,
    pub valid_until_real: Option<i64>,
    pub valid_until_story: Option<String>,
    /// 자동 추출 경로면 `locked == true` 노드 직접 대체 금지
    pub by_user: bool,
}

#[derive(Debug, Clone)]
pub struct ProposeUpdateInput {
    pub target_node_id: String,
    pub kind: ProposalKind,
    pub proposed_content: String,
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

async fn insert_node_tx(tx: &mut Transaction<'_, Sqlite>, input: &CreateNodeInput, now: i64) -> Result<MemoryNode> {
    let id = Uuid::new_v4().to_string();
    let content = input.content.trim();
    if content.is_empty() {
        return Err(AppError::validation("기억 내용은 비어 있을 수 없음", None));
    }
    let kw_json = serde_json::to_string(&input.keywords).unwrap_or_else(|_| "[]".into());
    let confidence = input.confidence_level.score();
    let importance = input.importance.clamp(0.0, 1.0);

    sqlx::query(
        "INSERT INTO memory_nodes (
           id, character_id, persona_id, conversation_id, game_session_id,
           origin_scope, frame, dedupe_key,
           lifecycle, superseded_by, promotion, source_stale,
           node_type, content, keywords_json, created_source_seq,
           importance, confidence_level, confidence, reinforce_count,
           valid_from_real, valid_until_real, valid_from_story, valid_until_story, expires_at_real, decay,
           pinned, locked, origin, rev, prev_content,
           created_at, updated_at, last_recalled_at, recall_count, canvas_x, canvas_y, origin_node_id
         ) VALUES (
           ?, ?, ?, ?, ?,
           ?, ?, ?,
           'active', NULL, 'local', 0,
           ?, ?, ?, ?,
           ?, ?, ?, 0,
           ?, NULL, ?, NULL, ?, ?,
           ?, ?, ?, 0, NULL,
           ?, ?, NULL, 0, NULL, NULL, NULL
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
    .bind(input.node_type.as_str())
    .bind(content)
    .bind(&kw_json)
    .bind(input.created_source_seq)
    .bind(importance)
    .bind(input.confidence_level.as_str())
    .bind(confidence)
    .bind(input.valid_from_real)
    .bind(&input.valid_from_story)
    .bind(input.expires_at_real)
    .bind(input.decay.max(0.0))
    .bind(i64::from(input.pinned))
    .bind(i64::from(input.locked))
    .bind(input.origin.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    insert_sources(tx, &id, &input.source_refs, now).await?;
    fetch_node_tx(tx, &id)
        .await?
        .ok_or_else(|| AppError::internal("방금 생성한 기억 노드를 읽지 못함"))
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
    if node.pinned {
        notify_static_if_relevant(&node, false, StaticMemoryChangeReason::PinnedChanged);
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
         ORDER BY created_at ASC, id ASC",
    )
    .bind(&filter.character_id)
    .bind(filter.persona_id.as_deref())
    .bind(filter.conversation_id.as_deref())
    .bind(filter.game_session_id.as_deref())
    .bind(filter.lifecycle.map(NodeLifecycle::as_str))
    .bind(filter.promotion.map(PromotionState::as_str))
    .bind(filter.frame.map(MemoryFrame::as_str))
    .fetch_all(&mut *tx)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.try_get("id")?;
        let sources = load_sources(&mut tx, &id).await?;
        out.push(row_to_node(&r, sources)?);
    }
    tx.commit().await?;
    Ok(out)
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
    let kw_json = serde_json::to_string(input.keywords.as_ref().unwrap_or(&cur.keywords)).unwrap_or_else(|_| "[]".into());
    let pinned = input.pinned.unwrap_or(cur.pinned);
    let locked = input.locked.unwrap_or(true);

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET content = ?,
             prev_content = ?,
             keywords_json = ?,
             origin = 'user',
             confidence_level = 'user',
             confidence = 1.0,
             pinned = ?,
             locked = ?,
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ?",
    )
    .bind(content)
    .bind(&cur.content)
    .bind(&kw_json)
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
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    let reason = if cur.pinned != updated.pinned {
        StaticMemoryChangeReason::PinnedChanged
    } else {
        StaticMemoryChangeReason::NodeEdited
    };
    notify_static_if_relevant(&updated, was_static, reason);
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
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(&updated, was_static, StaticMemoryChangeReason::NodeEdited);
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

/// 비파괴 대체 (`Active -> Superseded`): 새 노드 생성 + 엣지 연결 + 기존 노드 원자적 CAS 전이
pub async fn supersede_node(db: &SqlitePool, input: SupersedeInput) -> Result<(MemoryNode, MemoryNode, MemoryEdge)> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(old) = fetch_node_tx(&mut tx, &input.target_node_id).await? else {
        return Err(rev_conflict_err(&input.target_node_id, input.expected_rev, None));
    };
    if !input.by_user {
        state::assert_unlocked_for_auto(old.locked)?;
    }
    let now = now_ms();
    let created = insert_node_tx(&mut tx, &input.new_node, now).await?;
    let snap = state::transition_supersede(
        &old.id,
        old.lifecycle,
        &created.id,
        input.valid_until_real.or(Some(now)),
        input.valid_until_story,
    )?;

    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = 'superseded',
             superseded_by = ?,
             valid_until_real = ?,
             valid_until_story = ?,
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'active'",
    )
    .bind(&snap.superseded_by)
    .bind(snap.valid_until_real)
    .bind(&snap.valid_until_story)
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
    tx.commit().await?;
    let was_static = old.pinned || old.promotion == PromotionState::Shared || created.pinned;
    notify_static_if_relevant(&old_after, was_static, StaticMemoryChangeReason::NodeEdited);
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
         (id, target_node_id, target_rev, kind, proposed_content, proposed_keywords_json, confidence_level, source_refs_json, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
    )
    .bind(&id)
    .bind(&target.id)
    .bind(target.rev)
    .bind(input.kind.as_str())
    .bind(content)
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
    Ok(Some(MemoryProposal {
        id: r.try_get("id")?,
        target_node_id: r.try_get("target_node_id")?,
        target_rev: r.try_get("target_rev")?,
        kind: ProposalKind::parse(&kind_s).ok_or_else(|| AppError::internal(format!("알 수 없는 proposal kind: {kind_s}")))?,
        proposed_content: r.try_get("proposed_content")?,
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

    let new_input = CreateNodeInput {
        character_id: target.character_id.clone(),
        persona_id: target.persona_id.clone(),
        conversation_id: target.conversation_id.clone(),
        game_session_id: target.game_session_id.clone(),
        origin_scope: target.origin_scope,
        frame: target.frame,
        dedupe_key: None,
        node_type: target.node_type,
        content: prop.proposed_content.clone(),
        keywords: if prop.proposed_keywords.is_empty() {
            target.keywords.clone()
        } else {
            prop.proposed_keywords.clone()
        },
        source_refs: prop.source_refs.clone(),
        created_source_seq: target.created_source_seq,
        importance: target.importance,
        confidence_level: prop.confidence_level,
        valid_from_real: Some(now),
        valid_from_story: None,
        expires_at_real: target.expires_at_real,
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
             rev = rev + 1,
             updated_at = ?
         WHERE id = ? AND rev = ? AND lifecycle = 'active'",
    )
    .bind(&snap.superseded_by)
    .bind(snap.valid_until_real)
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
    tx.commit().await?;
    let was_static = target.pinned || target.promotion == PromotionState::Shared || created.pinned;
    notify_static_if_relevant(&target_after, was_static, StaticMemoryChangeReason::NodeEdited);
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
    tx.commit().await?;
    if next == PromotionState::Shared && cur.promotion != PromotionState::Shared {
        notify_static_if_relevant(&updated, true, StaticMemoryChangeReason::SharedPromoted);
    } else if cur.promotion == PromotionState::Shared && next != PromotionState::Shared {
        notify_static_if_relevant(&updated, true, StaticMemoryChangeReason::SharedDemoted);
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

    mark_pending_proposals_stale(&mut tx, node_id, now).await?;
    let node_after = fetch_node_tx(&mut tx, node_id)
        .await?
        .ok_or_else(|| AppError::internal("삭제한 노드를 읽지 못함"))?;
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
    notify_static_if_relevant(&node_after, was_static, StaticMemoryChangeReason::NodeDeleted);
    Ok((node_after, tomb))
}

/// 복원 (`Tombstoned -> prev_lifecycle`):
/// - `Superseded`였던 노드는 `Superseded` + `superseded_by` 그대로 복원(부활 금지).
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
    let prev_lc = NodeLifecycle::parse(&prev_lc_s).ok_or_else(|| AppError::internal(format!("알 수 없는 prev_lifecycle: {prev_lc_s}")))?;
    let prev_sup: Option<String> = tr.try_get("prev_superseded_by")?;
    let prev_until_real: Option<i64> = tr.try_get("prev_valid_until_real")?;
    let prev_until_story: Option<String> = tr.try_get("prev_valid_until_story")?;

    let snap = state::transition_restore(cur.lifecycle, prev_lc, prev_sup, prev_until_real, prev_until_story)?;
    let now = now_ms();

    // Active 복원 시 동일 스코프 dedupe_key 충돌 검사
    if snap.lifecycle == NodeLifecycle::Active {
        if let Some(dk) = cur.dedupe_key.as_deref() {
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
            .fetch_optional(&mut *tx)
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
                        .execute(&mut *tx)
                        .await?;
                        insert_edge_tx(&mut tx, node_id, &existing_id, EdgeKind::Updates, 1.0, NodeOrigin::User, now).await?;
                    }
                }
            }
        }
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
    tx.commit().await?;
    if restored.lifecycle == NodeLifecycle::Active && (restored.pinned || restored.promotion == PromotionState::Shared) {
        notify_static_if_relevant(&restored, true, StaticMemoryChangeReason::SnapshotChanged);
    }
    Ok(restored)
}

/// 명시적 재활성화 (`Superseded -> Active`, 사용자 요청 전용)
pub async fn reactivate_superseded(db: &SqlitePool, node_id: &str, expected_rev: i64) -> Result<MemoryNode> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let Some(cur) = fetch_node_tx(&mut tx, node_id).await? else {
        return Err(rev_conflict_err(node_id, expected_rev, None));
    };
    let snap = state::transition_reactivate_superseded(cur.lifecycle)?;
    let now = now_ms();
    let r = sqlx::query(
        "UPDATE memory_nodes
         SET lifecycle = ?, superseded_by = NULL, valid_until_real = NULL, valid_until_story = NULL, rev = rev + 1, updated_at = ?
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
    tx.commit().await?;
    if updated.pinned || updated.promotion == PromotionState::Shared {
        notify_static_if_relevant(&updated, true, StaticMemoryChangeReason::SnapshotChanged);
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
            notify_static_if_relevant(&created, false, StaticMemoryChangeReason::PinnedChanged);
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
        sqlx::query(
            "INSERT INTO memory_proposals
             (id, target_node_id, target_rev, kind, proposed_content, proposed_keywords_json, confidence_level, source_refs_json, status, created_at, updated_at)
             VALUES (?, ?, ?, 'updates', ?, ?, ?, ?, 'pending', ?, ?)",
        )
        .bind(&pid)
        .bind(&cur.id)
        .bind(cur.rev)
        .bind(input.content.trim())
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
         SET content = ?, prev_content = ?, keywords_json = ?, importance = ?, confidence_level = ?, confidence = ?, rev = rev + 1, updated_at = ?
         WHERE id = ? AND rev = ?",
    )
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
    tx.commit().await?;
    let was_static = cur.pinned || cur.promotion == PromotionState::Shared;
    notify_static_if_relevant(&updated, was_static, StaticMemoryChangeReason::NodeEdited);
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

pub async fn delete_edge(db: &SqlitePool, edge_id: &str) -> Result<bool> {
    let r = sqlx::query("DELETE FROM memory_edges WHERE id = ?").bind(edge_id).execute(db).await?;
    Ok(r.rows_affected() > 0)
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
/// 입력 순서를 그대로 유지하며, `app.db`에 없거나 `superseded`/`tombstoned`된 유령 ID를 걸러낸다.
pub async fn filter_verified_active_nodes(db: &SqlitePool, candidate_ids: &[String]) -> Result<Vec<MemoryNode>> {
    if candidate_ids.is_empty() {
        return Ok(vec![]);
    }
    let mut tx = db.begin().await?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in candidate_ids {
        if !seen.insert(id.as_str()) {
            continue;
        }
        if let Some(node) = fetch_node_tx(&mut tx, id).await? {
            if node.lifecycle == NodeLifecycle::Active {
                out.push(node);
            }
        }
    }
    tx.commit().await?;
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
    tx.commit().await?;
    if cur.pinned != updated.pinned {
        notify_static_if_relevant(&updated, cur.pinned, StaticMemoryChangeReason::PinnedChanged);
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
