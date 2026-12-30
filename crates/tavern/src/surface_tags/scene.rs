use super::*;

/// Run a seedless scene with one model's delimiters (empty for defaults).
/// Returns removed input ranges, surviving text and one input index per
/// surviving UTF-8 byte. Map a half-open span via the corresponding map slice.
pub fn private_scene_ranges(
    input: &str,
    think_open: &str,
    think_close: &str,
) -> (Vec<Range<usize>>, String, Vec<usize>) {
    let own = (!think_open.is_empty() && !think_close.is_empty())
        .then(|| (think_open.to_owned(), think_close.to_owned()));
    let mut think = crate::StreamingThinkFilter::with(own);
    let mut surface = MappedSurface::new(input.len());
    // A failed delimiter match can release several earlier characters at
    // once. Never recover positions by searching for matching text.
    let mut pending = Vec::new();
    for (i, c) in input.char_indices() {
        let ch = &input[i..i + c.len_utf8()];
        if surface.filter.in_dispatch() {
            surface.push(ch, i);
            continue;
        }
        pending.extend(i..i + ch.len());
        let visible = think.push(ch);
        if think.took_back() {
            surface.reset();
        }
        for (j, c) in visible.char_indices() {
            surface.push(&visible[j..j + c.len_utf8()], pending[j]);
        }
        pending.drain(..pending.len() - think.pending_bytes());
    }
    let tail = think.finish();
    for (j, c) in tail.char_indices() {
        surface.push(&tail[j..j + c.len_utf8()], pending[j]);
    }
    surface.finish(input.len())
}

/// Keep dispatch bytes out of the reasoning parser. A pending surface prefix survives
/// an explicit reasoning block. An implicit close retracts the provisional answer.
#[derive(Clone)]
pub struct SceneStreamFilter {
    seed: String,
    surface: Option<StreamingSurfaceFilter>,
    think: crate::StreamingThinkFilter,
    took_back: bool,
}
impl SceneStreamFilter {
    pub fn seed_from_previous(seed: &str) -> Self {
        Self::new(crate::StreamingThinkFilter::default(), Some(seed))
    }
    /// None disables dispatch recognition for private rooms.
    pub fn new(mut think: crate::StreamingThinkFilter, seed: Option<&str>) -> Self {
        let surface = seed.map(StreamingSurfaceFilter::seed_from_previous);
        let seed = surface
            .as_ref()
            .map(|s| s.prefix.clone())
            .unwrap_or_default();
        if !seed.is_empty() {
            think.allow_initial_close();
        }
        Self {
            seed,
            surface,
            think,
            took_back: false,
        }
    }
    pub fn push(&mut self, delta: &str) {
        let Some(surface) = &mut self.surface else {
            self.think.push(delta);
            self.took_back |= self.think.took_back();
            return;
        };
        for c in delta.chars() {
            let mut buf = [0; 4];
            let ch = c.encode_utf8(&mut buf);
            if surface.in_dispatch() {
                surface.push(ch);
                continue;
            }
            let visible = self.think.push(ch);
            if self.think.took_back() {
                self.took_back = true;
                *surface = StreamingSurfaceFilter::seed_from_previous(&self.seed);
            }
            surface.push(&visible);
        }
    }
    pub fn took_back(&mut self) -> bool {
        std::mem::take(&mut self.took_back)
    }
    pub fn think(&mut self, delta: &str) {
        self.think.think(delta)
    }
    pub fn thought(&self) -> String {
        if self.surface.is_some() {
            strip_surface_dispatches_for_thought(&self.seed, self.think.thought())
        } else {
            self.think.thought().into()
        }
    }
    pub fn visible(&self) -> &str {
        self.surface
            .as_ref()
            .map_or_else(|| self.think.answer(), StreamingSurfaceFilter::visible)
    }
    pub fn answers(&self) -> bool {
        self.think.answers()
    }
    pub fn consumed_prev_prefix_bytes(&self) -> usize {
        self.surface
            .as_ref()
            .map_or(0, StreamingSurfaceFilter::consumed_prev_prefix_bytes)
    }
    /// What `finish` would give if the stream ended here.
    pub fn partial(&self) -> (String, Vec<SurfaceDispatch>) {
        self.clone().finish()
    }
    pub fn finish(mut self) -> (String, Vec<SurfaceDispatch>) {
        let tail = self.think.finish();
        if let Some(mut s) = self.surface {
            s.push(&tail);
            s.finish()
        } else {
            (self.think.answer().to_owned(), vec![])
        }
    }
}
impl Default for SceneStreamFilter {
    fn default() -> Self {
        Self::seed_from_previous("")
    }
}

pub fn strip_surface_dispatches_for_thought(seed: &str, thought: &str) -> String {
    let mut filter = StreamingSurfaceFilter::seed_from_previous(seed);
    filter.push(thought);
    if !filter.in_dispatch() {
        filter.flush_prefix();
    }
    filter.clean
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapped_scene_preserves_exact_byte_provenance() {
        for (input, expected) in [
            ("가<sm<think>x</think>s to='y'>secret</sms>가", "가가"),
            ("<sms><think>private</sms>🌊<sm", "🌊<sm"),
            ("<think>가</think>가<think>가", "가"),
            ("<th<think>x</think>🌊<s", "<th🌊<s"),
            ("[[가]]가<letter>hidden", "가"),
            ("[[unclosed", ""),
            ("secret</think>secret", "secret"),
            ("<s<think>x</think>m!", "<sm!"),
            ("<sms><letter>nest</letter>hidden</sms><th", "<th"),
        ] {
            let (removed, text, map) = private_scene_ranges(input, "[[", "]]");
            assert_eq!(text, expected, "{input}");
            let mut stream = SceneStreamFilter::new(
                crate::StreamingThinkFilter::with(Some(("[[".into(), "]]".into()))),
                Some(""),
            );
            stream.push(input);
            assert_eq!(text, stream.finish().0);
            assert_eq!(map.len(), text.len());
            assert_eq!(
                map,
                (0..input.len())
                    .filter(|i| !removed.iter().any(|r| r.contains(i)))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                map.iter().map(|&i| input.as_bytes()[i]).collect::<Vec<_>>(),
                text.as_bytes()
            );
        }
        let input = "[[가🌊]]가🌊";
        assert_eq!(
            private_scene_ranges(input, "[[", "]]").2,
            (11..18).collect::<Vec<_>>()
        );
        assert_eq!(
            private_scene_ranges("secret</think>secret", "", "").2,
            (14..20).collect::<Vec<_>>()
        );
    }

    #[test]
    fn mapped_scene_has_no_stream_ceiling() {
        let prefix = "x".repeat(MAX_SCENE_BYTES + 1);
        let input = format!("{prefix}<think>hidden</think>끝");
        let (removed, text, map) = private_scene_ranges(&input, "", "");
        assert_eq!(text, format!("{prefix}끝"));
        assert_eq!(removed.len(), 1);
        assert_eq!(&input[removed[0].clone()], "<think>hidden</think>");
        assert_eq!(map[prefix.len()], input.len() - 3);
    }

    #[test]
    fn dispatch_privacy_survives_reasoning_and_retraction() {
        for (seed, delta, trim) in [
            ("", "<sms to='y'><think>private</think></sms>.", 0),
            ("Prose <", "<think>x</think>sms to='y'>private</sms>.", 1),
            ("", "<sms to='y'>private</sms></think>.", 0),
            ("<", "</think>sms to='y'>private</sms>.", 1),
            ("Prose <sm", "s to='y'>private</sms>.", 3),
            ("<", "sms to='y'>private", 1),
            ("<", "oops</think>letter to='y'>private</letter>.", 1),
        ] {
            let mut f = SceneStreamFilter::seed_from_previous(seed);
            for c in delta.chars() {
                f.push(&c.to_string());
                assert!(!f.visible().contains("private"), "{delta}");
                assert!(!f.thought().contains("private"), "{delta}");
            }
            assert_eq!(f.consumed_prev_prefix_bytes(), trim, "{delta}");
            let (public, dispatch) = f.finish();
            assert_eq!(
                public,
                if delta.ends_with('.') { "." } else { "" },
                "{delta}"
            );
            if !delta.contains("</sms></think>") && delta.ends_with('.') {
                assert!(dispatch[0].body.contains("private"));
            }
        }
    }
    #[test]
    fn unresolved_prefix_and_open_boundaries_are_lossless() {
        for suffix in ["<", "<u", "</", "<updateVar", "<sm"] {
            assert_eq!(extract_surface_tags(suffix).0, suffix);
        }
        for suffix in ["<sms", "<letter", "<letter to='y'>private"] {
            assert_eq!(extract_surface_tags(suffix).0, "");
        }
        let mut f = SceneStreamFilter::seed_from_previous("Hi <");
        f.push("updateVar>");
        assert_eq!(f.finish().0, "updateVar>");
        let ctx = crate::RegexContext {
            character: "",
            user: "",
            depth: 0,
        };
        for prev in [
            "Hi <",
            "Hi <updateVar>{\"set\":{\"a\":\"  ",
            "Hi {{setvar::a::  ",
        ] {
            assert_eq!(
                crate::lint_reply_preserving_open_boundary(prev, &[], &ctx).text,
                prev
            );
        }
        assert_eq!(
            crate::lint_continuation_segment("  text  ", &[], &ctx).text,
            "  text"
        );
        for (prev, next, want) in [
            ("Hi", "there", "Hi there"),
            ("a{", "{b", "a{{b"),
            ("a<", "updateVar>", "a<updateVar>"),
            ("a", "!", "a!"),
            ("Hi {{setv", "ar::hp::90}}", "Hi {{setvar::hp::90}}"),
        ] {
            assert_eq!(crate::concat_continuation(prev, next), want);
        }
        let text = "한 {{incvar::x}}글<updateVar>{\"add\":{\"x\":1}}</updateVar>";
        let spans = crate::variable_change_spans(text);
        assert_eq!(
            &text[spans[0].start_byte..spans[0].end_byte],
            "{{incvar::x}}"
        );
        assert_eq!(
            &text[spans[1].start_byte..spans[1].end_byte],
            "<updateVar>{\"add\":{\"x\":1}}</updateVar>"
        );
    }
}
