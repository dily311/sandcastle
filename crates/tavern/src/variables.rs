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
pub const MAX_CHANGES: usize = 100;
pub const MAX_BRIDGES_PER_PANEL: usize = 16;
pub const MAX_TOTAL_ACTIVE_BRIDGES: usize = 32;
pub const MAX_TRIM_STRINGS: usize = 16;
pub const MAX_TRIM_STRING_BYTES: usize = 128;
const OPEN: &str = "<updatevar";
const CLOSE: &str = "</updatevar>";
pub const MAX_RECALL_CHARS: usize = 200;
const HIDDEN_TAGS: [&str; 4] = ["updatevar", "recall", "note", "bgm"];

fn hidden_tag_head(rest: &str) -> Option<(&'static str, usize)> {
    let after_lt = rest.strip_prefix('<')?;
    for tag in HIDDEN_TAGS {
        if after_lt.len() >= tag.len()
            && after_lt.is_char_boundary(tag.len())
            && after_lt[..tag.len()].eq_ignore_ascii_case(tag)
        {
            let next = after_lt[tag.len()..].chars().next();
            if matches!(
                next,
                None | Some('>') | Some('/') | Some(' ') | Some('\t') | Some('\r') | Some('\n')
            ) {
                return Some((tag, 1 + tag.len()));
            }
        }
    }
    None
}

fn partial_hidden_tag_tail(rest: &str, streaming: bool) -> bool {
    let Some(after_lt) = rest.strip_prefix('<') else {
        return false;
    };
    let after_lt = after_lt.strip_prefix('/').unwrap_or(after_lt);
    if after_lt.is_empty() {
        return true;
    }
    let mut tags = HIDDEN_TAGS.iter().filter(|tag| streaming || **tag != "bgm");
    tags.any(|tag| {
        if after_lt.len() < tag.len() {
            tag[..after_lt.len()].eq_ignore_ascii_case(after_lt)
        } else {
            after_lt.is_char_boundary(tag.len())
                && after_lt[..tag.len()].eq_ignore_ascii_case(tag)
                && !after_lt[tag.len()..].contains('>')
                && (after_lt.len() == tag.len()
                    || after_lt[tag.len()..]
                        .starts_with(|c: char| c == '/' || c.is_ascii_whitespace()))
        }
    })
}

/// Extracts the first complete `<recall>...</recall>` request from `body`, up to 200 characters.
pub fn recall_request(body: &str) -> Option<String> {
    let mut i = 0;
    while let Some(pos) = body[i..].find('<') {
        let at = i + pos;
        let from_lt = &body[at..];
        let Some((tag, head_len)) = hidden_tag_head(from_lt) else {
            i = at + 1;
            continue;
        };
        if tag != "recall" {
            i = at + head_len;
            continue;
        }
        let after_head = &from_lt[head_len..];
        let gt = after_head.find('>')?;
        if after_head[..gt].trim_end().ends_with('/') {
            return None;
        }
        let inner_start = at + head_len + gt + 1;
        let close_pat = "</recall";
        let mut cursor = inner_start;
        while let Some(cpos) = body[cursor..].find('<') {
            let cand = cursor + cpos;
            let tail = &body[cand..];
            if tail.len() >= close_pat.len()
                && tail.is_char_boundary(close_pat.len())
                && tail[..close_pat.len()].eq_ignore_ascii_case(close_pat)
            {
                let after_close = &tail[close_pat.len()..];
                if after_close.starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
                    after_close.find('>')?;
                    let inner = body[inner_start..cand]
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let trimmed: String = inner.chars().take(MAX_RECALL_CHARS).collect();
                    let trimmed = trimmed.trim().to_owned();
                    return (!trimmed.is_empty()).then_some(trimmed);
                }
            }
            cursor = cand + 1;
        }
        return None;
    }
    None
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableKind {
    #[default]
    Text,
    Number,
    Boolean,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableUpdateMode {
    #[default]
    Native,
    RegexBridge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegexBridgeCapture {
    pub group_index: u32,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegexBridgeRule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    pub find_regex: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trim_strings: Vec<String>,
    #[serde(default)]
    pub substitute_regex: MacroMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u32>,
    pub captures: Vec<RegexBridgeCapture>,
    #[serde(default = "default_true")]
    pub strip_match: bool,
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeEffect {
    pub key: String,
    pub value: Value,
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
    #[serde(default)]
    pub update_mode: VariableUpdateMode,
}
impl VariableDef {
    pub(crate) fn bridge_writable(&self) -> bool {
        self.ai_write && self.update_mode == VariableUpdateMode::RegexBridge
    }
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StatusPanel {
    pub variables: Vec<VariableDef>,
    /// HTML with `{{getvar::key}}`, `{{char}}`, and `{{user}}`. Empty shows no panel.
    pub template: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bridges: Vec<RegexBridgeRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion_fingerprint: Option<String>,
}

pub fn valid_key(key: &str) -> bool {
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
        })
        && panel.bridges.len() <= MAX_BRIDGES_PER_PANEL
        && panel.bridges.iter().all(|rule| {
            let ctx = RegexContext {
                character: "char",
                user: "user",
                depth: 0,
            };
            let Some((re, _)) = rule.compile(&ctx) else {
                return false;
            };
            rule.captures.iter().all(|c| {
                (1..re.captures_len()).contains(&(c.group_index as usize))
                    && valid_key(&c.key)
                    && panel
                        .variables
                        .iter()
                        .any(|d| d.key == c.key && d.bridge_writable())
            })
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
pub fn coerce(kind: VariableKind, value: &Value) -> Option<Value> {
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

impl Change {
    pub fn set(key: &str, value: Value) -> Self {
        Self {
            key: key.into(),
            op: Op::Set(value),
            macro_form: false,
        }
    }
    pub fn add(key: &str, delta: f64) -> Self {
        Self {
            key: key.into(),
            op: Op::Add(delta),
            macro_form: false,
        }
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn is_set(&self) -> bool {
        matches!(self.op, Op::Set(_))
    }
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
fn take_macros(text: &str, mut found: impl FnMut(&str, Op, usize, usize)) -> String {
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
                found(
                    key,
                    op,
                    text.len() - after.len() - 2,
                    text.len() - tail.len(),
                );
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
    variable_change_spans(body)
        .into_iter()
        .map(|s| s.change)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpannedChange {
    pub start_byte: usize,
    pub end_byte: usize,
    pub change: Change,
}

/// All operations in one JSON block become effective at its closing tag.
pub fn variable_change_spans(body: &str) -> Vec<SpannedChange> {
    let mut out = vec![];
    let mut rest = body;
    loop {
        let tag = next_tag(rest);
        let before = tag.map_or(rest, |(before, _, _)| before);
        let offset = body.len() - rest.len();
        take_macros(before, |key, op, start, end| {
            out.push(SpannedChange {
                start_byte: offset + start,
                end_byte: offset + end,
                change: Change {
                    key: key.to_owned(),
                    op,
                    macro_form: true,
                },
            });
        });
        let Some((_, inner, after)) = tag else { break };
        if let Ok(effect) = serde_json::from_str::<Value>(inner.trim()) {
            let mut push = |key: &String, op| {
                if valid_key(key) {
                    out.push(SpannedChange {
                        start_byte: offset + before.len(),
                        end_byte: body.len() - after.len(),
                        change: Change {
                            key: key.clone(),
                            op,
                            macro_form: false,
                        },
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
/// also fits text that is still streaming, except `<bgm>`, which hides only when complete.
pub fn strip_variables(body: &str) -> String {
    strip_variables_with(body, false)
}

/// `streaming` also hides a `<bgm` at the end that may still become a complete tag.
pub fn strip_variables_with(body: &str, streaming: bool) -> String {
    let (out, changed) = scan_hidden(body, streaming, |_| {});
    let clean = take_macros(&out, |_, _, _, _| {});
    if changed {
        clean.trim_end().to_owned()
    } else {
        clean
    }
}

/// The text outside hidden tags, and whether any was left out. `bgm` gets the inside of each
/// complete `<bgm>` tag outside the other hidden tags.
pub(crate) fn scan_hidden(
    body: &str,
    streaming: bool,
    bgm: impl FnMut(std::ops::Range<usize>),
) -> (String, bool) {
    scan_hidden_with_ranges(body, streaming, bgm, |_| {})
}

/// Original byte offsets removed by the native, non-streaming renderer.
pub fn native_hidden_ranges(body: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    scan_hidden_with_ranges(body, false, |_| {}, |r| ranges.push(r));
    ranges
}
fn scan_hidden_with_ranges(
    body: &str,
    streaming: bool,
    mut bgm: impl FnMut(std::ops::Range<usize>),
    mut removed: impl FnMut(std::ops::Range<usize>),
) -> (String, bool) {
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    let mut changed = false;
    while i < body.len() {
        let rest = &body[i..];
        let Some(lt) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        let from_lt = &rest[lt..];
        if let Some(("bgm", _)) = hidden_tag_head(from_lt) {
            let at = i + lt;
            if let Some(tag) = crate::bgm::bgm_tag_at(body, at) {
                changed = true;
                out.push_str(rest[..lt].trim_end_matches([' ', '\t']));
                if let Some(inner) = tag.inner {
                    bgm(inner);
                }
                removed(at..tag.end);
                i = tag.end;
                continue;
            }
            if streaming && crate::bgm::may_become_bgm(body, at) {
                changed = true;
                out.push_str(rest[..lt].trim_end_matches([' ', '\t']));
                break;
            }
            out.push_str(&rest[..=lt]);
            i += lt + 1;
            continue;
        }
        if let Some((tag, head_len)) = hidden_tag_head(from_lt) {
            changed = true;
            out.push_str(rest[..lt].trim_end_matches([' ', '\t']));
            let after_head = &from_lt[head_len..];
            let start = i + lt;
            let Some(gt) = after_head.find('>') else {
                removed(start..body.len());
                break;
            };
            let self_closing = after_head[..gt].trim_end().ends_with('/');
            i += lt + head_len + gt + 1;
            if self_closing {
                removed(start..i);
                continue;
            }
            let close_pat = format!("</{tag}");
            let mut cursor = i;
            let mut closed = None;
            while let Some(pos) = body[cursor..].find('<') {
                let cand = cursor + pos;
                let tail = &body[cand..];
                if tail.len() >= close_pat.len()
                    && tail.is_char_boundary(close_pat.len())
                    && tail[..close_pat.len()].eq_ignore_ascii_case(&close_pat)
                {
                    let after_close = &tail[close_pat.len()..];
                    if after_close.starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
                        if let Some(end_gt) = after_close.find('>') {
                            closed = Some(cand + close_pat.len() + end_gt + 1);
                        } else {
                            closed = Some(body.len());
                        }
                        break;
                    }
                }
                cursor = cand + 1;
            }
            i = closed.unwrap_or(body.len());
            removed(start..i);
            continue;
        }
        if partial_hidden_tag_tail(from_lt, streaming) && !from_lt.contains('>') {
            removed(i + lt..body.len());
            changed = true;
            out.push_str(rest[..lt].trim_end_matches([' ', '\t']));
            break;
        }
        out.push_str(&rest[..=lt]);
        i += lt + 1;
    }
    (out, changed)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub key: String,
    pub from: Option<Value>,
    pub to: Value,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PromptSections {
    pub native_lines: Vec<String>,
    pub native_has_writable: bool,
    pub bridge_lines: Vec<String>,
}

/// Definitions by key, with the values the visible messages produced so far.
#[derive(Debug, Clone, Default)]
pub struct VariableState {
    pub defs: BTreeMap<String, VariableDef>,
    pub values: Values,
    event_baselines: BTreeMap<String, Option<f64>>,
    event_active: bool,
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
            ..Default::default()
        }
    }

    /// Keep the same baseline across all segments, including trusted writes between AI writes.
    pub fn begin_event(&mut self) {
        self.event_active = true;
        self.event_baselines.clear();
    }
    pub fn end_event(&mut self) {
        self.event_active = false;
        self.event_baselines.clear();
    }
    pub fn get(&self, key: &str) -> Option<Value> {
        self.values.get(key).cloned().or_else(|| {
            let def = self.defs.get(key)?;
            coerce(def.kind, def.default.as_ref()?)
        })
    }
    /// `trusted` is the person: no step limit, and every variable is writable.
    pub fn apply(&mut self, change: &Change, trusted: bool) -> Option<Applied> {
        self.apply_checked(change, trusted)
            .filter(|a| a.from.as_ref() != Some(&a.to))
    }

    /// Unlike apply(), distinguish a valid same-value write (which can change provenance)
    /// from a rejected operation.
    pub fn apply_checked(&mut self, change: &Change, trusted: bool) -> Option<Applied> {
        self.write(change, trusted, VariableUpdateMode::Native)
    }
    pub fn apply_bridge_checked(&mut self, effect: &BridgeEffect) -> Option<Applied> {
        self.write(
            &Change::set(&effect.key, effect.value.clone()),
            false,
            VariableUpdateMode::RegexBridge,
        )
    }
    fn write(
        &mut self,
        change: &Change,
        trusted: bool,
        mode: VariableUpdateMode,
    ) -> Option<Applied> {
        if !valid_key(&change.key) {
            return None;
        }
        let def = self.defs.get(&change.key);
        let allowed =
            trusted || def.map_or(change.macro_form, |d| d.ai_write && d.update_mode == mode);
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
            if let Some(step) = def.max_step {
                let baseline = if self.event_active {
                    *self
                        .event_baselines
                        .entry(change.key.clone())
                        .or_insert(old)
                } else {
                    old
                };
                if let Some(start) = baseline.filter(|_| !trusted) {
                    n = n.clamp(start - step, start + step);
                }
            }
            n = n
                .max(def.min.unwrap_or(f64::MIN))
                .min(def.max.unwrap_or(f64::MAX));
            to = number(n)?;
            if let Some(slot) = self.event_baselines.get_mut(&change.key) {
                slot.get_or_insert(n);
            }
        }
        if from.as_ref() != Some(&to) {
            self.values.insert(change.key.clone(), to.clone());
        }
        Some(Applied {
            key: change.key.clone(),
            from,
            to,
        })
    }
    pub fn read(&mut self, body: &str, trusted: bool) -> Vec<Applied> {
        let standalone = !self.event_active;
        if standalone {
            self.begin_event();
        }
        let applied = variable_changes(body)
            .iter()
            .filter_map(|c| self.apply(c, trusted))
            .collect();
        if standalone {
            self.end_event();
        }
        applied
    }
    /// One line per variable the model may see.
    pub fn prompt_lines(&self) -> Vec<String> {
        self.readable_lines().map(|(_, line)| line).collect()
    }
    pub fn prompt_sections(&self) -> PromptSections {
        let mut sections = PromptSections::default();
        for (d, line) in self.readable_lines() {
            if d.update_mode == VariableUpdateMode::Native {
                sections.native_has_writable |= d.ai_write;
                sections.native_lines.push(line);
            } else {
                sections.bridge_lines.push(line);
            }
        }
        sections
    }
    fn readable_lines(&self) -> impl Iterator<Item = (&VariableDef, String)> {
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
                notes.push(
                    if d.bridge_writable() {
                        "regex bridge"
                    } else if d.ai_write {
                        "writable"
                    } else {
                        "read-only"
                    }
                    .to_owned(),
                );
                let meaning = match d.description.trim() {
                    "" => String::new(),
                    text => format!(" — {text}"),
                };
                let value = self
                    .get(&d.key)
                    .map_or_else(|| "(unset)".to_owned(), |v| text(&v));
                (
                    d,
                    format!("- {} ({}){meaning}: {value}", d.key, notes.join(", ")),
                )
            })
    }
    /// Runs setters and fills `{{getvar::key}}`, as presets and lorebooks expect.
    pub fn expand(&mut self, template: &str) -> String {
        self.expand_with_access(template, false)
    }
    pub fn expand_for_prompt(&mut self, template: &str) -> String {
        self.expand_with_access(template, true)
    }
    fn expand_with_access(&mut self, template: &str, prompt: bool) -> String {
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
                let key = key.trim();
                if !prompt || self.defs.get(key).is_none_or(|d| d.ai_read || d.ai_write) {
                    out.push_str(&self.get(key).map(|v| text(&v)).unwrap_or_default());
                }
            } else {
                let mut changes = vec![];
                let left = take_macros(&whole, |key, op, _, _| {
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

mod panel;
pub use panel::*;
mod excerpt;
pub use excerpt::history_excerpt;
pub(crate) use excerpt::{has_visible_text, hidden_spans};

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
        assert_eq!(
            strip_variables(
                "\"잠깐…\" <recall>first meeting, 서점</recall>\n<note kind=\"turn\" key=\"k\">secret</note><note key=\"old\" done />"
            ),
            "\"잠깐…\""
        );
        for partial in [
            "말 <",
            "말 <upd",
            "말 <updateVar>{\"set\"",
            "말 <updateVar>{}</update",
            "말 <re",
            "말 <recall",
            "말 <recall>first meeting",
            "말 <recall>first</re",
            "말 <no",
            "말 <note kind=\"turn\"",
            "말 <note kind=\"turn\">secret",
            "말 <note key=\"x\" done /",
        ] {
            assert_eq!(strip_variables(partial), "말", "{partial}");
        }
        for plain in [
            "1 < 2",
            "a <b>c</b> ",
            "{{char}} {{getvar::x}}",
            "말 <notebook>x</notebook>",
            "말 <record>x</record>",
        ] {
            assert_eq!(strip_variables(plain), plain, "{plain}");
        }
        assert_eq!(
            recall_request(
                "음… <RECALL> first meeting, 달빛서점 </recall><recall>ignored second</recall>"
            ),
            Some("first meeting, 달빛서점".into())
        );
        assert_eq!(
            recall_request(&format!("<recall>{}</recall>", "가".repeat(250)))
                .unwrap()
                .chars()
                .count(),
            200
        );
        assert_eq!(recall_request("아무 태그 없음"), None);
        assert_eq!(recall_request("<recall>   </recall>"), None);
        assert_eq!(recall_request("끊긴 <recall>달빛서점"), None);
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
