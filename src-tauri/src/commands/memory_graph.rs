//! 구조화 기억 그래프 커맨드 (5-P-2, 5-P-7, 5-P-8, 5-P-9, ADR-042).
//!
//! - 조회·편집·승격·삭제·복원·재활성화·제안 수락/거절은 플러그인이 꺼져 있어도 열려 있다(데이터 통제권 보장, `commands/summary.rs`와 동일).
//! - 유료 AI 추출(`extract_memory_graph_now`)만 코어 플러그인 `memory_graph` 활성화를 요구하며 `TaskManager::run_inline` (`run_by = user`)으로 실행한다.
//! - 삭제·복원·재활성화·편집·제안 수락 직후 무비용 메타데이터 Outbox(`flush_metadata_outbox`)를 best-effort 즉시 반영한다.

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    error::{AppError, Result},
    models::settings::{AppSetting, PluginSetting},
    service::{
        ai::AiService,
        app_prompts::PresetPrompts,
        memory::{self, store::MemoryStore},
        memory_graph::{
            extract::{self, ExtractReport},
            summarize::{self, SummaryChunk, SummaryPreview, SummaryRunReport, SummaryStatus},
            repo::{self, CreateNodeInput, EditNodeInput},
            sync_index, ConfidenceLevel, ExtractCursor, MemoryFrame, MemoryNode, MemoryProposal, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin,
            PromotionState, RestoreConflictPolicy, TombstoneReason,
        },
    },
    state::AppState,
    sys::{plugins, settings::SettingsState},
    task::{CreateTaskRequest, TaskManager, TaskOwner, TaskType},
};

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ManualMemoryNodeInput {
    pub conversation_id: String,
    pub frame: MemoryFrame,
    #[serde(rename = "type")]
    pub node_type: MemoryType,
    #[serde(default)]
    pub subject_type: Option<MemorySubjectType>,
    pub content: String,
    pub keywords: Vec<String>,
    pub importance: f64,
    pub pinned: bool,
    pub locked: bool,
    #[serde(default)]
    pub valid_from_real: Option<i64>,
    #[serde(default)]
    pub valid_until_real: Option<i64>,
    #[serde(default)]
    pub valid_from_story: Option<String>,
    #[serde(default)]
    pub valid_until_story: Option<String>,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EditMemoryNodeRequest {
    pub node_id: String,
    pub expected_rev: i64,
    pub content: String,
    #[serde(default, rename = "type")]
    pub node_type: Option<MemoryType>,
    #[serde(default)]
    pub subject_type: Option<MemorySubjectType>,
    pub keywords: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
    #[serde(default)]
    pub update_validity: bool,
    #[serde(default)]
    pub valid_from_real: Option<i64>,
    #[serde(default)]
    pub valid_until_real: Option<i64>,
    #[serde(default)]
    pub valid_from_story: Option<String>,
    #[serde(default)]
    pub valid_until_story: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_nodes(
    state: State<'_, AppState>,
    conversation_id: String,
    lifecycle: Option<NodeLifecycle>,
    promotion: Option<PromotionState>,
    frame: Option<MemoryFrame>,
    subject_type: Option<MemorySubjectType>,
) -> Result<Vec<MemoryNode>> {
    // 현재 대화 로컬 + phoneLink 상대 shared + (폰/연결 활성 시) phone.sns 노드까지 함께 노출 (5-P-9 3.5)
    repo::list_visible_nodes_for_conversation(&state.db, &conversation_id, lifecycle, promotion, frame, subject_type).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_proposals(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<MemoryProposal>> {
    repo::list_pending_proposals_for_conversation(&state.db, &conversation_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_memory_graph_cursor(state: State<'_, AppState>, conversation_id: String) -> Result<Option<ExtractCursor>> {
    let ctx = extract::load_conversation_context(&state.db, &conversation_id).await?;
    repo::get_cursor(&state.db, ctx.scope, &ctx.conversation_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn create_memory_graph_node(state: State<'_, AppState>, input: ManualMemoryNodeInput) -> Result<MemoryNode> {
    let ctx = extract::load_conversation_context(&state.db, &input.conversation_id).await?;
    let latest_seq: Option<i64> = sqlx::query_scalar("SELECT MAX(seq) FROM messages WHERE conversation_id = ?")
        .bind(&ctx.conversation_id)
        .fetch_one(&state.db)
        .await?;
    repo::create_node(
        &state.db,
        CreateNodeInput {
            character_id: ctx.character_id,
            persona_id: ctx.persona_id,
            conversation_id: Some(ctx.conversation_id),
            game_session_id: None,
            origin_scope: ctx.scope,
            frame: input.frame,
            dedupe_key: None,
            promotion: PromotionState::Local,
            node_type: input.node_type,
            subject_type: input.subject_type.unwrap_or(MemorySubjectType::Unknown),
            content: input.content,
            keywords: input.keywords,
            source_refs: vec![],
            created_source_seq: latest_seq,
            importance: input.importance,
            confidence_level: ConfidenceLevel::User,
            valid_from_real: input.valid_from_real.or_else(|| Some(chrono::Utc::now().timestamp_millis())),
            valid_until_real: input.valid_until_real,
            valid_from_story: input.valid_from_story.filter(|s| !s.trim().is_empty()),
            valid_until_story: input.valid_until_story.filter(|s| !s.trim().is_empty()),
            expires_at_real: None,
            decay: 0.0,
            pinned: input.pinned,
            locked: input.locked,
            origin: NodeOrigin::User,
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn edit_memory_graph_node(state: State<'_, AppState>, store: State<'_, Arc<MemoryStore>>, request: EditMemoryNodeRequest) -> Result<MemoryNode> {
    let updated = repo::edit_node(
        &state.db,
        EditNodeInput {
            node_id: request.node_id,
            expected_rev: request.expected_rev,
            content: request.content,
            node_type: request.node_type,
            subject_type: request.subject_type,
            keywords: request.keywords,
            pinned: request.pinned,
            locked: request.locked,
            update_validity: request.update_validity,
            valid_from_real: request.valid_from_real,
            valid_until_real: request.valid_until_real,
            valid_from_story: request.valid_from_story.filter(|s| !s.trim().is_empty()),
            valid_until_story: request.valid_until_story.filter(|s| !s.trim().is_empty()),
        },
    )
    .await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(updated)
}

#[tauri::command]
#[specta::specta]
pub async fn undo_memory_graph_node(state: State<'_, AppState>, store: State<'_, Arc<MemoryStore>>, node_id: String, expected_rev: i64) -> Result<MemoryNode> {
    let updated = repo::undo_edit(&state.db, &node_id, expected_rev).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(updated)
}

#[tauri::command]
#[specta::specta]
pub async fn set_memory_graph_flags(
    state: State<'_, AppState>,
    node_id: String,
    expected_rev: i64,
    pinned: Option<bool>,
    locked: Option<bool>,
) -> Result<MemoryNode> {
    repo::set_flags(&state.db, &node_id, expected_rev, pinned, locked).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_memory_graph_promotion(state: State<'_, AppState>, node_id: String, expected_rev: i64, promotion: PromotionState) -> Result<MemoryNode> {
    repo::set_promotion(&state.db, &node_id, expected_rev, promotion, true).await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_memory_graph_stale(state: State<'_, AppState>, node_id: String) -> Result<MemoryNode> {
    repo::clear_source_stale(&state.db, &node_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn tombstone_memory_graph_node(
    state: State<'_, AppState>,
    store: State<'_, Arc<MemoryStore>>,
    node_id: String,
    expected_rev: i64,
) -> Result<MemoryNode> {
    let (node, _) = repo::tombstone_node(&state.db, &node_id, expected_rev, TombstoneReason::UserDelete).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(node)
}

#[tauri::command]
#[specta::specta]
pub async fn restore_memory_graph_node(
    state: State<'_, AppState>,
    store: State<'_, Arc<MemoryStore>>,
    node_id: String,
    expected_rev: i64,
    replace_existing: bool,
) -> Result<MemoryNode> {
    let policy = if replace_existing {
        RestoreConflictPolicy::ReplaceExisting
    } else {
        RestoreConflictPolicy::RejectWithConflict
    };
    let node = repo::restore_node(&state.db, &node_id, expected_rev, policy).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(node)
}

/// 대체됨(`superseded`) 노드를 사용자 요청으로 다시 활성화한다 (`Superseded -> Active`, 5-P-8 3.4)
#[tauri::command]
#[specta::specta]
pub async fn reactivate_memory_graph_node(
    state: State<'_, AppState>,
    store: State<'_, Arc<MemoryStore>>,
    node_id: String,
    expected_rev: i64,
    replace_existing: bool,
) -> Result<MemoryNode> {
    let policy = if replace_existing {
        RestoreConflictPolicy::ReplaceExisting
    } else {
        RestoreConflictPolicy::RejectWithConflict
    };
    let node = repo::reactivate_superseded_with_policy(&state.db, &node_id, expected_rev, policy).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(node)
}

#[tauri::command]
#[specta::specta]
pub async fn accept_memory_graph_proposal(state: State<'_, AppState>, store: State<'_, Arc<MemoryStore>>, proposal_id: String) -> Result<MemoryNode> {
    let (_prop, _old, created, _edge) = repo::accept_proposal(&state.db, &proposal_id).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(created)
}

#[tauri::command]
#[specta::specta]
pub async fn reject_memory_graph_proposal(state: State<'_, AppState>, proposal_id: String) -> Result<MemoryProposal> {
    repo::reject_proposal(&state.db, &proposal_id).await
}

/// 수동 기억 추출 (`run_by = user`, TaskManager 작업 1회)
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn extract_memory_graph_now(
    app: AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    store: State<'_, Arc<MemoryStore>>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
    include_recent: bool,
) -> Result<ExtractReport> {
    plugins::require(&app, plugins::id::MEMORY_GRAPH)?;
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let (app_profile, app_preset) = app_settings
        .0
        .lock()
        .map(|s| (s.selected_api_profile.clone().unwrap_or_default(), s.selected_preset.clone()))
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    let (mg_cfg, mem_cfg, story_now) = plugin_settings
        .0
        .lock()
        .map(|s| {
            let story = if s.phone.custom_datetime_enabled {
                Some(format!("{} {}", s.phone.custom_date, s.phone.custom_time).trim().to_string()).filter(|t| !t.is_empty())
            } else {
                None
            };
            (s.memory_graph.clone(), s.memory.clone(), story)
        })
        .map_err(|_| AppError::internal("settings lock poisoned"))?;

    let profile_id = mg_cfg
        .api_profile_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| conv.api_profile_id.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or(app_profile);
    if profile_id.trim().is_empty() {
        return Err(AppError::validation("기억 추출에 쓸 API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None));
    }

    let preset_id = conv.prompt_preset_id.clone().filter(|s| !s.is_empty()).unwrap_or(app_preset);
    let preset_prompts = PresetPrompts::load(&state.db, &preset_id).await;

    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "기억 그래프 추출", false).owner_ref(&conversation_id);
    let report = tasks
        .run_inline(job, |cancel| async move {
            extract::run_extract(
                &state.db,
                &store,
                &ai,
                &profile_id,
                &mg_cfg,
                &mem_cfg,
                &conversation_id,
                include_recent,
                story_now.as_deref(),
                &preset_prompts,
                &cancel,
            )
            .await
        })
        .await?;
    crate::service::notify::task_done(&app, "기억 그래프", "기억 추출이 끝남");
    Ok(report)
}

/// 요약에 쓸 설정 묶음 (API·기억 그래프 설정·임베딩 설정·이야기 시각·프리셋)
struct SummarySetup {
    profile_id: String,
    mg_cfg: crate::models::settings::MemoryGraphSetting,
    mem_cfg: crate::models::settings::MemorySetting,
    story_now: Option<String>,
    preset_id: String,
}

fn summary_setup(
    conv: &crate::models::conversation::Conversation,
    app_settings: &SettingsState<AppSetting>,
    plugin_settings: &SettingsState<PluginSetting>,
) -> Result<SummarySetup> {
    let (app_profile, app_preset) = app_settings
        .0
        .lock()
        .map(|s| (s.selected_api_profile.clone().unwrap_or_default(), s.selected_preset.clone()))
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    let (mg_cfg, mem_cfg, story_now) = plugin_settings
        .0
        .lock()
        .map(|s| {
            let story = if s.phone.custom_datetime_enabled {
                Some(format!("{} {}", s.phone.custom_date, s.phone.custom_time).trim().to_string()).filter(|t| !t.is_empty())
            } else {
                None
            };
            (s.memory_graph.clone(), s.memory.clone(), story)
        })
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    let profile_id = crate::service::memory_graph::hooks::profile_for(mg_cfg.api_profile_id.as_deref(), conv, &app_profile);
    let preset_id = conv.prompt_preset_id.clone().filter(|s| !s.is_empty()).unwrap_or(app_preset);
    Ok(SummarySetup {
        profile_id,
        mg_cfg,
        mem_cfg,
        story_now,
        preset_id,
    })
}

/// 고급 기억 요약 상태 (조각 목록·남은 메시지, AI 호출 없음)
#[tauri::command]
#[specta::specta]
pub async fn get_memory_summary_status(
    state: State<'_, AppState>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
) -> Result<SummaryStatus> {
    let cfg = plugin_settings
        .0
        .lock()
        .map(|s| s.memory_graph.clone())
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    summarize::status(&state.db, &conversation_id, &cfg).await
}

/// 기억 만들기 미리보기: 처리할 메시지·조각 수와 예상 토큰 (AI 호출 없음)
#[tauri::command]
#[specta::specta]
pub async fn preview_memory_summary(
    state: State<'_, AppState>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
) -> Result<SummaryPreview> {
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let setup = summary_setup(&conv, &app_settings, &plugin_settings)?;
    let limit = crate::service::summary::hooks::limit_of(&state.db, &setup.preset_id).await;
    summarize::preview(&state.db, &conversation_id, &setup.mg_cfg, limit).await
}

/// 진행률 이벤트 (조각마다)
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryProgress<'a> {
    conversation_id: &'a str,
    chunks_saved: u32,
    messages_covered: u32,
}

/// 기억 만들기·지금 요약 (`run_by = user`): 확정됐고 요약 안 된 메시지를 조각마다 요약·추출해 저장한다. 취소하면 앞 조각은 남는다
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn run_memory_summary(
    app: AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    store: State<'_, Arc<MemoryStore>>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
) -> Result<SummaryRunReport> {
    plugins::require(&app, plugins::id::MEMORY_GRAPH)?;
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let setup = summary_setup(&conv, &app_settings, &plugin_settings)?;
    if setup.profile_id.trim().is_empty() {
        return Err(AppError::validation("기억을 만들 API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None));
    }
    let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &setup.preset_id).await;
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "기억 만들기 (요약·추출)", false).owner_ref(&conversation_id);
    let app2 = app.clone();
    let report = tasks
        .run_inline(job, |cancel| async move {
            let rc = summarize::RunCtx {
                db: &state.db,
                store: &store,
                ai: &ai,
                profile_id: &setup.profile_id,
                cfg: &setup.mg_cfg,
                mem_cfg: &setup.mem_cfg,
                story_now: setup.story_now.as_deref(),
                preset: &preset_prompts,
                context_limit: limit,
            };
            summarize::run_all(&rc, &conversation_id, 1, usize::MAX, &cancel, |r| {
                let _ = app2.emit(
                    "memory_summary::progress",
                    SummaryProgress {
                        conversation_id: &conversation_id,
                        chunks_saved: r.chunks_saved,
                        messages_covered: r.messages_covered,
                    },
                );
            })
            .await
        })
        .await?;
    crate::service::notify::task_done(&app, "기억", "기억 만들기가 끝남");
    Ok(report)
}

/// 요약 조각 지우기: `from_id`부터 끝까지 (없으면 전부). 지운 범위의 원문은 다음 보내기부터 다시 프롬프트에 들어간다
#[tauri::command]
#[specta::specta]
pub async fn reset_memory_summary(state: State<'_, AppState>, conversation_id: String, from_id: Option<String>) -> Result<u32> {
    Ok(summarize::delete_from(&state.db, &conversation_id, from_id.as_deref()).await? as u32)
}

/// 줄거리(롤업) 직접 고치기
#[tauri::command]
#[specta::specta]
pub async fn save_memory_rollup(state: State<'_, AppState>, conversation_id: String, text: String) -> Result<SummaryChunk> {
    summarize::save_rollup(&state.db, &conversation_id, &text).await
}

/// 줄거리 고친 것 되돌리기 (한 단계)
#[tauri::command]
#[specta::specta]
pub async fn undo_memory_rollup(state: State<'_, AppState>, conversation_id: String) -> Result<Option<SummaryChunk>> {
    summarize::undo_rollup(&state.db, &conversation_id).await
}

/// 특정 기억 노드의 변경 이력(`memory_node_revisions`) 조회 (5-P-4)
#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_revisions(state: State<'_, AppState>, node_id: String) -> Result<Vec<crate::service::memory_graph::MemoryNodeRevision>> {
    repo::list_revisions(&state.db, &node_id).await
}

/// 특정 과거 리비전으로 되돌리기 (원자적 CAS, 5-P-4)
#[tauri::command]
#[specta::specta]
pub async fn revert_memory_graph_node(
    state: State<'_, AppState>,
    store: State<'_, Arc<MemoryStore>>,
    node_id: String,
    expected_rev: i64,
    target_rev: i64,
) -> Result<MemoryNode> {
    let updated = repo::revert_to_revision(&state.db, &node_id, expected_rev, target_rev).await?;
    let _ = sync_index::flush_metadata_outbox(&state.db, &store).await;
    Ok(updated)
}

/// 파생 벡터 인덱스(`memory.db.node_vectors`)를 비우고 `app.db`에서 재구축 큐 적재 후,
/// 임베딩 공급자가 설정되어 있으면 즉시 `TaskManager` 작업 안에서 배치 색인까지 완료한다 (5-P-4, 5-P-7).
#[tauri::command]
#[specta::specta]
pub async fn rebuild_memory_graph_index(
    app: AppHandle,
    state: State<'_, AppState>,
    store: State<'_, Arc<MemoryStore>>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
) -> Result<u64> {
    crate::sys::plugins::require(&app, crate::sys::plugins::id::MEMORY_GRAPH)?;
    let queued = sync_index::reset_and_enqueue_full_rebuild(&state.db, &store).await?;
    let mem_cfg = plugin_settings
        .0
        .lock()
        .map(|s| s.memory.clone())
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    if queued > 0 && memory::check_config(&mem_cfg).is_ok() {
        let job = CreateTaskRequest::inline(
            TaskType::Embedding,
            TaskOwner::System,
            extract::FEATURE,
            "기억 그래프 벡터 인덱스 재구축",
            false,
        );
        let _ = tasks
            .run_inline(job, |cancel| async move {
                sync_index::index_pending_outbox(&state.db, &store, &ai, &mem_cfg, &cancel).await
            })
            .await?;
    }
    Ok(queued)
}

/// 특정 대화에 속한 기억 노드들의 엣지 목록 조회 (5-P-5 캔버스)
#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_edges(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<crate::service::memory_graph::MemoryEdge>> {
    repo::list_edges_for_conversation(&state.db, &conversation_id).await
}

/// 두 기억 노드를 사용자 엣지(`user_linked` 등)로 연결 (5-P-5 캔버스)
#[tauri::command]
#[specta::specta]
pub async fn upsert_memory_graph_edge(
    state: State<'_, AppState>,
    from_id: String,
    to_id: String,
    kind: crate::service::memory_graph::EdgeKind,
    weight: f64,
) -> Result<crate::service::memory_graph::MemoryEdge> {
    repo::upsert_edge(&state.db, &from_id, &to_id, kind, weight, NodeOrigin::User).await
}

/// 기억 엣지 삭제 (5-P-5 캔버스)
#[tauri::command]
#[specta::specta]
pub async fn delete_memory_graph_edge(state: State<'_, AppState>, edge_id: String) -> Result<bool> {
    repo::delete_edge(&state.db, &edge_id).await
}

/// 캔버스 노드 월드 좌표 저장 (`rev`·정적 캐시 불변, 5-P-5)
#[tauri::command]
#[specta::specta]
pub async fn update_memory_graph_position(state: State<'_, AppState>, node_id: String, canvas_x: f64, canvas_y: f64) -> Result<()> {
    repo::update_canvas_position(&state.db, &node_id, canvas_x, canvas_y).await
}
