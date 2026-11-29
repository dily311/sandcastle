//! 대화 중 AI가 일과를 고침 (5-J-5, ADR-038 ⑤). 스케줄 기능 + 옵션 "대화 중 AI가 일과를 고침"이 켜져 있고 상대 캐릭터에 일과가 있을 때만.
//!
//! - 기본: 오늘 잠깐 바꾸기 `<schedule-now until="HH:MM" busy="N">하는 일</schedule-now>` — 지금부터 그 시각(폰 시계)까지 지금 상태를 덮는다
//! - 캐릭터의 생활이 바뀌었다고 AI가 판단하면: `<schedule-week>[칸…]</schedule-week>` — 주간 일과를 바꾸고 이전 일과를 남긴다(되돌리기)
//! - 태그는 저장 글에서 뗀다
use super::schedule::{self, ScheduleOverride, ScheduleSlot, ScheduleStatus};

const DAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// AI에게 줄 규칙: 지금 상태, 한 주 일과(짧게), 태그 쓰는 법
pub fn rule(char_name: &str, slots: &[ScheduleSlot], status: &ScheduleStatus) -> String {
    let week: Vec<String> = slots
        .iter()
        .map(|s| {
            let days: Vec<&str> = s.days.iter().filter_map(|d| DAY_NAMES.get(*d as usize).copied()).collect();
            let what = if s.sleep {
                "sleep".to_string()
            } else {
                format!("{} (busy {})", s.activity, s.busy)
            };
            format!("{} {}-{} {what}", days.join(","), s.start, s.end)
        })
        .collect();
    let doing = if status.activity.is_empty() {
        if status.sleep {
            "sleeping".into()
        } else {
            "free time".into()
        }
    } else {
        status.activity.clone()
    };
    format!(
        "[Schedule] {char_name}'s weekly routine: {week}. Right now: {doing} (busy {busy}/100).\n\
If this conversation changes what {char_name} does today (they make plans, cancel something, get sick, go out), add at the very end: \
<schedule-now until=\"HH:MM\" busy=\"0-100\">what {char_name} is doing</schedule-now> (until = when it ends, phone clock; busy 0 with sleeping).\n\
Only if {char_name}'s life itself changes for the long term (new job, moving, a new school term), add instead \
<schedule-week>[{{\"days\":[0-6],\"start\":\"HH:MM\",\"end\":\"HH:MM\",\"activity\":\"…\",\"busy\":0-100,\"sleep\":false}}, …]</schedule-week> with the whole new weekly routine.\n\
Usually use neither. The user never sees these tags.",
        week = week.join("; "),
        busy = status.busy,
    )
}

/// AI가 고른 일과 바꾸기
#[derive(Debug, Default, PartialEq)]
pub struct Edits {
    /// 오늘 잠깐: (하는 일, 바쁨, 끝 "HH:MM")
    pub now: Option<(String, u8, String)>,
    /// 주간 일과 전체
    pub week: Option<Vec<ScheduleSlot>>,
}

fn attr(open_tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let a = open_tag.find(&key)? + key.len();
    let b = open_tag[a..].find('"')?;
    Some(open_tag[a..a + b].trim().to_string())
}

/// 응답에서 일과 태그를 떼고 고른 것을 돌려준다
pub fn take_tags(text: &str) -> (String, Edits) {
    let mut t = text.to_string();
    let mut edits = Edits::default();
    // <schedule-now ...>…</schedule-now>
    while let Some(a) = t.find("<schedule-now") {
        let Some(gt) = t[a..].find('>').map(|i| a + i) else { break };
        let Some(close) = t[gt..].find("</schedule-now>").map(|i| gt + i) else {
            break;
        };
        let open_tag = t[a..gt].to_string();
        let inner = t[gt + 1..close].trim().to_string();
        t.replace_range(a..close + "</schedule-now>".len(), "");
        if edits.now.is_none() {
            let until = attr(&open_tag, "until").filter(|u| schedule::minutes_of(u).is_some());
            let busy = attr(&open_tag, "busy")
                .and_then(|b| b.parse::<f64>().ok())
                .map(|b| b.round().clamp(0.0, 100.0) as u8);
            if let (Some(until), false) = (until, inner.is_empty()) {
                edits.now = Some((inner.chars().take(80).collect(), busy.unwrap_or(50), until));
            }
        }
    }
    while let Some(a) = t.find("<schedule-week>") {
        let Some(close) = t[a..].find("</schedule-week>").map(|i| a + i) else { break };
        let inner = t[a + "<schedule-week>".len()..close].to_string();
        t.replace_range(a..close + "</schedule-week>".len(), "");
        if edits.week.is_none() {
            edits.week = super::schedule_gen::parse_week(&inner).ok();
        }
    }
    (t.trim().to_string(), edits)
}

/// 오늘 잠깐 바꾸기를 저장할 모양으로: 지금(폰 시계 주 안의 분)부터 끝 시각까지 (끝이 지났으면 다음 날 그 시각)
pub fn override_of(activity: &str, busy: u8, until: &str, wm: u32, now_ms: i64) -> Option<ScheduleOverride> {
    let end = schedule::minutes_of(until)?;
    let day_start = wm - wm % (24 * 60);
    let mut until_wm = day_start + end;
    if until_wm <= wm {
        until_wm += 24 * 60;
    }
    Some(ScheduleOverride {
        activity: activity.to_string(),
        busy: if busy == 0 { 0 } else { busy.min(100) },
        sleep: busy == 0,
        from: wm,
        until: until_wm % (7 * 24 * 60),
        set_at: now_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_now_and_week_tags() {
        let (t, e) = take_tags("좋아, 7시에 봐! <schedule-now until=\"21:30\" busy=\"40\">민이랑 저녁</schedule-now>");
        assert_eq!(t, "좋아, 7시에 봐!");
        assert_eq!(e.now, Some(("민이랑 저녁".into(), 40, "21:30".into())));
        assert!(e.week.is_none());

        let (t, e) = take_tags(
            "이제 회사 다녀 <schedule-week>[{\"days\":[1,2,3,4,5],\"start\":\"09:00\",\"end\":\"18:00\",\"activity\":\"회사\",\"busy\":85}]</schedule-week>",
        );
        assert_eq!(t, "이제 회사 다녀");
        assert_eq!(e.week.as_ref().map(|w| w.len()), Some(1));

        let (_, e) = take_tags("<schedule-now until=\"25:00\" busy=\"40\">틀림</schedule-now>");
        assert_eq!(e.now, None, "시각이 틀리면 쓰지 않음");
        let (t, e) = take_tags("평범한 답");
        assert_eq!((t.as_str(), e), ("평범한 답", Edits::default()));
    }

    #[test]
    fn override_runs_until_the_time_and_wraps() {
        let mon_20 = schedule::week_minute(1, 20 * 60);
        let o = override_of("저녁", 40, "21:30", mon_20, 1000).unwrap();
        assert_eq!((o.from, o.until), (mon_20, schedule::week_minute(1, 21 * 60 + 30)));
        // 끝이 이미 지났으면 다음 날 그 시각
        let o = override_of("밤샘", 70, "02:00", mon_20, 1000).unwrap();
        assert_eq!(o.until, schedule::week_minute(2, 2 * 60));
        // 토요일 밤 → 일요일 새벽 (주가 넘어감)
        let sat_23 = schedule::week_minute(6, 23 * 60);
        assert_eq!(override_of("파티", 30, "03:00", sat_23, 0).unwrap().until, schedule::week_minute(0, 3 * 60));
        assert!(override_of("x", 0, "07:00", mon_20, 0).unwrap().sleep, "바쁨 0은 자는 중");
    }
}
