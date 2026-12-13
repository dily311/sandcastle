use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use story::{BudgetLimits, Event, LibraryItem, Person, PluginSetting, ProviderProfile, Store, TaskState};
use tauri::{Manager, State};
use tauri_specta::Event as TauriEvent;

use crate::{
    error::{AppError, AppErrorResponse},
    service::{
        generate::{self, GenerateContext, GenerateRequest},
        import::{self, Imported},
        prompts::PromptRegistry,
        secret_store::{api_key_name, SecretStore},
    },
    task::TaskManager,
};

type Result<T> = std::result::Result<T, AppErrorResponse>;

pub struct AppState {
    pub db: Arc<Mutex<Store>>,
    pub avatars_dir: PathBuf,
    pub images_dir: PathBuf,
    pub tasks: TaskManager,
    pub app: tauri::AppHandle,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskStarted {
    pub request_id: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "generate://done")]
#[serde(rename_all = "camelCase")]
pub struct GenerateDone {
    pub request_id: String,
    pub state: String,
    pub seq: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "generate://delta")]
#[serde(rename_all = "camelCase")]
pub struct GenerateDelta {
    pub request_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneEvent {
    pub story: String,
    pub seq: String,
    pub at: String,
    pub real_at: String,
    pub channel: String,
    pub kind: String,
    pub actor: Option<String>,
    pub place: Option<String>,
    pub body: String,
    #[specta(type = specta_typescript::Unknown)]
    pub meta: serde_json::Value,
    pub deleted: bool,
    pub candidate_count: u32,
    pub chosen_index: u32,
}

impl From<Event> for SceneEvent {
    fn from(e: Event) -> Self {
        let candidate_count = e.meta["candidates"]
            .as_array()
            .map_or(1, |values| u32::try_from(values.len()).unwrap_or(u32::MAX));
        let chosen_index = e.meta["chosen"].as_u64().and_then(|value| u32::try_from(value).ok()).unwrap_or(0);
        Self {
            story: e.story,
            seq: e.seq.to_string(),
            at: e.at,
            real_at: e.real_at,
            channel: e.channel,
            kind: e.kind,
            actor: e.actor,
            place: e.place,
            body: e.body,
            meta: e.meta,
            deleted: e.deleted,
            candidate_count,
            chosen_index,
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn list_stories(state: State<'_, AppState>) -> Result<Vec<story::StoryInfo>> {
    state.db.lock().map_err(internal)?.list_stories().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn create_story(
    state: State<'_, AppState>,
    title: String,
    persona: String,
    people: Vec<String>,
    preset: Option<String>,
    profile: Option<String>,
) -> Result<story::StoryInfo> {
    if title.trim().is_empty() {
        return Err(AppError::validation("Story title cannot be empty", None).to_response());
    }
    let mut db = state.db.lock().map_err(internal)?;
    if !db.list_people().map_err(internal)?.iter().any(|p| p.id == persona && p.kind == "persona") {
        return Err(AppError::validation("Unknown persona", None).to_response());
    }
    let people_index = db.list_people().map_err(internal)?;
    if people.iter().any(|id| !people_index.iter().any(|p| p.id == *id && p.kind != "persona")) {
        return Err(AppError::validation("Unknown story participant", None).to_response());
    }
    if let Some(id) = preset.as_deref() {
        if !db.list_library(Some("preset")).map_err(internal)?.iter().any(|item| item.id == id) {
            return Err(AppError::validation("Unknown preset", None).to_response());
        }
    }
    if let Some(id) = profile.as_deref() {
        if db.profile(id).map_err(internal)?.is_none() {
            return Err(AppError::validation("Unknown provider profile", None).to_response());
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    db.create_scene_story(
        &story::StoryInfo {
            id: id.clone(),
            title,
            persona: Some(persona),
            people,
            preset,
            profile,
        },
        &chrono::Utc::now().to_rfc3339(),
    )
    .map_err(internal)?;
    db.story_info(&id)
        .map_err(internal)?
        .ok_or_else(|| AppError::internal("Created story missing").to_response())
}

#[tauri::command]
#[specta::specta]
pub fn list_scene(state: State<'_, AppState>, story: String) -> Result<Vec<SceneEvent>> {
    let db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    db.story_events(&story, info.persona.as_deref().unwrap_or(""))
        .map(|events| events.into_iter().map(SceneEvent::from).collect())
        .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn add_image(
    state: State<'_, AppState>,
    story: String,
    after_seq: Option<String>,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<crate::service::images::AddedImage> {
    let after_seq = after_seq
        .map(|seq| {
            seq.parse::<i64>()
                .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())
        })
        .transpose()?;
    let mut db = state.db.lock().map_err(internal)?;
    crate::service::images::append(
        &mut db,
        &state.images_dir,
        &story,
        after_seq,
        &file_name,
        &bytes,
        &chrono::Utc::now().to_rfc3339(),
    )
    .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn image_path(state: State<'_, AppState>, story: String, seq: String) -> Result<String> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    let db = state.db.lock().map_err(internal)?;
    let event = db
        .line(&story)
        .map_err(internal)?
        .into_iter()
        .find(|event| event.seq == seq && event.kind == "image")
        .ok_or_else(|| AppError::validation("Unknown image event", None).to_response())?;
    crate::service::images::path_for(&state.images_dir, &story, event.meta["path"].as_str().unwrap_or(""))
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::validation("Invalid image path", None).to_response())
}

#[tauri::command]
#[specta::specta]
pub fn add_bookmark(state: State<'_, AppState>, story: String, seq: String, note: Option<String>) -> Result<()> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    state.db.lock().map_err(internal)?.add_bookmark(&story, seq, note.as_deref()).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn remove_bookmark(state: State<'_, AppState>, story: String, seq: String) -> Result<()> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    state.db.lock().map_err(internal)?.remove_bookmark(&story, seq).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_bookmarks(state: State<'_, AppState>, story: String) -> Result<Vec<story::Bookmark>> {
    state.db.lock().map_err(internal)?.list_bookmarks(&story).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_diaries(state: State<'_, AppState>, story: String, person: String) -> Result<Vec<story::Diary>> {
    state.db.lock().map_err(internal)?.list_diaries(&story, &person).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_open_items(state: State<'_, AppState>, story: String, persona: String) -> Result<Vec<story::OpenItem>> {
    state.db.lock().map_err(internal)?.open_items(&story, &[&persona]).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_memory_profile(state: State<'_, AppState>, profile: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    if db.profile(&profile).map_err(internal)?.is_none() {
        return Err(AppError::validation("Unknown provider profile", None).to_response());
    }
    db.set_plugin_setting("memory", "profile", &profile).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub async fn write_diary_now(state: State<'_, AppState>, story: String, person: String, day: String, request_id: String) -> Result<story::Diary> {
    if request_id.trim().is_empty() {
        return Err(AppError::validation("Request ID cannot be empty", None).to_response());
    }
    let (source_key, events, api_profile, provider_id) = {
        let db = state.db.lock().map_err(internal)?;
        let (source_key, events) = db.diary_source(&story, &person, &day).map_err(internal)?;
        if let Some(diary) = db.cached_diary(&story, &person, &day, &source_key).map_err(internal)? {
            return Ok(diary);
        }
        let profiles = db.list_profiles().map_err(internal)?;
        let selected = db.plugin_setting("memory", "profile").map_err(internal)?;
        let profile = selected
            .as_deref()
            .and_then(|id| profiles.iter().find(|p| p.id == id))
            .or_else(|| profiles.iter().find(|p| p.is_default))
            .ok_or_else(|| AppError::validation("No memory provider profile selected", None).to_response())?;
        let api_profile = crate::models::ai_service::ApiProfiles {
            id: profile.id.clone(),
            name: profile.name.clone(),
            provider: profile.provider.clone(),
            format_type: profile.provider.clone(),
            base_url: profile.base_url.clone().unwrap_or_default(),
            model: profile.model.clone(),
            custom_models: vec![],
            verified: true,
            created_at: 0,
            updated_at: 0,
        };
        (source_key, events, api_profile, profile.id.clone())
    };
    let provider = crate::adapter::provider_for(&api_profile.format_type).map_err(internal)?;
    let http = reqwest::Client::new();
    let credential = SecretStore::get(&api_key_name(&provider_id)).unwrap_or_default();
    let content = events
        .iter()
        .map(|event| format!("[event seq: {}] {}", event.seq, event.body))
        .collect::<Vec<_>>()
        .join("\n");
    let registry = PromptRegistry::default();
    let instruction = registry.get("memory.diary").unwrap_or("Write a concise English diary entry.");
    let prompt = crate::models::ai_service::PromptMessage {
        chat_options: Default::default(),
        messages: vec![
            crate::models::ai_service::PromptMessageItem {
                role: crate::models::ai_service::PromptRole::System,
                content: instruction.into(),
                token: 0,
                images: vec![],
            },
            crate::models::ai_service::PromptMessageItem {
                role: crate::models::ai_service::PromptRole::User,
                content: format!("Person: {person}\nStory day: {day}\n\n{content}"),
                token: 0,
                images: vec![],
            },
        ],
    };
    let call = crate::adapter::ProviderCall {
        http: &http,
        profile: &api_profile,
        credential: &credential,
    };
    let handle = state
        .tasks
        .start(
            crate::task::Request {
                id: &request_id,
                story: &story,
                kind: "memory.diary",
            },
            provider,
            &call,
            &prompt,
            |_| {},
        )
        .map_err(internal)?;
    let task = handle.wait().await.map_err(internal)?;
    if task.state != TaskState::Completed {
        return Err(AppError::internal("Diary generation did not complete").to_response());
    }
    let mut db = state.db.lock().map_err(internal)?;
    db.save_diary(&story, &person, &day, &source_key, &task.draft).map_err(internal)?;
    Ok(story::Diary {
        story,
        person,
        day,
        text: task.draft,
        source_key,
    })
}

#[tauri::command]
#[specta::specta]
pub fn preview_prompt(state: State<'_, AppState>, story: String) -> Result<String> {
    let db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    let persona = info.persona.unwrap_or_default();
    let request = GenerateRequest {
        request_id: String::new(),
        story,
        channel: "scene".into(),
        speakers: info.people,
        viewer_persona: persona,
        target_seq: None,
        continue_last: false,
    };
    let prompt = generate::assemble_request(&db, &request).map_err(internal)?;
    serde_json::to_string(&prompt).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn send(state: State<'_, AppState>, story: String, text: String, request_id: String) -> Result<TaskStarted> {
    if text.trim().is_empty() || request_id.trim().is_empty() {
        return Err(AppError::validation("Message and request ID cannot be empty", None).to_response());
    }
    if state.tasks.get(&request_id).map_err(internal)?.is_some() {
        return Ok(TaskStarted { request_id });
    }
    let (request, profile) = {
        let mut db = state.db.lock().map_err(internal)?;
        let info = db
            .story_info(&story)
            .map_err(internal)?
            .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
        let persona = info
            .persona
            .clone()
            .ok_or_else(|| AppError::validation("Story has no persona", None).to_response())?;
        db.append_user_message(&story, &persona, &info.people, &text, &chrono::Utc::now().to_rfc3339())
            .map_err(internal)?;
        let profiles = db.list_profiles().map_err(internal)?;
        let profile = info
            .profile
            .as_deref()
            .and_then(|id| profiles.iter().find(|p| p.id == id))
            .or_else(|| profiles.iter().find(|p| p.is_default))
            .cloned()
            .ok_or_else(|| AppError::validation("No provider profile selected", None).to_response())?;
        (
            GenerateRequest {
                request_id: request_id.clone(),
                story: story.clone(),
                channel: "scene".into(),
                speakers: info.people,
                viewer_persona: persona,
                target_seq: None,
                continue_last: false,
            },
            profile,
        )
    };
    start_generation(state.inner(), request, profile)
}

fn start_generation(state: &AppState, request: GenerateRequest, profile: ProviderProfile) -> Result<TaskStarted> {
    let request_id = request.request_id.clone();
    let api_profile = crate::models::ai_service::ApiProfiles {
        id: profile.id.clone(),
        name: profile.name.clone(),
        provider: profile.provider.clone(),
        format_type: profile.provider.clone(),
        base_url: profile.base_url.unwrap_or_default(),
        model: profile.model.clone(),
        custom_models: vec![],
        verified: true,
        created_at: 0,
        updated_at: 0,
    };
    let credential = crate::service::secret_store::SecretStore::get(&crate::service::secret_store::api_key_name(&profile.id)).unwrap_or_default();
    let http = reqwest::Client::new();
    let provider = crate::adapter::provider_for(&api_profile.format_type).map_err(internal)?;
    let app_delta = state.app.clone();
    let req_id = request_id.clone();
    let mut streamed = String::new();
    let mut emitted = 0usize;
    let (handle, _prompt) = generate::generate(
        GenerateContext {
            db: state.db.clone(),
            tasks: &state.tasks,
            provider,
            http: &http,
            profile: &api_profile,
            credential: &credential,
            on_delta: Box::new(move |delta| {
                streamed.push_str(delta);
                let visible = crate::service::tags::strip_for_stream(&streamed);
                if visible.len() > emitted {
                    let safe_delta = visible[emitted..].to_owned();
                    emitted = visible.len();
                    let _ = GenerateDelta {
                        request_id: req_id.clone(),
                        delta: safe_delta,
                    }
                    .emit(&app_delta);
                }
            }),
        },
        &request,
    )
    .map_err(internal)?;
    let db = state.db.clone();
    let app = state.app.clone();
    let completion_request = request.clone();
    let req_id = request_id.clone();
    tauri::async_runtime::spawn(async move {
        let mut seq = None;
        let mut state_name = "unknown".to_owned();
        if let Ok(task) = handle.wait().await {
            state_name = match task.state {
                TaskState::Completed => "completed",
                TaskState::Failed => "failed",
                TaskState::Cancelled => "cancelled",
                TaskState::Denied => "denied",
                TaskState::Running => "running",
                TaskState::Unknown => "unknown",
            }
            .to_owned();
            if let Ok(mut store) = db.lock() {
                if let Ok(s) = generate::save_completion(&mut store, &completion_request, &task, &chrono::Utc::now().to_rfc3339()) {
                    seq = s.map(|value| value.to_string());
                }
            }
        }
        let _ = GenerateDone {
            request_id: req_id,
            state: state_name,
            seq,
        }
        .emit(&app);
    });
    Ok(TaskStarted { request_id })
}

#[tauri::command]
#[specta::specta]
pub fn regenerate(state: State<'_, AppState>, story: String, seq: String, request_id: String) -> Result<TaskStarted> {
    generate_variant(state.inner(), story, seq, request_id, false)
}

#[tauri::command]
#[specta::specta]
pub fn continue_last(state: State<'_, AppState>, story: String, seq: String, request_id: String) -> Result<TaskStarted> {
    generate_variant(state.inner(), story, seq, request_id, true)
}

fn generate_variant(state: &AppState, story: String, seq: String, request_id: String, continuing: bool) -> Result<TaskStarted> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    if request_id.trim().is_empty() {
        return Err(AppError::validation("Request ID cannot be empty", None).to_response());
    }
    if state.tasks.get(&request_id).map_err(internal)?.is_some() {
        return Ok(TaskStarted { request_id });
    }
    let (request, profile) = {
        let db = state.db.lock().map_err(internal)?;
        let info = db
            .story_info(&story)
            .map_err(internal)?
            .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
        let persona = info
            .persona
            .clone()
            .ok_or_else(|| AppError::validation("Story has no persona", None).to_response())?;
        let event = generate::latest_ai_event(&db, &story, &persona, seq)
            .map_err(|_| AppError::validation("Only the latest AI message can be regenerated or continued", None).to_response())?;
        let profiles = db.list_profiles().map_err(internal)?;
        let profile = info
            .profile
            .as_deref()
            .and_then(|id| profiles.iter().find(|p| p.id == id))
            .or_else(|| profiles.iter().find(|p| p.is_default))
            .cloned()
            .ok_or_else(|| AppError::validation("No provider profile selected", None).to_response())?;
        (
            GenerateRequest {
                request_id: request_id.clone(),
                story: story.clone(),
                channel: event.channel.clone(),
                speakers: info.people,
                viewer_persona: persona,
                target_seq: Some(seq),
                continue_last: continuing,
            },
            profile,
        )
    };
    start_generation(state, request, profile)
}

#[tauri::command]
#[specta::specta]
pub fn choose_candidate(state: State<'_, AppState>, story: String, seq: String, index: u32) -> Result<()> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    state
        .db
        .lock()
        .map_err(internal)?
        .choose_candidate(&story, seq, index as usize)
        .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn fork_at(state: State<'_, AppState>, story: String, seq: String) -> Result<String> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    state.db.lock().map_err(internal)?.fork(&story, seq).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_branches(state: State<'_, AppState>, story: String) -> Result<story::Branch> {
    state.db.lock().map_err(internal)?.list_branches(&story).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn cancel(state: State<'_, AppState>, request_id: String) -> bool {
    state.tasks.cancel(&request_id)
}

fn internal(error: impl std::fmt::Display) -> AppErrorResponse {
    AppError::internal(error.to_string()).to_response()
}

#[tauri::command]
#[specta::specta]
pub fn list_profiles(state: State<'_, AppState>) -> Result<Vec<ProviderProfile>> {
    state.db.lock().map_err(internal)?.list_profiles().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn save_profile(state: State<'_, AppState>, profile: ProviderProfile, api_key: Option<String>) -> Result<()> {
    if profile.id.trim().is_empty() || profile.name.trim().is_empty() || profile.provider.trim().is_empty() || profile.model.trim().is_empty() {
        return Err(AppError::validation("Profile fields cannot be empty", None).to_response());
    }
    if let Some(key) = api_key {
        if key.is_empty() {
            let _ = SecretStore::delete(&api_key_name(&profile.id));
        } else {
            SecretStore::set(&api_key_name(&profile.id), &key).map_err(|e| internal(format!("Could not store API key: {e}")))?;
        }
    }
    state.db.lock().map_err(internal)?.save_profile(&profile).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn delete_profile(state: State<'_, AppState>, id: String) -> Result<()> {
    state.db.lock().map_err(internal)?.delete_profile(&id).map_err(internal)?;
    let _ = SecretStore::delete(&api_key_name(&id));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn get_budget_limits(state: State<'_, AppState>) -> Result<BudgetLimits> {
    state.db.lock().map_err(internal)?.budget_limits().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_budget_limits(state: State<'_, AppState>, limits: BudgetLimits) -> Result<()> {
    state.db.lock().map_err(internal)?.set_budget_limits(limits).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_plugins(state: State<'_, AppState>) -> Result<Vec<PluginSetting>> {
    state.db.lock().map_err(internal)?.plugins().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_plugin_enabled(state: State<'_, AppState>, id: String, enabled: bool) -> Result<()> {
    if !["phone", "memory", "schedule"].contains(&id.as_str()) {
        return Err(AppError::validation("Unknown plugin", None).to_response());
    }
    state.db.lock().map_err(internal)?.set_plugin_enabled(&id, enabled).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn import_file(state: State<'_, AppState>, file_name: String, bytes: Vec<u8>) -> Result<Imported> {
    let mut db = state.db.lock().map_err(internal)?;
    import::import_file(&mut db, &state.avatars_dir, &file_name, &bytes).map_err(|e| AppError::validation(e.to_string(), None).to_response())
}

#[tauri::command]
#[specta::specta]
pub fn list_people(state: State<'_, AppState>) -> Result<Vec<Person>> {
    state.db.lock().map_err(internal)?.list_people().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_library(state: State<'_, AppState>, kind: Option<String>) -> Result<Vec<LibraryItem>> {
    state.db.lock().map_err(internal)?.list_library(kind.as_deref()).map_err(internal)
}

pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .events(tauri_specta::collect_events![GenerateDelta, GenerateDone])
        .commands(tauri_specta::collect_commands![
            list_profiles,
            list_stories,
            create_story,
            list_scene,
            add_image,
            image_path,
            add_bookmark,
            remove_bookmark,
            list_bookmarks,
            list_diaries,
            list_open_items,
            set_memory_profile,
            write_diary_now,
            send,
            preview_prompt,
            cancel,
            save_profile,
            delete_profile,
            get_budget_limits,
            set_budget_limits,
            list_plugins,
            set_plugin_enabled,
            regenerate,
            continue_last,
            choose_candidate,
            fork_at,
            list_branches,
            import_file,
            list_people,
            list_library,
        ])
}

pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>, path: &str) -> std::result::Result<(), String> {
    builder
        .export(
            specta_typescript::Typescript::default().header("// Generated from Rust Tauri commands. Do not edit.\n/* eslint-disable */"),
            path,
        )
        .map_err(|e| e.to_string())
}

pub fn setup(app: &mut tauri::App) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let app_data = app.path().app_data_dir()?;
    std::fs::create_dir_all(&app_data)?;
    let avatars_dir = app_data.join("avatars");
    std::fs::create_dir_all(&avatars_dir)?;
    let images_dir = app_data.join("images");
    std::fs::create_dir_all(&images_dir)?;
    let db = Arc::new(Mutex::new(Store::open(app_data.join("sandcastle.db"))?));
    let tasks = TaskManager::new(db.clone())?;
    app.manage(AppState {
        db,
        avatars_dir,
        images_dir,
        tasks,
        app: app.handle().clone(),
    });
    Ok(())
}
