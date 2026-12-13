use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use story::{BudgetLimits, LibraryItem, Person, PluginSetting, ProviderProfile, Store};
use tauri::{Manager, State};

use crate::{
    error::{AppError, AppErrorResponse},
    service::{
        import::{self, Imported},
        secret_store::{api_key_name, SecretStore},
    },
    task::TaskManager,
};

type Result<T> = std::result::Result<T, AppErrorResponse>;

pub struct AppState {
    pub db: Arc<Mutex<Store>>,
    pub avatars_dir: PathBuf,
    pub tasks: TaskManager,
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
    tauri_specta::Builder::<tauri::Wry>::new().commands(tauri_specta::collect_commands![
        list_profiles,
        save_profile,
        delete_profile,
        get_budget_limits,
        set_budget_limits,
        list_plugins,
        set_plugin_enabled,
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
    let db = Arc::new(Mutex::new(Store::open(app_data.join("sandcastle.db"))?));
    let tasks = TaskManager::new(db.clone())?;
    app.manage(AppState { db, avatars_dir, tasks });
    Ok(())
}
