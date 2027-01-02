use crate::{Result, TavernError};
use serde::{Deserialize, Serialize};
pub const MAX_RULES: usize = 128;
pub const MAX_PATTERN_BYTES: usize = 2048;
pub const MAX_REPLACEMENT_BYTES: usize = 4096;
pub const MAX_COMPILED_REGEX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_INPUT_BYTES: usize = 256 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_MATCHES_PER_RULE: usize = 1024;
pub const MAX_TOTAL_MATCHES: usize = 8192;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RegexPlacement {
    UserInput,
    AiOutput,
    WorldInfo,
    Prompt,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegexTarget {
    Prompt,
    Stored,
    /// On screen only.
    Display,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MacroMode {
    #[default]
    None,
    Raw,
    Escaped,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct RegexScript {
    pub id: String,
    #[serde(alias = "script_name")]
    pub script_name: String,
    #[serde(alias = "find_regex")]
    pub find_regex: String,
    #[serde(alias = "replace_string")]
    pub replace_string: String,
    #[serde(alias = "trim_strings")]
    pub trim_strings: Vec<String>,
    pub placement: Vec<RegexPlacement>,
    pub disabled: bool,
    #[serde(alias = "markdown_only")]
    pub markdown_only: bool,
    #[serde(alias = "prompt_only")]
    pub prompt_only: bool,
    #[serde(alias = "run_on_edit")]
    pub run_on_edit: bool,
    #[serde(alias = "substitute_regex")]
    pub substitute_regex: MacroMode,
    #[serde(alias = "min_depth")]
    pub min_depth: Option<u32>,
    #[serde(alias = "max_depth")]
    pub max_depth: Option<u32>,
}
impl RegexScript {
    /// `markdownOnly` rules change what is shown. With `promptOnly` as well, also what is sent.
    fn is_for(&self, target: RegexTarget) -> bool {
        match target {
            RegexTarget::Display => self.markdown_only,
            RegexTarget::Prompt => !self.markdown_only || self.prompt_only,
            RegexTarget::Stored => !self.markdown_only,
        }
    }
}
#[derive(Default, Clone, Copy)]
pub struct RegexContext<'a> {
    pub character: &'a str,
    pub user: &'a str,
    pub depth: u32,
}
#[derive(Debug, Default)]
pub struct RegexOutput {
    pub text: String,
    pub skipped_rules: u32,
    pub applied_rules: u32,
}
fn push(s: &mut String, v: &str, limit: usize) -> Option<()> {
    if s.len().checked_add(v.len())? > limit {
        return None;
    }
    s.push_str(v);
    Some(())
}
pub fn expand_macros_bounded(
    template: &str,
    character: &str,
    user: &str,
    limit: usize,
) -> Option<String> {
    expand(template, character, user, limit, false)
}
fn expand(mut t: &str, character: &str, user: &str, limit: usize, escape: bool) -> Option<String> {
    let mut out = String::new();
    while let Some((lit, rest)) = t.split_once("{{") {
        push(&mut out, lit, limit)?;
        let value = if let Some(end) = rest.strip_prefix("char}}") {
            t = end;
            character
        } else if let Some(end) = rest.strip_prefix("user}}") {
            t = end;
            user
        } else {
            push(&mut out, "{{", limit)?;
            t = rest;
            continue;
        };
        if escape {
            for c in value.chars() {
                if regex::escape(c.encode_utf8(&mut [0; 4])).len() != c.len_utf8() {
                    push(&mut out, "\\", limit)?;
                }
                push(&mut out, c.encode_utf8(&mut [0; 4]), limit)?;
            }
        } else {
            push(&mut out, value, limit)?;
        }
    }
    push(&mut out, t, limit)?;
    Some(out)
}
fn compile(r: &RegexScript, c: &RegexContext) -> Option<(fancy_regex::Regex, bool)> {
    compile_for_analysis(r, c).map(|(re, global, _)| (re, global))
}
pub(crate) fn compile_for_analysis(
    r: &RegexScript,
    c: &RegexContext,
) -> Option<(fancy_regex::Regex, bool, String)> {
    if r.find_regex.is_empty()
        || r.find_regex.len() > MAX_PATTERN_BYTES
        || r.replace_string.len() > MAX_REPLACEMENT_BYTES
    {
        return None;
    }
    let (pat, flags) = if let Some(rest) = r.find_regex.strip_prefix('/') {
        rest.rsplit_once('/')?
    } else {
        (r.find_regex.as_str(), "")
    };
    let pat = if r.substitute_regex == MacroMode::None {
        pat.to_owned()
    } else {
        expand(
            pat,
            c.character,
            c.user,
            MAX_PATTERN_BYTES,
            r.substitute_regex == MacroMode::Escaped,
        )?
    };
    let (source, global) = pattern_source(&pat, flags).ok()?;
    Some((compile_pattern(&source).ok()?, global, source))
}

/// Both scripts and World Info use the same size and backtracking limits.
pub(crate) fn pattern_source(pat: &str, flags: &str) -> Result<(String, bool)> {
    let mut mods = String::new();
    let mut global = false;
    for ch in flags.chars() {
        match ch {
            'g' if !global => global = true,
            'i' | 's' | 'm' if !mods.contains(ch) => mods.push(ch),
            _ => return Err(TavernError::Regex),
        }
    }
    let mut source = if mods.is_empty() {
        String::new()
    } else {
        format!("(?{mods})")
    };
    push(&mut source, pat, MAX_PATTERN_BYTES).ok_or(TavernError::Limit)?;
    Ok((source, global))
}
pub(crate) fn compile_pattern(source: &str) -> Result<fancy_regex::Regex> {
    use fancy_regex::{CompileError, Error, ParseError};
    fancy_regex::RegexBuilder::new(source)
        .delegate_size_limit(MAX_COMPILED_REGEX_BYTES)
        .delegate_dfa_size_limit(MAX_COMPILED_REGEX_BYTES)
        // Do not rewrite nested repeats before the VM applies its backtracking budget.
        .optimize(false)
        .max_prog_size(MAX_COMPILED_REGEX_BYTES)
        .backtrack_limit(10_000)
        .build()
        .map_err(|err| match err {
            Error::ParseError(_, ParseError::RecursionExceeded) => TavernError::Limit,
            Error::CompileError(cause) => match *cause {
                CompileError::PatternTooComplex => TavernError::Limit,
                CompileError::InnerError(e) if e.size_limit().is_some() => TavernError::Limit,
                _ => TavernError::Regex,
            },
            _ => TavernError::Regex,
        })
}
pub fn validate_regex_script(r: &RegexScript) -> Result<()> {
    compile(
        r,
        &RegexContext {
            character: "char",
            user: "user",
            depth: 0,
        },
    )
    .ok_or(TavernError::Regex)?;
    Ok(())
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReplacementToken<'a> {
    Literal(&'a str),
    Group(usize),
    Dollar,
}

pub(crate) fn tokenize_replacement(mut repl: &str) -> Vec<ReplacementToken<'_>> {
    use ReplacementToken::*;
    let mut tokens = Vec::new();
    while let Some((literal, next)) = repl.split_once('$') {
        if !literal.is_empty() {
            tokens.push(Literal(literal));
        }
        let digits = next.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            tokens.push(Dollar);
            repl = next.strip_prefix('$').unwrap_or(next);
        } else {
            // Overflowing references are out of range for every compiled pattern.
            tokens.push(Group(next[..digits].parse().unwrap_or(usize::MAX)));
            repl = &next[digits..];
        }
    }
    if !repl.is_empty() {
        tokens.push(Literal(repl));
    }
    tokens
}

pub(crate) fn trim_capture<'a>(text: &'a str, trims: &[String]) -> std::borrow::Cow<'a, str> {
    let mut text = std::borrow::Cow::Borrowed(text);
    for trim in trims.iter().filter(|s| !s.is_empty()) {
        text = text.replace(trim, "").into();
    }
    text
}

fn replace(
    r: &RegexScript,
    c: &RegexContext,
    s: &str,
    total: &mut usize,
) -> Option<(String, bool)> {
    if s.len() > MAX_INPUT_BYTES {
        return None;
    }
    let (re, global) = compile(r, c)?;
    let repl = expand_macros_bounded(
        &r.replace_string,
        c.character,
        c.user,
        MAX_REPLACEMENT_BYTES,
    )?;
    let mut out = String::new();
    let tokens = tokenize_replacement(&repl);
    let mut cursor = 0;
    let mut pos = 0;
    let mut count = 0;
    while let Some(caps) = re.captures_from_pos(s, pos).ok()? {
        if count >= MAX_MATCHES_PER_RULE || *total >= MAX_TOTAL_MATCHES {
            return None;
        }
        count += 1;
        *total += 1;
        let m = caps.get(0)?;
        push(&mut out, &s[cursor..m.start()], MAX_OUTPUT_BYTES)?;
        for token in &tokens {
            match *token {
                ReplacementToken::Literal(s) => push(&mut out, s, MAX_OUTPUT_BYTES)?,
                ReplacementToken::Dollar => push(&mut out, "$", MAX_OUTPUT_BYTES)?,
                ReplacementToken::Group(index) => {
                    if let Some(group) = (index < caps.len()).then(|| caps.get(index)).flatten() {
                        push(
                            &mut out,
                            &trim_capture(group.as_str(), &r.trim_strings),
                            MAX_OUTPUT_BYTES,
                        )?;
                    }
                }
            }
        }
        cursor = m.end();
        pos = cursor;
        if !global || pos == s.len() {
            break;
        }
        if m.start() == m.end() {
            pos += s[pos..].chars().next()?.len_utf8();
        }
    }
    push(&mut out, &s[cursor..], MAX_OUTPUT_BYTES)?;
    Some((out, count != 0))
}
pub struct RegexProcessor<'a>(pub &'a [RegexScript]);
impl RegexProcessor<'_> {
    pub fn apply_world_info(&self, s: &str, c: &RegexContext) -> String {
        self.apply_prompt(s, RegexPlacement::WorldInfo, c)
    }
    pub fn apply_prompt(&self, s: &str, p: RegexPlacement, c: &RegexContext) -> String {
        self.apply(s, p, RegexTarget::Prompt, c, false).text
    }
    pub fn apply(
        &self,
        s: &str,
        p: RegexPlacement,
        target: RegexTarget,
        c: &RegexContext,
        edit: bool,
    ) -> RegexOutput {
        let mut out = RegexOutput {
            text: s.into(),
            ..Default::default()
        };
        let mut total = 0;
        for (i, r) in self.0.iter().enumerate() {
            if r.disabled
                || !r.is_for(target)
                || r.prompt_only && target == RegexTarget::Stored
                || edit && !r.run_on_edit
                || r.min_depth.is_some_and(|n| c.depth < n)
                || r.max_depth.is_some_and(|n| c.depth > n)
                || !(r.placement.contains(&p)
                    || target == RegexTarget::Prompt
                        && r.placement.contains(&RegexPlacement::Prompt))
            {
                continue;
            }
            if i >= MAX_RULES || total >= MAX_TOTAL_MATCHES {
                out.skipped_rules += 1;
                continue;
            }
            match replace(r, c, &out.text, &mut total) {
                Some((text, true)) => {
                    out.text = text;
                    out.applied_rules += 1
                }
                Some(_) => {}
                None => out.skipped_rules += 1,
            }
        }
        out
    }
}
