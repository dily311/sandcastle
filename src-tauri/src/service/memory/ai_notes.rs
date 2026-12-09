//! AI 메모 (M49, `plans/m49-plan.md`): 답변을 쓰는 AI가 전환점·목표·규칙에서만 짧은 메모를 같이 남긴다.
//!
//! - 켜짐: 메모리 플러그인 + `MemorySetting.ai_notes`(기본 꺼짐) + 일반 대화 + 대화 meta `memoryNotesOff`·`memoryOff`가 아님.
//!   간단·고급 방식 모두에서. 추가 AI 호출은 없다(이미 사용자가 누른 답변 호출에 태그가 붙을 뿐).
//! - 저장: 그 AI 메시지의 meta `memoryNotes`(스와이프마다 따로, `varChanges`와 같은 자리). 지우기·숨김·분기는 메시지를 따른다.
//! - 태그: `<note kind="turn|goal|rule" key="…">한 줄</note>`, `<note key="…" done/>`. 코드 블록·인라인 코드 안은 건드리지 않는다.
//! - 걸러내기(ABC 시험의 남용·중복 대책): 답변당 2개, 같은 키·같은 글 반복, 다른 키로 거의 같은 글, `turn` 간격.
//!   버린 것은 meta `memoryNotesDropped`에 이유와 남긴다.
//! - 살아 있는 메모: `goal`·`rule`은 키별 최신(`done`이면 끝), `turn`은 쌓인다.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager};

use crate::{
    models::{
        conversation::{Conversation, ConversationMode},
        settings::PluginSetting,
    },
    sys::{plugins, settings::SettingsState},
};

/// 메시지 meta: 이 답변이 남긴 메모
pub const META_KEY: &str = "memoryNotes";
/// 메시지 meta: 걸러져 버린 메모와 이유 (기억 탭에서 보기용, 프롬프트에는 안 넣음)
pub const DROPPED_KEY: &str = "memoryNotesDropped";
/// 대화 meta: 사용자가 직접 쓴 메모
pub const MANUAL_KEY: &str = "manualNotes";
/// 대화 meta: 이 대화만 AI 메모 끄기
pub const OFF_KEY: &str = "memoryNotesOff";

fn meta_flag(meta: Option<&serde_json::Value>, key: &str) -> bool {
    meta.and_then(|m| m.get(key)).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

/// 설정·대화만으로 판단 (앱 상태 없이 시험 가능)
pub fn enabled_with(plugin_on: bool, setting_on: bool, conv: &Conversation) -> bool {
    plugin_on
        && setting_on
        && ConversationMode::parse_or_default(&conv.mode) == ConversationMode::Chat
        && conv.host_conversation_id.is_none()
        && !meta_flag(conv.meta.as_ref(), OFF_KEY)
        && !meta_flag(conv.meta.as_ref(), "memoryOff")
}

/// 이 대화에서 AI 메모를 쓰나
pub fn enabled(app: &AppHandle, conv: &Conversation) -> bool {
    let setting_on = app
        .try_state::<SettingsState<PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|p| p.memory.ai_notes))
        .unwrap_or(false);
    enabled_with(plugins::is_enabled(app, plugins::id::MEMORY), setting_on, conv)
}

/// 답변 하나에서 받는 메모 수
pub const MAX_PER_REPLY: usize = 2;
/// 메모 한 줄 최대 글자
pub const MAX_TEXT_CHARS: usize = 200;
/// 키 최대 글자
pub const MAX_KEY_CHARS: usize = 40;
/// `turn` 사이에 있어야 하는 사용자 메시지 수
pub const MIN_TURN_GAP: i64 = 3;
/// 다른 키로 같은 말이라고 보는 글자 두 개씩 겹침 (Jaccard)
pub const DUPLICATE_SIMILARITY: f64 = 0.8;
/// 여는 태그로 보는 최대 길이 (바이트, 한글 키를 넉넉히)
const MAX_OPEN_TAG: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    /// 이야기·관계의 전환점, 동기·결심의 변화 (사건이라 쌓인다)
    Turn,
    /// 지금 쫓는 목표 (상태라 같은 키는 대신한다)
    Goal,
    /// 앞으로 지킬 방식·규칙 (상태라 같은 키는 대신한다)
    Rule,
}

impl NoteKind {
    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "turn" => Some(Self::Turn),
            "goal" => Some(Self::Goal),
            "rule" => Some(Self::Rule),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Turn => "turn",
            Self::Goal => "goal",
            Self::Rule => "rule",
        }
    }
}

/// 메모 하나 (메시지 meta `memoryNotes`의 항목). `done`이면 그 키의 `goal`·`rule`을 끝낸다(글 없음)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    #[serde(default)]
    pub kind: Option<NoteKind>,
    pub key: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
}

/// 태그에서 읽은 그대로 (정리 전)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNote {
    pub kind: Option<String>,
    pub key: Option<String>,
    pub text: String,
    pub done: bool,
}

/// 걸러져 버린 메모 (meta `memoryNotesDropped`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DroppedNote {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub text: String,
    /// limit · empty · bad_kind · no_key · unknown_key · repeat · duplicate · too_soon
    pub reason: String,
}

/// 코드 블록(```·~~~)과 인라인 코드(`…`)의 바이트 범위 [시작, 끝)
fn code_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = vec![];
    let mut pos = 0;
    let mut fence: Option<(usize, &str)> = None;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let marker = if t.starts_with("```") {
            Some("```")
        } else if t.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        match (fence, marker) {
            (None, Some(m)) => fence = Some((pos, m)),
            (Some((start, open)), Some(m)) if m == open => {
                ranges.push((start, pos + line.len()));
                fence = None;
            }
            (None, None) => {
                let ticks: Vec<usize> = line.match_indices('`').map(|(i, _)| i).collect();
                for pair in ticks.as_chunks::<2>().0 {
                    ranges.push((pos + pair[0], pos + pair[1] + 1));
                }
            }
            _ => {}
        }
        pos += line.len();
    }
    if let Some((start, _)) = fence {
        ranges.push((start, text.len()));
    }
    ranges
}

/// 여는 태그 안의 속성들 (`name="v"`, `name='v'`, `name=v`, 값 없는 `done`)
fn attrs(head: &str) -> Vec<(String, Option<String>)> {
    let mut out = vec![];
    let mut chars = head.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c.is_whitespace() || c == '/' {
            chars.next();
            continue;
        }
        let mut end = i;
        while let Some(&(j, c)) = chars.peek() {
            if c.is_whitespace() || c == '=' || c == '/' {
                break;
            }
            end = j + c.len_utf8();
            chars.next();
        }
        let name = head[i..end].to_ascii_lowercase();
        if name.is_empty() {
            chars.next();
            continue;
        }
        if chars.peek().is_some_and(|&(_, c)| c == '=') {
            chars.next();
            let value = match chars.peek().copied() {
                Some((j, q @ ('"' | '\''))) => {
                    chars.next();
                    let start = j + 1;
                    let mut stop = head.len();
                    for (k, c) in chars.by_ref() {
                        if c == q {
                            stop = k;
                            break;
                        }
                    }
                    head[start..stop].to_string()
                }
                Some((j, _)) => {
                    let mut stop = head.len();
                    while let Some(&(k, c)) = chars.peek() {
                        if c.is_whitespace() || c == '/' {
                            stop = k;
                            break;
                        }
                        chars.next();
                    }
                    head[j..stop].to_string()
                }
                None => String::new(),
            };
            out.push((name, Some(value)));
        } else {
            out.push((name, None));
        }
    }
    out
}

/// 응답에서 메모 태그를 뗀다 (본문, 읽은 메모). 코드 안의 `<note>`는 그대로 두고, 닫히지 않은(잘린) 태그는 그 뒤까지 버린다
pub fn take_tags(text: &str) -> (String, Vec<RawNote>) {
    const OPEN: &str = "<note";
    const CLOSE: &str = "</note>";
    let lower = text.to_ascii_lowercase();
    if !lower.contains(OPEN) {
        return (text.to_string(), vec![]);
    }
    let code = code_ranges(text);
    let in_code = |i: usize| code.iter().any(|&(s, e)| i >= s && i < e);
    let mut out = String::with_capacity(text.len());
    let mut found = vec![];
    let mut cursor = 0;
    let mut search = 0;
    let mut removed = false;
    while let Some(rel) = lower[search..].find(OPEN) {
        let i = search + rel;
        search = i + OPEN.len();
        let next = lower[search..].chars().next();
        if in_code(i) || !matches!(next, Some(c) if c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let Some(gt) = lower[i..].find('>').filter(|&g| g <= MAX_OPEN_TAG).map(|g| i + g) else {
            // 잘린 여는 태그: 그 뒤를 버린다
            out.push_str(&text[cursor..i]);
            cursor = text.len();
            removed = true;
            break;
        };
        let head = &text[i + OPEN.len()..gt];
        let self_closing = head.trim_end().ends_with('/');
        let (body, end) = if self_closing {
            ("", gt + 1)
        } else {
            match lower[gt + 1..].find(CLOSE) {
                Some(j) => (&text[gt + 1..gt + 1 + j], gt + 1 + j + CLOSE.len()),
                None => {
                    // 닫히지 않은 메모(응답이 잘림): 저장하지 않고 그 뒤를 버린다
                    out.push_str(&text[cursor..i]);
                    cursor = text.len();
                    removed = true;
                    break;
                }
            }
        };
        let a = attrs(head);
        let get = |n: &str| a.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone().unwrap_or_default());
        let done = a
            .iter()
            .any(|(k, v)| k == "done" && v.as_deref().is_none_or(|v| !matches!(v.trim(), "false" | "0" | "no")));
        found.push(RawNote {
            kind: get("kind"),
            key: get("key"),
            text: body.to_string(),
            done,
        });
        out.push_str(&text[cursor..i]);
        cursor = end;
        search = end;
        removed = true;
    }
    if !removed {
        return (text.to_string(), found);
    }
    out.push_str(&text[cursor..]);
    // 태그만 있던 줄이 남긴 빈 줄 정리
    let mut cleaned = String::with_capacity(out.len());
    let mut blank_run = 0;
    for line in out.split('\n') {
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        if !cleaned.is_empty() {
            cleaned.push('\n');
        }
        cleaned.push_str(line);
    }
    (cleaned.trim_end().to_string(), found)
}

/// 키 정리: 소문자, 공백 → `-`, 글자·숫자·`-`·`_`만, 최대 40자
pub fn normalize_key(key: &str) -> String {
    let mut out = String::new();
    for c in key.trim().chars().flat_map(char::to_lowercase) {
        let c = if c.is_whitespace() { '-' } else { c };
        if !(c.is_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('-').chars().take(MAX_KEY_CHARS).collect()
}

fn normalize_text(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(MAX_TEXT_CHARS).collect::<String>().trim().to_string()
}

/// 같은 글인지 볼 때 (공백·대소문자 무시)
fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// 글자 두 개씩(bigram) Jaccard — 언어와 상관없이 거의 같은 글을 찾는다
pub fn similarity(a: &str, b: &str) -> f64 {
    let grams = |s: &str| -> HashSet<(char, char)> {
        let c: Vec<char> = compact(s).chars().filter(|c| c.is_alphanumeric()).collect();
        c.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let (x, y) = (grams(a), grams(b));
    if x.is_empty() || y.is_empty() {
        return if compact(a) == compact(b) { 1.0 } else { 0.0 };
    }
    let inter = x.intersection(&y).count() as f64;
    let union = x.union(&y).count() as f64;
    inter / union
}

/// 읽은 태그 하나를 메모로 정리 (안 되면 버릴 이유)
fn normalize(raw: &RawNote) -> Result<Note, &'static str> {
    let kind = match raw.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(k) => Some(NoteKind::parse(k).ok_or("bad_kind")?),
        None => None,
    };
    let key = normalize_key(raw.key.as_deref().unwrap_or(""));
    let text = normalize_text(&raw.text);
    if raw.done {
        if key.is_empty() {
            return Err("no_key");
        }
        if kind == Some(NoteKind::Turn) {
            return Err("bad_kind");
        }
        return Ok(Note {
            kind,
            key,
            text: String::new(),
            done: true,
        });
    }
    let kind = kind.ok_or("bad_kind")?;
    if text.is_empty() {
        return Err("empty");
    }
    let key = match (kind, key.is_empty()) {
        (NoteKind::Turn, true) => "turn".to_string(),
        (_, true) => return Err("no_key"),
        _ => key,
    };
    Ok(Note {
        kind: Some(kind),
        key,
        text,
        done: false,
    })
}

/// 지금 살아 있는 메모 (프롬프트·걸러내기·화면이 쓴다)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveNote {
    pub kind: NoteKind,
    pub key: String,
    pub text: String,
    /// 남긴 메시지 (직접 쓴 메모는 None)
    pub message_id: Option<String>,
    /// 직접 쓴 메모의 id
    pub manual_id: Option<String>,
    /// 남긴 메시지의 seq (직접 쓴 메모는 None)
    pub seq: Option<i64>,
    pub at: i64,
}

/// 메모들을 차례대로 적용: `goal`·`rule`은 키별 최신(`done`이면 지움), `turn`은 쌓는다
pub fn apply(live: &mut Vec<LiveNote>, note: &Note, message_id: Option<&str>, manual_id: Option<&str>, seq: Option<i64>, at: i64) {
    if note.done {
        live.retain(|n| n.kind == NoteKind::Turn || n.key != note.key);
        return;
    }
    let Some(kind) = note.kind else { return };
    if kind != NoteKind::Turn {
        live.retain(|n| n.kind == NoteKind::Turn || n.key != note.key);
    }
    live.push(LiveNote {
        kind,
        key: note.key.clone(),
        text: note.text.clone(),
        message_id: message_id.map(str::to_string),
        manual_id: manual_id.map(str::to_string),
        seq,
        at,
    });
}

/// 새 답변의 메모 거르기. `live` = 이 답변 앞까지 살아 있는 메모, `turn_ok` = 마지막 `turn` 뒤 사용자 메시지가 충분한가
pub fn filter(raws: &[RawNote], live: &[LiveNote], turn_ok: bool) -> (Vec<Note>, Vec<DroppedNote>) {
    let mut kept: Vec<Note> = vec![];
    let mut dropped = vec![];
    let mut seen: Vec<LiveNote> = live.to_vec();
    let mut turn_ok = turn_ok;
    for (i, raw) in raws.iter().enumerate() {
        let drop = |reason: &str| DroppedNote {
            kind: raw.kind.clone(),
            key: raw.key.clone().unwrap_or_default(),
            text: normalize_text(&raw.text),
            reason: reason.to_string(),
        };
        if i >= MAX_PER_REPLY {
            dropped.push(drop("limit"));
            continue;
        }
        let note = match normalize(raw) {
            Ok(n) => n,
            Err(reason) => {
                dropped.push(drop(reason));
                continue;
            }
        };
        if note.done {
            if !seen.iter().any(|n| n.kind != NoteKind::Turn && n.key == note.key) {
                dropped.push(drop("unknown_key"));
                continue;
            }
        } else {
            let kind = note.kind.unwrap_or(NoteKind::Turn);
            let same = compact(&note.text);
            if seen.iter().any(|n| n.key == note.key && compact(&n.text) == same) {
                dropped.push(drop("repeat"));
                continue;
            }
            if seen
                .iter()
                .any(|n| n.kind == kind && n.key != note.key && similarity(&n.text, &note.text) >= DUPLICATE_SIMILARITY)
            {
                dropped.push(drop("duplicate"));
                continue;
            }
            if kind == NoteKind::Turn {
                if !turn_ok {
                    dropped.push(drop("too_soon"));
                    continue;
                }
                turn_ok = false;
            }
        }
        apply(&mut seen, &note, None, None, None, 0);
        kept.push(note);
    }
    (kept, dropped)
}

/// 메시지 meta의 메모
pub fn notes_of(meta: Option<&Value>) -> Vec<Note> {
    meta.and_then(|m| m.get(META_KEY))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// 직접 쓴 메모 (대화 meta `manualNotes`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ManualNote {
    pub id: String,
    pub kind: NoteKind,
    pub key: String,
    pub text: String,
    #[serde(default)]
    pub created_at: i64,
}

pub fn manual_of(meta: Option<&Value>) -> Vec<ManualNote> {
    meta.and_then(|m| m.get(MANUAL_KEY))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// 이 대화에서 지금 살아 있는 메모. 보이는 메시지 차례대로, 직접 쓴 메모는 쓴 시각 자리에. `exclude` 메시지는 빼고
pub async fn collect(db: &SqlitePool, conv: &Conversation, exclude: Option<&str>) -> crate::error::Result<Vec<LiveNote>> {
    let rows: Vec<(String, i64, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT id, seq, meta, created_at FROM messages
         WHERE conversation_id = ? AND meta LIKE '%\"memoryNotes\"%' ORDER BY seq",
    )
    .bind(&conv.id)
    .fetch_all(db)
    .await?;
    // 메시지는 seq 차례, 직접 쓴 메모는 쓴 시각 차례로 그 사이에 끼운다
    let mut manual = manual_of(conv.meta.as_ref());
    manual.sort_by_key(|m| m.created_at);
    let mut manual = manual.into_iter().peekable();
    let apply_manual = |live: &mut Vec<LiveNote>, m: &ManualNote| {
        let note = Note {
            kind: Some(m.kind),
            key: m.key.clone(),
            text: m.text.clone(),
            done: false,
        };
        apply(live, &note, None, Some(&m.id), None, m.created_at);
    };
    let mut live = vec![];
    for (id, seq, meta, at) in rows {
        if exclude == Some(id.as_str()) {
            continue;
        }
        let meta: Option<Value> = meta.and_then(|m| serde_json::from_str(&m).ok());
        if crate::service::chat::context_manager::is_hidden(meta.as_ref()) {
            continue;
        }
        let at = at.unwrap_or(0);
        while let Some(m) = manual.next_if(|m| m.created_at <= at) {
            apply_manual(&mut live, &m);
        }
        for n in notes_of(meta.as_ref()) {
            apply(&mut live, &n, Some(&id), None, Some(seq), at);
        }
    }
    for m in manual {
        apply_manual(&mut live, &m);
    }
    Ok(live)
}

/// 마지막 AI `turn` 메모 뒤에 사용자 메시지가 충분히 쌓였나 (없으면 true)
pub async fn turn_gap_ok(db: &SqlitePool, conversation_id: &str, live: &[LiveNote]) -> bool {
    let Some(last) = live.iter().filter(|n| n.kind == NoteKind::Turn).filter_map(|n| n.seq).max() else {
        return true;
    };
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE conversation_id = ? AND role = 'user' AND seq > ?")
        .bind(conversation_id)
        .bind(last)
        .fetch_one(db)
        .await
        .unwrap_or(i64::MAX);
    count >= MIN_TURN_GAP
}

/// `[Notes]` 블록 전체 토큰 상한
pub const BLOCK_TOKENS: usize = 600;
/// 그중 `goal`·`rule` 상한 (나머지 최소 150은 `turn` 몫)
pub const STATE_TOKENS: usize = 450;

fn line(n: &LiveNote) -> String {
    format!("- [{}|{}] {}", n.kind.as_str(), n.key, n.text)
}

/// 프롬프트에 넣을 메모 고르기: `goal`·`rule`은 최신부터 450토큰까지, `turn`은 남은 예산에 최신부터. 화면이 "블록 밖" 표시에 쓴다
pub fn pick_for_block(live: &[LiveNote]) -> (Vec<&LiveNote>, usize) {
    use crate::service::prompt::token::count_tokens;
    let mut used = 0;
    let mut states: Vec<&LiveNote> = vec![];
    let mut left_out = 0;
    for n in live.iter().rev().filter(|n| n.kind != NoteKind::Turn) {
        let t = count_tokens(&line(n));
        if used + t > STATE_TOKENS {
            left_out += 1;
            continue;
        }
        used += t;
        states.push(n);
    }
    let mut turns: Vec<&LiveNote> = vec![];
    for n in live.iter().rev().filter(|n| n.kind == NoteKind::Turn) {
        let t = count_tokens(&line(n));
        if used + t > BLOCK_TOKENS {
            left_out += 1;
            continue;
        }
        used += t;
        turns.push(n);
    }
    // 블록 안에서는 goal → rule → turn, 각각 오래된 것부터
    let order = |k: NoteKind| match k {
        NoteKind::Goal => 0,
        NoteKind::Rule => 1,
        NoteKind::Turn => 2,
    };
    let mut picked: Vec<&LiveNote> = states.into_iter().chain(turns).collect();
    picked.sort_by_key(|n| (order(n.kind), n.seq.unwrap_or(i64::MAX), n.at));
    (picked, left_out)
}

/// `[Notes]` 블록 (메모가 없으면 None)
pub fn block(live: &[LiveNote], preset: &crate::service::app_prompts::PresetPrompts) -> Option<String> {
    let (picked, left_out) = pick_for_block(live);
    if picked.is_empty() {
        return None;
    }
    let mut out = crate::service::app_prompts::memory_notes_header(preset);
    for n in picked {
        out.push('\n');
        out.push_str(&line(n));
    }
    if left_out > 0 {
        out.push_str(&format!("\n(+{left_out} older notes not shown)"));
    }
    Some(out)
}

/// 다시 생성: 바꿀 답변의 메모를 뺀 블록으로 갈아 끼운다 (`enrich_shared_context`는 대상 메시지를 모른다)
pub async fn rebuild_block_without(
    db: &SqlitePool,
    conv: &Conversation,
    exclude: &str,
    preset: &crate::service::app_prompts::PresetPrompts,
    dynamic_rules: &mut Vec<String>,
) {
    let header = crate::service::app_prompts::memory_notes_header(preset);
    let Ok(live) = collect(db, conv, Some(exclude)).await else { return };
    let new_block = block(&live, preset);
    match dynamic_rules.iter().position(|r| r.starts_with(&header)) {
        Some(i) => match new_block {
            Some(b) => dynamic_rules[i] = b,
            None => {
                dynamic_rules.remove(i);
            }
        },
        None => dynamic_rules.extend(new_block),
    }
}

/// 메모를 남기는 규칙 (보내기·다시 생성·이어 쓰기·미리보기에서만, 대필·/gen에는 넣지 않음)
pub fn rule(char_name: &str, user_name: &str, preset: &crate::service::app_prompts::PresetPrompts) -> String {
    crate::service::app_prompts::memory_notes_rule(char_name, user_name, preset)
}

// ── 기억 탭 (M49-7): 보기·고치기·지우기·직접 더하기. AI 호출 없음, 플러그인이 꺼져도 열려 있다(데이터 통제권) ──

/// 기억 탭의 메모 한 줄
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AiNoteRow {
    pub note: LiveNote,
    /// 지금 [Notes] 블록에 들어가나 (예산 밖이면 false)
    pub in_block: bool,
}

/// 걸러져 버린 메모 한 줄
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DroppedRow {
    pub message_id: String,
    pub seq: i64,
    pub note: DroppedNote,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AiNotesView {
    pub notes: Vec<AiNoteRow>,
    /// 최근 것부터 최대 30개
    pub dropped: Vec<DroppedRow>,
}

/// 기억 탭에 보일 것
pub async fn view(db: &SqlitePool, conv: &Conversation) -> crate::error::Result<AiNotesView> {
    let live = collect(db, conv, None).await?;
    let (picked, _) = pick_for_block(&live);
    let notes = live
        .iter()
        .map(|n| AiNoteRow {
            note: n.clone(),
            in_block: picked.iter().any(|p| std::ptr::eq(*p, n)),
        })
        .collect();
    let rows: Vec<(String, i64, Option<String>)> = sqlx::query_as(
        "SELECT id, seq, meta FROM messages
         WHERE conversation_id = ? AND meta LIKE '%\"memoryNotesDropped\"%' ORDER BY seq DESC LIMIT 60",
    )
    .bind(&conv.id)
    .fetch_all(db)
    .await?;
    let mut dropped = vec![];
    for (id, seq, meta) in rows {
        let meta: Option<Value> = meta.and_then(|m| serde_json::from_str(&m).ok());
        if crate::service::chat::context_manager::is_hidden(meta.as_ref()) {
            continue;
        }
        let list: Vec<DroppedNote> = meta
            .as_ref()
            .and_then(|m| m.get(DROPPED_KEY))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        for note in list.into_iter().rev() {
            dropped.push(DroppedRow {
                message_id: id.clone(),
                seq,
                note,
            });
        }
    }
    dropped.truncate(30);
    Ok(AiNotesView { notes, dropped })
}

/// 메모 한 줄 고치기(`text` Some)·지우기(None) — 그 메시지의 지금 메모와 지금 스와이프의 메모를 함께
pub fn edit_in_meta(meta: &mut Value, kind: NoteKind, key: &str, text: Option<&str>) -> bool {
    let text = text.map(normalize_text);
    let mut changed = false;
    let mut edit = |v: &mut Value| {
        let Some(arr) = v.get_mut(META_KEY).and_then(Value::as_array_mut) else {
            return;
        };
        let mut notes: Vec<Note> = serde_json::from_value(Value::Array(arr.clone())).unwrap_or_default();
        let before = notes.len();
        match &text {
            Some(t) => {
                for n in notes.iter_mut().filter(|n| !n.done && n.kind == Some(kind) && n.key == key) {
                    if n.text != *t {
                        n.text = t.clone();
                        changed = true;
                    }
                }
            }
            None => notes.retain(|n| n.done || n.kind != Some(kind) || n.key != key),
        }
        changed |= notes.len() != before;
        *arr = notes.iter().filter_map(|n| serde_json::to_value(n).ok()).collect();
    };
    edit(meta);
    let sid = meta.get("swipeId").and_then(Value::as_u64);
    if let Some(s) = sid.and_then(|i| meta.get_mut("swipes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i as usize))) {
        if let Some(m) = s.get_mut("meta") {
            edit(m);
        }
    }
    changed
}

/// 직접 쓴 메모 더하기 (키는 정리, goal·rule은 키가 있어야)
pub fn new_manual(kind: NoteKind, key: &str, text: &str, now: i64) -> Result<ManualNote, &'static str> {
    let raw = RawNote {
        kind: Some(kind.as_str().into()),
        key: Some(key.into()),
        text: text.into(),
        done: false,
    };
    let n = normalize(&raw)?;
    Ok(ManualNote {
        id: uuid::Uuid::new_v4().to_string(),
        kind,
        key: n.key,
        text: n.text,
        created_at: now,
    })
}

#[cfg(test)]
#[path = "ai_notes_tests.rs"]
mod tests;
