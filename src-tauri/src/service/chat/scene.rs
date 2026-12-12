//! Scene controls are not user inputs. Only a character's actual outbound text may leave the story.
use crate::{
    models::conversation::Conversation,
    service::{
        app_prompts::{self, PresetPrompts},
        timeline,
    },
};
use sqlx::SqlitePool;

const MEET: &str = "[[scene:meet]]";
const BACK: &str = "[[scene:back]]";
const PART: &str = "[[scene:text]]";
const LABELS: &[&str] = &["[문자]", "[카톡]", "[메시지]", "[메세지]", "[SMS]", "문자: ", "카톡: ", "메시지: "];

pub(super) enum Mode {
    Phone(String),
    Story,
}

impl Mode {
    pub(super) async fn for_room(db: &SqlitePool, room: &Conversation) -> Option<Self> {
        if room.meta.as_ref().is_some_and(|m| m["memoryPrivate"] == true || m["memoryOff"] == true)
            || timeline::policy_pending(db, &room.id).await.unwrap_or(true)
        {
            return None;
        }
        match room.mode.as_str() {
            "phone" if super::phone::group_members(room.meta.as_ref()).is_none() => Some(Self::Phone(room.host_conversation_id.clone()?)),
            "chat" => Some(Self::Story),
            _ => None,
        }
    }

    pub(super) fn rule(&self, preset: &PresetPrompts) -> String {
        match self {
            Self::Phone(_) => app_prompts::phone_scene_meet(preset),
            Self::Story => app_prompts::phone_story_texts(preset),
        }
    }
}

/// Preserve the linked exchange even when a custom preset has no phone_link slot.
/// The block has already been filtered by the memory policy and contact identity.
pub(super) fn apply_meeting(context: &mut crate::models::ai_service::ChatContext, preset: &PresetPrompts) {
    if let Some(link) = context.phone_link.take() {
        let text = link
            .text
            .lines()
            .filter(|line| !line.starts_with("[장면 전환] "))
            .collect::<Vec<_>>()
            .join("\n");
        if !text.trim().is_empty() {
            context.memory_blocks.push(("phone_link".into(), text));
        }
    }
    context.dynamic_rules.push(app_prompts::phone_meeting(preset));
}

/// Keep marker prefixes across provider chunk boundaries. As soon as a text starts,
/// leave the remainder for the final split rather than briefly displaying private SMS in chat.
/// A phone reply only hides scene markers. Labels count only at the start of a line, like `split`.
pub(super) struct Filter {
    phone: bool,
    pending: String,
    in_text: bool,
    line_start: bool,
}

impl Filter {
    pub(super) fn new(phone: bool) -> Self {
        Self {
            phone,
            pending: String::new(),
            in_text: false,
            line_start: true,
        }
    }

    fn candidates(&self) -> impl Iterator<Item = &'static str> + '_ {
        let tags: &[&str] = if self.phone {
            &[MEET, BACK, PART]
        } else {
            &[MEET, BACK, PART, "<sms", "<phone_message"]
        };
        let labels: &[&str] = if self.phone || !self.line_start { &[] } else { LABELS };
        tags.iter().chain(labels).copied()
    }

    pub(super) fn push(&mut self, chunk: &str) -> String {
        let mut out = String::new();
        for ch in chunk.chars() {
            if self.in_text {
                break;
            }
            if self.pending.is_empty() && !self.candidates().any(|t| t.starts_with(ch)) {
                out.push(ch);
                self.line_start = ch == '\n';
                continue;
            }
            self.pending.push(ch);
            while !self.pending.is_empty() && !self.candidates().any(|tag| tag.starts_with(self.pending.as_str())) {
                let c = self.pending.remove(0);
                out.push(c);
                self.line_start = c == '\n';
            }
            if [MEET, BACK, PART].contains(&self.pending.as_str()) {
                self.pending.clear();
            } else if !self.pending.is_empty() && self.candidates().any(|t| t == self.pending) {
                self.in_text = true;
                self.pending.clear();
            }
        }
        out
    }

    pub(super) fn finish(self) -> String {
        self.pending
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Text {
    pub from: Option<String>,
    pub body: String,
}

#[derive(Debug, Default)]
pub(super) struct Split {
    pub story: String,
    pub texts: Vec<Text>,
    pub parted: bool,
    pub meet: bool,
}

fn clean_body(body: &str) -> Option<String> {
    let body = body.trim();
    // Control tags belong to the generating conversation, never the phone.
    if body.is_empty()
        || body.contains("<%")
        || body.contains("<sms")
        || body.contains("<phone_message")
        || body.contains("[[scene:")
        || body.contains("<invite>")
        || body.contains("<transfer")
    {
        return None;
    }
    Some(body.to_owned())
}

fn parse_open(tag: &str) -> Option<(&'static str, Option<String>)> {
    let (name, attrs) = tag.trim().split_once(char::is_whitespace).unwrap_or((tag.trim(), ""));
    let close = match name {
        "sms" => "</sms>",
        "phone_message" => "</phone_message>",
        _ => return None,
    };
    if attrs.is_empty() {
        return Some((close, None));
    }
    let value = attrs.trim().strip_prefix("from=")?;
    let value = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .filter(|s| !s.contains('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).filter(|s| !s.contains('\'')))?;
    let name = value.trim();
    (!name.is_empty()).then(|| (close, Some(name.to_owned())))
}

/// Explicit SMS blocks can appear before, between or after paragraphs. Fenced examples
/// and incomplete tags are ordinary story text. Never infer a text from a quotation alone.
pub(super) fn split(raw: &str, phone: bool) -> Split {
    let mut result = Split::default();
    let mut offset = 0;
    let mut controls = 0;
    while offset < raw.len() {
        let tail = &raw[offset..];
        if tail.starts_with("~~~") || tail.starts_with('`') {
            let fence = if tail.starts_with("~~~") {
                "~~~"
            } else if tail.starts_with("```") {
                "```"
            } else {
                "`"
            };
            let end = tail[fence.len()..].find(fence).map(|n| n + 2 * fence.len()).unwrap_or_else(|| {
                if fence.len() == 1 {
                    tail.find('\n').unwrap_or(tail.len())
                } else {
                    tail.len()
                }
            });
            result.story.push_str(&tail[..end]);
            offset += end;
            continue;
        }
        if let Some(tag) = [MEET, BACK, PART].into_iter().find(|t| tail.starts_with(t)) {
            controls += 1;
            result.parted |= !phone && tag == PART;
            result.meet = phone && tag != PART && tail.trim_end() == tag;
            offset += tag.len();
            continue;
        }
        if !phone && (tail.starts_with("<sms") || tail.starts_with("<phone_message")) {
            if let Some((open, rest)) = tail[1..].split_once('>') {
                if let Some((close, sender)) = parse_open(open) {
                    if let Some((body, after)) = rest.split_once(close) {
                        if let Some(body) = clean_body(body) {
                            result.texts.push(Text { from: sender, body });
                            offset = raw.len() - after.len();
                            continue;
                        }
                    }
                }
            }
        }
        if !phone && (offset == 0 || raw.as_bytes()[offset - 1] == b'\n') {
            let line = tail.split('\n').next().unwrap_or_default();
            let trimmed = line.trim_start();
            if let Some(body) = LABELS.iter().find_map(|label| trimmed.strip_prefix(label)).and_then(clean_body) {
                result.texts.push(Text { from: None, body });
                offset += line.len();
                continue;
            }
        }
        let ch = tail.chars().next().unwrap();
        result.story.push(ch);
        offset += ch.len_utf8();
    }
    if controls != 0 || !result.texts.is_empty() {
        result.story = result.story.trim().to_owned();
        result.meet &= controls == 1 && !result.story.is_empty();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(raw: &str, phone: bool) -> String {
        let mut filter = Filter::new(phone);
        let mut out = String::new();
        for ch in raw.chars() {
            out += &filter.push(&ch.to_string());
        }
        out + &filter.finish()
    }

    #[test]
    fn story_texts_leave_the_story_and_keep_their_sender() {
        let raw = "그가 휴대폰을 꺼냈다.\n<sms from=\"민준\">도착했어?</sms>\n문자: 답장 줘\n그리고 걸어갔다.";
        let s = split(raw, false);
        assert_eq!(s.story, "그가 휴대폰을 꺼냈다.\n\n\n그리고 걸어갔다.");
        assert_eq!(
            s.texts,
            vec![
                Text {
                    from: Some("민준".into()),
                    body: "도착했어?".into()
                },
                Text {
                    from: None,
                    body: "답장 줘".into()
                },
            ]
        );
        assert!(!s.parted && !s.meet);
    }

    #[test]
    fn parting_needs_the_story_side_and_meeting_needs_one_final_marker() {
        let s = split("잘 가.\n[[scene:text]]\n<sms>집에 가면 연락해</sms>", false);
        assert!(s.parted);
        assert_eq!(s.texts.len(), 1);
        assert!(!split("잘 가.\n[[scene:text]]", true).parted);

        let s = split("지금 갈게!\n[[scene:meet]]  ", true);
        assert_eq!(s.story, "지금 갈게!");
        assert!(s.meet);
        for invalid in ["[[scene:meet]]", "안녕 [[scene:meet]] 대사", "응 [[scene:meet]][[scene:meet]]"] {
            assert!(!split(invalid, true).meet, "{invalid}");
        }
        assert!(!split("지금 갈게\n[[scene:meet]]", false).meet);
    }

    #[test]
    fn phones_examples_and_broken_tags_stay_text() {
        // A phone reply is already a message. Never pull texts out of it.
        let s = split("<sms>안녕</sms>\n문자: 그대로", true);
        assert_eq!(s.story, "<sms>안녕</sms>\n문자: 그대로");
        assert!(s.texts.is_empty());
        for raw in [
            "`<sms>예시</sms>`",
            "```\n<sms>코드</sms>\n```",
            "<sms>닫히지 않음",
            "<sms from=민준>따옴표 없음</sms>",
            "<sms><invite>지훈</invite></sms>",
            "그녀가 말했다. 문자: 줄 중간",
        ] {
            let s = split(raw, false);
            assert!(s.texts.is_empty(), "{raw}");
            assert_eq!(s.story, raw);
        }
    }

    #[test]
    fn streaming_hides_split_markers_and_stops_at_a_text() {
        assert_eq!(stream("안녕 [[일반]] [[scene:meet]]다음 [끝][", true), "안녕 [[일반]] 다음 [끝][");
        assert_eq!(stream("<sms>폰은 그대로</sms>\n문자: 그대로", true), "<sms>폰은 그대로</sms>\n문자: 그대로");
        assert_eq!(stream("문을 열었다.\n<sms from=\"민준\">비밀</sms>\n뒤", false), "문을 열었다.\n");
        assert_eq!(stream("문을 열었다.\n문자: 비밀", false), "문을 열었다.\n");
        assert_eq!(stream("그가 말했다. 문자: 줄 중간 <b>", false), "그가 말했다. 문자: 줄 중간 <b>");
    }
}
