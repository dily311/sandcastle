//! 선톡 (5-A-7, ADR-036 ⑥·⑨): 캐릭터가 한가할 때 먼저 말을 건다.
//!
//! - "스케줄·선톡" 기능이 켜져 있는 동안만 15분마다 확인한다. 꺼지면 타이머가 없다 (`start`/`stop`).
//! - 연락처마다 선톡 스위치(기본 꺼짐)를 켠 페르소나 폰의 캐릭터 연락처만, 그 캐릭터와의 폰 대화가 이미 있을 때만.
//! - 확인 때마다 λ(시간당 기대 횟수)로 확률 판정. 같은 캐릭터 최소 2시간 간격, 하루 캐릭터당 3번·전체 10번,
//!   알림의 조용한 시간에는 보내지 않음, 보낸 선톡에 아직 답하지 않았으면 또 보내지 않음.
//! - 실행은 작업(`run_by = auto`, 기능 `proactive`, "선톡")으로, 다시 시도 없음, 예산 한도가 막는다.
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        LazyLock, Mutex,
    },
    time::Duration,
};

use rand::RngExt;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use super::schedule;
use crate::{
    db::phone::{self, Who},
    error::AppError,
    models::settings::AppSetting,
    state::AppState,
    sys::{plugins, settings::SettingsState},
};

pub const FEATURE: &str = plugins::id::PROACTIVE;
pub const CHECK_MINUTES: u32 = 15;
const MIN_GAP_MS: i64 = 2 * 3600 * 1000;
const PER_CHARACTER_DAILY: i64 = 3;
const TOTAL_DAILY: i64 = 10;
const MAX_CATCH_UP_MINUTES: u32 = 120;

static LOOP: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(Default::default);
/// 다음 확인 시각 (ms, 0 = 확인하지 않음)
static NEXT_CHECK: AtomicI64 = AtomicI64::new(0);
/// 다음 확인 한 번 건너뛰기 (5-A-8 "이번은 건너뛰기")
static SKIP_NEXT: AtomicBool = AtomicBool::new(false);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 기능이 켜져 있으면 확인 타이머를 시작한다 (이미 돌면 그대로)
pub fn start(app: &AppHandle) {
    if !plugins::is_enabled(app, FEATURE) {
        return;
    }
    let mut slot = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return;
    }
    let token = CancellationToken::new();
    *slot = Some(token.clone());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let wait = Duration::from_secs(CHECK_MINUTES as u64 * 60);
        loop {
            NEXT_CHECK.store(now_ms() + wait.as_millis() as i64, Ordering::Relaxed);
            tokio::select! {
                _ = token.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
            if SKIP_NEXT.swap(false, Ordering::Relaxed) {
                continue;
            }
            if let Err(e) = check(&app, CHECK_MINUTES).await {
                eprintln!("[proactive] 확인 실패: {e}");
            }
        }
    });
}

/// 기능을 끄면 타이머를 멈춘다
pub fn stop() {
    if let Some(t) = LOOP.lock().unwrap_or_else(|e| e.into_inner()).take() {
        t.cancel();
    }
    NEXT_CHECK.store(0, Ordering::Relaxed);
    SKIP_NEXT.store(false, Ordering::Relaxed);
}

/// 다음 확인 시각과 그 확인을 건너뛰는지 (타이머가 없으면 None)
pub fn next_check() -> Option<(i64, bool)> {
    let at = NEXT_CHECK.load(Ordering::Relaxed);
    (at > 0).then(|| (at, SKIP_NEXT.load(Ordering::Relaxed)))
}

/// 다음 확인 한 번을 건너뛴다 (다시 누르면 취소)
pub fn set_skip_next(skip: bool) {
    SKIP_NEXT.store(skip, Ordering::Relaxed);
}

/// 한 연락처의 판정 재료
#[derive(Debug, Clone)]
pub struct Candidate {
    /// λ: 시간당 기대 횟수
    pub rate: f64,
    pub last_at: Option<i64>,
    /// 오늘 이 캐릭터가 보낸 선톡 수
    pub today: i64,
    /// 대화의 마지막 메시지가 아직 답을 받지 못한 선톡
    pub unanswered: bool,
    /// 이번 판정이 맡는 시간(분): 평소 15분, 돌아올 때 따라잡기는 지난 시간(2시간까지)
    pub window: u32,
}

#[derive(Debug, PartialEq)]
pub enum Skip {
    Quiet,
    TotalCap,
    CharacterCap,
    TooSoon,
    Unanswered,
    NotFree,
    Dice,
}

/// 보낼까? `roll`은 0~1 난수 (시험에서는 고정)
pub fn decide(c: &Candidate, now: i64, total_today: i64, quiet: bool, roll: f64) -> Result<(), Skip> {
    if quiet {
        return Err(Skip::Quiet);
    }
    if total_today >= TOTAL_DAILY {
        return Err(Skip::TotalCap);
    }
    if c.today >= PER_CHARACTER_DAILY {
        return Err(Skip::CharacterCap);
    }
    if c.last_at.is_some_and(|t| now - t < MIN_GAP_MS) {
        return Err(Skip::TooSoon);
    }
    if c.unanswered {
        return Err(Skip::Unanswered);
    }
    if c.rate <= 0.0 {
        return Err(Skip::NotFree);
    }
    if roll >= schedule::proactive_chance(c.rate, c.window) {
        return Err(Skip::Dice);
    }
    Ok(())
}

fn quiet_now(app: &AppHandle) -> bool {
    use chrono::Timelike;
    let Some(cfg) = app
        .try_state::<SettingsState<AppSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.done_notify.quiet.clone()))
    else {
        return false;
    };
    let n = chrono::Local::now();
    crate::service::notify::in_quiet(&cfg, n.hour() * 60 + n.minute())
}

fn local_midnight_ms() -> i64 {
    let n = chrono::Local::now();
    n.date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
        .map(|d| d.timestamp_millis())
        .unwrap_or_else(|| n.timestamp_millis() - 86_400_000)
}

/// 따라잡기 창: 지난 확인 예정에서 지금까지 + 한 번 몫, 2시간까지
pub fn catch_up_window(next_at: i64, now: i64) -> u32 {
    let late = ((now - next_at).max(0) / 60_000) as u32;
    (late + CHECK_MINUTES).min(MAX_CATCH_UP_MINUTES)
}

/// 앱이 앞으로 돌아옴 (5-A-6-1): 확인 예정이 1분 넘게 지났으면(기기가 잠들었거나 앱이 멈춰 있었음) 지난 시간만큼 한 번 바로 확인하고 타이머를 다시 맞춘다
pub fn catch_up(app: &AppHandle) {
    let Some((next_at, skip)) = next_check() else { return };
    let now = now_ms();
    if now - next_at < 60_000 {
        return;
    }
    let window = catch_up_window(next_at, now);
    stop();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !skip {
            if let Err(e) = check(&app, window).await {
                eprintln!("[proactive] 따라잡기 확인 실패: {e}");
            }
        }
        start(&app);
    });
}

/// 확인 한 번: 후보마다 판정하고, 보낼 것은 작업으로 낸다. `window`는 이번 판정이 맡는 분
async fn check(app: &AppHandle, window: u32) -> Result<(), AppError> {
    if !plugins::is_enabled(app, FEATURE) {
        return Ok(());
    }
    if quiet_now(app) {
        return Ok(());
    }
    let db = &app.state::<AppState>().db;
    let mut counts: HashMap<String, i64> = phone::get_proactive_counts_since(db, local_midnight_ms()).await?.into_iter().collect();
    let mut total: i64 = counts.values().sum();
    let wm = schedule::now_week_minute();
    let now = now_ms();

    // 같은 순서로 늘 앞 연락처가 먼저 상한을 쓰지 않게 섞는다
    // (섞는 열쇠, 판정 난수, 연락처) — 난수 생성기는 await를 넘기지 않게 여기서 다 뽑는다
    let mut links: Vec<(f64, f64, phone::ProactiveLinkRow)> = {
        let rows = phone::get_all_proactive_links(db).await?;
        let mut rng = rand::rng();
        rows.into_iter().map(|l| (rng.random::<f64>(), rng.random::<f64>(), l)).collect()
    };
    links.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (_, roll, l) in links {
        let slots = phone::get_phone_schedules(db, &l.contact_id).await?;
        if slots.is_empty() {
            continue;
        }
        let st = schedule::status_at(&slots, wm);
        // 이 페르소나의 폰 대화 (대화의 페르소나가 비었으면 캐릭터 기본 → 앱 기본으로 정해진 것)
        let mut conv = None;
        for (id, persona, unanswered) in phone::get_phone_conversations_of(db, &l.contact_id).await? {
            let p = crate::db::conversation::resolve_conv_persona(db, persona.as_deref().unwrap_or(""), &l.contact_id).await;
            if p == l.owner_id {
                conv = Some((id, unanswered));
                break;
            }
        }
        let Some((conv_id, unanswered)) = conv else { continue };
        let c = Candidate {
            rate: schedule::proactive_rate(st.busy, st.sleep, l.affection.clamp(0, 100) as u8),
            last_at: l.last_proactive_at,
            today: counts.get(&l.contact_id).copied().unwrap_or(0),
            unanswered,
            window,
        };
        if decide(&c, now, total, false, roll).is_err() {
            continue;
        }
        // 사용자가 그 대화에서 응답을 받는 중이면 끼어들지 않는다
        if super::chat_task::active_task_of(app, &conv_id).await?.is_some() {
            continue;
        }
        let owner = Who {
            kind: "persona",
            id: &l.owner_id,
        };
        let contact = Who {
            kind: "character",
            id: &l.contact_id,
        };
        phone::set_last_proactive_at(db, owner, contact, now).await?;
        super::chat_task::submit_auto(app, &conv_id, super::chat_task::ChatJob::Proactive, FEATURE, "선톡").await?;
        total += 1;
        *counts.entry(l.contact_id.clone()).or_default() += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600 * 1000;

    fn cand() -> Candidate {
        Candidate {
            rate: schedule::proactive_rate(20, false, 80),
            last_at: None,
            today: 0,
            unanswered: false,
            window: CHECK_MINUTES,
        }
    }

    #[test]
    fn catch_up_covers_the_missed_time_up_to_two_hours() {
        let at = 100 * H;
        assert_eq!(catch_up_window(at, at + 60_000), CHECK_MINUTES + 1);
        assert_eq!(catch_up_window(at, at + H), 60 + CHECK_MINUTES);
        assert_eq!(catch_up_window(at, at + 10 * H), MAX_CATCH_UP_MINUTES, "오래 비워도 2시간 몫");
        // 창이 길수록 보낼 확률이 크고, 그래도 간격·상한은 그대로
        let c = cand();
        let long = Candidate {
            window: MAX_CATCH_UP_MINUTES,
            ..cand()
        };
        let roll = schedule::proactive_chance(c.rate, CHECK_MINUTES) + 0.01;
        assert_eq!(decide(&c, at, 0, false, roll), Err(Skip::Dice));
        assert_eq!(decide(&long, at, 0, false, roll), Ok(()));
        assert_eq!(decide(&Candidate { last_at: Some(at - H), ..long }, at, 0, false, 0.0), Err(Skip::TooSoon));
    }

    #[test]
    fn sends_only_when_every_guard_passes() {
        let now = 100 * H;
        let c = cand();
        let p = schedule::proactive_chance(c.rate, CHECK_MINUTES);
        assert!(p > 0.0 && p < 1.0);
        assert_eq!(decide(&c, now, 0, false, p / 2.0), Ok(()));
        assert_eq!(decide(&c, now, 0, false, p), Err(Skip::Dice), "확률 밖");
        assert_eq!(decide(&c, now, 0, true, 0.0), Err(Skip::Quiet), "조용한 시간");
        assert_eq!(decide(&c, now, TOTAL_DAILY, false, 0.0), Err(Skip::TotalCap), "하루 전체 상한");
        assert_eq!(
            decide(
                &Candidate {
                    today: PER_CHARACTER_DAILY,
                    ..cand()
                },
                now,
                0,
                false,
                0.0
            ),
            Err(Skip::CharacterCap)
        );
        assert_eq!(
            decide(
                &Candidate {
                    last_at: Some(now - H),
                    ..cand()
                },
                now,
                0,
                false,
                0.0
            ),
            Err(Skip::TooSoon),
            "2시간 안"
        );
        assert_eq!(
            decide(
                &Candidate {
                    last_at: Some(now - 2 * H),
                    ..cand()
                },
                now,
                0,
                false,
                0.0
            ),
            Ok(())
        );
        assert_eq!(
            decide(&Candidate { unanswered: true, ..cand() }, now, 0, false, 0.0),
            Err(Skip::Unanswered),
            "답 없는 선톡 뒤"
        );
    }

    #[test]
    fn busy_asleep_or_distant_never_sends() {
        let now = 100 * H;
        for (busy, sleep, aff) in [(50, false, 100), (90, false, 100), (0, true, 100), (10, false, 29)] {
            let c = Candidate {
                rate: schedule::proactive_rate(busy, sleep, aff),
                ..cand()
            };
            assert_eq!(decide(&c, now, 0, false, 0.0), Err(Skip::NotFree), "B={busy} sleep={sleep} A={aff}");
        }
    }

    #[test]
    fn skip_next_and_next_check() {
        stop();
        assert_eq!(next_check(), None, "타이머가 없으면 다음 확인도 없음");
        set_skip_next(true);
        assert!(SKIP_NEXT.load(Ordering::Relaxed));
        stop();
        assert!(!SKIP_NEXT.load(Ordering::Relaxed));
    }
}
