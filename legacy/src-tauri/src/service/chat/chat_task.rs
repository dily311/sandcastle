//! 채팅 생성 작업 (TaskType::ChatStream). 프로젝트 전반 ADR-002.
//!
//! - 커맨드(chat_send / chat_regenerate / phone_peek)는 `run`으로 작업을 제출하고 결과를 기다린다.
//!   프론트가 넘긴 스트리밍 Channel은 대화 id로 맡겨 두고 Executor가 꺼내 쓴다.
//! - 같은 대화에는 생성 작업이 하나만 돈다. 멈추기는 `cancel`(= TaskManager::cancel).
//! - 앱이 생성 중에 꺼지면 작업은 Interrupted로 남고, 사용자가 다시 시도(resume_task)하거나 버린다.
//!   다시 시도할 때는 Channel이 없으니 스트리밍 없이 만들고, 끝나면 chat:dialogue:done이 나간다.
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, AppHandle, Manager};

use crate::{
    commands::chat::into_app_error,
    db::{chat_ui, conn::DbPool},
    error::AppError,
    models::{
        ai_service::StreamPayload,
        conversation::{ChatTurn, Message},
        settings::AppSetting,
    },
    service::chat::{
        chat_manager::{ChatManager, TurnKind},
        rewrite::{self, AutoCtx},
    },
    state::AppState,
    sys::settings::SettingsState,
    task::{CreateTaskRequest, TaskContext, TaskError, TaskExecutor, TaskInfo, TaskManager, TaskOutput, TaskOwner, TaskStatus, TaskType},
};

/// 멈추기를 누른 뒤 받은 데까지 저장할 시간
const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// 작업 payload
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatJob {
    Send {
        text: String,
        attachments: Vec<String>,
        /// 대필을 거친 글 (사용자 메시지 meta.ghost)
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ghost: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        voice_call: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        voice_call_id: Option<String>,
    },
    Regenerate {
        swipe: bool,
        /// 이번 생성에만 붙이는 지시 (없으면 평범한 다시 생성). 예전에 저장된 작업에는 없으므로 기본값 필요
        #[serde(default, skip_serializing_if = "Option::is_none")]
        extra: Option<String>,
        /// 자동 재생성(3-B-4)이 낸 작업이면 묶인 메시지·시도 횟수. 사용자가 시작한 작업에는 없음
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auto: Option<AutoCtx>,
    },
    /// A user explicitly moved from the room's messenger to the normal conversation.
    Meet {
        from: String,
        operation_id: String,
    },
    Peek,
    /// 마지막 AI 메시지에 이어 쓰기 (5-E-26)
    Continue,
    /// 선톡 (5-A-7): 스케줄러가 낸 자동 작업. `deliver_at`이 있으면 미리 쓰는 선톡(5-A-6-3, 그때 보이고 알림은 예약)
    Proactive {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deliver_at: Option<i64>,
    },
    /// 엔진 지연 답장(ADR-036 추가): 도착 시각에 도달한 폰 대화의 자동 답장 생성
    DelayedReply,
}

/// 대화 id → 지금 기다리는 커맨드의 스트리밍 Channel
static STREAMS: LazyLock<Mutex<HashMap<String, Channel<StreamPayload>>>> = LazyLock::new(Default::default);

fn streams() -> std::sync::MutexGuard<'static, HashMap<String, Channel<StreamPayload>>> {
    STREAMS.lock().unwrap_or_else(|e| e.into_inner())
}

/// 커맨드가 끝나면(성공·실패·취소) Channel을 치운다
struct StreamSlot(String);
impl Drop for StreamSlot {
    fn drop(&mut self) {
        streams().remove(&self.0);
    }
}

pub struct ChatTaskExecutor {
    app: AppHandle,
}

impl ChatTaskExecutor {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

fn task_err(e: anyhow::Error) -> TaskError {
    TaskError::from(into_app_error(e))
}

/// 이 작업이 저장한 사용자 메시지가 대화의 마지막인가 (= 입력은 저장됐고 응답만 못 받음)
async fn input_already_saved(db: &DbPool, conversation_id: &str, task_id: &str) -> Result<bool, TaskError> {
    let last = chat_ui::last_message(db, conversation_id)
        .await
        .map_err(|e| TaskError::from(AppError::from(e)))?;
    Ok(last.is_some_and(|m| m.role == "user" && m.meta.as_ref().and_then(|v| v.get("taskId")).and_then(|v| v.as_str()) == Some(task_id)))
}

#[async_trait::async_trait]
impl TaskExecutor for ChatTaskExecutor {
    fn task_type(&self) -> TaskType {
        TaskType::ChatStream
    }

    fn cancel_grace(&self) -> Option<Duration> {
        Some(CANCEL_GRACE)
    }

    async fn execute(&self, task: &TaskInfo, ctx: &TaskContext) -> Result<TaskOutput, TaskError> {
        let job: ChatJob = task.payload_as()?;
        let conversation_id = task
            .owner_ref
            .clone()
            .ok_or_else(|| TaskError::InvalidPayload("대화 id(owner_ref)가 없음".into()))?;
        let state = self.app.state::<AppState>();
        let settings = self.app.state::<SettingsState<AppSetting>>();
        let db = &state.db;
        // 자동 재생성·선톡은 사용자의 화면에 스트리밍하지 않는다 (사용자 명령의 Channel을 가로채지 않음)
        let auto = match &job {
            ChatJob::Regenerate { auto, .. } => auto.clone(),
            _ => None,
        };
        let channel = if auto.is_some() || matches!(job, ChatJob::Proactive { .. } | ChatJob::DelayedReply) {
            None
        } else {
            streams().get(&conversation_id).cloned()
        };
        // 생성을 시작했다는 신호 (빈 조각): 화면은 이걸 받고서야 "입력 중"을 띄운다 (보내자마자·답을 미룰 때는 띄우지 않게)
        if let Some(c) = &channel {
            let _ = c.send(StreamPayload { chunk: String::new() });
        }

        // 바로 보이는 선톡만 지금 알림 (미리 쓴 것은 보일 시각에 예약 알림)
        let proactive_now = matches!(job, ChatJob::Proactive { deliver_at: None });
        let proactive_later = matches!(job, ChatJob::Proactive { deliver_at: Some(_) });
        let kind = match job {
            ChatJob::Peek => {
                let saved = ChatManager
                    .peek(&self.app, db, &settings, &conversation_id, channel, ctx.cancel_token())
                    .await
                    .map_err(task_err)?;
                if let Some(m) = saved.iter().rev().find(|m| m.role == "assistant") {
                    let avatar = char_avatar_for_conv(db, &conversation_id).await;
                    crate::service::notify::reply_done(
                        &self.app,
                        &conversation_id,
                        m.name.as_deref().unwrap_or("AI"),
                        avatar.as_deref(),
                        Some(&m.content),
                    );
                }
                return Ok(TaskOutput::Messages {
                    message_ids: saved.into_iter().map(|m| m.id).collect(),
                });
            }
            ChatJob::Regenerate { swipe, extra, auto } => TurnKind::Regenerate { swipe, extra, auto },
            ChatJob::Meet { from, operation_id } => TurnKind::Meet { from, operation_id },
            ChatJob::Continue => TurnKind::Continue,
            ChatJob::Proactive { deliver_at } => TurnKind::Proactive { deliver_at },
            ChatJob::DelayedReply => TurnKind::DelayedReply,
            ChatJob::Send {
                text,
                attachments,
                ghost,
                voice_call,
                voice_call_id,
            } => {
                let saved = input_already_saved(db, &conversation_id, &task.id).await?;
                if voice_call {
                    TurnKind::VoiceCall {
                        text: (!saved).then_some(text),
                        id: voice_call_id,
                    }
                } else if saved {
                    TurnKind::Reply
                } else {
                    TurnKind::Send(text, attachments, ghost)
                }
            }
        };
        let turn = match ChatManager
            .turn(&self.app, db, &settings, &conversation_id, kind, channel, ctx.cancel_token(), Some(&task.id))
            .await
        {
            Ok(t) => t,
            Err(e) => {
                let e = into_app_error(e);
                if let Some(a) = &auto {
                    // 자동 재생성이 실패·취소됨: 원본은 그대로, 사슬은 여기서 끝 (같은 요청을 다시 보내지 않는다)
                    let code = e.to_response().code;
                    let cancelled = matches!(code, crate::error::ErrorCode::AiRequestCancelled | crate::error::ErrorCode::TaskCancelled);
                    rewrite::on_failed(&self.app, db, &conversation_id, a, &format!("{code:?}"), cancelled).await;
                }
                return Err(TaskError::from(e));
            }
        };
        let assistant = turn.assistant.ok_or_else(|| TaskError::from(AppError::internal("응답 메시지가 없음")))?;
        // linter가 걸었고 자동 재생성이 켜져 있으면 다음 시도를 예약, 아니면 사슬이 끝난 것이니 마무리
        if let Some(p) = rewrite::pending_of(&assistant) {
            rewrite::schedule(&self.app, &conversation_id, &assistant, p);
        } else {
            if let Some(a) = &auto {
                rewrite::finish_chain(&self.app, db, &conversation_id, &assistant, a.attempt).await;
            }
            // 앱이 가려져 있으면 알림 (재개·자동 재생성 마무리·지연 답장 도착 포함).
            // 읽씹(seenOnly)과 알림을 끈 대화(5-J-6)는 울리지 않는다.
            let seen_only = assistant
                .meta
                .as_ref()
                .and_then(|m| m.pointer("/info/seenOnly"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let name = assistant.name.as_deref().unwrap_or("AI");
            let conv = crate::db::conversation::get_conversation(db, &conversation_id).await.ok();
            let muted = conv
                .as_ref()
                .and_then(|c| c.meta.as_ref())
                .and_then(|m| m.get("chatMuted").and_then(|v| v.as_bool()))
                .unwrap_or(false);
            if muted || seen_only || assistant.meta.as_ref().and_then(|m| m.pointer("/info/voiceCall")).and_then(|v| v.as_bool()) == Some(true) {
                // 알림 없음
            } else {
                let avatar = match conv.as_ref() {
                    Some(c) => crate::db::conversation::get_character(db, &c.character_id).await.ok().and_then(|ch| ch.avatar),
                    None => None,
                };
                if proactive_now {
                    crate::service::notify::proactive_arrived(&self.app, &conversation_id, name, avatar.as_deref(), Some(&assistant.content));
                } else if proactive_later {
                    // 보일 시각에 OS 예약 알림 (5-A-6-4, Android)
                    if let Some(at) = assistant.meta.as_ref().and_then(|m| m.pointer("/info/deliverAt")).and_then(|v| v.as_i64()) {
                        crate::service::notify::schedule_proactive(
                            &self.app,
                            &conversation_id,
                            name,
                            avatar.as_deref(),
                            Some(&assistant.content),
                            &assistant.id,
                            at,
                        );
                    }
                } else {
                    crate::service::notify::reply_done(&self.app, &conversation_id, name, avatar.as_deref(), Some(&assistant.content));
                }
            }
        }
        let mut ids: Vec<String> = turn.user.into_iter().map(|m| m.id).collect();
        ids.push(assistant.id);
        Ok(TaskOutput::Messages { message_ids: ids })
    }
}

async fn char_avatar_for_conv(db: &crate::db::conn::DbPool, conversation_id: &str) -> Option<String> {
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await.ok()?;
    crate::db::conversation::get_character(db, &conv.character_id).await.ok()?.avatar
}

fn manager(app: &AppHandle) -> Result<Arc<TaskManager>, AppError> {
    app.try_state::<Arc<TaskManager>>()
        .map(|m| m.inner().clone())
        .ok_or_else(|| AppError::internal("TaskManager가 초기화되지 않았습니다"))
}

/// 이 대화에서 대기 중이거나 실행 중인 생성 작업
pub(crate) async fn active_task_of(app: &AppHandle, conversation_id: &str) -> Result<Option<TaskInfo>, AppError> {
    active_task(&*manager(app)?, conversation_id).await
}

/// 자동 작업을 낸다 (기다리지 않음, 다시 시도 없음). `run_by = auto` — 예산 한도가 막고, 사용자가 보내면 먼저 멈춘다.
/// 기능: 자동 재생성 `rewrite`, 선톡 `proactive`
pub(crate) async fn submit_auto(app: &AppHandle, conversation_id: &str, job: ChatJob, feature: &str, label: &str) -> Result<(), AppError> {
    let manager = manager(app)?;
    let payload = serde_json::to_value(&job).map_err(|e| AppError::internal(e.to_string()))?;
    manager
        .submit(
            CreateTaskRequest::new(TaskType::ChatStream, TaskOwner::Chat, payload)
                .owner_ref(conversation_id)
                .feature(feature)
                .label(label)
                .run_by(crate::task::RunBy::Auto),
        )
        .await?;
    Ok(())
}

async fn active_task(manager: &TaskManager, conversation_id: &str) -> Result<Option<TaskInfo>, AppError> {
    Ok(manager
        .list_by_owner_ref(conversation_id)
        .await?
        .into_iter()
        .find(|t| t.task_type == TaskType::ChatStream && matches!(t.status, TaskStatus::Pending | TaskStatus::Running)))
}

/// 이 대화에서 사용자 작업이 돌고 있으면 busy 오류, 자동 작업(자동 재생성·선톡·지연 답장)이면 취소 후 완료를 기다린다.
pub(crate) async fn preempt_auto_or_busy(app: &AppHandle, conversation_id: &str) -> Result<(), AppError> {
    let manager = manager(app)?;
    let busy = || AppError::validation("이미 응답을 만드는 중", None);
    if let Some(t) = active_task(&manager, conversation_id).await? {
        if t.run_by != crate::task::RunBy::Auto {
            return Err(busy());
        }
        manager.cancel(&t.id).await?;
        for _ in 0..30 {
            if active_task(&manager, conversation_id).await?.is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if active_task(&manager, conversation_id).await?.is_some() {
            return Err(busy());
        }
    }
    Ok(())
}

/// 작업을 제출하고 끝날 때까지 기다린다. 저장된 메시지를 저장 순서대로 돌려준다.
pub async fn run(app: &AppHandle, conversation_id: &str, job: ChatJob, channel: Channel<StreamPayload>) -> Result<Vec<Message>, AppError> {
    let manager = manager(app)?;
    let busy = || AppError::validation("이미 응답을 만드는 중", None);
    let _slot = {
        let mut map = streams();
        if map.contains_key(conversation_id) {
            return Err(busy());
        }
        map.insert(conversation_id.to_string(), channel);
        StreamSlot(conversation_id.to_string())
    };
    preempt_auto_or_busy(app, conversation_id).await?;

    // 사용자가 직접 보내기/이어쓰기/다시 생성을 하면 기존 지연 답장 예약은 취소한다
    if matches!(
        job,
        ChatJob::Send { .. } | ChatJob::Meet { .. } | ChatJob::Continue | ChatJob::Regenerate { .. }
    ) {
        super::delayed_reply::cancel(&app.state::<AppState>().db, conversation_id).await;
    }
    // 사용자가 그 대화에 보내면 미리 써 둔 선톡은 맞지 않게 되므로 지운다 (5-A-6-5)
    if matches!(job, ChatJob::Send { .. }) {
        super::proactive::cancel_pending(app, super::proactive::Cancel::Conversation(conversation_id)).await;
    }

    // 실행 기록에 보일 기능·이름: 폰 대화면 phone, 아니면 chat
    let is_phone = crate::db::conversation::get_conversation(&app.state::<AppState>().db, conversation_id)
        .await
        .is_ok_and(|c| c.mode == "phone");
    let feature = if is_phone { crate::sys::plugins::id::PHONE } else { "chat" };
    let label = match &job {
        ChatJob::Send { voice_call: true, .. } => "전화 통화",
        ChatJob::Send { .. } => "응답 생성",
        ChatJob::Meet { .. } => "대화 전환",
        ChatJob::Continue => "이어 쓰기",
        ChatJob::Regenerate { extra: Some(_), .. } => "지시와 함께 다시 생성",
        ChatJob::Regenerate { swipe: true, .. } => "다른 응답",
        ChatJob::Regenerate { swipe: false, .. } => "다시 생성",
        ChatJob::Peek => "엿보기",
        ChatJob::Proactive { .. } => "선톡",
        ChatJob::DelayedReply => "답장 도착",
    };
    let payload = serde_json::to_value(&job).map_err(|e| AppError::internal(e.to_string()))?;
    let handle = manager
        .submit(
            CreateTaskRequest::new(TaskType::ChatStream, TaskOwner::Chat, payload)
                .owner_ref(conversation_id)
                .feature(feature)
                .label(label),
        )
        .await?;
    let ids = match handle.wait().await.map_err(AppError::from)? {
        TaskOutput::Messages { message_ids } => message_ids,
        other => return Err(AppError::internal(format!("채팅 작업의 결과 형식이 다름: {other:?}"))),
    };

    let db = &app.state::<AppState>().db;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(chat_ui::get_message(db, &id).await.map_err(AppError::from)?);
    }
    Ok(out)
}

/// 보내기·다시 생성 결과를 화면용 한 차례로
pub fn into_turn(mut messages: Vec<Message>) -> Result<ChatTurn, AppError> {
    let assistant = messages.pop().ok_or_else(|| AppError::internal("응답 메시지가 없음"))?;
    Ok(ChatTurn {
        user: messages.pop(),
        assistant: Some(assistant),
        delayed_until: None,
    })
}

/// 진행 중인 생성 멈추기 (받은 데까지는 저장됨). 멈출 게 있었으면 true
pub async fn cancel(app: &AppHandle, conversation_id: &str) -> Result<bool, AppError> {
    let manager = manager(app)?;
    match active_task(&manager, conversation_id).await? {
        Some(task) => manager.cancel(&task.id).await.map(|_| true),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_payload_round_trip() {
        let jobs = [
            ChatJob::Send {
                text: "안녕".into(),
                attachments: vec!["a.png".into()],
                ghost: false,
                voice_call: true,
                voice_call_id: Some("call-1".into()),
            },
            ChatJob::Send {
                text: "대필한 글".into(),
                attachments: vec![],
                ghost: true,
                voice_call: false,
                voice_call_id: None,
            },
            ChatJob::Continue,
            ChatJob::Regenerate {
                swipe: true,
                extra: None,
                auto: None,
            },
            ChatJob::Regenerate {
                swipe: false,
                extra: Some("묘사는 짧게".into()),
                auto: None,
            },
            ChatJob::Regenerate {
                swipe: true,
                extra: Some("다음 표현은 쓰지 말 것".into()),
                auto: Some(AutoCtx {
                    message_id: "m".into(),
                    swipe_id: 1,
                    attempt: 2,
                    max: 3,
                    rules: vec!["banned".into()],
                }),
            },
            ChatJob::Meet {
                from: "phone".into(),
                operation_id: "operation".into(),
            },
            ChatJob::Peek,
            ChatJob::Proactive { deliver_at: None },
            ChatJob::Proactive { deliver_at: Some(1_800_000) },
        ];
        for job in jobs {
            let v = serde_json::to_value(&job).unwrap();
            assert_eq!(serde_json::from_value::<ChatJob>(v).unwrap(), job);
        }
        assert_eq!(serde_json::to_value(ChatJob::Peek).unwrap(), serde_json::json!({ "kind": "peek" }));
        assert_eq!(
            serde_json::to_value(ChatJob::Proactive { deliver_at: None }).unwrap(),
            serde_json::json!({ "kind": "proactive" })
        );
        // 지시가 생기기 전에 저장된 작업도 읽힌다
        let old = serde_json::json!({ "kind": "regenerate", "swipe": true });
        assert_eq!(
            serde_json::from_value::<ChatJob>(old).unwrap(),
            ChatJob::Regenerate {
                swipe: true,
                extra: None,
                auto: None
            }
        );
    }
}
