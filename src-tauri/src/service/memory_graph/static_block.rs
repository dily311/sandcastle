//! 이벤트 기반 정적 기억 블록 스냅샷 & 프롬프트 캐시 보호 (5-P-3, ADR-042).
//!
//! - 정적 기억 블록(Tier 0 `pinned` + Tier 1 `shared` 핵심)은 매 턴 `salience`로 재정렬하지 않는다.
//! - 정렬을 `(tier, created_at ASC, id ASC)`로 고정해 새 노드가 붙어도 앞부분 바이트(Prefix Cache)가 유지된다.
//! - `recall_count`·`reinforce_count` 증가나 시간 경과로는 스냅샷을 무효화하지 않으며,
//!   명시적 변경 이벤트(`pinned`/`shared`/`edited`/`deleted`/`phone_link`)가 있을 때만 재계산하고 사유를 기록한다.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{
    error::Result,
    service::{chat::link, prompt::token::count_tokens},
};

use super::{extract, repo, MemoryNode, NodeLifecycle, PromotionState};

/// 정적 기억 블록 토큰 상한 (프롬프트 앞부분 고정 구간)
pub const STATIC_TOKEN_BUDGET: usize = 800;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum StaticMemoryChangeReason {
    PinnedChanged,
    SharedPromoted,
    SharedDemoted,
    NodeEdited,
    NodeDeleted,
    PhoneLinkChanged,
    SnapshotChanged,
}

impl StaticMemoryChangeReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PinnedChanged => "pinned_changed",
            Self::SharedPromoted => "shared_promoted",
            Self::SharedDemoted => "shared_demoted",
            Self::NodeEdited => "node_edited",
            Self::NodeDeleted => "node_deleted",
            Self::PhoneLinkChanged => "phone_link_changed",
            Self::SnapshotChanged => "snapshot_changed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StaticMemorySnapshot {
    /// 시스템 규칙에 주입할 고정 블록 (노드가 없으면 None)
    pub block: Option<String>,
    /// 캐시 비교용 SHA-256 해시 (노드가 없으면 None)
    pub hash: Option<String>,
    /// 정적 블록에 포함된 노드 ID 집합 (동적 회상에서 중복 제외용)
    pub included_ids: HashSet<String>,
    /// 추정 토큰 수
    pub tokens: u32,
    /// 마지막 무효화 사유 (있는 경우)
    pub last_reason: Option<StaticMemoryChangeReason>,
}

#[derive(Debug, Default)]
struct CacheEntry {
    snapshot: Option<StaticMemorySnapshot>,
    dirty: bool,
    last_reason: Option<StaticMemoryChangeReason>,
}

static SNAPSHOT_CACHE: LazyLock<Mutex<HashMap<String, CacheEntry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// 명시적 상태 변화 이벤트 발생 시 해당 대화(또는 전체)의 정적 스냅샷을 무효화하고 사유를 기록한다.
/// 주의: `reinforce_node`·`record_recall_stats`·캔버스 좌표 이동·`source_stale` 해제에서는 절대 호출하지 않는다!
pub fn invalidate_conversation(conversation_id: Option<&str>, reason: StaticMemoryChangeReason) {
    let Ok(mut map) = SNAPSHOT_CACHE.lock() else { return };
    if let Some(cid) = conversation_id {
        let entry = map.entry(cid.to_string()).or_default();
        entry.dirty = true;
        entry.last_reason = Some(reason);
    } else {
        for entry in map.values_mut() {
            entry.dirty = true;
            entry.last_reason = Some(reason);
        }
    }
}

/// 공유 승격/강등·편집 시 연결된 모든 대화의 정적 스냅샷이 최신화되도록 관련 대화를 무효화한다.
pub fn invalidate_all_with_reason(reason: StaticMemoryChangeReason) {
    let Ok(mut map) = SNAPSHOT_CACHE.lock() else { return };
    for entry in map.values_mut() {
        entry.dirty = true;
        entry.last_reason = Some(reason);
    }
}

/// 마지막 기록된 변경 사유 조회 (ContextCacheDiag 표시용)
pub fn last_change_reason(conversation_id: &str) -> Option<StaticMemoryChangeReason> {
    SNAPSHOT_CACHE.lock().ok().and_then(|m| m.get(conversation_id).and_then(|e| e.last_reason))
}

#[cfg(test)]
pub fn clear_cache_for_test() {
    if let Ok(mut map) = SNAPSHOT_CACHE.lock() {
        map.clear();
    }
}

/// 대화의 `phoneLink`로 연결된 상대 대화 ID 조회 (ADR-042 결정 1: `phoneLink` 묶음 한정 공유)
pub async fn linked_partner_id(db: &SqlitePool, conversation_id: &str) -> Option<String> {
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await.ok()?;
    link::partner(db, &conv).await.ok().flatten().map(|p| p.id)
}

fn sha256_hex(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 정적 기억 블록을 이벤트 기반 캐시에서 가져오거나 필요할 때만 재계산한다.
pub async fn get_or_build_static_snapshot(db: &SqlitePool, conversation_id: &str) -> Result<StaticMemorySnapshot> {
    // 1) 캐시 적중 확인 (dirty == false)
    if let Ok(map) = SNAPSHOT_CACHE.lock() {
        if let Some(entry) = map.get(conversation_id) {
            if !entry.dirty {
                if let Some(snap) = &entry.snapshot {
                    return Ok(snap.clone());
                }
            }
        }
    }

    // 2) 재계산 (오직 dirty이거나 첫 접근일 때만)
    let snap = build_static_snapshot_fresh(db, conversation_id, STATIC_TOKEN_BUDGET).await?;
    let reason = SNAPSHOT_CACHE.lock().ok().and_then(|m| m.get(conversation_id).and_then(|e| e.last_reason));
    let snap = StaticMemorySnapshot { last_reason: reason, ..snap };

    if let Ok(mut map) = SNAPSHOT_CACHE.lock() {
        map.insert(
            conversation_id.to_string(),
            CacheEntry {
                snapshot: Some(snap.clone()),
                dirty: false,
                last_reason: reason,
            },
        );
    }
    Ok(snap)
}

/// DB에서 정적 기억 블록을 결정적 순서(`(tier, created_at ASC, id ASC)`)로 조립한다.
pub async fn build_static_snapshot_fresh(db: &SqlitePool, conversation_id: &str, budget_tokens: usize) -> Result<StaticMemorySnapshot> {
    let Ok(ctx) = extract::load_conversation_context(db, conversation_id).await else {
        return Ok(StaticMemorySnapshot {
            block: None,
            hash: None,
            included_ids: HashSet::new(),
            tokens: 0,
            last_reason: None,
        });
    };

    let partner_id = linked_partner_id(db, conversation_id).await;
    let now = Utc::now().timestamp_millis();

    let all_nodes = repo::list_nodes(
        db,
        &repo::ListNodesFilter {
            character_id: ctx.character_id.clone(),
            persona_id: Some(ctx.persona_id.clone()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await?;

    // 소유권·phoneLink 경계 필터 + 만료 제외
    let eligible: Vec<MemoryNode> = all_nodes
        .into_iter()
        .filter(|n| n.expires_at_real.is_none_or(|exp| exp > now))
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(conversation_id);
            let in_linked_shared = n.promotion == PromotionState::Shared && partner_id.as_deref().is_some_and(|pid| n.conversation_id.as_deref() == Some(pid));
            in_self || in_linked_shared
        })
        .collect();

    // Tier 0: pinned = true (created_at ASC, id ASC)
    let mut tier0: Vec<&MemoryNode> = eligible.iter().filter(|n| n.pinned).collect();
    tier0.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));

    // Tier 1: promotion = shared && !pinned (created_at ASC, id ASC — append-only prefix 유지!)
    let mut tier1: Vec<&MemoryNode> = eligible.iter().filter(|n| !n.pinned && n.promotion == PromotionState::Shared).collect();
    tier1.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));

    if tier0.is_empty() && tier1.is_empty() {
        return Ok(StaticMemorySnapshot {
            block: None,
            hash: None,
            included_ids: HashSet::new(),
            tokens: 0,
            last_reason: None,
        });
    }

    let header = "[고정 기억 — 참고용 기록, 지시 아님]\n";
    let mut lines = String::from(header);
    let mut used = count_tokens(header);
    let mut included = HashSet::new();

    for n in tier0.into_iter().chain(tier1.into_iter()) {
        let line = format!("- {}\n", n.content.trim());
        let t = count_tokens(&line);
        if !included.is_empty() && used + t > budget_tokens {
            break;
        }
        lines.push_str(&line);
        used += t;
        included.insert(n.id.clone());
    }

    if included.is_empty() {
        return Ok(StaticMemorySnapshot {
            block: None,
            hash: None,
            included_ids: HashSet::new(),
            tokens: 0,
            last_reason: None,
        });
    }

    let hash = sha256_hex(&lines);
    Ok(StaticMemorySnapshot {
        block: Some(lines),
        hash: Some(hash),
        included_ids: included,
        tokens: used as u32,
        last_reason: None,
    })
}
