use crate::*;
/// Tags models put their reasoning in. Past the beginning of a reply only the first one counts,
/// because stories use the others for what people think.
const REASONING: [&str; 4] = ["think", "thinking", "reasoning", "thought"];
const FENCE: usize = 3;

/// Takes the reasoning out of a reply while it arrives.
#[derive(Clone, Default)]
pub struct StreamingThinkFilter {
    /// What this model writes around its reasoning, when it is none of the known tags.
    own: Option<(String, String)>,
    pending: String,
    /// What ends the reasoning being read.
    until: Option<String>,
    thought: String,
    answer: String,
    /// Whether the reply itself has begun.
    begun: bool,
    /// The provider keeps the reasoning apart, so a tag at the beginning belongs to the story.
    apart: bool,
    ticks: usize,
    fenced: bool,
    taken_back: bool,
    initial_close: bool,
}
impl StreamingThinkFilter {
    /// Bytes still undecided when mapping emitted text back to the source.
    pub(crate) fn pending_bytes(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn allow_initial_close(&mut self) {
        self.initial_close = true;
    }
    pub fn with(own: Option<(String, String)>) -> Self {
        let own = own.map(|(open, close)| (open.to_ascii_lowercase(), close.to_ascii_lowercase()));
        Self {
            own,
            ..Default::default()
        }
    }
    fn pairs(&self) -> impl Iterator<Item = (String, String)> + '_ {
        let known = REASONING
            .iter()
            .map(|tag| (format!("<{tag}>"), format!("</{tag}>")));
        self.own.clone().into_iter().chain(known)
    }
    /// What `pending` could become: a tag, and what ends the reasoning after it.
    fn tags(&self) -> Vec<(String, Option<String>)> {
        if let Some(close) = &self.until {
            return vec![(close.clone(), None)];
        }
        if self.fenced {
            return vec![];
        }
        let first = format!("<{}>", REASONING[0]);
        let late = self.begun || self.apart;
        let opening = self
            .pairs()
            .filter(|(open, _)| !late || *open == first)
            .map(|(open, close)| (open, Some(close)));
        // Some models leave the opening tag out.
        let unopened = (self.begun || self.initial_close) && self.thought.is_empty();
        let closing = self
            .pairs()
            .filter(|_| unopened)
            .map(|(_, close)| (close, None));
        opening.chain(closing).collect()
    }
    fn say(&mut self, c: char, visible: &mut String) {
        if self.until.is_some() {
            self.thought.push(c);
            return;
        }
        self.ticks = if c == '`' { self.ticks + 1 } else { 0 };
        self.fenced ^= self.ticks == FENCE;
        self.begun |= !c.is_whitespace();
        self.answer.push(c);
        visible.push(c);
    }
    /// The tag is not part of either. False when it was only words after all.
    fn cross(&mut self, tag: &str, close: Option<String>, visible: &mut String) -> bool {
        if let Some(close) = close {
            if !self.thought.is_empty() {
                self.thought.push_str("\n\n");
            }
            self.until = Some(close);
        } else if self.until.take().is_none() {
            let open = self.pairs().find(|(_, close)| close == tag);
            let said = self.answer.to_ascii_lowercase();
            if open.is_some_and(|(open, _)| said.contains(open.trim_end_matches('>'))) {
                return false;
            }
            self.thought = std::mem::take(&mut self.answer);
            visible.clear();
            self.begun = false;
            self.taken_back = true;
        }
        true
    }
    /// What the reply gained.
    pub fn push(&mut self, delta: &str) -> String {
        let mut visible = String::new();
        let mut starts = self.starts();
        for c in delta.chars() {
            if self.pending.is_empty() && !starts.contains(&c.to_ascii_lowercase()) {
                self.say(c, &mut visible);
                continue;
            }
            self.pending.push(c);
            while !self.pending.is_empty() {
                let so_far = self.pending.to_ascii_lowercase();
                let tags = self.tags();
                if let Some((tag, close)) = tags.iter().find(|(tag, _)| *tag == so_far) {
                    if self.cross(tag, close.clone(), &mut visible) {
                        self.pending.clear();
                        starts = self.starts();
                        break;
                    }
                } else if tags.iter().any(|(tag, _)| tag.starts_with(&so_far)) {
                    break;
                }
                let first = self.pending.remove(0);
                self.say(first, &mut visible);
            }
        }
        visible
    }
    fn starts(&self) -> Vec<char> {
        let own = self.own.iter().flat_map(|(open, close)| [open, close]);
        own.filter_map(|tag| tag.chars().next())
            .chain(['<'])
            .collect()
    }
    /// Reasoning the provider sent apart from the answer.
    pub fn think(&mut self, text: &str) {
        self.apart = true;
        self.thought.push_str(text);
    }
    /// What is left at the end. Reasoning that was never closed is not part of the reply.
    pub fn finish(&mut self) -> String {
        let mut visible = String::new();
        for c in std::mem::take(&mut self.pending).chars() {
            self.say(c, &mut visible);
        }
        visible
    }
    /// True once after what looked like the reply turned out to be reasoning.
    pub fn took_back(&mut self) -> bool {
        std::mem::take(&mut self.taken_back)
    }
    pub fn thought(&self) -> &str {
        self.thought.trim()
    }
    pub fn answer(&self) -> &str {
        &self.answer
    }
    pub fn answers(&self) -> bool {
        self.begun
    }
}
/// The words of a finished reply.
pub fn normalize_response(s: &str) -> String {
    let mut f = StreamingThinkFilter::default();
    f.push(s);
    f.finish();
    // A stray tag at the very end does not make everything before it reasoning.
    tidy(if f.took_back() && !f.answers() {
        s
    } else {
        f.answer()
    })
}
/// Without space around it or more than one empty line inside.
pub fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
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
/// The last `<bgm>` is still waiting for its `</bgm>`, close enough to get one.
fn open_bgm(lower: &str) -> bool {
    let Some(at) = lower.rfind("<bgm") else {
        return false;
    };
    crate::bgm::is_bgm_head(&lower[at..])
        && lower.rfind("</bgm") < Some(at)
        && crate::bgm::may_become_bgm(lower, at)
}
fn open_boundary(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.rfind('<') > lower.rfind('>')
        || lower.rfind("{{") > lower.rfind("}}")
        || lower.rfind("<updatevar") > lower.rfind("</updatevar>")
        || open_bgm(&lower)
    {
        return true;
    }
    let mut quoted = false;
    let mut escaped = false;
    for c in text.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        }
    }
    quoted
}

pub fn concat_continuation(prev: &str, next: &str) -> String {
    let direct = prev.is_empty()
        || next.is_empty()
        || open_boundary(prev)
        || prev.ends_with(char::is_whitespace)
        || next.starts_with(char::is_whitespace)
        || next.starts_with(['>', '}', ']', '"', ':', '/', ',', '.', '!', '?'])
        || (prev.ends_with('{') && next.starts_with('{'));
    let glue = if direct { "" } else { " " };
    format!("{prev}{glue}{next}")
}

pub fn lint_reply_preserving_open_boundary(
    s: &str,
    rules: &[RegexScript],
    ctx: &RegexContext,
) -> RegexOutput {
    lint_segment(s, rules, ctx, false)
}
pub fn lint_continuation_segment(
    s: &str,
    rules: &[RegexScript],
    ctx: &RegexContext,
) -> RegexOutput {
    lint_segment(s, rules, ctx, true)
}
fn lint_segment(
    s: &str,
    rules: &[RegexScript],
    ctx: &RegexContext,
    continuation: bool,
) -> RegexOutput {
    let mut normalized = tidy(s);
    if continuation {
        normalized.insert_str(0, &s[..s.len() - s.trim_start().len()]);
    }
    if open_boundary(s) {
        normalized.push_str(&s[s.trim_end().len()..]);
    }
    RegexProcessor(rules).apply(
        &normalized,
        RegexPlacement::AiOutput,
        RegexTarget::Stored,
        ctx,
        false,
    )
}

/// `s` has no reasoning left in it.
pub fn lint_assistant_response(
    s: &str,
    rules: &[RegexScript],
    ctx: &RegexContext,
    is_edit: bool,
) -> RegexOutput {
    RegexProcessor(rules).apply(
        &tidy(s),
        RegexPlacement::AiOutput,
        RegexTarget::Stored,
        ctx,
        is_edit,
    )
}

#[cfg(test)]
mod bgm_boundary_tests {
    use super::*;

    #[test]
    fn a_continuation_joins_an_open_bgm_tag_directly() {
        assert!(open_boundary("비가 왔다. <bgm>비 오는"));
        assert!(open_boundary("비가 왔다. <BGM>rain"));
        assert!(open_boundary("비가 왔다. <bgm>rain</bgm> 또 <bgm>calm"));
        assert!(!open_boundary("비가 왔다. <bgm>rain</bgm>"));
        assert!(!open_boundary("그는 <bgmx>라고 썼다"));
        let stray = format!("그는 <bgm> 태그를 말했다. {}", "이야기 ".repeat(60));
        assert!(!open_boundary(&stray));
        assert_eq!(
            concat_continuation("비가 왔다. <bgm>rain", "y night</bgm>"),
            "비가 왔다. <bgm>rainy night</bgm>"
        );
        assert_eq!(
            concat_continuation("비가 왔다. <bgm>rain</bgm>", "Then"),
            "비가 왔다. <bgm>rain</bgm> Then"
        );
        let lint = lint_reply_preserving_open_boundary(
            "말했다. <bgm>rain ",
            &[],
            &RegexContext {
                character: "a",
                user: "b",
                depth: 0,
            },
        );
        assert_eq!(lint.text, "말했다. <bgm>rain ");
    }
}
