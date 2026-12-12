//! 채팅 흐름: 컨텍스트 수집(ContextManager) → 프롬프트 조립(PromptManager) → AI 호출(AiService)
//!
//! 대화 화면의 한 차례(turn/peek)는 ChatStream 작업(chat_task.rs)의 Executor 안에서 실행된다.
//! 커맨드는 작업을 제출하고 결과를 기다릴 뿐이고, ChatManager는 작업 상태를 바꾸지 않는다.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::Result;
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

use serde_json::{json, Map, Value};

use crate::{
    db::{
        chat_ui,
        conversation::{get_character, get_conversation, get_persona, resolve_conv_persona},
    },
    error::AppError,
    models::{
        ai_service::{ChatContext, ContextRequest, DialogueDoneEvent, GenerationType, PromptMessage, PromptRequest, StreamPayload},
        character_image::CharacterImage,
        conversation::{ChatTurn, ConversationMode, Message, MessageInput},
        regex::{RegexPlacement, RegexTarget},
        settings::AppSetting,
    },
    service::{
        ai::{AiRequest, AiResponse, AiService},
        chat::{
            chat_images::{image_rules, sanitize_cg_tags, strip_cg_tags, FEATURE_KEY as IMAGES_FEATURE},
            context_manager::{is_hidden, ContextManager},
            phone::{self as phone_sides, Side},
            regex_processor::{RegexMacros, RegexProcessor},
        },
        prompt::PromptManager,
    },
    state::AppState,
    sys::settings::SettingsState,
};

const EVENT_DIALOGUE_DONE: &str = "chat:dialogue:done";

use crate::service::prompt::prompt_manager::{DEFAULT_CONTEXT_LIMIT, DEFAULT_WORLD_INFO_RATIO, HISTORY_FETCH_LIMIT};

pub struct ChatRequest {
    pub(crate) api_profile_id: String,
    /// 폰의 기본 API를 따라갈 때 폰 설정의 모델 (ADR-020)
    pub(crate) model: Option<String>,
    pub(crate) preset_id: String,
    phone_mode_prompt: String,
    /// 전역 추론 강도 (5-E-29-3): 자물쇠를 풀어 둔 대화가 쓴다
    reasoning_effort: Option<String>,
}

/// AI가 읽고 바꿀 대화 변수 정의 (5-F-4-4, ADR-029): 상태창·변수 플러그인과 그 안의 "AI 변수" 스위치가 켜졌고
/// 캐릭터에 AI에게 보이는 정의가 있을 때만. 아니면 빈 목록 (프롬프트·태그 읽기 모두 하지 않음)
async fn ai_var_defs(app: &AppHandle, db: &crate::db::conn::DbPool, character_id: &str) -> Vec<crate::models::conversation::VarDef> {
    if !crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::STATUS) {
        return vec![];
    }
    let on = app
        .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.status.ai_vars))
        .unwrap_or(false);
    if !on || character_id.is_empty() {
        return vec![];
    }
    let defs = crate::db::conversation::get_character_var_defs(db, character_id).await.unwrap_or_default();
    if super::vars::any_visible(&defs) {
        defs
    } else {
        vec![]
    }
}

/// 전역 변수 ({{getglobalvar::x}}, ADR-029): 슬래시 `/setglobalvar`가 쓰는 플러그인 설정 `quickReply.globals`
fn with_global_vars(app: &AppHandle, ctx: &mut crate::models::ai_service::ChatContext) {
    let globals = app
        .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.quick_reply.globals.clone()))
        .unwrap_or_default();
    if let serde_json::Value::Object(m) = &mut ctx.extra_data {
        m.insert("globalVariables".into(), serde_json::json!(globals));
    }
}

/// 폰 대화면 폰 플러그인의 기본 API·프리셋을 앱 기본값보다 앞에 둔다 (대화에 고른 값이 가장 먼저)
pub(crate) fn phone_defaults(app: &AppHandle, mode: &str, req: &mut ChatRequest) {
    if mode != "phone" {
        return;
    }
    let Some(state) = app.try_state::<SettingsState<crate::models::settings::PluginSetting>>() else {
        return;
    };
    let Ok(p) = state.0.lock().map(|s| s.phone.clone()) else { return };
    if let Some(id) = p.api_profile_id.filter(|s| !s.is_empty()) {
        req.api_profile_id = id;
        req.model = Some(p.model.trim().to_string()).filter(|m| !m.is_empty());
    }
    if let Some(id) = p.preset_id.filter(|s| !s.is_empty()) {
        req.preset_id = id;
    }
}

/// SNS(SNS·X·인터넷)의 API (M47-3): SNS에 고른 것 → 폰 기본 → 앱 기본
pub(crate) fn sns_defaults(app: &AppHandle, req: &mut ChatRequest) {
    phone_defaults(app, "phone", req);
    let Some(state) = app.try_state::<SettingsState<crate::models::settings::PluginSetting>>() else {
        return;
    };
    let Ok(s) = state.0.lock().map(|s| s.sns.clone()) else { return };
    if let Some(id) = s.api_profile_id.filter(|s| !s.is_empty()) {
        req.api_profile_id = id;
        req.model = Some(s.model.trim().to_string()).filter(|m| !m.is_empty());
    }
}

/// 대화에서 고른 모델 (ADR-020). 대화에 API 프로필이 정해져 있을 때만 쓴다 — 앱 기본 API를 따라가는 대화에는 모델 이름이 딸려 있지 않다
/// 읽기 모드인 대화는 AI 응답을 만들지 않는다 — 보내기·다시 생성·이어 쓰기·스와이프·대필·/gen (5-E-6-2, ADR-031)
pub(crate) fn reject_read_mode(conv: &crate::models::conversation::Conversation) -> std::result::Result<(), AppError> {
    if conv.read_mode {
        return Err(AppError::validation("읽기 모드인 대화 — 채팅 모드로 바꾼 뒤 생성할 수 있음", None));
    }
    Ok(())
}

/// 추론 강도 (ADR-028): 대화에 값이 있으면(자물쇠) 그것 — "auto"로 잠근 대화도 전역을 따르지 않는다 —, 없으면 전역.
/// "auto"·빈 값 = 프리셋·공급자 기본 (None)
fn conv_effort(meta: Option<&Value>, global: Option<&str>) -> Option<String> {
    let locked = meta.and_then(|m| m.get("reasoningEffort")).and_then(Value::as_str).map(str::trim);
    locked.or(global.map(str::trim)).filter(|s| !s.is_empty() && *s != "auto").map(str::to_string)
}

/// 대화에 고정된 모델 (API 프로필과 독립적으로 저장됨)
fn conv_model(conv: &crate::models::conversation::Conversation) -> Option<String> {
    conv.model.clone().filter(|m| !m.trim().is_empty())
}

/// 게임 플레이가 쓸 모델 (ADR-020).
/// - 플레이에 API를 정하고 모델도 골랐으면 그 모델
/// - 플레이가 앱 기본 API를 따라가면(또는 정한 API가 앱 기본 API와 같으면) 앱에서 고른 모델 — 대화와 같은 규칙
/// - 다른 API를 정해 두고 모델을 안 골랐으면 그 API의 기본 모델(None)
///
/// 앱에서 고른 모델을 빼먹으면 기본 모델이 비어 있는 프로필(예: Vertex)은 모델 이름 없이 불려 404가 난다.
pub fn game_model(session_api: Option<&str>, session_model: Option<String>, global_api: &str, global_model: Option<String>) -> Option<String> {
    let picked = |m: Option<String>| m.filter(|m| !m.trim().is_empty());
    match session_api.filter(|s| !s.is_empty()) {
        Some(api) => picked(session_model).or_else(|| if api == global_api { picked(global_model) } else { None }),
        None => picked(global_model),
    }
}

/// 대화에 고정된 모델이 없을 때 쓸 전역/폰 기본 모델
fn fallback_model(_conv: &crate::models::conversation::Conversation, model: &Option<String>) -> Option<String> {
    model.clone()
}

pub fn current_conv_request(state: &SettingsState<AppSetting>) -> Result<ChatRequest> {
    let guard = state.0.lock().map_err(|_| AppError::internal("settings lock poisoned"))?;
    Ok(ChatRequest {
        api_profile_id: guard.selected_api_profile.clone().unwrap_or_default(),
        // 전역 모델 (5-E-29-3). 폰은 phone_defaults가 폰 설정의 것으로 바꾼다
        model: guard.selected_model.clone().filter(|m| !m.trim().is_empty()),
        preset_id: guard.selected_preset.clone(),
        phone_mode_prompt: crate::service::app_prompts::phone_mode(),
        reasoning_effort: guard.reasoning_effort.clone(),
    })
}

/// 프롬프트에 들어가기 전 정규식 적용. 치환된 이번 입력을 돌려준다.
/// - 이번 입력(깊이 0): 저장용 + 프롬프트용 (저장 시 append_message가 적용한 것과 같은 결과)
/// - 대화 기록: 이미 저장용이 적용된 상태라 프롬프트용만 (깊이 = 최근부터 1, 2, …)
/// - 월드인포: 저장되지 않으므로 둘 다
fn apply_prompt_regex(regex: &RegexProcessor, context: &mut ChatContext, message: &str, message_targets: &[RegexTarget]) -> String {
    if regex.is_empty() {
        return message.to_string();
    }
    let both = [RegexTarget::Stored, RegexTarget::Prompt];
    let n = context.history.len();
    for (i, item) in context.history.iter_mut().enumerate() {
        if let Some(placement) = RegexPlacement::for_role(&item.role) {
            item.content = regex.apply(&item.content, placement, &[RegexTarget::Prompt], Some(n - i));
        }
    }
    for entry in context.world_info.iter_mut() {
        entry.content = regex.apply(&entry.content, RegexPlacement::WorldInfo, &both, None);
    }
    regex.apply(message, RegexPlacement::UserInput, message_targets, Some(0))
}

/// 캐릭터 이미지 코어 플러그인 (sys::plugins)
fn images_feature_on(app: &AppHandle) -> bool {
    crate::sys::plugins::is_enabled(app, IMAGES_FEATURE)
}

struct LoadedCharacterImages {
    /// AI 컨텍스트(`{{img_keys}}`)에 보낼 현재 선택 버전(또는 기본) 에셋
    prompt: Vec<CharacterImage>,
    /// 응답 `<cg>키</cg>` 검증용: 현재 선택 버전을 우선하고, 없는 키워드는 기본("") 에셋으로 폴백
    resolvable: Vec<CharacterImage>,
}

/// 메인 캐릭터의 감정 = 이 대화에서 AI에게 보내는 에셋 키 (다인봇 지시의 `{{char_emotions}}`, 보내기의 `enrich_context`와 같은 규칙)
pub(super) async fn char_emotion_keys(
    app: &AppHandle,
    db: &crate::db::conn::DbPool,
    settings: &SettingsState<AppSetting>,
    conv: &crate::models::conversation::Conversation,
    other: &crate::service::chat::phone::Side,
) -> Vec<String> {
    let Some(cid) = other.character_id() else { return vec![] };
    if !(conv.images_enabled && images_feature_on(app)) {
        return vec![];
    }
    let Ok(loaded) = load_enabled_images(app, db, cid).await else { return vec![] };
    let prompt = if settings.0.lock().map(|s| s.cg_group_variants).unwrap_or(false) {
        crate::service::chat::chat_images::group_variants(loaded.prompt)
    } else {
        loaded.prompt
    };
    prompt.into_iter().map(|i| i.key).collect()
}

async fn load_enabled_images(app: &AppHandle, db: &crate::db::conn::DbPool, character_id: &str) -> Result<LoadedCharacterImages> {
    if character_id.is_empty() {
        return Ok(LoadedCharacterImages {
            prompt: vec![],
            resolvable: vec![],
        });
    }
    let base = crate::commands::character_image::app_data_dir(app)?;
    let rows = crate::db::character_image::get_character_images(db, character_id, true).await?;
    // 캐릭터가 고른 에셋 폴더만 AI 컨텍스트에 보낸다 (미선택 시 기본 = 하위 폴더 없는 루트 에셋만)
    let version = crate::db::character_image::get_asset_version(db, character_id).await?;
    let all: Vec<CharacterImage> = rows.into_iter().map(|r| CharacterImage::from_row(r, &base)).collect();
    Ok(partition_version_images(&all, version.as_deref()))
}

fn partition_version_images(all: &[CharacterImage], version: Option<&str>) -> LoadedCharacterImages {
    let prompt: Vec<CharacterImage> = all.iter().filter(|i| in_version(&i.folder, version)).cloned().collect();
    let has_version = version.map(str::trim).is_some_and(|v| !v.is_empty());
    if !has_version {
        return LoadedCharacterImages {
            resolvable: prompt.clone(),
            prompt,
        };
    }
    let mut resolvable = prompt.clone();
    for img in all.iter().filter(|i| i.folder.trim().is_empty()) {
        if !resolvable
            .iter()
            .any(|p| p.key.eq_ignore_ascii_case(&img.key) || p.key.to_lowercase() == img.key.to_lowercase())
        {
            resolvable.push(img.clone());
        }
    }
    LoadedCharacterImages { prompt, resolvable }
}

/// 고른 에셋 버전/폴더(None = 기본, 즉 하위 폴더가 없는 루트 에셋만)에 속하는지 판별
fn in_version(folder: &str, version: Option<&str>) -> bool {
    match version.map(str::trim).filter(|v| !v.is_empty()) {
        None => folder.trim().is_empty(),
        Some(v) => folder.trim().eq_ignore_ascii_case(v),
    }
}

mod context_preview;
mod game_chat;
mod special_turns;
#[cfg(test)]
mod tests;

pub use context_preview::{compute_context_usage, preview_prompt};
pub(crate) use context_preview::{compute_prompt_cache_diag, count_prompt_parts, fixed_prefix_hash, fixed_prefix_part_hashes, post_chat_sources};
use context_preview::{enrich_context, recall_setup, EnrichedContext};
pub use game_chat::GameChatTarget;
pub(crate) use game_chat::LAST_GAME_PROMPT;
#[cfg(test)]
use special_turns::{quiet_prompt, raw_prompt};

pub struct ChatManager;

// =======================================
// 대화 화면의 한 차례 (보내기 / 이어쓰기 / 다시 생성)
// =======================================

/// 한 차례의 종류
pub enum TurnKind {
    Meet {
        from: String,
        operation_id: String,
    },
    /// 사용자 입력을 저장하고 응답을 만든다. 입력이 비었으면 저장 없이 이어서 응답 (이어쓰기)
    /// 두 번째 값은 붙인 이미지 경로 (글 없이 이미지만 보내도 됨)
    /// 세 번째 값: 대필을 거친 글이면 true (사용자 메시지 meta.ghost)
    Send(String, Vec<String>, bool),
    /// 실시간 통화. 재시도에서 이미 저장한 발화는 None이다.
    VoiceCall {
        text: Option<String>,
        id: Option<String>,
    },
    /// 마지막 AI 메시지를 다시 만든다. `swipe`면 스와이프로 쌓고, 아니면 스와이프를 버리고 바꾼다.
    /// `extra`: 이번 생성에만 붙이는 지시 ("지시와 함께 다시 생성")
    /// `auto`: 자동 재생성(3-B-4)이 낸 것이면 묶은 메시지·시도 횟수 — 그 메시지가 바뀌었으면 만들지 않고, 멈추면 받은 글을 버린다
    Regenerate {
        swipe: bool,
        extra: Option<String>,
        auto: Option<super::rewrite::AutoCtx>,
    },
    /// 이미 저장된 마지막 사용자 메시지에 응답한다 (보내기 작업을 다시 시도할 때: 입력은 첫 시도에 저장됨)
    Reply,
    /// 엔진 지연 답장(ADR-036 추가): 지연 타이머가 만료된 뒤 이미 저장된 사용자 메시지들에 답한다 (추가 deliverAt 숨김 없음)
    DelayedReply,
    /// 마지막 AI 메시지에 이어 쓴다 ("이어서 응답 받기", 5-E-26). 빈 보내기(`Send("")`)는 이어 쓰지 않고 새 AI 메시지를 만든다
    Continue,
    /// 캐릭터가 먼저 말을 건다 (선톡, 5-A-7). 사용자 입력 없이 폰 생활감 규칙 대신 선톡 규칙으로 응답 하나.
    /// `deliver_at`: 미리 쓰는 선톡(5-A-6-3) — 그 시각의 폰 시계·일과로 쓰고 그때까지 숨긴다
    Proactive {
        deliver_at: Option<i64>,
    },
}

fn is_call_reply(m: &Message) -> bool {
    m.meta.as_ref().and_then(|v| v.pointer("/info/voiceCall")).and_then(Value::as_bool) == Some(true)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn meta_obj(meta: &Option<Value>) -> Map<String, Value> {
    meta.as_ref().and_then(Value::as_object).cloned().unwrap_or_default()
}

/// 다시 생성(스와이프): 기존 내용을 첫 스와이프로 보존하고 새 응답을 뒤에 쌓는다
fn push_swipe(old: &Message, content: &str, info: &Value, images: &Value) -> Value {
    let mut m = meta_obj(&old.meta);
    let old_lint = m.remove("lint"); // 새 응답의 linter 결과는 저장한 뒤 따로 넣는다 (원본의 것은 스와이프에 보관)
    let old_vars = m.remove("varChanges"); // AI 변수 몫도 스와이프마다 (5-F-4-4)
    let old_notes = m.remove("memoryNotes"); // AI 메모도 스와이프마다 (M49)
    let old_dropped = m.remove("memoryNotesDropped");
    m.remove("rewriteNote");
    let mut swipes = m.get("swipes").and_then(Value::as_array).cloned().unwrap_or_default();
    if swipes.is_empty() {
        let mut first = Map::new();
        if let Some(i) = m.get("info") {
            first.insert("info".into(), i.clone());
        }
        if let Some(i) = m.get("images") {
            first.insert("images".into(), i.clone());
        }
        if let Some(l) = old_lint {
            first.insert("lint".into(), l);
        }
        if let Some(v) = old_vars {
            first.insert("varChanges".into(), v);
        }
        if let Some(v) = old_notes {
            first.insert("memoryNotes".into(), v);
        }
        if let Some(v) = old_dropped {
            first.insert("memoryNotesDropped".into(), v);
        }
        swipes.push(json!({ "content": old.content, "meta": first, "createdAt": old.created_at, "updatedAt": old.updated_at }));
    }
    let t = now_ms();
    swipes.push(json!({ "content": content, "meta": { "info": info, "images": images }, "createdAt": t, "updatedAt": t }));
    m.insert("swipeId".into(), json!(swipes.len() - 1));
    m.insert("swipes".into(), Value::Array(swipes));
    m.insert("info".into(), info.clone());
    m.insert("images".into(), images.clone());
    Value::Object(m)
}

/// 이어쓰기로 받은 글을 원래 글 뒤에 붙인다. 문장이 끝난 자리(마침표·따옴표 등) 바로 뒤에 공백 없이 이어 오면 한 칸 띄운다.
/// 단어 중간에서 끊긴 글은 그대로 붙인다 (공급자는 보통 필요한 공백을 스스로 넣는다)
fn join_continue(old: &str, add: &str) -> String {
    let ends_sentence = old
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '…' | '"' | '”' | '\'' | '’' | '」' | '』' | ')' | '*' | '~'));
    let starts_bare = add.chars().next().is_some_and(|c| !c.is_whitespace());
    if ends_sentence && starts_bare {
        format!("{old} {add}")
    } else {
        format!("{old}{add}")
    }
}

/// 이어쓰기: 마지막 AI 메시지 뒤에 붙인 글을 지금 보고 있는 스와이프에도 반영한다.
/// 생성 정보는 이번 것으로, 쓴 그림은 앞의 것 뒤에 더한다. 앞 조각 기준이던 linter 결과는 위치가 맞지 않아 지운다
fn continue_meta(old: &Message, joined: &str, info: &Value, added: &[crate::models::character_image::ChatImageRef]) -> Value {
    let mut m = meta_obj(&old.meta);
    m.remove("lint");
    m.remove("rewriteNote");
    let mut images = m.get("images").and_then(Value::as_array).cloned().unwrap_or_default();
    images.extend(added.iter().filter_map(|r| serde_json::to_value(r).ok()));
    let images = Value::Array(images);
    let sid = m.get("swipeId").and_then(Value::as_u64);
    if let Some(s) = sid.and_then(|i| m.get_mut("swipes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i as usize))) {
        s["content"] = json!(joined);
        s["updatedAt"] = json!(now_ms());
        if !s["meta"].is_object() {
            s["meta"] = json!({});
        }
        s["meta"]["info"] = info.clone();
        s["meta"]["images"] = images.clone();
        if let Some(sm) = s["meta"].as_object_mut() {
            sm.remove("lint");
        }
    }
    m.insert("info".into(), info.clone());
    m.insert("images".into(), images);
    Value::Object(m)
}

/// 다시 생성(처음부터): 스와이프를 버리고 내용만 바꾼다. 숨김·챕터 같은 표시는 남긴다
fn replace_meta(old: &Message, info: &Value, images: &Value) -> Value {
    let mut m = meta_obj(&old.meta);
    m.remove("swipes");
    m.remove("swipeId");
    m.remove("reasoning");
    m.remove("lint");
    m.remove("rewriteNote");
    m.remove("varChanges");
    m.remove("memoryNotes");
    m.remove("memoryNotesDropped");
    m.insert("info".into(), info.clone());
    m.insert("images".into(), images.clone());
    Value::Object(m)
}

/// 지시 글 정리: 앞뒤 공백을 자르고 비면 없음, 1000자까지
pub fn clean_extra(e: &str) -> Option<String> {
    let t: String = e.trim().chars().take(MAX_EXTRA_CHARS).collect();
    (!t.is_empty()).then_some(t)
}

pub const MAX_EXTRA_CHARS: usize = 1000;

impl ChatManager {
    /// 대화 화면의 한 차례. 메시지 저장까지 여기서 끝낸다 (프론트는 결과만 반영).
    /// - 캐릭터·페르소나·프리셋·API는 대화에 저장된 값, 없으면 앱 설정의 선택값
    /// - channel이 있으면 응답 조각을 그대로 흘려보낸다 (저장되는 최종본은 정규식·<cg> 정리 후)
    /// - 취소되면 받은 데까지 저장한다 (info.cancelled = true). 받은 게 없으면 취소 오류
    /// - task_id: 새로 저장하는 사용자 메시지의 meta.taskId (다시 시도할 때 입력을 두 번 저장하지 않게)
    #[allow(clippy::too_many_arguments)]
    pub async fn turn(
        &self,
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        settings: &SettingsState<AppSetting>,
        conversation_id: &str,
        kind: TurnKind,
        channel: Option<Channel<StreamPayload>>,
        cancel: &CancellationToken,
        task_id: Option<&str>,
    ) -> Result<ChatTurn> {
        // 이어 쓰기는 빈 보내기 + "이어 쓰기" 표시로 다룬다 (아래에서 이어 붙일 메시지를 찾는다)
        let voice_call = matches!(kind, TurnKind::VoiceCall { .. });
        let mut call_id = None;
        let mut meeting = None;
        let (kind, continue_last) = match kind {
            TurnKind::VoiceCall { text, id } => {
                call_id = id;
                (text.map_or(TurnKind::Reply, |t| TurnKind::Send(t, vec![], false)), false)
            }
            TurnKind::Meet { from, operation_id } => {
                crate::sys::plugins::require(app, crate::sys::plugins::id::PHONE)?;
                if let Some(reply) = crate::service::timeline::meeting_reply(&mut *db.acquire().await?, &from, conversation_id, &operation_id).await? {
                    return Ok(ChatTurn {
                        user: None,
                        assistant: Some(reply),
                        delayed_until: None,
                    });
                }
                meeting = Some((from, operation_id));
                (TurnKind::Send(String::new(), vec![], false), false)
            }
            TurnKind::Continue => (TurnKind::Send(String::new(), vec![], false), true),
            k => (k, false),
        };
        let conv = match get_conversation(db, conversation_id).await {
            Ok(c) => c,
            Err(sqlx::Error::RowNotFound) => return Err(AppError::not_found("대화를 찾을 수 없음").into()),
            Err(e) => return Err(AppError::from(e).into()),
        };
        reject_read_mode(&conv)?;
        let route_revision = if matches!(&kind, TurnKind::Proactive { .. }) {
            crate::service::timeline::validate_route(db, conversation_id, false).await?;
            Some(
                sqlx::query_scalar::<_, i64>("SELECT revision FROM proactive_routes WHERE room=?")
                    .bind(conversation_id)
                    .fetch_one(db)
                    .await?,
            )
        } else {
            None
        };
        let mut fallback = current_conv_request(settings)?;
        phone_defaults(app, &conv.mode, &mut fallback);
        if voice_call {
            if conv.mode != "phone" {
                return Err(AppError::validation("폰 대화에서만 통화할 수 있습니다", None).into());
            }
            let greeting = matches!(&kind, TurnKind::Send(text, ..) if text.trim().is_empty());
            if greeting {
                crate::service::timeline::validate_route(db, conversation_id, true).await?;
                let last = chat_ui::last_message(db, conversation_id).await.map_err(AppError::from)?;
                if !last.is_some_and(|m| super::proactive::matches_invite(m.meta.as_ref(), call_id.as_deref().unwrap_or_default(), m.created_at, now_ms())) {
                    return Err(AppError::validation("수신 전화가 만료되었거나 이미 처리됐습니다", None).into());
                }
            }
            fallback.phone_mode_prompt = "You are on a live voice call. Reply directly in character in one or two natural spoken sentences. Only output what you say, without speaker labels, narration, messages, stickers, tags, or actions. Respond now.".into();
            if greeting {
                fallback.phone_mode_prompt.push_str(
                    " You called first and the other person just picked up. Greet them and say why you called, naturally drawing on the conversation.",
                );
            }
        }
        let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
        if conv.character_id.is_empty() {
            return Err(AppError::validation("캐릭터가 지워진 대화", None).into());
        }
        let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
        let persona = get_persona(db, &persona_id).await.map_err(AppError::from)?;
        // 프리셋: 대화 → 캐릭터 기본 → 앱 설정
        let preset_id = conv
            .prompt_preset_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| fallback.preset_id.clone());
        // 프리셋이 고친 유틸 프롬프트 (ADR-030: 프리셋 > 전역 > 기본)
        let preset_prompts = crate::service::app_prompts::PresetPrompts::load(db, &preset_id).await;

        // 나/상대: 캐릭터 폰이면 주인 캐릭터와 연락처, 아니면 페르소나와 캐릭터
        let (me, other, swap_sides) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;
        let regex = RegexProcessor::load(
            db,
            Some(&conv.character_id),
            Some(&preset_id),
            RegexMacros {
                char_name: other.name.clone(),
                user_name: me.name.clone(),
            },
        )
        .await?;

        // 새 사용자 입력은 API 검사·회상·응답 생성보다 먼저 저장한다 (중간에 실패·취소돼도 보낸 메시지는 남는다)
        let mut user_msg = None;
        if let TurnKind::Send(text, images, ghost) = &kind {
            let clean = super::illust::strip(text.trim());
            if !clean.is_empty() || !images.is_empty() {
                let stored = regex.apply(&clean, RegexPlacement::UserInput, &[RegexTarget::Stored], Some(0));
                let saved = chat_ui::push_message(
                    db,
                    MessageInput {
                        conversation_id: conversation_id.to_string(),
                        seq: 0,
                        role: "user".into(),
                        name: Some(me.name.clone()),
                        content: stored,
                        character_id: None,
                        meta: Some({
                            let mut meta = json!({ "sender": { "type": "user", "name": me.name, "id": me.id, "kind": me.kind } });
                            if let Some(id) = task_id {
                                meta["taskId"] = json!(id);
                            }
                            if !images.is_empty() {
                                meta["attachments"] = json!(images);
                            }
                            if voice_call {
                                meta["voiceCall"] = json!(true);
                                meta["voiceCallId"] = json!(call_id);
                            }
                            if *ghost {
                                meta["ghost"] = json!(true);
                            }
                            meta
                        }),
                    },
                )
                .await
                .map_err(AppError::from)?;
                user_msg = Some(saved);
            }
        }

        let api_profile_id = conv
            .api_profile_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()))
            .ok_or_else(|| AppError::validation("API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None))?;
        // 폰 생활감 (5-A-5, ADR-036): 기능이 켜져 있고 상대 캐릭터에 일과가 있을 때만
        let ahead_minutes = match &kind {
            TurnKind::Proactive { deliver_at: Some(at) } => ((at - now_ms()) / 60_000).max(0) as u32,
            _ => 0,
        };
        // 답장 반응은 늘 켜짐 (일과가 있을 때 지금 상태로 늦게·읽씹·이모지). 일과는 스케줄 기능이 켜져 있을 때만 (ADR-038)
        let is_phone_conv = matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone);
        let turn_sched = context_preview::load_turn_schedule_state(app, db, &conv, &me, &other, is_phone_conv).await;
        let schedule_wm = turn_sched.schedule_wm;
        let schedule_rule = turn_sched.schedule_rule.clone();
        let appointment_rule = turn_sched.appointment_rule.clone();
        // AI 메모 (M49): 메모리 플러그인 + 설정 + 일반 대화일 때만 규칙을 주고 태그를 뗀다
        let notes_on = crate::service::memory::ai_notes::enabled(app, &conv);
        let life = super::phone_life::load(
            db,
            is_phone_conv && !voice_call,
            (&me.kind, &me.id),
            (&other.kind, &other.id),
            turn_sched.life_sched.clone(),
            ahead_minutes,
        )
        .await;

        // 다시 생성할 대상
        let target = match kind {
            TurnKind::Regenerate { .. } => {
                let last = chat_ui::last_message(db, conversation_id).await.map_err(AppError::from)?;
                match last {
                    Some(m) if m.role == "assistant" => {
                        if is_call_reply(&m) {
                            return Err(AppError::validation("통화 기록은 다시 생성할 수 없습니다", None).into());
                        }
                        if let TurnKind::Regenerate { auto: Some(a), .. } = &kind {
                            if !a.matches(&m) {
                                return Err(AppError::validation("다시 쓸 메시지가 바뀌어 자동 재생성을 멈춤", None).into());
                            }
                        }
                        Some(m)
                    }
                    _ => return Err(AppError::validation("다시 만들 AI 메시지가 없음", None).into()),
                }
            }
            TurnKind::Send(..)
            | TurnKind::Meet { .. }
            | TurnKind::VoiceCall { .. }
            | TurnKind::Reply
            | TurnKind::DelayedReply
            | TurnKind::Continue
            | TurnKind::Proactive { .. } => None,
        };
        // AI 변수 (5-F-4-4): 다시 만들면 그 메시지가 바꾼 몫을 먼저 되돌린 값이 기준 (프롬프트에도 그 값)
        let var_defs = ai_var_defs(app, db, &conv.character_id).await;
        let stored_vars = super::vars::current_vars(conv.meta.as_ref());
        let mut base_vars = stored_vars.clone();
        if let Some(old) = &target {
            super::vars::revert(&mut base_vars, &super::vars::changes_of(old.meta.as_ref()));
        }
        // 이어 쓰기 (5-E-26): "이어서 응답 받기"일 때만 마지막(숨기지 않은) AI 메시지 뒤에 이어 붙인다.
        // 빈 보내기는 이어 붙이지 않고 사용자 메시지 없이 새 AI 메시지를 만든다. 이어 붙일 AI 메시지가 없으면 새로 만든다
        let continue_of = if continue_last {
            chat_ui::last_message(db, conversation_id)
                .await
                .map_err(AppError::from)?
                .filter(|m| m.role == "assistant" && !is_call_reply(m) && !is_hidden(m.meta.as_ref()))
        } else {
            None
        };

        let mut context = ContextManager
            .build_context(
                db,
                ContextRequest {
                    conversation_id: conversation_id.to_string(),
                    character_id: conv.character_id.clone(),
                    persona_id: persona_id.clone(),
                    history_limit: HISTORY_FETCH_LIMIT,
                },
            )
            .await?;
        with_global_vars(app, &mut context);
        if swap_sides {
            phone_sides::apply_sides(&mut context, &me, &other);
        }
        let proactive = matches!(kind, TurnKind::Proactive { .. });
        // 미리 쓰는 선톡: 보일 시각의 폰 시계로 ({{phone_time}} 등)
        let deliver_at = match &kind {
            TurnKind::Proactive { deliver_at } => *deliver_at,
            _ => None,
        };
        if let Some(at) = deliver_at {
            let base = context
                .phone_clock
                .clone()
                .unwrap_or_else(|| crate::service::prompt::prompt_manager::current_phone_clock().2);
            context.phone_clock = super::phone_life::shift_clock(&base, (at - now_ms()) / 60_000).or(Some(base));
        }
        // 폰 메신저 부가 기능 규칙 (5-K, ADR-039): 송금·이모티콘. 폰 대화에서만 (정적 규칙 → system_rules)
        let phone_mode = is_phone_conv && !voice_call;
        if phone_mode {
            let stickers = super::phone_extras::sticker_names(app, conv.meta.as_ref());
            context.system_rules.push(super::phone_extras::rule(&other.name, &me.name, &stickers));
            context
                .system_rules
                .extend(phone_sides::group_rule(conv.meta.as_ref(), &me, &other, &preset_prompts));
            // AI가 채팅방에 초대 (기본 꺼짐): 부를 수 있는 사람이 있을 때만
            if super::phone_room::ai_invite_enabled(app) {
                context
                    .system_rules
                    .extend(super::phone_room::invite_rule(db, &conv, &other.name, &preset_prompts).await);
            }
        }
        let stamp_times = is_phone_conv && super::phone_times::enabled();
        if is_phone_conv {
            // 지금 폰 시각 (매 분 바뀜 → 대화 뒤 꼬리). 미리 쓰는 선톡은 위에서 보일 시각으로 옮겨 둠
            let clock = context
                .phone_clock
                .clone()
                .unwrap_or_else(crate::service::prompt::prompt_manager::current_phone_datetime);
            context.dynamic_rules.push(super::phone_extras::clock_rule(&clock, &other.name, &me.name));
            // 메신저 보낸 시각 (M61): 기록마다 [HH:MM], 날짜가 바뀌면 날짜 줄 (폰 시계를 고정하면 없음)
            if stamp_times {
                context.system_rules.push(crate::service::app_prompts::phone_message_times(&preset_prompts));
            }
        }
        // 시간·일과·상태에 따라 매 턴/매 분 변하는 규칙은 프롬프트 앞부분 캐시를 깨지 않도록 dynamic_rules(대화 뒤 꼬리)에 넣는다
        match &life {
            Some(l) if proactive => {
                // 마지막이 답하지 않은 내 말(몰래 보내기 등)인가 (5-K-1)
                let user_waiting = context.history.last().is_some_and(|h| h.role == "user");
                context
                    .dynamic_rules
                    .push(super::phone_life::proactive_rule(l, &other.name, &me.name, user_waiting))
            }
            Some(l) => context.dynamic_rules.push(super::phone_life::rule(l, &other.name, &me.name)),
            None if proactive => return Err(AppError::validation("선톡은 폰 대화의 캐릭터 연락처에만", None).into()),
            None => {}
        }
        if let Some(r) = &schedule_rule {
            context.dynamic_rules.push(r.clone());
        }
        // 생활감이 꺼진 폰 대화도 스케줄 기능이 켜졌으면 지금 하는 일을 안다
        if let Some(r) = turn_sched.phone_status_rule(phone_mode, life.is_some()) {
            context.dynamic_rules.push(r);
        }
        if let Some(r) = &appointment_rule {
            context.dynamic_rules.push(r.clone());
        }
        if notes_on {
            context
                .dynamic_rules
                .push(crate::service::memory::ai_notes::rule(&other.name, &me.name, &preset_prompts));
            // 저장할 때 뗀 메모 태그를 대화 기록의 답변에 다시 붙인다 (모델이 메모 쓰는 모습을 보고 따라 하게)
            crate::service::memory::ai_notes::attach_to_history(db, &conv.id, &mut context.history).await;
        }

        // 이번에 보낼 사용자 입력: 새로 쓴 것, 또는 (다시 생성일 때) 기록의 마지막 사용자 메시지
        let mut input_id = user_msg.as_ref().map(|m| m.id.clone());
        let (input, already_stored, generation_type) = match (&kind, &target) {
            (TurnKind::Send(text, images, _), _) => {
                // 위에서 이미 DB에 저장했으면 history 끝에 들어있으므로 중복 방지를 위해 꺼낸다
                if input_id.is_some() && context.history.last().is_some_and(|h| h.role == "user" && h.message_id == input_id) {
                    context.history.pop();
                }
                let t = user_msg
                    .as_ref()
                    .map(|m| m.content.clone())
                    .unwrap_or_else(|| super::illust::strip(text.trim()));
                context.user_images = images.clone();
                let gt = if continue_of.is_some() {
                    GenerationType::Continue
                } else {
                    GenerationType::Normal
                };
                (t, user_msg.is_some(), gt)
            }
            (TurnKind::Regenerate { swipe, .. }, Some(t)) => {
                // 읽씹(seenOnly) 메시지는 ContextManager가 이미 history에서 뺐으므로 pop하면 마지막 사용자 메시지가 지워진다
                let seen_only = t
                    .meta
                    .as_ref()
                    .and_then(|m| m.pointer("/info/seenOnly"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !is_hidden(t.meta.as_ref()) && !seen_only {
                    context.history.pop();
                }
                let input = match context.history.last() {
                    Some(h) if h.role == "user" => match context.history.pop() {
                        Some(h) => {
                            input_id = h.message_id;
                            context.user_images = h.images;
                            h.content
                        }
                        None => String::new(),
                    },
                    _ => String::new(),
                };
                (input, true, if *swipe { GenerationType::Swipe } else { GenerationType::Regenerate })
            }
            (TurnKind::Reply | TurnKind::DelayedReply, _) => match context.history.last() {
                Some(h) if h.role == "user" => {
                    let h = context.history.pop().expect("방금 확인한 마지막 기록");
                    input_id = h.message_id;
                    context.user_images = h.images;
                    (h.content, true, GenerationType::Normal)
                }
                _ => return Err(AppError::validation("응답할 사용자 메시지가 없음 (이미 응답했을 수 있음)", None).into()),
            },
            (TurnKind::Proactive { .. }, _) => (String::new(), true, GenerationType::Normal),
            _ => unreachable!(),
        };

        // 자동 회상 (3-C-5): 켜져 있을 때만. 프롬프트 창에 든 메시지는 메모·플러그인 블록이 history에 끼기 전에 계산한다
        // 고급 기억 (P4): 요약된 원문을 먼저 빼야 회상 창이 실제로 보낼 history 기준이 된다
        let mut memory_summary = context_preview::apply_memory_summary(Some(app), db, &conv, &preset_id, &preset_prompts, &mut context).await;
        let recall_plan = recall_setup(app, db, &conv, &kind, &target, &context, &preset_id).await;

        let EnrichedContext {
            scene,
            images,
            auto_image,
            summary_use,
            memory_static_hash,
            mut memory_static_ids,
            note_texts,
        } = enrich_context(
            Some(app),
            db,
            settings,
            &conv,
            &fallback,
            &other,
            Some(preset_id.as_str()),
            &preset_prompts,
            &var_defs,
            &base_vars,
            target.as_ref().map(|t| t.id.as_str()),
            &mut context,
        )
        .await?;
        let summary_use = summary_use.and_then(|u| serde_json::to_value(&u).ok());
        // A transition is a normal host turn with no synthetic user message. Do not
        // immediately bounce back into the messenger or replay a previously delivered text.
        let previous = target.as_ref().or(continue_of.as_ref()).and_then(|m| m.meta.as_ref());
        // The phone room the user met from. A regenerated meeting reply keeps the same source.
        let meeting_from = meeting.as_ref().map(|(from, _)| from.clone()).or_else(|| {
            target.as_ref()?;
            previous?.pointer("/info/meeting").and_then(Value::as_str).map(str::to_owned)
        });
        let meeting_turn = meeting_from.is_some();
        let already_sent = previous.is_some_and(|m| m.get("phoneDeliveries").is_some());
        let scene = scene.filter(|_| !voice_call && !proactive && !meeting_turn && !already_sent);
        if let Some(mode) = &scene {
            context.dynamic_rules.push(mode.rule(&preset_prompts));
        }
        context_preview::push_memory_summary(&mut memory_summary, &mut context);
        // 커뮤니티 플러그인의 프롬프트 블록 (6-D-5). prompt.modify 플러그인이 돌고 있을 때만 화면에 묻고, 늦으면 없이 보낸다
        let plugin_prompt = if crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::COMMUNITY) {
            use crate::service::community::prompt_hook;
            let answers = prompt_hook::ask(conversation_id, Some(&conv.character_id), &input, |r| {
                app.emit(prompt_hook::REQUEST_EVENT, r).is_ok()
            })
            .await;
            prompt_hook::apply(&mut context, answers)
        } else {
            vec![]
        };

        // regex는 위에서 미리 불러왔음 (사용자 메시지 저장과 프롬프트 적용에 공용)

        // 기억 그래프 동적 회상 (5-P-3, 5-P-7, 5-P-9, ADR-042):
        // - recall::context_query(입력 + 최근 메시지 4개, 월드인포 키워드처럼) + 공용 질의 임베딩 캐시(embed_query_for_turn) + 사용자 임계값(mg_cfg.thresholds)을 연결한다.
        // - 재생성(Regenerate) 시 이전 회상 hits를 재사용해 중복 임베딩·recall_count 중복 증가를 막는다.
        // - 정적 기억 앞부분(Prefix Cache)을 깨지 않도록 현재 입력 직전 user 역할 턴으로 주입한다.
        let mut graph_used_tokens = 0usize;
        let mut graph_recalled_msg_ids: std::collections::HashSet<String> = context
            .phone_link
            .as_ref()
            .map(|block| block.sources.iter().cloned().collect())
            .unwrap_or_default();
        let graph_recall_meta = if crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::MEMORY_GRAPH) {
            let query_input = match already_stored {
                true => regex.apply(&input, RegexPlacement::UserInput, &[RegexTarget::Prompt], Some(0)),
                false => {
                    let stored = regex.apply(&input, RegexPlacement::UserInput, &[RegexTarget::Stored], Some(0));
                    regex.apply(&stored, RegexPlacement::UserInput, &[RegexTarget::Prompt], Some(0))
                }
            };

            // 재생성/스와이프 시 이전 응답의 memoryGraphRecall.hits 재사용
            let reuse_graph_hits: Option<Vec<crate::service::memory_graph::recall::GraphRecallHit>> = match (&kind, &target) {
                (TurnKind::Regenerate { .. }, Some(t)) => t
                    .meta
                    .as_ref()
                    .and_then(|m| m.pointer("/info/memoryGraphRecall/hits"))
                    .and_then(|v| serde_json::from_value(v.clone()).ok()),
                _ => None,
            };

            let (mg_cfg, mem_cfg) = app
                .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
                .and_then(|s| s.0.lock().ok().map(|p| (p.memory_graph.clone(), p.memory.clone())))
                .unwrap_or_default();

            // 맥락 회상 (M76): 입력 + 최근 메시지 몇 개(AI 답 포함)를 훑어 거기 나온 말에 맞는 기억을 떠올린다
            let recent: Vec<&str> = {
                let mut r: Vec<&str> = context
                    .history
                    .iter()
                    .rev()
                    .filter(|h| h.source.is_none() && (h.role == "user" || h.role == "assistant"))
                    .take(crate::service::memory_graph::recall::CONTEXT_SCAN_MESSAGES)
                    .map(|h| h.content.as_str())
                    .collect();
                r.reverse();
                r
            };
            let built_query = crate::service::memory_graph::recall::context_query(&query_input, &recent);
            if reuse_graph_hits.is_none() && built_query.is_none() {
                serde_json::to_value(&crate::service::memory_graph::recall::GraphRecallMeta {
                    status: "skipped".into(),
                    reason: Some("short".into()),
                    hits: vec![],
                    tokens: 0,
                })
                .ok()
            } else {
                let graph_query = built_query.unwrap_or(query_input);
                let store = app.try_state::<Arc<crate::service::memory::store::MemoryStore>>();

                // 임베딩 공급자가 설정되어 있고 memory.db에 해당 모델의 node_vectors가 있으면 질의 임베딩 계산 (캐시 공용)
                let (mut resolved_model_key, mut resolved_query_vec): (Option<String>, Option<Vec<f32>>) = (None, None);
                if reuse_graph_hits.is_none() {
                    if let (Some(st), Ok(prof_id)) = (store.as_deref(), crate::service::memory::check_config(&mem_cfg)) {
                        let ai = app.state::<Arc<AiService>>();
                        let tasks = app.state::<Arc<crate::task::TaskManager>>();
                        if let Ok(profile) = ai.load_profile(&prof_id).await {
                            let mk = crate::service::memory::model_key(&profile, &mem_cfg);
                            let has_vectors = match st.pool_if_exists().await {
                                Ok(Some(pool)) => sqlx::query_scalar::<_, i64>("SELECT 1 FROM node_vectors WHERE model_key = ? AND kind = 'node' LIMIT 1")
                                    .bind(&mk)
                                    .fetch_optional(&pool)
                                    .await
                                    .ok()
                                    .flatten()
                                    .is_some(),
                                _ => false,
                            };
                            if has_vectors {
                                if let Ok(vec) =
                                    crate::service::memory::recall::embed_query_for_turn(&ai, &tasks, &mem_cfg, &prof_id, &mk, &graph_query, cancel).await
                                {
                                    resolved_model_key = Some(mk);
                                    resolved_query_vec = Some(vec);
                                }
                            }
                        }
                    }
                }

                let mut visible = graph_recalled_msg_ids.clone();
                visible.extend(context.history.iter().filter_map(|h| h.message_id.clone()));
                memory_static_ids.extend(crate::service::memory::knowledge::covered_nodes(db, &visible).await?);
                match crate::service::memory_graph::recall::recall_for_turn_with_options(
                    db,
                    store.as_deref().map(|s| s.as_ref()),
                    resolved_model_key.as_deref(),
                    resolved_query_vec.as_deref(),
                    conversation_id,
                    &graph_query,
                    &memory_static_ids,
                    &mg_cfg.thresholds,
                    crate::service::memory_graph::recall::DEFAULT_TOP_K,
                    crate::service::memory_graph::recall::DEFAULT_RECALL_BUDGET_TOKENS,
                    &preset_prompts,
                    reuse_graph_hits.as_deref(),
                    &note_texts,
                )
                .await
                {
                    Ok(mut out) => {
                        if let Some(block) = out.block {
                            // 근거 원문 인용 (P7): 지금 글 기준, 근거가 이미 history에 원문으로 있으면 붙이지 않음 (API 호출 없음)
                            let window: std::collections::HashSet<String> = context.history.iter().filter_map(|h| h.message_id.clone()).collect();
                            let quoted = crate::service::memory_graph::quotes::attach(
                                db,
                                &block,
                                std::mem::take(&mut out.meta.hits),
                                &window,
                                mg_cfg.recall_quotes,
                                crate::service::memory_graph::recall::DEFAULT_RECALL_BUDGET_TOKENS,
                                context.char_name.as_deref().unwrap_or_default(),
                                context.user_name.as_deref().unwrap_or_default(),
                            )
                            .await;
                            let block = quoted.block;
                            out.meta.hits = quoted.hits;
                            out.meta.tokens += quoted.added_tokens as u32;
                            graph_used_tokens = out.meta.tokens as usize;
                            graph_recalled_msg_ids.extend(out.recalled_source_message_ids);
                            context.history.push(crate::models::ai_service::HistoryItem {
                                images: vec![],
                                role: "user".into(),
                                content: block,
                                source: Some(crate::models::ai_service::PromptSource::of("memory_graph")),
                                message_id: None,
                            });
                        }
                        serde_json::to_value(&out.meta).ok()
                    }
                    Err(e) => {
                        eprintln!("[memory_graph] 동적 회상 실패: {e}");
                        None
                    }
                }
            }
        } else {
            None
        };

        // 지난 대화 떠올리기 (ADR-015): 기억 그래프와 합산 예산 폴백 (5-P-7 2.1) —
        // 그래프가 일부 토큰만 썼으면 남은 예산(>= 150) 안에서 원문 청크 폴백을 허용하되, 이미 회상된 노드의 근거 메시지는 제외한다.
        let recall_meta = match recall_plan {
            Some(plan) => {
                let remaining_budget = (plan.cfg.recall_tokens as usize).saturating_sub(graph_used_tokens);
                if graph_used_tokens > 0 && remaining_budget < 150 {
                    None
                } else {
                    let query_input = match already_stored {
                        true => regex.apply(&input, RegexPlacement::UserInput, &[RegexTarget::Prompt], Some(0)),
                        false => {
                            let stored = regex.apply(&input, RegexPlacement::UserInput, &[RegexTarget::Stored], Some(0));
                            regex.apply(&stored, RegexPlacement::UserInput, &[RegexTarget::Prompt], Some(0))
                        }
                    };
                    let query_tail = plan
                        .last_assistant
                        .as_deref()
                        .map(|t| regex.apply(t, RegexPlacement::AiOutput, &[RegexTarget::Prompt], Some(1)));
                    let (tasks, ai, store) = (
                        app.state::<Arc<crate::task::TaskManager>>(),
                        app.state::<Arc<AiService>>(),
                        app.state::<Arc<crate::service::memory::store::MemoryStore>>(),
                    );
                    let mut cfg_eff = plan.cfg.clone();
                    if graph_used_tokens > 0 {
                        cfg_eff.recall_tokens = remaining_budget.max(100) as u32;
                    }
                    let mut exclude_window = plan.window.clone();
                    exclude_window.extend(graph_recalled_msg_ids.iter().cloned());
                    let out = crate::service::memory::recall::recall(crate::service::memory::recall::RecallParams {
                        db,
                        store: &store,
                        ai: &ai,
                        tasks: &tasks,
                        cfg: &cfg_eff,
                        profile: &plan.profile,
                        conversation_id,
                        character_id: &conv.character_id,
                        input: &query_input,
                        last_assistant: query_tail.as_deref(),
                        window_ids: &exclude_window,
                        reuse: plan.reuse.as_deref(),
                        chat_cancel: cancel,
                    })
                    .await;
                    if let Some(block) = out.block {
                        context.history.push(crate::models::ai_service::HistoryItem {
                            images: vec![],
                            role: "user".into(),
                            content: block,
                            source: Some(crate::models::ai_service::PromptSource::of("recall")),
                            message_id: None,
                        });
                    }
                    serde_json::to_value(&out.meta).ok()
                }
            }
            None => None,
        };

        // 이번 생성에만 붙이는 지시 (코어 "지시와 함께 다시 생성"): 입력 바로 앞에 user 역할로, 회상 블록 뒤. 저장하는 글에는 들어가지 않는다
        let regen_extra = match &kind {
            TurnKind::Regenerate { extra: Some(e), .. } => clean_extra(e),
            _ => None,
        };
        if let Some(e) = &regen_extra {
            context.history.push(crate::models::ai_service::HistoryItem {
                images: vec![],
                role: "user".into(),
                content: format!("[Instructions for this response]\n{e}"),
                source: Some(crate::models::ai_service::PromptSource::of("regen_extra")),
                message_id: None,
            });
        }

        if let Some(from) = &meeting_from {
            // Always carry the exchange from the room they met from, whatever the link settings are.
            let exchange = match get_conversation(db, from).await {
                Ok(room) if room.host_conversation_id.as_deref() == Some(conversation_id) => super::link::block_for(
                    db,
                    &room,
                    super::scene::MEETING_RECENT,
                    super::scene::MEETING_BUDGET,
                    false,
                    None,
                    &preset_prompts,
                )
                .await
                .ok()
                .flatten(),
                _ => None,
            };
            super::scene::apply_meeting(&mut context, exchange.map(|b| b.text), &preset_prompts);
        }

        // 새 입력은 위에서 이미 저장됨 — 프롬프트용 정규식만 적용한다
        let mut prompt_input = apply_prompt_regex(&regex, &mut context, &input, &[RegexTarget::Prompt]);
        if stamp_times {
            let current = input_id.as_deref().map(|id| (&mut prompt_input, Some(id)));
            super::phone_times::stamp_history(db, &mut context.history, current).await;
        }

        // 응답 받기 (조각을 모아 두면 취소돼도 받은 데까지 저장할 수 있다)
        let gen_started = now_ms();
        let mut received = String::new();
        let streaming = channel.is_some();
        // AI 메모 태그 (M49)는 받는 동안에도 보이지 않게. 최종 후처리와 같은 스캐너라 숨긴 것 = 뗄 것
        let mut note_filter = notes_on.then(crate::service::memory::note_scanner::NoteScanner::new);
        let mut scene_filter = scene.as_ref().map(|m| super::scene::Filter::new(matches!(m, super::scene::Mode::Phone(_))));
        let outcome = {
            let mut sink = |delta: &str| {
                received.push_str(delta);
                if let Some(ch) = &channel {
                    let chunk = match note_filter.as_mut() {
                        Some(f) => f.push(delta),
                        None => delta.to_string(),
                    };
                    let chunk = match scene_filter.as_mut() {
                        Some(f) => f.push(&chunk),
                        None => chunk,
                    };
                    if !chunk.is_empty() {
                        let _ = ch.send(StreamPayload { chunk });
                    }
                }
            };
            self.generate_with(
                app,
                db,
                api_profile_id.clone(),
                conv_model(&conv).or_else(|| fallback_model(&conv, &fallback.model)),
                conv_effort(conv.meta.as_ref(), fallback.reasoning_effort.as_deref()),
                Some(preset_id.clone()),
                context,
                prompt_input,
                generation_type,
                cancel,
                streaming,
                &mut sink,
            )
            .await
        };
        if let Some(ch) = &channel {
            let mut rest = note_filter.as_mut().map(|f| f.finish()).unwrap_or_default();
            if let Some(mut filter) = scene_filter {
                rest = filter.push(&rest) + &filter.finish();
            }
            if !rest.is_empty() {
                let _ = ch.send(StreamPayload { chunk: rest });
            }
        }
        #[allow(clippy::type_complexity)]
        let (raw, model, finish_reason, cached_tokens, output_tokens, prompt, cancelled, input_tokens, cache_write_tokens): (
            String,
            String,
            Option<String>,
            Option<u64>,
            Option<u64>,
            Option<PromptMessage>,
            bool,
            Option<u64>,
            Option<u64>,
        ) = match outcome {
            Ok((
                AiResponse {
                    content,
                    model,
                    finish_reason,
                    cached_tokens,
                    output_tokens,
                    input_tokens,
                    cache_write_tokens,
                    ..
                },
                prompt,
            )) => (
                content,
                model,
                finish_reason,
                cached_tokens,
                output_tokens,
                Some(prompt),
                false,
                input_tokens,
                cache_write_tokens,
            ),
            // 사용자가 멈추면 받은 데까지 저장하지만, 자동 재생성이 멈춘 것은 버린다 (반쯤 쓴 글이 스와이프로 쌓이면 안 됨)
            Err(_) if cancel.is_cancelled() && !received.trim().is_empty() && !matches!(kind, TurnKind::Regenerate { auto: Some(_), .. }) => {
                (received, String::new(), None, None, None, None, true, None, None)
            }
            Err(e) => return Err(e),
        };

        // AI 메모 태그 (M49): 사용자 정규식보다 먼저 원문에서 뗀다(스트리밍과 같은 스캐너). 사용자가 멈춘 답변의 메모는 남기지 않는다
        let (raw, note_tags) = if notes_on {
            let (c, tags) = crate::service::memory::ai_notes::take_tags(&raw);
            (c, if cancelled { vec![] } else { tags })
        } else {
            (raw, vec![])
        };
        let complete = !cancelled && !cancel.is_cancelled() && !is_truncated(finish_reason.as_deref());
        let mut split = if scene.is_some() {
            super::scene::split(&raw, phone_mode)
        } else {
            super::scene::Split {
                story: raw,
                ..Default::default()
            }
        };
        for text in &mut split.texts {
            text.body = regex
                .apply(&text.body, RegexPlacement::AiOutput, &[RegexTarget::Stored], Some(0))
                .trim()
                .to_owned();
        }
        split.texts.retain(|t| !t.body.is_empty());
        let raw = split.story;
        let result = regex.apply(&raw, RegexPlacement::AiOutput, &[RegexTarget::Stored], Some(0));
        // <image> 그림 프롬프트는 본문에서 빼서 meta에 (자동 생성이 꺼져 있어도 태그는 지운다)
        let (result, auto_image_prompt) = take_image_tag(&result);
        // AI 변수 태그 (5-F-4-4): 본문에서 떼고 정의로 걸러 바뀔 몫으로
        let (result, var_tags) = if var_defs.is_empty() {
            (result, vec![])
        } else {
            super::vars::take_tags(&result)
        };
        let var_changes = super::vars::plan(&var_defs, &base_vars, &var_tags);
        let auto_image_prompt = auto_image_prompt.filter(|_| auto_image);
        let (content, used_images) = sanitize_cg_tags(&result, &images);
        // 폰 생활감 태그 (5-A-5): 읽씹·반응·호감 변화. 새 응답(보내기·답 받기)에서만 지연을 건다
        // 일과 고치기 태그 (5-J-5): 옵션이 켜졌을 때만 떼고 적용 (다인봇은 여러 사람 태그 지원)
        let (content, schedule_edits) = if turn_sched.schedule_edit_enabled {
            super::schedule_edit::take_tags_multi(&content)
        } else {
            (content, vec![])
        };
        // 약속 태그 (5-O-6-3): 옵션이 켜졌을 때만 떼고, 응답을 저장한 뒤 약속으로
        let (content, new_appointments) = if appointment_rule.is_some() {
            super::appointments::take_tags_with_who(&content)
        } else {
            (content, vec![])
        };
        let content = if stamp_times { super::phone_times::strip_echo(&content) } else { content };
        // 송금 받기·돌려주기 태그 (5-K-2): 폰 대화에서만
        let (content, transfer_action) = if phone_mode {
            super::phone_extras::take_tags(&content)
        } else {
            (content, super::phone_extras::TransferAction::None)
        };
        // AI가 채팅방에 초대 (기본 꺼짐): `<invite>이름</invite>`은 본문에 두고(화면은 "초대했어요" 줄) 멤버만 늘린다
        if phone_mode && super::phone_room::ai_invite_enabled(app) {
            let names = super::phone_room::invite_names(&content);
            if let Err(e) = super::phone_room::apply_invites(db, &conv, &names).await {
                eprintln!("[phone-invite] 채팅방 초대 실패: {e}");
            }
        }
        // 선톡은 답이 아니라서 지연·읽음·반응이 없다 (태그는 떼기만)
        let delayed_reply = matches!(kind, TurnKind::DelayedReply);
        let new_reply = target.is_none() && continue_of.is_none() && !proactive;
        let (content, life_choice) = match &life {
            Some(_) => {
                let (c, choice) = super::phone_life::take_tags(&content);
                (c, (!proactive).then_some(choice))
            }
            None => (content, None),
        };
        // 읽씹(<seen/>) 또는 이모지 단독 반응(글 없음)은 빈 말풍선·빈 미리보기를 남기지 않도록 seenOnly로 표시한다
        let hide_as_seen_only = life_choice
            .as_ref()
            .is_some_and(|c| c.seen_only || (content.is_empty() && c.reaction.is_some()));
        // 메시지 linter (3-B, ADR-014): 정규식·태그 정리 뒤, 저장 직전. 읽씹/단독 반응의 빈 글에는 걸지 않는다
        let (content, lint_meta) = if hide_as_seen_only {
            (content, None)
        } else {
            super::lint::apply_to_response(app, &content, &me.name, is_truncated(finish_reason.as_deref()))
        };
        // 자동 재생성 (3-B-4): linter가 걸었고 켜져 있으면 다음 시도가 필요하다 — 응답이 취소된 것에는 이어가지 않는다
        let (attempts_done, auto_info) = match &kind {
            TurnKind::Regenerate { auto: Some(a), .. } => (a.attempt, Some(json!({ "attempt": a.attempt, "max": a.max, "rules": a.rules }))),
            _ => (0, None),
        };
        // 이어쓰기에는 자동 재생성을 걸지 않는다 (다시 만들면 이어 붙이기 전의 글까지 바뀐다)
        let rewrite_cfg = if voice_call || cancelled || continue_of.is_some() {
            None
        } else {
            super::rewrite::enabled_for(app, &conv)
        };
        // 자동 재생성의 금지어·반복 오류는 linter와 무관하게 독립 검사해 meta.lint에 남긴다
        let lint_meta = match &rewrite_cfg {
            Some(cfg) if cfg.banned => match super::lint::rewrite_banned_finding(&content, &cfg.banned_words) {
                Some(f) => Some(super::lint::with_finding(lint_meta, &content, f)),
                None => lint_meta,
            },
            _ => lint_meta,
        };
        let lint_meta = match &rewrite_cfg {
            Some(cfg) if cfg.stuck => {
                let already_has_stuck = lint_meta.as_ref().and_then(|m| m.get("findings")).and_then(Value::as_array).is_some_and(|arr| {
                    arr.iter()
                        .any(|f| f.get("rule").and_then(Value::as_str) == Some("stuck") && !f.get("fixed").and_then(Value::as_bool).unwrap_or(false))
                });
                if already_has_stuck {
                    lint_meta
                } else {
                    match super::lint::rewrite_stuck_finding(&content, is_truncated(finish_reason.as_deref())) {
                        Some(f) => Some(super::lint::with_finding(lint_meta, &content, f)),
                        None => lint_meta,
                    }
                }
            }
            _ => lint_meta,
        };
        let rewrite_pending = rewrite_cfg.and_then(|cfg| super::rewrite::decide(&cfg, lint_meta.as_ref(), attempts_done));
        // 이어쓰기: linter 결과의 위치는 이어 붙인 조각 기준이라 합친 글과 맞지 않는다 — 고친 글은 쓰고 결과 표시는 남기지 않는다
        let lint_meta = if continue_of.is_some() { None } else { lint_meta };
        let info = json!({
            "apiProfileId": api_profile_id,
            "presetId": preset_id,
            "model": model,
            "genStarted": gen_started,
            "genFinished": now_ms(),
            "finishReason": finish_reason,
            "cachedTokens": cached_tokens,
            "inputTokens": input_tokens,
            "cacheWriteTokens": cache_write_tokens,
            "outputTokens": output_tokens,
            // 캐시가 이어지는지 다음에 비교할 고정 앞부분 지문 (전체 + 블록별)
            "prefixHash": prompt.as_ref().map(fixed_prefix_hash),
            "prefixPartHashes": prompt.as_ref().map(fixed_prefix_part_hashes),
            "staticMemoryHash": memory_static_hash,
            "cancelled": cancelled,
            "pluginPrompt": plugin_prompt,
            "memoryRecall": recall_meta,
            "memoryGraphRecall": graph_recall_meta,
            "summary": summary_use,
            "memorySummary": memory_summary,
            "regenExtra": regen_extra,
            "rewrite": auto_info,
            "rewritePending": rewrite_pending,
        });
        let images_json = serde_json::to_value(&used_images).unwrap_or(Value::Array(vec![]));
        let mut info = info;
        if let Some(super::scene::Mode::Phone(destination)) = &scene {
            if split.meet && complete && !hide_as_seen_only && !content.trim().is_empty() {
                info["sceneSuggestion"] = json!({"action": "meet", "conversationId": destination});
            }
        }
        if let Some(from) = &meeting_from {
            info["meeting"] = json!(from);
        }
        if voice_call {
            info["voiceCall"] = json!(true);
            info["voiceCallId"] = json!(call_id);
        }
        if let (Some(_l), Some(_choice)) = (&life, &life_choice) {
            if new_reply && !cancelled {
                let now = now_ms();
                // 엔진이 이미 도착 시각까지 기다렸다가 생성(DelayedReply)했거나 즉시 생성한 경우 모두 지금 읽음 처리.
                // (과거처럼 미래 deliverAt으로 응답을 숨기지 않는다 — ADR-036 추가)
                let _ = delayed_reply;
                info["readAt"] = json!(now);
            }
            if hide_as_seen_only {
                info["seenOnly"] = json!(true);
            }
        }
        if !schedule_edits.is_empty() {
            let first_now = schedule_edits.iter().find_map(|e| {
                e.now.as_ref().map(|(a, _, u)| match &e.who {
                    Some(w) => format!("{w}: {a} ~{u}"),
                    None => format!("{a} ~{u}"),
                })
            });
            let any_week = schedule_edits.iter().any(|e| e.week.is_some());
            info["scheduleEdit"] = json!({
                "now": first_now,
                "week": any_week,
            });
        }
        if proactive {
            crate::service::timeline::validate_route(db, conversation_id, false).await?;
            info["proactive"] = json!(true);
            info["routeRevision"] = json!(route_revision);
            if let Some(at) = deliver_at.filter(|at| *at > now_ms()) {
                info["deliverAt"] = json!(at);
            }
        }

        // Store the transition and both sides of a split reply atomically. Never hold
        // this lock while generating text or invoking a provider.
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.map_err(AppError::from)?;
        if let Some((from, op)) = &meeting {
            if let Some(reply) = crate::service::timeline::meeting_reply(&mut tx, from, conversation_id, op).await? {
                return Ok(ChatTurn {
                    user: None,
                    assistant: Some(reply),
                    delayed_until: None,
                });
            }
            if content.trim().is_empty() {
                return Err(AppError::validation("일반 대화에서 이어갈 응답이 비어 있습니다", None).into());
            }
            crate::service::timeline::transition_in(&mut tx, from, conversation_id, "").await?;
        }
        let mut content = content;
        let mut deliveries = vec![];
        if !split.texts.is_empty() {
            if complete && rewrite_pending.is_none() && crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::PHONE) {
                let mut defaults = None;
                super::phone_extras::apply_room_defaults(app, "persona", &persona_id, &mut defaults);
                deliveries = super::story_phone::address(&mut tx, &conv, &persona_id, defaults, &split.texts).await?;
            }
            if deliveries.is_empty() {
                // Keep the generated words visible if the sender or the destination is uncertain.
                for text in split.texts {
                    if !content.is_empty() {
                        content.push('\n');
                    }
                    if let Some(name) = text.from {
                        content.push_str(&format!("[{name}] "));
                    }
                    content.push_str(&text.body);
                }
            } else if content.trim().is_empty() {
                content = "📱".into();
            }
        }
        let mut assistant = match (&target, &continue_of) {
            (None, Some(old)) => {
                let joined = join_continue(&old.content, &content);
                let meta = continue_meta(old, &joined, &info, &used_images);
                crate::db::conversation::update_message(&mut *tx, &old.id, &joined, &Some(meta))
                    .await
                    .map_err(AppError::from)?;
                crate::db::conversation::touch_conversation(&mut *tx, conversation_id)
                    .await
                    .map_err(AppError::from)?;
                chat_ui::get_message(&mut *tx, &old.id).await.map_err(AppError::from)?
            }
            (None, None) => chat_ui::push_message_in(
                &mut tx,
                MessageInput {
                    conversation_id: conversation_id.to_string(),
                    seq: 0,
                    role: "assistant".into(),
                    name: Some(other.name.clone()),
                    content: content.clone(),
                    character_id: other.character_id().map(str::to_string),
                    meta: Some(json!({
                        "sender": { "type": "assistant", "name": other.name, "id": other.id, "kind": other.kind },
                        "info": info,
                        "images": images_json,
                    })),
                },
            )
            .await
            .map_err(AppError::from)?,
            (Some(old), _) => {
                let swipe = matches!(kind, TurnKind::Regenerate { swipe: true, .. });
                let meta = if swipe {
                    push_swipe(old, &content, &info, &images_json)
                } else {
                    replace_meta(old, &info, &images_json)
                };
                crate::db::conversation::update_message(&mut *tx, &old.id, &content, &Some(meta))
                    .await
                    .map_err(AppError::from)?;
                crate::db::conversation::touch_conversation(&mut *tx, conversation_id)
                    .await
                    .map_err(AppError::from)?;
                chat_ui::get_message(&mut *tx, &old.id).await.map_err(AppError::from)?
            }
        };
        if let Some((from, op)) = &meeting {
            crate::service::timeline::remember_meeting(&mut tx, from, conversation_id, op, &assistant.id).await?;
        }
        let sent = super::story_phone::deliver(&mut tx, &mut assistant, deliveries, split.parted).await?;
        tx.commit().await.map_err(AppError::from)?;
        for (room, msg) in sent {
            let _ = app.emit(
                EVENT_DIALOGUE_DONE,
                DialogueDoneEvent {
                    conversation_id: room.id.clone(),
                    full_message: msg.content,
                    images: vec![],
                },
            );
            crate::service::summary::hooks::after_response(app, &room, &api_profile_id, &preset_id);
            crate::service::memory_graph::hooks::after_response(app, &room, &api_profile_id, &preset_id);
        }
        if let Some(prompt) = prompt {
            if let Ok(v) = serde_json::to_value(&prompt) {
                chat_ui::save_prompt(db, &assistant.id, &v).await.map_err(AppError::from)?;
            }
        }
        // AI의 송금 받기·돌려주기 (5-K-2): 내 마지막 대기 송금에
        if let Err(err) = super::phone_extras::apply_action(db, conversation_id, transfer_action).await {
            eprintln!("[phone] 송금 상태를 바꾸지 못함: {err}");
        }
        // AI가 정한 약속 (5-O-6-3): 실패해도 응답은 그대로
        let default_sched_key = turn_sched.other_key.as_deref().unwrap_or(&other.id);
        for (who, at, title) in &new_appointments {
            let Some(target_key) = turn_sched.resolve_person_key(who.as_deref(), default_sched_key) else {
                continue;
            };
            let input = crate::models::appointment::AppointmentInput {
                id: None,
                character_id: target_key.to_string(),
                persona_id: me.id.clone(),
                at: *at,
                title: title.clone(),
                status: "planned".into(),
                source: "ai".into(),
                conversation_id: Some(conversation_id.to_string()),
            };
            if let Err(err) = crate::db::appointment::upsert_appointments(db, &input).await {
                eprintln!("[schedule] 약속을 적지 못함: {err}");
            }
        }
        // AI 일과 고치기 (5-J-5): 오늘 잠깐 바꾸기, 주간 일과(이전 일과 보관). 다인봇은 who로 대상 지정
        for e in &schedule_edits {
            if turn_sched.is_multi && e.who.is_none() && turn_sched.participants.len() != 1 {
                continue;
            }
            let fallback_key = if turn_sched.is_multi {
                turn_sched.participants.first().map(|p| p.key.as_str()).unwrap_or(default_sched_key)
            } else {
                default_sched_key
            };
            let Some(person_key) = super::schedule_edit::resolve_target_key(e.who.as_deref(), &turn_sched.participants, fallback_key) else {
                continue;
            };
            // 이 대화방 몫 일과가 있으면 그것을 고친다 (M97-12)
            let target_key = crate::db::phone::schedule_key_in(db, person_key, Some(&turn_sched.host))
                .await
                .unwrap_or_else(|_| person_key.to_string());
            let target_key = target_key.as_str();
            if let Some((activity, busy, until)) = &e.now {
                if let Some(o) = super::schedule_edit::override_of(activity, *busy, until, schedule_wm, now_ms()) {
                    if let Err(err) = crate::db::phone::set_phone_schedule_override(db, target_key, Some(&o)).await {
                        eprintln!("[schedule] 오늘 일과를 바꾸지 못함: {err}");
                    }
                }
            }
            if let Some(week) = &e.week {
                if let Err(err) = crate::db::phone::replace_phone_schedules_keep_prev(db, target_key, week).await {
                    eprintln!("[schedule] 주간 일과를 바꾸지 못함: {err}");
                }
            }
        }
        // 폰 생활감 (5-A-5): 이모지 반응은 내 마지막 말에 (실패해도 응답은 그대로)
        if let (Some(_), Some(choice)) = (&life, &life_choice) {
            if let Some(emoji) = &choice.reaction {
                if let Err(e) = super::phone_life::react_last_user(db, conversation_id, emoji, info.get("readAt").and_then(Value::as_i64)).await {
                    eprintln!("[phone-life] 반응을 남기지 못함: {e}");
                }
            }
        }
        // AI 변수 (5-F-4-4): 바뀐 몫을 메시지(지금 스와이프)에 남기고 대화 변수에 적용. 다시 만든 경우 앞 몫은 이미 되돌렸다.
        // 이어 쓰기는 앞 몫 뒤에 더한다
        let var_meta = if var_defs.is_empty() {
            None
        } else {
            let mut all = match &continue_of {
                Some(old) if target.is_none() => super::vars::changes_of(old.meta.as_ref()),
                _ => vec![],
            };
            all.extend(var_changes.iter().cloned());
            let mut after = base_vars.clone();
            super::vars::apply(&mut after, &var_changes);
            if let Some(patch) = super::vars::meta_patch(&stored_vars, &after) {
                chat_ui::patch_conversation_meta(db, conversation_id, &patch).await.map_err(AppError::from)?;
            }
            Some(serde_json::to_value(&all).unwrap_or(Value::Array(vec![])))
        };
        // AI 메모 (M49): 이 답변 앞까지의 메모로 걸러서 지금 스와이프에. 이어 쓰기는 앞 몫 뒤에 더한다
        let notes_meta = if note_tags.is_empty() {
            None
        } else {
            use crate::service::memory::ai_notes;
            let pins = ai_notes::pins_of(conv.meta.as_ref());
            let mut book = ai_notes::collect(db, &conv, Some(&assistant.id)).await.unwrap_or_default();
            let mut all = match &continue_of {
                Some(old) if target.is_none() => ai_notes::notes_of(old.meta.as_ref()),
                _ => vec![],
            };
            for n in &all {
                book.apply(n, Some(&assistant.id), Some(assistant.seq), None, &pins);
            }
            let (kept, dropped) = ai_notes::filter(&note_tags, &book, now_ms());
            all.extend(kept);
            Some((
                serde_json::to_value(&all).unwrap_or(Value::Array(vec![])),
                serde_json::to_value(&dropped).unwrap_or(Value::Array(vec![])),
            ))
        };
        if auto_image_prompt.is_some() || lint_meta.is_some() || var_meta.is_some() || notes_meta.is_some() {
            let mut meta = assistant.meta.clone().filter(Value::is_object).unwrap_or_else(|| json!({}));
            if let Some((notes, dropped)) = notes_meta {
                use crate::service::memory::ai_notes::{DROPPED_KEY, META_KEY};
                let sid = meta.get("swipeId").and_then(Value::as_u64);
                if let Some(e) = sid.and_then(|i| meta.get_mut("swipes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i as usize))) {
                    if !e["meta"].is_object() {
                        e["meta"] = json!({});
                    }
                    e["meta"][META_KEY] = notes.clone();
                    e["meta"][DROPPED_KEY] = dropped.clone();
                }
                meta[META_KEY] = notes;
                meta[DROPPED_KEY] = dropped;
            }
            if let Some(v) = var_meta {
                let sid = meta.get("swipeId").and_then(Value::as_u64);
                if let Some(e) = sid.and_then(|i| meta.get_mut("swipes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i as usize))) {
                    if !e["meta"].is_object() {
                        e["meta"] = json!({});
                    }
                    e["meta"]["varChanges"] = v.clone();
                }
                meta["varChanges"] = v;
            }
            if let Some(p) = auto_image_prompt {
                meta["autoImagePrompt"] = json!(p);
            }
            if let Some(l) = lint_meta {
                // 스와이프마다 자기 linter 결과를 가진다 (자동 재생성이 가장 나은 스와이프를 고를 때 읽음)
                let sid = meta.get("swipeId").and_then(Value::as_u64);
                if let Some(e) = sid.and_then(|i| meta.get_mut("swipes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i as usize))) {
                    e["meta"]["lint"] = l.clone();
                }
                meta["lint"] = l;
            }
            crate::db::conversation::update_message_meta(db, &assistant.id, meta)
                .await
                .map_err(AppError::from)?;
            assistant = chat_ui::get_message(db, &assistant.id).await.map_err(AppError::from)?;
        }
        // 단기 → 장기 (M74): 끝난 목표·밀려난 전환점을 장기기억으로 (AI 호출 없음)
        if !note_tags.is_empty() {
            crate::service::memory::ai_notes::move_to_memory(app, db, conversation_id).await;
        }

        let _ = app.emit(
            EVENT_DIALOGUE_DONE,
            DialogueDoneEvent {
                conversation_id: conversation_id.to_string(),
                full_message: content,
                images: used_images,
            },
        );
        // 쌓인 만큼이 되었으면 백그라운드로 요약·기억 추출 (켜져 있을 때만, 보내기를 늦추지 않음)
        crate::service::summary::hooks::after_response(app, &conv, &api_profile_id, &preset_id);
        crate::service::memory_graph::hooks::after_response(app, &conv, &api_profile_id, &preset_id);
        Ok(ChatTurn {
            user: user_msg,
            assistant: Some(assistant),
            delayed_until: None,
        })
    }

    /// 대화의 나/상대(폰 주인·연락처)를 구한다 (지연 답장 판단용)
    pub(crate) async fn phone_sides_for_conv(
        db: &crate::db::conn::DbPool,
        conv: &crate::models::conversation::Conversation,
    ) -> Result<(phone_sides::Side, phone_sides::Side), AppError> {
        if conv.character_id.is_empty() {
            return Err(AppError::validation("캐릭터가 지워진 대화", None));
        }
        let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
        let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
        let persona = get_persona(db, &persona_id).await.map_err(AppError::from)?;
        let (me, other, _) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;
        Ok((me, other))
    }

    /// 지연 답장 예약 시 사용자 메시지만 저장용 정규식을 거쳐 즉시 저장한다 (readAt 메타 포함)
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn save_deferred_user_message(
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        settings: &SettingsState<AppSetting>,
        conv: &crate::models::conversation::Conversation,
        me: &phone_sides::Side,
        text: &str,
        attachments: &[String],
        ghost: bool,
        read_at: i64,
    ) -> Result<Message, AppError> {
        let mut fallback = current_conv_request(settings).map_err(crate::commands::chat::into_app_error)?;
        phone_defaults(app, &conv.mode, &mut fallback);
        let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
        let preset_id = conv
            .prompt_preset_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| fallback.preset_id.clone());
        let (_, other) = Self::phone_sides_for_conv(db, conv).await?;
        let regex = RegexProcessor::load(
            db,
            Some(&conv.character_id),
            Some(&preset_id),
            RegexMacros {
                char_name: other.name,
                user_name: me.name.clone(),
            },
        )
        .await?;
        let stripped = super::illust::strip(text.trim());
        let stored = regex.apply(&stripped, RegexPlacement::UserInput, &[RegexTarget::Stored], Some(0));
        let mut meta = json!({
            "sender": { "type": "user", "name": me.name, "id": me.id, "kind": me.kind },
            "info": { "readAt": read_at },
        });
        if !attachments.is_empty() {
            meta["attachments"] = json!(attachments);
        }
        if ghost {
            meta["ghost"] = json!(true);
        }
        chat_ui::push_message(
            db,
            MessageInput {
                conversation_id: conv.id.clone(),
                seq: 0,
                role: "user".into(),
                name: Some(me.name.clone()),
                content: stored,
                character_id: None,
                meta: Some(meta),
            },
        )
        .await
        .map_err(AppError::from)
    }
}

/// 응답 끝의 <image>그림 프롬프트</image>를 떼어 낸다 (본문, 프롬프트). 여러 개면 마지막 것을 쓴다
pub(crate) fn take_image_tag(text: &str) -> (String, Option<String>) {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut prompt = None;
    let mut i = 0;
    while let Some(start) = lower[i..].find("<image>").map(|p| p + i) {
        out.push_str(&text[i..start]);
        let body_start = start + "<image>".len();
        match lower[body_start..].find("</image>").map(|p| p + body_start) {
            Some(end) => {
                let p = text[body_start..end].trim();
                if !p.is_empty() {
                    prompt = Some(p.to_string());
                }
                i = end + "</image>".len();
            }
            None => {
                // 닫히지 않은 태그(응답이 끊김): 남은 글을 프롬프트로 본다
                let p = text[body_start..].trim();
                if !p.is_empty() {
                    prompt = Some(p.to_string());
                }
                i = text.len();
            }
        }
    }
    out.push_str(&text[i.min(text.len())..]);
    (out.trim_end().to_string(), prompt)
}

/// 응답 길이(max_tokens) 한도에서 끊겼는가 — 공급자마다 이름이 다르다 (OpenAI length, Claude max_tokens, Gemini MAX_TOKENS)
pub fn is_truncated(finish_reason: Option<&str>) -> bool {
    matches!(finish_reason, Some("length" | "max_tokens" | "MAX_TOKENS"))
}
