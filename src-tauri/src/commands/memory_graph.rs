//! 구조화 기억 그래프 커맨드 (5-P-2, 5-P-7, 5-P-8, 5-P-9, ADR-042).
//!
//! - 조회·편집·승격·삭제·복원·재활성화·제안 수락/거절은 플러그인이 꺼져 있어도 열려 있다(데이터 통제권 보장, `commands/summary.rs`와 동일).
//! - 유료 AI 요약·추출(`run_memory_summary`)만 메모리 고급 방식을 요구하며 `TaskManager::run_inline` (`run_by = user`)으로 실행한다.
//! - 삭제·복원·재활성화·편집·제안 수락 직후 무비용 메타데이터 Outbox(`flush_metadata_outbox`)를 best-effort 즉시 반영한다.

use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    error::{AppError, Result},
    models::settings::{AppSetting, PluginSetting},
    service::{
        ai::AiService,
        memory::{self, store::MemoryStore},
        memory_graph::{
            extract,
            repo::{self, CreateNodeInput, EditNodeInput},
            summarize::{self, SummaryChunk, SummaryPreview, SummaryRunReport, SummaryStatus},
            sync_index, ConfidenceLevel, EventStatus, MemoryFrame, MemoryNode, MemoryProposal, MemorySubjectType, MemoryType, NodeLifecycle, NodeOrigin,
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
    /// 진행 중·끝남 (M71)
    #[serde(default)]
    pub event_status: Option<EventStatus>,
    /// 턴 기준 시작·끝 (M75)
    #[serde(default)]
    pub valid_from_seq: Option<i64>,
    #[serde(default)]
    pub valid_until_seq: Option<i64>,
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
    /// 진행 중·끝남 (M71, `update_validity`일 때 함께)
    #[serde(default)]
    pub event_status: Option<EventStatus>,
    /// 턴 기준 시작·끝·만료 (M75, `update_validity`일 때 함께)
    #[serde(default)]
    pub valid_from_seq: Option<i64>,
    #[serde(default)]
    pub valid_until_seq: Option<i64>,
    #[serde(default)]
    pub expires_at_seq: Option<i64>,
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_nodes(
    state: State<'_, AppState>,
    conversation_id: String,
    lifecycle: Option<NodeLifecycle>,
    subject_type: Option<MemorySubjectType>,
) -> Result<Vec<MemoryNode>> {
    // 현재 대화 + 이어진 대화(대화방 폰 ↔ 호스트) + (전역 폰이면) phone.sns 노드 (M76)
    repo::list_visible_nodes_for_conversation(&state.db, &conversation_id, lifecycle, subject_type).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_graph_proposals(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<MemoryProposal>> {
    repo::list_pending_proposals_for_conversation(&state.db, &conversation_id).await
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
            // 직접 적는 기억은 이야기 기억 (현실 일정은 AI가 대화에서 골라 현실 시각을 붙임)
            frame: MemoryFrame::Story,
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
            valid_from_real: input.valid_from_real,
            valid_until_real: input.valid_until_real,
            valid_from_story: input.valid_from_story.filter(|s| !s.trim().is_empty()),
            valid_until_story: input.valid_until_story.filter(|s| !s.trim().is_empty()),
            expires_at_real: None,
            valid_from_seq: input.valid_from_seq.or(latest_seq),
            valid_until_seq: input.valid_until_seq,
            expires_at_seq: None,
            event_status: input.event_status,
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
            event_status: request.event_status,
            valid_from_seq: request.valid_from_seq,
            valid_until_seq: request.valid_until_seq,
            expires_at_seq: request.expires_at_seq,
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

/// 요약에 쓸 설정 묶음 (API·기억 그래프 설정·임베딩 설정·이야기 시각·프리셋)
struct SummarySetup {
    profile_id: String,
    model: Option<String>,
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
    let (app_profile, app_preset, app_model) = app_settings
        .0
        .lock()
        .map(|s| {
            (
                s.selected_api_profile.clone().unwrap_or_default(),
                s.selected_preset.clone(),
                s.selected_model.clone(),
            )
        })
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
    let (profile_id, model) = crate::service::memory_graph::hooks::route_for(
        mg_cfg.api_profile_id.as_deref(),
        &mg_cfg.model,
        conv.api_profile_id.as_deref(),
        conv.model.as_deref(),
        &app_profile,
        app_model.as_deref(),
    );
    let preset_id = conv.prompt_preset_id.clone().filter(|s| !s.is_empty()).unwrap_or(app_preset);
    Ok(SummarySetup {
        profile_id,
        model,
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
    let mut st = summarize::status(&state.db, &conversation_id, &cfg).await?;
    st.auto_failure = crate::service::memory_graph::hooks::last_failure(&conversation_id, st.pending as usize, cfg.summary_every());
    Ok(st)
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
    let regex = crate::service::chat::regex_processor::RegexProcessor::for_conversation(&state.db, &conversation_id, Some(&setup.preset_id))
        .await
        .ok();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "기억 만들기 (요약·추출)", false).owner_ref(&conversation_id);
    let app2 = app.clone();
    let conv_key = conversation_id.clone();
    let report = tasks
        .run_inline(job, |cancel| async move {
            let rc = summarize::RunCtx {
                db: &state.db,
                store: &store,
                ai: &ai,
                profile_id: &setup.profile_id,
                model: setup.model.as_deref(),
                cfg: &setup.mg_cfg,
                mem_cfg: &setup.mem_cfg,
                story_now: setup.story_now.as_deref(),
                preset: &preset_prompts,
                context_limit: limit,
                regex: regex.as_ref(),
            };
            summarize::run_all(&rc, &conversation_id, 1, usize::MAX, &cancel, |r| {
                crate::service::memory::chapters::notify(&app2, &conversation_id, r.chapters_added as usize);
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
    if report.summary_missing == 0 {
        crate::service::memory_graph::hooks::clear_failure(&conv_key);
    }
    crate::service::notify::task_done(&app, "기억", "기억 만들기가 끝남");
    Ok(report)
}

/// 요약 조각 지우기: `from_id`부터 끝까지 (없으면 전부). 지운 범위의 원문은 다음 보내기부터 다시 프롬프트에 들어간다
#[tauri::command]
#[specta::specta]
pub async fn reset_memory_summary(state: State<'_, AppState>, conversation_id: String, from_id: Option<String>) -> Result<u32> {
    let db = &state.db;
    let from_seq: Option<i64> = match from_id.as_deref() {
        Some(id) => {
            sqlx::query_scalar("SELECT from_seq FROM memory_summaries WHERE id = ? AND conversation_id = ?")
                .bind(id)
                .bind(&conversation_id)
                .fetch_optional(db)
                .await?
        }
        None => None,
    };
    let n = summarize::delete_from(db, &conversation_id, from_id.as_deref()).await? as u32;
    // 다시 만들 구간의 자동 기억도 지우고 추출 커서를 되돌려 같은 구간에서 새로 뽑게 한다 (M76)
    let purged = repo::purge_auto_nodes(db, &conversation_id, from_seq).await?;
    if let Ok(ctx) = extract::load_conversation_context(db, &conversation_id).await {
        let back = from_seq.map_or(0, |s| (s - 1).max(0));
        if repo::get_cursor(db, ctx.scope, &conversation_id)
            .await?
            .is_some_and(|c| c.last_extracted_seq > back)
        {
            repo::advance_cursor(db, ctx.scope, &conversation_id, back, None).await?;
        }
    }
    crate::service::memory::ai_notes::forget_moved(db, &conversation_id, &purged).await;
    Ok(n)
}

/// 줄거리(롤업) 직접 고치기
#[tauri::command]
#[specta::specta]
pub async fn save_memory_rollup(state: State<'_, AppState>, conversation_id: String, text: String) -> Result<SummaryChunk> {
    summarize::save_rollup(&state.db, &conversation_id, &text).await
}

/// 조각 요약 글 직접 고치기 (M85, 원문이 바뀐 조각이면 다시 유효로)
#[tauri::command]
#[specta::specta]
pub async fn save_memory_chunk_text(state: State<'_, AppState>, conversation_id: String, chunk_id: String, text: String) -> Result<SummaryChunk> {
    summarize::save_chunk_text(&state.db, &conversation_id, &chunk_id, &text).await
}

/// 원문이 바뀐 조각 하나만 다시 요약 (M85, 뒤 조각은 그대로). 덮던 메시지가 다 사라졌으면 조각을 지우고 None
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn resummarize_memory_chunk(
    app: AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    store: State<'_, Arc<MemoryStore>>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
    chunk_id: String,
) -> Result<Option<SummaryChunk>> {
    plugins::require(&app, plugins::id::MEMORY_GRAPH)?;
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let setup = summary_setup(&conv, &app_settings, &plugin_settings)?;
    if setup.profile_id.trim().is_empty() {
        return Err(AppError::validation("기억을 만들 API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None));
    }
    let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &setup.preset_id).await;
    let regex = crate::service::chat::regex_processor::RegexProcessor::for_conversation(&state.db, &conversation_id, Some(&setup.preset_id))
        .await
        .ok();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "조각 다시 요약", false).owner_ref(&conversation_id);
    tasks
        .run_inline(job, |cancel| async move {
            let rc = summarize::RunCtx {
                db: &state.db,
                store: &store,
                ai: &ai,
                profile_id: &setup.profile_id,
                model: setup.model.as_deref(),
                cfg: &setup.mg_cfg,
                mem_cfg: &setup.mem_cfg,
                story_now: setup.story_now.as_deref(),
                preset: &preset_prompts,
                context_limit: limit,
                regex: regex.as_ref(),
            };
            summarize::resummarize_chunk(&rc, &conversation_id, &chunk_id, &cancel).await
        })
        .await
}

/// 줄거리(롤업)만 접힌 조각들의 지금 글로 다시 쓰기 (M90, 누를 때만 요금)
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn rewrite_memory_rollup(
    app: AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    store: State<'_, Arc<MemoryStore>>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
) -> Result<SummaryChunk> {
    plugins::require(&app, plugins::id::MEMORY_GRAPH)?;
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let setup = summary_setup(&conv, &app_settings, &plugin_settings)?;
    if setup.profile_id.trim().is_empty() {
        return Err(AppError::validation("기억을 만들 API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None));
    }
    let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &setup.preset_id).await;
    let regex = crate::service::chat::regex_processor::RegexProcessor::for_conversation(&state.db, &conversation_id, Some(&setup.preset_id))
        .await
        .ok();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "줄거리 다시 쓰기", false).owner_ref(&conversation_id);
    tasks
        .run_inline(job, |cancel| async move {
            let rc = summarize::RunCtx {
                db: &state.db,
                store: &store,
                ai: &ai,
                profile_id: &setup.profile_id,
                model: setup.model.as_deref(),
                cfg: &setup.mg_cfg,
                mem_cfg: &setup.mem_cfg,
                story_now: setup.story_now.as_deref(),
                preset: &preset_prompts,
                context_limit: limit,
                regex: regex.as_ref(),
            };
            summarize::rewrite_rollup(&rc, &conversation_id, &cancel).await
        })
        .await
}

/// 마지막 요약 조각의 관계도를 지금 받기 (M95, 누를 때만 요금)
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn generate_memory_relations(
    app: AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, Arc<AiService>>,
    tasks: State<'_, Arc<TaskManager>>,
    store: State<'_, Arc<MemoryStore>>,
    app_settings: State<'_, SettingsState<AppSetting>>,
    plugin_settings: State<'_, SettingsState<PluginSetting>>,
    conversation_id: String,
) -> Result<SummaryChunk> {
    plugins::require(&app, plugins::id::MEMORY_GRAPH)?;
    let conv = crate::db::conversation::get_conversation(&state.db, &conversation_id).await?;
    let setup = summary_setup(&conv, &app_settings, &plugin_settings)?;
    if setup.profile_id.trim().is_empty() {
        return Err(AppError::validation("기억을 만들 API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None));
    }
    let (limit, preset_prompts) = crate::service::summary::hooks::preset_of(&state.db, &setup.preset_id).await;
    let regex = crate::service::chat::regex_processor::RegexProcessor::for_conversation(&state.db, &conversation_id, Some(&setup.preset_id))
        .await
        .ok();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, extract::FEATURE, "관계도 만들기", false).owner_ref(&conversation_id);
    tasks
        .run_inline(job, |cancel| async move {
            let rc = summarize::RunCtx {
                db: &state.db,
                store: &store,
                ai: &ai,
                profile_id: &setup.profile_id,
                model: setup.model.as_deref(),
                cfg: &setup.mg_cfg,
                mem_cfg: &setup.mem_cfg,
                story_now: setup.story_now.as_deref(),
                preset: &preset_prompts,
                context_limit: limit,
                regex: regex.as_ref(),
            };
            summarize::generate_relations(&rc, &conversation_id, &cancel).await
        })
        .await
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
