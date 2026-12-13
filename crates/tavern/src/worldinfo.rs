use crate::{as_str, read_json, str_list, Kind, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lorebook {
    pub name: String,
    pub description: Option<String>,
    pub entries: Vec<LoreEntry>,
    pub warnings: Vec<String>,
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoreEntry {
    pub comment: String,
    pub category: String,
    pub keys: Vec<String>,
    pub secondary_keys: Vec<String>,
    pub content: String,
    pub enabled: bool,
    pub priority: i64,
    pub constant: bool,
    pub raw: Value,
}

pub fn parse_lorebook(bytes: &[u8], fallback_name: &str) -> Result<Lorebook> {
    Ok(map_book(read_json(bytes, Kind::WorldInfo)?, fallback_name))
}

pub(crate) fn map_book(raw: Value, fallback_name: &str) -> Lorebook {
    let mut warnings = vec![];
    let entries = map_entries(&raw, &mut warnings);
    Lorebook {
        name: as_str(&raw, "name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_name)
            .into(),
        description: as_str(&raw, "description").map(str::to_owned),
        entries,
        warnings,
        raw,
    }
}

fn map_entries(book: &Value, warnings: &mut Vec<String>) -> Vec<LoreEntry> {
    let entries: Vec<&Value> = match &book["entries"] {
        Value::Array(a) => a.iter().collect(),

        Value::Object(m) => {
            let mut items: Vec<(&String, &Value)> = m.iter().collect();
            items.sort_by_key(|(k, _)| k.parse::<i64>().unwrap_or(i64::MAX));
            items.into_iter().map(|(_, v)| v).collect()
        }
        _ => vec![],
    };

    let mut out = vec![];
    for e in entries {
        let content = as_str(e, "content").unwrap_or_default().trim().to_string();
        if content.is_empty() {
            continue;
        }
        let keys = first_list(e, &["keys", "key"]);
        let constant = e["constant"].as_bool().unwrap_or(false);
        if keys.is_empty() && !constant {
            warnings.push(format!(
                "월드인포 '{}': 키워드가 없고 상시 항목도 아니라서 끈 상태로 가져옴",
                as_str(e, "comment")
                    .or(as_str(e, "name"))
                    .unwrap_or("이름 없음")
            ));
        }

        let selective = e["selective"].as_bool().unwrap_or(false);
        let secondary = if selective {
            first_list(e, &["secondary_keys", "keysecondary"])
        } else {
            vec![]
        };
        let enabled = match (e["enabled"].as_bool(), e["disable"].as_bool()) {
            (Some(en), _) => en,
            (None, Some(dis)) => !dis,
            _ => true,
        } && (constant || !keys.is_empty());
        let priority = ["insertion_order", "order", "priority"]
            .iter()
            .find_map(|k| e[*k].as_i64())
            .unwrap_or(100);

        out.push(LoreEntry {
            comment: as_str(e, "comment")
                .or(as_str(e, "name"))
                .unwrap_or_default()
                .trim()
                .to_string(),

            category: e["extensions"]["sandcastle_category"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string(),
            raw: e.clone(),
            keys,
            secondary_keys: secondary,
            content,
            enabled,
            priority,
            constant,
        });
    }
    out
}

fn first_list(v: &Value, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .map(|k| str_list(&v[*k]))
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn st_world_file_format() {
        let mut w = vec![];
        let entries = map_entries(
            &json!({ "entries": {
                "10": { "key": ["castle"], "keysecondary": ["gate"], "selective": true, "content": "B", "order": 5 },
                "2": { "key": ["dragon"], "keysecondary": ["x"], "selective": false, "content": "A", "disable": true },
                "3": { "key": [], "constant": true, "content": "C" },
                "4": { "key": [], "content": "D", "comment": "orphan" },
                "5": { "key": ["e"], "content": "   " }
            }}),
            &mut w,
        );
        let contents: Vec<_> = entries.iter().map(|e| e.content.as_str()).collect();
        assert_eq!(contents, vec!["A", "C", "D", "B"]);
        assert!(!entries[0].enabled);
        assert!(
            entries[0].secondary_keys.is_empty(),
            "selective=false면 보조 키 무시"
        );
        assert!(entries[1].constant && entries[1].enabled);
        assert!(!entries[2].enabled);
        assert_eq!(entries[3].secondary_keys, vec!["gate"]);
        assert_eq!(entries[3].priority, 5);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn card_book_format() {
        let mut w = vec![];
        let entries = map_entries(
            &json!({ "entries": [
                { "keys": ["elf"], "secondary_keys": [], "content": "Elves", "enabled": true, "insertion_order": 7 }
            ]}),
            &mut w,
        );
        assert_eq!(entries[0].keys, vec!["elf"]);
        assert_eq!(entries[0].priority, 7);
        assert!(w.is_empty());
    }
}
