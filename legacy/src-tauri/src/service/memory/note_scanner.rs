//! AI 메모 태그를 읽는 작은 상태 머신 (M49-9).
//!
//! 스트리밍(조각마다 `push`)과 최종 후처리(전체를 한 번에 `push` + `finish`)가 **같은 스캐너**를 쓴다. 그래서 받는 동안 숨긴 것과
//! 저장할 때 뗀 것이 언제나 같다.
//!
//! 상태:
//! - 줄 머리: 줄의 처음 몇 글자는 펜스(```` ``` ````·`~~~`)인지 알 때까지 붙잡는다(최대 공백 + 3글자).
//! - 펜스 안: 닫는 같은 펜스까지 그대로 내보낸다(`<note>` 예시는 메모가 아님).
//! - 인라인 코드: 백틱으로 열고 닫는다. 줄이 끝나면 풀린다. 그 안의 `<note>`도 메모가 아님.
//! - 여는 태그: `<note` 다음 글자가 공백·`>`·`/`일 때만. `>`까지 붙잡고, 너무 길면(512바이트) 그냥 글자로 내보낸다.
//! - 본문: `</note>`까지 숨긴다. 닫히지 않으면(응답이 잘림) 그 뒤는 모두 버린다.

/// 여는 태그로 기다리는 최대 길이 (바이트)
const MAX_OPEN_TAG: usize = 512;
const OPEN: &str = "<note";
const CLOSE: &str = "</note>";

/// 태그에서 읽은 그대로 (정리 전)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawNote {
    pub kind: Option<String>,
    pub key: Option<String>,
    pub text: String,
    /// `done` 속성 (값 없는 `done`은 `Some("")`)
    pub done: Option<String>,
    /// `into` 속성 (다른 메모에 흡수됐을 때)
    pub into: Option<String>,
}

#[derive(Debug, Default)]
pub struct NoteScanner {
    /// 줄 머리에서 펜스인지 아직 모르는 글자들
    head: String,
    /// 지금 줄 머리를 보고 있나
    at_line_start: bool,
    /// 펜스 안 (여는 글자: '`' 또는 '~')
    fence: Option<char>,
    /// 인라인 코드 안
    inline: bool,
    /// 메모 여는 태그일지도 모르는 `<…`
    tag: String,
    /// 메모 본문 안: (여는 태그 속성, 본문)
    body: Option<(String, String)>,
    /// 본문 안에서 `</note>`일지도 모르는 글자들
    close: String,
    notes: Vec<RawNote>,
    /// 무언가를 뗐나 (최종 정리에서 빈 줄을 다듬을지)
    removed: bool,
}

impl NoteScanner {
    pub fn new() -> Self {
        Self {
            at_line_start: true,
            ..Self::default()
        }
    }

    /// 조각 하나를 넣고, 지금 보여도 되는 글을 돌려준다
    pub fn push(&mut self, delta: &str) -> String {
        let mut out = String::new();
        for c in delta.chars() {
            self.feed(c, &mut out);
        }
        out
    }

    /// 끝: 붙잡아 둔 글을 내보낸다. 잘린 여는 태그·닫히지 않은 본문은 버린다
    pub fn finish(&mut self) -> String {
        let mut out = String::new();
        if self.at_line_start && !self.head.is_empty() {
            self.at_line_start = false;
            let head = std::mem::take(&mut self.head);
            for c in head.chars() {
                self.step(c, &mut out);
            }
        }
        if !self.tag.is_empty() {
            let tag = std::mem::take(&mut self.tag);
            if tag.len() > OPEN.len() {
                // `<note ` 까지 맞았던 잘린 여는 태그
                self.removed = true;
            } else {
                out.push_str(&tag);
            }
        }
        if self.body.take().is_some() {
            self.removed = true;
        }
        self.close.clear();
        out
    }

    /// 읽은 메모들
    pub fn take_notes(&mut self) -> Vec<RawNote> {
        std::mem::take(&mut self.notes)
    }

    fn feed(&mut self, c: char, out: &mut String) {
        if !self.at_line_start {
            self.step(c, out);
            return;
        }
        self.head.push(c);
        let trimmed = self.head.trim_start_matches([' ', '\t']);
        let marker = trimmed.chars().next();
        let decided = match marker {
            None if c == '\n' => Some(false),
            None => None,
            Some(m @ ('`' | '~')) => {
                let run = trimmed.chars().take_while(|&x| x == m).count();
                if run >= 3 {
                    Some(true)
                } else if run == trimmed.chars().count() {
                    None
                } else {
                    Some(false)
                }
            }
            Some(_) => Some(false),
        };
        let Some(is_fence) = decided else { return };
        self.at_line_start = false;
        let head = std::mem::take(&mut self.head);
        // 메모 본문·여는 태그 안의 펜스 모양은 펜스가 아니다
        if is_fence && self.body.is_none() && self.tag.is_empty() {
            let m = head.trim_start_matches([' ', '\t']).chars().next().unwrap_or('`');
            match self.fence {
                None => self.fence = Some(m),
                Some(open) if open == m => self.fence = None,
                Some(_) => {}
            }
            self.inline = false;
            out.push_str(&head);
            return;
        }
        for ch in head.chars() {
            self.step(ch, out);
        }
    }

    fn step(&mut self, c: char, out: &mut String) {
        if c == '\n' {
            self.at_line_start = true;
        }
        if self.fence.is_some() {
            out.push(c);
            return;
        }
        if self.body.is_some() {
            self.step_body(c);
            return;
        }
        if !self.tag.is_empty() {
            self.step_tag(c, out);
            return;
        }
        match c {
            '`' => {
                self.inline = !self.inline;
                out.push(c);
            }
            '\n' => {
                self.inline = false;
                out.push(c);
            }
            '<' if !self.inline => self.tag.push(c),
            _ => out.push(c),
        }
    }

    fn step_tag(&mut self, c: char, out: &mut String) {
        self.tag.push(c);
        let len = self.tag.len();
        if len <= OPEN.len() {
            if !OPEN.starts_with(&self.tag.to_ascii_lowercase()) {
                self.flush_tag(out);
            }
            return;
        }
        if len == OPEN.len() + c.len_utf8() && !(c.is_whitespace() || c == '>' || c == '/') {
            self.flush_tag(out);
            return;
        }
        if c == '>' {
            let tag = std::mem::take(&mut self.tag);
            let head = tag[OPEN.len()..tag.len() - 1].to_string();
            self.removed = true;
            if head.trim_end().ends_with('/') {
                self.notes.push(raw_from(&head, String::new()));
            } else {
                self.body = Some((head, String::new()));
            }
            return;
        }
        if len > MAX_OPEN_TAG {
            self.flush_tag(out);
        }
    }

    /// 메모가 아니었던 `<…`: `<`는 글자로, 나머지는 다시 읽는다 (그 안에 또 `<`나 백틱이 있을 수 있다)
    fn flush_tag(&mut self, out: &mut String) {
        let tag = std::mem::take(&mut self.tag);
        out.push('<');
        for ch in tag[1..].chars() {
            self.step(ch, out);
        }
    }

    fn step_body(&mut self, c: char) {
        if self.close.is_empty() && c != '<' {
            if let Some((_, body)) = self.body.as_mut() {
                body.push(c);
            }
            return;
        }
        self.close.push(c);
        let lower = self.close.to_ascii_lowercase();
        if lower == CLOSE {
            self.close.clear();
            if let Some((head, body)) = self.body.take() {
                self.notes.push(raw_from(&head, body));
            }
            return;
        }
        if !CLOSE.starts_with(&lower) {
            let pending = std::mem::take(&mut self.close);
            let (keep, restart) = match pending.strip_suffix('<') {
                Some(rest) if !rest.is_empty() => (rest.to_string(), true),
                _ => (pending, false),
            };
            if let Some((_, body)) = self.body.as_mut() {
                body.push_str(&keep);
            }
            if restart {
                self.close.push('<');
            }
        }
    }
}

/// 여는 태그 안의 속성들 (`name="v"`, `name='v'`, `name=v`, 값 없는 `done`)
fn attrs(head: &str) -> Vec<(String, Option<String>)> {
    let mut out = vec![];
    let mut chars = head.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c.is_whitespace() || c == '/' {
            chars.next();
            continue;
        }
        let mut end = i;
        while let Some(&(j, c)) = chars.peek() {
            if c.is_whitespace() || c == '=' || c == '/' {
                break;
            }
            end = j + c.len_utf8();
            chars.next();
        }
        let name = head[i..end].to_ascii_lowercase();
        if name.is_empty() {
            chars.next();
            continue;
        }
        if chars.peek().is_some_and(|&(_, c)| c == '=') {
            chars.next();
            let value = match chars.peek().copied() {
                Some((j, q @ ('"' | '\''))) => {
                    chars.next();
                    let start = j + 1;
                    let mut stop = head.len();
                    for (k, c) in chars.by_ref() {
                        if c == q {
                            stop = k;
                            break;
                        }
                    }
                    head[start..stop].to_string()
                }
                Some((j, _)) => {
                    let mut stop = head.len();
                    while let Some(&(k, c)) = chars.peek() {
                        if c.is_whitespace() || c == '/' {
                            stop = k;
                            break;
                        }
                        chars.next();
                    }
                    head[j..stop].to_string()
                }
                None => String::new(),
            };
            out.push((name, Some(value)));
        } else {
            out.push((name, None));
        }
    }
    out
}

fn raw_from(head: &str, body: String) -> RawNote {
    let a = attrs(head);
    let get = |n: &str| a.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone().unwrap_or_default());
    RawNote {
        kind: get("kind"),
        key: get("key"),
        text: body,
        done: get("done"),
        into: get("into"),
    }
}

/// 완성된 응답에서 메모를 뗀다 (스트리밍과 같은 스캐너). 뗀 것이 있으면 태그만 있던 줄이 남긴 빈 줄을 다듬는다
pub fn take_tags(text: &str) -> (String, Vec<RawNote>) {
    if !text.to_ascii_lowercase().contains(OPEN) {
        return (text.to_string(), vec![]);
    }
    let mut s = NoteScanner::new();
    let mut out = s.push(text);
    out.push_str(&s.finish());
    let notes = s.take_notes();
    if !s.removed {
        return (out, notes);
    }
    let mut cleaned = String::with_capacity(out.len());
    let mut blank_run = 0;
    for line in out.split('\n') {
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        if !cleaned.is_empty() {
            cleaned.push('\n');
        }
        cleaned.push_str(line);
    }
    (cleaned.trim_end().to_string(), notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(chunks: &[&str]) -> (String, Vec<RawNote>) {
        let mut s = NoteScanner::new();
        let mut out: String = chunks.iter().map(|c| s.push(c)).collect();
        out.push_str(&s.finish());
        (out, s.take_notes())
    }

    fn by_chars(text: &str) -> (String, Vec<RawNote>) {
        let chunks: Vec<String> = text.chars().map(String::from).collect();
        let refs: Vec<&str> = chunks.iter().map(String::as_str).collect();
        stream(&refs)
    }

    #[test]
    fn hides_notes_and_reads_attributes() {
        let (out, notes) = by_chars("She nods.\n<note kind=\"goal\" key=\"find-sister\">Find the sister.</note>");
        assert_eq!(out, "She nods.\n");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].kind.as_deref(), Some("goal"));
        assert_eq!(notes[0].key.as_deref(), Some("find-sister"));
        assert_eq!(notes[0].text, "Find the sister.");
        assert_eq!(notes[0].done, None);
    }

    #[test]
    fn self_closing_done_with_reason() {
        let (out, notes) = by_chars("ok <NOTE kind='goal' key=x done=\"merged\" into=\"y\"/> end");
        assert_eq!(out, "ok  end");
        assert_eq!(notes[0].done.as_deref(), Some("merged"));
        assert_eq!(notes[0].into.as_deref(), Some("y"));
        let (_, bare) = by_chars("<note kind=goal key=x done/>");
        assert_eq!(bare[0].done.as_deref(), Some(""));
    }

    #[test]
    fn code_is_not_a_note() {
        let text =
            "Example:\n```xml\n<note kind=\"turn\" key=\"a\">x</note>\n```\nand `<note kind=\"rule\" key=\"b\">y</note>` inline\n~~~\n<note>z</note>\n~~~\n";
        let (out, notes) = by_chars(text);
        assert_eq!(out, text);
        assert!(notes.is_empty());
    }

    #[test]
    fn other_tags_and_lookalikes_pass() {
        let text = "<b>bold</b> <notebook> <3 a<b <notes>x</notes>";
        assert_eq!(by_chars(text), (text.to_string(), vec![]));
    }

    #[test]
    fn unclosed_body_drops_the_rest_and_cut_open_tag_is_dropped() {
        assert_eq!(by_chars("a <note kind=\"turn\" key=\"k\">cut off").0, "a ");
        assert_eq!(by_chars("a <note kind=\"tu").0, "a ");
        // `<no`까지만 왔으면 메모인지 모르므로 글자로
        assert_eq!(by_chars("a <no").0, "a <no");
    }

    #[test]
    fn body_may_contain_angle_brackets() {
        let (_, notes) = by_chars("<note kind=\"rule\" key=\"r\">use a<b and <</note>");
        assert_eq!(notes[0].text, "use a<b and <");
    }

    #[test]
    fn stream_and_final_agree_for_any_chunking() {
        let text = "Hi `code <note>` there\n```\n<note kind=\"turn\" key=\"x\">in fence</note>\n```\n<note kind=\"turn\" key=\"real\">Real event.</note>\nTail <i>x</i>";
        let whole = stream(&[text]);
        assert_eq!(by_chars(text), whole);
        for cut in 1..text.len() {
            if !text.is_char_boundary(cut) {
                continue;
            }
            assert_eq!(stream(&[&text[..cut], &text[cut..]]), whole, "cut at {cut}");
        }
        assert_eq!(whole.1.len(), 1);
        assert_eq!(whole.1[0].key.as_deref(), Some("real"));
    }

    #[test]
    fn long_korean_key_is_waited_for() {
        let key = "가".repeat(60);
        let (out, notes) = by_chars(&format!("a<note kind=\"goal\" key=\"{key}\">t</note>b"));
        assert_eq!(out, "ab");
        assert_eq!(notes[0].key.as_deref(), Some(key.as_str()));
    }

    #[test]
    fn take_tags_tidies_blank_lines() {
        let (out, notes) = take_tags("Line one.\n\n<note kind=\"turn\" key=\"k\">x</note>\n\nLine two.");
        assert_eq!(out, "Line one.\n\nLine two.");
        assert_eq!(notes.len(), 1);
        assert_eq!(take_tags("no tags\n\n\n").0, "no tags\n\n\n");
    }
}
