//! 다인봇 출연진 (M46): 캐릭터·대화방 출연진, 그림, 다인봇 스위치
use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::{
    error::{AppError, Result},
    models::cast::{CastMember, CastMemberImage, CastMemberInput, RoomCast},
    service::chat::cast,
    state::AppState,
};

fn base(app: &AppHandle) -> Result<PathBuf> {
    crate::commands::character_image::app_data_dir(app)
}

/// 캐릭터의 출연진 (꺼진 것 포함)
#[tauri::command]
#[specta::specta]
pub async fn list_character_cast(state: State<'_, AppState>, character_id: String) -> Result<Vec<CastMember>> {
    Ok(crate::db::cast::list_character_cast(&state.db, &character_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// 출연진 하나 (대화방 폰 창·SNS가 상대 이름·그림을 찾을 때)
#[tauri::command]
#[specta::specta]
pub async fn get_cast_member(state: State<'_, AppState>, id: String) -> Result<CastMember> {
    crate::db::cast::get_cast_member(&state.db, &id)
        .await
        .map(Into::into)
        .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))
}

/// 대화방 폰의 출연진 연락처: 다인봇 스위치와 상관없이 켜진 것, 대화방에서 끈 것 빼고, 같은 이름은 한 번
#[tauri::command]
#[specta::specta]
pub async fn list_room_phone_cast(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<CastMember>> {
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id)
        .await
        .map_err(|_| AppError::not_found("대화방을 찾을 수 없습니다"))?;
    Ok(cast::phone_cast(&state.db, &conversation_id, &conv.character_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// 대화방의 다인봇 상태와 출연진 (캐릭터 출연진 + 대화방 출연진, 그림 포함)
#[tauri::command]
#[specta::specta]
pub async fn get_room_cast(app: AppHandle, state: State<'_, AppState>, conversation_id: String) -> Result<RoomCast> {
    cast::room_cast(&state.db, &base(&app)?, &conversation_id).await
}

/// 출연진 만들기(id 없음)·고치기. 새로 고른 그림은 앱 아바타 폴더로 복사해 둔다
#[tauri::command]
#[specta::specta]
pub async fn upsert_cast_member(app: AppHandle, state: State<'_, AppState>, mut input: CastMemberInput) -> Result<CastMember> {
    if let Some(src) = input.avatar.as_deref().filter(|p| !p.is_empty()) {
        let dir = base(&app)?.join("characters").join("avatars");
        if !std::path::Path::new(src).starts_with(&dir) {
            input.avatar = Some(crate::commands::conversation::copy_avatar(&dir, src, "cast")?);
        }
    }
    cast::upsert_member(&state.db, input).await
}

/// 같은 주인 안에서 순서 바꾸기
#[tauri::command]
#[specta::specta]
pub async fn reorder_cast_members(state: State<'_, AppState>, ids: Vec<String>) -> Result<()> {
    cast::reorder_members(&state.db, &ids).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_cast_member(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<()> {
    cast::delete_member(&state.db, &base(&app)?, &id).await?;
    // 같이 지운 폰 대화의 공유 기억이 호스트 대화방의 정적 기억 캐시에 남지 않게
    crate::service::memory_graph::static_block::invalidate_all_with_reason(
        crate::service::memory_graph::static_block::StaticMemoryChangeReason::PhoneLinkChanged,
    );
    Ok(())
}

/// 캐릭터 출연진을 이 대화방에서만 끄기·다시 켜기
#[tauri::command]
#[specta::specta]
pub async fn set_room_cast_off(state: State<'_, AppState>, conversation_id: String, cast_member_id: String, off: bool) -> Result<()> {
    let m = crate::db::cast::get_cast_member(&state.db, &cast_member_id)
        .await
        .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
    if m.character_id.is_none() {
        return Err(AppError::validation("대화방 출연진은 출연진 자체를 끄거나 지워 주세요", None));
    }
    let now = chrono::Utc::now().timestamp_millis();
    crate::db::cast::set_cast_off(&state.db, &conversation_id, &cast_member_id, off, now).await?;
    Ok(())
}

/// 캐릭터의 다인봇 스위치
#[tauri::command]
#[specta::specta]
pub async fn set_character_multi_char(state: State<'_, AppState>, character_id: String, enabled: bool) -> Result<()> {
    if !crate::db::cast::set_character_multi_char(&state.db, &character_id, enabled).await? {
        return Err(AppError::not_found("캐릭터를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 캐릭터의 다인봇 스위치 읽기
#[tauri::command]
#[specta::specta]
pub async fn get_character_multi_char(state: State<'_, AppState>, character_id: String) -> Result<bool> {
    Ok(crate::db::cast::multi_char_flags(&state.db, "", &character_id).await?.0)
}

/// 대화방의 다인봇 스위치: None이면 캐릭터를 따름
#[tauri::command]
#[specta::specta]
pub async fn set_conversation_multi_char(state: State<'_, AppState>, conversation_id: String, enabled: Option<bool>) -> Result<()> {
    if !crate::db::cast::set_conversation_multi_char(&state.db, &conversation_id, enabled).await? {
        return Err(AppError::not_found("대화를 찾을 수 없습니다"));
    }
    Ok(())
}

/// 출연진들의 그림
#[tauri::command]
#[specta::specta]
pub async fn list_cast_member_images(app: AppHandle, state: State<'_, AppState>, member_ids: Vec<String>) -> Result<Vec<CastMemberImage>> {
    cast::list_images(&state.db, &base(&app)?, &member_ids).await
}

/// 그림 넣기 (감정 이름 = 파일 이름, 같은 감정이면 그림을 바꿈)
#[tauri::command]
#[specta::specta]
pub async fn add_cast_member_images(app: AppHandle, state: State<'_, AppState>, member_id: String, paths: Vec<String>) -> Result<Vec<CastMemberImage>> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    cast::add_images(&state.db, &base(&app)?, &member_id, &paths).await
}

/// 감정 이름 바꾸기 (빈 글 = 기본 그림)
#[tauri::command]
#[specta::specta]
pub async fn update_cast_member_image(app: AppHandle, state: State<'_, AppState>, id: String, emotion: String) -> Result<CastMemberImage> {
    cast::set_image_emotion(&state.db, &base(&app)?, &id, &emotion).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_cast_member_image(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<()> {
    cast::delete_image(&state.db, &base(&app)?, &id).await
}

/// 출연진으로 가져올 수 있는 로어북 항목 (캐릭터 또는 대화방의 로어북)
#[tauri::command]
#[specta::specta]
pub async fn list_cast_candidates(
    state: State<'_, AppState>,
    character_id: Option<String>,
    conversation_id: Option<String>,
) -> Result<Vec<crate::models::cast::CastCandidate>> {
    cast::lorebook_candidates(&state.db, character_id.as_deref(), conversation_id.as_deref()).await
}

/// 로어북 항목들을 출연진으로 가져오기. 원본은 그대로 두거나 끄거나 지운다
#[tauri::command]
#[specta::specta]
pub async fn import_cast_from_lorebook(
    state: State<'_, AppState>,
    character_id: Option<String>,
    conversation_id: Option<String>,
    entry_ids: Vec<String>,
    source: cast::CastSourceAction,
) -> Result<Vec<CastMember>> {
    let out = cast::import_from_lorebook(&state.db, character_id, conversation_id, &entry_ids, source).await?;
    Ok(out)
}
