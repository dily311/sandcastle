//! Streaming, fail-closed recognizer. No private bytes are ever released on a
//! parse error, even if the stream ends in the middle of a tag.
pub const MAX_EMBEDDED_DISPATCHES: usize = 8;
pub const MAX_DISPATCH_BODY_BYTES: usize = 8 * 1024;
pub const MAX_TAG_ATTR_BYTES: usize = 256;
// Same ceiling as the generation stream. Keep standalone extraction bounded too.
const MAX_SCENE_BYTES: usize = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct SurfaceDispatch {
    pub kind: &'static str,
    pub recipient: String,
    pub body: String,
}

#[derive(Default)]
pub struct StreamingSurfaceFilter {
    clean: String,
    dispatches: Vec<SurfaceDispatch>,
    prefix: String,
    tag: Option<&'static str>,
    attrs: Option<String>,
    body: String,
    invalid: bool,
    nested: usize,
    count: usize,
}

fn recipient(attrs: &str) -> Option<String> {
    if !attrs.starts_with(char::is_whitespace) {
        return None;
    }
    let (key, value) = attrs.split_once('=')?;
    let value = value.trim();
    let quote = value.chars().next()?;
    if !key.trim().eq_ignore_ascii_case("to") || !matches!(quote, '"' | '\'') {
        return None;
    }
    let id = value.strip_prefix(quote)?.strip_suffix(quote)?;
    (!id.trim().is_empty() && !id.contains([quote, '<', '>'])).then(|| id.to_owned())
}

impl StreamingSurfaceFilter {
    pub fn visible(&self) -> &str {
        &self.clean
    }

    fn literal(&mut self, c: char) {
        if self.tag.is_none() {
            if self.clean.len() + c.len_utf8() <= MAX_SCENE_BYTES {
                self.clean.push(c);
            }
        } else if !self.invalid {
            if self.body.len() + c.len_utf8() <= MAX_DISPATCH_BODY_BYTES {
                self.body.push(c);
            } else {
                self.invalid = true;
            }
        }
    }

    pub fn push(&mut self, delta: &str) {
        for c in delta.chars() {
            // Match incrementally inside private text too. Nested dispatches
            // invalidate the outer candidate and cannot terminate it early.
            if let Some(attrs) = self.attrs.as_mut() {
                if c == '>' {
                    let id = recipient(attrs);
                    self.invalid |= id.is_none();
                    self.attrs = None;
                    self.prefix.clear();
                    if let Some(id) = id.filter(|_| !self.invalid) {
                        self.dispatches.push(SurfaceDispatch {
                            kind: self.tag.unwrap_or_default(),
                            recipient: id,
                            body: String::new(),
                        });
                    }
                } else if attrs.len() + c.len_utf8() <= MAX_TAG_ATTR_BYTES {
                    attrs.push(c);
                } else {
                    self.invalid = true;
                }
                continue;
            }
            if c == '<' || self.prefix.is_empty() {
                if !self.prefix.is_empty() {
                    for b in std::mem::take(&mut self.prefix).chars() {
                        self.literal(b);
                    }
                }
                if c == '<' {
                    self.prefix.push(c);
                } else {
                    self.literal(c);
                }
                continue;
            }
            self.prefix.push(c);
            let token = self.prefix.to_ascii_lowercase();
            if matches!(token.as_str(), "<sms" | "<letter") {
                if self.tag.is_some() {
                    self.invalid = true;
                    self.nested = self.nested.saturating_add(1);
                } else {
                    self.count = self.count.saturating_add(1);
                    self.tag = Some(if token == "<sms" { "sms" } else { "letter" });
                    self.attrs = Some(String::new());
                    self.invalid = self.count > MAX_EMBEDDED_DISPATCHES;
                }
                self.prefix.clear();
            } else if self.tag.is_some() && matches!(token.as_str(), "</sms>" | "</letter>") {
                self.prefix.clear();
                if self.nested > 0 {
                    self.nested -= 1;
                    continue;
                }
                if self.tag != Some(&token[2..token.len() - 1]) {
                    self.invalid = true;
                    continue;
                }
                self.tag = None;
                if !self.invalid && !self.body.trim().is_empty() {
                    if let Some(d) = self.dispatches.last_mut() {
                        d.body = std::mem::take(&mut self.body);
                    }
                }
                self.body.clear();
                self.dispatches.retain(|d| !d.body.is_empty());
            } else if !["<sms", "<letter", "</sms>", "</letter>"]
                .iter()
                .any(|s| s.starts_with(&token))
            {
                for b in std::mem::take(&mut self.prefix).chars() {
                    self.literal(b);
                }
            }
        }
    }

    pub fn finish(mut self) -> (String, Vec<SurfaceDispatch>) {
        self.dispatches.retain(|d| !d.body.is_empty());
        if self.clean.trim().is_empty() {
            if let Some(first) = self.dispatches.first() {
                self.clean = if first.kind == "sms" {
                    "[Sent a message]"
                } else {
                    "[Sent a letter]"
                }
                .into();
            }
        }
        (self.clean, self.dispatches)
    }
}

pub fn extract_surface_tags(text: &str) -> (String, Vec<SurfaceDispatch>) {
    let mut f = StreamingSurfaceFilter::default();
    f.push(text);
    f.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_boundary_is_private() {
        let input = "a<Sms to=\"y\">private</SMS>b<letter to='z'>private2</LeTTeR>c";
        for i in 0..=input.len() {
            let mut f = StreamingSurfaceFilter::default();
            for chunk in [&input[..i], &input[i..]] {
                f.push(chunk);
                assert!("abc".starts_with(f.visible()));
            }
            let (text, d) = f.finish();
            assert_eq!(text, "abc");
            assert_eq!(d.len(), 2);
            assert_eq!(d[1].body, "private2");
        }
        assert_eq!(
            extract_surface_tags("<letter to='a'>\u{ae00}</letter>").0,
            "[Sent a letter]"
        );
    }
    #[test]
    fn invalid_or_excess_dispatches_never_become_prose() {
        let input=format!("ok<sms>bad</sms><letter {}>bad</letter><sms to='a'>{}</sms><sms to='b'>bad<sms>bad</sms>bad</sms><sms to='x'>bad", "a".repeat(257),"\u{ae00}".repeat(3000));
        let mut f = StreamingSurfaceFilter::default();
        for c in input.chars() {
            f.push(&c.to_string());
            assert!("ok".starts_with(f.visible()));
        }
        assert_eq!(f.finish(), ("ok".into(), vec![]));
        let (clean, d) = extract_surface_tags(&"<sms to='a'>bad</sms>".repeat(10));
        assert_eq!(clean, "[Sent a message]");
        assert_eq!(d.len(), 8);
    }
}
