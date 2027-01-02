use super::*;
use crate::app_settings::AppSettingsPatchV1;

async fn store_with(dir: &Path, kind: &str, base: &str, model: &str, secret: Option<String>) -> StoryStore {
    let store = StoryStore::open_file(dir).unwrap();
    let input = p::UpsertProviderProfileInput {
        id: Some("p".into()),
        name: "P".into(),
        provider_kind: kind.into(),
        base_url: Some(base.into()),
        default_model: model.into(),
        max_context_tokens: 32_000,
        max_output_tokens: 1_000,
        enabled: true,
    };
    let secrets = store.secrets.clone();
    store
        .db
        .execute_write(move |tx| {
            p::upsert_profile(tx, secrets.as_ref(), input).map_err(provider_error)?;
            if let Some(secret) = secret {
                p::set_secret(tx, secrets.as_ref(), "p", Some(&secret)).map_err(provider_error)?;
            }
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,meta_json,created_at,updated_at) VALUES('me','Me','persona','{}',0,0),('y','Yuna','character','{\"voice\":\"Aini\"}',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','me',0,0,0);",
            )?;
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "s".into(),
                    uid: None,
                    channel: "scene".into(),
                    kind: "user".into(),
                    actor_id: Some("me".into()),
                    place: None,
                    body: "안개 낀 등대 아래 빨간 목도리를 한 소녀가 서 있다.".into(),
                    audience_ids: vec!["me".into()],
                    at_ms: Some(5),
                    meta_json: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();
    store
}
fn turn_on(store: &StoryStore, change: impl FnOnce(&mut crate::app_settings::MediaSettingsV1)) {
    let mut media = store.settings.get().media;
    for choice in [&mut media.translation, &mut media.speech, &mut media.image] {
        choice.enabled = true;
        choice.profile_id = Some("p".into());
    }
    change(&mut media);
    let patch = AppSettingsPatchV1 {
        media: Some(media),
        ..Default::default()
    };
    store.settings.update(patch).unwrap();
}
async fn forget_secret(store: &StoryStore) {
    let secrets = store.secrets.clone();
    let _ = store
        .db
        .execute_write(move |tx| p::set_secret(tx, secrets.as_ref(), "p", None).map_err(provider_error))
        .await;
}
async fn count(store: &StoryStore, sql: &'static str) -> i64 {
    store.db.execute_read(move |tx| Ok(tx.query_row(sql, [], |r| r.get(0))?)).await.unwrap()
}
fn ask(text: &str, refresh: bool) -> TranslateInputV1 {
    TranslateInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        texts: vec![text.into(), " ".into()],
        language: Some("English".into()),
        refresh,
        story_id: None,
    }
}

#[tokio::test]
async fn nothing_is_called_until_it_is_turned_on() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "fake", "", "demo", None).await;
    assert_eq!(translate(&store, ask("안녕", false)).await.unwrap_err().code(), "FEATURE_DISABLED");
    let speech = SpeechInputV1 {
        expected_visibility_epoch: None,
        story_id: None,
        channel: None,
        expected_restore_generation: None,
        text: "안녕".into(),
        person_id: None,
        voice: None,
    };
    assert_eq!(speak(&store, speech.clone()).await.unwrap_err().code(), "FEATURE_DISABLED");
    turn_on(&store, |_| {});
    assert_eq!(speak(&store, speech).await.unwrap_err().code(), "MEDIA_UNSUPPORTED");
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger").await, 0);
}

#[tokio::test]
async fn translations_are_paid_once_and_leave_only_a_cache() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "fake", "", "demo", None).await;
    turn_on(&store, |_| {});
    let calls = "SELECT count(*) FROM budget_ledger WHERE status='settled' AND call_kind='utility'";
    for expected in [1, 1] {
        let out = translate(&store, ask("안녕 <updateVar>{}</updateVar>", false)).await.unwrap();
        assert_eq!(out, ["The story continues.", " "]);
        assert_eq!(count(&store, calls).await, expected);
    }
    translate(&store, ask("안녕", true)).await.unwrap();
    assert_eq!(count(&store, calls).await, 2);
    assert_eq!(count(&store, "SELECT count(*) FROM translations").await, 1);
    assert_eq!(count(&store, "SELECT count(*) FROM event").await, 1);
}

#[tokio::test]
async fn a_stale_routine_request_never_reserves_or_writes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "fake", "", "demo", None).await;
    let fence = store.db.execute_read(s::VisibilityFence::capture).await.unwrap();
    store.db.execute_write(s::bump_visibility_epoch).await.unwrap();
    let result = write_routine(&store, "s".into(), "y".into(), "p".into(), None, fence).await;
    assert_eq!(result.unwrap_err().code(), "STALE_VISIBILITY_EPOCH");
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger").await, 0);
    assert_eq!(count(&store, "SELECT count(*) FROM character_routines").await, 0);
}

#[tokio::test]
async fn an_aside_sent_again_is_answered_from_its_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "fake", "", "demo", None).await;
    let calls = "SELECT count(*) FROM budget_ledger WHERE status='settled' AND call_kind='utility'";
    let input = |request: &str, id: Option<&str>| AsideInputV1 {
        story_id: "s".into(),
        channel: "scene".into(),
        request: request.into(),
        system: None,
        with_story: true,
        profile_id: "p".into(),
        model_override: None,
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: id.map(Into::into),
    };
    for _ in 0..2 {
        assert_eq!(aside(&store, input("name a ship", Some("gen-1"))).await.unwrap(), "The story continues.");
        assert_eq!(count(&store, calls).await, 1);
    }
    assert_eq!(
        aside(&store, input("name a dog", Some("gen-1"))).await.unwrap_err().code(),
        "IDEMPOTENCY_CONFLICT"
    );
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO utility_op_receipts(request_id,op_kind,story_id,request_fingerprint,status,created_at)
                 SELECT 'gen-2',op_kind,story_id,request_fingerprint,'in_flight',0 FROM utility_op_receipts WHERE request_id='gen-1'",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        aside(&store, input("name a ship", Some("gen-2"))).await.unwrap_err().code(),
        "REQUEST_IN_FLIGHT"
    );
    forget_secret(&store).await;
    store
        .db
        .execute_write(|tx| {
            tx.execute("UPDATE provider_profiles SET enabled=0", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(aside(&store, input("name a cat", Some("gen-3"))).await.is_err());
    assert_eq!(count(&store, "SELECT count(*) FROM utility_op_receipts WHERE request_id='gen-3'").await, 0);
    aside(&store, input("unkeyed", None)).await.unwrap_err();
    assert_eq!(count(&store, calls).await, 1);
}

#[test]
fn old_sound_makes_room_and_pictures_come_out_of_zips() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old");
    std::fs::File::create(&old).unwrap().set_len(MAX_SPEECH_CACHE_BYTES).unwrap();
    std::fs::File::open(&old).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    keep_speech(dir.path(), &dir.path().join("new"), b"RIFF").unwrap();
    assert!(!old.exists() && dir.path().join("new").exists());

    let png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut zip = tavern::ArchiveWriter::new(std::io::Cursor::new(vec![]));
    zip.add("image_0.png", &png).unwrap();
    assert_eq!(unwrap_picture(zip.finish().unwrap().into_inner()).unwrap(), png);
    assert_eq!(unwrap_picture(png.clone()).unwrap(), png);
    assert!(unwrap_picture(b"{\"error\":1}".to_vec()).is_err());
}

fn env_key(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is needed"))
}

/// Free: NovelAI speech and AI Studio speech and text.
#[tokio::test]
#[ignore = "live speech and translation with NAI_API_KEY and GEMINI_API_KEY"]
async fn live_speech_and_translation() {
    let say = |person: Option<&str>| SpeechInputV1 {
        expected_visibility_epoch: None,
        story_id: None,
        channel: None,
        expected_restore_generation: None,
        text: "안녕, 다시 만나서 반가워.".into(),
        person_id: person.map(Into::into),
        voice: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "novelai", "", "v2", Some(env_key("NAI_API_KEY"))).await;
    turn_on(&store, |_| {});
    let first = speak(&store, say(Some("y"))).await;
    let again = speak(&store, say(Some("y"))).await;
    forget_secret(&store).await;
    let (bytes, mime) = first.unwrap();
    println!("[LIVE NAI SPEECH] {mime} {} bytes", bytes.len());
    assert_eq!((mime, again.unwrap().0 == bytes), ("audio/mpeg", true));
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger").await, 1);

    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "gemini", "", "gemini-3-flash-preview", Some(env_key("GEMINI_API_KEY"))).await;
    turn_on(&store, |m| {
        m.speech.model = "gemini-3.8-flash-tts".into();
        m.voice = "Kore".into();
    });
    let speech = speak(&store, say(None)).await;
    let text = translate(&store, ask("*유나가 웃는다.* 오랜만이야, 민지야.\n잘 지냈어?", false)).await;
    let prompt = describe_scene(&store, "s".into(), 1, Default::default()).await;
    forget_secret(&store).await;
    println!("[LIVE STUDIO SPEECH] {} bytes", speech.as_ref().unwrap().0.len());
    assert_eq!(speech.unwrap().1, "audio/wav");
    println!("[LIVE TRANSLATE] {text:?}\n[LIVE IMAGE PROMPT] {prompt:?}");
    let text = text.unwrap().remove(0);
    assert!(text.contains('*') && text.contains("Yuna") && text.contains('\n'));
    assert!(prompt.unwrap().to_lowercase().contains("lighthouse"));
    let spent = count(&store, "SELECT sum(settled_microusd) FROM budget_ledger WHERE status='settled'").await;
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM budget_ledger WHERE status<>'settled' OR settled_microusd>estimated_microusd"
        )
        .await,
        0
    );
    println!("[LIVE STUDIO] settled_microusd={spent}");
}

/// About 0.07 USD.
#[tokio::test]
#[ignore = "live paid Vertex picture with SANDCASTLE_VERTEX_SA_PATH"]
async fn live_picture_lands_under_its_message() {
    let secret = std::fs::read_to_string(env_key("SANDCASTLE_VERTEX_SA_PATH")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with(dir.path(), "vertex", "global", "gemini-3.1-flash-image", Some(secret)).await;
    turn_on(&store, |m| m.image_style = "watercolor".into());
    let input = ImageGenerateInputV1 {
        request_id: None,
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        prompt: "a girl in a red scarf under a foggy lighthouse".into(),
        negative: None,
        width: None,
        height: None,
        seed: None,
        story_id: Some("s".into()),
        after_seq: Some("1".into()),
    };
    let result = draw(&store, input).await;
    forget_secret(&store).await;
    let result = result.unwrap();
    println!("[LIVE PICTURE] {result:?}");
    assert_eq!(result.event_seq.as_deref(), Some("2"));
    let bytes = sync_core::blobs::read(dir.path(), &result.blob_sha256).unwrap();
    assert!(bytes.len() > 10_000);
    if let Ok(path) = std::env::var("SANDCASTLE_PICTURE_OUT") {
        std::fs::write(path, bytes).unwrap();
    }
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM budget_ledger WHERE status='settled' AND settled_microusd BETWEEN 1 AND estimated_microusd"
        )
        .await,
        1
    );
}

/// A paid model the app does not know: refused, then priced from the provider's list and billed.
/// Costs far less than a cent.
#[tokio::test]
#[ignore = "live paid OpenRouter call with OPENROUTER_API_KEY"]
async fn live_offered_price_unlocks_a_paid_model() {
    let dir = tempfile::tempdir().unwrap();
    let model = "anthropic/claude-haiku-5.5";
    let store = store_with(dir.path(), "openai", "https://openrouter.ai/api/v1", model, Some(env_key("OPENROUTER_API_KEY"))).await;
    turn_on(&store, |_| {});
    let refused = translate(&store, ask("안녕, 유나야.", true)).await;
    let listed = crate::generation::catalog(&store, "p".into()).await;
    let found = listed.as_ref().ok().and_then(|(_, all)| all.iter().find(|m| m.id == model).cloned());
    let price = found.as_ref().and_then(|m| m.price);
    store
        .db
        .execute_write(move |tx| p::set_model_price(tx, "p", model, price).map_err(provider_error))
        .await
        .unwrap();
    let text = translate(&store, ask("안녕, 유나야.", true)).await;
    forget_secret(&store).await;
    println!("[LIVE PRICE] {found:?}\n{text:?}");
    assert_eq!(refused.unwrap_err().code(), "MODEL_UNPRICED");
    assert!(text.unwrap()[0].contains("Yuna"));
    let spent = count(&store, "SELECT sum(settled_microusd) FROM budget_ledger WHERE status='settled'").await;
    println!("[LIVE PRICE] settled_microusd={spent}");
    assert!((1..1_000).contains(&spent));
}

fn picture(id: &str) -> ImageGenerateInputV1 {
    ImageGenerateInputV1 {
        request_id: Some(id.into()),
        prompt: "Saved prompt".into(),
        negative: None,
        width: None,
        height: None,
        seed: Some(77),
        story_id: Some("s".into()),
        after_seq: Some("1".into()),
        expected_visibility_epoch: None,
        expected_restore_generation: None,
    }
}
fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgba8(5, 7)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}
async fn drawing_store(dir: &Path) -> StoryStore {
    let store = store_with(dir, "fake", "", "demo", None).await;
    turn_on(&store, |_| {});
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('b','B','persona',0,0);
            UPDATE local_visibility_state SET visibility_epoch=10;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    store
}
async fn switch(store: &StoryStore, persona: Option<&'static str>) {
    store
        .db
        .execute_write(move |tx| {
            s::update_story(
                tx,
                s::UpdateStoryInput {
                    id: "s".into(),
                    title: None,
                    persona_id: persona.map(Into::into),
                    clear_persona: persona.is_none(),
                    meta_json: None,
                    meta_patch: None,
                },
            )
        })
        .await
        .unwrap();
}
async fn draw_test(store: &StoryStore, input: ImageGenerateInputV1) -> s::Result<ImageGenerateResultV1> {
    images::draw_using(store, input, |_, _| Ok(async { Ok((png(), None)) })).await
}

#[tokio::test]
async fn concurrent_duplicate_and_live_claim_survive_release_without_resending() {
    let dir = tempfile::tempdir().unwrap();
    let store = drawing_store(dir.path()).await;
    let input = picture("duplicate");
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let generate = || {
        images::draw_using(&store, input.clone(), |_, _| {
            Ok(async {
                calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let slot = store.begin_export().await.unwrap();
                let lease = store.reserve_android(slot, |_| Ok(())).await.unwrap();
                assert_eq!(draw_test(&store, input.clone()).await.unwrap_err().code(), "IMAGE_REQUEST_IN_FLIGHT");
                drop(lease);
                resume_pending_attachments(&store).await.unwrap();
                assert_eq!(
                    count(
                        &store,
                        "SELECT count(*) FROM pending_image_results WHERE status='in_flight' AND dispatched_at IS NOT NULL"
                    )
                    .await,
                    1
                );
                Ok((png(), None))
            })
        })
    };
    let result = generate().await.unwrap();
    assert_eq!(generate().await.unwrap(), result);
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    let mut other = input;
    other.prompt = "another".into();
    assert_eq!(draw_test(&store, other).await.unwrap_err().code(), "IDEMPOTENCY_CONFLICT");
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM event WHERE body='Saved prompt' AND at_ms=5 AND channel='notice:illustrations'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn pre_dispatch_denial_is_committed_without_provider_call() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = drawing_store(dir.path()).await;
    let copy = store.clone();
    store.gate.checkpoint = Some(std::sync::Arc::new(move |point| {
        if point == "image_claimed" {
            turn_on(&copy, |m| m.image.enabled = false)
        }
    }));
    let error = images::draw_using(&store, picture("disabled"), |_, _| Ok(async { panic!("provider dispatched") }))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "PRE_DISPATCH_DENIED");
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM pending_image_results WHERE status='failed' AND error_code='PRE_DISPATCH_DENIED' AND dispatched_at IS NULL"
        )
        .await,
        1
    );
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger WHERE status='released'").await, 1);
}

#[tokio::test]
async fn aba_fence_fails_after_settlement_immediate_and_recovered() {
    for deferred in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = drawing_store(dir.path()).await;
        let mut gate = None;
        let result = images::draw_using(&store, picture("aba"), |_, _| {
            Ok(async {
                assert_eq!(count(&store, "SELECT visibility_epoch FROM pending_image_results").await, 10);
                switch(&store, Some("b")).await;
                switch(&store, Some("me")).await;
                assert_eq!(count(&store, "SELECT visibility_epoch FROM local_visibility_state").await, 12);
                if deferred {
                    gate = Some(store.reserve_android(store.begin_export().await.unwrap(), |_| Ok(())).await.unwrap());
                }
                Ok((png(), None))
            })
        })
        .await;
        if deferred {
            assert_eq!(result.unwrap_err().code(), "IMAGE_REQUEST_IN_FLIGHT");
            assert_eq!(
                count(&store, "SELECT count(*) FROM pending_image_results WHERE status='pending_attach'").await,
                1
            );
            assert!(store.db.drain_and_close(std::time::Duration::from_secs(5)).await);
            drop(gate);
        } else {
            assert_eq!(result.unwrap_err().code(), "STALE_VISIBILITY_EPOCH");
        }
        let recovered = if deferred { StoryStore::open_file(dir.path()).unwrap() } else { store };
        reconcile_in_flight_on_startup(&recovered).await.unwrap();
        assert_eq!(
            count(
                &recovered,
                "SELECT count(*) FROM pending_image_results WHERE status='failed' AND error_code='STALE_VISIBILITY_EPOCH'"
            )
            .await,
            1
        );
        assert_eq!(count(&recovered, "SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
        assert_eq!(
            count(
                &recovered,
                "SELECT (SELECT count(*) FROM sync_blobs)+(SELECT count(*) FROM blob_visibility)+(SELECT count(*) FROM event)"
            )
            .await,
            1
        );
        assert_eq!(draw_test(&recovered, picture("aba")).await.unwrap_err().code(), "IMAGE_REQUEST_FAILED");
    }
}

#[tokio::test]
async fn attach_rollback_preserves_tx_one_and_retries_only_attachment() {
    let dir = tempfile::tempdir().unwrap();
    let store = drawing_store(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            Ok(tx.execute_batch(
                "CREATE TEMP TRIGGER fail_attach BEFORE UPDATE ON pending_image_results
        WHEN NEW.status='attached' BEGIN SELECT RAISE(ABORT,'temporary'); END;",
            )?)
        })
        .await
        .unwrap();
    assert!(draw_test(&store, picture("rollback")).await.is_err());
    assert_eq!(
        count(&store, "SELECT count(*) FROM pending_image_results WHERE status='pending_attach'").await,
        1
    );
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    assert_eq!(count(&store, "SELECT count(*) FROM sync_blobs").await, 0);
    assert_eq!(store.blob_grant_epoch.load(std::sync::atomic::Ordering::SeqCst), 0);
    store.db.execute_write(|tx| Ok(tx.execute_batch("DROP TRIGGER fail_attach")?)).await.unwrap();
    resume_pending_attachments(&store).await.unwrap();
    assert_eq!(count(&store, "SELECT count(*) FROM event WHERE kind='illustration'").await, 1);
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger").await, 1);
    assert_eq!(store.blob_grant_epoch.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn image_startup_only_reconciles_orphans_by_dispatch_marker() {
    let dir = tempfile::tempdir().unwrap();
    let store = drawing_store(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            for (id, at) in [("early", None), ("sent", Some(12))] {
                let key = format!("img:1:{id}");
                p::BudgetLedger::reserve(tx, "p", &key, "utility", 10, Utc::now()).map_err(provider_error)?;
                tx.execute(
                    "INSERT INTO pending_image_results(request_id,ledger_key,input_fingerprint,status,prompt,dispatched_at,created_at,updated_at)
                VALUES(?,?,'hash','in_flight','prompt',?,0,0)",
                    (id, key, at),
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    resume_pending_attachments(&store).await.unwrap();
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger WHERE status='reserved'").await, 2);
    reconcile_in_flight_on_startup(&store).await.unwrap();
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM pending_image_results i JOIN budget_ledger b ON b.request_id=i.ledger_key WHERE
        (i.request_id='early' AND i.status='failed' AND b.status='released') OR (i.request_id='sent' AND i.status='uncertain' AND b.status='unresolved')"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn standalone_and_personaless_results_get_scoped_grants_on_release() {
    for standalone in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = drawing_store(dir.path()).await;
        let mut input = picture("no-persona");
        if standalone {
            input.story_id = None;
            input.after_seq = None;
        } else {
            switch(&store, None).await;
        }
        let lease = store.reserve_android(store.begin_export().await.unwrap(), |_| Ok(())).await.unwrap();
        assert_eq!(draw_test(&store, input.clone()).await.unwrap_err().code(), "IMAGE_REQUEST_IN_FLIGHT");
        assert_eq!(count(&store, "SELECT count(*) FROM sync_blobs").await, 0);
        drop(lease);
        resume_pending_attachments(&store).await.unwrap();
        let result = draw_test(&store, input).await.unwrap();
        assert_eq!(result.event_seq.is_none(), standalone);
        assert_eq!(
            count(
                &store,
                if standalone {
                    "SELECT count(*) FROM blob_visibility WHERE visibility_scope='global'"
                } else {
                    "SELECT count(*) FROM blob_visibility WHERE visibility_scope='story_public'"
                }
            )
            .await,
            1
        );
    }
}

#[tokio::test]
async fn provider_and_stage_errors_settle_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = drawing_store(dir.path()).await;
    for (id, certainty, code) in [
        ("network", p::BillingCertainty::Uncertain, "IMAGE_REQUEST_UNCERTAIN"),
        ("unsent", p::BillingCertainty::DefinitivelyUnbilled, "IMAGE_REQUEST_FAILED"),
    ] {
        assert!(images::draw_using(&store, picture(id), |_, _| Ok(async move {
            Err(p::ProviderCallError {
                error: p::ProviderError::Http,
                billing_certainty: certainty,
                usage: None,
            })
        }))
        .await
        .is_err());
        assert_eq!(draw_test(&store, picture(id)).await.unwrap_err().code(), code);
    }
    assert_eq!(
        images::draw_using(&store, picture("invalid"), |_, _| Ok(async { Ok((vec![1, 2, 3], None)) }))
            .await
            .unwrap_err()
            .code(),
        "IMAGE_STAGE_FAILED"
    );
    assert_eq!(
        count(
            &store,
            "SELECT count(DISTINCT status) FROM budget_ledger WHERE status IN ('released','unresolved','settled')"
        )
        .await,
        3
    );
    assert_eq!(count(&store, "SELECT count(*) FROM pending_image_results WHERE status='in_flight'").await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resumed_private_grant_fences_legacy_blob_reads_and_gallery() {
    use crate::ipc::phase6_commands::read_blob;
    let dir = tempfile::tempdir().unwrap();
    let mut store = drawing_store(dir.path()).await;
    let blob = Blob::stage(dir.path(), "image/png", &png()).unwrap();
    let input = BlobGetInputV1 {
        sha256: blob.sha256.clone(),
        story_id: None,
        channel: None,
    };
    store
        .db
        .execute_write(move |tx| {
            s::add_cast_member(tx, "s", "me")?;
            s::add_cast_member(tx, "s", "y")?;
            tx.execute_batch("UPDATE event SET channel='dm:me~y' WHERE seq=1;INSERT INTO event_audience VALUES('s',1,'y');")?;
            blob.register(tx)
        })
        .await
        .unwrap();
    for thumb in [false, true] {
        read_blob(&store, input.clone(), thumb).await.unwrap();
    }
    let lease = store.reserve_android(store.begin_export().await.unwrap(), |_| Ok(())).await.unwrap();
    assert_eq!(draw_test(&store, picture("private")).await.unwrap_err().code(), "IMAGE_REQUEST_IN_FLIGHT");
    let pause = std::sync::Arc::new(std::sync::Barrier::new(3));
    let (signal, mut entered) = tokio::sync::mpsc::unbounded_channel();
    let stopped = pause.clone();
    store.gate.checkpoint = Some(std::sync::Arc::new(move |point| {
        if matches!(point, "blob_read" | "thumbnail_decoded") {
            signal.send(point == "thumbnail_decoded").unwrap();
            stopped.wait();
        }
    }));
    let attach = async {
        let mut checkpoints = [entered.recv().await.unwrap(), entered.recv().await.unwrap()];
        checkpoints.sort_unstable();
        assert_eq!(checkpoints, [false, true]);
        drop(lease);
        resume_pending_attachments(&store).await.unwrap();
        pause.wait();
    };
    let (full, small, ()) = tokio::join!(read_blob(&store, input.clone(), false), read_blob(&store, input.clone(), true), attach);
    assert!(full.is_err() && small.is_err());
    store.gate.checkpoint = None;
    assert_eq!(count(&store, "SELECT count(*) FROM blob_visibility WHERE visibility_scope='audience'").await, 1);
    let scoped = BlobGetInputV1 {
        story_id: Some("s".into()),
        channel: Some("dm:me~y".into()),
        ..input
    };
    read_blob(&store, scoped.clone(), true).await.unwrap();
    switch(&store, Some("b")).await;
    for thumb in [false, true] {
        assert!(read_blob(&store, scoped.clone(), thumb).await.is_err());
    }
    assert_eq!(
        store
            .db
            .execute_read(|tx| Ok(crate::outline::pictures(tx, "s", None, 10, None)?.total))
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn thumbnail_rechecks_visibility_after_decode() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = drawing_store(dir.path()).await;
    let blob = Blob::stage(dir.path(), "image/png", &png()).unwrap();
    let input = BlobGetInputV1 {
        sha256: blob.sha256.clone(),
        story_id: None,
        channel: None,
    };
    store.db.execute_write(move |tx| blob.register(tx)).await.unwrap();
    let (signal, mut entered) = tokio::sync::mpsc::unbounded_channel();
    let (release, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    store.gate.checkpoint = Some(std::sync::Arc::new(move |_| {
        signal.send(()).unwrap();
        wait.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }));
    let (result, ()) = tokio::join!(crate::ipc::phase6_commands::read_blob(&store, input, true), async {
        entered.recv().await.unwrap();
        store.db.execute_write(s::bump_visibility_epoch).await.unwrap();
        release.send(()).unwrap();
    });
    assert_eq!(result.unwrap_err().code(), "STALE_VISIBILITY_EPOCH");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fence_change_between_claim_and_dispatch_releases_without_http() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = drawing_store(dir.path()).await;
    let db = store.db.clone();
    let runtime = tokio::runtime::Handle::current();
    store.gate.checkpoint = Some(std::sync::Arc::new(move |point| {
        if point == "image_claimed" {
            tokio::task::block_in_place(|| runtime.block_on(db.execute_write(s::bump_visibility_epoch))).unwrap();
        }
    }));
    let error = images::draw_using(&store, picture("revoked"), |_, _| Ok(async { panic!("provider dispatched") }))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "PRE_DISPATCH_DENIED");
    assert_eq!(count(&store, "SELECT count(*) FROM budget_ledger WHERE status='released'").await, 1);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM pending_image_results WHERE dispatched_at IS NULL AND status='failed'"
        )
        .await,
        1
    );
}
