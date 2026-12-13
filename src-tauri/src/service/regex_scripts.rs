use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use story::{Error, LibraryItem, Person, Result, Store};

mod processor;
pub use processor::Processor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexPlacement {
    UserInput,
    AiOutput,
    WorldInfo,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexTarget {
    #[default]
    Stored,
    Prompt,
    Display,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MacroMode {
    #[default]
    None,
    Raw,
    Escaped,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexScope {
    #[default]
    Global,
    Character,
    Story,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexFields {
    pub name: String,
    pub find_regex: String,
    #[serde(default)]
    pub replace_string: String,
    #[serde(default)]
    pub trim_strings: Vec<String>,
    pub placement: Vec<RegexPlacement>,
    #[serde(default)]
    pub target: RegexTarget,
    #[serde(default)]
    pub scope: RegexScope,
    pub scope_id: Option<String>,
    #[serde(default)]
    pub substitute_macros: MacroMode,
    #[serde(default = "yes")]
    pub run_on_edit: bool,
    pub min_depth: Option<i32>,
    pub max_depth: Option<i32>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub sort_order: i32,
    #[specta(type=Option<specta_typescript::Unknown>)]
    pub extra_json: Option<Value>,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexScriptInput {
    pub id: Option<String>,
    pub source_format: Option<String>,
    #[serde(flatten)]
    pub fields: RegexFields,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexScript {
    pub id: String,
    pub source_format: String,
    #[serde(flatten)]
    pub fields: RegexFields,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
}

impl RegexFields {
    fn imported(s: tavern::RegexScript, character: Option<&str>) -> Self {
        Self {
            name: s.name,
            find_regex: s.find_regex,
            replace_string: s.replace_string,
            trim_strings: s.trim_strings,
            placement: s
                .placement
                .into_iter()
                .map(|p| match p {
                    tavern::RegexPlacement::UserInput => RegexPlacement::UserInput,
                    tavern::RegexPlacement::AiOutput => RegexPlacement::AiOutput,
                    tavern::RegexPlacement::WorldInfo => RegexPlacement::WorldInfo,
                })
                .collect(),
            target: match s.target {
                tavern::RegexTarget::Prompt => RegexTarget::Prompt,
                tavern::RegexTarget::Stored => RegexTarget::Stored,
                tavern::RegexTarget::Display => RegexTarget::Display,
            },
            substitute_macros: match s.substitute_macros {
                tavern::MacroMode::None => MacroMode::None,
                tavern::MacroMode::Raw => MacroMode::Raw,
                tavern::MacroMode::Escaped => MacroMode::Escaped,
            },
            scope: if character.is_some() { RegexScope::Character } else { RegexScope::Global },
            scope_id: character.map(str::to_owned),
            run_on_edit: s.run_on_edit,
            min_depth: s.min_depth.and_then(|n| i32::try_from(n).ok()),
            max_depth: s.max_depth.and_then(|n| i32::try_from(n).ok()),
            enabled: s.enabled,
            sort_order: s.sort_order as i32,
            extra_json: Some(s.raw),
        }
    }
}

fn decode(values: &Value, owner: &str, character: Option<&str>, created_at: i64) -> Vec<RegexScript> {
    values
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, value)| {
            if let Ok(script) = serde_json::from_value(value.clone()) {
                return Some(script);
            }
            let imported = serde_json::from_value(value.clone()).ok()?;
            Some(RegexScript {
                id: format!("{}:{owner}:{i}", if character.is_some() { "card" } else { "library" }),
                source_format: "sillytavern".into(),
                created_at,
                updated_at: created_at,
                fields: RegexFields::imported(imported, character),
            })
        })
        .collect()
}

fn library_scripts(item: &LibraryItem) -> Vec<RegexScript> {
    let at = chrono::DateTime::parse_from_rfc3339(&item.created_at).map_or(0, |v| v.timestamp_millis());
    decode(&item.data["scripts"], &item.id, None, at)
}

fn card_scripts(person: &Person) -> Vec<RegexScript> {
    decode(&person.card["regex"], &person.id, Some(&person.id), 0)
}

pub fn collect(items: &[LibraryItem], people: &[Person]) -> Vec<RegexScript> {
    let mut scripts: Vec<_> = items
        .iter()
        .filter(|i| i.kind == "regex")
        .flat_map(library_scripts)
        .chain(people.iter().filter(|p| p.kind != "persona").flat_map(card_scripts))
        .collect();
    scripts.sort_by_key(|s| (s.fields.scope, s.fields.sort_order, s.created_at));
    scripts
}

pub fn list(db: &Store, scope: Option<RegexScope>) -> Result<Vec<RegexScript>> {
    let mut scripts = collect(&db.list_library(Some("regex"))?, &db.list_people()?);
    scripts.retain(|s| scope.is_none_or(|scope| scope == s.fields.scope));
    Ok(scripts)
}

pub fn upsert(db: &mut Store, mut input: RegexScriptInput) -> Result<RegexScript> {
    let f = &mut input.fields;
    let owner = f.scope_id.as_deref().unwrap_or_default();
    match f.scope {
        RegexScope::Global => f.scope_id = None,
        RegexScope::Character if !db.person(owner)?.is_some_and(|p| matches!(p.kind.as_str(), "character" | "cast")) => {
            return Err(Error::InvalidSetting("character"))
        }
        RegexScope::Story if db.story_info(owner)?.is_none() => return Err(Error::MissingStory),
        _ => {}
    }
    if f.name.trim().is_empty() || f.placement.is_empty() || !processor::valid(f) {
        return Err(Error::InvalidSetting("regex script"));
    }
    let now = chrono::Utc::now();
    let id = input.id.filter(|v| !v.is_empty()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut script = RegexScript {
        id: id.clone(),
        source_format: input.source_format.unwrap_or_else(|| "native".into()),
        fields: input.fields,
        created_at: now.timestamp_millis(),
        updated_at: now.timestamp_millis(),
    };
    if !modify(db, &id, Some(&mut script))? {
        db.save_library_item(&LibraryItem {
            id: uuid::Uuid::new_v4().to_string(),
            kind: "regex".into(),
            name: script.fields.name.clone(),
            data: json!({"scripts":[script]}),
            raw: json!({}),
            created_at: now.to_rfc3339(),
        })?;
    }
    Ok(script)
}

pub fn delete(db: &mut Store, id: &str) -> Result<()> {
    if !modify(db, id, None)? {
        return Err(Error::InvalidSetting("regex script id"));
    }
    Ok(())
}

fn modify(db: &mut Store, id: &str, mut replacement: Option<&mut RegexScript>) -> Result<bool> {
    let mut change = |mut scripts: Vec<RegexScript>| {
        let i = scripts.iter().position(|s| s.id == id)?;
        if let Some(script) = replacement.as_deref_mut() {
            script.created_at = scripts[i].created_at;
            scripts[i] = script.clone();
        } else {
            scripts.remove(i);
        }
        Some(scripts)
    };
    for mut item in db.list_library(Some("regex"))? {
        if let Some(scripts) = change(library_scripts(&item)) {
            if scripts.is_empty() {
                return db.delete_library_item(&item.id);
            }
            if item.raw == json!({}) {
                item.name.clone_from(&scripts[0].fields.name);
            }
            item.data["scripts"] = json!(scripts);
            return db.update_library_item(&item);
        }
    }
    for mut person in db.list_people()?.into_iter().filter(|p| p.kind != "persona") {
        if let Some(scripts) = change(card_scripts(&person)) {
            person.card["regex"] = json!(scripts);
            db.upsert_person(&person)?;
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests;
