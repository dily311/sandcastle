use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, Store};

/// Default Zone 1 compression roll thresholds (configurable per provider / user policy).
pub const DEFAULT_COMPRESS_TURN_THRESHOLD: usize = 30; // 25..=40 turns
pub const DEFAULT_COMPRESS_TOKEN_THRESHOLD: u32 = 10_000; // 8k..=12k tokens
pub const DEFAULT_COMPRESS_CONTEXT_RATIO: f64 = 0.65; // 65..=70%

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressionPolicy {
    pub min_uncompressed_turns: usize,
    pub min_uncompressed_tokens: u32,
    pub max_context_ratio: f64,
}

impl Default for CompressionPolicy {
    fn default() -> Self {
        Self {
            min_uncompressed_turns: DEFAULT_COMPRESS_TURN_THRESHOLD,
            min_uncompressed_tokens: DEFAULT_COMPRESS_TOKEN_THRESHOLD,
            max_context_ratio: DEFAULT_COMPRESS_CONTEXT_RATIO,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheEpochState {
    pub epoch: u64,
    pub compressed_through_seq: i64,
    pub last_break_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheDiagnosticsRecord {
    pub story_id: String,
    pub task_id: Option<String>,
    pub epoch: u64,
    pub prefix_hash: String,
    pub prefix_tokens: u32,
    pub dynamic_tokens: u32,
    pub actual_cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub break_reason: Option<String>,
    pub created_at: i64,
}

/// Deterministic 128-bit FNV-1a hash over Zone 1 prefix bytes (zero external crypto deps).
pub fn prefix_hash_bytes(zone1_bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for &b in zone1_bytes {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(b);
    }
    format!("{h1:016x}{h2:016x}")
}

/// Decides whether Zone 1 should roll a new compression epoch.
/// Separating memory extraction from Zone 1 rolling keeps the prompt cache prefix alive longer.
pub fn should_roll_zone1_compression(
    uncompressed_turns: usize,
    uncompressed_tokens: u32,
    used_tokens: u32,
    limit_tokens: u32,
    policy: CompressionPolicy,
) -> bool {
    if uncompressed_turns >= policy.min_uncompressed_turns {
        return true;
    }
    if uncompressed_tokens >= policy.min_uncompressed_tokens {
        return true;
    }
    if limit_tokens > 0 && limit_tokens < u32::MAX {
        let ratio = f64::from(used_tokens) / f64::from(limit_tokens);
        if ratio >= policy.max_context_ratio {
            return true;
        }
    }
    false
}

impl Store {
    pub fn cache_epoch_state(&self, story_id: &str) -> Result<CacheEpochState> {
        let row = self
            .0
            .query_row(
                "SELECT cache_epoch, cache_compressed_through_seq, cache_break_reason
                 FROM story WHERE id = ?1 AND purged = 0",
                [story_id],
                |r| {
                    Ok(CacheEpochState {
                        epoch: r.get::<_, i64>(0)?.max(1) as u64,
                        compressed_through_seq: r.get(1)?,
                        last_break_reason: r.get(2)?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::MissingStory)?;
        Ok(row)
    }

    /// Increments `cache_epoch` inside an existing write transaction.
    /// ONLY called when Zone 1 prefix validity actually breaks (edit, delete, hide, swipe,
    /// witness/presence change, or explicit Zone 1 compression roll).
    pub(crate) fn bump_cache_epoch_tx(tx: &Transaction<'_>, story_id: &str, reason: &str) -> Result<()> {
        tx.execute(
            "UPDATE story SET cache_epoch = cache_epoch + 1, cache_break_reason = ?1 WHERE id = ?2 AND purged = 0",
            params![reason, story_id],
        )?;
        Ok(())
    }

    pub fn bump_cache_epoch(&mut self, story_id: &str, reason: &str) -> Result<CacheEpochState> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::bump_cache_epoch_tx(&tx, story_id, reason)?;
        tx.commit()?;
        self.cache_epoch_state(story_id)
    }

    /// Rolls Zone 1 compression forward to `through_seq`, bumping `cache_epoch` once.
    /// Never triggered automatically on thread switch or memory extraction alone.
    pub fn advance_cache_compression(&mut self, story_id: &str, through_seq: i64) -> Result<CacheEpochState> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE story
             SET cache_compressed_through_seq = max(cache_compressed_through_seq, ?1),
                 cache_epoch = cache_epoch + 1,
                 cache_break_reason = 'compression_rolled'
             WHERE id = ?2 AND purged = 0",
            params![through_seq, story_id],
        )?;
        tx.commit()?;
        self.cache_epoch_state(story_id)
    }

    pub fn record_cache_diagnostics(&mut self, rec: &CacheDiagnosticsRecord) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO cache_diagnostics(
                story_id, task_id, epoch, prefix_hash, prefix_tokens, dynamic_tokens,
                actual_cached_tokens, cache_write_tokens, break_reason
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                rec.story_id,
                rec.task_id,
                rec.epoch as i64,
                rec.prefix_hash,
                i64::from(rec.prefix_tokens),
                i64::from(rec.dynamic_tokens),
                rec.actual_cached_tokens.map(i64::from),
                rec.cache_write_tokens.map(i64::from),
                rec.break_reason,
            ],
        )?;
        // Keep last 50 diagnostics rows per story.
        tx.execute(
            "DELETE FROM cache_diagnostics
             WHERE story_id = ?1
               AND id <= coalesce((SELECT id FROM cache_diagnostics WHERE story_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET 50), 0)",
            [&rec.story_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn recent_cache_diagnostics(&self, story_id: &str, limit: usize) -> Result<Vec<CacheDiagnosticsRecord>> {
        let mut stmt = self.0.prepare(
            "SELECT story_id, task_id, epoch, prefix_hash, prefix_tokens, dynamic_tokens,
                    actual_cached_tokens, cache_write_tokens, break_reason, created_at
             FROM cache_diagnostics
             WHERE story_id = ?1
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![story_id, limit as i64], |r| {
                Ok(CacheDiagnosticsRecord {
                    story_id: r.get(0)?,
                    task_id: r.get(1)?,
                    epoch: r.get::<_, i64>(2)?.max(1) as u64,
                    prefix_hash: r.get(3)?,
                    prefix_tokens: r.get::<_, i64>(4)?.max(0) as u32,
                    dynamic_tokens: r.get::<_, i64>(5)?.max(0) as u32,
                    actual_cached_tokens: r.get::<_, Option<i64>>(6)?.map(|v| v.max(0) as u32),
                    cache_write_tokens: r.get::<_, Option<i64>>(7)?.map(|v| v.max(0) as u32),
                    break_reason: r.get(8)?,
                    created_at: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, store, NOW};

    #[test]
    fn d3_cache_epoch_bumps_only_on_edit_delete_presence_or_compression_not_append_or_date_change() -> Result<()> {
        let mut db = store()?;
        db.add_person("c", "character", "Charlie")?;
        db.create_scene_story(
            &crate::StoryInfo {
                pinned: false,
                id: "s".into(),
                title: "S".into(),
                persona: Some("a".into()),
                people: vec!["b".into(), "c".into()],
                preset: None,
                profile: None,
            },
            NOW,
        )?;
        assert_eq!(db.cache_epoch_state("s")?.epoch, 1);

        // Normal appends, clock driver/date advance, short-term note updates, and episode extraction DO NOT bump epoch!
        db.set_clock_driver("s", crate::ClockDriver::Manual, NOW)?;
        let s1 = db.append("s", message("hello", &["a", "b", "c"]))?;
        db.next_day("s", NOW, &["a", "b", "c"])?;
        db.upsert_short_term_note("s", "intent", "k1", "zone2 note", "active", Some(s1), None, false)?;
        db.record_episode("s", s1, s1, "2026-12-01", "Ep", "Summary", &[], &["a", "b", "c"], "h1", false)?;
        assert_eq!(
            db.cache_epoch_state("s")?.epoch,
            1,
            "normal append, date advance, Zone 2 note, and episode extraction must NOT bump cache_epoch"
        );

        // Edit bumps epoch (+1 -> 2).
        db.edit("s", s1, "edited hello")?;
        let st = db.cache_epoch_state("s")?;
        assert_eq!(st.epoch, 2);
        assert_eq!(st.last_break_reason.as_deref(), Some("event_edited"));

        // Delete bumps epoch (+1 -> 3).
        let s2 = db.append("s", message("to delete", &["a", "b", "c"]))?;
        db.delete("s", s2)?;
        let st = db.cache_epoch_state("s")?;
        assert_eq!(st.epoch, 3);
        assert_eq!(st.last_break_reason.as_deref(), Some("event_deleted"));

        // Presence (witness) change bumps epoch (+1 -> 4); idempotent same presence does NOT!
        db.set_presence("s", &["b".into()], NOW)?;
        let st = db.cache_epoch_state("s")?;
        assert_eq!(st.epoch, 4);
        assert_eq!(st.last_break_reason.as_deref(), Some("presence_changed"));

        db.set_presence("s", &["b".into()], NOW)?;
        assert_eq!(db.cache_epoch_state("s")?.epoch, 4, "unchanged presence must not bump epoch");

        // Compression roll bumps epoch (+1 -> 5) and advances compressed_through_seq.
        let st = db.advance_cache_compression("s", s2)?;
        assert_eq!(st.epoch, 5);
        assert_eq!(st.compressed_through_seq, s2);
        assert_eq!(st.last_break_reason.as_deref(), Some("compression_rolled"));
        Ok(())
    }

    #[test]
    fn compression_roll_policy_respects_configurable_thresholds() {
        let policy = CompressionPolicy::default();
        assert!(!should_roll_zone1_compression(10, 2_000, 3_000, 10_000, policy));
        assert!(should_roll_zone1_compression(30, 2_000, 3_000, 10_000, policy));
        assert!(should_roll_zone1_compression(10, 10_000, 3_000, 10_000, policy));
        assert!(should_roll_zone1_compression(10, 2_000, 6_500, 10_000, policy));
    }
}
