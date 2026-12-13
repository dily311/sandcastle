use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

use crate::{clock, Error, Person, Result, Store, StoryInfo};

fn variable(raw: &str, local: &Value, global: &Value) -> Option<String> {
    let (prefix, key) = raw.split_once("::")?;
    let vars = match prefix.to_ascii_lowercase().as_str() {
        "getvar" => local,
        "getglobalvar" => global,
        _ => return None,
    };
    Some(match &vars[key.trim()] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

impl Store {
    pub fn expand_author_note(&self, text: &str, host: &Person, user: &Person) -> Result<String> {
        static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([^{}]*)\}\}").unwrap());
        let root = self.app_setting()?.unwrap_or_default();
        let text = text.trim().replace("{{char}}", &host.name).replace("{{user}}", &user.name);
        Ok(VAR
            .replace_all(&text, |m: &Captures<'_>| {
                variable(m[1].trim(), &host.card["variables"], &root["globalVariables"]).unwrap_or_else(|| m[0].to_owned())
            })
            .into_owned())
    }

    pub(crate) fn greetings(&self, story: &StoryInfo, at: &str) -> Result<Vec<String>> {
        let now = clock::parse(at)?.with_timezone(&chrono::Local);
        let host = self
            .person(story.people.first().ok_or(Error::InvalidPresence)?)?
            .ok_or(Error::InvalidPresence)?;
        let persona = self
            .person(story.persona.as_deref().ok_or(Error::InvalidPresence)?)?
            .ok_or(Error::InvalidPresence)?;
        let card = &host.card;
        let first = card["first_mes"]
            .as_str()
            .or_else(|| card["first_message"].as_str())
            .or_else(|| card["firstMessage"].as_str());
        let others = card["alternate_greetings"].as_array().or_else(|| card["alternate_first_message"].as_array());
        let root = self.app_setting()?.unwrap_or_default();
        let image_keys = host.meta["characterImages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["enabled"] != false)
            .filter_map(|i| i["key"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let mut values = std::collections::HashMap::from([
            ("char", host.name),
            ("user", persona.name),
            ("phone_date", now.format("%Y-%m-%d").to_string()),
            ("phone_time", now.format("%H:%M").to_string()),
            ("phone_datetime", now.format("%Y-%m-%d %H:%M").to_string()),
            ("newline", "\n".into()),
            ("trim", String::new()),
            ("noop", String::new()),
        ]);
        let apply = |text: &str, values: &std::collections::HashMap<&str, String>| {
            static MACRO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\{\{([^{}]*)\}\}|<(bot|user)>").unwrap());
            MACRO
                .replace_all(text, |m: &Captures<'_>| {
                    let raw = m.get(1).or(m.get(2)).unwrap().as_str().trim();
                    if let Some(value) = variable(raw, &card["variables"], &root["globalVariables"]) {
                        return value;
                    }
                    let key = raw.to_ascii_lowercase();
                    let key = if m.get(2).is_some() && key == "bot" { "char" } else { key.as_str() };
                    values.get(key).cloned().unwrap_or_else(|| m[0].to_owned())
                })
                .into_owned()
        };
        values.extend([
            ("description", apply(card["description"].as_str().unwrap_or_default(), &values)),
            ("persona", apply(persona.card["description"].as_str().unwrap_or_default(), &values)),
            (
                "mesexamples",
                apply(
                    card["mes_example"].as_str().or_else(|| card["example_dialogue"].as_str()).unwrap_or_default(),
                    &values,
                ),
            ),
            ("img_keys", image_keys),
        ]);
        // Preset-only instruction slots have no prompt context at story creation.
        for key in ["img_inprompt", "multi_char", "auto_image", "vars", "phone_link", "sns_rules", "sns_accounts"] {
            values.insert(key, String::new());
        }
        Ok(first
            .into_iter()
            .chain(others.into_iter().flatten().filter_map(Value::as_str))
            .map(|text| apply(text, &values))
            .filter(|text| !text.trim().is_empty())
            .collect())
    }
}
