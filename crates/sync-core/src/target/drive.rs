//! Google Drive appDataFolder, with explicit single-initializer semantics.
use super::*;
use crate::config::{Config, Context, NOT_CONFIGURED};
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashSet, time::Duration};
use tokio::sync::Mutex;
use zeroize::{ZeroizeOnDrop, Zeroizing};

const FIELDS: &str = "id,name,size,createdTime,headRevisionId,sha256Checksum,md5Checksum";
#[derive(Deserialize, ZeroizeOnDrop)]
struct Token {
    access_token: String,
    refresh_token: Option<String>,
    client_secret: Option<String>,
}
fn parse_token(s: &str) -> Result<Token> {
    let token: Token = serde_json::from_str(s).map_err(|_| REMOTE)?;
    if token.access_token.is_empty() {
        return Err(REMOTE);
    }
    Ok(token)
}
pub(crate) fn validate_token(s: &str) -> Result<()> {
    parse_token(s).map(|_| ()).map_err(|_| story_core::INVALID)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    id: String,
    name: String,
    size: String,
    created_time: Option<String>,
    head_revision_id: String,
    sha256_checksum: Option<String>,
    md5_checksum: Option<String>,
}
fn safe_id(s: &str) -> Result<&str> {
    if s.is_empty()
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(REMOTE);
    }
    Ok(s)
}
impl FileInfo {
    fn entry(self) -> Result<RemoteEntry> {
        limit(&self.name)?;
        let checksum = self.sha256_checksum.or(self.md5_checksum).ok_or(REMOTE)?;
        let version_tag = format!(
            "{}:{}:{}",
            safe_id(&self.id)?,
            safe_id(&self.head_revision_id)?,
            safe_id(&checksum)?
        );
        Ok(RemoteEntry {
            name: self.name,
            size: self.size.parse().map_err(|_| REMOTE)?,
            version_tag,
            created_time: self.created_time,
            remote_id: Some(self.id),
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    files: Vec<serde_json::Value>,
    next_page_token: Option<String>,
}
async fn bounded(mut response: Response, max: usize) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(REMOTE);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| REMOTE)? {
        if bytes.len().checked_add(chunk.len()).ok_or(REMOTE)? > max {
            return Err(REMOTE);
        }
        bytes.extend_from_slice(&chunk)
    }
    Ok(bytes)
}
fn success(response: Response) -> Result<Response> {
    if !response.status().is_success() {
        return Err(REMOTE);
    }
    Ok(response)
}
pub struct GoogleDriveTarget {
    ctx: Context,
    key: String,
    client_id: String,
    client: Client,
    refresh: Mutex<()>,
    api: String,
    upload: String,
    oauth: String,
}
impl GoogleDriveTarget {
    pub fn new(ctx: &Context, cfg: &Config) -> Result<Self> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|_| REMOTE)?;
        Ok(Self {
            ctx: ctx.clone(),
            key: cfg.target_key.clone(),
            client_id: cfg.drive_client_id.clone().ok_or(NOT_CONFIGURED)?,
            client,
            refresh: Mutex::new(()),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
            oauth: "https://oauth2.googleapis.com/token".into(),
        })
    }
    #[cfg(test)]
    pub(crate) fn loopback(ctx: &Context, cfg: &Config, host: &str) -> Result<Self> {
        let url = Url::parse(host).map_err(|_| REMOTE)?;
        if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
            return Err(REMOTE);
        }
        let mut target = Self::new(ctx, cfg)?;
        target.api = format!("{host}/drive/v3");
        target.upload = format!("{host}/upload/drive/v3");
        target.oauth = format!("{host}/token");
        Ok(target)
    }
    #[cfg(test)]
    pub(crate) async fn put_bytes_by_id(
        &self,
        name: &str,
        id: &str,
        data: &[u8],
    ) -> Result<String> {
        if name == META {
            return Err(CONFLICT);
        }
        self.upload(name, data, Some(id.to_owned())).await
    }
    fn location(&self, s: &str) -> Result<Url> {
        let url = Url::parse(s).map_err(|_| REMOTE)?;
        let base = Url::parse(&self.upload).map_err(|_| REMOTE)?;
        if url.origin() != base.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !(url.path() == "/upload/drive/v3/files"
                || url.path().starts_with("/upload/drive/v3/files/"))
        {
            return Err(REMOTE);
        }
        Ok(url)
    }
    async fn send(&self, req: RequestBuilder) -> Result<Response> {
        let (id, raw) = self.ctx.token().await?;
        let token = parse_token(&raw)?;
        let response = req
            .try_clone()
            .ok_or(REMOTE)?
            .bearer_auth(&token.access_token)
            .send()
            .await
            .map_err(|_| REMOTE)?;
        if response.status() != StatusCode::UNAUTHORIZED {
            return success(response);
        }
        drop(response);
        let fresh = {
            let _guard = self.refresh.lock().await;
            let (live, raw) = self.ctx.token().await?;
            if live != id {
                parse_token(&raw)?
            } else {
                let refresh = token.refresh_token.as_deref().ok_or(REMOTE)?;
                let mut form = vec![
                    ("grant_type", "refresh_token"),
                    ("client_id", self.client_id.as_str()),
                    ("refresh_token", refresh),
                ];
                if let Some(secret) = token.client_secret.as_deref().filter(|s| !s.is_empty()) {
                    form.push(("client_secret", secret));
                }
                let response = self
                    .client
                    .post(&self.oauth)
                    .form(&form)
                    .send()
                    .await
                    .map_err(|_| REMOTE)?;
                let bytes = Zeroizing::new(bounded(success(response)?, MAX_META_BYTES).await?);
                let mut fresh = parse_token(std::str::from_utf8(&bytes).map_err(|_| REMOTE)?)?;
                if fresh.refresh_token.is_none() {
                    fresh.refresh_token = Some(refresh.to_owned())
                }
                if fresh.client_secret.is_none() {
                    fresh.client_secret = token.client_secret.clone();
                }
                let mut payload = json!({
                    "access_token": fresh.access_token,
                    "refresh_token": fresh.refresh_token,
                });
                if let Some(secret) = fresh.client_secret.as_deref().filter(|s| !s.is_empty()) {
                    payload["client_secret"] = json!(secret);
                }
                let value = Zeroizing::new(payload.to_string());
                self.ctx.refresh_token(id, &value).await?;
                fresh
            }
        };
        success(
            req.bearer_auth(&fresh.access_token)
                .send()
                .await
                .map_err(|_| REMOTE)?,
        )
    }
    async fn find(&self, name: &str) -> Result<Option<String>> {
        limit(name)?;
        let mut entries = self.list(name).await?;
        if entries.len() > 1 {
            return Err(if name == META { CONFLICT } else { REMOTE });
        }
        Ok(entries.pop().and_then(|e| e.remote_id))
    }
    async fn upload(&self, name: &str, data: &[u8], id: Option<String>) -> Result<String> {
        if data.len() > limit(name)? {
            return Err(invalid());
        }
        let url = format!("{}/files", self.upload);
        let req = match id.as_deref() {
            None => self
                .client
                .post(url)
                .json(&json!({"name":name,"parents":["appDataFolder"]})),
            Some(id) => self
                .client
                .patch(format!("{url}/{}", safe_id(id)?))
                .json(&json!({})),
        };
        let response = self
            .send(
                req.query(&[("uploadType", "resumable"), ("fields", FIELDS)])
                    .header("X-Upload-Content-Type", "application/octet-stream")
                    .header("X-Upload-Content-Length", data.len()),
            )
            .await?;
        let location = self.location(
            response
                .headers()
                .get(reqwest::header::LOCATION)
                .ok_or(REMOTE)?
                .to_str()
                .map_err(|_| REMOTE)?,
        )?;
        let response = self
            .send(
                self.client
                    .put(location)
                    .header("Content-Type", "application/octet-stream")
                    .body(data.to_vec()),
            )
            .await?;
        let info: FileInfo = serde_json::from_slice(&bounded(response, MAX_META_BYTES).await?)
            .map_err(|_| REMOTE)?;
        if info.name != name || id.is_some_and(|id| id != info.id) {
            return Err(REMOTE);
        }
        let entry = info.entry()?;
        if entry.size != data.len() as u64 {
            return Err(REMOTE);
        }
        Ok(entry.version_tag)
    }
}
#[async_trait::async_trait]
impl SyncTarget for GoogleDriveTarget {
    fn kind(&self) -> &'static str {
        "google_drive"
    }
    fn target_key(&self) -> String {
        self.key.clone()
    }
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        validate_prefix(prefix)?;
        let op = if prefix.ends_with('/') {
            "contains"
        } else {
            "="
        };
        let query = format!("trashed = false and name {op} '{prefix}'");
        let fields = format!("nextPageToken,files({FIELDS})");
        let mut entries = Vec::new();
        let mut metadata = None;
        let mut token = None::<String>;
        let mut seen = HashSet::new();
        let mut count = 0usize;
        loop {
            let mut req = self.client.get(format!("{}/files", self.api)).query(&[
                ("spaces", "appDataFolder"),
                ("q", &query),
                ("fields", &fields),
                ("pageSize", "1000"),
            ]);
            if let Some(t) = token {
                req = req.query(&[("pageToken", t)])
            }
            let page: Page =
                serde_json::from_slice(&bounded(self.send(req).await?, 4 * 1024 * 1024).await?)
                    .map_err(|_| REMOTE)?;
            count = count.checked_add(page.files.len()).ok_or_else(invalid)?;
            if count > MAX_REMOTE_LIST_ENTRIES {
                return Err(invalid());
            }
            for f in page.files {
                let name = f.get("name").and_then(|v| v.as_str()).ok_or(REMOTE)?;
                if !(if prefix.ends_with('/') {
                    name.starts_with(prefix)
                } else {
                    name == prefix
                }) {
                    continue;
                }
                if prefix == META {
                    // An in-flight initializer may not have a checksum yet.
                    // Detect duplicate names across pages before parsing file fields.
                    if metadata.replace(f).is_some() {
                        return Err(CONFLICT);
                    }
                    continue;
                }
                entries.push(
                    serde_json::from_value::<FileInfo>(f)
                        .map_err(|_| REMOTE)?
                        .entry()?,
                );
            }
            let Some(next) = page.next_page_token else {
                break;
            };
            if seen.len() >= MAX_REMOTE_LIST_ENTRIES || !seen.insert(next.clone()) {
                return Err(REMOTE);
            }
            token = Some(next)
        }
        if let Some(file) = metadata {
            entries.push(
                serde_json::from_value::<FileInfo>(file)
                    .map_err(|_| REMOTE)?
                    .entry()?,
            );
        }
        Ok(entries)
    }
    async fn get_bytes(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        let id = self.find(name).await?.ok_or(REMOTE)?;
        self.get_bytes_by_id(name, &id, max).await
    }
    async fn get_bytes_by_id(&self, name: &str, id: &str, max: usize) -> Result<Vec<u8>> {
        let cap = limit(name)?.min(max);
        let url = format!("{}/files/{}?alt=media", self.api, safe_id(id)?);
        bounded(self.send(self.client.get(url)).await?, cap).await
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String> {
        if name == META {
            return Err(CONFLICT);
        }
        let id = self.find(name).await?;
        self.upload(name, data, id).await
    }
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>> {
        if self.find(name).await?.is_some() {
            return Ok(None);
        }
        self.upload(name, data, None).await.map(Some)
    }
    async fn delete(&self, name: &str) -> Result<()> {
        if let Some(id) = self.find(name).await? {
            self.delete_by_id(name, &id).await?
        }
        Ok(())
    }
    async fn delete_by_id(&self, name: &str, id: &str) -> Result<()> {
        limit(name)?;
        if name == META {
            return Err(CONFLICT);
        }
        self.send(
            self.client
                .delete(format!("{}/files/{}", self.api, safe_id(id)?)),
        )
        .await?;
        Ok(())
    }
}
