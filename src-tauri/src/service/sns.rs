//! 폰 SNS 앱 (5-M-2, ADR-040): 피드 새로고침.
//!
//! - 올리는 사람: 폰 주인의 연락처 캐릭터(계정) + AI가 만든 곁다리 계정.
//! - 대화 기록은 넣지 않는다 (폰 개편 3단계): 계정 목록·지금 하는 일·로어북·앱 규칙만으로 만든다.
//!   전역 폰의 SNS는 전역 폰 기억(`phone.sns`)으로만 이어진다.
//! - AI 호출은 커맨드가 TaskManager 작업 안에서 한 번 부른다. 여기는 프롬프트 만들기·읽기·저장만.
use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::{
    db::{
        conversation::{get_all_conv_worldinfo_book_with_entries, get_character, get_persona},
        phone::{self, Who},
        sns,
    },
    error::{AppError, Result},
    models::{
        ai_service::{ChatContext, GenerationType, PromptMessage, PromptRequest},
        conversation::WorldInfoEntry,
        sns::{SnsCommentInput, SnsPost, SnsPostInput},
    },
    service::app_prompts,
};

/// 새로고침 한 번의 게시물 수 (설정, ADR-040 ②)
pub const MIN_COUNT: u32 = 5;
pub const MAX_COUNT: u32 = 15;
/// 캐릭터 설명 글자 수
const DESC_CHARS: usize = 400;
/// AI가 쓴 "몇 분 전"의 상한 (일주일)
const MAX_MINUTES_AGO: i64 = 7 * 24 * 60;
/// 기본 SNS 프리셋 (migration 126). 응답 몫·컨텍스트 크기·온도는 프리셋이 정한다 (5-M-11)
pub const DEFAULT_PRESET: &str = "sns";
/// 읽지 못한 응답을 로그에 남길 때의 글자 수
const RAW_CHARS: usize = 600;

/// 읽기 실패에 받은 글 앞부분과 잘림 여부를 붙인다 (설정 > 로그에서 볼 수 있게)
pub fn explain(e: AppError, text: &str, cut: bool) -> AppError {
    let head: String = text.chars().take(RAW_CHARS).collect();
    let msg = if cut {
        "SNS 응답이 한도에서 잘려 읽지 못함 — 게시물 수를 줄이거나 다시 시도".to_string()
    } else {
        e.to_response().message
    };
    AppError::validation(msg, Some(serde_json::json!({ "response": head, "truncated": cut })))
}

/// JSON 시작 이후의 글 (코드 펜스·앞말 무시)
fn json_tail(text: &str) -> Option<&str> {
    let t = text.trim();
    t.find('{').map(|i| &t[i..])
}

/// `"posts": [` 뒤의 게시물 객체를 끝까지 온 것만 하나씩 읽는다 (응답이 중간에 잘려도 앞의 게시물은 살림)
fn salvage_posts(text: &str) -> Vec<RawPost> {
    let Some(key) = text.find("\"posts\"") else { return vec![] };
    let Some(open) = text[key..].find('[') else { return vec![] };
    let mut pos = key + open + 1;
    let mut out = vec![];
    loop {
        let rest = &text[pos..];
        let skip = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',').len();
        pos += skip;
        if !text[pos..].starts_with('{') {
            break;
        }
        let mut it = serde_json::Deserializer::from_str(&text[pos..]).into_iter::<RawPost>();
        match it.next() {
            Some(Ok(p)) => {
                pos += it.byte_offset();
                out.push(p);
            }
            _ => break,
        }
    }
    out
}

/// 올릴 수 있는 계정 (폰 주인의 연락처 캐릭터, 대화방 폰이면 출연진도)
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    /// "character" | "cast" (게시물·댓글의 author_kind가 된다)
    pub kind: String,
    pub id: String,
    pub name: String,
    pub description: String,
}

/// 폰 주인 이름 (페르소나·캐릭터)
pub async fn owner_name(db: &SqlitePool, owner_kind: &str, owner_id: &str) -> Result<String> {
    Ok(match owner_kind {
        "character" => get_character(db, owner_id).await?.name,
        _ => get_persona(db, owner_id).await?.name,
    })
}

/// 폰 주인의 연락처 캐릭터 (연락처 순서)
pub async fn accounts(db: &SqlitePool, owner_kind: &str, owner_id: &str) -> Result<Vec<Account>> {
    let contacts = phone::list_contacts(
        db,
        Who {
            kind: owner_kind,
            id: owner_id,
        },
    )
    .await?;
    let mut out = vec![];
    for c in contacts.into_iter().filter(|c| c.contact_kind == "character") {
        if let Ok(ch) = get_character(db, &c.contact_id).await {
            out.push(Account {
                kind: "character".into(),
                id: ch.id,
                name: ch.name,
                description: ch.description.chars().take(DESC_CHARS).collect(),
            });
        }
    }
    Ok(out)
}

/// 대화방 폰 피드의 주인: 그 대화방의 페르소나
pub async fn room_owner(db: &SqlitePool, host: &str) -> Result<String> {
    let conv = crate::db::conversation::get_conversation(db, host)
        .await
        .map_err(|_| AppError::not_found("대화방을 찾을 수 없습니다"))?;
    Ok(crate::db::conversation::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await)
}

/// 대화방 폰의 계정: 대화방 캐릭터 + 더한 캐릭터 + 출연진 (폰 탭의 연락처 순서)
pub async fn room_accounts(db: &SqlitePool, host: &str) -> Result<Vec<Account>> {
    let conv = crate::db::conversation::get_conversation(db, host)
        .await
        .map_err(|_| AppError::not_found("대화방을 찾을 수 없습니다"))?;
    let mut ids = vec![conv.character_id.clone()];
    for c in phone::list_chat_contacts(db, host).await? {
        if !ids.contains(&c.character_id) {
            ids.push(c.character_id);
        }
    }
    let mut out = vec![];
    for id in ids {
        if let Ok(ch) = get_character(db, &id).await {
            out.push(Account {
                kind: "character".into(),
                id: ch.id,
                name: ch.name,
                description: ch.description.chars().take(DESC_CHARS).collect(),
            });
        }
    }
    // 출연진 (M46): 캐릭터 출연진(여기서 끈 것 빼고) + 대화방 출연진
    for c in crate::service::chat::cast::phone_cast(db, host, &conv.character_id).await? {
        out.push(Account {
            kind: "cast".into(),
            id: c.id,
            name: c.name,
            description: c.description.chars().take(DESC_CHARS).collect(),
        });
    }
    Ok(out)
}

/// 피드의 계정: 대화방 폰이면 대화방 연락처, 아니면 폰 주인의 연락처
pub async fn feed_accounts(db: &SqlitePool, owner_kind: &str, owner_id: &str, host: Option<&str>) -> Result<Vec<Account>> {
    match host {
        Some(h) => room_accounts(db, h).await,
        None => accounts(db, owner_kind, owner_id).await,
    }
}

/// 피드의 로어북: 대화방 폰이면 대화방에 건 것 + 캐릭터 계정의 것, 아니면 [world_info]
pub async fn feed_world_info(db: &SqlitePool, owner_kind: &str, owner_id: &str, accounts: &[Account], host: Option<&str>) -> Result<Vec<WorldInfoEntry>> {
    let ids: Vec<String> = accounts.iter().filter(|a| a.kind == "character").map(|a| a.id.clone()).collect();
    // 대화방 폰은 출연진 설명을 계정으로 나온 출연진에서만 넣는다 (대화방에서 끈 것·같은 이름은 계정 목록이 이미 거름, M47-2)
    let mut out = world_info(db, owner_kind, owner_id, &ids, host.is_none()).await?;
    if let Some(h) = host {
        let conv = crate::db::conversation::get_conversation(db, h).await?;
        let mut seen: std::collections::HashSet<String> = out.iter().map(|e| e.id.clone()).collect();
        for e in get_all_conv_worldinfo_book_with_entries(db, h, &conv.character_id, owner_id).await? {
            if seen.insert(e.id.clone()) {
                out.push(e);
            }
        }
        // 계정으로 나온 출연진 (M46): 글을 쓰는 사람이므로 상시로
        let mut members = vec![];
        for a in accounts.iter().filter(|a| a.kind == "cast") {
            if let Ok(m) = crate::db::cast::get_cast_member(db, &a.id).await {
                members.push(m);
            }
        }
        for e in crate::service::chat::cast::cast_world_info(&members) {
            if seen.insert(e.id.clone()) {
                out.push(WorldInfoEntry { constant: true, ..e });
            }
        }
    }
    Ok(out)
}

/// SNS 프롬프트 조각 (5-M-11): 프리셋 블록의 `{{sns_rules}}`·`{{sns_accounts}}` 자리와 사용자 메시지(대화 기록 자리, 월드인포 키워드도 여기서 찾음)
#[derive(Debug, Clone, PartialEq)]
pub struct SnsParts {
    pub rules: String,
    pub accounts: String,
    pub message: String,
    /// 게시물에 첨부된 이미지 파일 경로 (사용자 등록 사진·그린 사진 → 멀티모달 AI 입력)
    pub images: Vec<String>,
}

fn accounts_text(accounts: &[Account], now: &HashMap<String, String>) -> String {
    accounts
        .iter()
        .map(|a| {
            let mut l = format!("- {}", a.name);
            if let Some(n) = now.get(&a.id).filter(|n| !n.trim().is_empty()) {
                l.push_str(&format!(" (now: {n})"));
            }
            if !a.description.trim().is_empty() {
                l.push_str(&format!(": {}", a.description.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
            l
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 새로고침 조각. `now`: 계정 id → 지금 하는 일(스케줄이 켜졌을 때만 채움)
pub fn feed_parts(app: &str, owner: &str, count: u32, accounts: &[Account], now: &HashMap<String, String>) -> SnsParts {
    let message = match app {
        "threadic" => "Write the threads now.",
        _ => "Write the feed now.",
    }
    .to_string();
    let clamped = count.clamp(MIN_COUNT, MAX_COUNT);
    let rules = match app {
        "x" => app_prompts::sns_x(owner, clamped),
        "threadic" => app_prompts::sns_threadic(owner, clamped),
        _ => app_prompts::sns_instagram(owner, clamped),
    };
    SnsParts {
        rules,
        accounts: accounts_text(accounts, now),
        message,
        images: vec![],
    }
}

/// 넣을 로어북 항목 (ADR-040 추가 5-M-11): 계정마다 그 캐릭터의 로어북 + 폰 주인(페르소나·캐릭터)의 로어북.
/// 대화에 붙인 로어북은 넣지 않는다 (폰 개편 3단계: SNS는 대화와 이어지지 않음).
/// 켜는 것은 대화와 같은 규칙(상시 항목 + 사용자 메시지·기록에서 키워드)으로 조립기가 한다.
/// 그 캐릭터들의 켜진 출연진(M46) 설명은 키워드가 없어도 모두 넣는다 (SNS는 등장인물 정보가 늘 필요) — 상시 항목처럼, 예산 규칙은 그대로
/// `with_cast`: 캐릭터 출연진 설명도 넣을지 (전역 폰. 대화방 폰은 `feed_world_info`가 계정 출연진만 넣음)
pub async fn world_info(db: &SqlitePool, owner_kind: &str, owner_id: &str, character_ids: &[String], with_cast: bool) -> Result<Vec<WorldInfoEntry>> {
    let persona = if owner_kind == "persona" { owner_id } else { "" };
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    let mut add = |entries: Vec<WorldInfoEntry>| {
        for e in entries {
            if seen.insert(e.id.clone()) {
                out.push(e);
            }
        }
    };
    let mut owners: Vec<&str> = vec![];
    if owner_kind == "character" {
        add(get_all_conv_worldinfo_book_with_entries(db, "", owner_id, "").await?);
        owners.push(owner_id);
    }
    for cid in character_ids {
        add(get_all_conv_worldinfo_book_with_entries(db, "", cid, persona).await?);
        owners.push(cid);
    }
    for cid in owners.into_iter().filter(|_| with_cast) {
        let members: Vec<_> = crate::db::cast::list_character_cast(db, cid)
            .await?
            .into_iter()
            .filter(|m| m.enabled != 0)
            .collect();
        add(crate::service::chat::cast::cast_world_info(&members)
            .into_iter()
            .map(|e| WorldInfoEntry { constant: true, ..e })
            .collect());
    }
    Ok(out)
}

/// 프리셋으로 조립 (5-M-11): 응답 몫·컨텍스트 크기·온도·월드인포 비율은 프리셋 값. 프리셋이 없으면 오류
pub async fn assemble(db: &SqlitePool, preset_id: &str, owner: &str, parts: SnsParts, world_info: Vec<WorldInfoEntry>) -> Result<PromptMessage> {
    use crate::service::prompt::prompt_manager::{PromptManager, DEFAULT_CONTEXT_LIMIT, DEFAULT_WORLD_INFO_RATIO};
    let preset = PromptManager::load_preset(db, Some(preset_id))
        .await?
        .ok_or_else(|| AppError::validation("SNS 프리셋이 없음 — 폰 화면 오른쪽 패널의 컨텍스트 탭에서 고르세요", None))?;
    let mut util_prompts = std::collections::BTreeMap::new();
    util_prompts.insert("sns_rules".to_string(), parts.rules);
    util_prompts.insert("sns_accounts".to_string(), parts.accounts);
    let context = ChatContext {
        char_name: Some(owner.to_string()),
        user_name: Some(owner.to_string()),
        user_images: parts.images,
        world_info,
        util_prompts,
        extra_data: serde_json::json!({}),
        ..Default::default()
    };
    let mut prompt = PromptManager.build(
        PromptRequest {
            context,
            user_message: parts.message,
            preset_id: Some(preset_id.to_string()),
            context_limit: DEFAULT_CONTEXT_LIMIT,
            world_info_ratio: DEFAULT_WORLD_INFO_RATIO,
            generation_type: GenerationType::Normal,
        },
        Some(&preset),
    )?;
    prompt.chat_options.stream = false;
    Ok(prompt)
}

#[derive(Debug, Deserialize)]
struct RawComment {
    #[serde(default)]
    author: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuoted {
    #[serde(default)]
    author: String,
    #[serde(default)]
    handle: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPost {
    #[serde(default)]
    author: String,
    #[serde(default)]
    handle: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    board: String,
    #[serde(default)]
    caption: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    image: String,
    #[serde(default)]
    likes: Option<Value>,
    #[serde(default)]
    reposts: Option<Value>,
    #[serde(default)]
    views: Option<Value>,
    #[serde(default)]
    verified: Option<bool>,
    #[serde(default)]
    quoted: Option<RawQuoted>,
    #[serde(default)]
    minutes_ago: Option<Value>,
    #[serde(default)]
    comments: Vec<RawComment>,
}

fn as_i64(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// 이름에서 핸들 (영문·숫자·._ 만, 없으면 이름 그대로 줄여서)
pub fn handle_of(name: &str) -> String {
    let ascii: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' })
        .collect();
    let ascii = ascii.split('_').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("_");
    if ascii.is_empty() {
        name.split_whitespace().collect::<Vec<_>>().join("_").chars().take(16).collect()
    } else {
        ascii
    }
}

/// AI 글에서 게시물 입력들. 계정 이름과 맞으면 그 캐릭터, 아니면 곁다리 계정. 폰 주인 이름으로 쓴 것은 버린다
pub fn parse_posts(
    text: &str,
    app: &str,
    owner_kind: &str,
    owner_id: &str,
    owner: &str,
    accounts: &[Account],
    now_ms: i64,
) -> Result<Vec<(SnsPostInput, Vec<SnsCommentInput>)>> {
    let Some(tail) = json_tail(text) else {
        return Err(AppError::validation("SNS 응답에 JSON이 없음 (지시대로 쓰지 않음)", None));
    };
    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        posts: Vec<RawPost>,
    }
    // 한 덩어리로 읽고(뒤에 붙은 말은 무시), 안 되면 끝까지 온 게시물만 건진다
    let whole = serde_json::Deserializer::from_str(tail)
        .into_iter::<Root>()
        .next()
        .and_then(|r| r.ok())
        .map(|r| r.posts);
    let posts = match whole {
        Some(p) if !p.is_empty() => p,
        _ => salvage_posts(tail),
    };
    let root = Root { posts };
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let who = |name: &str| -> (String, Option<String>) {
        match accounts.iter().find(|a| same(&a.name, name)) {
            Some(a) => (a.kind.clone(), Some(a.id.clone())),
            None => ("extra".into(), None),
        }
    };
    let mut out = vec![];
    for p in root.posts {
        let raw_author = p.author.trim();
        let author = if raw_author.is_empty() && app == "threadic" {
            "이름없음"
        } else {
            raw_author
        };
        if author.is_empty() || same(author, owner) || (p.caption.trim().is_empty() && p.image.trim().is_empty() && p.title.trim().is_empty()) {
            continue;
        }
        let (author_kind, author_id) = who(author);
        let name = accounts
            .iter()
            .find(|a| same(&a.name, author))
            .map(|a| a.name.clone())
            .unwrap_or_else(|| author.to_string());
        let ago = as_i64(p.minutes_ago.as_ref()).unwrap_or(0).clamp(0, MAX_MINUTES_AGO);
        let created = now_ms - ago * 60_000;
        let handle = Some(p.handle.trim().trim_start_matches('@').to_string())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| handle_of(&name));
        let likes = as_i64(p.likes.as_ref()).unwrap_or(0).max(0);
        let meta = match app {
            "x" => {
                let mut map = serde_json::Map::new();
                let reposts = as_i64(p.reposts.as_ref()).unwrap_or(0).max(0);
                let views = as_i64(p.views.as_ref())
                    .map(|v| v.max(0))
                    .unwrap_or_else(|| (likes * 18 + reposts * 45 + 120).max(likes));
                map.insert("reposts".into(), Value::from(reposts));
                map.insert("reposted".into(), Value::from(false));
                map.insert("views".into(), Value::from(views));
                map.insert("bookmarked".into(), Value::from(false));
                if p.verified.unwrap_or(false) {
                    map.insert("verified".into(), Value::from(true));
                }
                if let Some(q) = p.quoted.filter(|q| !q.text.trim().is_empty()) {
                    let q_author = q.author.trim();
                    let q_handle = q.handle.trim().trim_start_matches('@');
                    map.insert(
                        "quoted".into(),
                        serde_json::json!({
                            "author": q_author,
                            "handle": if q_handle.is_empty() { handle_of(q_author) } else { q_handle.to_string() },
                            "text": q.text.trim(),
                        }),
                    );
                }
                Some(Value::Object(map))
            }
            "threadic" => {
                let raw_title = p.title.trim();
                let title = if raw_title.is_empty() {
                    p.caption.trim().lines().next().unwrap_or("").chars().take(48).collect::<String>()
                } else {
                    raw_title.to_string()
                };
                let board = p.board.trim();
                let board = if board.is_empty() { "잡담" } else { board };
                Some(serde_json::json!({
                    "title": title,
                    "board": board,
                    "anonymous": author_kind == "extra",
                }))
            }
            _ => None,
        };
        let caption = if p.caption.trim().is_empty() && app == "threadic" {
            p.title.trim().to_string()
        } else {
            p.caption.trim().to_string()
        };
        let post = SnsPostInput {
            id: None,
            app: app.into(),
            owner_kind: owner_kind.into(),
            owner_id: owner_id.into(),
            author_kind,
            author_id,
            author_name: name,
            handle,
            caption,
            image_prompt: p.image.trim().to_string(),
            image_path: None,
            location: p.location.trim().to_string(),
            likes,
            liked: false,
            meta,
            created_at: Some(created),
            host_conversation_id: None,
        };
        let comments = p
            .comments
            .into_iter()
            .filter_map(|c| {
                let text = c.text.trim();
                if text.is_empty() {
                    return None;
                }
                let raw_a = c.author.trim();
                let a = if raw_a.is_empty() && app == "threadic" { "이름없음" } else { raw_a };
                if a.is_empty() || same(a, owner) {
                    return None;
                }
                Some((a.to_string(), text.to_string()))
            })
            .enumerate()
            .map(|(i, (a, text))| {
                let (author_kind, author_id) = who(&a);
                SnsCommentInput {
                    id: None,
                    post_id: String::new(),
                    author_kind,
                    author_id,
                    author_name: a,
                    text,
                    // 게시물 뒤, 순서대로
                    created_at: Some(created + (i as i64 + 1) * 60_000),
                }
            })
            .collect();
        out.push((post, comments));
    }
    if out.is_empty() {
        return Err(AppError::validation("SNS 응답에 쓸 수 있는 게시물이 없음", None));
    }
    Ok(out)
}

/// 읽은 게시물·댓글을 저장하고 저장된 게시물을 돌려준다 (새것부터)
pub async fn save_posts(db: &SqlitePool, items: Vec<(SnsPostInput, Vec<SnsCommentInput>)>) -> Result<Vec<SnsPost>> {
    let mut saved = vec![];
    for (post, comments) in items {
        let id = sns::upsert_sns_posts(db, &post).await?;
        for mut c in comments {
            c.post_id = id.clone();
            sns::upsert_sns_comments(db, &c).await?;
        }
        saved.push(sns::get_sns_post(db, &id).await?);
    }
    saved.sort_by_key(|p| std::cmp::Reverse(p.created_at));
    Ok(saved)
}

fn post_images(post: &SnsPost) -> Vec<String> {
    post.image_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| vec![p.to_string()])
        .unwrap_or_default()
}

fn thread_title(post: &SnsPost) -> String {
    post.meta
        .as_ref()
        .and_then(|m| m.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| post.caption.trim().lines().next().unwrap_or("").chars().take(48).collect())
}

fn thread_board(post: &SnsPost) -> String {
    post.meta
        .as_ref()
        .and_then(|m| m.get("board"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("잡담")
        .to_string()
}

/// 게시물 글과 댓글 줄 (오래된 것부터)
fn thread_of(post: &SnsPost) -> String {
    if post.app == "threadic" {
        let mut t = format!(
            "[Board: {}] {}\n>>1 ({}): {}",
            thread_board(post),
            thread_title(post),
            post.author_name,
            post.caption.trim()
        );
        if !post.image_prompt.trim().is_empty() {
            t.push_str(&format!("\n(Photo: {})", post.image_prompt.trim()));
        } else if post.image_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
            t.push_str("\n(Photo attached)");
        }
        for (i, c) in post.comments.iter().enumerate() {
            t.push_str(&format!("\n>>{} ({}): {}", i + 2, c.author_name, c.text.trim()));
        }
        return t;
    }
    let mut t = format!("Post by {}: {}", post.author_name, post.caption.trim());
    if !post.image_prompt.trim().is_empty() {
        t.push_str(&format!("\n(Photo: {})", post.image_prompt.trim()));
    } else if post.image_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
        t.push_str("\n(Photo attached)");
    }
    for c in &post.comments {
        t.push_str(&format!("\n{}: {}", c.author_name, c.text.trim()));
    }
    t
}

/// 답글 조각 (5-M-2-5): 게시물 주인이 마지막 댓글(폰 주인)에 답함. 캐릭터면 설명도 계정 자리에
pub async fn reply_parts(db: &SqlitePool, post: &SnsPost, owner: &str) -> Result<SnsParts> {
    if post.app == "threadic" {
        let accs = feed_accounts(db, &post.owner_kind, &post.owner_id, post.host_conversation_id.as_deref())
            .await
            .unwrap_or_default();
        return Ok(SnsParts {
            rules: app_prompts::sns_threadic_reply(owner, &thread_title(post)),
            accounts: accounts_text(&accs, &HashMap::new()),
            message: format!("[Thread]\n{}", thread_of(post)),
            images: post_images(post),
        });
    }
    let about = match (post.author_kind.as_str(), post.author_id.as_deref()) {
        ("character", Some(id)) => get_character(db, id)
            .await
            .map(|c| c.description.chars().take(DESC_CHARS).collect::<String>())
            .unwrap_or_default(),
        ("cast", Some(id)) => crate::db::cast::get_cast_member(db, id)
            .await
            .map(|c| c.description.chars().take(DESC_CHARS).collect::<String>())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let accounts = match about.split_whitespace().collect::<Vec<_>>().join(" ") {
        a if a.is_empty() => format!("- {}", post.author_name),
        a => format!("- {}: {a}", post.author_name),
    };
    let rules = match post.app.as_str() {
        "x" => app_prompts::sns_x_reply(&post.author_name, owner),
        _ => app_prompts::sns_reply(&post.author_name, owner),
    };
    Ok(SnsParts {
        rules,
        accounts,
        message: format!("[Thread]\n{}", thread_of(post)),
        images: post_images(post),
    })
}

/// 스레딕 답글·갱신 읽기: `{"comments":[...]}` · `[...]` · `{"author","text"}` · 일반 글 모두 지원 (최대 6개)
pub fn parse_threadic_replies(text: &str, post: &SnsPost, owner: &str) -> Vec<(String, String)> {
    const MAX_REPLIES: usize = 6;
    let is_owner_op = post.author_kind == post.owner_kind && post.author_id.as_deref() == Some(post.owner_id.as_str());
    let normalize = |raw_author: &str, raw_body: &str, fallback_op: bool| -> Option<(String, String)> {
        let body = raw_body.trim();
        if body.is_empty() {
            return None;
        }
        let fallback = if is_owner_op || !fallback_op {
            "이름없음".to_string()
        } else {
            "스레주".to_string()
        };
        let a = raw_author.trim();
        let author = if a.is_empty() || a.eq_ignore_ascii_case(owner.trim()) || (is_owner_op && a == "스레주") {
            fallback
        } else {
            a.to_string()
        };
        Some((author, body.to_string()))
    };

    // 1) JSON 배열 `[{"author", "text"}, ...]` (`[`가 `{`보다 먼저 올 때 우선 처리)
    if let Some(i) = text.find('[') {
        if text.find('{').is_none_or(|o| i < o) {
            if let Some(Ok(list)) = serde_json::Deserializer::from_str(&text[i..]).into_iter::<Vec<RawComment>>().next() {
                let out: Vec<_> = list
                    .into_iter()
                    .filter_map(|c| normalize(&c.author, &c.text, false))
                    .take(MAX_REPLIES)
                    .collect();
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }

    // 2) JSON 객체 `{"comments": [...]}` 또는 단일 `{"author", "text"}`
    if let Some(tail) = json_tail(text) {
        #[derive(Deserialize)]
        struct MultiRoot {
            #[serde(default)]
            comments: Vec<RawComment>,
            #[serde(default)]
            replies: Vec<RawComment>,
        }
        if let Some(Ok(root)) = serde_json::Deserializer::from_str(tail).into_iter::<MultiRoot>().next() {
            let list = if !root.comments.is_empty() { root.comments } else { root.replies };
            if !list.is_empty() {
                let out: Vec<_> = list
                    .into_iter()
                    .filter_map(|c| normalize(&c.author, &c.text, false))
                    .take(MAX_REPLIES)
                    .collect();
                if !out.is_empty() {
                    return out;
                }
            }
        }
        if let Some(Ok(c)) = serde_json::Deserializer::from_str(tail).into_iter::<RawComment>().next() {
            if let Some(one) = normalize(&c.author, &c.text, true) {
                return vec![one];
            }
        }
    }

    // 3) 일반 글 폴백
    let body = clean_reply(text, &post.author_name);
    normalize("", &body, true).into_iter().collect()
}

/// 답글 다듬기: 따옴표·"이름:" 머리를 떼고 한 덩어리로
pub fn clean_reply(text: &str, author: &str) -> String {
    let t = text.trim().trim_matches('"').trim();
    let prefix = format!("{author}:");
    let t = t.strip_prefix(&prefix).unwrap_or(t).trim();
    t.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('"').trim().to_string()
}

/// 반응 조각 (5-M-2-5): 폰 주인이 올린 게시물에 연락처 캐릭터들(과 곁다리)이 댓글·좋아요
pub fn react_parts(post: &SnsPost, owner: &str, accounts: &[Account]) -> SnsParts {
    let rules = match post.app.as_str() {
        "x" => app_prompts::sns_x_react(owner),
        "threadic" => app_prompts::sns_threadic_react(owner),
        _ => app_prompts::sns_react(owner),
    };
    SnsParts {
        rules,
        accounts: accounts_text(accounts, &HashMap::new()),
        message: format!("[Post]\n{}", thread_of(post)),
        images: post_images(post),
    }
}

/// 반응 읽기 결과
pub struct ReactOutcome {
    pub likes: Option<i64>,
    pub reposts: Option<i64>,
    pub comments: Vec<SnsCommentInput>,
}

/// 반응 JSON `{ "likes": n, "reposts": m, "comments": [{ "author", "text" }] }` → 좋아요·재게시·댓글들. 폰 주인 이름 댓글은 버림
pub fn parse_react(text: &str, post_id: &str, owner: &str, accounts: &[Account], now_ms: i64) -> Result<ReactOutcome> {
    let Some(json) = json_tail(text) else {
        return Err(AppError::validation("반응 응답에 JSON이 없음 (지시대로 쓰지 않음)", None));
    };
    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        likes: Option<Value>,
        #[serde(default)]
        reposts: Option<Value>,
        #[serde(default)]
        comments: Vec<RawComment>,
    }
    let root: Root = serde_json::Deserializer::from_str(json)
        .into_iter::<Root>()
        .next()
        .ok_or_else(|| AppError::validation("반응 응답 JSON을 읽지 못함", None))?
        .map_err(|e| AppError::validation(format!("반응 응답 JSON을 읽지 못함: {e}"), None))?;
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let comments: Vec<SnsCommentInput> = root
        .comments
        .into_iter()
        .filter(|c| !c.author.trim().is_empty() && !c.text.trim().is_empty() && !same(&c.author, owner))
        .enumerate()
        .map(|(i, c)| {
            let acc = accounts.iter().find(|a| same(&a.name, &c.author));
            SnsCommentInput {
                id: None,
                post_id: post_id.into(),
                author_kind: acc.map(|a| a.kind.clone()).unwrap_or_else(|| "extra".into()),
                author_id: acc.map(|a| a.id.clone()),
                author_name: acc.map(|a| a.name.clone()).unwrap_or_else(|| c.author.trim().to_string()),
                text: c.text.trim().to_string(),
                created_at: Some(now_ms + i as i64),
            }
        })
        .collect();
    let likes = as_i64(root.likes.as_ref()).map(|n| n.max(0));
    let reposts = as_i64(root.reposts.as_ref()).map(|n| n.max(0));
    if comments.is_empty() && likes.is_none() && reposts.is_none() {
        return Err(AppError::validation("반응 응답에 쓸 것이 없음", None));
    }
    Ok(ReactOutcome { likes, reposts, comments })
}

/// 반응 저장: 좋아요 수(내가 누른 것은 따로 더함)·재게시 수와 댓글
pub async fn save_react(db: &SqlitePool, post: &SnsPost, outcome: ReactOutcome) -> Result<SnsPost> {
    if outcome.likes.is_some() || outcome.reposts.is_some() {
        let mut meta = post.meta.clone();
        if let Some(r) = outcome.reposts {
            let mut map = meta.and_then(|v| v.as_object().cloned()).unwrap_or_default();
            let reposted = map.get("reposted").and_then(Value::as_bool).unwrap_or(false);
            let prev = map.get("reposts").and_then(Value::as_i64).unwrap_or(0);
            map.insert("reposts".into(), Value::from((r + i64::from(reposted)).max(prev)));
            meta = Some(Value::Object(map));
        }
        let next_likes = outcome.likes.map(|n| (n + i64::from(post.liked)).max(post.likes)).unwrap_or(post.likes);
        let input = SnsPostInput {
            id: Some(post.id.clone()),
            app: post.app.clone(),
            owner_kind: post.owner_kind.clone(),
            owner_id: post.owner_id.clone(),
            author_kind: post.author_kind.clone(),
            author_id: post.author_id.clone(),
            author_name: post.author_name.clone(),
            handle: post.handle.clone(),
            caption: post.caption.clone(),
            image_prompt: post.image_prompt.clone(),
            image_path: post.image_path.clone(),
            location: post.location.clone(),
            likes: next_likes,
            liked: post.liked,
            meta,
            created_at: Some(post.created_at),
            host_conversation_id: post.host_conversation_id.clone(),
        };
        sns::upsert_sns_posts(db, &input).await?;
    }
    for c in outcome.comments {
        sns::upsert_sns_comments(db, &c).await?;
    }
    Ok(sns::get_sns_post(db, &post.id).await?)
}

#[cfg(test)]
#[path = "sns_tests.rs"]
mod tests;
