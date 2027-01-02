use super::*;
use events::{alias, clear};

fn route(tx: &Transaction<'_>, from: &str, dest: &str, seq: i64, logical: &str) -> Result<()> {
    if logical.starts_with("user:") {
        tx.execute("UPDATE sync_request_routes SET current_story_id=?,updated_at=? WHERE current_story_id=? AND current_seq=? AND request_uid=?",params![dest,now_ms(),from,seq,logical])?;
        tx.execute(
            "INSERT OR IGNORE INTO sync_request_routes VALUES(?,?,?,?,?)",
            params![from, logical, dest, seq, now_ms()],
        )?;
    }
    Ok(())
}
/// Copies of the story's own library items. Every device names a copy the same way, so a copy
/// another device already made, changed or deleted is taken as it is.
fn copy_library(tx: &Transaction<'_>, from: &str, f: &str) -> Result<HashMap<String, String>> {
    let mut copies = HashMap::new();
    let items = tx
        .prepare("SELECT id,kind FROM library_items WHERE scope='story' AND scope_id=? AND kind<>'agent_chat' AND deleted_at IS NULL AND purged=0")?
        .query_map([from], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (old, kind) in items {
        let copy = deterministic("synccopy", &format!("library_items\0{f}\0{old}"), 32);
        let here: Option<(String, Option<String>, String, bool)> = tx
            .query_row(
                "SELECT scope,scope_id,kind,deleted_at IS NULL AND purged=0 FROM library_items WHERE id=?",
                [&copy],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        match here {
            Some((scope, owner, k, live)) => {
                if scope != "story" || owner.as_deref() != Some(f) || k != kind {
                    return Err(invalid());
                }
                if live {
                    copies.insert(old, copy);
                }
            }
            None => {
                tx.execute(
                    "INSERT INTO library_items(id,kind,name,scope,scope_id,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at)
                     SELECT ?1,kind,name,'story',?2,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at FROM library_items WHERE id=?3",
                    params![copy, f, old],
                )?;
                tx.execute(
                    "UPDATE sync_entity_provenance SET updated_at=0,provenance_device_id='merge' WHERE entity_kind='library_item' AND entity_id=?",
                    [&copy],
                )?;
                copies.insert(old, copy);
            }
        }
    }
    Ok(copies)
}
fn remap(copies: &HashMap<String, String>, id: String, scope: &str) -> Option<String> {
    if scope == "story" {
        copies.get(&id).cloned()
    } else {
        Some(id)
    }
}
impl Merge<'_, '_> {
    pub(super) fn evacuate(
        &self,
        target: &str,
        family: &[String],
        reserved: &HashSet<String>,
    ) -> Result<()> {
        let tx = self.tx;
        for id in family
            .iter()
            .filter(|p| p.starts_with("syncfork-") && p.as_str() != target)
        {
            let mut stmt = tx.prepare("SELECT seq,uid FROM event WHERE story_id=?")?;
            let rows = stmt
                .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (seq, uid) in rows {
                if !reserved.contains(&uid) {
                    continue;
                }
                let mut e = Event::load(tx, id, seq)?;
                let key = e.logical().to_owned();
                alias(&mut e, id, None);
                if reserved.contains(&e.row.uid) {
                    e.row.uid =
                        deterministic("synccont", &format!("{id}\0{seq}\0{key}\0{uid}"), 32);
                }
                tx.execute(
                    "UPDATE event SET uid=?,origin_uid=? WHERE story_id=? AND seq=?",
                    (&e.row.uid, &key, id, seq),
                )?;
                route(tx, id, id, seq, &key)?;
            }
        }
        Ok(())
    }
    pub(super) fn fork(&mut self, from: &str, f: &str, k: i64) -> Result<()> {
        let tx = self.tx;
        if tx.prepare("SELECT 1 FROM story WHERE id=?")?.exists([f])? {
            if !tx.prepare("SELECT 1 FROM story WHERE id=? AND coalesce(parent_id,conflict_source_story_id)=? AND coalesce(fork_seq,0)=?")?.exists((f,from,k-1))?{return Err(invalid())}
            return Ok(());
        }
        if sc::lineage_of(tx, from)?.len() > MAX_FORK_CHAIN_DEPTH {
            return Err(invalid());
        }
        let rev = bump_revision(tx)?;
        tx.execute("INSERT INTO story(id,title,parent_id,fork_seq,fork_revision,conflict_source_story_id,persona_id,clock_driver,clock_at,clock_anchor_real_at,clock_paused,clock_cap_hours,meta_json,created_at,updated_at)
 SELECT ?1,title,CASE WHEN ?2>0 THEN id END,nullif(?2,0),CASE WHEN ?2>0 THEN ?3 END,CASE WHEN ?2=0 THEN id END,persona_id,clock_driver,clock_at,clock_anchor_real_at,clock_paused,clock_cap_hours,meta_json,created_at,updated_at FROM story WHERE id=?4",(f,k-1,rev,from))?;
        for sql in [
 "INSERT INTO story_cast SELECT ?,person_id,added_at FROM story_cast WHERE story_id=?",
 "INSERT INTO story_era_settings SELECT ?,era_skin,custom_labels_json,updated_at FROM story_era_settings WHERE story_id=?",
 "INSERT INTO proactive_policies SELECT ?,enabled,quiet_start_minute,quiet_end_minute,min_cooldown_ms,busy_debounce_ms,max_daily_proactive,chattiness_milli,updated_at FROM proactive_policies WHERE story_id=?"]{tx.execute(sql,[f,from])?;}
        let copies = copy_library(tx, from, f)?;
        let mut books = tx.prepare("SELECT b.lorebook_id,b.sort_order,i.scope FROM story_lorebooks b JOIN library_items i ON i.id=b.lorebook_id WHERE b.story_id=?")?;
        let books = books
            .query_map([from], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (book, order, scope) in books {
            if let Some(book) = remap(&copies, book, &scope) {
                tx.execute(
                    "INSERT INTO story_lorebooks VALUES(?,?,?)",
                    params![f, book, order],
                )?;
            }
        }
        let link: Option<(Option<String>, Option<String>, i64, i64)> = tx
            .query_row(
                "SELECT l.preset_id,i.scope,min(l.zone1_cutoff_seq,?2),l.updated_at FROM story_library_links l
                 LEFT JOIN library_items i ON i.id=l.preset_id WHERE l.story_id=?1",
                params![from, k - 1],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if let Some((preset, scope, cutoff, at)) = link {
            let preset =
                preset.and_then(|p| remap(&copies, p, scope.as_deref().unwrap_or("global")));
            tx.execute(
                "INSERT INTO story_library_links VALUES(?,?,?,?)",
                params![f, preset, cutoff, at],
            )?;
        }
        for table in [
            "threads",
            "story_threads",
            "character_routines",
            "read_annotations",
        ] {
            let fields = sc::entity_columns(tx, table)?
                .into_iter()
                .filter(|c| c != "story_id" && c != "id")
                .collect::<Vec<_>>()
                .join(",");
            let pred = if table == "read_annotations" {
                " AND event_seq<?2"
            } else {
                " AND ?2>0"
            };
            let mut st = tx.prepare(&format!("SELECT id FROM {table} WHERE story_id=?1{pred}"))?;
            for old in st
                .query_map((from, k), |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
            {
                let uid = deterministic("synccopy", &format!("{table}\0{f}\0{old}"), 32);
                tx.execute(&format!("INSERT INTO {table}(id,story_id,{fields}) SELECT ?,?,{fields} FROM {table} WHERE id=?"),(uid,f,old))?;
            }
        }
        sc::leave_phone(tx, f)?;
        // Every device makes the same branch by itself. What a person does with it anywhere has to
        // win, however much later this one is made.
        tx.execute(
            "UPDATE sync_entity_provenance SET updated_at=0,provenance_device_id='merge' WHERE (entity_id>=?1 AND entity_id<?1||char(1))
             OR entity_id IN (SELECT id FROM character_routines WHERE story_id=?1)",
            [f],
        )?;
        self.stats.forks += 1;
        self.touched.insert(f.into());
        self.splits.push((from.into(), f.into(), k));
        Ok(())
    }
    pub(super) fn relocate(
        &mut self,
        target: &str,
        f: &str,
        k: i64,
        edit: Option<&str>,
        reserved: &HashSet<String>,
        tip: i64,
    ) -> Result<()> {
        let tx = self.tx;
        let end = sc::tip_seq_including_deleted(tx, target)?;
        let mut staged = Vec::new();
        for seq in k..=end {
            let mut ev = Event::load(tx, target, seq)?;
            self.quota.charge(&ev)?;
            if ev.row.owner_story_id != target
                || reserved.contains(&ev.row.uid)
                || (seq == k && edit.is_some())
            {
                alias(&mut ev, f, if seq == k { edit } else { None });
            }
            staged.push(ev);
        }
        let mut children=tx.prepare("SELECT id FROM story c WHERE parent_id=?1 AND id<>?2 AND fork_seq>=?3 AND (fork_seq>?4 OR (SELECT count(*) FROM event WHERE story_id=c.id AND seq BETWEEN ?3 AND c.fork_seq)<c.fork_seq-?3+1)")?;
        let children = children
            .query_map((target, f, k, tip), |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let losing = memories::clone_suffix(tx, target, f, k, &children)?;
        for child in &children {
            tx.execute("UPDATE story SET parent_id=? WHERE id=?", (f, child))?;
        }
        let mut ann =
            tx.prepare("SELECT id FROM read_annotations WHERE story_id=? AND event_seq>=?")?;
        for id in ann
            .query_map((target, k), |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
        {
            tx.execute(
                "UPDATE read_annotations SET id=?,story_id=? WHERE id=?",
                (entities::annotation_id(f, &id), f, &id),
            )?;
            tx.execute("DELETE FROM sync_entity_provenance WHERE entity_kind='read_annotation' AND entity_id=?",[id])?;
        }
        clear(tx, target, k, ">=")?;
        for table in ["read_progress", "thread_read_states"] {
            tx.execute(
                &format!("UPDATE {table} SET last_read_seq=min(last_read_seq,?) WHERE story_id=?"),
                (k - 1, target),
            )?;
        }
        let mut requests = HashSet::new();
        for ev in staged {
            let seq = ev.row.seq;
            if let Some(request) = ev.logical().strip_prefix("user:") {
                requests.insert(request.to_owned());
            }
            ev.insert(tx, f)?;
            route(tx, target, f, seq, ev.logical())?;
            let ctx = MutationContext {
                branch_id: target,
                seq,
                new_rev: bump_revision(tx)?,
                is_delete: true,
            };
            Hook.before_event_mutated(tx, &ctx)?;
            Hook.after_event_mutated(tx, &ctx)?;
        }
        for draft in sc::relocate_generation_state(tx, target, f, k, &requests)? {
            tx.execute(
                "UPDATE held_draft_memory_usages SET memory_id=m.fresh FROM sc_map m
                 WHERE draft_id=? AND m.kind=memory_kind AND memory_id=m.old",
                [draft],
            )?;
        }
        memories::retire(tx, target, f, k, losing)?;
        tx.execute(
            "UPDATE story SET cache_epoch=cache_epoch+1 WHERE id=?",
            [target],
        )?;
        self.touched.insert(f.into());
        Ok(())
    }
}
