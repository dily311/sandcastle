pub mod archive_commands;
pub mod archive_contract;
pub mod cards_commands;
pub mod cards_contract;
pub mod contract;
pub mod convert;
pub mod extras_commands;
pub mod extras_contract;
pub mod host_commands;
pub mod host_contract;
pub mod link_commands;
pub mod link_contract;
pub mod media_commands;
pub mod media_contract;
pub mod notify_commands;
pub mod notify_contract;
pub mod pages_commands;
pub mod pages_contract;
pub mod phase1_commands;
pub mod phase1_contract;
mod phase1_convert;
pub mod phase2_commands;
pub mod phase2_contract;
pub mod phase3_commands;
pub mod phase3_contract;
pub mod phase4_commands;
pub mod phase4_contract;
pub mod phase5_commands;
pub mod phase5_contract;
pub mod phase6_commands;
pub mod phase6_contract;
pub mod phone_commands;
pub mod phone_contract;
pub mod prices_commands;
pub mod prices_contract;
pub mod scripts_commands;
pub mod scripts_contract;
pub mod stage12_commands;
pub mod stage12_contract;
pub mod variables_commands;
pub mod variables_contract;

use std::sync::{atomic::Ordering, Arc};

use task_core::{TaskCoreError, TaskManager};
use tauri::State;
use tauri_specta::{collect_commands, collect_events, Builder};

use crate::{diag::panic_log, AppState};
pub use archive_commands::*;
pub use archive_contract::*;
pub use cards_commands::*;
pub use cards_contract::*;
pub use contract::*;
pub use extras_commands::*;
pub use extras_contract::*;
pub use host_commands::*;
pub use host_contract::*;
pub use link_commands::*;
pub use link_contract::*;
pub use media_commands::*;
pub use media_contract::*;
pub use notify_commands::*;
pub use notify_contract::*;
pub use pages_commands::*;
pub use pages_contract::*;
pub use phase1_commands::*;
pub use phase1_contract::*;
pub use phase2_commands::*;
pub use phase2_contract::*;
pub use phase3_commands::*;
pub use phase3_contract::*;
pub use phase4_commands::*;
pub use phase4_contract::*;
pub use phase5_commands::*;
pub use phase5_contract::*;
pub use phase6_commands::*;
pub use phase6_contract::*;
pub use phone_commands::*;
pub use phone_contract::*;
pub use prices_commands::*;
pub use prices_contract::*;
pub use scripts_commands::*;
pub use scripts_contract::*;
pub use stage12_commands::*;
pub use stage12_contract::*;
pub use variables_commands::*;
pub use variables_contract::*;

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            // Phase 0 commands (frozen)
            health_v1,
            task_submit_v1,
            task_cancel_v1,
            task_resume_v1,
            task_dismiss_v1,
            task_snapshot_v1,
            task_revision_v1,
            diag_tail_v1,
            diag_report_frontend_error_v1,
            diag_heartbeat_v1,
            // Phase 1 Story & CoW commands
            story_create_person_v1,
            story_list_people_v1,
            story_create_v1,
            story_list_v1,
            story_append_event_v1,
            story_mutate_event_v1,
            story_fork_v1,
            story_timeline_v1,
            story_search_v1,
            story_set_clock_v1,
            story_soft_delete_v1,
            // Phase 1 Memory commands
            memory_upsert_short_term_v1,
            memory_upsert_world_fact_v1,
            memory_upsert_belief_v1,
            memory_list_v1,
            memory_mutate_item_v1,
            // Phase 1 Provider, Secret & Budget commands
            provider_upsert_profile_v1,
            provider_list_profiles_v1,
            provider_set_secret_v1,
            provider_get_budget_v1,
            provider_set_budget_policy_v1,
            provider_plan_context_v1,
            // Phase 2 Vertical Generation & Vertex AI commands
            generate_start_v1,
            generate_list_held_drafts_v1,
            generate_resolve_held_draft_v1,
            story_pending_drafts_v1,
            story_ack_draft_v1,
            story_eligible_partial_replies_v1,
            accept_partial_reply_v1,
            generate_list_cache_diagnostics_v1,
            provider_list_models_v1,
            // Phase 3 Library, Tavern, Regex/Lint, Swipe & Prompt Preview commands
            tavern_import_v1,
            library_list_v1,
            library_upsert_v1,
            library_delete_v1,
            story_bind_library_v1,
            story_get_library_binding_v1,
            story_create_with_greeting_v1,
            story_select_swipe_v1,
            library_preview_regex_v1,
            generate_preview_prompt_v1,
            // Phase 4 3-Layer Memory Extraction, Witness-Isolated Compression & Recall commands
            memory_extract_start_v1,
            memory_compress_start_v1,
            memory_upsert_character_memory_v1,
            memory_list_character_memories_v1,
            memory_list_summaries_v1,
            memory_get_used_for_event_v1,
            memory_get_watermark_v1,
            memory_recall_preview_v1,
            // Phase 5 Multi-Surface Channels, Era Skins, ReadView & Proactive Schedule commands
            surface_set_era_v1,
            surface_upsert_thread_v1,
            surface_list_threads_v1,
            surface_handoff_to_scene_v1,
            read_view_get_v1,
            read_annotation_upsert_v1,
            read_progress_set_v1,
            schedule_upsert_routine_v1,
            schedule_get_proactive_policy_v1,
            schedule_set_proactive_policy_v1,
            schedule_evaluate_and_enqueue_v1,
            schedule_list_events_v1,
            schedule_cancel_event_v1,
            // Phase 6 E2EE Two-Device Sync, Blobs & Unified Backup/Restore commands
            sync_get_status_v1,
            sync_configure_v1,
            sync_start_v1,
            sync_list_conflicts_v1,
            sync_resolve_conflict_v1,
            blob_put_v1,
            blob_get_v1,
            blob_list_images_v1,
            backup_export_v1,
            backup_inspect_v1,
            backup_restore_v1,
            // Notification & Disguise Mode (일코모드) commands
            notify_get_settings_v1,
            notify_set_settings_v1,
            notify_set_focus_v1,
            notify_request_permission_v1,
            notify_send_test_v1,
            // Extended v3 backend commands (Global Search, Trash, Export, Cast, SNS Feed, Chapters)
            story_search_global_v1,
            trash_list_v1,
            trash_restore_v1,
            trash_purge_v1,
            tavern_export_character_v1,
            tavern_export_lorebook_v1,
            tavern_export_bundle_v1,
            tavern_import_archive_v1,
            tavern_export_archive_v1,
            assets_import_zip_v1,
            file_stage_v1,
            file_out_v1,
            file_read_v1,
            sticker_pack_import_v1,
            font_import_v1,
            story_variables_v1,
            story_variable_history_v1,
            status_panel_preview_v1,
            regex_detect_status_panels_v1,
            regex_analyze_status_panel_v1,
            regex_convert_to_status_panel_v1,
            story_variables_set_v1,
            user_script_list_v1,
            user_script_upsert_v1,
            user_script_delete_v1,
            user_script_set_approval_v1,
            user_script_set_story_pause_v1,
            user_script_list_runs_v1,
            user_script_test_run_v1,
            user_script_run_manual_v1,
            user_script_before_send_v1,
            send_user_message_v1,
            provider_model_catalog_v1,
            provider_model_price_v1,
            provider_set_model_price_v1,
            story_previews_v1,
            story_lengths_v1,
            story_casts_v1,
            story_cards_render_v1,
            host_get_v1,
            host_cast_upsert_v1,
            host_cast_reorder_v1,
            host_cast_remove_v1,
            host_cast_copy_v1,
            host_cast_from_lorebook_v1,
            story_start_v1,
            scene_absent_get_v1,
            scene_absent_set_v1,
            story_render_entries_v1,
            tokens_count_v1,
            story_cards_list_v1,
            story_card_preview_v1,
            html_view_v1,
            translate_v1,
            speech_v1,
            image_generate_v1,
            image_prompt_v1,
            chapter_summarize_v1,
            aside_generate_v1,
            routine_generate_v1,
            people_page_v1,
            library_page_v1,
            story_page_v1,
            story_outline_v1,
            story_position_v1,
            story_pictures_v1,
            story_delete_events_v1,
            phone_owners_v1,
            phone_profile_generate_v1,
            thread_clear_v1,
            thread_export_v1,
            outreach_look_v1,
            story_list_cast_v1,
            story_add_cast_member_v1,
            story_remove_cast_member_v1,
            surface_sns_post_v1,
            surface_sns_comment_v1,
            surface_sns_react_v1,
            surface_sns_list_feed_v1,
            chapter_list_v1,
            chapter_split_v1,
            chapter_rename_v1,
            chapter_delete_v1,
            chapter_auto_split_v1,
            // Stage 1 & Stage 2 completeness commands (CRUD, Pagination, Swipes, Delayed Reply,
            // Generation Modes, OAuth2 PKCE, App Settings, Chat JSONL IO, Assets, Slash Commands)
            story_update_person_v1,
            story_update_v1,
            person_set_assets_v1,
            story_set_assets_v1,
            provider_delete_profile_v1,
            surface_get_era_v1,
            surface_mark_thread_read_v1,
            read_annotation_delete_v1,
            schedule_list_routines_v1,
            schedule_delete_routine_v1,
            story_timeline_page_v1,
            story_list_swipes_v1,
            schedule_delayed_reply_v1,
            generate_action_v1,
            sync_oauth_start_v1,
            sync_oauth_complete_v1,
            app_settings_get_v1,
            app_settings_set_v1,
            prompt_formats_v1,
            data_reset_all_v1,
            device_link_status_v1,
            device_link_start_host_v1,
            device_link_stop_host_v1,
            device_link_create_pairing_v1,
            device_link_cancel_pairing_v1,
            device_link_approve_browser_v1,
            device_link_reject_browser_v1,
            device_link_revoke_peer_v1,
            device_link_pair_qr_v1,
            device_link_pair_manual_v1,
            device_link_forget_host_v1,
            device_link_ping_host_v1,
            device_link_transfer_status_v1,
            device_link_start_download_transfer_v1,
            device_link_start_upload_transfer_v1,
            device_link_cancel_transfer_v1,
            device_link_approve_upload_restore_v1,
            device_link_reject_upload_restore_v1,
            device_link_request_secrets_download_v1,
            device_link_upload_secrets_v1,
            device_link_approve_secrets_grant_v1,
            device_link_approve_secrets_upload_v1,
            device_link_reject_secrets_grant_v1,
            device_link_reject_secrets_upload_v1,
            tavern_import_chat_jsonl_v1,
            tavern_export_chat_jsonl_v1,
            slash_list_commands_v1,
            slash_execute_v1,
        ])
        .events(collect_events![TaskEventV1, ArchiveProgressV1])
        .typ::<GenerateOutcomePayloadV1>()
        .typ::<GenerateActionOutcomePayloadV1>()
        .typ::<MemoryExtractOutcomePayloadV1>()
        .typ::<MemoryCompressOutcomePayloadV1>()
        .typ::<ProactiveDeliverOutcomePayloadV1>()
        .typ::<SyncRunOutcomePayloadV1>()
        .typ::<NotifyOpenPayloadV1>()
}

pub fn export_bindings(path: &str) -> Result<(), String> {
    let builder = specta_builder();
    builder
        .export(specta_typescript::Typescript::default(), path)
        .map_err(|err| format!("failed to export TypeScript bindings to {path}: {err}"))
}

/// What the caller last saw of who may see what, as decimal strings.
pub(crate) fn fence(epoch: Option<String>, generation: Option<String>) -> Result<story_core::VisibilityFence, IpcErrorV1> {
    Ok(story_core::VisibilityFence {
        visibility_epoch: epoch.map(phase1_commands::decimal).transpose()?,
        restore_generation: generation.map(phase1_commands::decimal).transpose()?,
    })
}

fn require_engine(state: &AppState) -> Result<Arc<TaskManager>, IpcErrorV1> {
    state.engine().ok_or_else(|| {
        let phase = state.lifecycle.current_state();
        IpcErrorV1::engine_unavailable(format!("Task engine unavailable (state={phase:?})"))
    })
}

fn map_and_track_degraded(state: &AppState, err: TaskCoreError) -> IpcErrorV1 {
    if let TaskCoreError::Degraded(ref reason) = err {
        state.lifecycle.enter_degraded(reason.clone());
        state.lifecycle.logger.error("task", format!("Task engine entered Degraded: {reason}"));
    }
    convert::map_error(err)
}

#[tauri::command]
#[specta::specta]
pub fn health_v1(state: State<'_, AppState>) -> HealthSnapshotV1 {
    let meta = state.lifecycle.snapshot_meta();
    let build_profile = if cfg!(debug_assertions) { "debug" } else { "release" };

    #[cfg(target_os = "windows")]
    let (webview_version, webview_process_failures) = (
        state
            .lifecycle
            .webview_telemetry
            .runtime_version
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        state.lifecycle.webview_telemetry.process_failed_count.load(Ordering::SeqCst),
    );
    #[cfg(target_os = "android")]
    let (webview_version, webview_process_failures) = (std::env::var("SANDCASTLE_V3_ANDROID_WEBVIEW_VERSION").ok(), 0);
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let (webview_version, webview_process_failures) = (None, 0);

    let (active_workers, pending_count, available_permits, leaked_workers) = if let Some(engine) = state.engine() {
        let stats = engine.health_stats_sync();
        if let Some(reason) = stats.degraded_reason {
            state.lifecycle.enter_degraded(reason);
        }
        (stats.active_workers, stats.pending_count, stats.available_permits, stats.leaked_workers)
    } else {
        (0, 0, 0, 0)
    };

    HealthSnapshotV1 {
        lifecycle_state: state.lifecycle.current_state(),
        pid: std::process::id(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        build_profile: build_profile.to_owned(),
        database_id: meta.database_id,
        session_id: meta.session_id,
        previous_session_unclean: meta.previous_session_unclean,
        sqlite_version: meta.sqlite_version,
        pragmas_verified: meta.pragmas_verified,
        webview_version,
        webview_process_failures,
        active_workers,
        pending_count,
        available_permits,
        leaked_workers,
        frontend_mount_count: state.lifecycle.frontend_mount_count.load(Ordering::SeqCst),
        last_heartbeat_ms: state.lifecycle.last_heartbeat_ms.load(Ordering::Relaxed).to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn task_submit_v1(state: State<'_, AppState>, request_id: String, spec: FakeTaskSpecV1) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let core_spec = convert::to_core_spec(spec);
    let res = match state.store.get() {
        Some(store) => crate::generation::task_envelope::submit_fake(store, &engine, request_id, core_spec).await,
        None => engine.submit_fake(request_id, core_spec).await,
    }
    .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(TaskSubmitResultV1 {
        task: convert::from_task(res.task),
        deduplicated: res.deduplicated,
    })
}

/// One task as the person as played now may see it.
async fn seen_task(store: &crate::story_store::StoryStore, task: task_core::TaskRecord) -> TaskRecordV1 {
    let access = store.task_access(vec![task.clone()]).await;
    let seen = access.get(&task.id).cloned().unwrap_or(convert::TaskAccess {
        effective_story_id: None,
        open: !task.scope_key.starts_with("story:"),
        keep: None,
    });
    convert::from_task_seen(task, &seen)
}

async fn task_operation(state: &AppState) -> Option<crate::story_store::StoryStore> {
    Some(state.store.get()?.operation().await)
}

async fn guard_task_transition(
    store: Option<&crate::story_store::StoryStore>,
    engine: &TaskManager,
    id: &str,
) -> Result<Option<tokio::sync::OwnedMutexGuard<()>>, IpcErrorV1> {
    match store {
        Some(store) => crate::generation::guard_transition(store, engine, id).await.map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn task_cancel_v1(state: State<'_, AppState>, task_id: String, expected_version: String) -> Result<CancelOutcomeV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let operation = task_operation(&state).await;
    let _guard = guard_task_transition(operation.as_ref(), &engine, &task_id).await?;
    let outcome = engine.cancel(&task_id, ver).await.map_err(|err| map_and_track_degraded(&state, err))?;
    if let (Some(store), task_core::CancelOutcome::Cancelled { task, .. }) = (operation.as_ref(), &outcome) {
        crate::generation::proactive::cancelled(store, task).await?;
    }
    let mut out = convert::from_cancel_outcome(outcome.clone());
    if let Some(store) = &operation {
        let task = match &outcome {
            task_core::CancelOutcome::Cancelled { task, .. }
            | task_core::CancelOutcome::AlreadyTerminal { task, .. }
            | task_core::CancelOutcome::AlreadyInterrupted { task } => Some(task.clone()),
            _ => None,
        };
        if let Some(task) = task {
            let seen = seen_task(store, task).await;
            match &mut out {
                CancelOutcomeV1::Cancelled { task } | CancelOutcomeV1::AlreadyTerminal { task, .. } | CancelOutcomeV1::AlreadyInterrupted { task } => {
                    *task = seen
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub async fn task_resume_v1(state: State<'_, AppState>, task_id: String, expected_version: String, acknowledge_risk: bool) -> Result<TaskRecordV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let operation = task_operation(&state).await;
    if let Some(store) = &operation {
        let generating = engine
            .get_task(&task_id)
            .await
            .map_err(|err| map_and_track_degraded(&state, err))?
            .is_some_and(|t| crate::generation::frontier::GENERATION_TYPES.contains(&t.task_type.as_str()));
        if generating {
            let task = crate::generation::frontier::resume(store, &engine, &task_id, ver, acknowledge_risk).await?;
            return Ok(seen_task(store, task).await);
        }
    }
    let _guard = guard_task_transition(operation.as_ref(), &engine, &task_id).await?;
    if let Some(store) = &operation {
        crate::generation::task_envelope::verify_resume(store, &engine, &task_id).await?;
    }
    let task = engine
        .resume(&task_id, ver, acknowledge_risk)
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    match &operation {
        Some(store) => Ok(seen_task(store, task).await),
        None => Ok(convert::from_task(task)),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn task_dismiss_v1(state: State<'_, AppState>, task_id: String, expected_version: String) -> Result<TaskRecordV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let operation = task_operation(&state).await;
    let _guard = guard_task_transition(operation.as_ref(), &engine, &task_id).await?;
    let task = engine.dismiss(&task_id, ver).await.map_err(|err| map_and_track_degraded(&state, err))?;
    if let Some(store) = &operation {
        crate::generation::proactive::cancelled(store, &task).await?;
        return Ok(seen_task(store, task).await);
    }
    Ok(convert::from_task(task))
}

#[tauri::command]
#[specta::specta]
pub async fn task_snapshot_v1(state: State<'_, AppState>) -> Result<TaskSnapshotV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let snap = engine.snapshot().await.map_err(|err| map_and_track_degraded(&state, err))?;
    let session_id = state.lifecycle.snapshot_meta().session_id.unwrap_or_default();
    let Some(store) = state.store.get() else {
        return Ok(convert::from_snapshot(snap, session_id));
    };
    let epoch = store.refresh_visibility_epoch().await;
    let access = store.task_access(snap.tasks.clone()).await;
    Ok(convert::from_snapshot_seen(snap, session_id, &access, epoch))
}

#[tauri::command]
#[specta::specta]
pub async fn task_revision_v1(state: State<'_, AppState>) -> Result<RevisionSnapshotV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let rev = engine.revision().await.map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(convert::from_revision(rev))
}

#[tauri::command]
#[specta::specta]
pub fn diag_tail_v1(state: State<'_, AppState>, limit: u32) -> DiagTailV1 {
    let entries = state.lifecycle.logger.tail(limit as usize);
    let panic_count = panic_log::read_recent(&state.app_data_dir, 100).len() as u32;
    DiagTailV1 {
        entries,
        log_path: state.lifecycle.logger.log_path(),
        panic_count,
    }
}

#[tauri::command]
#[specta::specta]
pub fn diag_report_frontend_error_v1(state: State<'_, AppState>, entry: FrontendErrorV1) {
    let detail = match entry.stack {
        Some(ref s) if !s.is_empty() => format!("{}: {} | {}", entry.kind, entry.message, s),
        _ => format!("{}: {}", entry.kind, entry.message),
    };
    state.lifecycle.logger.error("frontend", detail);
}

#[tauri::command]
#[specta::specta]
pub fn diag_heartbeat_v1(state: State<'_, AppState>, mounted: Option<bool>) {
    state.lifecycle.record_heartbeat();
    if mounted == Some(true) {
        let count = state.lifecycle.record_frontend_mount();
        state.lifecycle.logger.info("frontend", format!("Frontend mounted (count={count})"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_bindings_match_exported_contract() {
        let dir = tempfile::tempdir().unwrap();
        let generated_path = dir.path().join("bindings.ts");
        export_bindings(generated_path.to_str().unwrap()).unwrap();
        let generated = std::fs::read_to_string(&generated_path).unwrap().replace("\r\n", "\n");
        let committed_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts");
        let committed = std::fs::read_to_string(&committed_path)
            .expect("src/lib/bindings.ts must exist; run `cargo run --bin export-bindings`")
            .replace("\r\n", "\n");
        assert_eq!(
            generated, committed,
            "src/lib/bindings.ts drifted from Rust contract; re-run `cargo run --bin export-bindings`"
        );
    }

    #[test]
    fn golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase0-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _ready: HealthSnapshotV1 = serde_json::from_value(root["healthStates"]["ready"].clone()).unwrap();
        let _init_fail: HealthSnapshotV1 = serde_json::from_value(root["healthStates"]["initializationFailed"].clone()).unwrap();
        let _degraded: HealthSnapshotV1 = serde_json::from_value(root["healthStates"]["degraded"].clone()).unwrap();
        let _snapshot: TaskSnapshotV1 = serde_json::from_value(root["snapshot"].clone()).unwrap();
        let _vc: CancelOutcomeV1 = serde_json::from_value(root["cancelOutcomes"]["versionConflict"].clone()).unwrap();
        let _nf: CancelOutcomeV1 = serde_json::from_value(root["cancelOutcomes"]["notFound"].clone()).unwrap();
        let _e1: IpcErrorV1 = serde_json::from_value(root["errors"]["idempotencyConflict"].clone()).unwrap();
        let _e2: IpcErrorV1 = serde_json::from_value(root["errors"]["riskAckRequired"].clone()).unwrap();
        let _e3: IpcErrorV1 = serde_json::from_value(root["errors"]["engineUnavailable"].clone()).unwrap();
        let _events: Vec<TaskEventV1> = serde_json::from_value(root["events"].clone()).unwrap();
    }

    #[test]
    fn phase1_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase1-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase1 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _people: Vec<PersonRecordV1> = serde_json::from_value(root["people"].clone()).unwrap();
        let _stories: Vec<StoryRecordV1> = serde_json::from_value(root["stories"].clone()).unwrap();
        let _timeline: StoryTimelineV1 = serde_json::from_value(root["timeline"].clone()).unwrap();
        let _mem_single: MemorySnapshotV1 = serde_json::from_value(root["memorySingleSpeaker"].clone()).unwrap();
        let _mem_group: MemorySnapshotV1 = serde_json::from_value(root["memoryGroupFiltered"].clone()).unwrap();
        assert!(_mem_group.beliefs.is_empty(), "group_secret_filter fixture must have empty raw beliefs");
        assert!(
            !_mem_group.shared_beliefs.is_empty(),
            "group_secret_filter fixture must include sharedBeliefs projection"
        );
        let _mut_res: MemoryMutationResultV1 = serde_json::from_value(root["memoryMutationResult"].clone()).unwrap();
        let _profiles: Vec<ProviderProfileV1> = serde_json::from_value(root["providerProfiles"].clone()).unwrap();
        let _budget: BudgetSnapshotV1 = serde_json::from_value(root["budgetSnapshot"].clone()).unwrap();
        let _plan: ContextPlanResultV1 = serde_json::from_value(root["contextPlan"].clone()).unwrap();
        let _err_store: IpcErrorV1 = serde_json::from_value(root["errors"]["storyStoreUnavailable"].clone()).unwrap();
        let _err_ctx: IpcErrorV1 = serde_json::from_value(root["errors"]["contextLimitExceeded"].clone()).unwrap();
        let _err_budget: IpcErrorV1 = serde_json::from_value(root["errors"]["budgetExceeded"].clone()).unwrap();
        let _err_paid: IpcErrorV1 = serde_json::from_value(root["errors"]["paidCallDisabled"].clone()).unwrap();
        let _err_fork: IpcErrorV1 = serde_json::from_value(root["errors"]["forkSeqOutOfRange"].clone()).unwrap();
    }

    #[test]
    fn phase2_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase2-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase2 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _start: StartGenerateInputV1 = serde_json::from_value(root["startInput"].clone()).unwrap();
        let _vprof: ProviderProfileV1 = serde_json::from_value(root["vertexProfile"].clone()).unwrap();
        let _models: Vec<String> = serde_json::from_value(root["models"].clone()).unwrap();
        let _c: GenerateOutcomePayloadV1 = serde_json::from_value(root["outcomes"]["committed"].clone()).unwrap();
        let _h: GenerateOutcomePayloadV1 = serde_json::from_value(root["outcomes"]["heldDraft"].clone()).unwrap();
        let _drafts: Vec<HeldDraftV1> = serde_json::from_value(root["heldDrafts"].clone()).unwrap();
        let _resolved: ResolveHeldDraftResultV1 = serde_json::from_value(root["resolveResult"].clone()).unwrap();
        let _diags: Vec<CacheDiagnosticV1> = serde_json::from_value(root["cacheDiagnostics"].clone()).unwrap();
        for key in [
            "secretMissing",
            "modelUnpriced",
            "providerAuthFailed",
            "providerHttpError",
            "providerStreamError",
            "heldDraftNotFound",
            "heldDraftAlreadyResolved",
        ] {
            let _err: IpcErrorV1 = serde_json::from_value(root["errors"][key].clone()).unwrap();
        }
    }

    #[test]
    fn phase3_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase3-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase3 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _items: Vec<LibraryItemV1> = serde_json::from_value(root["libraryItems"].clone()).unwrap();
        let _upsert: UpsertLibraryItemInputV1 = serde_json::from_value(root["upsertInput"].clone()).unwrap();
        let _import_in: TavernImportInputV1 = serde_json::from_value(root["tavernImportInput"].clone()).unwrap();
        let _import_res: TavernImportResultV1 = serde_json::from_value(root["tavernImportResult"].clone()).unwrap();
        let _bind_in: BindStoryLibraryInputV1 = serde_json::from_value(root["bindInput"].clone()).unwrap();
        let _binding: StoryLibraryBindingV1 = serde_json::from_value(root["storyBinding"].clone()).unwrap();
        let _greet_in: CreateStoryWithGreetingInputV1 = serde_json::from_value(root["createWithGreetingInput"].clone()).unwrap();
        let _regex_in: RegexPreviewInputV1 = serde_json::from_value(root["regexPreviewInput"].clone()).unwrap();
        let _regex_res: RegexPreviewResultV1 = serde_json::from_value(root["regexPreviewResult"].clone()).unwrap();
        let _preview: PromptPreviewV1 = serde_json::from_value(root["promptPreview"].clone()).unwrap();
        for key in ["tavernParseError", "libraryItemNotFound", "swipeNotFound"] {
            let _err: IpcErrorV1 = serde_json::from_value(root["errors"][key].clone()).unwrap();
        }
    }

    #[test]
    fn phase4_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase4-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase4 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _ext_in: StartMemoryExtractInputV1 = serde_json::from_value(root["extractInput"].clone()).unwrap();
        let _cmp_in: StartMemoryCompressInputV1 = serde_json::from_value(root["compressInput"].clone()).unwrap();
        let _cm_in: UpsertCharacterMemoryInputV1 = serde_json::from_value(root["upsertCharacterMemoryInput"].clone()).unwrap();
        let _cms: Vec<CharacterMemoryV1> = serde_json::from_value(root["characterMemories"].clone()).unwrap();
        let _sums: MemorySummariesV1 = serde_json::from_value(root["summaries"].clone()).unwrap();
        let _used: Vec<UsedMemoryRefV1> = serde_json::from_value(root["usedMemories"].clone()).unwrap();
        let _wm: MemoryWatermarkV1 = serde_json::from_value(root["watermark"].clone()).unwrap();
        let _rec_in: MemoryRecallPreviewInputV1 = serde_json::from_value(root["recallPreviewInput"].clone()).unwrap();
        let _rec: MemoryRecallPreviewV1 = serde_json::from_value(root["recallPreview"].clone()).unwrap();
        let _ext_out: MemoryExtractOutcomePayloadV1 = serde_json::from_value(root["extractOutcome"].clone()).unwrap();
        let _cmp_out: MemoryCompressOutcomePayloadV1 = serde_json::from_value(root["compressOutcome"].clone()).unwrap();
        for key in ["memoryExtractParseError", "memorySourceChanged", "memoryNothingToCompress"] {
            let _err: IpcErrorV1 = serde_json::from_value(root["errors"][key].clone()).unwrap();
        }
    }

    #[test]
    fn phase5_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase5-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase5 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _era_in: SetStoryEraInputV1 = serde_json::from_value(root["setEraInput"].clone()).unwrap();
        let _era: StoryEraSettingsV1 = serde_json::from_value(root["eraSettings"].clone()).unwrap();
        let _thread_in: UpsertThreadInputV1 = serde_json::from_value(root["upsertThreadInput"].clone()).unwrap();
        let _threads: Vec<StoryThreadV1> = serde_json::from_value(root["threads"].clone()).unwrap();
        let _handoff_in: SceneHandoffInputV1 = serde_json::from_value(root["handoffInput"].clone()).unwrap();
        let _handoff_res: SceneHandoffResultV1 = serde_json::from_value(root["handoffResult"].clone()).unwrap();
        let _rv_q: ReadViewQueryV1 = serde_json::from_value(root["readViewQuery"].clone()).unwrap();
        let _rv: ReadViewSnapshotV1 = serde_json::from_value(root["readView"].clone()).unwrap();
        let _ann_in: UpsertReadAnnotationInputV1 = serde_json::from_value(root["upsertAnnotationInput"].clone()).unwrap();
        let _ann: ReadAnnotationV1 = serde_json::from_value(root["annotation"].clone()).unwrap();
        let _prog_in: SetReadProgressInputV1 = serde_json::from_value(root["setProgressInput"].clone()).unwrap();
        let _prog: ReadProgressV1 = serde_json::from_value(root["progress"].clone()).unwrap();
        let _rout_in: UpsertRoutineInputV1 = serde_json::from_value(root["upsertRoutineInput"].clone()).unwrap();
        let _rout: CharacterRoutineV1 = serde_json::from_value(root["routine"].clone()).unwrap();
        let _pol_in: SetProactivePolicyInputV1 = serde_json::from_value(root["setPolicyInput"].clone()).unwrap();
        let _pol: ProactivePolicyV1 = serde_json::from_value(root["policy"].clone()).unwrap();
        let _eval_in: EvaluateProactiveInputV1 = serde_json::from_value(root["evaluateInput"].clone()).unwrap();
        let _eval_res: ProactiveEvalResultV1 = serde_json::from_value(root["evaluateResult"].clone()).unwrap();
        let _ev: ScheduledEventV1 = serde_json::from_value(root["scheduledEvent"].clone()).unwrap();
        let _out: ProactiveDeliverOutcomePayloadV1 = serde_json::from_value(root["deliverOutcome"].clone()).unwrap();
        for key in ["threadNotFound", "scheduledEventNotFound"] {
            let _err: IpcErrorV1 = serde_json::from_value(root["errors"][key].clone()).unwrap();
        }
    }

    #[test]
    fn phase6_golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plans/contracts/phase6-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("phase6 golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _status: SyncStatusV1 = serde_json::from_value(root["syncStatus"].clone()).unwrap();
        let _cfg_in: SyncConfigureInputV1 = serde_json::from_value(root["configureInput"].clone()).unwrap();
        let _start_in: SyncStartInputV1 = serde_json::from_value(root["startInput"].clone()).unwrap();
        let _outcome: SyncRunOutcomePayloadV1 = serde_json::from_value(root["runOutcome"].clone()).unwrap();
        let _list_in: SyncListConflictsInputV1 = serde_json::from_value(root["listConflictsInput"].clone()).unwrap();
        let _conflicts: Vec<SyncMergeRecordV1> = serde_json::from_value(root["conflicts"].clone()).unwrap();
        let _res_in: SyncResolveConflictInputV1 = serde_json::from_value(root["resolveConflictInput"].clone()).unwrap();
        let _blob_put: BlobPutInputV1 = serde_json::from_value(root["blobPutInput"].clone()).unwrap();
        let _blob_rec: BlobRecordV1 = serde_json::from_value(root["blobRecord"].clone()).unwrap();
        let _blob_get: BlobGetInputV1 = serde_json::from_value(root["blobGetInput"].clone()).unwrap();
        let _blob_data: BlobDataV1 = serde_json::from_value(root["blobData"].clone()).unwrap();
        let _exp_in: BackupExportInputV1 = serde_json::from_value(root["backupExportInput"].clone()).unwrap();
        let _exp_res: BackupExportResultV1 = serde_json::from_value(root["backupExportResult"].clone()).unwrap();
        let _insp_in: BackupInspectInputV1 = serde_json::from_value(root["backupInspectInput"].clone()).unwrap();
        let _manifest: BackupManifestV1 = serde_json::from_value(root["backupManifest"].clone()).unwrap();
        let _rest_in: BackupRestoreInputV1 = serde_json::from_value(root["backupRestoreInput"].clone()).unwrap();
        let _rest_res: BackupRestoreResultV1 = serde_json::from_value(root["backupRestoreResult"].clone()).unwrap();
        for key in [
            "syncNotConfigured",
            "syncRemoteNotInitialized",
            "syncPassphraseMismatch",
            "syncConflictNotFound",
            "blobNotFound",
            "backupPassphraseRequired",
            "restoreBlockedActiveTasks",
        ] {
            let _err: IpcErrorV1 = serde_json::from_value(root["errors"][key].clone()).unwrap();
        }
    }
}
