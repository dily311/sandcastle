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
/// 실패한 대화 → (실패 때의 미처리 메시지 수, 이유). N개가 더 쌓일 때까지 다시 시도하지 않고, 이유는 메모리 탭에 보인다 (M84)
static FAILED_AT: LazyLock<Mutex<HashMap<String, (usize, String)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// 이 대화의 마지막 자동 요약 실패 (메모리 탭 표시용)
pub fn last_failure(conversation_id: &str, pending: usize, every: usize) -> Option<summarize::AutoFailure> {
    let (at, reason) = FAILED_AT.lock().ok()?.get(conversation_id).cloned()?;
    Some(summarize::AutoFailure {
        reason,
        retry_after: (at + every).saturating_sub(pending) as u32,
    })
}

/// 직접 실행이 성공하면 실패 표시를 지운다
pub fn clear_failure(conversation_id: &str) {
    if let Ok(mut m) = FAILED_AT.lock() {
        m.remove(conversation_id);
    }
}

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

/// 이 대화의 요약·추출 (API, 모델). API는 기억 그래프 설정 → 대화 → 앱 기본 순.
/// 모델은 기억 그래프 설정의 모델 → 그 API에서 고른 모델(대화에 고정한 모델, 앱 기본 API면 앱에서 고른 모델) → None(그 API의 기본 모델).
/// 고른 모델을 빼먹으면 기본 모델이 비어 있는 프로필(예: Vertex)은 모델 이름 없이 불려 404가 난다 (`chat_manager::game_model`과 같은 규칙).
pub fn route_for(
    cfg_profile: Option<&str>,
    cfg_model: &str,
    conv_api: Option<&str>,
    conv_model: Option<&str>,
    global_api: &str,
    global_model: Option<&str>,
) -> (String, Option<String>) {
    let picked = |m: Option<&str>| m.map(str::trim).filter(|m| !m.is_empty()).map(str::to_string);
    let own = picked(Some(cfg_model));
    let conv_api = conv_api.filter(|s| !s.trim().is_empty());
    let (api, model) = match (cfg_profile.filter(|s| !s.trim().is_empty()), conv_api) {
        (Some(p), _) => (
            p.to_string(),
            own.or_else(|| if conv_api == Some(p) { picked(conv_model) } else { None })
                .or_else(|| if p == global_api { picked(global_model) } else { None }),
        ),
        (None, Some(c)) => (
            c.to_string(),
            own.or_else(|| picked(conv_model))
                .or_else(|| if c == global_api { picked(global_model) } else { None }),
        ),
        (None, None) => (global_api.to_string(), own.or_else(|| picked(global_model))),
    };
    (api, model)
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
    let global_model = app
        .try_state::<SettingsState<crate::models::settings::AppSetting>>()
        .and_then(|s| s.0.lock().ok().and_then(|a| a.selected_model.clone()));
    let (profile_id, model) = route_for(
        mg_cfg.api_profile_id.as_deref(),
        &mg_cfg.model,
        conv.api_profile_id.as_deref(),
        conv.model.as_deref(),
        fallback_api_profile_id,
        global_model.as_deref(),
    );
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
        let failed = FAILED_AT.lock().ok().and_then(|m| m.get(&conv_id).map(|f| f.0));
        if !retry_allowed(failed, pending, every) {
            return;
        }

        let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &preset).await;
        let regex = crate::service::chat::regex_processor::RegexProcessor::for_conversation(&state.db, &conv_id, Some(&preset))
            .await
            .ok();
        let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::System, extract::FEATURE, "고급 기억 자동 요약·추출", true).owner_ref(&conv_id);
        let run_id = conv_id.clone();
        let notify_app = app.clone();
        let res = tasks
            .run_inline(job, |cancel| async move {
                let rc = summarize::RunCtx {
                    db: &state.db,
                    store: &store,
                    ai: &ai,
                    profile_id: &profile_id,
                    model: model.as_deref(),
                    cfg: &mg_cfg,
                    mem_cfg: &mem_cfg,
                    story_now: story_now.as_deref(),
                    preset: &preset_prompts,
                    context_limit: limit,
                    translate_to: summarize::translate_target(&notify_app, &mg_cfg),
                    regex: regex.as_ref(),
                };
                summarize::run_all(&rc, &run_id, every, MAX_CHUNKS_PER_RUN, &cancel, |r| {
                    crate::service::memory::chapters::notify(&notify_app, &run_id, r.chapters_added as usize)
                })
                .await
            })
            .await;
        let reason = match &res {
            Ok(r) if r.summary_missing == 0 => None,
            Ok(_) => Some(String::new()),
            Err(e) => {
                eprintln!("[memory_graph] 자동 요약·추출 실패: {e}");
                Some(e.to_string())
            }
        };
        match reason {
            None => clear_failure(&conv_id),
            Some(reason) => {
                if let Ok(mut m) = FAILED_AT.lock() {
                    m.insert(conv_id.clone(), (pending, reason));
                }
            }
        }
    });
}
