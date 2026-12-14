use std::{
    collections::HashMap,
    ops::Deref,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use story::{Store, Task, TaskState, Tokens, Usage};
use tokio::sync::watch;

use crate::{
    adapter::{AiProvider, Generation, ProviderCall},
    models::ai_service::PromptMessage,
    service::{
        budget,
        prices::{self, Price},
    },
};

pub mod log;

#[cfg(test)]
mod tests;

pub struct Request<'a> {
    pub id: &'a str,
    pub story: &'a str,
    pub kind: &'a str,
    pub run_by: story::RunBy,
}

type Completion = watch::Receiver<Option<Result<Task, String>>>;
type TurnCallCounts = HashMap<(String, i64), (u32, u32)>;

pub struct TaskHandle {
    pub task: Task,
    done: Option<Completion>,
}

impl TaskHandle {
    pub async fn wait(self) -> anyhow::Result<Task> {
        let Some(mut done) = self.done else { return Ok(self.task) };
        let result = done.wait_for(Option::is_some).await?.clone().unwrap();
        result.map_err(anyhow::Error::msg)
    }
}

struct Running {
    cancel: watch::Sender<bool>,
    done: Completion,
}

#[derive(Clone)]
pub struct TaskManager {
    pub log: log::AppLog,
    db: Arc<Mutex<Store>>,
    task_db: Arc<Mutex<Store>>,
    active: Arc<Mutex<HashMap<String, Running>>>,
    /// E4: Per-turn call cap guard `(story_id, turn_seq) -> (main_calls, extract_calls)`.
    /// Main generation <= 1 and memory extraction <= 1 per turn; exceeding fails loudly.
    turn_calls: Arc<Mutex<TurnCallCounts>>,
}

impl TaskManager {
    pub fn new(db: Arc<Mutex<Store>>) -> story::Result<Self> {
        Self::with_task_db(db.clone(), db)
    }

    pub fn with_task_db(db: Arc<Mutex<Store>>, task_db: Arc<Mutex<Store>>) -> story::Result<Self> {
        let recovered = db.lock().unwrap().recover_tasks()?;
        let log = log::AppLog::default();
        log.push("info", "app", "Task manager started");
        if recovered > 0 {
            log.push("warn", "task", "Recovered interrupted requests with unknown results");
        }
        Ok(Self {
            log,
            db,
            task_db,
            active: Arc::default(),
            turn_calls: Arc::default(),
        })
    }

    /// E4: Enforces per-turn AI call cap (main <= 1, memory_extract <= 1 per `(story_id, turn_seq)`).
    /// Logs and returns `TurnCallLimitExceeded` instead of silently firing extra paid calls.
    pub fn check_and_record_turn_call(&self, story_id: &str, turn_seq: i64, kind: &str) -> story::Result<()> {
        let mut guard = self.turn_calls.lock().map_err(|_| story::Error::LockPoisoned)?;
        let entry = guard.entry((story_id.to_owned(), turn_seq)).or_insert((0, 0));
        match kind {
            "scene" => {
                if entry.0 >= 1 {
                    self.log.push("error", "budget", "Per-turn main AI call cap exceeded (max 1)");
                    return Err(story::Error::TurnCallLimitExceeded {
                        kind: kind.to_owned(),
                        limit: 1,
                    });
                }
                entry.0 += 1;
            }
            "memory_extract" => {
                if entry.1 >= 1 {
                    self.log.push("error", "budget", "Per-turn memory extract call cap exceeded (max 1)");
                    return Err(story::Error::TurnCallLimitExceeded {
                        kind: kind.to_owned(),
                        limit: 1,
                    });
                }
                entry.1 += 1;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> story::Result<Option<Task>> {
        self.db.lock().unwrap().task(id)
    }

    pub fn cancel(&self, id: &str) -> bool {
        self.active.lock().unwrap().get(id).is_some_and(|run| !run.cancel.send_replace(true))
    }

    pub fn start<P: AiProvider + ?Sized + 'static>(
        &self,
        request: Request<'_>,
        provider: impl Deref<Target = P> + Send + Sync + 'static,
        call: &ProviderCall<'_>,
        prompt: &PromptMessage,
        on_delta: impl FnMut(&str) + Send + 'static,
    ) -> story::Result<TaskHandle> {
        let Request { id, kind, story, run_by } = request;
        let mut db = self.task_db.lock().unwrap();
        if let Some(task) = db.task(id)? {
            let done = self.active.lock().unwrap().get(id).map(|run| run.done.clone());
            return Ok(TaskHandle { task, done });
        }

        let profile = call.profile;
        let price = prices::lookup(&db, &profile.provider, &profile.model)?;
        let mut usage = Usage::new(id, &profile.provider, &profile.model, kind);
        estimate(&mut usage, price, prompt);
        let limits = db.budget_limits()?;
        if let budget::Decision::Deny(reason) = budget::check(limits, db.spent()?, usage.cost_usd) {
            self.log.push("warn", "budget", "Request blocked by budget");
            let task = db.deny_task(id, kind, story, &reason.to_string(), run_by)?;
            return Ok(TaskHandle { task, done: None });
        }

        let logging = db.app_setting().ok().flatten().is_some_and(|s| s["app"]["aiCallLog"] == true);
        let task = db.begin_task(story, &usage, run_by)?;
        self.log.push("info", "task", "Request started");
        let (cancel, stop) = watch::channel(false);
        let (finish, done) = watch::channel(None);
        self.active.lock().unwrap().insert(id.into(), Running { cancel, done: done.clone() });
        drop(db);

        let manager = self.clone();
        let (http, profile, credential, prompt) = (call.http.clone(), profile.clone(), call.credential.to_owned(), prompt.clone());
        let worker = async move {
            let call = ProviderCall {
                http: &http,
                profile: &profile,
                credential: &credential,
            };
            let run = Run { usage, price, stop, logging };
            let outcome = manager.generate(run, &*provider, &call, &prompt, on_delta).await;
            finish.send_replace(Some(outcome.map_err(|error| error.to_string())));
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(worker);
        } else {
            tauri::async_runtime::spawn(worker);
        }
        Ok(TaskHandle { task, done: Some(done) })
    }

    async fn generate<P: AiProvider + ?Sized>(
        &self,
        run: Run,
        provider: &P,
        call: &ProviderCall<'_>,
        prompt: &PromptMessage,
        mut on_delta: impl FnMut(&str) + Send,
    ) -> story::Result<Task> {
        let Run {
            mut usage,
            price,
            mut stop,
            logging,
        } = run;
        let id = &usage.request_id;
        let mut draft = String::new();
        let mut checkpoint = None;
        let cancelled = stop.clone();
        let mut stream = |delta: &str| {
            if *cancelled.borrow() {
                return;
            }
            draft.push_str(delta);
            if checkpoint.is_none_or(|last: Instant| last.elapsed() >= Duration::from_millis(250))
                && self.task_db.lock().unwrap().save_draft(id, &draft).is_ok()
            {
                checkpoint = Some(Instant::now());
            }
            on_delta(delta);
        };
        let started = Instant::now();
        let mut dispatched = false;
        let result = tokio::select! {
            biased;
            _ = stop.changed() => None,
            result = async {
                dispatched = true;
                provider.generate(call, prompt, &mut stream).await
            } => Some(result),
        };
        let duration_ms = started.elapsed().as_millis() as i64;
        let finish_reason = result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|g| g.finish_reason.as_deref())
            .map(log::finish_reason);
        let summary = logging.then(|| log::request_summary(prompt));
        let mut db = self.task_db.lock().unwrap();
        self.active.lock().unwrap().remove(id);
        if !dispatched {
            self.log.push("info", "task", "Cancelled before dispatch");
            return db.cancel_unsent(id);
        }
        if let Some(Ok(generation)) = &result {
            reconcile(&mut usage, price, generation);
        }
        let actual_cached = result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|g| g.cached_tokens)
            .map(|v| v.min(u64::from(u32::MAX)) as u32);
        let cache_write = result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|g| g.cache_write_tokens)
            .map(|v| v.min(u64::from(u32::MAX)) as u32);
        let (state, error) = match result {
            _ if *stop.borrow() => (TaskState::Cancelled, None),
            Some(Ok(generation)) if completed(&generation) => {
                draft = generation.content;
                (TaskState::Completed, None)
            }
            Some(Ok(generation)) => {
                if !generation.content.is_empty() {
                    draft = generation.content;
                }
                (TaskState::Failed, Some("응답이 완료되지 않음".to_owned()))
            }
            Some(Err(error)) => (TaskState::Failed, Some(format!("{:?}", error.to_response().code))),
            None => (TaskState::Cancelled, None),
        };
        let task = db.finish_task(&usage, state, &draft, error.as_deref())?;
        if task.kind == "scene" {
            let zone1_text = prompt.messages.first().map(|m| m.content.as_str()).unwrap_or_default();
            let prefix_tokens = prompt.messages.first().map(|m| m.token.max(0) as u32).unwrap_or_default();
            let dynamic_tokens = prompt.messages.iter().skip(1).map(|m| m.token.max(0) as u32).fold(0u32, u32::saturating_add);
            let prefix_hash = story::prefix_hash_bytes(zone1_text.as_bytes());
            let epoch_state = db.cache_epoch_state(&task.story).ok();
            let prev = db.recent_cache_diagnostics(&task.story, 1).ok().and_then(|v| v.into_iter().next());
            let epoch = epoch_state.as_ref().map_or(1, |s| s.epoch);
            let break_reason = match (&prev, &epoch_state) {
                (None, _) => Some("first_call".to_owned()),
                (Some(p), Some(st)) if p.epoch != st.epoch => st.last_break_reason.clone().or_else(|| Some("epoch_changed".to_owned())),
                (Some(p), _) if p.prefix_hash != prefix_hash => Some("prefix_drifted".to_owned()),
                _ => None,
            };
            let _ = db.record_cache_diagnostics(&story::CacheDiagnosticsRecord {
                story_id: task.story.clone(),
                task_id: Some(task.id.clone()),
                epoch,
                prefix_hash,
                prefix_tokens,
                dynamic_tokens,
                actual_cached_tokens: actual_cached,
                cache_write_tokens: cache_write,
                break_reason,
                created_at: task.updated_at,
            });
        }
        if let Some(summary) = summary {
            if db.app_setting().ok().flatten().is_some_and(|s| s["app"]["aiCallLog"] == true)
                && db.record_ai_call(&task, &call.profile.id, &summary, finish_reason, duration_ms).is_err()
            {
                self.log.push("warn", "cache", "Could not save AI call summary");
            }
        }
        match state {
            TaskState::Completed => self.log.push("info", "task", "Request completed"),
            TaskState::Cancelled => self.log.push("info", "task", "Request cancelled"),
            _ => self.log.push("error", "task", "Request failed"),
        }
        Ok(task)
    }
}

struct Run {
    logging: bool,
    usage: Usage,
    price: Option<Price>,
    stop: watch::Receiver<bool>,
}

fn completed(generation: &Generation) -> bool {
    !generation.content.trim().is_empty()
        && generation
            .finish_reason
            .as_deref()
            .is_some_and(|reason| ["stop", "end_turn", "stop_sequence"].iter().any(|r| reason.eq_ignore_ascii_case(r)))
}

fn estimate(usage: &mut Usage, price: Option<Price>, prompt: &PromptMessage) {
    let input = prompt
        .messages
        .iter()
        .map(|m| if m.token > 0 { m.token } else { m.content.len() as i64 })
        .fold(0_i64, i64::saturating_add);
    usage.tokens.input = input;
    if let Some(output) = prompt.chat_options.max_tokens {
        usage.tokens.output = i64::from(output);
        if prompt.messages.iter().all(|m| m.images.is_empty() || m.token > 0) {
            usage.cost_usd = price.map(|p| p.cost(input as u64, u64::from(output)));
        }
    }
}

fn reconcile(usage: &mut Usage, price: Option<Price>, generation: &Generation) {
    let Some((_, output)) = generation.usage else { return };
    let input = generation.prompt_tokens().unwrap();
    let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    usage.tokens = Tokens {
        input: count(input),
        output: count(output),
        cache_read: count(generation.cached_tokens.unwrap_or_default()),
        cache_write: count(generation.cache_write_tokens.unwrap_or_default()),
    };
    usage.estimated = false;
    usage.cost_usd = price.map(|p| p.cost(input, output));
}
