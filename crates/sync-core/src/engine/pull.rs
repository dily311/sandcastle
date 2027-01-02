use super::*;

pub(super) fn watermark(tx: &Transaction, key: &str, bundle: &SyncBundleV2) -> Result<bool> {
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
    entries.retain(|e| target::device(&e.name) != Some(own));
    entries.sort_by(|a, b| target::device(&a.name).cmp(&target::device(&b.name)));
    if entries.len() > MAX_REMOTE_DEVICES_PER_RUN {
        return Err(TOO_LARGE);
    }
    if entries.windows(2).any(|w| w[0].name == w[1].name) {
        return Err(invalid());
    }
    Ok(entries)
}
impl Run<'_> {
    /// Reads something named by its content.
    async fn fetch(&self, prefix: &str, hash: &str, len: usize) -> Result<(Vec<u8>, String)> {
        let name = format!("{prefix}{hash}");
        let listing = self.listing.get_or_try_init(|| async {
            let mut all = HashMap::<String, Vec<RemoteEntry>>::new();
            for prefix in ["pieces/", "blobs/"] {
                for entry in self.target.list(prefix).await? {
                    all.entry(entry.name.clone()).or_default().push(entry);
                }
            }
            Result::Ok(all)
        });
        let entry = match listing.await?.get(&name).map(Vec::as_slice) {
            None => return Err(MISSING),
            Some([entry]) => entry,
            Some(_) => return Err(INTEGRITY),
        };
        let bytes = self.open(entry, hash, len).await?;
        Ok((bytes, entry.version_tag.clone()))
    }
    pub(super) async fn open(
        &self,
        entry: &RemoteEntry,
        hash: &str,
        len: usize,
    ) -> Result<Vec<u8>> {
        if entry.size != (len + OVERHEAD) as u64 {
            return Err(INTEGRITY);
        }
        let bytes = read_entry(self.target, entry, len + OVERHEAD).await?;
        let plain = self
            .pin
            .keys
            .open(Kind::Blob, self.aad("blob", &entry.name).as_bytes(), &bytes)
            .map_err(|_| INTEGRITY)?;
        if plain.len() != len || sha(&plain) != hash {
            return Err(INTEGRITY);
        }
        Ok(plain)
    }
    async fn fetch_blob(&mut self, blob: &Blob) -> Result<()> {
        let (bytes, version) = self.fetch("blobs/", &blob.sha256, blob.byte_len).await?;
        self.prepared.fetched.push((blob.sha256.clone(), version));
        blobs::stage(&self.ctx.data_dir, &blob.sha256, &bytes)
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
            match self.fetch_blob(blob).await {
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

    async fn download(&mut self, bundle: &SyncBundleV2) -> Result<Received> {
        let mut hashes = HashSet::new();
        let deleted = self.ctx.db.execute_read(story_core::deleted_blobs).await?;
        for blob in &bundle.required_blobs {
            blob.validate()?;
            if !hashes.insert(blob.sha256.as_str()) {
                return Err(invalid());
            }
            if deleted.contains(&blob.sha256)
                || blobs::has_verified(&self.ctx.data_dir, &blob.sha256, blob.byte_len)
            {
                continue;
            }
            self.fetch_blob(blob).await?;
            self.prepared.downloaded += 1;
        }
        let dir = &self.ctx.data_dir;
        for piece in &bundle.pieces {
            if store::get(dir, piece).is_err() {
                let hash = &piece.sha256;
                let (bytes, version) = self.fetch("pieces/", hash, piece.byte_len).await?;
                store::put(dir, &bytes)?;
                self.record(PIECES, hash.clone(), version).await?;
                self.prepared.received += 1;
            }
        }
        let pieces = bundle.pieces.iter().map(|piece| store::get(dir, piece));
        let (domain, memories) = merge::pieces::unpack(pieces)?;
        Ok(Received {
            domain,
            memories: Mutex::new(memories),
        })
    }

    /// Reads and checks what a device says it has.
    pub(super) async fn manifest(&self, entry: &RemoteEntry) -> Result<(SyncBundleV2, String)> {
        let device = target::device(&entry.name).ok_or_else(invalid)?;
        let bytes = read_entry(self.target, entry, MAX_BUNDLE_JSON_BYTES + OVERHEAD).await?;
        let aad = self.aad("bundle", &entry.name);
        let plain = self.pin.keys.open(Kind::Bundle, aad.as_bytes(), &bytes)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Format {
            format_version: u16,
        }
        let format: Format = serde_json::from_slice(&plain).map_err(|_| invalid())?;
        if format.format_version != FORMAT {
            return Err(Domain(if format.format_version < FORMAT {
                "SYNC_OTHER_DEVICE_OUTDATED"
            } else {
                "SYNC_THIS_DEVICE_OUTDATED"
            }));
        }
        let bundle: SyncBundleV2 = serde_json::from_slice(&plain).map_err(|_| invalid())?;
        if bundle.device_id != device
            || bundle.device_generation == 0
            || bundle.key_generation_id != self.pin.generation
            || bundle.key_fingerprint != self.pin.keys.fingerprint
            || bundle.logical_digest != bundle.digest()?
            || bundle.database_id.trim().is_empty()
            || bundle.restore_generation < 1
            || bundle
                .pieces
                .iter()
                .any(|p| !blobs::valid_hash(&p.sha256) || p.byte_len > target::MAX_PIECE_BYTES)
        {
            return Err(invalid());
        }
        Ok((bundle, sha(&bytes)))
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
            let (bundle, hash) = self.manifest(&entry).await?;
            // No cancellation point between authentication and actor admission.
            // Once admitted, the control write survives a dropped worker future.
            let key = self.target.target_key();
            let (bundle, skip) = self
                .ctx
                .db
                .execute_control_write(move |tx| {
                    let skip = watermark(tx, &key, &bundle)?;
                    Ok((bundle, skip))
                })
                .await?;
            let received = match skip {
                true => None,
                false => Some(self.download(&bundle).await?),
            };
            self.prepared.staged.push(Staged {
                bundle,
                hash,
                received,
            });
        }
        self.tidy().await
    }

    /// Drops pieces that no device lists any more, here and on the remote.
    async fn tidy(&mut self) -> Result<()> {
        let listed = self.prepared.staged.iter().flat_map(|s| {
            let retired = s.bundle.retired.iter();
            retired.chain(s.bundle.pieces.iter().map(|p| &p.sha256))
        });
        let listed: HashSet<_> = listed.cloned().collect();
        // Another device will list the same ones once it has what is here.
        if self.prepared.mode == "full" {
            let wanted = listed.union(&self.own).cloned().collect();
            store::keep_only(&self.ctx.data_dir, &wanted)?;
        }
        for hash in std::mem::take(&mut self.garbage) {
            if !listed.contains(&hash) {
                self.target.delete(&format!("pieces/{hash}")).await?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
#[test]
fn too_many_devices_are_refused() {
    let entries = (0..65)
        .map(|n| RemoteEntry {
            name: format!("devices/{n}.scsync"),
            size: 0,
            version_tag: String::new(),
            remote_id: None,
            created_time: None,
        })
        .collect();
    assert_eq!(
        peers(entries, "local").unwrap_err().code(),
        "SYNC_TOO_LARGE"
    );
}
