use crate::*;
#[derive(Default)]
pub struct StreamingThinkFilter {
    pending: String,
    inside: bool,
}
impl StreamingThinkFilter {
    pub fn push(&mut self, delta: &str) -> String {
        let mut visible = String::new();
        for c in delta.chars() {
            let tag = if self.inside { "</think>" } else { "<think>" };
            if self.pending.is_empty() && c != '<' {
                if !self.inside {
                    visible.push(c)
                }
                continue;
            }
            self.pending.push(c);
            if self.pending.eq_ignore_ascii_case(tag) {
                self.inside = !self.inside;
                self.pending.clear();
            } else if !tag.starts_with(&self.pending.to_ascii_lowercase()) {
                if c == '<' {
                    self.pending.pop();
                }
                if !self.inside {
                    visible.push_str(&self.pending)
                }
                self.pending.clear();
                if c == '<' {
                    self.pending.push(c);
                }
            }
        }
        visible
    }
    pub fn finish(&mut self) -> String {
        let state = std::mem::take(self);
        if state.inside {
            String::new()
        } else {
            state.pending
        }
    }
}
pub fn normalize_response(s: &str) -> String {
    let mut f = StreamingThinkFilter::default();
    let text = (f.push(s) + &f.finish()).replace("\r\n", "\n");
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
