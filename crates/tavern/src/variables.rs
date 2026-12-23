//! Story variables and status panels.
//!
//! A variable has no storage of its own. Its value is whatever the visible messages did to it, so
//! switching a swipe, editing, deleting, and branching always leave the right value behind.
//! Messages change values with `<updateVar>{"set":{..},"add":{..}}</updateVar>` or with
//! SillyTavern's `{{setvar::k::v}}`, `{{addvar::k::n}}`, `{{incvar::k}}`, and `{{decvar::k}}`.

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use std::collections::{BTreeMap, HashSet};

pub const MAX_VARIABLES: usize = 500;
pub const MAX_TEMPLATE_BYTES: usize = 100 * 1024;
const MAX_KEY_CHARS: usize = 128;
const MAX_VALUE_BYTES: usize = 32_000;
const MAX_CHANGES: usize = 100;
const OPEN: &str = "<updatevar";
const CLOSE: &str = "</updatevar>";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableKind {
    #[default]
    Text,
    Number,
    Boolean,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct VariableDef {
    pub key: String,
    pub description: String,
    pub kind: VariableKind,
    pub default: Option<Value>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The most one reply may move a number.
    pub max_step: Option<f64>,
    pub ai_read: bool,
    /// Implies `ai_read`.
    pub ai_write: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StatusPanel {
    pub variables: Vec<VariableDef>,
    /// HTML with `{{getvar::key}}`, `{{char}}`, and `{{user}}`. Empty shows no panel.
    pub template: String,
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key == key.trim()
        && key.chars().count() <= MAX_KEY_CHARS
        && !key.contains("::")
        && !key.contains(['{', '}', '<', '>'])
}

pub fn parse_status_panel(bytes: &[u8]) -> Result<StatusPanel> {
    let panel: StatusPanel = serde_json::from_slice(bytes)?;
    let mut keys = HashSet::new();
    let valid = panel.variables.len() <= MAX_VARIABLES
        && panel.template.len() <= MAX_TEMPLATE_BYTES
        && panel.variables.iter().all(|d| {
            valid_key(&d.key)
                && keys.insert(&d.key)
                && d.default
                    .as_ref()
                    .is_none_or(|v| coerce(d.kind, v).is_some())
                && d.min.zip(d.max).is_none_or(|(lo, hi)| lo <= hi)
                && d.max_step.is_none_or(|n| n > 0.0)
        });
    valid.then_some(panel).ok_or(TavernError::Invalid)
}

pub type Values = BTreeMap<String, Value>;

pub fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}
fn number(n: f64) -> Option<Value> {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Some(Value::from(n as i64))
    } else {
        Number::from_f64(n).map(Value::Number)
    }
}
fn as_number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}
fn coerce(kind: VariableKind, value: &Value) -> Option<Value> {
    match kind {
        VariableKind::Number => number(as_number(value)?),
        VariableKind::Boolean => value
            .as_bool()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .map(Value::Bool),
        VariableKind::Text if value.is_array() || value.is_object() || value.is_null() => None,
        VariableKind::Text => Some(text(value))
            .filter(|t| t.len() <= MAX_VALUE_BYTES)
            .map(Value::String),
    }
}
/// Without a definition the spelling decides, like SillyTavern does.
fn untyped(value: &Value) -> Option<Value> {
    match value {
        Value::String(s) => {
            let plain = s
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(number)
                .filter(|n| text(n) == s.trim());
            plain.or_else(|| coerce(VariableKind::Text, value))
        }
        Value::Number(_) | Value::Bool(_) => Some(value.clone()),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Set(Value),
    Add(f64),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    key: String,
    op: Op,
    /// Written as a macro, which cards use without defining anything.
    macro_form: bool,
}

/// Splits off the first complete tag: text before, inside, after.
fn next_tag(text: &str) -> Option<(&str, &str, &str)> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(OPEN)?;
    let inner = start + lower[start..].find('>')? + 1;
    let end = inner + lower[inner..].find(CLOSE)?;
    Some((
        &text[..start],
        &text[inner..end],
        &text[end + CLOSE.len()..],
    ))
}

/// Calls `found` for each setter macro and returns the text without them.
fn take_macros(text: &str, mut found: impl FnMut(&str, Op)) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let parsed = after.split_once("}}").and_then(|(inner, tail)| {
            let mut parts = inner.splitn(3, "::");
            let name = parts.next()?.trim().to_ascii_lowercase();
            let key = parts.next()?.trim();
            let op = match (name.as_str(), parts.next()) {
                ("setvar", Some(value)) => Op::Set(Value::String(value.to_owned())),
                ("addvar", Some(value)) => match value.trim().parse() {
                    Ok(n) => Op::Add(n),
                    Err(_) => return None,
                },
                ("incvar", None) => Op::Add(1.0),
                ("decvar", None) => Op::Add(-1.0),
                _ => return None,
            };
            valid_key(key).then_some((key, op, tail))
        });
        match parsed {
            Some((key, op, tail)) => {
                found(key, op);
                rest = tail;
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a message does to variables, in reading order.
pub fn variable_changes(body: &str) -> Vec<Change> {
    let mut out = vec![];
    let mut rest = body;
    loop {
        let tag = next_tag(rest);
        let before = tag.map_or(rest, |(before, _, _)| before);
        take_macros(before, |key, op| {
            out.push(Change {
                key: key.to_owned(),
                op,
                macro_form: true,
            });
        });
        let Some((_, inner, after)) = tag else { break };
        if let Ok(effect) = serde_json::from_str::<Value>(inner.trim()) {
            let mut push = |key: &String, op| {
                if valid_key(key) {
                    out.push(Change {
                        key: key.clone(),
                        op,
                        macro_form: false,
                    });
                }
            };
            for (key, value) in effect["set"].as_object().into_iter().flatten() {
                push(key, Op::Set(value.clone()));
            }
            for (key, value) in effect["add"].as_object().into_iter().flatten() {
                if let Some(n) = as_number(value) {
                    push(key, Op::Add(n));
                }
            }
        }
        rest = after;
    }
    out.truncate(MAX_CHANGES);
    out
}

/// The message as people and later prompts should see it. Drops an unfinished tag too, so it
/// also fits text that is still streaming.
pub fn strip_variables(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some((before, _, after)) = next_tag(rest) {
        out.push_str(before.trim_end_matches([' ', '\t']));
        rest = after;
    }
    let lower = rest.to_ascii_lowercase();
    let cut = lower.find(OPEN).or_else(|| {
        let at = lower.rfind('<')?;
        OPEN.starts_with(&lower[at..]).then_some(at)
    });
    out.push_str(&rest[..cut.unwrap_or(rest.len())]);
    let changed = cut.is_some() || out.len() != body.len();
    let clean = take_macros(&out, |_, _| {});
    if changed {
        clean.trim_end().to_owned()
    } else {
        clean
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub key: String,
    pub from: Option<Value>,
    pub to: Value,
}

/// Definitions by key, with the values the visible messages produced so far.
#[derive(Debug, Clone, Default)]
pub struct VariableState {
    pub defs: BTreeMap<String, VariableDef>,
    pub values: Values,
}
impl VariableState {
    /// Later panels win, so pass the most specific one last.
    pub fn new<'a>(panels: impl IntoIterator<Item = &'a StatusPanel>) -> Self {
        let defs = panels
            .into_iter()
            .flat_map(|p| &p.variables)
            .map(|d| (d.key.clone(), d.clone()))
            .collect();
        Self {
            defs,
            values: Values::new(),
        }
    }
    pub fn get(&self, key: &str) -> Option<Value> {
        self.values.get(key).cloned().or_else(|| {
            let def = self.defs.get(key)?;
            coerce(def.kind, def.default.as_ref()?)
        })
    }
    /// `trusted` is the person: no step limit, and every variable is writable.
    pub fn apply(&mut self, change: &Change, trusted: bool) -> Option<Applied> {
        let def = self.defs.get(&change.key);
        let allowed = trusted || def.map_or(change.macro_form, |d| d.ai_write);
        if !allowed
            || (!self.values.contains_key(&change.key) && self.values.len() >= MAX_VARIABLES)
        {
            return None;
        }
        let from = self.get(&change.key);
        let old = from.as_ref().and_then(as_number);
        let mut to = match &change.op {
            Op::Set(value) => def.map_or_else(|| untyped(value), |d| coerce(d.kind, value))?,
            Op::Add(_)
                if def.is_some_and(|d| d.kind != VariableKind::Number)
                    || (from.is_some() && old.is_none()) =>
            {
                return None
            }
            Op::Add(n) => number(old.unwrap_or(0.0) + n)?,
        };
        if let Some((def, mut n)) = def
            .filter(|d| d.kind == VariableKind::Number)
            .zip(as_number(&to))
        {
            if let Some((step, old)) = def.max_step.zip(old).filter(|_| !trusted) {
                n = n.clamp(old - step, old + step);
            }
            n = n
                .max(def.min.unwrap_or(f64::MIN))
                .min(def.max.unwrap_or(f64::MAX));
            to = number(n)?;
        }
        if from.as_ref() == Some(&to) {
            return None;
        }
        self.values.insert(change.key.clone(), to.clone());
        Some(Applied {
            key: change.key.clone(),
            from,
            to,
        })
    }
    pub fn read(&mut self, body: &str, trusted: bool) -> Vec<Applied> {
        variable_changes(body)
            .iter()
            .filter_map(|c| self.apply(c, trusted))
            .collect()
    }
    /// One line per variable the model may see.
    pub fn prompt_lines(&self) -> Vec<String> {
        self.defs
            .values()
            .filter(|d| d.ai_read || d.ai_write)
            .map(|d| {
                let mut notes = vec![match d.kind {
                    VariableKind::Number => "number".to_owned(),
                    VariableKind::Boolean => "true/false".to_owned(),
                    VariableKind::Text => "text".to_owned(),
                }];
                match (d.min, d.max) {
                    (Some(lo), Some(hi)) => notes.push(format!("{lo}..{hi}")),
                    (Some(lo), None) => notes.push(format!("min {lo}")),
                    (None, Some(hi)) => notes.push(format!("max {hi}")),
                    (None, None) => {}
                }
                if let Some(step) = d.max_step.filter(|_| d.ai_write) {
                    notes.push(format!("at most {step} per reply"));
                }
                notes.push(if d.ai_write { "writable" } else { "read-only" }.to_owned());
                let meaning = match d.description.trim() {
                    "" => String::new(),
                    text => format!(" — {text}"),
                };
                let value = self
                    .get(&d.key)
                    .map_or_else(|| "(unset)".to_owned(), |v| text(&v));
                format!("- {} ({}){meaning}: {value}", d.key, notes.join(", "))
            })
            .collect()
    }
    /// Runs setters and fills `{{getvar::key}}`, as presets and lorebooks expect.
    pub fn expand(&mut self, template: &str) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some((before, after)) = rest.split_once("{{") {
            out.push_str(before);
            let Some((inner, tail)) = after.split_once("}}") else {
                out.push_str("{{");
                rest = after;
                continue;
            };
            let whole = format!("{{{{{inner}}}}}");
            let getter = inner
                .split_once("::")
                .filter(|(name, _)| name.trim().eq_ignore_ascii_case("getvar"));
            if let Some((_, key)) = getter {
                out.push_str(&self.get(key.trim()).map(|v| text(&v)).unwrap_or_default());
            } else {
                let mut changes = vec![];
                let left = take_macros(&whole, |key, op| {
                    changes.push(Change {
                        key: key.to_owned(),
                        op,
                        macro_form: true,
                    });
                });
                for change in changes {
                    self.apply(&change, true);
                }
                out.push_str(&left);
            }
            rest = tail;
        }
        out.push_str(rest);
        out
    }
}

const ADDRESSES: [&str; 6] = [
    "src",
    "srcset",
    "poster",
    "href",
    "xlink:href",
    "background",
];
/// Whether what comes next in this HTML would be part of an address.
/// What a story knows must not travel to another site inside one.
fn in_address(html: &str) -> bool {
    let (mut tag, mut quote, mut value) = (false, None, None::<String>);
    let (mut name, mut plain) = (String::new(), String::new());
    let mut chars = html.chars().peekable();
    while let Some(c) = chars.next() {
        if !tag {
            tag = c == '<' && chars.peek().is_some_and(char::is_ascii_alphabetic);
            if tag {
                (quote, value) = (None, None);
                name.clear();
                plain.clear();
            } else {
                plain.push(c);
            }
            continue;
        }
        match (&mut value, quote) {
            (Some(said), Some(end)) if c != end => said.push(c),
            (Some(_), Some(_)) => {
                (quote, value) = (None, None);
                name.clear();
            }
            (_, None) if c == '>' => tag = false,
            (Some(said), None) if said.is_empty() && matches!(c, '"' | '\'') => quote = Some(c),
            (Some(said), None) if c.is_whitespace() => {
                if !said.is_empty() {
                    value = None;
                    name.clear();
                }
            }
            (Some(said), None) => said.push(c),
            (None, _) if c == '=' => value = Some(String::new()),
            (None, _) if c.is_whitespace() => name.clear(),
            (None, _) => name.push(c.to_ascii_lowercase()),
        }
    }
    if tag && ADDRESSES.contains(&name.as_str()) {
        return true;
    }
    let text = if tag {
        value.unwrap_or_default()
    } else {
        plain
    }
    .to_ascii_lowercase();
    let open = |from: &str| text.rfind(from).is_some_and(|at| !text[at..].contains(')'));
    let ends = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(' | ')');
    let word = text.rsplit(ends).next().unwrap_or_default();
    open("url(") || open("](") || word.contains("//")
}

/// Fills a panel. Values are escaped because the model can write them.
pub fn render_panel(template: &str, state: &VariableState, character: &str, user: &str) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    };
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let Some((inner, tail)) = after.split_once("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        let name = inner.trim();
        match name.split_once("::") {
            Some((get, _)) if get.trim().eq_ignore_ascii_case("getvar") && in_address(&out) => {}
            Some((get, key)) if get.trim().eq_ignore_ascii_case("getvar") => {
                out.push_str(&escape(
                    &state.get(key.trim()).map(|v| text(&v)).unwrap_or_default(),
                ));
            }
            None if name.eq_ignore_ascii_case("char") => out.push_str(&escape(character)),
            None if name.eq_ignore_ascii_case("user") => out.push_str(&escape(user)),
            _ => {
                out.push_str("{{");
                out.push_str(inner);
                out.push_str("}}");
            }
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> VariableState {
        let panel = json!({"variables":[
            {"key":"hp","kind":"number","default":50,"min":0,"max":100,"maxStep":10,"aiWrite":true,"description":"health"},
            {"key":"door","kind":"boolean","default":false,"aiWrite":true},
            {"key":"secret","default":"none","aiRead":true},
            {"key":"hidden","default":"x"},
        ]});
        VariableState::new([&parse_status_panel(panel.to_string().as_bytes()).unwrap()])
    }

    #[test]
    fn the_model_stays_inside_the_definitions_and_the_person_does_not() {
        let mut s = state();
        let body = r#"다쳤다. <updateVar>{"add":{"hp":-30,"unknown":1},"set":{"door":"true","secret":"told"}}</updateVar>"#;
        let applied = s.read(body, false);
        assert_eq!(
            applied
                .iter()
                .map(|a| (a.key.as_str(), a.to.clone()))
                .collect::<Vec<_>>(),
            [("door", json!(true)), ("hp", json!(40))]
        );
        assert_eq!(applied[1].from, Some(json!(50)));
        s.read(
            r#"<updateVar>{"set":{"hp":500,"secret":"told"}}</updateVar>"#,
            true,
        );
        assert_eq!(
            (s.get("hp"), s.get("secret")),
            (Some(json!(100)), Some(json!("told")))
        );
        assert!(s.read(r#"<updateVar>{"set":{"hp":[1],"door":"maybe"}}</updateVar><updateVar>broken</updateVar>"#, true).is_empty());
    }

    #[test]
    fn sillytavern_macros_need_no_definition() {
        let mut s = state();
        s.read("{{setvar::gold::10}}{{addvar::gold::2.5}}{{incvar::day}}{{setvar::mood::happy}}{{addvar::mood::1}}", false);
        assert_eq!(
            (s.get("gold"), s.get("day"), s.get("mood")),
            (Some(json!(12.5)), Some(json!(1)), Some(json!("happy")))
        );
        s.read("{{setvar::secret::told}}{{setvar::code::007}}", false);
        assert_eq!(
            s.get("secret"),
            Some(json!("none")),
            "a defined variable keeps its rules"
        );
        assert_eq!(s.get("code"), Some(json!("007")));
        assert_eq!(
            s.expand(
                "{{setvar::a::1}}[{{getvar::a}}/{{getvar::gold}}/{{getvar::none}}] {{char}} {{open"
            ),
            "[1/12.5/] {{char}} {{open"
        );
    }

    #[test]
    fn readers_never_see_the_machinery() {
        assert_eq!(
            strip_variables("안녕. \n<updateVar>{\"add\":{\"hp\":1}}</updateVar>\n"),
            "안녕."
        );
        assert_eq!(
            strip_variables("a<UPDATEVAR x=1>{}</updatevar>b{{setvar::a::b}}c"),
            "abc"
        );
        for partial in [
            "말 <",
            "말 <upd",
            "말 <updateVar>{\"set\"",
            "말 <updateVar>{}</update",
        ] {
            assert_eq!(strip_variables(partial), "말", "{partial}");
        }
        for plain in ["1 < 2", "a <b>c</b> ", "{{char}} {{getvar::x}}"] {
            assert_eq!(strip_variables(plain), plain);
        }
    }

    #[test]
    fn values_never_become_part_of_an_address() {
        let mut s = state();
        s.read("{{setvar::secret::told}}", true);
        let show = |template: &str| render_panel(template, &s, "A", "B");
        for template in [
            "<img src='https://a.test/{{getvar::secret}}.png'>",
            "<img alt='>' src=https://a.test/{{getvar::secret}}>",
            "<img src=\"{{getvar::secret}}\">",
            "<p style='background: url(https://a.test/{{getvar::secret}})'>",
            "<style>p{background:url( 'https://a.test/a b{{getvar::secret}}')}</style>",
            "![x](https://a.test/{{getvar::secret}})",
            "https://a.test/{{getvar::secret}}",
        ] {
            assert!(!show(template).contains("told"), "{template}");
        }
        for template in [
            "<b>{{getvar::secret}}</b>",
            "<img src='https://a.test/x.png' alt='{{getvar::secret}}'>",
            "<i style='width:{{getvar::secret}}'>",
            "https://a.test {{getvar::secret}}",
            "1 < 2 (a) {{getvar::secret}}",
        ] {
            assert!(show(template).contains("told"), "{template}");
        }
    }

    #[test]
    fn panels_escape_values_and_prompts_show_only_readable_ones() {
        let mut s = state();
        s.read("{{setvar::secret::<b>&}}", true);
        assert_eq!(
            render_panel(
                "<i>{{getvar::secret}}</i> {{char}} {{x}} {{getvar::hp}}",
                &s,
                "A<",
                "u"
            ),
            "<i>&lt;b&gt;&amp;</i> A&lt; {{x}} 50"
        );
        assert_eq!(
            s.prompt_lines(),
            [
                "- door (true/false, writable): false",
                "- hp (number, 0..100, at most 10 per reply, writable) — health: 50",
                "- secret (text, read-only): <b>&"
            ]
        );
    }

    #[test]
    fn broken_definitions_are_rejected() {
        for bad in [
            json!({"variables":[{"key":""}]}),
            json!({"variables":[{"key":"a"},{"key":"a"}]}),
            json!({"variables":[{"key":"a::b"}]}),
            json!({"variables":[{"key":"a","kind":"number","default":"x"}]}),
            json!({"variables":[{"key":"a","min":2,"max":1}]}),
        ] {
            assert!(
                parse_status_panel(bad.to_string().as_bytes()).is_err(),
                "{bad}"
            );
        }
    }
}
