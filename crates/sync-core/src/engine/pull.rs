use super::*;

pub(super) fn watermark(tx: &Transaction, key: &str, bundle: &SyncBundleV1) -> Result<bool> {
    let generation = i64::try_from(bundle.device_generation).map_err(|_| invalid())?;
    let peer = (key, &bundle.key_generation_id, &bundle.device_id);
    let highest=tx.query_row("SELECT highest_seen_generation,highest_seen_logical_digest FROM sync_peer_watermarks WHERE target_key=? AND key_generation_id=? AND remote_device_id=?",peer,|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).optional()?;
    if let Some((seen, digest)) = highest {
        if seen > generation {
            return Err(Domain("SYNC_ROLLBACK_DETECTED"));
        }
        if seen == generation && digest != bundle.logical_digest {
            return Err(Domain("SYNC_GENERATION_CONFLICT"));
        }
    }
    tx.execute("INSERT INTO sync_peer_watermarks(target_key,key_generation_id,remote_device_id,highest_seen_generation,highest_seen_logical_digest,updated_at)
        VALUES(?,?,?,?,?,?) ON CONFLICT(target_key,key_generation_id,remote_device_id) DO UPDATE SET highest_seen_generation=excluded.highest_seen_generation,
        highest_seen_logical_digest=excluded.highest_seen_logical_digest,updated_at=excluded.updated_at WHERE excluded.highest_seen_generation>sync_peer_watermarks.highest_seen_generation",
        params![key,bundle.key_generation_id,bundle.device_id,generation,bundle.logical_digest,now_ms()])?;
    Ok(tx.query_row("SELECT applied_logical_digest FROM sync_applied_bundles WHERE target_key=? AND key_generation_id=? AND remote_device_id=?",peer,|r|r.get::<_,String>(0)).optional()?.as_ref()==Some(&bundle.logical_digest))
}

fn peers(mut entries: Vec<RemoteEntry>, own: &str) -> Result<Vec<RemoteEntry>> {
    if entries.len() > target::MAX_REMOTE_LIST_ENTRIES {
        return Err(invalid());
    }
    entries.retain(|e| target::device(&e.name) != Some(own));
    entries.sort_by(|a, b| target::device(&a.name).cmp(&target::device(&b.name)));
    if entries.len() > MAX_REMOTE_DEVICES_PER_RUN
        || entries.windows(2).any(|w| w[0].name == w[1].name)
    {
        return Err(invalid());
    }
    Ok(entries)
}
impl Run<'_> {
    async fn fetch(&mut self, blob: &Blob) -> Result<()> {
        let name = format!("blobs/{}", blob.sha256);
        let entries = self.target.list(&name).await?;
        if entries.is_empty() {
            return Err(MISSING);
        }
        if entries.len() != 1 || entries[0].size != (blob.byte_len + OVERHEAD) as u64 {
            return Err(INTEGRITY);
        }
        self.usage.blob(blob.byte_len)?;
        let bytes = read_entry(self.target, &entries[0], blob.byte_len + OVERHEAD).await?;
        let plain = self
            .pin
            .keys
            .open(Kind::Blob, self.aad("blob", &name).as_bytes(), &bytes)
            .map_err(|_| INTEGRITY)?;
        if plain.len() != blob.byte_len {
            return Err(INTEGRITY);
        }
        blobs::stage(&self.ctx.data_dir, &blob.sha256, &plain)
    }

    /// Brings back files that went missing or broke on this device. Returns the blobs that are
    /// whole. One that is nowhere is left out, so that it does not hold up everything else.
    pub(super) async fn repair(&mut self) -> Result<Vec<Blob>> {
        let mut whole = self.ctx.db.execute_read(Blob::all).await?;
        let mut lost = HashSet::new();
        for blob in &whole {
            blob.validate()?;
            if blobs::has_verified(&self.ctx.data_dir, &blob.sha256, blob.byte_len) {
                continue;
            }
            match self.fetch(blob).await {
                Ok(()) => self.prepared.restored += 1,
                Err(Domain("SYNC_MISSING_BLOB" | "SYNC_BLOB_INTEGRITY_FAILED")) => {
                    lost.insert(blob.sha256.clone());
                }
                Err(err) => return Err(err),
            }
        }
        self.prepared.lost = lost.len() as u32;
        whole.retain(|blob| !lost.contains(&blob.sha256));
        Ok(whole)
    }

    async fn download(&mut self, bundle: &mut SyncBundleV1) -> Result<()> {
        let mut hashes = HashSet::new();
        for blob in &bundle.required_blobs {
            blob.validate()?;
            if !hashes.insert(blob.sha256.as_str()) {
                return Err(invalid());
            }
            if blobs::has_verified(&self.ctx.data_dir, &blob.sha256, blob.byte_len) {
                continue;
            }
            self.fetch(blob).await?;
            self.prepared.downloaded += 1;
        }
        bundle.domain.expand_chunks(|hash| {
            if !hashes.contains(hash) {
                return Err(MISSING);
            }
            blobs::read(&self.ctx.data_dir, hash)
        })?;
        bundle.domain.validate()
    }

    pub(super) async fn pull(&mut self) -> Result<()> {
        // A push has already done this.
        if self.prepared.mode == "pull_only" {
            self.repair().await?;
        }
        let entries = peers(
            self.target.list("devices/").await?,
            &self.prepared.cfg.device_id,
        )?;
        for entry in entries {
            let peer = target::device(&entry.name).ok_or_else(invalid)?;
            let len = usize::try_from(entry.size)
                .ok()
                .and_then(|n| n.checked_sub(OVERHEAD))
                .ok_or_else(invalid)?;
            self.usage.bundle(len)?;
            let bytes = read_entry(self.target, &entry, MAX_BUNDLE_JSON_BYTES + OVERHEAD).await?;
            let plain = self.pin.keys.open(
                Kind::Bundle,
                self.aad("bundle", &entry.name).as_bytes(),
                &bytes,
            )?;
            let bundle: SyncBundleV1 = serde_json::from_slice(&plain).map_err(|_| invalid())?;
            if bundle.format_version != 1
                || bundle.device_id != peer
                || bundle.device_generation == 0
                || bundle.key_generation_id != self.pin.generation
                || bundle.key_fingerprint != self.pin.keys.fingerprint
                || bundle.logical_digest != bundle.digest()?
            {
                return Err(invalid());
            }
            // No cancellation point between authentication and actor admission.
            // Once admitted, the control write survives a dropped worker future.
            let key = self.target.target_key();
            let (mut bundle, skip) = self
                .ctx
                .db
                .execute_control_write(move |tx| {
                    let skip = watermark(tx, &key, &bundle)?;
                    Ok((bundle, skip))
                })
                .await?;
            if !skip {
                self.download(&mut bundle).await?;
            }
            self.prepared.staged.push(Staged {
                bundle,
                hash: sha(&bytes),
                skip,
            });
        }
        Ok(())
    }
}
#[cfg(test)]
#[test]
fn cumulative_limits_are_checked() {
    let entries = (0..65)
        .map(|n| RemoteEntry {
            name: format!("devices/{n}.scsync"),
            size: 0,
            version_tag: String::new(),
            remote_id: None,
            created_time: None,
        })
        .collect();
    assert!(peers(entries, "local").is_err());
    let mut usage = Usage::default();
    for _ in 0..2 {
        usage.bundle(MAX_BUNDLE_JSON_BYTES).unwrap()
    }
    assert!(usage.bundle(1).is_err());
    for _ in 0..8 {
        usage.blob(blobs::MAX_BLOB_BYTES).unwrap()
    }
    assert_eq!(usage.blob(1).unwrap_err().code(), "SYNC_QUOTA_CONTINUE");
    let mut usage = Usage::default();
    for _ in 0..1000 {
        usage.blob(0).unwrap()
    }
    assert_eq!(usage.blob(0).unwrap_err().code(), "SYNC_QUOTA_CONTINUE");
}
