//! 폰 SNS 앱 커맨드 (5-M-2-1, ADR-040): 게시물·댓글 저장. 코어 플러그인 `sns`가 꺼져 있으면 거절한다
use tauri::{AppHandle, State};

use crate::{
    db::sns,
    error::{AppError, Result},
    models::sns::{SnsComment, SnsCommentInput, SnsPost, SnsPostInput, APPS, AUTHOR_KINDS},
    service::data::trash::{TrashItem, TrashKind},
    state::AppState,
    sys::plugins,
};

fn check_app(app: &str) -> Result<()> {
    if !APPS.contains(&app) {
        return Err(AppError::validation(format!("알 수 없는 SNS 앱: {app}"), None));
    }
    Ok(())
}

fn check_owner(kind: &str) -> Result<()> {
    if !crate::db::phone::valid_kind(kind) {
        return Err(AppError::validation(format!("폰 주인 종류는 persona 또는 character여야 합니다: {kind}"), None));
    }
    Ok(())
}

fn check_author(kind: &str, id: &Option<String>, name: &str) -> Result<()> {
    if !AUTHOR_KINDS.contains(&kind) {
        return Err(AppError::validation(format!("올린 사람 종류가 틀림: {kind}"), None));
    }
    if kind != "extra" && id.as_deref().is_none_or(|s| s.trim().is_empty()) {
        return Err(AppError::validation("캐릭터·페르소나가 올린 글에는 id가 있어야 합니다", None));
    }
    if name.trim().is_empty() {
        return Err(AppError::validation("올린 사람 이름이 비어 있음", None));
    }
    Ok(())
}

/// 그 앱·폰 주인의 게시물 (새것부터, 댓글 포함)
#[tauri::command]
#[specta::specta]
pub async fn list_sns_posts(app: AppHandle, state: State<'_, AppState>, sns_app: String, owner_kind: String, owner_id: String) -> Result<Vec<SnsPost>> {
    plugins::require(&app, plugins::id::SNS)?;
    check_app(&sns_app)?;
    check_owner(&owner_kind)?;
    Ok(sns::get_all_sns_posts(&state.db, &sns_app, &owner_kind, &owner_id).await?)
}

/// 게시물 쓰기·고치기 (id가 있으면 고침)
#[tauri::command]
#[specta::specta]
pub async fn save_sns_post(app: AppHandle, state: State<'_, AppState>, input: SnsPostInput) -> Result<SnsPost> {
    plugins::require(&app, plugins::id::SNS)?;
    check_app(&input.app)?;
    check_owner(&input.owner_kind)?;
    check_author(&input.author_kind, &input.author_id, &input.author_name)?;
    if input.caption.trim().is_empty() && input.image_path.is_none() && input.image_prompt.trim().is_empty() {
        return Err(AppError::validation("글이나 그림이 있어야 합니다", None));
    }
    let id = sns::upsert_sns_posts(&state.db, &input).await?;
    Ok(sns::get_sns_post(&state.db, &id).await?)
}

/// 게시물 지우기 → 휴지통 (댓글도 같이, 되살릴 수 있음)
#[tauri::command]
#[specta::specta]
pub async fn delete_sns_post(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<TrashItem> {
    crate::commands::data::move_to_trash(&app, &state, TrashKind::SnsPost, &id).await
}

/// 좋아요 (AI를 부르지 않음)
#[tauri::command]
#[specta::specta]
pub async fn set_sns_post_liked(app: AppHandle, state: State<'_, AppState>, id: String, liked: bool) -> Result<SnsPost> {
    plugins::require(&app, plugins::id::SNS)?;
    sns::update_sns_post_liked(&state.db, &id, liked).await?;
    Ok(sns::get_sns_post(&state.db, &id).await?)
}

/// 댓글 쓰기·고치기
#[tauri::command]
#[specta::specta]
pub async fn save_sns_comment(app: AppHandle, state: State<'_, AppState>, input: SnsCommentInput) -> Result<SnsComment> {
    plugins::require(&app, plugins::id::SNS)?;
    check_author(&input.author_kind, &input.author_id, &input.author_name)?;
    if input.text.trim().is_empty() {
        return Err(AppError::validation("댓글이 비어 있음", None));
    }
    let id = sns::upsert_sns_comments(&state.db, &input).await?;
    let post = sns::get_sns_post(&state.db, &input.post_id).await?;
    post.comments
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| AppError::not_found("댓글을 찾을 수 없음"))
}

/// 댓글 지우기 (화면에서 확인을 받음)
#[tauri::command]
#[specta::specta]
pub async fn delete_sns_comment(state: State<'_, AppState>, id: String) -> Result<bool> {
    Ok(sns::delete_sns_comments(&state.db, &id).await?)
}
