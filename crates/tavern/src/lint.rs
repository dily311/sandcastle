use crate::*;
/// Tags models put their reasoning in. Past the beginning of a reply only the first one counts,
/// because stories use the others for what people think.
const REASONING: [&str; 4] = ["think", "thinking", "reasoning", "thought"];

/// Takes the reasoning out of a reply while it arrives.
#[derive(Default)]
pub struct StreamingThinkFilter {
    pending: String,
    inside: Option<&'static str>,
    thought: String,
    /// Whether the reply itself has begun.
    begun: bool,
}
impl StreamingThinkFilter {
    /// The tags that could come next, and which of them `pending` is.
    fn tags(&self) -> impl Iterator<Item = (String, &'static str)> + '_ {
        let known = if self.begun { 1 } else { REASONING.len() };
        let opening = REASONING[..known]
            .iter()
            .map(|tag| (format!("<{tag}>"), *tag));
        let closing = self.inside.map(|tag| (format!("</{tag}>"), tag));
        let inside = self.inside.is_some();
        closing.into_iter().chain(opening.filter(move |_| !inside))
    }
    fn say(&mut self, text: &str, visible: &mut String) {
        if self.inside.is_some() {
            self.thought.push_str(text);
        } else {
            self.begun |= !text.trim().is_empty();
            visible.push_str(text);
        }
    }
    pub fn push(&mut self, delta: &str) -> String {
        let mut visible = String::new();
        for c in delta.chars() {
            if self.pending.is_empty() && c != '<' {
                self.say(c.encode_utf8(&mut [0; 4]), &mut visible);
                continue;
            }
            self.pending.push(c);
            let so_far = self.pending.to_ascii_lowercase();
            let found = self.tags().find(|(tag, _)| *tag == so_far);
            if let Some((_, tag)) = found {
                self.inside = if self.inside.is_some() {
                    None
                } else {
                    self.thought.clear();
                    Some(tag)
                };
                self.pending.clear();
            } else if !self.tags().any(|(tag, _)| tag.starts_with(&so_far)) {
                let mut text = std::mem::take(&mut self.pending);
                if c == '<' {
                    text.pop();
                    self.pending.push(c);
                }
                self.say(&text, &mut visible);
            }
        }
        visible
    }
    /// What is left at the end. Reasoning that was never closed is not part of the reply. When
    /// there is no reply at all, `unanswered` has it.
    pub fn finish(&mut self) -> String {
        let rest = std::mem::take(&mut self.pending);
        if self.inside.is_none() {
            return rest;
        }
        self.thought.push_str(&rest);
        String::new()
    }
    /// After `finish`: the reasoning of a reply that ended before it answered.
    pub fn unanswered(&self) -> Option<&str> {
        (!self.begun && self.inside.is_some())
            .then(|| self.thought.trim())
            .filter(|thought| !thought.is_empty())
    }
}
/// Some models leave the opening tag out.
fn without_unopened(text: &str) -> &str {
    let lower = text.to_ascii_lowercase();
    REASONING
        .iter()
        .filter_map(|tag| {
            let close = format!("</{tag}>");
            let at = lower.find(&close)?;
            let answer = &text[at + close.len()..];
            (!lower[..at].contains(&format!("<{tag}")) && !answer.trim().is_empty())
                .then_some(answer)
        })
        .next()
        .unwrap_or(text)
}
pub fn normalize_response(s: &str) -> String {
    let mut f = StreamingThinkFilter::default();
    let text = f.push(s) + &f.finish();
    let text = without_unopened(&text).replace("\r\n", "\n");
    let mut n = 0;
    text.trim()
        .chars()
        .filter(|&c| {
            if c == '\n' {
                n += 1
            } else {
                n = 0
            }
            n <= 2
        })
        .collect()
}
pub fn lint_assistant_response(
    s: &str,
    rules: &[RegexScript],
    ctx: &RegexContext,
    is_edit: bool,
) -> RegexOutput {
    RegexProcessor(rules).apply(
        &normalize_response(s),
        RegexPlacement::AiOutput,
        RegexTarget::Stored,
        ctx,
        is_edit,
    )
}
