//! Network, KDF and file operations run outside the per-task coordinator.
//! Only the final story transaction and the task's terminal transition share it.
use super::*;
use ipc::{SyncRunModeV1, SyncRunOutcomePayloadV1, SyncStartInputV1};
use serde::{Deserialize, Serialize};
use sync_core::engine;

const SYNC: &str = "sync_run_v1";
const CONFIG_CHANGED: s::StoryCoreError = Domain("SYNC_CONFIG_CHANGED");
const RESTORED: s::StoryCoreError = Domain("RESTORE_GENERATION_MISMATCH");

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncRunTaskSpecV1 {
    mode: SyncRunModeV1,
    allow_initialize_remote: bool,
    target_key: String,
    config_generation: i64,
    restore_generation: u64,
}

pub(crate) async fn admit(store: &StoryStore, mgr: &Arc<TaskManager>, input: SyncStartInputV1) -> Result<TaskRecord, IpcErrorV1> {
    let store = store.operation().await;
    let request = required(input.request_id)?;
    let cfg = store.sync_context().current().await.map_err(|e| error(e.code()))?;
    cfg.ensure_ready().map_err(|e| error(e.code()))?;
    let spec = SyncRunTaskSpecV1 {
        mode: input.mode,
        allow_initialize_remote: input.allow_initialize_remote == Some(true),
        target_key: cfg.target_key,
        config_generation: cfg.config_generation,
        restore_generation: store.gate.current(),
    };
    let (version, json) = task_envelope::encode(&store, serde_json::to_string(&spec).map_err(|_| invalid())?)?;
    let result = mgr
        .submit_custom(request, SYNC.into(), "sync".into(), version, json)
        .await
        .map_err(ipc::convert::map_error)?;
    Ok(result.task)
}

pub(super) async fn promote_receipts(store: &StoryStore, mgr: &TaskManager, id: Option<&str>) -> s::Result<()> {
    let only = id.map(str::to_owned);
    let receipts = store
        .db
        .execute_control_read(move |tx| {
            let mut stmt = tx.prepare("SELECT task_id,request_id,attempt_id,result_json FROM sync_job_receipts WHERE ?1 IS NULL OR task_id=?1")?;
            let rows = stmt.query_map([only], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    s::GenerationReceipt {
                        task_id: row.get(0)?,
                        winning_attempt_id: row.get(2)?,
                        result_json: row.get(3)?,
                    },
                ))
            })?;
            Ok(rows.collect::<s::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    if receipts.is_empty() {
        return Ok(());
    }
    let tasks = task_envelope::identities(store, mgr, id, Some(SYNC)).await?;
    for (request, r) in receipts {
        let Some(meta) = tasks.get(&r.task_id) else {
            continue;
        };
        if meta.task_type == SYNC && meta.request_id == request && task_envelope::verify(store, meta.version, &meta.json).is_ok() {
            promote(mgr, r).await.map_err(|e| Domain(e.code()))?;
        }
    }
    Ok(())
}

struct SyncRunExecutor {
    store: StoryStore,
    manager: Weak<TaskManager>,
}
pub(super) fn register(mgr: &Arc<TaskManager>, store: &StoryStore) {
    mgr.register_executor(Arc::new(SyncRunExecutor {
        store: store.clone(),
        manager: Arc::downgrade(mgr),
    }));
}

#[async_trait::async_trait]
impl TaskExecutor for SyncRunExecutor {
    fn task_type(&self) -> &'static str {
        SYNC
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        let store = self.store.operation().await;
        let _lock = tokio::select! {
            biased;
            _=ctx.cancel_token().cancelled()=>return ExecutorOutcome::Cancelled,
            lock=store.sync_run_lock.lock()=>lock,
        };
        match self.run(&store, task, ctx).await {
            Ok(outcome) => outcome,
            Err(_) if ctx.is_cancelled() => ExecutorOutcome::Cancelled,
            Err(e) => {
                let code = e.code();
                if !matches!(code, "SYNC_CONFIG_CHANGED" | "RESTORE_GENERATION_MISMATCH") {
                    let id = task.id.clone();
                    let _ = store
                        .db
                        .execute_control_write(move |tx| {
                            tx.execute(
                                "UPDATE sync_device_config SET last_sync_at_ms=?1,last_sync_status='failed',last_sync_error=?2,updated_at=?1
                                 WHERE id=1 AND NOT EXISTS(SELECT 1 FROM sync_job_receipts WHERE task_id=?3)",
                                (s::now_ms(), code, id),
                            )?;
                            Ok(())
                        })
                        .await;
                }
                ExecutorOutcome::Failed(TaskErrorInfo::new(code, code, code == "SYNC_REMOTE_ERROR"))
            }
        }
    }
}

impl SyncRunExecutor {
    async fn run(&self, store: &StoryStore, task: &TaskRecord, ctx: &TaskContext) -> s::Result<ExecutorOutcome> {
        let (generation, json) = task_envelope::decode(task.spec_version, &task.spec_json)?;
        let spec: SyncRunTaskSpecV1 = serde_json::from_str(&json).map_err(|_| s::INVALID)?;
        if generation != store.gate.current() || generation != spec.restore_generation {
            return Err(RESTORED);
        }
        let context = store.sync_context();
        let cfg = context.current().await?;
        if cfg.config_generation != spec.config_generation || cfg.target_key != spec.target_key {
            return Err(CONFIG_CHANGED);
        }
        cfg.ensure_ready()?;
        let mode = ipc::phase1_commands::encode(spec.mode).map_err(|_| s::INVALID)?;
        let dispatch = async { ctx.authorize_dispatch().await.map(|_| ()).map_err(|e| Domain(e.code())) };
        let prepared = if cfg.target_kind == "lan_peer" {
            let dl = store.device_link.get().ok_or(Domain("SYNC_REMOTE_ERROR"))?;
            let peer_id = cfg.lan_peer_id.as_deref().ok_or(Domain("SYNC_NOT_CONFIGURED"))?;
            let target_key = cfg.lan_target_key.as_deref().ok_or(Domain("SYNC_NOT_CONFIGURED"))?;
            let target = dl.lan_peer_target(peer_id, target_key).await.map_err(|e| match e {
                crate::device_link::Error::Local("SYNC_CONFIG_CHANGED") => CONFIG_CHANGED,
                _ => Domain("SYNC_REMOTE_ERROR"),
            })?;
            tokio::select! {
                biased;
                _=ctx.cancel_token().cancelled()=>return Ok(ExecutorOutcome::Cancelled),
                out=engine::prepare_with_target(&context,&cfg,&target,&mode,spec.allow_initialize_remote,dispatch)=>out?,
            }
        } else {
            tokio::select! {
                biased;
                _=ctx.cancel_token().cancelled()=>return Ok(ExecutorOutcome::Cancelled),
                out=engine::prepare(&context,&cfg,&mode,spec.allow_initialize_remote,dispatch)=>out?,
            }
        };
        ctx.hit_failpoint("before_sync_finalize");
        let _guard = store.coordinator.lock(&task.id).await;
        if ctx.is_cancelled() {
            return Ok(ExecutorOutcome::Cancelled);
        }
        let mgr = self.manager.upgrade().ok_or(Domain("TASK_ENGINE_UNAVAILABLE"))?;
        let live = mgr.snapshot().await.map_err(|e| Domain(e.code()))?.tasks.into_iter().any(|t| {
            t.id == task.id
                && t.request_id == task.request_id
                && t.task_type == SYNC
                && t.status == TaskStatus::Running
                && t.active_attempt_id.as_deref() == Some(ctx.attempt_id.as_str())
        });
        if !live || ctx.is_cancelled() {
            return Ok(ExecutorOutcome::Cancelled);
        }
        let id = task.id.clone();
        let request = task.request_id.clone();
        let attempt = ctx.attempt_id.clone();
        let cancel = ctx.cancel_token().clone();
        let result = store
            .db
            .execute_control_write(move |tx| {
                if cancel.is_cancelled() {
                    return Err(Domain("TASK_CANCELLED"));
                }
                let (config, restore): (i64, i64) = tx.query_row(
                    "SELECT config_generation,restore_generation FROM sync_device_config JOIN story_meta USING(id) WHERE id=1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                if config != spec.config_generation {
                    return Err(CONFIG_CHANGED);
                }
                if restore as u64 != generation {
                    return Err(RESTORED);
                }
                let mut outcome: SyncRunOutcomePayloadV1 = serde_json::from_value(prepared.apply(tx, &id)?).map_err(|_| s::INVALID)?;
                outcome.visibility_epoch = Some(s::bump_visibility_epoch(tx)?.to_string());
                let result = serde_json::to_string(&outcome).map_err(|_| s::INVALID)?;
                if cancel.is_cancelled() {
                    return Err(Domain("TASK_CANCELLED"));
                }
                tx.execute(
                    "INSERT INTO sync_job_receipts(task_id,request_id,attempt_id,result_json,created_at) VALUES(?,?,?,?,?)",
                    (id, request, attempt, &result, s::now_ms()),
                )?;
                Ok(result)
            })
            .await?;
        store.refresh_visibility_epoch().await;
        ctx.hit_failpoint("after_sync_receipt");
        ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}
