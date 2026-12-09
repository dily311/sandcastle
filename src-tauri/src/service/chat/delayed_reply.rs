//! 폰 답장 지연 엔진 (ADR-036 추가, bug.md):
//! - 과거처럼 보낸 즉시 AI를 호출해 `deliverAt`으로 숨기지 않고, 엔진 자체가 `deliver_at`까지 대기한 뒤
//!   도착 시점에 `TaskManager` (`ChatJob::DelayedReply`)를 실행해 답장을 생성한다.
//! - 대기 중 사용자가 추가로 메시지를 보내면 새 메시지만 저장하고 단일 예약을 합쳐(coalesce)
//!   도착 시점에 쌓인 사용자 메시지를 한 번에 자연스럽게 답장한다 (토큰 낭비·순서 뒤틀림 방지).
//! - 예약 상태(`conversations.meta.pendingReply`)는 DB에 남아 앱 재시작·Android 절전 복귀 후에도 이어진다.
//!
//! 상태 머신(대화별):
//! ```text
//! Idle --(schedule)--> Scheduled { read_at, deliver_at, token }
//! Scheduled --(schedule / coalesce)--> Scheduled { read_at', deliver_at', new_token }
//! Scheduled --(cancel / manual turn)--> Idle
//! Scheduled --(timer elapsed / restore overdue)--> Idle + submit_auto(ChatJob::DelayedReply)
//! ```
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use crate::{
    db::{chat_ui, conn::DbPool, conversation::get_conversation},
    error::AppError,
    models::{
        conversation::{ChatTurn, ConversationMode},
        settings::{AppSetting, PluginSetting},
    },
    service::chat::{
        chat_manager::ChatManager,
        chat_task::{self, ChatJob},
        phone_life, proactive,
    },
    state::AppState,
    sys::{plugins, settings::SettingsState},
};

/// DB `conversations.meta.pendingReply`에 저장되는 지연 답장 예약
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingReply {
    pub read_at: i64,
    pub deliver_at: i64,
}

struct ScheduledSlot {
    deliver_at: i64,
    token: CancellationToken,
}

static SLOTS: LazyLock<Mutex<HashMap<String, ScheduledSlot>>> = LazyLock::new(Default::default);

fn slots() -> std::sync::MutexGuard<'static, HashMap<String, ScheduledSlot>> {
    SLOTS.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 대화 `meta.pendingReply` 읽기
pub fn pending_of(meta: Option<&Value>) -> Option<PendingReply> {
    meta.and_then(|m| m.get("pendingReply"))
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// 순수 전이 함수: 이미 예약된 답장이 있을 때 사용자가 중간에 메시지를 더 보낸 경우의 병합(coalesce) 규칙.
/// - 아직 도착 전이면 기존 예약을 뒤로 크게 미루지 않고 유지하되, 도착 직전(5초 미만)이었다면
///   새 메시지를 읽고 함께 답할 수 있도록 최소 5초 여유를 둔다.
/// - 이미 앞 메시지를 읽은 상태(`existing.read_at <= now`)라면 새 메시지는 2초 뒤 곧바로 읽는다.
pub fn coalesce(existing: Option<PendingReply>, new_read_at: i64, new_deliver_at: i64, now: i64) -> PendingReply {
    if let Some(prev) = existing.filter(|p| p.deliver_at > now) {
        let deliver_at = prev.deliver_at.max(now + 5_000);
        let read_at = if prev.read_at > now {
            prev.read_at.min(new_read_at).max(now + 2_000)
        } else {
            now + 2_000
        };
        PendingReply {
            read_at: read_at.min(deliver_at),
            deliver_at,
        }
    } else {
        PendingReply {
            read_at: new_read_at.min(new_deliver_at),
            deliver_at: new_deliver_at,
        }
    }
}

/// 대화의 지연 답장 예약을 취소하고 DB `meta.pendingReply`를 비운다.
pub async fn cancel(db: &DbPool, conversation_id: &str) {
    if let Some(prev) = slots().remove(conversation_id) {
        prev.token.cancel();
    }
    let _ = chat_ui::patch_conversation_meta(db, conversation_id, &json!({ "pendingReply": null })).await;
}

/// 메모리 타이머만 건다 (이미 DB에 저장된 예약을 복구하거나 새로 예약할 때 공용).
fn arm_timer(app: AppHandle, conversation_id: String, deliver_at: i64) {
    let token = CancellationToken::new();
    {
        let mut map = slots();
        if let Some(prev) = map.remove(&conversation_id) {
            prev.token.cancel();
        }
        map.insert(
            conversation_id.clone(),
            ScheduledSlot {
                deliver_at,
                token: token.clone(),
            },
        );
    }
    let wait_ms = (deliver_at - now_ms()).max(0) as u64;
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            _ = token.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
        }
        // 자신이 여전히 현재 슬롯인지 확인한 뒤 제거 (취소·재예약과의 경합 방지)
        {
            let mut map = slots();
            match map.get(&conversation_id) {
                Some(slot) if slot.deliver_at == deliver_at && !token.is_cancelled() => {
                    map.remove(&conversation_id);
                }
                _ => return,
            }
        }
        trigger_now(&app, &conversation_id).await;
    });
}

/// 예약된 시각에 도달한 대화의 지연 답장을 실제로 TaskManager에 제출한다.
async fn trigger_now(app: &AppHandle, conversation_id: &str) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let db = &state.db;
    let _ = chat_ui::patch_conversation_meta(db, conversation_id, &json!({ "pendingReply": null })).await;
    if !plugins::is_enabled(app, plugins::id::PHONE) {
        return;
    }
    // 이미 삭제되었거나 마지막 메시지가 사용자 메시지가 아니면(이미 답했으면) 조용히 끝낸다
    let Ok(last) = chat_ui::last_message(db, conversation_id).await else { return };
    if !last.is_some_and(|m| m.role == "user") {
        return;
    }
    // 이미 이 대화에 실행 중인 생성 작업이 있으면 중복 제출하지 않는다
    if chat_task::active_task_of(app, conversation_id).await.ok().flatten().is_some() {
        return;
    }
    if let Err(e) = chat_task::submit_auto(app, conversation_id, ChatJob::DelayedReply, plugins::id::PHONE, "답장 도착").await {
        eprintln!("[delayed-reply] 답장 작업을 시작하지 못함 ({conversation_id}): {e}");
    }
}

/// 지연 답장을 예약(또는 기존 예약과 병합)하고 DB와 메모리 타이머를 동기화한다.
pub async fn schedule(app: &AppHandle, db: &DbPool, conversation_id: &str, read_secs: u64, deliver_secs: u64) -> Result<PendingReply, AppError> {
    let now = now_ms();
    let existing = get_conversation(db, conversation_id).await.ok().and_then(|c| pending_of(c.meta.as_ref()));
    let pending = coalesce(existing, now + read_secs as i64 * 1000, now + deliver_secs as i64 * 1000, now);
    chat_ui::patch_conversation_meta(db, conversation_id, &json!({ "pendingReply": pending }))
        .await
        .map_err(AppError::from)?;
    arm_timer(app.clone(), conversation_id.to_string(), pending.deliver_at);
    Ok(pending)
}

/// 앱 시작·포그라운드 복귀 시 DB에 남아 있는 지연 답장 예약을 복구한다.
/// - 이미 시각이 지난 예약은 즉시 실행(catch-up)
/// - 아직 남은 예약은 타이머를 다시 건다
pub fn restore_all(app: &AppHandle) {
    if !plugins::is_enabled(app, plugins::id::PHONE) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else { return };
        let rows: Vec<(String, Option<String>)> =
            match sqlx::query_as("SELECT id, meta FROM conversations WHERE mode = 'phone' AND json_extract(meta, '$.pendingReply.deliverAt') IS NOT NULL")
                .fetch_all(&state.db)
                .await
            {
                Ok(r) => r,
                Err(_) => return,
            };
        let now = now_ms();
        for (conv_id, raw_meta) in rows {
            let meta = raw_meta.and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let Some(p) = pending_of(meta.as_ref()) else { continue };
            if p.deliver_at <= now {
                if let Some(prev) = slots().remove(&conv_id) {
                    prev.token.cancel();
                }
                trigger_now(&app, &conv_id).await;
            } else {
                let already_armed = slots().get(&conv_id).is_some_and(|s| s.deliver_at == p.deliver_at);
                if !already_armed {
                    arm_timer(app.clone(), conv_id, p.deliver_at);
                }
            }
        }
    });
}

/// `chat_send` 진입점: 폰 답장 반응(`reply_life`)이 켜져 있고 지연이 필요한 대화라면
/// 사용자 메시지만 즉시 저장하고 엔진 지연 타이머를 예약한 뒤 `ChatTurn { assistant: None, delayed_until: Some(...) }`을 돌려준다.
/// 지연 대상이 아니면 `Ok(None)`을 돌려 평소대로 즉시 생성 경로를 탄다.
pub async fn try_defer(app: &AppHandle, conversation_id: &str, text: &str, attachments: &[String], ghost: bool) -> Result<Option<ChatTurn>, AppError> {
    // 빈 보내기("응답 받기")는 사용자가 즉시 답을 요청한 것이므로 지연하지 않는다
    if text.trim().is_empty() && attachments.is_empty() {
        return Ok(None);
    }
    if !plugins::is_enabled(app, plugins::id::PHONE) {
        return Ok(None);
    }
    let reply_life = app
        .try_state::<SettingsState<PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| g.phone.reply_life))
        .unwrap_or(false);
    if !reply_life {
        return Ok(None);
    }
    let state = app.state::<AppState>();
    let settings = app.state::<SettingsState<AppSetting>>();
    let db = &state.db;
    let conv = get_conversation(db, conversation_id).await.map_err(AppError::from)?;
    if !matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone) {
        return Ok(None);
    }
    if conv.read_mode {
        return Ok(None);
    }

    let (me, other) = ChatManager::phone_sides_for_conv(db, &conv).await?;
    let sched_key = match other.kind.as_str() {
        "character" => other.id.clone(),
        "cast" => format!("cast:{}", other.id),
        _ => return Ok(None),
    };
    let sched = proactive::schedule_of(app, db, &sched_key).await;
    let Some(life) = phone_life::load(true, db, true, (&me.kind, &me.id), (&other.kind, &other.id), sched, 0).await else {
        return Ok(None);
    };

    // 최근 상대 답장 시각으로 대화 이어짐(모멘텀) 계산
    let last_reply_age_secs = crate::db::conversation::get_messages(db, conversation_id, 10, None)
        .await
        .ok()
        .and_then(|msgs| {
            msgs.into_iter()
                .rev()
                .find(|m| {
                    m.role == "assistant"
                        && !m
                            .meta
                            .as_ref()
                            .and_then(|v| v.pointer("/info/seenOnly"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                })
                .map(|m| ((now_ms() - m.created_at).max(0) / 1000) as u64)
        });
    let (deliver_secs, read_secs) = phone_life::delays_with_momentum(&life, last_reply_age_secs);
    if deliver_secs < 3 {
        return Ok(None);
    }

    // 실행 중인 자동 작업(예: 이전 지연 답장 생성)이 있으면 먼저 멈추고, 사용자 작업이면 busy 거절
    chat_task::preempt_auto_or_busy(app, conversation_id).await?;
    // 미리 써 둔 선톡은 새 사용자 메시지와 맞지 않으므로 지운다
    proactive::cancel_pending(app, proactive::Cancel::Conversation(conversation_id)).await;

    let pending = schedule(app, db, conversation_id, read_secs, deliver_secs).await?;
    let user_msg = ChatManager::save_deferred_user_message(app, db, &settings, &conv, &me, text, attachments, ghost, pending.read_at).await?;
    Ok(Some(ChatTurn {
        user: Some(user_msg),
        assistant: None,
        delayed_until: Some(pending.deliver_at),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_keeps_existing_window_and_gives_breathing_room() {
        let now = 100_000;
        // 1) 기존 예약 없음 → 새 예약 그대로
        let first = coalesce(None, now + 20_000, now + 60_000, now);
        assert_eq!(
            first,
            PendingReply {
                read_at: now + 20_000,
                deliver_at: now + 60_000
            }
        );

        // 2) 기존 예약이 아직 30초 남음(읽음은 아직 10초 뒤) → 기존 도착 시각 유지, 읽음은 더 빠른 쪽
        let second = coalesce(Some(first), now + 40_000, now + 90_000, now + 10_000);
        assert_eq!(second.deliver_at, first.deliver_at);
        assert_eq!(second.read_at, first.read_at);

        // 3) 기존 메시지를 이미 읽었고 도착까지 2초 남았을 때 추가 전송 → 최소 5초 여유, 새 메시지는 2초 뒤 읽음
        let near_now = first.deliver_at - 2_000;
        let third = coalesce(Some(first), near_now + 20_000, near_now + 60_000, near_now);
        assert_eq!(third.deliver_at, near_now + 5_000);
        assert_eq!(third.read_at, near_now + 2_000);
        assert!(third.read_at <= third.deliver_at);

        // 4) 이미 지난 예약은 무시하고 새로 예약
        let past = PendingReply {
            read_at: 10_000,
            deliver_at: 20_000,
        };
        let fresh = coalesce(Some(past), now + 15_000, now + 45_000, now);
        assert_eq!(
            fresh,
            PendingReply {
                read_at: now + 15_000,
                deliver_at: now + 45_000
            }
        );
    }
}
