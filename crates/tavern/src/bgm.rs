//! `<bgm>label</bgm>` in a reply asks for the music of a scene. Only a complete, short tag counts,
//! so a stray `<bgm>` in finished prose never hides the words after it.

use std::ops::Range;

pub const MAX_BGM_INNER_BYTES: usize = 256;
pub const MAX_BGM_LABEL_CHARS: usize = 48;
const HEAD: &str = "<bgm";
const CLOSE: &str = "</bgm";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgmDirective {
    Stop,
    Play(String),
}

pub(crate) struct BgmTag {
    pub end: usize,
    /// Absent for `<bgm .../>`.
    pub inner: Option<Range<usize>>,
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// `rest` starts with `<bgm` as a whole tag name.
pub(crate) fn is_bgm_head(rest: &str) -> bool {
    starts_with_ignore_case(rest, HEAD)
        && rest[HEAD.len()..]
            .chars()
            .next()
            .is_none_or(|c| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
}

/// The complete tag that starts at `at`, which points at `<bgm`.
pub(crate) fn bgm_tag_at(body: &str, at: usize) -> Option<BgmTag> {
    let after_name = at + HEAD.len();
    let head = body.get(after_name..)?;
    let gt = head.find('>')?;
    if gt > MAX_BGM_INNER_BYTES {
        return None;
    }
    let inner_start = after_name + gt + 1;
    if head[..gt].trim_end().ends_with('/') {
        return Some(BgmTag {
            end: inner_start,
            inner: None,
        });
    }
    let mut cursor = inner_start;
    while let Some(pos) = body[cursor..].find('<') {
        let cand = cursor + pos;
        if cand - inner_start > MAX_BGM_INNER_BYTES {
            return None;
        }
        let tail = &body[cand..];
        if starts_with_ignore_case(tail, CLOSE) {
            let after_close = &tail[CLOSE.len()..];
            let spaces = after_close.len() - after_close.trim_start().len();
            if after_close[spaces..].starts_with('>') {
                return Some(BgmTag {
                    end: cand + CLOSE.len() + spaces + 1,
                    inner: Some(inner_start..cand),
                });
            }
        }
        cursor = cand + 1;
    }
    None
}

/// While a reply streams, a `<bgm` at `at` with no end yet may still become a tag.
pub(crate) fn may_become_bgm(body: &str, at: usize) -> bool {
    let after_name = at + HEAD.len();
    let Some(head) = body.get(after_name..) else {
        return false;
    };
    match head.find('>') {
        None => head.len() <= MAX_BGM_INNER_BYTES,
        Some(gt) => {
            let inner = &head[gt + 1..];
            gt <= MAX_BGM_INNER_BYTES
                && !head[..gt].trim_end().ends_with('/')
                && inner.len() <= MAX_BGM_INNER_BYTES + CLOSE.len() + 1
        }
    }
}

/// Lowercase with single spaces, or nothing when it cannot name a scene.
pub fn normalize_bgm_label(raw: &str) -> Option<String> {
    let collapsed = collapse(raw)?;
    Some(collapsed.to_lowercase())
}

fn collapse(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars = collapsed.chars().count();
    let valid = (1..=MAX_BGM_LABEL_CHARS).contains(&chars)
        && !collapsed
            .contains(|c: char| c.is_control() || matches!(c, '<' | '>' | '/' | '\\' | ':'))
        && !matches!(collapsed.as_str(), "." | "..");
    valid.then_some(collapsed)
}

pub fn is_stop_label(normalized: &str) -> bool {
    matches!(normalized, "off" | "none" | "stop")
}

/// Every complete tag of a reply in reading order. Labels that cannot name a scene are left out.
pub fn bgm_directives(body: &str) -> Vec<BgmDirective> {
    let mut out = vec![];
    crate::variables::scan_hidden(body, false, |inner| {
        let Some(label) = collapse(&body[inner]) else {
            return;
        };
        out.push(if is_stop_label(&label.to_lowercase()) {
            BgmDirective::Stop
        } else {
            BgmDirective::Play(label)
        });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history_excerpt, strip_variables, strip_variables_with};

    #[test]
    fn labels_are_trimmed_folded_and_bounded() {
        assert_eq!(
            normalize_bgm_label("  Rainy   Night\t"),
            Some("rainy night".into())
        );
        assert_eq!(normalize_bgm_label("비 오는 밤"), Some("비 오는 밤".into()));
        assert_eq!(normalize_bgm_label(&"가".repeat(48)), Some("가".repeat(48)));
        for bad in [
            "", "   ", ".", "..", "a/b", "a\\b", "c:x", "<x", "x>", "a\u{0}b", "a\u{7}b",
        ] {
            assert_eq!(normalize_bgm_label(bad), None, "{bad:?}");
        }
        assert_eq!(normalize_bgm_label(&"가".repeat(49)), None);
        assert_eq!(normalize_bgm_label(" . "), None);
    }

    #[test]
    fn directives_come_in_order_and_skip_what_is_not_a_tag() {
        let body = "비가 왔다. <bgm>Rainy  Night</bgm> 그리고 <BGM >off</bgm > 끝 <bgm>a/b</bgm><bgm>STOP</bgm><bgm>none</bgm><bgm/><bgm>  calm </bgm>";
        assert_eq!(
            bgm_directives(body),
            [
                BgmDirective::Play("Rainy Night".into()),
                BgmDirective::Stop,
                BgmDirective::Stop,
                BgmDirective::Stop,
                BgmDirective::Play("calm".into()),
            ]
        );
        let long = format!("<bgm>{}</bgm>", "x".repeat(MAX_BGM_INNER_BYTES + 1));
        assert!(bgm_directives(&long).is_empty());
        let edge = format!(
            "<bgm>{}</bgm>",
            " ".repeat(MAX_BGM_INNER_BYTES - 4) + "calm"
        );
        assert_eq!(bgm_directives(&edge), [BgmDirective::Play("calm".into())]);
        assert!(bgm_directives("<bgm>unclosed").is_empty());
        assert!(bgm_directives("<bgmx>a</bgmx>").is_empty());
        assert!(bgm_directives("<note>x <bgm>rain</bgm></note>").is_empty());
    }

    #[test]
    fn finished_replies_hide_only_complete_tags() {
        assert_eq!(strip_variables("비가 왔다. <bgm>rain</bgm>"), "비가 왔다.");
        assert_eq!(
            strip_variables("a <bgm>rain</bgm> b <bgm src=\"x\" /> c"),
            "a b c"
        );
        assert_eq!(strip_variables("<bgm>off</bgm>"), "");
        assert_eq!(
            strip_variables("<bgm>rain</bgm>\n\n비가 온다."),
            "\n\n비가 온다."
        );
        for kept in [
            "그는 <bgm> 태그를 말했다. 그리고 이야기는 계속된다.",
            "말 <bgm",
            "말 <bg",
            "<bgmx>a</bgmx>",
        ] {
            assert_eq!(strip_variables(kept), kept, "{kept}");
        }
        let long = format!("앞 <bgm>{}</bgm> 뒤", "x".repeat(MAX_BGM_INNER_BYTES + 1));
        assert_eq!(strip_variables(&long), long);
        let stray = format!("앞 <bgm>{} 뒤의 이야기", "x".repeat(300));
        assert_eq!(strip_variables(&stray), stray);
    }

    #[test]
    fn streaming_hides_a_tag_that_is_still_arriving() {
        for partial in [
            "말 <",
            "말 <b",
            "말 <bg",
            "말 <bgm",
            "말 <bgm>",
            "말 <bgm>비 오는",
            "말 <bgm>rain</bg",
            "말 <bgm>rain</bgm",
            "말 <bgm src=\"x\"",
        ] {
            assert_eq!(strip_variables_with(partial, true), "말", "{partial}");
        }
        assert_eq!(strip_variables_with("말 <bgm>rain</bgm>", true), "말");
        let gone_too_far = format!("말 <bgm>{}", "x".repeat(MAX_BGM_INNER_BYTES + 20));
        assert_eq!(strip_variables_with(&gone_too_far, true), gone_too_far);
        assert_eq!(
            strip_variables_with("말 <updateVar>{\"set\"", false),
            "말",
            "other tags keep hiding what is unfinished"
        );
    }

    #[test]
    fn excerpts_hide_complete_tags_and_keep_prose_after_a_stray_one() {
        assert_eq!(
            history_excerpt("비가 <bgm>rain</bgm>왔다").as_deref(),
            Some("비가 왔다")
        );
        assert_eq!(history_excerpt("<bgm>off</bgm>"), None);
        assert_eq!(
            history_excerpt("그는 <bgm> 태그를 말했다").as_deref(),
            Some("그는 태그를 말했다")
        );
        assert_eq!(
            history_excerpt("<think>a <bgm>x</bgm></think>끝").as_deref(),
            Some("끝")
        );
    }
}
