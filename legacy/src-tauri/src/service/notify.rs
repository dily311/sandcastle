//! 작업이 끝났는데 앱이 가려져 있으면 운영체제 알림 (roadmap 5-E-17·18, 5-Q-1).
//! - 일코모드 OFF(기본): 캐릭터 응답·선톡 알림에 캐릭터 아바타와 메시지 미리보기를 띄운다.
//! - 일코모드 ON: 캐릭터 사진과 대화 내용을 숨기고 사용자가 정한 제목·본문·아이콘으로 띄운다.
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::models::settings::{AppSetting, DoneNotify, NotifySoundMode};
use crate::sys::settings::SettingsState;

pub const DEFAULT_TITLE: &str = "샌드캐슬";
pub const DEFAULT_TITLE_EN: &str = "Sandcastle";
pub const PLAY_SOUND_EVENT: &str = "notify:play-sound";
/// 알림을 눌렀을 때 프런트가 갈 곳을 받는 이벤트 (M73, Windows)
pub const OPEN_EVENT: &str = "notify:open";
const PREVIEW_MAX_CHARS: usize = 120;

/// 프런트에 커스텀 알림음 재생을 요청하는 이벤트 페이로드
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifySoundPayload {
    pub path: String,
    pub volume: f32,
}

/// 알림을 누르면 열 곳 (M73): 대화(일반·폰) 또는 게임. 둘 다 없으면 앱만 앞으로
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifyOpen {
    pub conv_id: Option<String>,
    pub game: bool,
}

impl NotifyOpen {
    pub fn conversation(id: &str) -> Self {
        Self {
            conv_id: Some(id.to_string()),
            game: false,
        }
    }

    pub fn game() -> Self {
        Self { conv_id: None, game: true }
    }

    fn is_empty(&self) -> bool {
        self.conv_id.is_none() && !self.game
    }

    /// 알림 번호: 대화마다 하나(새 메시지가 앞 알림을 바꿈), 그 밖에는 제목마다 (Android)
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn notification_id(&self, title: &str) -> i32 {
        match (&self.conv_id, self.game) {
            (Some(c), _) => proactive_notification_id(c),
            (None, true) => proactive_notification_id("game"),
            (None, false) => proactive_notification_id(title),
        }
    }
}

/// OS 토스트로 넘길 최종 제목·본문·아이콘 (일코모드 ON/OFF 판별 결과)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNotification {
    pub title: String,
    pub body: String,
    pub icon: Option<String>,
    pub circle_icon: bool,
}

fn is_english_lang(lang: &str) -> bool {
    let l = lang.trim().to_ascii_lowercase();
    !l.is_empty() && !l.starts_with("ko")
}

fn default_app_title(lang: &str) -> &'static str {
    if is_english_lang(lang) {
        DEFAULT_TITLE_EN
    } else {
        DEFAULT_TITLE
    }
}

/// 알림 제목: 비면 앱 이름(현재 언어 기준), `{{char}}`는 대상 이름
pub fn title_of(cfg: &DoneNotify, target_name: &str) -> String {
    title_of_lang(cfg, target_name, "ko")
}

pub fn title_of_lang(cfg: &DoneNotify, target_name: &str, lang: &str) -> String {
    let t = cfg.title.trim();
    let t = if t.is_empty() { default_app_title(lang) } else { t };
    t.replace("{{char}}", target_name).chars().take(80).collect()
}

/// `<tag>...</tag>` 블록을 대소문자 구분 없이 제거 (알림 미리보기용)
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
        // `<tag` 뒤가 `>` 또는 공백/`/`인지 확인해 다른 태그와 오매칭 방지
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

/// 응답 메시지를 알림 본문 미리보기로 다듬는다 (내부 태그·HTML·마크다운 기호 제거 + 길이 제한)
pub fn preview_message(raw: &str) -> String {
    let mut s = raw.to_string();
    for tag in ["thought", "thinking", "updatevar", "status", "cg", "image", "illust", "style", "script"] {
        s = strip_block_tag(&s, tag);
    }
    // 남은 HTML/커스텀 태그(`<...>`) 제거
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
    // 마크다운 장식 정리 + 공백 압축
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
    path.map(str::trim)
        .filter(|p| !p.is_empty() && std::path::Path::new(p).exists())
        .map(str::to_string)
}

/// 일코모드 설정에 따라 최종 알림 제목·본문·아이콘을 결정한다 (5-Q-1)
pub fn resolve_notification(
    cfg: &DoneNotify,
    lang: &str,
    target_loc: &str,
    fallback_body_loc: &str,
    char_context: bool,
    char_avatar: Option<&str>,
    message_text: Option<&str>,
) -> ResolvedNotification {
    if cfg.disguise_mode {
        let title = title_of_lang(cfg, target_loc, lang);
        let custom_body = cfg.disguise_body.trim();
        let body = if custom_body.is_empty() {
            fallback_body_loc.to_string()
        } else {
            custom_body.replace("{{char}}", target_loc).chars().take(160).collect()
        };
        return ResolvedNotification {
            title,
            body,
            icon: existing_file_path(cfg.icon.as_deref()),
            circle_icon: false,
        };
    }

    let trimmed_target = target_loc.trim();
    let title = if trimmed_target.is_empty() {
        default_app_title(lang).to_string()
    } else {
        trimmed_target.chars().take(80).collect()
    };

    if char_context {
        let body = message_text
            .map(preview_message)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_body_loc.to_string());
        ResolvedNotification {
            title,
            body,
            icon: existing_file_path(char_avatar),
            circle_icon: true,
        }
    } else {
        ResolvedNotification {
            title,
            body: fallback_body_loc.to_string(),
            icon: None,
            circle_icon: false,
        }
    }
}

/// 백엔드가 고정 문구로 넣은 알림 대상·본문을 현재 설정 언어(`AppSetting.language`)에 맞게 변환한다.
pub fn localize_pair(target_name: &str, body: &str, lang: &str) -> (String, String) {
    if !is_english_lang(lang) {
        return (target_name.to_string(), body.to_string());
    }
    let loc_target = match target_name {
        "게임 대화" => "Game Dialogue",
        "장면 진행" => "Scene",
        "게임 응답" => "Game Reply",
        "각본가" => "Story Planner",
        "대필" => "Ghostwrite",
        "메모리 색인" => "Memory Index",
        "그림 생성" => "Image Generation",
        "자동 그림" => "Auto Image",
        "게임 장면 그림" => "Game Scene Image",
        "폰 카메라" => "Phone Camera",
        "그림 만들기" => "Image Generation",
        "대화 요약" => "Summary",
        "구글 드라이브" => "Google Drive",
        "폴더 동기화" => "Folder Sync",
        "SillyTavern" => "SillyTavern",
        other => other,
    };
    let loc_body = match body {
        "캐릭터 응답이 도착함" => "Character reply arrived".to_string(),
        "장면 응답이 도착함" => "Scene reply arrived".to_string(),
        "다시 생성된 응답이 도착함" => "Regenerated reply arrived".to_string(),
        "스토리 플랜 갱신이 끝남" => "Story plan updated".to_string(),
        "대필이 끝남" => "Ghostwrite completed".to_string(),
        "메모리 색인이 끝남" => "Memory indexing completed".to_string(),
        "메시지 그림이 완성됨" => "Message image generated".to_string(),
        "자동 그림이 완성됨" => "Auto image generated".to_string(),
        "그림이 완성됨" => "Image generated".to_string(),
        "생성이 끝남" => "Generation completed".to_string(),
        "대화 요약이 끝남" => "Conversation summary completed".to_string(),
        "동기화가 완료됨" => "Sync completed".to_string(),
        "SillyTavern 데이터 가져오기가 완료됨" => "SillyTavern data import completed".to_string(),
        "SillyTavern 데이터 내보내기가 완료됨" => "SillyTavern data export completed".to_string(),
        other => {
            if let Some(who) = other.strip_suffix("의 응답이 도착함") {
                format!("Reply from {who} arrived")
            } else if let Some(who) = other.strip_suffix("에게서 메시지가 옴") {
                format!("New message from {who}")
            } else if let Some(n) = other.strip_prefix("드라이브 동기화 파일 ").and_then(|s| s.strip_suffix("개를 삭제했습니다")) {
                format!("Deleted {n} sync files from Google Drive")
            } else if let Some(reason) = other.strip_prefix("드라이브 데이터 삭제 실패: ") {
                format!("Failed to delete Google Drive data: {reason}")
            } else if let Some(reason) = other.strip_prefix("동기화 실패: ") {
                format!("Sync failed: {reason}")
            } else if let Some(reason) = other.strip_prefix("SillyTavern 가져오기 실패: ") {
                format!("SillyTavern import failed: {reason}")
            } else if let Some(reason) = other.strip_prefix("SillyTavern 내보내기 실패: ") {
                format!("SillyTavern export failed: {reason}")
            } else {
                other.to_string()
            }
        }
    };
    (loc_target.to_string(), loc_body)
}

/// 알림 종류 (5-C-5): 설정의 종류별 켬/끔과 짝
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    Reply,
    Task,
    Failure,
    Sync,
}

/// "HH:MM" → 하루 중 분
fn minutes_of(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// 지금(하루 중 분)이 조용한 시간 안인가. 시작 > 끝이면 밤을 넘긴다 (23:00~07:00)
pub fn in_quiet(quiet: &crate::models::settings::QuietHours, now_min: u32) -> bool {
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

/// 이 종류의 알림을 띄워도 되는가 (5-C-5). `waiting`은 사용자가 결과를 기다리는 일(조용한 시간도 무시)
pub fn allowed(cfg: &DoneNotify, kind: NotifyKind, now_min: u32, waiting: bool) -> bool {
    let on = match kind {
        NotifyKind::Reply => cfg.kinds.reply,
        NotifyKind::Task => cfg.kinds.task,
        NotifyKind::Failure => cfg.kinds.failure,
        NotifyKind::Sync => cfg.kinds.sync,
    };
    on && (waiting || !in_quiet(&cfg.quiet, now_min))
}

fn now_minutes() -> u32 {
    use chrono::Timelike;
    let t = chrono::Local::now();
    t.hour() * 60 + t.minute()
}

/// 프런트가 보고 있는 화면 상태 (모바일에서 is_focused() 미지원 보완 및 해당 페이지 포커스 판별)
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct NotifyFocusState {
    visible: bool,
    conv_id: Option<String>,
    game_play: bool,
}

fn focus_store() -> &'static std::sync::RwLock<NotifyFocusState> {
    static STORE: std::sync::OnceLock<std::sync::RwLock<NotifyFocusState>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::RwLock::new(NotifyFocusState::default()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyTarget<'a> {
    Conversation(&'a str),
    GamePlay,
}

/// 프런트가 현재 화면 가시성과 보고 있는 대화방·게임 플레이 여부를 백엔드에 알린다.
#[tauri::command]
#[specta::specta]
pub fn set_notify_focus(visible: bool, conv_id: Option<String>, game_play: bool) {
    if let Ok(mut g) = focus_store().write() {
        g.visible = visible;
        g.conv_id = conv_id.filter(|s| !s.trim().is_empty());
        g.game_play = game_play;
    }
}

/// 메인 창이 앞에 있는 동안만 수신 배너를 띄운다.
pub(crate) fn can_receive_call() -> bool {
    focus_store().read().is_ok_and(|g| g.visible && !g.game_play)
}

/// 현재 사용자가 해당 응답 페이지(대화방·게임 플레이)에 포커스 중인가
fn viewing_reply_target(target: ReplyTarget<'_>) -> bool {
    let Ok(g) = focus_store().read() else {
        return false;
    };
    if !g.visible {
        return false;
    }
    match target {
        ReplyTarget::Conversation(id) => g.conv_id.as_deref() == Some(id),
        ReplyTarget::GamePlay => g.game_play,
    }
}

/// 앱 창(메인·메신저·대화방 창, 5-I-4)이 앞에 있고 포커스가 잡혀 있으면 알리지 않는다 (보고 있으니까). 위젯은 셈하지 않음
fn app_in_front(app: &AppHandle) -> bool {
    app.webview_windows().iter().any(|(label, w)| {
        (label == "main" || label == "phone" || label.starts_with("chat-"))
            && !w.is_minimized().unwrap_or(false)
            && w.is_visible().unwrap_or(true)
            && w.is_focused().unwrap_or(false)
    })
}

fn read_cfg_and_lang(app: &AppHandle) -> (Option<DoneNotify>, String) {
    match app.try_state::<SettingsState<AppSetting>>() {
        Some(s) => match s.0.lock() {
            Ok(g) => (Some(g.done_notify.clone()), g.language.clone()),
            Err(_) => (None, String::new()),
        },
        None => (None, String::new()),
    }
}

/// 응답이 도착함 (켜져 있고 해당 화면/앱이 가려져 있을 때만). 실패해도 대화에는 영향 없음
pub fn reply_done(app: &AppHandle, conv_id: &str, char_name: &str, avatar_path: Option<&str>, message_text: Option<&str>) {
    notify_reply(app, conv_id, char_name, &format!("{char_name}의 응답이 도착함"), avatar_path, message_text);
}

/// 캐릭터가 먼저 보낸 메시지(선톡, 5-A-8). 응답 알림과 같은 종류·조용한 시간을 따른다
pub fn proactive_arrived(app: &AppHandle, conv_id: &str, char_name: &str, avatar_path: Option<&str>, message_text: Option<&str>) {
    notify_reply(app, conv_id, char_name, &format!("{char_name}에게서 메시지가 옴"), avatar_path, message_text);
}

fn notify_reply(app: &AppHandle, conv_id: &str, char_name: &str, fallback_body: &str, avatar_path: Option<&str>, message_text: Option<&str>) {
    let (cfg_opt, lang) = read_cfg_and_lang(app);
    let (target_loc, body_loc) = localize_pair(char_name, fallback_body, &lang);
    // 위젯 시메지에도 알림 이벤트를 전달한다 (OS 알림 설정과 무관하게 시메지가 반응할 수 있도록)
    let _ = app.emit(
        "widget_mascot::notify",
        crate::models::widget::WidgetMascotNotifyPayload {
            target_name: target_loc.clone(),
            body: body_loc.clone(),
        },
    );
    let Some(cfg) = cfg_opt else {
        return;
    };
    if app_in_front(app) || viewing_reply_target(ReplyTarget::Conversation(conv_id)) || !allowed(&cfg, NotifyKind::Reply, now_minutes(), false) {
        return;
    }
    let resolved = resolve_notification(&cfg, &lang, &target_loc, &body_loc, true, avatar_path, message_text);
    if let Err(e) = dispatch_resolved(app, &cfg, &resolved, &NotifyOpen::conversation(conv_id)) {
        eprintln!("[notify] 알림을 띄우지 못함: {e}");
    }
}

/// 알림 번호: 메시지 id에서 늘 같은 수 (예약을 지울 때 다시 구함)
pub fn proactive_notification_id(message_id: &str) -> i32 {
    // FNV-1a 32비트, 양수
    let mut h: u32 = 0x811c_9dc5;
    for b in message_id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    (h & 0x7fff_ffff) as i32
}

/// 미리 쓴 선톡의 예약 알림 (5-A-6-4, Android). 앱이 닫혀 있어도 그 시각에 OS가 띄운다(유휴 중 허용, 정확한 알람 권한은 쓰지 않아 늦을 수 있음).
/// 일코모드 OFF면 캐릭터 그림·이름·메시지 미리보기, ON이면 사용자 커스텀 제목·본문으로 예약한다. 누르면 그 대화로 (M73)
pub fn schedule_proactive(
    app: &AppHandle,
    conv_id: &str,
    char_name: &str,
    avatar_path: Option<&str>,
    message_text: Option<&str>,
    message_id: &str,
    at_ms: i64,
) {
    let (cfg_opt, lang) = read_cfg_and_lang(app);
    let Some(cfg) = cfg_opt.filter(|c| c.kinds.reply) else { return };
    let (target, fallback_body) = localize_pair(char_name, &format!("{char_name}에게서 메시지가 옴"), &lang);
    let resolved = resolve_notification(&cfg, &lang, &target, &fallback_body, true, avatar_path, message_text);
    #[cfg(target_os = "android")]
    {
        let silent = matches!(cfg.sound_mode, NotifySoundMode::Mute);
        let open = NotifyOpen::conversation(conv_id);
        if let Err(e) = android::run(
            app,
            "schedule",
            android::payload(proactive_notification_id(message_id), &resolved, silent, &open, Some(at_ms)),
        ) {
            eprintln!("[notify] 선톡 알림을 예약하지 못함: {e}");
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (resolved, conv_id, message_id, at_ms);
}

/// 예약한 선톡 알림 지우기 (5-A-6-5)
pub fn cancel_proactive(app: &AppHandle, message_id: &str) {
    #[cfg(target_os = "android")]
    {
        let _ = android::run(app, "cancel", serde_json::json!({ "id": proactive_notification_id(message_id) }));
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, message_id);
}

/// 일반 작업이 끝남 (켜져 있고 앱이 가려져 있을 때만). 실패해도 작업 결과에는 영향 없음
pub fn task_done(app: &AppHandle, target_name: &str, body: &str) {
    notify_kind(app, NotifyKind::Task, target_name, body);
}

/// 게임 플레이 응답 도착 알림 (게임 플레이 화면에 포커스 중이면 생략)
pub fn game_reply_done(app: &AppHandle, target_name: &str, body: &str) {
    notify_kind_with_target(app, NotifyKind::Reply, target_name, body, Some(ReplyTarget::GamePlay));
}

/// 종류를 정해 알림 (5-C-5: 종류별 켬/끔·조용한 시간)
pub fn notify_kind(app: &AppHandle, kind: NotifyKind, target_name: &str, body: &str) {
    notify_kind_with_target(app, kind, target_name, body, None);
}

fn notify_kind_with_target(app: &AppHandle, kind: NotifyKind, target_name: &str, body: &str, target: Option<ReplyTarget<'_>>) {
    let (cfg_opt, lang) = read_cfg_and_lang(app);
    let (target_loc, body_loc) = localize_pair(target_name, body, &lang);
    // 위젯 시메지에도 알림 이벤트를 전달한다 (OS 알림 설정과 무관하게 시메지가 반응할 수 있도록)
    let _ = app.emit(
        "widget_mascot::notify",
        crate::models::widget::WidgetMascotNotifyPayload {
            target_name: target_loc.clone(),
            body: body_loc.clone(),
        },
    );
    let Some(cfg) = cfg_opt else {
        return;
    };
    let focused_target = target.is_some_and(viewing_reply_target);
    if app_in_front(app) || focused_target || !allowed(&cfg, kind, now_minutes(), false) {
        return;
    }
    let resolved = resolve_notification(&cfg, &lang, &target_loc, &body_loc, false, None, None);
    let open = if target == Some(ReplyTarget::GamePlay) {
        NotifyOpen::game()
    } else {
        NotifyOpen::default()
    };
    if let Err(e) = dispatch_resolved(app, &cfg, &resolved, &open) {
        eprintln!("[notify] 알림을 띄우지 못함: {e}");
    }
}

/// 앱 시작 시 알림 등록 초기화 (Windows AUMID 사전 등록, 1-J-5)
pub fn init_on_startup(app: &AppHandle) {
    #[cfg(target_os = "windows")]
    {
        let _ = ensure_windows_aumid(&app.config().identifier, DEFAULT_TITLE);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

/// 동기화·드라이브 데이터 삭제 등 백그라운드 시스템 작업 알림.
/// `even_in_front`가 true면 앱이 앞에 있어도 OS 알림을 함께 띄운다 (드라이브 데이터 삭제 결과 등).
pub fn system_notify(app: &AppHandle, kind: NotifyKind, target_name: &str, body: &str, even_in_front: bool) {
    let (cfg_opt, lang) = read_cfg_and_lang(app);
    let (target_loc, body_loc) = localize_pair(target_name, body, &lang);
    let _ = app.emit(
        "widget_mascot::notify",
        crate::models::widget::WidgetMascotNotifyPayload {
            target_name: target_loc.clone(),
            body: body_loc.clone(),
        },
    );
    if !even_in_front && app_in_front(app) {
        return;
    }
    let cfg = cfg_opt.unwrap_or_default();
    // 기다리는 결과(even_in_front)는 조용한 시간에도 알린다 — 종류를 끈 것은 지킨다
    if !allowed(&cfg, kind, now_minutes(), even_in_front) {
        return;
    }
    let resolved = resolve_notification(&cfg, &lang, &target_loc, &body_loc, false, None, None);
    if let Err(e) = dispatch_resolved(app, &cfg, &resolved, &NotifyOpen::default()) {
        eprintln!("[notify] 시스템 알림을 띄우지 못함: {e}");
    }
}

/// 실제 알림 표시 + 커스텀 사운드 재생
fn dispatch_resolved(app: &AppHandle, cfg: &DoneNotify, resolved: &ResolvedNotification, open: &NotifyOpen) -> Result<(), String> {
    // 커스텀 사운드 파일이 실제로 존재하면 OS 토스트는 무음으로 띄우고 앱에서 오디오 재생
    let custom_sound = match cfg.sound_mode {
        NotifySoundMode::Custom => cfg
            .sound_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && std::path::Path::new(p).exists())
            .map(str::to_string),
        _ => None,
    };

    let os_silent = match cfg.sound_mode {
        NotifySoundMode::Mute => true,
        NotifySoundMode::Custom => custom_sound.is_some(),
        NotifySoundMode::Default => false,
    };

    show_os_notification(app, resolved, os_silent, open)?;

    if let Some(path) = custom_sound {
        let volume = cfg.sound_volume.clamp(0.0, 1.0);
        let _ = app.emit(PLAY_SOUND_EVENT, NotifySoundPayload { path, volume });
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn show_os_notification(app: &AppHandle, resolved: &ResolvedNotification, silent: bool, open: &NotifyOpen) -> Result<(), String> {
    use std::path::Path;
    use tauri_winrt_notification::{Duration, IconCrop, Sound, Toast};

    let identifier = app.config().identifier.clone();
    let app_id = if ensure_windows_aumid(&identifier, DEFAULT_TITLE) {
        identifier
    } else {
        Toast::POWERSHELL_APP_ID.to_string()
    };

    let title = resolved.title.clone();
    let body = resolved.body.clone();
    let circle_icon = resolved.circle_icon;
    let icon = resolved.icon.as_deref().map(|p| p.strip_prefix(r"\\?\").unwrap_or(p).to_string());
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
            // 누른 알림의 대화·게임으로 (M73)
            if !click_open.is_empty() {
                let _ = click_handle.emit_to("main", OPEN_EVENT, click_open.clone());
            }
            Ok(())
        });
        toast.show()
    };

    // WinRT Toast는 백그라운드 스레드에서 호출해 호출자(async task)를 블로킹하지 않는다
    std::thread::Builder::new()
        .name("win-notify".into())
        .spawn(move || {
            if let Err(e) = send(&app_id) {
                eprintln!("[notify] Windows 토스트 실패 ({app_id}): {e}");
                if app_id != Toast::POWERSHELL_APP_ID {
                    if let Err(e2) = send(Toast::POWERSHELL_APP_ID) {
                        eprintln!("[notify] Windows PowerShell 폴백 토스트도 실패: {e2}");
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Windows 10/11에서 비패키지(개발/포터블 포함) 앱이 Toast를 띄우려면 HKCU에 AUMID가 등록되어 있어야 한다.
/// 관리자 권한 없이 현재 사용자 레지스트리(`HKCU\Software\Classes\AppUserModelId\<aumid>`)에 한 번 등록한다.
#[cfg(target_os = "windows")]
fn ensure_windows_aumid(aumid: &str, display_name: &str) -> bool {
    use std::sync::OnceLock;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ};

    static REGISTERED: OnceLock<bool> = OnceLock::new();
    *REGISTERED.get_or_init(|| {
        let subkey: Vec<u16> = format!(r"Software\Classes\AppUserModelId\{aumid}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey = HKEY::default();
        // SAFETY: subkey is null-terminated UTF-16 and hkey is a valid stack pointer
        let ok = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), &mut hkey).is_ok() };
        if !ok {
            return false;
        }
        let name_key: Vec<u16> = "DisplayName".encode_utf16().chain(std::iter::once(0)).collect();
        let name_val: Vec<u16> = display_name.encode_utf16().chain(std::iter::once(0)).collect();
        let name_bytes: &[u8] = unsafe { std::slice::from_raw_parts(name_val.as_ptr() as *const u8, name_val.len() * 2) };
        let show_key: Vec<u16> = "ShowInSettings".encode_utf16().chain(std::iter::once(0)).collect();
        let show_val: u32 = 1;
        let show_bytes = show_val.to_le_bytes();
        // SAFETY: keys and values are valid UTF-16 / DWORD buffers for the open hkey
        unsafe {
            let _ = RegSetValueExW(hkey, PCWSTR(name_key.as_ptr()), 0, REG_SZ, Some(name_bytes));
            let _ = RegSetValueExW(hkey, PCWSTR(show_key.as_ptr()), 0, REG_DWORD, Some(&show_bytes));
            let _ = RegCloseKey(hkey);
        }
        true
    })
}

/// Android (M73): 기본 알림 플러그인은 그림을 앱 리소스 이름으로만 받아 캐릭터 그림 파일을 못 쓴다 —
/// 앱의 Kotlin 플러그인(`notify/NotifyPlugin.kt`)이 그림 파일을 큰 아이콘(동그랗게)으로 붙이고, 누르면 그 대화로 가게 한다
#[cfg(target_os = "android")]
fn show_os_notification(app: &AppHandle, resolved: &ResolvedNotification, silent: bool, open: &NotifyOpen) -> Result<(), String> {
    android::run(
        app,
        "show",
        android::payload(open.notification_id(&resolved.title), resolved, silent, open, None),
    )
}

#[cfg(not(any(target_os = "windows", target_os = "android")))]
fn show_os_notification(app: &AppHandle, resolved: &ResolvedNotification, silent: bool, _open: &NotifyOpen) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let mut b = app.notification().builder().title(resolved.title.clone()).body(resolved.body.clone());
    if let Some(icon) = &resolved.icon {
        b = b.icon(icon.clone());
    }
    if silent {
        b = b.silent();
    }
    b.show().map_err(|e| e.to_string())
}

/// 앱 안의 Android 알림 플러그인 (M73, Kotlin `com.dilly311.sandcastle.notify.NotifyPlugin`)
#[cfg(target_os = "android")]
pub mod android {
    use serde::Serialize;
    use tauri::{
        plugin::{Builder, PluginHandle, TauriPlugin},
        AppHandle, Manager, Wry,
    };

    use super::{NotifyOpen, ResolvedNotification};

    struct Handle(PluginHandle<Wry>);

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::<Wry>::new("sc-notify")
            .setup(|app, api| {
                let h = api.register_android_plugin("com.dilly311.sandcastle.notify", "NotifyPlugin")?;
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
        conv_id: Option<String>,
        game: bool,
        at: Option<i64>,
    }

    pub fn payload(id: i32, r: &ResolvedNotification, silent: bool, open: &NotifyOpen, at: Option<i64>) -> Payload {
        Payload {
            id,
            title: r.title.clone(),
            body: r.body.clone(),
            icon: r.icon.clone(),
            circle: r.circle_icon,
            silent,
            conv_id: open.conv_id.clone(),
            game: open.game,
            at,
        }
    }

    pub fn run(app: &AppHandle, command: &str, payload: impl Serialize) -> Result<(), String> {
        let h = app.try_state::<Handle>().ok_or_else(|| "알림 플러그인이 없음".to_string())?;
        h.0.run_mobile_plugin::<serde_json::Value>(command, payload)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// 알림을 켤 때 (Android는 사용자에게 권한을 묻는다). 허락됐으면 true
#[tauri::command]
#[specta::specta]
pub fn request_notify_permission(app: AppHandle) -> crate::error::Result<bool> {
    use tauri_plugin_notification::{NotificationExt, PermissionState};
    let n = app.notification();
    let state = match n.permission_state() {
        Ok(PermissionState::Granted) => PermissionState::Granted,
        _ => n.request_permission().map_err(|e| crate::error::AppError::internal(e.to_string()))?,
    };
    Ok(matches!(state, PermissionState::Granted))
}

/// 설정 화면에서 즉시 테스트 알림을 보낸다 (포커스 여부와 무관하게 표시 + 설정된 소리 재생).
/// 일코모드 OFF면 실제 캐릭터 아바타(없으면 샘플) + 샘플 메시지를, ON이면 커스텀 제목·본문·아이콘을 미리 본다.
#[tauri::command]
#[specta::specta]
pub async fn test_notify(app: AppHandle) -> crate::error::Result<()> {
    let (cfg_opt, lang) = read_cfg_and_lang(&app);
    let cfg = cfg_opt.unwrap_or_default();
    let (default_who, sample_msg, fallback_body) = if is_english_lang(&lang) {
        ("Elian", "Hey! How was your day?", "This is a test notification.")
    } else {
        ("엘리안", "안녕! 오늘 하루는 어땠어?", "테스트 알림입니다")
    };
    let (who, avatar) = if let Some(state) = app.try_state::<crate::state::AppState>() {
        sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT name, avatar FROM characters WHERE avatar IS NOT NULL AND TRIM(avatar) != '' ORDER BY updated_at DESC LIMIT 1",
        )
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| (default_who.to_string(), None))
    } else {
        (default_who.to_string(), None)
    };
    let resolved = resolve_notification(&cfg, &lang, &who, fallback_body, true, avatar.as_deref(), Some(sample_msg));
    dispatch_resolved(&app, &cfg, &resolved, &NotifyOpen::default()).map_err(crate::error::AppError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_uses_char_and_falls_back_to_app_name() {
        let mut c = DoneNotify::default();
        assert_eq!(title_of(&c, "아리아"), "샌드캐슬");
        assert_eq!(title_of_lang(&c, "Aria", "en"), "Sandcastle");
        c.title = "💌 {{char}}에게서 답장".into();
        assert_eq!(title_of(&c, "아리아"), "💌 아리아에게서 답장");
    }

    #[test]
    fn localizes_notification_pairs_in_english() {
        assert_eq!(
            localize_pair("아리아", "아리아의 응답이 도착함", "en"),
            ("아리아".into(), "Reply from 아리아 arrived".into())
        );
        let id = proactive_notification_id("m-123");
        assert!(
            id >= 0 && id == proactive_notification_id("m-123") && id != proactive_notification_id("m-124"),
            "같은 메시지는 같은 번호"
        );
        assert_eq!(
            localize_pair("아리아", "아리아에게서 메시지가 옴", "en"),
            ("아리아".into(), "New message from 아리아".into()),
            "선톡 알림 (5-A-8)"
        );
        assert_eq!(
            localize_pair("게임 대화", "캐릭터 응답이 도착함", "en"),
            ("Game Dialogue".into(), "Character reply arrived".into())
        );
        assert_eq!(localize_pair("대필", "대필이 끝남", "ko"), ("대필".into(), "대필이 끝남".into()));
        assert_eq!(
            localize_pair("구글 드라이브", "드라이브 동기화 파일 12개를 삭제했습니다", "en"),
            ("Google Drive".into(), "Deleted 12 sync files from Google Drive".into())
        );
        assert_eq!(
            localize_pair("SillyTavern", "SillyTavern 데이터 내보내기가 완료됨", "en"),
            ("SillyTavern".into(), "SillyTavern data export completed".into())
        );
        assert_eq!(
            localize_pair("SillyTavern", "SillyTavern 가져오기 실패: 디스크 부족", "en"),
            ("SillyTavern".into(), "SillyTavern import failed: 디스크 부족".into())
        );
    }

    #[test]
    fn default_sound_settings_are_sensible() {
        let c = DoneNotify::default();
        assert_eq!(c.sound_mode, NotifySoundMode::Default);
        assert!(c.sound_path.is_none());
        assert!((c.sound_volume - 0.8).abs() < f32::EPSILON);
    }

    #[test]
    fn quiet_hours_and_kinds() {
        use crate::models::settings::QuietHours;
        let night = QuietHours {
            enabled: true,
            start: "23:00".into(),
            end: "07:00".into(),
        };
        assert!(in_quiet(&night, 23 * 60 + 30), "밤을 넘기는 구간: 23:30");
        assert!(in_quiet(&night, 3 * 60));
        assert!(!in_quiet(&night, 7 * 60), "끝 시각은 포함하지 않음");
        assert!(!in_quiet(&night, 12 * 60));
        let day = QuietHours {
            enabled: true,
            start: "13:00".into(),
            end: "14:00".into(),
        };
        assert!(in_quiet(&day, 13 * 60 + 10) && !in_quiet(&day, 14 * 60 + 1));
        assert!(
            !in_quiet(
                &QuietHours {
                    enabled: false,
                    ..night.clone()
                },
                0
            ),
            "꺼져 있으면 아님"
        );
        assert!(
            !in_quiet(
                &QuietHours {
                    enabled: true,
                    start: "아무".into(),
                    end: "07:00".into()
                },
                0
            ),
            "읽을 수 없으면 아님"
        );

        let mut cfg = DoneNotify::default();
        assert!(allowed(&cfg, NotifyKind::Reply, 0, false), "기본은 모두 켬");
        cfg.kinds.sync = false;
        assert!(!allowed(&cfg, NotifyKind::Sync, 12 * 60, true), "끈 종류는 기다리는 결과라도 안 띄움");
        cfg.quiet = night;
        assert!(!allowed(&cfg, NotifyKind::Reply, 0, false), "조용한 시간");
        assert!(allowed(&cfg, NotifyKind::Failure, 0, true), "기다리는 결과는 조용한 시간에도");
        assert!(allowed(&cfg, NotifyKind::Task, 12 * 60, false));
    }

    #[test]
    fn preview_strips_tags_and_markdown_and_truncates() {
        let raw = "<thought>내부 생각</thought><cg>smile</cg>\n**안녕!** `오늘` <updateVar>hp=10</updateVar>날씨 좋네\n> 같이 산책할래?";
        assert_eq!(preview_message(raw), "안녕! 오늘 날씨 좋네 같이 산책할래?");

        let long = "가".repeat(150);
        let p = preview_message(&long);
        assert!(p.ends_with('…'));
        assert_eq!(p.chars().count(), PREVIEW_MAX_CHARS + 1);
    }

    #[test]
    fn disguise_mode_switches_between_character_preview_and_custom_disguise() {
        let tmp = tempfile::tempdir().unwrap();
        let char_img = tmp.path().join("char.png");
        let custom_img = tmp.path().join("custom.png");
        std::fs::write(&char_img, b"png").unwrap();
        std::fs::write(&custom_img, b"png").unwrap();

        let mut cfg = DoneNotify::default();
        assert!(!cfg.disguise_mode, "기본은 일코모드 꺼짐");
        cfg.title = "새 업무 메일".into();
        cfg.disguise_body = "확인할 문서가 있습니다".into();
        cfg.icon = Some(custom_img.to_string_lossy().into_owned());

        // 일코모드 OFF: 커스텀 제목/본문/아이콘을 무시하고 캐릭터 이름·아바타·메시지 미리보기 표시
        let off = resolve_notification(
            &cfg,
            "ko",
            "아리아",
            "아리아의 응답이 도착함",
            true,
            Some(&char_img.to_string_lossy()),
            Some("<cg>happy</cg> **보고 싶었어!**"),
        );
        assert_eq!(off.title, "아리아");
        assert_eq!(off.body, "보고 싶었어!");
        assert_eq!(off.icon.as_deref(), Some(char_img.to_string_lossy().as_ref()));
        assert!(off.circle_icon);

        // 일코모드 OFF지만 메시지 정제 결과가 비어 있으면 기본 안내 문구로 폴백
        let off_empty = resolve_notification(&cfg, "ko", "아리아", "아리아의 응답이 도착함", true, None, Some("<cg>smile</cg>"));
        assert_eq!(off_empty.body, "아리아의 응답이 도착함");
        assert!(off_empty.icon.is_none());

        // 일코모드 ON: 캐릭터 사진·메시지를 숨기고 사용자 커스텀 제목·본문·아이콘 표시
        cfg.disguise_mode = true;
        let on = resolve_notification(
            &cfg,
            "ko",
            "아리아",
            "아리아의 응답이 도착함",
            true,
            Some(&char_img.to_string_lossy()),
            Some("비밀 메시지 내용"),
        );
        assert_eq!(on.title, "새 업무 메일");
        assert_eq!(on.body, "확인할 문서가 있습니다");
        assert_eq!(on.icon.as_deref(), Some(custom_img.to_string_lossy().as_ref()));
        assert!(!on.circle_icon);

        // 일코모드 ON에서 커스텀 본문이 비어 있으면 일반 완료 안내 문구 사용(메시지 유출 금지)
        cfg.disguise_body.clear();
        let on_default_body = resolve_notification(
            &cfg,
            "ko",
            "아리아",
            "아리아의 응답이 도착함",
            true,
            Some(&char_img.to_string_lossy()),
            Some("비밀 메시지 내용"),
        );
        assert_eq!(on_default_body.body, "아리아의 응답이 도착함");
        assert!(!on_default_body.body.contains("비밀"));
    }

    #[test]
    fn focus_state_suppresses_only_matching_visible_target() {
        set_notify_focus(true, Some("conv-1".into()), false);
        assert!(viewing_reply_target(ReplyTarget::Conversation("conv-1")));
        assert!(!viewing_reply_target(ReplyTarget::Conversation("conv-2")));
        assert!(!viewing_reply_target(ReplyTarget::GamePlay));

        set_notify_focus(false, Some("conv-1".into()), true);
        assert!(!viewing_reply_target(ReplyTarget::Conversation("conv-1")));
        assert!(!viewing_reply_target(ReplyTarget::GamePlay));

        set_notify_focus(true, None, true);
        assert!(viewing_reply_target(ReplyTarget::GamePlay));
        assert!(!viewing_reply_target(ReplyTarget::Conversation("conv-1")));

        set_notify_focus(false, None, false);
    }
}
