use super::*;
use std::cmp::Reverse;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEntityProvenanceWire {
    provenance_device_id: String,
    updated_at: i64,
    payload_sha256: String,
    deleted_at: Option<i64>,
}
type Stamp = SyncEntityProvenanceWire;
impl Stamp {
    fn rank(&self) -> (Reverse<i64>, &str, &str) {
        (
            Reverse(self.updated_at),
            &self.provenance_device_id,
            &self.payload_sha256,
        )
    }
    fn save(&self, tx: &Transaction<'_>, kind: &str, key: &str) -> Result<()> {
        tx.execute(
            "INSERT OR REPLACE INTO sync_entity_provenance VALUES(?,?,?,?,?,?)",
            params![
                kind,
                key,
                self.provenance_device_id,
                self.updated_at,
                self.payload_sha256,
                self.deleted_at
            ],
        )?;
        Ok(())
    }
    fn get(tx: &Transaction<'_>, kind: &str, key: &str) -> Result<Option<Self>> {
        Ok(tx.query_row("SELECT provenance_device_id,updated_at,payload_sha256,deleted_at FROM sync_entity_provenance WHERE entity_kind=? AND entity_id=?",(kind,key),|r|Ok(Self{provenance_device_id:r.get(0)?,updated_at:r.get(1)?,payload_sha256:r.get(2)?,deleted_at:r.get(3)?})).optional()?)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Entity {
    #[serde(flatten)]
    data: Value,
    provenance: Stamp,
}
impl Entity {
    fn text(&self, name: &str) -> Result<&str> {
        self.data[name]
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .ok_or_else(invalid)
    }
    pub(super) fn key(&self, cols: &[&str]) -> Result<String> {
        Ok(cols
            .iter()
            .map(|c| self.text(&sc::wire_field(c)))
            .collect::<Result<Vec<_>>>()?
            .join("\0"))
    }
    pub fn validate(&self) -> Result<()> {
        if sc::payload_hash(&self.data) != self.provenance.payload_sha256
            || self.provenance.provenance_device_id.trim().is_empty()
            || (self.data.get("deletedAt").is_some()
                && self.data["deletedAt"].as_i64() != self.provenance.deleted_at)
        {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Story {
    #[serde(flatten)]
    row: Entity,
    pub fork_event_uid: Option<String>,
    cast_members: Vec<Entity>,
    lorebook_bindings: Vec<Entity>,
    threads: Vec<Entity>,
    legacy_threads: Vec<Entity>,
    routines: Vec<Entity>,
    era_settings: Option<Entity>,
    proactive_policy: Option<Entity>,
    library_binding: Option<Entity>,
}
impl Story {
    pub fn id(&self) -> Result<&str> {
        self.row.text("id")
    }
    pub fn parent(&self) -> Option<&str> {
        self.row.data["parentId"].as_str()
    }
    pub fn cutoff(&self) -> i64 {
        self.row.data["forkSeq"].as_i64().unwrap_or_default()
    }
    pub fn source(&self) -> Option<&str> {
        self.row.data["conflictSourceStoryId"].as_str()
    }
    fn groups(&self) -> [(&'static str, &[Entity]); 8] {
        [
            ("story_cast", &self.cast_members),
            ("story_era_settings", self.era_settings.as_slice()),
            ("proactive_policies", self.proactive_policy.as_slice()),
            ("story_library_links", self.library_binding.as_slice()),
            ("story_lorebooks", &self.lorebook_bindings),
            ("story_threads", &self.threads),
            ("threads", &self.legacy_threads),
            ("character_routines", &self.routines),
        ]
    }
    pub fn validate(&self) -> Result<()> {
        self.row.validate()?;
        for (_, rows) in self.groups() {
            for r in rows {
                r.validate()?;
                if r.text("storyId")? != self.id()? {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}
fn extract(tx: &Transaction<'_>, table: &str, kind: &str, keys: &[&str]) -> Result<Vec<Entity>> {
    let cols = sc::entity_columns(tx, table)?;
    let fields = cols
        .iter()
        .map(|c| format!("'{}',{c}", sc::wire_field(c)))
        .collect::<Vec<_>>()
        .join(",");
    let mut st = tx.prepare(&format!(
        "SELECT json_object({fields}) FROM {table} ORDER BY {}",
        keys.join(",")
    ))?;
    let mut out = Vec::new();
    let device: String = tx.query_row(
        "SELECT device_id FROM sync_device_config WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    for row in st.query_map([], |r| r.get::<_, Value>(0))? {
        let mut data = row?;
        if table == "story_lorebooks" {
            data["active"] = json!(true)
        }
        let mut e = Entity {
            provenance: Stamp {
                provenance_device_id: device.clone(),
                updated_at: data["updatedAt"]
                    .as_i64()
                    .or(data["createdAt"].as_i64())
                    .or(data["addedAt"].as_i64())
                    .unwrap_or_default(),
                payload_sha256: sc::payload_hash(&data),
                deleted_at: data["deletedAt"].as_i64(),
            },
            data,
        };
        let key = e.key(keys)?;
        if let Some(p) = Stamp::get(tx, kind, &key)? {
            e.provenance = p;
        } else {
            if table == "story_lorebooks" {
                e.provenance.updated_at=tx.query_row("SELECT coalesce(l.updated_at,s.updated_at,0) FROM story s LEFT JOIN story_library_links l ON l.story_id=s.id WHERE s.id=?",[e.text("storyId")?],|r|r.get(0))?;
            }
            e.provenance.save(tx, kind, &key)?;
        }
        out.push(e);
    }
    if table == "story_lorebooks" {
        let mut tomb=tx.prepare("SELECT entity_id FROM sync_entity_provenance WHERE entity_kind='story_lorebook' AND deleted_at IS NOT NULL ORDER BY entity_id")?;
        for key in tomb.query_map([], |r| r.get::<_, String>(0))? {
            let key = key?;
            let (s, l) = key.split_once('\0').ok_or_else(invalid)?;
            out.push(Entity {
                data: json!({"storyId":s,"lorebookId":l,"active":false}),
                provenance: Stamp::get(tx, kind, &key)?.ok_or_else(invalid)?,
            });
        }
    }
    Ok(out)
}

pub(super) fn snapshot(tx: &Transaction<'_>) -> Result<Domain> {
    let mut d = Domain::default();
    let mut pending = BTreeMap::new();
    let mut children: HashMap<(&str, String), Vec<Entity>> = HashMap::new();
    for &(table, kind, keys) in sc::ENTITIES {
        let rows = extract(tx, table, kind, keys)?;
        match table {
            "person" => d.people = rows,
            "library_items" => d.library_items = rows,
            "read_annotations" => d.read_annotations = rows,
            "story" => {
                for row in rows {
                    pending.insert(row.text("id")?.to_owned(), row);
                }
            }
            _ => {
                for row in rows {
                    children
                        .entry((table, row.text("storyId")?.into()))
                        .or_default()
                        .push(row);
                }
            }
        }
    }
    // Kahn layers avoid a recursive traversal of an untrusted graph.
    let mut done = HashSet::new();
    for _ in 0..=MAX_FORK_CHAIN_DEPTH {
        let ready: Vec<_> = pending
            .iter()
            .filter(|(_, r)| {
                ["parentId", "conflictSourceStoryId"]
                    .iter()
                    .all(|key| r.data[key].as_str().is_none_or(|id| done.contains(id)))
            })
            .map(|(id, _)| id.clone())
            .collect();
        if ready.is_empty() {
            break;
        }
        for id in ready {
            let row = pending.remove(&id).ok_or_else(invalid)?;
            let mut take = |t| children.remove(&(t, id.clone())).unwrap_or_default();
            let mut s = Story {
                row,
                fork_event_uid: None,
                cast_members: take("story_cast"),
                lorebook_bindings: take("story_lorebooks"),
                threads: take("story_threads"),
                legacy_threads: take("threads"),
                routines: take("character_routines"),
                era_settings: take("story_era_settings").pop(),
                proactive_policy: take("proactive_policies").pop(),
                library_binding: take("story_library_links").pop(),
            };
            if let Some(p) = s.parent() {
                let e = winner(tx, p, s.cutoff())?;
                s.fork_event_uid = Some(identity(&e.uid, e.origin_uid.as_deref()).into());
            }
            done.insert(id);
            d.stories.push(s);
        }
    }
    if !pending.is_empty() || !children.is_empty() {
        return Err(invalid());
    }
    Ok(d)
}
fn canonical_semantic_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut out = serde_json::Map::new();
            for (k, val) in m {
                if matches!(k.as_str(), "updatedAt" | "createdAt" | "addedAt") {
                    continue;
                }
                let norm = canonical_semantic_value(val);
                // Treat null and empty string uniformly as empty optional values.
                if matches!(&norm, Value::Null) || norm.as_str() == Some("") {
                    out.insert(k.clone(), Value::Null);
                } else {
                    out.insert(k.clone(), norm);
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical_semantic_value).collect()),
        other => other.clone(),
    }
}

fn load_local_entity_json(
    tx: &Transaction<'_>,
    table: &str,
    keys: &[&str],
    e: &Entity,
) -> Result<Option<Value>> {
    let cols = sc::entity_columns(tx, table)?;
    let fields = cols
        .iter()
        .map(|c| format!("'{}',{c}", sc::wire_field(c)))
        .collect::<Vec<_>>()
        .join(",");
    let where_clause = keys
        .iter()
        .enumerate()
        .map(|(i, k)| format!("{k}=?{}", i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    let key_vals: Vec<&str> = keys
        .iter()
        .map(|k| e.text(&sc::wire_field(k)))
        .collect::<Result<Vec<_>>>()?;
    let sql = format!("SELECT json_object({fields}) FROM {table} WHERE {where_clause}");
    let mut row: Option<Value> = tx
        .query_row(&sql, rusqlite::params_from_iter(key_vals), |r| r.get(0))
        .optional()?;
    if table == "story_lorebooks" {
        if let Some(ref mut v) = row {
            v["active"] = json!(true);
        }
    }
    Ok(row)
}

impl Merge<'_, '_> {
    pub(super) fn entity(&mut self, table: &str, e: &Entity) -> Result<()> {
        let tx = self.tx;
        let &(_, kind, keys) = sc::ENTITIES
            .iter()
            .find(|row| row.0 == table)
            .ok_or_else(invalid)?;
        let key = e.key(keys)?;
        let stamp = &e.provenance;
        // A purge is final in both directions, however old it is.
        let mut forced = false;
        let mut was_deleted = None;
        if matches!(table, "story" | "library_items") {
            let local: Option<(bool, Option<i64>)> = tx
                .query_row(
                    &format!("SELECT purged,deleted_at FROM {table} WHERE id=?"),
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let incoming = e.data["purged"].as_i64() == Some(1);
            match local {
                Some((true, _)) if !incoming => return Ok(()),
                Some((false, _)) if incoming => forced = true,
                _ => {}
            }
            was_deleted = Some(local.map(|l| l.1));
        }
        if matches!(table, "story_threads" | "threads") && e.text("channel")?.starts_with("notice:")
        {
            return Ok(());
        }
        if let Some(old) = Stamp::get(tx, kind, &key)? {
            if old.payload_sha256 != stamp.payload_sha256
                && old.provenance_device_id != stamp.provenance_device_id
            {
                let local_row = load_local_entity_json(tx, table, keys, e)?;
                let semantically_same = local_row.as_ref().is_some_and(|local| {
                    canonical_semantic_value(local) == canonical_semantic_value(&e.data)
                });
                if !semantically_same {
                    if let Some(id) = e.data["storyId"]
                        .as_str()
                        .or_else(|| (kind == "story").then_some(key.as_str()))
                    {
                        self.record(
                            "entity_lww_resolved",
                            id,
                            None,
                            None,
                            &format!("{kind}:{key}:{}", stamp.payload_sha256),
                        )?;
                    }
                }
            }
            if !forced && old.rank() <= stamp.rank() {
                return Ok(());
            }
        }
        if table == "story_lorebooks" && stamp.deleted_at.is_some() {
            if e.data["active"] != false {
                return Err(invalid());
            }
            tx.execute(
                "DELETE FROM story_lorebooks WHERE story_id=? AND lorebook_id=?",
                (e.text("storyId")?, e.text("lorebookId")?),
            )?;
        } else {
            let mut cols = sc::entity_columns(tx, table)?;
            let mut data = e.data.clone();
            if table == "story_threads" {
                let participants: Vec<String> =
                    serde_json::from_str(e.text("participantIdsJson")?).map_err(|_| invalid())?;
                sc::validate_historical_thread_import(
                    tx,
                    e.text("storyId")?,
                    e.text("channel")?,
                    &participants,
                )?;
                if e.text("channel")?.split(':').next() != Some(e.text("surfaceKind")?) {
                    return Err(invalid());
                }
            }
            if table == "story_lorebooks" && data["active"] != true {
                return Err(invalid());
            }
            // Thread identity on the wire is (story,channel). Local readers
            // and thread events still reference its physical primary key.
            if matches!(table, "threads" | "story_threads") {
                let (story, channel, new) = (e.text("storyId")?, e.text("channel")?, e.text("id")?);
                let old: Option<String> = tx
                    .query_row(
                        &format!("SELECT id FROM {table} WHERE story_id=? AND channel=?"),
                        (story, channel),
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(old) = old.filter(|id| id != new) {
                    tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
                    let dependents: &[&str] = if table == "threads" {
                        &["thread_prefs", "thread_events"]
                    } else {
                        &["thread_read_states"]
                    };
                    for child in dependents {
                        tx.execute(
                            &format!(
                                "UPDATE {child} SET thread_id=? WHERE story_id=? AND thread_id=?"
                            ),
                            (new, story, &old),
                        )?;
                    }
                }
            }
            if cols.iter().any(|c| data.get(sc::wire_field(c)).is_none())
                || data
                    .as_object()
                    .is_none_or(|m| m.len() != cols.len() + usize::from(table == "story_lorebooks"))
            {
                return Err(invalid());
            }
            let updates = cols
                .iter()
                .filter(|c| {
                    !keys.contains(&c.as_str())
                        && !(table == "story"
                            && matches!(
                                c.as_str(),
                                "parent_id" | "fork_seq" | "conflict_source_story_id"
                            ))
                })
                .map(|c| format!("{c}=excluded.{c}"))
                .collect::<Vec<_>>()
                .join(",");
            if table == "story" && !data["parentId"].is_null() {
                cols.push("fork_revision".into());
                data["forkRevision"] = json!(bump_revision(tx)?);
            }
            let params = cols
                .iter()
                .map(|c| format!("json_extract(?1,'$.{}')", sc::wire_field(c)))
                .collect::<Vec<_>>()
                .join(",");
            tx.execute(&format!("INSERT INTO {table}({}) VALUES({params}) ON CONFLICT({}) DO UPDATE SET {updates}",cols.join(","),keys.join(",")),[data])?;
        }
        stamp.save(tx, kind, &key)?;
        match (table, was_deleted) {
            ("story", Some(before)) if before.is_none() || before != Some(stamp.deleted_at) => {
                sc::forget_story_approvals(tx, &key)?;
            }
            ("library_items", _) if e.data["kind"] == sc::STORY_SCRIPT => {
                if let Some(owner) = e.data["scopeId"].as_str() {
                    sc::forget_script_approval(tx, owner, &key)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn story(&mut self, s: &Story) -> Result<()> {
        let id = s.id()?;
        let mut row = s.row.clone();
        let tx = self.tx;
        let exists = tx.prepare("SELECT 1 FROM story WHERE id=?")?.exists([id])?;
        if let Some(parent) = s.parent() {
            let p = self.resolve_parent(s, parent, exists)?;
            row.data["parentId"] = json!(p);
            row.provenance.payload_sha256 = sc::payload_hash(&row.data);
        }
        self.entity("story", &row)?;
        for (table, rows) in s.groups() {
            for e in rows {
                self.entity(table, e)?;
            }
        }
        // Erase first: the incoming tombstones then match instead of purging one by one.
        sc::scrub_purged_lineage(tx, &Hook, id)?;
        if !exists {
            if let Some(p) = row.data["parentId"].as_str() {
                self.historical_prefix(s, p)?;
            }
        }
        Ok(())
    }
    pub(super) fn annotation(&mut self, a: &Entity) -> Result<()> {
        let id = a.text("storyId")?;
        let k = a.data["eventSeq"].as_i64().ok_or_else(invalid)?;
        let target = self
            .stats
            .routes
            .get(&(id.into(), k))
            .map_or(id, String::as_str);
        let e = winner(self.tx, target, k)?;
        let viewer = a.text("viewerId")?;
        if e.purged
            || e.deleted
            || !e.audience_ids.iter().any(|p| p == viewer)
            || sc::person_name(self.tx, viewer).is_err()
            || sc::story(self.tx, target).is_err()
        {
            return Ok(());
        }
        let mut a = a.clone();
        if target != id {
            a.data["storyId"] = json!(target);
            a.data["id"] = json!(annotation_id(target, a.text("id")?));
            a.provenance.payload_sha256 = sc::payload_hash(&a.data);
        }
        self.entity("read_annotations", &a)
    }
}
pub(super) fn annotation_id(target: &str, id: &str) -> String {
    deterministic("syncann", &format!("{target}\0{id}"), 32)
}
