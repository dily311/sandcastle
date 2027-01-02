use super::*;
use crate::{
    generation::sync_jobs,
    ipc::{
        phase6_commands,
        phase6_contract::{SyncConfigureInputV1, SyncRunModeV1, SyncRunOutcomePayloadV1, SyncStartInputV1, SyncTargetKindV1},
    },
    story_store::StoryStore,
};
use base64::Engine;
use link_core::{
    identity::{build_reqwest_client, decode_spki_hex, pinned_client_config},
    protocol::BrowserPairRequest,
};
use provider_core::InMemorySecretStore;
use serde_json::{json, Value};
use story_core as s;
use sync_core::target::{SyncTarget, META};
use task_core::{TaskManager, TaskStatus};
use tempfile::TempDir;

struct SyncDevice {
    manager: Arc<DeviceLinkManager>,
    store: StoryStore,
    engine: Arc<TaskManager>,
    _cache: TempDir,
    _data: TempDir,
}

impl SyncDevice {
    async fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut store = StoryStore::open_file(data.path()).unwrap();
        store.secrets = Arc::new(InMemorySecretStore::default());
        let engine = TaskManager::open_file_default(data.path().join("tasks.db")).unwrap();
        let manager = Arc::new(DeviceLinkManager::new(data.path(), store.secrets.clone()));
        let _ = store.device_link.set(manager.clone());
        manager.watch(&store, None);
        manager.init_transfers(cache.path(), store.clone(), engine.clone()).unwrap();
        crate::generation::initialize(&engine, &store).await.unwrap();
        Self {
            manager,
            store,
            engine,
            _cache: cache,
            _data: data,
        }
    }

    async fn start_host(&self, role: LinkRoleV1) -> u16 {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let view_port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        self.manager
            .start(
                LinkStartHostV1 {
                    host_name: "HostPC".into(),
                    bind_addrs: vec!["127.0.0.1".into()],
                    fixed_port: port,
                    fixed_view_port: view_port,
                    default_role: role,
                },
                None,
            )
            .await
            .unwrap();
        port
    }

    async fn run_sync(&self, req_id: &str, mode: SyncRunModeV1, init: bool) -> SyncRunOutcomePayloadV1 {
        let task = sync_jobs::admit(
            &self.store,
            &self.engine,
            SyncStartInputV1 {
                request_id: req_id.into(),
                mode,
                allow_initialize_remote: Some(init),
            },
        )
        .await
        .unwrap();
        let done = tokio::time::timeout(Duration::from_secs(90), async {
            loop {
                if self.engine.health_stats_sync().active_workers == 0 {
                    if let Some(found) = self
                        .engine
                        .snapshot()
                        .await
                        .unwrap()
                        .tasks
                        .into_iter()
                        .find(|t| t.id == task.id && !matches!(t.status, TaskStatus::Pending | TaskStatus::Running))
                    {
                        return found;
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(done.status, TaskStatus::Completed, "sync failed: {:?}", done.error);
        serde_json::from_str(&done.result_text.unwrap()).unwrap()
    }

    async fn append_event(&self, story_id: &str, uid: &str, body: &str) {
        let story = story_id.to_owned();
        let uid = uid.to_owned();
        let body = body.to_owned();
        self.store
            .db
            .execute_write(move |tx| {
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: story,
                        uid: Some(uid),
                        channel: "scene".into(),
                        kind: "user".into(),
                        actor_id: Some("p1".into()),
                        place: None,
                        body,
                        audience_ids: vec!["p1".into()],
                        at_ms: Some(1000),
                        meta_json: None,
                    },
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lan_sync_e2ee_bidirectional_init_race_conflict_fork_and_blob_recovery() {
    let host = SyncDevice::new().await;
    let client = SyncDevice::new().await;
    let port = host.start_host(LinkRoleV1::Manage).await;

    // Pair client to host over TLS 1.3 + SPKI pinning.
    let pairing = host.manager.create_pairing().await.unwrap();
    let saved = client.manager.pair_with_qr(&pairing.qr_uri, "AndroidPhone".into()).await.unwrap();

    // Host gets local mailbox path & stable mailbox_id; Client queries /link/v1/sync/info.
    let mailbox = host.manager.host_mailbox_info().await.unwrap();
    let info = client.manager.lan_sync_info(&saved.host_id).await.unwrap();
    assert_eq!(info.mailbox_id, mailbox.mailbox_id);
    assert_eq!(info.host_spki_sha256, saved.spki_sha256_hex);
    assert_eq!(info.target_key, sync_core::config::lan_peer_key(&saved.spki_sha256_hex, &mailbox.mailbox_id));

    // 1) Concurrent put_bytes_if_absent race on META over TLS 1.3: exactly one wins (200), loser gets 409 -> Ok(None).
    let race_a = client.manager.lan_peer_target(&saved.host_id, &info.target_key).await.unwrap();
    let race_b = client.manager.lan_peer_target(&saved.host_id, &info.target_key).await.unwrap();
    let (res_a, res_b) = tokio::join!(
        race_a.put_bytes_if_absent(META, b"{\"race\":\"a\"}"),
        race_b.put_bytes_if_absent(META, b"{\"race\":\"b\"}"),
    );
    let win_a = res_a.unwrap();
    let win_b = res_b.unwrap();
    assert_ne!(win_a.is_some(), win_b.is_some(), "exactly one initializer must win put_bytes_if_absent");
    // A paired app may create META once, never replace or delete it.
    let (_, token) = client.manager.credentials(&saved.host_id).await.unwrap();
    let http = build_reqwest_client(pinned_client_config(decode_spki_hex(&saved.spki_sha256_hex).unwrap()).unwrap()).unwrap();
    let object = |name: &str| format!("https://127.0.0.1:{port}/link/v1/sync/object?name={name}");
    let status = |r: reqwest::Response| r.status().as_u16();
    assert_eq!(status(http.delete(object(META)).bearer_auth(&token).send().await.unwrap()), 403);
    assert_eq!(status(http.put(object(META)).bearer_auth(&token).body("{}").send().await.unwrap()), 403);
    assert!(race_a.delete(META).await.is_err());
    let piece = format!("pieces/{}", "a".repeat(64));
    assert_eq!(status(http.put(object(&piece)).bearer_auth(&token).body("x").send().await.unwrap()), 200);
    assert_eq!(status(http.put(object(&piece)).bearer_auth(&token).body("x").send().await.unwrap()), 200);
    assert_eq!(status(http.put(object(&piece)).bearer_auth(&token).body("y").send().await.unwrap()), 409);
    assert_eq!(status(http.delete(object(&piece)).bearer_auth(&token).send().await.unwrap()), 403);
    let shared = host.manager.mailbox.get().unwrap().target.clone();
    shared.delete_blocking(&piece).unwrap();
    shared.delete_blocking(META).unwrap();

    // 2) Configure Host as FolderTarget on its LAN mailbox and Client as LanPeerTarget.
    let host_status = phase6_commands::configure(
        &host.store,
        SyncConfigureInputV1 {
            target_kind: SyncTargetKindV1::Folder,
            folder_path: Some(mailbox.mailbox_path.clone()),
            drive_client_id: None,
            drive_account_hint: None,
            lan_peer_id: None,
            lan_target_key: None,
            passphrase: Some("lan-e2ee-pass".into()),
            drive_token_json: None,
            clear_passphrase: None,
            clear_drive_token: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(host_status.target_kind, SyncTargetKindV1::Folder);

    let client_status = phase6_commands::configure(
        &client.store,
        SyncConfigureInputV1 {
            target_kind: SyncTargetKindV1::LanPeer,
            folder_path: None,
            drive_client_id: None,
            drive_account_hint: None,
            lan_peer_id: Some(saved.host_id.clone()),
            lan_target_key: Some(info.target_key.clone()),
            passphrase: Some("lan-e2ee-pass".into()),
            drive_token_json: None,
            clear_passphrase: None,
            clear_drive_token: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(client_status.target_kind, SyncTargetKindV1::LanPeer);
    assert_eq!(client_status.lan_peer_id.as_deref(), Some(saved.host_id.as_str()));
    assert_eq!(client_status.lan_target_key.as_deref(), Some(info.target_key.as_str()));

    // 3) Seed story + event + image blob on Host and sync Host -> Client.
    host.store
        .db
        .execute_write(|tx| {
            s::create_person(
                tx,
                s::CreatePersonInput {
                    id: Some("p1".into()),
                    kind: "persona".into(),
                    name: "Alice".into(),
                    card_json: None,
                    meta_json: None,
                },
            )?;
            s::create_story(
                tx,
                s::CreateStoryInput {
                    id: Some("s1".into()),
                    title: "LAN Chronicle".into(),
                    persona_id: Some("p1".into()),
                    clock_driver: "narrative".into(),
                    initial_clock_at_ms: 1000,
                    clock_cap_hours: None,
                    meta_json: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();
    host.append_event("s1", "evt-1", "Opening line").await;
    let blob_raw = b"fake-png-payload-for-lan-sync-dedup-and-recovery";
    let blob_b64 = base64::engine::general_purpose::STANDARD.encode(blob_raw);
    let blob_rec = host.store.sync_context().blob_put("image/png".into(), blob_b64.clone()).await.unwrap();
    let blob_sha = blob_rec["sha256"].as_str().unwrap().to_owned();

    let host_init = host.run_sync("host-init", SyncRunModeV1::Full, true).await;
    assert_eq!(host_init.target_kind, SyncTargetKindV1::Folder);
    assert_eq!(host_init.blobs_uploaded, 1);

    let client_pull = client.run_sync("client-pull-1", SyncRunModeV1::PullOnly, false).await;
    assert_eq!(client_pull.target_kind, SyncTargetKindV1::LanPeer);
    assert_eq!(client_pull.blobs_downloaded, 1);
    assert_eq!(client_pull.events_merged, 1);

    // 4) Divergent seq 2 edits on Host and Client -> conflict auto-fork converges on both devices.
    host.append_event("s1", "evt-host-2", "Host branch").await;
    client.append_event("s1", "evt-client-2", "Client branch").await;
    host.run_sync("host-push-2", SyncRunModeV1::PushOnly, false).await;
    // Client already has the same blob; pushing must deduplicate (0 blobs uploaded).
    let client_push = client.run_sync("client-push-2", SyncRunModeV1::PushOnly, false).await;
    assert_eq!(client_push.blobs_uploaded, 0, "identical blob must be deduplicated");

    let host_fork = host.run_sync("host-pull-fork", SyncRunModeV1::PullOnly, false).await;
    let client_fork = client.run_sync("client-pull-fork", SyncRunModeV1::PullOnly, false).await;
    assert_eq!(host_fork.auto_forks_created, 1);
    assert_eq!(client_fork.auto_forks_created, 1);

    // Each app writes only its own device manifest; the host's and other devices' stay out of reach.
    let mine = client.store.sync_context().current().await.unwrap().device_id;
    let hosts = host.store.sync_context().current().await.unwrap().device_id;
    for other in [hosts.as_str(), "someone-else"] {
        let name = format!("devices/{other}.scsync");
        assert_eq!(status(http.put(object(&name)).bearer_auth(&token).body("{}").send().await.unwrap()), 403);
        assert_eq!(status(http.delete(object(&name)).bearer_auth(&token).send().await.unwrap()), 403);
    }
    let kept = host.manager.mailbox.get().unwrap().target.list_blocking("devices/").unwrap();
    assert!(kept.iter().any(|e| e.name == format!("devices/{hosts}.scsync")));
    assert_ne!(mine, hosts);

    // 5) Blob recovery: delete local blob file on Client, run sync -> restored from Host LAN mailbox.
    let local_blob = client.store.data_dir.join("blobs").join(&blob_sha);
    assert!(local_blob.exists(), "client blob file should exist after initial download");
    fs::remove_file(&local_blob).unwrap();
    assert!(!local_blob.exists());
    let recovered = client.run_sync("client-recover", SyncRunModeV1::Full, false).await;
    assert_eq!(recovered.blobs_restored, 1);
    assert_eq!(recovered.blobs_lost, 0);
    assert_eq!(fs::read(&local_blob).unwrap(), blob_raw);

    host.manager.shutdown().await;
    client.manager.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lan_sync_endpoints_reject_browser_cookies_chat_role_and_revoked_peers() {
    let host = SyncDevice::new().await;
    let port = host.start_host(LinkRoleV1::Manage).await;
    let pairing = host.manager.create_pairing().await.unwrap();
    let qr = QrAppPayload::from_uri(&pairing.qr_uri).unwrap();
    let pin = decode_spki_hex(&qr.spki_sha256).unwrap();
    let http = build_reqwest_client(pinned_client_config(pin).unwrap()).unwrap();
    let origin = format!("https://127.0.0.1:{port}");
    let url = |path: &str| format!("{origin}/link/v1/{path}");

    // 1) Approve a browser peer and obtain its __Host-sc_link cookie + CSRF token.
    let code = pairing.browser_urls[0].rsplit_once('.').unwrap().1.to_owned();
    let pending: Value = http
        .post(url("browser/pair"))
        .header("origin", &origin)
        .header("sec-fetch-site", "same-origin")
        .json(&BrowserPairRequest {
            pairing_id: Some(pairing.pairing_id.clone()),
            code,
            client_name: Some("MobileBrowser".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let req_id = pending["requestId"].as_str().unwrap();
    host.manager.decide_browser(req_id, true).await.unwrap();
    let approved = http
        .post(url("browser/poll"))
        .header("origin", &origin)
        .header("sec-fetch-site", "same-origin")
        .json(&json!({"requestId": req_id, "pollSecret": pending["pollSecret"]}))
        .send()
        .await
        .unwrap();
    let cookie_hdr = approved.headers()["set-cookie"].to_str().unwrap().to_owned();
    let cookie = cookie_hdr.strip_suffix("; Secure; HttpOnly; SameSite=Strict; Path=/").unwrap().to_owned();
    let browser_token = cookie.strip_prefix("__Host-sc_link=").unwrap().to_owned();
    let approved_body: Value = approved.json().await.unwrap();
    let csrf = approved_body["csrfToken"].as_str().unwrap().to_owned();

    // Browser cookie MUST be rejected on every /link/v1/sync/* route.
    for resp in [
        http.get(url("sync/info"))
            .header("cookie", &cookie)
            .header("sec-fetch-site", "same-origin")
            .send()
            .await
            .unwrap(),
        http.get(url("sync/list?prefix=devices/"))
            .header("cookie", &cookie)
            .header("sec-fetch-site", "same-origin")
            .send()
            .await
            .unwrap(),
        http.put(url("sync/object?name=meta/sync_meta.json"))
            .header("cookie", &cookie)
            .header("origin", &origin)
            .header("sec-fetch-site", "same-origin")
            .header("x-sandcastle-link", &csrf)
            .body(b"evil".to_vec())
            .send()
            .await
            .unwrap(),
        http.delete(url("sync/object?name=meta/sync_meta.json"))
            .header("cookie", &cookie)
            .header("origin", &origin)
            .header("sec-fetch-site", "same-origin")
            .header("x-sandcastle-link", &csrf)
            .send()
            .await
            .unwrap(),
    ] {
        assert_eq!(resp.status().as_u16(), 403, "browser cookie must be blocked on /link/v1/sync/*");
    }
    // Browser token replayed as App Bearer MUST fail with 401.
    let bearer_replay = http.get(url("sync/info")).bearer_auth(&browser_token).send().await.unwrap();
    assert_eq!(bearer_replay.status().as_u16(), 401);

    // 2) Chat-only App peer MUST be rejected with 403 on /link/v1/sync/info.
    host.manager.stop().await;
    let port2 = host.start_host(LinkRoleV1::Chat).await;
    let pairing2 = host.manager.create_pairing().await.unwrap();
    let client = SyncDevice::new().await;
    let chat_host = client.manager.pair_with_qr(&pairing2.qr_uri, "ChatOnlyPhone".into()).await.unwrap();
    let (_, chat_token) = client.manager.credentials(&chat_host.host_id).await.unwrap();
    let chat_resp = http
        .get(format!("https://127.0.0.1:{port2}/link/v1/sync/info"))
        .bearer_auth(&chat_token)
        .send()
        .await
        .unwrap();
    assert_eq!(chat_resp.status().as_u16(), 403);
    assert!(matches!(
        client.manager.lan_sync_info(&chat_host.host_id).await,
        Err(Error::Local("LINK_FORBIDDEN"))
    ));

    // 3) Revoked Manage App peer MUST be rejected with 401.
    host.manager.stop().await;
    let port3 = host.start_host(LinkRoleV1::Manage).await;
    let pairing3 = host.manager.create_pairing().await.unwrap();
    let manage_host = client.manager.pair_with_qr(&pairing3.qr_uri, "ManagePhone".into()).await.unwrap();
    let ping = client.manager.ping_saved_host(&manage_host.host_id).await.unwrap();
    assert!(client.manager.lan_sync_info(&manage_host.host_id).await.is_ok());
    host.manager.revoke_peer(&ping.peer_id).await.unwrap();
    let (_, manage_token) = client.manager.credentials(&manage_host.host_id).await.unwrap();
    let revoked_resp = http
        .get(format!("https://127.0.0.1:{port3}/link/v1/sync/info"))
        .bearer_auth(&manage_token)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked_resp.status().as_u16(), 401);

    host.manager.shutdown().await;
    client.manager.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_manifests_are_lower_case_belong_to_one_peer_and_only_by_writing_a_new_one() {
    let host = SyncDevice::new().await;
    let port = host.start_host(LinkRoleV1::Manage).await;
    let mut peers = Vec::new();
    for name in ["PhoneA", "PhoneB"] {
        let device = SyncDevice::new().await;
        let pairing = host.manager.create_pairing().await.unwrap();
        let saved = device.manager.pair_with_qr(&pairing.qr_uri, name.into()).await.unwrap();
        let (_, token) = device.manager.credentials(&saved.host_id).await.unwrap();
        let http = build_reqwest_client(pinned_client_config(decode_spki_hex(&saved.spki_sha256_hex).unwrap()).unwrap()).unwrap();
        peers.push((device, http, token));
    }
    let object = |name: &str| format!("https://127.0.0.1:{port}/link/v1/sync/object?name={name}");
    let put = |i: usize, name: &str| peers[i].1.put(object(name)).bearer_auth(&peers[i].2).body("{}").send();
    let delete = |i: usize, name: &str| peers[i].1.delete(object(name)).bearer_auth(&peers[i].2).send();
    let code = |r: reqwest::Result<reqwest::Response>| r.unwrap().status().as_u16();

    assert_eq!(code(delete(0, "devices/fresh.scsync").await), 403);
    assert_eq!(code(put(0, "devices/Phone-A.scsync").await), 403);
    assert_eq!(code(put(0, "devices/phone-a.scsync").await), 200);
    assert_eq!(code(put(0, "devices/phone-a.scsync").await), 200);
    assert_eq!(code(put(0, "devices/PHONE-A.scsync").await), 403);
    assert_eq!(code(delete(0, "devices/PHONE-A.scsync").await), 403);
    assert_eq!(code(put(1, "devices/phone-a.scsync").await), 403);
    assert_eq!(code(delete(1, "devices/phone-A.scsync").await), 403);
    assert_eq!(code(delete(0, "devices/fresh.scsync").await), 403);

    let shared = host.manager.mailbox.get().unwrap().target.clone();
    shared.put_bytes_blocking("devices/left-behind.scsync", b"{}").unwrap();
    assert_eq!(code(put(1, "devices/left-behind.scsync").await), 403);
    assert_eq!(code(put(1, "devices/LEFT-BEHIND.scsync").await), 403);
    assert_eq!(code(delete(1, "devices/left-behind.scsync").await), 403);
    assert!(shared.has_device_blocking("devices/left-behind.scsync").unwrap());

    assert_eq!(code(delete(0, "devices/phone-a.scsync").await), 204);
    assert!(!shared.has_device_blocking("devices/phone-a.scsync").unwrap());
    let owners = host.manager.control().await.unwrap().host().unwrap().state.sync_devices.clone();
    assert_eq!(owners.keys().collect::<Vec<_>>(), ["phone-a"]);
    let names = shared.list_blocking("devices/").unwrap().into_iter().map(|e| e.name).collect::<Vec<_>>();
    assert_eq!(names, ["devices/left-behind.scsync"]);

    {
        let control = host.manager.control().await.unwrap();
        let mut runtime = control.host().unwrap();
        let ids: Vec<String> = runtime.state.peers.iter().map(|p| p.peer_id.clone()).collect();
        runtime.state.sync_devices.clear();
        runtime.state.sync_devices.insert("twin".into(), ids[0].clone());
        runtime.state.sync_devices.insert("TWIN".into(), ids[1].clone());
    }
    shared.put_bytes_blocking("devices/twin.scsync", b"{}").unwrap();
    for i in 0..2 {
        assert_eq!(code(put(i, "devices/twin.scsync").await), 403);
        assert_eq!(code(delete(i, "devices/twin.scsync").await), 403);
    }
    assert!(shared.has_device_blocking("devices/twin.scsync").unwrap());
    host.manager.shutdown().await;
}
