use std::{
    io::{Read, Write},
    net::TcpListener,
};

use super::*;
use crate::ipc::NotifySettingsV1;

/// A model that answers everyone after a moment.
fn model(wait: Duration) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut socket in server.incoming().flatten() {
            let (mut data, mut buf) = (vec![], [0; 4096]);
            loop {
                let n = socket.read(&mut buf).unwrap_or(0);
                data.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&data).to_lowercase();
                let Some((head, _)) = text.split_once("\r\n\r\n") else { continue };
                let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                if n == 0 || data.len() >= head.len() + 4 + len {
                    break;
                }
            }
            std::thread::sleep(wait);
            let content = if String::from_utf8_lossy(&data).contains("include_episode") {
                r#"{"episode":{"title":"day","summary":"hello"}}"#
            } else {
                "자?"
            };
            let part = serde_json::json!({"choices":[{"index":0,"delta":{"content":content},"finish_reason":"stop"}]});
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {part}\n\ndata: [DONE]\n\n"
            );
        }
    });
    url
}
/// The phone of Me, where Yuna may write first, closed again as if the app had been stopped.
async fn left_alone(url: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let (secrets, url) = (store.secrets.clone(), url.to_owned());
    store
        .db
        .execute_write(move |tx| {
            let input = provider_core::UpsertProviderProfileInput {
                id: Some("p".into()),
                name: "P".into(),
                provider_kind: "openai".into(),
                base_url: Some(url),
                default_model: "m".into(),
                max_context_tokens: 32_000,
                max_output_tokens: 1_000,
                enabled: true,
            };
            provider_core::upsert_profile(tx, secrets.as_ref(), input).unwrap();
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0),('y','Yuna','character',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,meta_json,created_at,updated_at) VALUES('s','폰','me',0,'{\"daily\":true,\"routinesAsked\":[\"y\"]}',0,0);",
            )?;
            story_core::add_cast_member(tx, "s", "y")?;
            let room = story_core::ThreadInput {
                id: None,
                story_id: "s".into(),
                channel: "dm:new".into(),
                kind: "dm".into(),
                title: "Yuna".into(),
                participants: vec!["me".into(), "y".into()],
                muted: false,
            };
            story_core::upsert_thread(tx, room)?;
            let policy = story_core::schedule::Policy {
                enabled: true,
                start: 0,
                end: 0,
                cooldown: 3_600_000,
                debounce: 0,
                max: 9,
                chat: 1000,
            };
            story_core::schedule::set_policy(tx, "s", &policy).map(drop)
        })
        .await
        .unwrap();
    assert!(store.db.drain_and_close(SHUTDOWN_DEADLINE).await);
    let loud = NotifySettingsV1 {
        enabled: true,
        ..NotifyService::open(dir.path()).settings()
    };
    NotifyService::open(dir.path()).update_settings(loud).unwrap();
    dir
}
fn own(dir: &Path) -> Arc<AppSettingsService> {
    Arc::new(AppSettingsService::open(dir))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn someone_writes_while_the_app_is_closed_and_leaves_it_ready_to_open() {
    let dir = left_alone(&model(Duration::ZERO)).await;
    let away = Away::default();
    let told = away.look(dir.path(), own(dir.path())).await;
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].shown.title.as_str(), told[0].shown.body.as_str()), ("Yuna", "자?"));
    assert_eq!(told[0].open.story_id.as_deref(), Some("s"));
    assert!(
        away.look(dir.path(), own(dir.path())).await.is_empty(),
        "not twice within the pause between messages"
    );
    assert!(away.hand_over().await.is_none());
    assert!(InstanceLock::acquire(dir.path()).is_ok(), "the app can open it now");
    assert!(!SessionSentinel::start(dir.path()).unwrap().previous().unclean);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn regression_away_waits_for_extraction_after_delivery() {
    let dir = left_alone(&model(Duration::from_millis(350))).await;
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            let channel = story_core::list_threads(tx, "s", "me")?[0].input.channel.clone();
            for _ in 0..4 {
                story_core::append_event(
                    tx,
                    story_core::AppendEventInput {
                        story_id: "s".into(),
                        uid: None,
                        actor_id: Some("me".into()),
                        channel: channel.clone(),
                        kind: "user".into(),
                        body: "Hi".into(),
                        audience_ids: vec!["me".into(), "y".into()],
                        at_ms: None,
                        place: None,
                        meta_json: None,
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    assert!(store.db.drain_and_close(SHUTDOWN_DEADLINE).await);
    let settings = own(dir.path());
    settings
        .update(crate::app_settings::AppSettingsPatchV1 {
            memory_auto_extract: Some(true),
            memory_extract_every: Some(5),
            memory_model: Some(crate::app_settings::MemoryModelV1 {
                profile_id: "p".into(),
                model: String::new(),
            }),
            ..Default::default()
        })
        .unwrap();
    let told = Away::default().look(dir.path(), settings).await;
    assert_eq!(told.len(), 1);
    let store = StoryStore::open_file(dir.path()).unwrap();
    let spans = store
        .db
        .execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM memory_extraction_spans", [], |r| r.get::<_, i64>(0))?))
        .await
        .unwrap();
    assert_eq!(spans, 1);
    assert!(store.db.drain_and_close(SHUTDOWN_DEADLINE).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn opening_the_app_takes_over_whoever_is_still_writing() {
    let dir = left_alone(&model(Duration::from_millis(1500))).await;
    let away = Arc::new(Away::default());
    let looking = {
        let (away, path) = (away.clone(), dir.path().to_owned());
        tokio::spawn(async move { away.look(&path, own(&path)).await })
    };
    while away.parked.lock().await.is_none() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let engine = away.hand_over().await.expect("it still runs");
    assert_eq!(looking.await.unwrap().len(), 1, "the message is not lost");
    let written = engine
        .store
        .db
        .execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM event WHERE body='자?'", [], |r| r.get::<_, i64>(0))?))
        .await;
    assert_eq!(written.unwrap(), 1, "the engine the app received is still open");
    assert!(away.look(dir.path(), own(dir.path())).await.is_empty(), "the app looks by itself now");
    engine.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn nothing_is_opened_before_the_app_was_used_or_while_it_is_to_be_erased() {
    let empty = tempfile::tempdir().unwrap();
    assert!(Away::default().look(empty.path(), own(empty.path())).await.is_empty());
    assert!(!empty.path().join("story.db").exists());

    let dir = left_alone(&model(Duration::ZERO)).await;
    data_reset::request(dir.path()).unwrap();
    assert!(Away::default().look(dir.path(), own(dir.path())).await.is_empty());
}
