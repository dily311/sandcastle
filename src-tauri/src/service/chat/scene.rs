//! Suggestions are hints. Only the UI can confirm a transition, and the model never picks a room ID.
const MARKERS: [(&str, &str); 3] = [("[[scene:meet]]", "meet"), ("[[scene:back]]", "back"), ("[[scene:text]]", "text")];

pub(super) fn rule(phone: bool) -> String {
    let choices = if phone {
        "If both people have agreed to meet now, suggest continuing in person with [[scene:meet]]. If they are already together and just finished texting, suggest returning to the ongoing conversation with [[scene:back]]."
    } else {
        "Only when the characters actually part ways and plan to keep in touch by message, suggest texting with [[scene:text]]."
    };
    format!("{choices} Usually omit suggestions. Never suggest one for a future plan, a hypothetical event, or a refusal. Write your normal reply first. Optionally append exactly one marker on a separate final line. Do not perform the switch or decide for the user.")
}

/// Only buffer a possible marker prefix between streamed tokens.
#[derive(Default)]
pub(super) struct Filter {
    pending: String,
}

impl Filter {
    pub(super) fn push(&mut self, chunk: &str) -> String {
        let mut out = String::new();
        for ch in chunk.chars() {
            if self.pending.is_empty() && ch != '[' {
                out.push(ch);
                continue;
            }
            self.pending.push(ch);
            while !MARKERS.iter().any(|(tag, _)| tag.starts_with(&self.pending)) {
                out.push(self.pending.remove(0));
            }
            if MARKERS.iter().any(|(tag, _)| *tag == self.pending) {
                self.pending.clear();
            }
        }
        out
    }
    pub(super) fn finish(self) -> String {
        self.pending
    }
}

pub(super) fn extract(raw: String, phone: bool) -> (String, Option<&'static str>) {
    let mut action = None;
    let mut count = 0;
    for (tag, kind) in MARKERS {
        count += raw.matches(tag).count();
        if phone != (kind == "text") && raw.trim_end().ends_with(tag) {
            action = Some(kind);
        }
    }
    if count == 0 {
        return (raw, None);
    }
    let mut filter = Filter::default();
    let clean = filter.push(&raw) + &filter.finish();
    let clean = clean.trim_end().to_string();
    if count != 1 || clean.is_empty() {
        action = None;
    }
    (clean, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_only_match_the_current_direction_and_never_execute() {
        for (marker, action) in MARKERS {
            let raw = format!("그래, 좋아!\n{marker}  ");
            let phone = action != "text";
            assert_eq!(extract(raw.clone(), phone), ("그래, 좋아!".into(), Some(action)));
            assert_eq!(extract(raw, !phone), ("그래, 좋아!".into(), None));
        }
        for invalid in [
            "[[scene:meet]]",
            "안녕 [[scene:meet]] 대사",
            "응 [[scene:meet]][[scene:back]]",
            "응 [[scene:unknown]]",
        ] {
            assert_eq!(extract(invalid.into(), true).1, None);
        }
    }

    #[test]
    fn streaming_hides_split_markers_and_preserves_ordinary_brackets() {
        let mut filter = Filter::default();
        let mut text = String::new();
        for ch in "안녕 [[일반]] [[scene:meet]]다음 [끝][".chars() {
            text += &filter.push(&ch.to_string());
        }
        assert_eq!(text + &filter.finish(), "안녕 [[일반]] 다음 [끝][");
    }
}
