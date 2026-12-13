use crate::{
    as_str,
    quick_reply::{card_quick_replies, map_qr_sets},
    regex::map_regex_scripts,
    str_list,
    worldinfo::map_book,
    Error, Lorebook, QuickReplySet, RegexScript, Result, Scope,
};
use base64::{prelude::BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    pub description: String,
    pub first_message: Option<String>,
    pub alternate_first_message: Vec<String>,
    pub example_dialogue: Option<String>,
    pub system_prompt_override: Option<String>,
    pub creator_notes: Option<String>,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub book: Option<Lorebook>,
    pub regex: Vec<RegexScript>,
    pub quick_replies: Vec<QuickReplySet>,
    pub warnings: Vec<String>,
    pub raw: Value,
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub(crate) fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(SIGNATURE)
}

fn text_chunk<'a>(kind: &[u8], data: &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let mut parts = data.splitn(2, |b| *b == 0);
    let key = parts.next()?;
    let rest = parts.next()?;
    let text = match kind {
        b"tEXt" => rest,
        b"iTXt" => rest.strip_prefix(&[0, 0])?.splitn(3, |b| *b == 0).nth(2)?,
        _ => return None,
    };
    Some((key, text))
}

pub(crate) fn png_json(bytes: &[u8]) -> Result<Value> {
    let mut chunks = bytes.strip_prefix(SIGNATURE).ok_or(Error::InvalidChunk)?;
    let (mut chara, mut ccv3) = (None, None);
    while !chunks.is_empty() {
        let header = chunks.get(..8).ok_or(Error::InvalidChunk)?;
        let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let kind = &header[4..];
        let data = chunks[8..].get(..len).ok_or(Error::InvalidChunk)?;
        chunks = chunks[8..][len..].get(4..).ok_or(Error::InvalidChunk)?;
        if kind == b"IEND" {
            break;
        }
        if matches!(kind, b"tEXt" | b"iTXt") {
            if let Some((key, text)) = text_chunk(kind, data) {
                if key.eq_ignore_ascii_case(b"ccv3") {
                    ccv3 = Some(text)
                } else if key.eq_ignore_ascii_case(b"chara") {
                    chara = Some(text)
                }
            }
        }
    }
    let encoded = ccv3.or(chara).ok_or(Error::MissingCard)?;
    let cleaned: Vec<u8> = encoded
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    Ok(serde_json::from_slice(&BASE64_STANDARD.decode(cleaned)?)?)
}

pub fn parse_card(bytes: &[u8]) -> Result<Card> {
    let card = if is_png(bytes) {
        png_json(bytes)?
    } else {
        serde_json::from_slice(bytes)?
    };
    let data = if card["data"].is_object() && card["spec"].is_string() {
        &card["data"]
    } else {
        &card
    };

    let text = |k: &str| {
        as_str(data, k)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let mut warnings = vec![];

    let name = text("name").ok_or(Error::MissingName)?;

    let mut description = text("description").unwrap_or_default();
    for (key, label) in [("personality", "Personality"), ("scenario", "Scenario")] {
        if let Some(v) = text(key) {
            if !description.is_empty() {
                description.push_str("\n\n");
            }
            description.push_str(&format!("[{label}]\n{v}"));
        }
    }
    if text("post_history_instructions").is_some() {
        warnings
            .push("post_history_instructions(기록 뒤 지시)는 지원하지 않아 가져오지 않음".into());
    }
    if as_str(&data["extensions"]["depth_prompt"], "prompt").is_some_and(|s| !s.trim().is_empty()) {
        warnings.push("depth_prompt(캐릭터 노트)는 지원하지 않아 가져오지 않음".into());
    }

    let book = data["character_book"]
        .is_object()
        .then(|| map_book(data["character_book"].clone(), &format!("{name} 로어북")))
        .filter(|b| !b.entries.is_empty());
    if let Some(book) = &book {
        warnings.extend_from_slice(&book.warnings)
    }
    let regex = map_regex_scripts(
        &data["extensions"]["regex_scripts"],
        Scope::Character,
        &mut warnings,
    );
    let quick_replies = map_qr_sets(
        &card_quick_replies(data),
        &format!("{name} QR"),
        Scope::Character,
        &mut warnings,
    );
    let fav_val = |v: &Value| match v {
        Value::Bool(b) => *b,
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => false,
    };
    let favorite =
        fav_val(&data["fav"]) || fav_val(&card["fav"]) || fav_val(&data["extensions"]["fav"]);

    Ok(Card {
        name,
        description,
        first_message: text("first_mes"),
        alternate_first_message: str_list(&data["alternate_greetings"])
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect(),
        example_dialogue: text("mes_example"),
        system_prompt_override: text("system_prompt"),
        creator_notes: text("creator_notes"),
        tags: str_list(&data["tags"]),
        favorite,
        book,
        regex,
        quick_replies,
        warnings,
        raw: card,
    })
}
