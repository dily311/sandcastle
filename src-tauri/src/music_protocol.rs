//! The only media URL is a short-lived capability. Paths never come from the URL.
use crate::music::{mime, MusicService, MusicSourceV1, MusicStreamFailureV1, StreamSource};
use std::io::{Read, Seek, SeekFrom};
use std::{
    path::Path,
    sync::{Arc, LazyLock},
    time::Duration,
};
#[cfg(not(target_os = "android"))]
use sync_core::fs_confined::ExternalDir;
use tauri::http::{header::*, Request, Response, StatusCode};
use tokio::sync::Semaphore;

static READS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(4)));
const CHUNK: u64 = 2 * 1024 * 1024;
const WHOLE: u64 = 32 * 1024 * 1024;
type Reply = Response<Vec<u8>>;
type Req = Request<Vec<u8>>;
fn response(code: u16, body: Vec<u8>) -> Reply {
    let mut out = Response::new(body);
    *out.status_mut() = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    out
}
pub fn allowed(value: &str, dev: bool, origin: bool) -> bool {
    let Ok(url) = tauri::Url::parse(value) else {
        return false;
    };
    if value.trim() != value
        || value.contains(['\\', '\r', '\n', '\t'])
        || value.split_once("://").is_none_or(|(_, s)| {
            s.split(['/', '?', '#'])
                .next()
                .is_none_or(|authority| authority.is_empty() || authority.contains(['@', '%']))
        })
        || !url.username().is_empty()
        || url.password().is_some()
        || (origin && (url.query().is_some() || url.fragment().is_some() || !matches!(url.path(), "" | "/") || value.ends_with('/')))
    {
        return false;
    }
    match (url.scheme(), url.host_str(), url.port()) {
        ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None) => true,
        ("http", Some("localhost" | "127.0.0.1"), Some(1420)) => dev,
        _ => false,
    }
}

fn trusted(req: &Req, dev: bool) -> bool {
    [ORIGIN, REFERER].iter().all(|h| {
        let mut headers = req.headers().get_all(h).iter();
        headers.next().is_none_or(|v| v.to_str().is_ok_and(|s| allowed(s, dev, *h == ORIGIN))) && headers.next().is_none()
    })
}

fn range(raw: &str, total: u64) -> Result<(u64, u64), u16> {
    let raw = raw.strip_prefix("bytes=").ok_or(400u16)?;
    if raw.contains(',') {
        return Err(416);
    }
    let (s, e) = raw.split_once('-').ok_or(400u16)?;
    let number = |s: &str| -> Result<u64, u16> {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(400);
        }
        s.parse().map_err(|_| 400)
    };
    let (start, end) = if s.is_empty() {
        (total.saturating_sub(number(e)?), u64::MAX)
    } else {
        (number(s)?, if e.is_empty() { u64::MAX } else { number(e)? })
    };
    if start >= total || start > end {
        return Err(416);
    }
    Ok((start, end.min(total - 1).min(start.saturating_add(CHUNK - 1))))
}

fn serve(req: &Req, mime: &'static str, total: Option<u64>, seekable: bool, read: impl FnOnce(u64, usize) -> Result<Vec<u8>, u16>) -> Reply {
    let ranges = seekable && total.is_some();
    let mut out = response(200, vec![]);
    out.headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static(if ranges { "bytes" } else { "none" }));
    out.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    if req.method() == "HEAD" {
        if let Some(n) = total {
            out.headers_mut().insert(CONTENT_LENGTH, n.into());
        }
        return out;
    }
    let n = total.unwrap_or(0);
    let (start, len) = if let Some(raw) = req.headers().get(RANGE) {
        let part = if !ranges || req.headers().get_all(RANGE).iter().count() > 1 {
            Err(416)
        } else {
            raw.to_str().map_err(|_| 400u16).and_then(|v| range(v, n))
        };
        match part {
            Ok((s, e)) => {
                *out.status_mut() = StatusCode::PARTIAL_CONTENT;
                if let Ok(v) = HeaderValue::try_from(format!("bytes {s}-{e}/{n}")) {
                    out.headers_mut().insert(CONTENT_RANGE, v);
                }
                (s, e - s + 1)
            }
            Err(code) => {
                *out.status_mut() = if code == 416 {
                    StatusCode::RANGE_NOT_SATISFIABLE
                } else {
                    StatusCode::BAD_REQUEST
                };
                if code == 416 && total.is_some() {
                    if let Ok(v) = HeaderValue::try_from(format!("bytes */{n}")) {
                        out.headers_mut().insert(CONTENT_RANGE, v);
                    }
                }
                return out;
            }
        }
    } else if !ranges {
        if n > WHOLE / 2 {
            return response(502, vec![]);
        }
        (0, WHOLE / 2 + 1)
    } else if n > WHOLE {
        *out.status_mut() = StatusCode::BAD_REQUEST;
        out.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        *out.body_mut() = b"Range header required for files over 32 MiB".to_vec();
        return out;
    } else {
        (0, n)
    };
    let bytes = match read(start, len as usize) {
        Ok(bytes) if !ranges && bytes.len() as u64 > WHOLE / 2 => return response(502, vec![]),
        Ok(bytes) if ranges && bytes.len() as u64 != len => return response(504, vec![]),
        Ok(bytes) => bytes,
        Err(code) => return response(code, vec![]),
    };
    out.headers_mut().insert(CONTENT_LENGTH, bytes.len().into());
    *out.body_mut() = bytes;
    out
}

fn path_error(err: story_core::StoryCoreError) -> u16 {
    match err {
        story_core::StoryCoreError::Domain("SYNC_UNSAFE_PATH") => 403,
        story_core::StoryCoreError::Domain("SYNC_TARGET_NOT_FOUND") => 404,
        story_core::StoryCoreError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => 404,
        _ => 504,
    }
}
/// The folder a file of this device lies in, and its name.
#[cfg(not(target_os = "android"))]
pub(crate) fn place<'a>(data: &Path, source: &'a StreamSource) -> Result<(ExternalDir, &'a str), u16> {
    local_place(data, source).map(|(dir, name, _)| (dir, name))
}

#[cfg(not(target_os = "android"))]
pub(crate) fn local_place<'a>(data: &Path, source: &'a StreamSource) -> Result<(ExternalDir, &'a str, std::path::PathBuf), u16> {
    use MusicSourceV1::*;
    let name = source.source.name().ok_or(403u16)?;
    let (root, segments, folder): (&str, &[String], bool) = match &source.source {
        LocalFile { parent_dir, .. } => (parent_dir, &[], false),
        LocalFolderFile { rel_segments, .. } => (source.root.as_deref().ok_or(404u16)?, rel_segments, true),
        _ => return Err(403),
    };
    let (mut dir, mut path) = ExternalDir::open_existing_dir(data, Path::new(root), folder).map_err(path_error)?;
    for segment in segments {
        dir = dir.child_existing(segment).map_err(path_error)?;
        path.push(segment);
    }
    Ok((dir, name, path))
}
/// A file the person let this app read. The tree it was found in has to be the one that is kept.
#[cfg(target_os = "android")]
pub(crate) fn open(source: &StreamSource) -> Result<crate::android_bridge::SafFile, u16> {
    use MusicSourceV1::*;
    let (AndroidSafFile { document_uri, .. } | AndroidSafFolderFile { document_uri, .. }) = &source.source else {
        return Err(403);
    };
    if let AndroidSafFolderFile { tree_uri, .. } = &source.source {
        if source.root.as_deref() != Some(tree_uri.as_str()) {
            return Err(403);
        }
    }
    crate::android_bridge::SafFile::open(document_uri)
}
fn read_source(data: &Path, source: StreamSource, req: &Req) -> Result<Reply, u16> {
    let content_type = source.source.name().and_then(mime).ok_or(403u16)?;
    if let MusicSourceV1::OwnedBgm { stored_name, .. } = &source.source {
        let file = crate::music::open_owned_bgm(data, stored_name).map_err(path_error)?;
        return serve_local(req, content_type, file);
    }
    #[cfg(target_os = "android")]
    {
        let file = open(&source)?;
        Ok(serve(req, content_type, file.length, file.seekable, |s, len| file.read(s, len)))
    }
    #[cfg(not(target_os = "android"))]
    {
        let (dir, name) = place(data, &source)?;
        let file = dir.open_file_read(name).map_err(path_error)?;
        serve_local(req, content_type, file)
    }
}

fn serve_local(req: &Req, content_type: &'static str, mut file: std::fs::File) -> Result<Reply, u16> {
    let size = file.metadata().map_err(|_| 504u16)?.len();
    Ok(serve(req, content_type, Some(size), true, |start, len| {
        let mut bytes = vec![0; len];
        file.seek(SeekFrom::Start(start))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(|_| 504u16)?;
        Ok(bytes)
    }))
}

async fn fetch(service: Arc<MusicService>, key: String, req: Req) -> Reply {
    let task = async move {
        let permit = READS.clone().acquire_owned().await.map_err(|_| 504u16)?;
        tokio::task::spawn_blocking(move || {
            // Keep the permit even if the caller times out while the device is blocked.
            let _permit = permit;
            let source = service.stream(&key).ok_or(403u16)?;
            read_source(&service.data_dir, source, &req)
        })
        .await
        .map_err(|_| 504u16)?
    };
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(out)) => out,
        Ok(Err(code)) => response(code, vec![]),
        Err(_) => response(504, vec![]),
    }
}

pub async fn answer(service: Arc<MusicService>, req: Req) -> Reply {
    let key = req
        .uri()
        .path()
        .strip_prefix("/t/")
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_default()
        .to_owned();
    let trusted = trusted(&req, cfg!(dev));
    let origin = req.headers().get(ORIGIN).cloned();
    let mut out = if !trusted || key.is_empty() || req.uri().query().is_some() {
        response(403, vec![])
    } else if !matches!(req.method().as_str(), "GET" | "HEAD") {
        response(405, vec![])
    } else {
        fetch(service.clone(), key.clone(), req).await
    };
    match out.status().as_u16() {
        404 => service.record(&key, Some(MusicStreamFailureV1::MissingFile)),
        403 | 416 | 502 | 504 => service.record(&key, Some(MusicStreamFailureV1::IoError)),
        200 | 206 => service.record(&key, None),
        _ => {}
    }
    let headers = out.headers_mut();
    if let Some(origin) = origin.filter(|_| trusted) {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(VARY, HeaderValue::from_static("Origin"));
    }
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(method: &str, header: Option<&str>) -> Req {
        let mut req = Request::builder().method(method);
        if let Some(raw) = header {
            req = req.header(RANGE, raw);
        }
        req.body(vec![]).unwrap()
    }
    #[test]
    fn rfc_9110_table() {
        let reply = |raw: Option<&str>, size| serve(&request("GET", raw), "audio/mpeg", Some(size), true, |start, len| Ok(vec![start as u8; len]));
        for (header, length, expected) in [
            ("bytes=3-4", 2, "bytes 3-4/10"),
            ("bytes=0-", 10, "bytes 0-9/10"),
            ("bytes=8-100", 2, "bytes 8-9/10"),
            ("bytes=-3", 3, "bytes 7-9/10"),
            ("bytes=-100", 10, "bytes 0-9/10"),
        ] {
            let out = reply(Some(header), 10);
            assert_eq!(out.status(), 206);
            assert_eq!(out.headers()[CONTENT_RANGE], expected);
            assert_eq!(out.headers()[CONTENT_LENGTH], length.to_string());
            assert_eq!(out.body().len(), length);
        }
        for raw in ["bytes=10-", "bytes=-0", "bytes=6-5", "bytes=0-1,4-5"] {
            let out = reply(Some(raw), 10);
            assert_eq!(out.status(), 416);
            assert_eq!(out.headers()[CONTENT_RANGE], "bytes */10");
            assert!(out.body().is_empty());
        }
        assert_eq!(reply(Some("bytes=0-"), 0).status(), 416);
        for raw in [
            "bytes=-",
            "bytes=x-y",
            "items=1-",
            "bytes=+1-",
            "bytes=18446744073709551616-",
            "bytes=1-18446744073709551616",
        ] {
            assert_eq!(reply(Some(raw), 10).status(), 400);
        }
        for raw in ["bytes=0-", "bytes=0-9999999", "bytes=-9999999"] {
            assert_eq!(reply(Some(raw), CHUNK + 5).body().len() as u64, CHUNK);
        }
        let full = reply(None, 10);
        assert_eq!(full.status(), 200);
        assert_eq!(full.headers()[ACCEPT_RANGES], "bytes");
        assert_eq!(full.body().len(), 10);
        assert_eq!(reply(None, WHOLE).status(), 200);
        let big = reply(None, WHOLE + 1);
        assert_eq!(big.status(), 400);
        assert_eq!(big.body(), b"Range header required for files over 32 MiB");
        for raw in [None, Some("bytes=999-"), Some("bad")] {
            let out = serve(&request("HEAD", raw), "audio/aac", Some(10), true, |_, _| panic!());
            assert!(out.body().is_empty());
            assert_eq!(out.status(), 200);
            assert_eq!(out.headers()[CONTENT_LENGTH], "10");
            assert_eq!(out.headers()[CONTENT_TYPE], "audio/aac");
        }
    }
    #[test]
    fn non_seekable_saf() {
        let head = serve(&request("HEAD", None), "audio/aac", None, false, |_, _| panic!());
        assert!(!head.headers().contains_key(CONTENT_LENGTH));
        assert_eq!(head.headers()[ACCEPT_RANGES], "none");
        for total in [None, Some(100)] {
            let out = serve(&request("GET", Some("bytes=1-")), "audio/aac", total, false, |_, _| panic!());
            assert_eq!(out.status(), 416);
            assert_eq!(out.headers()[ACCEPT_RANGES], "none");
        }
        let get = request("GET", None);
        assert_eq!(serve(&get, "audio/aac", None, false, |_, _| Ok(vec![1])).status(), 200);
        assert_eq!(serve(&get, "audio/aac", None, false, |_, len| Ok(vec![0; len])).status(), 502);
        assert_eq!(serve(&get, "audio/aac", Some(5), true, |_, _| Err(504)).status(), 504);
    }
    #[test]
    fn tuple_allowlist_and_both_headers() {
        for origin in ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"] {
            assert!(allowed(origin, false, true));
            assert!(allowed(&format!("{origin}/story"), false, false));
        }
        for origin in ["http://localhost:1420", "http://127.0.0.1:1420"] {
            assert!(allowed(origin, true, true));
            assert!(!allowed(origin, false, true));
        }
        for origin in [
            "null",
            "http://localhost:1421",
            "https://localhost:1420",
            "http://tauri.localhost.example",
            "http://evil@tauri.localhost",
            "tauri://localhost:42",
            "http://127.0.0.1:8080",
        ] {
            assert!(!allowed(origin, true, true));
            let req = Request::builder()
                .header(ORIGIN, "http://tauri.localhost")
                .header(REFERER, origin)
                .body(vec![])
                .unwrap();
            assert!(!trusted(&req, true));
        }
    }
    #[tokio::test]
    async fn actual_bytes_escape_and_failure_status() {
        use crate::music::MusicStreamTokenStatusV1::*;
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("private");
        let _guard = crate::diag::instance_lock::InstanceLock::acquire(&data).unwrap();
        let service = Arc::new(MusicService::new_unloaded(&data));
        service.activate_after_lock().unwrap();
        let file = tmp.path().join("track.mp3");
        std::fs::write(&file, b"abcdef").unwrap();
        let t = service.add_local(vec![file.display().to_string()]).unwrap().remove(0);
        let key = service.issue(t.id).unwrap();
        let get = |origin: &str, range: &str| {
            answer(
                service.clone(),
                Request::builder()
                    .uri(format!("/t/{key}"))
                    .header(ORIGIN, origin)
                    .header(RANGE, range)
                    .body(vec![])
                    .unwrap(),
            )
        };
        let origin = "http://tauri.localhost";
        let denied = get("https://evil.test", "bytes=1-").await;
        assert_eq!(denied.status(), 403);
        assert!(!denied.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        assert_eq!(service.check_token(&key), IoError);
        assert_eq!(get(origin, "bytes=10-").await.status(), 416);
        let out = get(origin, "bytes=1-3").await;
        assert_eq!(out.body(), b"bcd");
        assert_eq!(out.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], origin);
        assert_eq!(out.headers()[VARY], "Origin");
        assert_eq!(out.headers()[CACHE_CONTROL], "no-store");
        assert_eq!(out.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(service.check_token(&key), Valid);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(get(origin, "bytes=0-").await.status(), 404);
        assert_eq!(service.check_token(&key), MissingFile);
        let secret = data.join("secret.mp3");
        std::fs::write(&secret, b"private").unwrap();
        std::fs::hard_link(&secret, &file).unwrap();
        assert_eq!(get(origin, "bytes=0-").await.status(), 403);
        let songs = tmp.path().join("songs");
        std::fs::create_dir(&songs).unwrap();
        let link = songs.join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&data, &link).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_dir(&data, &link).is_err() {
            assert!(std::process::Command::new("cmd.exe")
                .current_dir(&songs)
                .args(["/D", "/C", "mklink", "/J", "link", "..\\private"])
                .output()
                .unwrap()
                .status
                .success());
        }
        for segment in ["..", "link"] {
            let stream = StreamSource {
                root: Some(songs.display().to_string()),
                source: MusicSourceV1::LocalFolderFile {
                    folder_id: "f".into(),
                    file_name: "secret.mp3".into(),
                    rel_segments: vec![segment.into()],
                },
            };
            assert_eq!(read_source(&data, stream, &request("GET", None)).unwrap_err(), 403);
        }
    }
}
