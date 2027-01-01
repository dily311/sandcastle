//! Cross-platform OS notification & Disguise Mode (일코모드) service for Windows & Android.
//!
//! - Disguise mode OFF: displays character name, sanitized message preview, and circular avatar.
//! - Disguise mode ON (일코모드): strips all character identity, avatar, and RP message content;
//!   uses neutral/custom title, body, optional custom square icon, disguised Windows AUMID
//!   DisplayName, and private Android notification channel/lock-screen visibility.

use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

use chrono::Timelike;
use task_core::{TaskManager, TaskStatus};
#[cfg(target_os = "windows")]
use tauri::Emitter;
use tauri::{AppHandle, Manager};

use crate::{
    ipc::{
        GenerateOutcomePayloadV1, NotifyFocusInputV1, NotifyOpenPayloadV1, NotifyPermissionStatusV1, NotifyPreviewResultV1, NotifySettingsV1,
        NotifySoundModeV1, NotifyTestInputV1, ProactiveDeliverOutcomePayloadV1, QuietHoursV1,
    },
    story_store::StoryStore,
    AppState,
};

pub const DEFAULT_APP_TITLE_KO: &str = "샌드캐슬";
pub const DEFAULT_APP_TITLE_EN: &str = "Sandcastle";
pub const DEFAULT_DISGUISE_TITLE_KO: &str = "새 알림";
pub const DEFAULT_DISGUISE_TITLE_EN: &str = "New Notification";
pub const DEFAULT_DISGUISE_BODY_KO: &str = "확인이 필요한 알림이 있습니다.";
pub const DEFAULT_DISGUISE_BODY_EN: &str = "You have a new update to review.";
pub const OPEN_EVENT: &str = "notify:open";

pub(crate) const SETTINGS_FILE_NAME: &str = "notify_settings.json";
const PREVIEW_MAX_CHARS: usize = 120;
const TITLE_MAX_CHARS: usize = 80;
const DISGUISE_BODY_MAX_CHARS: usize = 160;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotifyInput {
    pub character_context: bool,
    pub target_name: String,
    pub fallback_body: String,
    pub message_text: Option<String>,
    pub character_avatar_path: Option<String>,
    pub open: NotifyOpenPayloadV1,
    pub bound: Option<Bound>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNotification {
    pub title: String,
    pub body: String,
    pub icon_path: Option<String>,
    pub circle_icon: bool,
    pub disguised: bool,
    pub silent: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FocusState {
    visible: bool,
    story_id: Option<String>,
    channel: Option<String>,
}

pub struct NotifyService {
    #[cfg(windows)]
    pub(crate) inbox: std::sync::Mutex<crate::shimeji::inbox::Inbox>,
    settings_path: PathBuf,
    settings: RwLock<NotifySettingsV1>,
    focus: RwLock<FocusState>,
}

impl NotifyService {
    pub fn open(data_dir: &Path) -> Self {
        let settings_path = data_dir.join(SETTINGS_FILE_NAME);
        let loaded = load_settings_from_disk(&settings_path).unwrap_or_default();
        Self {
            #[cfg(windows)]
            inbox: Default::default(),
            settings_path,
            settings: RwLock::new(loaded),
            focus: RwLock::new(FocusState::default()),
        }
    }

    pub fn settings(&self) -> NotifySettingsV1 {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update_settings(&self, mut next: NotifySettingsV1) -> Result<NotifySettingsV1, String> {
        sanitize_settings(&mut next)?;
        save_settings_atomic(&self.settings_path, &next)?;
        let mut guard = self.settings.write().unwrap_or_else(|e| e.into_inner());
        *guard = next.clone();
        Ok(next)
    }

    pub fn set_focus(&self, input: NotifyFocusInputV1) {
        let mut guard = self.focus.write().unwrap_or_else(|e| e.into_inner());
        guard.visible = input.visible;
        guard.story_id = input.story_id.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        guard.channel = input.channel.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    }

    pub fn viewing_target(&self, story_id: Option<&str>, channel: Option<&str>) -> bool {
        let guard = self.focus.read().unwrap_or_else(|e| e.into_inner());
        if !guard.visible {
            return false;
        }
        match (story_id, guard.story_id.as_deref()) {
            (Some(target), Some(current)) if target == current => channel.is_none() || guard.channel.is_none() || guard.channel.as_deref() == channel,
            _ => false,
        }
    }
}

fn is_english(lang: &str) -> bool {
    let l = lang.trim().to_ascii_lowercase();
    !l.is_empty() && !l.starts_with("ko")
}

fn default_app_title(lang: &str) -> &'static str {
    if is_english(lang) {
        DEFAULT_APP_TITLE_EN
    } else {
        DEFAULT_APP_TITLE_KO
    }
}

fn default_disguise_title(lang: &str) -> &'static str {
    if is_english(lang) {
        DEFAULT_DISGUISE_TITLE_EN
    } else {
        DEFAULT_DISGUISE_TITLE_KO
    }
}

fn default_disguise_body(lang: &str) -> &'static str {
    if is_english(lang) {
        DEFAULT_DISGUISE_BODY_EN
    } else {
        DEFAULT_DISGUISE_BODY_KO
    }
}

fn validate_hhmm(raw: &str) -> bool {
    minutes_of(raw).is_some()
}

fn sanitize_settings(cfg: &mut NotifySettingsV1) -> Result<(), String> {
    cfg.disguise_title = cfg.disguise_title.trim().chars().take(TITLE_MAX_CHARS).collect();
    cfg.disguise_body = cfg.disguise_body.trim().chars().take(DISGUISE_BODY_MAX_CHARS).collect();
    cfg.disguise_icon_path = cfg.disguise_icon_path.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    if cfg.quiet_hours.enabled && (!validate_hhmm(&cfg.quiet_hours.start) || !validate_hhmm(&cfg.quiet_hours.end)) {
        return Err("quietHours.start and quietHours.end must be valid HH:MM values".to_owned());
    }
    let lang = cfg.language.trim().to_ascii_lowercase();
    cfg.language = if lang.starts_with("en") { "en".to_owned() } else { "ko".to_owned() };
    Ok(())
}

fn load_settings_from_disk(path: &Path) -> Option<NotifySettingsV1> {
    let raw = std::fs::read_to_string(path).ok()?;
    let mut parsed: NotifySettingsV1 = serde_json::from_str(&raw).ok()?;
    if sanitize_settings(&mut parsed).is_ok() {
        Some(parsed)
    } else {
        None
    }
}

fn save_settings_atomic(path: &Path, cfg: &NotifySettingsV1) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create settings dir: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(cfg).map_err(|e| format!("serialize settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("write temp settings: {e}"))?;
    #[cfg(target_os = "windows")]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("replace settings: {e}"))?;
    Ok(())
}

fn strip_block_tag(input: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(&open) else {
            out.push_str(rest);
            break;
        };
        let after_open = start + open.len();
        let valid_boundary = rest[after_open..].chars().next().is_some_and(|c| c == '>' || c.is_whitespace() || c == '/');
        if !valid_boundary {
            out.push_str(&rest[..after_open]);
            rest = &rest[after_open..];
            continue;
        }
        out.push_str(&rest[..start]);
        if let Some(end_rel) = lower[after_open..].find(&close) {
            rest = &rest[after_open + end_rel + close.len()..];
        } else if let Some(gt_rel) = rest[after_open..].find('>') {
            rest = &rest[after_open + gt_rel + 1..];
        } else {
            break;
        }
    }
    out
}

/// Sanitizes an RP reply into a clean single-line notification preview (strips reasoning/HTML/markdown).
pub fn preview_message(raw: &str) -> String {
    let mut s = raw.to_owned();
    for tag in ["thought", "thinking", "updatevar", "status", "cg", "image", "illust", "style", "script"] {
        s = strip_block_tag(&s, tag);
    }
    let mut no_tags = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                no_tags.push(' ');
            }
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }
    let cleaned = no_tags.replace("**", "").replace("__", "").replace("~~", "").replace('`', "");
    let mut collapsed = String::new();
    for line in cleaned.lines() {
        let trimmed = line.trim().trim_start_matches(['#', '>']).trim();
        for word in trimmed.split_whitespace() {
            if !collapsed.is_empty() {
                collapsed.push(' ');
            }
            collapsed.push_str(word);
        }
    }
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(PREVIEW_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}

fn existing_file_path(path: Option<&str>) -> Option<String> {
    path.map(str::trim).filter(|p| !p.is_empty() && Path::new(p).is_file()).map(str::to_owned)
}

/// Resolves the final OS notification payload according to Disguise Mode (일코모드).
///
/// Guarantee: when `cfg.disguise_mode` is `true`, neither `input.target_name`,
/// `input.message_text`, nor `input.character_avatar_path` can ever appear in the output.
pub fn resolve_notification(cfg: &NotifySettingsV1, input: &NotifyInput) -> ResolvedNotification {
    let silent = matches!(cfg.sound_mode, NotifySoundModeV1::Mute);
    if cfg.disguise_mode {
        let title_raw = cfg.disguise_title.trim();
        let title = if title_raw.is_empty() {
            default_disguise_title(&cfg.language).to_owned()
        } else {
            title_raw.chars().take(TITLE_MAX_CHARS).collect()
        };
        let body_raw = cfg.disguise_body.trim();
        let body = if body_raw.is_empty() {
            default_disguise_body(&cfg.language).to_owned()
        } else {
            body_raw.chars().take(DISGUISE_BODY_MAX_CHARS).collect()
        };
        return ResolvedNotification {
            title,
            body,
            icon_path: existing_file_path(cfg.disguise_icon_path.as_deref()),
            circle_icon: false,
            disguised: true,
            silent,
        };
    }

    let trimmed_target = input.target_name.trim();
    let title = if trimmed_target.is_empty() {
        default_app_title(&cfg.language).to_owned()
    } else {
        trimmed_target.chars().take(TITLE_MAX_CHARS).collect()
    };

    if input.character_context {
        let body = input
            .message_text
            .as_deref()
            .map(|text| preview_message(&tavern::spoken_text(text)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| input.fallback_body.clone());
        ResolvedNotification {
            title,
            body,
            icon_path: existing_file_path(input.character_avatar_path.as_deref()),
            circle_icon: true,
            disguised: false,
            silent,
        }
    } else {
        ResolvedNotification {
            title,
            body: input.fallback_body.clone(),
            icon_path: None,
            circle_icon: false,
            disguised: false,
            silent,
        }
    }
}

fn minutes_of(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn in_quiet_hours(quiet: &QuietHoursV1, now_min: u32) -> bool {
    if !quiet.enabled {
        return false;
    }
    let (Some(start), Some(end)) = (minutes_of(&quiet.start), minutes_of(&quiet.end)) else {
        return false;
    };
    match start.cmp(&end) {
        std::cmp::Ordering::Less => now_min >= start && now_min < end,
        std::cmp::Ordering::Greater => now_min >= start || now_min < end,
        std::cmp::Ordering::Equal => false,
    }
}

pub fn allowed(cfg: &NotifySettingsV1, now_min: u32, bypass_quiet: bool) -> bool {
    cfg.enabled && (bypass_quiet || !in_quiet_hours(&cfg.quiet_hours, now_min))
}

pub(crate) fn now_minutes() -> u32 {
    let t = chrono::Local::now();
    t.hour() * 60 + t.minute()
}

/// Deterministic positive 32-bit FNV-1a notification ID for replacing/cancelling notifications.
/// One for each story, so that a new message replaces the one before.
fn notification_id(shown: &ResolvedNotification, open: &NotifyOpenPayloadV1) -> i32 {
    stable_notification_id(open.story_id.as_deref().unwrap_or(&shown.title))
}

pub fn stable_notification_id(key: &str) -> i32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in key.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    let positive = (h & 0x7fff_ffff) as i32;
    if positive == 0 {
        1
    } else {
        positive
    }
}

pub fn platform_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "android")]
    {
        "android"
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        std::env::consts::OS
    }
}

fn app_in_front(app: &AppHandle) -> bool {
    #[cfg(desktop)]
    {
        app.webview_windows()
            .iter()
            .any(|(label, w)| label == "main" && !w.is_minimized().unwrap_or(false) && w.is_visible().unwrap_or(true) && w.is_focused().unwrap_or(false))
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        false
    }
}

/// Initializes platform notification state on app startup (Windows HKCU AUMID registration).
pub fn init_on_startup(app: &AppHandle, cfg: &NotifySettingsV1) {
    #[cfg(target_os = "windows")]
    {
        let base_aumid = app.config().identifier.clone();
        let _ = ensure_windows_aumid(&base_aumid, default_app_title(&cfg.language));
        let disguise_aumid = format!("{base_aumid}.disguise");
        let disguise_header = windows_disguise_header(cfg);
        let _ = ensure_windows_aumid(&disguise_aumid, &disguise_header);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (app, cfg);
}

/// Syncs platform-level disguise metadata whenever settings are updated (e.g. Windows disguise AUMID DisplayName).
pub fn sync_platform_settings(app: &AppHandle, cfg: &NotifySettingsV1) {
    #[cfg(target_os = "windows")]
    {
        let base_aumid = app.config().identifier.clone();
        let disguise_aumid = format!("{base_aumid}.disguise");
        let disguise_header = windows_disguise_header(cfg);
        let _ = ensure_windows_aumid(&disguise_aumid, &disguise_header);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (app, cfg);
}

#[cfg(target_os = "windows")]
fn windows_disguise_header(cfg: &NotifySettingsV1) -> String {
    let t = cfg.disguise_title.trim();
    if t.is_empty() {
        default_disguise_title(&cfg.language).to_owned()
    } else {
        t.chars().take(TITLE_MAX_CHARS).collect()
    }
}

pub fn check_or_request_permission(app: &AppHandle) -> Result<NotifyPermissionStatusV1, String> {
    #[cfg(target_os = "android")]
    {
        let granted = android::request_permission(app)?;
        Ok(NotifyPermissionStatusV1 {
            granted,
            platform: "android".to_owned(),
        })
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        Ok(NotifyPermissionStatusV1 {
            granted: true,
            platform: "windows".to_owned(),
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        let _ = app;
        Ok(NotifyPermissionStatusV1 {
            granted: false,
            platform: platform_name().to_owned(),
        })
    }
}

pub fn send_test(app: &AppHandle, service: &NotifyService, input: NotifyTestInputV1) -> Result<NotifyPreviewResultV1, String> {
    let mut cfg = service.settings();
    if let Some(override_mode) = input.disguise_mode_override {
        cfg.disguise_mode = override_mode;
    }
    let char_name = input
        .character_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if is_english(&cfg.language) { "Yuna" } else { "유나" })
        .to_owned();
    let sample_msg = input
        .sample_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if is_english(&cfg.language) {
            "<thought>hidden thought</thought>**Hey! Are you free to talk right now?**"
        } else {
            "<thought>내부 생각</thought>**안녕! 지금 잠깐 얘기할 수 있어?**"
        })
        .to_owned();
    let fallback_body = if is_english(&cfg.language) {
        format!("Reply from {char_name} arrived")
    } else {
        format!("{char_name}의 답장이 도착했습니다")
    };
    let notify_input = NotifyInput {
        bound: None,
        character_context: true,
        target_name: char_name,
        fallback_body,
        message_text: Some(sample_msg),
        character_avatar_path: input.character_avatar_path,
        open: NotifyOpenPayloadV1 {
            story_id: input.story_id,
            channel: input.channel,
        },
    };
    let resolved = resolve_notification(&cfg, &notify_input);
    let dispatched = show_os_notification(app, &cfg, &resolved, &notify_input.open).is_ok();
    Ok(NotifyPreviewResultV1 {
        title: resolved.title,
        body: resolved.body,
        disguised: resolved.disguised,
        circle_icon: resolved.circle_icon,
        icon_path: resolved.icon_path,
        silent: resolved.silent,
        dispatched,
        platform: platform_name().to_owned(),
    })
}

/// Non-blocking hook called by `TauriTaskEventSink` when a task reaches a terminal state.
/// Something to show, and where it leads.
pub struct Told {
    pub id: i32,
    pub shown: ResolvedNotification,
    pub open: NotifyOpenPayloadV1,
    /// Who could see what when the words were read. Shown only while that still holds.
    pub bound: Option<Bound>,
}

/// The persona and the epoch a preview was read under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub story_id: String,
    pub persona: Option<String>,
    pub epoch: i64,
    pub generation: i64,
    pub(crate) delivery: Option<(String, i64, String)>,
}

/// Reads who may see a room's words now. None when the person as played now may not.
pub(crate) fn bind(tx: &story_core::StoryTransaction<'_>, story_id: &str, channel: &str, audience: &[String]) -> story_core::Result<Option<Bound>> {
    let persona = story_core::active_persona(tx, story_id)?;
    if !story_core::persona_may_see(persona.as_deref(), channel, audience) {
        return Ok(None);
    }
    Ok(Some(Bound {
        story_id: story_id.to_owned(),
        persona,
        epoch: story_core::current_visibility_epoch(tx)?,
        generation: story_core::current_restore_generation(tx)?,
        delivery: None,
    }))
}

/// Whether a notification may still be shown: nothing changed who may see what since it was read.
pub async fn still_bound(store: Option<&StoryStore>, told: &Told) -> bool {
    let Some(bound) = told.bound.clone() else {
        return told.open.story_id.is_none();
    };
    let Some(store) = store else { return false };
    store
        .db
        .execute_read(move |tx| {
            Ok(story_core::current_visibility_epoch(tx)? == bound.epoch
                && story_core::current_restore_generation(tx)? == bound.generation
                && story_core::active_persona(tx, &bound.story_id)? == bound.persona)
        })
        .await
        .unwrap_or(false)
}

pub fn on_task_lifecycle_changed(app: AppHandle, task_id: String, status: TaskStatus) {
    if !matches!(status, TaskStatus::Completed | TaskStatus::Failed) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let Some(mgr) = state.engine() else {
            return;
        };
        let Some(told) = tell(&state.notify, &mgr, state.store.get(), &task_id, status).await else {
            return;
        };
        if !still_bound(state.store.get(), &told).await {
            return;
        }
        if app_in_front(&app) || state.notify.viewing_target(told.open.story_id.as_deref(), told.open.channel.as_deref()) {
            return;
        }
        let _ = show_os_notification(&app, &state.notify.settings(), &told.shown, &told.open);
    });
}

/// What a finished task has to say, unless the person asked for quiet.
pub async fn tell(service: &NotifyService, mgr: &TaskManager, store: Option<&StoryStore>, task_id: &str, status: TaskStatus) -> Option<Told> {
    let cfg = service.settings();
    if !cfg.enabled {
        return None;
    }
    let Ok(snap) = mgr.snapshot().await else {
        return None;
    };
    let task = snap.tasks.into_iter().find(|t| t.id == task_id)?;
    let en = is_english(&cfg.language);
    let input = match (status, task.task_type.as_str()) {
        (TaskStatus::Completed, "generate_v1") => {
            let parsed = task
                .result_text
                .as_deref()
                .and_then(|s| serde_json::from_str::<GenerateOutcomePayloadV1>(s).ok());
            let Some(GenerateOutcomePayloadV1::Committed { event_uid, .. }) = parsed else {
                return None;
            };
            let (story_id, char_name, body, channel, bound) = load_event_preview_by_uid(store, &event_uid).await?;
            let target_name = char_name.unwrap_or_else(|| default_app_title(&cfg.language).to_owned());
            let fallback_body = if en {
                format!("Reply from {target_name} arrived")
            } else {
                format!("{target_name}의 답장이 도착했습니다")
            };
            NotifyInput {
                character_context: true,
                target_name,
                fallback_body,
                message_text: body,
                character_avatar_path: None,
                open: NotifyOpenPayloadV1 { story_id, channel },
                bound,
            }
        }
        (TaskStatus::Completed, "proactive_deliver_v1") => {
            let parsed = task
                .result_text
                .as_deref()
                .and_then(|s| serde_json::from_str::<ProactiveDeliverOutcomePayloadV1>(s).ok());
            let outcome = parsed?;
            let seq_str = outcome.delivered_event_seq.as_deref()?;
            let Ok(seq) = seq_str.parse::<i64>() else {
                return None;
            };
            let (story_id, char_name, body, channel, bound) = load_scheduled_event_preview(store, &outcome.scheduled_event_id, seq).await?;
            let target_name = char_name.unwrap_or_else(|| default_app_title(&cfg.language).to_owned());
            let fallback_body = if en {
                format!("New message from {target_name}")
            } else {
                format!("{target_name}에게서 메시지가 왔습니다")
            };
            NotifyInput {
                character_context: true,
                target_name,
                fallback_body,
                message_text: body,
                character_avatar_path: None,
                open: NotifyOpenPayloadV1 { story_id, channel },
                bound,
            }
        }
        (TaskStatus::Completed, "sync_run_v1") => NotifyInput {
            character_context: false,
            target_name: if en { "Sync" } else { "동기화" }.to_owned(),
            fallback_body: if en { "Sync completed" } else { "동기화가 완료되었습니다" }.to_owned(),
            message_text: None,
            character_avatar_path: None,
            open: NotifyOpenPayloadV1::default(),
            bound: None,
        },
        (TaskStatus::Failed, _) => NotifyInput {
            character_context: false,
            target_name: default_app_title(&cfg.language).to_owned(),
            fallback_body: if en {
                "A background task failed"
            } else {
                "백그라운드 작업이 실패했습니다"
            }
            .to_owned(),
            message_text: None,
            character_avatar_path: None,
            open: NotifyOpenPayloadV1::default(),
            bound: None,
        },
        _ => return None,
    };

    // Remember only non-disguised deliveries. The live gate also runs after quiet
    // hours and unlock, so a pending delivery never requires a second OS toast.
    let permitted = allowed(&cfg, now_minutes(), false);
    #[cfg(windows)]
    let watching = input.character_context && !cfg.disguise_mode && !service.inbox.lock().unwrap_or_else(|e| e.into_inner()).characters.is_empty();
    #[cfg(not(windows))]
    let watching = false;
    if (!permitted && !watching) || is_muted(store, &input.open).await {
        return None;
    }
    let shown = resolve_notification(&cfg, &input);
    #[cfg(windows)]
    if watching && !shown.disguised {
        service.inbox.lock().unwrap_or_else(|e| e.into_inner()).receive(&input);
    }
    if !permitted {
        return None;
    }
    Some(Told {
        id: notification_id(&shown, &input.open),
        shown,
        open: input.open,
        bound: input.bound,
    })
}

/// Whether the person silenced the room this comes from.
async fn is_muted(store: Option<&StoryStore>, open: &NotifyOpenPayloadV1) -> bool {
    let (Some(store), Some(story), Some(channel)) = (store, open.story_id.clone(), open.channel.clone()) else {
        return false;
    };
    store
        .db
        .execute_read(move |tx| {
            Ok(tx
                .prepare("SELECT 1 FROM story_threads WHERE story_id=? AND channel=? AND muted AND deleted_at IS NULL")?
                .exists([story, channel])?)
        })
        .await
        .unwrap_or(false)
}
type Preview = (Option<String>, Option<String>, Option<String>, Option<String>, Option<Bound>);

/// The words of a reply, if the person as played now may read them. None leaves the notification out.
async fn load_event_preview_by_uid(store: Option<&StoryStore>, event_uid: &str) -> Option<Preview> {
    let Some(store) = store else {
        return Some((None, None, None, None, None));
    };
    let uid = event_uid.to_owned();
    store
        .db
        .execute_read(move |tx| {
            let row = tx.query_row(
                "SELECT e.story_id, p.name, e.body, e.channel, e.seq, e.actor_id,
                        (SELECT json_group_array(person_id) FROM event_audience a WHERE a.story_id=e.story_id AND a.seq=e.seq)
                 FROM event e
                 LEFT JOIN person p ON p.id = e.actor_id
                 WHERE e.uid = ?1 AND e.deleted = 0 AND e.purged = 0
                 ORDER BY e.rev DESC
                 LIMIT 1",
                [&uid],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            );
            let Ok((story, name, body, channel, seq, actor, audience)) = row else {
                return Ok(Some((None, None, None, None, None)));
            };
            let audience: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
            Ok(bind(tx, &story, &channel, &audience)?.map(|mut bound| {
                bound.delivery = actor.map(|actor| (uid, seq, actor));
                (Some(story), name, body, Some(channel), Some(bound))
            }))
        })
        .await
        .ok()
        .flatten()
}

async fn load_scheduled_event_preview(store: Option<&StoryStore>, scheduled_event_id: &str, seq: i64) -> Option<Preview> {
    let Some(store) = store else {
        return Some((None, None, None, None, None));
    };
    let id = scheduled_event_id.to_owned();
    store
        .db
        .execute_read(move |tx| {
            let Ok(sid) = tx.query_row("SELECT story_id FROM scheduled_events WHERE id = ?1", [id], |r| r.get::<_, String>(0)) else {
                return Ok(Some((None, None, None, None, None)));
            };
            let row = tx.query_row(
                "SELECT p.name, e.body, e.channel, e.uid, e.actor_id,
                        (SELECT json_group_array(person_id) FROM event_audience a WHERE a.story_id=e.story_id AND a.seq=e.seq)
                 FROM event e
                 LEFT JOIN person p ON p.id = e.actor_id
                 WHERE e.story_id = ?1 AND e.seq = ?2 AND e.deleted = 0 AND e.purged = 0
                 ORDER BY e.rev DESC
                 LIMIT 1",
                (&sid, seq),
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            );
            let Ok((name, body, channel, uid, actor, audience)) = row else {
                return Ok(Some((Some(sid), None, None, None, None)));
            };
            let audience: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
            Ok(bind(tx, &sid, &channel, &audience)?.map(|mut bound| {
                bound.delivery = actor.map(|actor| (uid, seq, actor));
                (Some(sid.clone()), name, body, Some(channel), Some(bound))
            }))
        })
        .await
        .ok()
        .flatten()
}

#[cfg(target_os = "windows")]
fn show_os_notification(app: &AppHandle, cfg: &NotifySettingsV1, resolved: &ResolvedNotification, open: &NotifyOpenPayloadV1) -> Result<(), String> {
    use tauri_winrt_notification::{Duration, IconCrop, Sound, Toast};

    let base_aumid = app.config().identifier.clone();
    let (target_aumid, header_name) = if resolved.disguised {
        (format!("{base_aumid}.disguise"), windows_disguise_header(cfg))
    } else {
        (base_aumid, default_app_title(&cfg.language).to_owned())
    };
    let app_id = if ensure_windows_aumid(&target_aumid, &header_name) {
        target_aumid
    } else {
        Toast::POWERSHELL_APP_ID.to_owned()
    };

    let title = resolved.title.clone();
    let body = resolved.body.clone();
    let circle_icon = resolved.circle_icon;
    let silent = resolved.silent;
    let icon = resolved.icon_path.as_deref().map(|p| p.strip_prefix(r"\\?\").unwrap_or(p).to_owned());
    let app_for_click = app.clone();
    let open = open.clone();

    let send = move |aumid: &str| -> tauri_winrt_notification::Result<()> {
        let mut toast = Toast::new(aumid)
            .title(&title)
            .text1(&body)
            .duration(Duration::Short)
            .sound(if silent { None } else { Some(Sound::Default) });
        if let Some(ref icon_path) = icon {
            let crop = if circle_icon { IconCrop::Circular } else { IconCrop::Square };
            toast = toast.icon(Path::new(icon_path), crop, "");
        }
        let click_handle = app_for_click.clone();
        let click_open = open.clone();
        toast = toast.on_activated(move |_| {
            if let Some(w) = click_handle.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            if click_open.story_id.is_some() || click_open.channel.is_some() {
                let _ = click_handle.emit_to("main", OPEN_EVENT, click_open.clone());
            }
            Ok(())
        });
        toast.show()
    };

    std::thread::Builder::new()
        .name("win-notify".into())
        .spawn(move || {
            if send(&app_id).is_err() && app_id != Toast::POWERSHELL_APP_ID {
                let _ = send(Toast::POWERSHELL_APP_ID);
            }
        })
        .map_err(|e| format!("spawn win-notify thread: {e}"))?;
    Ok(())
}

/// Registers an HKCU AppUserModelId so unpackaged/portable Windows 10/11 apps can show Toasts
/// without admin privileges and with a customizable DisplayName (including Disguise Mode).
#[cfg(target_os = "windows")]
pub(crate) fn ensure_windows_aumid(aumid: &str, display_name: &str) -> bool {
    register_aumid(windows::Win32::System::Registry::HKEY_CURRENT_USER, aumid, display_name)
}

#[cfg(target_os = "windows")]
fn register_aumid(root: windows::Win32::System::Registry::HKEY, aumid: &str, display_name: &str) -> bool {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
    };
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, REG_DWORD, REG_SZ};

    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if guard.get(aumid).is_some_and(|v| v == display_name) {
            return true;
        }
    }

    let subkey: Vec<u16> = format!(r"Software\Classes\AppUserModelId\{aumid}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey = HKEY::default();
    // SAFETY: subkey is NUL-terminated UTF-16 and hkey is a valid stack pointer.
    let ok = unsafe { RegCreateKeyW(root, PCWSTR(subkey.as_ptr()), &mut hkey).is_ok() };
    if !ok {
        return false;
    }
    let name_key: Vec<u16> = "DisplayName".encode_utf16().chain(std::iter::once(0)).collect();
    let name_val: Vec<u16> = display_name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: name_val is a valid UTF-16 slice; byte length is name_val.len() * 2.
    let name_bytes: &[u8] = unsafe { std::slice::from_raw_parts(name_val.as_ptr().cast::<u8>(), name_val.len() * 2) };
    let show_key: Vec<u16> = "ShowInSettings".encode_utf16().chain(std::iter::once(0)).collect();
    let show_bytes = 1u32.to_le_bytes();
    // SAFETY: keys and values are valid UTF-16 / DWORD buffers for the open hkey.
    unsafe {
        let _ = RegSetValueExW(hkey, PCWSTR(name_key.as_ptr()), Some(0), REG_SZ, Some(name_bytes));
        let _ = RegSetValueExW(hkey, PCWSTR(show_key.as_ptr()), Some(0), REG_DWORD, Some(&show_bytes));
        let _ = RegCloseKey(hkey);
    }
    if let Ok(mut guard) = cache.lock() {
        guard.insert(aumid.to_owned(), display_name.to_owned());
    }
    true
}

#[cfg(target_os = "android")]
fn show_os_notification(app: &AppHandle, _cfg: &NotifySettingsV1, resolved: &ResolvedNotification, open: &NotifyOpenPayloadV1) -> Result<(), String> {
    android::run(app, "show", android::payload(notification_id(resolved, open), resolved, open, None))
}

#[cfg(not(any(target_os = "windows", target_os = "android")))]
fn show_os_notification(_app: &AppHandle, _cfg: &NotifySettingsV1, _resolved: &ResolvedNotification, _open: &NotifyOpenPayloadV1) -> Result<(), String> {
    Err("OS notifications are only implemented for Windows and Android".to_owned())
}

#[cfg(target_os = "android")]
pub mod android {
    use serde::{Deserialize, Serialize};
    use tauri::{
        plugin::{Builder, PluginHandle, TauriPlugin},
        AppHandle, Manager, Wry,
    };

    use super::ResolvedNotification;
    use crate::ipc::NotifyOpenPayloadV1;

    struct Handle(PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry>::new("sc-notify")
            .setup(|app, api| {
                let h = api.register_android_plugin("com.dilly311.sandcastle.v3.notify", "NotifyPlugin")?;
                app.manage(Handle(h));
                Ok(())
            })
            .build()
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Payload {
        id: i32,
        title: String,
        body: String,
        icon: Option<String>,
        circle: bool,
        silent: bool,
        disguised: bool,
        story_id: Option<String>,
        channel: Option<String>,
        at: Option<i64>,
    }

    pub fn payload(id: i32, r: &ResolvedNotification, open: &NotifyOpenPayloadV1, at: Option<i64>) -> Payload {
        Payload {
            id,
            title: r.title.clone(),
            body: r.body.clone(),
            icon: r.icon_path.clone(),
            circle: r.circle_icon,
            silent: r.silent,
            disguised: r.disguised,
            story_id: open.story_id.clone(),
            channel: open.channel.clone(),
            at,
        }
    }

    pub fn run(app: &AppHandle, command: &str, payload: impl Serialize) -> Result<(), String> {
        let h = app
            .try_state::<Handle>()
            .ok_or_else(|| "android sc-notify plugin is not registered".to_owned())?;
        h.0.run_mobile_plugin::<serde_json::Value>(command, payload)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    #[derive(Deserialize)]
    struct PermissionResp {
        granted: bool,
    }

    pub fn request_permission(app: &AppHandle) -> Result<bool, String> {
        let h = app
            .try_state::<Handle>()
            .ok_or_else(|| "android sc-notify plugin is not registered".to_owned())?;
        let resp: PermissionResp = h.0.run_mobile_plugin("requestPermission", serde_json::json!({})).map_err(|e| e.to_string())?;
        Ok(resp.granted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_strips_thought_tags_html_markdown_and_truncates() {
        let raw = "<thought>secret chain</thought><cg>blush</cg>\n**Hello!** `today` <updateVar>hp=10</updateVar>is sunny\n> wanna walk?";
        assert_eq!(preview_message(raw), "Hello! today is sunny wanna walk?");

        let long = "가".repeat(150);
        let p = preview_message(&long);
        assert!(p.ends_with('…'));
        assert_eq!(p.chars().count(), PREVIEW_MAX_CHARS + 1);
    }

    #[test]
    fn disguise_mode_never_leaks_character_avatar_or_rp_text() {
        let tmp = tempfile::tempdir().unwrap();
        let char_img = tmp.path().join("yuna_avatar.png");
        let custom_img = tmp.path().join("calendar_icon.png");
        std::fs::write(&char_img, b"png").unwrap();
        std::fs::write(&custom_img, b"png").unwrap();

        let input = NotifyInput {
            bound: None,
            character_context: true,
            target_name: "유나".into(),
            fallback_body: "유나의 답장이 도착했습니다".into(),
            message_text: Some("<thought>숨길 생각</thought>**보고 싶었어, 사랑해!**".into()),
            character_avatar_path: Some(char_img.to_string_lossy().into_owned()),
            open: NotifyOpenPayloadV1 {
                story_id: Some("story-1".into()),
                channel: Some("scene".into()),
            },
        };

        // 1) 일코모드 OFF: real character name, sanitized preview, circular character avatar
        let mut cfg = NotifySettingsV1::default();
        assert!(!cfg.disguise_mode);
        let off = resolve_notification(&cfg, &input);
        assert!(!off.disguised);
        assert_eq!(off.title, "유나");
        assert_eq!(off.body, "보고 싶었어, 사랑해!");
        assert_eq!(off.icon_path.as_deref(), Some(char_img.to_string_lossy().as_ref()));
        assert!(off.circle_icon);

        // 2) 일코모드 ON with blank custom fields: neutral defaults, ZERO leakage of 유나/사랑해/avatar
        cfg.disguise_mode = true;
        let on_default = resolve_notification(&cfg, &input);
        assert!(on_default.disguised);
        assert_eq!(on_default.title, DEFAULT_DISGUISE_TITLE_KO);
        assert_eq!(on_default.body, DEFAULT_DISGUISE_BODY_KO);
        assert!(!on_default.title.contains("유나"));
        assert!(!on_default.body.contains("유나"));
        assert!(!on_default.body.contains("보고"));
        assert!(!on_default.body.contains("사랑"));
        assert!(on_default.icon_path.is_none());
        assert!(!on_default.circle_icon);

        // 3) 일코모드 ON with custom title, body, and icon: uses custom values & square icon
        cfg.disguise_title = "캘린더 일정 알림".into();
        cfg.disguise_body = "오늘 오후 3시 회의 확인".into();
        cfg.disguise_icon_path = Some(custom_img.to_string_lossy().into_owned());
        cfg.sound_mode = NotifySoundModeV1::Mute;
        let on_custom = resolve_notification(&cfg, &input);
        assert!(on_custom.disguised);
        assert_eq!(on_custom.title, "캘린더 일정 알림");
        assert_eq!(on_custom.body, "오늘 오후 3시 회의 확인");
        assert_eq!(on_custom.icon_path.as_deref(), Some(custom_img.to_string_lossy().as_ref()));
        assert!(!on_custom.circle_icon);
        assert!(on_custom.silent);

        // 4) English neutral fallback check
        cfg.language = "en".into();
        cfg.disguise_title.clear();
        cfg.disguise_body.clear();
        cfg.disguise_icon_path = None;
        let on_en = resolve_notification(&cfg, &input);
        assert_eq!(on_en.title, DEFAULT_DISGUISE_TITLE_EN);
        assert_eq!(on_en.body, DEFAULT_DISGUISE_BODY_EN);
    }

    #[test]
    fn quiet_hours_focus_and_atomic_settings_persistence() {
        let night = QuietHoursV1 {
            enabled: true,
            start: "23:00".into(),
            end: "07:00".into(),
        };
        assert!(in_quiet_hours(&night, 23 * 60 + 30));
        assert!(in_quiet_hours(&night, 2 * 60));
        assert!(!in_quiet_hours(&night, 12 * 60));

        let mut cfg = NotifySettingsV1::default();
        assert!(allowed(&cfg, 0, false));
        cfg.quiet_hours = night;
        assert!(!allowed(&cfg, 0, false));
        assert!(allowed(&cfg, 0, true));

        let dir = tempfile::tempdir().unwrap();
        let svc = NotifyService::open(dir.path());
        cfg.disguise_mode = true;
        cfg.disguise_title = "업무 메모".into();
        cfg.disguise_body = "새 항목이 도착했습니다".into();
        let saved = svc.update_settings(cfg.clone()).unwrap();
        assert!(saved.disguise_mode);
        assert_eq!(saved.disguise_title, "업무 메모");

        // Reopen from disk and confirm persistence
        let svc2 = NotifyService::open(dir.path());
        let reloaded = svc2.settings();
        assert_eq!(reloaded, saved);

        // Focus suppression matches active story/channel only when visible
        svc2.set_focus(NotifyFocusInputV1 {
            visible: true,
            story_id: Some("s1".into()),
            channel: Some("scene".into()),
        });
        assert!(svc2.viewing_target(Some("s1"), Some("scene")));
        assert!(!svc2.viewing_target(Some("s1"), Some("dm:a:b")));
        assert!(!svc2.viewing_target(Some("s2"), Some("scene")));
        svc2.set_focus(NotifyFocusInputV1 {
            visible: false,
            story_id: Some("s1".into()),
            channel: Some("scene".into()),
        });
        assert!(!svc2.viewing_target(Some("s1"), Some("scene")));

        // Invalid quiet hours rejected
        let mut bad = saved;
        bad.quiet_hours.enabled = true;
        bad.quiet_hours.start = "25:99".into();
        assert!(svc2.update_settings(bad).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_disguise_aumid_registers_and_updates_display_name() {
        use windows::core::{w, HSTRING};
        use windows::Win32::System::Registry::*;

        // Exercise real Windows registry writes without changing the installed app's name.
        let dir = tempfile::tempdir().unwrap();
        let hive = HSTRING::from(dir.path().join("toast.dat").as_path());
        let mut root = HKEY::default();
        // SAFETY: root is initialized by Windows, scoped to this test and closed below.
        unsafe { RegLoadAppKeyW(&hive, &mut root, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None).ok().unwrap() };
        let id = "com.dilly311.sandcastle.v3.disguise.test";
        let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
        for name in ["새 알림", "업무 메모 알림"] {
            assert!(register_aumid(root, id, name));
            let mut value = [0u16; 64];
            let mut size = std::mem::size_of_val(&value) as u32;
            // SAFETY: value is writable for size bytes and the strings are NUL-terminated.
            unsafe {
                RegGetValueW(
                    root,
                    &key,
                    w!("DisplayName"),
                    RRF_RT_REG_SZ,
                    None,
                    Some(value.as_mut_ptr().cast()),
                    Some(&mut size),
                )
                .ok()
                .unwrap();
            }
            assert_eq!(String::from_utf16(&value[..size as usize / 2 - 1]).unwrap(), name);
        }
        // SAFETY: this is the only close of the private hive handle.
        unsafe { RegCloseKey(root).ok().unwrap() };
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "live Windows WinRT Toast smoke test (shows real OS toast in Disguise Mode)"]
    fn live_windows_disguise_toast_smoke() {
        use tauri_winrt_notification::{Duration, Toast};
        let aumid = "com.dilly311.sandcastle.v3.disguise";
        assert!(ensure_windows_aumid(aumid, "일정 알림"));
        let cfg = NotifySettingsV1 {
            disguise_mode: true,
            disguise_title: "일정 알림".into(),
            disguise_body: "확인할 메모가 있습니다.".into(),
            ..Default::default()
        };
        let resolved = resolve_notification(
            &cfg,
            &NotifyInput {
                bound: None,
                character_context: true,
                target_name: "유나".into(),
                fallback_body: "유나의 답장이 도착했습니다".into(),
                message_text: Some("비밀 RP 메시지 내용".into()),
                character_avatar_path: None,
                open: NotifyOpenPayloadV1::default(),
            },
        );
        assert!(resolved.disguised);
        assert!(!resolved.title.contains("유나"));
        assert!(!resolved.body.contains("비밀"));
        Toast::new(aumid)
            .title(&resolved.title)
            .text1(&resolved.body)
            .duration(Duration::Short)
            .sound(None)
            .show()
            .expect("Windows WinRT disguised toast should succeed");
    }
}
