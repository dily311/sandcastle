//! The provider is called only by the owner of a newly committed claim.
//! Recovery can settle or attach, but has no access to a provider.
use super::*;
use crate::outline::Reader;
use p::BudgetLedger;
use s::{
    rusqlite::{params, OptionalExtension},
    StoryTransaction as Tx,
    WriteClass::BillingSettlement,
};

const CONFLICT: s::StoryCoreError = Domain("IDEMPOTENCY_CONFLICT");
fn changed(n: usize) -> s::Result<()> {
    if n == 1 {
        Ok(())
    } else {
        Err(CONFLICT)
    }
}

fn existing(tx: &Tx<'_>, id: &str, fingerprint: &str) -> s::Result<Option<ImageGenerateResultV1>> {
    let found = tx
        .query_row(
            "SELECT input_fingerprint,status,result_json FROM pending_image_results WHERE request_id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
        )
        .optional()?;
    let Some((hash, status, json)) = found else { return Ok(None) };
    if hash != fingerprint {
        return Err(CONFLICT);
    }
    match status.as_str() {
        "attached" => Ok(Some(serde_json::from_str(&json.ok_or(s::INVALID)?).map_err(|_| s::INVALID)?)),
        "in_flight" | "pending_attach" => Err(Domain("IMAGE_REQUEST_IN_FLIGHT")),
        "uncertain" => Err(Domain("IMAGE_REQUEST_UNCERTAIN")),
        "failed" => Err(Domain("IMAGE_REQUEST_FAILED")),
        _ => Err(s::INVALID),
    }
}

fn visible_anchor(tx: &Tx<'_>, story: &str, seq: i64) -> s::Result<s::EventRecord> {
    let e = s::authorize_event_access(tx, story, seq)?;
    if e.deleted || e.purged || s::BOOKKEEPING.contains(&e.kind.as_str()) || !Reader::of(tx, story)?.sees_fields(&e.channel, &e.audience_ids) {
        return Err(s::EVENT_NOT_FOUND);
    }
    Ok(e)
}

#[derive(Clone)]
struct Claim {
    id: String,
    key: String,
    guard: Guard,
}

impl Claim {
    fn fail(&self, tx: &Tx<'_>, uncertain: bool, code: &str) -> s::Result<()> {
        fail_in_flight(tx, &self.id, uncertain, code)
    }
    async fn dispatch(&self, store: &StoryStore) -> s::Result<()> {
        let claim = self.clone();
        let settings = store.settings.clone();
        let allowed = store
            .db
            .execute_control_write_with_class(BillingSettlement, move |tx| {
                if !settings.get().media.image.enabled || claim.guard.check(tx).is_err() {
                    BudgetLedger::finish(tx, &claim.key, "released", None, Utc::now()).map_err(provider_error)?;
                    claim.fail(tx, false, "PRE_DISPATCH_DENIED")?;
                    return Ok(false);
                }
                changed(tx.execute(
                    "UPDATE pending_image_results SET dispatched_at=?1,updated_at=?1
                WHERE request_id=?2 AND status='in_flight' AND dispatched_at IS NULL",
                    (s::now_ms(), claim.id),
                )?)?;
                Ok(true)
            })
            .await?;
        if allowed {
            Ok(())
        } else {
            Err(Domain("PRE_DISPATCH_DENIED"))
        }
    }
}

fn fail_in_flight(tx: &Tx<'_>, id: &str, uncertain: bool, code: &str) -> s::Result<()> {
    let status = if uncertain { "uncertain" } else { "failed" };
    changed(tx.execute(
        "UPDATE pending_image_results SET status=?,error_code=?,updated_at=? WHERE request_id=? AND status='in_flight'",
        (status, code, s::now_ms(), id),
    )?)
}

pub async fn draw(store: &StoryStore, input: ImageGenerateInputV1) -> s::Result<ImageGenerateResultV1> {
    draw_using(store, input, |chosen, request| {
        let client = client(store, chosen)?;
        Ok(async move { client.image(&request, &Default::default()).await.map(|m| (m.bytes, m.usage)) })
    })
    .await
}

pub(super) async fn draw_using<F: Future<Output = Reply<Vec<u8>>>>(
    store: &StoryStore,
    input: ImageGenerateInputV1,
    provider: impl FnOnce(&Chosen, p::ImageRequest) -> s::Result<F>,
) -> s::Result<ImageGenerateResultV1> {
    let id = input.request_id.clone().unwrap_or_else(s::new_id);
    if id.trim().is_empty() || id.len() > 256 {
        return Err(s::INVALID);
    }
    // Fingerprint the submitted values, never a randomly chosen seed or mutable defaults.
    let fingerprint = sha(&[&serde_json::to_string(&input).map_err(|_| s::INVALID)?]);
    let (lookup, hash) = (id.clone(), fingerprint.clone());
    if let Some(cached) = store.db.execute_read(move |tx| existing(tx, &lookup, &hash)).await? {
        return Ok(cached);
    }
    let settings = store.settings.get().media;
    let prompt = input.prompt.trim().to_owned();
    let (width, height) = (input.width.unwrap_or(settings.image_width), input.height.unwrap_or(settings.image_height));
    if prompt.is_empty() || !(64..=4096).contains(&width) || !(64..=4096).contains(&height) {
        return Err(s::INVALID);
    }
    let fence = crate::ipc::fence(input.expected_visibility_epoch, input.expected_restore_generation).map_err(|e| Domain(code_of(&e.code)))?;
    let (story, seq) = match (input.story_id, input.after_seq) {
        (Some(id), Some(seq)) => (Some(id), Some(seq.parse::<i64>().map_err(|_| s::INVALID)?)),
        (None, None) => (None, None),
        _ => return Err(s::INVALID),
    };
    let scope = story.clone();
    let guard = store.db.execute_read(move |tx| Guard::pinned(tx, fence, scope.as_deref())).await?;
    let chosen = choose(store, &settings.image).await?;
    let seed = input.seed.unwrap_or_else(|| uuid::Uuid::new_v4().as_u128() as u32);
    let request = p::ImageRequest {
        model: chosen.model.clone(),
        prompt: match settings.image_style.trim() {
            "" => prompt.clone(),
            style => format!("{prompt}, {style}"),
        },
        negative: input.negative.unwrap_or(settings.image_negative),
        width,
        height,
        seed,
    };
    let estimate = p::estimate_image(&chosen.pricing, &request).map_err(provider_error)?;
    let call = provider(&chosen, request)?;
    let profile = chosen.profile.id;
    let settings = store.settings.clone();
    let claim = store
        .db
        .execute_control_write_with_class(BillingSettlement, move |tx| {
            if let Some(cached) = existing(tx, &id, &fingerprint)? {
                return Ok(Err(cached));
            }
            if !settings.get().media.image.enabled {
                return Err(DISABLED);
            }
            guard.check(tx)?;
            let anchor = story.as_deref().zip(seq).map(|(story, seq)| visible_anchor(tx, story, seq)).transpose()?;
            let persona = guard.story.as_ref().and_then(|(_, p)| p.as_deref());
            let generation = guard.fence.restore_generation.ok_or(s::INVALID)?;
            let key = format!("img:{generation}:{id}");
            let now = s::now_ms();
            tx.execute(
                "INSERT INTO pending_image_results(request_id,ledger_key,input_fingerprint,status,prompt,story_id,anchor_seq,
                    anchor_event_uid,anchor_event_rev,anchor_at_ms,visibility_epoch,restore_generation,persona_id,created_at,updated_at)
                    VALUES(?,?,?,'in_flight',?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id,
                    key,
                    fingerprint,
                    prompt,
                    story,
                    seq,
                    anchor.as_ref().map(|a| &a.uid),
                    anchor.as_ref().map(|a| a.rev),
                    anchor.as_ref().map(|a| a.at_ms),
                    guard.fence.visibility_epoch,
                    generation,
                    persona,
                    now,
                    now
                ],
            )?;
            BudgetLedger::reserve(tx, &profile, &key, "utility", estimate, Utc::now()).map_err(provider_error)?;
            Ok(Ok(Claim { id, key, guard }))
        })
        .await?;
    let claim = match claim {
        Ok(c) => c,
        Err(cached) => return Ok(cached),
    };
    // Waiting for a provider slot cannot hold a transaction or bypass the second consent check.
    #[cfg(test)]
    if let Some(check) = &store.gate.checkpoint {
        check("image_claimed");
    }
    let permit = CALLS.acquire().await.map_err(|_| s::StoryCoreError::Unavailable)?;
    claim.dispatch(store).await?;
    let reply = call.await;
    drop(permit);
    let (bytes, usage) = match reply {
        Ok(ok) => ok,
        Err(err) => {
            let uncertain = err.billing_certainty != p::BillingCertainty::DefinitivelyUnbilled;
            let error = provider_error(err.error);
            let code = error.code();
            store
                .db
                .execute_control_write_with_class(BillingSettlement, move |tx| {
                    BudgetLedger::finish(tx, &claim.key, if uncertain { "unresolved" } else { "released" }, None, Utc::now()).map_err(provider_error)?;
                    claim.fail(tx, uncertain, code)
                })
                .await?;
            return Err(error);
        }
    };
    let amount = usage.and_then(|u| chosen.pricing.settle(&u).ok()).unwrap_or(estimate);
    let dir = store.data_dir.clone();
    let staged = tokio::task::spawn_blocking(move || {
        let bytes = unwrap_picture(bytes)?;
        let (mime, _) = tavern::image_type(&bytes).ok_or(s::INVALID)?;
        Blob::stage(&dir, mime, &bytes)
    })
    .await
    .ok()
    .and_then(Result::ok);
    let id = claim.id.clone();
    let success = store
        .db
        .execute_control_write_with_class(BillingSettlement, move |tx| {
            BudgetLedger::finish_with_usage(tx, &claim.key, "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)?;
            let Some(blob) = staged else {
                claim.fail(tx, false, "IMAGE_STAGE_FAILED")?;
                return Ok(false);
            };
            changed(tx.execute(
                "UPDATE pending_image_results SET status='pending_attach',blob_sha256=?,mime_type=?,byte_len=?,seed=?,updated_at=?
            WHERE request_id=? AND status='in_flight' AND dispatched_at IS NOT NULL",
                params![blob.sha256, blob.mime_type, blob.byte_len as i64, seed, s::now_ms(), claim.id],
            )?)?;
            Ok(true)
        })
        .await?;
    if !success {
        return Err(Domain("IMAGE_STAGE_FAILED"));
    }
    if store.android_write_gate.is_active() {
        return Err(Domain("IMAGE_REQUEST_IN_FLIGHT"));
    }
    attach(store, id).await
}

struct PendingImage {
    id: String,
    story: Option<String>,
    persona: Option<String>,
    fence: s::VisibilityFence,
    seq: Option<i64>,
    uid: Option<String>,
    rev: Option<i64>,
    at: Option<i64>,
    prompt: String,
    blob: Blob,
    seed: u32,
}
impl PendingImage {
    fn load(tx: &Tx<'_>, id: &str) -> s::Result<Option<Self>> {
        Ok(tx
            .query_row(
                "SELECT * FROM pending_image_results WHERE request_id=? AND status='pending_attach'",
                [id],
                |r| {
                    Ok(Self {
                        id: id.into(),
                        story: r.get("story_id")?,
                        persona: r.get("persona_id")?,
                        fence: s::VisibilityFence {
                            visibility_epoch: r.get("visibility_epoch")?,
                            restore_generation: r.get("restore_generation")?,
                        },
                        seq: r.get("anchor_seq")?,
                        uid: r.get("anchor_event_uid")?,
                        rev: r.get("anchor_event_rev")?,
                        at: r.get("anchor_at_ms")?,
                        prompt: r.get("prompt")?,
                        blob: Blob {
                            in_trash: false,
                            sha256: r.get("blob_sha256")?,
                            mime_type: r.get("mime_type")?,
                            byte_len: r.get::<_, u32>("byte_len")? as usize,
                            created_at: r.get("updated_at")?,
                        },
                        seed: r.get("seed")?,
                    })
                },
            )
            .optional()?)
    }
    fn anchor(&self, tx: &Tx<'_>) -> s::Result<Option<s::EventRecord>> {
        match (&self.story, self.seq) {
            (None, None) => Ok(None),
            (Some(story), Some(seq)) => {
                match self.persona.as_deref() {
                    Some(persona) => s::authorize_viewer(tx, story, persona)?,
                    None if s::story(tx, story)?.persona_id.is_some() => return Err(s::INVALID),
                    None => {}
                }
                let e = visible_anchor(tx, story, seq)?;
                if Some(&e.uid) != self.uid.as_ref() || Some(e.rev) != self.rev || self.at.is_none() {
                    return Err(s::EVENT_NOT_FOUND);
                }
                Ok(Some(e))
            }
            _ => Err(s::INVALID),
        }
    }
    fn reject(&self, tx: &Tx<'_>, code: &'static str) -> s::Result<AttachOutcome> {
        changed(tx.execute(
            "UPDATE pending_image_results SET status='failed',error_code=?,updated_at=? WHERE request_id=? AND status='pending_attach'",
            (code, s::now_ms(), &self.id),
        )?)?;
        // Domain rejection is committed. Only infrastructure errors roll back Tx 2.
        Ok(AttachOutcome::Failed(code))
    }
}
enum AttachOutcome {
    Attached(ImageGenerateResultV1),
    Failed(&'static str),
}
fn attach_pending_image_tx(tx: &Tx<'_>, row: PendingImage, dir: &Path) -> s::Result<AttachOutcome> {
    if row.fence != s::VisibilityFence::capture(tx)? {
        return row.reject(tx, "STALE_VISIBILITY_EPOCH");
    }
    let anchor = match row.anchor(tx) {
        Ok(anchor) => anchor,
        Err(Domain(_)) => return row.reject(tx, "STALE_ANCHOR"),
        Err(e) => return Err(e),
    };
    let blob = &row.blob;
    sync_core::blobs::read_exact_registered(dir, &blob.sha256, blob.byte_len as u64).map_err(|_| Domain("IMAGE_STAGE_FAILED"))?;
    blob.register(tx)?;
    let event_seq = if let (Some(story), Some(anchor)) = (row.story, anchor) {
        if anchor.channel == "scene" || (anchor.channel.starts_with("notice:") && anchor.audience_ids.is_empty()) {
            s::grant_blob(tx, &blob.sha256, "story_public", Some(&story), None, &[])?;
        } else {
            s::grant_blob(tx, &blob.sha256, "audience", Some(&story), Some(&anchor.channel), &anchor.audience_ids)?;
        }
        let meta = serde_json::json!({"blobSha256":blob.sha256,"afterSeq":anchor.seq.to_string()});
        Some(
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: story,
                    uid: None,
                    channel: ILLUSTRATIONS.into(),
                    kind: ILLUSTRATION.into(),
                    audience_ids: row.persona.iter().cloned().collect(),
                    actor_id: row.persona,
                    place: None,
                    body: row.prompt,
                    at_ms: row.at,
                    meta_json: Some(meta.to_string()),
                },
            )?
            .seq,
        )
    } else {
        s::grant_blob(tx, &blob.sha256, "global", None, None, &[])?;
        None
    };
    let result = ImageGenerateResultV1 {
        blob_sha256: blob.sha256.clone(),
        mime_type: blob.mime_type.clone(),
        byte_len: blob.byte_len as u32,
        seed: row.seed,
        event_seq: event_seq.map(|s| s.to_string()),
    };
    let json = serde_json::to_string(&result).map_err(|_| s::INVALID)?;
    changed(tx.execute(
        "UPDATE pending_image_results SET status='attached',event_seq=?,result_json=?,updated_at=? WHERE request_id=? AND status='pending_attach'",
        (event_seq, json, s::now_ms(), row.id),
    )?)?;
    Ok(AttachOutcome::Attached(result))
}

async fn attach(store: &StoryStore, id: String) -> s::Result<ImageGenerateResultV1> {
    let dir = store.data_dir.clone();
    let outcome = store
        .db
        .execute_control_write(move |tx| {
            if let Some(row) = PendingImage::load(tx, &id)? {
                return attach_pending_image_tx(tx, row, &dir);
            }
            // A simultaneous release may already have attached this request.
            let json: Option<String> = tx
                .query_row(
                    "SELECT result_json FROM pending_image_results WHERE request_id=? AND status='attached'",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(AttachOutcome::Attached(
                serde_json::from_str(&json.ok_or(Domain("IMAGE_REQUEST_FAILED"))?).map_err(|_| s::INVALID)?,
            ))
        })
        .await?;
    match outcome {
        AttachOutcome::Attached(result) => Ok(result),
        AttachOutcome::Failed(code) => Err(Domain(code)),
    }
}

/// Startup only. A dispatched request can never be assumed unbilled.
pub async fn reconcile_in_flight_on_startup(store: &StoryStore) -> s::Result<()> {
    store
        .db
        .execute_control_write_with_class(BillingSettlement, |tx| {
            let mut st = tx.prepare("SELECT request_id,ledger_key,dispatched_at IS NULL FROM pending_image_results WHERE status='in_flight'")?;
            let rows = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?)))?
                .collect::<s::rusqlite::Result<Vec<_>>>()?;
            for (id, key, unsent) in rows {
                BudgetLedger::reconcile_if_reserved(tx, &key, unsent, Utc::now()).map_err(provider_error)?;
                fail_in_flight(tx, &id, !unsent, if unsent { "IMAGE_REQUEST_FAILED" } else { "IMAGE_REQUEST_UNCERTAIN" })?;
            }
            Ok(())
        })
        .await?;
    resume_pending_attachments(store).await
}

/// Live provider calls can coexist with a gate release. Never reconcile their reservations here.
pub async fn resume_pending_attachments(store: &StoryStore) -> s::Result<()> {
    let store = store.operation().await;
    let ids = store
        .db
        .execute_control_read(|tx| {
            let mut st = tx.prepare("SELECT request_id FROM pending_image_results WHERE status='pending_attach' ORDER BY updated_at,request_id")?;
            let ids = st.query_map([], |r| r.get::<_, String>(0))?.collect::<s::rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })
        .await?;
    for id in ids {
        if store.android_write_gate.is_active() {
            break;
        }
        // A single unavailable file must not block recovery of independent paid results.
        let _ = attach(&store, id).await;
    }
    Ok(())
}
