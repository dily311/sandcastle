//! 대화 화면 커맨드: 보내기/다시 생성/멈추기, 폴더, 대화 관리(이름·고정·이동·복제·분기·설정)
use tauri::{ipc::Channel, AppHandle, State};

use crate::{
    db::{chat_ui, conversation},
    error::{AppError, ErrorCode, Result},
    models::{
        ai_service::{PromptMessage, StreamPayload},
        conversation::{ChatTurn, Conversation, ConversationFolder, ConversationOptions},
        settings::AppSetting,
    },
    service::chat::chat_task::{self, ChatJob},
    state::AppState,
    sys::settings::SettingsState,
};

/// ChatManager(anyhow) 오류에서 원래 AppError(코드·재시도 여부)를 되살린다.
pub(crate) fn into_app_error(e: anyhow::Error) -> AppError {
    e.downcast::<AppError>()
        .unwrap_or_else(|e| AppError::ai_provider(ErrorCode::AiProviderError, e.to_string(), false))
}

fn found(ok: bool, what: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(AppError::not_found(format!("{what}을(를) 찾을 수 없음")))
    }
}

fn required(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::validation("이름이 비었음", None));
    }
    Ok(name.to_string())
}

// ---------- 보내기 ----------

/// 입력을 저장하고 응답을 만든다. `text`가 비었으면 이어서 응답만 (이어쓰기).
/// 생성은 작업(ChatStream)으로 돌아서 다른 대화로 옮겨 가도 계속되고, 앱이 꺼지면 다시 시도할 수 있다.
/// 응답 조각은 `on_event`로 흐르고, 저장된 메시지는 반환값으로 온다.
#[tauri::command]
#[specta::specta]
pub async fn chat_send(
    app: AppHandle,
    conversation_id: String,
    text: String,
    attachments: Vec<String>,
    ghost: bool,
    voice_call_id: Option<String>,
    operation_id: String,
    on_event: Channel<StreamPayload>,
) -> Result<ChatTurn> {
    use sha2::{Digest, Sha256};
    use tauri::Manager;
    let state = app.state::<AppState>();
    let db = &state.db;
    if operation_id.trim().is_empty() {
        return Err(AppError::validation("요청 ID가 필요합니다", None));
    }
    let request = format!(
        "send:{:?}",
        Sha256::digest(serde_json::json!([conversation_id, text, attachments, ghost, voice_call_id]).to_string()).as_slice()
    );
    let claimed = sqlx::query("INSERT INTO timeline_operations(id,request,result) VALUES(?,?,'') ON CONFLICT(id) DO NOTHING")
        .bind(&operation_id)
        .bind(&request)
        .execute(db)
        .await?;
    if claimed.rows_affected() == 0 {
        let result: String = sqlx::query_scalar("SELECT result FROM timeline_operations WHERE id=? AND request=?")
            .bind(&operation_id)
            .bind(&request)
            .fetch_one(db)
            .await?;
        let (user, assistant, delayed_until): (Option<String>, Option<String>, Option<i64>) =
            serde_json::from_str(&result).map_err(|_| AppError::validation("이미 처리 중이거나 결과를 확인해야 하는 요청입니다", None))?;
        let user = match user {
            Some(id) => Some(chat_ui::get_message(db, &id).await?),
            None => None,
        };
        let assistant = match assistant {
            Some(id) => Some(chat_ui::get_message(db, &id).await?),
            None => None,
        };
        return Ok(ChatTurn {
            user,
            assistant,
            delayed_until,
        });
    }
    let result = send_once(app.clone(), conversation_id, text, attachments, ghost, voice_call_id, on_event).await?;
    let ids = serde_json::json!([
        result.user.as_ref().map(|m| &m.id),
        result.assistant.as_ref().map(|m| &m.id),
        result.delayed_until
    ]);
    sqlx::query("UPDATE timeline_operations SET result=? WHERE id=?")
        .bind(ids.to_string())
        .bind(operation_id)
        .execute(db)
        .await?;
    Ok(result)
}

async fn send_once(
    app: AppHandle,
    conversation_id: String,
    text: String,
    attachments: Vec<String>,
    ghost: bool,
    voice_call_id: Option<String>,
    on_event: Channel<StreamPayload>,
) -> Result<ChatTurn> {
    let voice_call = voice_call_id.is_some();
    if voice_call && !attachments.is_empty() {
        return Err(AppError::validation("통화에는 파일을 첨부할 수 없습니다", None));
    }
    // 폰 답장 반응(늘 켜짐): 엔진이 도착 시각까지 기다린 뒤 생성한다 (자는 중이면 깨는 시각까지, 즉시 토큰 소비 방지)
    if !voice_call {
        if let Some(deferred) = crate::service::chat::delayed_reply::try_defer(&app, &conversation_id, &text, &attachments, ghost).await? {
            return Ok(deferred);
        }
    }
    let saved = chat_task::run(
        &app,
        &conversation_id,
        ChatJob::Send {
            text,
            attachments,
            ghost,
            voice_call,
            voice_call_id,
        },
        on_event,
    )
    .await?;
    chat_task::into_turn(saved)
}

/// 마지막 AI 메시지에 이어 쓰기 ("이어서 응답 받기", 5-E-26). 빈 보내기(chat_send "")는 새 AI 메시지를 만든다
#[tauri::command]
#[specta::specta]
pub async fn chat_continue(app: AppHandle, conversation_id: String, on_event: Channel<StreamPayload>) -> Result<ChatTurn> {
    let saved = chat_task::run(&app, &conversation_id, ChatJob::Continue, on_event).await?;
    chat_task::into_turn(saved)
}

/// 마지막 AI 메시지 다시 만들기. `swipe`면 스와이프로 쌓고, 아니면 스와이프를 버리고 바꾼다. `extra`는 이번 생성에만 붙이는 지시.
#[tauri::command]
#[specta::specta]
pub async fn chat_regenerate(
    app: AppHandle,
    conversation_id: String,
    swipe: bool,
    extra: Option<String>,
    on_event: Channel<StreamPayload>,
) -> Result<ChatTurn> {
    // 지시는 이번 생성에만 붙는다 (비면 평범한 다시 생성)
    let extra = extra.as_deref().and_then(crate::service::chat::chat_manager::clean_extra);
    let saved = chat_task::run(&app, &conversation_id, ChatJob::Regenerate { swipe, extra, auto: None }, on_event).await?;
    chat_task::into_turn(saved)
}

/// 진행 중인 응답 멈추기 (받은 데까지는 저장됨). 멈출 게 있었으면 true
#[tauri::command]
#[specta::specta]
pub async fn chat_cancel(app: AppHandle, conversation_id: String) -> Result<bool> {
    chat_task::cancel(&app, &conversation_id).await
}

/// 이 AI 메시지를 만들 때 실제로 보낸 프롬프트 (없으면 null: 가져온 메시지, 취소된 응답 등)
#[tauri::command]
#[specta::specta]
pub async fn get_message_prompt(state: State<'_, AppState>, message_id: String) -> Result<Option<PromptMessage>> {
    let v = chat_ui::get_prompt(&state.db, &message_id).await?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}

// ---------- 폴더 ----------

#[tauri::command]
#[specta::specta]
pub async fn list_conversation_folders(state: State<'_, AppState>, character_id: String) -> Result<Vec<ConversationFolder>> {
    Ok(chat_ui::list_folders(&state.db, &character_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn create_conversation_folder(state: State<'_, AppState>, character_id: String, name: String) -> Result<ConversationFolder> {
    let name = required(&name)?;
    Ok(chat_ui::create_folder(&state.db, &character_id, &name).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn rename_conversation_folder(state: State<'_, AppState>, id: String, name: String) -> Result<()> {
    let name = required(&name)?;
    found(chat_ui::rename_folder(&state.db, &id, &name).await?, "폴더")
}

/// 폴더만 지운다. 안의 대화는 폴더 밖으로 나온다.
#[tauri::command]
#[specta::specta]
pub async fn delete_conversation_folder(state: State<'_, AppState>, id: String) -> Result<()> {
    found(chat_ui::delete_folder(&state.db, &id).await?, "폴더")
}

// ---------- 대화 관리 ----------

#[tauri::command]
#[specta::specta]
pub async fn rename_conversation(state: State<'_, AppState>, id: String, title: String) -> Result<()> {
    let title = required(&title)?;
    found(chat_ui::rename_conversation(&state.db, &id, &title).await?, "대화")
}

#[tauri::command]
#[specta::specta]
pub async fn set_conversation_pinned(state: State<'_, AppState>, id: String, pinned: bool) -> Result<()> {
    found(chat_ui::set_pinned(&state.db, &id, pinned).await?, "대화")
}

/// 캐릭터 통계 (캐릭터 페이지 통계 탭, 5-E-12). 누르기 전에는 읽지 않는다
#[tauri::command]
#[specta::specta]
pub async fn get_character_stats(state: State<'_, AppState>, character_id: String, tz_offset_min: i64) -> Result<chat_ui::CharacterStats> {
    Ok(chat_ui::character_stats(&state.db, &character_id, tz_offset_min).await?)
}

/// 대화 목록 검색 `mes:글` — 그 글이 든 메시지들 (대화 id·메시지 id·앞뒤 조금, 빈 글이면 없음)
#[tauri::command]
#[specta::specta]
pub async fn find_conversations_by_message(state: State<'_, AppState>, character_id: Option<String>, text: String) -> Result<Vec<chat_ui::MessageHit>> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(vec![]);
    }
    Ok(chat_ui::messages_with_text(&state.db, character_id.as_deref(), t).await?)
}

/// 읽기 모드 켜기/끄기 (켜면 보내는 줄을 숨김)
#[tauri::command]
#[specta::specta]
pub async fn set_conversation_read_mode(state: State<'_, AppState>, id: String, on: bool) -> Result<()> {
    found(chat_ui::set_read_mode(&state.db, &id, on).await?, "대화")
}

/// 폴더로 옮기기. `folder_id`가 null이면 폴더 밖으로
#[tauri::command]
#[specta::specta]
pub async fn move_conversation(state: State<'_, AppState>, id: String, folder_id: Option<String>) -> Result<()> {
    found(chat_ui::move_to_folder(&state.db, &id, folder_id.as_deref()).await?, "대화")
}

/// 대화별 페르소나·프리셋·API (프리셋/API가 null이면 앱 설정의 선택값을 씀)
#[tauri::command]
#[specta::specta]
pub async fn set_conversation_options(state: State<'_, AppState>, id: String, options: ConversationOptions) -> Result<Conversation> {
    found(chat_ui::set_options(&state.db, &id, &options).await?, "대화")?;
    Ok(conversation::get_conversation(&state.db, &id).await?)
}

/// 대화 통째로 복제
#[tauri::command]
#[specta::specta]
pub async fn duplicate_conversation(state: State<'_, AppState>, id: String) -> Result<Conversation> {
    let src = conversation::get_conversation(&state.db, &id).await?;
    if src.mode == "chat" || src.host_conversation_id.is_some() {
        return crate::service::timeline::fork(&state.db, &id, None, &uuid::Uuid::new_v4().to_string()).await;
    }
    let new_id = chat_ui::copy_conversation(&state.db, &id, &format!("{} (복제)", src.title), None).await?;
    Ok(conversation::get_conversation(&state.db, &new_id).await?)
}

/// 폰 대화를 일반 대화로 (5-E-20-3): 원본은 그대로 두고 일반 대화 모드로 복사한다
#[tauri::command]
#[specta::specta]
pub async fn copy_conversation_as_chat(state: State<'_, AppState>, id: String) -> Result<Conversation> {
    let src = conversation::get_conversation(&state.db, &id).await?;
    let new_id = chat_ui::copy_room(&state.db, &id, &format!("{} (대화)", src.title), None, true).await?;
    Ok(conversation::get_conversation(&state.db, &new_id).await?)
}

/// 게임 플레이 기록을 SillyTavern 채팅(.jsonl)으로 (5-E-20-3). 연출 태그는 걷고 선택지는 줄로. 메시지 수를 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn export_game_session(state: State<'_, AppState>, session_id: String, path: String) -> Result<u32> {
    use crate::service::import::sillytavern::export::{strip_game_tags, to_jsonl, JsonlChat, JsonlOptions};
    let session = crate::db::game::get_game_player_sessions(&state.db, &session_id).await?;
    let game = crate::db::game::get_game_project(&state.db, &session.game_id).await?;
    let rows = crate::db::game::get_session_game_messages(&state.db, &session_id).await?;
    let messages: Vec<crate::models::conversation::Message> = rows
        .into_iter()
        .map(|m| crate::models::conversation::Message {
            id: m.id,
            conversation_id: m.conversation_id,
            seq: m.seq as i64,
            role: m.role,
            name: m.name,
            content: strip_game_tags(&m.content),
            character_id: None,
            meta: None,
            created_at: m.created_at,
            updated_at: m.updated_at,
        })
        .filter(|m| !m.content.trim().is_empty())
        .collect();
    let out = to_jsonl(
        &JsonlChat {
            user_name: "나",
            char_name: &game.title,
            created_at: messages.first().map_or(0, |m| m.created_at),
            conv_meta: None,
            messages: &messages,
            persona_file: None,
        },
        &JsonlOptions::default(),
    );
    std::fs::write(&path, out).map_err(|e| AppError::io(format!("파일을 쓸 수 없습니다: {e}")))?;
    Ok(messages.len() as u32)
}

/// 분기 나누기: 이 메시지까지 복사한 새 대화
#[tauri::command]
#[specta::specta]
pub async fn branch_conversation(state: State<'_, AppState>, id: String, message_id: String, operation_id: String) -> Result<Conversation> {
    crate::service::timeline::fork(&state.db, &id, Some(&message_id), &operation_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn timeline_transition(app: AppHandle, from: String, to: String, operation_id: String, on_event: Channel<StreamPayload>) -> Result<ChatTurn> {
    use tauri::Manager;
    crate::sys::plugins::require(&app, crate::sys::plugins::id::PHONE)?;
    let db = &app.state::<AppState>().db;
    if let Some(reply) = crate::service::timeline::meeting_reply(&mut *db.acquire().await?, &from, &to, &operation_id).await? {
        return chat_task::into_turn(vec![reply]);
    }
    let saved = chat_task::run(&app, &to, ChatJob::Meet { from, operation_id }, on_event).await?;
    chat_task::into_turn(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn timeline_phone(state: State<'_, AppState>, room: String, active: Option<bool>) -> Result<serde_json::Value> {
    if let Some(active) = active {
        crate::service::timeline::choose_route(&state.db, &room, active).await?;
    }
    crate::service::timeline::route_status(&state.db, &room).await
}

/// 화면에 보일 메시지 (role, 원문)
#[derive(serde::Deserialize, specta::Type)]
pub struct DisplayItem {
    pub role: String,
    pub content: String,
}

/// 메시지들을 화면용으로: 표시용 정규식 + {{char}}/{{user}} 이름. 순서대로, 마지막이 가장 최근
#[tauri::command]
#[specta::specta]
pub async fn display_messages(
    state: State<'_, AppState>,
    settings: State<'_, SettingsState<AppSetting>>,
    conversation_id: String,
    items: Vec<DisplayItem>,
) -> Result<Vec<String>> {
    use crate::service::chat::{
        chat_manager::current_conv_request,
        regex_processor::{RegexMacros, RegexProcessor},
    };
    let conv = conversation::get_conversation(&state.db, &conversation_id).await?;
    let character = conversation::get_character(&state.db, &conv.character_id).await.ok();
    let char_name = character.as_ref().map(|c| c.name.clone()).unwrap_or_default();
    let char_default = character.and_then(|c| c.default_prompt_preset_id);
    let fallback = current_conv_request(&settings).map(|r| r.preset_id).unwrap_or_default();
    let preset_id = conv
        .prompt_preset_id
        .clone()
        .filter(|s| !s.is_empty())
        .or(char_default.filter(|s| !s.is_empty()))
        .or(Some(fallback).filter(|s| !s.is_empty()));
    let persona_id = conversation::resolve_conv_persona(&state.db, &conv.persona_id, &conv.character_id).await;
    let user_name = conversation::get_persona(&state.db, &persona_id).await.map(|p| p.name).unwrap_or_default();
    let regex = RegexProcessor::load(&state.db, Some(&conv.character_id), preset_id.as_deref(), RegexMacros { char_name, user_name }).await?;
    let n = items.len();
    Ok(items
        .iter()
        .enumerate()
        .map(|(i, m)| regex.for_display_in(&m.content, &m.role, n - 1 - i, conv.read_mode))
        .collect())
}

/// 최근 AI 응답 한 개의 입력·캐시 토큰 (공급자가 알려 준 값. 모르면 None)
#[derive(Debug, Clone, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheTurn {
    pub message_id: String,
    /// 응답이 끝난 시각 (ms)
    pub at: Option<i64>,
    pub model: Option<String>,
    /// 전체 입력 토큰 (캐시분 포함)
    pub input_tokens: Option<u64>,
    /// 캐시에서 읽은 입력 토큰
    pub cached_tokens: Option<u64>,
    /// 새로 캐시에 쓴 입력 토큰 (Claude 등 알려 주는 공급자만)
    pub cache_write_tokens: Option<u64>,
}

/// 프롬프트 캐싱 진단 정보 (컨텍스트 미터의 캐싱 상태 원·툴팁에서 사용)
#[derive(Debug, Clone, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextCacheDiag {
    /// 대화 앞부분 중 다음 턴에도 그대로 유지되는 고정 구간 추정 토큰
    pub stable_prefix_tokens: u32,
    /// 컨텍스트 한도로 오래된 대화가 잘려 매 턴 대화 기록 앞부분이 밀리는지
    pub history_truncated: bool,
    /// 작가 노트·깊이 지정 블록이 대화 중간에 끼어 고정 앞부분을 자르는지
    pub mid_chat_injection: bool,
    /// 상단 고정 구간에 실시간 시각 매크로({{phone_time}}, {{phone_datetime}})가 들어 있는지
    pub has_volatile_time_macro: bool,
    /// 대화 기록 앞에 키워드 발동형(비상시) 월드인포가 배치되어 있는지
    pub has_dynamic_wi_before_chat: bool,
    /// 상단 고정 구간에 AI 변수({{vars}} / {{getvar::}})가 들어 있는지
    pub has_vars_in_system: bool,
    /// 직전 AI 응답에서 공급자가 알려준 프롬프트 캐시 적중 토큰 수
    pub last_cached_tokens: Option<u64>,
    /// 직전 AI 응답을 만든 모델 id
    pub last_model: Option<String>,
    /// 직전 AI 응답이 끝난 시각 (ms). 캐시가 시간이 지나 사라졌는지 가늠한다
    pub last_response_at: Option<i64>,
    /// 직전 요청 뒤 고정 앞부분(설정·캐릭터·월드인포 등)이 바뀌었는지 — 다음 요청은 캐시를 새로 만든다
    pub prefix_changed: bool,
    /// 직전 요청 뒤 바뀐 고정 앞부분 항목 키 목록 (예: "world_info", "character", "preset:② 서술")
    pub prefix_changed_parts: Vec<String>,
    /// 직전 응답이 앞선 응답 대비 캐시를 못 썼을 때 바뀐 앞부분 항목 키 목록
    pub last_miss_changed_parts: Vec<String>,
    /// 직전 응답 시작 시각과 바로 앞 응답 완료 시각 사이의 간격 (ms). 캐시 TTL 만료 판별용
    pub last_miss_gap_ms: Option<i64>,
    /// 직전보다 앞선 응답 중 캐시를 쓴 것이 있었는지
    pub had_earlier_hit: bool,
    /// 기억 그래프 정적 기억 스냅샷이 직전 요청과 달라져 캐시가 갱신되는지 (5-P-3)
    pub memory_static_changed: bool,
    /// 정적 기억 변경 사유 (pinned_changed | node_edited | node_deleted | phone_link_changed | snapshot_changed)
    pub memory_cache_break_reason: Option<String>,
    /// 최근 AI 응답들의 캐시 기록 (오래된 것부터, 최대 10개)
    pub recent: Vec<CacheTurn>,
}

/// 시스템 토큰 출처별 나눔 (M97-13). 세 값의 합 = `ContextUsage::system`
#[derive(serde::Serialize, specta::Type, Default, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SystemParts {
    /// 월드인포(로어북·출연진 설명)
    pub world_info: u32,
    /// 기본 프롬프트: 프리셋 블록·캐릭터·페르소나·예시 대화·작가 노트 등
    pub base: u32,
    /// 기능 규칙(폰·메모·요약 등 코어 플러그인이 넣는 규칙)과 커뮤니티 플러그인 블록
    pub plugins: u32,
}

/// 컨텍스트 사용량 (오른쪽 패널). 대화 화면은 지금 상태로 계산하고, 게임은 마지막 프롬프트 기준
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    /// 프롬프트 토큰 합계 (계산할 수 없으면 None)
    pub used: Option<u32>,
    /// 그중 시스템(규칙·캐릭터·프리셋·월드인포·노트 등)
    pub system: u32,
    /// 시스템 토큰을 출처별로 나눈 것 (M97-13)
    pub system_parts: SystemParts,
    /// 그중 대화 기록
    pub history: u32,
    /// 대화 기록에 들어간 메시지 수
    pub history_count: u32,
    /// 전체 컨텍스트 한도 (응답 몫 포함)
    pub limit: u32,
    /// 응답 몫으로 비워 두는 토큰
    pub reserved: u32,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    /// 현재 적용된 API 연결 형식 (openai / claude / gemini / vertexai)
    pub api_format: Option<String>,
    /// 현재 적용된 API 연결 주소
    pub base_url: Option<String>,
    /// 커뮤니티 플러그인이 마지막 응답에 더한 프롬프트 블록 (6-D-5)
    pub plugins: Vec<crate::service::community::prompt_hook::PluginPromptUse>,
    /// 마지막 응답에서 지난 대화를 떠올린 기록 (3-C-5). 자동 회상이 꺼져 있으면 None
    pub memory_recall: Option<crate::service::memory::recall::RecallMeta>,
    /// 마지막 응답에서 기억 그래프 동적 회상으로 주입된 기록 (5-P-3). 기억 그래프가 꺼져 있으면 None
    pub memory_graph_recall: Option<crate::service::memory_graph::recall::GraphRecallMeta>,
    /// 지금 컨텍스트에 들어가는 대화 요약 (3-D, 시스템 토큰에 포함)
    pub summary: Option<crate::service::summary::SummaryUse>,
    /// 고급 기억: 요약돼 history에서 뺀 원문 수와 줄거리 블록 토큰
    pub memory_summary: Option<crate::service::memory_graph::summarize::SummaryApplied>,
    /// 요약이 켜졌는데 컨텍스트 예산 때문에 빠진, 아직 요약 안 된 메시지 수 (M79). 0이면 빠진 것 없음
    pub unsummarized_dropped: u32,
    /// 프롬프트 캐싱 진단 정보
    pub cache: Option<ContextCacheDiag>,
}

#[tauri::command]
#[specta::specta]
pub async fn context_usage(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: State<'_, SettingsState<AppSetting>>,
    conversation_id: String,
) -> Result<ContextUsage> {
    crate::service::chat::chat_manager::compute_context_usage(Some(&app), &state.db, &settings, &conversation_id).await
}

/// 보낼 프롬프트 미리보기 (5-O-1): 입력칸 글까지 넣어 다음 응답에 보낼 프롬프트를 조립 (AI 호출 없음)
#[tauri::command]
#[specta::specta]
pub async fn preview_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: State<'_, SettingsState<AppSetting>>,
    conversation_id: String,
    draft: String,
) -> Result<crate::models::ai_service::PromptMessage> {
    crate::service::chat::chat_manager::preview_prompt(Some(&app), &state.db, &settings, &conversation_id, &draft).await
}

/// 대화 하나를 파일로 내보내기. format: "jsonl"(SillyTavern 채팅) | "jsonl-img"(같은데 `<cg>키</cg>` → `{{img::키}}`) | "txt"(읽기용 글)
#[tauri::command]
#[specta::specta]
pub async fn export_conversation(state: State<'_, AppState>, id: String, format: String, path: String) -> Result<u32> {
    use crate::service::import::sillytavern::export::{to_jsonl, JsonlChat, JsonlOptions};
    let conv = conversation::get_conversation(&state.db, &id).await?;
    let messages = conversation::get_messages(&state.db, &id, i64::MAX, None).await?;
    let char_name = conversation::get_character(&state.db, &conv.character_id)
        .await
        .map(|c| c.name)
        .unwrap_or_else(|_| "Character".into());
    let user_name = conversation::get_persona(
        &state.db,
        &conversation::resolve_conv_persona(&state.db, &conv.persona_id, &conv.character_id).await,
    )
    .await
    .map(|p| p.name)
    .unwrap_or_else(|_| "User".into());
    let iso = |ms: i64| {
        chrono::DateTime::from_timestamp_millis(ms)
            .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .unwrap_or_default()
    };

    let out = match format.as_str() {
        "jsonl" | "jsonl-img" => to_jsonl(
            &JsonlChat {
                user_name: &user_name,
                char_name: &char_name,
                created_at: conv.created_at,
                conv_meta: conv.meta.as_ref(),
                messages: &messages,
                persona_file: None,
            },
            &JsonlOptions {
                cg_as_img: format == "jsonl-img",
            },
        ),
        "txt" => {
            let mut s = format!("{}\n{} · {}\n\n", conv.title, char_name, iso(conv.created_at));
            for m in &messages {
                let name = m
                    .name
                    .clone()
                    .unwrap_or_else(|| if m.role == "user" { user_name.clone() } else { char_name.clone() });
                // 사용자 삽화(5-O-4)는 텍스트로 내보내지 않는다
                s.push_str(&format!("{name}:\n{}\n\n", crate::service::chat::illust::strip(&m.content)));
            }
            s
        }
        _ => return Err(AppError::validation(format!("모르는 형식: {format}"), None)),
    };
    std::fs::write(&path, out).map_err(|e| AppError::io(format!("파일을 쓸 수 없습니다: {e}")))?;
    Ok(messages.len() as u32)
}

/// 대화 meta에 키를 합친다 (작가 노트, 메모 등). 값이 null이면 그 키를 지움
#[tauri::command]
#[specta::specta]
pub async fn patch_conversation_meta(state: State<'_, AppState>, id: String, patch: serde_json::Value) -> Result<Conversation> {
    if !patch.is_object() {
        return Err(AppError::validation("patch는 객체여야 합니다", None));
    }
    chat_ui::patch_conversation_meta(&state.db, &id, &patch).await?;
    Ok(conversation::get_conversation(&state.db, &id).await?)
}

/// 메시지 여러 개 한 번에 지우기. 지운 개수를 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn delete_messages(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> Result<u32> {
    let convs = crate::service::memory::maintain::conversations_of(&state.db, &ids).await;
    // AI 변수 (5-F-4-4-2): 지울 메시지들이 바꾼 몫을 지운 뒤 되돌린다 (대화마다, 뒤 메시지부터)
    let mut doomed = vec![];
    for id in &ids {
        if let Ok(m) = chat_ui::get_message(&state.db, id).await {
            doomed.push(m);
        }
    }
    let mut max_before: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for m in &doomed {
        if !max_before.contains_key(&m.conversation_id) {
            let max: Option<i64> = sqlx::query_scalar("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
                .bind(&m.conversation_id)
                .fetch_one(&state.db)
                .await?;
            max_before.insert(m.conversation_id.clone(), max.unwrap_or(0));
        }
    }
    let mut tx = state.db.begin().await?;
    let mut n = 0;
    for id in &ids {
        n += sqlx::query("DELETE FROM messages WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as u32;
    }
    tx.commit().await?;
    let mut conv_ids: Vec<String> = doomed.iter().map(|m| m.conversation_id.clone()).collect();
    conv_ids.sort();
    conv_ids.dedup();
    // 고급 기억: 지운 메시지를 덮은 요약 조각은 무효, 꼬리를 지웠으면 seq가 다시 쓰일 수 있으니 그 뒤 조각·커서를 되감는다
    for m in &doomed {
        let _ = crate::service::memory_graph::summarize::mark_stale_for_message(&state.db, &m.conversation_id, &m.id).await;
    }
    for (c, before) in &max_before {
        let after: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM messages WHERE conversation_id = ?")
            .bind(c)
            .fetch_one(&state.db)
            .await?;
        if after < *before {
            let mode: Option<String> = sqlx::query_scalar("SELECT mode FROM conversations WHERE id = ?")
                .bind(c)
                .fetch_optional(&state.db)
                .await?;
            let scope = if mode.as_deref() == Some("phone") {
                crate::service::memory_graph::MemoryScope::PhoneMsg
            } else {
                crate::service::memory_graph::MemoryScope::Chat
            };
            let _ = crate::service::memory_graph::sources::on_tail_rollback(&state.db, scope, c, after).await;
            let _ = crate::service::memory_graph::summarize::on_tail_rollback(&state.db, c, after).await;
        }
    }
    for c in conv_ids {
        crate::service::chat::vars::revert_messages(&state.db, &c, &doomed).await?;
    }
    crate::service::memory::maintain::after_message_change(&app, &state.db, convs);
    Ok(n)
}

/// linter가 고친 글을 원문으로 (그 뒤 또 고쳤으면 거절). 플러그인이 꺼져 있어도 된다 — 되돌리기는 언제나 (3-B-3)
#[tauri::command]
#[specta::specta]
pub async fn revert_lint(state: State<'_, AppState>, message_id: String) -> Result<crate::models::conversation::Message> {
    crate::service::chat::lint::revert(&state.db, &message_id).await?;
    Ok(crate::db::chat_ui::get_message(&state.db, &message_id).await?)
}
