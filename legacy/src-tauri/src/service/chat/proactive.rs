//! 선톡 (5-A-7, ADR-036 ⑥·⑨): 캐릭터가 한가할 때 먼저 말을 건다.
//!
//! - 폰의 먼저 연락이 켜져 있는 동안만 10~20분 간격으로 확인한다. 꺼지면 타이머가 없다 (`start`/`stop`).
//! - 연락처마다 선톡 스위치(기본 꺼짐)를 켠 페르소나 폰의 캐릭터 연락처만, 그 캐릭터와의 폰 대화가 이미 있을 때만.
//!   대화방 폰(M52-1)은 폰 대화마다 스위치(`meta.phone.proactive`), 상대는 캐릭터·출연진(일과 열쇠 `cast:<id>`).
//! - 확인 때마다 λ(시간당 기대 횟수)로 확률 판정. 같은 캐릭터 최소 2시간 간격, 하루 캐릭터당 3번·전체 10번,
//!   알림의 조용한 시간에는 보내지 않음, 보낸 선톡에 아직 답하지 않았으면 또 보내지 않음.
//! - 실행은 작업(`run_by = auto`, 기능 `proactive`, "선톡")으로, 다시 시도 없음, 예산 한도가 막는다.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use rand::RngExt;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use super::schedule;
use crate::{
    db::phone::{self, Who},
    error::AppError,
    models::settings::AppSetting,
    state::AppState,
    sys::{plugins, settings::SettingsState},
};

/// 작업 기록의 기능 id (실행 기록 "선톡")
pub const FEATURE: &str = "proactive";

fn phone_opts(app: &AppHandle) -> Option<crate::models::settings::PhoneSetting> {
    app.try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.phone.clone()))
}

/// 선톡이 켜져 있는가: 폰 기능 + 폰 옵션 "선톡" (ADR-038 ②)
pub fn proactive_on(app: &AppHandle) -> bool {
    plugins::is_enabled(app, plugins::id::PHONE) && phone_opts(app).is_some_and(|p| p.proactive)
}

/// 스케줄 기능이 켜져 있으면 캐릭터의 일과와 오늘 잠깐 바꾼 것, 아니면 빈 일과(= 늘 한가함 B=20)
pub async fn schedule_of(app: &AppHandle, db: &crate::db::conn::DbPool, character_id: &str) -> schedule::CharSchedule {
    if !plugins::is_enabled(app, plugins::id::SCHEDULE) {
        return schedule::CharSchedule::default();
    }
    schedule::CharSchedule {
        slots: phone::get_phone_schedules(db, character_id).await.unwrap_or_default(),
        over: phone::get_phone_schedule_override(db, character_id).await.ok().flatten(),
    }
}
/// 대화방(`host`)에서 본 일과: 그 대화방 몫(M97-12)이 있으면 그것, 없으면 공통
pub async fn schedule_in(app: &AppHandle, db: &crate::db::conn::DbPool, key: &str, host: Option<&str>) -> schedule::CharSchedule {
    let key = phone::schedule_key_in(db, key, host).await.unwrap_or_else(|_| key.to_string());
    schedule_of(app, db, &key).await
}
pub const CHECK_MINUTES: u32 = 15;
const MIN_GAP_MS: i64 = 2 * 3600 * 1000;
const PER_CHARACTER_DAILY: i64 = 3;
const TOTAL_DAILY: i64 = 10;
const MAX_CATCH_UP_MINUTES: u32 = 120;

/// 선톡 스케줄러 명시적 상태 머신 (단일 Mutex로 모든 전이 원자성 보장):
/// - `Stopped`: 꺼짐
/// - `Running`: 무작위 간격의 타이머 동작 중 (`skip_next`는 여기서만 의미)
/// - `CatchingUp`: 포그라운드 복귀 후 밀린 시간 확인 중
/// - `Backgrounded`: 앱을 떠나 백그라운드 선톡 예약 중/완료 (돌아오면 `Running`으로 복귀)
#[derive(Debug)]
enum SchedulerState {
    Stopped,
    Running {
        token: CancellationToken,
        next_check_at: i64,
        interval: u32,
        skip_next: bool,
    },
    CatchingUp {
        token: CancellationToken,
    },
    Backgrounded {
        planning: bool,
    },
}

static SCHEDULER: LazyLock<Mutex<SchedulerState>> = LazyLock::new(|| Mutex::new(SchedulerState::Stopped));

fn sched() -> std::sync::MutexGuard<'static, SchedulerState> {
    SCHEDULER.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn next_interval() -> u32 {
    rand::rng().random_range(10..=20)
}

fn spawn_loop(app: AppHandle, token: CancellationToken) {
    tauri::async_runtime::spawn(async move {
        loop {
            let Some((at, _)) = next_check() else { break };
            let wait = Duration::from_millis((at - now_ms()).max(0) as u64);
            tokio::select! {
                _ = token.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
            let (window, skipped) = {
                let mut g = sched();
                let SchedulerState::Running {
                    next_check_at,
                    interval,
                    skip_next,
                    ..
                } = &mut *g
                else {
                    break;
                };
                if token.is_cancelled() {
                    break;
                }
                let elapsed = catch_up_window(*next_check_at, now_ms(), *interval);
                *interval = next_interval();
                *next_check_at = now_ms() + i64::from(*interval) * 60_000;
                (elapsed, std::mem::take(skip_next))
            };
            if !skipped {
                if let Err(e) = check(&app, window).await {
                    eprintln!("[proactive] 확인 실패: {e}");
                }
            }
        }
    });
}

/// 기능이 켜져 있으면 확인 타이머를 시작한다 (이미 돌면 그대로)
pub fn start(app: &AppHandle) {
    if !proactive_on(app) {
        return;
    }
    let token = {
        let mut g = sched();
        if matches!(*g, SchedulerState::Running { .. }) {
            return;
        }
        let token = CancellationToken::new();
        let interval = next_interval();
        let next_check_at = now_ms() + i64::from(interval) * 60_000;
        *g = SchedulerState::Running {
            token: token.clone(),
            next_check_at,
            interval,
            skip_next: false,
        };
        token
    };
    spawn_loop(app.clone(), token);
}

/// 기능을 끄면 타이머를 멈추고 모든 상태(건너뛰기·백그라운드 표시 포함)를 초기화한다
pub fn stop() {
    let mut g = sched();
    match std::mem::replace(&mut *g, SchedulerState::Stopped) {
        SchedulerState::Running { token, .. } | SchedulerState::CatchingUp { token } => token.cancel(),
        SchedulerState::Stopped | SchedulerState::Backgrounded { .. } => {}
    }
}

/// 다음 확인 시각과 그 확인을 건너뛰는지 (타이머가 돌고 있을 때만 Some)
pub fn next_check() -> Option<(i64, bool)> {
    match &*sched() {
        SchedulerState::Running { next_check_at, skip_next, .. } if *next_check_at > 0 => Some((*next_check_at, *skip_next)),
        _ => None,
    }
}

/// 다음 확인 한 번을 건너뛴다 (다시 누르면 취소). 타이머가 돌고 있을 때만 반영
pub fn set_skip_next(skip: bool) {
    let mut g = sched();
    if let SchedulerState::Running { skip_next, .. } = &mut *g {
        *skip_next = skip;
    }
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
    /// 이번 판정이 맡는 시간(분): 평소 10~20분, 돌아올 때 따라잡기는 지난 시간(2시간까지)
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

/// 미리 정하기 (5-A-6-2)의 연락처 하나
#[derive(Debug, Clone)]
pub struct PlanLink {
    pub slots: Vec<schedule::ScheduleSlot>,
    /// 오늘 잠깐 바꾼 것 (5-J-5)
    pub over: Option<schedule::ScheduleOverride>,
    /// 수다스러움
    pub talkativeness: i64,
    pub last_at: Option<i64>,
    pub today: i64,
    pub unanswered: bool,
}

/// 앱을 떠날 때 미리 정하는 범위: 30분 뒤부터 8시간까지, 15분 간격
const PLAN_FIRST_STEP: u32 = 2;
const PLAN_LAST_STEP: u32 = 32;
const WEEK: u32 = 7 * 24 * 60;

/// 앞으로의 15분 확인을 흉내 내 보낼 것 하나를 고른다: (연락처 순번, 보일 시각 ms). 많아야 하나 (떠날 때마다 한 번).
/// - `week_minute`: 지금 폰 시계의 주 안 분 (일과 판정), `local_minute`: 지금 기기 시각의 하루 안 분 (조용한 시간·자정)
/// - 조용한 시간에 닿으면 거기서 멈춘다. 기기 시각 자정을 넘으면 하루 수를 0부터
/// - `roll`: 확인마다 연락처마다 하나씩 부르는 0~1 난수 (시험에서는 고정)
pub fn plan_ahead(
    links: &[PlanLink],
    now: i64,
    week_minute: u32,
    local_minute: u32,
    quiet: &crate::models::settings::QuietHours,
    total_today: i64,
    roll: &mut impl FnMut() -> f64,
) -> Option<(usize, i64)> {
    let mut total = total_today;
    let mut today: Vec<i64> = links.iter().map(|l| l.today).collect();
    let mut crossed = false;
    for step in PLAN_FIRST_STEP..=PLAN_LAST_STEP {
        let ahead = step * CHECK_MINUTES;
        let local = local_minute + ahead;
        if local >= 24 * 60 && !crossed {
            crossed = true;
            total = 0;
            today.iter_mut().for_each(|t| *t = 0);
        }
        if crate::service::notify::in_quiet(quiet, local % (24 * 60)) {
            return None;
        }
        let at = now + ahead as i64 * 60_000;
        let wm = (week_minute + ahead) % WEEK;
        for (i, l) in links.iter().enumerate() {
            let st = schedule::status_with(&l.slots, l.over.as_ref(), wm, at);
            let c = Candidate {
                rate: schedule::proactive_rate(st.busy, st.sleep, l.talkativeness.clamp(0, 100) as u8),
                last_at: l.last_at,
                today: today[i],
                unanswered: l.unanswered,
                window: CHECK_MINUTES,
            };
            if decide(&c, at, total, false, roll()).is_ok() {
                return Some((i, at));
            }
        }
    }
    None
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
fn catch_up_window(next_at: i64, now: i64, interval: u32) -> u32 {
    let late = ((now - next_at).max(0) / 60_000) as u32;
    (late + interval).min(MAX_CATCH_UP_MINUTES)
}

/// 앱이 앞으로 돌아옴 (5-A-6-1): 확인 예정이 1분 넘게 지났으면(기기가 잠들었거나 앱이 멈춰 있었음) 지난 시간만큼 한 번 바로 확인하고 타이머를 다시 맞춘다
pub fn catch_up(app: &AppHandle) {
    let now = now_ms();
    let (window, skip, token) = {
        let mut g = sched();
        let SchedulerState::Running {
            token: old,
            next_check_at,
            interval,
            skip_next,
        } = &*g
        else {
            return;
        };
        if now - *next_check_at < 60_000 {
            return;
        }
        let window = catch_up_window(*next_check_at, now, *interval);
        let skip = *skip_next;
        old.cancel();
        let catch_token = CancellationToken::new();
        *g = SchedulerState::CatchingUp { token: catch_token.clone() };
        (window, skip, catch_token)
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !skip && !token.is_cancelled() {
            if let Err(e) = check(&app, window).await {
                eprintln!("[proactive] 따라잡기 확인 실패: {e}");
            }
        }
        // 따라잡기 도중 stop()/on_leave()로 취소되지 않았을 때만 타이머 재시작
        if !token.is_cancelled() {
            start(&app);
        }
    });
}

/// 이 연락처의 페르소나 폰 대화 (대화의 페르소나가 비었으면 캐릭터 기본 → 앱 기본으로 정해진 것): (대화 id, 답 없는 선톡이 마지막인가)
pub(crate) async fn conv_of(db: &crate::db::conn::DbPool, l: &phone::ProactiveLinkRow) -> Result<Option<(String, bool)>, AppError> {
    for (id, persona, unanswered) in phone::get_phone_conversations_of(db, &l.contact_id).await? {
        let p = crate::db::conversation::resolve_conv_persona(db, persona.as_deref().unwrap_or(""), &l.contact_id).await;
        if p == l.owner_id {
            return Ok(Some((id, unanswered)));
        }
    }
    Ok(None)
}

/// 선톡 후보 하나: 전역 폰의 페르소나 → 캐릭터 연락처, 또는 대화방 폰 대화 (M52-1)
struct Link {
    conv_id: String,
    unanswered: bool,
    /// 일과·하루 수 열쇠: 캐릭터 id 또는 `cast:<출연진 id>`
    key: String,
    quota_key: String,
    /// 일과를 읽을 대화방 (대화방 폰만, M97-12)
    host: Option<String>,
    talkativeness: i64,
    last_at: Option<i64>,
    mark: Mark,
}

/// 마지막 선톡 시각을 남기는 곳
enum Mark {
    /// 전역 폰: `phone_links`
    Global { owner_id: String, contact_id: String },
    /// 대화방 폰: 그 폰 대화의 `meta.phone.lastProactiveAt`
    Hosted,
}

/// 선톡을 켠 후보 모두. 전역 폰 연락처는 그 폰 대화가 이미 있을 때만
async fn links(db: &crate::db::conn::DbPool) -> Result<Vec<Link>, AppError> {
    let mut out = Vec::new();
    for l in phone::get_all_proactive_links(db).await? {
        let Some((conv_id, unanswered)) = conv_of(db, &l).await? else { continue };
        out.push(Link {
            conv_id,
            unanswered,
            key: l.contact_id.clone(),
            quota_key: l.contact_id.clone(),
            host: None,
            talkativeness: l.talkativeness,
            last_at: l.last_proactive_at,
            mark: Mark::Global {
                owner_id: l.owner_id,
                contact_id: l.contact_id,
            },
        });
    }
    for h in phone::get_hosted_proactive(db).await? {
        let key = if h.contact_kind == "cast" {
            format!("cast:{}", h.contact_id)
        } else {
            h.contact_id
        };
        out.push(Link {
            conv_id: h.conversation_id,
            unanswered: h.unanswered,
            quota_key: key.clone(),
            key,
            host: Some(h.host_conversation_id),
            talkativeness: h.talkativeness,
            last_at: h.last_proactive_at,
            mark: Mark::Hosted,
        });
    }
    // Route a caller once across global, hosted and forked contacts. Ambiguous legacy
    // choices stay paused until the user explicitly picks a destination.
    let origins: std::collections::HashMap<String, String> = sqlx::query_as::<_, (String, String)>(
        "SELECT id,json_extract(meta,'$.callerOrigin') FROM conversations WHERE mode='phone' AND json_valid(meta) AND json_type(meta,'$.callerOrigin')='text'",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let mut grouped = std::collections::BTreeMap::<String, Vec<Link>>::new();
    for mut l in out {
        let key = origins.get(&l.conv_id).unwrap_or(&l.key).clone();
        l.quota_key = key.clone();
        grouped.entry(key).or_default().push(l);
    }
    let mut selected = vec![];
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for (key, mut candidates) in grouped {
        let only = (candidates.len() == 1).then(|| candidates[0].conv_id.clone());
        sqlx::query("INSERT INTO proactive_routes(id,room) VALUES(?,?) ON CONFLICT(id) DO NOTHING")
            .bind(&key)
            .bind(only)
            .execute(&mut *tx)
            .await?;
        let room: Option<String> = sqlx::query_scalar("SELECT room FROM proactive_routes WHERE id=?")
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?;
        if let Some(i) = candidates.iter().position(|l| Some(&l.conv_id) == room.as_ref()) {
            selected.push(candidates.swap_remove(i));
        }
    }
    tx.commit().await?;
    Ok(selected)
}

/// 선톡을 보낸(보낼) 시각을 남긴다 — 실패해도 남겨 같은 상대에게 곧바로 다시 보내지 않는다
async fn mark_sent(db: &crate::db::conn::DbPool, l: &Link, at: i64) -> Result<(), AppError> {
    let row = sqlx::query("UPDATE proactive_routes SET expected_head=COALESCE((SELECT head FROM timeline_channels WHERE room=?),0) WHERE room=?")
        .bind(&l.conv_id)
        .bind(&l.conv_id)
        .execute(db)
        .await?;
    if row.rows_affected() != 1 {
        return Err(AppError::validation("먼저 연락할 방이 변경되었습니다", None));
    }
    match &l.mark {
        Mark::Global { owner_id, contact_id } => {
            let owner = Who { kind: "persona", id: owner_id };
            let contact = Who {
                kind: "character",
                id: contact_id,
            };
            phone::set_last_proactive_at(db, owner, contact, at).await?;
        }
        Mark::Hosted => {
            crate::db::chat_ui::patch_conversation_meta(db, &l.conv_id, &serde_json::json!({ "phone": { "lastProactiveAt": at } })).await?;
        }
    }
    Ok(())
}

/// "앱·창을 닫아도 선톡 받기" (5-A-6·9, 폰 옵션, 기본 꺼짐)
pub fn background_on(app: &AppHandle) -> bool {
    proactive_on(app) && phone_opts(app).is_some_and(|p| p.proactive_background)
}

/// 앱을 떠남 (Android onPause, 5-A-6-4). 백그라운드 스위치가 켜져 있으면 확인 타이머를 멈추고(닫힌 동안 아무것도 돌지 않음)
/// 앞으로 보낼 선톡 하나를 정해 지금 써 둔다. `skip_next`가 켜져 있었다면 이번 떠남 예약은 건너뛴다.
pub fn on_leave(app: &AppHandle) {
    if !background_on(app) {
        return;
    }
    let should_plan = {
        let mut g = sched();
        match std::mem::replace(&mut *g, SchedulerState::Backgrounded { planning: false }) {
            SchedulerState::Backgrounded { planning: true } => {
                // 이미 떠남 예약 중이면 중복 실행하지 않는다
                *g = SchedulerState::Backgrounded { planning: true };
                false
            }
            SchedulerState::Running { token, skip_next, .. } => {
                token.cancel();
                let plan = !skip_next;
                *g = SchedulerState::Backgrounded { planning: plan };
                plan
            }
            SchedulerState::CatchingUp { token } => {
                token.cancel();
                *g = SchedulerState::Backgrounded { planning: true };
                true
            }
            SchedulerState::Stopped | SchedulerState::Backgrounded { planning: false } => {
                *g = SchedulerState::Backgrounded { planning: true };
                true
            }
        }
    };
    if !should_plan {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = plan_on_leave(&app).await {
            eprintln!("[proactive] 떠날 때 선톡 정하기 실패: {e}");
        }
        let mut g = sched();
        if let SchedulerState::Backgrounded { planning } = &mut *g {
            *planning = false;
        }
    });
}

/// 앱이 앞으로 돌아옴: 떠날 때 멈춘 타이머면 다시 시작(미리 쓴 선톡이 빈 시간을 맡았음), 아니면 따라잡기
pub fn on_return(app: &AppHandle) {
    let was_backgrounded = {
        let mut g = sched();
        if matches!(*g, SchedulerState::Backgrounded { .. }) {
            *g = SchedulerState::Stopped;
            true
        } else {
            false
        }
    };
    if was_backgrounded {
        start(app);
    } else {
        catch_up(app);
    }
}

/// 무엇의 미리 쓴 선톡을 지울까 (5-A-6-5)
#[derive(Debug, Clone, Copy)]
pub enum Cancel<'a> {
    All,
    Conversation(&'a str),
    Character(&'a str),
}

/// 미리 쓴 선톡을 고른다 — 순수 (시험용): (메시지 id, 대화 id, 캐릭터 id, 보일 시각) 중 지울 메시지 id
pub fn pick_cancel(pending: &[(String, String, Option<String>, i64)], what: Cancel<'_>) -> Vec<String> {
    pending
        .iter()
        .filter(|(_, conv, ch, _)| match what {
            Cancel::All => true,
            Cancel::Conversation(c) => conv == c,
            Cancel::Character(c) => ch.as_deref() == Some(c),
        })
        .map(|(id, ..)| id.clone())
        .collect()
}

/// 아직 보이지 않은 미리 쓴 선톡과 그 예약 알림을 지운다 (5-A-6-5). 사용자가 보지 않은 앱의 글이라 확인 없이 지운다.
/// 그 대화에 보내기, 연락처·기능·백그라운드 스위치 끔, 건너뛰기, 대화 지우기에서 부른다. 지운 수
pub async fn cancel_pending(app: &AppHandle, what: Cancel<'_>) -> usize {
    let db = &app.state::<AppState>().db;
    let Ok(pending) = phone::get_all_pending_proactive(db, now_ms()).await else {
        return 0;
    };
    let ids = pick_cancel(&pending, what);
    for id in &ids {
        crate::service::notify::cancel_proactive(app, id);
        if let Err(e) = crate::db::conversation::delete_message(db, id).await {
            eprintln!("[proactive] 미리 쓴 선톡을 지우지 못함: {e}");
        }
    }
    ids.len()
}

async fn plan_on_leave(app: &AppHandle) -> Result<(), AppError> {
    let db = &app.state::<AppState>().db;
    let now = now_ms();
    // 떠날 때마다 많아야 하나: 아직 보이지 않은 선톡이 있으면 새로 쓰지 않는다
    if !phone::get_all_pending_proactive(db, now).await?.is_empty() {
        return Ok(());
    }
    let counts: HashMap<String, i64> = phone::get_proactive_counts_since(db, local_midnight_ms(), local_midnight_ms() + 86_400_000)
        .await?
        .into_iter()
        .collect();
    let total: i64 = counts.values().sum();
    let mut rows = Vec::new();
    for l in links(db).await? {
        if super::chat_task::active_task_of(app, &l.conv_id).await?.is_some() {
            continue;
        }
        let sc = schedule_in(app, db, &l.key, l.host.as_deref()).await;
        let plan = PlanLink {
            slots: sc.slots,
            over: sc.over,
            talkativeness: l.talkativeness,
            last_at: l.last_at,
            today: counts.get(&l.quota_key).copied().unwrap_or(0),
            unanswered: l.unanswered,
        };
        rows.push((l, plan));
    }
    let quiet = app
        .try_state::<SettingsState<AppSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.done_notify.quiet.clone()))
        .unwrap_or_default();
    let local_minute = {
        use chrono::Timelike;
        let n = chrono::Local::now();
        n.hour() * 60 + n.minute()
    };
    // 난수 생성기는 await를 넘기지 않게 이 안에서만
    let picked = {
        let mut rng = rand::rng();
        let mut keyed: Vec<(f64, usize)> = (0..rows.len()).map(|i| (rng.random::<f64>(), i)).collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order: Vec<usize> = keyed.into_iter().map(|(_, i)| i).collect();
        let plans: Vec<PlanLink> = order.iter().map(|&i| rows[i].1.clone()).collect();
        plan_ahead(&plans, now, schedule::now_week_minute(), local_minute, &quiet, total, &mut || {
            rng.random::<f64>()
        })
        .map(|(i, at)| (order[i], at))
    };
    let Some((i, deliver_at)) = picked else { return Ok(()) };
    let (l, _) = &rows[i];
    // 간격은 보일 시각부터 (그 전에 또 보내지 않게)
    mark_sent(db, l, deliver_at).await?;
    super::chat_task::submit_auto(
        app,
        &l.conv_id,
        super::chat_task::ChatJob::Proactive { deliver_at: Some(deliver_at) },
        FEATURE,
        "선톡",
    )
    .await?;
    Ok(())
}

const RING_MS: i64 = 30_000;

fn can_ring(meta: Option<&serde_json::Value>, roll: f64) -> bool {
    roll < 0.25
        && !meta.is_some_and(|v| {
            v.get("chatMuted").and_then(|m| m.as_bool()) == Some(true)
                || v.pointer("/phone/contact/kind").and_then(|m| m.as_str()) == Some("group")
                || v.get("pendingReply").is_some_and(|m| !m.is_null())
        })
}

/// 빈 사용자 발화는 아직 유효한 전화의 첫 인사에서만 허용한다.
pub(super) fn matches_invite(meta: Option<&serde_json::Value>, id: &str, created_at: i64, now: i64) -> bool {
    !id.is_empty()
        && now.saturating_sub(created_at) <= RING_MS + 10_000
        && meta.is_some_and(|m| {
            m.pointer("/info/callInvite").and_then(|v| v.as_bool()) == Some(true) && m.pointer("/info/voiceCallId").and_then(|v| v.as_str()) == Some(id)
        })
}

/// 수신 기록만 남긴다. 모델은 사용자가 받았을 때 호출한다.
async fn ring(app: &AppHandle, db: &crate::db::conn::DbPool, id: &str) -> Result<bool, AppError> {
    if !crate::service::notify::can_receive_call() {
        return Ok(false);
    }
    let conv = crate::db::conversation::get_conversation(db, id).await?;
    if !can_ring(conv.meta.as_ref(), rand::rng().random::<f64>()) {
        return Ok(false);
    }
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM proactive_routes WHERE room=? AND expected_head IS NOT NULL")
        .bind(id)
        .fetch_one(db)
        .await?;
    let call_id = uuid::Uuid::new_v4().to_string();
    let msg = crate::db::chat_ui::push_message(
        db,
        crate::models::conversation::MessageInput {
            conversation_id: id.to_string(),
            seq: 0,
            role: "assistant".into(),
            name: None,
            content: String::new(),
            character_id: None,
            meta: Some(serde_json::json!({
                "hidden": true,
                "info": {"voiceCall": true, "voiceCallId": call_id, "callInvite": true, "proactive": true, "routeRevision":revision}
            })),
        },
    )
    .await?;
    let _ = app.emit(
        "phone:incoming-call",
        serde_json::json!({
            "conversationId": id, "callId": call_id, "expiresAt": msg.created_at + RING_MS
        }),
    );
    let _ = app.emit(
        "chat:dialogue:done",
        crate::models::ai_service::DialogueDoneEvent {
            conversation_id: id.to_owned(),
            full_message: String::new(),
            images: vec![],
        },
    );
    Ok(true)
}

/// 확인 한 번: 후보마다 판정하고, 보낼 것은 작업으로 낸다. `window`는 이번 판정이 맡는 분
async fn check(app: &AppHandle, window: u32) -> Result<(), AppError> {
    if !proactive_on(app) {
        return Ok(());
    }
    if quiet_now(app) {
        return Ok(());
    }
    let db = &app.state::<AppState>().db;
    let mut counts: HashMap<String, i64> = phone::get_proactive_counts_since(db, local_midnight_ms(), local_midnight_ms() + 86_400_000)
        .await?
        .into_iter()
        .collect();
    let mut total: i64 = counts.values().sum();
    let wm = schedule::now_week_minute();
    let now = now_ms();

    // 같은 순서로 늘 앞 연락처가 먼저 상한을 쓰지 않게 섞는다
    // (섞는 열쇠, 판정 난수, 연락처) — 난수 생성기는 await를 넘기지 않게 여기서 다 뽑는다
    let mut cands: Vec<(f64, f64, Link)> = {
        let rows = links(db).await?;
        let mut rng = rand::rng();
        rows.into_iter().map(|l| (rng.random::<f64>(), rng.random::<f64>(), l)).collect()
    };
    cands.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut rang = false;
    for (_, roll, l) in cands {
        let st = schedule_in(app, db, &l.key, l.host.as_deref()).await.status(wm, now);
        let c = Candidate {
            rate: schedule::proactive_rate(st.busy, st.sleep, l.talkativeness.clamp(0, 100) as u8),
            last_at: l.last_at,
            today: counts.get(&l.quota_key).copied().unwrap_or(0),
            unanswered: l.unanswered,
            window,
        };
        if decide(&c, now, total, false, roll).is_err() {
            continue;
        }
        // 사용자가 그 대화에서 응답을 받는 중이면 끼어들지 않는다
        if super::chat_task::active_task_of(app, &l.conv_id).await?.is_some() {
            continue;
        }
        mark_sent(db, &l, now).await?;
        if !rang && ring(app, db, &l.conv_id).await? {
            rang = true;
        } else {
            super::chat_task::submit_auto(app, &l.conv_id, super::chat_task::ChatJob::Proactive { deliver_at: None }, FEATURE, "선톡").await?;
        }
        total += 1;
        *counts.entry(l.quota_key.clone()).or_default() += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600 * 1000;

    #[test]
    fn calls_only_replace_eligible_direct_texts() {
        assert!(can_ring(None, 0.249));
        assert!(!can_ring(None, 0.25));
        for meta in [
            serde_json::json!({"chatMuted":true}),
            serde_json::json!({"phone":{"contact":{"kind":"group"}}}),
            serde_json::json!({"pendingReply":{"at":1}}),
        ] {
            assert!(!can_ring(Some(&meta), 0.0));
        }
    }

    #[test]
    fn only_recent_matching_invites_can_trigger_a_greeting() {
        let invite = serde_json::json!({"info":{"voiceCallId":"a","callInvite":true}});
        let reply = serde_json::json!({"info":{"voiceCallId":"a","voiceCall":true}});
        assert!(matches_invite(Some(&invite), "a", 100, 200));
        assert!(!matches_invite(Some(&invite), "b", 100, 200));
        assert!(!matches_invite(Some(&invite), "a", 100, 50_000));
        assert!(!matches_invite(Some(&reply), "a", 100, 200));
        assert!(!matches_invite(None, "a", 100, 200));
    }

    fn cand() -> Candidate {
        Candidate {
            rate: schedule::proactive_rate(20, false, 80),
            last_at: None,
            today: 0,
            unanswered: false,
            window: CHECK_MINUTES,
        }
    }

    fn plan_slot(start: &str, end: &str, busy: u8, sleep: bool) -> schedule::ScheduleSlot {
        schedule::ScheduleSlot {
            days: vec![0, 1, 2, 3, 4, 5, 6],
            start: start.into(),
            end: end.into(),
            activity: "x".into(),
            busy,
            sleep,
        }
    }

    fn link(slots: Vec<schedule::ScheduleSlot>) -> PlanLink {
        PlanLink {
            slots,
            over: None,
            talkativeness: 80,
            last_at: None,
            today: 0,
            unanswered: false,
        }
    }

    #[test]
    fn plans_one_message_at_the_first_free_check() {
        use crate::models::settings::QuietHours;
        let off = QuietHours {
            enabled: false,
            start: "23:00".into(),
            end: "07:00".into(),
        };
        let now = 100 * H;
        // 월요일 10:00 (폰 시계·기기 시각 같음), 12:00까지 바쁨 → 첫 확인은 12:00
        let wm = schedule::week_minute(1, 10 * 60);
        let busy_then_free = link(vec![plan_slot("09:00", "12:00", 90, false)]);
        let mut always = || 0.0;
        assert_eq!(
            plan_ahead(std::slice::from_ref(&busy_then_free), now, wm, 600, &off, 0, &mut always),
            Some((0, now + 2 * H))
        );
        // 처음부터 한가하면 30분 뒤
        assert_eq!(plan_ahead(&[link(vec![])], now, wm, 600, &off, 0, &mut always), Some((0, now + H / 2)));
        // 확률이 늘 밖이면 없음
        let mut never = || 1.0;
        assert_eq!(plan_ahead(&[link(vec![])], now, wm, 600, &off, 0, &mut never), None);
        // 8시간 내내 바쁘거나 자면 없음
        let busy = link(vec![plan_slot("00:00", "23:59", 90, false)]);
        let asleep = link(vec![plan_slot("00:00", "23:59", 0, true)]);
        assert_eq!(plan_ahead(&[busy, asleep], now, wm, 600, &off, 0, &mut always), None);
        // 상한·답 없는 선톡
        assert_eq!(plan_ahead(&[link(vec![])], now, wm, 600, &off, TOTAL_DAILY, &mut always), None);
        assert_eq!(
            plan_ahead(
                &[PlanLink {
                    unanswered: true,
                    ..link(vec![])
                }],
                now,
                wm,
                600,
                &off,
                0,
                &mut always
            ),
            None
        );
        // 2시간 간격: 한 시간 전에 보냈으면 한 시간 뒤부터
        assert_eq!(
            plan_ahead(
                &[PlanLink {
                    last_at: Some(now - H),
                    ..link(vec![])
                }],
                now,
                wm,
                600,
                &off,
                0,
                &mut always
            ),
            Some((0, now + H))
        );
        // 둘 중 앞 연락처가 바쁘면 뒤 연락처
        let busy = link(vec![plan_slot("00:00", "23:59", 90, false)]);
        assert_eq!(plan_ahead(&[busy, link(vec![])], now, wm, 600, &off, 0, &mut always), Some((1, now + H / 2)));
    }

    #[test]
    fn planning_stops_at_quiet_hours_and_resets_at_midnight() {
        use crate::models::settings::QuietHours;
        let quiet = QuietHours {
            enabled: true,
            start: "23:00".into(),
            end: "07:00".into(),
        };
        let now = 100 * H;
        let mut always = || 0.0;
        // 22:30에 떠나면 첫 확인(23:00)이 조용한 시간 → 없음
        assert_eq!(
            plan_ahead(
                &[link(vec![])],
                now,
                schedule::week_minute(1, 22 * 60 + 30),
                22 * 60 + 30,
                &quiet,
                0,
                &mut always
            ),
            None
        );
        // 조용한 시간이 꺼져 있으면 자정을 넘으며 하루 수가 0부터: 오늘 상한이어도 자정 뒤 첫 확인에
        let off = QuietHours { enabled: false, ..quiet };
        let full = PlanLink {
            today: PER_CHARACTER_DAILY,
            ..link(vec![])
        };
        assert_eq!(
            plan_ahead(&[full], now, schedule::week_minute(1, 23 * 60), 23 * 60, &off, 0, &mut always),
            Some((0, now + H))
        );
    }

    #[test]
    fn cancel_picks_by_conversation_character_or_all() {
        let p = vec![
            ("m1".to_string(), "c-a".to_string(), Some("sera".to_string()), 1),
            ("m2".to_string(), "c-b".to_string(), Some("aria".to_string()), 2),
        ];
        assert_eq!(pick_cancel(&p, Cancel::All), vec!["m1", "m2"]);
        assert_eq!(pick_cancel(&p, Cancel::Conversation("c-b")), vec!["m2"]);
        assert_eq!(pick_cancel(&p, Cancel::Character("sera")), vec!["m1"]);
        assert!(pick_cancel(&p, Cancel::Character("none")).is_empty());
    }

    #[test]
    fn catch_up_covers_the_missed_time_up_to_two_hours() {
        let at = 100 * H;
        assert_eq!(catch_up_window(at, at + 60_000, 10), 11);
        assert_eq!(catch_up_window(at, at + H, 20), 80);
        assert_eq!(catch_up_window(at, at + 10 * H, 20), MAX_CATCH_UP_MINUTES, "오래 비워도 2시간 몫");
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
        // 멈춘 상태에서 set_skip_next를 눌러도 고아 플래그가 생기지 않는다
        set_skip_next(true);
        assert_eq!(next_check(), None);
        // 실행 중 상태에서 skip_next 설정 및 stop 시 초기화 확인
        {
            let mut g = sched();
            *g = SchedulerState::Running {
                token: CancellationToken::new(),
                next_check_at: 123_456,
                interval: 12,
                skip_next: false,
            };
        }
        assert_eq!(next_check(), Some((123_456, false)));
        set_skip_next(true);
        assert_eq!(next_check(), Some((123_456, true)));
        stop();
        assert_eq!(next_check(), None);
    }
}
