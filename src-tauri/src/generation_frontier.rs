//! A generation group is one thing the person asked for: its first task and every retry and
//! resume of it. Only the group's current try may run, be tried again, or be kept, and the
//! group keeps one result. Asking again with the same operation id answers the same way.
use super::*;
use task_core::{TaskCoreError, TaskQuery};

pub(crate) const GENERATION_TYPES: [&str; 2] = [GENERATE, actions::GENERATE_ACTION];
const FRONTIER_MOVED: s::StoryCoreError = Domain("FRONTIER_MOVED");
const GROUP_CLAIMED: s::StoryCoreError = Domain("GENERATION_GROUP_CLAIMED");
const GROUP_BUSY: s::StoryCoreError = Domain("GENERATION_GROUP_BUSY");
const RETRY_TARGET_NOT_FOUND: &str = "RETRY_TARGET_NOT_FOUND";

fn core(e: TaskCoreError) -> IpcErrorV1 {
    ipc::convert::map_error(e)
}
fn story_error(e: s::StoryCoreError) -> IpcErrorV1 {
    error(e.code())
}

/// What a request asks for, apart from when it was asked and what was already shown.
pub(crate) fn fingerprint<T: serde::Serialize>(spec: &T) -> Result<String, IpcErrorV1> {
    let mut value = serde_json::to_value(spec).map_err(|_| invalid())?;
    if let Some(fields) = value.as_object_mut() {
        for volatile in ["expectedVisibilityEpoch", "expectedRestoreGeneration", "acknowledgeUnresolvedDispatch"] {
            fields.remove(volatile);
        }
    }
    Ok(format!("{:x}", Sha256::digest(value.to_string())))
}

/// The try a task stands on: the one running or last made, or the next one while it waits.
pub(crate) fn current_attempt(task: &TaskRecord) -> String {
    match task.attempts.last() {
        Some(a) if task.status != TaskStatus::Pending => a.id.clone(),
        _ => s::pending_attempt(&task.id),
    }
}

pub(crate) async fn group_of(store: &StoryStore, request: &str) -> s::Result<String> {
    let key = request.to_owned();
    Ok(store
        .db
        .execute_control_read(move |tx| s::group_of_request(tx, &key))
        .await?
        .unwrap_or_else(|| request.to_owned()))
}

/// Run by an executor before anything is paid for. A task that is no longer its group's current
/// try, or whose group already kept a result, stops here.
pub(crate) fn pass(tx: &Tx<'_>, group: &str, story: &str, task: &TaskRecord, attempt: &str) -> s::Result<()> {
    if s::group_claimed(tx, group)? {
        return Err(GROUP_CLAIMED);
    }
    if s::frontier(tx, group)?.is_some_and(|f| f.task_id != task.id) {
        return Err(FRONTIER_MOVED);
    }
    s::advance_frontier(tx, group, story, &task.id, attempt)?;
    if s::reservation(tx, &task.request_id)?.is_some_and(|r| r.status == "reserved" && r.op_kind != "resume") {
        s::settle_reservation(tx, &task.request_id, "registered", Some(&task.id))?;
    }
    Ok(())
}

/// The task an operation made, if it made one before the app stopped.
async fn made_by(mgr: &TaskManager, r: &s::Reservation) -> Result<Option<TaskRecord>, TaskCoreError> {
    if r.op_kind == "resume" {
        return match mgr.resume_op_task(&r.op_id).await? {
            Some(task) => mgr.get_task(&task).await,
            None => Ok(None),
        };
    }
    Ok(mgr.query(TaskQuery::Requests(vec![r.op_id.clone()])).await?.pop())
}

async fn settle(store: &StoryStore, r: &s::Reservation, made: Option<&TaskRecord>) -> s::Result<()> {
    settle_op(store, &r.op_id, &r.group, &r.story_id, made).await
}
async fn settle_op(store: &StoryStore, op: &str, group: &str, story: &str, made: Option<&TaskRecord>) -> s::Result<()> {
    let (op, group, story) = (op.to_owned(), group.to_owned(), story.to_owned());
    let made = made.map(|t| (t.id.clone(), current_attempt(t)));
    store
        .db
        .execute_control_write(move |tx| match made {
            Some((task, attempt)) => {
                s::settle_reservation(tx, &op, "registered", Some(&task))?;
                s::advance_frontier(tx, &group, &story, &task, &attempt)
            }
            None => s::settle_reservation(tx, &op, "released", None),
        })
        .await
}

/// Brings the group's current try up to what tasks.db holds now. A try that began after the
/// last look, even one cancelled before it ran, retires the one before it.
pub(crate) async fn reconcile_group_frontier(store: &StoryStore, mgr: &TaskManager, group: &str) -> s::Result<()> {
    let key = group.to_owned();
    let (frontier, reservations) = store
        .db
        .execute_control_read(move |tx| Ok((s::frontier(tx, &key)?, s::group_reservations(tx, &key)?)))
        .await?;
    let mut latest = None;
    for r in &reservations {
        let made = match r.status.as_str() {
            "reserved" => {
                let made = made_by(mgr, r).await.map_err(|e| Domain(e.code()))?;
                settle(store, r, made.as_ref()).await?;
                made.map(|t| t.id)
            }
            "registered" => r.task_id.clone(),
            _ => None,
        };
        if r.op_kind != "resume" {
            if let Some(task) = made {
                latest = Some((task, r.story_id.clone()));
            }
        }
    }
    let Some((task_id, story)) = latest.or_else(|| frontier.as_ref().map(|f| (f.task_id.clone(), f.story_id.clone()))) else {
        return Ok(());
    };
    let Some(task) = mgr.get_task(&task_id).await.map_err(|e| Domain(e.code()))? else {
        return Ok(());
    };
    let attempt = current_attempt(&task);
    if frontier.as_ref().is_some_and(|f| f.task_id == task.id && f.attempt_id == attempt) {
        return Ok(());
    }
    let (group, story) = (group.to_owned(), frontier.map_or(story, |f| f.story_id));
    store
        .db
        .execute_control_write(move |tx| s::advance_frontier(tx, &group, &story, &task.id, &attempt))
        .await
}

/// After a restart: operations left halfway are settled, and every live generation task of this
/// restore has its group's current try written down again.
pub(crate) async fn recover(store: &StoryStore, mgr: &TaskManager) -> s::Result<()> {
    if !store.db.execute_control_read(s::user_scripts_installed).await? {
        return Ok(());
    }
    let reserved = store.db.execute_control_read(|tx| s::reservations_with_status(tx, "reserved")).await?;
    let mut groups: Vec<String> = reserved.iter().map(|r| r.group.clone()).collect();
    groups.extend(
        store
            .db
            .execute_control_read(|tx| s::reservations_with_status(tx, "registered"))
            .await?
            .into_iter()
            .map(|r| r.group),
    );
    groups.sort();
    groups.dedup();
    for group in &groups {
        reconcile_group_frontier(store, mgr, group).await?;
    }
    let types = GENERATION_TYPES.iter().map(|t| t.to_string()).collect();
    let tasks = mgr.query(TaskQuery::Types(types)).await.map_err(|e| Domain(e.code()))?;
    let current = store.gate.current();
    let live: Vec<TaskRecord> = tasks
        .into_iter()
        .filter(|t| t.status != TaskStatus::Completed && task_envelope::decode(t.spec_version, &t.spec_json).is_ok_and(|(g, _)| g == current))
        .collect();
    store
        .db
        .execute_control_write(move |tx| {
            for task in &live {
                let Some((story, _)) = task.scope_key.strip_prefix("story:").and_then(|r| r.split_once(':')) else {
                    continue;
                };
                let Some(effective) = ipc::convert::resolve_effective_story_id(tx, story, &task.request_id)? else {
                    continue;
                };
                if !s::raw_story_meta(tx, &effective)?.is_some_and(|m| m.deleted_at.is_none() && !m.purged) {
                    continue;
                }
                let group = s::group_of_request(tx, &task.request_id)?.unwrap_or_else(|| task.request_id.clone());
                if s::frontier(tx, &group)?.is_none() && s::frontier_of_task(tx, &task.id)?.is_none() {
                    s::advance_frontier(tx, &group, &effective, &task.id, &current_attempt(task))?;
                }
            }
            Ok(())
        })
        .await
}

/// One operation on a group: a first submission, a retry of a stopped try, or a resume.
pub(crate) struct Ask {
    pub op: String,
    pub kind: &'static str,
    pub story: String,
    pub fingerprint: Option<String>,
    pub predecessor: Option<String>,
    pub acknowledge: bool,
}

/// The group a retry continues: the group of the task that made the stopped try.
pub(crate) async fn group_of_attempt(store: &StoryStore, mgr: &TaskManager, attempt: &str) -> Result<(String, TaskRecord), IpcErrorV1> {
    let task = match attempt.strip_prefix("pending:") {
        Some(task) => mgr.get_task(task).await.map_err(core)?,
        None => mgr.query(TaskQuery::Attempts(vec![attempt.to_owned()])).await.map_err(core)?.pop(),
    };
    let task = task
        .filter(|t| GENERATION_TYPES.contains(&t.task_type.as_str()))
        .ok_or_else(|| error(RETRY_TARGET_NOT_FOUND))?;
    Ok((group_of(store, &task.request_id).await.map_err(story_error)?, task))
}

/// Every try ever made in the group, of every task in it.
async fn group_attempts(store: &StoryStore, mgr: &TaskManager, group: &str, also: &TaskRecord) -> Result<Vec<task_core::AttemptRecord>, IpcErrorV1> {
    let key = group.to_owned();
    let mut requests: Vec<String> = store
        .db
        .execute_control_read(move |tx| s::group_reservations(tx, &key))
        .await
        .map_err(story_error)?
        .into_iter()
        .filter(|r| r.op_kind != "resume")
        .map(|r| r.op_id)
        .collect();
    requests.push(group.to_owned());
    requests.push(also.request_id.clone());
    requests.sort();
    requests.dedup();
    let mut tasks = mgr.query(TaskQuery::Requests(requests)).await.map_err(core)?;
    tasks.sort_by(|a, b| a.id.cmp(&b.id));
    tasks.dedup_by(|a, b| a.id == b.id);
    Ok(tasks.into_iter().flat_map(|t| t.attempts).collect())
}

/// Finds an earlier answer to the same operation before anything else is checked, so a resend
/// after a lost reply, or after the queue was full, gets the same task. A new operation must stand
/// on the group's current try. The caller holds the group's lock. An earlier answer is returned.
pub(crate) async fn acquire(
    store: &StoryStore,
    mgr: &TaskManager,
    ask: &Ask,
    group: &str,
    predecessor: Option<&TaskRecord>,
) -> Result<Option<TaskRecord>, IpcErrorV1> {
    let op = ask.op.clone();
    if let Some(r) = store.db.execute_control_read(move |tx| s::reservation(tx, &op)).await.map_err(story_error)? {
        if r.op_kind != ask.kind || r.expected_task_fingerprint != ask.fingerprint || r.group != group {
            return Err(core(TaskCoreError::IdempotencyConflict));
        }
        match r.status.as_str() {
            "registered" => {
                let id = r.task_id.clone().ok_or_else(invalid)?;
                return mgr.get_task(&id).await.map_err(core)?.map(Some).ok_or_else(|| error("TASK_NOT_FOUND"));
            }
            "reserved" => {
                let made = made_by(mgr, &r).await.map_err(core)?;
                settle(store, &r, made.as_ref()).await.map_err(story_error)?;
                if let Some(task) = made {
                    return Ok(Some(task));
                }
            }
            _ => {}
        }
    }
    reconcile_group_frontier(store, mgr, group).await.map_err(story_error)?;
    if let Some(task) = predecessor {
        let allowed: &[TaskStatus] = if ask.kind == "resume" {
            &[TaskStatus::Failed, TaskStatus::Interrupted]
        } else {
            &[TaskStatus::Failed, TaskStatus::Cancelled, TaskStatus::Interrupted]
        };
        if !allowed.contains(&task.status) {
            return Err(core(TaskCoreError::InvalidTransition {
                from: task.status,
                to: TaskStatus::Pending,
            }));
        }
        if ask.kind == "retry" && !ask.acknowledge && task_core::has_unresolved_effect(&group_attempts(store, mgr, group, task).await?) {
            return Err(core(TaskCoreError::RiskAcknowledgmentRequired));
        }
    }
    let r = s::Reservation {
        op_id: ask.op.clone(),
        op_kind: ask.kind.into(),
        group: group.to_owned(),
        story_id: ask.story.clone(),
        predecessor_attempt_id: ask.predecessor.clone(),
        expected_task_fingerprint: ask.fingerprint.clone(),
        task_id: predecessor.filter(|_| ask.kind == "resume").map(|t| t.id.clone()),
        status: "reserved".into(),
    };
    store
        .db
        .execute_control_write(move |tx| {
            if s::group_claimed(tx, &r.group)? {
                return Err(GROUP_CLAIMED);
            }
            if s::group_reserved_by_other(tx, &r.group, &r.op_id)? {
                return Err(GROUP_BUSY);
            }
            if let Some(expected) = &r.predecessor_attempt_id {
                if s::frontier(tx, &r.group)?.is_none_or(|f| &f.attempt_id != expected) {
                    return Err(FRONTIER_MOVED);
                }
            }
            s::reserve(tx, &r)
        })
        .await
        .map_err(story_error)?;
    Ok(None)
}

/// The operation's task is in tasks.db: the group moves on to it.
pub(crate) async fn registered(store: &StoryStore, op: &str, group: &str, story: &str, task: &TaskRecord) -> Result<(), IpcErrorV1> {
    settle_op(store, op, group, story, Some(task)).await.map_err(story_error)
}
pub(crate) async fn released(store: &StoryStore, op: &str) {
    let op = op.to_owned();
    // A release that does not land is found by the next look at the group.
    let _ = store.db.execute_control_write(move |tx| s::settle_reservation(tx, &op, "released", None)).await;
}

/// Submits a generation task inside its group. `submit` runs once at most, under the group's lock.
pub(crate) async fn admit_in_group<F, Fut>(
    store: &StoryStore,
    mgr: &Arc<TaskManager>,
    request: &str,
    story: &str,
    fingerprint: String,
    retry: Option<(String, bool)>,
    submit: F,
) -> Result<task_core::SubmitResult, IpcErrorV1>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<task_core::SubmitResult, IpcErrorV1>>,
{
    let (group, predecessor) = match &retry {
        Some((attempt, _)) => {
            let (group, task) = group_of_attempt(store, mgr, attempt).await?;
            (group, Some(task))
        }
        None => (request.to_owned(), None),
    };
    let _group = store.groups.lock(&group).await;
    let _transition = match &predecessor {
        Some(task) => Some(guard_transition(store, mgr, &task.id).await?),
        None => None,
    };
    let predecessor = match predecessor {
        Some(task) => mgr.get_task(&task.id).await.map_err(core)?,
        None => None,
    };
    let ask = Ask {
        op: request.to_owned(),
        kind: if retry.is_some() { "retry" } else { "initial" },
        story: story.to_owned(),
        fingerprint: Some(fingerprint),
        predecessor: retry.as_ref().map(|(attempt, _)| attempt.clone()),
        acknowledge: retry.as_ref().is_some_and(|(_, ack)| *ack),
    };
    if let Some(task) = acquire(store, mgr, &ask, &group, predecessor.as_ref()).await? {
        let revision = mgr.revision().await.map_err(core)?.revision;
        return Ok(task_core::SubmitResult {
            task,
            deduplicated: true,
            revision,
        });
    }
    match submit().await {
        Ok(result) => {
            registered(store, request, &group, story, &result.task).await?;
            Ok(result)
        }
        Err(e) => {
            released(store, request).await;
            Err(e)
        }
    }
}

/// Resumes a stopped generation task as the same try of its group, once per call.
pub(crate) async fn resume(store: &StoryStore, mgr: &Arc<TaskManager>, task_id: &str, version: u64, acknowledge: bool) -> Result<TaskRecord, IpcErrorV1> {
    let task = mgr
        .get_task(task_id)
        .await
        .map_err(core)?
        .ok_or_else(|| core(TaskCoreError::NotFound(task_id.into())))?;
    let group = group_of(store, &task.request_id).await.map_err(story_error)?;
    let _group = store.groups.lock(&group).await;
    let _transition = guard_transition(store, mgr, task_id).await?;
    task_envelope::verify_resume(store, mgr, task_id).await?;
    reconcile_group_frontier(store, mgr, &group).await.map_err(story_error)?;
    let task = mgr
        .get_task(task_id)
        .await
        .map_err(core)?
        .ok_or_else(|| core(TaskCoreError::NotFound(task_id.into())))?;
    let key = group.clone();
    let frontier = store
        .db
        .execute_control_read(move |tx| s::frontier(tx, &key))
        .await
        .map_err(story_error)?
        .filter(|f| f.task_id == task.id)
        .ok_or_else(|| error(FRONTIER_MOVED.code()))?;
    let op = format!("resume:{}", s::new_id());
    let ask = Ask {
        op: op.clone(),
        kind: "resume",
        story: frontier.story_id.clone(),
        fingerprint: None,
        predecessor: Some(frontier.attempt_id.clone()),
        acknowledge,
    };
    if let Some(task) = acquire(store, mgr, &ask, &group, Some(&task)).await? {
        return Ok(task);
    }
    match mgr.resume_once(task_id, version, acknowledge, Some(&op)).await {
        Ok(task) => {
            registered(store, &op, &group, &frontier.story_id, &task).await?;
            Ok(task)
        }
        Err(e) => {
            released(store, &op).await;
            Err(core(e))
        }
    }
}

/// Words of a try as they arrive, kept so the reply can still be kept if the try stops.
pub(crate) struct PartialSink {
    pub previous: Option<String>,
    pub db: s::StoryDbActor,
    pub template: s::PartialReply,
}
impl PartialSink {
    pub(crate) async fn save(&self, reply: String, reasoning: String, consumed: usize, dispatches: &[tavern::SurfaceDispatch]) {
        let mut p = self.template.clone();
        let readable = !dispatches.is_empty()
            || match self.previous.as_deref() {
                None => super::worth_keeping(None, &reply, &reply, None),
                Some(prev) => super::joined_reply(prev, &reply, consumed).is_ok_and(|joined| super::worth_keeping(Some(prev), &joined, &reply, None)),
            };
        p.reply_classification = s::PartialReply::classify(readable, &reasoning).into();
        p.reply_text = reply;
        p.reasoning_text = (!reasoning.is_empty()).then_some(reasoning);
        p.consumed_prev_prefix_bytes = consumed;
        p.dispatches_json = serde_json::Value::Array(
            dispatches
                .iter()
                .map(|d| serde_json::json!({"kind": d.kind, "recipient": d.recipient, "body": d.body}))
                .collect(),
        )
        .to_string();
        // A lost save costs only the chance to keep these words.
        let _ = self.db.execute_control_write(move |tx| s::save_partial_reply(tx, &p)).await;
    }
}
pub(crate) fn dispatches_of(json: &str) -> s::Result<Vec<tavern::SurfaceDispatch>> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|_| s::INVALID)?;
    list.into_iter()
        .map(|d| {
            Ok(tavern::SurfaceDispatch {
                kind: match d["kind"].as_str() {
                    Some("sms") => "sms",
                    Some("letter") => "letter",
                    _ => return Err(s::INVALID),
                },
                recipient: d["recipient"].as_str().ok_or(s::INVALID)?.to_owned(),
                body: d["body"].as_str().ok_or(s::INVALID)?.to_owned(),
            })
        })
        .collect()
}
