//! `phone.sns` 사용자 개입 필터 + 배치 요약 추출기 (5-P-6, ADR-042).
//!
//! - **AI 생성물 자기강화 루프 차단**: AI가 만든 캐릭터/곁다리(`extra`) 피드 원문은 추출 대상에서 완전 제외한다.
//! - **사용자 개입 이벤트만 선별**:
//!   1. 사용자(`author_kind = 'persona'`)가 직접 작성한 게시물
//!   2. 사용자가 댓글(`author_kind = 'persona'`)을 남긴 게시물 + 해당 타래의 캐릭터 답글
//! - **규칙 기반 잡담/감탄사 1차 필터**: 단순 감탄사("ㅋㅋ", "좋아", "대박" 등)나 짧은 반응(< 8자)은
//!   LLM 호출 전에 즉시 걸러낸다.
//! - 배치당 최대 `MAX_SNS_BATCH_NODES`(2개)의 요약 노드만 `origin_scope = 'phone.sns'`, `promotion = 'local'`로 생성한다
//!   (SNS 활동 로그가 자동으로 `shared`에 섞이지 않음).

use std::collections::HashSet;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::error::Result;

use super::{
    normalized_content_hash,
    repo::{self, CreateNodeInput},
    ConfidenceLevel, MemoryFrame, MemoryScope, MemoryType, NodeOrigin, SourceRef,
};

/// SNS 배치 1회당 최대 생성 요약 노드 수 (활동 로그 폭주 방지)
pub const MAX_SNS_BATCH_NODES: usize = 2;

/// 규칙 필터 최소 유효 글자 수 (공백·문장부호·이모지 제외)
const MIN_SUBSTANTIVE_CHARS: usize = 8;

/// 단순 반응/추임새 패턴 (이것만 있으면 기억할 사실이 없으므로 추출 생략)
const TRIVIAL_REACTIONS: &[&str] = &[
    "ㅋㅋ",
    "ㅋㅋㅋ",
    "ㅎㅎ",
    "ㅎㅎㅎ",
    "ㅠㅠ",
    "ㅜㅜ",
    "좋아",
    "좋아요",
    "최고",
    "대박",
    "귀여워",
    "귀엽다",
    "예쁘다",
    "멋지다",
    "오오",
    "와아",
    "응응",
    "고마워",
    "감사",
    "화이팅",
    "파이팅",
    "잘자",
    "굿",
    "nice",
    "lol",
    "haha",
    "cute",
    "thanks",
    "wow",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnsCandidateEvent {
    pub post_id: String,
    pub comment_id: Option<String>,
    pub created_at: i64,
    pub is_user_post: bool,
    pub summary_text: String,
    pub source_ref: SourceRef,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsExtractReport {
    pub scanned_posts: u32,
    pub blocked_ai_only_posts: u32,
    pub filtered_trivial: u32,
    pub created: u32,
    pub skipped_tombstoned: u32,
    pub cursor_ts: i64,
}

/// 단순 감탄사·짧은 추임새 여부 판정 (LLM 호출 전 규칙 필터)
pub fn is_trivial_sns_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let cleaned: String = trimmed.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    if cleaned.chars().count() < MIN_SUBSTANTIVE_CHARS {
        // 8자 미만이면 거의 모두 짧은 감탄사·반응이지만, 단정적 정보(숫자+단어 등)가 없으면 제거
        let has_digit = cleaned.chars().any(|c| c.is_ascii_digit());
        if !has_digit || cleaned.chars().count() < 5 {
            return true;
        }
    }
    TRIVIAL_REACTIONS.iter().any(|r| cleaned == *r)
}

/// `character_id`·`persona_id`에 대해 커서(`last_extracted_seq` = 마지막 처리 `created_at` ms) 이후의
/// 사용자 개입 SNS 이벤트만 선별한다. AI 전용 게시물은 `blocked_ai_only_posts`로 카운트하고 절대 포함하지 않는다.
pub async fn select_user_engaged_sns_events(db: &SqlitePool, character_id: &str, persona_id: &str) -> Result<(Vec<SnsCandidateEvent>, u32, u32, u32, i64)> {
    let owner_key = format!("{character_id}:{persona_id}");
    let cursor_ts = repo::get_cursor(db, MemoryScope::PhoneSns, &owner_key)
        .await?
        .map_or(0, |c| c.last_extracted_seq);

    // 이 캐릭터 또는 페르소나가 관여된 게시물(커서 이후 작성되었거나 커서 이후 댓글이 달린 게시물)
    let posts = sqlx::query(
        "SELECT id, owner_kind, owner_id, author_kind, author_id, author_name, caption, location, created_at
         FROM sns_posts
         WHERE (
           (owner_kind = 'character' AND owner_id = ?1)
           OR (owner_kind = 'persona' AND owner_id = ?2)
           OR (author_kind = 'character' AND author_id = ?1)
           OR (author_kind = 'persona' AND author_id = ?2)
         )
         ORDER BY created_at ASC, id ASC",
    )
    .bind(character_id)
    .bind(persona_id)
    .fetch_all(db)
    .await?;

    let mut scanned = 0u32;
    let mut blocked_ai_only = 0u32;
    let mut filtered_trivial = 0u32;
    let mut max_ts = cursor_ts;
    let mut events = Vec::new();

    for p in posts {
        let post_id: String = p.try_get("id")?;
        let author_kind: String = p.try_get("author_kind")?;
        let author_id: Option<String> = p.try_get("author_id")?;
        let author_name: String = p.try_get("author_name")?;
        let caption: String = p.try_get("caption")?;
        let location: String = p.try_get("location")?;
        let post_created: i64 = p.try_get("created_at")?;

        // 이 게시물의 댓글 로드
        let comments = sqlx::query(
            "SELECT id, author_kind, author_id, author_name, text, created_at
             FROM sns_comments
             WHERE post_id = ?
             ORDER BY created_at ASC, id ASC",
        )
        .bind(&post_id)
        .fetch_all(db)
        .await?;

        let is_user_post = author_kind == "persona" && author_id.as_deref() == Some(persona_id);
        let user_comments: Vec<(String, String, i64)> = comments
            .iter()
            .filter_map(|c| {
                let ak: String = c.try_get("author_kind").ok()?;
                let aid: Option<String> = c.try_get("author_id").ok()?;
                if ak == "persona" && aid.as_deref() == Some(persona_id) {
                    Some((
                        c.try_get::<String, _>("id").ok()?,
                        c.try_get::<String, _>("text").ok()?,
                        c.try_get::<i64, _>("created_at").ok()?,
                    ))
                } else {
                    None
                }
            })
            .collect();

        let latest_activity = user_comments.iter().map(|c| c.2).max().unwrap_or(post_created).max(post_created);
        if latest_activity <= cursor_ts {
            continue;
        }
        scanned += 1;
        max_ts = max_ts.max(latest_activity);

        // AI 생성물 자기강화 루프 차단: 사용자 게시물도 아니고 사용자 댓글도 없으면 즉시 제외!
        if !is_user_post && user_comments.is_empty() {
            blocked_ai_only += 1;
            continue;
        }

        // 1) 사용자 게시물 자체
        if is_user_post && post_created > cursor_ts {
            if is_trivial_sns_text(&caption) {
                filtered_trivial += 1;
            } else {
                let loc_suffix = if location.trim().is_empty() {
                    String::new()
                } else {
                    format!(" ({})", location.trim())
                };
                let summary = format!("SNS에서 {author_name}이(가) 올린 글{loc_suffix}: {}", caption.trim());
                events.push(SnsCandidateEvent {
                    post_id: post_id.clone(),
                    comment_id: None,
                    created_at: post_created,
                    is_user_post: true,
                    summary_text: summary.chars().take(280).collect(),
                    source_ref: SourceRef::SnsPost {
                        id: post_id.clone(),
                        content_hash: normalized_content_hash(&caption),
                    },
                });
            }
        }

        // 2) 사용자 댓글 + 캐릭터 답글 타래
        for (cid, ctext, cts) in user_comments {
            if cts <= cursor_ts {
                continue;
            }
            if is_trivial_sns_text(&ctext) {
                filtered_trivial += 1;
                continue;
            }
            // 같은 게시물에 달린 캐릭터 답글이 있으면 맥락으로 함께 요약
            let char_reply: Option<String> = comments.iter().find_map(|c| {
                let ak: String = c.try_get("author_kind").ok()?;
                let aid: Option<String> = c.try_get("author_id").ok()?;
                let rts: i64 = c.try_get("created_at").ok()?;
                if ak == "character" && aid.as_deref() == Some(character_id) && rts >= cts {
                    c.try_get::<String, _>("text").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
                } else {
                    None
                }
            });
            let summary = match char_reply {
                Some(reply) => format!("SNS 댓글 대화 — 사용자: {} / 캐릭터 답글: {}", ctext.trim(), reply),
                None => format!("SNS에서 {author_name}의 글에 남긴 댓글: {}", ctext.trim()),
            };
            events.push(SnsCandidateEvent {
                post_id: post_id.clone(),
                comment_id: Some(cid.clone()),
                created_at: cts,
                is_user_post: false,
                summary_text: summary.chars().take(280).collect(),
                source_ref: SourceRef::SnsComment {
                    post_id: post_id.clone(),
                    id: cid,
                    content_hash: normalized_content_hash(&ctext),
                },
            });
        }
    }

    Ok((events, scanned, blocked_ai_only, filtered_trivial, max_ts))
}

/// SNS 배치 요약 추출 실행 (0원 규칙 기반 요약 + Tombstone 출처 차단 + 배치당 최대 2노드, `promotion = 'local'` 고정).
pub async fn extract_sns_batch(db: &SqlitePool, character_id: &str, persona_id: &str) -> Result<SnsExtractReport> {
    let (events, scanned_posts, blocked_ai_only_posts, filtered_trivial, max_ts) = select_user_engaged_sns_events(db, character_id, persona_id).await?;

    let owner_key = format!("{character_id}:{persona_id}");
    if events.is_empty() {
        if max_ts > 0 {
            let _ = repo::advance_cursor(db, MemoryScope::PhoneSns, &owner_key, max_ts, None).await?;
        }
        return Ok(SnsExtractReport {
            scanned_posts,
            blocked_ai_only_posts,
            filtered_trivial,
            created: 0,
            skipped_tombstoned: 0,
            cursor_ts: max_ts,
        });
    }

    // 기존 사용자 삭제 tombstone 출처 해시/ID 집합 로드 (동일 SNS 출처 재추출 차단)
    let tomb_rows = sqlx::query(
        "SELECT ts.source_kind, ts.source_id, t.content_hash
         FROM memory_tombstones t
         LEFT JOIN memory_tombstone_sources ts ON ts.tombstone_id = t.id
         WHERE t.character_id = ?1 AND t.persona_id = ?2 AND t.active = 1 AND t.reason = 'user_delete'",
    )
    .bind(character_id)
    .bind(persona_id)
    .fetch_all(db)
    .await?;

    let mut blocked_src_ids: HashSet<String> = HashSet::new();
    let mut blocked_hashes: HashSet<String> = HashSet::new();
    for r in tomb_rows {
        if let Ok(Some(sid)) = r.try_get::<Option<String>, _>("source_id") {
            if !sid.is_empty() {
                blocked_src_ids.insert(sid);
            }
        }
        if let Ok(ch) = r.try_get::<String, _>("content_hash") {
            blocked_hashes.insert(ch);
        }
    }

    // 배치당 최대 MAX_SNS_BATCH_NODES(2개)로 압축(최근 이벤트 우선, 2개 초과 시 마지막 슬롯에 묶어 요약)
    let mut created = 0u32;
    let mut skipped_tombstoned = 0u32;
    let now = Utc::now().timestamp_millis();

    let mut eligible: Vec<SnsCandidateEvent> = Vec::new();
    for ev in events {
        let src_id = ev.comment_id.as_deref().unwrap_or(&ev.post_id);
        let h = normalized_content_hash(&ev.summary_text);
        if blocked_src_ids.contains(src_id) || blocked_hashes.contains(&h) {
            skipped_tombstoned += 1;
            continue;
        }
        eligible.push(ev);
    }

    let groups: Vec<Vec<SnsCandidateEvent>> = if eligible.len() <= MAX_SNS_BATCH_NODES {
        eligible.into_iter().map(|e| vec![e]).collect()
    } else {
        let mut iter = eligible.into_iter();
        let first = vec![iter.next().unwrap()];
        let rest: Vec<SnsCandidateEvent> = iter.collect();
        vec![first, rest]
    };

    for group in groups {
        if group.is_empty() {
            continue;
        }
        let content: String = if group.len() == 1 {
            group[0].summary_text.clone()
        } else {
            let joined = group.iter().map(|g| g.summary_text.as_str()).collect::<Vec<_>>().join(" / ");
            format!("SNS 활동 요약: {joined}").chars().take(290).collect()
        };
        let source_refs: Vec<SourceRef> = group.into_iter().map(|g| g.source_ref).collect();
        let input = CreateNodeInput {
            character_id: character_id.to_string(),
            persona_id: persona_id.to_string(),
            conversation_id: None,
            game_session_id: None,
            origin_scope: MemoryScope::PhoneSns,
            frame: MemoryFrame::Story,
            dedupe_key: None,
            node_type: MemoryType::Summary,
            content,
            keywords: vec!["SNS".into()],
            source_refs,
            created_source_seq: None,
            importance: 0.5,
            confidence_level: ConfidenceLevel::Explicit,
            valid_from_real: Some(now),
            valid_from_story: None,
            expires_at_real: None,
            decay: 0.05,
            pinned: false,
            locked: false,
            origin: NodeOrigin::Auto,
        };
        // SNS 노드는 promotion = 'local'로만 생성되며 자동 shared 승격 대상이 아니다!
        let _ = repo::create_node(db, input).await?;
        created += 1;
    }

    if max_ts > 0 {
        let _ = repo::advance_cursor(db, MemoryScope::PhoneSns, &owner_key, max_ts, None).await?;
    }

    Ok(SnsExtractReport {
        scanned_posts,
        blocked_ai_only_posts,
        filtered_trivial,
        created,
        skipped_tombstoned,
        cursor_ts: max_ts,
    })
}
