//! 폰 캐릭터의 하루 일과와 대화 의지 (5-A-2, ADR-036). 순수 계산만 — DB·시계는 부르는 쪽이 준다.
//!
//! - 칸: 요일들(0 = 일요일 … 6 = 토요일) · 시작–끝(HH:MM, 끝이 시작보다 이르면 다음 날로 넘어감) · 하는 일 · 바쁨 0~100 · 자는 중
//! - 칸이 없는 시간은 "한가함"(바쁨 20)
//! - 색: 자는 중(바쁨 0 포함) 회색, 80 이상 빨강, 50~79 주황, 그 밖 초록
//! - 대화 의지 W = (1 − B/100)^1.5 × (0.3 + 0.7·A/100), 자는 중이면 0
//! - 답장 지연 = 20초 × 540^(1 − W), 자는 중이면 깨는 시각까지
//! - 선톡 기대 횟수(시간당) λ = 0.5 × (1 − B/50) × (A/100)² — 초록이고 깨어 있고 호감 30 이상일 때만
use serde::{Deserialize, Serialize};

pub const FREE_BUSY: u8 = 20;
const DAY: u32 = 24 * 60;
const WEEK: u32 = 7 * DAY;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSlot {
    /// 0 = 일요일 … 6 = 토요일
    pub days: Vec<u8>,
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub activity: String,
    #[serde(default)]
    pub busy: u8,
    #[serde(default)]
    pub sleep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Band {
    Busy,
    Medium,
    Free,
    Sleep,
}

/// 지금 상태
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleStatus {
    /// 하는 일 (칸이 없으면 빈 글 — 화면이 "한가함"으로)
    pub activity: String,
    pub busy: u8,
    pub sleep: bool,
    pub band: Band,
}

/// "HH:MM" → 하루 안의 분 (24:00까지)
pub fn minutes_of(hhmm: &str) -> Option<u32> {
    minutes(hhmm)
}

/// AI가 오늘 잠깐 바꾼 상태 (5-J-5, ADR-038 ⑤): 폰 시계 주 안의 분 [from, until), 하루가 지나면 쓰지 않음
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleOverride {
    pub activity: String,
    pub busy: u8,
    pub sleep: bool,
    pub from: u32,
    pub until: u32,
    /// 바꾼 실제 시각 (ms)
    pub set_at: i64,
}

impl ScheduleOverride {
    pub fn covers(&self, wm: u32, now_ms: i64) -> bool {
        if now_ms - self.set_at > 24 * 3600 * 1000 {
            return false;
        }
        if self.from <= self.until {
            wm >= self.from && wm < self.until
        } else {
            wm >= self.from || wm < self.until
        }
    }
}

/// 캐릭터의 일과와 오늘 잠깐 바꾼 것 (스케줄 기능이 꺼져 있으면 빈 것 = 늘 한가함)
#[derive(Debug, Clone, Default)]
pub struct CharSchedule {
    pub slots: Vec<ScheduleSlot>,
    pub over: Option<ScheduleOverride>,
}

impl CharSchedule {
    pub fn status(&self, wm: u32, now_ms: i64) -> ScheduleStatus {
        status_with(&self.slots, self.over.as_ref(), wm, now_ms)
    }
}

/// 오늘 잠깐 바꾼 것이 그 시각을 덮으면 그것, 아니면 일과
pub fn status_with(slots: &[ScheduleSlot], over: Option<&ScheduleOverride>, wm: u32, now_ms: i64) -> ScheduleStatus {
    match over.filter(|o| o.covers(wm, now_ms)) {
        Some(o) => ScheduleStatus {
            activity: o.activity.clone(),
            busy: if o.sleep { 0 } else { o.busy.min(100) },
            sleep: o.sleep,
            band: band(o.busy, o.sleep),
        },
        None => status_at(slots, wm),
    }
}

fn minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 24 && m < 60 && h * 60 + m <= DAY).then_some(h * 60 + m)
}

/// 폰 시계("YYYY-MM-DD", "HH:MM") → 한 주 안의 분. 읽을 수 없으면 None
pub fn week_minute_of(date: &str, time: &str) -> Option<u32> {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let m = minutes(time)?;
    Some(week_minute(d.weekday().num_days_from_sunday() as u8, m))
}

/// 지금 폰 시계로 한 주 안의 분 (ADR-036 ④: 폰 시계 기준)
pub fn now_week_minute() -> u32 {
    let (date, time, _) = crate::service::prompt::prompt_manager::current_phone_clock();
    week_minute_of(&date, &time).unwrap_or_else(|| {
        use chrono::{Datelike, Timelike};
        let n = chrono::Local::now();
        week_minute(n.weekday().num_days_from_sunday() as u8, n.hour() * 60 + n.minute())
    })
}

/// 한 주 안의 분 (일요일 0:00 = 0)
pub fn week_minute(weekday: u8, minute_of_day: u32) -> u32 {
    (weekday as u32 % 7) * DAY + minute_of_day.min(DAY - 1)
}

/// 칸이 덮는 한 주 안의 구간들 [시작, 끝)
fn spans(slot: &ScheduleSlot) -> Vec<(u32, u32)> {
    let (Some(s), Some(e)) = (minutes(&slot.start), minutes(&slot.end)) else {
        return vec![];
    };
    let len = if e > s { e - s } else { DAY - s + e }; // 끝이 이르면 다음 날로
    if len == 0 {
        return vec![];
    }
    slot.days
        .iter()
        .filter(|d| **d < 7)
        .map(|d| (*d as u32 * DAY + s, *d as u32 * DAY + s + len))
        .collect()
}

fn covers(span: (u32, u32), wm: u32) -> bool {
    // 토요일 밤에서 일요일로 넘어가는 칸은 한 주를 돌아온다
    (wm >= span.0 && wm < span.1) || (span.1 > WEEK && wm + WEEK < span.1 && wm + WEEK >= span.0)
}

/// 이 시각의 칸 (여럿이면 나중에 적은 것)
pub fn slot_at(slots: &[ScheduleSlot], wm: u32) -> Option<&ScheduleSlot> {
    slots.iter().rev().find(|s| spans(s).into_iter().any(|sp| covers(sp, wm)))
}

pub fn is_sleep(slot: &ScheduleSlot) -> bool {
    slot.sleep || slot.busy == 0
}

pub fn band(busy: u8, sleep: bool) -> Band {
    if sleep || busy == 0 {
        Band::Sleep
    } else if busy >= 80 {
        Band::Busy
    } else if busy >= 50 {
        Band::Medium
    } else {
        Band::Free
    }
}

pub fn status_at(slots: &[ScheduleSlot], wm: u32) -> ScheduleStatus {
    match slot_at(slots, wm) {
        Some(s) => {
            let sleep = is_sleep(s);
            ScheduleStatus {
                activity: s.activity.trim().to_string(),
                busy: if sleep { 0 } else { s.busy.min(100) },
                sleep,
                band: band(s.busy, sleep),
            }
        }
        None => ScheduleStatus {
            activity: String::new(),
            busy: FREE_BUSY,
            sleep: false,
            band: Band::Free,
        },
    }
}

/// 대화 의지 W (0~1)
pub fn will(busy: u8, sleep: bool, talkativeness: u8) -> f64 {
    if sleep {
        return 0.0;
    }
    let free = 1.0 - busy.min(100) as f64 / 100.0;
    free.powf(1.5) * (0.3 + 0.7 * talkativeness.min(100) as f64 / 100.0)
}

/// 답장 지연(초): 5초 × 180^(1 − W)
/// - W=1.0: 5초, 기본 한가함(B=20, T=50, W≈0.47): 약 1분 20초, 보통 바쁨(B=50): 약 4분 30초, 매우 바쁨(W=0): 15분
pub fn reply_delay_secs(w: f64) -> u64 {
    (5.0 * 180f64.powf(1.0 - w.clamp(0.0, 1.0))).round() as u64
}

/// 자는 중이면 깨는 시각까지 몇 분 (한 주 안에서 자지 않는 첫 분). 깨어 있으면 0
pub fn minutes_until_awake(slots: &[ScheduleSlot], wm: u32) -> u32 {
    for step in 0..WEEK {
        let at = (wm + step) % WEEK;
        if !slot_at(slots, at).is_some_and(is_sleep) {
            return step;
        }
    }
    0 // 한 주 내내 자는 중으로 적혀 있으면 기다리지 않음
}

/// 이 시각에 보낸 말에 답하기까지 걸리는 초
pub fn reply_delay_at(slots: &[ScheduleSlot], wm: u32, talkativeness: u8) -> u64 {
    let st = status_at(slots, wm);
    if st.sleep {
        // 깨는 시각 + 깨어서의 지연
        let wake = minutes_until_awake(slots, wm);
        let after = status_at(slots, (wm + wake) % WEEK);
        return wake as u64 * 60 + reply_delay_secs(will(after.busy, after.sleep, talkativeness));
    }
    reply_delay_secs(will(st.busy, st.sleep, talkativeness))
}

/// 선톡 기대 횟수 (시간당)
pub fn proactive_rate(busy: u8, sleep: bool, talkativeness: u8) -> f64 {
    if sleep || busy >= 50 || talkativeness < 30 {
        return 0.0;
    }
    0.5 * (1.0 - busy as f64 / 50.0) * (talkativeness.min(100) as f64 / 100.0).powi(2)
}

/// `check_minutes`분 동안 한 번 이상 선톡할 확률 (포아송): 1 − e^(−λ·t)
pub fn proactive_chance(rate_per_hour: f64, check_minutes: u32) -> f64 {
    1.0 - (-rate_per_hour * check_minutes as f64 / 60.0).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(days: &[u8], start: &str, end: &str, activity: &str, busy: u8, sleep: bool) -> ScheduleSlot {
        ScheduleSlot {
            days: days.to_vec(),
            start: start.into(),
            end: end.into(),
            activity: activity.into(),
            busy,
            sleep,
        }
    }
    const WEEKDAYS: &[u8] = &[1, 2, 3, 4, 5];
    const ALL: &[u8] = &[0, 1, 2, 3, 4, 5, 6];

    fn sample() -> Vec<ScheduleSlot> {
        vec![
            slot(ALL, "23:00", "07:00", "잠", 0, true),
            slot(WEEKDAYS, "09:00", "18:00", "수업", 85, false),
            slot(WEEKDAYS, "12:00", "13:00", "점심", 40, false),
            slot(ALL, "19:00", "21:00", "아르바이트", 60, false),
        ]
    }

    #[test]
    fn finds_the_slot_including_overnight_and_later_wins() {
        let s = sample();
        assert_eq!(status_at(&s, week_minute(1, 10 * 60)).activity, "수업"); // 월 10:00
        assert_eq!(status_at(&s, week_minute(1, 12 * 60 + 30)).activity, "점심"); // 나중에 적은 칸이 이김
        assert_eq!(status_at(&s, week_minute(2, 3 * 60)).band, Band::Sleep); // 월 23시에 시작한 잠이 화 3시까지
        assert_eq!(status_at(&s, week_minute(0, 2 * 60)).band, Band::Sleep); // 토 23시 잠이 한 주를 돌아 일요일 새벽
        let free = status_at(&s, week_minute(6, 15 * 60)); // 토 15:00: 칸 없음
        assert_eq!((free.busy, free.band, free.activity.as_str()), (FREE_BUSY, Band::Free, ""));
    }

    #[test]
    fn phone_clock_to_week_minute() {
        // 2026-11-29는 일요일
        assert_eq!(week_minute_of("2026-11-29", "00:30"), Some(30));
        assert_eq!(week_minute_of("2026-11-30", "09:00"), Some(week_minute(1, 9 * 60)));
        assert_eq!(week_minute_of("이상한 날", "09:00"), None);
    }

    #[test]
    fn bands_follow_the_numbers() {
        assert_eq!(band(100, false), Band::Busy);
        assert_eq!(band(80, false), Band::Busy);
        assert_eq!(band(79, false), Band::Medium);
        assert_eq!(band(50, false), Band::Medium);
        assert_eq!(band(49, false), Band::Free);
        assert_eq!(band(1, false), Band::Free);
        assert_eq!(band(0, false), Band::Sleep, "0은 자는 중");
        assert_eq!(band(60, true), Band::Sleep);
    }

    #[test]
    fn will_and_delay() {
        assert_eq!(will(50, true, 100), 0.0);
        assert!((will(0, false, 100) - 1.0).abs() < 1e-9);
        assert!(will(20, false, 80) > will(20, false, 30), "호감이 높으면 의지가 큼");
        assert!(will(20, false, 30) > will(90, false, 100), "바쁨이 주로 정함");
        assert_eq!(reply_delay_secs(1.0), 5);
        assert!((55..85).contains(&reply_delay_secs(0.5)), "W 0.5 ≈ 67초");
        assert_eq!(reply_delay_secs(0.0), 900, "W 0 = 15분");
    }

    #[test]
    fn sleeping_waits_until_awake() {
        let s = sample();
        let at = week_minute(2, 3 * 60); // 화 3:00, 7:00에 깸
        assert_eq!(minutes_until_awake(&s, at), 4 * 60);
        let d = reply_delay_at(&s, at, 50);
        assert!((4 * 3600..5 * 3600).contains(&d), "깨는 시각 + 짧은 지연: {d}");
        assert_eq!(minutes_until_awake(&s, week_minute(2, 10 * 60)), 0);
        let all_sleep = vec![slot(ALL, "00:00", "24:00", "잠", 0, true)];
        assert_eq!(minutes_until_awake(&all_sleep, 0), 0, "늘 자면 기다리지 않음");
    }

    #[test]
    fn proactive_only_when_free_and_liked() {
        assert_eq!(proactive_rate(60, false, 100), 0.0, "주황 이상은 선톡 안 함");
        assert_eq!(proactive_rate(10, true, 100), 0.0, "자는 중");
        assert_eq!(proactive_rate(10, false, 29), 0.0, "호감 30 미만");
        assert!((proactive_rate(10, false, 90) - 0.324).abs() < 1e-3);
        assert!(proactive_rate(10, false, 90) > proactive_rate(40, false, 90));
        let p = proactive_chance(0.5, 15);
        assert!((p - (1.0 - (-0.125f64).exp())).abs() < 1e-9);
        assert_eq!(proactive_chance(0.0, 15), 0.0);
    }
}
