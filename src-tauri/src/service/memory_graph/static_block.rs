//! 이벤트 기반 정적 기억 블록 스냅샷 & 프롬프트 캐시 보호 (5-P-3, 5-P-8, 5-P-9, ADR-042).
//!
//! - 정적 기억 블록(Tier 0 `pinned` + Tier 1 `shared` 핵심)은 매 턴 `salience`로 재정렬하지 않는다.
//! - 정렬을 `(tier, created_at ASC, id ASC)`로 고정해 새 노드가 붙어도 앞부분 바이트(Prefix Cache)가 유지된다.
//! - `recall_count`·`reinforce_count` 증가나 단순 시간 경과로는 스냅샷을 무효화하지 않으며,
//!   명시적 변경 이벤트(`pinned`/`shared`/`edited`/`deleted`/`phone_link`) 또는 만료/유효종료 시각 도달 시에만 재계산한다.
//! - 정적 블록 헤더는 `app_prompts::memory_graph_static_header`에서 읽어 영어로 기본 제공되며 사용자가 수정할 수 있다.

use std::collections::{HashMap, HashSet};
#[cfg(not(test))]
use std::sync::{LazyLock, Mutex};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{
    error::Result,
    service::{
        app_prompts::{self, PresetPrompts, NO_PRESET},
        chat::link,
        prompt::token::count_tokens,
    },
};

use super::{extract, format_node_line_with_validity, repo, MemoryClock, MemoryNode, MemoryScope, NodeLifecycle, PromotionState};

/// 정적 기억 블록 토큰 상한 (프롬프트 앞부분 고정 구간)
pub const STATIC_TOKEN_BUDGET: usize = 800;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum StaticMemoryChangeReason {
    PinnedChanged,
    SharedPromoted,
    SharedDemoted,
    NodeEdited,
    NodeReclassified,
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
            Self::NodeReclassified => "node_reclassified",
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
    /// 포함된 노드들의 `expires_at_real`/`valid_until_real` 중 가장 빠른 만료 시각 (Unix ms)
    pub next_expires_at: Option<i64>,
    /// 이 대화에서 포함된 노드가 만료·끝나는 가장 이른 턴 (M75, 그 턴에 닿으면 다시 만든다)
    pub next_expires_seq: Option<i64>,
    /// 스냅샷 생성 당시 사용된 헤더 문자열 (사용자가 설정에서 헤더 프롬프트를 바꾸면 즉시 재계산)
    pub header_text: String,
}

#[derive(Debug, Default)]
struct CacheEntry {
    snapshot: Option<StaticMemorySnapshot>,
    dirty: bool,
    last_reason: Option<StaticMemoryChangeReason>,
}

#[cfg(not(test))]
static SNAPSHOT_CACHE: LazyLock<Mutex<HashMap<String, CacheEntry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

// 시험은 저마다 자기 DB(대부분 같은 이름의 메모리 DB)와 같은 대화 id("conv1")를 쓰고 병렬로 돈다.
// 캐시를 같이 쓰면 다른 시험이 만든 스냅샷·무효화 사유가 섞여 가끔 실패했다(Q3) — 시험마다(#[tokio::test]는 스레드 하나) 따로 둔다
#[cfg(test)]
thread_local! {
    static SNAPSHOT_CACHE: std::cell::RefCell<HashMap<String, CacheEntry>> = std::cell::RefCell::new(HashMap::new());
}

/// 정적 스냅샷 캐시를 잠깐 빌려 쓴다 (잠금이 깨졌으면 None — 캐시 없이 계속)
#[cfg(not(test))]
fn with_cache<R>(f: impl FnOnce(&mut HashMap<String, CacheEntry>) -> R) -> Option<R> {
    SNAPSHOT_CACHE.lock().ok().map(|mut m| f(&mut m))
}

#[cfg(test)]
fn with_cache<R>(f: impl FnOnce(&mut HashMap<String, CacheEntry>) -> R) -> Option<R> {
    Some(SNAPSHOT_CACHE.with(|m| f(&mut m.borrow_mut())))
}

/// 명시적 상태 변화 이벤트 발생 시 해당 대화(또는 전체)의 정적 스냅샷을 무효화하고 사유를 기록한다.
/// 주의: `reinforce_node`·`record_recall_stats`·캔버스 좌표 이동·`source_stale` 해제에서는 절대 호출하지 않는다!
pub fn invalidate_conversation(conversation_id: Option<&str>, reason: StaticMemoryChangeReason) {
    with_cache(|map| {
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
    });
}

/// 대화와 이어진 대화들(대화방 폰 ↔ 호스트)만 정밀 무효화한다 (타 캐릭터 캐시 오염 방지, 미적재 상대에도 사유 기록).
pub async fn invalidate_conversation_and_partner(db: &SqlitePool, conversation_id: Option<&str>, reason: StaticMemoryChangeReason) {
    let Some(cid) = conversation_id else {
        invalidate_all_with_reason(reason);
        return;
    };
    let linked = linked_ids(db, cid).await;
    with_cache(|map| {
        for target in std::iter::once(cid).chain(linked.iter().map(String::as_str)) {
            let entry = map.entry(target.to_string()).or_default();
            entry.dirty = true;
            entry.last_reason = Some(reason);
        }
    });
}

/// 전역 상태 변경(휴지통 복원·SNS 공유 변경·전역 프롬프트 변경 등) 시 캐시된 모든 대화를 무효화한다.
pub fn invalidate_all_with_reason(reason: StaticMemoryChangeReason) {
    with_cache(|map| {
        for entry in map.values_mut() {
            entry.dirty = true;
            entry.last_reason = Some(reason);
        }
    });
}

/// 마지막 기록된 변경 사유 조회 (ContextCacheDiag 표시용)
pub fn last_change_reason(conversation_id: &str) -> Option<StaticMemoryChangeReason> {
    with_cache(|m| m.get(conversation_id).and_then(|e| e.last_reason)).flatten()
}

#[cfg(test)]
pub fn clear_cache_for_test() {
    with_cache(|map| map.clear());
}

/// 대화와 자동으로 이어진 대화 ID들 (ADR-042 결정 1의 공유 묶음, 폰 개편 2단계):
/// 대화방 폰 → 호스트 대화방, 일반 대화방 → 딸린 폰 대화들, 전역 폰 → 없음
pub async fn linked_ids(db: &SqlitePool, conversation_id: &str) -> Vec<String> {
    link::related_ids(db, conversation_id).await
}

/// 전역 SNS 기억(`phone.sns`)을 회상에 넣는가: 전역 폰 대화만 (이어진 대화가 없는 폰 대화).
/// 일반 대화와 대화방 폰에는 섞지 않는다
pub fn include_global_sns(scope: MemoryScope, linked: &[String]) -> bool {
    scope == MemoryScope::PhoneMsg && linked.is_empty()
}

fn sha256_hex(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 정적 기억 블록을 이벤트 기반 캐시에서 가져오거나 필요할 때만 재계산한다 (기본 프리셋).
pub async fn get_or_build_static_snapshot(db: &SqlitePool, conversation_id: &str) -> Result<StaticMemorySnapshot> {
    get_or_build_static_snapshot_with_preset(db, conversation_id, &NO_PRESET).await
}

/// 프리셋 프롬프트 오버라이드를 반영해 정적 기억 블록을 가져오거나 재계산한다.
pub async fn get_or_build_static_snapshot_with_preset(db: &SqlitePool, conversation_id: &str, preset: &PresetPrompts) -> Result<StaticMemorySnapshot> {
    let header_text = app_prompts::memory_graph_static_header(preset);
    let now = Utc::now().timestamp_millis();

    // 1) 캐시 적중 확인 (dirty == false && 만료 미도달 && 헤더 미변경)
    let cached = with_cache(|map| {
        let entry = map.get(conversation_id).filter(|e| !e.dirty)?;
        let snap = entry.snapshot.as_ref()?;
        let expired = snap.next_expires_at.is_some_and(|exp| now >= exp);
        (!expired && snap.header_text == header_text).then(|| snap.clone())
    })
    .flatten();
    // 턴으로 만료되는 기억이 있으면 지금 턴을 확인 (M75)
    let cached = match cached {
        Some(snap) if snap.next_expires_seq.is_some() => {
            let head: Option<i64> = sqlx::query_scalar("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
                .bind(conversation_id)
                .fetch_one(db)
                .await
                .ok()
                .flatten();
            let reached = matches!((head, snap.next_expires_seq), (Some(h), Some(e)) if h >= e);
            (!reached).then_some(snap)
        }
        other => other,
    };
    if let Some(snap) = cached {
        return Ok(snap);
    }

    // 2) 재계산 (dirty이거나, 만료 시각이 지났거나, 헤더 프롬프트가 바뀌었거나, 첫 접근일 때만)
    let snap = build_static_snapshot_fresh_with_header(db, conversation_id, STATIC_TOKEN_BUDGET, &header_text).await?;
    let reason = last_change_reason(conversation_id);
    let snap = StaticMemorySnapshot { last_reason: reason, ..snap };

    with_cache(|map| {
        map.insert(
            conversation_id.to_string(),
            CacheEntry {
                snapshot: Some(snap.clone()),
                dirty: false,
                last_reason: reason,
            },
        );
    });
    Ok(snap)
}

/// DB에서 정적 기억 블록을 결정적 순서(`(tier, created_at ASC, id ASC)`)로 조립한다.
pub async fn build_static_snapshot_fresh(db: &SqlitePool, conversation_id: &str, budget_tokens: usize) -> Result<StaticMemorySnapshot> {
    let header_text = app_prompts::memory_graph_static_header(&NO_PRESET);
    build_static_snapshot_fresh_with_header(db, conversation_id, budget_tokens, &header_text).await
}

pub async fn build_static_snapshot_fresh_with_header(
    db: &SqlitePool,
    conversation_id: &str,
    budget_tokens: usize,
    header_text: &str,
) -> Result<StaticMemorySnapshot> {
    let Ok(ctx) = extract::load_conversation_context(db, conversation_id).await else {
        return Ok(StaticMemorySnapshot {
            block: None,
            hash: None,
            included_ids: HashSet::new(),
            tokens: 0,
            last_reason: None,
            next_expires_at: None,
            next_expires_seq: None,
            header_text: header_text.to_string(),
        });
    };

    let linked = linked_ids(db, conversation_id).await;
    let include_sns = include_global_sns(ctx.scope, &linked);
    let now = Utc::now().timestamp_millis();

    let all_nodes = repo::list_nodes_with_linked_shared(
        db,
        &repo::ListNodesFilter {
            character_id: ctx.character_id.clone(),
            persona_id: Some(ctx.persona_id.clone()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
        &linked,
    )
    .await?;

    // 소유권·이어진 대화 경계 필터 + 시간(M75: 만료·끝난 기억 제외 — 이야기 기억은 턴, 현실 일정은 시각)
    let clock = MemoryClock::load(db, &all_nodes, now).await;
    // 정적 블록 줄은 매 턴 바뀌지 않게 "N턴 전" 없이 쓴다 (프롬프트 캐시 앞부분 유지)
    let line_clock = MemoryClock::at(now);
    let eligible: Vec<MemoryNode> = all_nodes
        .into_iter()
        .filter(|n| !clock.expired(n))
        .filter(|n| !clock.ended(n))
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(conversation_id);
            let in_linked_shared = n.promotion == PromotionState::Shared && n.conversation_id.as_ref().is_some_and(|c| linked.contains(c));
            let in_sns_shared = n.promotion == PromotionState::Shared && n.origin_scope == MemoryScope::PhoneSns && include_sns;
            in_self || in_linked_shared || in_sns_shared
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
            next_expires_at: None,
            next_expires_seq: None,
            header_text: header_text.to_string(),
        });
    }

    let header = format!("{}\n", header_text.trim());
    let mut lines = header.clone();
    let mut used = count_tokens(&header);
    let mut included = HashSet::new();
    let mut next_expires_at: Option<i64> = None;
    let mut next_expires_seq: Option<i64> = None;

    for n in tier0.into_iter().chain(tier1.into_iter()) {
        let line = format_node_line_with_validity(n, &line_clock);
        let t = count_tokens(&line);
        if !included.is_empty() && used + t > budget_tokens {
            break;
        }
        lines.push_str(&line);
        used += t;
        included.insert(n.id.clone());
        for cand_exp in [n.expires_at_real, n.valid_until_real].into_iter().flatten() {
            if cand_exp > now {
                next_expires_at = Some(next_expires_at.map_or(cand_exp, |cur| cur.min(cand_exp)));
            }
        }
        if n.conversation_id.as_deref() == Some(conversation_id) {
            let head = clock.head(n).unwrap_or(0);
            for cand in [n.expires_at_seq, n.valid_until_seq].into_iter().flatten() {
                if cand > head {
                    next_expires_seq = Some(next_expires_seq.map_or(cand, |cur| cur.min(cand)));
                }
            }
        }
    }

    if included.is_empty() {
        return Ok(StaticMemorySnapshot {
            block: None,
            hash: None,
            included_ids: HashSet::new(),
            tokens: 0,
            last_reason: None,
            next_expires_at: None,
            next_expires_seq: None,
            header_text: header_text.to_string(),
        });
    }

    let hash = sha256_hex(&lines);
    Ok(StaticMemorySnapshot {
        block: Some(lines),
        hash: Some(hash),
        included_ids: included,
        tokens: used as u32,
        last_reason: None,
        next_expires_at,
        next_expires_seq,
        header_text: header_text.to_string(),
    })
}
