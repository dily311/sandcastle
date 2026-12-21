//! SillyTavern `.jsonl` chat log parser and exporter with full swipe preservation.

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_CHAT_LINES: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernChatHeader {
    pub user_name: String,
    pub character_name: String,
    pub create_date: Option<String>,
    pub chat_metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernChatMessage {
    pub name: String,
    pub is_user: bool,
    pub is_system: bool,
    pub send_date: Option<String>,
    pub mes: String,
    pub swipes: Vec<String>,
    pub swipe_id: usize,
    pub at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TavernChatLog {
    pub header: TavernChatHeader,
    pub messages: Vec<TavernChatMessage>,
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
        if mes.is_empty() && obj.get("swipes").and_then(Value::as_array).is_none_or(Vec::is_empty) {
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
        let send_date = obj
            .get("send_date")
            .and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string())));
        let at_ms = obj
            .get("send_date")
            .and_then(Value::as_i64)
            .or_else(|| obj.get("at_ms").and_then(Value::as_i64));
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
        messages.push(TavernChatMessage {
            name,
            is_user,
            is_system,
            send_date,
            mes: active_mes,
            swipes,
            swipe_id,
            at_ms,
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
            "extra": {},
        });
        if msg.swipes.len() > 1 {
            obj["swipes"] = json!(msg.swipes);
            obj["swipe_id"] = json!(msg.swipe_id);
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
        assert_eq!(reparsed.messages[0].swipes, vec!["Greeting A", "Greeting B"]);
        assert_eq!(reparsed.messages[0].swipe_id, 1);
    }
}
