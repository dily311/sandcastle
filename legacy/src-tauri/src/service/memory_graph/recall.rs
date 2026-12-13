//! 기억 그래프 동적 회상 파이프라인 (5-P-3, 5-P-7, 5-P-8, 5-P-9, ADR-042).
//!
//! 1. 후보 필터: `(character_id, persona_id)` 일치, `lifecycle = 'active'`,
//!    `(현재 conversation_id) OR (phoneLink 상대 대화의 promotion = 'shared') OR (phone/연결 시 phone.sns)`,
//!    만료(`expires_at_real <= now`) 제외, 정적 블록 포함 노드 제외.
//! 2. 이중 시간축(Bitemporal) 구분:
//!    - 사실의 유효 시간(`valid_from_real`/`valid_until_real`, `valid_from_story`/`valid_until_story`)과
//!      시스템 기록 시간(`created_at`/`updated_at`)을 분리한다.
//!    - `valid_until_real <= now`인 종료된 과거 사실은 현재 상태 질의에서는 제외해 오염을 막고,
//!      과거를 묻는 질의에서만 `[Past fact: ...]` 표기와 함께 허용한다.
//! 3. 2단계 점수화:
//!    - 1단계(관련성 필수 게이트): `cosineSim < absFloor` AND `keywordBoost < 0.20`이면 `salience`와 무관하게 탈락.
//!    - 2단계(표본 크기 적응): `N >= 20`이면 z-score + 상대 마진 + 절대 하한, `N < 20`이면 z-score 미사용.
//!    - 3단계(순위 조정): 게이트 통과 후보 안에서만 `salience`로 순위 조정.
//! 4. 1-hop `memory_edges` 확장 (`user_linked` 최우선, 캐릭터 스코프 제한 쿼리) + MMR 중복 제거 + 토큰 예산 컷.
//! 5. 재생성(`reuse_hits`) 시 이전 회상 노드를 재사용하며 `recall_count`를 중복 증가시키지 않는다.
//! 6. 회상 헤더는 `app_prompts::memory_graph_recall_header`에서 읽어 영어 기본값 + 사용자 편집을 지원한다.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::{
    error::Result,
    service::{
        app_prompts::{self, PresetPrompts, NO_PRESET},
        memory::store::{decode_vector, dot, MemoryStore},
        prompt::token::count_tokens,
    },
};

use super::{
    extract, format_node_line_with_validity, repo,
    static_block::{include_global_sns, linked_ids},
    EdgeKind, EmbeddingThresholds, MemoryClock, MemoryNode, MemoryScope, MemorySubjectType, NodeLifecycle, NodeOrigin, SourceRef,
};

pub const DEFAULT_RECALL_BUDGET_TOKENS: usize = 1500;
pub const DEFAULT_TOP_K: usize = 5;
/// 맥락 회상 (M76): 월드인포 키워드처럼 입력만이 아니라 최근 메시지 몇 개(AI 답 포함)를 훑는다
pub const CONTEXT_SCAN_MESSAGES: usize = 4;
const CONTEXT_INPUT_CHARS: usize = 600;
const CONTEXT_MESSAGE_CHARS: usize = 400;

/// 회상 질의: 이번 입력 + 최근 메시지들(오래된 → 최근, 각각 끝부분). 훑을 글이 전혀 없으면 None
pub fn context_query(input: &str, recent: &[&str]) -> Option<String> {
    let input: String = input.trim().chars().take(CONTEXT_INPUT_CHARS).collect();
    let mut parts: Vec<String> = recent
        .iter()
        .map(|t| crate::service::memory::chunker::clean(t))
        .filter(|t| !t.is_empty() && t.trim() != input)
        .map(|t| {
            let n = t.chars().count();
            t.chars().skip(n.saturating_sub(CONTEXT_MESSAGE_CHARS)).collect::<String>()
        })
        .collect();
    if !input.is_empty() {
        parts.push(input);
    }
    let text = parts.join(
        "
",
    );
    (text.chars().filter(|c| !c.is_whitespace()).count() > 0).then_some(text)
}
const Z_SCORE_MIN_SAMPLES: usize = 20;
const Z_MIN: f64 = 1.25;
const RELATIVE_MARGIN_LARGE: f32 = 0.15;
const RELATIVE_MARGIN_SMALL: f32 = 0.25;
const MMR_LAMBDA: f32 = 0.75;
/// 이미 고른 것과 주제 종류가 같으면 더하는 중복도 (M86) — 같은 장소·물건 기억만 줄줄이 나오지 않게
const SAME_SUBJECT_REDUNDANCY: f32 = 0.15;
/// 장면에 이름이 직접 나온 것으로 볼 키워드 일치 점수 (M88)
const SCENE_KEYWORD_MIN: f32 = 0.45;
/// 장면에 나온 종류(인물·장소 등)와 같은 종류인 기억에 더하는 점수 (M88)
const SCENE_SUBJECT_BONUS: f32 = 0.08;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecallHit {
    pub node_id: String,
    pub content: String,
    pub score: f32,
    /// "direct" | "1hop"
    pub via: String,
    pub tokens: u32,
    /// 근거 원문 인용 (P7). 옛 meta에는 없으므로 기본값 (재생성 재사용이 조용히 깨지지 않게)
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub quote_message_id: Option<String>,
    #[serde(default)]
    pub quote_conversation_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecallMeta {
    /// "used" | "skipped"
    pub status: String,
    pub reason: Option<String>,
    pub hits: Vec<GraphRecallHit>,
    pub tokens: u32,
}

#[derive(Debug, Clone)]
pub struct GraphRecallOutcome {
    /// 현재 입력 직전 `user` 턴에 삽입할 블록 (없으면 None)
    pub block: Option<String>,
    pub meta: GraphRecallMeta,
    /// 회상된 노드의 근거 메시지 ID 집합 (ADR-015 합산 예산 폴백 시 중복 원문 청크 제외용)
    pub recalled_source_message_ids: HashSet<String>,
}

/// 질의가 과거 사실/이력을 명시적으로 묻고 있는지 판별한다 (다국어: 한·영·일·중).
pub fn query_asks_about_past(query: &str) -> bool {
    let lower = query.to_lowercase();
    const PAST_CUES: &[&str] = &[
        "예전",
        "과거",
        "옛날",
        "이전에",
        "전에 ",
        "전직",
        "했었",
        "였었",
        "다녔",
        "살았",
        "used to",
        "formerly",
        "previously",
        "in the past",
        "before",
        "back then",
        "昔",
        "以前",
        "かつて",
        "曾经",
        "过去",
    ];
    PAST_CUES.iter().any(|cue| lower.contains(cue))
}

/// 한국어/영어 공백·조사·어미 차이를 흡수하는 경량 문자 바이그램 + 단어 토큰 추출 (키워드/텍스트 매칭용)
pub fn lexical_tokens(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for raw in text.split(|c: char| !c.is_alphanumeric()) {
        let w = raw.trim().to_lowercase();
        if w.chars().count() >= 2 {
            out.insert(w.clone());
            // 한국어 어절의 2글자 접두·바이그램을 함께 넣어 "알레르기" ↔ "알레르기가" 등 조사 차이를 흡수
            let chars: Vec<char> = w.chars().collect();
            if chars.len() >= 2 {
                for win in chars.windows(2) {
                    out.insert(win.iter().collect());
                }
            }
        }
    }
    out
}

/// 질의와 노드(keywords + content) 간 0~1 어휘·키워드 일치 점수
pub fn keyword_match_score(query: &str, node: &MemoryNode) -> f32 {
    let q_lower = query.to_lowercase();
    let q_tokens = lexical_tokens(query);
    keyword_match_score_with(&q_lower, &q_tokens, node)
}

fn keyword_match_score_with(q_lower: &str, q_tokens: &HashSet<String>, node: &MemoryNode) -> f32 {
    if q_tokens.is_empty() {
        return 0.0;
    }

    // 1) 명시적 keywords 직접 일치 가산점 (가장 강한 신호)
    let mut explicit_hits = 0usize;
    for kw in &node.keywords {
        let k = kw.trim().to_lowercase();
        if k.chars().count() >= 2 && q_lower.contains(&k) {
            explicit_hits += 1;
        }
    }
    let kw_bonus = if explicit_hits > 0 {
        (0.45 + 0.15 * (explicit_hits.saturating_sub(1) as f32)).min(0.85)
    } else {
        0.0
    };

    // 2) 본문 어휘 겹침 (바이그램 포함)
    let n_tokens = lexical_tokens(&node.content);
    let overlap = q_tokens.intersection(&n_tokens).count();
    let lexical = if overlap >= 2 {
        (overlap as f32 / q_tokens.len().min(12) as f32).min(1.0)
    } else {
        0.0
    };

    kw_bonus.max(lexical)
}

fn text_jaccard(a: &str, b: &str) -> f32 {
    let ta = lexical_tokens(a);
    let tb = lexical_tokens(b);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn compute_salience(node: &MemoryNode, clock: &MemoryClock) -> f32 {
    // 신선도 (M75): 이야기 기억은 시작 턴부터 지난 턴 수로, 현실 일정·SNS는 지난 날 수로 — 쉬었다 와도 깎이지 않는다
    let recency_decay = clock.recency(node) as f32;
    let recall_freq = ((node.recall_count + node.reinforce_count) as f32 / 10.0).min(1.0);
    let user_origin = if node.origin == NodeOrigin::User { 1.0 } else { 0.0 };
    (node.importance as f32) * 0.35 + (node.confidence as f32) * 0.25 + recency_decay * 0.20 + recall_freq * 0.10 + user_origin * 0.10
}

fn collect_source_msg_ids(nodes: &[&MemoryNode]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for n in nodes {
        for sr in &n.source_refs {
            if let SourceRef::Message { id, .. } = sr {
                ids.insert(id.clone());
            }
        }
    }
    ids
}

#[derive(Debug, Clone)]
pub struct ScoredCandidate {
    pub node: MemoryNode,
    pub cosine_sim: f32,
    pub keyword_boost: f32,
    pub final_score: f32,
    pub via: &'static str,
}

/// 순수 점수화·게이트·1-hop 확장·MMR 선택 함수 (기본 영어 헤더 사용, 단위 테스트 및 평가 하네스에서 직접 호출 가능)
#[allow(clippy::too_many_arguments)]
pub fn rank_and_select(
    query: &str,
    candidates: &[MemoryNode],
    node_vectors: &HashMap<String, Vec<f32>>,
    query_vec: Option<&[f32]>,
    edges: &[(String, String, EdgeKind, f64)],
    thresholds: &EmbeddingThresholds,
    top_k: usize,
    budget_tokens: usize,
    now_ms: i64,
) -> GraphRecallOutcome {
    let header_text = app_prompts::memory_graph_recall_header(&NO_PRESET);
    let clock = MemoryClock::at(now_ms);
    rank_and_select_with_header(
        query,
        candidates,
        node_vectors,
        query_vec,
        edges,
        thresholds,
        top_k,
        budget_tokens,
        &clock,
        &header_text,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn rank_and_select_with_header(
    query: &str,
    candidates: &[MemoryNode],
    node_vectors: &HashMap<String, Vec<f32>>,
    query_vec: Option<&[f32]>,
    edges: &[(String, String, EdgeKind, f64)],
    thresholds: &EmbeddingThresholds,
    top_k: usize,
    budget_tokens: usize,
    clock: &MemoryClock,
    header_text: &str,
) -> GraphRecallOutcome {
    if candidates.is_empty() || query.trim().is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_candidates".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        };
    }

    let asks_past = query_asks_about_past(query);

    // 시간 필터 (M75): 만료(끝 턴·만료 시각이 지남)는 항상 제외,
    // 끝난 과거 사실(끝 턴이 지금 턴 이하, 현실 일정은 끝 시각이 지남)은 과거 질의에서만 허용
    let active_candidates: Vec<&MemoryNode> = candidates
        .iter()
        .filter(|n| n.lifecycle == NodeLifecycle::Active)
        .filter(|n| !clock.expired(n))
        .filter(|n| !clock.ended(n) || asks_past)
        .collect();

    if active_candidates.is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_candidates".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        };
    }

    let q_lower = query.to_lowercase();
    let q_tokens = lexical_tokens(query);
    let mut raw_scores: Vec<(usize, f32, f32)> = Vec::with_capacity(active_candidates.len());
    for (idx, n) in active_candidates.iter().enumerate() {
        let cos = match (query_vec, node_vectors.get(&n.id)) {
            (Some(q), Some(v)) if q.len() == v.len() => dot(q, v),
            _ => 0.0,
        };
        let kw = keyword_match_score_with(&q_lower, &q_tokens, n);
        raw_scores.push((idx, cos, kw));
    }

    // 1단계: 관련성 필수 하한 게이트 (무관한 고중요도 노드 차단!)
    let mut gate_passers: Vec<(usize, f32, f32, f32)> = Vec::new();
    let mut has_past_passer = false;
    for &(idx, cos, kw) in &raw_scores {
        let passes = cos >= thresholds.abs_floor || kw >= 0.20;
        if passes {
            let base_rel = if query_vec.is_some() && cos > 0.0 {
                cos.clamp(0.0, 1.0) * 0.80 + kw * 0.20
            } else {
                kw
            };
            let n = active_candidates[idx];
            if clock.ended(n) {
                has_past_passer = true;
            }
            gate_passers.push((idx, cos, kw, base_rel));
        }
    }

    // 과거 사실 질의(`asks_past`)에서 유효 종료된 과거 사실이 직접 일치하면
    // 주제 키워드만 겹치는 현재 사실이 함께 딸려 나오지 않도록 과거 사실의 관련성을 우선한다 (Temporal Precision).
    if asks_past && has_past_passer {
        gate_passers.retain(|&(idx, _, _, _)| clock.ended(active_candidates[idx]));
    }

    if gate_passers.is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_relevant".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        };
    }

    // 2단계: 표본 크기 적응 정규화 (N < 20이면 z-score 미사용 -> 절대 하한 + 상대 마진 + top_k)
    let best_rel = gate_passers.iter().map(|x| x.3).fold(0.0_f32, f32::max);
    let filtered: Vec<(usize, f32, f32, f32)> = if active_candidates.len() >= Z_SCORE_MIN_SAMPLES {
        let n = raw_scores.len() as f64;
        let vals: Vec<f64> = raw_scores
            .iter()
            .map(|&(_, cos, kw)| {
                if query_vec.is_some() && cos > 0.0 {
                    cos as f64 * 0.8 + kw as f64 * 0.2
                } else {
                    kw as f64
                }
            })
            .collect();
        let mean = vals.iter().sum::<f64>() / n;
        let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n.max(1.0);
        let std = var.sqrt().max(1e-6);
        gate_passers
            .into_iter()
            .filter(|&(_, _, kw, rel)| {
                let z = (rel as f64 - mean) / std;
                let within_margin = rel >= best_rel - RELATIVE_MARGIN_LARGE;
                (z >= Z_MIN && within_margin) || kw >= 0.45
            })
            .collect()
    } else {
        // 소표본(N < 20): z-score 금지, 절대 하한 + 상대 마진만 적용
        gate_passers
            .into_iter()
            .filter(|&(_, _, kw, rel)| rel >= best_rel - RELATIVE_MARGIN_SMALL || kw >= 0.45)
            .collect()
    };

    if filtered.is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_relevant".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        };
    }

    // 3단계: 게이트 통과 후보 안에서만 salience로 순위 조정
    // 장면에 이름이 직접 나온(키워드 강한 일치) 기억의 종류는 지금 장면의 종류로 보고 같은 종류에 조금 더한다 (M88)
    let scene_subjects: HashSet<MemorySubjectType> = filtered
        .iter()
        .filter(|&&(_, _, kw, _)| kw >= SCENE_KEYWORD_MIN)
        .map(|&(idx, ..)| active_candidates[idx].subject_type)
        .filter(|t| !matches!(t, MemorySubjectType::Event | MemorySubjectType::Unknown))
        .collect();
    let mut scored: Vec<ScoredCandidate> = filtered
        .into_iter()
        .map(|(idx, cos, kw, rel)| {
            let node = active_candidates[idx].clone();
            let norm_rel = if best_rel > 0.0 { (rel / best_rel).clamp(0.0, 1.0) } else { rel };
            let salience = compute_salience(&node, clock);
            // 과거 질의에서는 종료된 과거 사실에 약간의 보너스를, 현재 질의에서는 현재 사실 우선
            let is_past = clock.ended(&node);
            let temporal_bonus = if asks_past && is_past { 0.08 } else { 0.0 };
            let scene_bonus = if scene_subjects.contains(&node.subject_type) {
                SCENE_SUBJECT_BONUS
            } else {
                0.0
            };
            let final_score = norm_rel * 0.70 + salience * 0.30 + temporal_bonus + scene_bonus;
            ScoredCandidate {
                node,
                cosine_sim: cos,
                keyword_boost: kw,
                final_score,
                via: "direct",
            }
        })
        .collect();
    scored.sort_by(|a, b| b.final_score.total_cmp(&a.final_score).then_with(|| a.node.id.cmp(&b.node.id)));

    // 4단계: 1-hop 그래프 확장 (`user_linked` 최우선)
    let by_id: HashMap<&str, &MemoryNode> = active_candidates.iter().map(|n| (n.id.as_str(), *n)).collect();
    let mut pool_map: HashMap<String, ScoredCandidate> = HashMap::new();
    for s in scored.iter().take(top_k.max(3)) {
        pool_map.insert(s.node.id.clone(), s.clone());
    }
    let seeds: Vec<(String, f32)> = scored.iter().take(3).map(|s| (s.node.id.clone(), s.final_score)).collect();
    for (seed_id, seed_score) in seeds {
        for (from_id, to_id, kind, weight) in edges {
            let neighbor_id = if from_id == &seed_id {
                to_id.as_str()
            } else if to_id == &seed_id {
                from_id.as_str()
            } else {
                continue;
            };
            let Some(&neighbor) = by_id.get(neighbor_id) else { continue };
            let kind_boost: f32 = match kind {
                EdgeKind::UserLinked => 1.0,
                EdgeKind::Updates | EdgeKind::Contradicts => 0.9,
                EdgeKind::Cause => 0.85,
                EdgeKind::Related => 0.75,
            };
            let hop_score = seed_score * (*weight as f32).clamp(0.1, 1.0) * kind_boost * 0.85;
            pool_map
                .entry(neighbor.id.clone())
                .and_modify(|e| {
                    if hop_score > e.final_score {
                        e.final_score = hop_score;
                    }
                })
                .or_insert(ScoredCandidate {
                    node: neighbor.clone(),
                    cosine_sim: 0.0,
                    keyword_boost: 0.0,
                    final_score: hop_score,
                    via: "1hop",
                });
        }
    }

    // 5단계: MMR 중복 제거 + 토큰 예산 컷
    let mut remaining: Vec<ScoredCandidate> = pool_map.into_values().collect();
    let mut selected: Vec<ScoredCandidate> = Vec::new();
    let header = format!("{}\n", header_text.trim());
    let mut block = header.clone();
    let mut used_tokens = count_tokens(&header);

    while selected.len() < top_k && !remaining.is_empty() {
        let mut best_i = 0usize;
        let mut best_mmr = f32::NEG_INFINITY;
        for (i, cand) in remaining.iter().enumerate() {
            let max_red = selected
                .iter()
                .map(|sel| {
                    let vsim = match (node_vectors.get(&cand.node.id), node_vectors.get(&sel.node.id)) {
                        (Some(a), Some(b)) if a.len() == b.len() => dot(a, b).clamp(0.0, 1.0),
                        _ => 0.0,
                    };
                    let same_subject = cand.node.subject_type != MemorySubjectType::Unknown
                        && cand.node.subject_type != MemorySubjectType::Event
                        && cand.node.subject_type == sel.node.subject_type;
                    let base = vsim.max(text_jaccard(&cand.node.content, &sel.node.content));
                    if same_subject {
                        (base + SAME_SUBJECT_REDUNDANCY).min(1.0)
                    } else {
                        base
                    }
                })
                .fold(0.0_f32, f32::max);
            let mmr = MMR_LAMBDA * cand.final_score - (1.0 - MMR_LAMBDA) * max_red;
            if mmr > best_mmr {
                best_mmr = mmr;
                best_i = i;
            }
        }
        let chosen = remaining.remove(best_i);
        let line = format_node_line_with_validity(&chosen.node, clock);
        let t = count_tokens(&line);
        if !selected.is_empty() && used_tokens + t > budget_tokens {
            break;
        }
        block.push_str(&line);
        used_tokens += t;
        selected.push(chosen);
    }

    if selected.is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_relevant".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        };
    }

    let sel_refs: Vec<&MemoryNode> = selected.iter().map(|s| &s.node).collect();
    let recalled_source_message_ids = collect_source_msg_ids(&sel_refs);
    let hits: Vec<GraphRecallHit> = selected
        .iter()
        .map(|s| GraphRecallHit {
            node_id: s.node.id.clone(),
            content: s.node.content.clone(),
            score: s.final_score,
            via: s.via.to_string(),
            tokens: count_tokens(&s.node.content) as u32,
            quote: None,
            quote_message_id: None,
            quote_conversation_id: None,
        })
        .collect();

    GraphRecallOutcome {
        block: Some(block),
        meta: GraphRecallMeta {
            status: "used".into(),
            reason: None,
            hits,
            tokens: used_tokens as u32,
        },
        recalled_source_message_ids,
    }
}

/// 대화 턴에서 기억 그래프 동적 회상을 실행하고 선택 노드의 회상 통계를 갱신한다(정적 캐시·`rev` 불변).
#[allow(clippy::too_many_arguments)]
pub async fn recall_for_turn(
    db: &SqlitePool,
    store: Option<&MemoryStore>,
    model_key: Option<&str>,
    query_vec: Option<&[f32]>,
    conversation_id: &str,
    query: &str,
    exclude_ids: &HashSet<String>,
    thresholds: &EmbeddingThresholds,
    top_k: usize,
    budget_tokens: usize,
) -> Result<GraphRecallOutcome> {
    recall_for_turn_with_options(
        db,
        store,
        model_key,
        query_vec,
        conversation_id,
        query,
        exclude_ids,
        thresholds,
        top_k,
        budget_tokens,
        &NO_PRESET,
        None,
        &[],
    )
    .await
}

/// 프리셋 프롬프트 헤더 및 재생성(`reuse_hits`) 재사용을 지원하는 동적 회상 진입점 (5-P-7, 5-P-9).
#[allow(clippy::too_many_arguments)]
pub async fn recall_for_turn_with_options(
    db: &SqlitePool,
    store: Option<&MemoryStore>,
    model_key: Option<&str>,
    query_vec: Option<&[f32]>,
    conversation_id: &str,
    query: &str,
    exclude_ids: &HashSet<String>,
    thresholds: &EmbeddingThresholds,
    top_k: usize,
    budget_tokens: usize,
    preset: &PresetPrompts,
    reuse_hits: Option<&[GraphRecallHit]>,
    skip_similar: &[String],
) -> Result<GraphRecallOutcome> {
    // AI 메모 블록(M49)에 이미 든 내용과 비슷한 노드는 빼서 같은 것을 두 번 넣지 않는다 (추가 호출 없음)
    let dup_of_notes = |n: &MemoryNode| {
        skip_similar
            .iter()
            .any(|t| crate::service::memory::ai_notes::similarity(&n.content, t) >= crate::service::memory::ai_notes::SIMILAR)
    };
    let Ok(ctx) = extract::load_conversation_context(db, conversation_id).await else {
        return Ok(GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("ineligible".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        });
    };
    let linked = linked_ids(db, conversation_id).await;
    let inactive = if query_asks_about_past(query) {
        HashSet::new()
    } else {
        crate::service::memory::knowledge::inactive(db, conversation_id).await?
    };
    let now = Utc::now().timestamp_millis();
    let header_text = app_prompts::memory_graph_recall_header(preset);

    // 재생성(regenerate/swipe): 이전 응답에서 회상한 노드 ID를 최신 DB 상태로 다시 읽어 조립 (`recall_count` 중복 증가 없음)
    if let Some(prev_hits) = reuse_hits {
        let ids: Vec<String> = prev_hits.iter().map(|h| h.node_id.clone()).collect();
        let active_nodes = repo::filter_verified_active_nodes(db, &ids).await?;
        let clock = MemoryClock::load(db, &active_nodes, now).await;
        let active_filtered: Vec<MemoryNode> = active_nodes
            .into_iter()
            .filter(|n| !n.source_stale && !inactive.contains(&n.id) && !exclude_ids.contains(&n.id) && !n.pinned && !dup_of_notes(n))
            .filter(|n| !clock.expired(n))
            .filter(|n| n.conversation_id.as_deref() == Some(conversation_id) || n.conversation_id.as_ref().is_some_and(|c| linked.contains(c)))
            .collect();
        if active_filtered.is_empty() {
            return Ok(GraphRecallOutcome {
                block: None,
                meta: GraphRecallMeta {
                    status: "skipped".into(),
                    reason: Some("regenerate".into()),
                    hits: vec![],
                    tokens: 0,
                },
                recalled_source_message_ids: HashSet::new(),
            });
        }
        let score_map: HashMap<&str, (f32, &str)> = prev_hits.iter().map(|h| (h.node_id.as_str(), (h.score, h.via.as_str()))).collect();
        let header = format!("{}\n", header_text.trim());
        let mut block = header.clone();
        let mut used_tokens = count_tokens(&header);
        let mut hits = Vec::new();
        let mut used_nodes = Vec::new();
        for n in &active_filtered {
            let line = format_node_line_with_validity(n, &clock);
            let t = count_tokens(&line);
            if !hits.is_empty() && used_tokens + t > budget_tokens {
                break;
            }
            block.push_str(&line);
            used_tokens += t;
            let (sc, via) = score_map.get(n.id.as_str()).copied().unwrap_or((1.0, "direct"));
            hits.push(GraphRecallHit {
                node_id: n.id.clone(),
                content: n.content.clone(),
                score: sc,
                via: via.to_string(),
                tokens: count_tokens(&n.content) as u32,
                quote: None,
                quote_message_id: None,
                quote_conversation_id: None,
            });
            used_nodes.push(n);
        }
        let recalled_source_message_ids = collect_source_msg_ids(&used_nodes);
        return Ok(GraphRecallOutcome {
            block: Some(block),
            meta: GraphRecallMeta {
                status: "used".into(),
                reason: None,
                hits,
                tokens: used_tokens as u32,
            },
            recalled_source_message_ids,
        });
    }

    let all_nodes = repo::list_nodes_with_linked(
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

    let include_sns = include_global_sns(ctx.scope, &linked) && ctx.global_phone;
    let clock = MemoryClock::load(db, &all_nodes, now).await;
    let candidates: Vec<MemoryNode> = all_nodes
        .into_iter()
        .filter(|n| !n.source_stale && !inactive.contains(&n.id) && !exclude_ids.contains(&n.id) && !n.pinned && !dup_of_notes(n))
        .filter(|n| !clock.expired(n))
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(conversation_id);
            // 이어진 대화(대화방 폰 ↔ 호스트)의 기억도 맥락에 맞으면 떠올린다 (M76)
            let in_linked_shared = n.conversation_id.as_ref().is_some_and(|c| linked.contains(c));
            let in_sns = include_sns && n.origin_scope == MemoryScope::PhoneSns;
            in_self || in_linked_shared || in_sns
        })
        .collect();

    if candidates.is_empty() {
        return Ok(GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_candidates".into()),
                hits: vec![],
                tokens: 0,
            },
            recalled_source_message_ids: HashSet::new(),
        });
    }

    // 선택적 벡터 배치 로드 (memory.db가 있고 model_key가 주어졌을 때만 — N+1 쿼리 방지)
    let mut node_vectors: HashMap<String, Vec<f32>> = HashMap::new();
    if let (Some(st), Some(mk)) = (store, model_key) {
        if let Ok(Some(pool)) = st.pool_if_exists().await {
            for chunk in candidates.chunks(200) {
                let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
                    "SELECT nv.node_id, v.vector FROM node_vectors nv \
                     JOIN vectors v ON v.model_key = nv.model_key AND v.role = 'doc' AND v.text_hash = nv.text_hash \
                     WHERE nv.model_key = ",
                );
                qb.push_bind(mk);
                qb.push(" AND nv.kind = 'node' AND nv.node_id IN (");
                let mut sep = qb.separated(", ");
                for n in chunk {
                    sep.push_bind(&n.id);
                }
                sep.push_unseparated(")");
                if let Ok(rows) = qb.build_query_as::<(String, Vec<u8>)>().fetch_all(&pool).await {
                    for (nid, blob) in rows {
                        if let Some(v) = decode_vector(&blob) {
                            node_vectors.insert(nid, v);
                        }
                    }
                }
            }
        }
    }

    // 후보 노드들과 연결된 1-hop 엣지 로드 (캐릭터 스코프로 제한해 전체 DB 풀스캔 제거, 5-P-8 3.3)
    let cand_ids: HashSet<&str> = candidates.iter().map(|n| n.id.as_str()).collect();
    let edge_rows = sqlx::query(
        "SELECT e.from_id, e.to_id, e.kind, e.weight
         FROM memory_edges e
         JOIN memory_nodes nf ON nf.id = e.from_id
         WHERE nf.character_id = ?1",
    )
    .bind(&ctx.character_id)
    .fetch_all(db)
    .await?;
    let mut edges = Vec::new();
    for r in edge_rows {
        let from_id: String = r.try_get("from_id")?;
        let to_id: String = r.try_get("to_id")?;
        if cand_ids.contains(from_id.as_str()) && cand_ids.contains(to_id.as_str()) {
            let kind_s: String = r.try_get("kind")?;
            let weight: f64 = r.try_get("weight")?;
            if let Some(kind) = EdgeKind::parse(&kind_s) {
                edges.push((from_id, to_id, kind, weight));
            }
        }
    }

    let outcome = rank_and_select_with_header(
        query,
        &candidates,
        &node_vectors,
        query_vec,
        &edges,
        thresholds,
        top_k,
        budget_tokens,
        &clock,
        &header_text,
    );

    // 선택된 노드의 회상 통계만 갱신 (`rev` 및 정적 스냅샷은 절대 건드리지 않는다!)
    if outcome.meta.status == "used" {
        for hit in &outcome.meta.hits {
            let _ = sqlx::query("UPDATE memory_nodes SET recall_count = recall_count + 1, last_recalled_at = ? WHERE id = ?")
                .bind(now)
                .bind(&hit.node_id)
                .execute(db)
                .await;
        }
    }

    Ok(outcome)
}
