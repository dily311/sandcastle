//! 폰 SNS 앱 커맨드 (5-M-2, ADR-040): 폰 기능의 앱 — 폰 코어 플러그인이 꺼져 있으면 거절한다 (따로 된 플러그인 없음)
use std::{collections::HashMap, sync::Arc};

use tauri::{AppHandle, Manager, State};

use crate::{
    commands::chat::into_app_error,
    db::sns,
    error::{AppError, Result},
    models::{
        ai_service::PromptMessage,
        settings::{AppSetting, PluginSetting},
        sns::{SnsComment, SnsCommentInput, SnsPost, SnsPostInput, APPS, AUTHOR_KINDS},
    },
    service::{
        data::trash::{TrashItem, TrashKind},
        sns as feed,
    },
    state::AppState,
    sys::{plugins, settings::SettingsState},
    task::{CreateTaskRequest, TaskManager, TaskOwner, TaskType},
};

fn check_app(app: &str) -> Result<()> {
    if !APPS.contains(&app) {
        return Err(AppError::validation(format!("알 수 없는 SNS 앱: {app}"), None));
    }
    Ok(())
}

fn check_owner(kind: &str) -> Result<()> {
    if !crate::db::phone::valid_kind(kind) {
        return Err(AppError::validation(format!("폰 주인 종류는 persona 또는 character여야 합니다: {kind}"), None));
    }
    Ok(())
}

fn check_author(kind: &str, id: &Option<String>, name: &str) -> Result<()> {
    if !AUTHOR_KINDS.contains(&kind) {
        return Err(AppError::validation(format!("올린 사람 종류가 틀림: {kind}"), None));
    }
    if kind != "extra" && id.as_deref().is_none_or(|s| s.trim().is_empty()) {
        return Err(AppError::validation("캐릭터·페르소나가 올린 글에는 id가 있어야 합니다", None));
    }
    if name.trim().is_empty() {
        return Err(AppError::validation("올린 사람 이름이 비어 있음", None));
    }
    Ok(())
}

/// 피드의 주인: 대화방 폰이면 그 대화방의 페르소나(주어진 주인은 무시), 아니면 주어진 주인
pub(crate) async fn feed_owner(db: &sqlx::SqlitePool, owner_kind: String, owner_id: String, host: Option<&str>) -> Result<(String, String)> {
    match host {
        Some(h) => Ok(("persona".into(), feed::room_owner(db, h).await?)),
        None => {
            check_owner(&owner_kind)?;
            Ok((owner_kind, owner_id))
        }
    }
}

/// 그 앱·폰 주인의 게시물 (새것부터, 댓글 포함). `host_conversation_id`가 있으면 그 대화방 폰의 피드
#[tauri::command]
#[specta::specta]
pub async fn list_sns_posts(
    app: AppHandle,
    state: State<'_, AppState>,
    sns_app: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<Vec<SnsPost>> {
    plugins::require(&app, plugins::id::PHONE)?;
    check_app(&sns_app)?;
    let host = host_conversation_id.as_deref();
    let (owner_kind, owner_id) = feed_owner(&state.db, owner_kind, owner_id, host).await?;
    Ok(sns::get_all_sns_posts(&state.db, &sns_app, &owner_kind, &owner_id, host).await?)
}

/// 게시물 쓰기·고치기 (id가 있으면 고침)
#[tauri::command]
#[specta::specta]
pub async fn save_sns_post(app: AppHandle, state: State<'_, AppState>, mut input: SnsPostInput) -> Result<SnsPost> {
    plugins::require(&app, plugins::id::PHONE)?;
    check_app(&input.app)?;
    let (kind, id) = feed_owner(
        &state.db,
        input.owner_kind.clone(),
        input.owner_id.clone(),
        input.host_conversation_id.as_deref(),
    )
    .await?;
    (input.owner_kind, input.owner_id) = (kind, id);
    check_author(&input.author_kind, &input.author_id, &input.author_name)?;
    if input.caption.trim().is_empty() && input.image_path.is_none() && input.image_prompt.trim().is_empty() {
        return Err(AppError::validation("글이나 그림이 있어야 합니다", None));
    }
    let id = sns::upsert_sns_posts(&state.db, &input).await?;
    let saved = sns::get_sns_post(&state.db, &id).await?;
    // 0원 규칙 기반 SNS 기억 추출 (사용자 게시물 + memory_graph 활성 시, LLM 호출 없음, 5-P-9)
    if plugins::is_enabled(&app, plugins::id::MEMORY_GRAPH) && saved.author_kind == "persona" {
        if let Some(pid) = saved.author_id.as_deref().filter(|s| !s.is_empty()) {
            if saved.owner_kind == "character" && !saved.owner_id.is_empty() {
                let _ = crate::service::memory_graph::extract_sns::extract_sns_batch(&state.db, &saved.owner_id, pid).await;
            }
        }
    }
    Ok(saved)
}

/// 게시물 지우기 → 휴지통 (댓글도 같이, 되살릴 수 있음)
#[tauri::command]
#[specta::specta]
pub async fn delete_sns_post(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<TrashItem> {
    crate::commands::data::move_to_trash(&app, &state, TrashKind::SnsPost, &id).await
}

/// 좋아요 (AI를 부르지 않음)
#[tauri::command]
#[specta::specta]
pub async fn set_sns_post_liked(app: AppHandle, state: State<'_, AppState>, id: String, liked: bool) -> Result<SnsPost> {
    plugins::require(&app, plugins::id::PHONE)?;
    sns::update_sns_post_liked(&state.db, &id, liked).await?;
    Ok(sns::get_sns_post(&state.db, &id).await?)
}

/// 댓글 쓰기·고치기
#[tauri::command]
#[specta::specta]
pub async fn save_sns_comment(app: AppHandle, state: State<'_, AppState>, input: SnsCommentInput) -> Result<SnsComment> {
    plugins::require(&app, plugins::id::PHONE)?;
    check_author(&input.author_kind, &input.author_id, &input.author_name)?;
    if input.text.trim().is_empty() {
        return Err(AppError::validation("댓글이 비어 있음", None));
    }
    let id = sns::upsert_sns_comments(&state.db, &input).await?;
    let post = sns::get_sns_post(&state.db, &input.post_id).await?;
    if plugins::is_enabled(&app, plugins::id::MEMORY_GRAPH) && input.author_kind == "persona" {
        if let Some(pid) = input.author_id.as_deref().filter(|s| !s.is_empty()) {
            let char_id = if post.owner_kind == "character" && !post.owner_id.is_empty() {
                Some(post.owner_id.as_str())
            } else if post.author_kind == "character" {
                post.author_id.as_deref().filter(|s| !s.is_empty())
            } else {
                None
            };
            if let Some(cid) = char_id {
                let _ = crate::service::memory_graph::extract_sns::extract_sns_batch(&state.db, cid, pid).await;
            }
        }
    }
    post.comments
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| AppError::not_found("댓글을 찾을 수 없음"))
}

/// 댓글 지우기 (화면에서 확인을 받음)
#[tauri::command]
#[specta::specta]
pub async fn delete_sns_comment(state: State<'_, AppState>, id: String) -> Result<bool> {
    Ok(sns::delete_sns_comments(&state.db, &id).await?)
}

/// SNS 조립에 쓸 프리셋 (설정, 비우면 기본 SNS 프리셋)
fn preset_id(app: &AppHandle) -> String {
    app.try_state::<SettingsState<PluginSetting>>()
        .and_then(|s| s.0.lock().ok().and_then(|p| p.sns.preset_id.clone()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| feed::DEFAULT_PRESET.to_string())
}

/// SNS AI 호출 한 번 (TaskManager 작업, 사용자 실행). API는 폰 기본 → 앱 기본 (일과 만들기와 같음).
/// 응답 몫·온도 등은 조립한 프롬프트(프리셋)에 들어 있다. 돌려주는 것: (받은 글, 한도에서 잘렸는가). 빈 응답은 오류
async fn ask(
    app: &AppHandle,
    settings: &SettingsState<AppSetting>,
    tasks: &TaskManager,
    ai: &Arc<crate::service::ai::AiService>,
    label: &str,
    owner_ref: &str,
    prompt: PromptMessage,
) -> Result<(String, bool)> {
    use crate::service::ai::AiRequest;
    let mut fb = crate::service::chat::chat_manager::current_conv_request(settings).map_err(into_app_error)?;
    crate::service::chat::chat_manager::sns_defaults(app, &mut fb);
    if fb.api_profile_id.is_empty() {
        return Err(AppError::validation("API를 먼저 고르세요 (설정 > API 키)", None));
    }
    let ai = ai.clone();
    let job = CreateTaskRequest::inline(TaskType::SlashGen, TaskOwner::Chat, plugins::id::PHONE, label, false).owner_ref(owner_ref);
    let (text, finish) = tasks
        .run_inline(job, |cancel| async move {
            ai.generate(
                AiRequest {
                    profile_id: fb.api_profile_id.clone(),
                    model: fb.model.clone(),
                    prompt,
                },
                &cancel,
                |_| {},
            )
            .await
            .map(|r| (r.content, r.finish_reason))
        })
        .await?;
    let cut = crate::service::chat::chat_manager::is_truncated(finish.as_deref());
    if text.trim().is_empty() {
        let msg = if cut {
            "AI가 응답 한도에 닿아 빈 응답을 돌려줌 (추론 모델이면 생각에 한도를 다 썼을 수 있음 — 프리셋의 응답 길이를 늘리세요)"
        } else {
            "AI가 빈 응답을 돌려줌"
        };
        return Err(AppError::validation(msg, Some(serde_json::json!({ "finishReason": finish }))));
    }
    Ok((text, cut))
}

/// 새로고침 프롬프트 (새로고침과 미리 보기가 같이 씀): (폰 주인 이름, 계정, 조립한 프롬프트)
async fn refresh_prompt(
    app: &AppHandle,
    db: &sqlx::SqlitePool,
    sns_app: &str,
    owner_kind: &str,
    owner_id: &str,
    host: Option<&str>,
) -> Result<(String, Vec<feed::Account>, PromptMessage)> {
    let owner = feed::owner_name(db, owner_kind, owner_id).await?;
    let accounts = feed::feed_accounts(db, owner_kind, owner_id, host).await?;
    if accounts.is_empty() {
        return Err(AppError::validation("폰 연락처에 캐릭터가 없음 — 연락처를 먼저 더하세요", None));
    }
    // 지금 하는 일: 스케줄이 켜졌을 때만 (schedule_of가 꺼져 있으면 빈 일과). 대화방 폰은 일과를 쓰지 않는다
    let mut now = HashMap::new();
    let wm = crate::service::chat::schedule::now_week_minute();
    let now_ms = chrono::Utc::now().timestamp_millis();
    for a in accounts.iter().filter(|a| host.is_none() && a.kind == "character") {
        let sched = crate::service::chat::proactive::schedule_of(app, db, &a.id).await;
        if !sched.slots.is_empty() {
            now.insert(a.id.clone(), sched.status(wm, now_ms).activity);
        }
    }
    let (count, sns_link) = app
        .try_state::<SettingsState<PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|p| (p.sns.feed_count, p.phone.sns_link)))
        .unwrap_or((10, false));
    let mut parts = feed::feed_parts(sns_app, &owner, count, &accounts, &now);
    // SNS ↔ 메신저 (M48-12): 계정별 최근 메신저 대화를 사용자 메시지 앞에 (AI 호출 없음)
    if sns_link {
        let who = crate::db::phone::Who {
            kind: owner_kind,
            id: owner_id,
        };
        if let Some(digest) = crate::service::sns_link::feed_digest(db, who, &owner, host, &accounts).await {
            parts.message = format!(
                "{digest}

{}",
                parts.message
            );
        }
    }
    // 단기기억 (M74): 계정마다 메신저 대화의, 대화방 피드면 그 대화방의 지금 목표·규칙·전환점 (AI 호출 없음)
    let who = crate::db::phone::Who {
        kind: owner_kind,
        id: owner_id,
    };
    let preset_prompts = crate::service::summary::hooks::preset_of(db, &preset_id(app)).await.1;
    if let Some(notes) = crate::service::memory::ai_notes::sns_digest(app, db, who, host, &accounts, &preset_prompts).await {
        parts.message = format!(
            "{notes}

{}",
            parts.message
        );
    }
    let wi = feed::feed_world_info(db, owner_kind, owner_id, &accounts, host).await?;
    let prompt = feed::assemble(db, &preset_id(app), &owner, parts, wi).await?;
    Ok((owner, accounts, prompt))
}

/// 보낼 메시지 하나 (5-M-12 패널에서 보임)
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsPromptItem {
    pub role: String,
    pub content: String,
    /// 어느 블록에서 왔는가 (main·worldInfo·sns_accounts·user_input 등)
    pub source: Option<String>,
}

/// 보낼 내용 미리 보기 (5-M-9·5-M-12): 새로고침이 보낼 프롬프트 그대로 — AI 호출 없음
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsPreview {
    pub messages: Vec<SnsPromptItem>,
    /// 프롬프트의 대략의 토큰 수
    pub tokens: u32,
    /// 응답 몫 (프리셋)
    pub max_tokens: Option<u32>,
    pub preset_id: String,
}

#[tauri::command]
#[specta::specta]
pub async fn sns_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    sns_app: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<SnsPreview> {
    plugins::require(&app, plugins::id::PHONE)?;
    check_app(&sns_app)?;
    let host = host_conversation_id.as_deref();
    let (owner_kind, owner_id) = feed_owner(&state.db, owner_kind, owner_id, host).await?;
    let (_, _, prompt) = refresh_prompt(&app, &state.db, &sns_app, &owner_kind, &owner_id, host).await?;
    let messages: Vec<SnsPromptItem> = prompt
        .messages
        .iter()
        .map(|m| SnsPromptItem {
            role: serde_json::to_value(m.role)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            content: m.content.clone(),
            source: m
                .source
                .as_ref()
                .and_then(|s| serde_json::to_value(s).ok())
                .and_then(|v| v.get("kind").or(Some(&v)).and_then(|k| k.as_str().map(str::to_string))),
        })
        .collect();
    Ok(SnsPreview {
        tokens: messages.iter().map(|m| crate::service::prompt::token::count_tokens(&m.content) as u32).sum(),
        messages,
        max_tokens: prompt.chat_options.max_tokens,
        preset_id: preset_id(&app),
    })
}

/// 피드 새로고침 (5-M-2-2, ADR-040): AI 한 번(작업 `sns`, 사용자 실행)으로 게시물 N개. 새 게시물(새것부터)을 돌려준다
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn sns_refresh(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    ai: State<'_, Arc<crate::service::ai::AiService>>,
    sns_app: String,
    owner_kind: String,
    owner_id: String,
    host_conversation_id: Option<String>,
) -> Result<Vec<SnsPost>> {
    plugins::require(&app, plugins::id::PHONE)?;
    check_app(&sns_app)?;
    let db = &state.db;
    let host = host_conversation_id.as_deref();
    let (owner_kind, owner_id) = feed_owner(db, owner_kind, owner_id, host).await?;
    let (owner, accounts, prompt) = refresh_prompt(&app, db, &sns_app, &owner_kind, &owner_id, host).await?;
    let (text, cut) = ask(&app, &settings, &tasks, &ai, "SNS 새로고침", &owner_id, prompt).await?;
    let mut items = feed::parse_posts(
        &text,
        &sns_app,
        &owner_kind,
        &owner_id,
        &owner,
        &accounts,
        chrono::Utc::now().timestamp_millis(),
    )
    .map_err(|e| feed::explain(e, &text, cut))?;
    for (post, _) in &mut items {
        post.host_conversation_id = host_conversation_id.clone();
    }
    feed::save_posts(db, items).await
}

/// 게시물 이미지 경로가 앱 데이터 상대 경로라면 절대 경로로 풀어준다 (멀티모달 AI 전송용)
fn resolve_sns_images(app: &AppHandle, parts: &mut feed::SnsParts) {
    let Ok(base) = app.path().app_data_dir() else { return };
    for p in &mut parts.images {
        let path = std::path::Path::new(p.as_str());
        if !path.is_absolute() {
            *p = base.join(path).to_string_lossy().into_owned();
        }
    }
}

/// 내 댓글에 게시물 주인이 답글(스레딕은 갱신/답글 시 여러 익명 레스 생성): AI 한 번. 새로 저장된 댓글들을 순서대로 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn sns_reply(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    ai: State<'_, Arc<crate::service::ai::AiService>>,
    post_id: String,
) -> Result<Vec<SnsComment>> {
    plugins::require(&app, plugins::id::PHONE)?;
    let db = &state.db;
    let post = sns::get_sns_post(db, &post_id).await?;
    let is_owner_post = post.author_kind == post.owner_kind && post.author_id.as_deref() == Some(post.owner_id.as_str());
    if is_owner_post && post.app != "threadic" {
        return Err(AppError::validation("내 게시물에는 답글을 받지 않음 (반응은 올릴 때)", None));
    }
    let owner = feed::owner_name(db, &post.owner_kind, &post.owner_id).await?;
    let mut parts = feed::reply_parts(db, &post, &owner).await?;
    resolve_sns_images(&app, &mut parts);
    let host = post.host_conversation_id.as_deref();
    let accounts = feed::feed_accounts(db, &post.owner_kind, &post.owner_id, host).await?;
    let about: Vec<feed::Account> = if post.app == "threadic" {
        accounts.clone()
    } else {
        accounts.iter().filter(|a| post.author_id.as_deref() == Some(a.id.as_str())).cloned().collect()
    };
    let wi = feed::feed_world_info(db, &post.owner_kind, &post.owner_id, &about, host).await?;
    let prompt = feed::assemble(db, &preset_id(&app), &owner, parts, wi).await?;
    let (text, _) = ask(&app, &settings, &tasks, &ai, "SNS 답글", &post.owner_id, prompt).await?;
    let entries: Vec<(String, Option<String>, String, String)> = if post.app == "threadic" {
        feed::parse_threadic_replies(&text, &post, &owner)
            .into_iter()
            .map(|(a_name, body)| {
                let matched = accounts.iter().find(|a| a.name.trim().eq_ignore_ascii_case(a_name.trim()));
                (
                    matched.map(|a| a.kind.clone()).unwrap_or_else(|| "extra".to_string()),
                    matched.map(|a| a.id.clone()),
                    matched.map(|a| a.name.clone()).unwrap_or(a_name),
                    body,
                )
            })
            .collect()
    } else {
        let body = feed::clean_reply(&text, &post.author_name);
        if body.is_empty() {
            vec![]
        } else {
            vec![(post.author_kind.clone(), post.author_id.clone(), post.author_name.clone(), body)]
        }
    };
    if entries.is_empty() {
        return Err(AppError::validation("답글이 비어 있음", None));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut created_ids = Vec::with_capacity(entries.len());
    for (i, (author_kind, author_id, author_name, reply)) in entries.into_iter().enumerate() {
        let id = sns::upsert_sns_comments(
            db,
            &SnsCommentInput {
                id: None,
                post_id: post.id.clone(),
                author_kind,
                author_id,
                author_name,
                text: reply,
                created_at: Some(now + i as i64),
            },
        )
        .await?;
        created_ids.push(id);
    }
    let saved = sns::get_sns_post(db, &post.id).await?.comments;
    let out: Vec<SnsComment> = created_ids.into_iter().filter_map(|id| saved.iter().find(|c| c.id == id).cloned()).collect();
    if out.is_empty() {
        return Err(AppError::not_found("답글을 찾을 수 없음"));
    }
    Ok(out)
}

/// 내 게시물에 연락처 캐릭터들의 반응 (5-M-2-5): 올린 뒤 화면이 부른다 — AI 한 번. 댓글·좋아요가 붙은 게시물을 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn sns_react(
    app: AppHandle,
    state: State<'_, AppState>,
    tasks: State<'_, Arc<TaskManager>>,
    settings: State<'_, SettingsState<AppSetting>>,
    ai: State<'_, Arc<crate::service::ai::AiService>>,
    post_id: String,
) -> Result<SnsPost> {
    plugins::require(&app, plugins::id::PHONE)?;
    let db = &state.db;
    let post = sns::get_sns_post(db, &post_id).await?;
    let owner = feed::owner_name(db, &post.owner_kind, &post.owner_id).await?;
    let host = post.host_conversation_id.as_deref();
    let accounts = feed::feed_accounts(db, &post.owner_kind, &post.owner_id, host).await?;
    if accounts.is_empty() {
        return Err(AppError::validation("폰 연락처에 캐릭터가 없음", None));
    }
    let mut parts = feed::react_parts(&post, &owner, &accounts);
    resolve_sns_images(&app, &mut parts);
    let wi = feed::feed_world_info(db, &post.owner_kind, &post.owner_id, &accounts, host).await?;
    let prompt = feed::assemble(db, &preset_id(&app), &owner, parts, wi).await?;
    let (text, cut) = ask(&app, &settings, &tasks, &ai, "SNS 반응", &post.owner_id, prompt).await?;
    let outcome = feed::parse_react(&text, &post.id, &owner, &accounts, chrono::Utc::now().timestamp_millis()).map_err(|e| feed::explain(e, &text, cut))?;
    feed::save_react(db, &post, outcome).await
}
