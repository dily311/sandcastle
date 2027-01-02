//! Compiled regex adapters for status panels. Captures are untrusted data, never body setters.
use crate::regex_engine::{
    compile_for_analysis, tokenize_replacement, trim_capture, ReplacementToken,
};
use crate::variables::{coerce, hidden_spans, valid_key};
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegexBridgeEligibility {
    Automatic,
    ReviewRequired,
    TemplateOnly,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegexBridgeWarning {
    StrippedScript,
    InlineEventHandler,
    UnsupportedCbs,
    MacroModeRaw,
    WholeMatchRef,
    OutOfRangeCapture,
    NoCapturesFound,
    PromptOverlapHint,
    ExistingKeyCollision,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexBridgeAnalysis {
    pub eligibility: RegexBridgeEligibility,
    pub warnings: Vec<RegexBridgeWarning>,
    pub panel: StatusPanel,
}

// Pattern text is only a hint. Discard all positional guesses if the compiler disagrees.
#[derive(Default)]
struct Hint {
    label: Option<String>,
    kind: VariableKind,
    min: Option<f64>,
    max: Option<f64>,
}
fn label(prefix: &str) -> Option<String> {
    let clean = prefix
        .trim_end()
        .trim_end_matches(['*', '+', '?'])
        .trim_end_matches(r"\s")
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '=' | '：'));
    let key = clean
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    valid_key(key).then(|| key.into())
}

fn infer(source: &str) -> Vec<Hint> {
    let mut hints = vec![];
    let mut stack = vec![];
    let mut escaped = false;
    let mut class = false;
    for (i, c) in source.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '[' => class = true,
            ']' => class = false,
            '(' if !class => {
                let tail = &source[i + 1..];
                let named = tail.starts_with("?P<")
                    || (tail.starts_with("?<")
                        && !tail.starts_with("?<=")
                        && !tail.starts_with("?<!"));
                let capture = !tail.starts_with('?') || named;
                let index = capture.then(|| {
                    hints.push(Hint {
                        label: label(&source[..i]),
                        ..Hint::default()
                    });
                    hints.len() - 1
                });
                let skip = if named {
                    tail.find('>').map_or(0, |p| p + 1)
                } else {
                    0
                };
                stack.push((index, i + 1 + skip));
            }
            ')' if !class => {
                let Some((Some(index), start)) = stack.pop() else {
                    continue;
                };
                let Some(body) = source.get(start..i) else {
                    continue;
                };
                let hint = &mut hints[index];
                if matches!(
                    body.to_ascii_lowercase().as_str(),
                    "true|false" | "false|true"
                ) {
                    hint.kind = VariableKind::Boolean;
                } else if body.contains(r"\d") || body.contains("[0-9]") {
                    hint.kind = VariableKind::Number;
                    if !body.contains('-') || body.starts_with("[0-9]") {
                        hint.min = Some(0.);
                    }
                    let suffix = source[i + 1..]
                        .trim_start()
                        .trim_start_matches(r"\s*")
                        .trim_start_matches('\\');
                    if suffix.starts_with('%') {
                        hint.max = Some(100.);
                    } else if let Some(max) = suffix.strip_prefix('/') {
                        let digits: String = max
                            .trim_start()
                            .chars()
                            .take_while(char::is_ascii_digit)
                            .collect();
                        hint.max = digits.parse::<f64>().ok().filter(|n| n.is_finite());
                    }
                }
            }
            _ => {}
        }
    }
    hints
}

fn clean_replacement(repl: &str, warnings: &mut BTreeSet<RegexBridgeWarning>) -> Option<String> {
    use RegexBridgeWarning::*;
    let scripts = regex::Regex::new(r"(?is)<script\b[^>]*>.*?(?:</script\s*>|\z)").ok()?;
    let handlers =
        regex::Regex::new(r#"(?i)\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).ok()?;
    let mut clean = repl.to_owned();
    for (pattern, code) in [(scripts, StrippedScript), (handlers, InlineEventHandler)] {
        if pattern.is_match(&clean) {
            warnings.insert(code);
            clean = pattern.replace_all(&clean, "").into_owned();
        }
    }
    for part in clean.split("{{").skip(1) {
        if !part.starts_with("char}}")
            && !part.starts_with("user}}")
            && !part.starts_with("getvar::")
        {
            warnings.insert(UnsupportedCbs);
        }
    }
    Some(clean)
}

pub fn analyze_regex_script(script: &RegexScript, ctx: &RegexContext) -> RegexBridgeAnalysis {
    analyze_regex_script_with_defs(script, ctx, &Definitions::new())
}

pub fn analyze_regex_script_with_defs(
    script: &RegexScript,
    ctx: &RegexContext,
    defs: &Definitions,
) -> RegexBridgeAnalysis {
    use RegexBridgeEligibility::*;
    use RegexBridgeWarning::*;
    let mut warnings = BTreeSet::new();
    if script.substitute_regex == MacroMode::Raw {
        warnings.insert(MacroModeRaw);
    }
    if script.prompt_only || !script.markdown_only {
        warnings.insert(PromptOverlapHint);
    }
    let Some((re, _, source)) = compile_for_analysis(script, ctx) else {
        return RegexBridgeAnalysis {
            eligibility: Unsupported,
            warnings: warnings.into_iter().collect(),
            panel: StatusPanel::default(),
        };
    };
    let mut panel = StatusPanel::default();
    let mut hints = infer(&source);
    if hints.len() + 1 != re.captures_len() {
        hints.clear();
    }
    if re.captures_len() == 1 {
        warnings.insert(NoCapturesFound);
    }
    let clean = clean_replacement(&script.replace_string, &mut warnings).unwrap_or_default();
    let tokens = tokenize_replacement(&clean);
    let mut labels = BTreeMap::new();
    for pair in tokens.windows(2) {
        if let [ReplacementToken::Literal(prefix), ReplacementToken::Group(i)] = pair {
            if let Some(name) = label(prefix) {
                labels.insert(*i, name);
            }
        }
    }
    let mut used = BTreeSet::new();
    let mut captures = vec![];
    for (i, name) in re.capture_names().enumerate().skip(1) {
        let hint = hints.get(i - 1);
        let base = name
            .map(str::to_owned)
            .or_else(|| hint.and_then(|h| h.label.clone()))
            .or_else(|| labels.remove(&i))
            .filter(|key| valid_key(key))
            .unwrap_or_else(|| format!("group_{i}"));
        let mut key = base;
        let mut suffix = 0;
        while !used.insert(key.clone()) {
            warnings.insert(ExistingKeyCollision);
            suffix += 1;
            key = format!("group_{i}_{suffix}");
        }
        if defs.contains_key(&key) {
            warnings.insert(ExistingKeyCollision);
        }
        captures.push(RegexBridgeCapture {
            group_index: i as u32,
            key: key.clone(),
        });
        panel.variables.push(VariableDef {
            key,
            kind: hint.map_or(VariableKind::Text, |h| h.kind),
            min: hint.and_then(|h| h.min),
            max: hint.and_then(|h| h.max),
            ai_read: true,
            ai_write: true,
            update_mode: VariableUpdateMode::RegexBridge,
            ..Default::default()
        });
    }
    let mut whole_key = None;
    for token in tokens {
        match token {
            ReplacementToken::Dollar => panel.template.push('$'),
            ReplacementToken::Literal(s) => panel.template.push_str(s),
            ReplacementToken::Group(0) => {
                // Group zero cannot be registered as a bridge capture. Give a template-only
                // conversion one editable slot for the whole match, distinct from group 1.
                warnings.insert(WholeMatchRef);
                let key = whole_key.get_or_insert_with(|| {
                    let mut key = String::from("whole_match");
                    let mut suffix = 0;
                    while used.contains(&key) || defs.contains_key(&key) {
                        warnings.insert(ExistingKeyCollision);
                        suffix += 1;
                        key = format!("whole_match_{suffix}");
                    }
                    panel.variables.push(VariableDef {
                        key: key.clone(),
                        ai_read: true,
                        ai_write: true,
                        ..Default::default()
                    });
                    key
                });
                panel.template.push_str(&format!("{{{{getvar::{key}}}}}"));
            }
            ReplacementToken::Group(i) => {
                if let Some(capture) = captures.get(i - 1) {
                    panel
                        .template
                        .push_str(&format!("{{{{getvar::{}}}}}", capture.key));
                } else {
                    warnings.insert(OutOfRangeCapture);
                }
            }
        }
    }
    let eligibility =
        if panel.variables.len() > MAX_VARIABLES || panel.template.len() > MAX_TEMPLATE_BYTES {
            Unsupported
        } else if captures.is_empty()
            || script.substitute_regex == MacroMode::Raw
            || !valid_trims(&script.trim_strings)
            || warnings.contains(&WholeMatchRef)
        {
            TemplateOnly
        } else if warnings.is_empty() {
            Automatic
        } else {
            ReviewRequired
        };
    if matches!(eligibility, Automatic | ReviewRequired) {
        panel.bridges.push(RegexBridgeRule {
            id: script.id.clone(),
            source_item_id: None,
            source_hash: None,
            find_regex: script.find_regex.clone(),
            trim_strings: script.trim_strings.clone(),
            substitute_regex: script.substitute_regex,
            min_depth: script.min_depth,
            max_depth: script.max_depth,
            captures,
            strip_match: true,
        });
    } else {
        for def in &mut panel.variables {
            def.update_mode = VariableUpdateMode::Native;
        }
    }
    RegexBridgeAnalysis {
        eligibility,
        warnings: warnings.into_iter().collect(),
        panel,
    }
}

impl RegexBridgeRule {
    pub(crate) fn compile(&self, ctx: &RegexContext) -> Option<(fancy_regex::Regex, bool)> {
        if self.substitute_regex == MacroMode::Raw
            || !valid_trims(&self.trim_strings)
            || self.find_regex.len() > MAX_PATTERN_BYTES
        {
            return None;
        }
        let script = RegexScript {
            find_regex: self.find_regex.clone(),
            substitute_regex: self.substitute_regex,
            ..Default::default()
        };
        compile_for_analysis(&script, ctx).map(|(re, global, _)| (re, global))
    }
}
fn valid_trims(trims: &[String]) -> bool {
    trims.len() <= MAX_TRIM_STRINGS && trims.iter().all(|s| s.len() <= MAX_TRIM_STRING_BYTES)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeRunResult {
    pub clean_body: String,
    pub effects: Vec<BridgeEffect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgePreview {
    pub clean_body: String,
    pub effects: Vec<BridgeEffect>,
    pub removed_spans: Vec<Range<usize>>,
}

type Definitions = BTreeMap<String, VariableDef>;

fn overlaps(hidden: &[Range<usize>], m: &fancy_regex::Match<'_>) -> Option<usize> {
    let next = hidden.partition_point(|r| r.end <= m.start());
    hidden
        .get(next)
        .filter(|r| r.start < m.end() || r.contains(&m.start()))
        .map(|r| r.end)
}

#[derive(Default)]
struct Batch {
    effects: Vec<BridgeEffect>,
    removals: Vec<Range<usize>>,
}

// Stage a rule before changing either output. A backtracking or match-limit error rolls it back.
fn collect(
    body: &str,
    rule: &RegexBridgeRule,
    defs: &Definitions,
    ctx: &RegexContext,
    budget: usize,
    total: &mut usize,
) -> Option<Batch> {
    if budget == 0
        || rule.min_depth.is_some_and(|n| ctx.depth < n)
        || rule.max_depth.is_some_and(|n| ctx.depth > n)
    {
        return None;
    }
    let (re, global) = rule.compile(ctx)?;
    let mappings: Vec<_> = rule
        .captures
        .iter()
        .filter_map(|capture| {
            let index = capture.group_index as usize;
            let def = defs.get(&capture.key)?;
            (def.key == capture.key
                && def.bridge_writable()
                && valid_key(&capture.key)
                && (1..re.captures_len()).contains(&index))
            .then_some((index, def))
        })
        .collect();
    if mappings.is_empty() {
        return None;
    }
    let hidden = hidden_spans(body, false);
    let mut batch = Batch::default();
    let mut pos = 0;
    let mut matches = 0;
    while let Some(caps) = re.captures_from_pos(body, pos).ok()? {
        matches += 1;
        *total += 1;
        if matches > MAX_MATCHES_PER_RULE || *total > MAX_TOTAL_MATCHES {
            return None;
        }
        let m = caps.get(0)?;
        if let Some(end) = overlaps(&hidden, &m) {
            pos = end;
            if pos == body.len() {
                break;
            }
            continue;
        }
        let before = batch.effects.len();
        for &(index, def) in &mappings {
            let Some(group) = caps.get(index) else {
                continue;
            };
            // Lookarounds can capture text outside group zero.
            if overlaps(&hidden, &group).is_some() {
                continue;
            }
            let trimmed = trim_capture(group.as_str(), &rule.trim_strings);
            let Some(value) = coerce(def.kind, &serde_json::Value::String(trimmed.into_owned()))
            else {
                continue;
            };
            if batch.effects.len() == budget {
                batch.effects.truncate(before);
                break;
            }
            batch.effects.push(BridgeEffect {
                key: def.key.clone(),
                value,
            });
        }
        if rule.strip_match && batch.effects.len() > before && m.start() < m.end() {
            batch.removals.push(m.start()..m.end());
        }
        pos = m.end();
        if !global || pos == body.len() || batch.effects.len() == budget {
            break;
        }
        if m.start() == m.end() {
            pos += body[pos..].chars().next()?.len_utf8();
        }
    }
    Some(batch)
}

fn strip_matches(body: &str, removals: &mut Vec<Range<usize>>) -> Option<String> {
    if removals.is_empty() {
        return None;
    }
    let mut clean = String::with_capacity(body.len());
    let mut pos = 0;
    for range in removals.iter() {
        clean.push_str(&body[pos..range.start]);
        pos = range.end;
    }
    clean.push_str(&body[pos..]);
    // A reply consisting solely of a status panel still needs a visible message.
    if !has_visible_text(&clean) {
        removals.clear();
        None
    } else {
        Some(clean)
    }
}

fn run(
    body: &str,
    rules: &[RegexBridgeRule],
    defs: &Definitions,
    ctx: &RegexContext,
    native_change_count: usize,
) -> BridgePreview {
    let mut preview = BridgePreview {
        clean_body: body.into(),
        effects: vec![],
        removed_spans: vec![],
    };
    let mut budget = MAX_CHANGES.saturating_sub(native_change_count);
    if body.len() > MAX_INPUT_BYTES {
        return preview;
    }
    let mut total = 0;
    for rule in rules.iter().take(MAX_TOTAL_ACTIVE_BRIDGES) {
        if budget == 0 || total >= MAX_TOTAL_MATCHES {
            break;
        }
        let Some(mut batch) = collect(&preview.clean_body, rule, defs, ctx, budget, &mut total)
        else {
            continue;
        };
        budget -= batch.effects.len();
        if let Some(clean) = strip_matches(&preview.clean_body, &mut batch.removals) {
            preview.clean_body = clean;
            if rules.len() == 1 {
                preview.removed_spans = batch.removals;
            }
        }
        preview.effects.extend(batch.effects);
    }
    // Preserve the order of the last successful writes.
    let mut seen = BTreeSet::new();
    preview.effects.reverse();
    preview.effects.retain(|e| seen.insert(e.key.clone()));
    preview.effects.reverse();
    preview
}

pub fn apply_regex_bridges(
    body: &str,
    rules: &[RegexBridgeRule],
    defs: &Definitions,
    ctx: &RegexContext,
    native_change_count: usize,
) -> BridgeRunResult {
    let result = run(body, rules, defs, ctx, native_change_count);
    BridgeRunResult {
        clean_body: result.clean_body,
        effects: result.effects,
    }
}

pub fn preview_bridge_on_sample(
    body: &str,
    rule: &RegexBridgeRule,
    defs: &Definitions,
    ctx: &RegexContext,
) -> BridgePreview {
    run(
        body,
        std::slice::from_ref(rule),
        defs,
        ctx,
        variable_changes(body).len(),
    )
}
