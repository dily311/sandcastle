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
