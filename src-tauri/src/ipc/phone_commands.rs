//! The phone as a whole: whose it is, profiles, and rooms that are emptied or saved.

use story_core as s;
use tauri::State;

use super::{
    extras_contract::TavernExportResultV1,
    media_commands::run,
    phase1_commands::{error, ids, normalize_optional_id, ready, required, track},
    phone_contract::*,
    stage12_commands::sanitize_stem,
};
use crate::{ipc::contract::IpcErrorV1, phone, AppState};

#[tauri::command]
#[specta::specta]
pub async fn phone_owners_v1(state: State<'_, AppState>) -> Result<Vec<PhoneOwnerV1>, IpcErrorV1> {
    let owners = ready(&state)?.db.execute_read(s::phone_owners).await.map_err(|e| track(&state, e))?;
    let shown = owners.into_iter().map(|o| PhoneOwnerV1 {
        persona_id: o.persona_id,
        story_id: o.story_id,
        contacts: o.contacts,
        rooms: o.rooms,
        messages: o.messages,
        picture_bytes: o.picture_bytes.to_string(),
    });
    Ok(shown.collect())
}

/// One call for each press. The words are returned and not saved.
#[tauri::command]
#[specta::specta]
pub async fn phone_profile_generate_v1(
    state: State<'_, AppState>,
    story_id: String,
    person_id: String,
    profile_id: String,
    model_override: Option<String>,
) -> Result<PhoneProfileWordsV1, IpcErrorV1> {
    let (story, person, profile) = (required(story_id)?, required(person_id)?, required(profile_id)?);
    let model = normalize_optional_id(model_override);
    run(&state, |store| async move { phone::write_profile(&store, story, person, profile, model).await }).await
}

/// One call for each press. Writes new posts, comments, and likes from contacts to the feed.
#[tauri::command]
#[specta::specta]
pub async fn phone_feed_refresh_v1(
    state: State<'_, AppState>,
    story_id: String,
    profile_id: String,
    model_override: Option<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<PhoneFeedRefreshV1, IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let (story, profile) = (required(story_id)?, required(profile_id)?);
    let model = normalize_optional_id(model_override);
    run(&state, |store| async move {
        let fence = store.db.execute_read(move |tx| fence.pinned(tx)).await?;
        phone::refresh_feed(&store, story, profile, model, fence).await
    })
    .await
}

/// Empties rooms all at once or not at all. Returns how many entries went.
#[tauri::command]
#[specta::specta]
pub async fn thread_clear_v1(
    state: State<'_, AppState>,
    story_id: String,
    channels: Vec<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<u32, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let (story, channels) = (required(story_id)?, ids(channels)?);
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            for channel in &channels {
                s::room_audience(tx, &story, channel)?;
            }
            s::clear_rooms(tx, hook.as_ref(), &story, &channels)
        })
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn thread_export_v1(
    state: State<'_, AppState>,
    story_id: String,
    channel: String,
    format: ThreadExportFormatV1,
) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let (story, channel) = (required(story_id)?, required(channel)?);
    let (title, text) = store
        .db
        .execute_read(move |tx| phone::export_room(tx, &story, &channel, format))
        .await
        .map_err(|e| track(&state, e))?;
    let (ending, mime_type) = match format {
        ThreadExportFormatV1::Txt => ("txt", "text/plain"),
        ThreadExportFormatV1::Md => ("md", "text/markdown"),
        ThreadExportFormatV1::Jsonl => ("jsonl", "application/x-ndjson"),
    };
    Ok(TavernExportResultV1 {
        file_name: format!("{}.{ending}", sanitize_stem(&title, "chat")),
        mime_type: mime_type.into(),
        size_bytes: u32::try_from(text.len()).map_err(|_| error("TAVERN_EXPORT_TOO_LARGE"))?,
        payload_base64: tavern::encode_base64(text.as_bytes()),
    })
}

/// Lets the people of a story write first now, if it allows that. Weeks they do not have yet are written before.
#[tauri::command]
#[specta::specta]
pub async fn outreach_look_v1(
    state: State<'_, AppState>,
    story_id: String,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<(), IpcErrorV1> {
    let (story, mgr) = (required(story_id)?, super::require_engine(&state)?);
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let store = ready(&state)?.clone();
    tokio::spawn(async move { crate::outreach::ask(&store, &mgr, story, fence).await })
        .await
        .map_err(|_| error("STORY_STORE_UNAVAILABLE"))?
        .map_err(|e| track(&state, e))
}
