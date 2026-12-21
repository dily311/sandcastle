use super::*;

impl Run<'_> {
    async fn snapshot(&self) -> Result<SyncBundleV1> {
        let (mut domain, mut required_blobs) = self
            .ctx
            .db
            .execute_read(|tx| Ok((merge::snapshot(tx)?, Blob::all(tx)?)))
            .await?;
        let mut chunks = Vec::new();
        for (hash, bytes) in domain.split_chunks()? {
            let chunk = Blob {
                sha256: hash,
                mime_type: ANCESTRY.into(),
                byte_len: bytes.len(),
                created_at: 0,
            };
            chunk.validate()?;
            if chunk.load(&self.ctx.data_dir).is_err() {
                blobs::stage(&self.ctx.data_dir, &chunk.sha256, &bytes)?;
            }
            chunks.push(chunk);
        }
        if !chunks.is_empty() {
            let registered = self
                .ctx
                .db
                .execute_write(move |tx| {
                    for chunk in &chunks {
                        chunk.register(tx)?
                    }
                    Ok(chunks)
                })
                .await?;
            required_blobs.extend(registered);
            required_blobs.sort_by(|a, b| a.sha256.cmp(&b.sha256));
            required_blobs.dedup_by(|a, b| a.sha256 == b.sha256);
        }
        for blob in &required_blobs {
            blob.validate()?;
            if !blobs::verify_present(&self.ctx.data_dir, &blob.sha256, blob.byte_len)? {
                return Err(Domain("BLOB_NOT_FOUND"));
            }
        }
        let mut bundle = SyncBundleV1 {
            format_version: 1,
            device_id: self.prepared.cfg.device_id.clone(),
            device_generation: 0,
            key_generation_id: self.pin.generation.clone(),
            key_fingerprint: self.pin.keys.fingerprint.clone(),
            exported_at_ms: now_ms(),
            logical_digest: String::new(),
            required_blobs,
            domain,
        };
        bundle.logical_digest = bundle.digest()?;
        Ok(bundle)
    }
    async fn push_blobs(
        &mut self,
        blobs: &[Blob],
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<()> {
        if blobs.is_empty() {
            return Ok(());
        }
        let key = self.target.target_key();
        let generation = self.pin.generation.clone();
        let evidence=self.ctx.db.execute_read(move|tx|{
            let mut stmt=tx.prepare("SELECT sha256,remote_version_tag FROM sync_remote_blobs WHERE target_key=? AND key_generation_id=?")?;
            let rows=stmt.query_map((key,generation),|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<HashMap<_,_>>>()?)
        }).await?;
        let mut live = HashMap::new();
        for entry in self.target.list("blobs/").await? {
            if live.insert(entry.name, entry.version_tag).is_some() {
                return Err(REMOTE);
            }
        }
        let mut checked = false;
        for blob in blobs {
            let hash = blob.sha256.clone();
            let name = format!("blobs/{hash}");
            if live
                .get(&name)
                .is_some_and(|v| Some(v) == evidence.get(&hash))
            {
                continue;
            }
            self.usage.blob(blob.byte_len)?;
            if !checked {
                self.barrier().await?;
                checked = true
            }
            let plain = blob.load(&self.ctx.data_dir)?;
            let data =
                self.pin
                    .keys
                    .seal(Kind::Blob, self.aad("blob", &name).as_bytes(), &plain)?;
            authorize(auth).await?;
            let version = self.target.put_bytes(&name, &data).await?;
            let key = self.target.target_key();
            let generation = self.pin.generation.clone();
            self.ctx.db.execute_control_write(move|tx|{
                tx.execute("INSERT INTO sync_remote_blobs(target_key,key_generation_id,sha256,remote_version_tag,uploaded_at)
                    VALUES(?,?,?,?,?) ON CONFLICT(target_key,key_generation_id,sha256) DO UPDATE SET remote_version_tag=excluded.remote_version_tag,uploaded_at=excluded.uploaded_at",
                    params![key,generation,hash,version,now_ms()])?;
                Ok(())
            }).await?;
            self.prepared.uploaded += 1;
        }
        Ok(())
    }
    pub(super) async fn push(
        &mut self,
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<()> {
        let mut bundle = self.snapshot().await?;
        self.push_blobs(&bundle.required_blobs, auth).await?;
        let name = format!("devices/{}.scsync", bundle.device_id);
        let entries = self.target.list(&name).await?;
        if entries.len() > 1 {
            return Err(REMOTE);
        }
        let live = entries.first().map(|entry| entry.version_tag.clone());
        let key = self.target.target_key();
        let digest = bundle.logical_digest.clone();
        let (prior,skip)=self.ctx.db.execute_read(move|tx|tx.query_row(
            "SELECT local_bundle_generation,confirmed_published_generation=local_bundle_generation AND last_pushed_logical_digest IS ? AND last_pushed_bundle_version_tag=? FROM sync_target_state WHERE target_key=?",
            (digest,live,key),|r|Ok((r.get::<_,i64>(0)?,r.get::<_,Option<bool>>(1)?.unwrap_or(false)))).optional()?.ok_or(CHANGED)).await?;
        if skip {
            return Ok(());
        }
        let next = prior.checked_add(1).ok_or_else(invalid)?;
        bundle.device_generation = next as u64;
        let plain = serde_json::to_vec(&bundle).map_err(|_| invalid())?;
        if plain.len() > MAX_BUNDLE_JSON_BYTES {
            return Err(invalid());
        }
        self.usage.bundle(plain.len())?;
        let data =
            self.pin
                .keys
                .seal(Kind::Bundle, self.aad("bundle", &name).as_bytes(), &plain)?;
        self.barrier().await?;
        authorize(auth).await?;
        let key = self.target.target_key();
        let active = self.pin.version.clone();
        self.ctx.db.execute_control_write(move|tx|{
            if tx.execute("UPDATE sync_target_state SET local_bundle_generation=?,updated_at=? WHERE target_key=? AND active_meta_version_tag=? AND local_bundle_generation=?",params![next,now_ms(),key,active,prior])?!=1{return Err(CHANGED)}
            Ok(())
        }).await?;
        let version = self.target.put_bytes(&name, &data).await?;
        let key = self.target.target_key();
        self.ctx.db.execute_control_write(move|tx|{
            if tx.execute("UPDATE sync_target_state SET confirmed_published_generation=?1,last_pushed_logical_digest=?2,last_pushed_bundle_version_tag=?3,updated_at=?4 WHERE target_key=?5 AND local_bundle_generation=?1",
                params![next,bundle.logical_digest,version,now_ms(),key])?!=1{return Err(CHANGED)}
            Ok(())
        }).await?;
        self.prepared.pushed = Some(sha(&data));
        Ok(())
    }
}
