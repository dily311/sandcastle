//! 메신저 창과 대화방 창 (데스크톱, 5-I · ADR-037).
//!
//! - 메신저 창 `messenger`: 하나. 친구·채팅 목록. 이미 있으면 앞으로.
//! - 대화방 창 `chat-<대화 id>`: 같은 대화를 다시 열면 `chat-<대화 id>-2`… (같은 대화를 여러 창에 — 사용자 합의)
//! - 같은 `index.html`을 쓰고, 어떤 창인지는 시작 스크립트(`window.__SC_WINDOW__`)로 알려 준다.
//! - 크기·위치는 window-state 플러그인이 창 이름별로 기억한다.
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MESSENGER: &str = "messenger";
pub const CHAT_PREFIX: &str = "chat-";

/// 메인 창 밖의 메신저·대화방 창인가
pub fn is_messenger_window(label: &str) -> bool {
    label == MESSENGER || label.starts_with(CHAT_PREFIX)
}

/// 창 이름에 쓸 수 있는 글자만 (영숫자·`-`·`_`)
fn label_part(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// 대화방 창 이름: 처음은 `chat-<id>`, 이미 있으면 `-2`, `-3`…
pub fn chat_label(conversation_id: &str, exists: impl Fn(&str) -> bool) -> String {
    let base = format!("{CHAT_PREFIX}{}", label_part(conversation_id));
    if !exists(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|l| !exists(l)).expect("끝없는 번호 중 빈 것")
}

fn script(kind: &str, conversation_id: Option<&str>) -> String {
    let v = serde_json::json!({ "kind": kind, "conv": conversation_id });
    format!("window.__SC_WINDOW__ = {v};")
}

pub fn open_messenger(app: &AppHandle, title: &str) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(MESSENGER) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, MESSENGER, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(400.0, 640.0)
        .min_inner_size(320.0, 420.0)
        .initialization_script(script("messenger", None))
        .build()?;
    Ok(())
}

pub fn open_chat(app: &AppHandle, conversation_id: &str, title: &str) -> tauri::Result<()> {
    let label = chat_label(conversation_id, |l| app.get_webview_window(l).is_some());
    WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(380.0, 600.0)
        .min_inner_size(300.0, 360.0)
        .initialization_script(script("chat", Some(conversation_id)))
        .build()?;
    Ok(())
}

/// 메신저·대화방 창을 모두 닫는다 (메인 창이 끝날 때, 폰 기능을 끌 때)
pub fn close_all(app: &AppHandle) {
    for (label, w) in app.webview_windows() {
        if is_messenger_window(&label) {
            let _ = w.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_labels_allow_the_same_conversation_twice() {
        let taken = ["chat-c1", "chat-c1-2"];
        assert_eq!(chat_label("c1", |l| taken.contains(&l)), "chat-c1-3");
        assert_eq!(chat_label("c2", |l| taken.contains(&l)), "chat-c2");
        assert_eq!(chat_label("a b/c", |_| false), "chat-a_b_c", "창 이름에 못 쓰는 글자는 _");
        assert!(is_messenger_window("messenger") && is_messenger_window("chat-c1-2") && !is_messenger_window("main") && !is_messenger_window("widget"));
    }
}
