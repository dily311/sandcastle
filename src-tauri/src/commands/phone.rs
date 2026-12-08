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
        conversation::{ChatPhoneContact, Conversation, ConversationInput, Message, PhoneContact, PhoneCustomContact, PhoneCustomContactInput},
        settings::AppSetting,
    },
    service::{
        app_prompts::PresetPrompts,
        chat::{
            chat_manager::ChatManager,
            link,
            switch::{self, Handoff},
        },
    },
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

// ---------- 폰 ↔ 대화 연결 (5-H-1, ADR-034 ⓐ) ----------

/// 대화(일반 또는 폰)와 상대 대화를 잇고 "폰과 연결"을 켠다. 고친 대화를 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn link_phone_conversation(app: AppHandle, state: State<'_, AppState>, conversation_id: String, other_id: String) -> Result<Conversation> {
    plugins::require(&app, plugins::id::PHONE)?;
    link::link(&state.db, &conversation_id, &other_id).await?;
    Ok(conversation::get_conversation(&state.db, &conversation_id).await?)
}

/// 연결을 풀어 두 쪽 모두 처음 상태로
#[tauri::command]
#[specta::specta]
pub async fn unlink_phone_conversation(state: State<'_, AppState>, conversation_id: String) -> Result<Conversation> {
    link::unlink(&state.db, &conversation_id).await?;
    Ok(conversation::get_conversation(&state.db, &conversation_id).await?)
}

/// 대화 옵션 "폰과 연결" 켜기/끄기 (고른 상대는 남김)
#[tauri::command]
#[specta::specta]
pub async fn set_phone_link_on(app: AppHandle, state: State<'_, AppState>, conversation_id: String, on: bool) -> Result<Conversation> {
    if on {
        plugins::require(&app, plugins::id::PHONE)?;
    }
    link::set_on(&state.db, &conversation_id, on).await?;
    Ok(conversation::get_conversation(&state.db, &conversation_id).await?)
}

/// 이을 수 있는 상대 대화 목록
#[tauri::command]
#[specta::specta]
pub async fn list_phone_link_candidates(app: AppHandle, state: State<'_, AppState>, conversation_id: String) -> Result<Vec<Conversation>> {
    plugins::require(&app, plugins::id::PHONE)?;
    link::candidates(&state.db, &conversation_id).await
}

/// 넘어가기 요약 (5-M-6-1, ADR-034 추가 5-M-6): 떠나는 대화(`conversation_id`)에서 그사이 일을 요약해 이어진 상대 대화에 둔다.
/// 사용자가 넘어가기를 누를 때만 부른다(요금, 작업 하나). 그사이 대화가 없으면 AI를 부르지 않고 null
#[tauri::command]
#[specta::specta]
pub async fn phone_switch_summary(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    conversation_id: String,
) -> Result<Option<Handoff>> {
    plugins::require(&app, plugins::id::PHONE)?;
    let from = conversation::get_conversation(&state.db, &conversation_id).await?;
    let to = link::partner(&state.db, &from)
        .await?
        .ok_or_else(|| AppError::validation("이어진 대화가 없음", None))?;
    let preset = PresetPrompts::load(&state.db, from.prompt_preset_id.as_deref().unwrap_or_default()).await;
    let now = chrono::Utc::now().timestamp_millis();
    let (app, db, settings, tasks) = (&app, &state.db, &settings, &tasks);
    switch::summarize(db, &from, &to, &preset, now, |instruction| async move {
        let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, "phone", "넘어가기 요약", false).owner_ref(&conversation_id);
        tasks
            .run_inline(job, |cancel| async move {
                ChatManager
                    .quiet_gen(app, db, settings, &conversation_id, &instruction, None, &cancel)
                    .await
                    .map(|(text, _, _)| text)
                    .map_err(into_app_error)
            })
            .await
    })
    .await
}

/// 받은 넘어가기 요약 고치기 (빈 글이면 지움). 고친 대화를 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn set_phone_handoff(state: State<'_, AppState>, conversation_id: String, text: String) -> Result<Conversation> {
    let c = conversation::get_conversation(&state.db, &conversation_id).await?;
    switch::edit_handoff(&state.db, &c, &text).await?;
    Ok(conversation::get_conversation(&state.db, &conversation_id).await?)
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
    use crate::service::ai::AiRequest;
    crate::sys::plugins::require(&app, crate::sys::plugins::id::SCHEDULE)?;
    let ch = conversation::get_character(&state.db, &character_id).await?;
    let instruction = crate::service::app_prompts::schedule(&ch.name, &ch.description);
    // API: 폰 기본 → 앱 기본 (ADR-038 ④)
    let mut fb = crate::service::chat::chat_manager::current_conv_request(&settings).map_err(into_app_error)?;
    crate::service::chat::chat_manager::phone_defaults(&app, "phone", &mut fb);
    if fb.api_profile_id.is_empty() {
        return Err(AppError::validation("API를 먼저 고르세요 (설정 > API 키)", None));
    }
    let ai = ai.inner().clone();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, crate::sys::plugins::id::SCHEDULE, "일과 만들기", false).owner_ref(&character_id);
    let text: String = tasks
        .run_inline(job, |cancel| async move {
            let prompt = PromptMessage {
                chat_options: ChatOptions {
                    stream: false,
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
            ai.generate(
                AiRequest {
                    profile_id: fb.api_profile_id.clone(),
                    model: fb.model.clone(),
                    prompt,
                },
                &cancel,
                |_| {},
            )
            .await
            .map(|r| r.content)
        })
        .await?;
    crate::service::chat::schedule_gen::parse_week(&text).map_err(|e| AppError::validation(e, None))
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

/// 커스텀 연락처: 대화방을 주면 그 대화방 소속, 아니면 전역 폰 주인(owner)의 것
#[tauri::command]
#[specta::specta]
pub async fn list_phone_custom_contacts(
    state: State<'_, AppState>,
    host_conversation_id: Option<String>,
    owner_kind: Option<String>,
    owner_id: Option<String>,
) -> Result<Vec<PhoneCustomContact>> {
    match host_conversation_id {
        Some(h) => Ok(phone::list_custom_contacts_of_host(&state.db, &h).await?),
        None => {
            let (kind, id) = (owner_kind.unwrap_or_default(), owner_id.unwrap_or_default());
            Ok(phone::list_custom_contacts_of_owner(&state.db, who(&kind, &id)?).await?)
        }
    }
}

/// 커스텀 연락처 만들기(id 없음)·고치기
#[tauri::command]
#[specta::specta]
pub async fn upsert_phone_custom_contact(state: State<'_, AppState>, mut input: PhoneCustomContactInput) -> Result<PhoneCustomContact> {
    input.name = input.name.trim().to_string();
    if input.name.is_empty() {
        return Err(AppError::validation("이름을 적어 주세요", None));
    }
    input.status = input.status.trim().to_string();
    // 대화방 소속이면 주인은 그 대화방의 페르소나
    let (owner_kind, owner_id) = match input.host_conversation_id.as_deref() {
        Some(h) => {
            let host = host_conversation(&state, h).await?;
            let persona = conversation::resolve_conv_persona(&state.db, &host.persona_id, &host.character_id).await;
            ("persona".to_string(), persona)
        }
        None => (input.owner_kind.clone().unwrap_or_default(), input.owner_id.clone().unwrap_or_default()),
    };
    Ok(phone::upsert_custom_contact(&state.db, &input, who(&owner_kind, &owner_id)?).await?)
}

/// 커스텀 연락처 지우기 (그 연락처와의 폰 대화도 지움)
#[tauri::command]
#[specta::specta]
pub async fn delete_phone_custom_contact(state: State<'_, AppState>, id: String) -> Result<()> {
    if !phone::delete_custom_contact(&state.db, &id).await? {
        return Err(AppError::not_found("연락처를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 대화방 폰에서 연락처와의 폰 대화 열기: 있으면 그것, 없으면 만든다.
/// 새 폰 대화는 호스트 대화방의 페르소나·로어북·이미지 설정을 따르고 `host_conversation_id`가 호스트를 가리킨다.
/// `contact_kind`: "character"(호스트 캐릭터 또는 더한 캐릭터) | "custom"(이 대화방 소속 커스텀 연락처)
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
        "character" | "custom" => Who {
            kind: &contact_kind,
            id: &contact_id,
        },
        _ => return Err(AppError::validation(format!("종류는 character 또는 custom이어야 합니다: {contact_kind}"), None)),
    };
    if let Some(id) = phone::find_hosted_phone_conversation(&state.db, &host_conversation_id, contact).await? {
        return Ok(conversation::get_conversation(&state.db, &id).await?);
    }
    let (title, character_id, meta) = if contact_kind == "custom" {
        let c = phone::get_custom_contact(&state.db, &contact_id)
            .await
            .map_err(|_| AppError::not_found("연락처를 찾을 수 없습니다"))?;
        if c.host_conversation_id.as_deref() != Some(host_conversation_id.as_str()) {
            return Err(AppError::validation("이 대화방의 연락처가 아닙니다", None));
        }
        let persona = conversation::resolve_conv_persona(&state.db, &host.persona_id, &host.character_id).await;
        let meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": persona }, "contact": { "kind": "custom", "id": c.id } } });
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
    Ok(conversation::create_conversation(
        &state.db,
        ConversationInput {
            host_conversation_id: Some(host_conversation_id.clone()),
            title,
            character_id,
            persona_id: host.persona_id.clone(),
            world_info_ids: host.world_info_ids.clone(),
            mode: "phone".into(),
            meta,
            images_enabled: Some(host.images_enabled),
        },
    )
    .await?)
}
