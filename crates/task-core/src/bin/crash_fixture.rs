#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! Deterministic child-process crash fixture for real OS-level hard-kill recovery tests.
//!
//! Usage:
//!   crash_fixture <db_path> <mode> [request_id]
//! Modes:
//!   after_dispatch_auth_before_send
//!   after_external_effect_before_commit
//!   after_commit_before_reply
//!   kill_while_pending
//!   kill_while_running_stream

use std::{path::PathBuf, sync::Arc, time::Duration};

use task_core::{
    FakeBehavior, FakeTaskSpec, NoopEventSink, TaskManager, TaskManagerConfig,
};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: crash_fixture <db_path> <mode> [request_id]");
        std::process::exit(2);
    }
    let db_path = PathBuf::from(&args[1]);
    let mode = args[2].clone();
    let request_id = args
        .get(3)
        .cloned()
        .unwrap_or_else(|| format!("crash-{mode}"));

    let mode_for_hook = mode.clone();
    let failpoint = Arc::new(move |point: &str| {
        if point == mode_for_hook {
            // Print marker so parent test knows failpoint was hit, then immediately hard-exit
            // without running Rust destructors or SQLite close (simulates SIGKILL / TerminateProcess).
            println!("FAILPOINT_HIT:{point}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            std::process::abort();
        }
    });

    let max_concurrency = if mode == "kill_while_pending" { 1 } else { 4 };
    let config = TaskManagerConfig {
        max_concurrency,
        failpoint: Some(failpoint),
        ..Default::default()
    };

    let mgr = match TaskManager::open_file(db_path, Arc::new(NoopEventSink), config) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("open_file failed: {err}");
            std::process::exit(3);
        }
    };

    match mode.as_str() {
        "after_dispatch_auth_before_send" | "after_external_effect_before_commit" => {
            let spec = FakeTaskSpec {
                spec_version: 1,
                scope_key: "crash".into(),
                behavior: FakeBehavior::Succeed {
                    delay_ms: 500,
                    result_text: "should-not-commit".into(),
                    dispatch_first: true,
                },
            };
            let _ = mgr.submit_fake(request_id, spec).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        "after_commit_before_reply" => {
            let spec = FakeTaskSpec {
                spec_version: 1,
                scope_key: "crash".into(),
                behavior: FakeBehavior::Succeed {
                    delay_ms: 50,
                    result_text: "committed-ok".into(),
                    dispatch_first: false,
                },
            };
            let _ = mgr.submit_fake(request_id, spec).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        "kill_while_pending" => {
            // Occupy the single slot with a hanging task, then submit our target task which stays Pending.
            let blocker = FakeTaskSpec {
                spec_version: 1,
                scope_key: "blocker".into(),
                behavior: FakeBehavior::HangUntilCancel {
                    dispatch_first: false,
                    cooperative: true,
                },
            };
            let _ = mgr.submit_fake("blocker-req".into(), blocker).await;
            tokio::time::sleep(Duration::from_millis(80)).await;

            let target = FakeTaskSpec {
                spec_version: 1,
                scope_key: "pending-target".into(),
                behavior: FakeBehavior::Succeed {
                    delay_ms: 10,
                    result_text: "resumed-from-pending".into(),
                    dispatch_first: false,
                },
            };
            let _ = mgr.submit_fake(request_id, target).await;
            println!("READY_FOR_KILL:kill_while_pending");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        "kill_while_running_stream" => {
            let spec = FakeTaskSpec {
                spec_version: 1,
                scope_key: "stream-target".into(),
                behavior: FakeBehavior::Stream {
                    chunks: vec!["one-".into(), "two-".into(), "three".into()],
                    chunk_delay_ms: 80,
                    dispatch_before_chunk: Some(0),
                },
            };
            let _ = mgr.submit_fake(request_id, spec).await;
            // Wait until first chunk checkpoint is persisted, then signal parent to kill us.
            for _ in 0..100 {
                if let Ok(snap) = mgr.snapshot().await {
                    if snap
                        .tasks
                        .iter()
                        .any(|t| t.attempts.iter().any(|a| a.checkpoint_seq >= 1))
                    {
                        println!("READY_FOR_KILL:kill_while_running_stream");
                        let _ = std::io::Write::flush(&mut std::io::stdout());
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        other => {
            eprintln!("unknown mode: {other}");
            std::process::exit(4);
        }
    }
}
