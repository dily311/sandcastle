use super::*;
use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Query},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Extension, Json, Router,
};
use std::io::{Seek, SeekFrom};

pub(in crate::device_link) fn routes() -> Router<SharedHost> {
    Router::new()
        .route("/session", post(download).delete(cancel))
        .route("/complete", post(complete))
        .route("/upload-session", post(upload))
        .route("/archive", get(archive).put(put))
        .route("/archive/offset", get(offset))
        .route("/secrets/request", post(request))
        .route("/secrets/claim", post(claim))
        .route("/secrets/upload", post(upload_keys))
        .route("/settings", get(settings))
        .layer(DefaultBodyLimit::max(CHUNK))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Id {
    session_id: String,
}

type Service = Extension<Arc<Transfers>>;
type Peer = Extension<PeerRecord>;

async fn download(Extension(t): Service, Extension(peer): Peer, body: Bytes) -> Result<Json<TransferSessionResponse>> {
    if !body.is_empty() && !serde_json::from_slice::<serde_json::Value>(&body).is_ok_and(|v| v == serde_json::json!({})) {
        return Err(INVALID);
    }
    let s = t.create(true, &peer.peer_id, &peer.name, Direction::DownloadToClient)?;
    tokio::spawn(async move {
        match t.export(&s).await {
            Ok(out) => Ok(Json(out)),
            Err(e) => {
                s.fail(e);
                Err(Error::Http(500))
            }
        }
    })
    .await
    .map_err(|_| Error::Http(500))?
}

async fn upload(Extension(t): Service, Extension(peer): Peer, Json(req): Json<UploadSessionRequest>) -> Result<Json<UploadSessionResponse>> {
    let s = t.create(true, &peer.peer_id, &peer.name, Direction::UploadToHost)?;
    let manifest = Manifest {
        byte_len: req.byte_len,
        archive_sha256: req.archive_sha256,
        host_db_bytes: t.db_bytes()?,
        ..Default::default()
    };
    if let Err(e) = s.receive(&t, manifest, req.passphrase, None) {
        guard(&t.sessions).remove(&s.id.to_string());
        return Err(e);
    }
    Ok(Json(UploadSessionResponse {
        session_id: s.id.to_string(),
        committed_offset: 0,
    }))
}

async fn cancel(Extension(t): Service, Extension(peer): Peer, Query(id): Query<Id>) -> Result<()> {
    let s = t.session(&id.session_id)?;
    if !s.local_host || s.peer_id != peer.peer_id {
        return Err(Error::Http(403));
    }
    s.cancel()
}

async fn complete(Extension(t): Service, Extension(peer): Peer, Query(id): Query<Id>) -> Result<()> {
    let s = t.owned(&peer, &id.session_id, Direction::DownloadToClient)?;
    let mut p = s.state();
    if !matches!(p.stage, Stage::Receiving | Stage::Committed) {
        return Err(CONFLICT);
    }
    p.stage = Stage::Committed;
    p.offset = p.manifest.byte_len;
    drop(p);
    s.cleanup();
    Ok(())
}

async fn offset(Extension(t): Service, Extension(peer): Peer, Query(id): Query<Id>) -> Result<Json<OffsetResponse>> {
    Ok(Json(t.owned(&peer, &id.session_id, Direction::UploadToHost)?.offset()))
}

async fn archive(Extension(t): Service, Extension(peer): Peer, Query(id): Query<Id>, headers: HeaderMap) -> Result<Response> {
    let s = t.owned(&peer, &id.session_id, Direction::DownloadToClient)?;
    let p = s.state();
    if p.stage != Stage::Receiving {
        return Err(CONFLICT);
    }
    let len = p.manifest.byte_len;
    let etag = format!("\"{}\"", p.manifest.archive_sha256);
    let mut response = Response::builder()
        .header("accept-ranges", "bytes")
        .header("etag", &etag)
        .header("content-type", "application/octet-stream");
    let start = if headers.contains_key("range") && (!headers.contains_key("if-range") || server::single(&headers, "if-range") == Some(etag.as_str())) {
        let start = server::single(&headers, "range")
            .and_then(|v| v.strip_prefix("bytes="))
            .and_then(|v| v.strip_suffix('-'))
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&n| n < len)
            .ok_or(Error::Http(416))?;
        response = response
            .status(StatusCode::PARTIAL_CONTENT)
            .header("content-range", format!("bytes {start}-{}/{len}", len - 1));
        start
    } else {
        0
    };
    let (mut file, size) = fs_confined::open_external_read(&t.store.data_dir, &s.dir.path(s.id))?;
    if size != len {
        return Err(CONFLICT);
    }
    file.seek(SeekFrom::Start(start))?;
    let stream = fs_confined::transfer_stream(file, s.stream_stop.subscribe());
    response
        .header("content-length", len - start)
        .body(Body::from_stream(stream))
        .map_err(|_| INVALID)
}

async fn put(Extension(t): Service, Extension(peer): Peer, Query(id): Query<Id>, headers: HeaderMap, body: Bytes) -> Result<Json<OffsetResponse>> {
    let s = t.owned(&peer, &id.session_id, Direction::UploadToHost)?;
    let (range, total) = server::single(&headers, "content-range")
        .and_then(|v| v.strip_prefix("bytes "))
        .and_then(|v| v.split_once('/'))
        .ok_or(INVALID)?;
    let (start, end) = range.split_once('-').ok_or(INVALID)?;
    let parse = |v: &str| v.parse::<u64>().map_err(|_| INVALID);
    let (start, end, total) = (parse(start)?, parse(end)?, parse(total)?);
    if body.is_empty() || total != s.offset().expected_len || end >= total || start.checked_add(body.len() as u64) != Some(end + 1) {
        return Err(INVALID);
    }
    Ok(Json(s.append(start, body, false).await?))
}

async fn request(Extension(t): Service, Extension(peer): Peer, Json(req): Json<SecretsRequestBody>) -> Result<Json<SecretsGrantSummary>> {
    t.request(&peer, req).await.map(Json)
}
async fn claim(Extension(t): Service, Extension(peer): Peer, Json(req): Json<SecretsClaimBody>) -> Result<Json<SecretsClaimResponse>> {
    t.claim(&peer, req).await.map(Json)
}
async fn upload_keys(Extension(t): Service, Extension(peer): Peer, Json(req): Json<SecretsUploadBody>) -> Result<Json<SecretsGrantSummary>> {
    t.upload_keys(&peer, req).await.map(Json)
}

async fn settings(Extension(t): Service) -> Result<Json<AppSettingsSubset>> {
    Ok(Json(settings_subset(t.store.settings.get())?))
}

#[test]
fn transfer_excludes_device_music_consent() {
    let mut settings = crate::app_settings::AppSettingsV1::default();
    settings.music.allow_youtube_embed = true;
    let wire = serde_json::to_value(settings_subset(settings).unwrap()).unwrap();
    assert!(wire.get("music").is_none());
    assert!(!wire.to_string().contains("allowYoutubeEmbed"));
}

fn settings_subset(v: crate::app_settings::AppSettingsV1) -> Result<AppSettingsSubset> {
    Ok(AppSettingsSubset {
        utility_prompts: serde_json::to_value(v.utility_prompts).map_err(|_| INVALID)?,
        memory_auto_extract: v.memory_auto_extract,
        memory_extract_every: v.memory_extract_every,
        memory_model: v.memory_model.map(serde_json::to_value).transpose().map_err(|_| INVALID)?,
        chapter_recent: v.chapter_recent,
        media: serde_json::to_value(v.media).map_err(|_| INVALID)?,
        story_cards: v.story_cards,
        external_media: v.external_media,
        delete_permanently: v.delete_permanently,
        default_profile_id: v.default_profile_id,
        default_model: v.default_model,
    })
}
