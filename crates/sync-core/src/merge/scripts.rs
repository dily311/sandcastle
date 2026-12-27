//! What schema 18 adds to a sync: who may see which picture, the clock a branch started from,
//! and that a purged story or item never comes back.
use super::*;
use sc::ClockState;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub(super) struct BlobGrant {
    visibility_scope: String,
    story_id: Option<String>,
    channel: Option<String>,
    audience_ids_json: String,
    sha256: String,
    scope_key: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Baseline {
    story_id: String,
    baseline_clock_json: String,
    source_event_uid: String,
    created_at: i64,
}
impl Baseline {
    fn rank(&self) -> (&str, &str) {
        (&self.source_event_uid, &self.baseline_clock_json)
    }
}

pub(super) fn snapshot(tx: &Transaction<'_>, d: &mut Domain) -> Result<()> {
    if !sc::user_scripts_installed(tx)? {
        return Ok(());
    }
    let mut st = tx.prepare(
        "SELECT visibility_scope,story_id,channel,audience_ids_json,sha256,scope_key FROM blob_visibility ORDER BY sha256,scope_key",
    )?;
    d.blob_visibility = st
        .query_map([], |r| {
            Ok(BlobGrant {
                visibility_scope: r.get(0)?,
                story_id: r.get(1)?,
                channel: r.get(2)?,
                audience_ids_json: r.get(3)?,
                sha256: r.get(4)?,
                scope_key: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut st = tx.prepare(
        "SELECT story_id,baseline_clock_json,source_event_uid,created_at FROM branch_clock_baselines ORDER BY story_id",
    )?;
    d.branch_clock_baselines = st
        .query_map([], |r| {
            Ok(Baseline {
                story_id: r.get(0)?,
                baseline_clock_json: r.get(1)?,
                source_event_uid: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(())
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn validate(d: &Domain) -> Result<()> {
    for g in &d.blob_visibility {
        let audience: Vec<String> =
            serde_json::from_str(&g.audience_ids_json).map_err(|_| invalid())?;
        let global = matches!(g.visibility_scope.as_str(), "global" | "legacy_restricted");
        if !is_hash(&g.sha256)
            || g.scope_key.trim().is_empty()
            || !matches!(
                g.visibility_scope.as_str(),
                "global" | "story_public" | "audience" | "legacy_restricted"
            )
            || global != g.story_id.is_none()
            || g.story_id.as_deref().is_some_and(|s| d.story(s).is_none())
            || audience.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(invalid());
        }
    }
    let mut seen = HashSet::new();
    for b in &d.branch_clock_baselines {
        let clock: Value = serde_json::from_str(&b.baseline_clock_json).map_err(|_| invalid())?;
        if ClockState::parse(&clock).is_none()
            || b.source_event_uid.trim().is_empty()
            || d.story(&b.story_id).is_none()
            || !seen.insert(&b.story_id)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn alive(tx: &Transaction<'_>, story: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM story WHERE id=? AND purged=0")?
        .exists([story])?)
}

pub(super) fn save_baseline(
    tx: &Transaction<'_>,
    story: &str,
    clock: &Value,
    source: &str,
    created_at: i64,
) -> Result<()> {
    let incoming = Baseline {
        story_id: story.into(),
        baseline_clock_json: clock.to_string(),
        source_event_uid: source.into(),
        created_at,
    };
    let old: Option<Baseline> = tx
        .query_row(
            "SELECT story_id,baseline_clock_json,source_event_uid,created_at FROM branch_clock_baselines WHERE story_id=?",
            [story],
            |r| {
                Ok(Baseline {
                    story_id: r.get(0)?,
                    baseline_clock_json: r.get(1)?,
                    source_event_uid: r.get(2)?,
                    created_at: r.get(3)?,
                })
            },
        )
        .optional()?;
    match old {
        Some(old) if old.rank() <= incoming.rank() => {
            if incoming.created_at < old.created_at && old.rank() == incoming.rank() {
                tx.execute(
                    "UPDATE branch_clock_baselines SET created_at=? WHERE story_id=?",
                    params![incoming.created_at, story],
                )?;
            }
        }
        _ => {
            tx.execute(
                "INSERT INTO branch_clock_baselines VALUES(?1,?2,?3,?4) ON CONFLICT(story_id) DO UPDATE SET
                 baseline_clock_json=?2,source_event_uid=?3,created_at=min(created_at,?4)",
                params![
                    story,
                    incoming.baseline_clock_json,
                    incoming.source_event_uid,
                    incoming.created_at
                ],
            )?;
        }
    }
    Ok(())
}

impl Merge<'_, '_> {
    /// Rows of the same picture and place keep the smaller description, so every device agrees.
    pub(super) fn grants(&mut self) -> Result<()> {
        let tx = self.tx;
        for g in &self.domain.blob_visibility {
            if let Some(story) = &g.story_id {
                if !alive(tx, story)? {
                    continue;
                }
            }
            let old: Option<BlobGrant> = tx
                .query_row(
                    "SELECT visibility_scope,story_id,channel,audience_ids_json,sha256,scope_key FROM blob_visibility WHERE sha256=? AND scope_key=?",
                    [&g.sha256, &g.scope_key],
                    |r| {
                        Ok(BlobGrant {
                            visibility_scope: r.get(0)?,
                            story_id: r.get(1)?,
                            channel: r.get(2)?,
                            audience_ids_json: r.get(3)?,
                            sha256: r.get(4)?,
                            scope_key: r.get(5)?,
                        })
                    },
                )
                .optional()?;
            if old.as_ref().is_some_and(|old| old <= g) {
                continue;
            }
            tx.execute(
                "INSERT OR REPLACE INTO blob_visibility(sha256,scope_key,visibility_scope,story_id,channel,audience_ids_json) VALUES(?,?,?,?,?,?)",
                params![g.sha256, g.scope_key, g.visibility_scope, g.story_id, g.channel, g.audience_ids_json],
            )?;
        }
        for b in &self.domain.branch_clock_baselines {
            if !alive(tx, &b.story_id)? {
                continue;
            }
            let clock: Value =
                serde_json::from_str(&b.baseline_clock_json).map_err(|_| invalid())?;
            save_baseline(tx, &b.story_id, &clock, &b.source_event_uid, b.created_at)?;
        }
        Ok(())
    }

    /// A purged story leaves nothing that could be restored or brought back by another device.
    pub(super) fn settle_purged(&mut self) -> Result<()> {
        let tx = self.tx;
        let mut st = tx.prepare(
            "SELECT i.id,coalesce(i.deleted_at,s.deleted_at,0) FROM library_items i JOIN story s ON s.id=i.scope_id
             WHERE i.scope='story' AND s.purged=1 AND i.purged=0",
        )?;
        let items = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, at) in items {
            sc::scrub_library_item(tx, &id, at, at)?;
            tx.execute(
                "UPDATE sync_entity_provenance SET provenance_device_id='merge',updated_at=0,deleted_at=?2
                 WHERE entity_kind='library_item' AND entity_id=?1",
                params![id, at],
            )?;
            sc::refresh_entity_hashes(tx, "library_items", Some(&id))?;
        }
        let purged = tx
            .prepare("SELECT id FROM story WHERE purged=1")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in purged {
            sc::forget_purged_story(tx, &id)?;
        }
        Ok(())
    }

    /// Sets a story's clock, and the clock a branch starts from, without making it look like an
    /// edit of this device: who wrote the story last stays as it was.
    fn settle_clock(
        &self,
        story: &str,
        clock: &ClockState,
        initial: Option<&ClockState>,
    ) -> Result<()> {
        let tx = self.tx;
        let before: Option<(String, i64)> = tx
            .query_row(
                "SELECT provenance_device_id,updated_at FROM sync_entity_provenance WHERE entity_kind='story' AND entity_id=?",
                [story],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let mut changed = sc::apply_clock(tx, story, clock)?;
        if let Some(initial) = initial {
            let has: bool = tx.query_row(
                "SELECT json_type(meta_json,'$.initialClockSnapshot') IS NOT NULL FROM story WHERE id=?",
                [story],
                |r| r.get(0),
            )?;
            if !has {
                sc::set_initial_clock(tx, story, initial)?;
                changed = true;
            }
        }
        if changed {
            if let Some((device, at)) = before {
                tx.execute(
                    "UPDATE sync_entity_provenance SET provenance_device_id=?2,updated_at=?3 WHERE entity_kind='story' AND entity_id=?1",
                    params![story, device, at],
                )?;
            }
            sc::refresh_entity_hashes(tx, "story", Some(story))?;
        }
        Ok(())
    }

    /// Clocks come from checkpoints alone. A story with none keeps the clock it has.
    pub(super) fn settle_clocks(&mut self) -> Result<()> {
        let tx = self.tx;
        let mut done = HashSet::new();
        for (target, f, k) in std::mem::take(&mut self.splits) {
            if !alive(tx, &target)? || !alive(tx, &f)? {
                continue;
            }
            if !sc::has_clock_checkpoints(tx, &target, Some((&f, k)))? {
                continue;
            }
            let tip = sc::tip_seq_including_deleted(tx, &target)?;
            let found = sc::reconstruct_branch_clock(tx, &target, tip, Some((&f, k)))?;
            if let Some((clock, source)) = found {
                if let sc::ClockSource::Divergence(uid) = &source {
                    save_baseline(tx, &target, &clock.to_json(), uid, 0)?;
                    let f_tip = sc::tip_seq_including_deleted(tx, &f)?;
                    let own = sc::reconstruct_branch_clock(tx, &f, f_tip, None)?;
                    let f_clock = own.map_or_else(|| clock.clone(), |o| o.0);
                    self.settle_clock(&f, &f_clock, Some(&clock))?;
                } else {
                    let f_tip = sc::tip_seq_including_deleted(tx, &f)?;
                    if let Some((f_clock, f_source)) =
                        sc::reconstruct_branch_clock(tx, &f, f_tip, Some((&target, k)))?
                    {
                        if let sc::ClockSource::Divergence(uid) = &f_source {
                            save_baseline(tx, &target, &f_clock.to_json(), uid, 0)?;
                            self.settle_clock(&f, &f_clock, Some(&f_clock))?;
                        } else {
                            self.settle_clock(&f, &f_clock, None)?;
                        }
                    }
                }
                self.settle_clock(&target, &clock, None)?;
            }
            done.insert(target);
            done.insert(f);
        }
        let mut touched: Vec<&String> = self.touched.iter().collect();
        touched.sort();
        for id in touched {
            if done.contains(id) || !alive(tx, id)? || !sc::has_clock_checkpoints(tx, id, None)? {
                continue;
            }
            let tip = sc::tip_seq_including_deleted(tx, id)?;
            if let Some((clock, _)) = sc::reconstruct_branch_clock(tx, id, tip, None)? {
                self.settle_clock(id, &clock, None)?;
            }
        }
        Ok(())
    }
}
