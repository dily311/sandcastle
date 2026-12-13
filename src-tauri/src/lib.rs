pub mod adapter;
pub mod commands;
pub mod error;
pub mod models;
pub mod page_commands;
pub mod service;
pub mod task;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let specta = commands::specta_builder();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(specta.invoke_handler())
        .setup(commands::setup)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    commands::specta_builder()
}

pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>, path: &str) -> std::result::Result<(), String> {
    commands::export_bindings(builder, path)
}
