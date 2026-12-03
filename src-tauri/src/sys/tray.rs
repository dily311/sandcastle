//! 메인 창 트레이 (데스크톱, 선톡 5-A-9 · ADR-036 추가).
//!
//! "창을 닫아도 선톡 받기"(폰 옵션 `proactiveBackground`, 선톡이 켜져 있을 때, 기본 꺼짐)가 켜져 있으면 메인 창을 닫아도 앱이 끝나지 않고 트레이에 남는다.
//! 그동안 선톡 확인 타이머(15분)가 그대로 돌고, 선톡은 OS 알림으로 온다(창이 가려져 있으므로). 스위치가 꺼지면 트레이를 치우고 예전처럼 닫으면 끝난다.
//! 메신저 PC 앱의 "닫으면 트레이로"와 같은 방식. 끝내려면 트레이 메뉴의 "종료".
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const TRAY_ID: &str = "main-tray";

/// 지금 설정에 맞게 트레이를 두거나 치운다
pub fn sync(app: &AppHandle) {
    let want = crate::service::chat::proactive::background_on(app);
    let has = app.tray_by_id(TRAY_ID).is_some();
    if want && !has {
        if let Err(e) = build(app) {
            eprintln!("[tray] 트레이를 만들지 못함: {e}");
        }
    } else if !want && has {
        let _ = app.remove_tray_by_id(TRAY_ID);
    }
}

/// 메인 창을 닫으려 할 때: 트레이로 숨길까 (켜져 있으면 true — 호출한 쪽이 닫기를 막고 창을 숨긴다)
pub fn keep_running_on_close(app: &AppHandle) -> bool {
    crate::service::chat::proactive::background_on(app)
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let is_en = app
        .try_state::<crate::sys::settings::SettingsState<crate::models::settings::AppSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.language.trim().to_ascii_lowercase()))
        .is_some_and(|l| !l.is_empty() && !l.starts_with("ko"));
    let (open_lbl, quit_lbl, tip) = if is_en {
        ("Open", "Quit", "Sandcastle — receiving proactive texts")
    } else {
        ("열기", "종료", "샌드캐슬 — 선톡 받는 중")
    };
    let open_i = MenuItem::with_id(app, "main-open", open_lbl, true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "main-quit", quit_lbl, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open_i, &quit_i])?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(tip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "main-open" => show_main(app),
            "main-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}
