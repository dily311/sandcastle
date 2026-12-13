//! 고급 기억 방식의 조각 요약 (plans/memory-merge-plan.md P3·P4·P5).
//!
//! - 확정됐고 아직 요약되지 않은 메시지가 `summary_every`(N)개 쌓이면 조각 하나를 요약·추출한다. 기본은 추출과 같은 호출 한 번,
//!   로컬 모드(`local_simple_mode`)에서는 요약 호출 → 기존 단순 추출 두 번.
//! - 조각 행은 덮은 메시지 id(`msg_ids`)를 갖는다. 프롬프트에서 원문을 뺄 때는 **유효 조각이 덮은 id만** 뺀다
//!   (요약이 없거나 실패하면 원문이 그대로 남는 fail-safe, 동기화로 끼어든 메시지·숨김을 푼 메시지도 원문으로 남는다).
//! - 유효 조각 = `from_seq` 순으로 처음부터 이어지고 `stale = 0`인 조각들. stale 조각부터 뒤는 제외에 쓰지 않는다.
//! - 롤업: 조각 i의 `rollup`은 조각 1..=(i - RECENT_CHUNKS)의 줄거리. 프롬프트에는 마지막 유효 조각의 롤업 + 최근 조각 요약(최대 3개).
//! - 실패해도 자동으로 다시 시도하지 않는다 (N개가 더 쌓일 때까지 기다림, `hooks.rs`).

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    adapter::ResponseSchema,
    error::{AppError, Result},
    models::{
        ai_service::{ChatContext, ChatOptions, HistoryItem, PromptMessage, PromptMessageItem, PromptRole},
        settings::{MemoryGraphSetting, MemorySetting},
    },
    service::{
        ai::{AiService, StructuredRequest},
        app_prompts::{self, PresetPrompts},
        memory::store::MemoryStore,
        prompt::token::count_tokens,
    },
};

use super::{
    extract::{self, ConversationContext, ExtractMessage, StoryRequest},
    repo,
};

/// 롤업에 접지 않고 프롬프트에 따로 넣는 최근 조각 수
pub const RECENT_CHUNKS: usize = 3;
/// 조각 하나의 최대 메시지 수
pub const CHUNK_MAX_MSGS: usize = 40;
/// 조각 하나의 토큰 상한 범위 (프리셋 컨텍스트 한도 × 0.25를 이 범위로 자름)
pub const CHUNK_MIN_TOKENS: usize = 2_000;
pub const CHUNK_MAX_TOKENS: usize = 12_000;
/// 저장하는 요약·롤업 글자 상한 (모델이 지시보다 길게 써도 프롬프트가 불어나지 않게)
const MAX_SUMMARY_CHARS: usize = 1_500;
const MAX_ROLLUP_CHARS: usize = 3_000;
/// 줄거리 블록 최대 토큰 (M83). 넘으면 오래된 최근 조각부터 뺀다 — 조각 글만으로 정해지므로 턴마다 같은 블록(캐시 유지)
pub const STORY_MAX_TOKENS: usize = 4_000;
/// 작은 컨텍스트에서도 줄거리 블록에 남길 최소 토큰 (M89)
pub const STORY_MIN_TOKENS: usize = 800;

/// 프리셋 컨텍스트 크기에 맞춘 줄거리 블록 상한 (M89): 한도의 1/6, 800..=4000. 0(무제한)이면 4000
pub fn story_cap(context_limit: usize) -> usize {
    if context_limit == 0 {
        return STORY_MAX_TOKENS;
    }
    (context_limit / 6).clamp(STORY_MIN_TOKENS, STORY_MAX_TOKENS)
}

/// 프롬프트에 요약을 적용할 때의 설정
#[derive(Debug, Clone)]
pub struct ApplyOptions {
    /// 요약돼도 원문으로 남길 최근 메시지 수 (M81)
    pub keep_raw: usize,
    /// '지금 상태' 블록 붙이기 (M86)
    pub state_snapshot: bool,
    /// 줄거리 블록 상한 (M89, `story_cap`)
    pub story_max_tokens: usize,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            keep_raw: 0,
            state_snapshot: false,
            story_max_tokens: STORY_MAX_TOKENS,
        }
    }
}
/// 조각마다 붙는 프롬프트·출력 몫 (미리보기 예상 토큰)
const PER_CHUNK_OVERHEAD: usize = 2_500;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryChunk {
    pub id: String,
    pub conversation_id: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub msg_ids: Vec<String>,
    pub text: String,
    pub rollup: String,
    pub tokens: u32,
    pub edited_by_user: bool,
    pub prev_rollup: Option<String>,
    pub stale: bool,
    pub created_at: i64,
    /// 조각을 마지막으로 바꾼 시각 (M90)
    pub updated_at: i64,
    /// 롤업을 쓴 시각 (M90, 롤업이 낡았는지 보는 데 씀)
    pub rollup_at: i64,
    /// 이 조각 끝 시점의 관계도 (M60). 받지 않았으면 None
    pub relations: Option<Vec<crate::service::memory::relations::Relation>>,
}

/// 기억 탭 상태 카드
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryStatus {
    /// 요약 대상(보이는 user·assistant) 메시지 수
    pub total: u32,
    /// 유효 조각이 덮은 메시지 수
    pub summarized: u32,
    /// 확정됐고 아직 요약 안 된 메시지 수
    pub pending: u32,
    /// 다음 자동 요약까지 남은 메시지 수 (0이면 다음 응답 뒤)
    pub until_next: u32,
    pub summary_every: u32,
    pub auto: bool,
    pub stale_from: Option<String>,
    pub chunks: Vec<SummaryChunk>,
    /// 마지막 자동 요약이 실패했으면 그 이유 (M84, 앱을 끄면 사라짐)
    pub auto_failure: Option<AutoFailure>,
    /// 줄거리(롤업)에 접힌 조각이 롤업을 쓴 뒤에 바뀜 — 줄거리만 다시 쓰기를 권함 (M90)
    pub rollup_outdated: bool,
}

/// 자동 요약 실패 (M84)
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AutoFailure {
    /// 오류 글. 비었으면 모델이 요약 칸을 비워 보낸 것
    pub reason: String,
    /// 자동으로 다시 시도하기까지 더 쌓여야 할 메시지 수
    pub retry_after: u32,
}

/// 실행 전 미리보기 (요금이 드는 초기 처리 확인용)
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPreview {
    pub messages: u32,
    pub chunks: u32,
    pub est_tokens: u32,
}

/// 실행 결과
#[derive(Debug, Clone, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRunReport {
    pub chunks_saved: u32,
    pub messages_covered: u32,
    pub memories_created: u32,
    /// 요약 칸이 비어 조각을 저장하지 못한 수 (원문은 그대로 남음)
    pub summary_missing: u32,
    pub cancelled: bool,
    /// 새로 붙인 챕터 수 (M53)
    pub chapters_added: u32,
    /// 프로필을 따로 고쳐 쓴 수 (M82)
    pub profiles_updated: u32,
}

/// 프롬프트에 적용한 결과 (응답 meta `memorySummary`)
#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryApplied {
    /// history에서 뺀 원문 메시지 수
    pub excluded: u32,
    /// 줄거리 블록에 쓴 조각 수
    pub chunks: u32,
    pub tokens: u32,
    #[serde(skip)]
    pub block: Option<String>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

// ---------------------------------------------------------------- 순수 함수

/// 유효 조각: `from_seq` 순으로 처음부터 이어지는 non-stale 조각 (입력은 from_seq 오름차순)
pub fn valid_prefix(rows: &[SummaryChunk]) -> &[SummaryChunk] {
    let n = rows.iter().take_while(|r| !r.stale).count();
    &rows[..n]
}

/// 마지막 롤업에 접힌 조각(최근 조각 앞) 중 롤업을 쓴 뒤에 바뀐 것이 있는가 (M90)
pub fn rollup_outdated(prefix: &[SummaryChunk]) -> bool {
    let Some(last) = prefix.last() else { return false };
    let folded = prefix.len().saturating_sub(RECENT_CHUNKS);
    prefix[..folded].iter().any(|c| c.updated_at > last.rollup_at)
}

/// 유효 조각이 덮은 메시지 id
pub fn covered_ids(prefix: &[SummaryChunk]) -> HashSet<String> {
    prefix.iter().flat_map(|r| r.msg_ids.iter().cloned()).collect()
}

/// 원문에서 뺄 메시지 id: 유효 조각이 덮은 것 중 마지막 `keep_raw`개는 원문으로 남긴다 (M81).
/// 조각 끝에서 세므로 새 조각이 생길 때만 바뀐다 — 그 사이 턴에는 대화 기록의 시작이 그대로(프롬프트 캐시 유지)
pub fn exclusion_ids(prefix: &[SummaryChunk], keep_raw: usize) -> HashSet<String> {
    let ordered: Vec<&String> = prefix.iter().flat_map(|r| r.msg_ids.iter()).collect();
    let cut = ordered.len().saturating_sub(keep_raw);
    ordered[..cut].iter().map(|s| (*s).clone()).collect()
}

/// 다음 조각에 넣을 메시지 (`confirmed`는 확정된 보이는 메시지, seq 오름차순).
/// 유효 조각의 끝(`boundary_seq`) 뒤에서 시작해 토큰·개수 상한까지 담고, user로 끝나면서 뒤에 assistant가 오면 그 user는 다음 조각으로 미룬다.
pub fn plan_chunk(confirmed: &[ExtractMessage], boundary_seq: i64, cap_tokens: usize, cap_msgs: usize) -> Vec<ExtractMessage> {
    let pending: Vec<&ExtractMessage> = confirmed.iter().filter(|m| m.seq > boundary_seq).collect();
    let mut out: Vec<ExtractMessage> = Vec::new();
    let mut used = 0usize;
    for m in &pending {
        let t = count_tokens(&m.content) + 8;
        if !out.is_empty() && (used + t > cap_tokens || out.len() >= cap_msgs) {
            break;
        }
        used += t;
        out.push((*m).clone());
    }
    if out.len() > 1 && out.len() < pending.len() && out.last().is_some_and(|m| m.role == "user") && pending[out.len()].role == "assistant" {
        out.pop();
    }
    out
}

/// 확정됐고 유효 조각 뒤에 있는 메시지 수
pub fn pending_count(confirmed: &[ExtractMessage], boundary_seq: i64) -> usize {
    confirmed.iter().filter(|m| m.seq > boundary_seq).count()
}

/// 조각 토큰 상한: 프리셋 컨텍스트 한도의 1/4을 [2k, 12k]로 자름
pub fn chunk_cap_tokens(context_limit: usize) -> usize {
    (context_limit / 4).clamp(CHUNK_MIN_TOKENS, CHUNK_MAX_TOKENS)
}

/// 조각을 요약만 할지(추출 커서가 이미 지나감) 정하고, 커서가 조각 중간이면 커서에서 자른다
pub fn split_at_extract_cursor(mut chunk: Vec<ExtractMessage>, extract_cursor: i64) -> (Vec<ExtractMessage>, bool) {
    let Some(first) = chunk.first() else { return (chunk, true) };
    if first.seq > extract_cursor {
        return (chunk, false);
    }
    chunk.retain(|m| m.seq <= extract_cursor);
    (chunk, true)
}

/// history에서 요약이 덮은 원문을 모두 뺀다. 뺀 수를 돌려준다.
/// 요약이 새로 돌 때만 빠지는 범위가 바뀌므로 그 사이 턴에는 대화 기록의 시작이 그대로다(프롬프트 캐시 유지)
pub fn exclude_summarized(history: &mut Vec<HistoryItem>, covered: &HashSet<String>) -> usize {
    let before = history.len();
    history.retain(|h| h.message_id.as_deref().is_none_or(|id| !covered.contains(id)));
    before - history.len()
}

/// 줄거리 블록: 마지막 유효 조각의 롤업 + 원문이 빠진 최근 조각 요약 (최대 RECENT_CHUNKS개)
pub fn story_block(header: &str, prefix: &[SummaryChunk], excluded_ids: &HashSet<String>, max_tokens: usize) -> Option<(String, u32)> {
    let last = prefix.last()?;
    let start = prefix.len().saturating_sub(RECENT_CHUNKS);
    let recent: Vec<&SummaryChunk> = prefix[start..]
        .iter()
        .filter(|c| c.msg_ids.iter().any(|id| excluded_ids.contains(id)))
        .collect();
    let rollup = last.rollup.trim();
    if rollup.is_empty() && recent.is_empty() {
        return None;
    }
    let build = |recent: &[&SummaryChunk]| {
        let mut out = format!("{}\n", header.trim());
        if !rollup.is_empty() {
            out.push_str(rollup);
            out.push('\n');
        }
        for c in recent {
            out.push_str(&format!("- {}\n", c.text.trim()));
        }
        out.trim_end().to_string()
    };
    // 너무 길면 오래된 최근 조각부터 뺀다 (가장 최근 조각 하나는 남김)
    let mut from = 0;
    let mut out = build(&recent);
    while from + 1 < recent.len() && count_tokens(&out) > max_tokens {
        from += 1;
        out = build(&recent[from..]);
    }
    Some((out, (recent.len() - from) as u32 + u32::from(!rollup.is_empty())))
}

/// '지금 상태' 블록에 넣을 최대 기억 수 (M86)
pub const STATE_MAX_NODES: usize = 12;

/// 지금 유효한 장소·물건 기억으로 '지금 상태' 블록을 만든다 (M86). 핀은 이미 정적 블록에 있으니 빼고, 끝난 것도 뺀다.
/// 가장 최근에 생긴 것부터 고르되 줄 순서는 (장소 → 물건, 생긴 순)으로 고정 — 기억이 바뀔 때만 블록이 바뀐다
pub fn state_block(header: &str, nodes: &[super::MemoryNode]) -> Option<String> {
    use super::MemorySubjectType as T;
    let mut picked: Vec<&super::MemoryNode> = nodes
        .iter()
        .filter(|n| matches!(n.subject_type, T::Place | T::Item))
        .filter(|n| !n.pinned && n.valid_until_seq.is_none() && n.valid_until_real.is_none())
        .filter(|n| n.event_status != Some(super::EventStatus::Done))
        .collect();
    let when = |n: &super::MemoryNode| (n.created_source_seq.unwrap_or(0), n.created_at);
    picked.sort_by(|a, b| when(b).cmp(&when(a)).then_with(|| a.id.cmp(&b.id)));
    picked.truncate(STATE_MAX_NODES);
    if picked.is_empty() {
        return None;
    }
    picked.sort_by(|a, b| {
        (a.subject_type != T::Place)
            .cmp(&(b.subject_type != T::Place))
            .then_with(|| when(a).cmp(&when(b)))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut out = format!("{}\n", header.trim());
    for n in picked {
        out.push_str(&format!("- ({}) {}\n", n.subject_type.as_str(), n.content.trim()));
    }
    Some(out.trim_end().to_string())
}

/// 모델이 낸 요약 글 정리 (빈 글이면 None)
pub fn clean_text(v: Option<&Value>, max_chars: usize) -> Option<String> {
    let t = v?.as_str()?.trim();
    if t.is_empty() {
        return None;
    }
    Some(t.chars().take(max_chars).collect())
}

// ---------------------------------------------------------------- 저장소

fn row_to_chunk(r: &sqlx::sqlite::SqliteRow) -> Result<SummaryChunk> {
    let ids_raw: String = r.try_get("msg_ids")?;
    Ok(SummaryChunk {
        id: r.try_get("id")?,
        conversation_id: r.try_get("conversation_id")?,
        from_seq: r.try_get("from_seq")?,
        to_seq: r.try_get("to_seq")?,
        msg_ids: serde_json::from_str(&ids_raw).unwrap_or_default(),
        text: r.try_get("text")?,
        rollup: r.try_get("rollup")?,
        tokens: r.try_get::<i64, _>("tokens")? as u32,
        edited_by_user: r.try_get::<i64, _>("edited_by_user")? != 0,
        prev_rollup: r.try_get("prev_rollup")?,
        stale: r.try_get::<i64, _>("stale")? != 0,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        rollup_at: r.try_get("rollup_at")?,
        relations: r
            .try_get::<Option<String>, _>("relations")?
            .map(|raw| crate::service::memory::relations::parse_stored(Some(&raw))),
    })
}

pub async fn list_chunks(db: &SqlitePool, conversation_id: &str) -> Result<Vec<SummaryChunk>> {
    let rows = sqlx::query("SELECT * FROM memory_summaries WHERE conversation_id = ? ORDER BY from_seq ASC, created_at ASC")
        .bind(conversation_id)
        .fetch_all(db)
        .await?;
    rows.iter().map(row_to_chunk).collect()
}

async fn insert_chunk(db: &SqlitePool, conversation_id: &str, chunk: &[ExtractMessage], text: &str, rollup: &str) -> Result<SummaryChunk> {
    let (Some(first), Some(last)) = (chunk.first(), chunk.last()) else {
        return Err(AppError::internal("빈 조각은 저장하지 않음"));
    };
    let ids: Vec<&str> = chunk.iter().map(|m| m.id.as_str()).collect();
    let id = Uuid::new_v4().to_string();
    let now = now_ms();
    sqlx::query(
        "INSERT INTO memory_summaries (id, conversation_id, from_seq, to_seq, msg_ids, text, rollup, tokens, created_at, updated_at, rollup_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(conversation_id)
    .bind(first.seq)
    .bind(last.seq)
    .bind(serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into()))
    .bind(text)
    .bind(rollup)
    .bind((count_tokens(text) + count_tokens(rollup)) as i64)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(db)
    .await?;
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?").bind(&id).fetch_one(db).await?;
    row_to_chunk(&row)
}

/// 조각에 관계도 스냅샷을 붙인다 (M60)
async fn save_relations(db: &SqlitePool, chunk_id: &str, relations: &[crate::service::memory::relations::Relation]) -> Result<()> {
    sqlx::query("UPDATE memory_summaries SET relations = ? WHERE id = ?")
        .bind(serde_json::to_string(relations).unwrap_or_else(|_| "[]".into()))
        .bind(chunk_id)
        .execute(db)
        .await?;
    Ok(())
}

async fn save_relations_without_summary(
    db: &SqlitePool,
    conversation_id: &str,
    from_seq: i64,
    to_seq: i64,
    relations: &[crate::service::memory::relations::Relation],
) -> Result<()> {
    sqlx::query(
        "INSERT INTO memory_relations_without_summary (conversation_id, from_seq, to_seq, relations, created_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(conversation_id) DO UPDATE SET from_seq = excluded.from_seq, to_seq = excluded.to_seq,
           relations = excluded.relations, created_at = excluded.created_at",
    )
    .bind(conversation_id)
    .bind(from_seq)
    .bind(to_seq)
    .bind(serde_json::to_string(relations).unwrap_or_else(|_| "[]".into()))
    .bind(now_ms())
    .execute(db)
    .await?;
    Ok(())
}

async fn relations_without_summary(db: &SqlitePool, conversation_id: &str) -> Result<Option<SummaryChunk>> {
    let row = sqlx::query("SELECT from_seq, to_seq, relations, created_at FROM memory_relations_without_summary WHERE conversation_id = ?")
        .bind(conversation_id)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let from_seq: i64 = row.try_get("from_seq")?;
    let to_seq: i64 = row.try_get("to_seq")?;
    let relations: String = row.try_get("relations")?;
    let created_at: i64 = row.try_get("created_at")?;
    Ok(Some(SummaryChunk {
        id: format!("relations-only:{conversation_id}"),
        conversation_id: conversation_id.to_string(),
        from_seq,
        to_seq,
        msg_ids: vec![],
        text: String::new(),
        rollup: String::new(),
        tokens: 0,
        edited_by_user: false,
        prev_rollup: None,
        stale: false,
        created_at,
        updated_at: created_at,
        rollup_at: created_at,
        relations: Some(crate::service::memory::relations::parse_stored(Some(&relations))),
    }))
}

/// 이 메시지를 덮은 조각을 stale로 (편집·삭제·숨김). 바뀐 조각 수
pub async fn mark_stale_for_message(db: &SqlitePool, conversation_id: &str, message_id: &str) -> Result<u64> {
    let res = sqlx::query(
        "UPDATE memory_summaries SET stale = 1, updated_at = ?
         WHERE conversation_id = ? AND stale = 0
           AND EXISTS (SELECT 1 FROM json_each(memory_summaries.msg_ids) WHERE json_each.value = ?)",
    )
    .bind(now_ms())
    .bind(conversation_id)
    .bind(message_id)
    .execute(db)
    .await?;
    sqlx::query("DELETE FROM memory_relations_without_summary WHERE conversation_id = ?")
        .bind(conversation_id)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

/// 꼬리 삭제로 seq가 다시 쓰일 수 있을 때: `new_max_seq` 뒤를 덮은 조각을 지운다
pub async fn on_tail_rollback(db: &SqlitePool, conversation_id: &str, new_max_seq: i64) -> Result<u64> {
    let res = sqlx::query("DELETE FROM memory_summaries WHERE conversation_id = ? AND to_seq > ?")
        .bind(conversation_id)
        .bind(new_max_seq)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM memory_relations_without_summary WHERE conversation_id = ? AND to_seq > ?")
        .bind(conversation_id)
        .bind(new_max_seq)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

/// 이 조각부터 끝까지 지운다 (`from_id`가 없으면 전부). 지운 수
pub async fn delete_from(db: &SqlitePool, conversation_id: &str, from_id: Option<&str>) -> Result<u64> {
    let from_seq: i64 = match from_id {
        Some(id) => sqlx::query_scalar("SELECT from_seq FROM memory_summaries WHERE id = ? AND conversation_id = ?")
            .bind(id)
            .bind(conversation_id)
            .fetch_optional(db)
            .await?
            .ok_or_else(|| AppError::not_found("요약 조각을 찾을 수 없음"))?,
        None => i64::MIN,
    };
    let res = sqlx::query("DELETE FROM memory_summaries WHERE conversation_id = ? AND from_seq >= ?")
        .bind(conversation_id)
        .bind(from_seq)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

/// 사용자가 마지막 유효 조각의 롤업을 고침 (이전 글은 되돌리기용으로 남김)
pub async fn save_rollup(db: &SqlitePool, conversation_id: &str, text: &str) -> Result<SummaryChunk> {
    let rows = list_chunks(db, conversation_id).await?;
    let last = valid_prefix(&rows)
        .last()
        .ok_or_else(|| AppError::validation("고칠 줄거리가 없음 (먼저 기억을 만드세요)", None))?;
    let text: String = text.trim().chars().take(MAX_ROLLUP_CHARS).collect();
    sqlx::query("UPDATE memory_summaries SET prev_rollup = rollup, rollup = ?, edited_by_user = 1, rollup_at = ? WHERE id = ?")
        .bind(&text)
        .bind(now_ms())
        .bind(&last.id)
        .execute(db)
        .await?;
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?").bind(&last.id).fetch_one(db).await?;
    row_to_chunk(&row)
}

/// 사용자가 조각 요약 글을 고침 (M85). 원문이 바뀐(stale) 조각이면 고친 글을 맞다고 보고 다시 유효로 돌린다
pub async fn save_chunk_text(db: &SqlitePool, conversation_id: &str, chunk_id: &str, text: &str) -> Result<SummaryChunk> {
    let text: String = text.trim().chars().take(MAX_SUMMARY_CHARS).collect();
    if text.is_empty() {
        return Err(AppError::validation("조각 요약이 비었음", None));
    }
    let res = sqlx::query("UPDATE memory_summaries SET text = ?, stale = 0, edited_by_user = 1, updated_at = ? WHERE id = ? AND conversation_id = ?")
        .bind(&text)
        .bind(now_ms())
        .bind(chunk_id)
        .bind(conversation_id)
        .execute(db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::not_found("요약 조각을 찾을 수 없음"));
    }
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?").bind(chunk_id).fetch_one(db).await?;
    row_to_chunk(&row)
}

/// 원문이 바뀐 조각 하나만 다시 요약한다 (M85). 뒤 조각은 그대로 두고, 남은 메시지로 범위를 고친다.
/// 덮던 메시지가 다 사라졌으면 조각을 지운다. 롤업·챕터·관계도는 다시 쓰지 않는다 (요약 글만). 사용자가 누를 때만 (요금)
pub async fn resummarize_chunk(rc: &RunCtx<'_>, conversation_id: &str, chunk_id: &str, cancel: &CancellationToken) -> Result<Option<SummaryChunk>> {
    let rows = list_chunks(rc.db, conversation_id).await?;
    let idx = rows
        .iter()
        .position(|c| c.id == chunk_id)
        .ok_or_else(|| AppError::not_found("요약 조각을 찾을 수 없음"))?;
    let target = &rows[idx];
    let ctx = extract::load_conversation_context(rc.db, conversation_id).await?;
    let visible = extract::load_visible_messages(rc.db, conversation_id).await?;
    let ids: HashSet<&str> = target.msg_ids.iter().map(String::as_str).collect();
    let msgs: Vec<ExtractMessage> = visible.iter().filter(|m| ids.contains(m.id.as_str())).cloned().collect();
    if msgs.is_empty() {
        sqlx::query("DELETE FROM memory_summaries WHERE id = ?").bind(chunk_id).execute(rc.db).await?;
        return Ok(None);
    }
    let msgs = apply_prompt_regex(rc.regex, &visible, msgs);
    let story = StoryRequest {
        prev_rollup: idx.checked_sub(1).map(|i| rows[i].rollup.clone()).unwrap_or_default(),
        fold: None,
        profile_check: None,
        chapters: None,
        relations_check: None,
    };
    let value = summarize_only(rc, &ctx, &msgs, &story, cancel).await?;
    let text = clean_text(value.get("summary"), MAX_SUMMARY_CHARS).ok_or_else(|| AppError::internal("모델이 요약을 비워 보냄"))?;
    let (Some(first), Some(last)) = (msgs.first(), msgs.last()) else {
        return Ok(None);
    };
    let new_ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
    sqlx::query(
        "UPDATE memory_summaries SET text = ?, from_seq = ?, to_seq = ?, msg_ids = ?, tokens = ?, stale = 0, edited_by_user = 0, updated_at = ? WHERE id = ?",
    )
    .bind(&text)
    .bind(first.seq)
    .bind(last.seq)
    .bind(serde_json::to_string(&new_ids).unwrap_or_else(|_| "[]".into()))
    .bind((count_tokens(&text) + count_tokens(&target.rollup)) as i64)
    .bind(now_ms())
    .bind(chunk_id)
    .execute(rc.db)
    .await?;
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?")
        .bind(chunk_id)
        .fetch_one(rc.db)
        .await?;
    let saved = row_to_chunk(&row)?;
    Ok(Some(saved))
}

/// 마지막 조각의 관계도를 지금 받는다 (M95). 관계도가 하나도 없을 때 사용자가 눌러서만 (요금, 자동 재시도 없음).
/// 관계도 켜짐 설정과 상관없이 부를 수 있고, 앞 조각에 관계도가 있으면 그것을 이어 받는다
pub async fn generate_relations(rc: &RunCtx<'_>, conversation_id: &str, cancel: &CancellationToken) -> Result<SummaryChunk> {
    let rows = list_chunks(rc.db, conversation_id).await?;
    let prefix = valid_prefix(&rows);
    let ctx = extract::load_conversation_context(rc.db, conversation_id).await?;
    let visible = extract::load_visible_messages(rc.db, conversation_id).await?;
    if let Some(last) = prefix.last() {
        let prev = prefix[..prefix.len() - 1].iter().rev().find_map(|c| c.relations.as_deref()).unwrap_or_default();
        let ids: HashSet<&str> = last.msg_ids.iter().map(String::as_str).collect();
        let msgs: Vec<ExtractMessage> = visible.iter().filter(|m| ids.contains(m.id.as_str())).cloned().collect();
        if msgs.is_empty() {
            return Err(AppError::validation("마지막 요약의 메시지를 찾을 수 없음 (다시 정리하세요)", None));
        }
        let msgs = apply_prompt_regex(rc.regex, &visible, msgs);
        update_relations(rc, &ctx, &msgs, prev, &last.id, cancel).await?;
        let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?")
            .bind(&last.id)
            .fetch_one(rc.db)
            .await?;
        return row_to_chunk(&row);
    }

    // 요약이 없는 대화는 최근 확정 메시지에서 바로 관계도를 만든다. 최근 40개·컨텍스트 예산 안으로 제한한다.
    let confirmed = &visible[..extract::confirmed_len(&visible, rc.cfg.confirm_tail)];
    let mut msgs: Vec<ExtractMessage> = confirmed.iter().rev().take(CHUNK_MAX_MSGS).cloned().collect();
    msgs.reverse();
    let cap = chunk_cap_tokens(rc.context_limit);
    while msgs.len() > 1 && msgs.iter().map(|m| count_tokens(&m.content) + 8).sum::<usize>() > cap {
        msgs.remove(0);
    }
    let (Some(first), Some(last)) = (msgs.first(), msgs.last()) else {
        return Err(AppError::validation("관계도를 만들 대화가 없음", None));
    };
    let from_seq = first.seq;
    let to_seq = last.seq;
    let msgs = apply_prompt_regex(rc.regex, &visible, msgs);
    let relations = request_relations(rc, &ctx, &msgs, &[], cancel)
        .await?
        .ok_or_else(|| AppError::validation("관계도를 받지 못했어요", None))?;
    save_relations_without_summary(rc.db, conversation_id, from_seq, to_seq, &relations).await?;
    let snapshot = relations_without_summary(rc.db, conversation_id).await?;
    snapshot.ok_or_else(|| AppError::internal("관계도 스냅샷을 저장하지 못함"))
}

/// 줄거리(롤업)만 접힌 조각들의 지금 글로 다시 쓴다 (M90). 이전 롤업은 되돌리기용으로 남긴다. 사용자가 누를 때만 (요금)
pub async fn rewrite_rollup(rc: &RunCtx<'_>, conversation_id: &str, cancel: &CancellationToken) -> Result<SummaryChunk> {
    let rows = list_chunks(rc.db, conversation_id).await?;
    let prefix = valid_prefix(&rows);
    let last = prefix
        .last()
        .ok_or_else(|| AppError::validation("다시 쓸 줄거리가 없음 (먼저 기억을 만드세요)", None))?;
    let folded = &prefix[..prefix.len().saturating_sub(RECENT_CHUNKS)];
    if folded.is_empty() {
        return Err(AppError::validation("줄거리에 접힌 조각이 아직 없음", None));
    }
    let mut user = String::from("[Earlier parts]\n");
    for c in folded {
        user.push_str(&format!("- {}\n", c.text.trim()));
    }
    let prompt = PromptMessage {
        messages: vec![
            PromptMessageItem {
                role: PromptRole::System,
                token: 0,
                content: app_prompts::memory_graph_rollup_rewrite(rc.preset),
                images: vec![],
                source: None,
            },
            PromptMessageItem {
                role: PromptRole::User,
                token: 0,
                content: user,
                images: vec![],
                source: None,
            },
        ],
        chat_options: ChatOptions {
            temperature: Some(0.2),
            max_tokens: Some(crate::service::memory::reference::output_tokens()),
            stream: false,
            ..Default::default()
        },
    };
    let schema = ResponseSchema {
        name: "memory_story_rollup".into(),
        description: Some("Rewrite the story so far from the earlier parts".into()),
        schema: json!({ "type": "object", "properties": { "rollup": { "type": ["string", "null"] } }, "additionalProperties": false }),
    };
    let res = rc
        .ai
        .generate_structured(
            StructuredRequest {
                profile_id: rc.profile_id.to_string(),
                prompt,
                schema,
                model: rc.model.map(str::to_string),
            },
            cancel,
        )
        .await?;
    let text = clean_text(res.value.get("rollup"), MAX_ROLLUP_CHARS).ok_or_else(|| AppError::internal("모델이 줄거리를 비워 보냄"))?;
    sqlx::query("UPDATE memory_summaries SET prev_rollup = rollup, rollup = ?, edited_by_user = 0, rollup_at = ? WHERE id = ?")
        .bind(&text)
        .bind(now_ms())
        .bind(&last.id)
        .execute(rc.db)
        .await?;
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?")
        .bind(&last.id)
        .fetch_one(rc.db)
        .await?;
    row_to_chunk(&row)
}

/// 롤업 고친 것 되돌리기 (한 단계)
pub async fn undo_rollup(db: &SqlitePool, conversation_id: &str) -> Result<Option<SummaryChunk>> {
    let rows = list_chunks(db, conversation_id).await?;
    let Some(last) = valid_prefix(&rows).last().filter(|c| c.prev_rollup.is_some()) else {
        return Ok(None);
    };
    sqlx::query("UPDATE memory_summaries SET rollup = prev_rollup, prev_rollup = NULL, edited_by_user = 0, rollup_at = ? WHERE id = ?")
        .bind(now_ms())
        .bind(&last.id)
        .execute(db)
        .await?;
    let row = sqlx::query("SELECT * FROM memory_summaries WHERE id = ?").bind(&last.id).fetch_one(db).await?;
    Ok(Some(row_to_chunk(&row)?))
}

/// 분기: 분기점(`branch_seq`)까지 덮은 조각만 새 대화로 복제하고, 메시지 id는 seq로 새 대화의 id에 다시 매핑한다
pub async fn copy_for_branch(db: &SqlitePool, from: &str, to: &str, branch_seq: i64) -> Result<u64> {
    let mut tx = db.begin().await?;
    let n = copy_in(&mut tx, from, to, branch_seq).await?;
    tx.commit().await?;
    Ok(n)
}

pub(crate) async fn copy_in(db: &mut sqlx::SqliteConnection, from: &str, to: &str, branch_seq: i64) -> Result<u64> {
    let rows = sqlx::query("SELECT * FROM memory_summaries WHERE conversation_id = ? ORDER BY from_seq ASC, created_at ASC")
        .bind(from)
        .fetch_all(&mut *db)
        .await?
        .iter()
        .map(row_to_chunk)
        .collect::<Result<Vec<_>>>()?;
    let prefix = valid_prefix(&rows);
    if prefix.is_empty() {
        return Ok(0);
    }
    let seq_of_old: HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>("SELECT id, seq FROM messages WHERE conversation_id = ?")
        .bind(from)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .collect();
    let new_by_seq: HashMap<i64, String> = sqlx::query_as::<_, (String, i64)>("SELECT id, seq FROM messages WHERE conversation_id = ?")
        .bind(to)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|(id, seq)| (seq, id))
        .collect();
    let mut copied = 0u64;
    for c in prefix.iter().filter(|c| c.to_seq <= branch_seq) {
        let ids: Vec<String> = c
            .msg_ids
            .iter()
            .filter_map(|old| seq_of_old.get(old).and_then(|s| new_by_seq.get(s)).cloned())
            .collect();
        // 덮은 메시지를 하나라도 못 찾으면 그 뒤는 복제하지 않는다 (원문으로 남는 쪽이 안전)
        if ids.len() != c.msg_ids.len() {
            break;
        }
        let now = now_ms();
        sqlx::query(
                        "INSERT INTO memory_summaries (id, conversation_id, from_seq, to_seq, msg_ids, text, rollup, tokens, edited_by_user, prev_rollup, stale, created_at, updated_at, rollup_at)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, 0, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(to)
        .bind(c.from_seq)
        .bind(c.to_seq)
        .bind(serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into()))
        .bind(&c.text)
        .bind(&c.rollup)
        .bind(c.tokens as i64)
                .bind(i64::from(c.edited_by_user))
                .bind(now)
                .bind(now)
                .bind(now)
                .execute(&mut *db)
        .await?;
        copied += 1;
    }
    Ok(copied)
}

// ---------------------------------------------------------------- 프롬프트에 적용

/// 덮인 원문을 history에서 빼고 줄거리 블록을 만든다 (블록은 부르는 쪽이 `system_rules` 끝에 넣는다).
/// `recall_setup` 전에 불러야 회상 창(window)이 줄어든 history 기준이 된다
pub async fn apply_to_context(
    db: &SqlitePool,
    conversation_id: &str,
    preset: &PresetPrompts,
    opts: &ApplyOptions,
    context: &mut ChatContext,
) -> Option<SummaryApplied> {
    let rows = list_chunks(db, conversation_id).await.ok()?;
    let prefix = valid_prefix(&rows);
    if prefix.is_empty() {
        return None;
    }
    let covered = exclusion_ids(prefix, opts.keep_raw);
    let excluded = exclude_summarized(&mut context.history, &covered);
    if excluded == 0 {
        return None;
    }
    // 원문이 빠진 메시지: 이번에 뺀 것 + 애초에 history 밖(가져온 한도 밖)이던 덮인 메시지
    let still: HashSet<String> = context.history.iter().filter_map(|h| h.message_id.clone()).collect();
    let excluded_ids: HashSet<String> = covered.iter().filter(|id| !still.contains(*id)).cloned().collect();
    let (mut block, chunks) = story_block(&app_prompts::memory_graph_story_header(preset), prefix, &excluded_ids, opts.story_max_tokens)?;
    if opts.state_snapshot {
        let nodes = super::repo::list_visible_nodes_for_conversation(db, conversation_id, Some(super::NodeLifecycle::Active), None)
            .await
            .unwrap_or_default();
        if let Some(s) = state_block(&app_prompts::memory_graph_state_header(preset), &nodes) {
            block.push_str("\n\n");
            block.push_str(&s);
        }
    }
    Some(SummaryApplied {
        excluded: excluded as u32,
        chunks,
        tokens: count_tokens(&block) as u32,
        block: Some(block),
    })
}

// ---------------------------------------------------------------- 실행

/// 요약 실행에 필요한 것
pub struct RunCtx<'a> {
    pub db: &'a SqlitePool,
    pub store: &'a MemoryStore,
    pub ai: &'a AiService,
    pub profile_id: &'a str,
    /// 쓸 모델 (None = 그 API의 기본 모델). `hooks::route_for`로 정한다
    pub model: Option<&'a str>,
    pub cfg: &'a MemoryGraphSetting,
    pub mem_cfg: &'a MemorySetting,
    pub story_now: Option<&'a str>,
    pub preset: &'a PresetPrompts,
    /// 프리셋 컨텍스트 한도 (조각 크기)
    pub context_limit: usize,
    /// 요약·추출 입력에도 대화와 같은 프롬프트용 정규식을 거친다 (M83, 간단 요약과 같음)
    pub regex: Option<&'a crate::service::chat::regex_processor::RegexProcessor>,
}

/// 조각 원문에 프롬프트용 정규식을 건다. 깊이는 대화 끝에서 센 메시지 수 (간단 요약 `run_once`와 같음)
fn apply_prompt_regex(
    rx: Option<&crate::service::chat::regex_processor::RegexProcessor>,
    visible: &[ExtractMessage],
    chunk: Vec<ExtractMessage>,
) -> Vec<ExtractMessage> {
    let Some(rx) = rx else { return chunk };
    let total = visible.len();
    chunk
        .into_iter()
        .map(|mut m| {
            if let Some(place) = crate::models::regex::RegexPlacement::for_role(&m.role) {
                let at = visible.iter().position(|v| v.id == m.id).unwrap_or(total);
                m.content = rx.apply(&m.content, place, &[crate::models::regex::RegexTarget::Prompt], Some(total.saturating_sub(at)));
            }
            m
        })
        .collect()
}

/// 지금 상태 (조각·남은 메시지)
pub async fn status(db: &SqlitePool, conversation_id: &str, cfg: &MemoryGraphSetting) -> Result<SummaryStatus> {
    let visible = extract::load_visible_messages(db, conversation_id).await?;
    let confirmed = &visible[..extract::confirmed_len(&visible, cfg.confirm_tail)];
    let mut chunks = list_chunks(db, conversation_id).await?;
    let prefix = valid_prefix(&chunks);
    let boundary = prefix.last().map_or(0, |c| c.to_seq);
    let covered = covered_ids(prefix);
    let pending = pending_count(confirmed, boundary);
    let every = cfg.summary_every();
    let stale_from = chunks.get(prefix.len()).map(|c| c.id.clone());
    let rollup_outdated = rollup_outdated(prefix);
    if let (Some(latest_confirmed), Some(relations)) = (confirmed.last(), relations_without_summary(db, conversation_id).await?) {
        if latest_confirmed.seq == relations.to_seq {
            chunks.push(relations);
        }
    }
    Ok(SummaryStatus {
        total: visible.len() as u32,
        summarized: visible.iter().filter(|m| covered.contains(&m.id)).count() as u32,
        pending: pending as u32,
        until_next: every.saturating_sub(pending) as u32,
        summary_every: every as u32,
        auto: cfg.auto_extract,
        stale_from,
        rollup_outdated,
        chunks,
        auto_failure: None,
    })
}

/// 처리할 메시지·조각 수와 예상 토큰 (AI 호출 없음)
pub async fn preview(db: &SqlitePool, conversation_id: &str, cfg: &MemoryGraphSetting, context_limit: usize) -> Result<SummaryPreview> {
    let visible = extract::load_visible_messages(db, conversation_id).await?;
    let confirmed = &visible[..extract::confirmed_len(&visible, cfg.confirm_tail)];
    let chunks = list_chunks(db, conversation_id).await?;
    let mut boundary = valid_prefix(&chunks).last().map_or(0, |c| c.to_seq);
    let cap = chunk_cap_tokens(context_limit);
    let (mut messages, mut n, mut tokens) = (0usize, 0usize, 0usize);
    loop {
        let chunk = plan_chunk(confirmed, boundary, cap, CHUNK_MAX_MSGS);
        let Some(last) = chunk.last() else { break };
        boundary = last.seq;
        messages += chunk.len();
        n += 1;
        tokens += chunk.iter().map(|m| count_tokens(&m.content) + 8).sum::<usize>() + PER_CHUNK_OVERHEAD;
    }
    Ok(SummaryPreview {
        messages: messages as u32,
        chunks: n as u32,
        est_tokens: tokens as u32,
    })
}

/// 조각의 대화를 `이름: 글` 줄로 (`with_seq`면 앞에 `(seq:N)`)
fn conversation_lines(ctx: &ConversationContext, chunk: &[ExtractMessage], with_seq: bool) -> String {
    let mut out = String::new();
    for m in chunk {
        let speaker = if !m.name.is_empty() {
            m.name.as_str()
        } else if m.role == "user" {
            ctx.persona_name.as_str()
        } else {
            ctx.character_name.as_str()
        };
        if with_seq {
            out.push_str(&format!("(seq:{}) {speaker}: {}\n", m.seq, m.content));
        } else {
            out.push_str(&format!("{speaker}: {}\n", m.content));
        }
    }
    out
}

/// 조각 요약이 관계가 바뀌었다고 했을 때만 부르는 관계도 받기 (M91). 받은 관계도를 이 조각에 붙인다
async fn request_relations(
    rc: &RunCtx<'_>,
    ctx: &ConversationContext,
    chunk: &[ExtractMessage],
    prev: &[crate::service::memory::relations::Relation],
    cancel: &CancellationToken,
) -> Result<Option<Vec<crate::service::memory::relations::Relation>>> {
    let prompt = PromptMessage {
        messages: vec![
            PromptMessageItem {
                role: PromptRole::System,
                token: 0,
                content: crate::service::memory::relations::instruction(rc.preset, prev),
                images: vec![],
                source: None,
            },
            PromptMessageItem {
                role: PromptRole::User,
                token: 0,
                content: format!("[Conversation]\n{}", conversation_lines(ctx, chunk, false)),
                images: vec![],
                source: None,
            },
        ],
        chat_options: ChatOptions {
            temperature: Some(0.2),
            max_tokens: Some(crate::service::memory::relations::EXTRA_OUTPUT_TOKENS * 2),
            stream: false,
            ..Default::default()
        },
    };
    let mut schema = ResponseSchema {
        name: "memory_relations".into(),
        description: Some("Relationship map between the characters at the end of the conversation".into()),
        schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    };
    crate::service::memory::relations::add_schema_field(&mut schema);
    let res = rc
        .ai
        .generate_structured(
            StructuredRequest {
                profile_id: rc.profile_id.to_string(),
                prompt,
                schema,
                model: rc.model.map(str::to_string),
            },
            cancel,
        )
        .await?;
    Ok(crate::service::memory::relations::from_json(&res.value))
}

async fn update_relations(
    rc: &RunCtx<'_>,
    ctx: &ConversationContext,
    chunk: &[ExtractMessage],
    prev: &[crate::service::memory::relations::Relation],
    chunk_id: &str,
    cancel: &CancellationToken,
) -> Result<()> {
    if let Some(rel) = request_relations(rc, ctx, chunk, prev, cancel).await? {
        save_relations(rc.db, chunk_id, &rel).await?;
    }
    Ok(())
}

/// 조각 요약이 프로필을 고쳐 써야 한다고 했을 때만 부르는 프로필 고쳐 쓰기 (M82). 바꾼 것이 있으면 true
async fn update_profiles(
    rc: &RunCtx<'_>,
    ctx: &ConversationContext,
    conversation_id: &str,
    chunk: &[ExtractMessage],
    cancel: &CancellationToken,
) -> Result<bool> {
    let Some(req) = crate::service::memory::profile::request(
        rc.db,
        conversation_id,
        &ctx.character_id,
        &ctx.persona_id,
        rc.preset,
        crate::service::memory::profile::OutputFormat::Json,
    )
    .await
    else {
        return Ok(false);
    };
    let user = format!("{}\n\n[Conversation]\n{}", req.current, conversation_lines(ctx, chunk, false));
    let prompt = PromptMessage {
        messages: vec![
            PromptMessageItem {
                role: PromptRole::System,
                token: 0,
                content: req.instruction,
                images: vec![],
                source: None,
            },
            PromptMessageItem {
                role: PromptRole::User,
                token: 0,
                content: user,
                images: vec![],
                source: None,
            },
        ],
        chat_options: ChatOptions {
            temperature: Some(0.2),
            max_tokens: Some(crate::service::memory::reference::output_tokens() + crate::service::memory::profile::EXTRA_OUTPUT_TOKENS),
            stream: false,
            ..Default::default()
        },
    };
    let mut schema = ResponseSchema {
        name: "memory_profile_update".into(),
        description: Some("Rewrite the profiles that the conversation changed".into()),
        schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    };
    extract::add_profile_fields(&mut schema);
    let value = rc
        .ai
        .generate_structured(
            StructuredRequest {
                profile_id: rc.profile_id.to_string(),
                prompt,
                schema,
                model: rc.model.map(str::to_string),
            },
            cancel,
        )
        .await?;
    crate::service::memory::profile::save(rc.db, conversation_id, &crate::service::memory::profile::from_json(&value.value)).await
}

/// 요약만 받는 호출 (로컬 모드·추출 커서가 이미 지난 조각)
async fn summarize_only(
    rc: &RunCtx<'_>,
    ctx: &ConversationContext,
    chunk: &[ExtractMessage],
    story: &StoryRequest,
    cancel: &CancellationToken,
) -> Result<Value> {
    let mut user = format!("- Character: {} / User persona: {}\n", ctx.character_name, ctx.persona_name);
    user.push_str("\n[Conversation]\n");
    // 챕터를 받을 때는 AI가 가리킬 수 있게 seq를 붙인다 (추출 요청과 같은 꼴)
    user.push_str(&conversation_lines(ctx, chunk, story.chapters.is_some()));
    let mut prompt = PromptMessage {
        messages: vec![
            PromptMessageItem {
                role: PromptRole::System,
                token: 0,
                content: "You summarize a roleplay or chat conversation for long-term memory. Output only the JSON object with `summary` and `rollup`.".into(),
                images: vec![],
                source: None,
            },
            PromptMessageItem {
                role: PromptRole::User,
                token: 0,
                content: user,
                images: vec![],
                source: None,
            },
        ],
        chat_options: ChatOptions {
            temperature: Some(0.2),
            max_tokens: Some(crate::service::memory::reference::output_tokens()),
            stream: false,
            ..Default::default()
        },
    };
    if let Some(r) = crate::service::memory::reference::build(
        rc.db,
        &ctx.conversation_id,
        &ctx.character_id,
        &ctx.persona_id,
        &extract::scan_text(chunk),
        rc.preset,
    )
    .await
    {
        extract::insert_reference(&mut prompt, &r);
    }
    extract::attach_story_request(&mut prompt, story, rc.preset);
    let mut schema = ResponseSchema {
        name: "memory_story_summary".into(),
        description: Some("Summarize a conversation chunk and update the story so far".into()),
        schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    };
    extract::add_story_fields(&mut schema);
    if story.chapters.is_some() {
        crate::service::memory::chapters::add_schema_field(&mut schema);
    }
    if story.relations_check.is_some() {
        crate::service::memory::relations::add_check_field(&mut schema);
    }
    if story.profile_check.is_some() {
        extract::add_profile_check_field(&mut schema);
    }
    let res = rc
        .ai
        .generate_structured(
            StructuredRequest {
                profile_id: rc.profile_id.to_string(),
                prompt,
                schema,
                model: rc.model.map(str::to_string),
            },
            cancel,
        )
        .await?;
    Ok(res.value)
}

/// 조각 하나를 처리한다. 처리할 조각이 없으면 None
pub async fn run_chunk(rc: &RunCtx<'_>, conversation_id: &str, min_pending: usize, cancel: &CancellationToken) -> Result<Option<SummaryRunReport>> {
    let ctx = extract::load_conversation_context(rc.db, conversation_id).await?;
    let visible = extract::load_visible_messages(rc.db, conversation_id).await?;
    let confirmed = &visible[..extract::confirmed_len(&visible, rc.cfg.confirm_tail)];
    let rows = list_chunks(rc.db, conversation_id).await?;
    let prefix = valid_prefix(&rows);
    let boundary = prefix.last().map_or(0, |c| c.to_seq);
    if pending_count(confirmed, boundary) < min_pending.max(1) {
        return Ok(None);
    }
    let chunk = plan_chunk(confirmed, boundary, chunk_cap_tokens(rc.context_limit), CHUNK_MAX_MSGS);
    if chunk.is_empty() {
        return Ok(None);
    }
    let extract_cursor = repo::get_cursor(rc.db, ctx.scope, conversation_id).await?.map_or(0, |c| c.last_extracted_seq);
    let (chunk, summary_only) = split_at_extract_cursor(chunk, extract_cursor);
    if chunk.is_empty() {
        return Ok(None);
    }
    let chunk = apply_prompt_regex(rc.regex, &visible, chunk);

    // 직전 조각의 관계도를 이어 받는다 (없으면 그 앞의 가장 가까운 것)
    let prev_relations = prefix.iter().rev().find_map(|c| c.relations.as_deref()).unwrap_or_default();
    // 새 조각이 RECENT_CHUNKS번째를 넘으면 가장 오래된 최근 조각을 롤업으로 접는다
    let n = prefix.len();
    let story = StoryRequest {
        prev_rollup: prefix.last().map(|c| c.rollup.clone()).unwrap_or_default(),
        fold: (n >= RECENT_CHUNKS).then(|| prefix[n - RECENT_CHUNKS].text.clone()),
        profile_check: crate::service::memory::profile::check_instruction(&ctx.character_name, &ctx.persona_name, rc.preset),
        chapters: crate::service::memory::chapters::request(rc.preset, crate::service::memory::chapters::OutputFormat::Json),
        relations_check: crate::service::memory::relations::check_request(rc.preset, prev_relations),
    };

    let mut report = SummaryRunReport::default();
    let value = if summary_only || rc.cfg.local_simple_mode {
        let v = summarize_only(rc, &ctx, &chunk, &story, cancel).await?;
        if !summary_only {
            // 로컬 모드: 같은 조각을 기존 단순 추출로 따로
            let (r, _) = extract::run_extract_batch(
                rc.db,
                rc.store,
                rc.ai,
                rc.profile_id,
                rc.model,
                rc.cfg,
                rc.mem_cfg,
                &ctx,
                &chunk,
                rc.story_now,
                rc.preset,
                None,
                cancel,
            )
            .await?;
            report.memories_created += r.created;
        }
        v
    } else {
        let (r, v) = extract::run_extract_batch(
            rc.db,
            rc.store,
            rc.ai,
            rc.profile_id,
            rc.model,
            rc.cfg,
            rc.mem_cfg,
            &ctx,
            &chunk,
            rc.story_now,
            rc.preset,
            Some(&story),
            cancel,
        )
        .await?;
        report.memories_created += r.created;
        v
    };

    match clean_text(value.get("summary"), MAX_SUMMARY_CHARS) {
        Some(text) => {
            let rollup = match &story.fold {
                // 접을 것이 있었는데 롤업이 비면 접지 않은 채 직전 롤업에 이어 붙인다 (정보를 잃지 않게)
                Some(f) => clean_text(value.get("rollup"), MAX_ROLLUP_CHARS).unwrap_or_else(|| {
                    format!("{}\n{}", story.prev_rollup.trim(), f.trim())
                        .trim()
                        .chars()
                        .take(MAX_ROLLUP_CHARS)
                        .collect()
                }),
                None => story.prev_rollup.clone(),
            };
            let saved = insert_chunk(rc.db, conversation_id, &chunk, &text, &rollup).await?;
            // 관계도는 바뀌었다고 했을 때만 따로 받는다 (M91). 실패해도 조각은 남고 자동으로 다시 시도하지 않는다
            if story.relations_check.is_some() && crate::service::memory::relations::changed_in(&value) {
                if let Err(e) = update_relations(rc, &ctx, &chunk, prev_relations, &saved.id, cancel).await {
                    eprintln!("[memory_graph] 관계도 받기 실패: {e}");
                }
            }
            // 프로필은 고쳐 써야 한다고 했을 때만 따로 고쳐 쓴다 (M82). 실패해도 조각은 남기고 자동으로 다시 시도하지 않는다
            if story.profile_check.is_some() && crate::service::memory::profile::changed_in(&value) {
                match update_profiles(rc, &ctx, conversation_id, &chunk, cancel).await {
                    Ok(true) => report.profiles_updated = 1,
                    Ok(false) => {}
                    Err(e) => eprintln!("[memory_graph] 프로필 고쳐 쓰기 실패: {e}"),
                }
            }
            if story.chapters.is_some() {
                let got = crate::service::memory::chapters::from_json(&value);
                let marks = crate::service::memory::chapters::resolve(&got, |at| chunk.iter().find(|m| m.seq == at).map(|m| m.id.as_str()));
                report.chapters_added = crate::service::memory::chapters::apply(rc.db, conversation_id, &marks).await.unwrap_or(0) as u32;
            }
            report.chunks_saved = 1;
            report.messages_covered = chunk.len() as u32;
        }
        None => report.summary_missing = 1,
    }
    Ok(Some(report))
}

/// 남은 조각을 차례로 처리한다 (초기 처리 `min_pending = 1`, 자동 `min_pending = N`). 조각마다 저장하므로 취소해도 앞의 것은 남는다
pub async fn run_all(
    rc: &RunCtx<'_>,
    conversation_id: &str,
    min_pending: usize,
    max_chunks: usize,
    cancel: &CancellationToken,
    mut progress: impl FnMut(&SummaryRunReport),
) -> Result<SummaryRunReport> {
    let mut total = SummaryRunReport::default();
    for _ in 0..max_chunks {
        if cancel.is_cancelled() {
            total.cancelled = true;
            break;
        }
        let Some(r) = run_chunk(rc, conversation_id, min_pending, cancel).await? else {
            break;
        };
        total.chunks_saved += r.chunks_saved;
        total.messages_covered += r.messages_covered;
        total.memories_created += r.memories_created;
        total.summary_missing += r.summary_missing;
        total.chapters_added += r.chapters_added;
        total.profiles_updated += r.profiles_updated;
        progress(&total);
        // 요약 칸이 비면 같은 조각을 계속 부르지 않는다 (자동 재시도 없음)
        if r.summary_missing > 0 {
            break;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    fn msg(seq: i64, role: &str) -> ExtractMessage {
        ExtractMessage {
            id: format!("m{seq}"),
            seq,
            role: role.into(),
            name: String::new(),
            content: format!("line {seq}"),
            content_hash: String::new(),
        }
    }

    fn convo(n: i64) -> Vec<ExtractMessage> {
        (1..=n).map(|s| msg(s, if s % 2 == 1 { "user" } else { "assistant" })).collect()
    }

    fn chunk(from: i64, to: i64, stale: bool) -> SummaryChunk {
        SummaryChunk {
            id: format!("s{from}"),
            conversation_id: "conv1".into(),
            from_seq: from,
            to_seq: to,
            msg_ids: (from..=to).map(|s| format!("m{s}")).collect(),
            text: format!("summary {from}-{to}"),
            rollup: String::new(),
            tokens: 0,
            edited_by_user: false,
            prev_rollup: None,
            stale,
            created_at: 0,
            updated_at: 0,
            rollup_at: 0,
            relations: None,
        }
    }

    fn hist(ids: &[&str]) -> Vec<HistoryItem> {
        ids.iter()
            .map(|id| HistoryItem {
                role: "user".into(),
                content: id.to_string(),
                message_id: Some(id.to_string()),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn valid_prefix_stops_at_first_stale() {
        let rows = vec![chunk(1, 10, false), chunk(11, 20, true), chunk(21, 30, false)];
        assert_eq!(valid_prefix(&rows).len(), 1);
        let covered = covered_ids(valid_prefix(&rows));
        assert!(covered.contains("m10") && !covered.contains("m11") && !covered.contains("m25"));
    }

    #[test]
    fn plan_chunk_respects_boundary_caps_and_turn_edges() {
        let c = convo(30);
        // 경계 뒤부터, 개수 상한
        let ch = plan_chunk(&c, 10, 100_000, 9);
        assert_eq!(ch.first().unwrap().seq, 11);
        // 9개째(seq 19)는 user이고 다음이 assistant라 미룬다
        assert_eq!(ch.last().unwrap().seq, 18);
        // 남은 게 한 개뿐이면 user여도 담는다
        let one = plan_chunk(&convo(1), 0, 100_000, 10);
        assert_eq!(one.len(), 1);
        // 토큰 상한이 작아도 최소 한 개
        assert!(!plan_chunk(&c, 0, 1, 40).is_empty());
        assert_eq!(pending_count(&c, 25), 5);
    }

    #[test]
    fn split_at_extract_cursor_cuts_or_marks_summary_only() {
        let ch = plan_chunk(&convo(20), 0, 100_000, 40);
        let (a, only) = split_at_extract_cursor(ch.clone(), 0);
        assert_eq!((a.len(), only), (20, false));
        let (b, only) = split_at_extract_cursor(ch.clone(), 8);
        assert_eq!((b.last().unwrap().seq, only), (8, true));
        let (c, only) = split_at_extract_cursor(ch, 99);
        assert_eq!((c.len(), only), (20, true));
    }

    #[test]
    fn exclude_drops_every_covered_message_and_keeps_the_rest() {
        let mut h = hist(&["m1", "m2", "m3", "x4", "m5", "m6"]);
        // 원문이 아닌 블록(메시지 id 없음)은 그대로
        h.insert(
            2,
            HistoryItem {
                role: "user".into(),
                content: "note".into(),
                ..Default::default()
            },
        );
        let covered: HashSet<String> = ["m1", "m2", "m3", "m5", "m6"].iter().map(|s| s.to_string()).collect();
        let removed = exclude_summarized(&mut h, &covered);
        assert_eq!(removed, 5);
        let left: Vec<String> = h.iter().map(|x| x.content.clone()).collect();
        // x4는 덮이지 않았으므로(동기화로 끼어든 메시지 등) 남는다
        assert_eq!(left, vec!["note", "x4"]);
    }

    #[test]
    fn story_block_uses_last_rollup_and_recent_excluded_chunks() {
        let mut rows = vec![chunk(1, 2, false), chunk(3, 4, false), chunk(5, 6, false), chunk(7, 8, false)];
        rows[3].rollup = "Long ago.".into();
        let excluded: HashSet<String> = ["m3", "m4", "m5"].iter().map(|s| s.to_string()).collect();
        let (b, n) = story_block("[H]", &rows, &excluded, STORY_MAX_TOKENS).unwrap();
        assert!(b.starts_with("[H]\nLong ago."));
        // 최근 3개(3-4, 5-6, 7-8) 중 원문이 빠진 것만
        assert!(b.contains("summary 3-4") && b.contains("summary 5-6") && !b.contains("summary 7-8") && !b.contains("summary 1-2"));
        assert_eq!(n, 3);
        assert!(story_block("[H]", &rows[..1], &HashSet::new(), STORY_MAX_TOKENS).is_none());
    }

    #[test]
    fn long_story_block_drops_older_recent_chunks_first() {
        let mut rows = vec![chunk(1, 2, false), chunk(3, 4, false), chunk(5, 6, false)];
        rows[0].text = "가".repeat(STORY_MAX_TOKENS * 2);
        rows[1].text = "older but short".into();
        let excluded: HashSet<String> = (1..=6).map(|i| format!("m{i}")).collect();
        let (b, n) = story_block("[H]", &rows, &excluded, STORY_MAX_TOKENS).unwrap();
        assert!(!b.contains("가가가") && b.contains("older but short") && b.contains("summary 5-6"));
        assert_eq!(n, 2);
        // 가장 최근 조각 하나는 길어도 남김
        rows[2].text = "나".repeat(STORY_MAX_TOKENS * 2);
        let (b, n) = story_block("[H]", &rows, &excluded, STORY_MAX_TOKENS).unwrap();
        assert!(b.contains("나나나") && n == 1);
    }

    #[test]
    fn story_cap_follows_context_size() {
        assert_eq!(story_cap(0), STORY_MAX_TOKENS);
        assert_eq!(story_cap(8_000), 1_333);
        assert_eq!(story_cap(2_000), STORY_MIN_TOKENS);
        assert_eq!(story_cap(200_000), STORY_MAX_TOKENS);
    }

    #[test]
    fn chunk_cap_is_clamped() {
        assert_eq!(chunk_cap_tokens(1_000), CHUNK_MIN_TOKENS);
        assert_eq!(chunk_cap_tokens(20_000), 5_000);
        assert_eq!(chunk_cap_tokens(1_000_000), CHUNK_MAX_TOKENS);
    }

    async fn db() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
        sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', '유나', 1, 1)")
            .execute(&pool)
            .await
            .unwrap();
        for c in ["conv1", "conv2"] {
            sqlx::query("INSERT INTO conversations (id, title, character_id, mode, created_at, updated_at) VALUES (?, 't', 'c1', 'chat', 1, 1)")
                .bind(c)
                .execute(&pool)
                .await
                .unwrap();
        }
        for s in 1..=12i64 {
            let role = if s % 2 == 1 { "user" } else { "assistant" };
            for (c, prefix) in [("conv1", "m"), ("conv2", "b")] {
                sqlx::query("INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 1, 1)")
                    .bind(format!("{prefix}{s}"))
                    .bind(c)
                    .bind(s)
                    .bind(role)
                    .bind(format!("line {s}"))
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }
        pool
    }

    #[tokio::test]
    async fn stale_tail_rollback_and_reset() {
        let pool = db().await;
        let c = convo(12);
        insert_chunk(&pool, "conv1", &c[0..4], "a", "").await.unwrap();
        insert_chunk(&pool, "conv1", &c[4..8], "b", "").await.unwrap();
        insert_chunk(&pool, "conv1", &c[8..12], "c", "R").await.unwrap();
        assert_eq!(valid_prefix(&list_chunks(&pool, "conv1").await.unwrap()).len(), 3);

        // 덮은 메시지 편집 → 그 조각부터 제외에 쓰지 않음
        assert_eq!(mark_stale_for_message(&pool, "conv1", "m6").await.unwrap(), 1);
        assert_eq!(mark_stale_for_message(&pool, "conv1", "zzz").await.unwrap(), 0);
        let rows = list_chunks(&pool, "conv1").await.unwrap();
        assert_eq!(valid_prefix(&rows).len(), 1);

        // 꼬리 삭제: seq 10 뒤를 덮은 조각은 지운다
        assert_eq!(on_tail_rollback(&pool, "conv1", 10).await.unwrap(), 1);
        // 여기부터 지우기
        let rows = list_chunks(&pool, "conv1").await.unwrap();
        assert_eq!(delete_from(&pool, "conv1", Some(&rows[1].id)).await.unwrap(), 1);
        assert_eq!(list_chunks(&pool, "conv1").await.unwrap().len(), 1);
    }

    #[test]
    fn rollup_is_outdated_when_a_folded_chunk_changes_later() {
        let mut rows: Vec<SummaryChunk> = (0..5).map(|i| chunk(i * 2 + 1, i * 2 + 2, false)).collect();
        for r in &mut rows {
            r.updated_at = 10;
            r.rollup_at = 10;
        }
        assert!(!rollup_outdated(&rows));
        // 최근 조각(뒤 3개)이 바뀐 건 롤업과 상관없음
        rows[3].updated_at = 20;
        assert!(!rollup_outdated(&rows));
        // 접힌 조각(앞 2개)이 롤업 뒤에 바뀌면 낡음
        rows[1].updated_at = 20;
        assert!(rollup_outdated(&rows));
        rows[4].rollup_at = 30;
        assert!(!rollup_outdated(&rows));
        assert!(!rollup_outdated(&rows[..3]));
    }

    #[tokio::test]
    async fn editing_a_stale_chunk_puts_it_back_without_touching_later_ones() {
        let pool = db().await;
        let c = convo(12);
        insert_chunk(&pool, "conv1", &c[0..4], "a", "").await.unwrap();
        insert_chunk(&pool, "conv1", &c[4..8], "b", "").await.unwrap();
        insert_chunk(&pool, "conv1", &c[8..12], "c", "R").await.unwrap();
        mark_stale_for_message(&pool, "conv1", "m6").await.unwrap();
        let rows = list_chunks(&pool, "conv1").await.unwrap();
        assert_eq!(valid_prefix(&rows).len(), 1);
        let saved = save_chunk_text(&pool, "conv1", &rows[1].id, "  b fixed  ").await.unwrap();
        assert_eq!(saved.text, "b fixed");
        assert!(!saved.stale);
        let rows = list_chunks(&pool, "conv1").await.unwrap();
        assert_eq!(valid_prefix(&rows).len(), 3);
        assert_eq!(rows[2].text, "c");
        assert!(save_chunk_text(&pool, "conv1", &rows[0].id, "   ").await.is_err());
        assert!(save_chunk_text(&pool, "conv2", &rows[0].id, "x").await.is_err());
    }

    #[tokio::test]
    async fn rollup_edit_undo_and_branch_copy_remaps_ids() {
        let pool = db().await;
        let c = convo(12);
        insert_chunk(&pool, "conv1", &c[0..4], "a", "").await.unwrap();
        insert_chunk(&pool, "conv1", &c[4..8], "b", "old").await.unwrap();
        let edited = save_rollup(&pool, "conv1", "new").await.unwrap();
        assert_eq!((edited.rollup.as_str(), edited.edited_by_user), ("new", true));
        let undone = undo_rollup(&pool, "conv1").await.unwrap().unwrap();
        assert_eq!(undone.rollup, "old");
        assert!(undo_rollup(&pool, "conv1").await.unwrap().is_none());

        // 분기점 seq 6: 1-4 조각만 복제, id는 conv2(b*)로
        assert_eq!(copy_for_branch(&pool, "conv1", "conv2", 6).await.unwrap(), 1);
        let copied = list_chunks(&pool, "conv2").await.unwrap();
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].msg_ids, vec!["b1", "b2", "b3", "b4"]);
    }

    #[tokio::test]
    async fn apply_to_context_excludes_only_covered_and_builds_block() {
        let pool = db().await;
        let c = convo(12);
        insert_chunk(&pool, "conv1", &c[0..8], "early part", "").await.unwrap();
        let ids: Vec<String> = (1..=12).map(|s| format!("m{s}")).collect();
        let mut ctx = ChatContext {
            history: hist(&ids.iter().map(String::as_str).collect::<Vec<_>>()),
            ..Default::default()
        };
        let applied = apply_to_context(
            &pool,
            "conv1",
            &PresetPrompts::default(),
            &ApplyOptions {
                keep_raw: 0,
                ..Default::default()
            },
            &mut ctx,
        )
        .await
        .unwrap();
        // 덮인 m1~m8은 모두 빠진다
        assert_eq!(applied.excluded, 8);
        assert_eq!(ctx.history.first().unwrap().content, "m9");
        assert!(applied.block.unwrap().contains("early part"));
        // 조각이 없으면 아무것도 하지 않음
        let mut ctx2 = ChatContext {
            history: hist(&["b1"]),
            ..Default::default()
        };
        assert!(apply_to_context(
            &pool,
            "conv2",
            &PresetPrompts::default(),
            &ApplyOptions {
                keep_raw: 0,
                ..Default::default()
            },
            &mut ctx2
        )
        .await
        .is_none());
        // 최근 원문 남기기 (M81): 덮인 m1~m8 중 마지막 3개(m6~m8)는 원문으로, 조각 요약도 그대로 들어감
        let mut ctx3 = ChatContext {
            history: hist(&ids.iter().map(String::as_str).collect::<Vec<_>>()),
            ..Default::default()
        };
        let kept = apply_to_context(
            &pool,
            "conv1",
            &PresetPrompts::default(),
            &ApplyOptions {
                keep_raw: 3,
                ..Default::default()
            },
            &mut ctx3,
        )
        .await
        .unwrap();
        assert_eq!(kept.excluded, 5);
        assert_eq!(ctx3.history.first().unwrap().content, "m6");
        assert!(kept.block.unwrap().contains("early part"));
        // 남길 수가 덮인 것보다 많으면 아무것도 빼지 않음
        let mut ctx4 = ChatContext {
            history: hist(&ids.iter().map(String::as_str).collect::<Vec<_>>()),
            ..Default::default()
        };
        assert!(apply_to_context(
            &pool,
            "conv1",
            &PresetPrompts::default(),
            &ApplyOptions {
                keep_raw: 20,
                ..Default::default()
            },
            &mut ctx4
        )
        .await
        .is_none());
    }
}
