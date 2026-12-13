//! AI 메모 (M49, `plans/m49-plan.md`): 답변을 쓰는 AI가 전환점·목표·규칙에서만 짧은 영어 메모를 같이 남긴다.
//!
//! - 켜짐: 메모리 플러그인 + `MemorySetting.ai_notes`(기본 꺼짐) + 일반 대화 + 대화 meta `memoryOff`가 아님 (대화마다 따로 끄기는 없음, 전역 설정을 따름).
//!   간단·고급 방식 모두에서. 추가 AI 호출은 없다(이미 사용자가 누른 답변 호출에 태그가 붙을 뿐).
//! - 태그: `<note kind="turn|goal|rule" key="…">one line</note>`, 끝내기 `<note kind="goal" key="…" done="completed"/>`.
//!   읽기는 `note_scanner`(스트리밍과 같은 상태 머신). 식별자는 `kind:key`.
//! - 저장: AI가 남긴 것은 그 AI 메시지의 meta `memoryNotes`(스와이프마다 따로), 직접 쓴 것은 대화 meta `manualNotes`(`anchorSeq` 자리).
//!   고정은 대화 meta `pinnedNotes`(식별자 목록, 기억 탭에서 위로 올리는 표시일 뿐 프롬프트·거르기와 무관). 버린 것은 메시지 meta `memoryNotesDropped`에 이유와.
//! - 살아 있는 메모: `goal`·`rule`은 식별자별 최신(끝나면 `ended`로), `turn`은 사건이라 쌓인다(같은 사건은 거름).
//! - 단기 → 장기 (M74): 끝난 목표와 최근 `KEEP_TURNS`개 밖으로 밀려난 전환점은 장기기억(기억 그래프)의 끝난 사건으로 옮긴다(AI 호출 없음).
//!   옮긴 것은 대화 meta `notesToMemory`(메모 id → 노드 id). 옮긴 전환점은 블록에서 빠진다.
//! - 어디서 (M74): 일반 대화와 전역 폰 대화가 직접 만든다. 대화방 폰은 호스트 대화방의 것을, SNS 새로고침은 계정마다 그 사람과의 메신저 대화의 것을 받는다.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager};

pub use super::note_scanner::{take_tags, RawNote};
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
/// 대화 meta: 사용자가 직접 쓴 메모 (배열 차례 = 사용자가 정한 차례)
pub const MANUAL_KEY: &str = "manualNotes";
/// 대화 meta: 고정한 메모의 식별자(`kind:key`)
pub const PINNED_KEY: &str = "pinnedNotes";

fn meta_flag(meta: Option<&Value>, key: &str) -> bool {
    meta.and_then(|m| m.get(key)).and_then(Value::as_bool).unwrap_or(false)
}

/// 설정·대화만으로 판단 (앱 상태 없이 시험 가능)
pub fn enabled_with(plugin_on: bool, setting_on: bool, conv: &Conversation) -> bool {
    plugin_on
        && setting_on
        && matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Chat | ConversationMode::Phone)
        && super::is_eligible(conv.meta.as_ref().map(|v| v.to_string()).as_deref())
        && !meta_flag(conv.meta.as_ref(), "memoryOff")
}

/// 메모리 플러그인과 AI 메모 설정이 켜졌나 (대화와 상관없이)
pub fn setting_on(app: &AppHandle) -> bool {
    plugins::is_enabled(app, plugins::id::MEMORY)
        && app
            .try_state::<SettingsState<PluginSetting>>()
            .and_then(|s| s.0.lock().ok().map(|p| p.memory.ai_notes))
            .unwrap_or(false)
}

/// 이 대화에서 AI 메모를 쓰나 (일반 대화·전역 폰 대화)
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
/// 라틴 문자가 아닌 글자가 이보다 많으면 영어가 아니라고 본다 (이름 몇 글자는 괜찮게)
const NON_LATIN_LIMIT: f64 = 0.3;
/// 비슷한 메모로 보는 단어 겹침 (Jaccard) — 버리지 않고 뱃지·회상 중복 빼기에만
pub const SIMILAR: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    /// 이야기·관계의 전환점, 동기·결심의 변화 (사건이라 쌓인다)
    Turn,
    /// 지금 쫓는 목표 (상태라 같은 식별자는 대신한다)
    Goal,
    /// 앞으로 지킬 방식·규칙 (상태라 같은 식별자는 대신한다)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum NoteSource {
    Ai,
    User,
}

/// 목표·규칙이 끝난 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum EndReason {
    Completed,
    Failed,
    Abandoned,
    /// 다른 메모에 흡수됨 (`into`)
    Merged,
    /// 새 방식으로 바뀜
    Superseded,
    /// 장기기억으로 옮김 (M74, 밀려난 전환점)
    Moved,
    Other,
}

impl EndReason {
    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "true" | "yes" | "1" | "done" | "completed" | "complete" => Self::Completed,
            "failed" | "fail" => Self::Failed,
            "abandoned" | "dropped" | "cancelled" | "canceled" => Self::Abandoned,
            "merged" | "absorbed" => Self::Merged,
            "superseded" | "replaced" | "obsolete" => Self::Superseded,
            _ => Self::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Abandoned => "abandoned",
            Self::Merged => "merged",
            Self::Superseded => "superseded",
            Self::Moved => "moved",
            Self::Other => "other",
        }
    }
}

/// 메모 하나. AI 메시지 meta `memoryNotes`와 대화 meta `manualNotes`의 항목. `done`이 있으면 그 식별자를 끝내는 기록(글 없음)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub kind: NoteKind,
    pub key: String,
    #[serde(default)]
    pub text: String,
    pub source: NoteSource,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<EndReason>,
    /// 흡수한 메모의 키 (`done = merged`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    /// 직접 쓴 메모: 쓸 때 마지막 메시지의 seq (그 메시지 뒤에 끼우고, 분기는 이것으로 자른다)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_seq: Option<i64>,
    /// 사용자가 고쳤나
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

impl Note {
    pub fn ident(&self) -> String {
        ident(self.kind, &self.key)
    }
}

pub fn ident(kind: NoteKind, key: &str) -> String {
    format!("{}:{key}", kind.as_str())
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
    /// limit · empty · bad_kind · no_key · no_kind · not_english · unknown_key · repeat · repeat_event · one_turn
    pub reason: String,
}

/// 키 정리: 영문 소문자·숫자·`-`만(공백·`_` → `-`), 최대 40자
pub fn normalize_key(key: &str) -> String {
    let mut out = String::new();
    for c in key.trim().chars().map(|c| c.to_ascii_lowercase()) {
        let c = if c.is_whitespace() || c == '_' { '-' } else { c };
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            continue;
        }
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('-')
        .chars()
        .take(MAX_KEY_CHARS)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

fn normalize_text(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(MAX_TEXT_CHARS).collect::<String>().trim().to_string()
}

/// 글자 중 라틴 문자가 아닌 것이 너무 많지 않나 (이름 몇 글자는 괜찮게)
pub fn is_english(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return true;
    }
    let other = letters
        .iter()
        .filter(|c| !(c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(*c)))
        .count();
    (other as f64) / (letters.len() as f64) <= NON_LATIN_LIMIT
}

/// 같은 글인지 볼 때 (공백·대소문자 무시)
fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

/// 단어 겹침 (Jaccard). 버리는 데는 쓰지 않는다 — 뱃지와 회상 중복 빼기에만
pub fn similarity(a: &str, b: &str) -> f64 {
    let (x, y) = (words(a), words(b));
    if x.is_empty() || y.is_empty() {
        return if compact(a) == compact(b) && !compact(a).is_empty() { 1.0 } else { 0.0 };
    }
    let inter = x.intersection(&y).count() as f64;
    inter / x.union(&y).count() as f64
}

/// 글에서 키 만들기 (AI가 `turn`에 키를 빠뜨렸을 때): 앞 단어 다섯 개
fn key_from_text(text: &str) -> String {
    let w: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).take(5).collect();
    normalize_key(&w.join("-"))
}

/// 태그 하나를 정리한 것 (아직 id·시각 없음)
#[derive(Debug, Clone, PartialEq, Eq)]
struct Parsed {
    kind: Option<NoteKind>,
    key: String,
    text: String,
    done: Option<EndReason>,
    into: Option<String>,
}

fn parse(raw: &RawNote) -> Result<Parsed, &'static str> {
    let kind = match raw.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(k) => Some(NoteKind::parse(k).ok_or("bad_kind")?),
        None => None,
    };
    let key = normalize_key(raw.key.as_deref().unwrap_or(""));
    if let Some(d) = &raw.done {
        if key.is_empty() {
            return Err("no_key");
        }
        if kind == Some(NoteKind::Turn) {
            return Err("bad_kind");
        }
        return Ok(Parsed {
            kind,
            key,
            text: String::new(),
            done: Some(EndReason::parse(d)),
            into: raw.into.as_deref().map(normalize_key).filter(|k| !k.is_empty()),
        });
    }
    let kind = kind.ok_or("bad_kind")?;
    let text = normalize_text(&raw.text);
    if text.is_empty() {
        return Err("empty");
    }
    if !is_english(&text) {
        return Err("not_english");
    }
    let key = match (kind, key.is_empty()) {
        (NoteKind::Turn, true) => key_from_text(&text),
        (_, true) => return Err("no_key"),
        _ => key,
    };
    if key.is_empty() {
        return Err("no_key");
    }
    Ok(Parsed {
        kind: Some(kind),
        key,
        text,
        done: None,
        into: None,
    })
}

/// 지금 살아 있는 메모 한 개와 그 자리
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveNote {
    pub note: Note,
    /// 남긴 메시지 (직접 쓴 메모는 None)
    pub message_id: Option<String>,
    /// 남긴 메시지의 seq (직접 쓴 메모는 `anchorSeq`)
    pub seq: Option<i64>,
    /// 직접 쓴 메모의 차례 (`manualNotes` 배열 자리)
    pub order: Option<usize>,
    pub pinned: bool,
}

/// 끝난 목표·규칙 (기억 탭에서 사유와 함께 보기용, 프롬프트에는 안 넣음)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EndedNote {
    /// 끝나기 직전 모습
    pub note: Note,
    pub reason: EndReason,
    pub into: Option<String>,
    /// 끝낸 메시지
    pub message_id: Option<String>,
    pub ended_at: i64,
    /// 장기기억으로 옮겼으면 그 노드 (M74)
    #[serde(default)]
    pub memory_node_id: Option<String>,
    /// 시작·끝 턴 (M75): 메모가 처음 남은 메시지와 끝낸 메시지의 seq
    #[serde(default)]
    pub start_seq: Option<i64>,
    #[serde(default)]
    pub end_seq: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct Notebook {
    pub live: Vec<LiveNote>,
    pub ended: Vec<EndedNote>,
}

impl Notebook {
    /// 메모 하나를 차례대로 적용: `goal`·`rule`은 식별자별 최신(`done`이면 끝냄), `turn`은 쌓는다
    pub fn apply(&mut self, note: &Note, message_id: Option<&str>, seq: Option<i64>, order: Option<usize>, pins: &HashSet<String>) {
        let id = note.ident();
        if let Some(reason) = note.done {
            if let Some(i) = self.live.iter().position(|n| n.note.kind != NoteKind::Turn && n.note.ident() == id) {
                let old = self.live.remove(i);
                self.ended.push(EndedNote {
                    note: old.note,
                    reason,
                    into: note.into.clone(),
                    message_id: message_id.map(str::to_string),
                    ended_at: note.updated_at,
                    memory_node_id: None,
                    start_seq: old.seq,
                    end_seq: seq,
                });
            }
            return;
        }
        if note.kind != NoteKind::Turn {
            self.live.retain(|n| n.note.ident() != id);
            self.ended.retain(|e| e.note.ident() != id);
        }
        self.live.push(LiveNote {
            note: note.clone(),
            message_id: message_id.map(str::to_string),
            seq,
            order,
            pinned: pins.contains(&id),
        });
    }

    /// `done`에 kind가 없을 때: 그 키로 살아 있는 목표·규칙이 하나뿐이면 그것
    fn kind_for_key(&self, key: &str) -> Option<NoteKind> {
        let mut kinds = self
            .live
            .iter()
            .filter(|n| n.note.kind != NoteKind::Turn && n.note.key == key)
            .map(|n| n.note.kind);
        let first = kinds.next()?;
        kinds.next().is_none().then_some(first)
    }

    fn has(&self, id: &str) -> bool {
        self.live.iter().any(|n| n.note.ident() == id)
    }
}

/// 새 답변의 메모 거르기. `book` = 이 답변 앞까지의 메모. 받은 것은 id·시각을 붙인 저장용
pub fn filter(raws: &[RawNote], book: &Notebook, now: i64) -> (Vec<Note>, Vec<DroppedNote>) {
    let mut kept: Vec<Note> = vec![];
    let mut dropped = vec![];
    let mut seen = book.clone();
    let mut turn_taken = false;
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
        let p = match parse(raw) {
            Ok(p) => p,
            Err(reason) => {
                dropped.push(drop(reason));
                continue;
            }
        };
        let kind = match p.kind.or_else(|| seen.kind_for_key(&p.key)) {
            Some(k) => k,
            None => {
                dropped.push(drop(if seen.live.iter().any(|n| n.note.key == p.key) {
                    "no_kind"
                } else {
                    "unknown_key"
                }));
                continue;
            }
        };
        let id = ident(kind, &p.key);
        if p.done.is_some() {
            if !seen.has(&id) {
                dropped.push(drop("unknown_key"));
                continue;
            }
        } else if kind == NoteKind::Turn {
            if seen.has(&id) {
                dropped.push(drop("repeat_event"));
                continue;
            }
            if turn_taken {
                dropped.push(drop("one_turn"));
                continue;
            }
            turn_taken = true;
        } else {
            let same = compact(&p.text);
            if seen.live.iter().any(|n| n.note.ident() == id && compact(&n.note.text) == same) {
                dropped.push(drop("repeat"));
                continue;
            }
        }
        let note = Note {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            key: p.key,
            text: p.text,
            source: NoteSource::Ai,
            created_at: now,
            updated_at: now,
            done: p.done,
            into: p.into,
            anchor_seq: None,
            edited: false,
        };
        seen.apply(&note, None, None, None, &HashSet::new());
        kept.push(note);
    }
    (kept, dropped)
}

/// 메시지 meta의 메모 (형식이 맞지 않는 항목은 건너뜀)
pub fn notes_of(meta: Option<&Value>) -> Vec<Note> {
    meta.and_then(|m| m.get(META_KEY))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

/// 직접 쓴 메모 (대화 meta `manualNotes`, 배열 차례 그대로)
pub fn manual_of(meta: Option<&Value>) -> Vec<Note> {
    meta.and_then(|m| m.get(MANUAL_KEY))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

/// 고정한 식별자들
pub fn pins_of(meta: Option<&Value>) -> HashSet<String> {
    meta.and_then(|m| m.get(PINNED_KEY))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// 이 대화의 메모. 보이는 메시지 seq 차례대로, 직접 쓴 메모는 `anchorSeq` 메시지 뒤에. `exclude` 메시지는 빼고
pub async fn collect(db: &SqlitePool, conv: &Conversation, exclude: Option<&str>) -> crate::error::Result<Notebook> {
    let rows: Vec<(String, i64, Option<String>)> = sqlx::query_as(
        "SELECT id, seq, meta FROM messages
         WHERE conversation_id = ? AND meta LIKE '%\"memoryNotes\"%' ORDER BY seq",
    )
    .bind(&conv.id)
    .fetch_all(db)
    .await?;
    let pins = pins_of(conv.meta.as_ref());
    let mut manual: Vec<(usize, Note)> = manual_of(conv.meta.as_ref()).into_iter().enumerate().collect();
    manual.sort_by_key(|(i, m)| (m.anchor_seq.unwrap_or(i64::MAX), *i));
    let mut manual = manual.into_iter().peekable();
    let mut book = Notebook::default();
    for (id, seq, meta) in rows {
        if exclude == Some(id.as_str()) {
            continue;
        }
        let meta: Option<Value> = meta.and_then(|m| serde_json::from_str(&m).ok());
        if crate::service::chat::context_manager::is_hidden(meta.as_ref()) {
            continue;
        }
        while let Some((i, m)) = manual.next_if(|(_, m)| m.anchor_seq.unwrap_or(i64::MAX) < seq) {
            book.apply(&m, None, m.anchor_seq, Some(i), &pins);
        }
        for n in notes_of(meta.as_ref()) {
            book.apply(&n, Some(&id), Some(seq), None, &pins);
        }
    }
    for (i, m) in manual {
        book.apply(&m, None, m.anchor_seq, Some(i), &pins);
    }
    mark_moved(&mut book, &moved_of(conv.meta.as_ref()));
    Ok(book)
}

/// 대화 meta: 장기기억으로 옮긴 메모 (메모 id → 장기기억 노드 id, M74)
pub const MOVED_KEY: &str = "notesToMemory";
/// 블록에 남겨 두는 최근 전환점 수 — 넘치는 오래된 것은 장기기억으로 옮긴다 (M74)
pub const KEEP_TURNS: usize = 8;

pub fn moved_of(meta: Option<&Value>) -> std::collections::HashMap<String, String> {
    meta.and_then(|m| m.get(MOVED_KEY))
        .and_then(Value::as_object)
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// 옮긴 전환점은 살아 있는 메모에서 빼 `ended`(moved)로, 옮긴 목표는 끝난 기록에 노드를 단다
fn mark_moved(book: &mut Notebook, moved: &std::collections::HashMap<String, String>) {
    if moved.is_empty() {
        return;
    }
    let mut kept = Vec::with_capacity(book.live.len());
    for n in std::mem::take(&mut book.live) {
        match moved.get(&n.note.id) {
            Some(node) if n.note.kind == NoteKind::Turn => book.ended.push(EndedNote {
                ended_at: n.note.updated_at,
                start_seq: n.seq,
                end_seq: n.seq,
                note: n.note,
                reason: EndReason::Moved,
                into: None,
                message_id: n.message_id,
                memory_node_id: Some(node.clone()),
            }),
            _ => kept.push(n),
        }
    }
    book.live = kept;
    for e in &mut book.ended {
        if e.memory_node_id.is_none() {
            e.memory_node_id = moved.get(&e.note.id).cloned();
        }
    }
}

/// 장기기억으로 옮길 메모 (M74): 끝난(이룸·실패·포기) 목표, 그리고 AI가 남긴 전환점 중 최근 `KEEP_TURNS`개 밖의 오래된 것.
/// 돌려주는 것 = (메모, 시작 턴, 끝 턴, 덧붙일 말) — 턴은 메모를 남긴·끝낸 메시지의 seq (M75)
pub type MoveItem = (Note, Option<i64>, Option<i64>, Option<&'static str>);

pub fn to_move(book: &Notebook) -> Vec<MoveItem> {
    let mut out = vec![];
    for e in &book.ended {
        if e.note.kind != NoteKind::Goal || e.memory_node_id.is_some() || e.note.text.trim().is_empty() {
            continue;
        }
        let tail = match e.reason {
            EndReason::Completed => None,
            EndReason::Failed => Some("(failed)"),
            EndReason::Abandoned => Some("(abandoned)"),
            _ => continue,
        };
        out.push((e.note.clone(), e.start_seq.or(e.note.anchor_seq), e.end_seq, tail));
    }
    let mut turns: Vec<&LiveNote> = book.live.iter().filter(|n| n.note.kind == NoteKind::Turn && n.order.is_none()).collect();
    turns.sort_by_key(|n| (n.seq.unwrap_or(i64::MAX), n.note.created_at));
    let over = turns.len().saturating_sub(KEEP_TURNS);
    for n in turns.into_iter().take(over) {
        out.push((n.note.clone(), n.seq, n.seq, None));
    }
    out
}

/// 끝난 목표·밀려난 전환점을 장기기억의 끝난 사건으로 옮긴다 (M74, 답변을 저장한 뒤. 기억 그래프 플러그인이 켜졌을 때만, AI 호출 없음)
pub async fn move_to_memory(app: &AppHandle, db: &SqlitePool, conversation_id: &str) {
    if !plugins::is_enabled(app, plugins::id::MEMORY_GRAPH) {
        return;
    }
    let Ok(conv) = crate::db::conversation::get_conversation(db, conversation_id).await else {
        return;
    };
    if !enabled(app, &conv) {
        return;
    }
    let Ok(book) = collect(db, &conv, None).await else { return };
    let todo = to_move(&book);
    if todo.is_empty() {
        return;
    }
    let Ok(ctx) = crate::service::memory_graph::extract::load_conversation_context(db, conversation_id).await else {
        return;
    };
    let mut moved = serde_json::Map::new();
    for (note, from, until, tail) in todo {
        let content = match tail {
            Some(t) => format!("{} {t}", note.text.trim()),
            None => note.text.trim().to_string(),
        };
        let input = crate::service::memory_graph::repo::CreateNodeInput {
            character_id: ctx.character_id.clone(),
            persona_id: ctx.persona_id.clone(),
            conversation_id: Some(ctx.conversation_id.clone()),
            game_session_id: None,
            origin_scope: ctx.scope,
            frame: crate::service::memory_graph::MemoryFrame::Story,
            dedupe_key: None,
            promotion: crate::service::memory_graph::PromotionState::Local,
            node_type: crate::service::memory_graph::MemoryType::Event,
            subject_type: crate::service::memory_graph::MemorySubjectType::Event,
            content,
            keywords: vec![],
            source_refs: vec![],
            created_source_seq: None,
            importance: if note.kind == NoteKind::Goal { 0.7 } else { 0.6 },
            confidence_level: crate::service::memory_graph::ConfidenceLevel::Explicit,
            valid_from_real: None,
            valid_until_real: None,
            valid_from_story: None,
            valid_until_story: None,
            expires_at_real: None,
            valid_from_seq: from,
            valid_until_seq: match (from, until) {
                (Some(f), Some(u)) => Some(u.max(f)),
                (f, u) => u.or(f),
            },
            expires_at_seq: None,
            event_status: Some(crate::service::memory_graph::EventStatus::Done),
            decay: 0.0,
            pinned: false,
            locked: false,
            origin: crate::service::memory_graph::NodeOrigin::Auto,
        };
        match crate::service::memory_graph::repo::create_node(db, input).await {
            Ok(node) => {
                moved.insert(note.id.clone(), Value::String(node.id));
            }
            Err(e) => eprintln!("[ai_notes] 장기기억으로 옮기지 못함: {e}"),
        }
    }
    if !moved.is_empty() {
        let _ = crate::db::chat_ui::patch_conversation_meta(db, conversation_id, &serde_json::json!({ MOVED_KEY: moved })).await;
    }
}

/// 지운 장기기억으로 옮겼던 메모는 옮김 기록을 지운다 — 다음 답변 뒤 다시 옮긴다 (M76)
pub async fn forget_moved(db: &SqlitePool, conversation_id: &str, removed: &[String]) {
    if removed.is_empty() {
        return;
    }
    let Ok(conv) = crate::db::conversation::get_conversation(db, conversation_id).await else {
        return;
    };
    let moved = moved_of(conv.meta.as_ref());
    if !moved.values().any(|n| removed.contains(n)) {
        return;
    }
    let kept: serde_json::Map<String, Value> = moved
        .into_iter()
        .filter(|(_, n)| !removed.contains(n))
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    // json_patch는 합치므로 통째로 지운 뒤 남은 것을 다시 넣는다
    let _ = crate::db::chat_ui::patch_conversation_meta(db, conversation_id, &serde_json::json!({ MOVED_KEY: null })).await;
    if !kept.is_empty() {
        let _ = crate::db::chat_ui::patch_conversation_meta(db, conversation_id, &serde_json::json!({ MOVED_KEY: kept })).await;
    }
}

/// 이 대화의 지금 단기기억 줄 (블록 예산 그대로)
pub async fn live_lines(db: &SqlitePool, conv: &Conversation) -> Vec<String> {
    let Ok(book) = collect(db, conv, None).await else { return vec![] };
    let (picked, _) = pick_for_block(&book.live, &HashSet::new());
    picked.iter().map(|n| line(&n.note)).collect()
}

/// Transfer only the other participant's unrepresented short-term notes.
pub async fn push_linked_block(
    app: &AppHandle,
    db: &SqlitePool,
    conv: &Conversation,
    preset: &crate::service::app_prompts::PresetPrompts,
    dynamic_rules: &mut Vec<String>,
    window: &HashSet<String>,
    notes: &mut Vec<String>,
) {
    let Ok(rooms) = crate::service::chat::link::related(db, conv).await else {
        return;
    };
    for other in rooms {
        if !enabled(app, &other) {
            continue;
        }
        let Ok(book) = collect(db, &other, None).await else { continue };
        let (picked, _) = pick_for_block(&book.live, window);
        let mut lines = Vec::new();
        for n in picked {
            if !notes.iter().any(|text| similarity(text, &n.note.text) >= SIMILAR) {
                lines.push(line(&n.note));
                notes.push(n.note.text.clone());
            }
        }
        if !lines.is_empty() {
            dynamic_rules.push(crate::service::app_prompts::memory_notes_linked(preset, &other.title, &lines.join("\n")));
            break;
        }
    }
}

/// SNS 새로고침 (M74): 계정마다 폰 주인과의 메신저 대화의 단기기억 (없으면 None)
pub async fn sns_digest(
    app: &AppHandle,
    db: &SqlitePool,
    owner: crate::db::phone::Who<'_>,
    host: Option<&str>,
    accounts: &[crate::service::sns::Account],
    preset: &crate::service::app_prompts::PresetPrompts,
) -> Option<String> {
    if !setting_on(app) {
        return None;
    }
    let mut parts = vec![];
    // 대화방 피드는 그 대화방의 단기기억 하나
    if let Some(h) = host {
        if let Ok(conv) = crate::db::conversation::get_conversation(db, h).await {
            if enabled(app, &conv) {
                let lines = live_lines(db, &conv).await;
                if !lines.is_empty() {
                    parts.push(lines.join("\n"));
                }
            }
        }
    }
    for a in accounts {
        let Some(conv_id) = crate::service::sns_link::chat_with(db, owner, host, a).await else {
            continue;
        };
        let Ok(conv) = crate::db::conversation::get_conversation(db, &conv_id).await else {
            continue;
        };
        if !enabled(app, &conv) {
            continue;
        }
        let lines = live_lines(db, &conv).await;
        if !lines.is_empty() {
            parts.push(format!("<notes with=\"{}\">\n{}\n</notes>", a.name, lines.join("\n")));
        }
    }
    let source = if host.is_some() {
        "the main chat and these messenger chats"
    } else {
        "these messenger chats"
    };
    (!parts.is_empty()).then(|| crate::service::app_prompts::memory_notes_linked(preset, source, &parts.join("\n")))
}

/// `[Notes]` 블록 전체 토큰 상한
pub const BLOCK_TOKENS: usize = 600;
/// 그중 `goal`·`rule` 상한 (나머지 최소 150은 `turn` 몫)
pub const STATE_TOKENS: usize = 450;

fn line(n: &Note) -> String {
    format!("- [{}|{}] {}", n.kind.as_str(), n.key, n.text)
}

/// 블록에 넣을 메모 고르기.
/// - 원문이 아직 프롬프트 대화 기록(`window`)에 있는 `turn`은 뺀다 (같은 사건을 두 번 넣지 않게).
/// - 고정은 기억 탭에서 찾기 쉽게 하는 표시일 뿐 여기에는 영향이 없다.
/// - 예산은 직접 쓴 것(정한 차례) → `goal`·`rule`(최근 갱신부터, 450까지) → `turn`(최신부터, 남은 600까지) 차례로 쓴다.
/// - 내보내는 차례: 직접 쓴 것(정한 차례) → goal → rule(각각 갱신이 오래된 것부터) → turn(시간순).
pub fn pick_for_block<'a>(live: &'a [LiveNote], window: &HashSet<String>) -> (Vec<&'a LiveNote>, usize) {
    use crate::service::prompt::token::count_tokens;
    let in_window = |n: &LiveNote| n.note.kind == NoteKind::Turn && n.message_id.as_ref().is_some_and(|m| window.contains(m));
    let mut used = 0;
    let mut picked: Vec<&LiveNote> = vec![];
    let mut left_out = 0;
    let mut take = |n: &'a LiveNote, cap: usize, picked: &mut Vec<&'a LiveNote>| {
        let t = count_tokens(&line(&n.note));
        if used + t > cap {
            left_out += 1;
        } else {
            used += t;
            picked.push(n);
        }
    };
    let mut manual: Vec<&LiveNote> = live.iter().filter(|n| n.order.is_some()).collect();
    manual.sort_by_key(|n| n.order);
    let ai = |f: &dyn Fn(&LiveNote) -> bool| -> Vec<&'a LiveNote> {
        let mut v: Vec<&LiveNote> = live.iter().filter(|n| n.order.is_none() && f(n)).collect();
        v.sort_by_key(|n| std::cmp::Reverse((n.note.updated_at, n.seq)));
        v
    };
    for n in manual.into_iter().filter(|n| !in_window(n)) {
        take(n, BLOCK_TOKENS, &mut picked);
    }
    for n in ai(&|n| n.note.kind != NoteKind::Turn) {
        take(n, STATE_TOKENS, &mut picked);
    }
    for n in ai(&|n| n.note.kind == NoteKind::Turn) {
        if in_window(n) {
            continue;
        }
        take(n, BLOCK_TOKENS, &mut picked);
    }
    let rank = |n: &LiveNote| match (n.order, n.note.kind) {
        (Some(_), _) => 0,
        (None, NoteKind::Goal) => 1,
        (None, NoteKind::Rule) => 2,
        (None, NoteKind::Turn) => 3,
    };
    picked.sort_by_key(|n| match n.note.kind {
        NoteKind::Turn if n.order.is_none() => (rank(n), n.order.unwrap_or(0), n.seq.unwrap_or(i64::MAX), n.note.created_at),
        _ => (rank(n), n.order.unwrap_or(0), n.note.updated_at, n.seq.unwrap_or(i64::MAX)),
    });
    (picked, left_out)
}

/// `[Notes]` 블록과 그 안의 메모 글들 (메모가 없으면 None)
pub fn block(live: &[LiveNote], window: &HashSet<String>, preset: &crate::service::app_prompts::PresetPrompts) -> Option<(String, Vec<String>)> {
    let (picked, left_out) = pick_for_block(live, window);
    if picked.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = picked.iter().map(|n| line(&n.note)).collect();
    if left_out > 0 {
        lines.push(format!("(+{left_out} older notes not shown)"));
    }
    let texts = picked.iter().map(|n| n.note.text.clone()).collect();
    Some((crate::service::app_prompts::memory_notes_block(preset, &lines.join("\n")), texts))
}

/// 블록을 `dynamic_rules`에 넣는다 (`enrich_shared_context` 한 곳에서만 부른다). 다시 생성은 바꿀 답변(`exclude`)의 메모를 뺀다.
/// 돌려주는 것 = 블록에 든 메모 글 (그래프 회상이 같은 내용을 빼는 데 씀)
pub async fn push_block(
    db: &SqlitePool,
    conv: &Conversation,
    exclude: Option<&str>,
    window: &HashSet<String>,
    preset: &crate::service::app_prompts::PresetPrompts,
    dynamic_rules: &mut Vec<String>,
) -> Vec<String> {
    let Ok(book) = collect(db, conv, exclude).await else { return vec![] };
    match block(&book.live, window, preset) {
        Some((b, texts)) => {
            dynamic_rules.push(b);
            texts
        }
        None => vec![],
    }
}

/// 메모를 답변 끝 태그 모양으로 (대화 기록에 다시 붙일 때)
pub fn tag(n: &Note) -> String {
    match n.done {
        Some(r) => {
            let into = n.into.as_ref().map(|k| format!(" into=\"{k}\"")).unwrap_or_default();
            format!("<note kind=\"{}\" key=\"{}\" done=\"{}\"{into}/>", n.kind.as_str(), n.key, r.as_str())
        }
        None => format!("<note kind=\"{}\" key=\"{}\">{}</note>", n.kind.as_str(), n.key, n.text),
    }
}

/// 대화 기록의 AI 답변 끝에 그 답변이 남긴 메모 태그를 붙인다 (`notes`: 메시지 id → 메모).
/// 마지막 항목이 AI 답변이면(이어 쓰기) 건드리지 않는다 — 이어 쓸 글 뒤에 태그가 오면 안 되므로
pub fn attach(history: &mut [crate::models::ai_service::HistoryItem], notes: &std::collections::HashMap<String, Vec<Note>>) {
    let last = history.len().checked_sub(1);
    for (i, h) in history.iter_mut().enumerate() {
        if crate::models::ai_service::PromptRole::from_history(&h.role) != crate::models::ai_service::PromptRole::Assistant || Some(i) == last {
            continue;
        }
        let Some(list) = h.message_id.as_ref().and_then(|id| notes.get(id)).filter(|l| !l.is_empty()) else {
            continue;
        };
        let tags: Vec<String> = list.iter().map(tag).collect();
        h.content = format!(
            "{}

{}",
            h.content.trim_end(),
            tags.join(
                "
"
            )
        );
    }
}

/// 프롬프트로 보낼 대화 기록에 메모 태그를 다시 붙인다 (저장한 글은 그대로). 규칙을 넣을 때만 부른다.
/// 태그는 저장할 때 떼어 내므로, 그냥 두면 모델이 메모 없는 답변만 보고 따라 해서 규칙을 무시하게 된다.
/// 메시지마다 붙는 글이 매 턴 같아서 앞부분 캐시는 깨지지 않는다
pub async fn attach_to_history(db: &SqlitePool, conversation_id: &str, history: &mut [crate::models::ai_service::HistoryItem]) {
    let rows: Vec<(String, Option<String>)> = match sqlx::query_as("SELECT id, meta FROM messages WHERE conversation_id = ? AND meta LIKE '%\"memoryNotes\"%'")
        .bind(conversation_id)
        .fetch_all(db)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[ai_notes] 대화 기록에 메모를 붙이지 못함: {e}");
            return;
        }
    };
    let notes: std::collections::HashMap<String, Vec<Note>> = rows
        .into_iter()
        .map(|(id, meta)| (id, notes_of(meta.and_then(|m| serde_json::from_str(&m).ok()).as_ref())))
        .collect();
    attach(history, &notes);
}

/// 메모를 남기는 규칙 (보내기·다시 생성·이어 쓰기·미리보기에서만, 대필·/gen에는 넣지 않음)
pub fn rule(char_name: &str, user_name: &str, preset: &crate::service::app_prompts::PresetPrompts) -> String {
    crate::service::app_prompts::memory_notes_rule(char_name, user_name, preset)
}

// ── 기억 탭 (M49-7·13): 보기·고치기·지우기·고정·직접 더하기·순서. AI 호출 없음, 플러그인이 꺼져도 열려 있다(데이터 통제권) ──

/// 기억 탭의 메모 한 줄
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AiNoteRow {
    pub live: LiveNote,
    /// 지금 [Notes] 블록에 들어가나 (예산 밖이거나 대화 기록에 원문이 있으면 false)
    pub in_block: bool,
    /// 같은 종류의 비슷한 메모 id (버리지 않고 알려만 준다)
    pub similar_to: Option<String>,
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
    /// 끝난 목표·규칙 (최근 것부터 최대 30개)
    pub ended: Vec<EndedNote>,
    /// 최근 것부터 최대 30개
    pub dropped: Vec<DroppedRow>,
}

/// 기억 탭에 보일 것. "블록에 드나"는 대화 기록 창을 모르므로(보낼 때 정해짐) 예산만 본다
pub async fn view(db: &SqlitePool, conv: &Conversation) -> crate::error::Result<AiNotesView> {
    let book = collect(db, conv, None).await?;
    let (picked, _) = pick_for_block(&book.live, &HashSet::new());
    let notes = book
        .live
        .iter()
        .map(|n| AiNoteRow {
            live: n.clone(),
            in_block: picked.iter().any(|p| std::ptr::eq(*p, n)),
            similar_to: book
                .live
                .iter()
                .find(|o| o.note.id != n.note.id && o.note.kind == n.note.kind && similarity(&o.note.text, &n.note.text) >= SIMILAR)
                .map(|o| o.note.id.clone()),
        })
        .collect();
    let mut ended = book.ended;
    ended.reverse();
    ended.truncate(30);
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
    Ok(AiNotesView { notes, ended, dropped })
}

/// 메모 한 개 고치기(`text` Some)·지우기(None) — id로. 메시지의 지금 메모와 지금 스와이프의 메모를 함께
pub fn edit_in_meta(meta: &mut Value, note_id: &str, text: Option<&str>, now: i64) -> bool {
    let text = text.map(normalize_text);
    let mut changed = false;
    let mut edit = |v: &mut Value| {
        let Some(arr) = v.get_mut(META_KEY).and_then(Value::as_array_mut) else {
            return;
        };
        let before = arr.len();
        match &text {
            Some(t) => {
                for item in arr.iter_mut().filter(|i| i.get("id").and_then(Value::as_str) == Some(note_id)) {
                    if item.get("text").and_then(Value::as_str) != Some(t.as_str()) {
                        item["text"] = Value::String(t.clone());
                        item["updatedAt"] = Value::from(now);
                        item["edited"] = Value::Bool(true);
                        changed = true;
                    }
                }
            }
            None => arr.retain(|i| i.get("id").and_then(Value::as_str) != Some(note_id)),
        }
        changed |= arr.len() != before;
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

/// 직접 쓴 메모 고치기·지우기 (id로)
pub fn edit_manual(list: &mut Vec<Note>, note_id: &str, text: Option<&str>, now: i64) -> bool {
    match text {
        Some(t) => {
            let t = normalize_text(t);
            let mut changed = false;
            for m in list.iter_mut().filter(|m| m.id == note_id && m.text != t) {
                m.text = t.clone();
                m.updated_at = now;
                changed = true;
            }
            changed
        }
        None => {
            let before = list.len();
            list.retain(|m| m.id != note_id);
            list.len() != before
        }
    }
}

/// 직접 쓴 메모 차례 바꾸기 (한 칸 위·아래)
pub fn move_manual(list: &mut [Note], note_id: &str, up: bool, pins: &HashSet<String>) -> bool {
    let Some(i) = list.iter().position(|m| m.id == note_id) else { return false };
    // 기억 탭은 고정한 것을 따로 위에 모아 보이므로, 같은 칸(고정 여부가 같은 것)의 이웃과 바꾼다
    let pinned = pins.contains(&list[i].ident());
    let same = |j: &usize| pins.contains(&list[*j].ident()) == pinned;
    let j = if up { (0..i).rev().find(same) } else { (i + 1..list.len()).find(same) };
    match j {
        Some(j) => {
            list.swap(i, j);
            true
        }
        None => false,
    }
}

/// 직접 쓴 메모 만들기. 키는 정리하고, 비면(한글 키 등) 글이나 id에서 만든다. 언어 제한 없음
pub fn new_manual(kind: NoteKind, key: &str, text: &str, anchor_seq: i64, now: i64) -> Result<Note, &'static str> {
    let text = normalize_text(text);
    if text.is_empty() {
        return Err("empty");
    }
    let id = uuid::Uuid::new_v4().to_string();
    let key = Some(normalize_key(key))
        .filter(|k| !k.is_empty())
        .or_else(|| Some(key_from_text(&text)).filter(|k| !k.is_empty()))
        .unwrap_or_else(|| format!("user-{}", &id[..8]));
    Ok(Note {
        id,
        kind,
        key,
        text,
        source: NoteSource::User,
        created_at: now,
        updated_at: now,
        done: None,
        into: None,
        anchor_seq: Some(anchor_seq),
        edited: false,
    })
}

/// 고정 켜기·끄기 (식별자 목록을 고친다)
pub fn set_pinned(meta: Option<&Value>, id: &str, pinned: bool) -> Vec<String> {
    let mut pins: Vec<String> = meta
        .and_then(|m| m.get(PINNED_KEY))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    pins.retain(|p| p != id);
    if pinned {
        pins.push(id.to_string());
    }
    pins
}

/// 분기: 직접 쓴 메모 중 분기 지점(seq) 이하에 쓴 것만 남긴 목록 (새 대화 meta에 덮어쓴다)
pub fn manual_for_branch(meta: Option<&Value>, branch_seq: i64) -> Vec<Note> {
    manual_of(meta).into_iter().filter(|m| m.anchor_seq.unwrap_or(0) <= branch_seq).collect()
}

#[cfg(test)]
#[path = "ai_notes_tests.rs"]
mod tests;
