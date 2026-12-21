use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Version {
    pub version_hash: String,
    parent_hash: Option<String>,
    rev: i64,
    device_id: Option<String>,
    created_at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    #[serde(flatten)]
    pub row: EventRecord,
    pub origin_device_id: Option<String>,
    pub version_hash: String,
    pub version_history: Vec<Version>,
    ancestry_head_chunk_sha256: Option<String>,
    pub swipes: Vec<sc::SyncSwipe>,
    pub thread_event: Option<(String, String, String)>,
    pub usages: Vec<(i64, String, String, String, String)>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    entries: Vec<Version>,
    prev_chunk_sha256: Option<String>,
}

impl Event {
    pub fn load(tx: &Transaction<'_>, story: &str, k: i64) -> Result<Self> {
        let row = winner(tx, story, k)?;
        let id = row.owner_story_id.as_str();
        let version_hash = sc::current_event_hash(tx, id, k)?;
        let version_history=tx.prepare("SELECT version_hash,parent_hash,rev,device_id,created_at FROM event_version_ancestry WHERE story_id=? AND seq=? ORDER BY rev")?.query_map((id,k),|r|Ok(Version{version_hash:r.get(0)?,parent_hash:r.get(1)?,rev:r.get(2)?,device_id:r.get(3)?,created_at:r.get(4)?}))?.collect::<rusqlite::Result<_>>()?;
        let origin_device_id = tx.query_row(
            "SELECT origin_device_id FROM event WHERE story_id=? AND seq=?",
            (id, k),
            |r| r.get(0),
        )?;
        let swipes = sc::sync_swipes(tx, id, k)?;
        let thread_event=tx.query_row("SELECT t.channel,e.op,e.payload_json FROM thread_events e JOIN threads t ON t.id=e.thread_id AND t.story_id=e.story_id WHERE e.story_id=? AND e.seq=?",(id,k),|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let usages=tx.prepare("SELECT position,memory_kind,memory_id,label,story_date FROM memory_generation_usages WHERE story_id=? AND event_seq=? ORDER BY position")?.query_map((id,k),|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            row,
            version_hash,
            version_history,
            origin_device_id,
            ancestry_head_chunk_sha256: None,
            swipes,
            thread_event,
            usages,
        })
    }
    pub fn logical(&self) -> &str {
        identity(&self.row.uid, self.row.origin_uid.as_deref())
    }
    pub fn contains(&self, hash: &str) -> bool {
        self.version_history.iter().any(|v| v.version_hash == hash)
    }
    pub fn ordered(&self, other: &Self) -> bool {
        self.contains(&other.version_hash) || other.contains(&self.version_hash)
    }
    pub fn first_div<'a>(&'a self, other: &Self) -> Result<&'a str> {
        let other: HashSet<_> = other
            .version_history
            .iter()
            .map(|v| &v.version_hash)
            .collect();
        self.version_history
            .iter()
            .find(|v| !other.contains(&v.version_hash))
            .map(|v| v.version_hash.as_str())
            .ok_or_else(invalid)
    }
    pub fn validate(&self) -> Result<()> {
        let e = &self.row;
        if e.uid.trim().is_empty()
            || self.ancestry_head_chunk_sha256.is_some()
            || e.audience_ids.windows(2).any(|p| p[0] >= p[1])
            || self.swipes.windows(2).any(|p| p[0].0 >= p[1].0)
            || (e.purged
                && (!e.deleted
                    || !e.body.is_empty()
                    || e.meta_json != "{}"
                    || e.actor_name.is_some()
                    || e.place.is_some()
                    || !e.audience_ids.is_empty()
                    || !self.swipes.is_empty()
                    || !self.usages.is_empty()))
        {
            return Err(invalid());
        }
        let mut hashes = HashSet::new();
        let mut prev: Option<&Version> = None;
        for v in &self.version_history {
            if v.rev < 1
                || v.parent_hash.as_ref() != prev.map(|p| &p.version_hash)
                || prev.is_some_and(|p| p.rev.checked_add(1) != Some(v.rev))
                || !hashes.insert(&v.version_hash)
                || !is_hash(&v.version_hash)
            {
                return Err(invalid());
            }
            prev = Some(v);
        }
        let head = prev.ok_or_else(invalid)?;
        if head.rev != e.rev
            || head.version_hash != self.version_hash
            || self.version_hash
                != sc::event_version_hash(e, &self.swipes, head.parent_hash.as_deref())?
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn scrub(&mut self) -> Result<()> {
        if self.row.purged {
            return Ok(());
        }
        let r = &mut self.row;
        r.body.clear();
        r.actor_name = None;
        r.place = None;
        r.audience_ids.clear();
        r.meta_json = "{}".into();
        r.purged = true;
        r.deleted = true;
        self.swipes.clear();
        self.usages.clear();
        self.thread_event = None;
        r.rev = r.rev.checked_add(1).ok_or_else(invalid)?;
        let hash = sc::event_version_hash(r, &[], Some(&self.version_hash))?;
        self.version_history.push(Version {
            version_hash: hash.clone(),
            parent_hash: Some(std::mem::replace(&mut self.version_hash, hash)),
            rev: r.rev,
            device_id: self.origin_device_id.clone(),
            created_at: now_ms(),
        });
        Ok(())
    }
    pub fn insert(&self, tx: &Transaction<'_>, target: &str) -> Result<()> {
        let r = &self.row;
        let k = r.seq;
        if !r.purged {
            sc::validate_historical_event_import(
                tx,
                target,
                &r.channel,
                r.actor_id.as_deref(),
                &r.audience_ids,
            )?;
        }
        tx.execute("INSERT INTO event(story_id,seq,uid,origin_uid,at_ms,real_at_ms,channel,kind,actor_id,actor_name,place,body,meta_json,deleted,purged,rev,base_rev,origin_device_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",params![target,k,r.uid,r.origin_uid,r.at_ms,r.real_at_ms,r.channel,r.kind,r.actor_id,r.actor_name,r.place,r.body,r.meta_json,r.deleted,r.purged,r.rev,(r.rev>1).then_some(r.rev-1),self.origin_device_id])?;
        for a in &r.audience_ids {
            tx.execute("INSERT INTO event_audience VALUES(?,?,?)", (target, k, a))?;
        }
        for (index, body, active) in &self.swipes {
            tx.execute(
                "INSERT INTO event_swipes VALUES(?,?,?,?,?,?,?)",
                params![
                    sc::det_swipe_id(target, k, *index),
                    target,
                    k,
                    index,
                    body,
                    active,
                    r.real_at_ms
                ],
            )?;
        }
        let mut st = tx.prepare("INSERT INTO event_version_ancestry VALUES(?,?,?,?,?,?,?)")?;
        for v in &self.version_history {
            st.execute(params![
                target,
                k,
                v.version_hash,
                v.parent_hash,
                v.rev,
                v.device_id,
                v.created_at
            ])?;
        }
        for (pos, kind, id, label, date) in &self.usages {
            tx.execute(
                "INSERT INTO memory_generation_usages VALUES(?,?,?,?,?,?,?)",
                params![target, k, pos, kind, id, label, date],
            )?;
        }
        if let Some((channel, op, payload)) = &self.thread_event {
            if channel!=&r.channel || tx.execute("INSERT INTO thread_events SELECT ?1,?2,id,?3,?4 FROM threads WHERE story_id=?1 AND channel=?5",params![target,k,op,payload,channel])?!=1{return Err(invalid())}
        }
        Ok(())
    }
}
fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Domain {
    pub fn split_chunks(&mut self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut blobs = BTreeMap::new();
        for e in &mut self.events {
            let n = e.version_history.len().saturating_sub(256);
            if n == 0 {
                continue;
            }
            let rest = e.version_history.split_off(n);
            let older = std::mem::replace(&mut e.version_history, rest);
            for versions in older.chunks(3072) {
                let chunk = Chunk {
                    entries: versions.to_vec(),
                    prev_chunk_sha256: e.ancestry_head_chunk_sha256.take(),
                };
                let data = serde_json::to_vec(&chunk).map_err(|_| invalid())?;
                if data.len() > 1024 * 1024 {
                    return Err(invalid());
                }
                let hash = sha(&data);
                e.ancestry_head_chunk_sha256 = Some(hash.clone());
                blobs.insert(hash, data);
            }
        }
        Ok(blobs.into_iter().collect())
    }
    pub fn expand_chunks(&mut self, mut read: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<()> {
        for e in &mut self.events {
            if e.version_history.len() > 256
                || (e.ancestry_head_chunk_sha256.is_some() && e.version_history.len() != 256)
            {
                return Err(invalid());
            }
            let mut seen = HashSet::new();
            let mut chunks = Vec::new();
            while let Some(hash) = e.ancestry_head_chunk_sha256.take() {
                if !is_hash(&hash) || !seen.insert(hash.clone()) {
                    return Err(invalid());
                }
                let bytes = read(&hash)?;
                if bytes.len() > 1024 * 1024 || sha(&bytes) != hash {
                    return Err(invalid());
                }
                let chunk: Chunk = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if chunk.entries.is_empty() || chunk.entries.len() > 4096 {
                    return Err(invalid());
                }
                chunks.push(chunk.entries);
                e.ancestry_head_chunk_sha256 = chunk.prev_chunk_sha256;
            }
            if !chunks.is_empty() {
                e.version_history = chunks
                    .into_iter()
                    .rev()
                    .flatten()
                    .chain(std::mem::take(&mut e.version_history))
                    .collect();
            }
        }
        Ok(())
    }
}
