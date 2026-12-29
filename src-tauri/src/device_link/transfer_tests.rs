use super::*;
use crate::{app_settings::AppSettingsPatchV1, ipc::*};
use provider_core::{self as provider, InMemorySecretStore};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde_json::{json, Value};
use tempfile::TempDir;

struct Device {
    manager: DeviceLinkManager,
    store: StoryStore,
    cache: TempDir,
    _data: TempDir,
}
impl Device {
    fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut store = StoryStore::open_file(data.path()).unwrap();
        store.secrets = Arc::new(InMemorySecretStore::default());
        let engine = TaskManager::open_file_default(data.path().join("tasks.db")).unwrap();
        let manager = DeviceLinkManager::new(data.path(), store.secrets.clone());
        manager.init_transfers(cache.path(), store.clone(), engine).unwrap();
        Self {
            manager,
            store,
            cache,
            _data: data,
        }
    }
    fn service(&self) -> &Arc<Transfers> {
        self.manager.transfer().unwrap()
    }
    fn files(&self) -> usize {
        ["inbox", "outbox"]
            .iter()
            .map(|d| fs::read_dir(self.cache.path().join("device_link").join(d)).unwrap().count())
            .sum()
    }
    async fn seed(&self) {
        self.store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('s','Book',0,0,0);
            INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
            VALUES('p','Primary','openai','https://api.openai.com/v1','demo',100000,100,0,0);",
                )?;
                let item = UserScriptUpsertInputV1 {
                    story_id: "s".into(),
                    script_id: None,
                    name: "Daily".into(),
                    enabled: true,
                    sort_order: 1,
                    data: script_core::StoryScriptData {
                        schema_version: 1,
                        logical_id: story_core::new_id(),
                        language: script_core::ScriptLanguage::Stscript,
                        code: "/echo A".into(),
                        hooks: vec![script_core::ScriptHook::Manual],
                        channels: vec!["*".into()],
                        watch_vars: vec![],
                        permissions: Default::default(),
                    },
                    expected_visibility_epoch: None,
                    expected_restore_generation: None,
                }
                .execute(tx)?;
                UserScriptSetApprovalInputV1 {
                    story_id: "s".into(),
                    script_id: item.id,
                    expected_sha256: item.current_sha256,
                    approve: true,
                    expected_visibility_epoch: None,
                    expected_restore_generation: None,
                }
                .execute(tx)?;
                Ok(())
            })
            .await
            .unwrap();
        self.key("first").await;
    }
    async fn key(&self, value: &'static str) {
        let secrets = self.store.secrets.clone();
        self.store
            .db
            .execute_write(move |tx| {
                provider::set_secret(tx, secrets.as_ref(), "p", Some(value)).unwrap();
                Ok(())
            })
            .await
            .unwrap();
    }
    async fn secret(&self) -> Option<String> {
        let secrets = self.store.secrets.clone();
        self.store
            .db
            .execute_read(move |tx| {
                let (p, key) = provider::profile_metadata(tx, "p").unwrap();
                Ok(p.credential(secrets.as_ref(), key.as_deref()).ok().map(|v| v.expose().into()))
            })
            .await
            .unwrap()
    }
    async fn device(&self) -> String {
        self.store
            .db
            .execute_read(|tx| Ok(tx.query_row("SELECT device_id FROM sync_device_config", [], |r| r.get(0))?))
            .await
            .unwrap()
    }
    async fn stories(&self) -> u32 {
        self.store
            .db
            .execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM story", [], |r| r.get(0))?))
            .await
            .unwrap()
    }
    async fn restored(&self, device_id: &str) {
        assert_eq!(self.device().await, device_id);
        assert_eq!(self.stories().await, 1);
        self.store
            .db
            .execute_read(|tx| {
                let scripts = UserScriptListInputV1 { story_id: "s".into() }.execute(tx)?.scripts;
                assert_eq!(scripts.len(), 1);
                assert!(!scripts[0].approved);
                Ok(())
            })
            .await
            .unwrap();
        assert!(self.secret().await.is_none());
    }
    async fn wait(&self, stage: LinkTransferStageV1) -> LinkTransferV1 {
        tokio::time::timeout(Duration::from_secs(45), async {
            loop {
                for entry in self.service().status() {
                    assert!(
                        stage == LinkTransferStageV1::Failed || entry.error.is_none(),
                        "transfer failed {:?}",
                        entry.error
                    );
                    if entry.stage == stage {
                        return entry;
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await
            }
        })
        .await
        .unwrap()
    }
}

struct Pair {
    pc: Device,
    phone: Device,
    client: Client,
    token: String,
    host_id: String,
    peer_id: String,
    base: String,
}
impl Pair {
    async fn new() -> Self {
        let pc = Device::new();
        let phone = Device::new();
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let view_port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        pc.manager
            .start(
                LinkStartHostV1 {
                    host_name: "Desktop".into(),
                    bind_addrs: vec!["127.0.0.1".into()],
                    fixed_port: port,
                    fixed_view_port: view_port,
                    default_role: LinkRoleV1::TransferOnly,
                },
                None,
            )
            .await
            .unwrap();
        let qr = pc.manager.create_pairing().await.unwrap();
        let host_id = phone.manager.pair_with_qr(&qr.qr_uri, "Phone".into()).await.unwrap().host_id;
        let (host, token) = phone.manager.credentials(&host_id).await.unwrap();
        let client = client::pinned(identity::decode_spki_hex(&host.spki_sha256_hex).unwrap()).unwrap();
        let peer_id = phone.manager.ping_saved_host(&host_id).await.unwrap().peer_id;
        Self {
            pc,
            phone,
            client,
            host_id,
            token,
            peer_id,
            base: format!("https://127.0.0.1:{port}/link/v1/transfer"),
        }
    }
    fn req(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}/{path}", self.base)).bearer_auth(&self.token)
    }
    async fn download(&self) -> TransferSessionResponse {
        checked(self.req(Method::POST, "session"), 200).await.json().await.unwrap()
    }
    fn options(&self, mode: Mode) -> LinkDownloadV1 {
        LinkDownloadV1 {
            host_id: self.host_id.clone(),
            mode,
            confirm_replace: mode == Mode::Replace,
            transfer_settings: false,
            transfer_secrets: false,
        }
    }
    async fn upload(&self, bytes: &[u8], pass: &str) -> String {
        let body = UploadSessionRequest {
            byte_len: bytes.len() as u64,
            archive_sha256: sync_core::sha(bytes),
            passphrase: pass.into(),
        };
        let r: UploadSessionResponse = checked(self.req(Method::POST, "upload-session").json(&body), 200).await.json().await.unwrap();
        r.session_id
    }
    fn put(&self, id: &str, data: &[u8], start: usize, end: usize) -> RequestBuilder {
        self.req(Method::PUT, &format!("archive?sessionId={id}"))
            .header("content-range", format!("bytes {start}-{}/{}", end - 1, data.len()))
            .body(data[start..end].to_vec())
    }
    async fn grant(&self, id: &str) -> String {
        let body = json!({"sessionId":id,"profileIds":["p"]});
        let r: SecretsGrantSummary = checked(self.req(Method::POST, "secrets/request").json(&body), 200).await.json().await.unwrap();
        checked(self.claim(&r.grant_id), 409).await;
        self.pc.service().decide_keys(&r.grant_id, false, true).await.unwrap();
        r.grant_id
    }
    fn claim(&self, id: &str) -> RequestBuilder {
        self.req(Method::POST, "secrets/claim").json(&json!({"grantId":id}))
    }
}

async fn checked(req: RequestBuilder, code: u16) -> Response {
    let r = req.send().await.unwrap();
    assert_eq!(r.status().as_u16(), code, "{}", r.url());
    r
}

#[tokio::test]
async fn download_range_resume_and_mismatched_validator_resets_before_merge_or_replace() {
    for mode in [Mode::Merge, Mode::Replace] {
        let f = Pair::new().await;
        f.pc.seed().await;
        let original = f.phone.device().await;
        let out = f.download().await;
        let id = out.session_id;
        let path = format!("archive?sessionId={id}");
        let etag = format!("\"{}\"", out.manifest.archive_sha256);
        let response = checked(f.req(Method::GET, &path).header("range", "bytes=10-").header("if-range", &etag), 206).await;
        assert_eq!(response.headers()["accept-ranges"], "bytes");
        assert_eq!(response.headers()["etag"], etag);
        assert_eq!(
            response.headers()["content-range"],
            format!("bytes 10-{}/{}", out.manifest.byte_len - 1, out.manifest.byte_len)
        );
        drop(response);
        let bytes = checked(f.req(Method::GET, &path).header("range", "bytes=10-").header("if-range", "\"stale\""), 200)
            .await
            .bytes()
            .await
            .unwrap();
        let t = f.phone.service();
        let s = t.create(false, &f.host_id, "Desktop", Direction::DownloadToClient).unwrap();
        s.receive(t, out.manifest, out.passphrase, Some(id.clone())).unwrap();
        let prefix = if mode == Mode::Merge { bytes.slice(..100) } else { vec![42; 100].into() };
        s.append(0, prefix, false).await.unwrap();
        assert_eq!(s.offset().committed_offset, 100);
        if mode == Mode::Replace {
            let (remote, _) = f.phone.manager.remote(&f.host_id).await.unwrap();
            t.receive_range(&s, &remote, &id, "\"stale\"").await.unwrap();
        }
        let new_id = f.phone.manager.start_transfer(&f.host_id, Some(f.options(mode))).await.unwrap();
        assert_eq!(new_id, s.id.to_string());
        f.phone.wait(LinkTransferStageV1::Committed).await;
        f.pc.wait(LinkTransferStageV1::Committed).await;
        f.phone.restored(&original).await;
        assert_eq!(f.phone.files() + f.pc.files(), 0);
    }
}

#[tokio::test]
async fn upload_resumes_from_server_offset_and_waits_for_local_approval() {
    let f = Pair::new().await;
    f.phone.seed().await;
    let original = f.pc.device().await;
    let t = f.phone.service();
    let s = t.create(false, &f.host_id, "Desktop", Direction::UploadToHost).unwrap();
    let out = t.export(&s).await.unwrap();
    let bytes = fs::read(s.dir.path(s.id)).unwrap();
    for reject in [true, false] {
        let id = f.upload(&bytes, &out.passphrase).await;
        checked(f.put(&id, &bytes, 0, 100).header("connection", "close"), 200).await;
        checked(f.put(&id, &bytes, 0, 100), 409).await;
        let offset: OffsetResponse = checked(f.req(Method::GET, &format!("archive/offset?sessionId={id}")), 200)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(offset.committed_offset, 100);
        checked(f.put(&id, &bytes, 100, bytes.len()), 200).await;
        let status = f.pc.wait(LinkTransferStageV1::AwaitingHostApproval).await;
        assert_eq!(status.session_id, id);
        assert_eq!(status.stories, 1);
        assert_eq!(f.pc.stories().await, 0);
        let host = f.pc.service();
        assert!(host.decide_restore(&id, Some(Mode::Replace), false).is_err());
        if reject {
            host.decide_restore(&id, None, false).unwrap();
            assert_eq!(f.pc.files(), 0)
        } else {
            host.decide_restore(&id, Some(Mode::Replace), true).unwrap();
            assert!(host.decide_restore(&id, Some(Mode::Merge), false).is_err());
            f.pc.wait(LinkTransferStageV1::Committed).await;
            f.pc.restored(&original).await;
            assert_eq!(f.pc.files(), 0)
        }
    }
}

#[tokio::test]
async fn unencrypted_or_non_v2_archive_never_reaches_approval() {
    let f = Pair::new().await;
    let path = f.phone.cache.path().join("plain.scbk");
    phase6_commands::export(
        &f.phone.store,
        BackupExportInputV1 {
            dest_path: path.to_string_lossy().into(),
            passphrase: None,
        },
    )
    .await
    .unwrap();
    let mut bytes = fs::read(path).unwrap();
    for version in [2, 1] {
        bytes[4] = version;
        let id = f.upload(&bytes, "not-a-real-passphrase").await;
        checked(f.put(&id, &bytes, 0, bytes.len()), 400).await;
        assert!(f.pc.service().decide_restore(&id, Some(Mode::Merge), false).is_err());
        assert_eq!(f.pc.files(), 0);
    }
}

#[tokio::test]
async fn all_transfer_routes_reject_browser_credentials_and_unknown_fields() {
    let f = Pair::new().await;
    for (method, path) in [
        (Method::POST, "session"),
        (Method::DELETE, "session"),
        (Method::POST, "complete"),
        (Method::POST, "upload-session"),
        (Method::GET, "archive"),
        (Method::PUT, "archive"),
        (Method::GET, "archive/offset"),
        (Method::POST, "secrets/request"),
        (Method::POST, "secrets/claim"),
        (Method::POST, "secrets/upload"),
        (Method::GET, "settings"),
    ] {
        checked(f.req(method.clone(), path).header("cookie", "__Host-sc_link=browser"), 403).await;
        checked(
            f.client
                .request(method, format!("{}/{path}", f.base))
                .header("cookie", "__Host-sc_link=browser"),
            403,
        )
        .await;
    }
    for field in ["confirmReplace", "sourcePath", "destPath"] {
        let body = json!({"byteLen":100,"archiveSha256":"0".repeat(64),"passphrase":"pass",field:true});
        checked(f.req(Method::POST, "upload-session").json(&body), 422).await;
    }
}

#[tokio::test]
async fn download_opt_in_settings_and_grants_recheck_expiry_target_rotation_and_revoke() {
    let f = Pair::new().await;
    f.pc.seed().await;
    f.pc.store
        .settings
        .update(AppSettingsPatchV1 {
            window_frame: Some(true),
            story_cards: Some(false),
            default_profile_id: Some("p".into()),
            default_model: Some("test-model".into()),
            chapter_recent: Some(9),
            ..Default::default()
        })
        .unwrap();
    f.phone
        .store
        .settings
        .update(AppSettingsPatchV1 {
            window_frame: Some(false),
            story_cards: Some(true),
            ..Default::default()
        })
        .unwrap();
    let wire: Value = checked(f.req(Method::GET, "settings"), 200).await.json().await.unwrap();
    assert!(wire.get("windowFrame").is_none() && wire.get("notifySettings").is_none() && wire.get("proactivePollIntervalSecs").is_none());
    let mut input = f.options(Mode::Replace);
    input.transfer_settings = true;
    let local = f.phone.manager.start_transfer(&f.host_id, Some(input)).await.unwrap();
    let host = f.pc.wait(LinkTransferStageV1::Committed).await.session_id;
    let t = f.phone.service();
    while t.session(&local).unwrap().state().running {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let settings = f.phone.store.settings.get();
    assert!(!settings.window_frame && !settings.story_cards);
    assert_eq!(settings.chapter_recent, 9);
    assert_eq!(settings.default_model.as_deref(), Some("test-model"));
    assert!(f.phone.secret().await.is_none());
    assert!(f.pc.service().status()[0].pending_secrets.is_none());
    let request = f.phone.manager.transfer_keys(&local, vec!["p".into()], false);
    let approve = async {
        loop {
            if let Some(v) = f.pc.service().status().remove(0).pending_secrets {
                assert_eq!(v.profiles[0].name, "Primary");
                assert_eq!(v.profiles[0].bound_target, "openai:https://api.openai.com/v1");
                f.pc.service().decide_keys(&v.grant_id, false, true).await.unwrap();
                return v.grant_id;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let (applied, id) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(request, approve) })
        .await
        .unwrap();
    applied.unwrap();
    assert_eq!(f.phone.secret().await.as_deref(), Some("first"));
    checked(f.claim(&id), 404).await;
    let grant = f.grant(&host).await;
    let s = f.pc.service().session(&host).unwrap();
    {
        let mut p = s.state();
        let v = p.pending.as_mut().unwrap();
        assert!((55_000..=60_000).contains(&(v.expires - now())));
        v.expires = now() - 1;
    }
    checked(f.claim(&grant), 403).await;
    let grant = f.grant(&host).await;
    f.pc.key("rotated").await;
    checked(f.claim(&grant), 403).await;
    let grant = f.grant(&host).await;
    f.pc.store
        .db
        .execute_write(|tx| {
            tx.execute(
                "UPDATE provider_profiles SET base_url='https://other.test/v1',secret_bound_target='openai:https://other.test/v1'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    checked(f.claim(&grant), 403).await;
    let grant = f.grant(&host).await;
    f.pc.manager.revoke_peer(&f.peer_id).await.unwrap();
    assert!(s.state().pending.is_none());
    checked(f.claim(&grant), 401).await;
}

#[tokio::test]
async fn upload_client_waits_for_host_then_separately_approves_secrets() {
    let f = Pair::new().await;
    f.phone.seed().await;
    // Force several PUTs and a streamed multi-frame GET on the return trip.
    let blob = sync_core::blobs::Blob::stage(&f.phone.store.data_dir, "application/octet-stream", &vec![17; 2 * CHUNK + 17]).unwrap();
    let hash = blob.sha256.clone();
    f.phone.store.db.execute_write(move |tx| blob.register(tx)).await.unwrap();
    let id = f.phone.manager.start_transfer(&f.host_id, None).await.unwrap();
    let host = f.pc.wait(LinkTransferStageV1::AwaitingHostApproval).await;
    assert_eq!(f.pc.stories().await, 0);
    let t = f.pc.service();
    t.decide_restore(&host.session_id, Some(Mode::Merge), false).unwrap();
    f.phone.wait(LinkTransferStageV1::Committed).await;
    assert_eq!(f.pc.files() + f.phone.files(), 0);
    for approve in [false, true] {
        f.phone.manager.transfer_keys(&id, vec!["p".into()], true).await.unwrap();
        let status = t.status().remove(0);
        let pending = status.pending_secrets.unwrap();
        assert_eq!(status.peer_name, "Phone");
        assert_eq!(pending.stage, LinkSecretStageV1::AwaitingHostSecretsApproval);
        assert!(f.pc.secret().await.is_none());
        t.decide_keys(&pending.grant_id, true, approve).await.unwrap();
        assert!(t.decide_keys(&pending.grant_id, true, true).await.is_err());
    }
    assert_eq!(f.pc.secret().await.as_deref(), Some("first"));
    assert_eq!(sync_core::blobs::read(&f.pc.store.data_dir, &hash).unwrap().len(), 2 * CHUNK + 17);
    let local = f.phone.manager.start_transfer(&f.host_id, Some(f.options(Mode::Replace))).await.unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        let s = f.phone.service().session(&local).unwrap();
        while s.state().running {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(s.state().stage, Stage::Committed);
    })
    .await
    .unwrap();
    assert_eq!(sync_core::blobs::read(&f.phone.store.data_dir, &hash).unwrap().len(), 2 * CHUNK + 17);
}

#[tokio::test]
async fn confined_cache_cleanup_and_cancel() {
    let f = Pair::new().await;
    assert!(TransferDirectory::prepare(&f.pc.store.data_dir, &f.pc.store.data_dir, true).is_err());
    let t = f.pc.service();
    let folder = f.pc.cache.path().join("device_link/inbox");
    for suffix in ["scbk", "part", "tmp"] {
        fs::write(folder.join(format!("old.{suffix}")), b"invalid").unwrap();
    }
    t.inbox.cleanup_stale_transfer_files().unwrap();
    assert_eq!(f.pc.files(), 0);
    for action in 0..3 {
        let id = f.upload(&[7; 200], "pass").await;
        checked(f.put(&id, &[7; 200], 0, 100), 200).await;
        assert_eq!(f.pc.files(), 1);
        match action {
            0 => f.pc.manager.cancel_transfer(&id).await.unwrap(),
            1 => t.expire(now() + TTL + 1),
            _ => f.pc.manager.revoke_peer(&f.peer_id).await.unwrap(),
        }
        assert_eq!(f.pc.files(), 0);
    }
}

#[tokio::test]
async fn digest_checked_at_publish_and_again_on_local_approval() {
    let f = Pair::new().await;
    f.phone.seed().await;
    let t = f.phone.service();
    let s = t.create(false, &f.host_id, "Desktop", Direction::UploadToHost).unwrap();
    let out = t.export(&s).await.unwrap();
    let bytes = fs::read(s.dir.path(s.id)).unwrap();
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    let id = f.upload(&bytes, &out.passphrase).await;
    checked(f.put(&id, &changed, 0, changed.len()), 400).await;
    assert_eq!(f.pc.files(), 0);

    let id = f.upload(&bytes, &out.passphrase).await;
    checked(f.put(&id, &bytes, 0, bytes.len()), 200).await;
    let host = f.pc.service();
    let target = host.session(&id).unwrap();
    fs::write(target.dir.path(target.id), changed).unwrap();
    host.decide_restore(&id, Some(Mode::Replace), true).unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while target.state().stage != Stage::Failed {
            tokio::time::sleep(Duration::from_millis(10)).await
        }
    })
    .await
    .unwrap();
    assert_eq!(f.pc.stories().await, 0);
    assert_eq!(f.pc.files(), 0);
}

#[tokio::test]
async fn secret_rotation_rolls_back_whole_batch_and_never_creates_profiles() {
    let device = Device::new();
    device.seed().await;
    let t = device.service();
    let s = t.create(false, "saved", "Desktop", Direction::DownloadToClient).unwrap();
    s.state().stage = Stage::Committed;
    let entry = |id: &str| SecretEntry {
        profile_id: id.into(),
        bound_target: "openai:https://api.openai.com/v1".into(),
        secret: "replacement".into(),
    };
    assert!(t.apply(&s, vec![entry("p"), entry("other")], None, None).await.is_err());
    assert_eq!(device.secret().await.as_deref(), Some("first"));
    device
        .store
        .db
        .execute_write(|tx| {
            assert!(!tx.prepare("SELECT 1 FROM provider_profiles WHERE id='other'")?.exists([])?);
            tx.execute_batch(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
            VALUES('other','Other','openai','https://api.openai.com/v1','demo',100000,100,0,0);
            CREATE TEMP TRIGGER fail_second BEFORE UPDATE OF secret_ref ON provider_profiles WHEN NEW.id='other'
            BEGIN SELECT RAISE(ABORT,'test failure'); END;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(t.apply(&s, vec![entry("p"), entry("other")], None, None).await.is_err());
    assert_eq!(device.secret().await.as_deref(), Some("first"));
}

#[tokio::test]
async fn keys_entered_while_host_approval_waits_are_never_replaced() {
    let device = Device::new();
    device.seed().await;
    let t = device.service();
    let s = t.create(false, "saved", "Desktop", Direction::DownloadToClient).unwrap();
    s.state().stage = Stage::Committed;
    let entry = || SecretEntry {
        profile_id: "p".into(),
        bound_target: "openai:https://api.openai.com/v1".into(),
        secret: "from-host".into(),
    };
    let asked = t.ask(vec!["p".into(), "missing".into()]).await.unwrap();
    assert_eq!(asked.ids(), ["p"]);
    device.key("entered-here").await;
    t.apply(&s, vec![entry()], None, Some(asked)).await.unwrap();
    assert_eq!(device.secret().await.as_deref(), Some("entered-here"));

    device
        .store
        .db
        .execute_write(|tx| Ok(tx.execute("UPDATE provider_profiles SET secret_ref=NULL,secret_bound_target=NULL", [])?))
        .await
        .unwrap();
    let asked = t.ask(vec!["p".into()]).await.unwrap();
    device.key("typed-meanwhile").await;
    t.apply(&s, vec![entry()], None, Some(asked)).await.unwrap();
    assert_eq!(device.secret().await.as_deref(), Some("typed-meanwhile"));

    let asked = t.ask(vec!["p".into()]).await.unwrap();
    device
        .store
        .db
        .execute_write(|tx| Ok(tx.execute("UPDATE story_meta SET restore_generation=restore_generation+1", [])?))
        .await
        .unwrap();
    let err = t.apply(&s, vec![entry()], None, Some(asked)).await.unwrap_err();
    assert_eq!(crate::ipc::IpcErrorV1::from(err).code, "RESTORE_GENERATION_MISMATCH");
    assert_eq!(device.secret().await.as_deref(), Some("typed-meanwhile"));

    let asked = t.ask(vec!["p".into()]).await.unwrap();
    t.apply(&s, vec![entry()], None, Some(asked)).await.unwrap();
    assert_eq!(device.secret().await.as_deref(), Some("from-host"));
}

#[tokio::test]
async fn automatic_keys_only_reach_profiles_the_restore_brought_as_they_stood_then() {
    let f = Pair::new().await;
    f.pc.seed().await;
    f.phone
        .store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
                 VALUES('local','Mine','openai','https://api.openai.com/v1','demo',100000,100,0,0);",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let mut input = f.options(Mode::Merge);
    input.transfer_secrets = true;
    let local = f.phone.manager.start_transfer(&f.host_id, Some(input)).await.unwrap();
    let t = f.phone.service();
    let pending = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(v) = f.pc.service().status().into_iter().find_map(|s| s.pending_secrets) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let asked: Vec<_> = pending.profiles.iter().map(|p| p.profile_id.as_str()).collect();
    assert_eq!(asked, ["p"]);
    assert_eq!(t.session(&local).unwrap().state().keyless.as_ref().unwrap().ids(), ["p"]);
    assert!(t.status().iter().any(|s| s.session_id == local && s.restored));
    f.phone.key("typed-after-restore").await;
    f.pc.service().decide_keys(&pending.grant_id, false, true).await.unwrap();
    while t.session(&local).unwrap().state().running {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    assert_eq!(t.session(&local).unwrap().state().stage, Stage::Committed);
    assert_eq!(f.phone.secret().await.as_deref(), Some("typed-after-restore"));
    let untouched = f
        .phone
        .store
        .db
        .execute_read(|tx| Ok(tx.query_row("SELECT secret_ref IS NULL FROM provider_profiles WHERE id='local'", [], |r| r.get::<_, bool>(0))?))
        .await
        .unwrap();
    assert!(untouched);
}

#[tokio::test]
async fn a_lost_connection_after_restore_resumes_only_what_follows() {
    let f = Pair::new().await;
    f.pc.seed().await;
    let input = || LinkDownloadV1 {
        transfer_settings: true,
        ..f.options(Mode::Merge)
    };
    let local = f.phone.manager.start_transfer(&f.host_id, Some(input())).await.unwrap();
    let t = f.phone.service();
    while t.session(&local).unwrap().state().running {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    assert_eq!(f.phone.stories().await, 1);
    let s = t.session(&local).unwrap();
    {
        let mut p = s.state();
        assert!(p.restored);
        p.stage = Stage::Finalizing;
        p.error = Some("LINK_INTERRUPTED".into());
    }
    assert_eq!(f.phone.manager.start_transfer(&f.host_id, Some(input())).await.unwrap(), local);
    while s.state().running {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let (stage, error) = {
        let p = s.state();
        (p.stage, p.error.clone())
    };
    assert_eq!((stage, error), (Stage::Committed, None));
    assert_eq!(f.phone.stories().await, 1);
}

#[tokio::test]
async fn asking_for_keys_again_after_a_lost_connection_finds_the_same_grant() {
    let f = Pair::new().await;
    f.pc.seed().await;
    let mut input = f.options(Mode::Merge);
    input.transfer_secrets = true;
    let local = f.phone.manager.start_transfer(&f.host_id, Some(input)).await.unwrap();
    let t = f.phone.service();
    let pending = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(v) = f.pc.service().status().into_iter().find_map(|s| s.pending_secrets) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let session = t.session(&local).unwrap().state().remote_id.clone().unwrap();
    let ask = |ids: serde_json::Value| f.req(Method::POST, "secrets/request").json(&json!({"sessionId":session,"profileIds":ids}));
    let again: SecretsGrantSummary = checked(ask(json!(["p"])), 200).await.json().await.unwrap();
    assert_eq!(again.grant_id, pending.grant_id);
    checked(ask(json!(["p", "other"])), 409).await;
    f.pc.service().decide_keys(&pending.grant_id, false, true).await.unwrap();
    while t.session(&local).unwrap().state().running {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    assert_eq!(t.session(&local).unwrap().state().stage, Stage::Committed);
    assert!(f.phone.secret().await.is_some());
}
