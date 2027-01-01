use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Character,
    Preset,
    Lorebook,
    Regex,
    QuickReply,
}
fn json(b: &[u8]) -> Result<Value> {
    if b.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    Ok(serde_json::from_slice(b)?)
}
pub fn detect(b: &[u8]) -> Result<Kind> {
    if b.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    if b.starts_with(png::PNG) {
        return Ok(Kind::Character);
    }
    let v = json(b)?;
    let has = |k: &str| v.get(k).is_some();
    Ok(
        if has("spec") || has("first_mes") || has("description") && has("name") {
            Kind::Character
        } else if has("prompts") {
            Kind::Preset
        } else if has("qrList") || has("quickReplies") || v["entries"][0].get("message").is_some() {
            Kind::QuickReply
        } else if has("entries") {
            Kind::Lorebook
        } else if has("findRegex")
            || has("find_regex")
            || has("regex_scripts")
            || has("regexScripts")
            || v.is_array()
        {
            Kind::Regex
        } else {
            return Err(TavernError::Invalid);
        },
    )
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub name: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub first_mes: String,
    pub alternate_greetings: Vec<String>,
    pub mes_example: String,
    pub system_prompt: String,
    pub post_history_instructions: String,
    pub creator_notes: String,
    pub tags: Vec<String>,
    #[serde(skip_deserializing)]
    pub character_book: Option<Lorebook>,
    #[serde(skip_deserializing)]
    pub regex_scripts: Vec<RegexScript>,
}
fn take_embedded(v: &mut Value) -> Option<Value> {
    for key in ["regex_scripts", "regexScripts"] {
        if let Some(x) = v.get_mut(key).filter(|x| !x.is_null()) {
            return Some(x.take());
        }
        if let Some(x) = v
            .get_mut("extensions")
            .and_then(|e| e.get_mut(key))
            .filter(|x| !x.is_null())
        {
            return Some(x.take());
        }
    }
    None
}
fn embedded(v: &mut Value) -> Result<Vec<RegexScript>> {
    take_embedded(v)
        .map(scripts)
        .transpose()
        .map(Option::unwrap_or_default)
}

/// The executable subset has passed the same strict validator as all edited rules.
/// The original is only inert metadata; never use it to assemble a prompt or render HTML.
#[derive(Debug)]
pub struct Imported<T> {
    pub value: T,
    pub original_regex: Option<Value>,
    pub warnings: Vec<String>,
}

type ScriptReader<'a> = dyn FnMut(&mut Value) -> Result<Vec<RegexScript>> + 'a;

fn import_embedded<T>(
    b: &[u8],
    read: impl FnOnce(&[u8], &mut ScriptReader<'_>) -> Result<T>,
) -> Result<Imported<T>> {
    let mut original_regex = None;
    let mut warnings = vec![];
    let value = read(b, &mut |v| {
        original_regex = take_embedded(v);
        Ok(original_regex
            .as_ref()
            .map(|raw| import_rules(raw, &mut warnings))
            .unwrap_or_default())
    })?;
    Ok(Imported {
        value,
        original_regex,
        warnings,
    })
}

pub fn parse_card_import(b: &[u8]) -> Result<Imported<Card>> {
    import_embedded(b, parse_card_with)
}
pub fn parse_card(b: &[u8]) -> Result<Card> {
    parse_card_with(b, &mut embedded)
}
fn parse_card_with(b: &[u8], read_scripts: &mut ScriptReader<'_>) -> Result<Card> {
    let mut v = json(&card_json(b)?)?;
    if let Some(spec) = v.get("spec") {
        if !matches!(spec.as_str(), Some("chara_card_v2" | "chara_card_v3")) {
            return Err(TavernError::Invalid);
        }
        v = v["data"].take();
    }
    let scripts = read_scripts(&mut v)?;
    let book = v
        .get_mut("character_book")
        .filter(|b| !b.is_null())
        .map(|b| lore(b.take()))
        .transpose()?;
    // Old cards (including V1 imports) may say null for an absent optional
    // value. Treat that the same as a missing field, not as an invalid card.
    // Keep the required name and all non-null types strictly checked.
    if let Some(fields) = v.as_object_mut() {
        for key in [
            "description",
            "personality",
            "scenario",
            "first_mes",
            "alternate_greetings",
            "mes_example",
            "system_prompt",
            "post_history_instructions",
            "creator_notes",
            "tags",
        ] {
            if fields.get(key).is_some_and(Value::is_null) {
                fields.remove(key);
            }
        }
    }
    let mut card: Card = serde_json::from_value(v)?;
    if card.name.trim().is_empty() {
        return Err(TavernError::Invalid);
    }
    card.character_book = book;
    card.regex_scripts = scripts;
    Ok(card)
}
fn yes() -> bool {
    true
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PromptBlock {
    pub identifier: String,
    pub name: String,
    pub role: String,
    pub content: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(alias = "injection_position")]
    pub injection_position: u32,
    #[serde(alias = "injection_depth")]
    pub injection_depth: u32,
    /// What is asked for when it is sent, in the words of SillyTavern. Empty is always.
    #[serde(
        alias = "injection_trigger",
        deserialize_with = "listed",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub injection_trigger: Vec<String>,
    pub marker: bool,
}
fn listed<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub prompts: Vec<PromptBlock>,
    #[serde(default, alias = "prompt_order")]
    pub prompt_order: Vec<String>,
    #[serde(alias = "temp_openai")]
    pub temperature: Option<f64>,
    #[serde(alias = "openai_max_tokens", alias = "max_tokens")]
    pub max_tokens: Option<u32>,
    #[serde(alias = "top_p")]
    pub top_p: Option<f64>,
    #[serde(alias = "top_k")]
    pub top_k: Option<i32>,
    #[serde(skip_deserializing)]
    pub regex_scripts: Vec<RegexScript>,
    /// Older library imports made a separate regex item. Their embedded copy stays dormant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_enabled: Option<bool>,
    /// What this preset says instead of the app's own instructions, by their name in the settings.
    #[serde(skip_deserializing, skip_serializing_if = "BTreeMap::is_empty")]
    pub utility_prompts: BTreeMap<String, UtilityPrompt>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UtilityPrompt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
}
/// Files keep them among the extensions, where SillyTavern leaves them alone.
fn utility_prompts(v: &mut Value) -> BTreeMap<String, UtilityPrompt> {
    let own = v
        .as_object_mut()
        .and_then(|map| map.remove("utilityPrompts"));
    let found = own.unwrap_or_else(|| v["extensions"]["sandcastle"]["utilityPrompts"].take());
    let Value::Object(found) = found else {
        return BTreeMap::new();
    };
    found
        .into_iter()
        .filter_map(|(name, said)| Some((name, serde_json::from_value(said).ok()?)))
        .collect()
}
pub fn parse_preset_import(b: &[u8]) -> Result<Imported<Preset>> {
    import_embedded(b, parse_preset_with)
}
pub fn parse_preset(b: &[u8]) -> Result<Preset> {
    parse_preset_with(b, &mut embedded)
}
fn parse_preset_with(b: &[u8], read_scripts: &mut ScriptReader<'_>) -> Result<Preset> {
    let mut v = json(b)?;
    if !v.is_object() {
        return Err(TavernError::Invalid);
    }
    let extension_enabled = v["extensions"]["sandcastle"]["regexEnabled"].as_bool();
    let utility_prompts = utility_prompts(&mut v);
    let scripts = read_scripts(&mut v)?;
    let mut slots = vec![];
    let mut switches = std::collections::HashMap::new();
    let order = v
        .get("prompt_order")
        .or(v.get("promptOrder"))
        .and_then(Value::as_array);
    if let Some(a) = order {
        let a = a.last().and_then(|x| x["order"].as_array()).unwrap_or(a);
        for x in a {
            let id = x
                .as_str()
                .or(x["identifier"].as_str())
                .ok_or(TavernError::Invalid)?;
            slots.push(id.to_owned());
            if let Some(on) = x["enabled"].as_bool() {
                switches.insert(id.to_owned(), on);
            }
        }
    }
    let map = v.as_object_mut().ok_or(TavernError::Invalid)?;
    map.remove("prompt_order");
    map.remove("promptOrder");
    if let Some(prompts) = v["prompts"].as_array_mut() {
        for p in prompts {
            if p["injection_position"] == "in_chat" {
                p["injection_position"] = 1.into();
            }
            if p["injectionPosition"] == "in_chat" {
                p["injectionPosition"] = 1.into();
            }
            if let Some(on) = p["identifier"].as_str().and_then(|k| switches.get(k)) {
                p["enabled"] = (*on).into();
            }
        }
    }
    let mut p: Preset = serde_json::from_value(v)?;
    p.prompt_order = slots;
    p.regex_scripts = scripts;
    p.regex_enabled = p.regex_enabled.or(extension_enabled);
    p.utility_prompts = utility_prompts;
    Ok(p)
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Lorebook {
    pub entries: Vec<LoreEntry>,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LoreEntry {
    pub uid: String,
    #[serde(alias = "key")]
    pub keys: Vec<String>,
    #[serde(alias = "keysecondary", alias = "secondary_keys")]
    pub secondary_keys: Vec<String>,
    pub content: String,
    pub comment: String,
    pub constant: bool,
    pub selective: bool,
    #[serde(alias = "selectiveLogic", alias = "selective_logic")]
    pub selective_logic: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(alias = "insertion_order")]
    pub order: i32,
    pub position: Value,
    pub depth: Option<u32>,
}
fn lore(mut v: Value) -> Result<Lorebook> {
    let entries = match v.get_mut("entries").map(Value::take) {
        Some(Value::Object(m)) => m.into_iter().collect::<Vec<_>>(),
        Some(Value::Array(a)) => a
            .into_iter()
            .enumerate()
            .map(|(i, e)| (i.to_string(), e))
            .collect(),
        _ => return Err(TavernError::Invalid),
    };
    let mut book = Lorebook { entries: vec![] };
    for (id, mut e) in entries {
        if !e.is_object() {
            return Err(TavernError::Invalid);
        }
        if !e["uid"].is_string() {
            e["uid"] = e["uid"]
                .as_i64()
                .map(|n| n.to_string())
                .unwrap_or(id)
                .into();
        }
        if let Some(d) = e["disable"].as_bool() {
            e["enabled"] = (!d).into();
        }
        book.entries.push(serde_json::from_value(e)?);
    }
    Ok(book)
}
pub fn parse_lorebook(b: &[u8]) -> Result<Lorebook> {
    lore(json(b)?)
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickReply {
    pub label: String,
    pub message: String,
    pub title: String,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct QuickReplySet {
    pub name: String,
    #[serde(alias = "qrList", alias = "quickReplies")]
    pub entries: Vec<QuickReply>,
}
pub fn parse_quick_replies(b: &[u8]) -> Result<QuickReplySet> {
    Ok(serde_json::from_value(json(b)?)?)
}
/// A standalone imported set keeps unsupported rules in its original metadata, just like a card.
/// The strict parser remains the only validator for edits, previews and executable rules.
pub fn parse_regex_scripts_import(b: &[u8]) -> Result<Imported<Vec<RegexScript>>> {
    let mut raw = json(b)?;
    let original_regex = if raw.get("regex_scripts").is_some() || raw.get("regexScripts").is_some()
    {
        take_embedded(&mut raw)
    } else {
        Some(raw)
    };
    let mut warnings = vec![];
    let value = original_regex
        .as_ref()
        .map(|raw| import_rules(raw, &mut warnings))
        .unwrap_or_default();
    Ok(Imported {
        value,
        original_regex,
        warnings,
    })
}

pub fn parse_regex_scripts(b: &[u8]) -> Result<Vec<RegexScript>> {
    let mut v = json(b)?;
    if v.get("regex_scripts").is_some() || v.get("regexScripts").is_some() {
        embedded(&mut v)
    } else {
        scripts(v)
    }
}
fn scripts(v: Value) -> Result<Vec<RegexScript>> {
    let mut list = match v {
        Value::Array(a) => a,
        v => vec![v],
    };
    if list.len() > MAX_RULES {
        return Err(TavernError::Regex);
    }
    for r in &mut list {
        if let Some(a) = r.get_mut("placement").and_then(Value::as_array_mut) {
            for p in a {
                if let Some(n) = p.as_u64() {
                    *p = match n {
                        1 => "user_input",
                        2 => "ai_output",
                        3 | 5 => "world_info",
                        6 => "prompt",
                        _ => "other",
                    }
                    .into();
                }
            }
        }
        for k in ["substituteRegex", "substitute_regex"] {
            if let Some(n) = r[k].as_u64() {
                r[k] = match n {
                    0 => "none",
                    1 => "raw",
                    2 => "escaped",
                    _ => return Err(TavernError::Regex),
                }
                .into();
            }
        }
    }
    list.into_iter()
        .map(|v| {
            let r = serde_json::from_value(v)?;
            validate_regex_script(&r)?;
            Ok(r)
        })
        .collect()
}

/// Import compatibility is intentionally separate from editing and execution validation.
/// Keep rejected values in original metadata, not in the active rule list.
fn import_rules(raw: &Value, warnings: &mut Vec<String>) -> Vec<RegexScript> {
    let list: &[Value] = raw
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(raw));
    let mut valid = vec![];
    for (index, original) in list.iter().take(MAX_RULES).enumerate() {
        let mut rule = original.clone();
        if let Some(fields) = rule.as_object_mut() {
            // Known V1 SillyTavern forms; never reinterpret unknown flags or patterns.
            for key in ["substituteRegex", "substitute_regex"] {
                if let Some(value) = fields.get_mut(key) {
                    if let Some(on) = value.as_bool() {
                        *value = (if on { "raw" } else { "none" }).into();
                    }
                }
            }
            for key in ["minDepth", "min_depth", "maxDepth", "max_depth"] {
                if fields
                    .get(key)
                    .and_then(Value::as_i64)
                    .is_some_and(|n| n < 0)
                {
                    fields.insert(key.into(), Value::Null);
                }
            }
            for key in [
                "id",
                "scriptName",
                "script_name",
                "trimStrings",
                "trim_strings",
            ] {
                if fields.get(key).is_some_and(Value::is_null) {
                    fields.remove(key);
                }
            }
        }
        match if rule.is_object() {
            scripts(rule)
        } else {
            Err(TavernError::Invalid)
        } {
            Ok(mut parsed) => valid.append(&mut parsed),
            Err(_) => {
                let name: String = original
                    .get("scriptName")
                    .or_else(|| original.get("script_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("unnamed")
                    .chars()
                    .take(80)
                    .collect();
                let reason = if original
                    .get("replaceString")
                    .or_else(|| original.get("replace_string"))
                    .and_then(Value::as_str)
                    .is_some_and(|r| r.len() > MAX_REPLACEMENT_BYTES)
                {
                    format!("replacement exceeds {MAX_REPLACEMENT_BYTES} bytes")
                } else if original
                    .get("findRegex")
                    .or_else(|| original.get("find_regex"))
                    .and_then(Value::as_str)
                    .is_some_and(|r| r.len() > MAX_PATTERN_BYTES)
                {
                    format!("pattern exceeds {MAX_PATTERN_BYTES} bytes")
                } else {
                    "unsupported format, pattern or flags".into()
                };
                warnings.push(format!(
                    "Regex {} ({name}): {reason}; not activated. Original JSON retained.",
                    index + 1
                ));
            }
        }
    }
    if list.len() > MAX_RULES {
        warnings.push(format!("{} regex rules above the {MAX_RULES} rule limit were not activated. Original JSON retained.", list.len() - MAX_RULES));
    }
    valid
}
