//! 고급 기억 자동 요약·추출 훅 (5-P-9, ADR-042, plans/memory-merge-plan.md P3).
//!
//! - `service/summary/hooks.rs`와 동일한 원칙: 응답이 저장된 뒤 백그라운드(`run_by = auto`)로 실행한다.
//! - **Lazy Init**: `memory_graph` 플러그인이 켜져 있고 사용자가 `auto_extract = true`를 명시적으로 켠 경우에만 동작한다.
//! - 확정됐고 아직 요약되지 않은 메시지가 `summary_every`(N)개 미만이면 태스크 생성·API 호출을 하지 않는다.
//! - 동일 대화 중복 실행은 `IN_FLIGHT` 가드로 차단하며, 실패하면 그 대화는 N개가 더 쌓일 때까지 다시 시도하지 않는다.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
};

use tauri::{AppHandle, Manager};

use crate::{
    models::{conversation::Conversation, settings::PluginSetting},
    service::{
        ai::AiService,
        memory::store::MemoryStore,
        memory_graph::{extract, summarize},
    },
    state::AppState,
    sys::{plugins, settings::SettingsState},
    task::{CreateTaskRequest, TaskManager, TaskOwner, TaskType},
};

/// 한 번 깨어났을 때 처리하는 최대 조각 수 (밀린 게 많으면 다음 응답 뒤에 이어서)
const MAX_CHUNKS_PER_RUN: usize = 3;

static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// 실패한 대화 → 실패 때의 미처리 메시지 수 (N개가 더 쌓일 때까지 다시 시도하지 않음)
static FAILED_AT: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

struct Guard(String);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut set) = IN_FLIGHT.lock() {
            set.remove(&self.0);
        }
    }
}

/// 실패 뒤 다시 시도해도 되는가 (순수 함수)
pub fn retry_allowed(failed_at: Option<usize>, pending: usize, every: usize) -> bool {
    failed_at.is_none_or(|f| pending >= f + every)
}

/// 이 대화의 요약·추출 API (기억 그래프 설정 → 대화 → 앱 기본)
pub fn profile_for(cfg_profile: Option<&str>, conv: &Conversation, fallback: &str) -> String {
    cfg_profile
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| conv.api_profile_id.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| fallback.to_string())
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
    let profile_id = profile_for(mg_cfg.api_profile_id.as_deref(), conv, fallback_api_profile_id);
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

        // 쌓인 게 N개 미만이면 작업/API 호출 없이 조용히 종료 (엿보기·memoryOff 대화는 여기서 걸러짐)
        if extract::load_conversation_context(&state.db, &conv_id).await.is_err() {
            return;
        }
        let Ok(st) = summarize::status(&state.db, &conv_id, &mg_cfg).await else {
            return;
        };
        let every = mg_cfg.summary_every();
        let pending = st.pending as usize;
        if pending < every {
            return;
        }
        let failed = FAILED_AT.lock().ok().and_then(|m| m.get(&conv_id).copied());
        if !retry_allowed(failed, pending, every) {
            return;
        }

        let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &preset).await;
        let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::System, extract::FEATURE, "고급 기억 자동 요약·추출", true).owner_ref(&conv_id);
        let run_id = conv_id.clone();
        let res = tasks
            .run_inline(job, |cancel| async move {
                let rc = summarize::RunCtx {
                    db: &state.db,
                    store: &store,
                    ai: &ai,
                    profile_id: &profile_id,
                    cfg: &mg_cfg,
                    mem_cfg: &mem_cfg,
                    story_now: story_now.as_deref(),
                    preset: &preset_prompts,
                    context_limit: limit,
                };
                summarize::run_all(&rc, &run_id, every, MAX_CHUNKS_PER_RUN, &cancel, |_| {}).await
            })
            .await;
        match res {
            Ok(r) if r.summary_missing == 0 => {
                if let Ok(mut m) = FAILED_AT.lock() {
                    m.remove(&conv_id);
                }
            }
            other => {
                if let Err(e) = &other {
                    eprintln!("[memory_graph] 자동 요약·추출 실패: {e}");
                }
                if let Ok(mut m) = FAILED_AT.lock() {
                    m.insert(conv_id.clone(), pending);
                }
            }
        }
    });
}
