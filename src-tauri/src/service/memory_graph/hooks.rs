//! 기억 그래프 자동 추출 훅 (5-P-9, ADR-042).
//!
//! - `service/summary/hooks.rs`와 동일한 원칙: 응답이 저장된 뒤 백그라운드(`run_by = auto`)로 실행한다.
//! - **Lazy Init**: `memory_graph` 플러그인이 켜져 있고 사용자가 `auto_extract = true`를 명시적으로 켠 경우에만 동작한다.
//! - 미추출 확정 메시지가 `AUTO_EXTRACT_MIN_MESSAGES`(6개) 미만이면 태스크 생성·API 호출을 하지 않는다.
//! - 동일 대화 중복 실행은 `IN_FLIGHT` 가드로 차단하며 실패 시 무음 자동 재시도를 하지 않는다.

use std::{
    collections::HashSet,
    sync::{Arc, LazyLock, Mutex},
};

use tauri::{AppHandle, Manager};

use crate::{
    models::{conversation::Conversation, settings::PluginSetting},
    service::{ai::AiService, app_prompts::PresetPrompts, memory::store::MemoryStore, memory_graph::extract},
    state::AppState,
    sys::{plugins, settings::SettingsState},
    task::{CreateTaskRequest, TaskManager, TaskOwner, TaskType},
};

/// 자동 추출을 트리거하는 최소 미추출 확정 메시지 수 (매 턴 API 호출 방지)
pub const AUTO_EXTRACT_MIN_MESSAGES: usize = 6;

static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

struct Guard(String);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut set) = IN_FLIGHT.lock() {
            set.remove(&self.0);
        }
    }
}

/// 채팅 턴 저장 완료 직후 호출 (스트리밍을 늦추지 않도록 백그라운드에서 조건 확인 후 실행).
pub fn after_response(app: &AppHandle, conv: &Conversation, fallback_api_profile_id: &str, preset_id: &str) {
    if !plugins::is_enabled(app, plugins::id::MEMORY_GRAPH) {
        return;
    }
    let Some((mg_cfg, mem_cfg, story_now)) = app.try_state::<SettingsState<PluginSetting>>().and_then(|s| {
        s.0.lock().ok().map(|p| {
            let story = if p.phone.custom_datetime_enabled {
                Some(format!("{} {}", p.phone.custom_date, p.phone.custom_time).trim().to_string()).filter(|t| !t.is_empty())
            } else {
                None
            };
            (p.memory_graph.clone(), p.memory.clone(), story)
        })
    }) else {
        return;
    };
    if !mg_cfg.auto_extract {
        return;
    }

    let profile_id = mg_cfg
        .api_profile_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| conv.api_profile_id.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| fallback_api_profile_id.to_string());
    if profile_id.trim().is_empty() {
        return;
    }

    {
        let Ok(mut set) = IN_FLIGHT.lock() else { return };
        if !set.insert(conv.id.clone()) {
            return;
        }
    }

    let (app, conv_id, preset) = (app.clone(), conv.id.clone(), preset_id.to_string());
    tauri::async_runtime::spawn(async move {
        let _guard = Guard(conv_id.clone());
        let state = app.state::<AppState>();
        let ai = app.state::<Arc<AiService>>();
        let tasks = app.state::<Arc<TaskManager>>();
        let store = app.state::<Arc<MemoryStore>>();

        // 확정된 미추출 메시지가 임계치 미만이면 작업/API 호출 없이 조용히 종료
        let Ok(ctx) = extract::load_conversation_context(&state.db, &conv_id).await else {
            return;
        };
        let Ok((batch, _)) = extract::select_extractable_messages(&state.db, &ctx, mg_cfg.confirm_tail, false).await else {
            return;
        };
        if batch.len() < AUTO_EXTRACT_MIN_MESSAGES {
            return;
        }

        let preset_prompts = PresetPrompts::load(&state.db, &preset).await;
        let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::System, extract::FEATURE, "기억 그래프 자동 추출", true).owner_ref(&conv_id);
        let res = tasks
            .run_inline(job, |cancel| async move {
                extract::run_extract(
                    &state.db,
                    &store,
                    &ai,
                    &profile_id,
                    &mg_cfg,
                    &mem_cfg,
                    &conv_id,
                    false,
                    story_now.as_deref(),
                    &preset_prompts,
                    &cancel,
                )
                .await
            })
            .await;
        if let Err(e) = res {
            eprintln!("[memory_graph] 자동 추출 실패: {e}");
        }
    });
}
