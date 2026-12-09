//! AI 메모 커맨드 (M49-7·13): 기억 탭에서 보기·고치기·지우기·고정·직접 더하기·순서. 모두 메모 id로.
//! AI 호출이 없고 플러그인이 꺼져 있어도 열려 있다(데이터 통제권)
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

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

async fn save_manual(state: &AppState, conversation_id: &str, list: &[ai_notes::Note]) -> Result<()> {
    chat_ui::patch_conversation_meta(&state.db, conversation_id, &serde_json::json!({ ai_notes::MANUAL_KEY: list }))
        .await
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_ai_notes(state: State<'_, AppState>, conversation_id: String) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 메모 고치기(`text`)·지우기(`text` 없음), id로. 직접 쓴 것은 대화 meta, AI가 남긴 것은 그 메시지 meta
#[tauri::command]
#[specta::specta]
pub async fn edit_ai_note(state: State<'_, AppState>, conversation_id: String, note_id: String, text: Option<String>) -> Result<AiNotesView> {
    if text.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(AppError::validation("메모 글이 비었습니다", None));
    }
    let conv = conv_of(&state, &conversation_id).await?;
    let mut manual = ai_notes::manual_of(conv.meta.as_ref());
    if manual.iter().any(|m| m.id == note_id) {
        if ai_notes::edit_manual(&mut manual, &note_id, text.as_deref(), now()) {
            save_manual(&state, &conversation_id, &manual).await?;
        }
    } else {
        let row: Option<(String,)> = sqlx::query_as("SELECT id FROM messages WHERE conversation_id = ? AND meta LIKE ? LIMIT 1")
            .bind(&conversation_id)
            .bind(format!("%\"{note_id}\"%"))
            .fetch_optional(&state.db)
            .await
            .map_err(AppError::from)?;
        let Some((mid,)) = row else {
            return Err(AppError::not_found(format!("메모가 없음: {note_id}")));
        };
        let msg = chat_ui::get_message(&state.db, &mid).await.map_err(AppError::from)?;
        let mut meta = msg.meta.unwrap_or_else(|| serde_json::json!({}));
        if ai_notes::edit_in_meta(&mut meta, &note_id, text.as_deref(), now()) {
            conversation::update_message_meta(&state.db, &mid, meta).await.map_err(AppError::from)?;
        }
    }
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 직접 쓴 메모 더하기. 지금 마지막 메시지 뒤 자리(분기는 이 자리로 자른다), 목록 끝 차례
#[tauri::command]
#[specta::specta]
pub async fn add_ai_note(state: State<'_, AppState>, conversation_id: String, kind: NoteKind, key: String, text: String) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    let last_seq: Option<i64> = sqlx::query_scalar("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
        .bind(&conversation_id)
        .fetch_one(&state.db)
        .await
        .map_err(AppError::from)?;
    let note = ai_notes::new_manual(kind, &key, &text, last_seq.unwrap_or(0), now()).map_err(|_| AppError::validation("메모 글이 비었습니다", None))?;
    let mut list = ai_notes::manual_of(conv.meta.as_ref());
    list.push(note);
    save_manual(&state, &conversation_id, &list).await?;
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 고정 켜기·끄기. 고정은 메모 하나가 아니라 그 식별자(`kind:key`)에 걸린다(AI가 같은 키를 새로 써도 이어짐)
#[tauri::command]
#[specta::specta]
pub async fn pin_ai_note(state: State<'_, AppState>, conversation_id: String, note_id: String, pinned: bool) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    let book = ai_notes::collect(&state.db, &conv, None).await?;
    let Some(n) = book.live.iter().find(|n| n.note.id == note_id) else {
        return Err(AppError::not_found(format!("메모가 없음: {note_id}")));
    };
    let pins = ai_notes::set_pinned(conv.meta.as_ref(), &n.note.ident(), pinned);
    chat_ui::patch_conversation_meta(&state.db, &conversation_id, &serde_json::json!({ ai_notes::PINNED_KEY: pins }))
        .await
        .map_err(AppError::from)?;
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}

/// 직접 쓴 메모 차례 바꾸기 (블록에 들어가는 차례)
#[tauri::command]
#[specta::specta]
pub async fn move_ai_note(state: State<'_, AppState>, conversation_id: String, note_id: String, up: bool) -> Result<AiNotesView> {
    let conv = conv_of(&state, &conversation_id).await?;
    let mut list = ai_notes::manual_of(conv.meta.as_ref());
    if ai_notes::move_manual(&mut list, &note_id, up, &ai_notes::pins_of(conv.meta.as_ref())) {
        save_manual(&state, &conversation_id, &list).await?;
    }
    let conv = conv_of(&state, &conversation_id).await?;
    ai_notes::view(&state.db, &conv).await
}
