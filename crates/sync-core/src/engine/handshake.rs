use super::*;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Meta {
    format_version: u16,
    key_generation_id: String,
    key_fingerprint: String,
    kdf: String,
    kdf_memory_kib: u32,
    kdf_iterations: u32,
    kdf_parallelism: u32,
    kdf_salt_b64: String,
    key_check_b64: String,
}
const WRONG: StoryCoreError = Domain("SYNC_PASSPHRASE_MISMATCH");
const CHECK: &[u8] = b"sandcastle-e2ee-v1";
fn aad(id: &str) -> String {
    format!("sandcastle-e2ee-v1:1:keycheck:{META}:{id}")
}
impl Meta {
    async fn create(ctx: &Context, cfg: &Config) -> Result<(Self, Keys)> {
        let salt = crypto::salt_b64();
        let keys = crypto::sync_keys(
            ctx.passphrase(cfg)?,
            salt.clone(),
            crypto::MEMORY,
            crypto::ITERATIONS,
            crypto::PARALLELISM,
        )
        .await?;
        let id = new_id();
        let check = keys.seal(Kind::KeyCheck, aad(&id).as_bytes(), CHECK)?;
        Ok((
            Self {
                format_version: 1,
                key_generation_id: id,
                key_fingerprint: keys.fingerprint.clone(),
                kdf: "argon2id".into(),
                kdf_memory_kib: crypto::MEMORY,
                kdf_iterations: crypto::ITERATIONS,
                kdf_parallelism: crypto::PARALLELISM,
                kdf_salt_b64: salt,
                key_check_b64: STANDARD.encode(check),
            },
            keys,
        ))
    }
    async fn verify(&self, ctx: &Context, cfg: &Config) -> Result<Keys> {
        if self.format_version != 1
            || self.kdf != "argon2id"
            || self.key_generation_id.trim().is_empty()
        {
            return Err(Domain("SYNC_CRYPTO_POLICY_VIOLATION"));
        }
        let keys = crypto::sync_keys(
            ctx.passphrase(cfg)?,
            self.kdf_salt_b64.clone(),
            self.kdf_memory_kib,
            self.kdf_iterations,
            self.kdf_parallelism,
        )
        .await?;
        let check = STANDARD.decode(&self.key_check_b64).map_err(|_| WRONG)?;
        if keys
            .open(
                Kind::KeyCheck,
                aad(&self.key_generation_id).as_bytes(),
                &check,
            )
            .map_err(|_| WRONG)?
            != CHECK
            || keys.fingerprint != self.key_fingerprint
        {
            return Err(WRONG);
        }
        Ok(keys)
    }
}
async fn persist(
    ctx: &Context,
    cfg: &Config,
    meta: Meta,
    keys: Keys,
    version: String,
) -> Result<Pin> {
    let check = cfg.clone();
    ctx.db.execute_control_write(move|tx|{
        check.check(tx)?;
        if tx.execute("INSERT INTO sync_target_state(target_key,key_generation_id,active_meta_version_tag,kdf_salt_b64,key_fingerprint,updated_at)
            VALUES(?,?,?,?,?,?) ON CONFLICT(target_key) DO UPDATE SET active_meta_version_tag=excluded.active_meta_version_tag,updated_at=excluded.updated_at
            WHERE key_generation_id=excluded.key_generation_id AND kdf_salt_b64=excluded.kdf_salt_b64 AND key_fingerprint=excluded.key_fingerprint",
            params![check.target_key,meta.key_generation_id,version,meta.kdf_salt_b64,keys.fingerprint,now_ms()])?!=1{return Err(Domain("SYNC_REKEY_NOT_SUPPORTED"))}
        Ok(Pin{keys,generation:meta.key_generation_id,version})
    }).await
}

pub(super) async fn open(
    ctx: &Context,
    cfg: &Config,
    target: &dyn SyncTarget,
    initialize: bool,
    auth: &mut Option<impl Future<Output = Result<()>>>,
) -> Result<Pin> {
    let mut entries = target.list(META).await?;
    if entries.len() > 1 {
        return Err(CONFLICT);
    }
    let key = cfg.target_key.clone();
    let pinned=ctx.db.execute_read(move|tx|Ok(tx.query_row("SELECT key_generation_id,kdf_salt_b64,key_fingerprint FROM sync_target_state WHERE target_key=?",[key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?)).await?;
    if entries.is_empty() {
        if pinned.is_some() {
            return Err(Domain("SYNC_META_MISSING"));
        }
        if !initialize {
            return Err(Domain("SYNC_REMOTE_NOT_INITIALIZED"));
        }
        let (meta, keys) = Meta::create(ctx, cfg).await?;
        let bytes = serde_json::to_vec(&meta).map_err(|_| invalid())?;
        authorize(auth).await?;
        if let Some(version) = target.put_bytes_if_absent(META, &bytes).await? {
            if target.kind() == "google_drive" {
                let check = target.list(META).await?;
                if check.len() != 1 || check[0].version_tag != version {
                    return Err(CONFLICT);
                }
            }
            return persist(ctx, cfg, meta, keys, version).await;
        }
        // The losing initializer must authenticate the winner's metadata.
        entries = target.list(META).await?;
    }
    if entries.len() != 1 {
        return Err(CONFLICT);
    }
    let entry = &entries[0];
    let bytes = read_entry(target, entry, target::MAX_META_BYTES).await?;
    let meta: Meta = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    crypto::validate_kdf(
        &meta.kdf_salt_b64,
        meta.kdf_memory_kib,
        meta.kdf_iterations,
        meta.kdf_parallelism,
    )?;
    if pinned.is_some_and(|(id, salt, fp)| {
        id != meta.key_generation_id || salt != meta.kdf_salt_b64 || fp != meta.key_fingerprint
    }) {
        return Err(Domain("SYNC_REKEY_NOT_SUPPORTED"));
    }
    let keys = meta.verify(ctx, cfg).await?;
    persist(ctx, cfg, meta, keys, entry.version_tag.clone()).await
}
