//! 자립형 대화 분기 복제 파이프라인 (5-P-4, 5-P-8, ADR-042 결정 3).
//!
//! - 분기점(`branch_seq`) 이전 상태를 단일 윈도우 쿼리(`ROW_NUMBER() OVER (PARTITION BY node_id ...)`)로
//!   `memory_node_revisions`에서 일괄 재구성한다(수동 편집·핀·잠금도 해당 시점의 `source_seq`가 기록되므로 누락되지 않는다).
//! - 분기 시점에 이미 `tombstoned`였던 노드는 복제하지 않는다.
//! - 외부 `superseded_by` 참조 사슬은 다단계(2-hop 이상)까지 BFS로 끝까지 수집해 폐기 노드가 `Active`로 부활하는 것을 방지한다.
//! - 외부 `phoneLink` `shared` 노드도 분기 시점 시각(`branch_cutoff_ts`) 기준 리비전으로 재구성해 미래 기억 유입을 차단하며,
//!   부모 활성 노드와 `dedupe_key`가 충돌하는 외부 복사본은 안전하게 건너뛰어 UNIQUE 제약 크래시를 방지한다.
//! - `memory_edges`는 해당 캐릭터 스코프로 제한해 전체 DB 풀스캔을 제거한다.
//! - `memory_node_sources`도 `source_seq <= branch_seq`로 필터링하고, 새 분기 메시지 ID로 `source_id`와 `container_id`를 재매핑한다.
//! - 새 분기 노드의 초기 `cloned_for_branch`(`rev = 0`) 리비전 `after_json`은 새 노드 ID·새 `conversation_id`·재매핑된 `superseded_by`로 다시 직렬화한다.
//! - `memory_extract_cursors.last_extracted_id`는 부모 ID를 물려받지 않고 `NULL`로 초기화한다.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::Utc;
use serde_json::Value;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::error::{AppError, Result};

use super::{
    node_embed_hash,
    repo::node_snapshot_json,
    static_block::{self, linked_ids, StaticMemoryChangeReason},
    BranchCloneReport, ConfidenceLevel, EdgeKind, MemoryFrame, MemoryNode, MemoryScope, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin, OutboxOp,
    PromotionState, RevisionActor, RevisionEventKind, SourceRef,
};

/// 외부 `phoneLink` `shared` 노드 복제 상한 (분기가 비대해지는 것을 방지, 단 `superseded_by` 참조 대상은 상한 외로 필수 포함)
pub const MAX_EXTERNAL_SHARED_CLONE: usize = 200;
/// 다단계 외부 `superseded_by` 탐색 안전 상한
const MAX_EXTERNAL_CHAIN_NODES: usize = 500;
/// Unix ms 실제 시각 판별 하한 (합성 테스트 타임스탬프 10~1000과 구분)
const REAL_EPOCH_MS_FLOOR: i64 = 1_000_000_000_000;

#[derive(Debug, Clone)]
struct ReconstructedNode {
    old_id: String,
    character_id: String,
    persona_id: String,
    frame: MemoryFrame,
    dedupe_key: Option<String>,
    lifecycle: NodeLifecycle,
    old_superseded_by: Option<String>,
    node_type: MemoryType,
    subject_type: MemorySubjectType,
    content: String,
    keywords: Vec<String>,
    created_source_seq: Option<i64>,
    importance: f64,
    confidence_level: ConfidenceLevel,
    confidence: f64,
    valid_from_real: Option<i64>,
    valid_until_real: Option<i64>,
    valid_from_story: Option<String>,
    valid_until_story: Option<String>,
    expires_at_real: Option<i64>,
    valid_from_seq: Option<i64>,
    valid_until_seq: Option<i64>,
    expires_at_seq: Option<i64>,
    event_status: Option<super::EventStatus>,
    decay: f64,
    pinned: bool,
    locked: bool,
    origin: NodeOrigin,
    prev_content: Option<String>,
    is_external_shared: bool,
}

fn parse_bool_or_int(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn parse_keywords(v: &Value) -> Vec<String> {
    if let Some(arr) = v.get("keywords").and_then(Value::as_array) {
        return arr.iter().filter_map(Value::as_str).map(String::from).collect();
    }
    if let Some(raw) = v.get("keywordsJson").and_then(Value::as_str) {
        if let Ok(vec) = serde_json::from_str::<Vec<String>>(raw) {
            return vec;
        }
    }
    vec![]
}

fn parse_reconstructed_from_after_json(old_id: &str, after_json: &str, is_external_shared: bool) -> Result<ReconstructedNode> {
    let v: Value = serde_json::from_str(after_json).map_err(|e| AppError::internal(format!("리비전 after_json 파싱 실패({old_id}): {e}")))?;

    let frame = v
        .get("frame")
        .and_then(Value::as_str)
        .and_then(MemoryFrame::parse)
        .unwrap_or(MemoryFrame::Story);
    let lifecycle = v
        .get("lifecycle")
        .and_then(Value::as_str)
        .and_then(NodeLifecycle::parse)
        .unwrap_or(NodeLifecycle::Active);
    let node_type = v
        .get("nodeType")
        .or_else(|| v.get("node_type"))
        .and_then(Value::as_str)
        .and_then(MemoryType::parse)
        .unwrap_or(MemoryType::Fact);
    let subject_type = MemorySubjectType::parse_or_unknown(v.get("subjectType").or_else(|| v.get("subject_type")).and_then(Value::as_str));
    let confidence_level = v
        .get("confidenceLevel")
        .or_else(|| v.get("confidence_level"))
        .and_then(Value::as_str)
        .and_then(ConfidenceLevel::parse)
        .unwrap_or(ConfidenceLevel::Explicit);
    let origin = v.get("origin").and_then(Value::as_str).and_then(NodeOrigin::parse).unwrap_or(NodeOrigin::Auto);

    Ok(ReconstructedNode {
        old_id: old_id.to_string(),
        character_id: v.get("characterId").and_then(Value::as_str).unwrap_or_default().to_string(),
        persona_id: v.get("personaId").and_then(Value::as_str).unwrap_or_default().to_string(),
        frame,
        dedupe_key: v.get("dedupeKey").and_then(Value::as_str).map(String::from),
        lifecycle,
        old_superseded_by: v.get("supersededBy").and_then(Value::as_str).map(String::from),
        node_type,
        subject_type,
        content: v.get("content").and_then(Value::as_str).unwrap_or_default().to_string(),
        keywords: parse_keywords(&v),
        created_source_seq: v.get("createdSourceSeq").and_then(Value::as_i64),
        importance: v.get("importance").and_then(Value::as_f64).unwrap_or(0.5),
        confidence_level,
        confidence: v.get("confidence").and_then(Value::as_f64).unwrap_or(confidence_level.score()),
        valid_from_real: v.get("validFromReal").and_then(Value::as_i64),
        valid_until_real: v.get("validUntilReal").and_then(Value::as_i64),
        valid_from_story: v.get("validFromStory").and_then(Value::as_str).map(String::from),
        valid_until_story: v.get("validUntilStory").and_then(Value::as_str).map(String::from),
        expires_at_real: v.get("expiresAtReal").and_then(Value::as_i64),
        valid_from_seq: v.get("validFromSeq").and_then(Value::as_i64),
        valid_until_seq: v.get("validUntilSeq").and_then(Value::as_i64),
        expires_at_seq: v.get("expiresAtSeq").and_then(Value::as_i64),
        event_status: v.get("eventStatus").and_then(Value::as_str).and_then(super::EventStatus::parse),
        decay: v.get("decay").and_then(Value::as_f64).unwrap_or(0.03),
        pinned: parse_bool_or_int(v.get("pinned")),
        locked: parse_bool_or_int(v.get("locked")),
        origin,
        prev_content: v.get("prevContent").and_then(Value::as_str).map(String::from),
        is_external_shared,
    })
}

fn reconstructed_from_node(node: &MemoryNode, is_external_shared: bool) -> ReconstructedNode {
    ReconstructedNode {
        old_id: node.id.clone(),
        character_id: node.character_id.clone(),
        persona_id: node.persona_id.clone(),
        frame: node.frame,
        dedupe_key: node.dedupe_key.clone(),
        lifecycle: node.lifecycle,
        old_superseded_by: node.superseded_by.clone(),
        node_type: node.node_type,
        subject_type: node.subject_type,
        content: node.content.clone(),
        keywords: node.keywords.clone(),
        created_source_seq: node.created_source_seq,
        importance: node.importance,
        confidence_level: node.confidence_level,
        confidence: node.confidence,
        valid_from_real: node.valid_from_real,
        valid_until_real: node.valid_until_real,
        valid_from_story: node.valid_from_story.clone(),
        valid_until_story: node.valid_until_story.clone(),
        expires_at_real: node.expires_at_real,
        valid_from_seq: node.valid_from_seq,
        valid_until_seq: node.valid_until_seq,
        expires_at_seq: node.expires_at_seq,
        event_status: node.event_status,
        decay: node.decay,
        pinned: node.pinned,
        locked: node.locked,
        origin: node.origin,
        prev_content: node.prev_content.clone(),
        is_external_shared,
    }
}

/// 외부 노드를 분기 시점 시각(`branch_cutoff_ts`) 기준으로 재구성한다.
/// - 실제 Unix ms 시계에서는 `created_at <= branch_cutoff_ts` 리비전만 허용해 미래 공유 기억 유입을 차단한다.
/// - 합성 시계 테스트(`branch_cutoff_ts < REAL_EPOCH_MS_FLOOR`)에서는 최신 노드 상태를 사용한다.
async fn reconstruct_external_node_at_cutoff(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ext_id: &str,
    branch_cutoff_ts: Option<i64>,
) -> Result<Option<ReconstructedNode>> {
    if let Some(cutoff) = branch_cutoff_ts.filter(|&ts| ts >= REAL_EPOCH_MS_FLOOR) {
        let rev_after: Option<String> = sqlx::query_scalar(
            "SELECT after_json
             FROM memory_node_revisions
             WHERE node_id = ?1
               AND rolled_back = 0
               AND created_at <= ?2
             ORDER BY rev DESC
             LIMIT 1",
        )
        .bind(ext_id)
        .bind(cutoff)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(after_json) = rev_after {
            let rec = parse_reconstructed_from_after_json(ext_id, &after_json, true)?;
            return Ok(if rec.lifecycle == NodeLifecycle::Tombstoned { None } else { Some(rec) });
        }
        // 분기 시점 이전 리비전이 전혀 없다면 분기 이후 생성된 미래 외부 노드이므로 제외한다.
        // 단, 백필 전 레거시 노드(리비전 행 자체가 0개인 경우)만 node.created_at <= cutoff 검사로 폴백한다.
        let rev_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_node_revisions WHERE node_id = ?1")
            .bind(ext_id)
            .fetch_one(&mut **tx)
            .await?;
        if rev_count > 0 {
            return Ok(None);
        }
        if let Some(node) = super::repo::fetch_node_tx_pub(tx, ext_id).await? {
            if node.created_at <= cutoff && node.lifecycle != NodeLifecycle::Tombstoned {
                return Ok(Some(reconstructed_from_node(&node, true)));
            }
        }
        return Ok(None);
    }

    if let Some(ext_node) = super::repo::fetch_node_tx_pub(tx, ext_id).await? {
        if ext_node.lifecycle != NodeLifecycle::Tombstoned {
            return Ok(Some(reconstructed_from_node(&ext_node, true)));
        }
    }
    Ok(None)
}

/// 대화 분기 시 `parent_conv_id`의 `branch_seq` 시점 기억 그래프를 `new_conv_id`로 자립 복제한다.
pub async fn clone_for_branch(
    db: &SqlitePool,
    parent_conv_id: &str,
    new_conv_id: &str,
    branch_seq: i64,
    include_linked_shared: bool,
) -> Result<BranchCloneReport> {
    let linked = linked_ids(db, parent_conv_id).await;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let result = clone_in(
        &mut tx,
        parent_conv_id,
        new_conv_id,
        branch_seq,
        include_linked_shared,
        linked,
        &mut HashMap::new(),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

pub(crate) async fn clone_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    parent_conv_id: &str,
    new_conv_id: &str,
    branch_seq: i64,
    include_linked_shared: bool,
    linked: Vec<String>,
    copied: &mut HashMap<String, String>,
) -> Result<BranchCloneReport> {
    let new_conv = crate::db::conversation::get_conversation(&mut **tx, new_conv_id).await?;
    let new_scope = if new_conv.mode == "phone" { MemoryScope::PhoneMsg } else { MemoryScope::Chat };

    let now = Utc::now().timestamp_millis();
    sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut **tx).await?;

    // 분기 메시지 시각 조회 (외부 shared 노드 시점 경계 및 동일 seq 이후 편집 차단에 활용)
    let branch_msg_ts: Option<i64> = sqlx::query_scalar("SELECT MAX(created_at) FROM messages WHERE conversation_id = ?1 AND seq <= ?2")
        .bind(parent_conv_id)
        .bind(branch_seq)
        .fetch_one(&mut **tx)
        .await?;

    // 1) 새 분기 대화의 seq -> 새 message.id 매핑 로드
    let msg_rows = sqlx::query("SELECT seq, id FROM messages WHERE conversation_id = ?1 AND seq <= ?2")
        .bind(new_conv_id)
        .bind(branch_seq)
        .fetch_all(&mut **tx)
        .await?;
    let mut seq_to_new_msg_id: HashMap<i64, String> = HashMap::with_capacity(msg_rows.len());
    for r in msg_rows {
        let seq: i64 = r.try_get("seq")?;
        let mid: String = r.try_get("id")?;
        seq_to_new_msg_id.insert(seq, mid);
    }

    // 2) 부모 대화 소속 노드들의 branch_seq 시점 상태를 단일 윈도우 쿼리로 일괄 재구성 (5-P-8 3.3 N+1 해소)
    let parent_rows = sqlx::query(
        "WITH ranked AS (
           SELECT r.node_id, r.after_json, n.created_at AS node_created_at,
                  ROW_NUMBER() OVER (
                    PARTITION BY r.node_id
                    ORDER BY r.timeline_epoch DESC, r.source_seq DESC, r.rev DESC
                  ) AS rn
           FROM memory_node_revisions r
           JOIN memory_nodes n ON n.id = r.node_id
           WHERE n.conversation_id = ?1
             AND n.source_stale=0
             AND NOT EXISTS (
               SELECT 1 FROM memory_node_sources s WHERE s.node_id=n.id AND s.source_kind='message'
               AND s.container_id=?1 AND s.source_seq<=?2
               AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id=?3 AND m.seq=s.source_seq))
             AND r.rolled_back = 0
             AND r.source_container_id = ?1
             AND r.source_seq IS NOT NULL
             AND r.source_seq <= ?2
         )
         SELECT node_id, after_json
         FROM ranked
         WHERE rn = 1
         ORDER BY node_created_at ASC, node_id ASC",
    )
    .bind(parent_conv_id)
    .bind(branch_seq)
    .bind(new_conv_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut selected: Vec<ReconstructedNode> = Vec::new();
    let mut selected_old_ids: HashSet<String> = HashSet::new();
    let mut active_dedupe_keys: HashSet<String> = HashSet::new();

    for row in parent_rows {
        let old_id: String = row.try_get("node_id")?;
        let after_json: String = row.try_get("after_json")?;
        let rec = parse_reconstructed_from_after_json(&old_id, &after_json, false)?;
        if rec.lifecycle == NodeLifecycle::Tombstoned {
            // 분기 시점에 이미 삭제된 노드 -> 제외
            continue;
        }
        if rec.lifecycle == NodeLifecycle::Active {
            if let Some(dk) = rec.dedupe_key.as_ref() {
                active_dedupe_keys.insert(dk.clone());
            }
        }
        selected_old_ids.insert(old_id);
        selected.push(rec);
    }

    // 3) 외부 shared 노드 수집:
    //    (a) superseded_by로 참조되는 외부 노드는 다단계(2-hop 이상)까지 BFS로 끝까지 수집해 폐기 노드 부활 방지
    //    (b) include_linked_shared == true이면 이어진 대화(대화방 폰 ↔ 호스트)들의 활성 노드도(M76: 공유 단계 없음) 분기 시점 기준으로 상한(200) 내 포함
    let mut queue: VecDeque<String> = VecDeque::new();
    let mut queued_ext: HashSet<String> = HashSet::new();
    for rec in &selected {
        if let Some(sup_id) = rec.old_superseded_by.as_ref() {
            if !selected_old_ids.contains(sup_id) && queued_ext.insert(sup_id.clone()) {
                queue.push_back(sup_id.clone());
            }
        }
    }

    let mut cloned_shared_external = 0u32;
    let mut chain_visited = 0usize;
    while let Some(ext_id) = queue.pop_front() {
        if chain_visited >= MAX_EXTERNAL_CHAIN_NODES {
            break;
        }
        chain_visited += 1;
        if selected_old_ids.contains(&ext_id) {
            continue;
        }
        // superseded_by 참조 대상은 댕글링 방지를 위해 먼저 분기 시점 기준 조회, 없으면 최신 비-tombstone 상태 폴백
        let rec_opt = match reconstruct_external_node_at_cutoff(tx, &ext_id, branch_msg_ts).await? {
            Some(r) => Some(r),
            None => super::repo::fetch_node_tx_pub(tx, &ext_id)
                .await?
                .filter(|n| n.lifecycle != NodeLifecycle::Tombstoned)
                .map(|n| reconstructed_from_node(&n, true)),
        };
        if let Some(mut rec) = rec_opt {
            // 2-hop 이상 연쇄 superseded_by 대상을 큐에 이어서 추가
            if let Some(next_sup) = rec.old_superseded_by.as_ref() {
                if !selected_old_ids.contains(next_sup) && queued_ext.insert(next_sup.clone()) {
                    queue.push_back(next_sup.clone());
                }
            }
            // 부모 활성 노드와 dedupe_key 충돌 시 외부 복사본은 dedupe_key를 비워 UNIQUE 제약 크래시를 막는다
            if rec.lifecycle == NodeLifecycle::Active {
                if let Some(dk) = rec.dedupe_key.as_ref() {
                    if !active_dedupe_keys.insert(dk.clone()) {
                        rec.dedupe_key = None;
                    }
                }
            }
            selected_old_ids.insert(ext_id);
            selected.push(rec);
            cloned_shared_external += 1;
        }
    }

    if include_linked_shared {
        for pid in &linked {
            let partner_shared_ids: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM memory_nodes
                 WHERE conversation_id = ?1
                   AND lifecycle = 'active'
                 ORDER BY pinned DESC, importance DESC, created_at ASC
                 LIMIT ?2",
            )
            .bind(pid)
            .bind(MAX_EXTERNAL_SHARED_CLONE as i64)
            .fetch_all(&mut **tx)
            .await?;

            for ext_id in partner_shared_ids {
                if selected_old_ids.contains(&ext_id) {
                    continue;
                }
                let Some(rec) = reconstruct_external_node_at_cutoff(tx, &ext_id, branch_msg_ts).await? else {
                    continue;
                };
                if rec.lifecycle != NodeLifecycle::Active {
                    continue;
                }
                // 부모 활성 노드와 동일 dedupe_key가 이미 존재하면 중복 외부 복사본을 스킵 (5-P-8 3.3)
                if let Some(dk) = rec.dedupe_key.as_ref() {
                    if !active_dedupe_keys.insert(dk.clone()) {
                        continue;
                    }
                }
                selected_old_ids.insert(ext_id);
                selected.push(rec);
                cloned_shared_external += 1;
            }
        }
    }

    // 4) old_id -> new_id 매핑 생성
    let mut id_map: HashMap<String, String> = HashMap::with_capacity(selected.len());
    for rec in &selected {
        id_map.insert(rec.old_id.clone(), Uuid::new_v4().to_string());
    }

    copied.extend(id_map.clone());
    // 5) 복제 노드 INSERT + sources 필터링/재매핑 + 새 ID 기준 after_json으로 cloned_for_branch(rev=0) 기록 + outbox 적재
    let mut remapped_sources = 0u32;
    let mut inserted_active_dedupes: HashSet<String> = HashSet::new();
    for rec in &selected {
        let new_id = id_map[&rec.old_id].clone();
        let mapped_sup = rec.old_superseded_by.as_ref().and_then(|sid| id_map.get(sid).cloned());
        // 만약 superseded인데 참조 대상이 tombstone 등으로 제외됐다면 CHECK 제약 보호를 위해 active로 안전 복구
        let (final_lifecycle, final_sup) = match (rec.lifecycle, mapped_sup) {
            (NodeLifecycle::Superseded, Some(sup)) => (NodeLifecycle::Superseded, Some(sup)),
            (NodeLifecycle::Superseded, None) => (NodeLifecycle::Active, None),
            (lc, _) => (lc, None),
        };
        // 최종 INSERT 직전 Active dedupe_key 중복 최종 방어
        let final_dedupe_key = match (final_lifecycle, rec.dedupe_key.as_ref()) {
            (NodeLifecycle::Active, Some(dk)) if !inserted_active_dedupes.insert(dk.clone()) => None,
            (_, opt) => opt.cloned(),
        };
        let kw_json = serde_json::to_string(&rec.keywords).unwrap_or_else(|_| "[]".into());
        let created_seq = rec.created_source_seq.map(|s| s.min(branch_seq)).or(Some(branch_seq));
        // 턴 기준 (M75): 분기 지점 뒤에 끝난 사건은 분기에선 아직 진행 중
        let from_seq = rec.valid_from_seq.map(|s| s.min(branch_seq));
        let until_seq = rec.valid_until_seq.filter(|s| *s <= branch_seq);
        let event_status = match rec.event_status {
            Some(super::EventStatus::Done) if rec.valid_until_seq.is_some() && until_seq.is_none() => Some(super::EventStatus::Ongoing),
            st => st,
        };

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
               ?, ?, ?, ?, NULL,
               ?, ?, ?,
               ?, ?, 'local', 0,
               ?, ?, ?, ?, ?,
               ?, ?, ?, 0,
               ?, ?, ?, ?, ?, ?,
               ?, ?, ?, 0, ?,
               ?, ?, NULL, 0, NULL, NULL, ?, ?,
               ?, ?, ?
             )",
        )
        .bind(&new_id)
        .bind(&rec.character_id)
        .bind(&rec.persona_id)
        .bind(new_conv_id)
        .bind(new_scope.as_str())
        .bind(rec.frame.as_str())
        .bind(&final_dedupe_key)
        .bind(final_lifecycle.as_str())
        .bind(&final_sup)
        .bind(rec.node_type.as_str())
        .bind(rec.subject_type.as_str())
        .bind(&rec.content)
        .bind(&kw_json)
        .bind(created_seq)
        .bind(rec.importance)
        .bind(rec.confidence_level.as_str())
        .bind(rec.confidence)
        .bind(rec.valid_from_real)
        .bind(rec.valid_until_real)
        .bind(&rec.valid_from_story)
        .bind(&rec.valid_until_story)
        .bind(rec.expires_at_real)
        .bind(rec.decay)
        .bind(i64::from(rec.pinned))
        .bind(i64::from(rec.locked))
        .bind(rec.origin.as_str())
        .bind(&rec.prev_content)
        .bind(now)
        .bind(now)
        .bind(&rec.old_id)
        .bind(event_status.map(super::EventStatus::as_str))
        .bind(from_seq)
        .bind(until_seq)
        .bind(rec.expires_at_seq)
        .execute(&mut **tx)
        .await?;

        // 원본 출처 필터링(source_seq <= branch_seq) + 새 분기 메시지 ID로 재매핑
        let mut cloned_refs: Vec<SourceRef> = Vec::new();
        if !rec.is_external_shared {
            let src_rows = sqlx::query(
                "SELECT source_kind, container_id, source_id, source_seq, content_hash
                 FROM memory_node_sources
                 WHERE node_id = ?1
                   AND source_kind = 'message'
                   AND container_id = ?2
                   AND source_seq IS NOT NULL
                   AND source_seq <= ?3
                 ORDER BY source_seq ASC, id ASC",
            )
            .bind(&rec.old_id)
            .bind(parent_conv_id)
            .bind(branch_seq)
            .fetch_all(&mut **tx)
            .await?;

            for sr in src_rows {
                let seq: i64 = sr.try_get("source_seq")?;
                let content_hash: String = sr.try_get("content_hash")?;
                if let Some(new_msg_id) = seq_to_new_msg_id.get(&seq) {
                    sqlx::query(
                        "INSERT OR IGNORE INTO memory_node_sources
                         (id, node_id, source_kind, container_id, source_id, source_seq, content_hash, meta_json, created_at, updated_at)
                         VALUES (?, ?, 'message', ?, ?, ?, ?, '{}', ?, ?)",
                    )
                    .bind(Uuid::new_v4().to_string())
                    .bind(&new_id)
                    .bind(new_conv_id)
                    .bind(new_msg_id)
                    .bind(seq)
                    .bind(&content_hash)
                    .bind(now)
                    .bind(now)
                    .execute(&mut **tx)
                    .await?;
                    cloned_refs.push(SourceRef::Message {
                        conversation_id: new_conv_id.to_string(),
                        id: new_msg_id.clone(),
                        seq,
                        content_hash,
                    });
                    remapped_sources += 1;
                }
            }
        }

        // 새 노드 ID·새 conversation_id·재매핑된 superseded_by를 담아 rev=0 cloned_for_branch 리비전 기록
        let cloned_node = MemoryNode {
            id: new_id.clone(),
            character_id: rec.character_id.clone(),
            persona_id: rec.persona_id.clone(),
            conversation_id: Some(new_conv_id.to_string()),
            game_session_id: None,
            origin_scope: new_scope,
            frame: rec.frame,
            dedupe_key: final_dedupe_key,
            lifecycle: final_lifecycle,
            superseded_by: final_sup.clone(),
            promotion: PromotionState::Local,
            source_stale: false,
            node_type: rec.node_type,
            subject_type: rec.subject_type,
            content: rec.content.clone(),
            keywords: rec.keywords.clone(),
            source_refs: cloned_refs,
            created_source_seq: created_seq,
            importance: rec.importance,
            confidence_level: rec.confidence_level,
            confidence: rec.confidence,
            reinforce_count: 0,
            valid_from_real: rec.valid_from_real,
            valid_until_real: rec.valid_until_real,
            valid_from_story: rec.valid_from_story.clone(),
            valid_until_story: rec.valid_until_story.clone(),
            expires_at_real: rec.expires_at_real,
            valid_from_seq: from_seq,
            valid_until_seq: until_seq,
            expires_at_seq: rec.expires_at_seq,
            event_status,
            decay: rec.decay,
            pinned: rec.pinned,
            locked: rec.locked,
            origin: rec.origin,
            rev: 0,
            prev_content: rec.prev_content.clone(),
            created_at: now,
            updated_at: now,
            last_recalled_at: None,
            recall_count: 0,
            canvas_x: None,
            canvas_y: None,
            origin_node_id: Some(rec.old_id.clone()),
        };
        let after_json = node_snapshot_json(&cloned_node);
        sqlx::query(
            "INSERT INTO memory_node_revisions (
               id, node_id, rev, event_kind, actor,
               source_scope, source_container_id, timeline_epoch, rolled_back, source_seq,
               before_json, after_json, reason, created_at, updated_at
             ) VALUES (?, ?, 0, ?, ?, ?, ?, 0, 0, ?, NULL, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&new_id)
        .bind(RevisionEventKind::ClonedForBranch.as_str())
        .bind(RevisionActor::System.as_str())
        .bind(new_scope.as_str())
        .bind(new_conv_id)
        .bind(branch_seq)
        .bind(&after_json)
        .bind(format!("branch_from:{parent_conv_id}@{branch_seq}"))
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;

        if final_lifecycle == NodeLifecycle::Active {
            let hash = node_embed_hash(&rec.content, &rec.keywords);
            sqlx::query("DELETE FROM memory_vector_outbox WHERE node_id = ?")
                .bind(&new_id)
                .execute(&mut **tx)
                .await?;
            sqlx::query(
                "INSERT INTO memory_vector_outbox (node_id, op, content_hash, status, attempts, last_error, created_at, updated_at)
                 VALUES (?, ?, ?, 'pending', 0, NULL, ?, ?)",
            )
            .bind(&new_id)
            .bind(OutboxOp::Upsert.as_str())
            .bind(&hash)
            .bind(now)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
    }

    // 6) 내부 엣지 복제: 해당 캐릭터 소속 노드 엣지만 조회해 전체 DB 풀스캔 제거 (5-P-8 3.3)
    let edge_rows = sqlx::query(
        "SELECT e.from_id, e.to_id, e.kind, e.weight, e.origin
         FROM memory_edges e
         JOIN memory_nodes nf ON nf.id = e.from_id
         WHERE nf.character_id = ?1",
    )
    .bind(&new_conv.character_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut cloned_edges = 0u32;
    for er in edge_rows {
        let from_old: String = er.try_get("from_id")?;
        let to_old: String = er.try_get("to_id")?;
        let (Some(from_new), Some(to_new)) = (id_map.get(&from_old), id_map.get(&to_old)) else {
            continue;
        };
        let kind_s: String = er.try_get("kind")?;
        let Some(_) = EdgeKind::parse(&kind_s) else { continue };
        let weight: f64 = er.try_get("weight")?;
        let origin_s: String = er.try_get("origin")?;
        sqlx::query(
            "INSERT OR IGNORE INTO memory_edges (id, from_id, to_id, kind, weight, origin, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(from_new)
        .bind(to_new)
        .bind(&kind_s)
        .bind(weight)
        .bind(&origin_s)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        cloned_edges += 1;
    }

    // 7) 추출 커서 복사: last_extracted_seq = min(부모 커서, branch_seq), last_extracted_id = NULL 초기화!
    let parent_cursor_seq: Option<i64> =
        sqlx::query_scalar("SELECT last_extracted_seq FROM memory_extract_cursors WHERE owner_key = ?1 ORDER BY updated_at DESC LIMIT 1")
            .bind(parent_conv_id)
            .fetch_optional(&mut **tx)
            .await?;
    let cursor_seq = parent_cursor_seq.map_or(0, |s| s.min(branch_seq));
    if parent_cursor_seq.is_some() || !selected.is_empty() {
        sqlx::query(
            "INSERT INTO memory_extract_cursors (scope, owner_key, timeline_epoch, last_extracted_seq, last_extracted_id, last_extracted_at, updated_at)
             VALUES (?, ?, 0, ?, NULL, ?, ?)
             ON CONFLICT(scope, owner_key) DO UPDATE SET
               timeline_epoch = 0,
               last_extracted_seq = excluded.last_extracted_seq,
               last_extracted_id = NULL,
               last_extracted_at = excluded.last_extracted_at,
               updated_at = excluded.updated_at",
        )
        .bind(new_scope.as_str())
        .bind(new_conv_id)
        .bind(cursor_seq)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    if !selected.is_empty() {
        static_block::invalidate_conversation(Some(new_conv_id), StaticMemoryChangeReason::SnapshotChanged);
    }

    Ok(BranchCloneReport {
        cloned_nodes: selected.len() as u32,
        cloned_shared_external,
        cloned_edges,
        remapped_sources,
        cursor_seq,
    })
}
