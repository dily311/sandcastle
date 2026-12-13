use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::Manager;
#[cfg(test)]
mod perf_tests;
pub mod state;
use state::LaunchMode;
mod adapter;
mod commands;
pub mod db;
pub mod error;
pub mod game;
pub mod models;
pub mod service;
use service::ai::AiService;
use service::chat::bookstore::*;
pub mod sys;
pub mod task;
use crate::{
    models::settings::{AppSetting, FeatureSetting, ThemeSetting},
    state::{AppState, WindowMode},
    sys::{
        settings::{BackendReady, SettingsState},
        themes::ThemeManager,
    },
};
use commands::{
    ai_notes::*, ai_service::*, cast::*, character_image::*, chat::*, community::*, conversation::*, convert::*, data::*, game_engine::*, game_manager::*,
    ghost::*, import::*, memory::*, memory_graph::*, phone::*, preset::*, proposals::*, quick_reply::*, regex::*, settings::*, slash::*, summary::*, sync::*,
    task::*,
};
use task::{TaskEventEmitter, TaskManager};

#[cfg(desktop)]
mod widget;
#[cfg(desktop)]
use crate::widget::{manager::WidgetManager, MouseTrackerState};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 프론트 바인딩(src/ipc/bindings.ts)은 Rust 커맨드/타입에서 생성된다 (디버그 빌드 실행 시 갱신)
    let specta = specta_builder();
    #[cfg(all(debug_assertions, desktop))]
    export_bindings(&specta, concat!(env!("CARGO_MANIFEST_DIR"), "/../src/ipc/bindings.ts")).expect("TypeScript 바인딩 생성 실패");

    let mut builder = tauri::Builder::default()
        // 플러그인 등록
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_dialog::init())
        // Android content:// 파일 열기·저장 (service/picked_file.rs)
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_store::Builder::new().build());
    // 캐릭터 그림 알림·누르면 그 대화로 (M73)
    #[cfg(target_os = "android")]
    {
        builder = builder.plugin(service::notify::android::plugin());
    }

    // 데스크탑에서만 실행될 기능 등록
    #[cfg(desktop)]
    {
        use crate::widget::MouseTrackerState;
        use tauri_plugin_autostart::MacosLauncher;
        use widget::WidgetInteractionState;

        builder = builder
            .plugin(tauri_plugin_window_state::Builder::default().build())
            .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--widget"])));
        builder = builder.manage(WidgetInteractionState::new()).manage(MouseTrackerState::new());
        builder = builder.invoke_handler(specta.invoke_handler());
    }
    // 모바일에서 실행될 기능 등록
    #[cfg(mobile)]
    {
        builder = builder.invoke_handler(specta.invoke_handler());
    }

    builder = builder.manage(BackendReady(std::sync::atomic::AtomicBool::new(false)));

    // setup
    builder = builder.setup(move |app| {
        // 1. DB 초기화용 핸들 및 비동기 처리
        let db_handle = app.handle().clone();
        let pool = tauri::async_runtime::block_on(async move {
            let app_data_dir = db_handle.path().app_data_dir().expect("app_data_dir 조회 실패");
            // 준비된 백업 복원이 있으면 DB를 열기 전에 파일을 교체한다
            // panic을 logs/panic.log에 남긴다 (1-D-6, 밖으로 보내지 않음)
            sys::panic_log::install(&app_data_dir);
            match service::data::backup::apply_pending_restore(&app_data_dir) {
                Ok(true) => eprintln!("[data] 백업 복원을 적용했습니다"),
                Ok(false) => {}
                Err(e) => eprintln!("[data] 백업 복원 실패: {e}"),
            }
            // 동기화 합치기 되돌리기 (2-E): 합치기 전 사본으로 DB·설정을 바꾼다 (설정을 읽기 전이라야 함)
            match service::data::sync_conflicts::apply_pending_rollback(&app_data_dir) {
                Ok(true) => eprintln!("[sync] 합치기 전 사본으로 되돌렸습니다"),
                Ok(false) => {}
                Err(e) => eprintln!("[sync] 되돌리기 실패: {e}"),
            }
            let pool = db::conn::init_pool(app_data_dir.clone()).await.expect("DB 초기화 실패");
            if let Err(e) = service::data::backup::finish_restore_fixups(&pool, &app_data_dir).await {
                eprintln!("[data] 복원 후 경로 보정 실패: {e}");
            }
            pool
        });

        // 2. AppState 초기화
        let app_handle = app.handle().clone();
        tauri::async_runtime::block_on(service::chat::bookstore::initialize(&pool))?;
        app.manage(BookRequests::default());
        sys::panic_log::attach(app_handle.clone());
        let launch_mode = LaunchMode::from_args();
        app.manage(AppState {
            db: pool.clone(),
            http_client: reqwest::Client::new(),
            active_archive: Mutex::new(None),
            active_runtime: tokio::sync::Mutex::new(None),
            ai_rate_limit: Mutex::new(HashMap::new()),
            window_mode: Mutex::new(WindowMode::Explore),
            launch_mode,
        });

        // 2-1. 전역 작업 관리자
        // - 각 Manager는 여기서 register_executor로 자기 Executor를 등록한다 (지금은 채팅 생성).
        // - 지난 실행에서 끝나지 못한 작업은 Interrupted로 표시해 두고, 프론트가
        //   get_recoverable_tasks로 받아 재개/포기를 묻는다.
        let task_manager = TaskManager::new(pool.clone(), Arc::new(TaskEventEmitter::new(app_handle.clone())));
        task_manager.register_executor(Arc::new(service::chat::chat_task::ChatTaskExecutor::new(app_handle.clone())));
        if let Err(e) = tauri::async_runtime::block_on(task_manager.recover_on_startup()) {
            eprintln!("[task] 작업 복구 실패: {e}");
        }
        app.manage(task_manager);

        // 2-2. AI 호출 서비스 (API 키·프로필·공급자 어댑터)
        app.manage(Arc::new(AiService::new(pool.clone(), reqwest::Client::new())));
        // 메모리 검색의 벡터 파일 (3-C, ADR-015): 경로만 들고 있다가 처음 쓸 때 연다 — 플러그인이 꺼져 있으면 열지 않음
        app.manage(Arc::new(service::memory::store::MemoryStore::new(
            app.path().app_data_dir().expect("App data dir not found").join("memory.db"),
        )));

        // 3. 앱 설정 로드
        let settings_handle = app.handle().clone();
        let mut app_setting = sys::settings::load::<AppSetting>(&settings_handle);
        service::notify::init_on_startup(&settings_handle);
        // AI 호출 기록 스위치 (5-E-20-6-7)
        service::ai::call_log::set_enabled(app_setting.ai_call_log);
        service::prompt::prompt_manager::set_world_info_config(app_setting.world_info.scan_depth, app_setting.world_info.max_recursion_depth);
        app.manage(SettingsState(Mutex::new(sys::settings::load::<ThemeSetting>(&settings_handle))));
        let mut features = sys::settings::load::<FeatureSetting>(&settings_handle);
        let mut plugin_setting = sys::settings::load::<models::settings::PluginSetting>(&settings_handle);
        if plugin_setting.prompts.phone_mode.import_phone_mode(&app_setting.phone_mode_prompt) && sys::settings::save(&settings_handle, &plugin_setting).is_ok()
        {
            app_setting.phone_mode_prompt = models::settings::DEFAULT_PHONE_MODE_PROMPT.into();
            let _ = sys::settings::save(&settings_handle, &app_setting);
        }
        app.manage(SettingsState(Mutex::new(app_setting)));
        // 옛 summary·memory_graph 플러그인 키를 통합 memory 플러그인 + mode로 정리
        let (feat_changed, plugin_changed) = sys::plugins::normalize(&mut features, &mut plugin_setting);
        if feat_changed {
            let _ = sys::settings::save(&settings_handle, &features);
        }
        if plugin_changed {
            let _ = sys::settings::save(&settings_handle, &plugin_setting);
        }
        service::chat::regex_processor::set_enabled(sys::plugins::enabled_in(&features, sys::plugins::id::REGEX));
        app.manage(SettingsState(Mutex::new(features)));
        // 사용자가 보존 기간을 골랐을 때만: 지난 작업·사용량 상세를 일별 합계로 정리 (1-A-4, 요금 없음)
        if let Some(days) = app.state::<SettingsState<AppSetting>>().0.lock().ok().and_then(|s| s.usage_retention_days) {
            let db = pool.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = service::budget::compact(&db, Some(days)).await {
                    eprintln!("[usage] 기록 정리 실패: {e}");
                }
            });
        }
        service::app_prompts::set(&plugin_setting.prompts);
        service::app_prompts::set_summary_language(&plugin_setting.memory.summary_language);
        service::memory::reference::set_options(&plugin_setting.memory);
        service::prompt::prompt_manager::set_phone_clock(
            plugin_setting.phone.custom_datetime_enabled,
            plugin_setting.phone.custom_date.clone(),
            plugin_setting.phone.custom_time.clone(),
        );
        app.manage(SettingsState(Mutex::new(plugin_setting)));
        // 선톡 확인 타이머 (5-A-7): "스케줄·선톡"이 켜져 있을 때만
        service::chat::proactive::start(&settings_handle);
        // 지연 답장 복구 (ADR-036 추가): 꺼져 있던 동안 예약된 답장 타이머·기한 지난 답장 처리
        service::chat::delayed_reply::restore_all(&settings_handle);
        // 창을 닫아도 선톡 받기 (데스크톱 5-A-9): 켜져 있으면 트레이
        #[cfg(desktop)]
        sys::tray::sync(&settings_handle);

        // 4. 테마 매니저 초기화
        let app_dir = app.path().app_data_dir().expect("App data dir not found");
        // 기본 테마는 앱(프론트)에 들어 있음. 이 폴더에는 사용자 테마만
        let theme_manager = ThemeManager::new(app_dir);

        app.manage(theme_manager);

        #[cfg(desktop)]
        {
            // 윈도우 초기 상태
            let main_window = app.get_webview_window("main").expect("main window not found");
            match launch_mode {
                LaunchMode::Normal => {
                    main_window.show()?;
                    main_window.set_focus()?;
                    // 위젯이 켜져 있으면 여기서 연다 (창은 백엔드만 연다)
                    let wanted = app
                        .try_state::<SettingsState<models::settings::FeatureSetting>>()
                        .and_then(|s| s.0.lock().ok().map(|f| f.widget_window_wanted()))
                        .unwrap_or(false);
                    if wanted {
                        let state = app.state::<MouseTrackerState>();
                        let _ = WidgetManager::open_widget(app.handle(), &state);
                    }
                }

                LaunchMode::Widget => {
                    main_window.destroy()?;
                    let state = app.state::<MouseTrackerState>();
                    let _ = WidgetManager::open_widget(app.handle(), &state);
                }
            }
        }

        // 백엔드 준비 완료
        app.state::<BackendReady>().0.store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    });

    // AI 답변의 HTML 코드 블록 (iframe, sys/html_view.rs)
    builder = builder.register_uri_scheme_protocol("htmlview", |ctx, req| {
        let allow_media = ctx
            .app_handle()
            .try_state::<SettingsState<AppSetting>>()
            .and_then(|s| s.0.lock().ok().map(|v| v.allow_external_media))
            .unwrap_or(false);
        sys::html_view::handle(req, allow_media)
    });

    // 커뮤니티 플러그인 코드 (iframe, service/community/runtime.rs). 도는 플러그인의 것만, 코어 플러그인이 켜져 있을 때만
    builder = builder.register_uri_scheme_protocol("plugin", |ctx, req| {
        if sys::plugins::require(ctx.app_handle(), sys::plugins::id::COMMUNITY).is_err() {
            service::community::runtime::stop_all();
        }
        service::community::runtime::handle(&req)
    });

    // game 에셋 서빙
    builder = builder.register_uri_scheme_protocol("game", |app, req| {
        let app_handle = app.app_handle();
        let app_dir = app_handle.path().app_data_dir().expect("App data dir not found");
        let games_root = app_dir.join("games");

        game::protocol::handle(&games_root, req)
    });

    // 실행
    builder
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| match event {
            // 앱이 앞으로 돌아옴: 멈춰 있던 동안의 선톡 확인을 한 번 따라잡거나, 떠날 때 멈춘 타이머를 다시 (5-A-6-1·4)
            #[cfg(mobile)]
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::Resumed,
                ..
            } => {
                service::chat::proactive::on_return(app);
                service::chat::delayed_reply::restore_all(app);
            }
            // Android onPause: 백그라운드 선톡이 켜져 있으면 미리 써 두고 타이머를 멈춘다 (5-A-6-4)
            #[cfg(mobile)]
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::Suspended,
                ..
            } => service::chat::proactive::on_leave(app),
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::Focused(true),
                ..
            } => {
                service::chat::proactive::on_return(app);
                service::chat::delayed_reply::restore_all(app);
            }
            // 데스크톱: "창을 닫아도 선톡 받기"가 켜져 있으면 메인 창을 닫을 때 끝내지 않고 트레이로 숨긴다 (5-A-9)
            #[cfg(desktop)]
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } if label == "main" && sys::tray::keep_running_on_close(app) => {
                api.prevent_close();
                if let Some(w) = tauri::Manager::get_webview_window(app, "main") {
                    let _ = w.hide();
                }
            }
            // 메인 창이 정말 닫히면 메신저·대화방 창도 닫아 앱이 예전처럼 끝난다 (5-I-4)
            #[cfg(desktop)]
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { .. },
                ..
            } if label == "main" => sys::windows::close_all(app),
            _ => {}
        })
}

/// 커맨드 이벤트 페이로드처럼 커맨드 시그니처에 안 나오지만 프론트가 알아야 하는 타입
fn with_event_types(b: tauri_specta::Builder<tauri::Wry>) -> tauri_specta::Builder<tauri::Wry> {
    b.typ::<task::TaskEvent>()
        .typ::<models::ai_service::DialogueDoneEvent>()
        .typ::<models::ai_service::StreamPayload>()
        .typ::<models::settings::FeatureSetting>()
        // 게임 오류의 details.reason (GAME_ACTION_BLOCKED)
        .typ::<error::BlockReason>()
        // 동기화·SillyTavern·파일 작업 진행률 (sync::progress, st::progress, job::progress)
        .typ::<commands::sync::SyncProgress>()
        .typ::<commands::import::StProgress>()
        .typ::<commands::data::JobProgressEvent>()
        // 커뮤니티 플러그인 프롬프트 요청 (user-plugin-prompt, 6-D-5)
        .typ::<service::community::prompt_hook::PromptHookRequest>()
        // 커스텀 알림음 재생 이벤트 (notify:play-sound)
        .typ::<service::notify::NotifySoundPayload>()
        .typ::<service::notify::NotifyOpen>()
        .typ::<models::widget::WidgetMascotNotifyPayload>()
        // 타임스탬프(밀리초)·개수는 2^53 안이라 number로 충분
        .dangerously_cast_bigints_to_number()
}

/// Rust 커맨드 목록 = 프론트 바인딩 목록. 커맨드를 추가하면 여기에도 넣는다.
#[cfg(desktop)]
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    use commands::widget::*;
    with_event_types(tauri_specta::Builder::<tauri::Wry>::new().commands(tauri_specta::collect_commands![
        book_load,
        book_action,
        book_cancel,
        // settings
        is_backend_ready,
        get_app_setting,
        update_app_setting,
        set_typing_image,
        set_notify_sound,
        get_feature_setting,
        update_feature_setting,
        get_theme_setting,
        update_theme_setting,
        add_backgrounds,
        remove_background,
        add_fonts,
        remove_font,
        upload_avatar_frame,
        get_conv_settings,
        set_system_default_persona,
        // theme
        get_theme_list,
        load_theme,
        save_theme,
        delete_theme,
        // ai
        get_models,
        test_message,
        chat_send,
        chat_regenerate,
        chat_continue,
        chat_cancel,
        list_phone_contacts,
        add_phone_contact,
        remove_phone_contact,
        set_phone_contact_status,
        list_chat_phone_contacts,
        add_chat_phone_contact,
        remove_chat_phone_contact,
        set_chat_phone_contact_status,
        open_chat_phone_conversation,
        create_phone_group,
        set_phone_group_members,
        set_chat_phone_proactive,
        export_sns_feed,
        import_sns_feed,
        export_phone_data,
        import_phone_data,
        reset_phone_data,
        get_character_talkativeness,
        set_character_talkativeness,
        set_phone_contact_proactive,
        get_phone_schedule,
        phone_schedule_statuses,
        get_proactive_check,
        set_proactive_skip,
        get_pending_proactive,
        cancel_pending_proactive,
        open_phone_window,
        open_chat_window,
        generate_phone_schedule,
        generate_cast_schedules,
        phone_schedule_has_prev,
        phone_schedule_overrides,
        restore_phone_schedule,
        set_phone_transfer_status,
        save_phone_capture,
        set_phone_schedule,
        phone_peek,
        phone_generate_profile,
        list_appointments,
        list_owner_appointments,
        save_appointment,
        delete_appointment,
        commands::sns::list_sns_posts,
        commands::sns::save_sns_post,
        commands::sns::delete_sns_post,
        commands::sns::set_sns_post_liked,
        commands::sns::save_sns_comment,
        commands::sns::delete_sns_comment,
        commands::sns::sns_refresh,
        commands::sns::sns_preview,
        commands::sns::sns_reply,
        commands::sns::sns_react,
        get_message_prompt,
        list_conversation_folders,
        create_conversation_folder,
        rename_conversation_folder,
        delete_conversation_folder,
        rename_conversation,
        set_conversation_pinned,
        set_conversation_read_mode,
        find_conversations_by_message,
        get_character_stats,
        move_conversation,
        set_conversation_options,
        duplicate_conversation,
        copy_conversation_as_chat,
        export_game_session,
        branch_conversation,
        timeline_transition,
        timeline_phone,
        patch_conversation_meta,
        delete_messages,
        store_dropped_file,
        context_usage,
        preview_prompt,
        display_messages,
        get_game_session_options,
        set_game_session_options,
        set_game_session_screen,
        game_context_usage,
        edit_game_message,
        regenerate_game_reply,
        export_conversation,
        // task
        get_task,
        list_active_tasks,
        get_ai_call_logs,
        list_ai_call_log_tasks,
        clear_ai_call_logs,
        get_recoverable_tasks,
        cancel_task,
        resume_task,
        dismiss_task,
        list_task_history,
        usage_summary,
        clear_usage,
        allow_budget_once,
        compact_usage,
        list_budget_status,
        upsert_budget_limit,
        get_provider_quota,
        get_model_price,
        take_budget_warnings,
        list_model_prices,
        upsert_model_price,
        delete_model_price,
        // regex
        list_regex_scripts,
        upsert_regex_script,
        delete_regex_script,
        preview_regex_script,
        // character images (chat/phone)
        list_character_images,
        add_character_images,
        add_character_images_zip,
        update_character_image,
        delete_character_image,
        set_conversation_images_enabled,
        get_character_asset_version,
        set_character_asset_version,
        get_character_var_defs,
        set_character_var_defs,
        get_character_status_template,
        set_character_status_template,
        // import
        import_sillytavern,
        detect_sillytavern,
        check_sillytavern_conflicts,
        import_sillytavern_data,
        apply_character_persona_mappings,
        export_sillytavern_data,
        export_preset_sillytavern,
        read_quick_reply_files,
        list_quick_reply_sets,
        upsert_quick_reply_set,
        toggle_quick_reply_set,
        delete_quick_reply_set,
        export_quick_reply_set,
        // data manager
        get_data_overview,
        delete_all_data,
        check_data,
        list_trash,
        // 커뮤니티 플러그인 (6-D)
        list_user_plugins,
        list_plugin_folders,
        switch_user_plugin_version,
        delete_user_plugin_version,
        preview_user_plugin,
        install_user_plugin,
        set_user_plugin_enabled,
        uninstall_user_plugin,
        start_user_plugins,
        stop_user_plugins,
        call_user_plugin,
        get_user_plugin_log,
        set_user_plugin_process_mode,
        apply_plugin_postprocess,
        revert_plugin_postprocess,
        revert_lint,
        get_memory_status,
        list_ai_notes,
        edit_ai_note,
        add_ai_note,
        pin_ai_note,
        move_ai_note,
        preview_memory_index,
        run_memory_index,
        search_memory,
        purge_memory,
        get_conversation_summary,
        set_conversation_summary,
        clear_conversation_summary,
        undo_conversation_summary,
        summarize_conversation_now,
        list_memory_graph_nodes,
        list_memory_graph_proposals,
        create_memory_graph_node,
        edit_memory_graph_node,
        undo_memory_graph_node,
        set_memory_graph_flags,
        clear_memory_graph_stale,
        tombstone_memory_graph_node,
        restore_memory_graph_node,
        reactivate_memory_graph_node,
        accept_memory_graph_proposal,
        reject_memory_graph_proposal,
        get_memory_summary_status,
        preview_memory_summary,
        run_memory_summary,
        reset_memory_summary,
        save_memory_rollup,
        save_memory_chunk_text,
        resummarize_memory_chunk,
        rewrite_memory_rollup,
        generate_memory_relations,
        undo_memory_rollup,
        list_memory_graph_revisions,
        revert_memory_graph_node,
        rebuild_memory_graph_index,
        ghostwrite,
        ghostwrite_cancel,
        slash_generate,
        slash_cancel,
        save_message_prompt,
        answer_plugin_prompt,
        set_user_plugin_ai_auto,
        get_user_plugin_settings,
        set_user_plugin_setting,
        // 고치기 제안 (6-D-3)
        list_change_proposals,
        apply_change_proposal,
        reject_change_proposal,
        revert_change_proposal,
        restore_trash_item,
        purge_trash_item,
        empty_trash,
        get_sync_status,
        set_sync_peer_excluded,
        set_device_name,
        set_sync_passphrase,
        export_sync_bundle,
        preview_sync_bundle,
        apply_sync_bundle,
        sync_now,
        list_sync_runs,
        list_sync_conflicts,
        resolve_sync_conflict,
        list_sync_backups,
        request_sync_rollback,
        cancel_sync_rollback,
        drive_status,
        drive_login,
        drive_logout,
        drive_use_token,
        get_panic_log,
        check_for_update,
        clear_panic_log,
        stage_picked_file,
        prepare_save_target,
        deliver_saved_file,
        delete_conversations,
        reassign_conversations_character,
        export_character_pack,
        check_character_pack_conflicts,
        import_character_pack,
        export_backup,
        prepare_restore,
        cancel_restore,
        get_pending_restore,
        restart_app,
        // prompt preset
        list_prompt_presets,
        get_prompt_preset,
        save_prompt_preset,
        delete_prompt_preset,
        // api_profile
        get_all_api_profile,
        create_api_profile,
        update_api_profile,
        add_api_profile_model,
        delete_api_profile,
        delete_api_key,
        has_api_key,
        get_vertex_key_info,
        // data
        get_all_characters,
        create_character,
        update_character,
        set_character_avatar,
        set_character_cover,
        set_character_cover_position,
        set_conversation_cover,
        add_character_profile_images,
        remove_character_profile_image,
        set_character_avatar_from_profile_image,
        set_avatar_fit,
        copy_character_to_persona,
        copy_persona_to_character,
        copy_character_to_game,
        copy_game_character_to_character,
        copy_game_to_character,
        toggle_favorite_character,
        delete_character,
        get_all_personas,
        create_persona,
        update_persona,
        delete_persona,
        set_persona_avatar,
        get_persona_usage,
        get_all_worldinfo_books,
        create_worldinfo_book,
        delete_worldinfo_book,
        get_worldinfo_entries,
        upsert_worldinfo_entry,
        delete_worldinfo_entry,
        list_character_cast,
        get_room_cast,
        get_cast_member,
        list_room_phone_cast,
        upsert_cast_member,
        reorder_cast_members,
        delete_cast_member,
        count_cast_phone_chats,
        copy_cast_to_character,
        copy_character_to_cast,
        set_room_cast_off,
        list_cast_candidates,
        import_cast_from_lorebook,
        update_worldinfo_book,
        worldinfo_entry_counts,
        set_conversation_worldinfo,
        export_worldinfo_book,
        export_character_card,
        get_all_conversations,
        get_conversation,
        create_conversation,
        delete_conversation,
        get_messages,
        append_message,
        update_message,
        set_message_persona,
        delete_message,
        // game_manager
        create_game,
        open_game,
        close_game,
        game_list,
        set_game_cover,
        list_templates,
        get_package_data,
        save_package,
        delete_game,
        check_game_import_conflicts,
        import_game,
        export_game,
        add_game_asset,
        remove_game_asset,
        refresh_story_plan,
        get_story_plan,
        stage_story_suggestion,
        // game_engine
        start_new_game,
        validate_game,
        continue_game,
        list_sessions,
        read_transcript,
        delete_sessions,
        dispatch_command,
        load_save,
        sys::html_view::register_html_view,
        service::notify::request_notify_permission,
        service::notify::test_notify,
        service::notify::set_notify_focus,
        sys::plugins::list_core_plugins,
        commands::plugins::get_plugin_setting,
        commands::plugins::update_plugin_setting,
        commands::plugins::translate_text,
        commands::plugins::translate_message,
        commands::plugins::get_cached_translations,
        commands::plugins::speak_text,
        commands::plugins::has_cached_speech,
        commands::plugins::generate_message_image,
        commands::plugins::generate_auto_image,
        commands::plugins::list_tts_voices,
        commands::plugins::list_generated_images,
        commands::plugins::delete_generated_image,
        commands::plugins::import_gallery_images,
        commands::plugins::list_all_images,
        commands::plugins::set_image_tags,
        commands::plugins::set_image_description,
        commands::plugins::delete_gallery_images,
        commands::plugins::rename_gallery_image,
        save_png_file,
        commands::plugins::default_app_prompts,
        commands::plugins::generate_image_from_prompt,
        read_current_transcript,
        list_turn_points,
        fork_at,
        save_write,
        save_list,
        npc_say,
        scene_say,
        // widget
        toggle_widget,
        is_autostart_enabled,
        set_autostart,
        update_interactive_regions,
        // widget::music
        get_select_folder_music_data,
        get_widget_music_settings,
        save_widget_music_settings,
        get_all_playlist,
        create_playlist,
        update_playlist,
        delete_playlist,
        get_playlist_entry,
        append_playlist_entry,
        remove_playlist_entry,
        update_music_meta,
        update_playlist_music_order,
        update_music_album_art_pos,
        set_album_art,
        // widget::mascot
        get_widget_mascot_settings,
        save_widget_mascot_settings,
        upload_widget_mascot_image,
        delete_widget_mascot_image,
        mascot_generate_reply,
        mascot_generate_peer_chat,
    ]))
}

#[cfg(mobile)]
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    with_event_types(tauri_specta::Builder::<tauri::Wry>::new().commands(tauri_specta::collect_commands![
        book_load,
        book_action,
        book_cancel,
        // settings
        is_backend_ready,
        get_app_setting,
        update_app_setting,
        set_typing_image,
        set_notify_sound,
        get_feature_setting,
        update_feature_setting,
        get_theme_setting,
        update_theme_setting,
        add_backgrounds,
        remove_background,
        add_fonts,
        remove_font,
        upload_avatar_frame,
        get_conv_settings,
        set_system_default_persona,
        // theme
        get_theme_list,
        load_theme,
        save_theme,
        delete_theme,
        // ai
        get_models,
        test_message,
        chat_send,
        chat_regenerate,
        chat_continue,
        chat_cancel,
        list_phone_contacts,
        add_phone_contact,
        remove_phone_contact,
        set_phone_contact_status,
        list_chat_phone_contacts,
        add_chat_phone_contact,
        remove_chat_phone_contact,
        set_chat_phone_contact_status,
        open_chat_phone_conversation,
        create_phone_group,
        set_phone_group_members,
        set_chat_phone_proactive,
        export_sns_feed,
        import_sns_feed,
        export_phone_data,
        import_phone_data,
        reset_phone_data,
        get_character_talkativeness,
        set_character_talkativeness,
        set_phone_contact_proactive,
        get_phone_schedule,
        phone_schedule_statuses,
        get_proactive_check,
        set_proactive_skip,
        get_pending_proactive,
        cancel_pending_proactive,
        open_phone_window,
        open_chat_window,
        generate_phone_schedule,
        generate_cast_schedules,
        phone_schedule_has_prev,
        phone_schedule_overrides,
        restore_phone_schedule,
        set_phone_transfer_status,
        save_phone_capture,
        set_phone_schedule,
        phone_peek,
        phone_generate_profile,
        list_appointments,
        list_owner_appointments,
        save_appointment,
        delete_appointment,
        commands::sns::list_sns_posts,
        commands::sns::save_sns_post,
        commands::sns::delete_sns_post,
        commands::sns::set_sns_post_liked,
        commands::sns::save_sns_comment,
        commands::sns::delete_sns_comment,
        commands::sns::sns_refresh,
        commands::sns::sns_preview,
        commands::sns::sns_reply,
        commands::sns::sns_react,
        get_message_prompt,
        list_conversation_folders,
        create_conversation_folder,
        rename_conversation_folder,
        delete_conversation_folder,
        rename_conversation,
        set_conversation_pinned,
        set_conversation_read_mode,
        find_conversations_by_message,
        get_character_stats,
        move_conversation,
        set_conversation_options,
        duplicate_conversation,
        copy_conversation_as_chat,
        export_game_session,
        branch_conversation,
        timeline_transition,
        timeline_phone,
        patch_conversation_meta,
        delete_messages,
        store_dropped_file,
        context_usage,
        preview_prompt,
        display_messages,
        get_game_session_options,
        set_game_session_options,
        set_game_session_screen,
        game_context_usage,
        edit_game_message,
        regenerate_game_reply,
        export_conversation,
        // task
        get_task,
        list_active_tasks,
        get_ai_call_logs,
        list_ai_call_log_tasks,
        clear_ai_call_logs,
        get_recoverable_tasks,
        cancel_task,
        resume_task,
        dismiss_task,
        list_task_history,
        usage_summary,
        clear_usage,
        allow_budget_once,
        compact_usage,
        list_budget_status,
        upsert_budget_limit,
        get_provider_quota,
        get_model_price,
        take_budget_warnings,
        list_model_prices,
        upsert_model_price,
        delete_model_price,
        // regex
        list_regex_scripts,
        upsert_regex_script,
        delete_regex_script,
        preview_regex_script,
        // character images (chat/phone)
        list_character_images,
        add_character_images,
        add_character_images_zip,
        update_character_image,
        delete_character_image,
        set_conversation_images_enabled,
        get_character_asset_version,
        set_character_asset_version,
        get_character_var_defs,
        set_character_var_defs,
        get_character_status_template,
        set_character_status_template,
        // import
        import_sillytavern,
        detect_sillytavern,
        check_sillytavern_conflicts,
        import_sillytavern_data,
        apply_character_persona_mappings,
        export_sillytavern_data,
        export_preset_sillytavern,
        read_quick_reply_files,
        list_quick_reply_sets,
        upsert_quick_reply_set,
        toggle_quick_reply_set,
        delete_quick_reply_set,
        export_quick_reply_set,
        // data manager
        get_data_overview,
        delete_all_data,
        check_data,
        list_trash,
        // 커뮤니티 플러그인 (6-D)
        list_user_plugins,
        list_plugin_folders,
        switch_user_plugin_version,
        delete_user_plugin_version,
        preview_user_plugin,
        install_user_plugin,
        set_user_plugin_enabled,
        uninstall_user_plugin,
        start_user_plugins,
        stop_user_plugins,
        call_user_plugin,
        get_user_plugin_log,
        set_user_plugin_process_mode,
        apply_plugin_postprocess,
        revert_plugin_postprocess,
        revert_lint,
        get_memory_status,
        list_ai_notes,
        edit_ai_note,
        add_ai_note,
        pin_ai_note,
        move_ai_note,
        preview_memory_index,
        run_memory_index,
        search_memory,
        purge_memory,
        get_conversation_summary,
        set_conversation_summary,
        clear_conversation_summary,
        undo_conversation_summary,
        summarize_conversation_now,
        list_memory_graph_nodes,
        list_memory_graph_proposals,
        create_memory_graph_node,
        edit_memory_graph_node,
        undo_memory_graph_node,
        set_memory_graph_flags,
        clear_memory_graph_stale,
        tombstone_memory_graph_node,
        restore_memory_graph_node,
        reactivate_memory_graph_node,
        accept_memory_graph_proposal,
        reject_memory_graph_proposal,
        get_memory_summary_status,
        preview_memory_summary,
        run_memory_summary,
        reset_memory_summary,
        save_memory_rollup,
        save_memory_chunk_text,
        resummarize_memory_chunk,
        rewrite_memory_rollup,
        generate_memory_relations,
        undo_memory_rollup,
        list_memory_graph_revisions,
        revert_memory_graph_node,
        rebuild_memory_graph_index,
        ghostwrite,
        ghostwrite_cancel,
        slash_generate,
        slash_cancel,
        save_message_prompt,
        answer_plugin_prompt,
        set_user_plugin_ai_auto,
        get_user_plugin_settings,
        set_user_plugin_setting,
        // 고치기 제안 (6-D-3)
        list_change_proposals,
        apply_change_proposal,
        reject_change_proposal,
        revert_change_proposal,
        restore_trash_item,
        purge_trash_item,
        empty_trash,
        get_sync_status,
        set_sync_peer_excluded,
        set_device_name,
        set_sync_passphrase,
        export_sync_bundle,
        preview_sync_bundle,
        apply_sync_bundle,
        sync_now,
        list_sync_runs,
        list_sync_conflicts,
        resolve_sync_conflict,
        list_sync_backups,
        request_sync_rollback,
        cancel_sync_rollback,
        drive_status,
        drive_login,
        drive_logout,
        drive_use_token,
        get_panic_log,
        check_for_update,
        clear_panic_log,
        stage_picked_file,
        prepare_save_target,
        deliver_saved_file,
        delete_conversations,
        reassign_conversations_character,
        export_character_pack,
        check_character_pack_conflicts,
        import_character_pack,
        export_backup,
        prepare_restore,
        cancel_restore,
        get_pending_restore,
        restart_app,
        // prompt preset
        list_prompt_presets,
        get_prompt_preset,
        save_prompt_preset,
        delete_prompt_preset,
        // api_profile
        get_all_api_profile,
        create_api_profile,
        update_api_profile,
        add_api_profile_model,
        delete_api_profile,
        delete_api_key,
        has_api_key,
        get_vertex_key_info,
        // data
        get_all_characters,
        create_character,
        update_character,
        set_character_avatar,
        set_character_cover,
        set_character_cover_position,
        set_conversation_cover,
        add_character_profile_images,
        remove_character_profile_image,
        set_character_avatar_from_profile_image,
        set_avatar_fit,
        copy_character_to_persona,
        copy_persona_to_character,
        copy_character_to_game,
        copy_game_character_to_character,
        copy_game_to_character,
        toggle_favorite_character,
        delete_character,
        get_all_personas,
        create_persona,
        update_persona,
        delete_persona,
        set_persona_avatar,
        get_persona_usage,
        get_all_worldinfo_books,
        create_worldinfo_book,
        delete_worldinfo_book,
        get_worldinfo_entries,
        upsert_worldinfo_entry,
        delete_worldinfo_entry,
        list_character_cast,
        get_room_cast,
        get_cast_member,
        list_room_phone_cast,
        upsert_cast_member,
        reorder_cast_members,
        delete_cast_member,
        count_cast_phone_chats,
        copy_cast_to_character,
        copy_character_to_cast,
        set_room_cast_off,
        list_cast_candidates,
        import_cast_from_lorebook,
        update_worldinfo_book,
        worldinfo_entry_counts,
        set_conversation_worldinfo,
        export_worldinfo_book,
        export_character_card,
        get_all_conversations,
        get_conversation,
        create_conversation,
        delete_conversation,
        get_messages,
        append_message,
        update_message,
        set_message_persona,
        delete_message,
        // game_manager
        create_game,
        open_game,
        close_game,
        game_list,
        set_game_cover,
        list_templates,
        get_package_data,
        save_package,
        delete_game,
        check_game_import_conflicts,
        import_game,
        export_game,
        add_game_asset,
        remove_game_asset,
        refresh_story_plan,
        get_story_plan,
        stage_story_suggestion,
        // game_engine
        start_new_game,
        validate_game,
        continue_game,
        list_sessions,
        read_transcript,
        delete_sessions,
        dispatch_command,
        load_save,
        sys::html_view::register_html_view,
        service::notify::request_notify_permission,
        service::notify::test_notify,
        service::notify::set_notify_focus,
        sys::plugins::list_core_plugins,
        commands::plugins::get_plugin_setting,
        commands::plugins::update_plugin_setting,
        commands::plugins::translate_text,
        commands::plugins::translate_message,
        commands::plugins::get_cached_translations,
        commands::plugins::speak_text,
        commands::plugins::has_cached_speech,
        commands::plugins::generate_message_image,
        commands::plugins::generate_auto_image,
        commands::plugins::list_tts_voices,
        commands::plugins::list_generated_images,
        commands::plugins::delete_generated_image,
        commands::plugins::import_gallery_images,
        commands::plugins::list_all_images,
        commands::plugins::set_image_tags,
        commands::plugins::set_image_description,
        commands::plugins::delete_gallery_images,
        commands::plugins::rename_gallery_image,
        save_png_file,
        commands::plugins::default_app_prompts,
        commands::plugins::generate_image_from_prompt,
        read_current_transcript,
        list_turn_points,
        fork_at,
        save_write,
        save_list,
        npc_say,
        scene_say,
    ]))
}

/// TypeScript 바인딩 파일 생성 (`cargo run --bin export-bindings`로도 갱신 가능)
pub fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>, path: &str) -> Result<(), String> {
    builder
        .export(
            specta_typescript::Typescript::default()
                .header("// 이 파일은 Rust 커맨드에서 자동 생성됩니다 (src-tauri/src/lib.rs specta_builder). 직접 고치지 마세요.\n/* eslint-disable */"),
            path,
        )
        .map_err(|e| e.to_string())
}
