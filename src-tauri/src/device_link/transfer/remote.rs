use super::*;
use crate::app_settings::AppSettingsPatchV1;
use reqwest::{Client, Method, RequestBuilder, Response};
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const INTERRUPTED: Error = Error::Local("LINK_INTERRUPTED");

pub(super) struct Remote {
    client: Client,
    url: String,
    token: String,
}

impl Remote {
    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/{}", self.url, path))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(1800))
    }
    fn session(&self, method: Method, path: &str, id: &str) -> RequestBuilder {
        self.request(method, path).query(&[("sessionId", id)])
    }
}

async fn send(req: RequestBuilder) -> Result<Response> {
    let response = req.send().await.map_err(|_| INTERRUPTED)?;
    if !response.status().is_success() {
        return Err(Error::Http(response.status().as_u16()));
    }
    Ok(response)
}

async fn json<T: DeserializeOwned>(req: RequestBuilder) -> Result<T> {
    let mut r = send(req).await?;
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| INTERRUPTED)? {
        if body.len() + chunk.len() > CHUNK {
            return Err(INVALID);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| INVALID)
}

impl DeviceLinkManager {
    pub(super) async fn remote(&self, id: &str) -> Result<(Remote, String)> {
        let (h, token) = self.credentials(id).await?;
        if !link_core::policy::check_transfer_access(h.role, PeerKind::App) {
            return Err(Error::Http(403));
        }
        let client = client::pinned(identity::decode_spki_hex(&h.spki_sha256_hex)?)?;
        let ips = network::addresses(&strings(&h.addresses))?;
        let (ip, ping): (_, LinkPingV1) = client::request(&ips, h.port, |url| client.get(format!("{url}/ping")).bearer_auth(&token)).await?;
        if ping.spki_sha256 != h.spki_sha256_hex || ping.peer_kind != LinkPeerKindV1::App || ping.role != h.role.into() {
            return Err(INVALID);
        }
        Ok((
            Remote {
                client,
                url: format!("https://{}/link/v1/transfer", SocketAddr::new(ip, h.port)),
                token,
            },
            h.host_name,
        ))
    }

    pub(crate) async fn start_transfer(&self, id: &str, options: Option<LinkDownloadV1>) -> Result<String> {
        let t = self.transfer()?.clone();
        let direction = if let Some(ref input) = options {
            check_mode(input.mode, input.confirm_replace)?;
            Direction::DownloadToClient
        } else {
            Direction::UploadToHost
        };
        let (remote, name) = self.remote(id).await?;
        let _control = self.control().await?;
        if !read::<Clients>(&self.dir, CLIENTS_FILE)?.hosts.iter().any(|h| h.host_id == id) {
            return Err(INVALID);
        }
        let existing = guard(&t.sessions)
            .values()
            .find(|s| !s.local_host && s.peer_id == id && s.direction == direction && !s.terminal())
            .cloned();
        let s = match existing {
            Some(s) => s,
            None => t.create(false, id, &name, direction)?,
        };
        {
            let mut p = s.state();
            if p.running {
                return Err(CONFLICT);
            }
            p.running = true;
            p.error = None;
        }
        let local = s.id.to_string();
        tokio::spawn(async move {
            let result = if let Some(options) = options {
                t.download(&s, &remote, options).await
            } else {
                t.upload(&s, &remote).await
            };
            if let Err(e) = result {
                let (remote_id, finalizing) = {
                    let p = s.state();
                    (p.remote_id.clone(), p.restored && p.stage == Stage::Finalizing)
                };
                let resumable = (finalizing && s.active().is_ok()) || (matches!(e, Error::Local("LINK_INTERRUPTED")) && remote_id.is_some());
                if resumable && !s.terminal() {
                    s.state().error = Some(e.to_string());
                } else {
                    let abort = !s.terminal() || s.state().stage == Stage::Failed;
                    s.fail(e);
                    if let Some(id) = remote_id.filter(|_| abort) {
                        let _ = send(remote.session(Method::DELETE, "session", &id)).await;
                    }
                }
            }
            s.state().running = false;
        });
        Ok(local)
    }

    pub(crate) async fn cancel_transfer(&self, id: &str) -> Result<()> {
        let s = self.transfer()?.session(id)?;
        s.cancel()?;
        let remote_id = s.state().remote_id.clone();
        if let Some(remote_id) = remote_id {
            let (remote, _) = self.remote(&s.peer_id).await?;
            send(remote.session(Method::DELETE, "session", &remote_id)).await?;
        }
        Ok(())
    }

    pub(crate) async fn transfer_keys(&self, id: &str, ids: Vec<String>, upload: bool) -> Result<()> {
        let t = self.transfer()?;
        let s = t.session(id)?;
        if s.local_host || s.state().stage != Stage::Committed || upload != (s.direction == Direction::UploadToHost) || *s.stop.borrow() {
            return Err(CONFLICT);
        }
        let (remote, _) = self.remote(&s.peer_id).await?;
        if upload {
            let entries = t.export_keys(ids).await?;
            if *s.stop.borrow() {
                return Err(CONFLICT);
            }
            let body = SecretsUploadBody {
                session_id: s.remote_id()?,
                entries,
            };
            let _: SecretsGrantSummary = json(remote.request(Method::POST, "secrets/upload").json(&body)).await?;
            Ok(())
        } else {
            let asked = t.ask(ids).await?;
            t.fetch_keys(&s, &remote, asked).await
        }
    }
}

impl Session {
    fn remote_id(&self) -> Result<String> {
        self.state().remote_id.clone().ok_or(CONFLICT)
    }
    fn active(&self) -> Result<()> {
        if *self.stop.borrow() || now() >= self.expires {
            Err(CONFLICT)
        } else {
            Ok(())
        }
    }
}

impl Transfers {
    async fn download(&self, s: &Arc<Session>, remote: &Remote, input: LinkDownloadV1) -> Result<()> {
        if s.state().stage == Stage::Preparing {
            let out: TransferSessionResponse = json(remote.request(Method::POST, "session")).await?;
            let id = out.session_id;
            if let Err(e) = s.receive(self, out.manifest, out.passphrase, Some(id.clone())) {
                let _ = send(remote.session(Method::DELETE, "session", &id)).await;
                return Err(e);
            }
        }
        let id = s.remote_id()?;
        if s.state().stage == Stage::Receiving {
            let etag = format!("\"{}\"", s.state().manifest.archive_sha256);
            self.receive_range(s, remote, &id, &etag).await?;
        }
        let finalizing = input.transfer_settings || input.transfer_secrets;
        if !s.state().restored {
            {
                let mut p = s.state();
                if p.stage != Stage::Verified {
                    return Err(CONFLICT);
                }
                p.stage = Stage::Approved;
            }
            self.restore(s, input.mode, input.confirm_replace, finalizing).await?;
        } else if s.state().stage != Stage::Finalizing {
            return Err(CONFLICT);
        }
        s.state().error = None;
        send(remote.session(Method::POST, "complete", &id)).await?;
        if input.transfer_settings {
            let v = json(remote.request(Method::GET, "settings")).await?;
            s.active()?;
            self.apply_settings(v).await?;
        }
        if input.transfer_secrets {
            // Only what this restore brought without a key, as it stood when the restore committed.
            let keyless = s.state().keyless.clone().ok_or(CONFLICT)?;
            if !keyless.is_empty() {
                self.fetch_keys(s, remote, keyless).await?;
            }
        }
        let mut p = s.state();
        if p.stage != Stage::Finalizing && finalizing {
            return Err(CONFLICT);
        }
        p.stage = Stage::Committed;
        Ok(())
    }

    pub(super) async fn receive_range(&self, s: &Arc<Session>, remote: &Remote, id: &str, etag: &str) -> Result<()> {
        let OffsetResponse {
            committed_offset: mut offset,
            expected_len: len,
            ..
        } = s.offset();
        let mut cancel = s.stop.subscribe();
        let mut response = send(
            remote
                .session(Method::GET, "archive", id)
                .header("range", format!("bytes={offset}-"))
                .header("if-range", etag),
        )
        .await?;
        match response.status().as_u16() {
            200 => {
                offset = 0;
                s.append(0, Default::default(), true).await?;
            }
            206 if response
                .headers()
                .get("content-range")
                .is_some_and(|v| v == format!("bytes {offset}-{}/{len}", len - 1).as_str())
                && response.headers().get("etag").is_some_and(|v| v == etag) => {}
            _ => return Err(INVALID),
        }
        if response.content_length() != Some(len - offset) {
            return Err(INVALID);
        }
        while offset < len {
            let chunk = tokio::select! {
                biased;
                _=cancel.wait_for(|v|*v)=>return Err(CONFLICT),
                b=response.chunk()=>b.map_err(|_|INTERRUPTED)?.ok_or(INTERRUPTED)?,
            };
            offset = s.append(offset, chunk, false).await?.committed_offset;
        }
        Ok(())
    }

    async fn upload(&self, s: &Arc<Session>, remote: &Remote) -> Result<()> {
        if s.state().stage == Stage::Preparing {
            let out = self.export(s).await?;
            let body = UploadSessionRequest {
                byte_len: out.manifest.byte_len,
                archive_sha256: out.manifest.archive_sha256,
                passphrase: out.passphrase,
            };
            let response: UploadSessionResponse = json(remote.request(Method::POST, "upload-session").json(&body)).await?;
            s.state().remote_id = Some(response.session_id.clone());
            if s.active().is_err() {
                let _ = send(remote.session(Method::DELETE, "session", &response.session_id)).await;
                return Err(CONFLICT);
            }
        }
        let id = s.remote_id()?;
        let mut status: OffsetResponse = json(remote.session(Method::GET, "archive/offset", &id)).await?;
        let len = s.offset().expected_len;
        if status.expected_len != len || status.committed_offset > len {
            return Err(INVALID);
        }
        if status.committed_offset < len {
            let (file, size) = fs_confined::open_external_read(&self.store.data_dir, &s.dir.path(s.id))?;
            if size != len {
                return Err(INVALID);
            }
            let mut file = tokio::fs::File::from_std(file);
            file.seek(SeekFrom::Start(status.committed_offset)).await?;
            while status.committed_offset < len {
                s.active()?;
                let start = status.committed_offset;
                let end = (start + CHUNK as u64).min(len);
                let mut bytes = vec![0; (end - start) as usize];
                file.read_exact(&mut bytes).await?;
                status = json(
                    remote
                        .session(Method::PUT, "archive", &id)
                        .header("content-range", format!("bytes {start}-{}/{len}", end - 1))
                        .body(bytes),
                )
                .await?;
                if status.committed_offset != end || status.expected_len != len {
                    return Err(INVALID);
                }
                s.state().offset = end;
            }
        }
        s.cleanup();
        loop {
            s.active()?;
            {
                let mut p = s.state();
                if p.stage == Stage::Cancelled {
                    return Err(CONFLICT);
                }
                p.offset = len;
                p.stage = status.stage;
            }
            match status.stage {
                Stage::Committed | Stage::Cancelled | Stage::Failed => return Ok(()),
                Stage::AwaitingHostApproval | Stage::Approved | Stage::Restoring | Stage::Finalizing => {}
                _ => return Err(INVALID),
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            status = json(remote.session(Method::GET, "archive/offset", &id)).await?;
        }
    }

    async fn fetch_keys(&self, s: &Arc<Session>, remote: &Remote, asked: secrets::Asked) -> Result<()> {
        s.active()?;
        let body = SecretsRequestBody {
            session_id: s.remote_id()?,
            profile_ids: asked.ids(),
        };
        let pending: SecretsGrantSummary = json(remote.request(Method::POST, "secrets/request").json(&body)).await?;
        if pending.session_id != body.session_id {
            return Err(INVALID);
        }
        let claim = SecretsClaimBody { grant_id: pending.grant_id };
        loop {
            s.active()?;
            match json::<SecretsClaimResponse>(remote.request(Method::POST, "secrets/claim").json(&claim)).await {
                Ok(response) => {
                    if response.entries.iter().any(|e| !body.profile_ids.contains(&e.profile_id)) {
                        return Err(INVALID);
                    }
                    return self.apply(s, response.entries, None, Some(asked)).await;
                }
                Err(Error::Http(409)) => tokio::time::sleep(Duration::from_millis(500)).await,
                Err(e) => return Err(e),
            }
        }
    }

    async fn apply_settings(&self, v: AppSettingsSubset) -> Result<()> {
        let store = self.store.operation().await;
        let id = v.default_profile_id;
        let valid = store
            .db
            .execute_read(move |tx| Ok(id.filter(|id| !id.trim().is_empty() && id.trim() == id && provider_core::profile_metadata(tx, id).is_ok())))
            .await?;
        let patch = AppSettingsPatchV1 {
            // A transfer must preserve this device's own YouTube consent.
            music: None,
            utility_prompts: Some(serde_json::from_value(v.utility_prompts).map_err(|_| INVALID)?),
            memory_auto_extract: Some(v.memory_auto_extract),
            memory_extract_every: Some(v.memory_extract_every),
            memory_model: Some(v.memory_model.map(serde_json::from_value).transpose().map_err(|_| INVALID)?.unwrap_or_default()),
            chapter_recent: Some(v.chapter_recent),
            media: Some(serde_json::from_value(v.media).map_err(|_| INVALID)?),
            story_cards: Some(v.story_cards),
            external_media: Some(v.external_media),
            delete_permanently: Some(v.delete_permanently),
            clear_default_model: Some(valid.is_some() && v.default_model.is_none()),
            default_model: valid.as_ref().and(v.default_model),
            default_profile_id: valid,
            ..Default::default()
        };
        store.settings.update(patch).map_err(|_| Error::Local("LINK_SETTINGS_FAILED"))?;
        Ok(())
    }
}
