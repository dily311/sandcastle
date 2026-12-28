use super::{as_number, text, VariableState, MAX_TEMPLATE_BYTES};
use serde::{Deserialize, Serialize};
use std::ops::Range;

mod context;
mod expression;
use context::{Context, HtmlContext};

pub const MAX_TEMPLATE_DEPTH: usize = 16;
pub const MAX_EXPR_DEPTH: usize = 32;
pub const MAX_EXPR_TOKENS: usize = 256;
pub const MAX_TEMPLATE_TOKENS: usize = 8192;
pub const MAX_RENDERED_PANEL_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelDiagnosticSeverity {
    Warning,
    Error,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelDiagnostic {
    pub code: String,
    pub severity: PanelDiagnosticSeverity,
    pub start_byte: u32,
    pub end_byte: u32,
}
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderedPanelOutput {
    pub html: String,
    pub diagnostics: Vec<PanelDiagnostic>,
    pub truncated: bool,
}
use PanelDiagnosticSeverity::{Error, Warning};
impl RenderedPanelOutput {
    fn report(&mut self, code: &str, severity: PanelDiagnosticSeverity, span: &Range<usize>) {
        self.diagnostics.push(PanelDiagnostic {
            code: code.into(),
            severity,
            start_byte: span.start as u32,
            end_byte: span.end as u32,
        });
    }
    fn overflow(&mut self, code: &str, span: &Range<usize>) {
        self.report(code, Error, span);
        self.truncated = true;
        self.html.clear();
    }
}

#[derive(Clone, Copy)]
enum Kind<'a> {
    Literal,
    Directive(&'a str),
    Condition { expr: &'a str, unless: bool },
    Elif(&'a str),
    Else,
    End(bool),
}
use Kind::*;

fn classify(name: &str) -> Kind<'_> {
    let (head, rest) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
    let expr = rest.trim_start();
    match head {
        "#if" | "#unless" => Condition {
            expr,
            unless: head == "#unless",
        },
        "#elif" => Elif(expr),
        "else" if expr == "if" => Elif(""),
        "else"
            if expr
                .strip_prefix("if")
                .is_some_and(|s| s.starts_with(char::is_whitespace)) =>
        {
            Elif(expr[2..].trim())
        }
        "else" | "#else" if expr.is_empty() => Else,
        "/if" | "/unless" if expr.is_empty() => End(head == "/unless"),
        _ => Directive(name),
    }
}

struct Token<'a> {
    kind: Kind<'a>,
    span: Range<usize>,
    // Jump over a branch or the entire block without scanning its contents.
    next: usize,
    end: usize,
    invalid: bool,
}

fn tokenize<'a>(s: &'a str, out: &mut RenderedPanelOutput) -> Vec<Token<'a>> {
    let mut tokens = Vec::<Token>::new();
    let mut stack = Vec::<(usize, usize, bool, bool)>::new();
    let mut pos = 0;
    while pos < s.len() {
        let index = tokens.len();
        if index == MAX_TEMPLATE_TOKENS {
            out.overflow("template_token_limit", &(pos..s.len()));
            return vec![];
        }
        let tail = &s[pos..];
        let (kind, len) = match tail.find("{{") {
            Some(0) => match tail[2..].find("}}") {
                Some(n) => (classify(tail[2..2 + n].trim()), n + 4),
                None => (Literal, tail.len()),
            },
            Some(n) => (Literal, n),
            None => (Literal, tail.len()),
        };
        let mut token = Token {
            kind,
            span: pos..pos + len,
            next: index + 1,
            end: index,
            invalid: false,
        };
        pos += len;
        match kind {
            Condition { unless, .. } => {
                if stack.len() == MAX_TEMPLATE_DEPTH {
                    token.invalid = true;
                    out.report("template_depth", Error, &token.span);
                }
                stack.push((index, index, unless, false));
            }
            Else | Elif(_) if !stack.is_empty() => {
                if let Some((start, last, unless, saw_else)) = stack.last_mut() {
                    if *saw_else || (*unless && matches!(kind, Elif(_))) {
                        tokens[*start].invalid = true;
                        out.report("invalid_branch", Error, &token.span);
                    }
                    *saw_else |= matches!(kind, Else);
                    tokens[*last].next = index;
                    *last = index;
                }
            }
            End(unless) if stack.last().is_some_and(|entry| entry.2 == unless) => {
                if let Some((start, last, _, _)) = stack.pop() {
                    tokens[start].end = index;
                    tokens[last].next = index;
                }
            }
            Else | Elif(_) | End(_) => {
                token.kind = Literal;
                out.report("orphan_branch", Error, &token.span);
            }
            _ => {}
        }
        tokens.push(token);
    }
    if let Some(&(start, _, _, _)) = stack.first() {
        let span = tokens[start].span.start..s.len();
        out.report("unclosed_block", Error, &span);
        tokens.truncate(start + 1);
        tokens[start].kind = Literal;
        tokens[start].span = span;
    }
    tokens
}

#[derive(Clone, Copy)]
enum GaugeTone {
    Accent,
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}
impl GaugeTone {
    fn name(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        [
            Self::Accent,
            Self::Red,
            Self::Orange,
            Self::Yellow,
            Self::Green,
            Self::Teal,
            Self::Blue,
            Self::Purple,
            Self::Pink,
        ]
        .into_iter()
        .find(|tone| tone.name().eq_ignore_ascii_case(s))
    }
}

fn percent(state: &VariableState, key: &str, args: &[&str]) -> Option<i64> {
    let def = state.defs.get(key);
    let min = def.and_then(|d| d.min).unwrap_or(0.);
    let (min, max) = match args {
        [] => (min, def.and_then(|d| d.max).unwrap_or(100.)),
        [max] => (min, max.parse().ok()?),
        [min, max] => (min.parse().ok()?, max.parse().ok()?),
        _ => return None,
    };
    if !min.is_finite() || !max.is_finite() || max <= min {
        return None;
    }
    let v = as_number(&state.get(key)?)?;
    Some(((v - min) / (max - min) * 100.).clamp(0., 100.).round() as i64)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

struct Renderer<'a> {
    state: &'a VariableState,
    character: &'a str,
    user: &'a str,
    context: Context,
    out: RenderedPanelOutput,
}

impl Renderer<'_> {
    fn directive(&mut self, name: &str, span: &Range<usize>) -> Option<String> {
        let (op, args) = name
            .split_once("::")
            .map_or((name, None), |(op, args)| (op.trim(), Some(args)));
        let op = op.to_ascii_lowercase();
        if !matches!(
            (op.as_str(), args),
            ("char" | "user", None) | ("getvar" | "percent" | "gauge", Some(_)) | ("gauge", None)
        ) {
            return None;
        }
        let context = self.context.current();
        if context == HtmlContext::Address {
            self.out.report("address_suppressed", Warning, span);
            return Some(String::new());
        }
        let gauge = op == "gauge";
        if gauge && context != HtmlContext::Text {
            self.out.report("gauge_context", Warning, span);
            return Some(String::new());
        }
        let args = args.unwrap_or_default().trim();
        let value = match op.as_str() {
            "char" => self.character,
            "user" => self.user,
            "getvar" => {
                let key = expression::quoted_key(args);
                return Some(
                    self.state
                        .get(key.as_deref().unwrap_or(args))
                        .map_or_else(String::new, |v| escape(&text(&v))),
                );
            }
            _ => {
                let mut parts = args.split("::").map(str::trim);
                let key = parts.next().unwrap_or_default();
                let mut bounds: Vec<_> = parts.collect();
                let mut tone = GaugeTone::Accent;
                if gauge {
                    if let Some(t) = bounds.last().and_then(|s| GaugeTone::parse(s)) {
                        tone = t;
                        bounds.pop();
                    }
                }
                let n = percent(self.state, key, &bounds).unwrap_or_else(|| {
                    self.out.report("invalid_percent", Warning, span);
                    0
                });
                if !gauge {
                    return Some(n.to_string());
                }
                return Some(format!(
                    r#"<span class="sc-gauge" data-tone="{}" role="meter" aria-label="{}" aria-valuenow="{n}" aria-valuemin="0" aria-valuemax="100"><span class="sc-gauge-track"><span class="sc-gauge-fill" style="width:{n}%"></span></span></span>"#,
                    tone.name(),
                    escape(key)
                ));
            }
        };
        if value.len() > MAX_RENDERED_PANEL_BYTES {
            self.out.overflow("output_limit", span);
            return Some(String::new());
        }
        Some(escape(value))
    }

    fn block(&mut self, s: &str, tokens: &[Token], mut i: usize) {
        let start = &tokens[i];
        if start.invalid {
            return;
        }
        if self.context.current() == HtmlContext::Address {
            self.out.report("address_suppressed", Warning, &start.span);
            return;
        }
        let mut selected = None;
        while i < start.end {
            let branch = &tokens[i];
            let (expr, negate) = match branch.kind {
                Condition { expr, unless } => (expr, unless),
                Elif(expr) => (expr, false),
                Else => ("true", false),
                _ => return,
            };
            let Some(value) = expression::evaluate(expr, self.state, selected.is_none()) else {
                self.out.report("invalid_expression", Error, &branch.span);
                return;
            };
            if selected.is_none() && value != negate {
                selected = Some(i + 1..branch.next);
            }
            i = branch.next;
        }
        if let Some(range) = selected {
            self.render(s, tokens, range);
        }
    }

    fn render(&mut self, s: &str, tokens: &[Token], range: Range<usize>) {
        let mut i = range.start;
        while i < range.end && !self.out.truncated {
            let token = &tokens[i];
            if matches!(token.kind, Condition { .. }) {
                self.block(s, tokens, i);
                i = token.end + 1;
                continue;
            }
            let expansion = match token.kind {
                Directive(name) => self.directive(name, &token.span),
                _ => None,
            };
            let fragment = expansion.as_deref().unwrap_or(&s[token.span.clone()]);
            if self.out.html.len() + fragment.len() > MAX_RENDERED_PANEL_BYTES {
                self.out.overflow("output_limit", &token.span);
                return;
            }
            self.context.feed(fragment);
            self.out.html.push_str(fragment);
            i += 1;
        }
    }
}

pub fn render_panel_with_diagnostics(
    template: &str,
    state: &VariableState,
    character: &str,
    user: &str,
) -> RenderedPanelOutput {
    let mut renderer = Renderer {
        state,
        character,
        user,
        context: Context::default(),
        out: RenderedPanelOutput::default(),
    };
    if template.len() > MAX_TEMPLATE_BYTES {
        renderer
            .out
            .overflow("template_limit", &(0..template.len()));
    } else {
        let tokens = tokenize(template, &mut renderer.out);
        renderer.render(template, &tokens, 0..tokens.len());
    }
    renderer.out
}

pub fn render_panel(template: &str, state: &VariableState, character: &str, user: &str) -> String {
    render_panel_with_diagnostics(template, state, character, user).html
}
