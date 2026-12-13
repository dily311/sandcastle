use serde::{Deserialize, Serialize};
use serde_json::Value;

mod card;
mod preset;
mod quick_reply;
mod regex;
mod worldinfo;

pub use card::{parse_card, Card};
pub use preset::{parse_preset, Preset, PromptBlock};
pub use quick_reply::{parse_quick_replies, QuickReplies, QuickReply, QuickReplySet};
pub use regex::{
    parse_regex_scripts, MacroMode, RegexPlacement, RegexScript, RegexScripts, RegexTarget,
};
pub use worldinfo::{parse_lorebook, LoreEntry, Lorebook};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("JSON 해석 실패: {0}")]
    Json(#[from] serde_json::Error),
    #[error("카드 데이터 base64 해석 실패: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("PNG 청크가 손상되었습니다")]
    InvalidChunk,
    #[error("PNG에 캐릭터 카드 데이터(chara/ccv3)가 없습니다")]
    MissingCard,
    #[error("캐릭터 이름이 없습니다")]
    MissingName,
    #[error("지원하지 않는 SillyTavern 형식입니다")]
    InvalidFormat,
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Global,
    Character,
    Preset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Character,
    Preset,
    Regex,
    QuickReply,
    WorldInfo,
}

pub fn detect(bytes: &[u8]) -> Result<Kind> {
    if card::is_png(bytes) {
        card::png_json(bytes)?;
        return Ok(Kind::Character);
    }
    kind(&serde_json::from_slice(bytes)?)
}

fn kind(json: &Value) -> Result<Kind> {
    let has = |k: &str| json.get(k).is_some();
    let kind = if as_str(json, "spec").is_some_and(|s| s.starts_with("chara_card"))
        || (has("name") && (has("first_mes") || has("mes_example") || has("personality")))
    {
        Kind::Character
    } else if has("prompts") || has("prompt_order") {
        Kind::Preset
    } else if has("findRegex")
        || json
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().any(|v| v.get("findRegex").is_some()))
    {
        Kind::Regex
    } else if json.get("qrList").is_some_and(Value::is_array)
        || quick_reply::is_single_qr(json)
        || json.as_array().is_some_and(|a| {
            !a.is_empty()
                && a.iter().all(|v| {
                    v.get("qrList").is_some_and(Value::is_array) || quick_reply::is_single_qr(v)
                })
        })
    {
        Kind::QuickReply
    } else if has("entries") {
        Kind::WorldInfo
    } else {
        return Err(Error::InvalidFormat);
    };
    Ok(kind)
}

fn read_json(bytes: &[u8], expected: Kind) -> Result<Value> {
    let json = serde_json::from_slice(bytes)?;
    if kind(&json)? != expected {
        return Err(Error::InvalidFormat);
    }
    Ok(json)
}

fn as_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// 문자열 배열 (문자열 하나면 그 하나, 그 외 무시)
fn str_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        _ => vec![],
    }
}
