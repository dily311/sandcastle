//! 폰 화면 커맨드: 주인별 연락처, 엿보기(AI가 두 사람 대화를 모두 씀).
//! 폰 대화 자체는 일반 대화(mode = "phone")와 같은 커맨드를 쓴다.
use std::sync::Arc;

use tauri::{ipc::Channel, AppHandle, State};

use crate::{
    commands::chat::into_app_error,
    db::{
        conversation,
        phone::{self, Who},
    },
    error::{AppError, Result},
    models::{
        ai_service::StreamPayload,
        conversation::{ChatPhoneContact, Conversation, ConversationInput, Message, PhoneContact, PhoneGroupMember},
        settings::AppSetting,
    },
    service::chat::chat_manager::ChatManager,
    state::AppState,
    sys::{plugins, settings::SettingsState},
    task::{CreateTaskRequest, TaskManager, TaskOwner, TaskType},
};

fn who<'a>(kind: &'a str, id: &'a str) -> Result<Who<'a>> {
    if !phone::valid_kind(kind) {
        return Err(AppError::validation(format!("종류는 persona 또는 character여야 합니다: {kind}"), None));
    }
    Ok(Who { kind, id })
}

#[tauri::command]
#[specta::specta]
pub async fn list_phone_contacts(state: State<'_, AppState>, owner_kind: String, owner_id: String) -> Result<Vec<PhoneContact>> {
    Ok(phone::list_contacts(&state.db, who(&owner_kind, &owner_id)?).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn add_phone_contact(
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
    contact_kind: String,
    contact_id: String,
) -> Result<PhoneContact> {
    if owner_kind == contact_kind && owner_id == contact_id {
        return Err(AppError::validation("자기 자신은 연락처에 넣을 수 없습니다", None));
    }
    Ok(phone::add_contact(&state.db, who(&owner_kind, &owner_id)?, who(&contact_kind, &contact_id)?).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_phone_contact(state: State<'_, AppState>, owner_kind: String, owner_id: String, contact_kind: String, contact_id: String) -> Result<()> {
    if !phone::remove_contact(&state.db, who(&owner_kind, &owner_id)?, who(&contact_kind, &contact_id)?).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_phone_contact_status(
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
    contact_kind: String,
    contact_id: String,
    status: String,
) -> Result<()> {
    if !phone::set_status(&state.db, who(&owner_kind, &owner_id)?, who(&contact_kind, &contact_id)?, status.trim()).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 캐릭터의 수다스러움 (ADR-038 ③)
#[tauri::command]
#[specta::specta]
pub async fn get_character_talkativeness(state: State<'_, AppState>, character_id: String) -> Result<i64> {
    Ok(phone::get_character_talkativeness(&state.db, &character_id).await?)
}

/// 수다스러움 정하기 (0~100)
#[tauri::command]
#[specta::specta]
pub async fn set_character_talkativeness(state: State<'_, AppState>, character_id: String, value: i64) -> Result<()> {
    if !phone::set_character_talkativeness(&state.db, &character_id, value).await? {
        return Err(AppError::not_found("캐릭터를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 연락처가 먼저 말을 걸 수 있는가 (5-A, 기본 꺼짐). 스케줄·선톡 기능이 켜져 있어야 함
#[tauri::command]
#[specta::specta]
pub async fn set_phone_contact_proactive(
    app: AppHandle,
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
    contact_kind: String,
    contact_id: String,
    enabled: bool,
) -> Result<()> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::PHONE)?;
    if !phone::set_proactive(&state.db, who(&owner_kind, &owner_id)?, who(&contact_kind, &contact_id)?, enabled).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    if enabled && owner_kind == "persona" && contact_kind == "character" {
        if let Some(link) = phone::get_all_proactive_links(&state.db)
            .await?
            .into_iter()
            .find(|c| c.owner_id == owner_id && c.contact_id == contact_id)
        {
            if let Some((room, _)) = crate::service::chat::proactive::conv_of(&state.db, &link).await? {
                crate::service::timeline::choose_route(&state.db, &room, true).await?;
            }
        }
    }
    if !enabled && contact_kind == "character" {
        crate::service::chat::proactive::cancel_pending(&app, crate::service::chat::proactive::Cancel::Character(&contact_id)).await;
    }
    Ok(())
}

/// 캐릭터의 지금 스케줄 상태 (폰 시계 기준). 스케줄이 없는 캐릭터는 None (5-A-3)
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PhoneScheduleStatus {
    pub character_id: String,
    pub status: Option<crate::service::chat::schedule::ScheduleStatus>,
}

#[tauri::command]
#[specta::specta]
pub async fn phone_schedule_statuses(state: State<'_, AppState>, character_ids: Vec<String>) -> Result<Vec<PhoneScheduleStatus>> {
    let wm = crate::service::chat::schedule::now_week_minute();
    let now = chrono::Utc::now().timestamp_millis();
    let mut out = Vec::new();
    for id in character_ids.into_iter().take(200) {
        let slots = phone::get_phone_schedules(&state.db, &id).await?;
        let over = phone::get_phone_schedule_override(&state.db, &id).await?;
        // 오늘 잠깐 바꾼 것(5-J-5)이 지금을 덮으면 그것
        let status = (!slots.is_empty()).then(|| crate::service::chat::schedule::status_with(&slots, over.as_ref(), wm, now));
        out.push(PhoneScheduleStatus { character_id: id, status });
    }
    Ok(out)
}

/// 캐릭터의 스케줄 칸 (5-A)
#[tauri::command]
#[specta::specta]
pub async fn get_phone_schedule(state: State<'_, AppState>, character_id: String) -> Result<Vec<crate::service::chat::schedule::ScheduleSlot>> {
    Ok(phone::get_phone_schedules(&state.db, &character_id).await?)
}

/// 캐릭터의 스케줄 저장 (빈 목록이면 스케줄 없음)
#[tauri::command]
#[specta::specta]
pub async fn set_phone_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    character_id: String,
    slots: Vec<crate::service::chat::schedule::ScheduleSlot>,
) -> Result<()> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::SCHEDULE)?;
    if slots.len() > 64 {
        return Err(AppError::validation("스케줄 칸은 64개까지입니다", None));
    }
    phone::upsert_phone_schedules(&state.db, &character_id, &slots).await?;
    Ok(())
}

/// 엿보기: 캐릭터 폰의 대화를 AI가 두 사람 몫 모두 이어서 씀. 새로 저장된 메시지들을 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn phone_peek(app: AppHandle, conversation_id: String, on_event: Channel<StreamPayload>) -> Result<Vec<Message>> {
    crate::service::chat::chat_task::run(&app, &conversation_id, crate::service::chat::chat_task::ChatJob::Peek, on_event).await
}

/// 폰 캐릭터 개인 페이지(SNS 프로필·상태 메시지·게시물)를 대화 맥락을 바탕으로 AI가 생성한다.
/// `prompt`가 비어 있으면 앱 프롬프트 `phoneProfile` 슬롯(프리셋 > 전역 > 기본값)을 자동으로 사용한다.
#[tauri::command]
#[specta::specta]
pub async fn phone_generate_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    conversation_id: String,
    prompt: String,
) -> Result<String> {
    let mut prompt = prompt.trim().to_string();
    if prompt.is_empty() {
        let conv = conversation::get_conversation(&state.db, &conversation_id).await?;
        let character = conversation::get_character(&state.db, &conv.character_id).await?;
        let persona_id = conversation::resolve_conv_persona(&state.db, &conv.persona_id, &conv.character_id).await;
        let persona = conversation::get_persona(&state.db, &persona_id).await?;
        let (_, other, _) = crate::service::chat::phone::sides(&state.db, conv.meta.as_ref(), &character, &persona).await?;
        let mut fallback = crate::service::chat::chat_manager::current_conv_request(&settings)
            .map_err(|e| e.downcast::<AppError>().unwrap_or_else(|e| AppError::internal(e.to_string())))?;
        crate::service::chat::chat_manager::phone_defaults(&app, &conv.mode, &mut fallback);
        let preset_id = conv
            .prompt_preset_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
            .unwrap_or(fallback.preset_id);
        let preset_prompts = crate::service::app_prompts::PresetPrompts::load(&state.db, &preset_id).await;
        prompt = crate::service::app_prompts::phone_profile(&other.name, &preset_prompts);
    }
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, "phone", "폰 개인 페이지 생성", false).owner_ref(&conversation_id);
    tasks
        .run_inline(job, |cancel| async move {
            ChatManager
                .quiet_gen(&app, &state.db, &settings, &conversation_id, &prompt, None, &cancel)
                .await
                .map(|(text, _, _)| text)
                .map_err(into_app_error)
        })
        .await
}

/// 선톡 다음 확인 (5-A-8). 타이머가 없으면(기능 꺼짐) `next_at`이 None
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveCheck {
    pub next_at: Option<i64>,
    pub skip: bool,
}

fn proactive_check() -> ProactiveCheck {
    match crate::service::chat::proactive::next_check() {
        Some((at, skip)) => ProactiveCheck { next_at: Some(at), skip },
        None => ProactiveCheck { next_at: None, skip: false },
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_proactive_check() -> Result<ProactiveCheck> {
    Ok(proactive_check())
}

/// 다음 선톡 확인 한 번 건너뛰기 (다시 부르면 `skip = false`로 취소)
#[tauri::command]
#[specta::specta]
pub async fn set_proactive_skip(app: AppHandle, skip: bool) -> Result<ProactiveCheck> {
    if !crate::service::chat::proactive::proactive_on(&app) {
        return Err(AppError::validation("선톡이 꺼져 있습니다 (설정 > 폰)", None));
    }
    crate::service::chat::proactive::set_skip_next(skip);
    // 건너뛰면 이미 써 둔 것도 (5-A-6-5)
    if skip {
        crate::service::chat::proactive::cancel_pending(&app, crate::service::chat::proactive::Cancel::All).await;
    }
    Ok(proactive_check())
}

/// 아직 보이지 않은 미리 쓴 선톡 (5-A-6-6): 화면의 "예약됨"
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PendingProactive {
    pub message_id: String,
    pub conversation_id: String,
    pub character_id: Option<String>,
    pub deliver_at: i64,
}

#[tauri::command]
#[specta::specta]
pub async fn get_pending_proactive(state: State<'_, AppState>) -> Result<Vec<PendingProactive>> {
    let now = chrono::Utc::now().timestamp_millis();
    Ok(phone::get_all_pending_proactive(&state.db, now)
        .await?
        .into_iter()
        .map(|(message_id, conversation_id, character_id, deliver_at)| PendingProactive {
            message_id,
            conversation_id,
            character_id,
            deliver_at,
        })
        .collect())
}

/// 예약된 선톡 취소 (메시지와 예약 알림을 지움). 지운 수
#[tauri::command]
#[specta::specta]
pub async fn cancel_pending_proactive(app: AppHandle) -> Result<u32> {
    Ok(crate::service::chat::proactive::cancel_pending(&app, crate::service::chat::proactive::Cancel::All).await as u32)
}

/// 폰 창 열기 (데스크톱). 이미 있으면 앞으로
#[tauri::command]
#[specta::specta]
pub async fn open_phone_window(app: AppHandle, title: String) -> Result<()> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::PHONE)?;
    #[cfg(desktop)]
    {
        crate::sys::windows::open_phone(&app, &title).map_err(|e| AppError::internal(e.to_string()))
    }
    #[cfg(mobile)]
    {
        let _ = title;
        Err(AppError::validation("폰 별도 창은 데스크톱에서만", None))
    }
}

/// 대화방 창 열기 (데스크톱, 5-I-1). 같은 대화를 여러 창에 열 수 있다
#[tauri::command]
#[specta::specta]
pub async fn open_chat_window(app: AppHandle, state: State<'_, AppState>, conversation_id: String, title: String) -> Result<()> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::PHONE)?;
    let conv = conversation::get_conversation(&state.db, &conversation_id).await?;
    if conv.mode != "phone" {
        return Err(AppError::validation("폰 대화만 대화방 창으로 열 수 있음", None));
    }
    #[cfg(desktop)]
    {
        crate::sys::windows::open_chat(&app, &conversation_id, &title).map_err(|e| AppError::internal(e.to_string()))
    }
    #[cfg(mobile)]
    {
        let _ = title;
        Err(AppError::validation("대화방 창은 데스크톱에서만", None))
    }
}

/// AI 일과 만들기의 출력 한도: 설정 > 스케줄 값(기본 20000)을 모델 목록에 적힌 그 모델의 최대 출력으로 자른다
async fn schedule_max_tokens(app: &AppHandle, ai: &crate::service::ai::AiService, profile_id: &str, model: Option<&str>) -> u32 {
    use tauri::Manager;
    let want = app
        .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.schedule.gen_max_tokens()))
        .unwrap_or(crate::models::settings::ScheduleSetting::DEFAULT_GEN_MAX_TOKENS);
    let model = match model.filter(|m| !m.is_empty()) {
        Some(m) => m.to_string(),
        None => ai.load_profile(profile_id).await.map(|p| p.model).unwrap_or_default(),
    };
    match crate::adapter::catalog::meta(&model).and_then(|m| m.max_output_tokens) {
        Some(cap) => want.min(u32::try_from(cap).unwrap_or(u32::MAX)),
        None => want,
    }
}

/// AI로 한 주 일과 만들기 (5-J-4, ADR-038 ④). 캐릭터 이름·설명과 프롬프트만 보낸다. 사용자가 누른 것(`run_by = user`).
/// 저장하지 않고 칸 목록을 돌려준다 — 편집 창이 채우고 사용자가 저장
#[tauri::command]
#[specta::specta]
pub async fn generate_phone_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    ai: State<'_, Arc<crate::service::ai::AiService>>,
    character_id: String,
) -> Result<Vec<crate::service::chat::schedule::ScheduleSlot>> {
    use crate::models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole, PromptSource};
    use crate::service::ai::StructuredRequest;
    crate::sys::plugins::require(&app, crate::sys::plugins::id::SCHEDULE)?;
    // 대화방 몫 열쇠(`cast:<id>@<대화방>`, M97-12)도 같은 사람
    let (name, description) = if let Some(cast_id) = phone::schedule_base_key(&character_id).strip_prefix("cast:") {
        let m = crate::db::cast::get_cast_member(&state.db, cast_id)
            .await
            .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
        (m.name, m.description)
    } else {
        let ch = conversation::get_character(&state.db, &character_id).await?;
        (ch.name, ch.description)
    };
    let instruction = crate::service::app_prompts::schedule(&name, &description);
    // API: 폰 기본 → 앱 기본 (ADR-038 ④)
    let mut fb = crate::service::chat::chat_manager::current_conv_request(&settings).map_err(into_app_error)?;
    crate::service::chat::chat_manager::phone_defaults(&app, "phone", &mut fb);
    if fb.api_profile_id.is_empty() {
        return Err(AppError::validation("API를 먼저 고르세요 (설정 > API 키)", None));
    }
    let ai = ai.inner().clone();
    let max_tokens = schedule_max_tokens(&app, &ai, &fb.api_profile_id, fb.model.as_deref()).await;
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, crate::sys::plugins::id::SCHEDULE, "일과 만들기", false).owner_ref(&character_id);
    let value: serde_json::Value = tasks
        .run_inline(job, |cancel| async move {
            let prompt = PromptMessage {
                chat_options: ChatOptions {
                    stream: false,
                    max_tokens: Some(max_tokens),
                    ..Default::default()
                },
                messages: vec![PromptMessageItem {
                    role: PromptRole::User,
                    content: instruction,
                    token: 0,
                    images: vec![],
                    source: Some(PromptSource::of("schedule")),
                }],
            };
            ai.generate_structured(
                StructuredRequest {
                    profile_id: fb.api_profile_id.clone(),
                    model: fb.model.clone(),
                    prompt,
                    schema: crate::service::chat::schedule_gen::week_schema(),
                },
                &cancel,
            )
            .await
            .map(|r| r.value)
        })
        .await?;
    crate::service::chat::schedule_gen::week_from_value(&value).map_err(|e| AppError::validation(e, None))
}

/// 다인봇 단체 AI 일과 생성 결과 한 명분
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastScheduleResult {
    pub member_id: String,
    pub name: String,
    pub slots: Vec<crate::service::chat::schedule::ScheduleSlot>,
}

/// 다인봇 출연진 단체 AI 일과 만들기: 세계관(메인 봇)과 선택한 출연진 설명을 한 번에 보내 일관된 주간 일과를 생성·저장한다
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn generate_cast_schedules(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    ai: State<'_, Arc<crate::service::ai::AiService>>,
    character_id: String,
    member_ids: Vec<String>,
    host_conversation_id: Option<String>,
) -> Result<Vec<CastScheduleResult>> {
    use crate::models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole, PromptSource};
    use crate::service::ai::StructuredRequest;
    crate::sys::plugins::require(&app, crate::sys::plugins::id::SCHEDULE)?;
    if member_ids.is_empty() {
        return Err(AppError::validation("일과를 만들 출연진을 하나 이상 골라 주세요", None));
    }
    let world = conversation::get_character(&state.db, &character_id).await?;
    let mut members: Vec<(String, String, String)> = Vec::new();
    for id in member_ids.into_iter().take(40) {
        if let Ok(m) = crate::db::cast::get_cast_member(&state.db, &id).await {
            members.push((m.id, m.name, m.description));
        }
    }
    if members.is_empty() {
        return Err(AppError::not_found("선택한 출연진을 찾을 수 없습니다"));
    }
    let instruction = crate::service::app_prompts::schedule_group(&world.name, &world.description, &members);
    let mut fb = crate::service::chat::chat_manager::current_conv_request(&settings).map_err(into_app_error)?;
    crate::service::chat::chat_manager::phone_defaults(&app, "phone", &mut fb);
    if fb.api_profile_id.is_empty() {
        return Err(AppError::validation("API를 먼저 고르세요 (설정 > API 키)", None));
    }
    let ai = ai.inner().clone();
    let max_tokens = schedule_max_tokens(&app, &ai, &fb.api_profile_id, fb.model.as_deref()).await;
    let job = CreateTaskRequest::inline(
        TaskType::SlashGen,
        TaskOwner::Chat,
        crate::sys::plugins::id::SCHEDULE,
        "출연진 단체 일과 만들기",
        false,
    )
    .owner_ref(&character_id);
    let value: serde_json::Value = tasks
        .run_inline(job, |cancel| async move {
            let prompt = PromptMessage {
                chat_options: ChatOptions {
                    stream: false,
                    max_tokens: Some(max_tokens),
                    ..Default::default()
                },
                messages: vec![PromptMessageItem {
                    role: PromptRole::User,
                    content: instruction,
                    token: 0,
                    images: vec![],
                    source: Some(PromptSource::of("schedule")),
                }],
            };
            ai.generate_structured(
                StructuredRequest {
                    profile_id: fb.api_profile_id.clone(),
                    model: fb.model.clone(),
                    prompt,
                    schema: crate::service::chat::schedule_gen::group_schema(),
                },
                &cancel,
            )
            .await
            .map(|r| r.value)
        })
        .await?;

    let pairs: Vec<(String, String)> = members.iter().map(|(id, name, _)| (id.clone(), name.clone())).collect();
    let parsed = crate::service::chat::schedule_gen::group_from_value(&value, &pairs).map_err(|e| AppError::validation(e, None))?;
    let name_map: std::collections::HashMap<&str, &str> = members.iter().map(|(id, name, _)| (id.as_str(), name.as_str())).collect();

    let mut out = Vec::new();
    for (mid, slots) in parsed {
        // 대화에서 만들면 그 대화방 몫 일과가 있는 사람은 그것에 (M97-12)
        let key = phone::schedule_key_in(&state.db, &format!("cast:{mid}"), host_conversation_id.as_deref()).await?;
        let existing = phone::get_phone_schedules(&state.db, &key).await.unwrap_or_default();
        if existing.is_empty() {
            phone::upsert_phone_schedules(&state.db, &key, &slots).await?;
        } else {
            phone::replace_phone_schedules_keep_prev(&state.db, &key, &slots).await?;
        }
        let name = name_map.get(mid.as_str()).copied().unwrap_or("").to_string();
        out.push(CastScheduleResult { member_id: mid, name, slots });
    }
    Ok(out)
}

/// 이 대화방 몫 일과가 있는 출연진 열쇠들 (`cast:<id>@<대화방 id>`, M97-12)
#[tauri::command]
#[specta::specta]
pub async fn phone_schedule_overrides(state: State<'_, AppState>, host_conversation_id: String) -> Result<Vec<String>> {
    Ok(phone::list_schedule_overrides(&state.db, &host_conversation_id).await?)
}

/// AI가 고치기 전 일과가 남아 있는가 (5-J-5, 되돌리기 단추)
#[tauri::command]
#[specta::specta]
pub async fn phone_schedule_has_prev(state: State<'_, AppState>, character_id: String) -> Result<bool> {
    Ok(phone::has_phone_schedule_prev(&state.db, &character_id).await?)
}

/// AI가 고치기 전 일과로 되돌리기
#[tauri::command]
#[specta::specta]
pub async fn restore_phone_schedule(app: AppHandle, state: State<'_, AppState>, character_id: String) -> Result<bool> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::SCHEDULE)?;
    Ok(phone::restore_phone_schedules_prev(&state.db, &character_id).await?)
}

/// 송금 카드 받기·돌려주기 (5-K-2). status: "accepted" | "returned". 대기 중이었으면 true
#[tauri::command]
#[specta::specta]
pub async fn set_phone_transfer_status(state: State<'_, AppState>, message_id: String, status: String) -> Result<bool> {
    crate::service::chat::phone_extras::set_transfer_status(&state.db, &message_id, &status).await
}

/// 대화 캡처 저장 (5-K-4): 화면이 만든 PNG(base64)를 갤러리에, 그 대화와 폰 주인 앨범에 묶음
#[tauri::command]
#[specta::specta]
pub async fn save_phone_capture(
    app: AppHandle,
    conversation_id: String,
    png_base64: String,
    album: Option<String>,
) -> Result<crate::service::plugins::GeneratedImage> {
    use base64::Engine;
    use tauri::Manager;
    let b64 = png_base64.split_once(',').map(|(_, b)| b).unwrap_or(&png_base64);
    let png = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| AppError::validation(format!("캡처 그림을 읽지 못함: {e}"), None))?;
    let dir = app.path().app_data_dir().map_err(|e| AppError::internal(e.to_string()))?.join("generated");
    crate::service::plugins::save_capture(&dir, &png, &conversation_id, album)
}

// ---------- 약속 (5-O-6-2, ADR-041 ⑥) ----------

/// 그 캐릭터 × 페르소나의 약속 (시각 순)
#[tauri::command]
#[specta::specta]
pub async fn list_appointments(
    app: AppHandle,
    state: State<'_, AppState>,
    character_id: String,
    persona_id: String,
) -> Result<Vec<crate::models::appointment::Appointment>> {
    plugins::require(&app, plugins::id::SCHEDULE)?;
    Ok(crate::db::appointment::get_all_appointments(&state.db, &character_id, &persona_id).await?)
}

/// 폰 일정 앱 (M57): 폰 주인(페르소나·캐릭터)의 모든 약속 (시각 순)
#[tauri::command]
#[specta::specta]
pub async fn list_owner_appointments(
    app: AppHandle,
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
) -> Result<Vec<crate::models::appointment::Appointment>> {
    plugins::require(&app, plugins::id::SCHEDULE)?;
    Ok(crate::db::appointment::get_owner_appointments(&state.db, &owner_kind, &owner_id).await?)
}

/// 약속 적기·고치기
#[tauri::command]
#[specta::specta]
pub async fn save_appointment(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::models::appointment::AppointmentInput,
) -> Result<crate::models::appointment::Appointment> {
    plugins::require(&app, plugins::id::SCHEDULE)?;
    if input.title.trim().is_empty() {
        return Err(AppError::validation("약속 내용이 비어 있음", None));
    }
    if !crate::models::appointment::STATUSES.contains(&input.status.as_str()) {
        return Err(AppError::validation(format!("모르는 상태: {}", input.status), None));
    }
    let id = crate::db::appointment::upsert_appointments(&state.db, &input).await?;
    Ok(crate::db::appointment::get_appointment(&state.db, &id).await?)
}

/// 약속 지우기 (화면에서 확인)
#[tauri::command]
#[specta::specta]
pub async fn delete_appointment(state: State<'_, AppState>, id: String) -> Result<bool> {
    Ok(crate::db::appointment::delete_appointments(&state.db, &id).await?)
}

// ---------------------------------------------------------------------------
// 대화방 폰 (일반 대화방에 딸린 폰): 연락처·커스텀 연락처·폰 대화 열기
// ---------------------------------------------------------------------------

/// 호스트가 될 수 있는 대화(폰 대화가 아닌 것)를 읽는다
async fn host_conversation(state: &AppState, host_conversation_id: &str) -> Result<Conversation> {
    let host = conversation::get_conversation(&state.db, host_conversation_id)
        .await
        .map_err(|_| AppError::not_found("대화방을 찾을 수 없습니다"))?;
    if host.mode == "phone" || host.host_conversation_id.is_some() {
        return Err(AppError::validation("폰 대화에는 대화방 폰을 둘 수 없습니다", None));
    }
    Ok(host)
}

/// 채팅방 멤버 고르기 확인 (M68): 같은 사람은 한 번, 폰 주인은 빼고, 나도 있으면 한 명 이상(나를 빼면 둘 이상).
/// 전역 폰은 캐릭터만, 대화방 폰은 그 대화방의 캐릭터 연락처와 출연진만
async fn check_group_members(
    state: &AppState,
    host: Option<&Conversation>,
    owner: (&str, &str),
    members: Vec<PhoneGroupMember>,
    with_owner: bool,
) -> Result<Vec<PhoneGroupMember>> {
    let mut out: Vec<PhoneGroupMember> = Vec::new();
    for m in members {
        if (m.kind.as_str(), m.id.as_str()) == owner || out.contains(&m) {
            continue;
        }
        match (m.kind.as_str(), host) {
            ("character", None) => {
                conversation::get_character(&state.db, &m.id)
                    .await
                    .map_err(|_| AppError::not_found("캐릭터를 찾을 수 없습니다"))?;
            }
            // 캐릭터 폰의 단체방엔 페르소나도 멤버로 (M69)
            ("persona", None) => {
                conversation::get_persona(&state.db, &m.id)
                    .await
                    .map_err(|_| AppError::not_found("페르소나를 찾을 수 없습니다"))?;
            }
            ("character", Some(h)) => {
                let in_room = m.id == h.character_id || phone::list_chat_contacts(&state.db, &h.id).await?.iter().any(|c| c.character_id == m.id);
                if !in_room {
                    return Err(AppError::validation("이 대화방 폰의 연락처가 아닙니다", None));
                }
            }
            ("cast", Some(h)) => {
                let known = crate::service::chat::cast::phone_cast(&state.db, &h.id, &h.character_id)
                    .await?
                    .iter()
                    .any(|c| c.id == m.id);
                if !known {
                    return Err(AppError::validation("이 대화방 폰의 연락처가 아닙니다", None));
                }
            }
            _ => return Err(AppError::validation(format!("단체 채팅방에 넣을 수 없는 종류: {}", m.kind), None)),
        }
        out.push(m);
    }
    if out.is_empty() || (!with_owner && out.len() < 2) {
        return Err(AppError::validation("채팅방에 대화할 사람을 초대하세요 (나를 빼면 두 명 이상)", None));
    }
    Ok(out)
}

/// 폰 단체 채팅방 만들기 (M68). `host_conversation_id`가 있으면 그 대화방 폰(주인 = 대화방의 페르소나), 없으면 전역 폰의 주인.
/// 제목이 비면 멤버 이름. 대화의 캐릭터는 첫 캐릭터 멤버(없으면 대화방의 캐릭터)
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn create_phone_group(
    app: AppHandle,
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
    title: String,
    members: Vec<PhoneGroupMember>,
    with_owner: bool,
) -> Result<Conversation> {
    plugins::require(&app, plugins::id::PHONE)?;
    let host = match host_conversation_id.as_deref() {
        Some(id) => Some(host_conversation(&state, id).await?),
        None => None,
    };
    let (owner_kind, owner_id, persona_id) = match &host {
        Some(h) => {
            let p = conversation::resolve_conv_persona(&state.db, &h.persona_id, &h.character_id).await;
            ("persona".to_string(), p.clone(), p)
        }
        None => {
            who(&owner_kind, &owner_id)?;
            let persona_id = if owner_kind == "persona" {
                owner_id.clone()
            } else {
                conversation::resolve_conv_persona(&state.db, "", &owner_id).await
            };
            (owner_kind, owner_id, persona_id)
        }
    };
    let members = check_group_members(&state, host.as_ref(), (&owner_kind, &owner_id), members, with_owner).await?;
    let character_id = members
        .iter()
        .find(|m| m.kind == "character")
        .map(|m| m.id.clone())
        .or_else(|| host.as_ref().map(|h| h.character_id.clone()))
        .ok_or_else(|| AppError::validation("캐릭터 멤버가 필요합니다", None))?;
    let pairs: Vec<(String, String)> = members.iter().map(|m| (m.kind.clone(), m.id.clone())).collect();
    let title = match title.trim() {
        "" => crate::service::chat::phone::group_side(&state.db, &pairs).await?.name,
        t => t.to_string(),
    };
    let mut meta = Some(serde_json::json!({ "phone": {
        "owner": { "kind": owner_kind, "id": owner_id },
        "contact": { "kind": "group", "id": uuid::Uuid::new_v4().to_string() },
        "group": { "members": members, "withOwner": with_owner },
    } }));
    crate::service::chat::phone_extras::apply_room_defaults(&app, &owner_kind, &owner_id, &mut meta);
    Ok(conversation::create_conversation(
        &state.db,
        ConversationInput {
            host_conversation_id: host.as_ref().map(|h| h.id.clone()),
            title,
            character_id,
            persona_id,
            world_info_ids: host.as_ref().map(|h| h.world_info_ids.clone()).unwrap_or_default(),
            mode: "phone".into(),
            meta,
            images_enabled: host.as_ref().map(|h| h.images_enabled),
        },
    )
    .await?)
}

/// 채팅방 멤버 바꾸기 (M68): 초대·내보내기를 한 번에 (새 멤버 목록). `with_owner`: 나(폰 주인)도 방에 있는가 (M69).
/// 개인 채팅방도 같은 방으로 다룬다: 개인 채팅방에 초대하면 그 방이 그대로 여러 명 방이 되고 기록이 이어진다
#[tauri::command]
#[specta::specta]
pub async fn set_phone_group_members(
    state: State<'_, AppState>,
    conversation_id: String,
    members: Vec<PhoneGroupMember>,
    with_owner: bool,
) -> Result<Conversation> {
    let conv = conversation::get_conversation(&state.db, &conversation_id)
        .await
        .map_err(|_| AppError::not_found("대화를 찾을 수 없습니다"))?;
    if conv.mode != "phone" || conv.read_mode {
        return Err(AppError::validation("폰 채팅방이 아닙니다", None));
    }
    let (owner_kind, owner_id) = crate::service::chat::phone_room::owner_of(&state.db, &conv).await;
    let host = match conv.host_conversation_id.as_deref() {
        Some(id) => Some(host_conversation(&state, id).await?),
        None => None,
    };
    let members = check_group_members(&state, host.as_ref(), (&owner_kind, &owner_id), members, with_owner).await?;
    crate::service::chat::phone_room::save_members(&state.db, &conv, (&owner_kind, &owner_id), &members, with_owner).await?;
    Ok(conversation::get_conversation(&state.db, &conversation_id).await?)
}

/// 대화방 폰에 더한 다른 캐릭터 (호스트 대화방의 캐릭터는 목록에 없어도 늘 연락처)
#[tauri::command]
#[specta::specta]
pub async fn list_chat_phone_contacts(state: State<'_, AppState>, host_conversation_id: String) -> Result<Vec<ChatPhoneContact>> {
    Ok(phone::list_chat_contacts(&state.db, &host_conversation_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn add_chat_phone_contact(state: State<'_, AppState>, host_conversation_id: String, character_id: String) -> Result<ChatPhoneContact> {
    let host = host_conversation(&state, &host_conversation_id).await?;
    if host.character_id == character_id {
        return Err(AppError::validation("대화방의 캐릭터는 이미 연락처에 있습니다", None));
    }
    conversation::get_character(&state.db, &character_id)
        .await
        .map_err(|_| AppError::not_found("캐릭터를 찾을 수 없습니다"))?;
    Ok(phone::add_chat_contact(&state.db, &host_conversation_id, &character_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_chat_phone_contact(state: State<'_, AppState>, host_conversation_id: String, character_id: String) -> Result<()> {
    if !phone::remove_chat_contact(&state.db, &host_conversation_id, &character_id).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_chat_phone_contact_status(state: State<'_, AppState>, host_conversation_id: String, character_id: String, status: String) -> Result<()> {
    if !phone::set_chat_contact_status(&state.db, &host_conversation_id, &character_id, status.trim()).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 대화방 폰에서 연락처와의 폰 대화 열기: 있으면 그것, 없으면 만든다.
/// 새 폰 대화는 호스트 대화방의 페르소나·로어북·이미지 설정을 따르고 `host_conversation_id`가 호스트를 가리킨다.
/// `contact_kind`: "character"(호스트 캐릭터 또는 더한 캐릭터) | "cast"(이 대화방의 출연진: 캐릭터 출연진 중 여기서 끈 것 빼고 + 대화방 출연진)
#[tauri::command]
#[specta::specta]
pub async fn open_chat_phone_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
    host_conversation_id: String,
    contact_kind: String,
    contact_id: String,
) -> Result<Conversation> {
    plugins::require(&app, plugins::id::PHONE)?;
    let host = host_conversation(&state, &host_conversation_id).await?;
    let contact = match contact_kind.as_str() {
        "character" | "cast" => Who {
            kind: &contact_kind,
            id: &contact_id,
        },
        _ => return Err(AppError::validation(format!("종류는 character 또는 cast여야 합니다: {contact_kind}"), None)),
    };
    // 두 번 빨리 눌러도 폰 대화가 둘 생기지 않게 찾기·만들기를 한 번에 하나씩 (M47-6)
    static OPEN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _open = OPEN.lock().await;
    // 방은 그 대화방의 지금 페르소나 몫 (다른 페르소나로 바꾸면 새 방)
    let persona = conversation::resolve_conv_persona(&state.db, &host.persona_id, &host.character_id).await;
    if let Some(id) = phone::find_hosted_phone_conversation(&state.db, &host_conversation_id, &persona, contact).await? {
        return Ok(conversation::get_conversation(&state.db, &id).await?);
    }
    let (title, character_id, meta) = if contact_kind == "cast" {
        let c = crate::service::chat::cast::phone_cast(&state.db, &host_conversation_id, &host.character_id)
            .await?
            .into_iter()
            .find(|m| m.id == contact_id)
            .ok_or_else(|| AppError::validation("이 대화방 폰의 연락처가 아닙니다", None))?;
        let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": persona }, "contact": { "kind": "cast", "id": c.id } } });
        (c.name, host.character_id.clone(), Some(meta))
    } else {
        let in_room = contact_id == host.character_id
            || phone::list_chat_contacts(&state.db, &host_conversation_id)
                .await?
                .iter()
                .any(|c| c.character_id == contact_id);
        if !in_room {
            return Err(AppError::validation("이 대화방 폰의 연락처가 아닙니다", None));
        }
        let ch = conversation::get_character(&state.db, &contact_id)
            .await
            .map_err(|_| AppError::not_found("캐릭터를 찾을 수 없습니다"))?;
        (ch.name, contact_id.clone(), None)
    };
    let mut meta = meta;
    crate::service::chat::phone_extras::apply_room_defaults(&app, "persona", &persona, &mut meta);
    // An incoming story text may have opened the same room while loading defaults.
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(id) = phone::find_hosted_phone_conversation(&mut *tx, &host_conversation_id, &persona, contact).await? {
        return Ok(conversation::get_conversation(&mut *tx, &id).await?);
    }
    let room = conversation::create_conversation(
        &mut *tx,
        ConversationInput {
            host_conversation_id: Some(host_conversation_id.clone()),
            title,
            character_id,
            persona_id: persona,
            world_info_ids: host.world_info_ids.clone(),
            mode: "phone".into(),
            meta,
            images_enabled: Some(host.images_enabled),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(room)
}

/// 대화방 폰 연락처의 선톡 스위치 (M52-1, 기본 꺼짐). 스위치는 그 폰 대화의 `meta.phone.proactive`.
/// 켤 때 폰 대화가 없으면 만든다(선톡은 그 대화로 온다). 끄면 아직 보이지 않은 미리 쓴 선톡도 지운다. 바뀐 폰 대화(끌 때 대화가 없으면 None)
#[tauri::command]
#[specta::specta]
pub async fn set_chat_phone_proactive(
    app: AppHandle,
    state: State<'_, AppState>,
    host_conversation_id: String,
    contact_kind: String,
    contact_id: String,
    enabled: bool,
) -> Result<Option<Conversation>> {
    plugins::require(&app, plugins::id::PHONE)?;
    let id = if enabled {
        open_chat_phone_conversation(app.clone(), state.clone(), host_conversation_id, contact_kind, contact_id)
            .await?
            .id
    } else {
        let contact = Who {
            kind: &contact_kind,
            id: &contact_id,
        };
        let host = host_conversation(&state, &host_conversation_id).await?;
        let persona = conversation::resolve_conv_persona(&state.db, &host.persona_id, &host.character_id).await;
        match phone::find_hosted_phone_conversation(&state.db, &host_conversation_id, &persona, contact).await? {
            Some(id) => id,
            None => return Ok(None),
        }
    };
    crate::db::chat_ui::patch_conversation_meta(&state.db, &id, &serde_json::json!({ "phone": { "proactive": enabled } })).await?;
    if enabled || crate::service::timeline::route_status(&state.db, &id).await?["active"] == true {
        crate::service::timeline::choose_route(&state.db, &id, enabled).await?;
    }
    if !enabled {
        crate::service::chat::proactive::cancel_pending(&app, crate::service::chat::proactive::Cancel::Conversation(&id)).await;
    }
    Ok(Some(conversation::get_conversation(&state.db, &id).await?))
}

// ---- 폰 데이터 내보내기·불러오기·초기화 (M48-11) ----

/// SNS 피드 하나를 파일로. `host_conversation_id`가 있으면 대화방 폰 피드. 내보낸 게시물 수
#[tauri::command]
#[specta::specta]
pub async fn export_sns_feed(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    sns_app: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<u32> {
    plugins::require(&app, plugins::id::PHONE)?;
    let host = host_conversation_id.as_deref();
    let (kind, id) = crate::commands::sns::feed_owner(&state.db, owner_kind, owner_id, host).await?;
    let feed = crate::service::phone_data::Feed {
        app: &sns_app,
        owner_kind: &kind,
        owner_id: &id,
        host,
    };
    crate::service::phone_data::export_sns(&state.db, &feed, std::path::Path::new(&path)).await
}

/// 파일의 게시물을 이 피드에 더한다 (새 id). 더한 게시물 수
#[tauri::command]
#[specta::specta]
pub async fn import_sns_feed(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    sns_app: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<u32> {
    plugins::require(&app, plugins::id::PHONE)?;
    let base = crate::commands::character_image::app_data_dir(&app)?;
    let host = host_conversation_id.as_deref();
    let (kind, id) = crate::commands::sns::feed_owner(&state.db, owner_kind, owner_id, host).await?;
    let feed = crate::service::phone_data::Feed {
        app: &sns_app,
        owner_kind: &kind,
        owner_id: &id,
        host,
    };
    crate::service::phone_data::import_sns(&state.db, &base, &feed, std::path::Path::new(&path)).await
}

/// 폰 전체(전역 폰 또는 대화방 폰)를 파일로. `prefs`는 화면 설정(배경·프로필 등)
#[tauri::command]
#[specta::specta]
pub async fn export_phone_data(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
    prefs: serde_json::Value,
) -> Result<crate::service::phone_data::PhoneDataSummary> {
    plugins::require(&app, plugins::id::PHONE)?;
    let scope = phone_scope(&owner_kind, &owner_id, host_conversation_id.as_deref())?;
    crate::service::phone_data::export_phone(&state.db, scope, prefs, std::path::Path::new(&path)).await
}

/// 폰 하나: 대화방 id가 있으면 그 대화방 폰, 없으면 주인의 전역 폰
fn phone_scope<'a>(owner_kind: &'a str, owner_id: &'a str, host: Option<&'a str>) -> Result<crate::service::phone_data::PhoneScope<'a>> {
    use crate::service::phone_data::PhoneScope;
    Ok(match host {
        Some(h) => PhoneScope::Room(h),
        None => PhoneScope::Global(who(owner_kind, owner_id)?),
    })
}

/// 폰 파일을 지금 폰(전역 폰 주인 또는 대화방 폰)에 더한다 (같은 상대 대화는 건너뜀)
#[tauri::command]
#[specta::specta]
pub async fn import_phone_data(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<crate::service::phone_data::PhoneDataSummary> {
    plugins::require(&app, plugins::id::PHONE)?;
    let base = crate::commands::character_image::app_data_dir(&app)?;
    let scope = phone_scope(&owner_kind, &owner_id, host_conversation_id.as_deref())?;
    crate::service::phone_data::import_phone(&state.db, &base, scope, std::path::Path::new(&path)).await
}

/// 폰 초기화: 메신저 대화와 SNS 게시물을 휴지통으로 (연락처·설정은 그대로). 옮긴 (대화 수, 게시물 수)
#[tauri::command]
#[specta::specta]
pub async fn reset_phone_data(
    app: AppHandle,
    state: State<'_, AppState>,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<(u32, u32)> {
    plugins::require(&app, plugins::id::PHONE)?;
    let scope = phone_scope(&owner_kind, &owner_id, host_conversation_id.as_deref())?;
    let (chats, posts) = crate::service::phone_data::reset_targets(&state.db, scope).await?;
    use crate::service::data::trash::TrashKind;
    for id in &chats {
        crate::commands::data::move_to_trash(&app, &state, TrashKind::Conversation, id).await?;
    }
    for id in &posts {
        crate::commands::data::move_to_trash(&app, &state, TrashKind::SnsPost, id).await?;
    }
    Ok((chats.len() as u32, posts.len() as u32))
}
