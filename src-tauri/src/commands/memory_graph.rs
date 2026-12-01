//! 구조화 기억 그래프 커맨드 (5-P-2, ADR-042).
//!
//! - 조회·편집·승격·삭제·복원·제안 수락/거절은 플러그인이 꺼져 있어도 열려 있다(데이터 통제권 보장, `commands/summary.rs`와 동일).
//! - 유료 AI 추출(`extract_memory_graph_now`)만 코어 플러그인 `memory_graph` 활성화를 요구하며 `TaskManager::run_inline` (`run_by = user`)으로 실행한다.

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, State};

use crate::{
    error::{AppError, Result},
    models::settings::{AppSetting, PluginSetting},
    service::{
        ai::AiService,
        memory::store::MemoryStore,
        memory_graph::{
            extract::{self, ExtractReport},
            repo::{self, CreateNodeInput, EditNodeInput, ListNodesFilter},
            ConfidenceLevel, ExtractCursor, MemoryFrame, MemoryNode, MemoryProposal, MemoryType, NodeLifecycle, NodeOrigin, PromotionState,
            RestoreConflictPolicy, TombstoneReason,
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
    pub content: String,
    pub keywords: Vec<String>,
    pub importance: f64,
    pub pinned: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EditMemoryNodeRequest {
    pub node_id: String,
    pub expected_rev: i64,
    pub content: String,
    pub keywords: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub locked: Option<bool>,
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_nodes(
    state: State<'_, AppState>,
    conversation_id: String,
    lifecycle: Option<NodeLifecycle>,
    promotion: Option<PromotionState>,
    frame: Option<MemoryFrame>,
) -> Result<Vec<MemoryNode>> {
    let ctx = extract::load_conversation_context(&state.db, &conversation_id).await?;
    repo::list_nodes(
        &state.db,
        &ListNodesFilter {
            character_id: ctx.character_id,
            persona_id: Some(ctx.persona_id),
            conversation_id: Some(ctx.conversation_id),
            lifecycle,
            promotion,
            frame,
            ..Default::default()
        },
    )
    .await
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
            node_type: input.node_type,
            content: input.content,
            keywords: input.keywords,
            source_refs: vec![],
            created_source_seq: latest_seq,
            importance: input.importance,
            confidence_level: ConfidenceLevel::User,
            valid_from_real: Some(chrono::Utc::now().timestamp_millis()),
            valid_from_story: None,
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
pub async fn edit_memory_graph_node(state: State<'_, AppState>, request: EditMemoryNodeRequest) -> Result<MemoryNode> {
    repo::edit_node(
        &state.db,
        EditNodeInput {
            node_id: request.node_id,
            expected_rev: request.expected_rev,
            content: request.content,
            keywords: request.keywords,
            pinned: request.pinned,
            locked: request.locked,
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn undo_memory_graph_node(state: State<'_, AppState>, node_id: String, expected_rev: i64) -> Result<MemoryNode> {
    repo::undo_edit(&state.db, &node_id, expected_rev).await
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
pub async fn tombstone_memory_graph_node(state: State<'_, AppState>, node_id: String, expected_rev: i64) -> Result<MemoryNode> {
    let (node, _) = repo::tombstone_node(&state.db, &node_id, expected_rev, TombstoneReason::UserDelete).await?;
    Ok(node)
}

#[tauri::command]
#[specta::specta]
pub async fn restore_memory_graph_node(state: State<'_, AppState>, node_id: String, expected_rev: i64, replace_existing: bool) -> Result<MemoryNode> {
    let policy = if replace_existing {
        RestoreConflictPolicy::ReplaceExisting
    } else {
        RestoreConflictPolicy::RejectWithConflict
    };
    repo::restore_node(&state.db, &node_id, expected_rev, policy).await
}

#[tauri::command]
#[specta::specta]
pub async fn accept_memory_graph_proposal(state: State<'_, AppState>, proposal_id: String) -> Result<MemoryNode> {
    let (_prop, _old, created, _edge) = repo::accept_proposal(&state.db, &proposal_id).await?;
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
    let app_profile = app_settings
        .0
        .lock()
        .map(|s| s.selected_api_profile.clone().unwrap_or_default())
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
                &cancel,
            )
            .await
        })
        .await?;
    crate::service::notify::task_done(&app, "기억 그래프", "기억 추출이 끝남");
    Ok(report)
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
pub async fn revert_memory_graph_node(state: State<'_, AppState>, node_id: String, expected_rev: i64, target_rev: i64) -> Result<MemoryNode> {
    repo::revert_to_revision(&state.db, &node_id, expected_rev, target_rev).await
}

/// 파생 벡터 인덱스(`memory.db.node_vectors`)를 비우고 `app.db`에서 재구축 큐 적재 (5-P-4)
#[tauri::command]
#[specta::specta]
pub async fn rebuild_memory_graph_index(state: State<'_, AppState>, store: State<'_, Arc<MemoryStore>>) -> Result<u64> {
    crate::service::memory_graph::sync_index::reset_and_enqueue_full_rebuild(&state.db, &store).await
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

/// `phone.sns` 사용자 개입 이벤트 배치 요약 추출 (AI 전용 피드 자기강화 차단, 5-P-6)
#[tauri::command]
#[specta::specta]
pub async fn extract_sns_memory_graph(
    state: State<'_, AppState>,
    character_id: String,
    persona_id: String,
) -> Result<crate::service::memory_graph::extract_sns::SnsExtractReport> {
    crate::service::memory_graph::extract_sns::extract_sns_batch(&state.db, &character_id, &persona_id).await
}

/// `game` 세션 `game_journal` 규칙 기반 멱등 기억 추출 (0원, LLM 미호출, 5-P-6)
#[tauri::command]
#[specta::specta]
pub async fn sync_game_memory_graph(
    state: State<'_, AppState>,
    session_id: String,
    character_id: String,
    persona_id: String,
) -> Result<crate::service::memory_graph::extract_game::GameExtractReport> {
    crate::service::memory_graph::extract_game::sync_game_session_memories(&state.db, &session_id, &character_id, &persona_id).await
}

/// 온디바이스 로컬 임베딩 준비 상태 점검 (fp16 금지·RAM 가드·약관 동의·모델 파일 존재 확인, 5-P-6)
#[tauri::command]
#[specta::specta]
pub async fn get_local_embedding_status(plugin_settings: State<'_, SettingsState<PluginSetting>>) -> Result<crate::adapter::local_embed::LocalEmbedStatus> {
    let cfg = plugin_settings
        .0
        .lock()
        .map(|s| s.memory_graph.local_embed.clone())
        .map_err(|_| AppError::internal("settings lock poisoned"))?;
    Ok(crate::adapter::local_embed::inspect_local_status(&cfg))
}
