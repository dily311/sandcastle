use super::*;
use crate::{ipc, story_store::StoryStore};
use link_core::{
    pairing::sha256_token_hex,
    policy::{classify_command, COMMANDS},
};
use serde_json::{json, Value};
use tokio::time::timeout;

#[test]
fn exhaustive_policy_and_wire_keys_match_specta() {
    let out = tempfile::tempdir().unwrap();
    ipc::specta_builder().export(ipc::CommandTable, out.path().join("table.ts")).unwrap();
    let mut names = std::collections::HashSet::new();
    for cmd in COMMANDS {
        assert!(names.insert(*cmd) && classify_command(cmd).is_some(), "{cmd}");
    }
    assert!(names.len() > 200);
    assert_eq!(rpc::wire_args("story_list_v1").collect::<Vec<_>>(), ["includeDeleted"]);
    assert!(classify_command("new_future_v1").is_none());
}

#[test]
fn chat_policy_fences_and_settings_fail_closed() {
    let chat = |cmd, args| rpc::authorize(LinkRole::Chat, PeerKind::App, cmd, &args);
    for cmd in [
        "data_reset_all_v1",
        "device_link_stop_host_v1",
        "html_view_v1",
        "trash_purge_v1",
        "library_upsert_v1",
        "unknown_v1",
    ] {
        assert_eq!(chat(cmd, json!({})).unwrap_err().code, "LINK_FORBIDDEN");
    }
    assert!(rpc::authorize(LinkRole::Manage, PeerKind::Browser, "tavern_export_archive_v1", &json!({})).is_err());
    assert!(rpc::authorize(LinkRole::TransferOnly, PeerKind::App, "story_list_v1", &json!({})).is_err());
    for key in [
        "deletePermanently",
        "externalMedia",
        "theme",
        "colorMode",
        "windowFrame",
        "textLook",
        "appFontId",
        "defaultProfileId",
        "memoryAutoExtract",
        "future",
    ] {
        assert!(chat("app_settings_set_v1", json!({"patch":{"chapterRecent":6,(key):null}})).is_err(), "{key}");
    }
    chat("app_settings_set_v1", json!({"patch":{"chapterRecent":6}})).unwrap();
    for seen in [
        json!({}),
        json!({"expectedVisibilityEpoch":"1"}),
        json!({"expectedVisibilityEpoch":null,"expectedRestoreGeneration":"0"}),
    ] {
        for cmd in [
            "story_append_event_v1",
            "generate_start_v1",
            "story_update_v1",
            "surface_upsert_thread_v1",
            "surface_sns_react_v1",
            "blob_put_v1",
            "send_scheduled_reply_v1",
        ] {
            assert_eq!(chat(cmd, json!({"input":seen})).unwrap_err().code, "LINK_FENCE_REQUIRED");
        }
        assert!(chat("story_select_swipe_v1", seen).is_err());
    }
    chat("story_select_swipe_v1", json!({"expectedVisibilityEpoch":"1","expectedRestoreGeneration":"0"})).unwrap();
}

#[test]
fn opaque_files_cannot_cross_peers_or_reach_host_paths() {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join("DataSection");
    fs::write(&host, b"private").unwrap();
    let staging = dir.path().join("staging");
    let a = files::Files::new(&staging, "a");
    let b = files::Files::new(&staging, "b");
    let stage = |id: Value| json!({"input":{"fileName":"a.zip","appendTo":id,"dataBase64":"aGk="}});
    let id = a.call("file_stage_v1", stage(Value::Null)).unwrap();
    assert!(!id.as_str().unwrap().contains(['/', '\\']));
    assert_eq!(a.call("file_stage_v1", stage(id.clone())).unwrap(), id);
    let read = json!({"path":id,"offset":"0"});
    assert_eq!(a.call("file_read_v1", read.clone()).unwrap()["dataBase64"], "aGloaQ==");
    assert!(b.call("file_read_v1", read).is_err());
    assert!(b.call("file_stage_v1", stage(id.clone())).is_err());
    for path in [id, json!(host)] {
        for (cmd, mut args) in [
            ("tavern_import_archive_v1", json!({"sourcePath":path})),
            ("tavern_preview_archive_v1", json!({"sourcePath":path})),
            ("tavern_import_archive_checked_v1", json!({"input":{"sourcePath":path}})),
            ("tavern_export_archive_v1", json!({"input":{"destPath":path}})),
            ("assets_import_zip_v1", json!({"input":{"sourcePath":path}})),
            ("font_import_v1", json!({"sourcePaths":[path]})),
            ("sticker_pack_import_v1", json!({"input":{"sourcePaths":[path]}})),
        ] {
            assert!(b.resolve_archive(cmd, &mut args).is_err(), "{cmd}");
        }
    }
    let out = a.call("file_out_v1", json!({"fileName":"out.charx"})).unwrap();
    let read = json!({"path":out,"offset":"0"});
    assert!(a.call("file_read_v1", read.clone()).is_err());
    let mut args = json!({"input":{"destPath":out}});
    assert!(b.resolve_archive("tavern_export_archive_v1", &mut args).is_err());
    a.resolve_archive("tavern_export_archive_v1", &mut args).unwrap();
    let path = Path::new(args["input"]["destPath"].as_str().unwrap());
    assert!(path.starts_with(staging.join("a")) && !path.exists());
    fs::write(path, b"hi").unwrap();
    assert_eq!(a.call("file_read_v1", read).unwrap()["dataBase64"], "aGk=");
    assert_eq!(fs::read(host).unwrap(), b"private");
}

async fn seed(store: &StoryStore) {
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES ('a','A','persona',0,0),('b','B','character',0,0);
            INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','Story','a',0,0,0);",
            )?;
            story_core::add_cast_member(tx, "s", "a")?;
            story_core::add_cast_member(tx, "s", "b")?;
            Ok(())
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn chat_delete_only_trashes_even_if_host_purges() {
    let dir = tempfile::tempdir().unwrap();
    use tauri::Manager;
    let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let (state, _) = crate::AppState::open_headless(dir.path(), mgr).await.unwrap();
    let app = tauri::test::mock_app();
    assert!(app.manage(state));
    let state = app.state::<crate::AppState>();
    let store = state.store.get().unwrap();
    seed(store).await;
    store
        .settings
        .update(crate::app_settings::AppSettingsPatchV1 {
            delete_permanently: Some(true),
            ..Default::default()
        })
        .unwrap();
    let fence = store.db.execute_write(story_core::VisibilityFence::capture).await.unwrap();
    let args = json!({"targetKind":"story","targetIds":["s"],
        "expectedVisibilityEpoch":fence.visibility_epoch.unwrap().to_string(),
        "expectedRestoreGeneration":fence.restore_generation.unwrap().to_string()});
    let result = rpc::REMOTE_CHAT
        .scope(
            true,
            rpc::dispatch(
                rpc::Target {
                    app: None,
                    state: Some(app.state()),
                },
                "story_soft_delete_v1",
                args,
            ),
        )
        .await
        .unwrap();
    assert_eq!(result["permanent"], false);
    assert!(store
        .db
        .execute_read(|tx| Ok(tx
            .prepare("SELECT 1 FROM story WHERE id='s' AND deleted_at IS NOT NULL AND purged=0")?
            .exists([])?))
        .await
        .unwrap());
    let before = state.lifecycle.try_begin_draining().unwrap();
    assert!(state.lifecycle.run_bounded_shutdown(before, Duration::from_secs(10)).await);
}

#[tokio::test]
async fn competing_timer_and_manual_send_consume_one_owned_draft() {
    use story_core as s;
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    seed(&store).await;
    let fence = store
        .db
        .execute_write(|tx| {
            let draft = json!({"story":"s","id":"later","channel":s::canonical_pair_channel("dm","a","b")?,"to":["b"],"body":"hello","at":1,"reply":false});
            s::update_story(
                tx,
                s::UpdateStoryInput {
                    id: "s".into(),
                    title: None,
                    persona_id: None,
                    clear_persona: false,
                    meta_json: Some(json!({"later":[draft]}).to_string()),
                    meta_patch: None,
                },
            )?;
            s::VisibilityFence::capture(tx)
        })
        .await
        .unwrap();
    let send = || {
        store.db.execute_write(move |tx| {
            ScheduledReplyInputV1 {
                story_id: "s".into(),
                draft_id: "later".into(),
                profile_id: None,
                model_override: None,
                expected_visibility_epoch: fence.visibility_epoch.unwrap().to_string(),
                expected_restore_generation: fence.restore_generation.unwrap().to_string(),
            }
            .deliver(tx, true)
        })
    };
    let (a, b) = tokio::join!(send(), send());
    assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
    store
        .db
        .execute_read(|tx| {
            assert!(s::find_user_event_for_request(tx, "s", "later")?.is_some());
            assert!(!s::story(tx, "s")?.meta_json.contains("later"));
            Ok(())
        })
        .await
        .unwrap()
}

struct Live {
    manager: DeviceLinkManager,
    store: StoryStore,
    origin: String,
    shared: SharedHost,
    client: reqwest::Client,
    _dir: tempfile::TempDir,
}
impl Live {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let manager = DeviceLinkManager::new(dir.path(), Arc::new(provider_core::InMemorySecretStore::default()));
        let store = StoryStore::open_file(dir.path()).unwrap();
        manager.watch(&store, None);
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let view_port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        drop(tcp);
        manager
            .start(
                LinkStartHostV1 {
                    host_name: "PC".into(),
                    bind_addrs: vec!["127.0.0.1".into()],
                    fixed_port: port,
                    fixed_view_port: view_port,
                    default_role: LinkRoleV1::Chat,
                },
                None,
            )
            .await
            .unwrap();
        let shared = manager.control().await.unwrap().running.as_ref().unwrap().host.clone();
        let client = client::pinned(lock_host(&shared).unwrap().spki).unwrap();
        Self {
            manager,
            store,
            origin: format!("https://127.0.0.1:{port}"),
            shared,
            client,
            _dir: dir,
        }
    }
    fn url(&self, path: &str) -> String {
        format!("{}/link/v1/{path}", self.origin)
    }
    fn browser(&self) -> String {
        let token = link_core::pairing::generate_random_token();
        lock_host(&self.shared)
            .unwrap()
            .insert_peer(PeerRecord {
                peer_id: "browser".into(),
                name: "mobile".into(),
                role: LinkRole::Manage,
                kind: PeerKind::Browser,
                created_at_ms: now(),
                last_seen_at_ms: now(),
                user_agent: None,
                remote_ip: None,
                token_sha256_hex: sha256_token_hex(&token),
            })
            .unwrap();
        format!("__Host-sc_link={}", token.as_str())
    }
}

fn task() -> ipc::TaskEventV1 {
    ipc::TaskEventV1::LifecycleChanged {
        database_id: "task-db".into(),
        revision: "3".into(),
        task_id: "t".into(),
        attempt_id: None,
        status: ipc::TaskStatusV1::Running,
        version: "2".into(),
        visibility_epoch: Some("1".into()),
    }
}

#[tokio::test]
async fn live_pinned_rpc_bootstrap_spa_and_event_bridge() {
    let f = Live::new().await;
    let qr = f.manager.create_pairing().await.unwrap();
    let id = f.manager.pair_with_qr(&qr.qr_uri, "Phone".into()).await.unwrap().host_id;
    let (_, token) = f.manager.credentials(&id).await.unwrap();
    let bootstrap = f.manager.bootstrap_host(&id).await.unwrap();
    let story_id: String = f
        .store
        .db
        .execute_read(|tx| Ok(tx.query_row("SELECT database_id FROM story_meta", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(bootstrap.story_database_id, story_id);
    assert_eq!(bootstrap.peer_kind, LinkPeerKindV1::App);
    let index = f.client.get(&f.origin).send().await.unwrap();
    let csp = index.headers()["content-security-policy"].to_str().unwrap();
    assert!(
        csp.contains(&format!("frame-src https://127.0.0.1:{}", bootstrap.view_port))
            && csp.contains("script-src 'self';")
            && csp.contains("frame-ancestors 'none'")
    );
    assert!(index.text().await.unwrap().contains(r#"<meta name="sandcastle-link" content="v1">"#));
    assert!(f.manager.rpc_call(&id, "slash_list_commands_v1", "{}").await.unwrap().is_array());
    assert!(f.manager.rpc_call(&id, "notify_set_focus_v1", "{}").await.unwrap().is_null());
    assert_eq!(
        f.manager.rpc_call(&id, "story_append_event_v1", "{}").await.unwrap_err().code,
        "LINK_FENCE_REQUIRED"
    );
    let post = |cmd: &str| f.client.post(f.url(&format!("rpc/{cmd}"))).bearer_auth(&token);
    for cmd in ["trash_purge_v1", "backup_export_v1", "html_view_v1", "unknown_v1"] {
        let response = post(cmd).json(&json!({})).send().await.unwrap();
        assert_eq!(response.status(), 403);
        assert_eq!(response.json::<IpcErrorV1>().await.unwrap().code, "LINK_FORBIDDEN");
    }
    assert_eq!(post("story_list_v1").body("{}").send().await.unwrap().status(), 415);
    assert_eq!(post("story_list_v1").json(&"x".repeat(2 * 1024 * 1024)).send().await.unwrap().status(), 413);
    let response = f.client.get(f.url("events")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let peer_id = f.manager.ping_saved_host(&id).await.unwrap().peer_id;
    let (data, cancelled) = {
        let host = lock_host(&f.shared).unwrap();
        let session = &host.sessions[&peer_id];
        (session.data.clone(), session.cancel.subscribe())
    };
    let permits = data.limit.acquire_many(8).await.unwrap();
    assert_eq!(post("notify_set_focus_v1").json(&json!({})).send().await.unwrap().status(), 429);
    drop(permits);
    let (send, mut recv) = tokio::sync::mpsc::unbounded_channel();
    let reader = tokio::spawn(client::consume(response, move |event, value| {
        send.send((event.to_owned(), value)).unwrap();
    }));
    f.manager.task_event(&task());
    seed(&f.store).await;
    let mut next = async || timeout(Duration::from_secs(5), recv.recv()).await.unwrap().unwrap();
    assert_eq!(next().await.1["kind"], "storyChanged");
    f.store
        .db
        .execute_write(|tx| {
            story_core::bump_visibility_epoch(tx)?;
            tx.execute("UPDATE story_meta SET restore_generation=restore_generation+1", [])?;
            Ok(())
        })
        .await
        .unwrap();
    for kind in ["restoreChanged", "visibilityChanged", "storyChanged"] {
        assert_eq!(next().await.1["kind"], kind)
    }
    data.progress
        .send(ipc::ArchiveProgressV1 {
            path: "opaque".into(),
            done: 1,
            total: 2,
        })
        .unwrap();
    assert_eq!(next().await.0, "archive-progress");
    let mut lagged = stream::Subscription::new(&f.manager.events, &data, cancelled);
    for _ in 0..257 {
        let _ = f.manager.events.send(stream::LinkStreamEvent {
            name: "story_changed",
            data: json!({}),
        });
    }
    assert!(lagged.next().await.is_none());
    f.manager.revoke_peer(&peer_id).await.unwrap();
    timeout(Duration::from_secs(5), reader).await.unwrap().unwrap();
    f.manager.shutdown().await;
}

#[tokio::test]
async fn browser_csrf_view_port_quota_cookie_and_revocation() {
    let f = Live::new().await;
    let cookie = f.browser();
    let get = |path: &str| f.client.get(f.url(path)).header("cookie", &cookie).header("sec-fetch-site", "same-origin");
    let body: Value = get("bootstrap").send().await.unwrap().json().await.unwrap();
    assert_eq!(body["role"], "chat");
    assert_eq!(body["peerKind"], "browser");
    let csrf = get("browser/csrf").send().await.unwrap().json::<Value>().await.unwrap()["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let post = |path: &str| {
        f.client
            .post(f.url(path))
            .header("cookie", &cookie)
            .header("sec-fetch-site", "same-origin")
            .header("origin", &f.origin)
    };
    assert_eq!(post("rpc/html_view_v1").json(&json!({})).send().await.unwrap().status(), 403);
    assert_eq!(get("events").send().await.unwrap().status(), 403);
    let mut events = post("events").header("x-sandcastle-link", &csrf).send().await.unwrap();
    assert_eq!(events.status(), 200);
    let view = || {
        post("rpc/html_view_v1")
            .header("x-sandcastle-link", &csrf)
            .json(&json!({"html":"<p>browser</p>"}))
    };
    let url = view().send().await.unwrap().json::<String>().await.unwrap();
    assert!(url.starts_with(&format!("https://127.0.0.1:{}/", body["viewPort"])));
    let response = f.client.get(&url).header("cookie", "__Host-sc_link=bogus").send().await.unwrap();
    let csp = response.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("sandbox allow-scripts") && csp.contains("script-src 'nonce-") && csp.contains(&format!("frame-ancestors {}", f.origin)));
    assert!(response.text().await.unwrap().contains("<p>browser</p>"));
    let local = crate::html_view::register("host".into()).unwrap();
    for _ in 1..32 {
        assert_eq!(view().send().await.unwrap().status(), 200)
    }
    assert_ne!(view().send().await.unwrap().status(), 200);
    assert_eq!(
        crate::html_view::answer(&tauri::http::Request::builder().uri(local).body(vec![]).unwrap()).status(),
        200
    );
    f.manager.revoke_peer("browser").await.unwrap();
    assert_eq!(f.client.get(&url).header("cookie", &cookie).send().await.unwrap().status(), 404);
    assert!(timeout(Duration::from_secs(3), events.chunk()).await.unwrap().unwrap().is_none());
    f.manager.shutdown().await;
}

#[tokio::test]
async fn lost_reply_is_ambiguous_and_post_is_not_replayed() {
    use tokio::io::AsyncReadExt;
    let f = Live::new().await;
    let qr = f.manager.create_pairing().await.unwrap();
    let id = f.manager.pair_with_qr(&qr.qr_uri, "Phone".into()).await.unwrap().host_id;
    let state: HostState = read(&f.manager.dir, STATE_FILE).unwrap();
    let identity = identity::load_or_issue_host_identity(
        &f.manager.secrets,
        Some(&state.tls_key_secret_ref),
        &state.host_name,
        &strings(&state.last_bind_addrs),
    )
    .unwrap();
    let tls = tokio_rustls::TlsAcceptor::from(identity.server_config().unwrap());
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut clients: Clients = read(&f.manager.dir, CLIENTS_FILE).unwrap();
    clients.hosts[0].port = tcp.local_addr().unwrap().port();
    save(&f.manager.dir, CLIENTS_FILE, &clients).unwrap();
    let drop_reply = async {
        let (stream, _) = tcp.accept().await.unwrap();
        let mut conn = tls.accept(stream).await.unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n{}") {
            assert_ne!(conn.read_buf(&mut bytes).await.unwrap(), 0);
        }
        assert!(bytes.starts_with(b"POST /link/v1/rpc/generate_start_v1 "));
        drop(conn);
        assert!(timeout(Duration::from_millis(300), tcp.accept()).await.is_err());
    };
    let (reply, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(f.manager.rpc_call(&id, "generate_start_v1", "{}"), drop_reply)
    })
    .await
    .unwrap();
    assert_eq!(reply.unwrap_err().code, "LINK_AMBIGUOUS");
}

#[tokio::test]
async fn archive_progress_is_not_shared_or_sent_to_the_wrong_peer() {
    let f = Live::new().await;
    f.browser();
    let record = lock_host(&f.shared).unwrap().state.peers[0].clone();
    let a = PeerSessionData::new(&record, f._dir.path());
    let b = PeerSessionData::new(&PeerRecord { peer_id: "b".into(), ..record }, f._dir.path());
    let (stop, rx) = watch::channel(());
    let mut first = stream::Subscription::new(&f.manager.events, &a, rx.clone());
    let mut second = stream::Subscription::new(&f.manager.events, &b, rx);
    a.progress
        .send(ipc::ArchiveProgressV1 {
            path: "file-id".into(),
            done: 1,
            total: 2,
        })
        .unwrap();
    assert!(first.next().await.is_some());
    assert!(timeout(Duration::from_millis(50), second.next()).await.is_err());
    drop(stop);
    assert!(second.next().await.is_none());
}

#[tokio::test]
async fn chat_peer_never_sees_or_steers_host_sync_tasks() {
    use tauri::Manager;
    let dir = tempfile::tempdir().unwrap();
    let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let (state, _) = crate::AppState::open_headless(dir.path(), mgr.clone()).await.unwrap();
    let app = tauri::test::mock_app();
    assert!(app.manage(state));
    let state = app.state::<crate::AppState>();
    let sync = mgr
        .submit_custom("sync-req".into(), "sync_run_v1".into(), "sync".into(), 1, "{}".into())
        .await
        .unwrap()
        .task;
    for _ in ["cancel", "resume", "dismiss"] {
        assert_eq!(ipc::remote_task_allowed(&state, &sync.id).await.unwrap_err().code, "LINK_FORBIDDEN");
    }
    assert_eq!(ipc::remote_task_allowed(&state, "missing").await.unwrap_err().code, "LINK_FORBIDDEN");
    let snapshot = rpc::REMOTE_CHAT
        .scope(
            true,
            rpc::dispatch(
                rpc::Target {
                    app: None,
                    state: Some(app.state()),
                },
                "task_snapshot_v1",
                json!({}),
            ),
        )
        .await
        .unwrap();
    assert!(snapshot["tasks"].as_array().unwrap().iter().any(|t| t["id"] == sync.id.as_str()));
    let seen = rpc::remote_snapshot(snapshot);
    assert!(seen["tasks"].as_array().unwrap().iter().all(|t| t["id"] != sync.id.as_str()));
    assert!(seen["activeProgress"].as_array().unwrap().iter().all(|p| p["taskId"] != sync.id.as_str()));

    let (events, mut sse) = tokio::sync::broadcast::channel(16);
    let (feed, tasks) = tokio::sync::mpsc::unbounded_channel();
    let engine = mgr.clone();
    let forward = tokio::spawn(stream::forward_tasks(tasks, events, move |id: String| {
        let engine = engine.clone();
        async move {
            id == "chat"
                || engine
                    .get_task(&id)
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|t| ipc::remote_task_visible(&t.task_type, &t.scope_key))
        }
    }));
    let event = |id: &str| ipc::TaskEventV1::LifecycleChanged {
        database_id: "db".into(),
        revision: "1".into(),
        task_id: id.into(),
        attempt_id: None,
        status: ipc::TaskStatusV1::Running,
        version: "1".into(),
        visibility_epoch: None,
    };
    for id in [sync.id.as_str(), "chat", sync.id.as_str()] {
        feed.send(event(id)).unwrap();
    }
    drop(feed);
    forward.await.unwrap();
    assert_eq!(sse.recv().await.unwrap().data["taskId"], "chat");
    assert!(sse.try_recv().is_err());
    let before = state.lifecycle.try_begin_draining().unwrap();
    assert!(state.lifecycle.run_bounded_shutdown(before, Duration::from_secs(10)).await);
}

#[tokio::test]
async fn deletes_from_before_a_restore_never_reach_restored_data() {
    use tauri::Manager;
    for cmd in ["story_soft_delete_v1", "trash_restore_v1", "trash_purge_v1", "library_delete_v1"] {
        let r = rpc::authorize(LinkRole::Manage, PeerKind::App, cmd, &json!({"expectedVisibilityEpoch":"1"}));
        assert_eq!(r.unwrap_err().code, "LINK_FENCE_REQUIRED", "{cmd}");
    }
    for cmd in ["chapter_split_v1", "chapter_rename_v1", "chapter_delete_v1", "chapter_auto_split_v1"] {
        let r = rpc::authorize(LinkRole::Chat, PeerKind::App, cmd, &json!({"input":{"storyId":"s"}}));
        assert_eq!(r.unwrap_err().code, "LINK_FENCE_REQUIRED", "{cmd}");
    }
    let dir = tempfile::tempdir().unwrap();
    let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let (state, _) = crate::AppState::open_headless(dir.path(), mgr).await.unwrap();
    let app = tauri::test::mock_app();
    assert!(app.manage(state));
    let state = app.state::<crate::AppState>();
    let store = state.store.get().unwrap();
    seed(store).await;
    store
        .settings
        .update(crate::app_settings::AppSettingsPatchV1 {
            delete_permanently: Some(true),
            ..Default::default()
        })
        .unwrap();
    let now = || async { store.db.execute_write(story_core::VisibilityFence::capture).await.unwrap() };
    let call = |cmd: &'static str, args: Value| {
        rpc::dispatch(
            rpc::Target {
                app: None,
                state: Some(app.state()),
            },
            cmd,
            args,
        )
    };
    let seen = now().await;
    let old = seen.restore_generation.unwrap().to_string();
    store
        .db
        .execute_write(|tx| {
            story_core::soft_delete(tx, "story", "s")?;
            tx.execute("UPDATE story_meta SET restore_generation=restore_generation+1", [])?;
            Ok(())
        })
        .await
        .unwrap();
    let epoch = now().await.visibility_epoch.unwrap().to_string();
    let purge = call(
        "trash_purge_v1",
        json!({"input":{"scope":"all"},"expectedVisibilityEpoch":epoch,"expectedRestoreGeneration":old}),
    );
    assert_eq!(purge.await.unwrap_err().code, "RESTORE_GENERATION_MISMATCH");
    let trashed = |sql: &'static str| async move { store.db.execute_read(move |tx| Ok(tx.prepare(sql)?.exists([])?)).await.unwrap() };
    assert!(trashed("SELECT 1 FROM story WHERE id='s' AND deleted_at IS NOT NULL AND purged=0").await);
    store
        .db
        .execute_write(|tx| Ok(tx.execute("UPDATE story SET deleted_at=NULL WHERE id='s'", [])?))
        .await
        .unwrap();
    let epoch = now().await.visibility_epoch.unwrap().to_string();
    let delete = call(
        "story_soft_delete_v1",
        json!({"targetKind":"story","targetIds":["s"],"expectedVisibilityEpoch":epoch,"expectedRestoreGeneration":old}),
    );
    assert_eq!(delete.await.unwrap_err().code, "RESTORE_GENERATION_MISMATCH");
    let chapter = call(
        "chapter_delete_v1",
        json!({"input":{"storyId":"s","chapterSeq":"1","expectedVisibilityEpoch":epoch,"expectedRestoreGeneration":old}}),
    );
    assert_eq!(chapter.await.unwrap_err().code, "RESTORE_GENERATION_MISMATCH");
    assert!(trashed("SELECT 1 FROM story WHERE id='s' AND deleted_at IS NULL AND purged=0").await);
    let made = call(
        "library_upsert_v1",
        json!({"input":{"kind":"document","name":"p","scope":"global","scopeId":null,"enabled":true,"sortOrder":0,"dataJson":"{\"text\":\"\"}"}}),
    );
    let item = made.await.unwrap()["id"].as_str().unwrap().to_owned();
    let gone = call(
        "library_delete_v1",
        json!({"itemIds":[item],"expectedVisibilityEpoch":epoch,"expectedRestoreGeneration":old}),
    );
    assert_eq!(gone.await.unwrap_err().code, "RESTORE_GENERATION_MISMATCH");
    assert!(trashed("SELECT 1 FROM library_items WHERE deleted_at IS NULL").await);
    let fresh = now().await;
    let delete = call(
        "story_soft_delete_v1",
        json!({"targetKind":"story","targetIds":["s"],
            "expectedVisibilityEpoch":fresh.visibility_epoch.unwrap().to_string(),
            "expectedRestoreGeneration":fresh.restore_generation.unwrap().to_string()}),
    );
    assert_eq!(delete.await.unwrap()["permanent"], true);
    let before = state.lifecycle.try_begin_draining().unwrap();
    assert!(state.lifecycle.run_bounded_shutdown(before, Duration::from_secs(10)).await);
}

#[tokio::test]
async fn scheduled_reply_survives_a_refused_admission_without_saying_it_twice() {
    use story_core as s;
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    seed(&store).await;
    let fence = store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
                VALUES('p','P','openai','https://api.openai.com/v1','demo',100000,100,0,0);",
            )?;
            let draft = json!({"story":"s","id":"later","channel":s::canonical_pair_channel("dm","a","b")?,"to":["b"],"body":"hello","at":1,"reply":true});
            s::update_story(
                tx,
                s::UpdateStoryInput {
                    id: "s".into(),
                    title: None,
                    persona_id: None,
                    clear_persona: false,
                    meta_json: Some(json!({"later":[draft]}).to_string()),
                    meta_patch: None,
                },
            )?;
            s::VisibilityFence::capture(tx)
        })
        .await
        .unwrap();
    let send = || {
        store.db.execute_write(move |tx| {
            ScheduledReplyInputV1 {
                story_id: "s".into(),
                draft_id: "later".into(),
                profile_id: Some("p".into()),
                model_override: None,
                expected_visibility_epoch: s::current_visibility_epoch(tx)?.to_string(),
                expected_restore_generation: fence.restore_generation.unwrap().to_string(),
            }
            .deliver(tx, true)
        })
    };
    let first = send().await.unwrap().unwrap();
    assert_eq!(first.request_id, "later");
    let waiting = || async {
        store
            .db
            .execute_read(|tx| {
                let meta: Value = serde_json::from_str(&s::story(tx, "s")?.meta_json).unwrap();
                let said = tx.query_row("SELECT count(*) FROM event WHERE uid='user:later'", [], |r| r.get::<_, i64>(0))?;
                Ok((meta["later"].as_array().cloned().unwrap_or_default(), said))
            })
            .await
            .unwrap()
    };
    let (left, said) = waiting().await;
    assert_eq!(said, 1);
    assert_eq!((left.len(), &left[0]["failed"], &left[0]["replyPending"]), (1, &json!(true), &json!(true)));
    // A person's stale settings can neither drop the pending reply nor mark one of their own.
    let mut edited = left[0].clone();
    edited.as_object_mut().unwrap().remove("replyPending");
    edited["failed"] = json!(false);
    let forged = json!({"id":"forged","channel":"scene","to":[],"body":"x","replyPending":true});
    for stale in [json!({}), json!({"later":[]}), json!({"later":[edited]}), json!({"later":[forged]})] {
        store
            .db
            .execute_write(move |tx| {
                s::update_story(
                    tx,
                    s::UpdateStoryInput {
                        id: "s".into(),
                        title: None,
                        persona_id: None,
                        clear_persona: false,
                        meta_json: Some(stale.to_string()),
                        meta_patch: None,
                    },
                )
            })
            .await
            .unwrap();
        let now = waiting().await.0;
        assert!(now.contains(&left[0]), "{now:?}");
        assert!(now.iter().all(|e| e["id"] == "later" || e.get("replyPending").is_none()), "{now:?}");
    }
    store
        .db
        .execute_write(|tx| {
            let mut meta: Value = serde_json::from_str(&s::story(tx, "s")?.meta_json).unwrap();
            meta["later"].as_array_mut().unwrap().retain(|e| e["id"] == "later");
            tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [meta.to_string()])?;
            Ok(())
        })
        .await
        .unwrap();
    // Admission was refused here. Sending again asks for the reply only.
    let again = send().await.unwrap().unwrap();
    assert_eq!(again.user_message_body.as_deref(), Some("hello"));
    assert_eq!(waiting().await.1, 1);
    store
        .db
        .execute_write(|tx| crate::ipc::link_commands::settle_reply(tx, "s", "later"))
        .await
        .unwrap();
    let (left, said) = waiting().await;
    assert!(left.is_empty());
    assert_eq!(said, 1);
    assert!(send().await.is_err());
}

#[tokio::test]
async fn browser_logout_forgets_the_peer_and_clears_the_cookie() {
    let f = Live::new().await;
    let cookie = f.browser();
    let get = |path: &str| f.client.get(f.url(path)).header("cookie", &cookie).header("sec-fetch-site", "same-origin");
    let csrf = get("browser/csrf").send().await.unwrap().json::<Value>().await.unwrap()["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let logout = || {
        f.client
            .post(f.url("browser/logout"))
            .header("cookie", &cookie)
            .header("sec-fetch-site", "same-origin")
            .header("origin", &f.origin)
    };
    assert_eq!(logout().send().await.unwrap().status(), 403);
    assert_eq!(logout().header("x-sandcastle-link", "wrong").send().await.unwrap().status(), 403);
    let cross = logout().header("x-sandcastle-link", &csrf).header("origin", "https://evil.test");
    assert_ne!(cross.send().await.unwrap().status(), 204);
    let done = logout().header("x-sandcastle-link", &csrf).send().await.unwrap();
    assert_eq!(done.status(), 204);
    assert_eq!(
        done.headers()["set-cookie"],
        "__Host-sc_link=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"
    );
    assert_eq!(get("bootstrap").send().await.unwrap().status(), 401);
    assert_eq!(get("browser/csrf").send().await.unwrap().status(), 401);
    assert!(lock_host(&f.shared).unwrap().state.peers.iter().all(|p| p.peer_id != "browser"));
    f.manager.shutdown().await;
}

#[tokio::test]
async fn legacy_gallery_rpc_and_viewer_scoped_annotations() {
    use tauri::Manager;
    let dir = tempfile::tempdir().unwrap();
    let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let (state, _) = crate::AppState::open_headless(dir.path(), mgr).await.unwrap();
    let app = tauri::test::mock_app();
    assert!(app.manage(state));
    let state = app.state::<crate::AppState>();
    seed(state.store.get().unwrap()).await;
    let call = |cmd: &'static str, args: Value| {
        rpc::dispatch(
            rpc::Target {
                app: None,
                state: Some(app.state()),
            },
            cmd,
            args,
        )
    };
    let gallery = call("story_pictures_v1", json!({"storyId":"s","beforeSeq":null,"limit":12})).await.unwrap();
    assert_eq!(gallery["total"], 0);
    assert_eq!(
        call("read_annotations_list_v1", json!({"storyId":"s","viewerId":"a"})).await.unwrap(),
        json!([])
    );
    assert!(call("read_annotations_list_v1", json!({"storyId":"s","viewerId":"b","kind":"bookmark"}))
        .await
        .is_err());
    for cmd in ["read_annotations_list_v1", "blob_thumbnail_v1"] {
        rpc::authorize(LinkRole::Chat, PeerKind::App, cmd, &json!({})).unwrap();
    }
}

#[tokio::test]
async fn reset_and_publication_exclude_each_other_in_both_orders() {
    let dir = tempfile::tempdir().unwrap();
    let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let (state, _) = crate::AppState::open_headless(dir.path(), mgr).await.unwrap();
    let store = state.store.get().unwrap();
    let link = &state.device_link;
    let control = link.control.lock().await;
    let publish = store.publish_guard().await.unwrap();
    assert!(matches!(link.request_reset().await, Err(DeviceLinkResetError::EpubWriteInProgress)));
    drop(publish);
    let slot = store.begin_export().await.unwrap();
    assert!(matches!(link.request_reset().await, Err(DeviceLinkResetError::EpubWriteInProgress)));
    let lease = store.reserve_android(slot, |_| Ok(())).await.unwrap();
    assert!(matches!(link.request_reset().await, Err(DeviceLinkResetError::EpubWriteInProgress)));
    assert!(!control.closed && !crate::data_reset::pending(dir.path()).unwrap());
    drop(lease);
    let resetting = link.request_reset();
    tokio::pin!(resetting);
    tokio::select! {biased;_=&mut resetting=>panic!("reset bypassed control"),_=tokio::task::yield_now()=>{}}
    assert!(store.epub_settings_gate.try_read().is_err());
    drop(control);
    resetting.await.unwrap();
    assert!(crate::data_reset::pending(dir.path()).unwrap());
    assert!(store.publish_guard().await.is_err());
    assert!(store.begin_export().await.is_err());
}

#[test]
fn epub_is_host_only_for_every_role_and_peer() {
    let commands: Vec<_> = COMMANDS.iter().filter(|cmd| cmd.starts_with("epub_")).collect();
    assert_eq!(commands.len(), 7);
    for cmd in commands {
        for role in [LinkRole::Chat, LinkRole::Manage, LinkRole::TransferOnly] {
            for peer in [PeerKind::App, PeerKind::Browser] {
                assert_eq!(rpc::authorize(role, peer, cmd, &json!({})).unwrap_err().code, "LINK_FORBIDDEN", "{cmd}");
            }
        }
    }
}
