//! 회상 근거 원문 인용 (plans/memory-merge-plan.md P7).
//!
//! - 추출할 때: 모델이 고른 `quote`가 근거 메시지에 **실제로 있는 글**인지(정규화 후 부분 문자열) 확인한 뒤에만
//!   `memory_node_sources.meta_json.quote`에 둔다. 지어낸 인용은 버린다.
//! - 회상할 때: 근거 메시지를 **지금 글**로 다시 읽는다. 저장한 인용이 지금 글에 없으면(편집됨) 노드 키워드와 가장 많이 겹치는 문장으로
//!   다시 고르고, 숨김·삭제된 메시지는 뺀다. 근거가 이미 history 창 안에 있으면 중복이라 붙이지 않는다. API 호출은 없다.
//! - 예산: 인용 하나 ≤ 100토큰, 합계 ≤ 회상 예산의 40%.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sqlx::{Row, SqlitePool};

use crate::{
    models::settings::RecallQuoteMode,
    service::{memory::chunker, prompt::token::count_tokens},
};

use super::{recall::GraphRecallHit, repo, MemoryNode, MemoryType};

/// 저장·표시하는 인용 글자 상한
pub const MAX_QUOTE_CHARS: usize = 150;
/// 인용 하나의 토큰 상한
pub const MAX_QUOTE_TOKENS: usize = 100;
/// 인용 전체가 회상 예산에서 쓸 수 있는 비율
pub const QUOTE_BUDGET_RATIO: f64 = 0.4;
/// 너무 짧은 인용은 근거가 못 된다
const MIN_QUOTE_CHARS: usize = 4;

/// 비교용 정규화: 따옴표 모양 통일, 공백 하나로, 대소문자 무시
pub fn normalize(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '“' | '”' | '„' | '″' => '"',
            '‘' | '’' | '′' => '\'',
            '…' => '.',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// 모델이 낸 인용이 원문에 그대로 있으면 정리한 인용을 돌려준다 (앞뒤 따옴표는 뗀다)
pub fn verify_quote(quote: &str, content: &str) -> Option<String> {
    let q = quote.trim().trim_matches(|c: char| matches!(c, '"' | '\'' | '“' | '”' | '「' | '」')).trim();
    if q.chars().count() < MIN_QUOTE_CHARS {
        return None;
    }
    let q: String = q.chars().take(MAX_QUOTE_CHARS).collect();
    normalize(content).contains(&normalize(&q)).then_some(q)
}

/// 문장으로 나누기 (마침표·물음표·느낌표·줄바꿈)
fn sentences(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '?' | '!' | '。' | '\n') {
            let t = cur.trim().to_string();
            if !t.is_empty() {
                out.push(t);
            }
            cur.clear();
        }
    }
    let t = cur.trim().to_string();
    if !t.is_empty() {
        out.push(t);
    }
    out
}

fn terms(s: &str) -> HashSet<String> {
    normalize(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_string)
        .collect()
}

/// 휴리스틱 인용: 노드 키워드·내용의 낱말이 가장 많이 들어 있는 문장 (앞뒤 한 문장까지 붙여 상한 안에서). 겹치는 게 없으면 None.
/// 한국어 조사("바다로"·"주말엔") 때문에 낱말 일치가 아니라 문장 안에 들어 있는지로 센다
pub fn pick_sentence(content: &str, node_text: &str) -> Option<String> {
    let want = terms(node_text);
    if want.is_empty() {
        return None;
    }
    let ss = sentences(content);
    let (best, score) = ss
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let n = normalize(s);
            (i, want.iter().filter(|w| n.contains(w.as_str())).count())
        })
        .max_by_key(|&(i, n)| (n, std::cmp::Reverse(i)))?;
    if score == 0 {
        return None;
    }
    let mut out = ss[best].clone();
    for j in [best.wrapping_sub(1), best + 1] {
        if let Some(s) = ss.get(j) {
            let joined = if j < best { format!("{s} {out}") } else { format!("{out} {s}") };
            if joined.chars().count() <= MAX_QUOTE_CHARS {
                out = joined;
            }
        }
    }
    Some(out.chars().take(MAX_QUOTE_CHARS).collect())
}

/// 이 노드에 인용을 붙일까
pub fn wants_quote(mode: RecallQuoteMode, node_type: MemoryType, pinned: bool, locked: bool) -> bool {
    match mode {
        RecallQuoteMode::Off => false,
        RecallQuoteMode::All => true,
        RecallQuoteMode::Important => pinned || locked || matches!(node_type, MemoryType::Promise | MemoryType::Relationship | MemoryType::Preference),
    }
}

/// 추출 결과의 `quote`·`quoteMsgId`를 확인해 근거 행에 저장한다 (근거 메시지가 이번 배치에 있고 인용이 그 글에 실제로 있을 때만)
pub async fn store_from_item(db: &SqlitePool, node_id: &str, item: &Value, batch_content: &HashMap<&str, &str>) {
    let (Some(quote), Some(mid)) = (item.get("quote").and_then(Value::as_str), item.get("quoteMsgId").and_then(Value::as_str)) else {
        return;
    };
    let Some(content) = batch_content.get(mid) else { return };
    let Some(q) = verify_quote(quote, content) else { return };
    let _ = sqlx::query(
        "UPDATE memory_node_sources SET meta_json = json_set(COALESCE(NULLIF(meta_json, ''), '{}'), '$.quote', ?)
         WHERE node_id = ? AND source_kind = 'message' AND source_id = ?",
    )
    .bind(q)
    .bind(node_id)
    .bind(mid)
    .execute(db)
    .await;
}

/// 회상 블록에 인용을 붙인 결과
#[derive(Debug, Default)]
pub struct QuoteOutcome {
    pub block: String,
    pub hits: Vec<GraphRecallHit>,
    pub added_tokens: usize,
    pub quoted_message_ids: HashSet<String>,
}

struct Source {
    id: String,
    conversation_id: String,
    role: String,
    name: String,
    content: String,
    stored_quote: Option<String>,
}

fn meta_flag(meta: Option<&str>, key: &str) -> bool {
    meta.and_then(|m| serde_json::from_str::<Value>(m).ok())
        .and_then(|v| v.get(key).and_then(Value::as_bool))
        .unwrap_or(false)
}

/// 노드의 근거 메시지 (최근 것부터, 숨김·읽씹·지운 메시지 제외)
async fn sources_of(db: &SqlitePool, node_id: &str) -> Vec<Source> {
    let rows = sqlx::query(
        "SELECT m.id, m.conversation_id, m.role, COALESCE(m.name, '') AS name, m.content, m.meta, s.meta_json
         FROM memory_node_sources s JOIN messages m ON m.id = s.source_id
         WHERE s.node_id = ? AND s.source_kind = 'message' AND m.conversation_id=s.container_id
         AND s.container_id=(SELECT conversation_id FROM memory_nodes WHERE id=s.node_id)
         AND COALESCE(json_extract(CASE WHEN json_valid(m.meta) THEN m.meta END,'$.info.peek'),0)=0
         AND COALESCE(json_extract(CASE WHEN json_valid(m.meta) THEN m.meta END,'$.info.deliverAt'),0)<=CAST((julianday('now')-2440587.5)*86400000 AS INTEGER)
         ORDER BY s.source_seq DESC",
    )
    .bind(node_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .filter_map(|r| {
            let meta: Option<String> = r.try_get("meta").ok()?;
            if meta_flag(meta.as_deref(), "hidden") || meta_flag(meta.as_deref(), "seenOnly") {
                return None;
            }
            let sm: String = r.try_get("meta_json").unwrap_or_default();
            let stored_quote = serde_json::from_str::<Value>(&sm)
                .ok()
                .and_then(|v| v.get("quote").and_then(Value::as_str).map(str::to_string));
            Some(Source {
                id: r.try_get("id").ok()?,
                conversation_id: r.try_get("conversation_id").ok()?,
                role: r.try_get("role").ok()?,
                name: r.try_get("name").ok()?,
                content: r.try_get("content").ok()?,
                stored_quote,
            })
        })
        .collect()
}

/// 회상 블록의 노드 줄 아래에 근거 원문 인용을 붙인다 (재생성 때도 같은 함수 — 지금 글 기준).
/// `window`: 이번 history 창에 든 메시지 id (근거가 창 안이면 붙이지 않는다)
#[allow(clippy::too_many_arguments)]
pub async fn attach(
    db: &SqlitePool,
    block: &str,
    hits: Vec<GraphRecallHit>,
    window: &HashSet<String>,
    mode: RecallQuoteMode,
    recall_budget: usize,
    char_name: &str,
    user_name: &str,
) -> QuoteOutcome {
    let mut out = QuoteOutcome {
        block: block.to_string(),
        hits,
        ..Default::default()
    };
    if mode == RecallQuoteMode::Off || out.hits.is_empty() {
        return out;
    }
    let ids: Vec<String> = out.hits.iter().map(|h| h.node_id.clone()).collect();
    let nodes: HashMap<String, MemoryNode> = repo::filter_verified_active_nodes(db, &ids)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|n| (n.id.clone(), n))
        .collect();
    let cap = (recall_budget as f64 * QUOTE_BUDGET_RATIO) as usize;
    let mut used = 0usize;
    for hit in out.hits.iter_mut() {
        let Some(node) = nodes.get(&hit.node_id).filter(|n| wants_quote(mode, n.node_type, n.pinned, n.locked)) else {
            continue;
        };
        let srcs = sources_of(db, &node.id).await;
        // 근거가 이미 창 안에 원문으로 있으면 중복
        if srcs.is_empty() || srcs.iter().any(|s| window.contains(&s.id)) {
            continue;
        }
        let node_text = format!("{} {}", node.content, node.keywords.join(" "));
        let picked = srcs.iter().find_map(|s| {
            let clean = chunker::clean(&s.content);
            let q = s
                .stored_quote
                .as_deref()
                .and_then(|q| verify_quote(q, &clean))
                .or_else(|| pick_sentence(&clean, &node_text))?;
            Some((s, q))
        });
        let Some((src, quote)) = picked else { continue };
        let speaker = if !src.name.is_empty() {
            src.name.as_str()
        } else if src.role == "user" {
            user_name
        } else {
            char_name
        };
        let line = format!("  > {speaker}: \"{quote}\"\n");
        let t = count_tokens(&line);
        if t > MAX_QUOTE_TOKENS || used + t > cap {
            continue;
        }
        // 노드 줄 바로 아래에
        let Some(pos) = out.block.find(node.content.trim()) else { continue };
        let line_end = out.block[pos..].find('\n').map_or(out.block.len(), |e| pos + e + 1);
        if line_end == out.block.len() && !out.block.ends_with('\n') {
            out.block.push('\n');
        }
        let insert_at = line_end.min(out.block.len());
        out.block.insert_str(insert_at, &line);
        used += t;
        hit.quote = Some(quote);
        hit.quote_message_id = Some(src.id.clone());
        hit.quote_conversation_id = Some(src.conversation_id.clone());
        out.quoted_message_ids.insert(src.id.clone());
    }
    out.added_tokens = used;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_rejects_invented_and_accepts_normalized() {
        let content = "리아는 웃었다.  “이번 주말엔 꼭 바다 가자.  약속이야.”";
        assert_eq!(
            verify_quote("\"이번 주말엔 꼭 바다 가자. 약속이야.\"", content).as_deref(),
            Some("이번 주말엔 꼭 바다 가자. 약속이야.")
        );
        assert!(verify_quote("다음 주에 산에 가자", content).is_none());
        assert!(verify_quote("가자", content).is_none(), "너무 짧음");
        assert_eq!(verify_quote("I LOVE jazz", "Honestly, i love   jazz!").as_deref(), Some("I LOVE jazz"));
    }

    #[test]
    fn heuristic_picks_overlapping_sentence_with_neighbors() {
        let content = "Good morning. I really love jazz music. Anyway, see you.";
        let q = pick_sentence(content, "likes jazz music").unwrap();
        assert!(q.contains("love jazz music"));
        assert!(pick_sentence("Hello there.", "jazz").is_none());
    }

    #[test]
    fn important_mode_filters_types() {
        use MemoryType::*;
        assert!(wants_quote(RecallQuoteMode::Important, Promise, false, false));
        assert!(wants_quote(RecallQuoteMode::Important, Relationship, false, false));
        assert!(!wants_quote(RecallQuoteMode::Important, Fact, false, false));
        assert!(wants_quote(RecallQuoteMode::Important, Fact, false, true));
        assert!(!wants_quote(RecallQuoteMode::Off, Promise, true, true));
        assert!(wants_quote(RecallQuoteMode::All, Event, false, false));
    }
}
