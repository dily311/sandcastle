use super::*;
use std::sync::Mutex;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[derive(Default)]
struct Remote {
    files: HashMap<String, Vec<u8>>,
    session: String,
    refreshes: usize,
    expected_secret: Option<String>,
    redirects: usize,
    location: Option<String>,
    fail_blob: bool,
    duplicate_on: Option<usize>,
    lists: usize,
    publications: usize,
    deletes: usize,
}
fn info(name: &str, bytes: &[u8]) -> Value {
    json!({"name":name,"id":sha(name.as_bytes()),"size":bytes.len().to_string(),"headRevisionId":"r","sha256Checksum":sha(bytes)})
}
impl Remote {
    fn reply(
        &mut self,
        url: reqwest::Url,
        method: &str,
        headers: &str,
        body: Vec<u8>,
    ) -> (u16, String, Vec<u8>) {
        let ok = |v: Value| (200, String::new(), serde_json::to_vec(&v).unwrap());
        let args: HashMap<_, _> = url.query_pairs().collect();
        let path = url.path();
        if method == "DELETE" {
            self.deletes += 1;
            return ok(json!({}));
        }
        if path == "/token" {
            assert_eq!(method, "POST");
            let expected = match self.expected_secret.as_deref() {
                None => "grant_type=refresh_token&client_id=client&refresh_token=keep".to_owned(),
                Some(sec) => format!(
                    "grant_type=refresh_token&client_id=client&refresh_token=keep&client_secret={sec}"
                ),
            };
            assert_eq!(
                body,
                expected.as_bytes(),
                "unexpected refresh body: {}",
                String::from_utf8_lossy(&body)
            );
            self.refreshes += 1;
            return ok(json!({"access_token":"fresh"}));
        }
        if headers.contains("authorization: Bearer expired") {
            return (401, String::new(), vec![]);
        }
        assert!(headers.contains("authorization: Bearer fresh"));
        if path == "/trap" {
            self.redirects += 1;
            return ok(json!({}));
        }
        if path == "/drive/v3/files" {
            assert_eq!(args["spaces"], "appDataFolder");
            if self.location.as_deref() == Some("redirect") {
                return (302, "/trap".into(), vec![]);
            }
            let prefix = args["q"].split('\'').nth(1).unwrap();
            let mut files: Vec<_> = self
                .files
                .iter()
                .filter(|(name, _)| name.starts_with(prefix))
                .map(|(n, b)| info(n, b))
                .collect();
            if prefix == META {
                self.lists += 1;
                if self.duplicate_on == Some(self.lists) {
                    let mut copy = files[0].clone();
                    copy["id"] = json!("second");
                    files[0]["sha256Checksum"] = Value::Null;
                    files.push(copy)
                }
            }
            return ok(json!({"files":files}));
        }
        if method == "GET" {
            assert_eq!(args["alt"], "media");
            let (_, bytes) = self
                .files
                .iter()
                .find(|(n, _)| path.ends_with(&sha(n.as_bytes())))
                .unwrap();
            return (200, String::new(), bytes.clone());
        }
        if method == "PUT" {
            assert_eq!(path, "/upload/drive/v3/files/session");
            let name = &self.session;
            if name != META {
                assert!(body.starts_with(b"SCE2"));
                if self.fail_blob && name.starts_with("blobs/") {
                    return (503, String::new(), vec![]);
                }
                self.publications += 1;
            }
            let reply = ok(info(name, &body));
            self.files.insert(name.clone(), body);
            return reply;
        }
        assert_eq!(args["uploadType"], "resumable");
        self.session = if method == "POST" {
            let metadata: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(metadata["parents"], json!(["appDataFolder"]));
            metadata["name"].as_str().unwrap().to_owned()
        } else {
            assert_eq!(method, "PATCH");
            self.files
                .keys()
                .find(|n| path.ends_with(&sha(n.as_bytes())))
                .unwrap()
                .clone()
        };
        (
            200,
            self.location
                .clone()
                .unwrap_or_else(|| url.join("/upload/drive/v3/files/session").unwrap().into()),
            vec![],
        )
    }
}
async fn server() -> (String, Arc<Mutex<Remote>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(Remote::default()));
    let shared = state.clone();
    let base = host.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut socket = BufReader::new(stream);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert!(socket.read_line(&mut request).await.unwrap() > 0);
            }
            let mut words = request.split_whitespace();
            let method = words.next().unwrap();
            let url = reqwest::Url::parse(&format!("{base}{}", words.next().unwrap())).unwrap();
            let len = request
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map_or(0, |s| s.parse().unwrap());
            let mut body = vec![0; len];
            socket.read_exact(&mut body).await.unwrap();
            let (status, loc, response) = shared.lock().unwrap().reply(url, method, &request, body);
            let header=format!("HTTP/1.1 {status} mock\r\nConnection: close\r\nLocation: {loc}\r\nContent-Length: {}\r\n\r\n",response.len());
            socket.write_all(header.as_bytes()).await.unwrap();
            socket.write_all(&response).await.unwrap();
        }
    });
    (host, state)
}
async fn drive(ctx: &Context, host: &str, access: &str) -> GoogleDriveTarget {
    ctx.configure(Input {
        target_kind: "google_drive".into(),
        passphrase: Some("drive pass".into()),
        drive_client_id: Some("client".into()),
        drive_token_json: Some(json!({"access_token":access,"refresh_token":"keep"}).to_string()),
        ..Default::default()
    })
    .await
    .unwrap();
    GoogleDriveTarget::loopback(ctx, &ctx.current().await.unwrap(), host).unwrap()
}
#[tokio::test]
async fn refresh_is_serialized_and_resumable_locations_and_redirects_are_checked() {
    let (_dir, a) = device();
    let (host, state) = server().await;
    let t = drive(&a, &host, "expired").await;
    let (old, _) = a.token().await.unwrap();
    let (one, two) = tokio::join!(t.list(META), t.list(META));
    one.unwrap();
    two.unwrap();
    assert_eq!(state.lock().unwrap().refreshes, 1);
    let (live, raw) = a.token().await.unwrap();
    assert_ne!(old, live);
    for id in [&live, &old] {
        assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 4)
    }
    assert!(a.secrets.get(&old).unwrap().is_none());
    assert_eq!(
        serde_json::from_str::<Value>(&raw).unwrap()["refresh_token"],
        "keep"
    );
    assert_eq!(
        a.refresh_token(old, "stale").await.unwrap_err().code(),
        "SYNC_CONFIG_CHANGED"
    );
    assert_eq!(a.token().await.unwrap().0, live);
    state.lock().unwrap().location = Some("redirect".into());
    assert_eq!(t.list(META).await.unwrap_err().code(), "SYNC_REMOTE_ERROR");
    assert_eq!(state.lock().unwrap().redirects, 0);
    for bad in [
        format!("{host}/trap"),
        host.replace("http://", "http://user@") + "/upload/drive/v3/files",
        "http://127.0.0.1:1/upload/drive/v3/files".into(),
        format!("{host}/upload/drive/v3/filesBad"),
    ] {
        state.lock().unwrap().location = Some(bad);
        assert_eq!(
            t.put_bytes("devices/a.scsync", b"invalid")
                .await
                .unwrap_err()
                .code(),
            "SYNC_REMOTE_ERROR"
        );
    }
    assert_eq!(state.lock().unwrap().publications, 0);
}

#[tokio::test]
async fn drive_two_devices_repair_versions_and_stop_on_ambiguous_meta() {
    let (_da, a) = device();
    let (_db, b) = device();
    let (host, state) = server().await;
    let ta = drive(&a, &host, "fresh").await;
    let tb = drive(&b, &host, "fresh").await;
    init(&a.db).await;
    let hash = a
        .blob_put("text/plain".into(), STANDARD.encode("private"))
        .await
        .unwrap()["sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        sync(&b, &tb, "full", false).await.unwrap_err().code(),
        "SYNC_REMOTE_NOT_INITIALIZED"
    );
    // First list, create-if-absent check, then immediate post-create list.
    state.lock().unwrap().duplicate_on = Some(4);
    assert_eq!(
        sync(&a, &ta, "full", true).await.unwrap_err().code(),
        "SYNC_INIT_CONFLICT"
    );
    assert_eq!(count(&a, "SELECT count(*) FROM sync_target_state").await, 0);
    for offset in [1, 2] {
        let next = state.lock().unwrap().lists + offset;
        state.lock().unwrap().duplicate_on = Some(next);
        assert_eq!(
            sync(&a, &ta, "full", true).await.unwrap_err().code(),
            "SYNC_INIT_CONFLICT"
        );
        assert_eq!(state.lock().unwrap().publications, 0);
    }
    state.lock().unwrap().fail_blob = true;
    assert_eq!(
        sync(&a, &ta, "full", true).await.unwrap_err().code(),
        "SYNC_REMOTE_ERROR"
    );
    assert_eq!(state.lock().unwrap().publications, 0);
    state.lock().unwrap().fail_blob = false;
    sync(&a, &ta, "full", false).await.unwrap();
    let own = format!("devices/{}.scsync", a.current().await.unwrap().device_id);
    {
        let mut r = state.lock().unwrap();
        assert_eq!(r.publications, 2);
        for key in [format!("blobs/{hash}"), own.clone()] {
            r.files.get_mut(&key).unwrap()[35] ^= 1;
        }
        r.duplicate_on = Some(r.lists + 2);
    }
    assert_eq!(
        sync(&a, &ta, "full", false).await.unwrap_err().code(),
        "SYNC_INIT_CONFLICT"
    );
    assert_eq!(state.lock().unwrap().publications, 2);
    let repaired = sync(&a, &ta, "full", false).await.unwrap();
    assert_eq!(repaired["blobsUploaded"], 1);
    assert!(repaired["pushedBundleSha256"].is_string());
    assert_eq!(
        sync(&b, &tb, "pull_only", false).await.unwrap()["eventsMerged"],
        1
    );
    assert_eq!(
        b.blob_get(hash).await.unwrap()["dataB64"],
        STANDARD.encode("private")
    );
    b.db.execute_write(|tx| crate::tests::append(tx, "s", "second"))
        .await
        .unwrap();
    sync(&b, &tb, "full", false).await.unwrap();
    sync(&a, &ta, "full", false).await.unwrap();
    assert_eq!(
        count(&a, "SELECT count(*) FROM event WHERE uid='second'").await,
        1
    );
    let before = state.lock().unwrap().publications;
    let next = state.lock().unwrap().lists + 2;
    state.lock().unwrap().duplicate_on = Some(next);
    assert_eq!(
        sync(&a, &ta, "full", false).await.unwrap_err().code(),
        "SYNC_INIT_CONFLICT"
    );
    assert_eq!(state.lock().unwrap().publications, before);
    assert_eq!(state.lock().unwrap().deletes, 0);
}

#[tokio::test]
async fn desktop_client_secret_is_sent_and_preserved_across_refresh() {
    let (_dir, a) = device();
    let (host, state) = server().await;
    state.lock().unwrap().expected_secret = Some("desktop-sec".into());
    a.configure(Input {
        target_kind: "google_drive".into(),
        passphrase: Some("drive pass".into()),
        drive_client_id: Some("client".into()),
        drive_token_json: Some(
            json!({
                "access_token": "expired",
                "refresh_token": "keep",
                "client_secret": "desktop-sec"
            })
            .to_string(),
        ),
        ..Default::default()
    })
    .await
    .unwrap();
    let t = GoogleDriveTarget::loopback(&a, &a.current().await.unwrap(), &host).unwrap();
    t.list(META).await.unwrap();
    assert_eq!(state.lock().unwrap().refreshes, 1);
    let (_, raw) = a.token().await.unwrap();
    let saved: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(saved["access_token"], "fresh");
    assert_eq!(saved["refresh_token"], "keep");
    assert_eq!(saved["client_secret"], "desktop-sec");
}

struct TrackingDrive {
    inner: GoogleDriveTarget,
    created_by_name: Arc<Mutex<HashMap<String, String>>>,
}

impl TrackingDrive {
    fn new(
        inner: GoogleDriveTarget,
        created_by_name: Arc<Mutex<HashMap<String, String>>>,
    ) -> Self {
        Self {
            inner,
            created_by_name,
        }
    }
    fn parse_id(tag: &str) -> Result<String> {
        tag.split(':')
            .next()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or(REMOTE)
    }
    fn record_created(&self, name: &str, tag: &str) -> Result<()> {
        let id = Self::parse_id(tag)?;
        self.created_by_name
            .lock()
            .unwrap()
            .insert(name.to_owned(), id);
        Ok(())
    }
}

#[async_trait::async_trait]
impl SyncTarget for TrackingDrive {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn target_key(&self) -> String {
        self.inner.target_key()
    }
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        self.inner.list(prefix).await
    }
    async fn get_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>> {
        self.inner.get_bytes(name, max_bytes).await
    }
    async fn get_bytes_by_id(
        &self,
        name: &str,
        remote_id: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        self.inner.get_bytes_by_id(name, remote_id, max_bytes).await
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String> {
        if name == META {
            return Err(CONFLICT);
        }
        let owned_id = self.created_by_name.lock().unwrap().get(name).cloned();
        match owned_id {
            None => match self.inner.put_bytes_if_absent(name, data).await? {
                Some(tag) => {
                    self.record_created(name, &tag)?;
                    Ok(tag)
                }
                None => Err(REMOTE),
            },
            Some(expected_id) => {
                let entries = self.inner.list(name).await?;
                if entries.len() != 1
                    || entries[0].remote_id.as_deref() != Some(expected_id.as_str())
                {
                    return Err(REMOTE);
                }
                let tag = self.inner.put_bytes(name, data).await?;
                if Self::parse_id(&tag)? != expected_id {
                    return Err(REMOTE);
                }
                Ok(tag)
            }
        }
    }
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>> {
        let res = self.inner.put_bytes_if_absent(name, data).await?;
        if let Some(ref tag) = res {
            self.record_created(name, tag)?;
        }
        Ok(res)
    }
    async fn delete(&self, name: &str) -> Result<()> {
        self.inner.delete(name).await
    }
    async fn delete_by_id(&self, name: &str, remote_id: &str) -> Result<()> {
        self.inner.delete_by_id(name, remote_id).await
    }
}

#[tokio::test]
async fn tracking_drive_records_only_confirmed_created_ids_and_ignores_foreign_or_failed_puts() {
    let (_da, a) = device();
    let (_df, foreign) = device();
    let (host, state) = server().await;
    let created_by_name = Arc::new(Mutex::new(HashMap::<String, String>::new()));
    let td = TrackingDrive::new(drive(&a, &host, "fresh").await, created_by_name.clone());

    // Foreign concurrent initializer creates META with a different passphrase after preflight.
    foreign
        .configure(Input {
            target_kind: "google_drive".into(),
            passphrase: Some("foreign-other-passphrase".into()),
            drive_client_id: Some("client".into()),
            drive_token_json: Some(
                json!({"access_token":"fresh","refresh_token":"keep"}).to_string(),
            ),
            ..Default::default()
        })
        .await
        .unwrap();
    let tf =
        GoogleDriveTarget::loopback(&foreign, &foreign.current().await.unwrap(), &host).unwrap();
    sync(&foreign, &tf, "full", true).await.unwrap();

    // 1) Existing META causes put_bytes_if_absent -> Ok(None) and sync -> SYNC_PASSPHRASE_MISMATCH;
    //    TrackingDrive MUST NOT record the foreign META's remote_id!
    assert!(td.put_bytes_if_absent(META, b"{}").await.unwrap().is_none());
    assert!(created_by_name.lock().unwrap().is_empty());
    assert_eq!(
        sync(&a, &td, "full", true).await.unwrap_err().code(),
        "SYNC_PASSPHRASE_MISMATCH"
    );
    assert!(created_by_name.lock().unwrap().is_empty());

    // 2) Concurrently created foreign blob under `blobs/<hash>`:
    //    `TrackingDrive::put_bytes` MUST reject with SYNC_REMOTE_ERROR without overwriting or recording!
    state.lock().unwrap().files.clear();
    let foreign_blob_name = format!("blobs/{}", sha(b"foreign-concurrent-blob"));
    state
        .lock()
        .unwrap()
        .files
        .insert(foreign_blob_name.clone(), b"SCE2-foreign-bytes".to_vec());
    assert_eq!(
        td.put_bytes(&foreign_blob_name, b"SCE2-overwrite-attempt")
            .await
            .unwrap_err()
            .code(),
        "SYNC_REMOTE_ERROR"
    );
    assert_eq!(
        state.lock().unwrap().files[&foreign_blob_name],
        b"SCE2-foreign-bytes"
    );
    assert!(created_by_name.lock().unwrap().is_empty());

    // 3) Failed upload (503) on an untracked blob MUST NOT record any remote_id!
    state.lock().unwrap().fail_blob = true;
    let failed_blob_name = format!("blobs/{}", sha(b"our-new-blob"));
    assert!(td.put_bytes(&failed_blob_name, b"SCE2-blob").await.is_err());
    assert!(created_by_name.lock().unwrap().is_empty());

    // 4) Successful creates record exact (name -> remote_id) and permit updates ONLY to owned IDs.
    state.lock().unwrap().fail_blob = false;
    assert!(td.put_bytes_if_absent(META, b"{}").await.unwrap().is_some());
    assert!(td.put_bytes_if_absent(META, b"{}").await.unwrap().is_none());
    td.put_bytes("devices/dev1.scsync", b"SCE2-v1")
        .await
        .unwrap();
    td.put_bytes("devices/dev1.scsync", b"SCE2-v2")
        .await
        .unwrap();
    assert_eq!(
        state.lock().unwrap().files["devices/dev1.scsync"],
        b"SCE2-v2"
    );
    assert_eq!(
        state.lock().unwrap().files[&foreign_blob_name],
        b"SCE2-foreign-bytes"
    );
    let expected = HashMap::from([
        (META.to_owned(), sha(META.as_bytes())),
        ("devices/dev1.scsync".to_owned(), sha(b"devices/dev1.scsync")),
    ]);
    assert_eq!(*created_by_name.lock().unwrap(), expected);
}

#[tokio::test]
#[ignore = "live real Google Drive appDataFolder E2EE sync test; requires SANDCASTLE_LIVE_DRIVE_CLIENT_ID and SANDCASTLE_LIVE_DRIVE_TOKEN_PATH"]
async fn live_google_drive_appdata_two_device_e2ee_sync_and_refresh() {
    let client_id = std::env::var("SANDCASTLE_LIVE_DRIVE_CLIENT_ID")
        .expect("SANDCASTLE_LIVE_DRIVE_CLIENT_ID must be set");
    let token_path = std::env::var("SANDCASTLE_LIVE_DRIVE_TOKEN_PATH")
        .expect("SANDCASTLE_LIVE_DRIVE_TOKEN_PATH must be set");
    let raw_token = std::fs::read_to_string(&token_path).expect("failed to read token file");
    let parsed: Value = serde_json::from_str(&raw_token).expect("invalid token JSON");
    let refresh_token = parsed["refresh_token"]
        .as_str()
        .expect("refresh_token missing")
        .to_owned();
    let client_secret = parsed["client_secret"].as_str().map(str::to_owned);

    // Intentionally start with an expired access_token to exercise real RFC 6749 §6 401 refresh!
    let mut expired_seed = json!({
        "access_token": "ya29.intentionally-expired-for-live-refresh-test",
        "refresh_token": refresh_token,
    });
    if let Some(sec) = client_secret.as_deref() {
        expired_seed["client_secret"] = json!(sec);
    }

    let (_da, a) = device();
    let (_db, b) = device();
    let pass = format!("live-drive-e2ee-{}", story_core::new_id());

    for (ctx, tok) in [(&a, expired_seed.to_string()), (&b, raw_token.clone())] {
        ctx.configure(Input {
            target_kind: "google_drive".into(),
            passphrase: Some(pass.clone()),
            drive_client_id: Some(client_id.clone()),
            drive_token_json: Some(tok),
            ..Default::default()
        })
        .await
        .unwrap();
    }
    let dev_a_cfg = a.current().await.unwrap();
    let dev_b_cfg = b.current().await.unwrap();
    let created_by_name = Arc::new(Mutex::new(HashMap::<String, String>::new()));
    let ta = TrackingDrive::new(
        GoogleDriveTarget::new(&a, &dev_a_cfg).unwrap(),
        created_by_name.clone(),
    );
    let tb = TrackingDrive::new(
        GoogleDriveTarget::new(&b, &dev_b_cfg).unwrap(),
        created_by_name.clone(),
    );

    // 1) Prove live 401 refresh works against https://oauth2.googleapis.com/token
    //    AND preflight ALL THREE prefixes so we NEVER touch pre-existing user sync data!
    let (slot_before, _) = a.token().await.unwrap();
    for prefix in [META, "devices/", "blobs/"] {
        let entries = ta
            .list(prefix)
            .await
            .unwrap_or_else(|e| panic!("live Drive preflight list({prefix}) failed: {e}"));
        assert!(
            entries.is_empty(),
            "Refusing to run live test: appDataFolder already contains pre-existing sync object(s) under {prefix}"
        );
    }
    let (slot_after, _) = a.token().await.unwrap();
    assert_ne!(
        slot_before, slot_after,
        "401 refresh must rotate bare-UUID secret slot"
    );

    async fn cleanup(ctx: &Context, created_by_name: &Mutex<HashMap<String, String>>) {
        let mut ids: Vec<String> = created_by_name.lock().unwrap().values().cloned().collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        let http = reqwest::Client::new();
        if let Ok((_, tok_raw)) = ctx.token().await {
            if let Ok(v) = serde_json::from_str::<Value>(&tok_raw) {
                if let Some(access) = v["access_token"].as_str() {
                    for id in ids {
                        let _ = http
                            .delete(format!("https://www.googleapis.com/drive/v3/files/{id}"))
                            .bearer_auth(access)
                            .send()
                            .await;
                    }
                }
            }
        }
    }

    let res: std::result::Result<(), String> = async {
        // 2) Device A initializes remote, creates story + event + blob, pushes E2EE bundle
        init(&a.db).await;
        let blob_hash = a
            .blob_put(
                "image/png".into(),
                STANDARD.encode(b"live-drive-e2ee-blob-payload"),
            )
            .await
            .map_err(|e| format!("blob_put: {e}"))?["sha256"]
            .as_str()
            .ok_or_else(|| "missing blob sha256".to_owned())?
            .to_owned();
        let push_a = sync(&a, &ta, "full", true)
            .await
            .map_err(|e| format!("push_a: {e}"))?;
        if push_a["blobsUploaded"] != 1 || !push_a["pushedBundleSha256"].is_string() {
            return Err(format!("unexpected push_a: {push_a}"));
        }

        // 3) Device B pulls E2EE bundle + blob from real Google Drive appDataFolder
        let pull_b = sync(&b, &tb, "pull_only", false)
            .await
            .map_err(|e| format!("pull_b: {e}"))?;
        if pull_b["eventsMerged"] != 1 || pull_b["blobsDownloaded"] != 1 {
            return Err(format!("unexpected pull_b: {pull_b}"));
        }
        let got_blob = b
            .blob_get(blob_hash)
            .await
            .map_err(|e| format!("blob_get: {e}"))?;
        if got_blob["dataB64"] != STANDARD.encode(b"live-drive-e2ee-blob-payload") {
            return Err("downloaded blob payload mismatch".into());
        }

        // 4) Offline divergence on seq=2 (S5 auto-fork) across both devices -> bidirectional convergence
        a.db.execute_write(|tx| crate::tests::append(tx, "s", "live-a-seq2"))
            .await
            .map_err(|e| format!("append a: {e}"))?;
        b.db.execute_write(|tx| crate::tests::append(tx, "s", "live-b-seq2"))
            .await
            .map_err(|e| format!("append b: {e}"))?;
        sync(&a, &ta, "full", false)
            .await
            .map_err(|e| format!("sync a push seq2: {e}"))?;
        let conv_b = sync(&b, &tb, "full", false)
            .await
            .map_err(|e| format!("sync b diverge: {e}"))?;
        if conv_b["autoForksCreated"] != 1 {
            return Err(format!("expected conv_b autoForksCreated=1, got {conv_b}"));
        }
        let _conv_a = sync(&a, &ta, "full", false)
            .await
            .map_err(|e| format!("sync a converge: {e}"))?;
        let fork_a: String = a
            .db
            .execute_read(|tx| {
                Ok(tx.query_row(
                    "SELECT id FROM story WHERE id LIKE 'syncfork-%'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .await
            .map_err(|e| format!("query fork_a: {e}"))?;
        let fork_b: String = b
            .db
            .execute_read(|tx| {
                Ok(tx.query_row(
                    "SELECT id FROM story WHERE id LIKE 'syncfork-%'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .await
            .map_err(|e| format!("query fork_b: {e}"))?;
        if fork_a != fork_b {
            return Err(format!("fork IDs diverged: a={fork_a}, b={fork_b}"));
        }
        let cnt_a = count(&a, "SELECT count(*) FROM story WHERE id LIKE 'syncfork-%'").await;
        let cnt_b = count(&b, "SELECT count(*) FROM story WHERE id LIKE 'syncfork-%'").await;
        if cnt_a != 1 || cnt_b != 1 {
            return Err(format!("expected 1 syncfork on each device, got a={cnt_a} b={cnt_b}"));
        }

        // 5) Idempotent re-sync on both devices produces 0 changes
        let idem_a = sync(&a, &ta, "full", false)
            .await
            .map_err(|e| format!("idem_a: {e}"))?;
        let idem_b = sync(&b, &tb, "full", false)
            .await
            .map_err(|e| format!("idem_b: {e}"))?;
        if idem_a["eventsMerged"] != 0
            || idem_a["autoForksCreated"] != 0
            || idem_b["eventsMerged"] != 0
            || idem_b["autoForksCreated"] != 0
        {
            return Err(format!("non-idempotent resync: a={idem_a}, b={idem_b}"));
        }
        Ok(())
    }
    .await;

    cleanup(&a, &created_by_name).await;
    if let Err(err) = res {
        panic!("live Google Drive appDataFolder E2EE sync test failed: {err}");
    }
}
