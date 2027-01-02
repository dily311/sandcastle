//! SillyTavern `.jsonl` chat log parser and exporter with full swipe preservation.

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const MAX_CHAT_LINES: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernChatHeader {
    pub user_name: String,
    pub character_name: String,
    pub create_date: Option<String>,
    pub chat_metadata: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernChatMessage {
    pub name: String,
    pub is_user: bool,
    pub is_system: bool,
    pub send_date: Option<String>,
    pub mes: String,
    pub swipes: Vec<String>,
    pub swipe_id: usize,
    pub at_ms: Option<i64>,
    pub reasoning: Option<String>,
    /// What else came with each swipe, `reasoning` left out. Extensions keep their values here.
    pub extras: Vec<Map<String, Value>>,
}

fn extra_of(holder: &Value) -> Map<String, Value> {
    let mut extra = holder["extra"].as_object().cloned().unwrap_or_default();
    extra.remove("reasoning");
    extra
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TavernChatLog {
    pub header: TavernChatHeader,
    pub messages: Vec<TavernChatMessage>,
}

/// Handles the spellings SillyTavern has used: `2024-05-01T13:05:09.120Z`,
/// `2024-5-1@13h5m9s`, `2024-5-1 @13h 5m 9s 120ms`, and `May 1, 2024 1:05pm`.
/// Zones are ignored because story time is a wall clock.
fn parse_send_date(raw: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let text = raw.trim().to_ascii_lowercase();
    if let Ok(ms) = text.parse::<i64>() {
        return Some(ms);
    }
    let numbers: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map_while(|s| s.parse().ok())
        .collect();
    let at = |i: usize| numbers.get(i).copied();
    let named = MONTHS
        .iter()
        .position(|m| text.starts_with(m))
        .map(|m| m as i64 + 1);
    let (year, month, day, mut hour, minute, second, ms) = match named {
        Some(month) => (at(1)?, month, at(0)?, at(2)?, at(3)?, 0, 0),
        None => (
            at(0)?,
            at(1)?,
            at(2)?,
            at(3)?,
            at(4)?,
            at(5).unwrap_or(0),
            at(6).filter(|n| *n < 1000).unwrap_or(0),
        ),
    };
    if named.is_some() {
        hour = hour % 12 + if text.ends_with("pm") { 12 } else { 0 };
    }
    let valid = (1970..10_000).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..=60).contains(&second);
    // Days since 1970 in the proleptic Gregorian calendar, with years starting in March.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    valid.then_some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + ms)
}

pub fn parse_chat_jsonl(bytes: &[u8]) -> Result<TavernChatLog> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TavernError::Invalid)?;
    let mut header: Option<TavernChatHeader> = None;
    let mut messages = Vec::new();

    for (line_idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        if messages.len() >= MAX_CHAT_LINES {
            return Err(TavernError::Limit);
        }
        let val: Value = serde_json::from_str(trimmed)?;
        let Some(obj) = val.as_object() else {
            return Err(TavernError::Invalid);
        };
        let is_header_line = line_idx == 0
            && (obj.contains_key("user_name") || obj.contains_key("character_name"))
            && !obj.contains_key("mes");
        if is_header_line {
            header = Some(TavernChatHeader {
                user_name: obj
                    .get("user_name")
                    .and_then(Value::as_str)
                    .unwrap_or("User")
                    .to_owned(),
                character_name: obj
                    .get("character_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Character")
                    .to_owned(),
                create_date: obj
                    .get("create_date")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                chat_metadata: obj
                    .get("chat_metadata")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            });
            continue;
        }

        let mes = obj
            .get("mes")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if mes.is_empty()
            && obj
                .get("swipes")
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty)
        {
            continue;
        }
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let is_user = obj.get("is_user").and_then(Value::as_bool).unwrap_or(false);
        let is_system = obj
            .get("is_system")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let send_date = obj.get("send_date").and_then(|v| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        });
        let at_ms = obj
            .get("send_date")
            .and_then(Value::as_i64)
            .or_else(|| obj.get("at_ms").and_then(Value::as_i64))
            .or_else(|| send_date.as_deref().and_then(parse_send_date));
        let mut swipes: Vec<String> = obj
            .get("swipes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if swipes.is_empty() && !mes.is_empty() {
            swipes.push(mes.clone());
        }
        let raw_swipe_id = obj.get("swipe_id").and_then(Value::as_u64).unwrap_or(0) as usize;
        let swipe_id = if swipes.is_empty() {
            0
        } else {
            raw_swipe_id.min(swipes.len().saturating_sub(1))
        };
        let active_mes = if !mes.is_empty() {
            mes
        } else {
            swipes.get(swipe_id).cloned().unwrap_or_default()
        };
        // The message itself has what belongs to the swipe on screen.
        let mut extras: Vec<_> = (0..swipes.len())
            .map(|i| extra_of(&val["swipe_info"][i]))
            .collect();
        if let Some(shown) = extras.get_mut(swipe_id) {
            *shown = extra_of(&val);
        }
        messages.push(TavernChatMessage {
            extras,
            name,
            is_user,
            is_system,
            send_date,
            mes: active_mes,
            swipes,
            swipe_id,
            at_ms,
            reasoning: obj
                .get("extra")
                .and_then(|extra| extra.get("reasoning"))
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned),
        });
    }

    if messages.is_empty() && header.is_none() {
        return Err(TavernError::Invalid);
    }

    Ok(TavernChatLog {
        header: header.unwrap_or(TavernChatHeader {
            user_name: "User".into(),
            character_name: "Character".into(),
            create_date: None,
            chat_metadata: json!({}),
        }),
        messages,
    })
}

pub fn export_chat_jsonl(log: &TavernChatLog) -> Result<String> {
    let mut lines = Vec::with_capacity(log.messages.len() + 1);
    let header_val = json!({
        "user_name": log.header.user_name,
        "character_name": log.header.character_name,
        "create_date": log.header.create_date.clone().unwrap_or_default(),
        "chat_metadata": log.header.chat_metadata,
    });
    lines.push(serde_json::to_string(&header_val)?);
    for msg in &log.messages {
        let mut obj = json!({
            "name": msg.name,
            "is_user": msg.is_user,
            "is_system": msg.is_system,
            "send_date": msg.send_date.clone().or_else(|| msg.at_ms.map(|n| n.to_string())).unwrap_or_default(),
            "mes": msg.mes,
            "extra": msg.extras.get(msg.swipe_id).cloned().unwrap_or_default(),
        });
        if let Some(reasoning) = &msg.reasoning {
            obj["extra"]["reasoning"] = json!(reasoning);
        }
        if msg.swipes.len() > 1 {
            obj["swipes"] = json!(msg.swipes);
            obj["swipe_id"] = json!(msg.swipe_id);
            let info = (0..msg.swipes.len()).map(|i| {
                let mut extra = msg.extras.get(i).cloned().unwrap_or_default();
                if let Some(reasoning) = msg.reasoning.as_ref().filter(|_| i == msg.swipe_id) {
                    extra.insert("reasoning".into(), json!(reasoning));
                }
                json!({ "send_date": obj["send_date"], "extra": extra })
            });
            obj["swipe_info"] = info.collect();
        }
        lines.push(serde_json::to_string(&obj)?);
    }
    let out = lines.join("\n");
    if out.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_dates_in_every_spelling() {
        let noon = 1_714_568_709_000; // 2024-05-01 13:05:09
        assert_eq!(
            parse_send_date("2024-05-01T13:05:09.120Z"),
            Some(noon + 120)
        );
        assert_eq!(parse_send_date("2024-5-1@13h5m9s"), Some(noon));
        assert_eq!(
            parse_send_date("2024-5-1 @13h 5m 9s 120ms"),
            Some(noon + 120)
        );
        assert_eq!(parse_send_date("May 1, 2024 1:05pm"), Some(noon - 9_000));
        assert_eq!(
            parse_send_date("May 1, 2024 12:05am"),
            Some(noon - 9_000 - 13 * 3_600_000)
        );
        assert_eq!(parse_send_date("1714568709000"), Some(noon));
        assert_eq!(parse_send_date("yesterday"), None);
    }

    #[test]
    fn chat_jsonl_round_trips_header_messages_and_swipes() {
        let sample = concat!(
            "{\"user_name\":\"Player\",\"character_name\":\"Yuna\",\"create_date\":\"2026-12-22\",\"chat_metadata\":{}}\n",
            "{\"name\":\"Yuna\",\"is_user\":false,\"is_system\":false,\"send_date\":1766210400000,\"mes\":\"Greeting B\",\"swipes\":[\"Greeting A\",\"Greeting B\"],\"swipe_id\":1}\n",
            "{\"name\":\"Player\",\"is_user\":true,\"is_system\":false,\"send_date\":1766210460000,\"mes\":\"Hello Yuna!\"}\n"
        );
        let parsed = parse_chat_jsonl(sample.as_bytes()).unwrap();
        assert_eq!(parsed.header.user_name, "Player");
        assert_eq!(parsed.header.character_name, "Yuna");
        assert_eq!(parsed.messages.len(), 2);
        assert_eq!(parsed.messages[0].swipes, vec!["Greeting A", "Greeting B"]);
        assert_eq!(parsed.messages[0].swipe_id, 1);
        assert_eq!(parsed.messages[0].mes, "Greeting B");
        assert!(parsed.messages[1].is_user);

        let exported = export_chat_jsonl(&parsed).unwrap();
        let reparsed = parse_chat_jsonl(exported.as_bytes()).unwrap();
        assert_eq!(reparsed.messages.len(), 2);
        assert_eq!(
            reparsed.messages[0].swipes,
            vec!["Greeting A", "Greeting B"]
        );
        assert_eq!(reparsed.messages[0].swipe_id, 1);
    }

    #[test]
    fn what_other_extensions_wrote_stays_with_its_swipe() {
        let sample = json!({"name":"Yuna","mes":"B","swipes":["A","B"],"swipe_id":1,
            "extra":{"reasoning":"why","tool":{"of":"b"}},
            "swipe_info":[{"extra":{"tool":{"of":"a"}}},{"extra":{"tool":"old"}}]});
        let parsed = parse_chat_jsonl(sample.to_string().as_bytes()).unwrap();
        let again = parse_chat_jsonl(export_chat_jsonl(&parsed).unwrap().as_bytes()).unwrap();
        for log in [&parsed, &again] {
            let msg = &log.messages[0];
            assert_eq!(msg.reasoning.as_deref(), Some("why"));
            assert_eq!(msg.extras[0]["tool"]["of"], "a");
            assert_eq!(
                msg.extras[1],
                *json!({"tool":{"of":"b"}}).as_object().unwrap()
            );
        }
    }
}
