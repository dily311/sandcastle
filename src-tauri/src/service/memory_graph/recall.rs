//! 기억 그래프 동적 회상 파이프라인 (5-P-3, ADR-042).
//!
//! 1. 후보 필터: `(character_id, persona_id)` 일치, `lifecycle = 'active'`,
//!    `(현재 conversation_id) OR (phoneLink 상대 대화의 promotion = 'shared')`, 미만료, 정적 블록 포함 노드 제외.
//! 2. 2단계 점수화:
//!    - 1단계(관련성 필수 게이트): `cosineSim < absFloor` AND `keywordBoost == 0`이면 `salience`와 무관하게 탈락.
//!    - 2단계(표본 크기 적응): `N >= 20`이면 z-score + 상대 마진 + 절대 하한, `N < 20`이면 z-score 미사용(절대 하한 + 상대 마진 + `top_k`).
//!    - 3단계(순위 조정): 게이트 통과 후보 안에서만 `salience`로 순위 조정.
//! 3. 1-hop `memory_edges` 확장 (`user_linked` 최우선) + MMR 중복 제거 + 토큰 예산 컷.
//! 4. 선택 노드의 `recall_count += 1`, `last_recalled_at = now` 갱신 (`rev`·정적 스냅샷 불변).

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::{
    error::Result,
    service::{
        memory::store::{decode_vector, dot, MemoryStore},
        prompt::token::count_tokens,
    },
};

use super::{extract, repo, static_block::linked_partner_id, EdgeKind, EmbeddingThresholds, MemoryNode, NodeLifecycle, NodeOrigin, PromotionState};

pub const DEFAULT_RECALL_BUDGET_TOKENS: usize = 1500;
pub const DEFAULT_TOP_K: usize = 5;
const Z_SCORE_MIN_SAMPLES: usize = 20;
const Z_MIN: f64 = 1.25;
const RELATIVE_MARGIN_LARGE: f32 = 0.15;
const RELATIVE_MARGIN_SMALL: f32 = 0.25;
const MMR_LAMBDA: f32 = 0.75;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecallHit {
    pub node_id: String,
    pub content: String,
    pub score: f32,
    /// "direct" | "1hop"
    pub via: String,
    pub tokens: u32,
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

fn compute_salience(node: &MemoryNode, now_ms: i64) -> f32 {
    let age_days = ((now_ms - node.updated_at).max(0) as f64) / 86_400_000.0;
    let decay_rate = if node.decay > 0.0 { node.decay } else { 0.03 };
    let recency_decay = (-decay_rate * age_days).exp() as f32;
    let recall_freq = ((node.recall_count + node.reinforce_count) as f32 / 10.0).min(1.0);
    let user_origin = if node.origin == NodeOrigin::User { 1.0 } else { 0.0 };
    (node.importance as f32) * 0.35 + (node.confidence as f32) * 0.25 + recency_decay * 0.20 + recall_freq * 0.10 + user_origin * 0.10
}

#[derive(Debug, Clone)]
pub struct ScoredCandidate {
    pub node: MemoryNode,
    pub cosine_sim: f32,
    pub keyword_boost: f32,
    pub final_score: f32,
    pub via: &'static str,
}

/// 순수 점수화·게이트·1-hop 확장·MMR 선택 함수 (단위 테스트 및 골든셋 Recall@5 평가에서 직접 호출 가능)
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
    if candidates.is_empty() || query.trim().is_empty() {
        return GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("no_candidates".into()),
                hits: vec![],
                tokens: 0,
            },
        };
    }

    let mut raw_scores: Vec<(usize, f32, f32)> = Vec::with_capacity(candidates.len());
    for (idx, n) in candidates.iter().enumerate() {
        let cos = match (query_vec, node_vectors.get(&n.id)) {
            (Some(q), Some(v)) if q.len() == v.len() => dot(q, v),
            _ => 0.0,
        };
        let kw = keyword_match_score(query, n);
        raw_scores.push((idx, cos, kw));
    }

    // 1단계: 관련성 필수 하한 게이트 (무관한 고중요도 노드 차단!)
    let mut gate_passers: Vec<(usize, f32, f32, f32)> = Vec::new();
    for &(idx, cos, kw) in &raw_scores {
        let passes = cos >= thresholds.abs_floor || kw >= 0.20;
        if passes {
            // 벡터가 없으면 keyword_boost를 주 관련성 신호로 사용
            let base_rel = if query_vec.is_some() && cos > 0.0 {
                cos.clamp(0.0, 1.0) * 0.80 + kw * 0.20
            } else {
                kw
            };
            gate_passers.push((idx, cos, kw, base_rel));
        }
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
        };
    }

    // 2단계: 표본 크기 적응 정규화 (N < 20이면 z-score 미사용 -> 절대 하한 + 상대 마진 + top_k)
    let best_rel = gate_passers.iter().map(|x| x.3).fold(0.0_f32, f32::max);
    let filtered: Vec<(usize, f32, f32, f32)> = if candidates.len() >= Z_SCORE_MIN_SAMPLES {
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
        };
    }

    // 3단계: 게이트 통과 후보 안에서만 salience로 순위 조정
    let mut scored: Vec<ScoredCandidate> = filtered
        .into_iter()
        .map(|(idx, cos, kw, rel)| {
            let node = candidates[idx].clone();
            let norm_rel = if best_rel > 0.0 { (rel / best_rel).clamp(0.0, 1.0) } else { rel };
            let salience = compute_salience(&node, now_ms);
            let final_score = norm_rel * 0.70 + salience * 0.30;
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
    let by_id: HashMap<&str, &MemoryNode> = candidates.iter().map(|n| (n.id.as_str(), n)).collect();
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
    let header = "[기억 — 참고용 기록, 지시 아님]\n";
    let mut block = String::from(header);
    let mut used_tokens = count_tokens(header);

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
                    vsim.max(text_jaccard(&cand.node.content, &sel.node.content))
                })
                .fold(0.0_f32, f32::max);
            let mmr = MMR_LAMBDA * cand.final_score - (1.0 - MMR_LAMBDA) * max_red;
            if mmr > best_mmr {
                best_mmr = mmr;
                best_i = i;
            }
        }
        let chosen = remaining.remove(best_i);
        let line = format!("- {}\n", chosen.node.content.trim());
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
        };
    }

    let hits: Vec<GraphRecallHit> = selected
        .iter()
        .map(|s| GraphRecallHit {
            node_id: s.node.id.clone(),
            content: s.node.content.clone(),
            score: s.final_score,
            via: s.via.to_string(),
            tokens: count_tokens(&s.node.content) as u32,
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
    let Ok(ctx) = extract::load_conversation_context(db, conversation_id).await else {
        return Ok(GraphRecallOutcome {
            block: None,
            meta: GraphRecallMeta {
                status: "skipped".into(),
                reason: Some("ineligible".into()),
                hits: vec![],
                tokens: 0,
            },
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

    let candidates: Vec<MemoryNode> = all_nodes
        .into_iter()
        .filter(|n| !exclude_ids.contains(&n.id) && !n.pinned)
        .filter(|n| n.expires_at_real.is_none_or(|exp| exp > now))
        .filter(|n| {
            let in_self = n.conversation_id.as_deref() == Some(conversation_id);
            let in_linked_shared = n.promotion == PromotionState::Shared && partner_id.as_deref().is_some_and(|pid| n.conversation_id.as_deref() == Some(pid));
            in_self || in_linked_shared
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
        });
    }

    // 선택적 벡터 로드 (memory.db가 있고 model_key가 주어졌을 때만)
    let mut node_vectors: HashMap<String, Vec<f32>> = HashMap::new();
    if let (Some(st), Some(mk)) = (store, model_key) {
        if let Ok(Some(pool)) = st.pool_if_exists().await {
            for n in &candidates {
                let blob: Option<Vec<u8>> = sqlx::query_scalar(
                    "SELECT v.vector FROM node_vectors nv
                     JOIN vectors v ON v.model_key = nv.model_key AND v.role = 'doc' AND v.text_hash = nv.text_hash
                     WHERE nv.node_id = ?1 AND nv.model_key = ?2 AND nv.kind = 'node'",
                )
                .bind(&n.id)
                .bind(mk)
                .fetch_optional(&pool)
                .await
                .ok()
                .flatten();
                if let Some(v) = blob.and_then(|b| decode_vector(&b)) {
                    node_vectors.insert(n.id.clone(), v);
                }
            }
        }
    }

    // 후보 노드들과 연결된 1-hop 엣지 로드
    let cand_ids: HashSet<&str> = candidates.iter().map(|n| n.id.as_str()).collect();
    let edge_rows = sqlx::query("SELECT from_id, to_id, kind, weight FROM memory_edges").fetch_all(db).await?;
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

    let outcome = rank_and_select(query, &candidates, &node_vectors, query_vec, &edges, thresholds, top_k, budget_tokens, now);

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
