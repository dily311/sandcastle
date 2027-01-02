use super::*;

/// Something named by its content.
struct Upload {
    hash: String,
    len: usize,
}
#[derive(Default)]
struct Remote {
    whole: HashSet<String>,
    unsure: HashMap<String, RemoteEntry>,
}
impl Run<'_> {
    /// What lies whole on the remote, and what lies there otherwise. It is whole when this device
    /// put or read it and nobody has changed it since.
    async fn remote(&self, prefix: &str, table: &'static str) -> Result<Remote> {
        let key = self.target.target_key();
        let generation = self.pin.generation.clone();
        let evidence = self
            .ctx
            .db
            .execute_read(move |tx| {
                let mut stmt = tx.prepare(&format!("SELECT sha256,remote_version_tag FROM {table} WHERE target_key=? AND key_generation_id=?"))?;
                let rows = stmt.query_map((key, generation), |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
            })
            .await?;
        let mut remote = Remote::default();
        for entry in self.target.list(prefix).await? {
            let hash = entry.name.trim_start_matches(prefix).to_owned();
            if evidence.get(&hash) == Some(&entry.version_tag) {
                remote.whole.insert(hash);
            } else if remote.unsure.insert(hash, entry).is_some() {
                return Err(REMOTE);
            }
        }
        Ok(remote)
    }
    pub(super) async fn record(
        &self,
        table: &'static str,
        hash: String,
        version: String,
    ) -> Result<()> {
        let key = self.target.target_key();
        let generation = self.pin.generation.clone();
        self.ctx
            .db
            .execute_control_write(move |tx| {
                evidence(tx, table, &key, &generation, &hash, &version)
            })
            .await
    }
    async fn upload(
        &mut self,
        prefix: &str,
        table: &'static str,
        items: Vec<Upload>,
        unsure: HashMap<String, RemoteEntry>,
        load: impl Fn(&Upload) -> Result<Vec<u8>>,
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<u32> {
        if items.is_empty() {
            return Ok(0);
        }
        self.barrier().await?;
        let mut sent = 0;
        for item in items {
            let name = format!("{prefix}{}", item.hash);
            // Another device had the same and was faster.
            if let Some(entry) = unsure.get(&item.hash) {
                match self.open(entry, &item.hash, item.len).await {
                    Ok(_) => {
                        self.record(table, item.hash, entry.version_tag.clone())
                            .await?;
                        continue;
                    }
                    Err(e) if e.code() == INTEGRITY.code() => {}
                    Err(e) => return Err(e),
                }
            }
            let plain = load(&item)?;
            let aad = self.aad("blob", &name);
            let data = self.pin.keys.seal(Kind::Blob, aad.as_bytes(), &plain)?;
            authorize(auth).await?;
            let version = self.target.put_bytes(&name, &data).await?;
            self.record(table, item.hash, version).await?;
            sent += 1;
        }
        Ok(sent)
    }
    async fn push_blobs(
        &mut self,
        blobs: &[Blob],
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<()> {
        if blobs.is_empty() {
            return Ok(());
        }
        let Remote { whole, unsure } = self.remote("blobs/", BLOBS).await?;
        let missing = blobs.iter().filter(|b| !whole.contains(&b.sha256));
        let missing = missing
            .map(|b| Upload {
                hash: b.sha256.clone(),
                len: b.byte_len,
            })
            .collect();
        let dir = self.ctx.data_dir.clone();
        let load = move |item: &Upload| {
            let bytes = blobs::read(&dir, &item.hash)?;
            if bytes.len() != item.len {
                return Err(INTEGRITY);
            }
            Ok(bytes)
        };
        self.prepared.uploaded = self
            .upload("blobs/", BLOBS, missing, unsure, load, auth)
            .await?;
        Ok(())
    }
    /// Cuts everything here into pieces and uploads those the remote does not have.
    async fn push_pieces(
        &mut self,
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<Vec<Piece>> {
        let Remote { whole, unsure } = self.remote("pieces/", PIECES).await?;
        let dir = self.ctx.data_dir.clone();
        let (pieces, missing) = self
            .ctx
            .db
            .execute_read(move |tx| {
                let mut pieces = Vec::<Piece>::new();
                let mut missing = Vec::<Piece>::new();
                merge::pieces::pack(tx, |bytes| {
                    if bytes.len() > target::MAX_PIECE_BYTES {
                        return Err(TOO_LARGE);
                    }
                    let hash = sha(&bytes);
                    let piece = if whole.contains(&hash) {
                        Piece {
                            sha256: hash,
                            byte_len: bytes.len(),
                        }
                    } else {
                        let piece = store::put(&dir, &bytes)?;
                        missing.push(piece.clone());
                        piece
                    };
                    pieces.push(piece);
                    Ok(())
                })?;
                Ok((pieces, missing))
            })
            .await?;
        let dir = self.ctx.data_dir.clone();
        let load = move |item: &Upload| {
            store::get(
                &dir,
                &Piece {
                    sha256: item.hash.clone(),
                    byte_len: item.len,
                },
            )
        };
        let missing = missing
            .into_iter()
            .map(|p| Upload {
                hash: p.sha256,
                len: p.byte_len,
            })
            .collect();
        self.prepared.sent = self
            .upload("pieces/", PIECES, missing, unsure, load, auth)
            .await?;
        Ok(pieces)
    }
    pub(super) async fn push(
        &mut self,
        auth: &mut Option<impl Future<Output = Result<()>>>,
    ) -> Result<()> {
        let required_blobs = self.repair().await?;
        self.push_blobs(&required_blobs, auth).await?;
        let pieces = self.push_pieces(auth).await?;
        self.own = pieces.iter().map(|p| p.sha256.clone()).collect();
        let (database_id, restore_generation) = self
            .ctx
            .db
            .execute_read(|tx| {
                Ok(tx.query_row(
                    "SELECT database_id,restore_generation FROM story_meta WHERE id=1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .await?;
        let mut bundle = SyncBundleV2 {
            format_version: FORMAT,
            device_id: self.prepared.cfg.device_id.clone(),
            device_generation: 0,
            database_id,
            restore_generation,
            key_generation_id: self.pin.generation.clone(),
            key_fingerprint: self.pin.keys.fingerprint.clone(),
            exported_at_ms: now_ms(),
            logical_digest: String::new(),
            required_blobs,
            pieces,
            retired: vec![],
        };
        bundle.logical_digest = bundle.digest()?;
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
        // Another device may be reading the last version, so what it had stays for one more turn.
        if let Some(entry) = entries.first() {
            if let Ok((last, _)) = self.manifest(entry).await {
                let used: HashSet<_> = bundle.pieces.iter().map(|p| p.sha256.clone()).collect();
                let unused = |hash: &String| !used.contains(hash);
                let dropped = last.pieces.into_iter().map(|p| p.sha256);
                bundle.retired = dropped.filter(unused).collect();
                self.garbage = last.retired.into_iter().filter(unused).collect();
                if self.prepared.mode != "full" {
                    bundle.retired.append(&mut self.garbage);
                }
                self.garbage.retain(|hash| !bundle.retired.contains(hash));
            }
        }
        let next = prior.checked_add(1).ok_or_else(invalid)?;
        bundle.device_generation = next as u64;
        let plain = serde_json::to_vec(&bundle).map_err(|_| invalid())?;
        if plain.len() > MAX_BUNDLE_JSON_BYTES {
            return Err(TOO_LARGE);
        }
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
/// Notes that this version on the remote is whole.
pub(super) fn evidence(
    tx: &Transaction,
    table: &str,
    key: &str,
    generation: &str,
    hash: &str,
    version: &str,
) -> Result<()> {
    let (field, at) = match table {
        BLOBS => (",uploaded_at", format!(",{}", now_ms())),
        _ => ("", String::new()),
    };
    tx.execute(
        &format!("INSERT OR REPLACE INTO {table}(target_key,key_generation_id,sha256,remote_version_tag{field}) VALUES(?,?,?,?{at})"),
        params![key, generation, hash, version],
    )?;
    Ok(())
}
