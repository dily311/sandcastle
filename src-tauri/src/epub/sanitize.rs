//! Words that may leave the app. Hidden spans go first, on the raw text, by the
//! same per-tag scanner as bookmark cards. Only then are markup and paths removed.
use crate::app_settings::ReasoningSettingsV1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SanitizeOutcome {
    Ok(String),
    /// Never confused with empty prose: the caller must report it.
    BudgetExceeded,
}

pub(crate) fn sanitize_epub_text(raw: &str, reasoning: &ReasoningSettingsV1) -> SanitizeOutcome {
    let Some(clean) = crate::cards::without_hidden(raw, reasoning) else {
        return SanitizeOutcome::BudgetExceeded;
    };
    let clean = tavern::strip_variables(&clean);
    let clean = strip_markup(&clean);
    let clean = strip_local_paths(&clean);
    let clean: String = clean.chars().filter(|&c| xml_char(c)).collect();
    SanitizeOutcome::Ok(tidy(&clean))
}

/// One line, for titles and names.
pub(crate) fn sanitize_line(raw: &str, reasoning: &ReasoningSettingsV1, most: usize) -> SanitizeOutcome {
    match sanitize_epub_text(raw, reasoning) {
        SanitizeOutcome::Ok(text) => {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            SanitizeOutcome::Ok(line.chars().take(most).collect())
        }
        other => other,
    }
}

/// XML 1.0 characters, without C1 controls that readers render as boxes.
pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
        || (('\u{20}'..='\u{7e}').contains(&c))
        || (('\u{a0}'..='\u{d7ff}').contains(&c))
        || (('\u{e000}'..='\u{fffd}').contains(&c) && c != '\u{feff}')
        || c >= '\u{10000}'
}

const BREAKS: [&str; 6] = ["br", "p", "div", "li", "tr", "hr"];

/// Removes tags such as `<b>` while a lone `<` or `>` in a sentence stays.
fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match tag_len(tail) {
            Some((len, name)) => {
                if BREAKS.contains(&name.to_ascii_lowercase().as_str()) {
                    out.push('\n');
                }
                rest = &tail[len..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tag_len(tail: &str) -> Option<(usize, &str)> {
    let body = &tail[1..];
    let named = body.strip_prefix('/').unwrap_or(body);
    if body.starts_with("!--") {
        return Some((body.find("-->").map_or(tail.len(), |end| end + 4), ""));
    }
    let name_len = named.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b':').count();
    if name_len == 0 || !named.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let after = &named[name_len..];
    if !after.starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace()) {
        return None;
    }
    let close = tail.find('>')?;
    if tail[1..close].contains('<') {
        return None;
    }
    Some((close + 1, &named[..name_len]))
}

const PATH_MARKS: [&str; 7] = ["file:", "content://", "/data/user/", "/data/data/", "/storage/emulated/", "/sdcard/", "\\\\"];

/// A local path tells where the reader keeps things. Drop each from its start to the next space.
fn strip_local_paths(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut cut = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let drive = bytes[i].is_ascii_alphabetic()
            && matches!(bytes.get(i + 1), Some(b':'))
            && matches!(bytes.get(i + 2), Some(b'\\' | b'/'))
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        if drive || PATH_MARKS.iter().any(|m| lower.as_bytes()[i..].starts_with(m.as_bytes())) {
            let start = (0..i)
                .rev()
                .find(|&j| bytes[j].is_ascii_whitespace() || matches!(bytes[j], b'"' | b'\'' | b'(' | b'['))
                .map_or(0, |j| j + 1);
            let end = text[i..]
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '<' | '>'))
                .map_or(text.len(), |n| i + n);
            cut.push(start.min(i)..end);
            i = end;
            continue;
        }
        i += 1;
    }
    if cut.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for r in cut {
        if r.start >= at {
            out.push_str(&text[at..r.start]);
        }
        at = at.max(r.end);
    }
    out.push_str(&text[at..]);
    out
}

/// Lines without trailing blanks, and no more than one empty line in a row.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(&line);
    }
    out
}

/// Characters a reader would otherwise see as formatting marks.
pub(crate) fn unmark(line: &str) -> String {
    let line = line.trim_start_matches('#').trim_start();
    line.chars().filter(|c| !matches!(c, '*' | '`')).collect::<String>().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_and_paths_go_but_comparisons_stay() {
        let ok = |s: &str| match sanitize_epub_text(s, &Default::default()) {
            SanitizeOutcome::Ok(t) => t,
            SanitizeOutcome::BudgetExceeded => panic!("budget"),
        };
        assert_eq!(ok("a < b and c > d"), "a < b and c > d");
        assert_eq!(ok("<b>굵게</b> 말<br>했다"), "굵게 말\n했다");
        assert_eq!(ok("see C:\\Users\\me\\x.png now"), "see now");
        assert_eq!(ok("at file:///home/me/x and content://media/1 ok"), "at and ok");
        assert_eq!(ok("in /storage/emulated/0/DCIM/a.jpg."), "in");
        assert_eq!(ok("\\\\server\\share\\a b"), "b");
        assert_eq!(ok("bell\u{7}\u{0}\u{85}ok\u{feff}"), "bellok");
        assert_eq!(ok("x\n\n\n\ny  \n"), "x\n\ny");
        assert_eq!(unmark("## **굵은** `코드`"), "굵은 코드");
    }
}
