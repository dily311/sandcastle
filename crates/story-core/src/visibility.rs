//! Who may see what of a story. Every reader and writer of a room asks here first.
use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

pub const STALE_VISIBILITY_EPOCH: StoryCoreError = StoryCoreError::Domain("STALE_VISIBILITY_EPOCH");
pub const RESTORE_GENERATION_MISMATCH: StoryCoreError =
    StoryCoreError::Domain("RESTORE_GENERATION_MISMATCH");
/// Kinds only the app's own bookkeeping writes.
pub const BOOKKEEPING_KINDS: [&str; 2] = ["variables", "clock"];
/// Kept out of what the app shows: they are the app's own notes on an entry.
pub const INTERNAL_EVENT_META_KEYS: [&str; 11] = [
    "bridgeEffects",
    "otherBridgeEffects",
    "scriptEffects",
    "otherScriptEffects",
    "continuationJournal",
    "otherContinuationJournal",
    "scriptRun",
    "varScope",
    "varChannel",
    "varTaintedKeys",
    "clockSnapshot",
];
const VARIABLES_CHANNEL: &str = "notice:variables";

pub fn came_from_phone(story: &StoryRecord) -> bool {
    serde_json::from_str::<Value>(&story.meta_json).is_ok_and(|meta| meta["fromDaily"] == true)
}

/// Outline visibility without loading an event body. A phone import limits
/// private conversations to the story's cast, plus the reader themselves.
pub fn reader_sees_event_fields(
    persona: Option<&str>,
    cast: Option<&[String]>,
    channel: &str,
    audience_ids: &[String],
) -> bool {
    channel == "scene"
        || (channel.starts_with("notice:") && audience_ids.is_empty())
        || persona.is_some_and(|viewer| {
            audience_ids.iter().any(|id| id == viewer)
                && audience_ids
                    .iter()
                    .all(|id| id == viewer || cast.is_none_or(|ids| ids.contains(id)))
        })
}

#[test]
fn outline_visibility_limits_phone_conversations() {
    let cast = ["friend".to_string()];
    let heard = ["me".to_string(), "friend".to_string()];
    assert!(reader_sees_event_fields(None, None, "scene", &heard));
    assert!(reader_sees_event_fields(
        None,
        Some(&[]),
        "notice:illustrations",
        &[]
    ));
    assert!(!reader_sees_event_fields(Some("me"), None, "dm:x", &[]));
    for channel in ["notice:illustrations", "dm:x", "group:x", "letter:x"] {
        assert!(reader_sees_event_fields(
            Some("me"),
            Some(&cast),
            channel,
            &heard
        ));
        assert!(reader_sees_event_fields(Some("me"), None, channel, &heard));
        assert!(!reader_sees_event_fields(
            Some("me"),
            Some(&[]),
            channel,
            &heard
        ));
        assert!(!reader_sees_event_fields(
            Some("other"),
            None,
            channel,
            &heard
        ));
        assert!(!reader_sees_event_fields(None, None, channel, &heard));
    }
}

/// What the caller last saw of who may see what. A change since then stops the call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisibilityFence {
    pub visibility_epoch: Option<i64>,
    pub restore_generation: Option<i64>,
}

pub fn current_restore_generation(tx: &Transaction<'_>) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT restore_generation FROM story_meta WHERE id=1",
        [],
        |r| r.get(0),
    )?)
}

impl VisibilityFence {
    pub fn capture(tx: &Transaction<'_>) -> Result<Self> {
        Ok(Self {
            visibility_epoch: Some(current_visibility_epoch(tx)?),
            restore_generation: Some(current_restore_generation(tx)?),
        })
    }
    pub fn check(&self, tx: &Transaction<'_>) -> Result<()> {
        if let Some(epoch) = self.visibility_epoch {
            if current_visibility_epoch(tx)? != epoch {
                return Err(STALE_VISIBILITY_EPOCH);
            }
        }
        if let Some(generation) = self.restore_generation {
            if current_restore_generation(tx)? != generation {
                return Err(STALE_VISIBILITY_EPOCH);
            }
        }
        Ok(())
    }
    /// A call made before a restore never reaches what the restore brought back.
    pub fn check_restore_first(&self, tx: &Transaction<'_>) -> Result<()> {
        if let Some(generation) = self.restore_generation {
            if current_restore_generation(tx)? != generation {
                return Err(RESTORE_GENERATION_MISMATCH);
            }
        }
        self.check(tx)
    }
    /// Only the restore generation seen now, for later steps of the same call.
    pub fn held_generation(tx: &Transaction<'_>) -> Result<Self> {
        Ok(Self {
            visibility_epoch: None,
            restore_generation: Some(current_restore_generation(tx)?),
        })
    }
    /// Fills what the caller left out with what holds now, so later checks hold it to this moment.
    pub fn pinned(self, tx: &Transaction<'_>) -> Result<Self> {
        self.check(tx)?;
        let now = Self::capture(tx)?;
        Ok(Self {
            visibility_epoch: self.visibility_epoch.or(now.visibility_epoch),
            restore_generation: self.restore_generation.or(now.restore_generation),
        })
    }
}

pub fn active_persona(tx: &Transaction<'_>, story_id: &str) -> Result<Option<String>> {
    Ok(story(tx, story_id)?.persona_id)
}

/// People of the story who are not someone the person has played. Former personas stay in the
/// cast and never count.
pub fn non_persona_cast(tx: &Transaction<'_>, story_id: &str) -> Result<BTreeSet<String>> {
    if !surfaces_installed(tx)? {
        return Ok(BTreeSet::new());
    }
    let mut stmt = tx.prepare_cached(
        "SELECT c.person_id FROM story_cast c JOIN person p ON p.id=c.person_id
         WHERE c.story_id=? AND p.deleted_at IS NULL AND p.kind<>'persona'",
    )?;
    let rows = stmt.query_map([story_id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Everyone the feed of a story is for: the person as played now and the rest of the cast.
pub fn feed_audience(tx: &Transaction<'_>, story_id: &str) -> Result<Vec<String>> {
    let persona = active_persona(tx, story_id)?.ok_or(INVALID)?;
    let mut all = non_persona_cast(tx, story_id)?;
    all.insert(persona);
    Ok(all.into_iter().collect())
}

pub fn is_private_channel(channel: &str) -> bool {
    channel != "scene" && !channel.starts_with("notice:")
}

fn normalized(ids: &[String]) -> Vec<String> {
    ids.iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// A room as the active persona may read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sight {
    pub persona: Option<String>,
    /// None reads every room at once.
    pub channel: Option<String>,
    /// Everyone who must have been there. Holds the persona for every room but the scene.
    pub viewers: Vec<String>,
}

/// Checks what a caller says about who reads, and fills in who must. Leaving viewers out lets the
/// server name them. An empty list, a list without the person as played now, or one naming
/// someone outside the story is refused for any room but the scene.
pub fn authorize_visibility_scope(
    tx: &Transaction<'_>,
    story_id: &str,
    channel: Option<&str>,
    caller_viewers: Option<&[String]>,
) -> Result<Sight> {
    let persona = active_persona(tx, story_id)?;
    let viewers = caller_viewers.map(normalized);
    let Some(channel) = channel.filter(|c| is_private_channel(c)) else {
        if let Some(c) = channel {
            validate_channel(c)?;
        }
        return Ok(Sight {
            persona,
            channel: channel.map(Into::into),
            viewers: viewers.unwrap_or_default(),
        });
    };
    validate_channel(channel)?;
    let persona = persona.ok_or(INVALID)?;
    let viewers = match viewers {
        None => vec![persona.clone()],
        Some(v) if v.is_empty() || !v.contains(&persona) => return Err(INVALID),
        Some(v) => {
            let allowed = non_persona_cast(tx, story_id)?;
            if v.iter().any(|p| *p != persona && !allowed.contains(p)) {
                return Err(INVALID);
            }
            v
        }
    };
    Ok(Sight {
        persona: Some(persona),
        channel: Some(channel.into()),
        viewers,
    })
}

fn meta_of(meta_json: &str) -> Map<String, Value> {
    match serde_json::from_str(meta_json) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// The room a change of variables was made in. Everything else belongs to the room it was said in.
pub fn origin_channel(e: &EventRecord) -> String {
    if e.channel == VARIABLES_CHANNEL {
        let meta = meta_of(&e.meta_json);
        if meta.get("varScope").and_then(Value::as_str) == Some("audience") {
            // An invalid legacy audience must never become a public scene.
            return meta
                .get("varChannel")
                .and_then(Value::as_str)
                .filter(|c| is_private_channel(c) && validate_channel(c).is_ok())
                .unwrap_or_default()
                .into();
        }
        return "scene".into();
    }
    e.channel.clone()
}

impl Sight {
    pub fn scene_all(persona: Option<String>) -> Self {
        Self {
            persona,
            channel: Some("scene".into()),
            viewers: vec![],
        }
    }
    fn heard(&self, audience: &[String]) -> bool {
        self.viewers.iter().all(|v| audience.contains(v))
    }
    fn persona_heard(&self, audience: &[String]) -> bool {
        self.persona.as_ref().is_some_and(|p| audience.contains(p))
    }
    /// Whether this reader may see the entry at all.
    pub fn sees(&self, e: &EventRecord) -> bool {
        let origin = origin_channel(e);
        if origin.is_empty() {
            return false;
        }
        let private = is_private_channel(&origin);
        if e.channel.starts_with("notice:") && e.channel != VARIABLES_CHANNEL {
            return e.audience_ids.is_empty() || self.persona_heard(&e.audience_ids);
        }
        match (&self.channel, private) {
            (_, false) => e.channel == VARIABLES_CHANNEL || self.heard(&e.audience_ids),
            (Some(room), true) => {
                *room == origin
                    && self.persona_heard(&e.audience_ids)
                    && self.heard(&e.audience_ids)
            }
            (None, true) => self.persona_heard(&e.audience_ids) && self.heard(&e.audience_ids),
        }
    }
}

/// Whether the person as played now was among those a room's words were for.
pub fn persona_may_see(persona: Option<&str>, channel: &str, audience: &[String]) -> bool {
    !is_private_channel(channel) || persona.is_some_and(|p| audience.iter().any(|a| a == p))
}

/// Checks who a person says may see what they write into a room.
pub fn authorize_write_audience(
    tx: &Transaction<'_>,
    story_id: &str,
    channel: &str,
    actor: Option<&str>,
    audience: &[String],
) -> Result<()> {
    validate_channel(channel)?;
    if !is_private_channel(channel) {
        return Ok(());
    }
    let persona = active_persona(tx, story_id)?.ok_or(INVALID)?;
    if !audience.contains(&persona) {
        return Err(INVALID);
    }
    let cast = non_persona_cast(tx, story_id)?;
    let fits = |p: &str| p == persona || cast.contains(p);
    if channel == "feed" {
        if actor.is_some_and(|a| !fits(a)) || audience.iter().any(|p| !fits(p)) {
            return Err(INVALID);
        }
    } else if audience
        .iter()
        .any(|p| p != &persona && !cast.contains(p) && is_persona(tx, p))
    {
        return Err(INVALID);
    }
    Ok(())
}

/// Reading marks and read progress belong to the person as played now.
pub fn authorize_viewer(tx: &Transaction<'_>, story_id: &str, viewer: &str) -> Result<()> {
    if active_persona(tx, story_id)?.as_deref() != Some(viewer) {
        return Err(INVALID);
    }
    Ok(())
}

/// A room is for the person as played now. A story nobody plays yet may have rooms of its
/// characters alone, never of a persona played before.
pub fn authorize_room_audience(
    tx: &Transaction<'_>,
    story_id: &str,
    audience: &[String],
) -> Result<()> {
    match active_persona(tx, story_id)? {
        Some(persona) if audience.contains(&persona) => Ok(()),
        Some(_) => Err(INVALID),
        None if audience.iter().any(|p| is_persona(tx, p)) => Err(INVALID),
        None => Ok(()),
    }
}

fn is_persona(tx: &Transaction<'_>, id: &str) -> bool {
    tx.query_row("SELECT kind='persona' FROM person WHERE id=?", [id], |r| {
        r.get::<_, bool>(0)
    })
    .unwrap_or(false)
}

/// The whole room: who is in it as stored, with the person as played now.
pub fn room_audience(tx: &Transaction<'_>, story_id: &str, channel: &str) -> Result<Vec<String>> {
    if channel == "feed" {
        return feed_audience(tx, story_id);
    }
    let persona = active_persona(tx, story_id)?.ok_or(INVALID)?;
    let members = if surfaces_installed(tx)? {
        tx.query_row(
            "SELECT participant_ids_json FROM story_threads WHERE story_id=? AND channel=? AND deleted_at IS NULL",
            [story_id, channel],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    } else {
        None
    };
    let members: Vec<String> = match members {
        Some(m) => serde_json::from_str(&m).map_err(|_| INVALID)?,
        None => {
            let mut heard = vec![];
            walk(
                tx,
                story_id,
                Some(channel),
                std::slice::from_ref(&persona),
                (1, i64::MAX),
                true,
                |e| {
                    heard = e.audience_ids;
                    Ok(false)
                },
            )?;
            heard
        }
    };
    if !members.contains(&persona) {
        return Err(INVALID);
    }
    Ok(normalized(&members))
}

/// What a person may never write through the general event commands.
pub fn guard_generic_event_write(channel: &str, kind: &str, meta_json: Option<&str>) -> Result<()> {
    if channel.starts_with("notice:") || BOOKKEEPING_KINDS.contains(&kind) {
        return Err(INVALID);
    }
    if let Some(meta) = meta_json {
        let meta = meta_of(meta);
        if RESERVED_EVENT_META_KEYS
            .iter()
            .any(|k| meta.contains_key(*k))
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

/// Bookkeeping entries keep the clock and the variables honest. Nobody edits or removes them by hand.
pub fn guard_bookkeeping_mutation(e: &EventRecord) -> Result<()> {
    if e.channel == VARIABLES_CHANNEL || BOOKKEEPING_KINDS.contains(&e.kind.as_str()) {
        return Err(INVALID);
    }
    Ok(())
}

/// Words a script narrated. They are never recalled as something that happened.
pub fn is_script_narration(meta_json: &str) -> bool {
    meta_json.contains("scriptNarrate")
        && serde_json::from_str::<Value>(meta_json).is_ok_and(|m| m["scriptNarrate"] == json!(true))
}

/// Entries recalled across rooms leave out bookkeeping and script narration.
pub fn recallable(e: &EventRecord) -> bool {
    !BOOKKEEPING_KINDS.contains(&e.kind.as_str()) && !is_script_narration(&e.meta_json)
}

/// The entry as the app shows it, without the app's own notes.
pub fn shown_event_meta(meta_json: &str) -> String {
    if !INTERNAL_EVENT_META_KEYS
        .iter()
        .any(|k| meta_json.contains(k))
    {
        return meta_json.to_owned();
    }
    let Ok(Value::Object(mut meta)) = serde_json::from_str::<Value>(meta_json) else {
        return meta_json.to_owned();
    };
    for key in INTERNAL_EVENT_META_KEYS {
        meta.remove(key);
    }
    Value::Object(meta).to_string()
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(Into::into))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the person as played now may see a message that waits to be sent.
pub fn later_visible_to(entry: &Value, persona: Option<&str>) -> bool {
    let Some(persona) = persona else { return false };
    if let Some(owner) = entry.get("personaId").and_then(Value::as_str) {
        return owner == persona;
    }
    let channel = entry
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or("scene");
    if channel == "scene" {
        return true;
    }
    let to = string_list(&entry["to"]);
    match (channel.split_once(':'), to.as_slice()) {
        (Some((prefix @ ("dm" | "letter"), _)), [other]) => {
            canonical_pair_channel(prefix, persona, other).is_ok_and(|c| c == channel)
        }
        _ => false,
    }
}

/// The story's settings as the person as played now may read them.
pub fn shown_story_meta(meta_json: &str, persona: Option<&str>) -> String {
    if !meta_json.contains("\"later\"") {
        return meta_json.to_owned();
    }
    let mut meta = meta_of(meta_json);
    if let Some(Value::Array(later)) = meta.get_mut("later") {
        later.retain(|e| later_visible_to(e, persona));
    } else {
        return meta_json.to_owned();
    }
    Value::Object(meta).to_string()
}

fn local_device(tx: &Transaction<'_>) -> Result<Option<String>> {
    if !sync_v8_installed(tx)? {
        return Ok(None);
    }
    Ok(tx
        .query_row(
            "SELECT device_id FROM sync_device_config WHERE id=1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

const STAMPS: [&str; 4] = [
    "personaId",
    "audienceIds",
    "ownerDeviceId",
    "legacyQuarantined",
];

/// Marks a waiting message whose words went out but whose reply was not admitted yet.
/// Only the engine sets or clears it: a person's settings can neither drop nor forge it.
pub const REPLY_PENDING: &str = "replyPending";

/// Takes the settings a person wrote and keeps what they could not see or may not change.
/// Waiting messages of another persona stay as they were. New ones are stamped with who wrote
/// them, for whom, and on which device. Only the device that wrote one may change it.
pub fn reconcile_story_meta(
    tx: &Transaction<'_>,
    story_id: &str,
    persona: Option<&str>,
    old_json: &str,
    new_json: &str,
) -> Result<String> {
    reconcile_story_meta_as(tx, story_id, persona, old_json, new_json, false)
}

pub(crate) fn reconcile_story_meta_as(
    tx: &Transaction<'_>,
    story_id: &str,
    persona: Option<&str>,
    old_json: &str,
    new_json: &str,
    engine: bool,
) -> Result<String> {
    let old = meta_of(old_json);
    let mut new = meta_of(new_json);
    match old.get("initialClockSnapshot") {
        Some(v) => new.insert("initialClockSnapshot".into(), v.clone()),
        None => new.remove("initialClockSnapshot"),
    };
    let before: Vec<Value> = old
        .get("later")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after: Vec<Value> = match new.get("later") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err(INVALID),
    };
    if before.is_empty() && after.is_empty() {
        return Ok(Value::Object(new).to_string());
    }
    let id_of = |v: &Value| v.get("id").and_then(Value::as_str).map(str::to_owned);
    let device = local_device(tx)?;
    let mut kept: Vec<Value> = before
        .iter()
        .filter(|e| !later_visible_to(e, persona))
        .cloned()
        .collect();
    let hidden: BTreeSet<String> = kept.iter().filter_map(id_of).collect();
    let awaiting = |e: &Value| !engine && e.get(REPLY_PENDING) == Some(&json!(true));
    let mut written = BTreeSet::new();
    for mut entry in after {
        let Some(id) = id_of(&entry) else {
            return Err(INVALID);
        };
        written.insert(id.clone());
        let old_entry = before
            .iter()
            .find(|e| id_of(e).as_deref() == Some(id.as_str()));
        if hidden.contains(&id) {
            if old_entry != Some(&entry) {
                return Err(INVALID);
            }
            continue;
        }
        if let Some(prev) = old_entry.filter(|prev| awaiting(prev)) {
            kept.push(prev.clone());
            continue;
        }
        let Some(obj) = entry.as_object_mut() else {
            return Err(INVALID);
        };
        if !engine {
            obj.remove(REPLY_PENDING);
        }
        match old_entry {
            Some(prev) => {
                let owned = prev.get("legacyQuarantined") != Some(&json!(true))
                    && prev.get("ownerDeviceId").and_then(Value::as_str) == device.as_deref();
                for key in STAMPS {
                    match prev.get(key) {
                        Some(v) => obj.insert(key.into(), v.clone()),
                        None => obj.remove(key),
                    };
                }
                if &entry != prev
                    && (!owned
                        || entry.get("channel") != prev.get("channel")
                        || entry.get("to") != prev.get("to"))
                {
                    return Err(INVALID);
                }
            }
            None => {
                let persona = persona.ok_or(INVALID)?;
                for key in STAMPS {
                    obj.remove(key);
                }
                let channel = obj
                    .get("channel")
                    .and_then(Value::as_str)
                    .unwrap_or("scene")
                    .to_owned();
                let mut audience = string_list(obj.get("to").unwrap_or(&Value::Null));
                audience.push(persona.into());
                let audience = normalized(&audience);
                authorize_write_audience(tx, story_id, &channel, Some(persona), &audience)?;
                obj.insert("personaId".into(), json!(persona));
                obj.insert("audienceIds".into(), json!(audience));
                obj.insert("ownerDeviceId".into(), json!(device));
            }
        }
        kept.push(entry);
    }
    kept.extend(
        before
            .iter()
            .filter(|e| {
                awaiting(e)
                    && id_of(e).is_some_and(|id| !written.contains(&id) && !hidden.contains(&id))
            })
            .cloned(),
    );
    if kept.is_empty() {
        new.remove("later");
    } else {
        new.insert("later".into(), Value::Array(kept));
    }
    Ok(Value::Object(new).to_string())
}

/// Whether this device may send a waiting message by itself or on request.
pub fn may_deliver_later(tx: &Transaction<'_>, story_id: &str, entry: &Value) -> Result<bool> {
    if entry.get("legacyQuarantined") == Some(&json!(true)) {
        return Ok(false);
    }
    let device = local_device(tx)?;
    let persona = active_persona(tx, story_id)?;
    Ok(device.is_some()
        && entry.get("ownerDeviceId").and_then(Value::as_str) == device.as_deref()
        && persona.is_some()
        && entry.get("personaId").and_then(Value::as_str) == persona.as_deref())
}

/// Who may read a picture used in a story room.
pub fn authorize_blob_read(
    tx: &Transaction<'_>,
    sha256: &str,
    story_id: Option<&str>,
    channel: Option<&str>,
    viewers: Option<&[String]>,
) -> Result<()> {
    if !user_scripts_installed(tx)? {
        return Ok(());
    }
    let mut stmt = tx.prepare_cached(
        "SELECT visibility_scope,story_id,channel,audience_ids_json FROM blob_visibility WHERE sha256=?",
    )?;
    let grants = stmt
        .query_map([sha256], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if grants.is_empty() {
        // Stored before anyone kept track, and nothing names it yet: it is its uploader's own.
        return Ok(());
    }
    let mut sight = None;
    for (scope, story, room, audience) in grants {
        let allowed = match scope.as_str() {
            "global" => true,
            "story_public" => story.is_some() && story.as_deref() == story_id,
            "audience" => {
                let (Some(story), Some(room)) = (story, room) else {
                    continue;
                };
                if Some(story.as_str()) != story_id || channel != Some(room.as_str()) {
                    continue;
                }
                if sight.is_none() {
                    sight = Some(authorize_visibility_scope(
                        tx,
                        &story,
                        Some(&room),
                        viewers,
                    )?);
                }
                let audience: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
                sight.as_ref().is_some_and(|s| {
                    s.persona.as_ref().is_some_and(|p| audience.contains(p))
                        && s.viewers.iter().all(|v| audience.contains(v))
                })
            }
            _ => false,
        };
        if allowed {
            return Ok(());
        }
    }
    Err(StoryCoreError::Domain("BLOB_NOT_FOUND"))
}

/// Who may see a picture from now on. A story picture is checked against the room it is for.
pub fn record_blob_scope(
    tx: &Transaction<'_>,
    sha256: &str,
    scope: &str,
    story_id: Option<&str>,
    channel: Option<&str>,
    audience: &[String],
) -> Result<()> {
    if !user_scripts_installed(tx)? {
        return Ok(());
    }
    match scope {
        "global" => grant_blob(tx, sha256, "global", None, None, &[]),
        "story_public" => {
            let story_id = story_id.ok_or(INVALID)?;
            story(tx, story_id)?;
            grant_blob(tx, sha256, "story_public", Some(story_id), None, &[])
        }
        "audience" => {
            let (story_id, channel) = (story_id.ok_or(INVALID)?, channel.ok_or(INVALID)?);
            if !is_private_channel(channel) {
                return Err(INVALID);
            }
            let audience = normalized(audience);
            authorize_write_audience(tx, story_id, channel, None, &audience)?;
            grant_blob(
                tx,
                sha256,
                "audience",
                Some(story_id),
                Some(channel),
                &audience,
            )
        }
        _ => Err(INVALID),
    }
}

/// Pictures this device may list in the shared gallery.
pub fn is_global_blob(tx: &Transaction<'_>, sha256: &str) -> Result<bool> {
    if !user_scripts_installed(tx)? {
        return Ok(true);
    }
    let any: bool = tx
        .prepare_cached("SELECT 1 FROM blob_visibility WHERE sha256=?")?
        .exists([sha256])?;
    if !any {
        return Ok(true);
    }
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM blob_visibility WHERE sha256=? AND visibility_scope='global'",
        )?
        .exists([sha256])?)
}

/// Seqs of the events with these positions that the reader may not see.
pub fn unseen_of(
    tx: &Transaction<'_>,
    story_id: &str,
    sight: &Sight,
    seqs: &[i64],
) -> Result<Vec<i64>> {
    let mut out = vec![];
    for &seq in seqs {
        let e = winner(tx, story_id, seq)?;
        if !sight.sees(&e) {
            out.push(seq);
        }
    }
    Ok(out)
}

/// The event at `seq`, if the person as played now may touch it. Bookkeeping is never touched.
pub fn authorize_event_access(
    tx: &Transaction<'_>,
    story_id: &str,
    seq: i64,
) -> Result<EventRecord> {
    let e = winner(tx, story_id, seq)?;
    let persona = active_persona(tx, story_id)?;
    let sight = Sight {
        persona,
        channel: None,
        viewers: vec![],
    };
    if !sight.sees(&e) {
        return Err(EVENT_NOT_FOUND);
    }
    Ok(e)
}

pub fn set_event_meta_key(
    tx: &Transaction<'_>,
    story_id: &str,
    seq: i64,
    key: &str,
    value: &Value,
) -> Result<()> {
    tx.execute(
        &format!("UPDATE event SET meta_json=json_set(meta_json,'$.{key}',json(?3)) WHERE story_id=?1 AND seq=?2"),
        params![story_id, seq, value.to_string()],
    )?;
    Ok(())
}
