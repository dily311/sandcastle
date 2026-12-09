//! 스트리밍 중인 AI 응답에서 연출·상태 태그를 걸러 화면에 보여줄 글만 내보낸다.
//!
//! 태그(`<choice>…</choice>`, `<emotion::이름>기쁨</emotion>`, `<updateVar>…</updateVar>` 등)는 조각 중간에서
//! 잘려 오므로, `<`를 만나면 태그인지 판단될 때까지 붙잡아 둔다. 여는 태그 안의 내용은 닫는 태그까지 숨긴다.
//! 저장·연출에 쓰는 최종 결과는 여전히 완성된 응답을 파싱한 것이고, 여기서 나온 글은 기다리는 동안의 미리보기다.
//!
//! - 게임(`default`): 모든 태그를 숨긴다.
//! - 일반 대화(`only`, M49 AI 메모): 이름이 목록에 있는 태그만 숨기고, 다른 태그·HTML은 그대로 내보낸다.
//!   목록의 태그는 여는 태그를 길게(한글 키) 기다리고, 백틱(코드) 안의 것은 숨기지 않는다.

/// 태그로 보기에는 너무 긴 `<…` (그냥 글자로 내보낸다)
const MAX_TAG_LEN: usize = 64;
/// 목록의 태그로 확인된 여는 태그는 더 길게 기다린다 (속성에 한글 키 등, 바이트)
const MAX_LISTED_TAG_LEN: usize = 256;

#[derive(Default)]
pub struct StreamTagFilter {
    /// 태그인지 아직 모르는 `<…`
    pending: String,
    /// 여는 태그를 지나 닫는 태그를 기다리는 중
    hidden: bool,
    /// 숨길 태그 이름 (None = 모든 태그)
    names: Option<&'static [&'static str]>,
    /// 목록 모드: 숨기고 있는 태그 이름 (같은 이름이 닫혀야 풀린다)
    hidden_name: Option<String>,
    /// 목록 모드: 백틱 안 (코드 예시는 숨기지 않음)
    in_code: bool,
}

/// `<name …`·`</name` 에서 이름과, 이름이 끝났는지
fn tag_name(pending: &str) -> (&str, bool) {
    let rest = pending.trim_start_matches('<').trim_start_matches('/');
    match rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')) {
        Some(i) => (&rest[..i], true),
        None => (rest, false),
    }
}

impl StreamTagFilter {
    /// 이름이 목록에 있는 태그만 숨긴다
    pub fn only(names: &'static [&'static str]) -> Self {
        Self {
            names: Some(names),
            ..Self::default()
        }
    }

    fn listed(&self, name: &str) -> bool {
        self.names.is_some_and(|ns| ns.iter().any(|n| n.eq_ignore_ascii_case(name)))
    }

    fn could_be_listed(&self, prefix: &str) -> bool {
        self.names
            .is_some_and(|ns| ns.iter().any(|n| n.len() >= prefix.len() && n[..prefix.len()].eq_ignore_ascii_case(prefix)))
    }

    /// 조각 하나를 넣고, 지금 보여줘도 되는 글을 돌려준다.
    pub fn push(&mut self, delta: &str) -> String {
        let mut out = String::new();
        for c in delta.chars() {
            if self.pending.is_empty() {
                if c == '<' && !(self.names.is_some() && self.in_code && !self.hidden) {
                    self.pending.push(c);
                } else if !self.hidden {
                    if self.names.is_some() && c == '`' {
                        self.in_code = !self.in_code;
                    }
                    out.push(c);
                }
                continue;
            }

            self.pending.push(c);
            // `<` 다음 글자가 영문자나 `/`가 아니면 태그가 아니다 ("<3", "< 이건")
            if self.pending.chars().count() == 2 && !(c.is_ascii_alphabetic() || c == '/') {
                self.flush_literal(&mut out);
                continue;
            }
            if self.names.is_some() {
                let (name, complete) = tag_name(&self.pending);
                if !name.is_empty() && (!self.could_be_listed(name) || (complete && !self.listed(name))) {
                    self.flush_literal(&mut out);
                    continue;
                }
            }
            if c == '>' {
                let closing = self.pending.starts_with("</");
                let self_closing = self.pending.ends_with("/>");
                if self.names.is_some() {
                    let name = tag_name(&self.pending).0.to_ascii_lowercase();
                    self.pending.clear();
                    if closing {
                        if self.hidden_name.as_deref() == Some(name.as_str()) {
                            self.hidden = false;
                            self.hidden_name = None;
                        }
                    } else if !self_closing && !self.hidden {
                        self.hidden = true;
                        self.hidden_name = Some(name);
                    }
                    continue;
                }
                self.pending.clear();
                if closing {
                    self.hidden = false;
                } else if !self_closing {
                    self.hidden = true;
                }
                continue;
            }
            let limit = if self.names.is_some() { MAX_LISTED_TAG_LEN } else { MAX_TAG_LEN };
            if self.pending.len() > limit {
                self.flush_literal(&mut out);
            }
        }
        out
    }

    /// 스트림이 끝났을 때 붙잡아 둔 글. 숨기던 중이거나 목록의 태그가 잘린 것이면 버린다
    pub fn finish(&mut self) -> String {
        let pending = std::mem::take(&mut self.pending);
        if self.hidden || (self.names.is_some() && self.listed(tag_name(&pending).0)) {
            return String::new();
        }
        pending
    }

    fn flush_literal(&mut self, out: &mut String) {
        let pending = std::mem::take(&mut self.pending);
        if !self.hidden {
            if self.names.is_some() {
                self.in_code ^= pending.matches('`').count() % 2 == 1;
            }
            out.push_str(&pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> String {
        let mut f = StreamTagFilter::default();
        chunks.iter().map(|c| f.push(c)).collect()
    }

    fn run_notes(chunks: &[&str]) -> String {
        let mut f = StreamTagFilter::only(&["note"]);
        let mut out: String = chunks.iter().map(|c| f.push(c)).collect();
        out.push_str(&f.finish());
        out
    }

    #[test]
    fn hides_tags_split_across_chunks() {
        assert_eq!(run(&["미나: 안녕", "<emo", "tion::미나>기", "쁨</emo", "tion> 반가워"]), "미나: 안녕 반가워");
        assert_eq!(run(&["좋아<choice>같이 가자</choice>", "<choice>싫어</choice>"]), "좋아");
    }

    #[test]
    fn keeps_text_that_only_looks_like_a_tag() {
        assert_eq!(run(&["사랑해 <3", " 진짜로"]), "사랑해 <3 진짜로");
        assert_eq!(run(&["a < b"]), "a < b");
        let long = format!("<{}", "x".repeat(80));
        assert_eq!(run(&[&long]), long);
    }

    #[test]
    fn self_closing_tag_does_not_hide_following_text() {
        assert_eq!(run(&["앞<br/>뒤"]), "앞뒤");
    }

    #[test]
    fn listed_mode_hides_only_notes() {
        assert_eq!(
            run_notes(&["<b>굵게</b> 본문\n<no", "te kind=\"goal\" key=\"찾", "기\">언니 찾기</no", "te>"]),
            "<b>굵게</b> 본문\n"
        );
        assert_eq!(run_notes(&["<notebook>과 <notes> 그대로"]), "<notebook>과 <notes> 그대로");
        assert_eq!(run_notes(&["끝<note key=\"g\" done/>"]), "끝");
    }

    #[test]
    fn listed_mode_waits_for_long_korean_keys() {
        let key = "스펙-작성-규칙-변경-그리고-더-긴-키-이름";
        assert!(format!("<note kind=\"rule\" key=\"{key}\">").len() > MAX_TAG_LEN);
        assert_eq!(run_notes(&["본문", &format!("<note kind=\"rule\" key=\"{key}\">"), "규칙</note>"]), "본문");
    }

    #[test]
    fn listed_mode_keeps_code_and_drops_cut_notes_at_end() {
        assert_eq!(
            run_notes(&["`<note>` 예시 ```\n<note kind=\"x\">a</note>\n```"]),
            "`<note>` 예시 ```\n<note kind=\"x\">a</note>\n```"
        );
        assert_eq!(run_notes(&["본문<note kind=\"turn\" ke"]), "본문");
        assert_eq!(run_notes(&["본문<note kind=\"turn\">잘린"]), "본문");
        assert_eq!(run_notes(&["a <b"]), "a <b");
    }
}
