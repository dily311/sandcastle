use super::*;
pub(super) fn local(tx: &Transaction<'_>, id: &str, k: i64) -> Result<Option<Event>> {
    match Event::load(tx, id, k) {
        Ok(e) => Ok(Some(e)),
        Err(sc::StoryCoreError::Domain("EVENT_NOT_FOUND")) => Ok(None),
        Err(e) => Err(e),
    }
}
fn physical(tx: &Transaction<'_>, id: &str, k: i64) -> Result<bool> {
    Ok(tx
        .prepare("SELECT 1 FROM event WHERE story_id=? AND seq=?")?
        .exists((id, k))?)
}
pub(super) fn clear(tx: &Transaction<'_>, id: &str, k: i64, op: &str) -> Result<()> {
    for (table, seq) in [
        ("event_audience", "seq"),
        ("event_swipes", "seq"),
        ("memory_generation_usages", "event_seq"),
        ("thread_events", "seq"),
        ("event", "seq"),
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE story_id=? AND {seq}{op}?"),
            (id, k),
        )?;
    }
    Ok(())
}
fn matches_anchor(local: &Event, remote: &Event) -> bool {
    local.logical() == remote.logical()
        || (local.row.uid.starts_with("shadow-")
            && local.row.origin_uid.as_deref() == Some(remote.logical()))
}
pub(super) fn alias(e: &mut Event, target: &str, edit: Option<&str>) {
    let logical = e.logical().to_owned();
    let (prefix, key) = edit.map_or(("synccont", logical.as_str()), |v| ("syncevt", v));
    e.row.uid = deterministic(prefix, &format!("{target}\0{}\0{key}", e.row.seq), 32);
    e.row.origin_uid = Some(logical);
}
fn shadow(e: &mut Event, target: &str) {
    let r = &mut e.row;
    let origin = r.origin_uid.as_ref().unwrap_or(&r.uid).clone();
    r.uid = sc::det_shadow_uid(target, r.seq, &origin);
    r.origin_uid = Some(origin);
}
impl Merge<'_, '_> {
    pub(super) fn resolve_parent(
        &mut self,
        s: &Story,
        parent: &str,
        exists: bool,
    ) -> Result<String> {
        let tx = self.tx;
        let id = s.id()?;
        let f = s.cutoff();
        let anchor = self.domain.resolve_sparse(parent, f).ok_or_else(invalid)?;
        let mut candidate = self
            .stats
            .routes
            .get(&(parent.into(), f))
            .cloned()
            .unwrap_or_else(|| parent.into());
        let valid = |p: &str| -> Result<bool> {
            Ok(local(tx, p, f)?.is_some_and(|e| matches_anchor(&e, anchor) && e.ordered(anchor)))
        };
        if !valid(&candidate)? {
            let mut eligible = Vec::new();
            let mut fallback = Vec::new();
            for p in sc::conflict_family_stories(tx, parent)? {
                if valid(&p)? {
                    eligible.push(p)
                } else if self.domain.physical(id, f).is_some()
                    && local(tx, &p, f)?.is_some_and(|e| matches_anchor(&e, anchor))
                {
                    fallback.push(p)
                }
            }
            if eligible.is_empty() {
                eligible = fallback;
            }
            if eligible.len() != 1 {
                return Err(invalid());
            }
            candidate = eligible.remove(0);
        }
        if f > sc::tip_seq_including_deleted(tx, &candidate)? {
            return Err(invalid());
        }
        if exists {
            let old: String = tx.query_row(
                "SELECT parent_id FROM story WHERE id=? AND fork_seq=?",
                (id, f),
                |r| r.get(0),
            )?;
            if old != candidate {
                if !sc::conflict_family_stories(tx, &old)?.contains(&candidate) {
                    return Err(invalid());
                }
                let effective = Event::load(tx, id, f)?;
                let fits = |p: &str| -> Result<bool> {
                    Ok(sc::tip_seq_including_deleted(tx, p)? >= f
                        && (physical(tx, id, f)?
                            || local(tx, p, f)?.is_some_and(|e| {
                                e.ordered(&effective) && matches_anchor(&effective, &e)
                            })))
                };
                let rank = |p: &str| (p.starts_with("syncfork-"), p.to_string());
                match (fits(&old)?, fits(&candidate)?) {
                    (false, false) => return Err(invalid()),
                    (true, false) => return Ok(old),
                    (true, true) if rank(&old) < rank(&candidate) => return Ok(old),
                    _ => {}
                }
                for j in 1..=f {
                    if !physical(tx, id, j)? {
                        let cur = Event::load(tx, id, j)?;
                        let dest = Event::load(tx, &candidate, j)?;
                        if cur.version_hash != dest.version_hash || cur.logical() != dest.logical()
                        {
                            self.quota.charge(&cur)?;
                            sc::snapshot(tx, id, &cur.row)?;
                        }
                    }
                }
                if sc::lineage_of(tx, &candidate)?.iter().any(|r| r.0 == id) {
                    return Err(invalid());
                }
                tx.execute("UPDATE story SET parent_id=? WHERE id=?", (&candidate, id))?;
            }
        }
        Ok(candidate)
    }
    pub(super) fn historical_prefix(&mut self, s: &Story, parent: &str) -> Result<()> {
        let id = s.id()?;
        for j in 1..=s.cutoff() {
            if self.domain.physical(id, j).is_some() {
                continue;
            }
            let remote = self.domain.resolve_sparse(id, j).ok_or_else(invalid)?;
            if Event::load(self.tx, parent, j)?.version_hash != remote.version_hash {
                let mut e = remote.clone();
                shadow(&mut e, id);
                self.put(id, &e)?;
            }
        }
        Ok(())
    }
    fn put(&mut self, id: &str, e: &Event) -> Result<()> {
        self.quota.charge(e)?;
        e.insert(self.tx, id)?;
        self.stats.events += 1;
        self.touched.insert(id.into());
        Ok(())
    }
    fn mutate(&mut self, id: &str, mut e: Event, old: &Event) -> Result<()> {
        let tx = self.tx;
        let k = e.row.seq;
        let mut st=tx.prepare("SELECT id FROM story c WHERE parent_id=?1 AND fork_seq>=?2 AND NOT purged AND NOT EXISTS(SELECT 1 FROM event WHERE story_id=c.id AND seq=?2)")?;
        for child in st
            .query_map((id, k), |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
        {
            self.quota.charge(old)?;
            sc::snapshot(tx, &child, &old.row)?;
        }
        let ctx = MutationContext {
            branch_id: id,
            seq: k,
            new_rev: bump_revision(tx)?,
            is_delete: e.row.deleted,
        };
        // Receiving a newer version of the same message has the same memory
        // semantics as editing it locally, even when a branch takes a copy.
        let same_scope = memory_core::extract::source_scope(&old.row)
            == memory_core::extract::source_scope(&e.row);
        let refresh_memory = if same_scope {
            Hook.before_body_edit(tx, &ctx, &old.row, &e.row.body)?
        } else {
            Hook.before_event_mutated(tx, &ctx)?;
            true
        };
        let refresh_prompt = !same_scope
            || old.row.body != e.row.body
            || old.row.actor_name != e.row.actor_name
            || old.row.place != e.row.place
            || old.swipes != e.swipes
            || old.thread_event != e.thread_event
            || sc::prompt_meta_changed(&old.row.meta_json, &e.row.meta_json);
        if old.row.owner_story_id == id {
            e.row.uid.clone_from(&old.row.uid);
            e.row.origin_uid.clone_from(&old.row.origin_uid);
            clear(tx, id, k, "=")?;
        }
        if e.row.purged {
            tx.execute(
                "DELETE FROM read_annotations WHERE story_id=? AND event_seq=?",
                (id, k),
            )?;
        }
        self.put(id, &e)?;
        if refresh_memory {
            Hook.after_event_mutated(tx, &ctx)?;
        }
        if refresh_prompt {
            tx.execute(
                "UPDATE story SET cache_epoch=cache_epoch+1 WHERE id=?",
                [id],
            )?;
        }
        Ok(())
    }
    fn purged(&self, id: &str) -> Result<bool> {
        Ok(self
            .tx
            .prepare_cached("SELECT 1 FROM story WHERE id=? AND purged=1")?
            .exists([id])?)
    }
    /// A tombstone of the very event that is here may still erase it.
    fn same_logical(&self, id: &str, r: &Event) -> Result<bool> {
        Ok(r.row.purged
            && local(self.tx, id, r.row.seq)?
                .is_some_and(|e| e.row.owner_story_id == id && e.logical() == r.logical()))
    }
    /// Whether this very version is already here. It is, for nearly everything in a later sync.
    fn same(&self, id: &str, r: &Event) -> Result<bool> {
        let mut here = self.tx.prepare_cached(
            "SELECT 1 FROM event e JOIN event_version_ancestry v USING(story_id,seq,rev)
             WHERE e.story_id=? AND e.seq=? AND e.uid=? AND v.version_hash=?",
        )?;
        Ok(here.exists((id, r.row.seq, &r.row.uid, &r.version_hash))?)
    }
    pub(super) fn events(&mut self, s: &Story) -> Result<()> {
        let id = s.id()?;
        let mut target = id.to_owned();
        let mut won = false;
        let mut diverged = false;
        if let Some(positions) = self.domain.index().positions.get(id) {
            for (&k, &i) in positions {
                let r = &self.domain.events[i];
                if target == id && self.same(id, r)? {
                    self.stats.routes.insert((id.into(), k), target.clone());
                    continue;
                }
                // Nothing grows out of a purged story again, neither events nor a branch.
                if self.purged(&target)? && !self.same_logical(&target, r)? {
                    self.stats.routes.insert((id.into(), k), target.clone());
                    continue;
                }
                if !r.row.purged {
                    sc::validate_historical_event_import(
                        self.tx,
                        id,
                        &r.row.channel,
                        r.row.actor_id.as_deref(),
                        &r.row.audience_ids,
                    )?;
                }
                let next = self.resolve(s, &target, r, &mut won)?;
                if next != target {
                    diverged = true;
                }
                target = next;
                self.stats.routes.insert((id.into(), k), target.clone());
            }
        }
        if !diverged {
            self.tx.execute(
                "DELETE FROM sync_branch_routes WHERE remote_device_id=? AND source_story_id=?",
                (self.remote, id),
            )?;
        }
        Ok(())
    }
    fn resolve(&mut self, s: &Story, initial: &str, r: &Event, won: &mut bool) -> Result<String> {
        let mut target = initial.to_owned();
        let tx = self.tx;
        let id = s.id()?;
        let k = r.row.seq;
        let mut incoming = r.clone();
        for _ in 0..=MAX_FORK_CHAIN_DEPTH {
            let old = local(tx, &target, k)?;
            if let Some(e) = &old {
                if e.row.owner_story_id != target
                    && incoming.row.origin_uid.as_ref()
                        == Some(e.row.origin_uid.as_ref().unwrap_or(&e.row.uid))
                {
                    self.mutate(&target, incoming, e)?;
                    return Ok(target);
                }
            }
            let logical = incoming.logical();
            let family = sc::conflict_family_stories(tx, id)?;
            let mut purged = incoming.row.purged;
            let mut matches = Vec::new();
            let mut live = Vec::new();
            for branch in &family {
                let mut q=tx.prepare("SELECT uid,origin_uid,purged,seq FROM event WHERE uid=?2 AND +story_id=?1
                    UNION SELECT uid,origin_uid,purged,seq FROM event WHERE origin_uid=?2 AND +story_id=?1")?;
                let mut rows = q.query((branch, logical))?;
                while let Some(row) = rows.next()? {
                    if identity(
                        &row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?.as_deref(),
                    ) == logical
                    {
                        if row.get::<_, bool>(2)? {
                            purged = true
                        } else {
                            live.push((branch, row.get::<_, i64>(3)?));
                        }
                        if row.get::<_, i64>(3)? == k {
                            matches.push(branch);
                        }
                    }
                }
            }
            if purged {
                // The story-core purge hook snapshots every inheriting child. Charge these
                // copies to the same run-wide budget as ordinary edits and relocations.
                for (branch, seq) in live {
                    let copies:i64=tx.query_row("SELECT count(*) FROM story c WHERE parent_id=?1 AND fork_seq>=?2 AND NOT purged AND NOT EXISTS(SELECT 1 FROM event WHERE story_id=c.id AND seq=?2)",(branch,seq),|r|r.get(0))?;
                    if copies > 0 {
                        let ev = Event::load(tx, branch, seq)?;
                        for _ in 0..copies {
                            self.quota.charge(&ev)?;
                        }
                    }
                    self.touched.insert(branch.clone());
                }
                sc::purge_family(tx, &Hook, id, logical)?;
                if old.as_ref().is_some_and(|e| e.logical() == logical) {
                    return Ok(target);
                }
                if !matches.is_empty() {
                    let route:Option<String>=tx.query_row("SELECT local_story_id FROM sync_branch_routes WHERE remote_device_id=? AND source_story_id=? AND divergence_seq=? AND divergence_uid=?",(self.remote,id,k,logical),|row|row.get(0)).optional()?;
                    if let Some(p) = route.filter(|p| matches.contains(&p)) {
                        return Ok(p);
                    }
                    if matches.len() == 1 {
                        return Ok(matches[0].clone());
                    }
                    return Err(invalid());
                }
                incoming.scrub()?;
            }
            let Some(e) = old else {
                if k > 1 && local(tx, &target, k - 1)?.is_none() {
                    return Err(invalid());
                }
                if let Some((owner, seq)) = tx
                    .query_row(
                        "SELECT story_id,seq FROM event WHERE uid=?",
                        [&incoming.row.uid],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                    )
                    .optional()?
                {
                    if seq != k || !family.contains(&owner) {
                        return Err(invalid());
                    }
                    if target == id && !*won && owner.starts_with("syncfork-") {
                        target = owner;
                        continue;
                    }
                    if target == id {
                        self.evacuate(
                            &target,
                            &family,
                            &HashSet::from([incoming.row.uid.clone()]),
                        )?;
                    } else {
                        alias(&mut incoming, &target, None);
                    }
                } else if target != id {
                    incoming.row.origin_uid = Some(incoming.logical().to_owned());
                }
                self.put(&target, &incoming)?;
                return Ok(target);
            };
            let edit = e.logical() == incoming.logical() && e.row.owner_story_id == target;
            if !edit && e.row.uid == incoming.row.uid && e.version_hash == incoming.version_hash {
                return Ok(target);
            }
            let (wins, seed, first, kind) = if edit {
                if e.contains(&incoming.version_hash) {
                    return Ok(target);
                }
                if incoming.contains(&e.version_hash) {
                    self.mutate(&target, incoming, &e)?;
                    return Ok(target);
                }
                let l = e.first_div(&incoming)?;
                let a = incoming.first_div(&e)?;
                let loser = l.max(a);
                (
                    a < l,
                    format!("edit\0{target}\0{k}\0{}\0{loser}", incoming.logical()),
                    Some(loser.to_owned()),
                    "event_edit_conflict",
                )
            } else {
                let win = (
                    incoming.row.real_at_ms,
                    &incoming.origin_device_id,
                    &incoming.row.uid,
                ) < (e.row.real_at_ms, &e.origin_device_id, &e.row.uid);
                let uid = if win { &e.row.uid } else { &incoming.row.uid };
                (
                    win,
                    format!("diverge\0{target}\0{k}\0{uid}"),
                    None,
                    "auto_fork",
                )
            };
            let f = deterministic("syncfork", &seed, 24);
            if !wins && physical(tx, &f, k)? {
                target = f;
                continue;
            }
            self.fork(&target, &f, k)?;
            self.record(kind, &target, Some(&f), Some(k), incoming.logical())?;
            if wins {
                let mut reserved = HashSet::new();
                let mut tip = s.cutoff().max(k);
                if let Some(index) = self.domain.index().positions.get(id) {
                    for (&j, &i) in index.range(k..) {
                        if !edit || j != k {
                            reserved.insert(self.domain.events[i].row.uid.clone());
                        }
                        tip = tip.max(j);
                    }
                }
                let mut inherited = Vec::new();
                if let Some((p, end)) = tx
                    .query_row(
                        "SELECT parent_id,fork_seq FROM story WHERE id=? AND fork_seq>?",
                        (&target, k),
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                    )
                    .optional()?
                {
                    tip = tip.max(end);
                    for j in k + 1..=end {
                        if self.domain.physical(id, j).is_some() {
                            continue;
                        }
                        let remote = self.domain.resolve_sparse(id, j).ok_or_else(invalid)?;
                        if remote.version_hash != Event::load(tx, &p, j)?.version_hash {
                            let mut ev = remote.clone();
                            shadow(&mut ev, &target);
                            reserved.insert(ev.row.uid.clone());
                            inherited.push(ev);
                        }
                    }
                }
                self.evacuate(&target, &family, &reserved)?;
                self.relocate(&target, &f, k, first.as_deref(), &reserved, tip)?;
                if edit {
                    incoming.row.uid = e.row.uid;
                    incoming.row.origin_uid = e.row.origin_uid;
                }
                self.put(&target, &incoming)?;
                for ev in inherited {
                    self.put(&target, &ev)?;
                    self.stats
                        .routes
                        .insert((id.into(), ev.row.seq), target.clone());
                }
                *won = true;
                return Ok(target);
            }
            if edit
                || tx
                    .prepare("SELECT 1 FROM event WHERE uid=?")?
                    .exists([&incoming.row.uid])?
            {
                alias(&mut incoming, &f, first.as_deref());
            }
            self.put(&f, &incoming)?;
            if s.cutoff() > k {
                for j in k + 1..=s.cutoff() {
                    if self.domain.physical(id, j).is_some() {
                        continue;
                    }
                    let mut ev = self
                        .domain
                        .resolve_sparse(id, j)
                        .ok_or_else(invalid)?
                        .clone();
                    alias(&mut ev, &f, None);
                    self.put(&f, &ev)?;
                    self.stats.routes.insert((id.into(), j), f.clone());
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO sync_branch_routes VALUES(?,?,?,?,?,?)",
                params![self.remote, id, k, r.logical(), f, now_ms()],
            )?;
            return Ok(f);
        }
        Err(invalid())
    }
}
