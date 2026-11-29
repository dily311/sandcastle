//! 폰 대화의 "생활감" (5-A-5, ADR-036): 일과·호감도로 정한 지금 상태를 AI에게 주고, AI가 고른 읽음·읽씹·반응·호감 변화를 처리한다.
//!
//! - 켜지는 조건: 코어 플러그인 `proactive`가 켜져 있고, 폰 대화이고, 상대가 일과가 있는 캐릭터
//! - AI 태그 (본문에서 뗌, 사용자는 보지 않음): `<seen/>` 읽기만(글 없음), `<react>😂</react>` 내 마지막 말에 이모지,
//!   `<affection>+1</affection>` 호감 변화(±3까지)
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
    pub affection: i64,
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
        schedule::will(self.status.busy, self.status.sleep, self.affection.clamp(0, 100) as u8)
    }
}

/// 이 대화에 생활감을 쓰는가. (주인 종류, id) · (상대 종류, id)는 phone_sides의 두 쪽.
/// `enabled`: 답장 반응 옵션(또는 선톡 차례). `slots`: 스케줄 기능이 켜져 있을 때의 일과(없으면 늘 한가함 — ADR-038 ②)
/// `ahead_minutes`: 미리 쓰는 선톡이면 보일 때까지 남은 분 (그 시각의 일과로)
pub async fn load(
    enabled: bool,
    db: &DbPool,
    phone_mode: bool,
    owner: (&str, &str),
    contact: (&str, &str),
    slots: Vec<ScheduleSlot>,
    ahead_minutes: u32,
) -> Option<PhoneLife> {
    if !enabled || !phone_mode || contact.0 != "character" {
        return None;
    }
    let affection: i64 = sqlx::query_scalar("SELECT affection FROM phone_links WHERE owner_kind = ? AND owner_id = ? AND contact_kind = ? AND contact_id = ?")
        .bind(owner.0)
        .bind(owner.1)
        .bind(contact.0)
        .bind(contact.1)
        .fetch_optional(db)
        .await
        .ok()
        .flatten()
        .unwrap_or(50);
    let wm = (schedule::now_week_minute() + ahead_minutes) % (7 * 24 * 60);
    Some(PhoneLife {
        owner_kind: owner.0.into(),
        owner_id: owner.1.into(),
        contact_kind: contact.0.into(),
        contact_id: contact.1.into(),
        status: schedule::status_at(&slots, wm),
        slots,
        affection,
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
        "[Phone status] Right now {char_name} is: {doing} ({busy}). Affection toward {user_name}: {aff}/100. Willingness to reply now: {will}/100.\n\
Act consistently with this, like a real person on their phone: when busy or willingness is low, reply briefly, react, or only read; when free and willingness is high, reply naturally.\n\
Optional tags at the end of your reply (the user never sees them):\n\
- <seen/> — {char_name} reads the message but does not reply now. Write nothing else when you use it.\n\
- <react>emoji</react> — one emoji reaction to {user_name}'s last message (alone or with a reply).\n\
- <affection>+1</affection> — only when this exchange really changes how {char_name} feels about {user_name}; between -3 and +3. Usually do not use it.",
        aff = life.affection.clamp(0, 100),
    )
}

/// 선톡 규칙 (5-A-7): 캐릭터가 지금 상태에서 먼저 보내는 짧은 메시지
pub fn proactive_rule(life: &PhoneLife, char_name: &str, user_name: &str) -> String {
    let st = &life.status;
    let doing = if st.activity.is_empty() {
        "free time".to_string()
    } else {
        st.activity.clone()
    };
    format!(
        "[Phone status] Right now {char_name} is: {doing} (busy {busy}/100). Affection toward {user_name}: {aff}/100.
{user_name} has not sent anything new. {char_name} picks up the phone and texts {user_name} first, on their own initiative, like a real person would at this moment: short and casual, about what they are doing, something they remembered from earlier, or just to say hi. Do not answer an old message as if it were new, and do not use <seen/> or <react>.",
        busy = st.busy,
        aff = life.affection.clamp(0, 100),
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
    pub affection: Option<i64>,
}

fn take_between(text: &str, open: &str, close: &str) -> (String, Option<String>) {
    let Some(a) = text.find(open) else { return (text.to_string(), None) };
    let Some(b_rel) = text[a + open.len()..].find(close) else {
        return (text.to_string(), None);
    };
    let inner = text[a + open.len()..a + open.len() + b_rel].trim().to_string();
    let mut rest = String::with_capacity(text.len());
    rest.push_str(&text[..a]);
    rest.push_str(&text[a + open.len() + b_rel + close.len()..]);
    (rest, Some(inner))
}

/// 응답에서 태그를 떼고 고른 것을 돌려준다. 읽씹은 남은 글이 없을 때만 (글을 썼으면 답한 것)
pub fn take_tags(text: &str) -> (String, Choice) {
    let mut t = text.to_string();
    let mut seen = false;
    for tag in ["<seen/>", "<seen />", "<seen></seen>"] {
        if t.contains(tag) {
            seen = true;
            t = t.replace(tag, "");
        }
    }
    let mut reaction = None;
    while let (rest, Some(inner)) = take_between(&t, "<react>", "</react>") {
        t = rest;
        if reaction.is_none() && !inner.is_empty() && !inner.contains('<') {
            reaction = Some(inner.chars().take(8).collect());
        }
    }
    let mut affection = None;
    while let (rest, Some(inner)) = take_between(&t, "<affection>", "</affection>") {
        t = rest;
        if affection.is_none() {
            affection = inner
                .trim_start_matches('+')
                .trim()
                .parse::<i64>()
                .ok()
                .map(|d| d.clamp(-3, 3))
                .filter(|d| *d != 0);
        }
    }
    let t = t.trim().to_string();
    let seen_only = seen && t.is_empty();
    (
        t,
        Choice {
            seen_only,
            reaction,
            affection,
        },
    )
}

/// (보일 때까지 초, 읽을 때까지 초). 읽음은 지연의 1/3, 자는 중이면 깨는 시각에
pub fn delays(life: &PhoneLife) -> (u64, u64) {
    let deliver = schedule::reply_delay_at(&life.slots, life.week_minute, life.affection.clamp(0, 100) as u8);
    let read = if life.status.sleep {
        schedule::minutes_until_awake(&life.slots, life.week_minute) as u64 * 60
    } else {
        deliver / 3
    };
    (deliver, read.min(deliver))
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
        let (t, c) = take_tags("좋아! <react>😂</react> 이따 봐<affection>+2</affection>");
        assert_eq!(t, "좋아!  이따 봐");
        assert_eq!(
            c,
            Choice {
                seen_only: false,
                reaction: Some("😂".into()),
                affection: Some(2)
            }
        );

        let (t, c) = take_tags("<seen/>");
        assert_eq!((t.as_str(), c.seen_only), ("", true));

        let (t, c) = take_tags("<seen/> 지금 바빠");
        assert!(!c.seen_only, "글을 썼으면 답한 것");
        assert_eq!(t, "지금 바빠");

        let (_, c) = take_tags("<react>❤️</react>");
        assert_eq!((c.seen_only, c.reaction.as_deref()), (false, Some("❤️")));

        let (_, c) = take_tags("음 <affection>+9</affection>");
        assert_eq!(c.affection, Some(3), "±3까지");
        let (_, c) = take_tags("음 <affection>0</affection>");
        assert_eq!(c.affection, None);
        let (t, c) = take_tags("평범한 답");
        assert_eq!((t.as_str(), c), ("평범한 답", Choice::default()));
    }

    fn life(slots: Vec<ScheduleSlot>, wm: u32, affection: i64) -> PhoneLife {
        PhoneLife {
            owner_kind: "persona".into(),
            owner_id: "p".into(),
            contact_kind: "character".into(),
            contact_id: "c".into(),
            status: schedule::status_at(&slots, wm),
            slots,
            affection,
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
        assert!(deliver > 3600 && read == deliver / 3);
        let asleep = life(vec![slot("23:00", "07:00", 0, true)], schedule::week_minute(1, 3 * 60), 50);
        let (deliver, read) = delays(&asleep);
        assert_eq!(read, 4 * 3600, "깨는 시각에 읽음");
        assert!(deliver >= read);
        assert!(rule(&busy, "세라", "민").contains("busy 90/100"));
        assert!(rule(&asleep, "세라", "민").contains("asleep"));
        let first = proactive_rule(&busy, "세라", "민");
        assert!(
            first.contains("texts 민 first") && !first.contains("Willingness"),
            "선톡 규칙은 답장 규칙과 다름"
        );
    }
}
