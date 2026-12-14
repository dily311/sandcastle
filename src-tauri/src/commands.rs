use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc, Mutex},
};

use story::{BudgetLimits, Event, LibraryItem, Person, PluginSetting, ProviderProfile, Store, TaskState};
use tauri::{Manager, State};
use tauri_specta::Event as TauriEvent;

use crate::{
    error::{AppError, AppErrorResponse},
    service::{
        generate::{self, GenerateContext, GenerateRequest, Variant},
        import::{self, Imported},
        prompts::PromptRegistry,
        regex_scripts::{self, RegexPlacement, RegexScope, RegexScript, RegexScriptInput},
        secret_store::{api_key_name, SecretStore},
    },
    task::TaskManager,
};

type Result<T> = std::result::Result<T, AppErrorResponse>;

pub struct AppState {
    pub db: Arc<Mutex<Store>>,
    pub app_data: PathBuf,
    pub images_dir: PathBuf,
    pub tasks: TaskManager,
    pub app: tauri::AppHandle,
    pub zip_jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HeldDraft {
    pub id: String,
    pub story: String,
    pub draft: String,
    pub held_reason: String,
    pub created_at: f64,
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
pub struct MemoryBackfillRow {
    pub id: String,
    pub kind: String,
    pub person: String,
    pub period: String,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Clone)]
struct MemoryBackfillCandidate {
    row: MemoryBackfillRow,
    source_key: String,
    prompt_text: String,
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
    pub hidden: bool,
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
            hidden: e.meta["hidden"] == true,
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

pub(crate) fn create_story_for_store(
    db: &mut Store,
    title: String,
    persona: String,
    people: Vec<String>,
    preset: Option<String>,
    profile: Option<String>,
) -> Result<story::StoryInfo> {
    if title.trim().is_empty() {
        return Err(AppError::validation("Story title cannot be empty", None).to_response());
    }
    let people_index = db.list_people().map_err(internal)?;
    let use_default = persona.trim().is_empty();
    let persona = if use_default {
        db.default_persona().map_err(internal)?.unwrap_or_default()
    } else {
        persona
    };
    let preset = preset.filter(|s| !s.trim().is_empty());
    let profile = profile.filter(|s| !s.trim().is_empty());
    if !people_index.iter().any(|p| p.id == persona && p.kind == "persona") {
        return Err(AppError::validation("Unknown persona", None).to_response());
    }
    if people.is_empty()
        || people
            .iter()
            .enumerate()
            .any(|(i, id)| people[..i].contains(id) || !people_index.iter().any(|p| p.id == *id && p.kind == "character"))
    {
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
    let mut cast: Vec<_> = people_index
        .iter()
        .filter(|p| p.kind == "cast" && people.iter().any(|host| p.meta["host"] == *host))
        .collect();
    cast.sort_by_key(|p| p.meta["sortOrder"].as_i64().unwrap_or_default());
    let mut people = people;
    people.extend(cast.iter().map(|p| p.id.clone()));
    let at = chrono::Utc::now().to_rfc3339();
    db.create_scene_story(
        &story::StoryInfo {
            pinned: false,
            id: id.clone(),
            title,
            persona: (!use_default).then_some(persona),
            people,
            preset,
            profile,
        },
        &at,
    )
    .map_err(internal)?;
    db.story_info(&id)
        .map_err(internal)?
        .ok_or_else(|| AppError::internal("Created story missing").to_response())
}

#[tauri::command]
#[specta::specta]
pub fn create_story(
    state: State<'_, AppState>,
    title: String,
    persona: Option<String>,
    people: Vec<String>,
    preset: Option<String>,
    profile: Option<String>,
) -> Result<story::StoryInfo> {
    let mut db = state.db.lock().map_err(internal)?;
    create_story_for_store(&mut db, title, persona.unwrap_or_default(), people, preset, profile)
}

#[tauri::command]
#[specta::specta]
pub fn get_presence(state: State<'_, AppState>, story: String) -> Result<Vec<String>> {
    state.db.lock().map_err(internal)?.get_presence(&story).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_presence(state: State<'_, AppState>, story: String, people: Vec<String>) -> Result<()> {
    state
        .db
        .lock()
        .map_err(internal)?
        .set_presence(&story, &people, &chrono::Utc::now().to_rfc3339())
        .map_err(|e| match e {
            story::Error::InvalidPresence => AppError::validation(e.to_string(), None).to_response(),
            other => internal(other),
        })
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScenePage {
    pub events: Vec<SceneEvent>,
    pub next_before: Option<String>,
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
pub fn load_story_page(state: State<'_, AppState>, story: String, channel: Option<String>, before: Option<String>, limit: Option<u32>) -> Result<ScenePage> {
    let before = before.map(|s| event_seq(&s)).transpose()?;
    let limit = limit.unwrap_or(50).clamp(1, 500) as usize;
    let db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    let page = db
        .story_page(&story, info.persona.as_deref().unwrap_or(""), channel.as_deref(), before, limit)
        .map_err(internal)?;
    Ok(ScenePage {
        events: page.events.into_iter().map(SceneEvent::from).collect(),
        next_before: page.next_before.map(|s| s.to_string()),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn add_image(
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
    let db = state.db.clone();
    let images_dir = state.images_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = db.lock().map_err(internal)?;
        crate::service::images::append(&mut guard, &images_dir, &story, after_seq, &file_name, &bytes, &chrono::Utc::now().to_rfc3339()).map_err(internal)
    })
    .await
    .map_err(internal)?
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
    crate::service::images::path_for(&state.images_dir, &event.story, event.meta["path"].as_str().unwrap_or(""))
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
pub fn memory_backfill_estimate(state: State<'_, AppState>, story: String) -> Result<Vec<MemoryBackfillRow>> {
    let db = state.db.lock().map_err(internal)?;
    let profile = memory_profile(&db).map_err(internal)?;
    let candidates = memory_backfill_candidates(&db, &story).map_err(internal)?;
    Ok(candidates
        .into_iter()
        .map(|candidate| {
            let estimated_cost_usd = profile.as_ref().and_then(|profile| {
                crate::service::prices::lookup(&db, &profile.provider, &profile.model)
                    .ok()
                    .flatten()
                    .map(|price| price.cost((candidate.prompt_text.chars().count() + 100) as u64, 1024))
            });
            MemoryBackfillRow {
                estimated_cost_usd,
                ..candidate.row
            }
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn memory_backfill(state: State<'_, AppState>, story: String, selection: Vec<String>, request_id_prefix: String) -> Result<Vec<String>> {
    if request_id_prefix.trim().is_empty() {
        return Err(AppError::validation("Request ID prefix cannot be empty", None).to_response());
    }
    let (candidates, profile, prompts, db, tasks) = {
        let db = state.db.clone();
        let store = db.lock().map_err(internal)?;
        let candidates = memory_backfill_candidates(&store, &story)
            .map_err(internal)?
            .into_iter()
            .filter(|candidate| selection.contains(&candidate.row.id))
            .collect::<Vec<_>>();
        let profile = memory_profile(&store)
            .map_err(internal)?
            .ok_or_else(|| AppError::validation("No memory provider profile selected", None).to_response())?;
        let prompts = PromptRegistry::from_store(&store).map_err(internal)?;
        drop(store);
        (candidates, profile, prompts, db, state.tasks.clone())
    };
    let api_profile = api_profile(&profile)?;
    let provider = crate::adapter::provider_for(&api_profile.format_type).map_err(internal)?;
    let instruction_keys = [
        ("diary", "memory.diary"),
        ("bundle", "memory.diary_bundle"),
        ("chapter_summary", "memory.chapter"),
    ];
    let http = reqwest::Client::new();
    let credential = SecretStore::get(&api_key_name(&profile.id)).unwrap_or_default();
    let call = crate::adapter::ProviderCall {
        http: &http,
        profile: &api_profile,
        credential: &credential,
    };
    let mut completed = Vec::new();
    for (index, candidate) in candidates.into_iter().enumerate() {
        let prompt_key = instruction_keys
            .iter()
            .find(|(kind, _)| *kind == candidate.row.kind)
            .map(|(_, key)| *key)
            .unwrap_or("memory.diary");
        let Some(instruction) = prompts.get(prompt_key) else { continue };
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
                    content: format!(
                        "Person: {}\nPeriod: {}\n\n{}",
                        candidate.row.person, candidate.row.period, candidate.prompt_text
                    ),
                    token: 0,
                    images: vec![],
                },
            ],
        };
        let request_id = format!("{request_id_prefix}:{}:{index}", candidate.row.id.replace('|', ":"));
        let Ok(handle) = tasks.start(
            crate::task::Request {
                id: &request_id,
                story: &story,
                kind: prompt_key,
                run_by: story::RunBy::User,
            },
            provider,
            &call,
            &prompt,
            |_| {},
        ) else {
            continue;
        };
        if let Ok(task) = handle.wait().await {
            if task.state == TaskState::Completed {
                let saved = {
                    let mut store = db.lock().map_err(internal)?;
                    match candidate.row.kind.as_str() {
                        "diary" => store.save_diary(&story, &candidate.row.person, &candidate.row.period, &candidate.source_key, &task.draft),
                        "bundle" => {
                            let (level, period) = candidate.row.period.split_once(':').unwrap_or(("week", candidate.row.period.as_str()));
                            store.save_diary_bundle(&story, &candidate.row.person, level, period, &candidate.source_key, &task.draft)
                        }
                        "chapter_summary" => store.save_chapter_summary(
                            &story,
                            &candidate.row.person,
                            candidate.row.period.parse().unwrap_or_default(),
                            &candidate.source_key,
                            &task.draft,
                        ),
                        _ => continue,
                    }
                };
                if saved.is_ok() {
                    completed.push(request_id);
                }
            }
        }
    }
    Ok(completed)
}

fn memory_profile(db: &Store) -> story::Result<Option<ProviderProfile>> {
    let profiles = db.list_profiles()?;
    let selected = db.plugin_setting("memory", "profile")?;
    Ok(selected
        .as_deref()
        .and_then(|id| profiles.iter().find(|profile| profile.id == id))
        .or_else(|| profiles.iter().find(|profile| profile.is_default))
        .cloned())
}

fn memory_backfill_candidates(db: &Store, story: &str) -> story::Result<Vec<MemoryBackfillCandidate>> {
    let now = chrono::Utc::now().to_rfc3339();
    let current_day = db.story_clock(story, &now)?.and_then(|at| at.get(..10).map(str::to_owned)).unwrap_or_default();
    let mut candidates = Vec::new();
    for person in db.list_people()? {
        let events = db.view(story, &[&person.id])?;
        let mut days = std::collections::BTreeSet::new();
        for event in events.iter().filter(|event| event.kind == "message") {
            if let Some(day) = event.at.get(..10) {
                if day < current_day.as_str() {
                    days.insert(day.to_owned());
                }
            }
        }
        for day in days {
            let (source_key, events) = db.diary_source(story, &person.id, &day)?;
            if db.cached_diary(story, &person.id, &day, &source_key)?.is_some() || events.is_empty() {
                continue;
            }
            let prompt_text = events
                .iter()
                .map(|event| format!("[event seq: {}] {}", event.seq, event.body))
                .collect::<Vec<_>>()
                .join("\n");
            candidates.push(MemoryBackfillCandidate {
                row: MemoryBackfillRow {
                    id: format!("diary|{}|{day}", person.id),
                    kind: "diary".into(),
                    person: person.id.clone(),
                    period: day,
                    estimated_cost_usd: None,
                },
                source_key,
                prompt_text,
            });
        }
        let boundaries = db.chapters(story, &[&person.id])?;
        for pair in boundaries.windows(2) {
            let Ok(start) = pair[0].seq.parse::<i64>() else { continue };
            let Ok(end) = pair[1].seq.parse::<i64>() else { continue };
            let chapter_events = events
                .iter()
                .filter(|event| event.kind == "message" && event.seq >= start && event.seq < end)
                .collect::<Vec<_>>();
            if chapter_events.is_empty() {
                continue;
            }
            let source_key = serde_json::to_string(
                &chapter_events
                    .iter()
                    .map(|event| (event.story.as_str(), event.seq, &event.body))
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default();
            if db.chapter_summary(story, &person.id, start, &source_key)?.is_some() {
                continue;
            }
            let prompt_text = chapter_events
                .iter()
                .map(|event| format!("[event seq: {}] {}", event.seq, event.body))
                .collect::<Vec<_>>()
                .join("\n");
            candidates.push(MemoryBackfillCandidate {
                row: MemoryBackfillRow {
                    id: format!("chapter_summary|{}|{start}", person.id),
                    kind: "chapter_summary".into(),
                    person: person.id.clone(),
                    period: start.to_string(),
                    estimated_cost_usd: None,
                },
                source_key,
                prompt_text,
            });
        }
        for source in db.diary_bundle_sources(story, &person.id)? {
            if db.diary_bundle(story, &person.id, &source.level, &source.period, &source.source_key)?.is_some() {
                continue;
            }
            candidates.push(MemoryBackfillCandidate {
                row: MemoryBackfillRow {
                    id: format!("bundle|{}|{}:{}", person.id, source.level, source.period),
                    kind: "bundle".into(),
                    person: person.id.clone(),
                    period: format!("{}:{}", source.level, source.period),
                    estimated_cost_usd: None,
                },
                source_key: source.source_key,
                prompt_text: source.prompt_text,
            });
        }
    }
    Ok(candidates)
}

#[tauri::command]
#[specta::specta]
pub fn edit_diary(state: State<'_, AppState>, story: String, person: String, day: String, text: String) -> Result<()> {
    state.db.lock().map_err(internal)?.edit_diary(&story, &person, &day, &text).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn pin_diary(state: State<'_, AppState>, story: String, person: String, day: String, pinned: bool) -> Result<()> {
    state.db.lock().map_err(internal)?.pin_diary(&story, &person, &day, pinned).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn pin_memory_line(state: State<'_, AppState>, story: String, person: String, seq: String, label: String) -> Result<()> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    let mut db = state.db.lock().map_err(internal)?;
    if !db.view(&story, &[&person]).map_err(internal)?.iter().any(|event| event.seq == seq) {
        return Err(AppError::validation("Event is not visible to this person", None).to_response());
    }
    db.add_memory_pin(&story, &person, "event", &seq.to_string(), &label).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn close_open_item(state: State<'_, AppState>, story: String, persona: String, id: String) -> Result<String> {
    let mut db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    if info.persona.as_deref() != Some(&persona) {
        return Err(AppError::validation("Persona does not belong to this story", None).to_response());
    }
    if !db.open_items(&story, &[&persona]).map_err(internal)?.iter().any(|item| item.id == id) {
        return Err(AppError::validation("Unknown open item", None).to_response());
    }
    let seq = db
        .append(
            &story,
            story::NewEvent::new(&chrono::Utc::now().to_rfc3339(), "scene", "close", &id, &[&persona]).actor(&persona),
        )
        .map_err(internal)?;
    Ok(seq.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn add_memory_note(state: State<'_, AppState>, story: String, persona: String, people: Vec<String>, text: String) -> Result<String> {
    let mut db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    if info.persona.as_deref() != Some(&persona) {
        return Err(AppError::validation("Persona does not belong to this story", None).to_response());
    }
    let mut audience: Vec<String> = people.into_iter().filter(|id| info.people.contains(id)).collect();
    audience.push(persona.clone());
    audience.sort();
    audience.dedup();
    let refs = audience.iter().map(String::as_str).collect::<Vec<_>>();
    let seq = db
        .append(
            &story,
            story::NewEvent::new(&chrono::Utc::now().to_rfc3339(), "scene", "note", &text, &refs).actor(&persona),
        )
        .map_err(internal)?;
    Ok(seq.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn used_memory(state: State<'_, AppState>, story: String, seq: String) -> Result<Vec<story::MemoryRow>> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    let db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    let persona = info.persona.ok_or_else(|| AppError::validation("Story has no persona", None).to_response())?;
    let event = db
        .view(&story, &[&persona])
        .map_err(internal)?
        .into_iter()
        .find(|event| event.seq == seq)
        .ok_or_else(|| AppError::validation("Unknown event", None).to_response())?;
    let used: Vec<story::UsedMemory> = serde_json::from_value(event.meta["memory_used"].clone()).unwrap_or_default();
    db.memory_rows(&story, &used).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_open_items(state: State<'_, AppState>, story: String, persona: String) -> Result<Vec<story::OpenItem>> {
    state.db.lock().map_err(internal)?.open_items(&story, &[&persona]).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn chapters(state: State<'_, AppState>, story: String) -> Result<Vec<story::Chapter>> {
    let db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    let persona = info.persona.ok_or_else(|| AppError::validation("Story has no persona", None).to_response())?;
    db.chapters(&story, &[&persona]).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn split_chapter(state: State<'_, AppState>, story: String, seq: String, title: String) -> Result<String> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    let mut db = state.db.lock().map_err(internal)?;
    let viewers = db.event_audience(&story, seq).map_err(internal)?;
    let refs = viewers.iter().map(String::as_str).collect::<Vec<_>>();
    let marker = db
        .split_chapter(&story, seq, &title, &refs, &chrono::Utc::now().to_rfc3339())
        .map_err(internal)?;
    Ok(marker.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn rename_chapter(state: State<'_, AppState>, story: String, seq: String, title: String) -> Result<String> {
    let seq = seq
        .parse::<i64>()
        .map_err(|_| AppError::validation("Invalid event sequence", None).to_response())?;
    let mut db = state.db.lock().map_err(internal)?;
    let viewers = db.event_audience(&story, seq).map_err(internal)?;
    let refs = viewers.iter().map(String::as_str).collect::<Vec<_>>();
    let marker = db
        .rename_chapter(&story, seq, &title, &refs, &chrono::Utc::now().to_rfc3339())
        .map_err(internal)?;
    Ok(marker.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_memory_profile(state: State<'_, AppState>) -> Result<Option<String>> {
    state.db.lock().map_err(internal)?.plugin_setting("memory", "profile").map_err(internal)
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
pub fn list_prompts(state: State<'_, AppState>) -> Result<Vec<crate::service::prompts::PromptInfo>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(PromptRegistry::from_store(&db)
        .map_err(internal)?
        .list()
        .into_iter()
        .map(|(key, value, overridden)| crate::service::prompts::PromptInfo { key, value, overridden })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn set_prompt_override(state: State<'_, AppState>, key: String, value: String) -> Result<()> {
    if !crate::service::prompts::KEYS.iter().any(|(known, _)| *known == key) {
        return Err(AppError::validation("Unknown prompt key", None).to_response());
    }
    state.db.lock().map_err(internal)?.set_prompt_override(&key, &value).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn reset_prompt_override(state: State<'_, AppState>, key: String) -> Result<()> {
    if !crate::service::prompts::KEYS.iter().any(|(known, _)| *known == key) {
        return Err(AppError::validation("Unknown prompt key", None).to_response());
    }
    state.db.lock().map_err(internal)?.reset_prompt_override(&key).map_err(internal)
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
        let api_profile = api_profile(profile)?;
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
    let registry = {
        let db = state.db.lock().map_err(internal)?;
        PromptRegistry::from_store(&db).map_err(internal)?
    };
    let instruction = registry
        .get("memory.diary")
        .ok_or_else(|| AppError::internal("Missing memory.diary prompt").to_response())?;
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
                run_by: story::RunBy::User,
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
    db.cached_diary(&story, &person, &day, &source_key)
        .map_err(internal)?
        .ok_or_else(|| AppError::internal("Saved diary is unavailable").to_response())
}

async fn auto_write_diaries_after_day_change(
    db: Arc<Mutex<Store>>,
    tasks: TaskManager,
    story_id: String,
    before: String,
    after: String,
    provider_override: Option<&'static dyn crate::adapter::AiProvider>,
) {
    if !story::clock::day_changed(&before, &after).unwrap_or(false) {
        return;
    }
    if let Some(day) = before.get(..10) {
        auto_write_diaries_with_provider(db, tasks, story_id, day.to_owned(), provider_override).await;
    }
}

async fn auto_write_diaries_with_provider(
    db: Arc<Mutex<Store>>,
    tasks: TaskManager,
    story_id: String,
    day: String,
    provider_override: Option<&'static dyn crate::adapter::AiProvider>,
) {
    let candidates = {
        let store = match db.lock() {
            Ok(store) => store,
            Err(_) => return,
        };
        if !store.plugin_enabled("memory").unwrap_or(false) {
            return;
        }
        let people = match store.list_people() {
            Ok(people) => people,
            Err(_) => return,
        };
        people
            .into_iter()
            .filter_map(|person| {
                let (source_key, events) = store.diary_source(&story_id, &person.id, &day).ok()?;
                (!events.is_empty() && store.cached_diary(&story_id, &person.id, &day, &source_key).ok()?.is_none()).then_some((person.id, source_key, events))
            })
            .collect::<Vec<_>>()
    };
    for (person, source_key, events) in candidates {
        let profile = {
            let store = match db.lock() {
                Ok(store) => store,
                Err(_) => return,
            };
            let profiles = match store.list_profiles() {
                Ok(profiles) => profiles,
                Err(_) => continue,
            };
            let selected = store.plugin_setting("memory", "profile").ok().flatten();
            selected
                .as_deref()
                .and_then(|id| profiles.iter().find(|p| p.id == id))
                .or_else(|| profiles.iter().find(|p| p.is_default))
                .cloned()
        };
        let Some(profile) = profile else { continue };
        let Ok(api_profile) = api_profile(&profile) else { continue };
        let provider = if let Some(provider) = provider_override {
            provider
        } else {
            let Ok(provider) = crate::adapter::provider_for(&api_profile.format_type) else {
                continue;
            };
            provider
        };
        let instruction = {
            let store = match db.lock() {
                Ok(store) => store,
                Err(_) => return,
            };
            PromptRegistry::from_store(&store)
                .ok()
                .and_then(|registry| registry.get("memory.diary").map(str::to_owned))
        };
        let Some(instruction) = instruction else { continue };
        let content = events
            .iter()
            .map(|event| format!("[event seq: {}] {}", event.seq, event.body))
            .collect::<Vec<_>>()
            .join("\n");
        let prompt = crate::models::ai_service::PromptMessage {
            chat_options: Default::default(),
            messages: vec![
                crate::models::ai_service::PromptMessageItem {
                    role: crate::models::ai_service::PromptRole::System,
                    content: instruction,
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
        let request_id = format!("diary:{story_id}:{person}:{day}:{}", source_key.chars().take(16).collect::<String>());
        let http = reqwest::Client::new();
        let credential = SecretStore::get(&api_key_name(&profile.id)).unwrap_or_default();
        let call = crate::adapter::ProviderCall {
            http: &http,
            profile: &api_profile,
            credential: &credential,
        };
        let handle = match tasks.start(
            crate::task::Request {
                id: &request_id,
                story: &story_id,
                kind: "memory.diary",
                run_by: story::RunBy::Auto,
            },
            provider,
            &call,
            &prompt,
            |_| {},
        ) {
            Ok(handle) => handle,
            Err(_) => continue,
        };
        if let Ok(task) = handle.wait().await {
            if task.state == TaskState::Completed {
                if let Ok(mut store) = db.lock() {
                    let _ = store.save_diary(&story_id, &person, &day, &source_key, &task.draft);
                }
            }
        }
    }
    auto_write_bundles_with_provider(db, tasks, story_id, provider_override).await;
}

async fn auto_write_bundles_with_provider(
    db: Arc<Mutex<Store>>,
    tasks: TaskManager,
    story_id: String,
    provider_override: Option<&'static dyn crate::adapter::AiProvider>,
) {
    let candidates = {
        let Ok(store) = db.lock() else { return };
        if !store.plugin_enabled("memory").unwrap_or(false) {
            return;
        }
        let Ok(people) = store.list_people() else { return };
        let mut candidates = Vec::new();
        for person in people {
            for source in store.diary_bundle_sources(&story_id, &person.id).unwrap_or_default() {
                if store
                    .diary_bundle(&story_id, &person.id, &source.level, &source.period, &source.source_key)
                    .ok()
                    .flatten()
                    .is_none()
                {
                    candidates.push((person.id.clone(), source));
                }
            }
        }
        candidates
    };
    for (person, source) in candidates {
        let profile = {
            let Ok(store) = db.lock() else { return };
            let Ok(profiles) = store.list_profiles() else { continue };
            let selected = store.plugin_setting("memory", "profile").ok().flatten();
            selected
                .as_deref()
                .and_then(|id| profiles.iter().find(|p| p.id == id))
                .or_else(|| profiles.iter().find(|p| p.is_default))
                .cloned()
        };
        let Some(profile) = profile else { continue };
        let Ok(api_profile) = api_profile(&profile) else { continue };
        let provider = if let Some(provider) = provider_override {
            provider
        } else {
            let Ok(provider) = crate::adapter::provider_for(&api_profile.format_type) else {
                continue;
            };
            provider
        };
        let instruction = {
            let Ok(store) = db.lock() else { return };
            PromptRegistry::from_store(&store)
                .ok()
                .and_then(|registry| registry.get("memory.diary_bundle").map(str::to_owned))
        };
        let Some(instruction) = instruction else { continue };
        let prompt = crate::models::ai_service::PromptMessage {
            chat_options: Default::default(),
            messages: vec![
                crate::models::ai_service::PromptMessageItem {
                    role: crate::models::ai_service::PromptRole::System,
                    content: instruction,
                    token: 0,
                    images: vec![],
                },
                crate::models::ai_service::PromptMessageItem {
                    role: crate::models::ai_service::PromptRole::User,
                    content: format!("Person: {person}\nPeriod: {} {}\n\n{}", source.level, source.period, source.prompt_text),
                    token: 0,
                    images: vec![],
                },
            ],
        };
        let request_id = format!(
            "diary-bundle:{story_id}:{person}:{}:{}:{}",
            source.level,
            source.period,
            source.source_key.chars().take(16).collect::<String>()
        );
        let http = reqwest::Client::new();
        let credential = SecretStore::get(&api_key_name(&profile.id)).unwrap_or_default();
        let call = crate::adapter::ProviderCall {
            http: &http,
            profile: &api_profile,
            credential: &credential,
        };
        let Ok(handle) = tasks.start(
            crate::task::Request {
                id: &request_id,
                story: &story_id,
                kind: "memory.diary_bundle",
                run_by: story::RunBy::Auto,
            },
            provider,
            &call,
            &prompt,
            |_| {},
        ) else {
            continue;
        };
        if let Ok(task) = handle.wait().await {
            if task.state == TaskState::Completed {
                if let Ok(mut store) = db.lock() {
                    let _ = store.save_diary_bundle(&story_id, &person, &source.level, &source.period, &source.source_key, &task.draft);
                }
            }
        }
    }
}

async fn auto_summarize_chapter(db: Arc<Mutex<Store>>, tasks: TaskManager, story_id: String, start: i64, end: i64) {
    auto_summarize_chapter_with_provider(db, tasks, story_id, start, end, None).await;
}

async fn auto_summarize_chapter_with_provider(
    db: Arc<Mutex<Store>>,
    tasks: TaskManager,
    story_id: String,
    start: i64,
    end: i64,
    provider_override: Option<&'static dyn crate::adapter::AiProvider>,
) {
    let day_and_people = {
        let store = match db.lock() {
            Ok(store) => store,
            Err(_) => return,
        };
        if !store.plugin_enabled("memory").unwrap_or(false) {
            return;
        }
        let now = chrono::Utc::now().to_rfc3339();
        let day = match store.story_clock(&story_id, &now).ok().flatten() {
            Some(at) => at.get(..10).unwrap_or_default().to_owned(),
            None => return,
        };
        let people = match store.list_people() {
            Ok(people) => people,
            Err(_) => return,
        };
        (day, people)
    };
    for person in day_and_people.1 {
        let (day, source_key, events, profile, instruction) = {
            let store = match db.lock() {
                Ok(store) => store,
                Err(_) => return,
            };
            let view = match store.view(&story_id, &[&person.id]) {
                Ok(view) => view,
                Err(_) => continue,
            };
            let events = view
                .into_iter()
                .filter(|event| event.kind == "message" && event.seq >= start && event.seq < end && event.at.get(..10) == Some(day_and_people.0.as_str()))
                .collect::<Vec<_>>();
            if events.is_empty() {
                continue;
            }
            let source_key =
                serde_json::to_string(&events.iter().map(|event| (event.story.as_str(), event.seq, &event.body)).collect::<Vec<_>>()).unwrap_or_default();
            if store.chapter_summary(&story_id, &person.id, start, &source_key).ok().flatten().is_some() {
                continue;
            }
            let profiles = match store.list_profiles() {
                Ok(profiles) => profiles,
                Err(_) => continue,
            };
            let selected = store.plugin_setting("memory", "profile").ok().flatten();
            let profile = selected
                .as_deref()
                .and_then(|id| profiles.iter().find(|p| p.id == id))
                .or_else(|| profiles.iter().find(|p| p.is_default))
                .cloned();
            let instruction = PromptRegistry::from_store(&store)
                .ok()
                .and_then(|registry| registry.get("memory.chapter").map(str::to_owned));
            (day_and_people.0.clone(), source_key, events, profile, instruction)
        };
        let (Some(profile), Some(instruction)) = (profile, instruction) else {
            continue;
        };
        let Ok(api_profile) = api_profile(&profile) else { continue };
        let provider = if let Some(provider) = provider_override {
            provider
        } else {
            let Ok(provider) = crate::adapter::provider_for(&api_profile.format_type) else {
                continue;
            };
            provider
        };
        let content = events
            .iter()
            .map(|event| format!("[event seq: {}] {}", event.seq, event.body))
            .collect::<Vec<_>>()
            .join("\n");
        let prompt = crate::models::ai_service::PromptMessage {
            chat_options: Default::default(),
            messages: vec![
                crate::models::ai_service::PromptMessageItem {
                    role: crate::models::ai_service::PromptRole::System,
                    content: instruction,
                    token: 0,
                    images: vec![],
                },
                crate::models::ai_service::PromptMessageItem {
                    role: crate::models::ai_service::PromptRole::User,
                    content: format!("Person: {}\nStory day: {day}\n\n{content}", person.id),
                    token: 0,
                    images: vec![],
                },
            ],
        };
        let request_id = format!("chapter:{story_id}:{}:{start}:{}", person.id, source_key.chars().take(16).collect::<String>());
        let http = reqwest::Client::new();
        let credential = SecretStore::get(&api_key_name(&profile.id)).unwrap_or_default();
        let call = crate::adapter::ProviderCall {
            http: &http,
            profile: &api_profile,
            credential: &credential,
        };
        let Ok(handle) = tasks.start(
            crate::task::Request {
                id: &request_id,
                story: &story_id,
                kind: "memory.chapter",
                run_by: story::RunBy::Auto,
            },
            provider,
            &call,
            &prompt,
            |_| {},
        ) else {
            continue;
        };
        if let Ok(task) = handle.wait().await {
            if task.state == TaskState::Completed {
                if let Ok(mut store) = db.lock() {
                    let _ = store.save_chapter_summary(&story_id, &person.id, start, &source_key, &task.draft);
                }
            }
        }
    }
}

#[cfg(test)]
mod memory_trigger_tests {
    use super::*;
    use crate::{
        adapter::{
            testutil::{ScriptedProvider, ScriptedReply},
            ProviderCall,
        },
        error::ErrorCode,
        models::ai_service::{ChatOptions, PromptMessage},
        task::{Request, TaskManager},
    };
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use story::{BudgetLimits, ClockDriver, NewEvent, ProviderProfile, TaskState, Usage};

    fn setup() -> Arc<Mutex<Store>> {
        let mut db = Store::in_memory().unwrap();
        db.add_person("me", "persona", "Me").unwrap();
        db.add_person("minji", "character", "Minji").unwrap();
        db.add_person("yuna", "character", "Yuna").unwrap();
        db.create_story("s", "Story", ClockDriver::Manual, "2026-12-01T12:00:00Z").unwrap();
        db.set_plugin_enabled("memory", true).unwrap();
        db.save_profile(&ProviderProfile {
            id: "p".into(),
            name: "Test".into(),
            provider: "openai".into(),
            base_url: Some("http://scripted.invalid".into()),
            model: "fake-model".into(),
            is_default: true,
            meta: json!({}),
        })
        .unwrap();
        Arc::new(Mutex::new(db))
    }

    fn scripted(replies: impl IntoIterator<Item = ScriptedReply>) -> &'static ScriptedProvider {
        Box::leak(Box::new(ScriptedProvider::new(replies)))
    }

    fn manager(db: &Arc<Mutex<Store>>) -> TaskManager {
        TaskManager::new(db.clone()).unwrap()
    }

    fn person_events(db: &Arc<Mutex<Store>>) -> (i64, i64) {
        let mut store = db.lock().unwrap();
        let yuna = store
            .append("s", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Yuna's day", &["yuna"]))
            .unwrap();
        let minji = store
            .append("s", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Minji's day", &["minji"]))
            .unwrap();
        store.next_day("s", "2026-12-02T12:00:00Z", &["me", "yuna", "minji"]).unwrap();
        (yuna, minji)
    }

    #[tokio::test]
    async fn day_change_writes_two_diaries_once_and_second_trigger_is_cached() {
        let db = setup();
        person_events(&db);
        let tasks = manager(&db);
        let provider = scripted([ScriptedReply::text("Yuna diary"), ScriptedReply::text("Minji diary")]);

        auto_write_diaries_after_day_change(
            db.clone(),
            tasks.clone(),
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 2);
        assert_eq!(db.lock().unwrap().list_diaries("s", "yuna").unwrap().len(), 1);
        assert_eq!(db.lock().unwrap().list_diaries("s", "minji").unwrap().len(), 1);
        let history = db.lock().unwrap().list_task_history(10).unwrap();
        assert_eq!(history.len(), 2);
        assert!(
            history.iter().all(|task| task.run_by == "auto"),
            "자동 일기는 활동 기록에 자동 실행으로 남아야 한다"
        );

        auto_write_diaries_after_day_change(
            db.clone(),
            tasks,
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 2);
    }

    fn fifteen_cached_diaries() -> Arc<Mutex<Store>> {
        let mut base = Store::in_memory().unwrap();
        base.add_person("yuna", "character", "Yuna").unwrap();
        base.create_story("s", "Story", ClockDriver::Manual, "2026-12-01T12:00:00Z").unwrap();
        base.set_plugin_enabled("memory", true).unwrap();
        base.save_profile(&ProviderProfile {
            id: "p".into(),
            name: "Test".into(),
            provider: "openai".into(),
            base_url: Some("http://scripted.invalid".into()),
            model: "fake-model".into(),
            is_default: true,
            meta: json!({}),
        })
        .unwrap();
        let db = Arc::new(Mutex::new(base));
        let mut store = db.lock().unwrap();
        for offset in 0..15 {
            let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(offset);
            let day = day.format("%Y-%m-%d").to_string();
            store
                .append(
                    "s",
                    NewEvent::new(&format!("{day}T12:00:00Z"), "scene", "message", &format!("day {offset}"), &["yuna"]),
                )
                .unwrap();
            store.next_day("s", &format!("{day}T12:00:00Z"), &["yuna"]).unwrap();
        }
        for offset in 0..15 {
            let day = (chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(offset))
                .format("%Y-%m-%d")
                .to_string();
            let (key, _) = store.diary_source("s", "yuna", &day).unwrap();
            store.save_diary("s", "yuna", &day, &key, &format!("diary {offset}")).unwrap();
        }
        drop(store);
        db
    }

    #[tokio::test]
    async fn complete_week_bundle_is_written_once_then_reused() {
        let db = fifteen_cached_diaries();
        let sources = db.lock().unwrap().diary_bundle_sources("s", "yuna").unwrap();
        assert_eq!(sources.len(), 1, "{sources:?}");
        let provider = scripted([ScriptedReply::text("first complete week")]);
        let tasks = manager(&db);
        auto_write_diaries_after_day_change(
            db.clone(),
            tasks.clone(),
            "s".into(),
            "2026-12-15T12:00:00Z".into(),
            "2026-12-16T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(
            provider.call_count(),
            1,
            "Dec 1–6 (2026-W49) is the only complete ISO week older than the latest seven diaries (Dec 9–15); Dec 7–8 remain daily because their ISO week overlaps that window."
        );
        auto_write_diaries_after_day_change(
            db.clone(),
            tasks,
            "s".into(),
            "2026-12-15T12:00:00Z".into(),
            "2026-12-16T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 1);
        let block = db.lock().unwrap().memory_block("s", &["yuna"], "", 5000).unwrap();
        assert!(block.text.contains("week bundle (2026-W49): first complete week"));
        let used_rows = db.lock().unwrap().memory_rows("s", &block.used).unwrap();
        assert!(used_rows.iter().any(|row| row.reason == "diary bundle" && row.text == "first complete week"));
        for day in 9..=15 {
            assert!(block.text.contains(&format!("Diary (2026-12-{day:02})")));
        }
        for day in 1..=6 {
            assert!(!block.text.contains(&format!("Diary (2026-12-{day:02})")));
        }
        assert!(block.text.contains("Diary (2026-12-07)"));
    }

    #[tokio::test]
    async fn bundle_trigger_respects_plugin_and_budget() {
        let db = fifteen_cached_diaries();
        db.lock().unwrap().set_plugin_enabled("memory", false).unwrap();
        let provider = scripted([ScriptedReply::text("unused")]);
        auto_write_diaries_after_day_change(
            db.clone(),
            manager(&db),
            "s".into(),
            "2026-12-15T12:00:00Z".into(),
            "2026-12-16T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 0);

        db.lock().unwrap().set_plugin_enabled("memory", true).unwrap();
        db.lock()
            .unwrap()
            .set_budget_limits(BudgetLimits {
                daily_usd: Some(0.0),
                monthly_usd: None,
            })
            .unwrap();
        auto_write_diaries_after_day_change(
            db.clone(),
            manager(&db),
            "s".into(),
            "2026-12-15T12:00:00Z".into(),
            "2026-12-16T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 0);
        let store = db.lock().unwrap();
        let source = store.diary_bundle_sources("s", "yuna").unwrap().into_iter().next().unwrap();
        let id = format!(
            "diary-bundle:s:yuna:{}:{}:{}",
            source.level,
            source.period,
            source.source_key.chars().take(16).collect::<String>()
        );
        assert_eq!(store.task(&id).unwrap().unwrap().state, TaskState::Denied);
    }

    #[tokio::test]
    async fn enabling_memory_plugin_does_not_backfill() {
        let db = setup();
        db.lock().unwrap().set_plugin_enabled("memory", false).unwrap();
        let provider = scripted([ScriptedReply::text("unused")]);
        db.lock().unwrap().set_plugin_enabled("memory", true).unwrap();
        assert_eq!(provider.call_count(), 0);
    }

    #[tokio::test]
    async fn memory_plugin_off_makes_no_calls_rows_or_tasks() {
        let db = setup();
        person_events(&db);
        db.lock().unwrap().set_plugin_enabled("memory", false).unwrap();
        let provider = scripted([ScriptedReply::text("unused")]);
        auto_write_diaries_after_day_change(
            db.clone(),
            manager(&db),
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;

        assert_eq!(provider.call_count(), 0);
        let store = db.lock().unwrap();
        assert!(store.list_diaries("s", "yuna").unwrap().is_empty());
        assert!(store.list_diaries("s", "minji").unwrap().is_empty());
        for person in ["yuna", "minji"] {
            let (key, _) = store.diary_source("s", person, "2026-12-01").unwrap();
            let id = format!("diary:s:{person}:2026-12-01:{}", key.chars().take(16).collect::<String>());
            assert!(store.task(&id).unwrap().is_none());
        }
    }

    #[tokio::test]
    async fn exhausted_budget_denies_each_diary_without_provider_calls_or_rows() {
        let db = setup();
        person_events(&db);
        db.lock()
            .unwrap()
            .set_budget_limits(BudgetLimits {
                daily_usd: Some(0.0),
                monthly_usd: None,
            })
            .unwrap();
        let provider = scripted([ScriptedReply::text("unused")]);
        auto_write_diaries_after_day_change(
            db.clone(),
            manager(&db),
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;

        assert_eq!(provider.call_count(), 0);
        let store = db.lock().unwrap();
        for person in ["yuna", "minji"] {
            assert!(store.list_diaries("s", person).unwrap().is_empty());
            let (key, _) = store.diary_source("s", person, "2026-12-01").unwrap();
            let id = format!("diary:s:{person}:2026-12-01:{}", key.chars().take(16).collect::<String>());
            assert_eq!(store.task(&id).unwrap().unwrap().state, TaskState::Denied);
        }
    }

    #[tokio::test]
    async fn failed_diary_is_not_retried_while_successful_peer_is_cached() {
        let db = setup();
        person_events(&db);
        let tasks = manager(&db);
        let provider = scripted([
            ScriptedReply::error(ErrorCode::AiProviderError, "scripted failure", false),
            ScriptedReply::text("peer diary"),
        ]);

        auto_write_diaries_after_day_change(
            db.clone(),
            tasks.clone(),
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 2);
        let counts = {
            let store = db.lock().unwrap();
            [store.list_diaries("s", "yuna").unwrap().len(), store.list_diaries("s", "minji").unwrap().len()]
        };
        assert_eq!(counts.iter().sum::<usize>(), 1);
        auto_write_diaries_after_day_change(
            db.clone(),
            tasks,
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        assert_eq!(provider.call_count(), 2);
    }

    #[tokio::test]
    async fn edited_diary_source_gets_a_new_cache_key_and_one_call() {
        let db = setup();
        let (yuna_seq, _) = person_events(&db);
        let tasks = manager(&db);
        let provider = scripted([
            ScriptedReply::text("Yuna diary"),
            ScriptedReply::text("Minji diary"),
            ScriptedReply::text("Updated Yuna diary"),
        ]);

        auto_write_diaries_after_day_change(
            db.clone(),
            tasks.clone(),
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;
        db.lock().unwrap().edit("s", yuna_seq, "Yuna's edited day").unwrap();
        auto_write_diaries_after_day_change(
            db.clone(),
            tasks,
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(provider),
        )
        .await;

        assert_eq!(provider.call_count(), 3);
        assert_eq!(db.lock().unwrap().list_diaries("s", "yuna").unwrap()[0].text, "Updated Yuna diary");
        assert_eq!(db.lock().unwrap().list_diaries("s", "minji").unwrap().len(), 1);
    }

    #[tokio::test]
    async fn closing_chapter_summarizes_each_attending_person_once() {
        let db = setup();
        person_events(&db);
        let (yuna_seq, minji_seq) = {
            let mut store = db.lock().unwrap();
            let yuna_seq = store
                .append("s", NewEvent::new("2026-12-02T12:00:00Z", "scene", "message", "Yuna chapter event", &["yuna"]))
                .unwrap();
            let minji_seq = store
                .append(
                    "s",
                    NewEvent::new("2026-12-02T12:00:00Z", "scene", "message", "Minji chapter event", &["minji"]),
                )
                .unwrap();
            (yuna_seq, minji_seq)
        };
        let boundary = {
            let mut store = db.lock().unwrap();
            store
                .split_chapter("s", yuna_seq, "Closed", &["yuna", "minji"], "2026-12-02T12:00:00Z")
                .unwrap();
            store.line("s").unwrap().last().unwrap().seq
        };
        let tasks = manager(&db);
        let provider = scripted([ScriptedReply::text("Yuna chapter"), ScriptedReply::text("Minji chapter")]);

        auto_summarize_chapter_with_provider(db.clone(), tasks.clone(), "s".into(), yuna_seq, boundary, Some(provider)).await;
        assert_eq!(provider.call_count(), 2);
        {
            let store = db.lock().unwrap();
            for (person, seq) in [("yuna", yuna_seq), ("minji", minji_seq)] {
                let events = store.view("s", &[person]).unwrap();
                let source_key = serde_json::to_string(
                    &events
                        .iter()
                        .filter(|e| e.kind == "message" && e.seq >= yuna_seq && e.seq < boundary)
                        .map(|e| (e.story.as_str(), e.seq, &e.body))
                        .collect::<Vec<_>>(),
                )
                .unwrap();
                assert!(
                    store.chapter_summary("s", person, yuna_seq, &source_key).unwrap().is_some(),
                    "summary should exist for {person}, source seq {seq}"
                );
            }
        }
        auto_summarize_chapter_with_provider(db, tasks, "s".into(), yuna_seq, boundary, Some(provider)).await;
        assert_eq!(provider.call_count(), 2);
    }

    #[tokio::test]
    async fn send_scene_reply_completes_even_when_automatic_diaries_fail() {
        let db = setup();
        person_events(&db);
        let tasks = manager(&db);
        let scene_provider = Arc::new(ScriptedProvider::new([ScriptedReply::text("scene reply")]));
        let (http, profile) = crate::adapter::testutil::profile("http://scripted.invalid", "openai", "fake-model");
        let call = ProviderCall {
            http: &http,
            profile: &profile,
            credential: "",
        };
        let prompt = PromptMessage {
            chat_options: ChatOptions::default(),
            messages: vec![],
        };
        let scene = tasks
            .start(
                Request {
                    id: "scene-once",
                    story: "s",
                    kind: "scene",
                    run_by: story::RunBy::User,
                },
                scene_provider.clone(),
                &call,
                &prompt,
                |_| {},
            )
            .unwrap();
        let diary_provider = scripted([
            ScriptedReply::error(ErrorCode::AiProviderError, "diary down", false),
            ScriptedReply::error(ErrorCode::AiProviderError, "diary down", false),
        ]);
        let diaries = auto_write_diaries_after_day_change(
            db,
            tasks,
            "s".into(),
            "2026-12-01T12:00:00Z".into(),
            "2026-12-02T12:00:00Z".into(),
            Some(diary_provider),
        );
        let (scene_task, ()) = tokio::join!(scene.wait(), diaries);

        let scene_task = scene_task.unwrap();
        assert_eq!(scene_task.state, TaskState::Completed);
        assert_eq!(scene_task.draft, "scene reply");
        assert_eq!(scene_provider.call_count(), 1);
        assert_eq!(diary_provider.call_count(), 2);
    }

    #[tokio::test]
    async fn task_recovery_does_not_trigger_memory_calls() {
        let db = setup();
        person_events(&db);
        db.lock()
            .unwrap()
            .begin_task("s", &Usage::new("interrupted", "openai", "fake-model", "scene"), story::RunBy::User)
            .unwrap();
        let provider = scripted([ScriptedReply::text("unused")]);
        let _tasks = TaskManager::new(db.clone()).unwrap();
        assert_eq!(provider.call_count(), 0);
        let store = db.lock().unwrap();
        assert_eq!(store.task("interrupted").unwrap().unwrap().state, TaskState::Unknown);
        assert!(store.list_diaries("s", "yuna").unwrap().is_empty());
    }

    #[test]
    fn diary_panel_actions_are_local_and_keep_notes_private() {
        let db = setup();
        let provider = scripted([ScriptedReply::text("must not be used")]);
        {
            let mut store = db.lock().unwrap();
            store
                .append("s", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "a day", &["yuna", "me"]))
                .unwrap();
            store.edit_diary("s", "yuna", "2026-12-01", "my edit").unwrap();
            store.pin_diary("s", "yuna", "2026-12-01", true).unwrap();
            store.add_memory_pin("s", "yuna", "event", "1", "first line").unwrap();
            store
                .append(
                    "s",
                    NewEvent::new("2026-12-01T12:00:00Z", "scene", "note", "private note", &["me", "yuna"]).actor("me"),
                )
                .unwrap();
            store
                .append("s", NewEvent::new("2026-12-01T12:00:00Z", "scene", "close", "promise", &["me"]).actor("me"))
                .unwrap();
            assert_eq!(
                store.view("s", &["yuna"]).unwrap().iter().find(|e| e.kind == "note").unwrap().body,
                "private note"
            );
            assert!(store.view("s", &["minji"]).unwrap().iter().all(|e| e.kind != "note"));
        }
        assert_eq!(provider.call_count(), 0);
    }
}

fn panel_error(error: story::Error) -> AppErrorResponse {
    match error {
        story::Error::InvalidSetting(_)
        | story::Error::MissingStory
        | story::Error::InvalidPresence
        | story::Error::ContextLimitExceeded { .. }
        | story::Error::TurnCallLimitExceeded { .. } => AppError::validation(error.to_string(), None).to_response(),
        other => internal(other),
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_story_settings(state: State<'_, AppState>, story: String) -> Result<story::StorySettings> {
    state.db.lock().map_err(internal)?.story_settings(&story).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub fn update_story_settings(state: State<'_, AppState>, story: String, patch: story::StorySettingsPatch) -> Result<story::StorySettings> {
    state.db.lock().map_err(internal)?.update_story_settings(&story, patch).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub fn list_regex_scripts(state: State<'_, AppState>, scope: Option<RegexScope>) -> Result<Vec<RegexScript>> {
    let db = state.db.lock().map_err(internal)?;
    regex_scripts::list(&db, scope).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub fn upsert_regex_script(state: State<'_, AppState>, script: RegexScriptInput) -> Result<RegexScript> {
    let mut db = state.db.lock().map_err(internal)?;
    regex_scripts::upsert(&mut db, script).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub fn delete_regex_script(state: State<'_, AppState>, id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    regex_scripts::delete(&mut db, &id).map_err(panel_error)
}

fn scene_request(db: &Store, story: &str, request_id: String) -> Result<GenerateRequest> {
    let info = db.story_info(story).map_err(internal)?.ok_or_else(|| panel_error(story::Error::MissingStory))?;
    GenerateRequest::scene(db, &info, request_id).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub async fn context_usage(state: State<'_, AppState>, story: String) -> Result<generate::ContextUsage> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = db.lock().map_err(internal)?;
        let request = scene_request(&db, &story, String::new())?;
        generate::context_usage(&db, &request).map_err(panel_error)
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub async fn preview_prompt(state: State<'_, AppState>, story: String) -> Result<String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = db.lock().map_err(internal)?;
        let request = scene_request(&db, &story, String::new())?;
        let prompt = generate::assemble_request(&db, &request).map_err(internal)?;
        serde_json::to_string(&prompt).map_err(internal)
    })
    .await
    .map_err(internal)?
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
    let (request, profile, clocks) = {
        let mut db = state.db.lock().map_err(internal)?;
        let request = scene_request(&db, &story, request_id.clone())?;
        let resources = generate::resources(&db, &request).map_err(panel_error)?;
        let profile = resources
            .profile
            .ok_or_else(|| AppError::validation("No provider profile selected", None).to_response())?;
        let text = resources.scripts.stored(&text, RegexPlacement::UserInput, false);
        let now = chrono::Utc::now().to_rfc3339();
        let old_clock = db.story_clock(&story, &now).map_err(internal)?.unwrap_or_default();
        db.append_user_message(&story, &request.viewer_persona, &request.speakers, &text, &now)
            .map_err(internal)?;
        let new_clock = db.story_clock(&story, &now).map_err(internal)?.unwrap_or_default();
        (request, profile, (old_clock, new_clock))
    };
    tauri::async_runtime::spawn(auto_write_diaries_after_day_change(
        state.db.clone(),
        state.tasks.clone(),
        story.clone(),
        clocks.0,
        clocks.1,
        None,
    ));
    start_generation(state.inner(), request, profile)
}

fn api_profile(profile: &ProviderProfile) -> Result<crate::models::ai_service::ApiProfiles> {
    let format = crate::adapter::format_of(&profile.provider)
        .ok_or_else(|| AppError::validation(format!("지원하지 않는 공급자입니다: {}", profile.provider), None).to_response())?;
    Ok(crate::models::ai_service::ApiProfiles {
        id: profile.id.clone(),
        name: profile.name.clone(),
        provider: profile.provider.clone(),
        format_type: format.to_owned(),
        base_url: profile.base_url.clone().unwrap_or_default(),
        model: profile.model.clone(),
        custom_models: vec![],
        verified: true,
        created_at: 0,
        updated_at: 0,
    })
}

fn start_generation(state: &AppState, request: GenerateRequest, profile: ProviderProfile) -> Result<TaskStarted> {
    let request_id = request.request_id.clone();
    let api_profile = api_profile(&profile)?;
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
                if visible.len() > emitted && visible.is_char_boundary(emitted) {
                    let safe_delta = visible[emitted..].to_owned();
                    emitted = visible.len();
                    let _ = GenerateDelta {
                        request_id: req_id.clone(),
                        delta: safe_delta,
                    }
                    .emit(&app_delta);
                } else if visible.len() < emitted || !visible.is_char_boundary(emitted) {
                    emitted = visible.len();
                }
            }),
        },
        &request,
    )
    .map_err(panel_error)?;
    let db = state.db.clone();
    let app = state.app.clone();
    let completion_request = request.clone();
    let req_id = request_id.clone();
    let summary_tasks = state.tasks.clone();
    tauri::async_runtime::spawn(async move {
        let mut seq = None;
        let mut state_name = "unknown".to_owned();
        let mut closed_chapter = None;
        let mut closed_day = None;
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
                let now = chrono::Utc::now().to_rfc3339();
                let clock_before = store.story_clock(&completion_request.story, &now).ok().flatten().unwrap_or_default();
                let before = store
                    .line(&completion_request.story)
                    .ok()
                    .and_then(|line| line.last().map(|event| event.seq))
                    .unwrap_or_default();
                if let Ok(generate::CompletionSaved::Saved(s)) = generate::save_completion_checked(&mut store, &completion_request, &task, &now) {
                    seq = s.map(|value| value.to_string());
                    let clock_after = store.story_clock(&completion_request.story, &now).ok().flatten().unwrap_or_default();
                    if story::clock::day_changed(&clock_before, &clock_after).unwrap_or(false) {
                        closed_day = Some((clock_before, clock_after));
                    }
                    if task.state == TaskState::Completed {
                        if let Ok(line) = store.line(&completion_request.story) {
                            if let Some(boundary) = line.iter().rfind(|event| event.seq > before && event.kind == "chapter") {
                                let end = boundary.meta["boundarySeq"].as_i64().unwrap_or(boundary.seq);
                                let prior = line
                                    .iter()
                                    .filter(|event| event.kind == "chapter" && event.seq < boundary.seq)
                                    .map(|event| event.meta["boundarySeq"].as_i64().unwrap_or(event.seq))
                                    .max();
                                if let Some(start) = prior {
                                    closed_chapter = Some((start, end));
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some((start, end)) = closed_chapter {
            tauri::async_runtime::spawn(auto_summarize_chapter(
                db.clone(),
                summary_tasks.clone(),
                completion_request.story.clone(),
                start,
                end,
            ));
        }
        if let Some((before, after)) = closed_day {
            tauri::async_runtime::spawn(auto_write_diaries_after_day_change(
                db.clone(),
                summary_tasks,
                completion_request.story.clone(),
                before,
                after,
                None,
            ));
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
    generate_variant(state.inner(), story, seq, request_id, Variant::Regenerate)
}

#[tauri::command]
#[specta::specta]
pub fn swipe_generate(state: State<'_, AppState>, story: String, seq: String, request_id: String) -> Result<TaskStarted> {
    generate_variant(state.inner(), story, seq, request_id, Variant::Swipe)
}

#[tauri::command]
#[specta::specta]
pub fn continue_last(state: State<'_, AppState>, story: String, seq: String, request_id: String) -> Result<TaskStarted> {
    generate_variant(state.inner(), story, seq, request_id, Variant::Continue)
}

fn generate_variant(state: &AppState, story: String, seq: String, request_id: String, variant: Variant) -> Result<TaskStarted> {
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
        let profile = db
            .scene_defaults(&story)
            .map_err(panel_error)?
            .profile
            .ok_or_else(|| AppError::validation("No provider profile selected", None).to_response())?;
        (
            GenerateRequest {
                request_id: request_id.clone(),
                story: story.clone(),
                channel: event.channel.clone(),
                speakers: {
                    let audience = db.event_audience(&story, seq).map_err(internal)?;
                    info.people.into_iter().filter(|id| audience.contains(id)).collect()
                },
                viewer_persona: persona,
                variant: Some((seq, variant)),
            },
            profile,
        )
    };
    start_generation(state, request, profile)
}

fn event_seq(seq: &str) -> Result<i64> {
    seq.parse().map_err(|_| AppError::validation("Invalid event sequence", None).to_response())
}

#[tauri::command]
#[specta::specta]
pub fn edit_message(state: State<'_, AppState>, story: String, seq: String, content: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    generate::edit_scene_message(&mut db, &story, event_seq(&seq)?, &content).map_err(panel_error)
}

#[tauri::command]
#[specta::specta]
pub fn delete_message(state: State<'_, AppState>, story: String, seq: String) -> Result<()> {
    state.db.lock().map_err(internal)?.delete(&story, event_seq(&seq)?).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_message_hidden(state: State<'_, AppState>, story: String, seq: String, hidden: bool) -> Result<()> {
    state
        .db
        .lock()
        .map_err(internal)?
        .set_message_hidden(&story, event_seq(&seq)?, hidden)
        .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn delete_story(state: State<'_, AppState>, story: String) -> Result<()> {
    state.db.lock().map_err(internal)?.delete_story(&story).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn rename_story(state: State<'_, AppState>, story: String, title: String) -> Result<()> {
    state.db.lock().map_err(internal)?.rename_story(&story, &title).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn pin_story(state: State<'_, AppState>, story: String, pinned: bool) -> Result<()> {
    state.db.lock().map_err(internal)?.pin_story(&story, pinned).map_err(internal)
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
    let now = chrono::Utc::now().to_rfc3339();
    state.db.lock().map_err(internal)?.fork(&story, seq, &now).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn get_story_clock(state: State<'_, AppState>, story: String) -> Result<story::StoryClock> {
    let now = chrono::Utc::now().to_rfc3339();
    state.db.lock().map_err(internal)?.effective_clock(&story, &now).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_story_clock_driver(state: State<'_, AppState>, story: String, driver: story::ClockDriver) -> Result<story::StoryClock> {
    let now = chrono::Utc::now().to_rfc3339();
    state.db.lock().map_err(internal)?.set_clock_driver(&story, driver, &now).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_story_clock_paused(state: State<'_, AppState>, story: String, paused: bool) -> Result<story::StoryClock> {
    let now = chrono::Utc::now().to_rfc3339();
    state.db.lock().map_err(internal)?.set_clock_paused(&story, paused, &now).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn resolve_story_clock_gap(state: State<'_, AppState>, story: String, keep_elapsed: bool) -> Result<story::StoryClock> {
    let now = chrono::Utc::now().to_rfc3339();
    state
        .db
        .lock()
        .map_err(internal)?
        .resolve_clock_gap(&story, keep_elapsed, &now)
        .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn set_story_clock_cap(state: State<'_, AppState>, story: String, hours: Option<u32>) -> Result<story::StoryClock> {
    let now = chrono::Utc::now().to_rfc3339();
    let mut db = state.db.lock().map_err(internal)?;
    db.set_clock_cap(&story, hours).map_err(internal)?;
    db.effective_clock(&story, &now).map_err(internal)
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
    state.db.lock().map_err(internal)?.trash_profile(&id).map_err(internal)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_trash(state: State<'_, AppState>) -> Result<Vec<story::TrashEntry>> {
    state.db.lock().map_err(internal)?.list_trash().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn restore_trash(state: State<'_, AppState>, trash_id: String) -> Result<()> {
    state.db.lock().map_err(internal)?.restore(&trash_id).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn purge_trash(state: State<'_, AppState>, trash_id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let entry = db.list_trash().map_err(internal)?.into_iter().find(|e| e.id == trash_id);
    crate::page_commands::purge_trash_with_files(&mut db, &state.app_data, &trash_id)?;
    if let Some(e) = entry.filter(|e| e.kind == "profile") {
        let _ = SecretStore::delete(&api_key_name(&e.item_id));
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn get_broken_refs(state: State<'_, AppState>, story: String) -> Result<Vec<story::BrokenRef>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(db.scene_defaults(&story).map_err(internal)?.broken)
}

#[tauri::command]
#[specta::specta]
pub fn list_held_drafts(state: State<'_, AppState>, story: String) -> Result<Vec<HeldDraft>> {
    let db = state.db.lock().map_err(internal)?;
    let tasks = db.list_held_tasks(&story).map_err(internal)?;
    Ok(tasks
        .into_iter()
        .filter_map(|t| {
            let held_reason = t.held_reason?;
            Some(HeldDraft {
                id: t.id,
                story: t.story,
                draft: t.draft,
                held_reason,
                created_at: t.created_at as f64,
            })
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn commit_held_draft(state: State<'_, AppState>, task_id: String) -> Result<Option<String>> {
    let mut db = state.db.lock().map_err(internal)?;
    let now = chrono::Utc::now().to_rfc3339();
    generate::commit_held_draft(&mut db, &task_id, &now)
        .map(|seq| seq.map(|s| s.to_string()))
        .map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn discard_held_draft(state: State<'_, AppState>, task_id: String) -> Result<()> {
    state.db.lock().map_err(internal)?.clear_held_task(&task_id).map_err(internal)
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortTermNoteDto {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub note_key: String,
    pub body: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub origin_seq: Option<String>,
}

impl From<story::ShortTermNote> for ShortTermNoteDto {
    fn from(n: story::ShortTermNote) -> Self {
        Self {
            id: n.id,
            story_id: n.story_id,
            kind: n.kind,
            note_key: n.note_key,
            body: n.body,
            status: n.status,
            pinned: n.pinned,
            user_override: n.user_override,
            origin_seq: n.origin_seq.map(|s| s.to_string()),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeDto {
    pub id: String,
    pub story_id: String,
    pub start_seq: String,
    pub end_seq: String,
    pub story_date: String,
    pub title: String,
    pub summary: String,
    pub quotes: Vec<String>,
    pub witnesses: Vec<String>,
    pub pinned: bool,
    pub user_override: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldFactDto {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub fact_key: String,
    pub title: String,
    pub status: String,
    pub detail: String,
    pub story_date: String,
    pub pinned: bool,
    pub user_override: bool,
    pub witnesses: Vec<String>,
}

impl From<story::WorldFact> for WorldFactDto {
    fn from(f: story::WorldFact) -> Self {
        Self {
            id: f.id,
            story_id: f.story_id,
            kind: f.kind,
            fact_key: f.fact_key,
            title: f.title,
            status: f.status,
            detail: f.detail,
            story_date: f.story_date,
            pinned: f.pinned,
            user_override: f.user_override,
            witnesses: f.witnesses,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldTrackerDto {
    pub episodes: Vec<EpisodeDto>,
    pub facts: Vec<WorldFactDto>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterBeliefDto {
    pub id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: String,
    pub is_private: bool,
    pub pinned: bool,
    pub user_override: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMemoryDto {
    pub id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub story_date: String,
    pub is_private: bool,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
}

impl From<story::CharacterMemory> for CharacterMemoryDto {
    fn from(m: story::CharacterMemory) -> Self {
        Self {
            id: m.id,
            owner_id: m.owner_id,
            topic_key: m.topic_key,
            summary: m.summary,
            emotion: m.emotion,
            tension: m.tension,
            story_date: m.story_date,
            is_private: m.is_private,
            status: m.status,
            pinned: m.pinned,
            user_override: m.user_override,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterTrackerDto {
    pub beliefs: Vec<CharacterBeliefDto>,
    pub memories: Vec<CharacterMemoryDto>,
}

#[tauri::command]
#[specta::specta]
pub fn list_short_term_notes(state: State<'_, AppState>, story: String) -> Result<Vec<ShortTermNoteDto>> {
    let db = state.db.lock().map_err(internal)?;
    Ok(db
        .list_short_term_notes(&story, false)
        .map_err(internal)?
        .into_iter()
        .map(ShortTermNoteDto::from)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn save_short_term_note(
    state: State<'_, AppState>,
    story: String,
    kind: String,
    note_key: String,
    body: String,
    status: String,
) -> Result<ShortTermNoteDto> {
    let mut db = state.db.lock().map_err(internal)?;
    let saved = db
        .upsert_short_term_note(&story, &kind, &note_key, &body, &status, None, None, true)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Could not save short-term note", None).to_response())?;
    Ok(ShortTermNoteDto::from(saved))
}

#[tauri::command]
#[specta::specta]
pub fn list_world_tracker(state: State<'_, AppState>, story: String) -> Result<WorldTrackerDto> {
    let db = state.db.lock().map_err(internal)?;
    let episodes = db
        .list_episodes(&story, None)
        .map_err(internal)?
        .into_iter()
        .map(|e| EpisodeDto {
            id: e.id,
            story_id: e.story_id,
            start_seq: e.start_seq.to_string(),
            end_seq: e.end_seq.to_string(),
            story_date: e.story_date,
            title: e.title,
            summary: e.summary,
            quotes: e.quotes,
            witnesses: e.witnesses,
            pinned: e.pinned,
            user_override: e.user_override,
        })
        .collect();
    let facts = db
        .list_world_facts(&story, None)
        .map_err(internal)?
        .into_iter()
        .map(WorldFactDto::from)
        .collect();
    Ok(WorldTrackerDto { episodes, facts })
}

#[tauri::command]
#[specta::specta]
pub fn save_world_fact(
    state: State<'_, AppState>,
    story: String,
    kind: String,
    fact_key: String,
    title: String,
    status: String,
    detail: String,
) -> Result<WorldFactDto> {
    let mut db = state.db.lock().map_err(internal)?;
    let info = db
        .story_info(&story)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Unknown story", None).to_response())?;
    let mut witnesses: Vec<String> = info.people.clone();
    if let Some(p) = info.persona {
        if !witnesses.contains(&p) {
            witnesses.push(p);
        }
    }
    let witness_refs: Vec<&str> = witnesses.iter().map(String::as_str).collect();
    let date = db
        .story_clock(&story, &chrono::Utc::now().to_rfc3339())
        .map_err(internal)?
        .and_then(|at| at.get(..10).map(str::to_owned))
        .unwrap_or_default();
    let saved = db
        .upsert_world_fact(&story, &kind, &fact_key, &title, &status, &detail, None, &date, false, &witness_refs, true)
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Could not save world fact", None).to_response())?;
    Ok(WorldFactDto::from(saved))
}

#[tauri::command]
#[specta::specta]
pub fn list_character_tracker(state: State<'_, AppState>, story: String, owner_id: String) -> Result<CharacterTrackerDto> {
    let db = state.db.lock().map_err(internal)?;
    let beliefs = db
        .list_character_beliefs(&story, &owner_id)
        .map_err(internal)?
        .into_iter()
        .map(|b| CharacterBeliefDto {
            id: b.id,
            owner_id: b.owner_id,
            topic_key: b.topic_key,
            value: b.value,
            detail: b.detail,
            source_kind: b.source_kind,
            is_private: b.is_private,
            pinned: b.pinned,
            user_override: b.user_override,
        })
        .collect();
    let memories = db
        .list_character_memories(&story, &owner_id, true)
        .map_err(internal)?
        .into_iter()
        .map(CharacterMemoryDto::from)
        .collect();
    Ok(CharacterTrackerDto { beliefs, memories })
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub fn save_character_memory(
    state: State<'_, AppState>,
    story: String,
    owner_id: String,
    topic_key: String,
    summary: String,
    emotion: String,
    tension: String,
    is_private: bool,
) -> Result<CharacterMemoryDto> {
    let mut db = state.db.lock().map_err(internal)?;
    let date = db
        .story_clock(&story, &chrono::Utc::now().to_rfc3339())
        .map_err(internal)?
        .and_then(|at| at.get(..10).map(str::to_owned))
        .unwrap_or_default();
    let saved = db
        .apply_character_memory_op(
            &story,
            &owner_id,
            &topic_key,
            story::MemoryOp::Update,
            &summary,
            &emotion,
            &tension,
            None,
            &date,
            is_private,
            true,
        )
        .map_err(internal)?
        .ok_or_else(|| AppError::validation("Could not save character memory", None).to_response())?;
    Ok(CharacterMemoryDto::from(saved))
}

#[tauri::command]
#[specta::specta]
pub fn suppress_memory_item(state: State<'_, AppState>, story: String, table: String, id: String) -> Result<()> {
    state.db.lock().map_err(internal)?.suppress_memory(&story, &table, &id).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn pin_memory_item(state: State<'_, AppState>, story: String, table: String, id: String, pinned: bool) -> Result<()> {
    state.db.lock().map_err(internal)?.pin_memory(&story, &table, &id, pinned).map_err(internal)
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ArcBlockDto {
    pub id: String,
    pub arc_id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub start_date: String,
    pub end_date: String,
    pub witness_key: String,
    pub witnesses: Vec<String>,
    pub summary: String,
    pub quotes: Vec<String>,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
}

impl From<story::ArcBlock> for ArcBlockDto {
    fn from(b: story::ArcBlock) -> Self {
        Self {
            id: b.id,
            arc_id: b.arc_id,
            tier: b.tier,
            start_seq: b.start_seq.to_string(),
            end_seq: b.end_seq.to_string(),
            start_date: b.start_date,
            end_date: b.end_date,
            witness_key: b.witness_key,
            witnesses: b.witnesses,
            summary: b.summary,
            quotes: b.quotes,
            status: b.status,
            pinned: b.pinned,
            user_override: b.user_override,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryArcDto {
    pub id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub start_date: String,
    pub end_date: String,
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub blocks: Vec<ArcBlockDto>,
}

impl From<story::MemoryArc> for MemoryArcDto {
    fn from(a: story::MemoryArc) -> Self {
        Self {
            id: a.id,
            tier: a.tier,
            start_seq: a.start_seq.to_string(),
            end_seq: a.end_seq.to_string(),
            start_date: a.start_date,
            end_date: a.end_date,
            title: a.title,
            status: a.status,
            pinned: a.pinned,
            user_override: a.user_override,
            blocks: a.blocks.into_iter().map(ArcBlockDto::from).collect(),
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn list_memory_arcs(state: State<'_, AppState>, story: String, include_stale: Option<bool>) -> Result<Vec<MemoryArcDto>> {
    let db = state.db.lock().map_err(internal)?;
    let arcs = db.list_arcs(&story, None, None, include_stale.unwrap_or(true)).map_err(internal)?;
    Ok(arcs.into_iter().map(MemoryArcDto::from).collect())
}

#[tauri::command]
#[specta::specta]
pub fn edit_arc_block(state: State<'_, AppState>, story: String, block_id: String, summary: String) -> Result<()> {
    let trimmed = summary.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("Summary cannot be empty", None).to_response());
    }
    state.db.lock().map_err(internal)?.edit_arc_block(&story, &block_id, trimmed).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn edit_memory_item(state: State<'_, AppState>, story: String, table: String, id: String, text: String) -> Result<()> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("Memory text cannot be empty", None).to_response());
    }
    state
        .db
        .lock()
        .map_err(internal)?
        .edit_memory_item(&story, &table, &id, trimmed)
        .map_err(internal)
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
pub async fn import_file(state: State<'_, AppState>, file_name: String, bytes: Vec<u8>) -> Result<Imported> {
    let db = state.db.clone();
    let app_data = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        import::import_file_detached(&db, &app_data, &file_name, &bytes).map_err(|e| AppError::validation(e.to_string(), None).to_response())
    })
    .await
    .map_err(internal)?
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

#[tauri::command]
#[specta::specta]
pub fn list_active_tasks(state: State<'_, AppState>) -> Result<Vec<story::TaskHistoryItem>> {
    state.db.lock().map_err(internal)?.list_active_tasks().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_task_history(state: State<'_, AppState>, limit: Option<u32>) -> Result<Vec<story::TaskHistoryItem>> {
    state.db.lock().map_err(internal)?.list_task_history(limit.unwrap_or(100)).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_ai_call_log_tasks(state: State<'_, AppState>) -> Result<Vec<String>> {
    state.db.lock().map_err(internal)?.list_ai_call_log_tasks().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn get_ai_call_logs(state: State<'_, AppState>, task_id: String) -> Result<Vec<story::AiCallLog>> {
    state.db.lock().map_err(internal)?.get_ai_call_logs(&task_id).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn clear_ai_call_logs(state: State<'_, AppState>) -> Result<u32> {
    state.db.lock().map_err(internal)?.clear_ai_call_logs().map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn get_app_log_tail(state: State<'_, AppState>, limit: Option<u32>) -> Vec<crate::task::log::AppLogEntry> {
    state.tasks.log.tail(limit.unwrap_or(100))
}

#[tauri::command]
#[specta::specta]
pub fn clear_app_log(state: State<'_, AppState>) {
    state.tasks.log.clear()
}

pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .events(tauri_specta::collect_events![
            GenerateDelta,
            GenerateDone,
            crate::page_commands::files::AssetZipProgress,
        ])
        .commands(tauri_specta::collect_commands![
            list_active_tasks,
            list_task_history,
            list_ai_call_log_tasks,
            get_ai_call_logs,
            clear_ai_call_logs,
            get_app_log_tail,
            clear_app_log,
            list_profiles,
            list_stories,
            create_story,
            list_scene,
            load_story_page,
            get_story_clock,
            set_story_clock_driver,
            set_story_clock_paused,
            resolve_story_clock_gap,
            set_story_clock_cap,
            get_presence,
            set_presence,
            add_image,
            image_path,
            add_bookmark,
            remove_bookmark,
            list_bookmarks,
            list_diaries,
            memory_backfill_estimate,
            memory_backfill,
            edit_diary,
            pin_diary,
            pin_memory_line,
            close_open_item,
            add_memory_note,
            used_memory,
            list_open_items,
            chapters,
            split_chapter,
            rename_chapter,
            get_memory_profile,
            set_memory_profile,
            list_prompts,
            set_prompt_override,
            reset_prompt_override,
            write_diary_now,
            send,
            get_story_settings,
            update_story_settings,
            context_usage,
            list_regex_scripts,
            upsert_regex_script,
            delete_regex_script,
            preview_prompt,
            cancel,
            save_profile,
            delete_profile,
            list_trash,
            restore_trash,
            purge_trash,
            get_broken_refs,
            list_held_drafts,
            commit_held_draft,
            discard_held_draft,
            list_short_term_notes,
            save_short_term_note,
            list_world_tracker,
            save_world_fact,
            list_character_tracker,
            save_character_memory,
            suppress_memory_item,
            pin_memory_item,
            list_memory_arcs,
            edit_arc_block,
            edit_memory_item,
            crate::page_commands::files::start_asset_zip,
            crate::page_commands::files::cancel_asset_zip,
            get_budget_limits,
            set_budget_limits,
            list_plugins,
            set_plugin_enabled,
            crate::page_commands::get_lint_setting,
            crate::page_commands::update_lint_setting,
            edit_message,
            delete_message,
            set_message_hidden,
            delete_story,
            rename_story,
            pin_story,
            swipe_generate,
            regenerate,
            continue_last,
            choose_candidate,
            fork_at,
            list_branches,
            import_file,
            list_people,
            list_library,
            crate::page_commands::files::store_dropped_file,
            crate::page_commands::files::add_character_images_zip,
            crate::page_commands::files::import_file_path,
            crate::page_commands::preset::list_prompt_presets,
            crate::page_commands::preset::get_prompt_preset,
            crate::page_commands::preset::save_prompt_preset,
            crate::page_commands::preset::delete_prompt_preset,
            crate::page_commands::cast::list_character_cast,
            crate::page_commands::cast::get_cast_member,
            crate::page_commands::cast::upsert_cast_member,
            crate::page_commands::cast::reorder_cast_members,
            crate::page_commands::cast::delete_cast_member,
            crate::page_commands::cast::count_cast_phone_chats,
            crate::page_commands::cast::copy_cast_to_character,
            crate::page_commands::cast::copy_character_to_cast,
            crate::page_commands::cast::get_room_cast,
            crate::page_commands::cast::set_room_cast_off,
            crate::page_commands::cast::list_room_phone_cast,
            crate::page_commands::cast::list_cast_candidates,
            crate::page_commands::cast::import_cast_from_lorebook,
            crate::page_commands::get_all_characters,
            crate::page_commands::create_character,
            crate::page_commands::update_character,
            crate::page_commands::delete_character,
            crate::page_commands::toggle_favorite_character,
            crate::page_commands::set_character_avatar,
            crate::page_commands::set_character_cover,
            crate::page_commands::set_character_cover_position,
            crate::page_commands::add_character_profile_images,
            crate::page_commands::remove_character_profile_image,
            crate::page_commands::set_character_avatar_from_profile_image,
            crate::page_commands::list_character_images,
            crate::page_commands::add_character_images,
            crate::page_commands::update_character_image,
            crate::page_commands::delete_character_image,
            crate::page_commands::get_character_asset_version,
            crate::page_commands::set_character_asset_version,
            crate::page_commands::set_avatar_fit,
            crate::page_commands::get_all_personas,
            crate::page_commands::create_persona,
            crate::page_commands::update_persona,
            crate::page_commands::delete_persona,
            crate::page_commands::set_persona_avatar,
            crate::page_commands::copy_persona_to_character,
            crate::page_commands::copy_character_to_persona,
            crate::page_commands::get_persona_usage,
            crate::page_commands::get_character_stats,
            crate::page_commands::get_conv_settings,
            crate::page_commands::set_system_default_persona,
            crate::page_commands::list_all_images,
            crate::page_commands::import_gallery_images,
            crate::page_commands::delete_gallery_images,
            crate::page_commands::rename_gallery_image,
            crate::page_commands::set_image_tags,
            crate::page_commands::delete_generated_image,
            crate::page_commands::get_all_worldinfo_books,
            crate::page_commands::create_worldinfo_book,
            crate::page_commands::update_worldinfo_book,
            crate::page_commands::delete_worldinfo_book,
            crate::page_commands::get_worldinfo_entries,
            crate::page_commands::upsert_worldinfo_entry,
            crate::page_commands::delete_worldinfo_entry,
            crate::page_commands::worldinfo_entry_counts,
            crate::page_commands::get_app_setting,
            crate::page_commands::update_app_setting,
            crate::page_commands::set_typing_image,
            crate::page_commands::add_backgrounds,
            crate::page_commands::remove_background,
            crate::page_commands::get_theme_setting,
            crate::page_commands::update_theme_setting,
            crate::page_commands::get_theme_list,
            crate::page_commands::load_theme,
            crate::page_commands::save_theme,
            crate::page_commands::delete_theme,
        ])
}

pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>, path: &str) -> std::result::Result<(), String> {
    builder
        .export(
            specta_typescript::Typescript::default().header("// Generated from Rust Tauri commands. Do not edit.\n/* eslint-disable */"),
            path,
        )
        .map_err(|e| e.to_string())?;
    // Specta emits nullable command arguments as required, even when Tauri accepts omission.
    let bindings = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let bindings = bindings.replace("listRegexScripts: (scope: RegexScope | null,", "listRegexScripts: (scope?: RegexScope | null,");
    std::fs::write(path, bindings).map_err(|e| e.to_string())
}

#[test]
fn panel_bindings_allow_a_partial_patch_and_an_omitted_scope() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bindings.ts");
    export_bindings(&specta_builder(), path.to_str().unwrap()).unwrap();
    let ts = std::fs::read_to_string(path).unwrap();
    assert!(ts.contains("listRegexScripts: (scope?: RegexScope | null,"));
    assert!(ts.contains("upsertRegexScript: (script: RegexScriptInput_Deserialize,"));
    let patch = ts
        .split_once("export type StorySettingsPatch_Deserialize = {")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    for key in [
        "profile",
        "model",
        "preset",
        "persona",
        "memo",
        "authorNote",
        "authorNoteDepth",
        "lorebooks",
        "locks",
    ] {
        assert!(patch.contains(&format!("{key}?:")));
    }
}

pub fn setup(app: &mut tauri::App) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let app_data = app.path().app_data_dir()?;
    std::fs::create_dir_all(&app_data)?;
    std::fs::create_dir_all(crate::service::images::avatars_dir(&app_data))?;
    std::fs::create_dir_all(app_data.join("characters/covers"))?;
    std::fs::create_dir_all(app_data.join("backgrounds"))?;
    let images_dir = app_data.join("images");
    std::fs::create_dir_all(&images_dir)?;
    std::fs::create_dir_all(app_data.join("themes"))?;
    let db_path = app_data.join("sandcastle.db");
    let mut store = Store::open(&db_path)?;
    let _ = store.purge_due(chrono::Utc::now().timestamp());
    let db = Arc::new(Mutex::new(store));
    let task_db = Arc::new(Mutex::new(Store::open_secondary(&db_path)?));
    let tasks = TaskManager::with_task_db(db.clone(), task_db)?;
    app.manage(AppState {
        db,
        app_data,
        images_dir,
        tasks,
        app: app.handle().clone(),
        zip_jobs: Arc::default(),
    });
    Ok(())
}
