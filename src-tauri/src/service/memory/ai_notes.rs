//! AI 메모 (M49, `plans/m49-plan.md`): 답변을 쓰는 AI가 전환점·목표·규칙에서만 짧은 메모를 같이 남긴다.
//!
//! - 켜짐: 메모리 플러그인 + `MemorySetting.ai_notes`(기본 꺼짐) + 일반 대화 + 대화 meta `memoryNotesOff`·`memoryOff`가 아님.
//!   간단·고급 방식 모두에서. 추가 AI 호출은 없다(이미 사용자가 누른 답변 호출에 태그가 붙을 뿐).
//! - 저장: 그 AI 메시지의 meta `memoryNotes`(스와이프마다 따로, `varChanges`와 같은 자리). 지우기·숨김·분기는 메시지를 따른다.
use tauri::{AppHandle, Manager};

use crate::{
    models::{
        conversation::{Conversation, ConversationMode},
        settings::PluginSetting,
    },
    sys::{plugins, settings::SettingsState},
};

/// 메시지 meta: 이 답변이 남긴 메모
pub const META_KEY: &str = "memoryNotes";
/// 메시지 meta: 걸러져 버린 메모와 이유 (기억 탭에서 보기용, 프롬프트에는 안 넣음)
pub const DROPPED_KEY: &str = "memoryNotesDropped";
/// 대화 meta: 사용자가 직접 쓴 메모
pub const MANUAL_KEY: &str = "manualNotes";
/// 대화 meta: 이 대화만 AI 메모 끄기
pub const OFF_KEY: &str = "memoryNotesOff";

fn meta_flag(meta: Option<&serde_json::Value>, key: &str) -> bool {
    meta.and_then(|m| m.get(key)).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

/// 설정·대화만으로 판단 (앱 상태 없이 시험 가능)
pub fn enabled_with(plugin_on: bool, setting_on: bool, conv: &Conversation) -> bool {
    plugin_on
        && setting_on
        && ConversationMode::parse_or_default(&conv.mode) == ConversationMode::Chat
        && conv.host_conversation_id.is_none()
        && !meta_flag(conv.meta.as_ref(), OFF_KEY)
        && !meta_flag(conv.meta.as_ref(), "memoryOff")
}

/// 이 대화에서 AI 메모를 쓰나
pub fn enabled(app: &AppHandle, conv: &Conversation) -> bool {
    let setting_on = app
        .try_state::<SettingsState<PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|p| p.memory.ai_notes))
        .unwrap_or(false);
    enabled_with(plugins::is_enabled(app, plugins::id::MEMORY), setting_on, conv)
}
