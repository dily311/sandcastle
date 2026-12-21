use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug)]
pub struct Restored {
    pub generation: u64,
    pub auto_forks_created: u32,
    pub people_restored: u32,
    pub stories_restored: u32,
    pub events_restored: u32,
    pub library_items_restored: u32,
    pub memory_items_restored: u32,
    pub blobs_restored: u32,
}

fn generation(tx: &Transaction<'_>) -> Result<u64> {
    Ok(tx.query_row(
        "SELECT restore_generation FROM story_meta WHERE id=1",
        [],
        |r| r.get::<_, i64>(0),
    )? as u64)
}

fn copy(tx: &Transaction<'_>, source: &Connection, table: &str, conflict: &str) -> Result<()> {
    let mut stmt = source.prepare(&format!("SELECT * FROM {table}"))?;
    let n = stmt.column_count();
    let mut insert = tx.prepare(&format!("{} {conflict}", insert_sql(table, n)))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let fields = (0..n)
            .map(|i| row.get::<_, SqlValue>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        insert.execute(params_from_iter(fields))?;
    }
    Ok(())
}

// These are story MVCC revisions, distinct from event.rev and event ancestry.
const REVISIONS: &str = "SELECT created_rev AS rev FROM memory_versions
    UNION SELECT fork_revision FROM story WHERE fork_revision IS NOT NULL
    UNION SELECT created_rev FROM memory_version_edges
    UNION SELECT created_rev FROM memory_invalidations
    UNION SELECT created_rev FROM memory_extraction_spans
    UNION SELECT created_rev FROM memory_extraction_span_invalidations
    ORDER BY rev";

pub fn replace(tx: &Transaction<'_>, archive: Archive) -> Result<Restored> {
    let Archive {
        manifest: m,
        source,
        ..
    } = archive;
    tx.execute_batch("
        DELETE FROM proactive_job_receipts;
        DELETE FROM scheduled_events;
        DELETE FROM memory_job_receipts;
        DELETE FROM generation_receipts;
        DELETE FROM sync_job_receipts;
        DELETE FROM held_draft_dispatches;
        DELETE FROM held_draft_memory_usages;
        DELETE FROM held_drafts;
        DELETE FROM cache_diagnostics;
        DELETE FROM sync_applied_bundles;
        DELETE FROM sync_remote_blobs;
        DELETE FROM backup_restore_rev_maps;
        UPDATE sync_target_state SET last_pushed_logical_digest=NULL,last_pushed_bundle_version_tag=NULL;
        UPDATE sync_device_config SET last_sync_at_ms=NULL,last_sync_status='idle',last_sync_error=NULL;
        DELETE FROM provider_profiles WHERE id NOT IN(SELECT profile_id FROM budget_ledger);
        UPDATE provider_profiles SET enabled=0,secret_ref=NULL,secret_bound_target=NULL;
    ")?;
    for &table in TABLES.iter().rev() {
        if !matches!(
            table,
            "provider_profiles" | "budget_policy" | "sync_entity_provenance"
        ) {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
    }
    if count(tx, "event_fts_map")? != 0 || count(tx, "event_body_fts")? != 0 {
        return Err(BAD);
    }
    tx.execute("DELETE FROM sync_entity_provenance", [])?;

    // Defer the two self references on story until every parent is present.
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;")?;
    for &table in TABLES {
        match table {
            "sync_entity_provenance"=>continue,
            "provider_profiles"=>copy(tx,&source,table,"ON CONFLICT(id) DO UPDATE SET
                name=excluded.name,provider_kind=excluded.provider_kind,base_url=excluded.base_url,
                default_model=excluded.default_model,secret_ref=NULL,secret_bound_target=NULL,
                max_context_tokens=excluded.max_context_tokens,max_output_tokens=excluded.max_output_tokens,
                enabled=excluded.enabled,created_at=excluded.created_at,updated_at=excluded.updated_at")?,
            "budget_policy"=>{
                let mut stmt=source.prepare("SELECT auto_paid_enabled,daily_limit_microusd,monthly_limit_microusd,updated_at FROM budget_policy WHERE id=1")?;
                let mut rows=stmt.query([])?;
                let policy=rows.next()?.ok_or(BAD)?;
                if tx.execute("UPDATE budget_policy SET auto_paid_enabled=?,daily_limit_microusd=?,monthly_limit_microusd=?,updated_at=? WHERE id=1",
                   params![policy.get::<_,i64>(0)?,policy.get::<_,Option<i64>>(1)?,policy.get::<_,Option<i64>>(2)?,policy.get::<_,i64>(3)?])?!=1{return Err(BAD);}
            }
            _=>copy(tx,&source,table,"")?,
        }
    }
    // Local entity-write triggers can have emitted provisional provenance.
    tx.execute("DELETE FROM sync_entity_provenance", [])?;
    copy(tx, &source, "sync_entity_provenance", "")?;
    let max_rev = source.query_row(
        &format!("SELECT max(?,coalesce(max(rev),0)) FROM ({REVISIONS})"),
        [m.source_revision],
        |r| r.get::<_, i64>(0),
    )?;
    tx.execute("UPDATE story_meta SET revision=max(revision+1,?),restore_generation=restore_generation+1 WHERE id=1",
        [max_rev.checked_add(1).ok_or(BAD)?])?;
    integrity(tx)?;
    Ok(Restored {
        generation: generation(tx)?,
        auto_forks_created: 0,
        people_restored: m.people_count,
        stories_restored: m.stories_count,
        events_restored: m.events_count,
        library_items_restored: m.library_items_count,
        memory_items_restored: m.memory_items_count,
        blobs_restored: m.blobs_count,
    })
}

fn revision_map(tx: &Transaction<'_>, a: &Archive) -> Result<HashMap<i64, i64>> {
    let m = &a.manifest;
    let generation = i64::try_from(m.source_restore_generation).map_err(|_| BAD)?;
    let mut revisions = HashMap::new();
    let mut stmt = a.source.prepare(REVISIONS)?;
    let mut find=tx.prepare("SELECT local_rev FROM backup_restore_rev_maps WHERE source_database_id=? AND source_restore_generation=? AND source_rev=?")?;
    for source in stmt.query_map([], |r| r.get::<_, i64>(0))? {
        let source = source?;
        let local = match find
            .query_row(params![m.database_id, generation, source], |r| r.get(0))
            .optional()?
        {
            Some(local) => local,
            None => {
                let local = story_core::bump_revision(tx)?;
                tx.execute(
                    "INSERT INTO backup_restore_rev_maps VALUES(?,?,?,?)",
                    params![m.database_id, generation, source, local],
                )?;
                local
            }
        };
        revisions.insert(source, local);
    }
    Ok(revisions)
}

fn forks(db: &Connection) -> Result<HashMap<String, i64>> {
    let mut stmt =
        db.prepare("SELECT id,fork_revision FROM story WHERE fork_revision IS NOT NULL")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// Restore device-local dependents only after the sync merge has chosen the
// destination branches and thread IDs. Never overwrite a local cursor or route.
fn merge_dependents(tx: &Transaction, a: &Archive, stats: &sync::Stats) -> Result<()> {
    let source = &a.source;
    let mut prefs=source.prepare("SELECT p.story_id,t.channel,p.prefs_json FROM thread_prefs p JOIN threads t ON t.id=p.thread_id AND t.story_id=p.story_id")?;
    let mut rows = prefs.query([])?;
    while let Some(row) = rows.next()? {
        tx.execute("INSERT OR IGNORE INTO thread_prefs SELECT story_id,id,?3 FROM threads WHERE story_id=?1 AND channel=?2",
            params![row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?])?;
    }
    let mut cursors=source.prepare("SELECT story_id,viewer_id,last_read_seq,chapter_index,updated_at,NULL FROM read_progress
        UNION ALL SELECT r.story_id,r.viewer_id,r.last_read_seq,0,r.updated_at,t.channel FROM thread_read_states r
        JOIN story_threads t ON t.id=r.thread_id AND t.story_id=r.story_id")?;
    let mut rows = cursors.query([])?;
    while let Some(row) = rows.next()? {
        let (id, viewer, k, chapter, updated, channel): (
            String,
            String,
            i64,
            i64,
            i64,
            Option<String>,
        ) = (
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        );
        let dest = stats.routes.get(&(id.clone(), k)).unwrap_or(&id);
        if k > 0 {
            let Some(hash) = a.domain.hash(&id, k) else {
                continue;
            };
            if !sync::compatible(tx, dest, k, hash)? {
                continue;
            }
        }
        if let Some(channel) = channel {
            tx.execute("INSERT OR IGNORE INTO thread_read_states SELECT story_id,id,?3,?4,?5 FROM story_threads WHERE story_id=?1 AND channel=?2",
                params![dest,channel,viewer,k,updated])?;
        } else {
            tx.execute(
                "INSERT OR IGNORE INTO read_progress VALUES(?,?,?,?,?)",
                params![dest, viewer, k, chapter, updated],
            )?;
        }
    }
    let mut routes=source.prepare("SELECT original_story_id,request_uid,current_story_id,current_seq,updated_at FROM sync_request_routes")?;
    let mut rows = routes.query([])?;
    while let Some(row) = rows.next()? {
        let (original, uid, id, k, updated): (String, String, String, i64, i64) = (
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        );
        let Some(hash) = a.domain.hash(&id, k) else {
            continue;
        };
        let dest = stats.routes.get(&(id, k)).ok_or(BAD)?;
        if uid.starts_with("user:") && sync::compatible(tx, dest, k, hash)? {
            let ev = story_core::winner(tx, dest, k)?;
            if ev.owner_story_id == *dest
                && story_core::sync_logical_identity(&ev.uid, ev.origin_uid.as_deref()) == uid
            {
                tx.execute(
                    "INSERT OR IGNORE INTO sync_request_routes VALUES(?,?,?,?,?)",
                    params![original, uid, dest, k, updated],
                )?;
            }
        }
    }
    for table in ["sync_merge_records", "sync_branch_routes"] {
        copy(tx, source, table, "ON CONFLICT DO NOTHING")?;
    }
    Ok(())
}

pub fn merge(tx: &Transaction<'_>, a: Archive) -> Result<Restored> {
    let before = forks(tx)?;
    let people = count(tx, "person")?;
    let stories = count(tx, "story")?;
    let library = count(tx, "library_items")?;
    let blobs = count(tx, "sync_blobs")?;
    let memories = count(tx, "memory_versions")?;
    copy(
        tx,
        &a.source,
        "provider_profiles",
        "ON CONFLICT(id) DO NOTHING",
    )?;
    copy(
        tx,
        &a.source,
        "sync_blobs",
        "ON CONFLICT(sha256) DO NOTHING",
    )?;
    let stats = sync::apply(
        tx,
        &a.domain,
        &a.manifest.device_id,
        &story_core::new_id(),
        &mut sync::Quota::default(),
    )?;
    let revisions = revision_map(tx, &a)?;
    for (id, rev) in forks(&a.source)? {
        let local = before.get(&id).or_else(|| revisions.get(&rev)).ok_or(BAD)?;
        tx.execute("UPDATE story SET fork_revision=?1 WHERE id=?2 AND fork_revision IS NOT NULL AND fork_revision<>?1",params![local,id])?;
    }
    merge_dependents(tx, &a, &stats)?;
    memory::merge(tx, &a, &stats.routes, &revisions)?;
    integrity(tx)?;
    Ok(Restored {
        generation: generation(tx)?,
        auto_forks_created: stats.forks,
        people_restored: count(tx, "person")?.saturating_sub(people),
        stories_restored: count(tx, "story")?.saturating_sub(stories),
        events_restored: stats.events,
        library_items_restored: count(tx, "library_items")?.saturating_sub(library),
        memory_items_restored: count(tx, "memory_versions")?.saturating_sub(memories),
        blobs_restored: count(tx, "sync_blobs")?.saturating_sub(blobs),
    })
}
