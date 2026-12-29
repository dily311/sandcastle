use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use std::sync::OnceLock;

// The composition root supplies its existing sha2 implementation. Keep the
// storage crate independent of application/provider dependencies.
type DigestFn = fn(&[u8]) -> [u8; 32];
static PAIR_DIGEST: OnceLock<DigestFn> = OnceLock::new();
pub fn install_pair_digest(digest: DigestFn) {
    PAIR_DIGEST.get_or_init(|| digest);
}

pub fn canonical_pair_channel(prefix: &str, p1: &str, p2: &str) -> Result<String> {
    if !matches!(prefix, "dm" | "letter") || p1 == p2 {
        return Err(INVALID);
    }
    let mut pair = [p1, p2];
    pair.sort();
    let bytes = serde_json::to_vec(&pair).map_err(|_| INVALID)?;
    let digest = PAIR_DIGEST.get().ok_or(StoryCoreError::Configuration)?(&bytes);
    let key = u128::from_be_bytes(digest[..16].try_into().map_err(|_| INVALID)?) >> 32;
    Ok(format!("{prefix}:p_{key:024x}"))
}

pub fn validate_channel(channel: &str) -> Result<()> {
    if script_core::is_story_channel(channel) {
        Ok(())
    } else {
        Err(INVALID)
    }
}

pub fn surfaces_installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='story_threads'")?
        .exists([])?)
}
pub(crate) fn add_cast<'a>(
    tx: &Transaction<'_>,
    story: &str,
    people: impl Iterator<Item = &'a String>,
) -> Result<()> {
    for p in people {
        person_name(tx, p)?;
        tx.execute(
            "INSERT OR IGNORE INTO story_cast VALUES(?,?,?)",
            params![story, p, now_ms()],
        )?;
    }
    Ok(())
}
pub fn require_cast(tx: &Transaction<'_>, story: &str, person: &str) -> Result<()> {
    if person.trim().is_empty() || !tx.prepare(
            "SELECT 1 FROM story_cast c JOIN person p ON p.id=c.person_id WHERE c.story_id=? AND
             p.id=? AND p.deleted_at IS NULL")?.exists([story,person])? {return Err(INVALID)}
    Ok(())
}
pub fn is_pair(channel: &str) -> bool {
    channel.starts_with("dm:p_") || channel.starts_with("letter:p_")
}

pub fn validate_canonical_channel_audience(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    actors: &[String],
    audience: &[String],
) -> Result<()> {
    validate_channel(channel)?;
    if matches!(channel, "scene" | "feed") {
        return Ok(());
    }
    let existing = tx
        .query_row(
            "SELECT participant_ids_json FROM story_threads WHERE story_id=? AND channel=? AND
             deleted_at IS NULL",
            [story, channel],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let prefix = channel.split_once(':').ok_or(INVALID)?.0;
    let pair = is_pair(channel) || (existing.is_some() && matches!(prefix, "dm" | "letter"));
    let mut ids = audience.to_vec();
    ids.sort();
    ids.dedup();
    if pair
        && (ids.len() != 2
            || canonical_pair_channel(prefix, &ids[0], &ids[1])? != channel
            || actors.iter().any(|a| !ids.contains(a)))
    {
        return Err(INVALID);
    }
    if let Some(data) = existing {
        let members: Vec<String> = serde_json::from_str(&data).map_err(|_| INVALID)?;
        if actors.iter().chain(audience).any(|a| !members.contains(a)) || (pair && ids != members) {
            return Err(INVALID);
        }
    }
    Ok(())
}

/// People leave stories and are deleted for good. The rooms and the past they were in stay, so
/// what comes from another device may name anyone.
pub fn validate_historical_thread_import(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    participants: &[String],
) -> Result<()> {
    if participants.is_empty()
        || participants.windows(2).any(|w| w[0] >= w[1])
        || (matches!(channel.split_once(':').map(|v| v.0), Some("dm" | "letter"))
            && !is_pair(channel))
    {
        return Err(INVALID);
    }
    validate_history(tx, story, channel, None, participants)
}
pub fn validate_historical_event_import(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    actor: Option<&str>,
    audience: &[String],
) -> Result<()> {
    let mut known = tx.prepare_cached("SELECT 1 FROM person WHERE id=?")?;
    for person in actor.into_iter().chain(audience.iter().map(String::as_str)) {
        if !known.exists([person])? {
            return Err(INVALID);
        }
    }
    validate_history(tx, story, channel, actor, audience)
}
fn validate_history(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    actor: Option<&str>,
    audience: &[String],
) -> Result<()> {
    validate_channel(channel)?;
    tip_seq_including_deleted(tx, story)?;
    if is_pair(channel)
        && (audience.len() != 2
            || canonical_pair_channel(
                channel.split_once(':').ok_or(INVALID)?.0,
                &audience[0],
                &audience[1],
            )? != channel
            || actor.is_some_and(|a| !audience.iter().any(|p| p == a)))
    {
        return Err(INVALID);
    }
    Ok(())
}

pub fn set_era(tx: &Transaction<'_>, id: &str, skin: &str, labels: &str) -> Result<i64> {
    story(tx, id)?;
    let now = now_ms();
    tx.execute(
            "INSERT INTO story_era_settings VALUES(?,?,?,?) ON CONFLICT(story_id) DO UPDATE SET
             era_skin=excluded.era_skin,custom_labels_json=excluded.custom_labels_json,updated_at=excluded.updated_at",
        params![id, skin, labels, now],
    )?;
    Ok(now)
}

pub struct EraSettings {
    pub story_id: String,
    pub era_skin: String,
    pub custom_labels_json: String,
    pub updated_at_ms: i64,
}

pub fn get_era(tx: &Transaction<'_>, id: &str) -> Result<EraSettings> {
    let s = story(tx, id)?;
    Ok(tx
        .query_row(
            "SELECT era_skin, custom_labels_json, updated_at FROM story_era_settings WHERE story_id = ?1",
            [id],
            |r| {
                Ok(EraSettings {
                    story_id: id.to_owned(),
                    era_skin: r.get(0)?,
                    custom_labels_json: r.get(1)?,
                    updated_at_ms: r.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or(EraSettings {
            story_id: id.to_owned(),
            era_skin: "modern".into(),
            custom_labels_json: "{}".into(),
            updated_at_ms: s.updated_at_ms,
        }))
}

pub fn mark_thread_read(
    tx: &Transaction<'_>,
    story_id: &str,
    thread_id: &str,
    viewer_id: &str,
    seq: Option<i64>,
) -> Result<Thread> {
    story(tx, story_id)?;
    require_cast(tx, story_id, viewer_id)?;
    let (channel, participants_json): (String, String) = tx
        .query_row(
            "SELECT channel, participant_ids_json FROM story_threads
             WHERE id = ?1 AND story_id = ?2 AND deleted_at IS NULL",
            [thread_id, story_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(StoryCoreError::Domain("THREAD_NOT_FOUND"))?;
    let members: Vec<String> = serde_json::from_str(&participants_json).map_err(|_| INVALID)?;
    if !members.iter().any(|m| m == viewer_id) {
        return Err(INVALID);
    }
    let target_seq = match seq {
        Some(n) if n >= 0 => n,
        Some(_) => return Err(INVALID),
        None => {
            let events = timeline(tx, story_id, Some(&channel), &[viewer_id.to_owned()], 1)?.events;
            events.last().map_or(0, |e| e.seq)
        }
    };
    let now = now_ms();
    tx.execute(
        "INSERT INTO thread_read_states(story_id, thread_id, viewer_id, last_read_seq, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(story_id, thread_id, viewer_id) DO UPDATE SET
             last_read_seq = max(last_read_seq, excluded.last_read_seq),
             updated_at = excluded.updated_at",
        params![story_id, thread_id, viewer_id, target_seq, now],
    )?;
    bump_revision(tx)?;
    threads(tx, story_id, Some(viewer_id), Some(&channel))?
        .into_iter()
        .find(|t| t.input.id.as_deref() == Some(thread_id))
        .ok_or(StoryCoreError::Domain("THREAD_NOT_FOUND"))
}

pub struct ThreadInput {
    pub id: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub kind: String,
    pub title: String,
    pub participants: Vec<String>,
    pub muted: bool,
}
pub struct Thread {
    pub input: ThreadInput,
    pub last: i64,
    pub unread: u32,
    /// The newest message in it, and what it says.
    pub said: Option<(i64, String)>,
    pub created: i64,
    pub updated: i64,
}
fn threads(
    tx: &Transaction<'_>,
    id: &str,
    viewer: Option<&str>,
    channel: Option<&str>,
) -> Result<Vec<Thread>> {
    let mut stmt = tx.prepare(
        "SELECT t.*,coalesce(r.last_read_seq,0) last FROM story_threads t LEFT JOIN
         thread_read_states r ON r.story_id=t.story_id AND r.thread_id=t.id AND r.viewer_id=?2
         WHERE t.story_id=?1 AND t.deleted_at IS NULL AND (?2 IS NULL OR ?2 IN (SELECT value FROM
         json_each(t.participant_ids_json))) AND (?3 IS NULL OR t.channel=?3) ORDER BY t.updated_at
         DESC,t.id",
    )?;
    let rows = stmt.query_map(params![id, viewer, channel], |r| {
        Ok(Thread {
            input: ThreadInput {
                id: r.get("id")?,
                story_id: r.get("story_id")?,
                channel: r.get("channel")?,
                kind: r.get("surface_kind")?,
                title: r.get("title")?,
                participants: serde_json::from_str(&r.get::<_, String>("participant_ids_json")?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                muted: r.get("muted")?,
            },
            last: r.get("last")?,
            unread: 0,
            said: None,
            created: r.get("created_at")?,
            updated: r.get("updated_at")?,
        })
    })?;
    let mut all = rows.collect::<rusqlite::Result<Vec<Thread>>>()?;
    for thread in &mut all {
        look_into(tx, id, viewer, thread)?;
    }
    Ok(all)
}
/// Reads a room from its newest message back to where the viewer left off.
fn look_into(
    tx: &Transaction<'_>,
    id: &str,
    viewer: Option<&str>,
    room: &mut Thread,
) -> Result<()> {
    let channel = room.input.channel.clone();
    events::picked(tx, id, &["e.channel=?2"], &channel, |e| {
        let heard = viewer.is_none_or(|who| e.audience_ids.iter().any(|id| id == who));
        if e.channel != channel || !heard {
            return Ok(true);
        }
        let new = e.seq > room.last;
        room.unread += u32::from(viewer.is_some() && new);
        if room.said.is_none() && !BOOKKEEPING.contains(&e.kind.as_str()) {
            room.said = Some((e.seq, e.body));
        }
        Ok(new || room.said.is_none())
    })
}
pub fn list_threads(tx: &Transaction<'_>, id: &str, viewer: &str) -> Result<Vec<Thread>> {
    story(tx, id)?;
    require_cast(tx, id, viewer)?;
    threads(tx, id, Some(viewer), None)
}
pub fn upsert_thread(tx: &Transaction<'_>, mut x: ThreadInput) -> Result<Thread> {
    let id = &x.story_id;
    story(tx, id)?;
    validate_channel(&x.channel)?;
    x.participants.sort();
    if x.participants.is_empty()
        || x.participants.windows(2).any(|w| w[0] == w[1])
        || x.channel.split_once(':').map(|v| v.0) != Some(x.kind.as_str())
    {
        return Err(INVALID);
    }
    if matches!(x.kind.as_str(), "dm" | "letter") {
        if x.participants.len() != 2 {
            return Err(INVALID);
        }
        let canonical = canonical_pair_channel(&x.kind, &x.participants[0], &x.participants[1])?;
        if is_pair(&x.channel) && x.channel != canonical {
            return Err(INVALID);
        }
        x.channel = canonical;
    }
    validate_canonical_channel_audience(tx, id, &x.channel, &[], &x.participants)?;
    for p in &x.participants {
        if p.trim().is_empty()
            || !tx
                .prepare("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?
                .exists([p])?
        {
            return Err(INVALID);
        }
    }
    if let Some(key) = &x.id {
        if !tx.prepare(
            "SELECT 1 FROM story_threads WHERE id=? AND story_id=? AND channel=? AND deleted_at IS
             NULL")?.exists([key,id,&x.channel])? {return Err(StoryCoreError::Domain("THREAD_NOT_FOUND"))}
    }
    add_cast(tx, id, x.participants.iter())?;
    tx.execute(
        "INSERT INTO story_threads VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8,NULL) ON
             CONFLICT(story_id,channel) DO UPDATE SET
             title=?5,participant_ids_json=?6,muted=?7,updated_at=?8,deleted_at=NULL",
        params![
            x.id.unwrap_or_else(new_id),
            id,
            x.channel,
            x.kind,
            x.title,
            json!(x.participants),
            x.muted,
            now_ms()
        ],
    )?;
    threads(tx, id, None, Some(&x.channel))?
        .pop()
        .ok_or(INVALID)
}

pub fn ensure_thread(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    audience: &[String],
) -> Result<()> {
    validate_canonical_channel_audience(tx, story, channel, &[], audience)?;
    let mut ids = audience.to_vec();
    ids.sort();
    ids.dedup();
    let kind = channel.split_once(':').ok_or(INVALID)?.0;
    tx.execute(
        "INSERT INTO story_threads VALUES(?1,?2,?3,?4,?3,?5,0,?6,?6,NULL) ON
             CONFLICT(story_id,channel) DO UPDATE SET updated_at=?6,participant_ids_json=CASE WHEN
             deleted_at IS NULL THEN participant_ids_json ELSE ?5 END,deleted_at=NULL",
        params![new_id(), story, channel, kind, json!(ids), now_ms()],
    )?;
    Ok(())
}

pub struct Dispatch {
    pub kind: String,
    pub sender: String,
    pub recipient: String,
    pub body: String,
}

impl Dispatch {
    fn channel(&self) -> Result<String> {
        let prefix = match self.kind.as_str() {
            "sms" => "dm",
            "letter" => "letter",
            _ => return Err(INVALID),
        };
        canonical_pair_channel(prefix, &self.sender, &self.recipient)
    }
    pub fn authorized(&self, tx: &Transaction<'_>, story: &str) -> Result<bool> {
        if self.sender == self.recipient {
            return Ok(false);
        }
        for who in [&self.sender, &self.recipient] {
            match require_cast(tx, story, who) {
                Err(StoryCoreError::Domain("VALIDATION_ERROR")) => return Ok(false),
                result => result?,
            }
        }
        Ok(true)
    }
    pub fn save(
        &self,
        tx: &Transaction<'_>,
        story: &str,
        draft: Option<&str>,
        position: usize,
    ) -> Result<()> {
        if !self.authorized(tx, story)? {
            return Ok(());
        }
        let channel = self.channel()?;
        if let Some(id) = draft {
            tx.execute(
                "INSERT INTO held_draft_dispatches VALUES(?,?,?,?,?,?,?)",
                params![
                    id,
                    position as i64,
                    self.kind,
                    channel,
                    self.sender,
                    self.recipient,
                    self.body
                ],
            )?;
        } else {
            let mut ids = vec![self.sender.clone(), self.recipient.clone()];
            ids.sort();
            ensure_thread(tx, story, &channel, &ids)?;
            append_event(
                tx,
                AppendEventInput {
                    story_id: story.into(),
                    uid: None,
                    channel,
                    kind: "assistant".into(),
                    actor_id: Some(self.sender.clone()),
                    audience_ids: ids,
                    body: self.body.clone(),
                    place: None,
                    at_ms: None,
                    meta_json: None,
                },
            )?;
        }
        Ok(())
    }
}

pub fn held_draft_dispatches(tx: &Transaction<'_>, draft_id: &str) -> Result<bool> {
    if !surfaces_installed(tx)? {
        return Ok(false);
    }
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM held_draft_dispatches WHERE draft_id=?)",
        [draft_id],
        |r| r.get(0),
    )?)
}

pub(crate) fn held_dispatches(
    tx: &Transaction<'_>,
    draft: &HeldDraft,
    commit: bool,
) -> Result<Vec<Dispatch>> {
    let mut out = vec![];
    if commit {
        let mut stmt = tx.prepare(
            "SELECT surface_kind,target_channel,sender_id,recipient_id,body FROM held_draft_dispatches
             WHERE draft_id=? ORDER BY position")?;
        let rows = stmt.query_map([&draft.id], |r| {
            Ok((
                r.get::<_, String>(1)?,
                Dispatch {
                    kind: r.get(0)?,
                    sender: r.get(2)?,
                    recipient: r.get(3)?,
                    body: r.get(4)?,
                },
            ))
        })?;
        for row in rows {
            let (channel, d) = row?;
            if draft.channel == "scene"
                && draft.actor_id.as_ref() == Some(&d.sender)
                && d.authorized(tx, &draft.story_id)?
                && d.channel()? == channel
            {
                out.push(d)
            }
        }
    }
    tx.execute(
        "DELETE FROM held_draft_dispatches WHERE draft_id=?",
        [&draft.id],
    )?;
    Ok(out)
}

pub(crate) fn fork_surfaces(
    tx: &Transaction<'_>,
    parent: &str,
    child: &str,
    seq: i64,
) -> Result<()> {
    for sql in [
        "INSERT INTO story_cast SELECT ?,person_id,added_at FROM story_cast WHERE story_id=?",
        "INSERT INTO story_era_settings SELECT ?,era_skin,custom_labels_json,updated_at
         FROM story_era_settings WHERE story_id=?",
        "INSERT INTO proactive_policies SELECT ?,enabled,quiet_start_minute,quiet_end_minute,
         min_cooldown_ms,busy_debounce_ms,max_daily_proactive,chattiness_milli,updated_at
         FROM proactive_policies WHERE story_id=?",
    ] {
        tx.execute(sql, [child, parent])?;
    }
    tx.execute(
        "INSERT INTO read_progress SELECT ?,viewer_id,min(last_read_seq,?),chapter_index,updated_at
         FROM read_progress WHERE story_id=?",
        params![child, seq, parent],
    )?;

    // Materialize parent keys before inserting into the same table. Only
    // thread cursors refer to the generated IDs, and must be remapped here.
    for (table, columns, predicate) in [
        (
            "story_threads",
            "channel,surface_kind,title,participant_ids_json,muted,created_at,updated_at,deleted_at",
            "deleted_at IS NULL",
        ),
        (
            "character_routines",
            "precedence_key,person_id,channel_scope,weekday_mask,start_minute,
             end_minute,status,place,label,updated_at",
            "1",
        ),
        (
            "read_annotations",
            "viewer_id,event_seq,event_rev,kind,start_offset,end_offset,
             color,note,created_at,updated_at,deleted_at",
            "deleted_at IS NULL AND event_seq<=?2",
        ),
    ] {
        let mut stmt = tx.prepare(&format!(
            "SELECT id FROM {table} WHERE story_id=?1 AND {predicate}"
        ))?;
        let args = params![parent, seq];
        let keys = stmt
            .query_map(&args[..stmt.parameter_count()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut copy = tx.prepare(&format!(
            "INSERT INTO {table}(id,story_id,{columns})
             SELECT ?,?,{columns} FROM {table} WHERE id=?"
        ))?;
        for old in keys {
            let fresh = new_id();
            copy.execute([&fresh, child, &old])?;
            if table == "story_threads" {
                tx.execute(
                    "INSERT INTO thread_read_states
                     SELECT ?,?,viewer_id,min(last_read_seq,?),updated_at
                     FROM thread_read_states WHERE story_id=? AND thread_id=?",
                    params![child, fresh, seq, parent, old],
                )?;
            }
        }
    }
    Ok(())
}

/// The kind of event that says its actor was told the story up to there.
pub const CAUGHT_UP: &str = "caught_up";
/// Kinds that keep the books of a story and are not something that happened in it.
pub const BOOKKEEPING: [&str; 5] = ["variables", "clock", CAUGHT_UP, "chapter", "illustration"];

/// Who was told the scenes they were not in, and how far.
#[derive(Default)]
pub struct CaughtUp(std::collections::HashMap<String, (i64, Option<String>)>);
impl CaughtUp {
    pub fn load(tx: &Transaction<'_>, story: &str) -> Result<Self> {
        let mut out = std::collections::HashMap::new();
        for e in scenes_of_kind(tx, story, CAUGHT_UP)? {
            if let Some(person) = e.actor_id {
                let meta: serde_json::Value =
                    serde_json::from_str(&e.meta_json).unwrap_or_default();
                let teller = meta["from"].as_str().map(str::to_owned);
                out.insert(person, (e.seq, teller));
            }
        }
        Ok(Self(out))
    }
    /// Whether everyone was there, or was told by someone who was.
    pub fn all_know(&self, people: &[String], seq: i64, heard: &[String]) -> bool {
        people.iter().all(|person| {
            heard.contains(person)
                || (!heard.is_empty()
                    && self.0.get(person).is_some_and(|(upto, teller)| {
                        seq < *upto && teller.as_ref().is_none_or(|t| heard.contains(t))
                    }))
        })
    }
}

/// Hands over what the viewers may know of a room, until `take` has enough and says false.
/// In the scene that is also what they were told.
pub fn walk_known(
    tx: &Transaction<'_>,
    id: &str,
    channel: &str,
    viewers: &[String],
    range: (i64, i64),
    newest_first: bool,
    mut take: impl FnMut(EventRecord) -> Result<bool>,
) -> Result<()> {
    let told = channel == "scene" && !viewers.is_empty();
    let caught = match told {
        true => CaughtUp::load(tx, id)?,
        false => CaughtUp::default(),
    };
    let sought = if told { &[] } else { viewers };
    // Few groups of people talk in one room, so each is checked once.
    let mut allowed = std::collections::HashMap::new();
    walk(tx, id, Some(channel), sought, range, newest_first, |e| {
        if told && !caught.all_know(viewers, e.seq, &e.audience_ids) {
            return Ok(true);
        }
        let who = (e.actor_id.clone(), e.audience_ids.clone());
        let fits = match allowed.get(&who) {
            Some(fits) => *fits,
            None => {
                let actor = e.actor_id.as_slice();
                let fits = match validate_canonical_channel_audience(
                    tx,
                    id,
                    channel,
                    actor,
                    &e.audience_ids,
                ) {
                    Ok(()) => true,
                    Err(StoryCoreError::Domain("VALIDATION_ERROR")) => false,
                    Err(e) => return Err(e),
                };
                allowed.insert(who, fits);
                fits
            }
        };
        Ok(!fits || take(e)?)
    })
}
pub fn authorized_history(
    tx: &Transaction<'_>,
    id: &str,
    channel: &str,
    viewers: &[String],
) -> Result<Vec<EventRecord>> {
    let mut out = vec![];
    walk_known(tx, id, channel, viewers, (1, i64::MAX), false, |e| {
        out.push(e);
        Ok(true)
    })?;
    Ok(out)
}

#[derive(Clone)]
pub struct Handoff {
    pub story_id: String,
    pub from: String,
    pub speakers: Vec<String>,
    pub audience: Vec<String>,
    pub place: Option<String>,
    pub note: Option<String>,
    pub limit: u32,
    pub confirm: bool,
}
pub fn handoff(
    tx: &Transaction<'_>,
    mut x: Handoff,
) -> Result<(Vec<EventRecord>, String, Option<EventRecord>)> {
    validate_channel(&x.from)?;
    if x.from == "scene"
        || x.speakers.is_empty()
        || !x.speakers.iter().all(|id| x.audience.contains(id))
    {
        return Err(INVALID);
    }
    let actor = story(tx, &x.story_id)?.persona_id;
    x.audience.extend(actor.clone());
    x.audience.sort();
    x.audience.dedup();
    for p in &x.audience {
        require_cast(tx, &x.story_id, p)?
    }
    let mut events = authorized_history(tx, &x.story_id, &x.from, &x.audience)?;
    events.drain(..events.len().saturating_sub(x.limit as usize));
    let summary = x
        .note
        .unwrap_or_else(|| format!("Transitioned from {}", x.from));
    let bridge = if x.confirm {
        let seqs: Vec<_> = events.iter().map(|e| e.seq).collect();
        let meta = json!({"handoffFromChannel":x.from,"handoffUpToSeq":seqs.last().copied().unwrap_or(0),"handoffSourceSeqs":seqs});
        Some(append_event(
            tx,
            AppendEventInput {
                story_id: x.story_id,
                uid: None,
                channel: "scene".into(),
                kind: "transition".into(),
                actor_id: actor,
                audience_ids: x.audience,
                body: summary.clone(),
                place: x.place,
                at_ms: None,
                meta_json: Some(meta.to_string()),
            },
        )?)
    } else {
        None
    };
    Ok((events, summary, bridge))
}

pub fn live_handoff(
    tx: &Transaction<'_>,
    story: &str,
    audience: &[String],
) -> Result<Vec<EventRecord>> {
    let heard = |e: &&EventRecord| audience.iter().all(|id| e.audience_ids.contains(id));
    for e in scenes_of_kind(tx, story, "transition")?
        .iter()
        .rev()
        .filter(heard)
    {
        let meta: serde_json::Value = serde_json::from_str(&e.meta_json).map_err(|_| INVALID)?;
        if let (Some(channel), Some(max), Some(seqs)) = (
            meta["handoffFromChannel"].as_str(),
            meta["handoffUpToSeq"].as_i64(),
            meta["handoffSourceSeqs"].as_array(),
        ) {
            if channel == "scene" || validate_channel(channel).is_err() {
                continue;
            }
            let keys: std::collections::HashSet<_> =
                seqs.iter().filter_map(|n| n.as_i64()).collect();
            let range = (keys.iter().copied().min().unwrap_or(1), max.min(e.seq - 1));
            let mut out = vec![];
            walk_known(tx, story, channel, audience, range, false, |x| {
                if keys.contains(&x.seq) && recallable(&x) {
                    out.push(x);
                }
                Ok(true)
            })?;
            return Ok(out);
        }
    }
    Ok(vec![])
}
