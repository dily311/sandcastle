//! IPC handlers for translation, speech, and pictures.

use std::future::Future;

use base64::Engine;
use story_core as s;
use tauri::State;

use super::phase1_commands::{decimal, error, normalize_optional_id, ready, required, track};
use super::*;
use crate::{media, story_store::StoryStore};

/// Keeps a paid call going when the page that asked for it goes away.
pub(super) async fn run<T, F>(state: &AppState, work: impl FnOnce(StoryStore) -> F) -> Result<T, IpcErrorV1>
where
    T: Send + 'static,
    F: Future<Output = s::Result<T>> + Send + 'static,
{
    let store = ready(state)?.operation().await;
    tokio::spawn(work(store))
        .await
        .map_err(|_| error("STORY_STORE_UNAVAILABLE"))?
        .map_err(|err| track(state, err))
}

#[tauri::command]
#[specta::specta]
pub async fn translate_v1(state: State<'_, AppState>, input: TranslateInputV1) -> Result<Vec<String>, IpcErrorV1> {
    run(&state, |store| async move { media::translate(&store, input).await }).await
}

#[tauri::command]
#[specta::specta]
pub async fn speech_v1(state: State<'_, AppState>, input: SpeechInputV1) -> Result<SpeechResultV1, IpcErrorV1> {
    let (bytes, mime) = run(&state, |store| async move { media::speak(&store, input).await }).await?;
    Ok(SpeechResultV1 {
        mime_type: mime.into(),
        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn image_generate_v1(state: State<'_, AppState>, input: ImageGenerateInputV1) -> Result<ImageGenerateResultV1, IpcErrorV1> {
    let input = ImageGenerateInputV1 {
        story_id: normalize_optional_id(input.story_id),
        after_seq: normalize_optional_id(input.after_seq),
        ..input
    };
    run(&state, |store| async move { media::draw(&store, input).await }).await
}

/// Writes a summary of one chapter. `chapter_seq` 0 is what came before the first chapter.
#[tauri::command]
#[specta::specta]
pub async fn chapter_summarize_v1(
    state: State<'_, AppState>,
    story_id: String,
    chapter_seq: String,
    profile_id: String,
    model_override: Option<String>,
) -> Result<String, IpcErrorV1> {
    let (story, seq, profile) = (required(story_id)?, decimal(chapter_seq)?, required(profile_id)?);
    let model = normalize_optional_id(model_override);
    run(&state, move |store| async move {
        media::summarize_chapter(&store, story, seq, profile, model).await
    })
    .await
}

/// Words written for a slash command. They do not go into the story by themselves.
#[tauri::command]
#[specta::specta]
pub async fn aside_generate_v1(state: State<'_, AppState>, input: AsideInputV1) -> Result<String, IpcErrorV1> {
    let input = AsideInputV1 {
        story_id: required(input.story_id)?,
        channel: required(input.channel)?,
        request: required(input.request)?,
        profile_id: required(input.profile_id)?,
        model_override: normalize_optional_id(input.model_override),
        request_id: normalize_optional_id(input.request_id),
        ..input
    };
    run(&state, |store| async move { media::aside(&store, input).await }).await
}

/// Writes a week for someone who has none yet, and returns how many routines were added.
#[tauri::command]
#[specta::specta]
pub async fn routine_generate_v1(
    state: State<'_, AppState>,
    story_id: String,
    person_id: String,
    profile_id: String,
    model_override: Option<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<u32, IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let (story, person, profile) = (required(story_id)?, required(person_id)?, required(profile_id)?);
    let model = normalize_optional_id(model_override);
    run(&state, |store| async move {
        let fence = store.db.execute_read(move |tx| fence.pinned(tx)).await?;
        media::write_routine(&store, story, person, profile, model, fence).await
    })
    .await
}

/// Writes an image prompt for the scene that ends at `seq`.
#[tauri::command]
#[specta::specta]
pub async fn image_prompt_v1(
    state: State<'_, AppState>,
    story_id: String,
    seq: String,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<String, IpcErrorV1> {
    let (story, seq) = (required(story_id)?, decimal(seq)?);
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    run(&state, |store| async move { media::describe_scene(&store, story, seq, fence).await }).await
}
