//! AI 메모 커맨드 (M49-7): 기억 탭에서 보기·고치기·지우기·직접 더하기. AI 호출이 없고 플러그인이 꺼져 있어도 열려 있다(데이터 통제권)
use tauri::State;

use crate::{
    db::{chat_ui, conversation},
    error::{AppError, Result},
    service::memory::ai_notes::{self, AiNotesView, NoteKind},
    state::AppState,
};

async fn conv_of(state: &AppState, id: &str) -> Result<crate::models::conversation::Conversation> {
    conversation::get_conversation(&state.db, id).await.map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_ai_notes(state: State<'_, AppState>, conversation_id: String) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 메모 고치기(`text`)·지우기(`text` 없음). AI가 남긴 것은 `message_id`, 직접 쓴 것은 `manual_id`
#[tauri::command]
#[specta::specta]
pub async fn edit_ai_note(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: Option<String>,
    manual_id: Option<String>,
    kind: NoteKind,
    key: String,
    text: Option<String>,
) -> Result<AiNotesView> {
    if text.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(AppError::validation("메모 글이 비었습니다", None));
    }
    match (message_id, manual_id) {
        (Some(mid), _) => {
            let msg = chat_ui::get_message(&state.db, &mid).await.map_err(AppError::from)?;
            if msg.conversation_id != conversation_id {
                return Err(AppError::validation("다른 대화의 메시지입니다", None));
            }
            let mut meta = msg.meta.unwrap_or_else(|| serde_json::json!({}));
            if ai_notes::edit_in_meta(&mut meta, kind, &key, text.as_deref()) {
                conversation::update_message_meta(&state.db, &mid, meta).await.map_err(AppError::from)?;
            }
        }
        (None, Some(id)) => {
            let conv = conv_of(&state, &conversation_id).await?;
            let mut list = ai_notes::manual_of(conv.meta.as_ref());
            match text {
                Some(t) => {
                    for m in list.iter_mut().filter(|m| m.id == id) {
                        m.text = t
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(ai_notes::MAX_TEXT_CHARS)
                            .collect();
                    }
                }
                None => list.retain(|m| m.id != id),
            }
            chat_ui::patch_conversation_meta(&state.db, &conversation_id, &serde_json::json!({ ai_notes::MANUAL_KEY: list }))
                .await
                .map_err(AppError::from)?;
        }
        (None, None) => return Err(AppError::validation("고칠 메모를 고르세요", None)),
    }
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 직접 쓴 메모 더하기
#[tauri::command]
#[specta::specta]
pub async fn add_ai_note(state: State<'_, AppState>, conversation_id: String, kind: NoteKind, key: String, text: String) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    let note = ai_notes::new_manual(kind, &key, &text, chrono::Utc::now().timestamp_millis()).map_err(|reason| {
        AppError::validation(
            match reason {
                "no_key" => "목표·규칙에는 키가 필요합니다",
                _ => "메모 글이 비었습니다",
            },
            None,
        )
    })?;
    let mut list = ai_notes::manual_of(conv.meta.as_ref());
    list.push(note);
    chat_ui::patch_conversation_meta(&state.db, &conversation_id, &serde_json::json!({ ai_notes::MANUAL_KEY: list }))
        .await
        .map_err(AppError::from)?;
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}
