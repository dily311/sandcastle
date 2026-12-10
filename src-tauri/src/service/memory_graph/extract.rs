//! 채팅(`chat`)·폰(`phone.msg`) 구조화 기억 추출 파이프라인 (5-P-2, 5-P-7, 5-P-8, 5-P-9, ADR-042).
//!
//! - Least Privilege: 숨김(`meta.hidden`), 엿보기(`conversations.meta.phone`), 제외(`meta.memoryOff`), `seenOnly` 메시지는 제외.
//! - 확정 버퍼(Confirmation Buffer): 기본 추출은 최근 `confirm_tail`(기본 4)개 미확정 턴을 제외한다(`include_recent = true` 수동 선택 시만 포함).
//! - 영어 사용자 편집 가능 프롬프트(`app_prompts::memory_graph_extract`) + 추출 모델 오버라이드(`cfg.model`) 반영.
//! - 배치 관련성 Top-K 후보 선정(관련성 상위 10 + 최근 갱신 5)으로 16번째 이후 기억도 `update`/`reinforce` 가능.
//! - 이중 시간축(`validFromReal`/`validUntilReal`/`validFromStory`/`validUntilStory`)과 기록 시간(`createdAt`/`updatedAt`) 분리.
//! - 추출 중 계산한 후보 벡터는 즉시 `memory.db.node_vectors`에 저장하고 잔여 Outbox를 드레인해 이중 임베딩을 없앤다.
//! - Tombstone 차단: 정규화 해시 일치 + 보수적 의미 유사도(`>= tombstone_block_min`, 기본 0.94) + 전체 원문 기반 언어별 극성/상태전환 예외.
//! - 실패·예산 초과·스키마 불일치 시 자동 재시도하지 않는다.

use std::collections::{HashMap, HashSet};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use tokio_util::sync::CancellationToken;

use crate::{
    adapter::{EmbedTask, ResponseSchema},
    error::{AppError, Result},
    models::{
        ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole},
        settings::{MemoryGraphSetting, MemorySetting},
    },
    service::{
        ai::{AiService, EmbedInput, StructuredRequest},
        app_prompts::{self, PresetPrompts, NO_PRESET},
        memory::{
            self,
            store::{decode_vector, dot, normalize, MemoryStore},
        },
    },
};

use super::{
    lang_rules, node_embed_hash, node_embed_text, normalized_content_hash, recall,
    repo::{self, CreateNodeInput, ListNodesFilter, ProposeUpdateInput, SupersedeInput},
    static_block::linked_ids,
    sync_index, ConfidenceLevel, EdgeKind, EmbeddingThresholds, MemoryFrame, MemoryNode, MemoryScope, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin,
    PromotionState, ProposalKind, SourceRef,
};

pub const FEATURE: &str = "memory_graph";

/// `subjectType`은 스키마에서 enum으로 묶지 않는다: 모델이 `type` 값("relationship" 등)을 넣는 일이 잦아,
/// enum이면 응답 전체가 스키마 오류로 버려진다. 파싱에서 모르는 값은 unknown으로 받는다 (`MemorySubjectType::parse_or_unknown`)
const SUBJECT_TYPE_HINT: &str = "One of: person, event, item, place, group, concept, unknown";
pub const MAX_CONTENT_CHARS: usize = 300;
pub const MAX_BATCH_MSGS: usize = 30;
pub const CANDIDATE_NODE_LIMIT: usize = 15;
pub const CANDIDATE_RELEVANT_SLOTS: usize = 10;
pub const TOMBSTONE_HINT_LIMIT: usize = 5;

/// 두 문장 사이에 부정·상태전환 단서어의 비대칭이 있는지 언어별 규칙(`lang_rules`)으로 검사한다.
pub fn has_polarity_or_transition_mismatch(a: &str, b: &str) -> bool {
    lang_rules::has_polarity_or_transition_mismatch(a, b)
}

#[derive(Debug, Clone)]
pub struct ExtractMessage {
    pub id: String,
    pub seq: i64,
    pub role: String,
    pub name: String,
    pub content: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtractReport {
    pub processed_messages: u32,
    pub created: u32,
    pub updated: u32,
    pub proposed: u32,
    pub reinforced: u32,
    pub skipped: u32,
    pub rejected_hallucinated_targets: u32,
    pub rejected_invalid_items: u32,
    pub blocked_by_tombstone: u32,
    pub promoted_candidates: u32,
    pub confirmed_memories: Vec<String>,
    pub cursor_seq: i64,
    pub status: String,
}

fn record_confirmed_memory(report: &mut ExtractReport, content: &str) {
    if !report.confirmed_memories.iter().any(|saved| saved == content) {
        report.confirmed_memories.push(content.to_string());
    }
}

#[derive(Debug, Clone)]
pub struct ConversationContext {
    pub conversation_id: String,
    pub character_id: String,
    pub persona_id: String,
    pub scope: MemoryScope,
    pub character_name: String,
    pub persona_name: String,
}

fn meta_bool(meta: Option<&str>, key: &str) -> bool {
    meta.and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|v| v.get(key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn is_peek_conversation(meta: Option<&str>) -> bool {
    meta.and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .is_some_and(|v| v.get("phone").is_some_and(|p| !p.is_null() && p.as_bool() != Some(false)))
}

/// 대화 소유권·Least Privilege 검증 및 기본 컨텍스트 조회
pub async fn load_conversation_context(db: &SqlitePool, conversation_id: &str) -> Result<ConversationContext> {
    let row = sqlx::query(
        "SELECT c.id, c.character_id, c.persona_id, c.mode, c.meta,
                COALESCE(ch.name, '') AS char_name,
                COALESCE((SELECT s.default_persona_id FROM conv_settings s WHERE s.id = 1), '') AS global_default_persona
         FROM conversations c
         LEFT JOIN characters ch ON ch.id = c.character_id
         WHERE c.id = ?",
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("대화를 찾을 수 없음: {conversation_id}")))?;

    let meta: Option<String> = row.try_get("meta")?;
    if is_peek_conversation(meta.as_deref()) {
        return Err(AppError::validation("캐릭터 폰 엿보기 대화는 기억 추출 대상에서 제외됩니다", None));
    }
    if meta_bool(meta.as_deref(), "memoryOff") {
        return Err(AppError::validation("이 대화는 메모리 제외(memoryOff)로 설정되어 있습니다", None));
    }

    let character_id: String = row
        .try_get::<Option<String>, _>("character_id")?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::validation("캐릭터가 없는 대화에서는 기억을 추출할 수 없음", None))?;
    let conv_persona: Option<String> = row.try_get("persona_id")?;
    let global_default_persona: String = row.try_get("global_default_persona")?;
    let persona_id = conv_persona
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!global_default_persona.trim().is_empty()).then_some(global_default_persona))
        .unwrap_or_default();

    let persona_name: String = if persona_id.is_empty() {
        "User".into()
    } else {
        sqlx::query_scalar::<_, String>("SELECT name FROM personas WHERE id = ?")
            .bind(&persona_id)
            .fetch_optional(db)
            .await?
            .unwrap_or_else(|| "User".into())
    };

    let mode: Option<String> = row.try_get("mode")?;
    let scope = match mode.as_deref() {
        Some("phone") => MemoryScope::PhoneMsg,
        _ => MemoryScope::Chat,
    };

    Ok(ConversationContext {
        conversation_id: conversation_id.to_string(),
        character_id,
        persona_id,
        scope,
        character_name: row.try_get("char_name")?,
        persona_name,
    })
}

/// 최근에 지운 기억 (다시 만들지 말라는 힌트). sqlx는 번호 없는 `?`를 따로 세므로 번호를 섞지 않는다
pub async fn tombstone_hints(db: &SqlitePool, character_id: &str, persona_id: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(n.content, t.content_preview)
         FROM memory_tombstones t
         LEFT JOIN memory_nodes n ON n.id = t.node_id
         WHERE t.character_id = ?1 AND t.persona_id = ?2 AND t.active = 1
         ORDER BY t.created_at DESC LIMIT ?3",
    )
    .bind(character_id)
    .bind(persona_id)
    .bind(TOMBSTONE_HINT_LIMIT as i64)
    .fetch_all(db)
    .await?)
}

/// Least Privilege 필터(숨김·seenOnly·빈 글·user/assistant 외 제외)를 거친 대화 메시지 전체 (seq 오름차순)
pub async fn load_visible_messages(db: &SqlitePool, conversation_id: &str) -> Result<Vec<ExtractMessage>> {
    let rows = sqlx::query(
        "SELECT id, seq, role, COALESCE(name, '') AS name, content, meta
         FROM messages
         WHERE conversation_id = ?
         ORDER BY seq ASC",
    )
    .bind(conversation_id)
    .fetch_all(db)
    .await?;

    let mut visible: Vec<ExtractMessage> = Vec::new();
    for r in rows {
        let role: String = r.try_get("role")?;
        if !matches!(role.as_str(), "user" | "assistant") {
            continue;
        }
        let meta: Option<String> = r.try_get("meta")?;
        if meta_bool(meta.as_deref(), "hidden") || meta_bool(meta.as_deref(), "seenOnly") {
            continue;
        }
        let content: String = r.try_get("content")?;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            continue;
        }
        visible.push(ExtractMessage {
            id: r.try_get("id")?,
            seq: r.try_get("seq")?,
            role,
            name: r.try_get("name")?,
            content_hash: normalized_content_hash(trimmed),
            content: trimmed.to_string(),
        });
    }
    Ok(visible)
}

/// 확정 버퍼: 앞에서부터 몇 개가 확정됐는가 (끝의 `confirm_tail`개는 스와이프·재생성 가능 구간으로 뺀다)
pub fn confirmed_len(visible: &[ExtractMessage], confirm_tail: u32) -> usize {
    let tail = confirm_tail as usize;
    let mut cutoff = visible.len().saturating_sub(tail);
    // confirm_tail == 0이어도 직전 AI 응답 뒤 사용자 확인 응답이 없으면 스와이프/재생성 가능 구간으로 제외 (5-P-8 4.2)
    if tail == 0 {
        while cutoff > 0 && visible[cutoff - 1].role == "assistant" {
            cutoff -= 1;
        }
    }
    cutoff
}

/// 확정 버퍼 + 커서 + Least Privilege 필터를 적용해 이번 배치에서 추출할 메시지를 선택한다.
pub async fn select_extractable_messages(
    db: &SqlitePool,
    ctx: &ConversationContext,
    confirm_tail: u32,
    include_recent: bool,
) -> Result<(Vec<ExtractMessage>, i64)> {
    let cursor = repo::get_cursor(db, ctx.scope, &ctx.conversation_id).await?;
    let last_seq = cursor.as_ref().map_or(0, |c| c.last_extracted_seq);
    let visible = load_visible_messages(db, &ctx.conversation_id).await?;
    if visible.is_empty() {
        return Ok((vec![], last_seq));
    }
    let eligible_len = if include_recent {
        visible.len()
    } else {
        confirmed_len(&visible, confirm_tail)
    };

    let batch: Vec<ExtractMessage> = visible
        .into_iter()
        .take(eligible_len)
        .filter(|m| m.seq > last_seq)
        .take(MAX_BATCH_MSGS)
        .collect();

    Ok((batch, last_seq))
}

/// 이번 추출 배치와 가장 관련성이 높은 기존 기억 Top-K를 선정한다 (5-P-8 4.1):
/// - 관련성(키워드/어휘 점수) 상위 10개 + 가장 최근 생성/수정된 5개를 중복 없이 합쳐 최대 `CANDIDATE_NODE_LIMIT`(15개) 반환.
pub fn select_relevant_existing_nodes(all_nodes: &[MemoryNode], batch: &[ExtractMessage], limit: usize) -> Vec<MemoryNode> {
    if all_nodes.len() <= limit {
        return all_nodes.to_vec();
    }
    let batch_query: String = batch.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");

    let mut by_rel: Vec<(usize, f32, i64)> = all_nodes
        .iter()
        .enumerate()
        .map(|(idx, n)| (idx, recall::keyword_match_score(&batch_query, n), n.updated_at.max(n.created_at)))
        .collect();
    by_rel.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.2.cmp(&a.2)));

    let mut by_recent: Vec<(usize, i64)> = all_nodes.iter().enumerate().map(|(idx, n)| (idx, n.updated_at.max(n.created_at))).collect();
    by_recent.sort_by(|a, b| b.1.cmp(&a.1));

    let mut chosen_indices: Vec<usize> = Vec::with_capacity(limit);
    let mut seen: HashSet<usize> = HashSet::new();

    let rel_slots = CANDIDATE_RELEVANT_SLOTS.min(limit);
    for (idx, score, _) in by_rel {
        if chosen_indices.len() >= rel_slots {
            break;
        }
        if score > 0.0 && seen.insert(idx) {
            chosen_indices.push(idx);
        }
    }
    for (idx, _) in by_recent {
        if chosen_indices.len() >= limit {
            break;
        }
        if seen.insert(idx) {
            chosen_indices.push(idx);
        }
    }
    chosen_indices.into_iter().map(|i| all_nodes[i].clone()).collect()
}

/// 번역도 함께 받을 때 늘리는 출력 몫 (M72)
pub const TRANSLATE_EXTRA_OUTPUT_TOKENS: u32 = 2048;

/// 진행 상태 스키마 설명 (M71)
const STATUS_HINT: &str = "For events, situations, plans and promises: \"ongoing\" while still in progress or not yet resolved, \"done\" once finished or resolved. null for timeless facts, preferences and relationships.";

/// 응답의 `status` (M71): "ongoing" | "done"
fn parse_event_status(item: &Value) -> Option<super::EventStatus> {
    item.get("status").and_then(Value::as_str).and_then(super::EventStatus::parse)
}

/// 구조화 JSON 스키마 (영어 설명 + 이중 시간축 `validFromReal`/`validUntilReal`/`validFromStory`/`validUntilStory` 지원)
pub fn extraction_schema(local_simple_mode: bool) -> ResponseSchema {
    if local_simple_mode {
        ResponseSchema {
            name: "memory_graph_extract_simple".into(),
            description: Some("Extract durable long-term memory facts, promises, preferences, and relationships (simple mode)".into()),
            schema: json!({
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "frame": { "type": "string", "enum": ["story", "real"] },
                                "type": { "type": "string", "enum": ["fact", "event", "relationship", "preference", "promise", "summary"] },
                                "subjectType": { "type": ["string", "null"], "description": SUBJECT_TYPE_HINT },
                                "content": { "type": "string", "minLength": 1, "maxLength": 300 },
                                "keywords": { "type": "array", "items": { "type": "string" } },
                                "importance": { "type": "number", "minimum": 0, "maximum": 1 },
                                "confidenceLevel": { "type": "string", "enum": ["explicit", "implied", "inferred"] },
                                "validFromReal": { "type": ["integer", "null"] },
                                "validUntilReal": { "type": ["integer", "null"] },
                                "validFromStory": { "type": ["string", "null"] },
                                "validUntilStory": { "type": ["string", "null"] },
                                "expiresAtReal": { "type": ["integer", "null"] },
                                "status": { "type": ["string", "null"], "enum": ["ongoing", "done", null], "description": STATUS_HINT },
                                "sourceMsgIds": { "type": "array", "items": { "type": "string" } },
                                "quote": { "type": ["string", "null"] },
                                "quoteMsgId": { "type": ["string", "null"] }
                            },
                            "required": ["frame", "type", "content", "importance", "confidenceLevel", "sourceMsgIds"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["items"],
                "additionalProperties": false
            }),
        }
    } else {
        ResponseSchema {
            name: "memory_graph_extract".into(),
            description: Some("Extract durable long-term memories and decide create/update/reinforce/skip against existing memories".into()),
            schema: json!({
                "type": "object",
                "properties": {
                    "actions": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "action": { "type": "string", "enum": ["create", "update", "reinforce", "skip"] },
                                "targetId": { "type": ["string", "null"] },
                                "updateKind": { "type": ["string", "null"], "enum": ["updates", "contradicts", null] },
                                "frame": { "type": ["string", "null"], "enum": ["story", "real", null] },
                                "type": { "type": ["string", "null"], "enum": ["fact", "event", "relationship", "preference", "promise", "summary", null] },
                                "subjectType": { "type": ["string", "null"], "description": SUBJECT_TYPE_HINT },
                                "content": { "type": ["string", "null"] },
                                "keywords": { "type": "array", "items": { "type": "string" } },
                                "importance": { "type": ["number", "null"], "minimum": 0, "maximum": 1 },
                                "confidenceLevel": { "type": ["string", "null"], "enum": ["explicit", "implied", "inferred", null] },
                                "validFromReal": { "type": ["integer", "null"] },
                                "validUntilReal": { "type": ["integer", "null"] },
                                "validFromStory": { "type": ["string", "null"] },
                                "validUntilStory": { "type": ["string", "null"] },
                                "expiresAtReal": { "type": ["integer", "null"] },
                                "status": { "type": ["string", "null"], "enum": ["ongoing", "done", null], "description": STATUS_HINT },
                                "sourceMsgIds": { "type": "array", "items": { "type": "string" } },
                                "quote": { "type": ["string", "null"] },
                                "quoteMsgId": { "type": ["string", "null"] }
                            },
                            "required": ["action"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["actions"],
                "additionalProperties": false
            }),
        }
    }
}

/// 추출 프롬프트 조립 (기본 프리셋, 하위 호환 래퍼)
pub fn build_extraction_prompt(
    ctx: &ConversationContext,
    messages: &[ExtractMessage],
    existing_nodes: &[MemoryNode],
    tombstone_hints: &[String],
    real_now_iso: &str,
    story_now: Option<&str>,
    local_simple_mode: bool,
) -> PromptMessage {
    build_extraction_prompt_with_preset(
        ctx,
        messages,
        existing_nodes,
        tombstone_hints,
        real_now_iso,
        story_now,
        local_simple_mode,
        &NO_PRESET,
    )
}

/// 영어 사용자 편집 가능 시스템 프롬프트(`app_prompts::memory_graph_extract`)로 추출 프롬프트를 조립한다
#[allow(clippy::too_many_arguments)]
pub fn build_extraction_prompt_with_preset(
    ctx: &ConversationContext,
    messages: &[ExtractMessage],
    existing_nodes: &[MemoryNode],
    tombstone_hints: &[String],
    real_now_iso: &str,
    story_now: Option<&str>,
    local_simple_mode: bool,
    preset: &PresetPrompts,
) -> PromptMessage {
    let mut sys = app_prompts::memory_graph_extract(preset);
    if local_simple_mode {
        sys.push_str("\nOutput JSON strictly matching the simple mode schema with an \"items\" array only.");
    }

    let mut user = format!(
        "[Clock]\n- Real time (realNow): {real_now_iso}\n- Story time (storyNow): {}\n- Character: {} / User persona: {}\n",
        story_now.unwrap_or("unspecified"),
        ctx.character_name,
        ctx.persona_name
    );

    if !existing_nodes.is_empty() && !local_simple_mode {
        user.push_str("\n[Existing Memories (valid targetId candidates)]\n");
        for n in existing_nodes.iter().take(CANDIDATE_NODE_LIMIT) {
            let valid_tag = match (n.valid_from_story.as_deref(), n.valid_until_story.as_deref()) {
                (Some(f), Some(u)) => format!(" | validStory={f}..{u}"),
                (Some(f), None) => format!(" | validFromStory={f}"),
                (None, Some(u)) => format!(" | validUntilStory={u}"),
                (None, None) => String::new(),
            };
            let status_tag = n.event_status.map(|st| format!(" | status={}", st.as_str())).unwrap_or_default();
            let noted = chrono::DateTime::from_timestamp_millis(n.valid_from_real.unwrap_or(n.created_at))
                .map(|t| format!(" | notedAt={}", t.format("%Y-%m-%d %H:%M")))
                .unwrap_or_default();
            user.push_str(&format!(
                "- id={} | frame={} | type={} | subjectType={}{}{}{} | content={}\n",
                n.id,
                n.frame.as_str(),
                n.node_type.as_str(),
                n.subject_type.as_str(),
                valid_tag,
                status_tag,
                noted,
                n.content
            ));
        }
    }

    if !tombstone_hints.is_empty() {
        user.push_str("\n[User-Deleted Memories — do not re-extract the same fact unless a genuine new state change occurred]\n");
        for h in tombstone_hints.iter().take(TOMBSTONE_HINT_LIMIT) {
            user.push_str(&format!("- {h}\n"));
        }
    }

    user.push_str("\n[Conversation]\n");
    for m in messages {
        let speaker = if !m.name.is_empty() {
            m.name.as_str()
        } else if m.role == "user" {
            ctx.persona_name.as_str()
        } else {
            ctx.character_name.as_str()
        };
        user.push_str(&format!("[{}] (seq:{}) {}: {}\n", m.id, m.seq, speaker, m.content));
    }

    PromptMessage {
        messages: vec![
            PromptMessageItem {
                role: PromptRole::System,
                token: 0,
                content: sys,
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
    }
}

/// 선택적 임베딩 매칭 컨텍스트 (로컬 단순 모드 규칙 reinforce · 보수적 tombstone 의미 차단 · 생성 노드 벡터 즉시 저장용)
#[derive(Debug, Default)]
pub struct SemanticGuardContext {
    pub model_key: Option<String>,
    /// (node_id, content, normalized_vector)
    pub active_vectors: Vec<(String, String, Vec<f32>)>,
    /// (full_content, normalized_vector)
    pub tombstone_vectors: Vec<(String, Vec<f32>)>,
    /// candidate_content -> normalized_vector
    pub candidate_vectors: HashMap<String, Vec<f32>>,
    /// node_embed_hash(content, keywords) -> normalized_vector (즉시 저장용)
    pub embed_hash_vectors: HashMap<String, Vec<f32>>,
}

/// 구조화 JSON 응답을 엄격 검증한 뒤 DB에 반영한다 (가짜 공급자·골든셋 평가에서도 직접 호출 가능).
#[allow(clippy::too_many_arguments)]
pub async fn apply_extraction_value(
    db: &SqlitePool,
    ctx: &ConversationContext,
    batch: &[ExtractMessage],
    existing_nodes: &[MemoryNode],
    value: &Value,
    cfg: &MemoryGraphSetting,
    semantic: Option<&SemanticGuardContext>,
) -> Result<ExtractReport> {
    let (report, _persisted) = apply_extraction_value_with_nodes(db, ctx, batch, existing_nodes, value, cfg, semantic).await?;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn apply_extraction_value_with_nodes(
    db: &SqlitePool,
    ctx: &ConversationContext,
    batch: &[ExtractMessage],
    existing_nodes: &[MemoryNode],
    value: &Value,
    cfg: &MemoryGraphSetting,
    semantic: Option<&SemanticGuardContext>,
) -> Result<(ExtractReport, Vec<MemoryNode>)> {
    let mut report = ExtractReport {
        processed_messages: batch.len() as u32,
        cursor_seq: batch.last().map_or(0, |m| m.seq),
        status: "ok".into(),
        ..Default::default()
    };
    let mut created_or_updated_nodes: Vec<MemoryNode> = Vec::new();

    let msg_map: HashMap<&str, &ExtractMessage> = batch.iter().map(|m| (m.id.as_str(), m)).collect();
    let batch_content: HashMap<&str, &str> = batch.iter().map(|m| (m.id.as_str(), m.content.as_str())).collect();
    let allowed_targets: HashMap<&str, &MemoryNode> = existing_nodes.iter().take(CANDIDATE_NODE_LIMIT).map(|n| (n.id.as_str(), n)).collect();

    // 활성 tombstone 해시 세트 (1차 해시 차단)
    let tomb_hashes: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT content_hash FROM memory_tombstones
         WHERE character_id = ?1 AND persona_id = ?2 AND active = 1",
    )
    .bind(&ctx.character_id)
    .bind(&ctx.persona_id)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();

    // 로컬 단순 모드의 `items`를 공통 action 리스트로 정규화
    let raw_actions: Vec<Value> = if cfg.local_simple_mode {
        value
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut item| {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("action".into(), json!("create"));
                }
                item
            })
            .collect()
    } else {
        value.get("actions").and_then(Value::as_array).cloned().unwrap_or_default()
    };

    let thresholds = cfg.thresholds;
    let mut created_hashes_this_batch: HashSet<String> = HashSet::new();
    let mut current_targets: HashMap<String, MemoryNode> = allowed_targets.iter().map(|(k, v)| ((*k).to_string(), (*v).clone())).collect();

    for item in &raw_actions {
        let action = item.get("action").and_then(Value::as_str).unwrap_or("");
        if action == "skip" {
            report.skipped += 1;
            continue;
        }

        let source_refs = resolve_source_refs(ctx, item, &msg_map, batch);
        let created_seq = source_refs
            .iter()
            .filter_map(|sr| match sr {
                SourceRef::Message { seq, .. } => Some(*seq),
                _ => None,
            })
            .min()
            .or_else(|| batch.first().map(|m| m.seq));

        match action {
            "reinforce" => {
                let Some(tid) = item.get("targetId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                if !current_targets.contains_key(tid) {
                    report.rejected_hallucinated_targets += 1;
                    continue;
                }
                if let Ok(updated) = repo::reinforce_node(db, tid, &source_refs).await {
                    record_confirmed_memory(&mut report, &updated.content);
                    super::quotes::store_from_item(db, &updated.id, item, &batch_content).await;
                    current_targets.insert(updated.id.clone(), updated);
                    report.reinforced += 1;
                } else {
                    report.rejected_invalid_items += 1;
                }
            }
            "update" => {
                let Some(tid) = item.get("targetId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let Some(target) = current_targets.get(tid).cloned() else {
                    report.rejected_hallucinated_targets += 1;
                    continue;
                };
                let Some(content) = valid_content(item) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let Some(conf) = parse_llm_confidence(item) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let kind = item
                    .get("updateKind")
                    .and_then(Value::as_str)
                    .and_then(ProposalKind::parse)
                    .unwrap_or(ProposalKind::Updates);
                let keywords = parse_keywords(item);
                let parsed_subject = item.get("subjectType").and_then(Value::as_str).and_then(MemorySubjectType::parse);

                // 잠긴 노드이거나 phoneLink 상대 대화 소속 shared 노드면 직접 덮어쓰지 않고 제안으로 기록 (5-P-8 4.1)
                let is_partner_node = target.conversation_id.as_deref() != Some(ctx.conversation_id.as_str());
                if target.locked || is_partner_node {
                    let proposed_subject_type = parsed_subject.filter(|st| *st != target.subject_type);
                    if repo::propose_update(
                        db,
                        ProposeUpdateInput {
                            target_node_id: target.id.clone(),
                            kind,
                            proposed_content: content,
                            proposed_subject_type,
                            proposed_keywords: keywords,
                            confidence_level: conf,
                            source_refs,
                        },
                    )
                    .await
                    .is_ok()
                    {
                        report.proposed += 1;
                    } else {
                        report.rejected_invalid_items += 1;
                    }
                } else {
                    let frame = item.get("frame").and_then(Value::as_str).and_then(MemoryFrame::parse).unwrap_or(target.frame);
                    let node_type = item.get("type").and_then(Value::as_str).and_then(MemoryType::parse).unwrap_or(target.node_type);
                    let subject_type = parsed_subject.unwrap_or(target.subject_type);
                    let importance = item.get("importance").and_then(Value::as_f64).unwrap_or(target.importance).clamp(0.0, 1.0);
                    let (v_from_real, v_until_real) = parse_valid_real_window(item);
                    let new_node = CreateNodeInput {
                        character_id: ctx.character_id.clone(),
                        persona_id: ctx.persona_id.clone(),
                        conversation_id: Some(ctx.conversation_id.clone()),
                        game_session_id: None,
                        origin_scope: ctx.scope,
                        frame,
                        dedupe_key: None,
                        promotion: target.promotion,
                        node_type,
                        subject_type,
                        content,
                        keywords: if keywords.is_empty() { target.keywords.clone() } else { keywords },
                        source_refs,
                        created_source_seq: created_seq,
                        importance,
                        confidence_level: conf,
                        valid_from_real: v_from_real,
                        valid_until_real: v_until_real,
                        valid_from_story: parse_opt_str(item, "validFromStory"),
                        valid_until_story: parse_opt_str(item, "validUntilStory"),
                        expires_at_real: item.get("expiresAtReal").and_then(Value::as_i64),
                        event_status: parse_event_status(item).or(target.event_status),
                        decay: target.decay,
                        pinned: target.pinned,
                        locked: false,
                        origin: NodeOrigin::Auto,
                    };
                    if let Ok((_old, created, _edge)) = repo::supersede_node(
                        db,
                        SupersedeInput {
                            target_node_id: target.id.clone(),
                            expected_rev: target.rev,
                            edge_kind: kind,
                            new_node,
                            valid_until_real: Some(Utc::now().timestamp_millis()),
                            valid_until_story: None,
                            by_user: false,
                        },
                    )
                    .await
                    {
                        record_confirmed_memory(&mut report, &created.content);
                        super::quotes::store_from_item(db, &created.id, item, &batch_content).await;
                        created_or_updated_nodes.push(created.clone());
                        current_targets.remove(&target.id);
                        current_targets.insert(created.id.clone(), created);
                        report.updated += 1;
                    } else {
                        report.rejected_invalid_items += 1;
                    }
                }
            }
            "create" => {
                let Some(content) = valid_content(item) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let Some(conf) = parse_llm_confidence(item) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let Some(frame) = item.get("frame").and_then(Value::as_str).and_then(MemoryFrame::parse) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                let Some(node_type) = item.get("type").and_then(Value::as_str).and_then(MemoryType::parse) else {
                    report.rejected_invalid_items += 1;
                    continue;
                };
                // subjectType 불확실/누락/비표준 문자열은 기억 자체를 버리지 않고 unknown으로 수용한다.
                let subject_type = MemorySubjectType::parse_or_unknown(item.get("subjectType").and_then(Value::as_str));
                let importance = item.get("importance").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.0, 1.0);
                let keywords = parse_keywords(item);
                let hash = normalized_content_hash(&content);

                // 배치 내 완전 중복 생성 차단
                if !created_hashes_this_batch.insert(hash.clone()) {
                    report.skipped += 1;
                    continue;
                }

                // 1) Tombstone 해시 차단 + 2) 보수적 의미 차단(전체 원문 기반 상태전환/극성 불일치 예외)
                if tomb_hashes.contains(&hash) || is_blocked_by_tombstone_semantic(&content, semantic, &thresholds) {
                    report.blocked_by_tombstone += 1;
                    continue;
                }

                // 3) 로컬 단순 모드: 임베딩 유사도 >= local_reinforce_min + 극성/상태전환 없음 -> 규칙 reinforce
                let mut related_node_id: Option<String> = None;
                if cfg.local_simple_mode {
                    if let Some((best_id, best_sim, mismatch)) = best_active_match(&content, semantic) {
                        if best_sim >= thresholds.local_reinforce_min && !mismatch {
                            if let Ok(reinforced) = repo::reinforce_node(db, &best_id, &source_refs).await {
                                record_confirmed_memory(&mut report, &reinforced.content);
                                super::quotes::store_from_item(db, &reinforced.id, item, &batch_content).await;
                                report.reinforced += 1;
                                continue;
                            }
                        } else if best_sim >= thresholds.related_min {
                            related_node_id = Some(best_id);
                        }
                    }
                }

                let (v_from_real, v_until_real) = parse_valid_real_window(item);
                let created = repo::create_node(
                    db,
                    CreateNodeInput {
                        character_id: ctx.character_id.clone(),
                        persona_id: ctx.persona_id.clone(),
                        conversation_id: Some(ctx.conversation_id.clone()),
                        game_session_id: None,
                        origin_scope: ctx.scope,
                        frame,
                        dedupe_key: None,
                        promotion: PromotionState::Local,
                        node_type,
                        subject_type,
                        content,
                        keywords,
                        source_refs,
                        created_source_seq: created_seq,
                        importance,
                        confidence_level: conf,
                        valid_from_real: v_from_real,
                        valid_until_real: v_until_real,
                        valid_from_story: parse_opt_str(item, "validFromStory"),
                        valid_until_story: parse_opt_str(item, "validUntilStory"),
                        expires_at_real: item.get("expiresAtReal").and_then(Value::as_i64),
                        event_status: parse_event_status(item),
                        decay: 0.0,
                        pinned: false,
                        locked: false,
                        origin: NodeOrigin::Auto,
                    },
                )
                .await?;
                created_or_updated_nodes.push(created.clone());
                record_confirmed_memory(&mut report, &created.content);
                super::quotes::store_from_item(db, &created.id, item, &batch_content).await;
                report.created += 1;

                if let Some(rel_id) = related_node_id {
                    let _ = repo::upsert_edge(db, &created.id, &rel_id, EdgeKind::Related, 0.7, NodeOrigin::Auto).await;
                }

                // 승격 게이트 (5장): 기본값은 사용자 승인 대기(candidate), auto_promote=true일 때만 바로 shared
                let qualifies = (importance >= 0.7 && conf.score() >= 0.7)
                    || (matches!(node_type, MemoryType::Promise | MemoryType::Relationship | MemoryType::Preference) && conf.score() >= 0.7);
                if qualifies {
                    let target_promo = if cfg.auto_promote {
                        PromotionState::Shared
                    } else {
                        PromotionState::Candidate
                    };
                    if repo::set_promotion(db, &created.id, created.rev, target_promo, false).await.is_ok() {
                        report.promoted_candidates += 1;
                    }
                }
            }
            _ => {
                report.rejected_invalid_items += 1;
            }
        }
    }

    if let Some(last) = batch.last() {
        repo::advance_cursor(db, ctx.scope, &ctx.conversation_id, last.seq, Some(&last.id)).await?;
        report.cursor_seq = last.seq;
    }

    Ok((report, created_or_updated_nodes))
}

fn parse_opt_str(item: &Value, key: &str) -> Option<String> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_valid_real_window(item: &Value) -> (Option<i64>, Option<i64>) {
    let from = item
        .get("validFromReal")
        .and_then(Value::as_i64)
        .or_else(|| Some(Utc::now().timestamp_millis()));
    let until = item.get("validUntilReal").and_then(Value::as_i64);
    // LLM이 잘못된 역전 시각(until < from)을 출력하면 from을 until에 맞춰 안전 보정
    match (from, until) {
        (Some(f), Some(u)) if u < f => (Some(u), Some(u)),
        pair => pair,
    }
}

fn valid_content(item: &Value) -> Option<String> {
    let s = item.get("content").and_then(Value::as_str)?.trim();
    if s.is_empty() || s.chars().count() > MAX_CONTENT_CHARS {
        return None;
    }
    Some(s.to_string())
}

fn parse_llm_confidence(item: &Value) -> Option<ConfidenceLevel> {
    let raw = item.get("confidenceLevel").and_then(Value::as_str)?;
    let level = ConfidenceLevel::parse(raw)?;
    if level == ConfidenceLevel::User {
        return None;
    }
    Some(level)
}

fn parse_keywords(item: &Value) -> Vec<String> {
    item.get("keywords")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(12)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn resolve_source_refs(ctx: &ConversationContext, item: &Value, msg_map: &HashMap<&str, &ExtractMessage>, batch: &[ExtractMessage]) -> Vec<SourceRef> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(ids) = item.get("sourceMsgIds").and_then(Value::as_array) {
        for raw_id in ids.iter().filter_map(Value::as_str) {
            if let Some(m) = msg_map.get(raw_id) {
                if seen.insert(m.id.as_str()) {
                    out.push(SourceRef::Message {
                        conversation_id: ctx.conversation_id.clone(),
                        id: m.id.clone(),
                        seq: m.seq,
                        content_hash: m.content_hash.clone(),
                    });
                }
            }
        }
    }
    // LLM이 sourceMsgIds를 비우거나 틀렸을 때 최소한 배치 마지막 메시지로 추적 앵커 보존
    if out.is_empty() {
        if let Some(m) = batch.last() {
            out.push(SourceRef::Message {
                conversation_id: ctx.conversation_id.clone(),
                id: m.id.clone(),
                seq: m.seq,
                content_hash: m.content_hash.clone(),
            });
        }
    }
    out
}

fn is_blocked_by_tombstone_semantic(candidate: &str, semantic: Option<&SemanticGuardContext>, thresholds: &EmbeddingThresholds) -> bool {
    let Some(sem) = semantic else { return false };
    let Some(cvec) = sem.candidate_vectors.get(candidate) else {
        return false;
    };
    for (full_content, tvec) in &sem.tombstone_vectors {
        if cvec.len() == tvec.len() && dot(cvec, tvec) >= thresholds.tombstone_block_min && !has_polarity_or_transition_mismatch(candidate, full_content) {
            return true;
        }
    }
    false
}

fn best_active_match(candidate: &str, semantic: Option<&SemanticGuardContext>) -> Option<(String, f32, bool)> {
    let sem = semantic?;
    let cvec = sem.candidate_vectors.get(candidate)?;
    let mut best: Option<(String, f32, bool)> = None;
    for (nid, content, avec) in &sem.active_vectors {
        if cvec.len() != avec.len() {
            continue;
        }
        let sim = dot(cvec, avec);
        if best.as_ref().is_none_or(|b| sim > b.1) {
            best = Some((nid.clone(), sim, has_polarity_or_transition_mismatch(candidate, content)));
        }
    }
    best
}

/// 선택적 임베딩 컨텍스트 구성:
/// - 후보 `create`/`update` 텍스트(`node_embed_text(content, keywords)`)를 한 번만 임베딩해
///   (1) 로컬 단순 모드 규칙 reinforce, (2) 전체 원문 기반 tombstone 의미 차단, (3) 생성/갱신 노드 벡터 즉시 저장에 모두 재사용한다.
#[allow(clippy::too_many_arguments)]
async fn maybe_build_semantic_context(
    db: &SqlitePool,
    store: &MemoryStore,
    ai: &AiService,
    mem_cfg: &MemorySetting,
    ctx: &ConversationContext,
    existing_nodes: &[MemoryNode],
    value: &Value,
    local_simple_mode: bool,
    cancel: &CancellationToken,
) -> Option<SemanticGuardContext> {
    let profile_id = memory::check_config(mem_cfg).ok()?;
    let profile = ai.load_profile(&profile_id).await.ok()?;
    let model_key = memory::model_key(&profile, mem_cfg);
    let pool = store.pool().await.ok()?;

    let arr = if local_simple_mode {
        value.get("items").and_then(Value::as_array)
    } else {
        value.get("actions").and_then(Value::as_array)
    }?;

    // (content, embed_text, embed_hash) 수집 — create 및 update 모두 포함해 이중 임베딩 제거 (5-P-7)
    let mut candidates: Vec<(String, String, String)> = Vec::new();
    let mut seen_hashes: HashSet<String> = HashSet::new();
    for item in arr {
        let action = if local_simple_mode {
            "create"
        } else {
            item.get("action").and_then(Value::as_str).unwrap_or("")
        };
        if matches!(action, "create" | "update") {
            if let Some(c) = valid_content(item) {
                let kws = parse_keywords(item);
                let embed_text = node_embed_text(&c, &kws);
                let embed_hash = node_embed_hash(&c, &kws);
                if seen_hashes.insert(embed_hash.clone()) {
                    candidates.push((c, embed_text, embed_hash));
                }
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }

    let inputs: Vec<String> = candidates
        .iter()
        .map(|(_, t, _)| {
            if mem_cfg.doc_prefix.is_empty() {
                t.clone()
            } else {
                format!("{}{}", mem_cfg.doc_prefix, t)
            }
        })
        .collect();
    let embedded = ai
        .embed(
            EmbedInput {
                profile_id,
                model: mem_cfg.model.clone(),
                inputs,
                task: EmbedTask::Document,
                dimensions: mem_cfg.dimensions,
            },
            cancel,
        )
        .await
        .ok()?;

    let mut candidate_vectors = HashMap::new();
    let mut embed_hash_vectors = HashMap::new();
    for ((content, _, embed_hash), mut v) in candidates.into_iter().zip(embedded.vectors) {
        if normalize(&mut v) {
            candidate_vectors.insert(content, v.clone());
            embed_hash_vectors.insert(embed_hash, v);
        }
    }

    // 기존 활성 노드 벡터 로드
    let mut active_vectors = Vec::new();
    for n in existing_nodes {
        let blob: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT v.vector FROM node_vectors nv
             JOIN vectors v ON v.model_key = nv.model_key AND v.role = 'doc' AND v.text_hash = nv.text_hash
             WHERE nv.node_id = ?1 AND nv.model_key = ?2 AND nv.kind = 'node'",
        )
        .bind(&n.id)
        .bind(&model_key)
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten();
        if let Some(vec) = blob.and_then(|b| decode_vector(&b)) {
            active_vectors.push((n.id.clone(), n.content.clone(), vec));
        }
    }

    // 활성 tombstone 벡터 로드 — 120자 preview 대신 원본 memory_nodes.content 전체 문장으로 극성 비교 (5-P-8 4.2)
    let tomb_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT t.node_id, COALESCE(n.content, t.content_preview)
         FROM memory_tombstones t
         LEFT JOIN memory_nodes n ON n.id = t.node_id
         WHERE t.character_id = ?1 AND t.persona_id = ?2 AND t.active = 1",
    )
    .bind(&ctx.character_id)
    .bind(&ctx.persona_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut tombstone_vectors = Vec::new();
    for (nid, full_content) in tomb_rows {
        let blob: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT v.vector FROM node_vectors nv
             JOIN vectors v ON v.model_key = nv.model_key AND v.role = 'doc' AND v.text_hash = nv.text_hash
             WHERE nv.node_id = ?1 AND nv.model_key = ?2 AND nv.kind = 'tombstone'",
        )
        .bind(&nid)
        .bind(&model_key)
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten();
        if let Some(vec) = blob.and_then(|b| decode_vector(&b)) {
            tombstone_vectors.push((full_content, vec));
        }
    }

    Some(SemanticGuardContext {
        model_key: Some(model_key),
        active_vectors,
        tombstone_vectors,
        candidate_vectors,
        embed_hash_vectors,
    })
}

/// 함께 요청할 조각 요약 (고급 기억, plans/memory-merge-plan.md P3)
#[derive(Debug, Clone, Default)]
pub struct StoryRequest {
    /// 직전 조각의 롤업 (없으면 빈 글)
    pub prev_rollup: String,
    /// 이번에 롤업으로 접어 넣을 조각 요약 (없으면 롤업을 다시 쓰지 않는다)
    pub fold: Option<String>,
    /// 대화별 프로필 고쳐 쓰기 (5-P-12). 켜졌을 때만
    pub profile: Option<crate::service::memory::profile::ProfileRequest>,
    /// 챕터 자동 나누기 지시 (M53). 켜졌을 때만
    pub chapters: Option<String>,
    /// 관계도 스냅샷 지시 (M60). 켜졌을 때만
    pub relations: Option<String>,
    /// 번역도 함께 받을 언어 (M72). 켜졌을 때만
    pub translate_to: Option<String>,
}

/// 요약 요청을 프롬프트에 붙인다: 시스템 지시 뒤에 요약 지시, 대화 앞에 [Story so far]·[Fold into story so far]
pub fn attach_story_request(prompt: &mut PromptMessage, story: &StoryRequest, preset: &PresetPrompts) {
    if let Some(sys) = prompt.messages.iter_mut().find(|m| m.role == PromptRole::System) {
        sys.content.push_str("\n\n");
        sys.content.push_str(&app_prompts::memory_graph_summarize(preset));
        if let Some(p) = &story.profile {
            sys.content.push_str("\n\n");
            sys.content.push_str(&p.instruction);
        }
        if let Some(ch) = &story.chapters {
            sys.content.push_str("\n\n");
            sys.content.push_str(ch);
        }
        if let Some(r) = &story.relations {
            sys.content.push_str("\n\n");
            sys.content.push_str(r);
        }
        if let Some(lang) = &story.translate_to {
            sys.content.push_str("\n\n");
            sys.content.push_str(&app_prompts::memory_summary_translate(lang, preset));
        }
    }
    if let Some(user) = prompt.messages.iter_mut().rev().find(|m| m.role == PromptRole::User) {
        let mut pre = String::new();
        if !story.prev_rollup.trim().is_empty() {
            pre.push_str(&format!("\n[Story so far]\n{}\n", story.prev_rollup.trim()));
        }
        if let Some(f) = story.fold.as_deref().filter(|f| !f.trim().is_empty()) {
            pre.push_str(&format!("\n[Fold into story so far]\n{}\n", f.trim()));
        }
        if let Some(p) = &story.profile {
            pre.push_str(&format!("\n{}\n", p.current));
        }
        if let Some(pos) = user.content.find("\n[Conversation]\n") {
            user.content.insert_str(pos, &pre);
        } else {
            user.content.push_str(&pre);
        }
    }
}

/// 참고 자료(캐릭터·페르소나·월드인포, `memory::reference`)를 대화 바로 앞에 넣는다
pub fn insert_reference(prompt: &mut PromptMessage, reference: &str) {
    if let Some(user) = prompt.messages.iter_mut().rev().find(|m| m.role == PromptRole::User) {
        let block = format!(
            "
{}
",
            reference.trim()
        );
        if let Some(pos) = user.content.find(
            "
[Conversation]
",
        ) {
            user.content.insert_str(pos, &block);
        } else {
            user.content.insert_str(
                0,
                &format!(
                    "{}

",
                    reference.trim()
                ),
            );
        }
    }
}

/// 요약할 글 (월드인포 키워드를 찾는 데 쓴다)
pub fn scan_text(batch: &[ExtractMessage]) -> String {
    batch.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join(
        "
",
    )
}

/// 스키마에 `summary`·`rollup` 칸을 더한다 (둘 다 선택 — 빠져도 추출 결과는 반영하고 조각만 저장하지 않는다)
pub fn add_story_fields(schema: &mut ResponseSchema) {
    if let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert("summary".into(), json!({ "type": ["string", "null"] }));
        props.insert("rollup".into(), json!({ "type": ["string", "null"] }));
    }
}

/// 스키마에 번역 칸을 더한다 (M72): 요약·롤업, 그리고 기억 목록(`actions`/`items`)의 각 항목에 `contentTranslated`
pub fn add_translate_fields(schema: &mut ResponseSchema) {
    let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) else {
        return;
    };
    props.insert("summaryTranslated".into(), json!({ "type": ["string", "null"] }));
    props.insert("rollupTranslated".into(), json!({ "type": ["string", "null"] }));
    for list in ["actions", "items"] {
        if let Some(item_props) = props
            .get_mut(list)
            .and_then(|l| l.get_mut("items"))
            .and_then(|i| i.get_mut("properties"))
            .and_then(Value::as_object_mut)
        {
            item_props.insert("contentTranslated".into(), json!({ "type": ["string", "null"] }));
        }
    }
}

/// 같은 응답으로 받은 기억 줄 번역을 번역 캐시에 넣는다 (M72): 저장된 기억과 내용이 같은 항목만
pub async fn save_content_translations(db: &SqlitePool, value: &Value, nodes: &[MemoryNode], lang: &str) {
    for list in ["actions", "items"] {
        let Some(arr) = value.get(list).and_then(Value::as_array) else {
            continue;
        };
        for item in arr {
            let (Some(content), Some(tr)) = (
                item.get("content").and_then(Value::as_str).map(str::trim),
                item.get("contentTranslated").and_then(Value::as_str).map(str::trim),
            ) else {
                continue;
            };
            if tr.is_empty() || !nodes.iter().any(|n| n.content.trim() == content) {
                continue;
            }
            let _ = crate::db::translation::put_translation(db, content, lang, tr).await;
        }
    }
}

/// 스키마에 대화별 프로필 칸을 더한다 (5-P-12, 둘 다 선택 — null이면 바뀌지 않음)
pub fn add_profile_fields(schema: &mut ResponseSchema) {
    if let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert("characterProfile".into(), json!({ "type": ["string", "null"] }));
        props.insert("personaProfile".into(), json!({ "type": ["string", "null"] }));
        props.insert(
            "castProfiles".into(),
            json!({ "type": ["array", "null"], "items": { "type": "object", "properties": { "name": { "type": "string" }, "profile": { "type": "string" } }, "required": ["name", "profile"] } }),
        );
    }
}

/// 이미 고른 배치로 추출을 한 번 돌린다. `story`가 있으면 같은 호출에서 조각 요약·롤업도 받는다 (구조화 결과 값을 함께 돌려줌)
#[allow(clippy::too_many_arguments)]
pub async fn run_extract_batch(
    db: &SqlitePool,
    store: &MemoryStore,
    ai: &AiService,
    profile_id: &str,
    model: Option<&str>,
    cfg: &MemoryGraphSetting,
    mem_cfg: &MemorySetting,
    ctx: &ConversationContext,
    batch: &[ExtractMessage],
    story_now: Option<&str>,
    preset: &PresetPrompts,
    story: Option<&StoryRequest>,
    cancel: &CancellationToken,
) -> Result<(ExtractReport, Value)> {
    let ctx = ctx.clone();
    let batch: Vec<ExtractMessage> = batch.to_vec();
    // 현재 대화 + 이어진 대화(대화방 폰 ↔ 호스트)의 shared 노드를 모두 모은 뒤 이번 배치와 관련성이 높은 Top-K(15개)를 선정 (5-P-8 4.1)
    let linked = linked_ids(db, &ctx.conversation_id).await;
    let all_active = repo::list_nodes_with_linked_shared(
        db,
        &ListNodesFilter {
            character_id: ctx.character_id.clone(),
            persona_id: Some(ctx.persona_id.clone()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
        &linked,
    )
    .await?;
    let scoped_active: Vec<MemoryNode> = all_active
        .into_iter()
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(ctx.conversation_id.as_str());
            let in_partner_shared = n.promotion == PromotionState::Shared && n.conversation_id.as_ref().is_some_and(|c| linked.contains(c));
            in_self || in_partner_shared
        })
        .collect();
    let existing_nodes = select_relevant_existing_nodes(&scoped_active, &batch, CANDIDATE_NODE_LIMIT);

    let tombstone_hints = tombstone_hints(db, &ctx.character_id, &ctx.persona_id).await?;

    let real_now_iso = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let prompt = build_extraction_prompt_with_preset(
        &ctx,
        &batch,
        &existing_nodes,
        &tombstone_hints,
        &real_now_iso,
        story_now,
        cfg.local_simple_mode,
        preset,
    );
    let mut prompt = prompt;
    // 단기기억 (M74): 따로 다루는 지금 목표·규칙·전환점 — 장기기억이 같은 것을 다시 만들지 않게
    if let Ok(conv) = crate::db::conversation::get_conversation(db, &ctx.conversation_id).await {
        let lines = crate::service::memory::ai_notes::live_lines(db, &conv).await;
        if !lines.is_empty() {
            if let Some(user) = prompt.messages.iter_mut().rev().find(|m| m.role == PromptRole::User) {
                let block = format!(
                    "
[Short-term Notes]
{}
",
                    lines.join(
                        "
"
                    )
                );
                match user.content.find(
                    "
[Conversation",
                ) {
                    Some(pos) => user.content.insert_str(pos, &block),
                    None => user.content.push_str(&block),
                }
            }
        }
    }
    let mut schema = extraction_schema(cfg.local_simple_mode);
    if let Some(r) = crate::service::memory::reference::build(db, &ctx.conversation_id, &ctx.character_id, &ctx.persona_id, &scan_text(&batch), preset).await {
        insert_reference(&mut prompt, &r);
    }
    if let Some(st) = story {
        attach_story_request(&mut prompt, st, preset);
        add_story_fields(&mut schema);
        // 요약·롤업·인용까지 한 번에 받으므로 출력 몫을 늘린다
        prompt.chat_options.max_tokens = Some(crate::service::memory::reference::output_tokens());
        if st.profile.is_some() {
            add_profile_fields(&mut schema);
            prompt.chat_options.max_tokens = Some(crate::service::memory::reference::output_tokens() + crate::service::memory::profile::EXTRA_OUTPUT_TOKENS);
        }
        if st.chapters.is_some() {
            crate::service::memory::chapters::add_schema_field(&mut schema);
        }
        if st.relations.is_some() {
            crate::service::memory::relations::add_schema_field(&mut schema);
            prompt.chat_options.max_tokens = prompt
                .chat_options
                .max_tokens
                .map(|t| t + crate::service::memory::relations::EXTRA_OUTPUT_TOKENS);
        }
        if st.translate_to.is_some() {
            add_translate_fields(&mut schema);
            prompt.chat_options.max_tokens = prompt.chat_options.max_tokens.map(|t| t + TRANSLATE_EXTRA_OUTPUT_TOKENS);
        }
    }
    let model = model.map(str::to_string);

    let structured = ai
        .generate_structured(
            StructuredRequest {
                profile_id: profile_id.to_string(),
                prompt,
                schema,
                model,
            },
            cancel,
        )
        .await?;

    let semantic = maybe_build_semantic_context(db, store, ai, mem_cfg, &ctx, &existing_nodes, &structured.value, cfg.local_simple_mode, cancel).await;

    let (report, persisted_nodes) = apply_extraction_value_with_nodes(db, &ctx, &batch, &existing_nodes, &structured.value, cfg, semantic.as_ref()).await?;
    if let Some(lang) = story.and_then(|s| s.translate_to.as_deref()) {
        save_content_translations(db, &structured.value, &persisted_nodes, lang).await;
    }

    // 이미 계산한 후보 임베딩 벡터를 즉시 memory.db.node_vectors에 저장해 이중 호출 방지 (5-P-7 2.2)
    if let Some(sem) = semantic.as_ref() {
        if let Some(mk) = sem.model_key.as_deref() {
            for node in &persisted_nodes {
                let eh = node_embed_hash(&node.content, &node.keywords);
                if let Some(vec) = sem.embed_hash_vectors.get(&eh) {
                    let _ = sync_index::save_precomputed_node_vector(db, store, &node.id, mk, &eh, vec, false).await;
                }
            }
        }
    }

    // 잔여 Outbox(메타데이터 삭제/tombstone + 수동 추가·편집된 미색인 노드) 드레인
    if !cancel.is_cancelled() {
        let _ = sync_index::index_pending_outbox(db, store, ai, mem_cfg, cancel).await;
    }

    Ok((report, structured.value))
}
