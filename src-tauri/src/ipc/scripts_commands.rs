use super::phase1_commands::{ready, track};
use super::scripts_contract::*;
use super::{fence, AppState, IpcErrorV1};
use std::collections::HashMap;
use story_core::{self as s, StoryTransaction as Tx};
use tauri::State;

fn run_view(story_id: &str, run: s::ScriptRun) -> UserScriptRunV1 {
    UserScriptRunV1 {
        id: run.id,
        story_id: story_id.into(),
        script_id: run.script_id,
        logical_script_id: run.logical_script_id,
        script_version: run.script_version.to_string(),
        hook: run.hook,
        channel: run.channel,
        trigger_key: run.trigger_key,
        cause_seq: run.cause_seq.map(|seq| seq.to_string()),
        status: run.status,
        duration_ms: run.duration_ms.to_string(),
        summary_json: serde_json::json!(run.summary).to_string(),
        created_at_ms: run.created_at.to_string(),
    }
}

fn item_view(story_id: &str, item: s::StoryScript, last_run: Option<s::ScriptRun>) -> UserScriptItemV1 {
    UserScriptItemV1 {
        id: item.id,
        story_id: story_id.into(),
        name: item.name,
        enabled: item.enabled,
        sort_order: item.sort_order,
        order_key: item.order_key,
        data: item.data,
        approved: item.approved,
        needs_reapproval: !item.approved,
        current_sha256: item.current_sha256,
        created_at_ms: item.created_at.to_string(),
        updated_at_ms: item.updated_at.to_string(),
        last_run: last_run.map(|run| run_view(story_id, run)),
    }
}

impl UserScriptListInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<UserScriptListV1> {
        let (scripts_paused, items) = s::list_story_scripts(tx, &self.story_id)?;
        // One newest-first scan, with exactly the same authorization as the history page.
        let mut latest = HashMap::new();
        for run in s::list_script_runs(tx, &self.story_id, None, u32::MAX)? {
            latest.entry(run.script_id.clone()).or_insert(run);
        }
        let scripts = items
            .into_iter()
            .map(|item| {
                let run = latest.remove(&item.id);
                item_view(&self.story_id, item, run)
            })
            .collect();
        Ok(UserScriptListV1 { scripts_paused, scripts })
    }
}

impl UserScriptUpsertInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<UserScriptItemV1> {
        check_fence(tx, self.expected_visibility_epoch, self.expected_restore_generation)?;
        let item = s::upsert_story_script(
            tx,
            &self.story_id,
            s::StoryScriptInput {
                id: self.script_id,
                name: self.name,
                enabled: self.enabled,
                sort_order: self.sort_order,
                data: self.data,
            },
        )?;
        let last = s::list_script_runs(tx, &self.story_id, None, u32::MAX)?
            .into_iter()
            .find(|r| r.script_id == item.id);
        Ok(item_view(&self.story_id, item, last))
    }
}

fn check_fence(tx: &Tx<'_>, epoch: Option<String>, generation: Option<String>) -> s::Result<()> {
    fence(epoch, generation).map_err(|_| s::INVALID)?.check(tx)
}

impl UserScriptDeleteInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<()> {
        check_fence(tx, self.expected_visibility_epoch, self.expected_restore_generation)?;
        s::delete_story_script(tx, &self.story_id, &self.script_id)
    }
}

impl UserScriptSetApprovalInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<()> {
        check_fence(tx, self.expected_visibility_epoch, self.expected_restore_generation)?;
        s::set_script_approval(tx, &self.story_id, &self.script_id, self.approve, &self.expected_sha256)
    }
}

impl UserScriptSetStoryPauseInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<()> {
        check_fence(tx, self.expected_visibility_epoch, self.expected_restore_generation)?;
        s::set_story_scripts_paused(tx, &self.story_id, self.paused)
    }
}

impl UserScriptListRunsInputV1 {
    pub(crate) fn execute(self, tx: &Tx<'_>) -> s::Result<Vec<UserScriptRunV1>> {
        let runs = s::list_script_runs(tx, &self.story_id, self.channel.as_deref(), self.limit)?;
        Ok(runs.into_iter().map(|run| run_view(&self.story_id, run)).collect())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_list_v1(state: State<'_, AppState>, input: UserScriptListInputV1) -> Result<UserScriptListV1, IpcErrorV1> {
    ready(&state)?.db.execute_read(move |tx| input.execute(tx)).await.map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_upsert_v1(state: State<'_, AppState>, input: UserScriptUpsertInputV1) -> Result<UserScriptItemV1, IpcErrorV1> {
    ready(&state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| input.execute(tx))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_delete_v1(state: State<'_, AppState>, input: UserScriptDeleteInputV1) -> Result<(), IpcErrorV1> {
    ready(&state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| input.execute(tx))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_set_approval_v1(state: State<'_, AppState>, input: UserScriptSetApprovalInputV1) -> Result<(), IpcErrorV1> {
    ready(&state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| input.execute(tx))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_set_story_pause_v1(state: State<'_, AppState>, input: UserScriptSetStoryPauseInputV1) -> Result<(), IpcErrorV1> {
    ready(&state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| input.execute(tx))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_list_runs_v1(state: State<'_, AppState>, input: UserScriptListRunsInputV1) -> Result<Vec<UserScriptRunV1>, IpcErrorV1> {
    ready(&state)?.db.execute_read(move |tx| input.execute(tx)).await.map_err(|e| track(&state, e))
}

impl SendUserMessageInputV1 {
    /// `playing` says whether games are on, and with that whether these words may change their values.
    pub(crate) fn execute(self, tx: &Tx<'_>, uid: Option<String>, playing: bool) -> s::Result<s::EventRecord> {
        fence(Some(self.expected_visibility_epoch), Some(self.expected_restore_generation))
            .map_err(|_| s::INVALID)?
            .check(tx)?;
        if !matches!(self.kind.as_str(), "user" | "assistant" | "system")
            || !script_core::is_script_channel(&self.channel)
            || self.body.trim().is_empty()
            || self.attachments.len() > 4
        {
            return Err(s::INVALID);
        }
        let sight = s::authorize_visibility_scope(tx, &self.story_id, Some(&self.channel), Some(&self.audience_ids))?;
        s::authorize_write_audience(tx, &self.story_id, &self.channel, self.actor_id.as_deref(), &sight.viewers)?;
        if self.actor_id.as_ref().is_some_and(|a| !sight.viewers.contains(a)) || (self.kind == "user" && self.actor_id != sight.persona) {
            return Err(s::INVALID);
        }
        let mut meta = serde_json::json!({});
        if self.literal_draft {
            meta["literalDraft"] = true.into();
        }
        if !self.attachments.is_empty() {
            for sha in &self.attachments {
                if !tx
                    .prepare_cached("SELECT 1 FROM sync_blobs WHERE sha256=? AND mime_type LIKE 'image/%'")?
                    .exists([sha])?
                {
                    return Err(s::INVALID);
                }
                s::authorize_blob_read(tx, sha, Some(&self.story_id), Some(&self.channel), None)?;
            }
            meta["attachments"] = serde_json::json!(self.attachments);
        }
        if crate::variables::skips(tx, &self.story_id, playing)? {
            meta[crate::variables::SKIPPED] = true.into();
        }
        s::append_event(
            tx,
            s::AppendEventInput {
                story_id: self.story_id,
                uid,
                channel: self.channel,
                kind: self.kind,
                actor_id: self.actor_id,
                audience_ids: sight.viewers,
                place: None,
                body: self.body,
                at_ms: None,
                meta_json: Some(meta.to_string()),
            },
        )
    }
}

#[tauri::command]
#[specta::specta]
pub async fn send_user_message_v1(state: State<'_, AppState>, input: SendUserMessageInputV1) -> Result<super::EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let playing = store.settings.get().game_enabled;
    store
        .db
        .execute_write(move |tx| input.execute(tx, None, playing))
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}
#[tauri::command]
#[specta::specta]
pub async fn user_script_test_run_v1(state: State<'_, AppState>, input: UserScriptTestRunInputV1) -> Result<UserScriptExecutionV1, IpcErrorV1> {
    crate::script_runtime::test_run(&ready(&state)?.operation().await, input)
        .await
        .map_err(|e| track(&state, e))
}
#[tauri::command]
#[specta::specta]
pub async fn user_script_run_manual_v1(state: State<'_, AppState>, input: UserScriptRunManualInputV1) -> Result<UserScriptExecutionV1, IpcErrorV1> {
    crate::script_runtime::manual(&ready(&state)?.operation().await, input)
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn user_script_before_send_v1(state: State<'_, AppState>, input: UserScriptBeforeSendInputV1) -> Result<UserScriptBeforeSendResultV1, IpcErrorV1> {
    crate::script_runtime::before_send(&ready(&state)?.operation().await, input)
        .await
        .map_err(|e| track(&state, e))
}
