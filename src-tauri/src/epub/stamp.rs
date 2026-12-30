//! Two questions asked while a book is written. The stamp answers cheaply
//! whether anything at all changed. Only the fingerprint decides whether this book did.
use std::sync::atomic::Ordering;

use sha2::{Digest, Sha256};
use story_core::{self as s, StoryTransaction as Tx};

use super::book::{field, Book};
use crate::{app_settings::ReasoningSettingsV1, story_store::StoryStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EpubChangeStamp {
    pub story_meta_revision: i64,
    // Same actor connection, including writes that don't increment story_meta (e.g. cast).
    connection_changes: u64,
    pub blob_grant_epoch: u64,
    pub pending_drafts_epoch: u64,
    pub reasoning_settings_epoch: u64,
}

#[derive(Clone)]
pub(crate) struct Epochs {
    grants: std::sync::Arc<std::sync::atomic::AtomicU64>,
    drafts: std::sync::Arc<std::sync::atomic::AtomicU64>,
    reasoning: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl Epochs {
    pub(crate) fn of(store: &StoryStore) -> Self {
        Self {
            grants: store.blob_grant_epoch.clone(),
            drafts: store.pending_drafts_epoch.clone(),
            reasoning: store.settings.reasoning_settings_epoch.clone(),
        }
    }
    /// Read the counters first: a bump after this point is caught by the next chunk.
    pub(crate) fn stamp(&self, tx: &Tx<'_>) -> s::Result<EpubChangeStamp> {
        let (grants, drafts, reasoning) = (
            self.grants.load(Ordering::SeqCst),
            self.drafts.load(Ordering::SeqCst),
            self.reasoning.load(Ordering::SeqCst),
        );
        Ok(EpubChangeStamp {
            connection_changes: tx.total_changes(),
            story_meta_revision: tx.query_row("SELECT revision FROM story_meta WHERE id=1", [], |r| r.get(0))?,
            blob_grant_epoch: grants,
            pending_drafts_epoch: drafts,
            reasoning_settings_epoch: reasoning,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EpubContentFingerprint {
    pub database_id: String,
    pub story_id: String,
    pub persona_id: Option<String>,
    pub visibility_epoch: Option<i64>,
    pub restore_generation: Option<i64>,
    pub story_meta_digest: String,
    pub cast_digest: String,
    pub blob_grants_digest: String,
    pub pending_drafts_digest: String,
    pub think_settings_digest: String,
    pub selection_digest: String,
}

fn finish(hash: Sha256) -> String {
    format!("{:x}", hash.finalize())
}

pub(crate) fn fingerprint(tx: &Tx<'_>, book: &Book, reasoning: &ReasoningSettingsV1) -> s::Result<EpubContentFingerprint> {
    let story = &book.story;
    let mut meta = Sha256::new();
    let cover = serde_json::from_str::<serde_json::Value>(&story.meta_json)
        .ok()
        .and_then(|m| m["assets"]["backgroundBlobSha256"].as_str().map(str::to_owned))
        .unwrap_or_default();
    for part in [
        story.title.as_str(),
        &story.updated_at_ms.to_string(),
        if s::came_from_phone(story) { "phone" } else { "" },
        &cover,
        &book.tip_seq.to_string(),
    ] {
        field(&mut meta, part);
    }

    let mut cast = Sha256::new();
    let mut members = vec![];
    for member in s::list_cast(tx, &story.id)? {
        let aliases = s::tie_of(&s::person(tx, &member.person_id)?).unwrap_or_default().aliases;
        members.push((member.person_id, member.name, member.kind, aliases.join("\u{1f}")));
    }
    members.sort();
    for (id, name, kind, aliases) in &members {
        for part in [id, name, kind, aliases] {
            field(&mut cast, part);
        }
    }

    let mut grants = Sha256::new();
    let mut hashes: Vec<&str> = book.candidates.iter().map(|c| c.sha256.as_str()).collect();
    hashes.sort_unstable();
    let mut stmt = tx.prepare_cached(
        "SELECT scope_key,visibility_scope,COALESCE(story_id,''),COALESCE(channel,''),audience_ids_json
         FROM blob_visibility WHERE sha256=?1 AND (visibility_scope='global' OR
            (story_id=?2 AND (visibility_scope='story_public' OR
            (visibility_scope='audience' AND channel='scene' AND EXISTS
              (SELECT 1 FROM json_each(audience_ids_json) WHERE value=?3))))) ORDER BY scope_key",
    )?;
    for hash in hashes {
        field(&mut grants, hash);
        let rows = stmt.query_map((hash, &story.id, &story.persona_id), |r| {
            Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])
        })?;
        for row in rows {
            for part in row? {
                field(&mut grants, &part);
            }
        }
    }

    let mut drafts = Sha256::new();
    let mut stmt = tx.prepare_cached(
        "SELECT d.id,d.attempt_id,d.channel,d.content,COALESCE(r.task_id,''),COALESCE(r.outcome_kind,'')
         FROM held_drafts d LEFT JOIN generation_receipts r ON r.held_draft_id=d.id
         WHERE d.story_id=?1 AND d.status='pending'
         UNION ALL
         SELECT task_id,winning_attempt_id,COALESCE(channel,''),result_json,COALESCE(persona_id,''),COALESCE(audience_ids_json,'')
         FROM generation_receipts r WHERE outcome_kind='draft' AND delivered_at IS NULL
         AND json_extract(result_json,'$.storyId')=?1
         AND restore_generation=(SELECT restore_generation FROM story_meta WHERE id=1)
         ORDER BY 1,5",
    )?;
    let rows = stmt.query_map([&story.id], |r| {
        Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?])
    })?;
    for row in rows {
        for part in row? {
            field(&mut drafts, &part);
        }
    }

    let mut think = Sha256::new();
    for (model, format) in &reasoning.formats {
        for part in [model, &format.open, &format.close] {
            field(&mut think, part);
        }
    }

    Ok(EpubContentFingerprint {
        database_id: tx.query_row("SELECT database_id FROM story_meta WHERE id=1", [], |r| r.get(0))?,
        story_id: story.id.clone(),
        persona_id: story.persona_id.clone(),
        visibility_epoch: book.fence.visibility_epoch,
        restore_generation: book.fence.restore_generation,
        story_meta_digest: finish(meta),
        cast_digest: finish(cast),
        blob_grants_digest: finish(grants),
        pending_drafts_digest: finish(drafts),
        think_settings_digest: finish(think),
        selection_digest: book.selection_digest.clone(),
    })
}
