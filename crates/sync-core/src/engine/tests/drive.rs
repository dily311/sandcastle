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
            assert_eq!(
                body,
                b"grant_type=refresh_token&client_id=client&refresh_token=keep"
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
