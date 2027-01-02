//! Streaming, fail-closed recognizer. No private bytes are ever released on a
//! parse error, even if the stream ends in the middle of a tag.
mod scene;
pub use scene::*;
use std::ops::Range;
pub const MAX_EMBEDDED_DISPATCHES: usize = 8;
pub const MAX_DISPATCH_BODY_BYTES: usize = 8 * 1024;
pub const MAX_TAG_ATTR_BYTES: usize = 256;
// Same ceiling as the generation stream. Keep standalone extraction bounded too.
const MAX_SCENE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceDispatch {
    pub kind: &'static str,
    pub recipient: String,
    pub body: String,
}

#[derive(Clone, Default)]
pub struct StreamingSurfaceFilter {
    clean: String,
    uncapped: bool,
    dispatches: Vec<SurfaceDispatch>,
    prefix: String,
    seeded_prefix_len: usize,
    consumed_prev_prefix_bytes: usize,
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
    pub fn seed_from_previous(seed: &str) -> Self {
        let mut filter = Self::default();
        if let Some(i) = seed.rfind('<') {
            let suffix = &seed[i..];
            if suffix.len() < 9
                && ["<sms", "<letter", "</sms>", "</letter>"]
                    .iter()
                    .any(|s| s.starts_with(&suffix.to_ascii_lowercase()) && suffix.len() < s.len())
            {
                filter.prefix = suffix.into();
                filter.seeded_prefix_len = suffix.len();
            }
        }
        filter
    }
    pub fn consumed_prev_prefix_bytes(&self) -> usize {
        self.consumed_prev_prefix_bytes
    }
    pub fn in_dispatch(&self) -> bool {
        self.tag.is_some()
    }
    fn flush_prefix(&mut self) {
        let skip = std::mem::take(&mut self.seeded_prefix_len);
        for c in std::mem::take(&mut self.prefix)[skip..].chars() {
            self.literal(c);
        }
    }
    fn consume_seed(&mut self) {
        self.consumed_prev_prefix_bytes += std::mem::take(&mut self.seeded_prefix_len);
    }
    pub fn visible(&self) -> &str {
        &self.clean
    }

    fn literal(&mut self, c: char) {
        if self.tag.is_none() {
            if self.uncapped || self.clean.len() + c.len_utf8() <= MAX_SCENE_BYTES {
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
                    self.flush_prefix();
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
                self.consume_seed();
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
            } else if matches!(token.as_str(), "</sms>" | "</letter>") {
                self.consume_seed();
                self.prefix.clear();
                if self.tag.is_none() {
                    continue;
                }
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
                self.flush_prefix();
            }
        }
    }

    pub fn finish(mut self) -> (String, Vec<SurfaceDispatch>) {
        if !self.in_dispatch() {
            self.flush_prefix();
        }
        self.dispatches.retain(|d| !d.body.is_empty());
        // Only the commit transaction knows which dispatches can be delivered.
        (self.clean, self.dispatches)
    }
}

pub fn extract_surface_tags(text: &str) -> (String, Vec<SurfaceDispatch>) {
    let mut f = StreamingSurfaceFilter::default();
    f.push(text);
    f.finish()
}

// In a seedless stream each input byte is emitted, held in the possible tag
// prefix, or discarded. Track the first two together so a prefix spanning
// reasoning blocks retains its original, possibly non-contiguous positions.
struct MappedSurface {
    filter: StreamingSurfaceFilter,
    offsets: Vec<usize>,
}

impl MappedSurface {
    fn new(len: usize) -> Self {
        Self {
            filter: StreamingSurfaceFilter {
                uncapped: true,
                ..Default::default()
            },
            offsets: Vec::with_capacity(len),
        }
    }

    fn reset(&mut self) {
        self.offsets.clear();
        self.filter = StreamingSurfaceFilter {
            uncapped: true,
            ..Default::default()
        };
    }

    fn push(&mut self, ch: &str, start: usize) {
        self.offsets.extend(start..start + ch.len());
        self.filter.push(ch);
        self.offsets
            .truncate(self.filter.clean.len() + self.filter.prefix.len());
    }

    fn finish(mut self, len: usize) -> (Vec<Range<usize>>, String, Vec<usize>) {
        let (text, _) = self.filter.finish();
        self.offsets.truncate(text.len());
        let mut ranges = Vec::new();
        let mut next = 0;
        for &at in &self.offsets {
            if at > next {
                ranges.push(next..at);
            }
            next = at + 1;
        }
        if next < len {
            ranges.push(next..len);
        }
        (ranges, text, self.offsets)
    }
}

/// All bytes withheld by dispatch recognition, including malformed dispatches.
pub fn private_dispatch_ranges(input: &str) -> Vec<Range<usize>> {
    let mut surface = MappedSurface::new(input.len());
    for (i, c) in input.char_indices() {
        surface.push(&input[i..i + c.len_utf8()], i);
    }
    surface.finish(input.len()).0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatch_ranges_follow_stream_boundaries_and_unclosed_tags() {
        let hidden = "<sMs to='x'>a<letter>b</letter>c</Sms>";
        let input = format!("가{hidden}나<letter to='x'>unclosed");
        let end = "가".len() + hidden.len();
        assert_eq!(
            private_dispatch_ranges(&input),
            [3..end, end + 3..input.len()]
        );
        for (i, _) in input.char_indices() {
            let mut f = StreamingSurfaceFilter::default();
            f.push(&input[..i]);
            f.push(&input[i..]);
            assert_eq!(f.finish().0, "가나");
        }
        let long = format!(
            "{}<sms>secret</sms>tail<sm",
            "x".repeat(MAX_SCENE_BYTES + 1)
        );
        assert_eq!(
            private_dispatch_ranges(&long),
            vec![MAX_SCENE_BYTES + 1..long.len() - 7]
        );
    }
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
            ""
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
        assert_eq!(clean, "");
        assert_eq!(d.len(), 8);
    }
}
