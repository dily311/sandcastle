use super::*;
use crate::{
    adapter::testutil::{profile, ScriptedProvider, ScriptedReply},
    error::ErrorCode,
    models::ai_service::ChatOptions,
};
use story::{BudgetLimits, ClockDriver};

fn store() -> Store {
    let mut db = Store::in_memory().unwrap();
    db.create_story("s", "Story", ClockDriver::Manual, "2026-12-01T12:00:00Z").unwrap();
    db
}

fn start(manager: &TaskManager, fake: &Arc<ScriptedProvider>, id: &str, delta: impl FnMut(&str) + Send + 'static) -> TaskHandle {
    let (http, profile) = profile("http://fake", "openai", "gpt-4o");
    let call = ProviderCall {
        http: &http,
        profile: &profile,
        credential: "secret",
    };
    let prompt = PromptMessage {
        chat_options: ChatOptions::default(),
        messages: vec![],
    };
    manager
        .start(
            Request {
                id,
                story: "s",
                kind: "scene",
                run_by: story::RunBy::User,
            },
            fake.clone(),
            &call,
            &prompt,
            delta,
        )
        .unwrap()
}

#[tokio::test]
async fn repeated_confirmation_reuses_the_running_and_completed_task() {
    let db = Arc::new(Mutex::new(store()));
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::new([ScriptedReply::Generation {
        chunks: vec!["서점".into(), " 앞".into()],
        generation: Generation {
            usage: Some((14, 5)),
            cached_tokens: Some(8),
            cache_write_tokens: Some(2),
            input_excludes_cache: true,
            finish_reason: Some("stop".into()),
            ..Default::default()
        },
    }]));
    let deltas = Arc::new(Mutex::new(Vec::new()));
    let out = deltas.clone();
    let first = start(&manager, &fake, "one", move |d| out.lock().unwrap().push(d.to_owned()));
    let duplicate = start(&manager, &fake, "one", |_| panic!());
    assert_eq!(duplicate.task.state, TaskState::Running);
    drop(first);
    let task = duplicate.wait().await.unwrap();
    assert_eq!(task.state, TaskState::Completed);
    assert_eq!(task.draft, "서점 앞");
    assert_eq!(*deltas.lock().unwrap(), ["서점", " 앞"]);
    assert_eq!(start(&manager, &fake, "one", |_| panic!()).task, task);
    assert_eq!(fake.call_count(), 1);
    let db = db.lock().unwrap();
    let usage = db.usage("one").unwrap().unwrap();
    assert_eq!(
        (usage.provider.as_str(), usage.model.as_str(), usage.purpose.as_str()),
        ("openai", "gpt-4o", "scene")
    );
    assert_eq!(
        (usage.tokens.input, usage.tokens.output, usage.tokens.cache_read, usage.tokens.cache_write),
        (24, 5, 8, 2)
    );
    assert_eq!(usage.cost_usd, Some(0.00011));
    assert!(!usage.estimated);
    assert_eq!(db.spent().unwrap().daily_usd, 0.00011);
}

#[tokio::test]
async fn retryable_failure_and_truncation_leave_only_drafts() {
    let db = Arc::new(Mutex::new(store()));
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::new([
        ScriptedReply::error(ErrorCode::AiProviderTimeout, "timeout", true),
        ScriptedReply::Generation {
            chunks: vec!["아직".into()],
            generation: Generation {
                finish_reason: Some("MAX_TOKENS".into()),
                ..Default::default()
            },
        },
    ]));
    for (id, draft) in [("failure", ""), ("truncated", "아직")] {
        let task = start(&manager, &fake, id, |_| {}).wait().await.unwrap();
        assert_eq!(task.state, TaskState::Failed);
        assert!(task.error.is_some());
        assert_eq!(task.draft, draft);
        assert_eq!(start(&manager, &fake, id, |_| panic!()).task, task);
        assert!(db.lock().unwrap().usage(id).unwrap().is_some());
    }
    assert_eq!(fake.call_count(), 2);
    assert!(db.lock().unwrap().line("s").unwrap().is_empty());
}

#[tokio::test]
async fn cancel_before_dispatch_releases_estimate_without_a_call() {
    let db = Arc::new(Mutex::new(store()));
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::default());
    let handle = start(&manager, &fake, "early", |_| panic!());
    assert!(manager.cancel("early"));
    assert_eq!(handle.wait().await.unwrap().state, TaskState::Cancelled);
    assert_eq!(fake.call_count(), 0);
    assert!(db.lock().unwrap().usage("early").unwrap().is_none());
}

#[tokio::test]
async fn cancelling_inside_a_delta_keeps_only_the_visible_prefix() {
    let db = Arc::new(Mutex::new(store()));
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::new([ScriptedReply::stream(["앞", "뒤"])]));
    let stop = manager.clone();
    let task = start(&manager, &fake, "stop", move |d| {
        assert_eq!(d, "앞");
        assert!(stop.cancel("stop"));
    })
    .wait()
    .await
    .unwrap();
    assert_eq!(task.state, TaskState::Cancelled);
    assert_eq!(task.draft, "앞");
    assert_eq!(start(&manager, &fake, "stop", |_| panic!()).task, task);
    assert_eq!(fake.call_count(), 1);
    assert!(db.lock().unwrap().usage("stop").unwrap().is_some());
    assert!(!manager.cancel("stop"));
}

#[tokio::test]
async fn restart_never_resends_an_interrupted_request() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.db");
    {
        let mut db = Store::open(&path).unwrap();
        db.create_story("s", "Story", ClockDriver::Realtime, "2026-12-01T12:00:00Z").unwrap();
        db.begin_task("s", &Usage::new("lost", "openai", "gpt-4o", "scene"), story::RunBy::User)
            .unwrap();
        db.save_draft("lost", "앞").unwrap();
    }
    let manager = TaskManager::new(Arc::new(Mutex::new(Store::open(path).unwrap()))).unwrap();
    let fake = Arc::new(ScriptedProvider::default());
    let task = start(&manager, &fake, "lost", |_| panic!()).task;
    assert_eq!(task.state, TaskState::Unknown);
    assert_eq!(task.draft, "앞");
    assert_eq!(fake.call_count(), 0);
}

#[tokio::test]
async fn denied_requests_have_no_call_or_usage_even_after_limits_change() {
    let db = Arc::new(Mutex::new(store()));
    db.lock()
        .unwrap()
        .set_budget_limits(BudgetLimits {
            daily_usd: Some(0.01),
            monthly_usd: None,
        })
        .unwrap();
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::default());
    let denied = start(&manager, &fake, "denied", |_| panic!()).task;
    assert_eq!(denied.state, TaskState::Denied);
    db.lock().unwrap().set_budget_limits(BudgetLimits::default()).unwrap();
    assert_eq!(start(&manager, &fake, "denied", |_| panic!()).task, denied);
    assert!(db.lock().unwrap().usage("denied").unwrap().is_none());
    assert_eq!(fake.call_count(), 0);
}

#[tokio::test]
async fn pending_cost_counts_toward_the_monthly_limit() {
    let db = Arc::new(Mutex::new(store()));
    db.lock()
        .unwrap()
        .set_budget_limits(BudgetLimits {
            daily_usd: None,
            monthly_usd: Some(0.015),
        })
        .unwrap();
    let manager = TaskManager::new(db).unwrap();
    let fake = Arc::new(ScriptedProvider::new([ScriptedReply::text("ok")]));
    let first = start(&manager, &fake, "one", |_| {});
    assert_eq!(start(&manager, &fake, "two", |_| panic!()).task.state, TaskState::Denied);
    assert_eq!(first.wait().await.unwrap().state, TaskState::Completed);
    assert_eq!(fake.call_count(), 1);
}

#[tokio::test]
async fn call_log_is_opt_in_keeps_sent_and_received_text_but_never_keys_or_image_data() {
    use crate::models::ai_service::{PromptMessageItem, PromptRole};
    let db = Arc::new(Mutex::new(store()));
    let manager = TaskManager::new(db.clone()).unwrap();
    let fake = Arc::new(ScriptedProvider::new([
        ScriptedReply::text("disabled"),
        ScriptedReply::Generation {
            chunks: vec![],
            generation: Generation {
                content: "유나가 웃었다.".into(),
                usage: Some((20, 10)),
                finish_reason: Some("stop".into()),
                ..Default::default()
            },
        },
        ScriptedReply::error(ErrorCode::AiProviderTimeout, "timeout", true),
    ]));
    start(&manager, &fake, "disabled", |_| {}).wait().await.unwrap();
    assert!(db.lock().unwrap().list_ai_call_log_tasks().unwrap().is_empty());
    db.lock().unwrap().set_app_setting(&serde_json::json!({"app":{"aiCallLog":true}})).unwrap();
    let (http, profile) = profile("https://fake?key=URLKEY", "openai", "gpt-4o");
    let call = ProviderCall {
        http: &http,
        profile: &profile,
        credential: "APIKEY",
    };
    let prompt = PromptMessage {
        chat_options: Default::default(),
        messages: vec![PromptMessageItem {
            role: PromptRole::User,
            content: "서점 앞에 섰다.".into(),
            token: 0,
            images: vec!["data:image/png;base64,IMAGEBYTES".into()],
        }],
    };
    for id in ["ok", "failed"] {
        manager
            .start(
                Request {
                    id,
                    story: "s",
                    kind: "scene",
                    run_by: story::RunBy::User,
                },
                fake.clone(),
                &call,
                &prompt,
                |_| {},
            )
            .unwrap()
            .wait()
            .await
            .unwrap();
    }
    let db = db.lock().unwrap();
    let ok = &db.get_ai_call_logs("ok").unwrap()[0];
    assert_eq!((ok.input_tokens, ok.output_tokens), (20, 10));
    assert_eq!(ok.model.as_deref(), Some("gpt-4o"));
    assert!(ok.cost_usd.is_some() && !ok.estimated);
    assert_eq!(ok.finish_reason.as_deref(), Some("stop"));
    assert!(ok.request_json.contains("서점 앞에 섰다."), "보낸 글은 디버깅용으로 남는다");
    assert_eq!(ok.response_text, "유나가 웃었다.", "받은 글도 남는다");
    let failed = &db.get_ai_call_logs("failed").unwrap()[0];
    assert!(failed.error.as_deref().unwrap().contains("Timeout"));
    let tail = manager.log.tail(1);
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].level, "error");
    let logs = serde_json::to_string(&(ok, failed, db.list_task_history(5).unwrap(), manager.log.tail(500))).unwrap();
    for secret in ["APIKEY", "URLKEY", "IMAGEBYTES", "Authorization", "Bearer", "x-api-key"] {
        assert!(!logs.contains(secret), "{secret}");
    }
    manager.log.clear();
    assert!(manager.log.tail(1).is_empty());
}
