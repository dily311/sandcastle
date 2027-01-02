//! Keep task-core's fingerprint input byte-for-byte stable before the first
//! replacement. The outer envelope never crosses the public IPC boundary.
use super::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PersistedTaskEnvelopeV2 {
    restore_generation: u64,
    spec: serde_json::Value,
}

pub(crate) fn encode_for_generation(restore_generation: u64, json: String) -> Result<(u32, String), IpcErrorV1> {
    match restore_generation {
        1 => Ok((1, json)),
        0 => Err(error("STORY_STORE_UNAVAILABLE")),
        restore_generation => {
            let envelope = PersistedTaskEnvelopeV2 {
                restore_generation,
                spec: serde_json::from_str(&json).map_err(|_| invalid())?,
            };
            Ok((2, serde_json::to_string(&envelope).map_err(|_| invalid())?))
        }
    }
}

pub(crate) fn encode(store: &StoryStore, json: String) -> Result<(u32, String), IpcErrorV1> {
    encode_for_generation(store.gate.current(), json)
}

pub(crate) fn decode(version: u32, json: &str) -> s::Result<(u64, Cow<'_, str>)> {
    match version {
        1 => Ok((1, Cow::Borrowed(json))),
        2 => {
            let v2: PersistedTaskEnvelopeV2 = serde_json::from_str(json).map_err(|_| s::INVALID)?;
            if v2.restore_generation <= 1 {
                return Err(s::INVALID);
            }
            Ok((v2.restore_generation, Cow::Owned(v2.spec.to_string())))
        }
        _ => Err(s::INVALID),
    }
}

pub(super) fn verify(store: &StoryStore, version: u32, json: &str) -> s::Result<()> {
    if decode(version, json)?.0 != store.gate.current() {
        return Err(Domain("RESTORE_GENERATION_MISMATCH"));
    }
    Ok(())
}

struct GuardedExecutor<E> {
    store: StoryStore,
    factory: fn(StoryStore) -> E,
    kind: &'static str,
}
pub(crate) fn register<E: TaskExecutor>(mgr: &TaskManager, store: &StoryStore, factory: fn(StoryStore) -> E) {
    mgr.register_executor(Arc::new(GuardedExecutor {
        store: store.clone(),
        factory,
        kind: factory(store.clone()).task_type(),
    }))
}
#[async_trait::async_trait]
impl<E: TaskExecutor> TaskExecutor for GuardedExecutor<E> {
    fn task_type(&self) -> &'static str {
        self.kind
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        let store = self.store.operation().await;
        let (generation, spec) = match decode(task.spec_version, &task.spec_json) {
            Ok(pair) => pair,
            Err(e) => return ExecutorOutcome::Failed(TaskErrorInfo::new(e.code(), e.code(), false)),
        };
        if generation != store.gate.current() {
            let code = "RESTORE_GENERATION_MISMATCH";
            return ExecutorOutcome::Failed(TaskErrorInfo::new(code, code, false));
        }
        let executor = (self.factory)(store.clone());
        if task.spec_version == 1 {
            executor.execute(task, ctx).await
        } else {
            let mut inner = task.clone();
            inner.spec_version = 1;
            inner.spec_json = spec.into_owned();
            executor.execute(&inner, ctx).await
        }
    }
}

// A full snapshot can omit older failed tasks. Match the scheduler's
// read-only fallback and verify the identity of tasks.db before using it.
pub(super) struct Identity {
    pub task_type: String,
    pub request_id: String,
    pub version: u32,
    pub json: String,
}
pub(super) async fn identities(store: &StoryStore, mgr: &TaskManager, id: Option<&str>, kind: Option<&'static str>) -> s::Result<HashMap<String, Identity>> {
    let tasks = mgr.snapshot().await.map_err(|e| Domain(e.code()))?.tasks;
    if tasks.len() < task_core::model::MAX_SNAPSHOT_TASKS || id.is_some_and(|id| tasks.iter().any(|t| t.id == id)) {
        return Ok(tasks
            .into_iter()
            .filter(|t| id.is_none_or(|id| id == t.id) && kind.is_none_or(|kind| kind == t.task_type))
            .map(|t| {
                (
                    t.id,
                    Identity {
                        task_type: t.task_type,
                        request_id: t.request_id,
                        version: t.spec_version,
                        json: t.spec_json,
                    },
                )
            })
            .collect());
    }
    let expected = mgr.meta().database_id.clone();
    let path = store.task_path.clone();
    let id = id.map(str::to_owned);
    tokio::task::spawn_blocking(move || {
        use s::rusqlite::{Connection, OpenFlags};
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if !db.prepare("SELECT 1 FROM meta WHERE database_id=?")?.exists([expected])? {
            return Err(s::StoryCoreError::Configuration);
        }
        let mut stmt =
            db.prepare("SELECT id,task_type,request_id,spec_version,spec_json FROM tasks WHERE (?1 IS NULL OR id=?1) AND (?2 IS NULL OR task_type=?2)")?;
        let rows = stmt.query_map((id, kind), |row| {
            Ok((
                row.get::<_, String>(0)?,
                Identity {
                    task_type: row.get(1)?,
                    request_id: row.get(2)?,
                    version: row.get(3)?,
                    json: row.get(4)?,
                },
            ))
        })?;
        Ok(rows.collect::<s::rusqlite::Result<_>>()?)
    })
    .await
    .map_err(|_| s::StoryCoreError::ActorLost)?
}

pub(crate) async fn verify_resume(store: &StoryStore, mgr: &TaskManager, id: &str) -> Result<(), IpcErrorV1> {
    if let Some(meta) = identities(store, mgr, Some(id), None).await.map_err(|e| error(e.code()))?.get(id) {
        verify(store, meta.version, &meta.json).map_err(|e| error(e.code()))?;
    }
    Ok(())
}

pub(crate) async fn submit_fake(
    store: &StoryStore,
    mgr: &Arc<TaskManager>,
    request: String,
    spec: task_core::FakeTaskSpec,
) -> Result<task_core::SubmitResult, task_core::TaskCoreError> {
    let store = store.operation().await;
    spec.validate()?;
    let json = serde_json::to_string(&spec).map_err(|e| task_core::TaskCoreError::InvalidInput(e.to_string()))?;
    let (version, json) = encode(&store, json).map_err(|err| task_core::TaskCoreError::InvalidInput(err.code))?;
    mgr.submit_custom(request, task_core::FAKE_TASK_TYPE.into(), spec.scope_key, version, json)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_literal_survives_restored_task_envelope() {
        let saved = serde_json::json!({"restore_generation":2,"spec":{
            "storyId":"s","requestId":"r","profileId":"p","channel":"scene",
            "speakerIds":["y"],"audienceIds":["y"],"groupSecretFilter":false,
            "userMessageBody":"/echo hi","userMessageLiteral":true
        }})
        .to_string();
        let (generation, raw) = decode(2, &saved).unwrap();
        assert_eq!(generation, 2);
        let spec: GenerateTaskSpecV1 = serde_json::from_str(&raw).unwrap();
        assert!(spec.user_message_literal);
        assert_eq!(spec.user_message_body.as_deref(), Some("/echo hi"));
    }
}
