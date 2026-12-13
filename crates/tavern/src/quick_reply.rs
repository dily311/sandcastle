use crate::{read_json, Error, Kind, Result, Scope};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickReplies {
    pub sets: Vec<QuickReplySet>,
    pub warnings: Vec<String>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickReplySet {
    pub name: String,
    pub scope: Scope,
    pub sort_order: i64,
    pub auto_send: bool,
    pub items: Vec<QuickReply>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickReply {
    pub label: String,
    pub message: String,
    pub hidden: bool,
    pub raw: Value,
}

pub fn parse_quick_replies(bytes: &[u8], fallback_name: &str) -> Result<QuickReplies> {
    let raw = read_json(bytes, Kind::QuickReply)?;
    let mut warnings = vec![];
    let sets = map_qr_sets(&raw, fallback_name, Scope::Global, &mut warnings);
    Ok(QuickReplies {
        sets,
        warnings,
        raw,
    })
}
pub(crate) fn is_single_qr(json: &Value) -> bool {
    json.get("qrList").is_none() && json.get("message").is_some_and(Value::is_string)
}

fn item(q: &Value) -> Option<QuickReply> {
    let message = q
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let label = [q.get("label"), q.get("title")]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| message.chars().take(20).collect());
    if label.is_empty() && message.trim().is_empty() {
        return None;
    }

    Some(QuickReply {
        raw: q.clone(),
        label,
        message,
        hidden: q["isHidden"].as_bool().unwrap_or(false),
    })
}

const AUTO_KEYS: [&str; 7] = [
    "executeOnStartup",
    "executeOnUser",
    "executeOnAi",
    "executeOnChatChange",
    "executeOnGroupMemberDraft",
    "executeOnNewChat",
    "executeBeforeGeneration",
];

fn has_auto(q: &QuickReply) -> bool {
    AUTO_KEYS.iter().any(|key| q.raw[*key] == true)
}

fn map_qr_set(
    json: &Value,
    fallback_name: &str,
    warnings: &mut Vec<String>,
) -> Result<QuickReplySet> {
    let list = json["qrList"].as_array().ok_or(Error::InvalidFormat)?;
    let items: Vec<_> = list.iter().filter_map(item).collect();
    let auto = items.iter().filter(|q| has_auto(q)).count();
    if auto > 0 {
        warnings.push(format!(
            "자동 실행 설정 {auto}개는 가져오지 않음 — 누를 때만 실행됨"
        ))
    }
    let name = json["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .into();
    Ok(QuickReplySet {
        raw: json.clone(),
        name,
        scope: Scope::Global,
        sort_order: 0,
        auto_send: !json["disableSend"].as_bool().unwrap_or(false),
        items,
    })
}

pub(crate) fn map_qr_sets(
    json: &Value,
    fallback_name: &str,
    scope: Scope,
    warnings: &mut Vec<String>,
) -> Vec<QuickReplySet> {
    let list = json
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(json));
    let mut sets = vec![];
    let mut singles = vec![];
    for (index, entry) in list.iter().enumerate() {
        if is_single_qr(entry) {
            if let Some(q) = item(entry) {
                if has_auto(&q) {
                    warnings.push(format!(
                        "'{}': 자동 실행 설정은 가져오지 않음 — 누를 때만 실행됨",
                        q.label
                    ))
                }
                singles.push(q);
            }
        } else if entry["qrList"].is_array() {
            let name = if json.is_array() {
                format!("{fallback_name} {}", index + 1)
            } else {
                fallback_name.into()
            };
            if let Ok(mut set) = map_qr_set(entry, &name, warnings) {
                set.scope = scope;
                set.sort_order = sets.len() as i64;
                sets.push(set)
            }
        }
    }
    if let Some(first) = singles.first() {
        let name = if !json.is_array() && fallback_name.trim().is_empty() {
            first.label.clone()
        } else {
            fallback_name.into()
        };
        let raw = if json.is_array() {
            Value::Array(singles.iter().map(|q| q.raw.clone()).collect())
        } else {
            json.clone()
        };
        sets.push(QuickReplySet {
            name,
            scope,
            sort_order: sets.len() as i64,
            auto_send: false,
            items: singles,
            raw,
        })
    }
    sets
}
pub(crate) fn card_quick_replies(data: &Value) -> Value {
    let mut found: Vec<Value> = vec![];
    let ext = &data["extensions"];
    for key in ["quick_replies", "quick_reply", "quickReply"] {
        match &ext[key] {
            Value::Array(arr) => {
                for v in arr {
                    if v.get("qrList").is_some_and(Value::is_array) || is_single_qr(v) {
                        found.push(v.clone());
                    }
                }
            }
            v @ Value::Object(_)
                if v.get("qrList").is_some_and(Value::is_array) || is_single_qr(v) =>
            {
                found.push(v.clone());
            }
            _ => {}
        }
    }
    Value::Array(found)
}

/// 프리셋 JSON 안에 내장된 빠른 답장 세트를 모은다 (`extensions.quick_replies`, `SPreset` 등 깊이 4까지)
pub(crate) fn preset_quick_replies(json: &Value) -> Value {
    fn walk<'a>(v: &'a Value, depth: usize, out: &mut Vec<&'a Value>) {
        if depth > 4 {
            return;
        }
        match v {
            Value::Object(o) if o.get("qrList").is_some_and(Value::is_array) => out.push(v),
            Value::Array(a) => a.iter().for_each(|c| walk(c, depth + 1, out)),
            Value::Object(o) => o.values().for_each(|c| walk(c, depth + 1, out)),
            _ => {}
        }
    }
    let mut found: Vec<&Value> = vec![];
    walk(&json["quick_replies"], 0, &mut found);
    walk(&json["extensions"]["quick_replies"], 0, &mut found);
    walk(&json["extensions"], 0, &mut found);
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<Value> = found
        .into_iter()
        .filter(|s| {
            let name = s
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let body = serde_json::to_string(&s["qrList"]).unwrap_or_default();
            seen.insert((name, body))
        })
        .cloned()
        .collect();
    Value::Array(unique)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn st_quick_reply_set_maps_labels_messages_and_skips_auto_run() {
        let mut w = vec![];
        let set = super::map_qr_set(
            &json!({
                "version": 2, "name": "지시", "disableSend": true,
                "qrList": [
                    { "label": "빠른 지시", "message": "/input 내용? | /gen {{pipe}}", "isHidden": false, "executeOnAi": true },
                    { "label": "", "title": "인사", "message": "안녕!" },
                    { "label": "", "message": "" }
                ]
            }),
            "파일",
            &mut w,
        )
        .unwrap();
        assert_eq!(set.name, "지시");
        assert!(!set.auto_send, "disableSend → 입력칸에 넣기만");
        assert_eq!(
            set.items
                .iter()
                .map(|i| (i.label.as_str(), i.message.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("빠른 지시", "/input 내용? | /gen {{pipe}}"),
                ("인사", "안녕!")
            ]
        );
        assert_eq!(w.len(), 1, "자동 실행은 가져오지 않음");
        assert!(super::map_qr_set(&json!({ "name": "x" }), "f", &mut w).is_err());
    }
}
