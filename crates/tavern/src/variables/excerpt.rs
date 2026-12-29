use std::ops::Range;

const PRIVATE: &[&str] = &[
    "think",
    "thinking",
    "reasoning",
    "thought",
    "style",
    "script",
    "updatevar",
    "recall",
    "note",
    "sms",
    "letter",
];

fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in tag.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '>' => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// Status is a possible bridge input, but never part of a history excerpt.
pub(crate) fn hidden_spans(body: &str, history: bool) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut stack = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while let Some(offset) = body[i..].find(['<', '{']) {
        i += offset;
        let rest = &body[i..];
        if let Some(tail) = rest.strip_prefix("{{") {
            let name = tail.trim_start();
            if ["setvar", "addvar", "incvar", "decvar"].iter().any(|op| {
                name.get(..op.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(op))
                    && {
                        let separator = name[op.len()..].trim_start();
                        separator.starts_with("::") || matches!(separator, "" | ":")
                    }
            }) {
                let end = tail.find("}}").map_or(body.len(), |n| i + 4 + n);
                if stack.is_empty() {
                    ranges.push(i..end);
                }
                i = end;
                continue;
            }
        }
        if !rest.starts_with('<') {
            i += 1;
            continue;
        }
        if crate::bgm::is_bgm_head(rest) {
            match crate::bgm::bgm_tag_at(body, i) {
                Some(tag) => {
                    if stack.is_empty() {
                        ranges.push(i..tag.end);
                    }
                    i = tag.end;
                }
                None => i += 1,
            }
            continue;
        }
        let head = &rest[1..];
        let closing = head.starts_with('/');
        let head = head.strip_prefix('/').unwrap_or(head);
        let Some(tag) = PRIVATE
            .iter()
            .copied()
            .chain(history.then_some("status"))
            .find(|name| {
                head.get(..name.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
                    && head[name.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| c.is_whitespace() || matches!(c, '/' | '>'))
            })
        else {
            i += 1;
            continue;
        };
        if stack.is_empty() {
            start = i;
        }
        let Some(end) = tag_end(rest) else {
            ranges.push(start..body.len());
            return ranges;
        };
        if closing {
            if stack.last() == Some(&tag) {
                stack.pop();
            }
        } else if !rest[..end - 1].trim_end().ends_with('/') {
            stack.push(tag);
        }
        i += end;
        if stack.is_empty() {
            ranges.push(start..i);
        }
    }
    if !stack.is_empty() {
        ranges.push(start..body.len());
    }
    ranges
}

fn is_markup(rest: &str) -> bool {
    rest.strip_prefix('<').is_some_and(|head| {
        head.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
    })
}

/// Test the remaining message without constructing a history excerpt during generation.
pub(crate) fn has_visible_text(body: &str) -> bool {
    let mut cursor = 0;
    for range in hidden_spans(body, false)
        .into_iter()
        .chain(std::iter::once(body.len()..body.len()))
    {
        let mut text = body[cursor..range.start].trim_start();
        while is_markup(text) {
            let Some(end) = tag_end(text) else { break };
            text = text[end..].trim_start();
        }
        if !text.is_empty() {
            return true;
        }
        cursor = range.end;
    }
    false
}

fn plain_text(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    let mut brackets = Vec::new();
    while let Some(c) = rest.chars().next() {
        if is_markup(rest) {
            let Some(end) = tag_end(rest) else { break };
            let name = rest[1..end - 1]
                .trim_start_matches('/')
                .split([' ', '/', '\n', '\t'])
                .next()
                .unwrap_or_default();
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "p" | "br" | "div" | "li" | "tr" | "td" | "section" | "card"
            ) {
                out.push(' ');
            }
            rest = &rest[end..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c == '[' {
            brackets.push(out.len());
        } else if c == ']' {
            if let (Some(start), Some(url)) = (brackets.pop(), rest.strip_prefix('(')) {
                out.remove(start);
                if start > 0 && out.as_bytes()[start - 1] == b'!' {
                    out.remove(start - 1);
                }
                let mut depth = 1usize;
                let mut escaped = false;
                rest = "";
                for (i, ch) in url.char_indices() {
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    match ch {
                        '\\' => escaped = true,
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                rest = &url[i + 1..];
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

pub fn history_excerpt(body: &str) -> Option<String> {
    let mut visible = String::new();
    let mut cursor = 0;
    for range in hidden_spans(body, true) {
        visible.push_str(&body[cursor..range.start]);
        visible.push(' ');
        cursor = range.end;
    }
    visible.push_str(&body[cursor..]);
    let plain = plain_text(&visible);
    let normalized = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    let mut excerpt: String = normalized.chars().take(100).collect();
    if normalized.len() > excerpt.len() {
        excerpt.pop();
        excerpt.push('…');
    }
    Some(excerpt)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_hides_closed_and_unfinished_blocks() {
        assert_eq!(
            history_excerpt("안녕 <b>친구</b>!{{setvar:").as_deref(),
            Some("안녕 친구!")
        );
        for tag in PRIVATE.iter().copied().chain(["status"]) {
            assert_eq!(
                history_excerpt(&format!("a<{tag} name='>'>secret</{tag}>b")).as_deref(),
                Some("a b")
            );
            assert_eq!(history_excerpt(&format!("<{tag}>secret")), None);
        }
        assert_eq!(
            history_excerpt(
                " <NOTE done/> {{setvar::a::x}}{{incvar::i}}{{decvar::i}}{{ADDVAR::x::"
            ),
            None
        );
        assert_eq!(
            history_excerpt(" <card x='>'>밤</card>  ![달](https://x/(y))\n [별](private) ")
                .as_deref(),
            Some("밤 달 별")
        );
        assert_eq!(
            history_excerpt(&"밤".repeat(101)),
            Some(format!("{}…", "밤".repeat(99)))
        );
    }
}
