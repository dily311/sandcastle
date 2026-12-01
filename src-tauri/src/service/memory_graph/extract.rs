//! 채팅(`chat`)·폰(`phone.msg`) 구조화 기억 추출 파이프라인 (5-P-2, ADR-042).
//!
//! - Least Privilege: 숨김(`meta.hidden`), 엿보기(`conversations.meta.phone`), 제외(`meta.memoryOff`), `seenOnly` 메시지는 제외.
//! - 확정 버퍼(Confirmation Buffer): 기본 추출은 최근 `confirm_tail`(기본 4)개 미확정 턴을 제외한다(`include_recent = true` 수동 선택 시만 포함).
//! - 단일 호출 4액션(`create | update | reinforce | skip`) + `targetId` 입력 K개 화이트리스트 검증 + `confidenceLevel` enum 매핑.
//! - 로컬 소형 모델 모드(`local_simple_mode`): 단순 `create` 추출 후 임베딩 유사도 `>= local_reinforce_min` + 극성/상태전환 가드로 규칙 `reinforce`.
//! - Tombstone 차단: 정규화 해시 일치 + 보수적 의미 유사도(`>= tombstone_block_min`, 기본 0.94) + 극성/상태전환 예외로 거짓 양성 방지.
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
        memory::{
            self,
            store::{decode_vector, dot, normalize, MemoryStore},
        },
    },
};

use super::{
    normalized_content_hash,
    repo::{self, CreateNodeInput, ListNodesFilter, ProposeUpdateInput, SupersedeInput},
    ConfidenceLevel, EdgeKind, EmbeddingThresholds, MemoryFrame, MemoryNode, MemoryScope, MemoryType, NodeLifecycle, NodeOrigin, PromotionState, ProposalKind,
    SourceRef,
};

pub const FEATURE: &str = "memory_graph";
pub const MAX_CONTENT_CHARS: usize = 300;
pub const MAX_BATCH_MSGS: usize = 30;
pub const CANDIDATE_NODE_LIMIT: usize = 15;
pub const TOMBSTONE_HINT_LIMIT: usize = 5;

/// 극성(부정) 및 상태 전환 단서어 — "고양이를 키운다" vs "고양이가 죽었다" 같은 서사 변화를
/// 중복 reinforce나 tombstone으로 잘못 삼키지 않도록 방어한다.
const POLARITY_TRANSITION_CUES: &[&str] = &[
    "안 ",
    "안먹",
    "안좋",
    "안하",
    "못 ",
    "못하",
    "아니",
    "없다",
    "없어",
    "없음",
    "죽었",
    "죽음",
    "사망",
    "헤어졌",
    "헤어짐",
    "이별",
    "취소",
    "그만",
    "바뀌",
    "변했",
    "떠났",
    "싫어",
    "끊었",
    "끝났",
    "포기",
    "거절",
    "파기",
    "잊었",
    "다시는",
    "not ",
    "never",
    "no longer",
    "died",
    "dead",
    "broke up",
    "quit",
    "stopped",
    "cancelled",
    "canceled",
    "hate",
];

/// 두 문장 사이에 부정·상태전환 단서어의 비대칭(한쪽에만 존재하거나 서로 다른 전환어 등장)이 있는지 검사한다.
pub fn has_polarity_or_transition_mismatch(a: &str, b: &str) -> bool {
    let al = a.to_lowercase();
    let bl = b.to_lowercase();
    let cues_a: HashSet<&str> = POLARITY_TRANSITION_CUES.iter().copied().filter(|c| al.contains(c)).collect();
    let cues_b: HashSet<&str> = POLARITY_TRANSITION_CUES.iter().copied().filter(|c| bl.contains(c)).collect();
    cues_a != cues_b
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
    pub cursor_seq: i64,
    pub status: String,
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
                COALESCE(ch.default_persona_id, '') AS char_default_persona,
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
    let char_default_persona: String = row.try_get("char_default_persona")?;
    let global_default_persona: String = row.try_get("global_default_persona")?;
    let persona_id = conv_persona
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!char_default_persona.trim().is_empty()).then_some(char_default_persona))
        .or_else(|| (!global_default_persona.trim().is_empty()).then_some(global_default_persona))
        .unwrap_or_default();

    let persona_name: String = if persona_id.is_empty() {
        "사용자".into()
    } else {
        sqlx::query_scalar::<_, String>("SELECT name FROM personas WHERE id = ?")
            .bind(&persona_id)
            .fetch_optional(db)
            .await?
            .unwrap_or_else(|| "사용자".into())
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

/// 확정 버퍼 + 커서 + Least Privilege 필터를 적용해 이번 배치에서 추출할 메시지를 선택한다.
pub async fn select_extractable_messages(
    db: &SqlitePool,
    ctx: &ConversationContext,
    confirm_tail: u32,
    include_recent: bool,
) -> Result<(Vec<ExtractMessage>, i64)> {
    let cursor = repo::get_cursor(db, ctx.scope, &ctx.conversation_id).await?;
    let last_seq = cursor.as_ref().map_or(0, |c| c.last_extracted_seq);

    let rows = sqlx::query(
        "SELECT id, seq, role, COALESCE(name, '') AS name, content, meta
         FROM messages
         WHERE conversation_id = ?
         ORDER BY seq ASC",
    )
    .bind(&ctx.conversation_id)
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

    if visible.is_empty() {
        return Ok((vec![], last_seq));
    }

    let eligible_len = if include_recent {
        visible.len()
    } else {
        let tail = confirm_tail as usize;
        let mut cutoff = visible.len().saturating_sub(tail);
        // 직전 AI 응답 뒤 사용자 응답이 아직 없는 꼬리 턴은 스와이프/재생성 가능성이 높으므로 제외
        while cutoff > 0 && visible[cutoff - 1].role == "assistant" && cutoff == visible.len() {
            cutoff -= 1;
        }
        cutoff
    };

    let batch: Vec<ExtractMessage> = visible
        .into_iter()
        .take(eligible_len)
        .filter(|m| m.seq > last_seq)
        .take(MAX_BATCH_MSGS)
        .collect();

    Ok((batch, last_seq))
}

/// 구조화 JSON 스키마 (외부 고성능 API 4액션 vs 로컬 소형 모델 단순 `create` 전용)
pub fn extraction_schema(local_simple_mode: bool) -> ResponseSchema {
    if local_simple_mode {
        ResponseSchema {
            name: "memory_graph_extract_simple".into(),
            description: Some("대화에서 장기 기억으로 남길 핵심 사실·약속·선호·관계 목록 추출 (로컬 단순 모드)".into()),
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
                                "content": { "type": "string", "minLength": 1, "maxLength": 300 },
                                "keywords": { "type": "array", "items": { "type": "string" } },
                                "importance": { "type": "number", "minimum": 0, "maximum": 1 },
                                "confidenceLevel": { "type": "string", "enum": ["explicit", "implied", "inferred"] },
                                "validFromStory": { "type": ["string", "null"] },
                                "sourceMsgIds": { "type": "array", "items": { "type": "string" } }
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
            description: Some("대화에서 장기 기억을 추출하고 기존 기억과의 갱신·강화·스킵을 판정한다".into()),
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
                                "content": { "type": ["string", "null"] },
                                "keywords": { "type": "array", "items": { "type": "string" } },
                                "importance": { "type": ["number", "null"], "minimum": 0, "maximum": 1 },
                                "confidenceLevel": { "type": ["string", "null"], "enum": ["explicit", "implied", "inferred", null] },
                                "validFromReal": { "type": ["integer", "null"] },
                                "validFromStory": { "type": ["string", "null"] },
                                "expiresAtReal": { "type": ["integer", "null"] },
                                "sourceMsgIds": { "type": "array", "items": { "type": "string" } }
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

/// 추출 프롬프트 조립 (실제 시각 `realNow` + 이야기 내 시각 `storyNow` + 기존 후보 K개 + tombstone 네거티브 힌트)
pub fn build_extraction_prompt(
    ctx: &ConversationContext,
    messages: &[ExtractMessage],
    existing_nodes: &[MemoryNode],
    tombstone_hints: &[String],
    real_now_iso: &str,
    story_now: Option<&str>,
    local_simple_mode: bool,
) -> PromptMessage {
    let mut sys = String::from(
        "당신은 장기 롤플레이·채팅 기억 추출기입니다.\n\
         규칙:\n\
         1. 일회성 잡담·추임새('응', 'ㅋㅋ', 단순 인사)는 추출하지 마세요.\n\
         2. frame 구분: 극중 설정·사건은 'story', 사용자의 현실 생활·실제 취향·메타 약속은 'real'로 분류하세요.\n\
         3. confidenceLevel은 'explicit'(명시 발화), 'implied'(강한 암시), 'inferred'(추론) 중 하나만 고르세요.\n\
         4. content는 간결한 한국어 1~2문장(300자 이내)으로 정제하세요.\n\
         5. sourceMsgIds에는 근거가 된 메시지의 [id]를 정확히 적으세요.\n",
    );
    if !local_simple_mode {
        sys.push_str(
            "6. 기존 기억 목록에 이미 같은 사실이 있으면 create 대신 action='reinforce' + 해당 targetId를 반환하세요.\n\
             7. 기존 사실이 바뀌거나 모순되면 action='update' + 해당 targetId + updateKind('updates'|'contradicts')를 반환하세요.\n\
             8. targetId는 반드시 아래 [기존 기억]에 적힌 id 중에서만 고르세요. 목록에 없는 id를 절대 만들지 마세요.\n",
        );
    }

    let mut user = format!(
        "[시계 기준]\n- 실제 현재 시각(realNow): {real_now_iso}\n- 이야기 내 시각(storyNow): {}\n- 캐릭터: {} / 사용자 페르소나: {}\n",
        story_now.unwrap_or("미지정"),
        ctx.character_name,
        ctx.persona_name
    );

    if !existing_nodes.is_empty() && !local_simple_mode {
        user.push_str("\n[기존 기억 (targetId 후보)]\n");
        for n in existing_nodes.iter().take(CANDIDATE_NODE_LIMIT) {
            user.push_str(&format!(
                "- id={} | frame={} | type={} | content={}\n",
                n.id,
                n.frame.as_str(),
                n.node_type.as_str(),
                n.content
            ));
        }
    }

    if !tombstone_hints.is_empty() {
        user.push_str("\n[사용자가 삭제한 기억 — 동일 사실은 다시 추출하지 말 것(단, 새로운 상태 변화·후속 사건은 예외)]\n");
        for h in tombstone_hints.iter().take(TOMBSTONE_HINT_LIMIT) {
            user.push_str(&format!("- {h}\n"));
        }
    }

    user.push_str("\n[대화 기록]\n");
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
            max_tokens: Some(1500),
            stream: false,
            ..Default::default()
        },
    }
}

/// 선택적 임베딩 매칭 컨텍스트 (로컬 단순 모드 규칙 reinforce & 보수적 tombstone 의미 차단용)
#[derive(Debug, Default)]
pub struct SemanticGuardContext {
    /// (node_id, content, normalized_vector)
    pub active_vectors: Vec<(String, String, Vec<f32>)>,
    /// (content_preview, normalized_vector)
    pub tombstone_vectors: Vec<(String, Vec<f32>)>,
    /// candidate_content -> normalized_vector
    pub candidate_vectors: HashMap<String, Vec<f32>>,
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
    let mut report = ExtractReport {
        processed_messages: batch.len() as u32,
        cursor_seq: batch.last().map_or(0, |m| m.seq),
        status: "ok".into(),
        ..Default::default()
    };

    let msg_map: HashMap<&str, &ExtractMessage> = batch.iter().map(|m| (m.id.as_str(), m)).collect();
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

                if target.locked {
                    if repo::propose_update(
                        db,
                        ProposeUpdateInput {
                            target_node_id: target.id.clone(),
                            kind,
                            proposed_content: content,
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
                    let importance = item.get("importance").and_then(Value::as_f64).unwrap_or(target.importance).clamp(0.0, 1.0);
                    let new_node = CreateNodeInput {
                        character_id: ctx.character_id.clone(),
                        persona_id: ctx.persona_id.clone(),
                        conversation_id: Some(ctx.conversation_id.clone()),
                        game_session_id: None,
                        origin_scope: ctx.scope,
                        frame,
                        dedupe_key: None,
                        node_type,
                        content,
                        keywords: if keywords.is_empty() { target.keywords.clone() } else { keywords },
                        source_refs,
                        created_source_seq: created_seq,
                        importance,
                        confidence_level: conf,
                        valid_from_real: item
                            .get("validFromReal")
                            .and_then(Value::as_i64)
                            .or_else(|| Some(Utc::now().timestamp_millis())),
                        valid_from_story: item.get("validFromStory").and_then(Value::as_str).map(ToOwned::to_owned),
                        expires_at_real: item.get("expiresAtReal").and_then(Value::as_i64),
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
                let importance = item.get("importance").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.0, 1.0);
                let keywords = parse_keywords(item);
                let hash = normalized_content_hash(&content);

                // 배치 내 완전 중복 생성 차단
                if !created_hashes_this_batch.insert(hash.clone()) {
                    report.skipped += 1;
                    continue;
                }

                // 1) Tombstone 해시 차단 + 2) 보수적 의미 차단(상태전환/극성 불일치 예외)
                if tomb_hashes.contains(&hash) || is_blocked_by_tombstone_semantic(&content, semantic, &thresholds) {
                    report.blocked_by_tombstone += 1;
                    continue;
                }

                // 3) 로컬 단순 모드: 임베딩 유사도 >= local_reinforce_min + 극성/상태전환 없음 -> 규칙 reinforce
                let mut related_node_id: Option<String> = None;
                if cfg.local_simple_mode {
                    if let Some((best_id, best_sim, mismatch)) = best_active_match(&content, semantic) {
                        if best_sim >= thresholds.local_reinforce_min && !mismatch {
                            if repo::reinforce_node(db, &best_id, &source_refs).await.is_ok() {
                                report.reinforced += 1;
                                continue;
                            }
                        } else if best_sim >= thresholds.related_min {
                            related_node_id = Some(best_id);
                        }
                    }
                }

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
                        node_type,
                        content,
                        keywords,
                        source_refs,
                        created_source_seq: created_seq,
                        importance,
                        confidence_level: conf,
                        valid_from_real: item
                            .get("validFromReal")
                            .and_then(Value::as_i64)
                            .or_else(|| Some(Utc::now().timestamp_millis())),
                        valid_from_story: item.get("validFromStory").and_then(Value::as_str).map(ToOwned::to_owned),
                        expires_at_real: item.get("expiresAtReal").and_then(Value::as_i64),
                        decay: 0.0,
                        pinned: false,
                        locked: false,
                        origin: NodeOrigin::Auto,
                    },
                )
                .await?;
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

    Ok(report)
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
    for (preview, tvec) in &sem.tombstone_vectors {
        if cvec.len() == tvec.len() && dot(cvec, tvec) >= thresholds.tombstone_block_min && !has_polarity_or_transition_mismatch(candidate, preview) {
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

/// 선택적 임베딩 컨텍스트 구성 (임베딩 설정이 있을 때만 후보 텍스트를 임베딩해 로컬 규칙 reinforce·tombstone 차단에 사용)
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
    let pool = store.pool_if_exists().await.ok()??;

    // 후보 create 텍스트 수집
    let arr = if local_simple_mode {
        value.get("items").and_then(Value::as_array)
    } else {
        value.get("actions").and_then(Value::as_array)
    }?;
    let mut candidate_texts: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        let is_create = local_simple_mode || item.get("action").and_then(Value::as_str) == Some("create");
        if is_create {
            if let Some(c) = valid_content(item) {
                if seen.insert(c.clone()) {
                    candidate_texts.push(c);
                }
            }
        }
    }
    if candidate_texts.is_empty() {
        return None;
    }

    let inputs: Vec<String> = candidate_texts
        .iter()
        .map(|t| {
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
    for (text, mut v) in candidate_texts.into_iter().zip(embedded.vectors) {
        if normalize(&mut v) {
            candidate_vectors.insert(text, v);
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

    // 활성 tombstone 벡터 로드
    let tomb_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT node_id, content_preview FROM memory_tombstones
         WHERE character_id = ?1 AND persona_id = ?2 AND active = 1",
    )
    .bind(&ctx.character_id)
    .bind(&ctx.persona_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut tombstone_vectors = Vec::new();
    for (nid, preview) in tomb_rows {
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
            tombstone_vectors.push((preview, vec));
        }
    }

    Some(SemanticGuardContext {
        active_vectors,
        tombstone_vectors,
        candidate_vectors,
    })
}

/// 대화에서 기억 그래프 추출 1회 실행 (TaskManager 작업 안에서 호출).
#[allow(clippy::too_many_arguments)]
pub async fn run_extract(
    db: &SqlitePool,
    store: &MemoryStore,
    ai: &AiService,
    profile_id: &str,
    cfg: &MemoryGraphSetting,
    mem_cfg: &MemorySetting,
    conversation_id: &str,
    include_recent: bool,
    story_now: Option<&str>,
    cancel: &CancellationToken,
) -> Result<ExtractReport> {
    let ctx = load_conversation_context(db, conversation_id).await?;
    let (batch, last_seq) = select_extractable_messages(db, &ctx, cfg.confirm_tail, include_recent).await?;
    if batch.is_empty() {
        return Ok(ExtractReport {
            cursor_seq: last_seq,
            status: "no_new_messages".into(),
            ..Default::default()
        });
    }

    let existing_nodes = repo::list_nodes(
        db,
        &ListNodesFilter {
            character_id: ctx.character_id.clone(),
            persona_id: Some(ctx.persona_id.clone()),
            conversation_id: Some(ctx.conversation_id.clone()),
            lifecycle: Some(NodeLifecycle::Active),
            ..Default::default()
        },
    )
    .await?;

    let tombstone_hints: Vec<String> = sqlx::query_scalar(
        "SELECT content_preview FROM memory_tombstones
         WHERE character_id = ?1 AND persona_id = ?2 AND active = 1
         ORDER BY created_at DESC LIMIT ?",
    )
    .bind(&ctx.character_id)
    .bind(&ctx.persona_id)
    .bind(TOMBSTONE_HINT_LIMIT as i64)
    .fetch_all(db)
    .await?;

    let real_now_iso = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let prompt = build_extraction_prompt(&ctx, &batch, &existing_nodes, &tombstone_hints, &real_now_iso, story_now, cfg.local_simple_mode);
    let schema = extraction_schema(cfg.local_simple_mode);

    let structured = ai
        .generate_structured(
            StructuredRequest {
                profile_id: profile_id.to_string(),
                prompt,
                schema,
            },
            cancel,
        )
        .await?;

    let semantic = maybe_build_semantic_context(db, store, ai, mem_cfg, &ctx, &existing_nodes, &structured.value, cfg.local_simple_mode, cancel).await;

    apply_extraction_value(db, &ctx, &batch, &existing_nodes, &structured.value, cfg, semantic.as_ref()).await
}
