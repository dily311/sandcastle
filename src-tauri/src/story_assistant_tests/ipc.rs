use super::*;
use memory_core::{provenance, upsert_world_fact, UpsertWorldFactInput};
use serde_json::{json, Value};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};

struct SelectedExcerpt {
    evidence: Value,
    calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl ProviderAdapter for SelectedExcerpt {
    async fn stream(&self, zones: &p::PromptZones, sink: &mut p::Sink<'_>) -> p::Result<()> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 1 {
            // Hold the second request in flight until the owning session cancels it.
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        }
        assert!(zones.zone1_history.is_empty());
        assert_eq!(zones.zone2_messages.len(), 1);
        let prompt = &zones.zone2_messages[0].text;
        assert!(prompt.contains("lantern visible"));
        for excluded in ["shared", "confirmed", "secret"] {
            assert!(!prompt.contains(excluded));
        }
        let response = json!({"sentences": [{"text": "lantern visible", "certainty": "fact", "evidenceIds": [self.evidence]}]}).to_string();
        sink(p::Piece::Text(&response));
        Ok(())
    }
}

#[tokio::test]
async fn assistant_session_cannot_cancel_an_unrelated_task() {
    let env = TestEnv::new().await;
    let (story_id, _, _) = env.create_story_with_cast().await;
    let session = story_assistant::open(&env.store, story_id).await.unwrap();
    let unrelated = env
        .mgr
        .submit_fake(
            "unrelated".into(),
            task_core::FakeTaskSpec {
                spec_version: 1,
                scope_key: "unrelated".into(),
                behavior: task_core::FakeBehavior::HangUntilCancel {
                    dispatch_first: false,
                    cooperative: true,
                },
            },
        )
        .await
        .unwrap()
        .task;
    let task = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let task = env.mgr.get_task(&unrelated.id).await.unwrap().unwrap();
            if task.status == TaskStatus::Running {
                break task;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    let result = story_assistant::cancel(&env.store, &env.mgr, session.session_id, task.id.clone(), task.version.to_string()).await;
    let current = env.mgr.get_task(&task.id).await.unwrap().unwrap();
    if current.status == TaskStatus::Running {
        env.mgr.cancel(&task.id, current.version).await.unwrap();
    }
    assert_eq!(current.status, TaskStatus::Running);
    assert_eq!(result.unwrap_err().code, "STALE_SCOPE");
}

pub(super) async fn story_rows(store: &StoryStore) -> Vec<Vec<Vec<s::rusqlite::types::Value>>> {
    store
        .db
        .execute_read(|tx| {
            let mut snapshot = Vec::new();
            for table in [
                "story",
                "event",
                "short_term_notes",
                "world_facts",
                "character_beliefs",
                "character_memories",
                "episodes",
                "arc_blocks",
                "memory_extraction_watermarks",
                "memory_provenance_seal",
                "memory_provenance_deps",
                "held_drafts",
                "library_items",
            ] {
                let mut stmt = tx.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))?;
                let count = stmt.column_count();
                let rows = stmt.query_map([], |r| (0..count).map(|i| r.get(i)).collect::<s::rusqlite::Result<Vec<_>>>())?;
                snapshot.push(rows.collect::<s::rusqlite::Result<Vec<_>>>()?);
            }
            Ok(snapshot)
        })
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ipc_filters_fork_and_memory_sources_before_quoting() {
    let env = TestEnv::new().await;
    let (parent, reader, other) = env.create_story_with_cast().await;
    env.upsert_fake_profile().await;
    let people = [&reader[..], &other[..]];
    let first = env.append_event(&parent, "scene", "narrator", None, &people, "lantern shared").await;
    let root = parent.clone();
    let (child, sibling) = env
        .store
        .db
        .execute_write(move |tx| {
            Ok((
                s::fork_story(tx, &root, Some(first.seq), "branch")?.id,
                s::fork_story(tx, &root, Some(first.seq), "sibling")?.id,
            ))
        })
        .await
        .unwrap();
    env.append_event(&parent, "scene", "narrator", None, &people, "lantern parent secret").await;
    env.append_event(&sibling, "scene", "narrator", None, &people, "lantern sibling secret").await;
    env.append_event(&child, &format!("dm:{other}"), "talk", Some(&other), &[&other], "lantern private secret")
        .await;
    let cutoff = env.append_event(&child, "scene", "narrator", None, &people, "lantern visible").await;
    let future = env.append_event(&child, "scene", "narrator", None, &people, "lantern future secret").await;

    let story_id = child.clone();
    let settings = env.store.settings.get();
    let sealed_id = env
        .store
        .db
        .execute_write(move |tx| {
            let look = crate::cards::look(tx, &story_id)?;
            let mut sealed = String::new();
            for (label, seq) in [("confirmed", cutoff.seq), ("unsealed secret", cutoff.seq), ("future secret", future.seq)] {
                let fact = upsert_world_fact(
                    tx,
                    UpsertWorldFactInput {
                        story_id: story_id.clone(),
                        kind: "item".into(),
                        fact_key: label.into(),
                        title: format!("lantern {label}"),
                        detail: String::new(),
                        status: None,
                        origin_seq: Some(seq),
                        story_date: None,
                        volatile: None,
                        witness_ids: None,
                    },
                )?;
                if label == "unsealed secret" {
                    continue;
                }
                provenance::stamp_provenance(
                    tx,
                    provenance::StampInput {
                        story_id: &story_id,
                        memory_kind: "world_fact",
                        memory_id: &fact.id,
                        channel: "scene",
                        direct_max_seq: seq,
                        deps: &[],
                        reasoning_digest: &settings.reasoning.digest(),
                        cards_policy_digest: &look.policy_digest(settings.story_cards),
                        system_prompt_clean: true,
                        sanitized_input_clean: true,
                        direct_clean: true,
                    },
                )?;
                if label == "confirmed" {
                    sealed = fact.id;
                }
            }
            Ok(sealed)
        })
        .await
        .unwrap();

    let before = story_rows(&env.store).await;
    let app = mock_builder()
        .manage(env.state)
        .invoke_handler(tauri::generate_handler![
            crate::ipc::assistant_commands::story_assistant_open_v1,
            crate::ipc::assistant_commands::story_assistant_search_v1,
            crate::ipc::assistant_commands::story_assistant_preview_v1,
            crate::ipc::assistant_commands::story_assistant_start_v1,
            crate::ipc::assistant_commands::story_assistant_result_v1,
            crate::ipc::assistant_commands::story_assistant_cancel_v1,
            crate::ipc::assistant_commands::story_assistant_clear_v1,
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let invoke = |cmd: &str, body: Value| {
        get_ipc_response(
            &webview,
            tauri::webview::InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "http://tauri.localhost".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .unwrap()
        .deserialize::<Value>()
        .unwrap()
    };
    let session = invoke("story_assistant_open_v1", json!({"storyId": child}));
    let search = || {
        invoke(
            "story_assistant_search_v1",
            json!({"input": {
                "storyId": child, "sessionId": session["sessionId"], "question": "lantern",
                "cutoffSeq": cutoff.seq.to_string(), "includeMemories": true,
            }}),
        )
    };
    let result = search();
    assert_eq!(result["totalCandidates"], 3, "{result}");
    let items = result["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["eventUid"], first.uid);
    assert_eq!(items[1]["eventUid"], cutoff.uid);
    assert_eq!(items[2]["text"], "lantern confirmed");
    assert!(!result.to_string().contains("secret"));
    let preview = || {
        invoke(
            "story_assistant_preview_v1",
            json!({"input": {
                "storyId": child, "sessionId": session["sessionId"], "searchId": result["searchId"],
                "expectedVisibilityEpoch": result["visibilityEpoch"], "expectedRestoreGeneration": result["restoreGeneration"],
                "selectedEvidenceIds": [items[1]["id"]],
            }}),
        )
    };
    let quote = preview();
    assert_eq!(quote["selectedEvidenceIds"], json!([items[1]["id"]]));
    assert_eq!(quote["canSend"], true);
    assert_eq!(before, story_rows(&env.store).await);

    // Only the explicitly selected excerpt may reach the synthetic provider.
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let evidence = items[1]["id"].clone();
    *env.store.assistant.test_adapter_factory.lock().unwrap() = Some(Arc::new(move |_, _| {
        Some(Box::new(SelectedExcerpt {
            evidence: evidence.clone(),
            calls: Arc::clone(&seen),
        }))
    }));
    let start = |request: &str, quote: &Value| {
        invoke(
            "story_assistant_start_v1",
            json!({"input": {
                "requestId": request, "sessionId": session["sessionId"], "storyId": child, "searchId": result["searchId"],
                "previewId": quote["previewId"], "cutoffSeq": result["cutoffSeq"], "selectedEvidenceIds": quote["selectedEvidenceIds"],
                "expectedProfileId": quote["resolvedProfileId"], "expectedProviderKind": quote["resolvedProviderKind"],
                "expectedProviderTarget": quote["resolvedProviderTarget"], "expectedCredentialDigest": quote["resolvedCredentialDigest"],
                "expectedModel": quote["resolvedModel"], "expectedCanonicalPromptDigest": quote["canonicalPromptDigest"],
                "expectedPricingDigest": quote["pricingDigest"], "expectedEstimatedMicrousd": quote["estimatedMicrousd"],
                "expectedMaxOutputTokens": quote["effectiveMaxOutputTokens"], "expectedVisibilityEpoch": result["visibilityEpoch"],
                "expectedRestoreGeneration": result["restoreGeneration"]
            }}),
        )
    };
    let submitted = start("ipc-approved", &quote);
    let task_id = submitted["task"]["id"].as_str().unwrap();
    let finished = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let task = env.mgr.get_task(task_id).await.unwrap().unwrap();
            if !matches!(task.status, TaskStatus::Running | TaskStatus::Pending) {
                break task;
            }
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(finished.status, TaskStatus::Completed);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let answer = invoke(
        "story_assistant_result_v1",
        json!({"sessionId": session["sessionId"], "requestId": "ipc-approved"}),
    );
    assert_eq!(answer["outcome"]["kind"], "answered", "{answer}");
    assert_eq!(answer["outcome"]["citedEvidence"], json!([items[1]]));
    assert_eq!(before, story_rows(&env.store).await);

    let pending = start("ipc-cancel", &preview());
    let pending_id = pending["task"]["id"].as_str().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while calls.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        }
    })
    .await
    .unwrap();
    let running = env.mgr.get_task(pending_id).await.unwrap().unwrap();
    let other_session = invoke("story_assistant_open_v1", json!({"storyId": child}));
    let denied = story_assistant::cancel(
        &env.store,
        &env.mgr,
        other_session["sessionId"].as_str().unwrap().into(),
        running.id.clone(),
        running.version.to_string(),
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, "STALE_SCOPE");
    let cancelled = invoke(
        "story_assistant_cancel_v1",
        json!({
            "sessionId": session["sessionId"], "taskId": pending_id, "expectedVersion": running.version.to_string()
        }),
    );
    assert_eq!(cancelled["outcome"], "cancelled");
    assert!(invoke(
        "story_assistant_result_v1",
        json!({"sessionId": session["sessionId"], "requestId": "ipc-cancel"})
    )
    .is_null());
    assert_eq!(before, story_rows(&env.store).await);

    // Tamper with only the synthetic fact, leaving its old seal in place.
    env.store
        .db
        .execute_write(move |tx| {
            assert_eq!(tx.execute("UPDATE world_facts SET title='lantern changed secret' WHERE id=?", [sealed_id])?, 1);
            Ok(())
        })
        .await
        .unwrap();
    let changed = search();
    assert_eq!(changed["totalCandidates"], 2);
    assert!(!changed.to_string().contains("secret"));
    invoke("story_assistant_clear_v1", json!({"sessionId": session["sessionId"]}));
}
