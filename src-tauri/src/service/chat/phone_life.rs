//! 폰 대화의 "생활감" (5-A-5, ADR-036): 일과·호감도로 정한 지금 상태를 AI에게 주고, AI가 고른 읽음·읽씹·반응·호감 변화를 처리한다.
//!
//! - 켜지는 조건: 코어 플러그인 `proactive`가 켜져 있고, 폰 대화이고, 상대가 일과가 있는 캐릭터
//! - AI 태그 (본문에서 뗌, 사용자는 보지 않음): `<seen/>` 읽기만(글 없음), `<react>😂</react>` 내 마지막 말에 이모지
//! - 빠르기는 상대 캐릭터의 수다스러움(ADR-038 ③)과, 스케줄 기능이 켜져 있으면 그 바쁨
//! - 답장 지연: 보낸 순간 만든 응답에 보일 시각(`deliverAt`)과 읽은 시각(`readAt`)을 남긴다 (화면이 그때까지 숨김)
use super::schedule::{self, ScheduleSlot, ScheduleStatus};
use crate::db::conn::DbPool;
use crate::db::phone::Who;

pub struct PhoneLife {
    pub owner_kind: String,
    pub owner_id: String,
    pub contact_kind: String,
    pub contact_id: String,
    pub slots: Vec<ScheduleSlot>,
    /// 상대 캐릭터의 수다스러움 0~100
    pub talkativeness: i64,
    pub status: ScheduleStatus,
    pub week_minute: u32,
}

impl PhoneLife {
    pub fn owner(&self) -> Who<'_> {
        Who {
            kind: &self.owner_kind,
            id: &self.owner_id,
        }
    }
    pub fn contact(&self) -> Who<'_> {
        Who {
            kind: &self.contact_kind,
            id: &self.contact_id,
        }
    }
    pub fn will(&self) -> f64 {
        schedule::will(self.status.busy, self.status.sleep, self.talkativeness.clamp(0, 100) as u8)
    }
}

/// 이 대화에 생활감을 쓰는가. (주인 종류, id) · (상대 종류, id)는 phone_sides의 두 쪽.
/// 답장 반응은 늘 켜짐 (폰 대화이고 상대가 캐릭터·출연진이면). `slots`: 스케줄 기능이 켜져 있을 때의 일과(없으면 늘 한가함 — ADR-038 ②)
/// `ahead_minutes`: 미리 쓰는 선톡이면 보일 때까지 남은 분 (그 시각의 일과로)
pub async fn load(
    db: &DbPool,
    phone_mode: bool,
    owner: (&str, &str),
    contact: (&str, &str),
    sched: schedule::CharSchedule,
    ahead_minutes: u32,
) -> Option<PhoneLife> {
    if !phone_mode || (contact.0 != "character" && contact.0 != "cast") {
        return None;
    }
    let talkativeness = if contact.0 == "character" {
        crate::db::phone::get_character_talkativeness(db, contact.1).await.unwrap_or(50)
    } else {
        50
    };
    let wm = (schedule::now_week_minute() + ahead_minutes) % (7 * 24 * 60);
    Some(PhoneLife {
        owner_kind: owner.0.into(),
        owner_id: owner.1.into(),
        contact_kind: contact.0.into(),
        contact_id: contact.1.into(),
        status: sched.status(wm, chrono::Utc::now().timestamp_millis() + ahead_minutes as i64 * 60_000),
        slots: sched.slots,
        talkativeness,
        week_minute: wm,
    })
}

/// AI에게 줄 지금 상태와 태그 규칙 (한 줄 = 규칙 하나가 아니라 묶음 하나)
pub fn rule(life: &PhoneLife, char_name: &str, user_name: &str) -> String {
    let st = &life.status;
    let doing = if st.activity.is_empty() {
        if st.sleep {
            "sleeping".to_string()
        } else {
            "free time".to_string()
        }
    } else {
        st.activity.clone()
    };
    let busy = if st.sleep { "asleep".to_string() } else { format!("busy {}/100", st.busy) };
    let will = (life.will() * 100.0).round() as i64;
    format!(
        "[Phone status] Right now {char_name} is: {doing} ({busy}). Talkativeness (how much {char_name} likes to chat): {talk}/100. Willingness to reply now: {will}/100.\n\
Act consistently with this, like a real person on their phone: when free and willingness is high, reply naturally; when busy or willingness is low (especially below 30), reply very briefly, react with only an emoji, or read without replying.\n\
Optional hidden tags (the user never sees raw tags):\n\
- To read without replying at all (leave on read): output ONLY `<seen/>` with no other text.\n\
- To add an emoji reaction to {user_name}'s last message: append `<react>emoji</react>` to your reply, or output ONLY `<react>emoji</react>` to react without text.",
        talk = life.talkativeness.clamp(0, 100),
    )
}

/// 선톡 규칙 (5-A-7): 캐릭터가 지금 상태에서 먼저 보내는 짧은 메시지
/// `user_waiting`: 마지막 메시지가 답하지 않은 내 말(몰래 보내기 등, 5-K-1)이면 그것도 보고 먼저 연락하듯
pub fn proactive_rule(life: &PhoneLife, char_name: &str, user_name: &str, user_waiting: bool) -> String {
    use rand::prelude::IndexedRandom;
    let approach = if user_waiting {
        "Address the unanswered message first."
    } else {
        [
            "Share a small detail about what you are doing right now.",
            "Check in with a short, personal question.",
            "Bring up a shared memory only if it appears in the conversation.",
            "Suggest something to do together if it fits your relationship.",
        ]
        .choose(&mut rand::rng())
        .copied()
        .unwrap_or_default()
    };
    let st = &life.status;
    let doing = if st.activity.is_empty() {
        "free time".to_string()
    } else {
        st.activity.clone()
    };
    format!(
        "[Phone status] Right now {char_name} is: {doing} (busy {busy}/100). Talkativeness: {talk}/100.
{waiting}{char_name} picks up the phone and texts {user_name} first, on their own initiative, like a real person would at this moment: short and casual. {approach} Stay in character and avoid repeating an earlier opener. Do not use <seen/> or <react>.",
        waiting = if user_waiting {
            format!("{user_name}'s last messages have not been answered yet; {char_name} has just noticed them, so naturally take them into account. ")
        } else {
            format!("{user_name} has not sent anything new; do not answer an old message as if it were new. ")
        },
        busy = st.busy,
        talk = life.talkativeness.clamp(0, 100),
    )
}

/// 대화의 마지막 사용자 메시지에 이모지 반응을 남긴다 (meta.reaction, 읽은 시각에 보이게 meta.reactionAt)
pub async fn react_last_user(db: &DbPool, conversation_id: &str, emoji: &str, at: Option<i64>) -> Result<(), crate::error::AppError> {
    let msgs = crate::db::conversation::get_messages(db, conversation_id, 20, None).await?;
    let Some(m) = msgs.iter().rev().find(|m| m.role == "user") else {
        return Ok(());
    };
    let mut meta = m.meta.clone().filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
    meta["reaction"] = serde_json::json!(emoji);
    if let Some(at) = at {
        meta["reactionAt"] = serde_json::json!(at);
    }
    crate::db::conversation::update_message(db, &m.id, &m.content, &Some(meta)).await?;
    Ok(())
}

/// 아직 보이지 않은 미리 쓴 선톡인가 (meta.info.proactive + deliverAt > now)
pub fn pending_proactive(meta: Option<&serde_json::Value>, now: i64) -> bool {
    let Some(info) = meta.and_then(|m| m.get("info")) else { return false };
    info.get("proactive").and_then(|v| v.as_bool()).unwrap_or(false) && info.get("deliverAt").and_then(|v| v.as_i64()).is_some_and(|at| at > now)
}

/// 아직 도착 시각 전인 메시지인가 (미리 쓴 선톡·예전 방식 지연 답장 모두 포함)
pub fn pending_delivery(meta: Option<&serde_json::Value>, now: i64) -> bool {
    meta.and_then(|m| m.pointer("/info/deliverAt"))
        .and_then(|v| v.as_i64())
        .is_some_and(|at| at > now)
}

/// 폰 시계 글("YYYY-MM-DD HH:MM")을 분만큼 옮긴다 (미리 쓰는 선톡의 보일 시각). 읽을 수 없으면 None
pub fn shift_clock(datetime: &str, minutes: i64) -> Option<String> {
    let t = chrono::NaiveDateTime::parse_from_str(datetime.trim(), "%Y-%m-%d %H:%M").ok()?;
    Some((t + chrono::Duration::minutes(minutes)).format("%Y-%m-%d %H:%M").to_string())
}

/// AI가 고른 것
#[derive(Debug, Default, PartialEq)]
pub struct Choice {
    pub seen_only: bool,
    pub reaction: Option<String>,
}

fn find_ascii_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    for i in 0..=h.len() - n.len() {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) && haystack.is_char_boundary(i) && haystack.is_char_boundary(i + n.len()) {
            return Some(i);
        }
    }
    None
}

fn take_between_ci(text: &str, open_lower: &str, close_lower: &str) -> (String, Option<String>) {
    let Some(a) = find_ascii_ci(text, open_lower) else {
        return (text.to_string(), None);
    };
    let after_open = a + open_lower.len();
    let Some(b_rel) = find_ascii_ci(&text[after_open..], close_lower) else {
        return (text.to_string(), None);
    };
    let inner = text[after_open..after_open + b_rel].trim().to_string();
    let mut rest = String::with_capacity(text.len());
    rest.push_str(&text[..a]);
    rest.push_str(&text[after_open + b_rel + close_lower.len()..]);
    (rest, Some(inner))
}

fn strip_tag_ci(text: &str, tag_lower: &str) -> (String, bool) {
    let mut cur = text.to_string();
    let mut found = false;
    while let Some(pos) = find_ascii_ci(&cur, tag_lower) {
        found = true;
        cur.replace_range(pos..pos + tag_lower.len(), "");
    }
    (cur, found)
}

/// 응답에서 태그를 떼고 고른 것을 돌려준다. 대소문자 무관, `<seen>` 변형도 허용.
/// 읽씹은 남은 글이 없을 때만 (글을 썼으면 답한 것).
pub fn take_tags(text: &str) -> (String, Choice) {
    let mut t = text.to_string();
    let mut seen = false;
    for tag in ["<seen/>", "<seen />", "<seen></seen>", "<seen>"] {
        let (next, hit) = strip_tag_ci(&t, tag);
        if hit {
            seen = true;
            t = next;
        }
    }
    let mut reaction = None;
    while let (rest, Some(inner)) = take_between_ci(&t, "<react>", "</react>") {
        t = rest;
        if reaction.is_none() && !inner.is_empty() && !inner.contains('<') {
            reaction = Some(inner.chars().take(8).collect());
        }
    }
    let t = t.trim().to_string();
    let seen_only = seen && t.is_empty();
    (t, Choice { seen_only, reaction })
}

/// (보일 때까지 초, 읽을 때까지 초). 읽음은 지연의 1/3, 자는 중이면 깨는 시각에
pub fn delays(life: &PhoneLife) -> (u64, u64) {
    // 깨어 있으면 지금 상태(오늘 잠깐 바꾼 것 포함)로, 자는 중이면 일과로 깨는 시각까지
    let deliver = if life.status.sleep {
        let by_slots = schedule::reply_delay_at(&life.slots, life.week_minute, life.talkativeness.clamp(0, 100) as u8);
        let wake = schedule::minutes_until_awake(&life.slots, life.week_minute);
        if wake == 0 {
            schedule::reply_delay_secs(0.0)
        } else {
            by_slots
        }
    } else {
        schedule::reply_delay_secs(life.will())
    };
    let read = if life.status.sleep {
        let wake = schedule::minutes_until_awake(&life.slots, life.week_minute) as u64 * 60;
        if wake == 0 {
            deliver / 3
        } else {
            wake
        }
    } else {
        deliver / 3
    };
    (deliver, read.min(deliver))
}

/// 대화 이어짐(모멘텀)을 반영한 (답장 지연 초, 읽음 지연 초).
/// 방금(3분 이내) 답장을 주고받던 중이고 깨어 있으며 매우 바쁘지 않다면 폰을 들고 있는 상태로 보고 5~30초 안에 답한다.
pub fn delays_with_momentum(life: &PhoneLife, last_reply_age_secs: Option<u64>) -> (u64, u64) {
    let (deliver, read) = delays(life);
    if !life.status.sleep && life.status.busy < 80 && last_reply_age_secs.is_some_and(|age| age <= 180) {
        let fast = (deliver / 4).clamp(5, 30);
        let fast_read = (fast / 3).max(2).min(fast);
        return (fast, fast_read);
    }
    (deliver, read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_the_phone_clock_and_hides_pending_proactive() {
        assert_eq!(shift_clock("2026-11-30 23:30", 45).as_deref(), Some("2026-12-01 00:15"));
        assert_eq!(shift_clock("2026-11-30 10:00", 0).as_deref(), Some("2026-11-30 10:00"));
        assert_eq!(shift_clock("어제 밤", 10), None);
        let pending = serde_json::json!({ "info": { "proactive": true, "deliverAt": 500 } });
        assert!(pending_proactive(Some(&pending), 400));
        assert!(!pending_proactive(Some(&pending), 500), "보일 시각이 되면 기록에 들어감");
        assert!(
            !pending_proactive(Some(&serde_json::json!({ "info": { "deliverAt": 500 } })), 0),
            "늦게 오는 답은 해당 없음"
        );
    }

    #[test]
    fn takes_tags_out_of_the_reply() {
        let (t, c) = take_tags("좋아! <react>😂</react> 이따 봐");
        assert_eq!(t, "좋아!  이따 봐");
        assert_eq!(
            c,
            Choice {
                seen_only: false,
                reaction: Some("😂".into()),
            }
        );

        let (t, c) = take_tags("<seen/>");
        assert_eq!((t.as_str(), c.seen_only), ("", true));

        let (t, c) = take_tags("<seen/> 지금 바빠");
        assert!(!c.seen_only, "글을 썼으면 답한 것");
        assert_eq!(t, "지금 바빠");

        let (_, c) = take_tags("<react>❤️</react>");
        assert_eq!((c.seen_only, c.reaction.as_deref()), (false, Some("❤️")));

        let (t, c) = take_tags("<SEEN>");
        assert_eq!((t.as_str(), c.seen_only), ("", true), "대소문자·단독 <seen>도 읽씹으로 인식");

        let (t, c) = take_tags("<React>👍</React>");
        assert_eq!((t.as_str(), c.reaction.as_deref()), ("", Some("👍")));

        let (t, c) = take_tags("평범한 답");
        assert_eq!((t.as_str(), c), ("평범한 답", Choice::default()));
    }

    fn life(slots: Vec<ScheduleSlot>, wm: u32, talkativeness: i64) -> PhoneLife {
        PhoneLife {
            owner_kind: "persona".into(),
            owner_id: "p".into(),
            contact_kind: "character".into(),
            contact_id: "c".into(),
            status: schedule::status_at(&slots, wm),
            slots,
            talkativeness,
            week_minute: wm,
        }
    }

    #[test]
    fn read_comes_before_delivery() {
        let slot = |s: &str, e: &str, busy: u8, sleep: bool| ScheduleSlot {
            days: vec![0, 1, 2, 3, 4, 5, 6],
            start: s.into(),
            end: e.into(),
            activity: "x".into(),
            busy,
            sleep,
        };
        let busy = life(vec![slot("09:00", "18:00", 90, false)], schedule::week_minute(1, 10 * 60), 50);
        let (deliver, read) = delays(&busy);
        assert!(deliver >= 600 && deliver <= 900 && read == deliver / 3, "바쁨(90)은 10~15분: {deliver}");
        let free = life(vec![], schedule::week_minute(1, 10 * 60), 50);
        let (d_idle, _) = delays_with_momentum(&free, None);
        let (d_active, r_active) = delays_with_momentum(&free, Some(30));
        assert!(
            d_active < d_idle && (5..=30).contains(&d_active) && r_active <= d_active,
            "방금 답한 대화는 빠르게: {d_active} < {d_idle}"
        );
        let asleep = life(vec![slot("23:00", "07:00", 0, true)], schedule::week_minute(1, 3 * 60), 50);
        let (deliver, read) = delays(&asleep);
        assert_eq!(read, 4 * 3600, "깨는 시각에 읽음");
        assert!(deliver >= read);
        assert!(rule(&busy, "세라", "민").contains("busy 90/100"));
        assert!(rule(&asleep, "세라", "민").contains("asleep"));
        let first = proactive_rule(&busy, "세라", "민", false);
        assert!(
            proactive_rule(&busy, "세라", "민", true).contains("not been answered yet"),
            "답 안 한 내 말이 있으면 그것도 보게"
        );
        assert!(
            first.contains("texts 민 first") && !first.contains("Willingness"),
            "선톡 규칙은 답장 규칙과 다름"
        );
    }
}
