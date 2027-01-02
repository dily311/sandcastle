use crate::{
    add_cast, fork_surfaces, model::*, new_id, now_ms, surfaces_installed, Result,
    StoryCoreError as Error, INVALID,
};
use chrono::{DateTime, Local};
use rusqlite::{params, OptionalExtension, Row, Transaction};

// Both cutoffs are cumulative, including when an intermediate shadow is bypassed.
pub const LINE: &str = "WITH RECURSIVE line(story_id,depth,upto_seq,upto_rev) AS (
 SELECT id,0,9223372036854775807,9223372036854775807 FROM story WHERE id=?1
 UNION ALL SELECT s.parent_id,l.depth+1,min(l.upto_seq,s.fork_seq),min(l.upto_rev,s.fork_revision)
 FROM line l JOIN story s ON s.id=l.story_id WHERE s.parent_id IS NOT NULL
)";
pub type LineageEntry = (String, i64, i64, i64);
pub fn lineage_of(tx: &Transaction<'_>, id: &str) -> Result<Vec<LineageEntry>> {
    let mut stmt = tx.prepare(&format!("{LINE} SELECT * FROM line ORDER BY depth"))?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn bump_revision(tx: &Transaction<'_>) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE story_meta SET revision=revision+1 WHERE id=1 RETURNING revision",
        [],
        |r| r.get(0),
    )?)
}

const STORY_MISSING: Error = Error::Domain("STORY_NOT_FOUND");
const PERSON_MISSING: Error = Error::Domain("PERSON_NOT_FOUND");
pub fn tip_seq(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    tx.query_row(
        "SELECT max(coalesce(fork_seq, 0), coalesce((SELECT max(seq) FROM event WHERE story_id=?1),
                 0))
             FROM story WHERE id=?1 AND deleted_at IS NULL AND purged=0",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

/// Also answers for trashed and purged stories, whose tombstones keep synchronizing.
pub fn tip_seq_including_deleted(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    tx.query_row(
        "SELECT max(coalesce(fork_seq, 0), coalesce((SELECT max(seq) FROM event WHERE story_id=?1),
                 0))
             FROM story WHERE id=?1",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

fn person_row(r: &Row<'_>) -> rusqlite::Result<PersonRecord> {
    Ok(PersonRecord {
        id: r.get("id")?,
        kind: r.get("kind")?,
        name: r.get("name")?,
        card_json: r.get("card_json")?,
        meta_json: r.get("meta_json")?,
        deleted_at_ms: r.get("deleted_at")?,
        created_at_ms: r.get("created_at")?,
        updated_at_ms: r.get("updated_at")?,
    })
}

pub fn person(tx: &Transaction<'_>, id: &str) -> Result<PersonRecord> {
    tx.query_row(
        "SELECT * FROM person WHERE id = ?1 AND deleted_at IS NULL",
        [id],
        person_row,
    )
    .optional()?
    .ok_or(PERSON_MISSING)
}

pub fn person_name(tx: &Transaction<'_>, id: &str) -> Result<String> {
    tx.query_row(
        "SELECT name FROM person WHERE id=? AND deleted_at IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(PERSON_MISSING)
}

pub fn create_person(tx: &Transaction<'_>, x: CreatePersonInput) -> Result<PersonRecord> {
    bump_revision(tx)?;
    Ok(tx.query_row(
        "INSERT INTO person(id,kind,name,card_json,meta_json,created_at,updated_at)
 VALUES(?1,?2,?3,coalesce(?4,'{}'),coalesce(?5,'{}'),?6,?6) RETURNING *",
        params![
            x.id.unwrap_or_else(new_id),
            x.kind,
            x.name,
            x.card_json,
            x.meta_json,
            now_ms()
        ],
        person_row,
    )?)
}

pub fn list_people(tx: &Transaction<'_>, deleted: bool) -> Result<Vec<PersonRecord>> {
    let mut stmt =
        tx.prepare("SELECT * FROM person WHERE ? OR deleted_at IS NULL ORDER BY created_at,id")?;
    let rows = stmt.query_map([deleted], person_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub struct UpdatePersonInput {
    pub id: String,
    pub name: Option<String>,
    pub card_json: Option<String>,
    pub meta_json: Option<String>,
}

pub fn update_person(tx: &Transaction<'_>, x: UpdatePersonInput) -> Result<PersonRecord> {
    if let Some(ref name) = x.name {
        if name.trim().is_empty() {
            return Err(INVALID);
        }
    }
    if let Some(ref card) = x.card_json {
        if serde_json::from_str::<serde_json::Value>(card).is_err() {
            return Err(INVALID);
        }
    }
    if let Some(ref meta) = x.meta_json {
        if !matches!(
            serde_json::from_str::<serde_json::Value>(meta),
            Ok(serde_json::Value::Object(_))
        ) {
            return Err(INVALID);
        }
    }
    let updated = tx
        .query_row(
            "UPDATE person SET
                 name = coalesce(?2, name),
                 card_json = coalesce(?3, card_json),
                 meta_json = coalesce(?4, meta_json),
                 updated_at = ?5
             WHERE id = ?1 AND deleted_at IS NULL
             RETURNING *",
            params![x.id, x.name, x.card_json, x.meta_json, now_ms()],
            person_row,
        )
        .optional()?
        .ok_or(PERSON_MISSING)?;
    bump_revision(tx)?;
    Ok(updated)
}

pub struct UpdateStoryInput {
    pub id: String,
    pub title: Option<String>,
    pub persona_id: Option<String>,
    pub clear_persona: bool,
    pub meta_json: Option<String>,
    /// Fields that change, and leave the others as they are now. Null takes one out.
    pub meta_patch: Option<String>,
}

fn patched(meta: &str, patch: &str) -> Result<String> {
    type Fields = serde_json::Map<String, serde_json::Value>;
    let mut fields: Fields = serde_json::from_str(meta).unwrap_or_default();
    for (name, value) in serde_json::from_str::<Fields>(patch).map_err(|_| INVALID)? {
        if value.is_null() {
            fields.remove(&name);
        } else {
            fields.insert(name, value);
        }
    }
    serde_json::to_string(&fields).map_err(|_| INVALID)
}

pub fn update_story(tx: &Transaction<'_>, x: UpdateStoryInput) -> Result<StoryRecord> {
    update_story_as(tx, x, false)
}

/// For the engine alone: it may mark or settle a waiting message whose reply is pending.
pub fn engine_update_story(tx: &Transaction<'_>, x: UpdateStoryInput) -> Result<StoryRecord> {
    update_story_as(tx, x, true)
}

fn update_story_as(tx: &Transaction<'_>, x: UpdateStoryInput, engine: bool) -> Result<StoryRecord> {
    if let Some(ref title) = x.title {
        if title.trim().is_empty() {
            return Err(INVALID);
        }
    }
    if let Some(ref pid) = x.persona_id {
        person_name(tx, pid)?;
    }
    if let Some(ref meta) = x.meta_json {
        if !matches!(
            serde_json::from_str::<serde_json::Value>(meta),
            Ok(serde_json::Value::Object(_))
        ) {
            return Err(INVALID);
        }
    }
    let existing = story(tx, &x.id)?;
    let meta = match x.meta_patch {
        Some(patch) => Some(patched(
            x.meta_json.as_deref().unwrap_or(&existing.meta_json),
            &patch,
        )?),
        None => x.meta_json,
    };
    let next_persona = if x.clear_persona {
        None
    } else if x.persona_id.is_some() {
        x.persona_id
    } else {
        existing.persona_id.clone()
    };
    let persona_changed = next_persona != existing.persona_id;
    let meta = match meta {
        Some(meta) => {
            let kept = crate::visibility::reconcile_story_meta_as(
                tx,
                &x.id,
                existing.persona_id.as_deref(),
                &existing.meta_json,
                &meta,
                engine,
            )?;
            if persona_changed && later_of(&kept) != later_of(&existing.meta_json) {
                return Err(INVALID);
            }
            Some(kept)
        }
        None => None,
    };
    let updated = tx
        .query_row(
            "UPDATE story SET
                 title = coalesce(?2, title),
                 persona_id = ?3,
                 meta_json = coalesce(?4, meta_json),
                 updated_at = ?5
             WHERE id = ?1 AND deleted_at IS NULL AND purged = 0
             RETURNING *",
            params![x.id, x.title, next_persona, meta, now_ms()],
            story_row,
        )
        .optional()?
        .ok_or(STORY_MISSING)?;
    if surfaces_installed(tx)? {
        add_cast(tx, &updated.id, updated.persona_id.iter())?;
    }
    if persona_changed {
        crate::bump_visibility_epoch(tx)?;
    }
    bump_revision(tx)?;
    Ok(updated)
}

fn later_of(meta: &str) -> Option<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(meta)
        .ok()
        .and_then(|m| m.get("later").cloned())
}

fn validate_sha256_hex(s: &str) -> Result<()> {
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(INVALID)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityAssets {
    pub avatar_blob_sha256: Option<String>,
    pub background_blob_sha256: Option<String>,
    pub expressions: Vec<(String, String)>,
}

impl EntityAssets {
    /// Reads what `set_person_assets` and `set_story_assets` wrote.
    pub fn from_meta(meta_json: &str) -> Self {
        let meta: serde_json::Value = serde_json::from_str(meta_json).unwrap_or_default();
        let assets = &meta["assets"];
        let text = |v: &serde_json::Value| v.as_str().map(str::to_owned);
        Self {
            avatar_blob_sha256: text(&assets["avatarBlobSha256"]),
            background_blob_sha256: text(&assets["backgroundBlobSha256"]),
            expressions: assets["expressions"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(label, sha)| Some((label.clone(), text(sha)?)))
                .collect(),
        }
    }
}

fn merge_assets_json(current_meta: &str, assets: &EntityAssets) -> Result<String> {
    if let Some(ref sha) = assets.avatar_blob_sha256 {
        validate_sha256_hex(sha)?;
    }
    if let Some(ref sha) = assets.background_blob_sha256 {
        validate_sha256_hex(sha)?;
    }
    let mut expr_map = serde_json::Map::new();
    for (label, sha) in &assets.expressions {
        let key = label.trim();
        if key.is_empty() {
            return Err(INVALID);
        }
        validate_sha256_hex(sha)?;
        expr_map.insert(
            key.to_owned(),
            serde_json::Value::String(sha.to_lowercase()),
        );
    }
    let mut root: serde_json::Value =
        serde_json::from_str(current_meta).unwrap_or_else(|_| serde_json::json!({}));
    let obj = root.as_object_mut().ok_or(INVALID)?;
    obj.insert(
        "assets".into(),
        serde_json::json!({
            "avatarBlobSha256": assets.avatar_blob_sha256.as_ref().map(|s| s.to_lowercase()),
            "backgroundBlobSha256": assets.background_blob_sha256.as_ref().map(|s| s.to_lowercase()),
            "expressions": serde_json::Value::Object(expr_map),
        }),
    );
    Ok(root.to_string())
}

pub fn set_person_assets(
    tx: &Transaction<'_>,
    person_id: &str,
    assets: &EntityAssets,
) -> Result<PersonRecord> {
    let existing = person(tx, person_id)?;
    let next_meta = merge_assets_json(&existing.meta_json, assets)?;
    update_person(
        tx,
        UpdatePersonInput {
            id: person_id.to_owned(),
            name: None,
            card_json: None,
            meta_json: Some(next_meta),
        },
    )
}

pub fn set_story_assets(
    tx: &Transaction<'_>,
    story_id: &str,
    assets: &EntityAssets,
) -> Result<StoryRecord> {
    let existing = story(tx, story_id)?;
    let next_meta = merge_assets_json(&existing.meta_json, assets)?;
    update_story(
        tx,
        UpdateStoryInput {
            id: story_id.to_owned(),
            title: None,
            persona_id: None,
            clear_persona: false,
            meta_json: Some(next_meta),
            meta_patch: None,
        },
    )
}

/// A story keeps its time as an instant. Its days and hours are those of the device, as on the screens.
pub fn local_time(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local))
}
pub fn story_date(ms: i64) -> String {
    local_time(ms)
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Follows the real time without end, unless the story was given a cap.
pub fn effective_clock(clock: &StoryClockSnapshot, now_real_ms: i64) -> (i64, bool) {
    let stored = clock.stored_clock_at_ms;
    if clock.driver != "realtime" || clock.paused {
        return (stored, false);
    }
    let delta = now_real_ms
        .saturating_sub(clock.anchor_real_at_ms.unwrap_or(now_real_ms))
        .max(0);
    let cap = i64::from(clock.story_cap_hours.unwrap_or(0)) * 3_600_000;
    let exceeded = cap > 0 && delta > cap;
    (
        stored.saturating_add(if exceeded { cap } else { delta }),
        exceeded,
    )
}

fn story_row(r: &Row<'_>) -> rusqlite::Result<StoryRecord> {
    let mut clock = StoryClockSnapshot {
        story_id: r.get("id")?,
        driver: r.get("clock_driver")?,
        stored_clock_at_ms: r.get("clock_at")?,
        anchor_real_at_ms: r.get("clock_anchor_real_at")?,
        paused: r.get("clock_paused")?,
        story_cap_hours: r.get("clock_cap_hours")?,
        effective_clock_at_ms: 0,
        cap_exceeded: false,
    };
    (clock.effective_clock_at_ms, clock.cap_exceeded) = effective_clock(&clock, now_ms());
    Ok(StoryRecord {
        id: r.get("id")?,
        title: r.get("title")?,
        parent_id: r.get("parent_id")?,
        fork_seq: r.get("fork_seq")?,
        fork_revision: r.get("fork_revision")?,
        persona_id: r.get("persona_id")?,
        clock,
        cache_epoch: r.get("cache_epoch")?,
        meta_json: r.get("meta_json")?,
        deleted_at_ms: r.get("deleted_at")?,
        purged: r.get("purged")?,
        created_at_ms: r.get("created_at")?,
        updated_at_ms: r.get("updated_at")?,
    })
}

pub fn story(tx: &Transaction<'_>, id: &str) -> Result<StoryRecord> {
    tx.query_row(
        "SELECT * FROM story WHERE id=? AND deleted_at IS NULL AND purged=0",
        [id],
        story_row,
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

pub fn create_story(tx: &Transaction<'_>, x: CreateStoryInput) -> Result<StoryRecord> {
    create_story_at(tx, x, now_ms())
}

/// A fixed anchor allows optimistic projection of an explicitly scripted new story.
pub fn create_story_at(
    tx: &Transaction<'_>,
    x: CreateStoryInput,
    sample: i64,
) -> Result<StoryRecord> {
    if let Some(id) = &x.persona_id {
        person_name(tx, id)?;
    }
    bump_revision(tx)?;
    let record = tx.query_row(
        "INSERT INTO story(id, title, persona_id, clock_driver, clock_at, clock_cap_hours,
                 meta_json, created_at, updated_at, clock_anchor_real_at)
             VALUES(?1,?2,?3,?4,?5,?6, coalesce(?7, '{}'),?8,?8,
                 CASE WHEN ?4='realtime' THEN ?8 END) RETURNING *",
        params![
            x.id.unwrap_or_else(new_id),
            x.title,
            x.persona_id,
            x.clock_driver,
            x.initial_clock_at_ms,
            x.clock_cap_hours,
            x.meta_json,
            sample,
        ],
        story_row,
    )?;
    if surfaces_installed(tx)? {
        add_cast(tx, &record.id, record.persona_id.iter())?;
    }
    if record.meta_json.contains("initialClockSnapshot") || record.meta_json.contains("\"later\"") {
        let meta = crate::reconcile_story_meta(
            tx,
            &record.id,
            record.persona_id.as_deref(),
            "{}",
            &record.meta_json,
        )?;
        tx.execute(
            "UPDATE story SET meta_json=? WHERE id=?",
            params![meta, record.id],
        )?;
    }
    if crate::user_scripts_installed(tx)? {
        crate::set_initial_clock(
            tx,
            &record.id,
            &crate::ClockState::of_story(tx, &record.id)?,
        )?;
    }
    story(tx, &record.id)
}

pub fn list_stories(tx: &Transaction<'_>, deleted: bool) -> Result<Vec<StoryRecord>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM story WHERE purged=0 AND (? OR deleted_at IS NULL) ORDER BY created_at,id",
    )?;
    let rows = stmt.query_map([deleted], story_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn set_clock(tx: &Transaction<'_>, x: SetClockInput) -> Result<StoryClockSnapshot> {
    set_clock_with_effects(tx, x, now_ms(), &[], &[])
}

/// Apply the clock and its script journal to one immutable checkpoint. The caller
/// supplies the same real-time sample used to evaluate the transition.
pub fn set_clock_with_effects(
    tx: &Transaction<'_>,
    x: SetClockInput,
    sample: i64,
    entries: &[serde_json::Value],
    audience: &[String],
) -> Result<StoryClockSnapshot> {
    let old = story(tx, &x.story_id)?;
    let c = &old.clock;
    let cap = if x.clear_story_cap == Some(true) {
        None
    } else {
        x.story_cap_hours.or(c.story_cap_hours)
    };
    let at = x
        .clock_at_ms
        .unwrap_or_else(|| effective_clock(c, sample).0);
    bump_revision(tx)?;
    let updated = tx.query_row(
        "UPDATE story SET clock_driver=?2,clock_at=?3,clock_paused=?4,clock_cap_hours=?5,
 clock_anchor_real_at=CASE WHEN ?2='realtime' THEN ?6 END,updated_at=?7 WHERE id=?1 RETURNING *",
        params![
            x.story_id,
            x.driver.as_ref().unwrap_or(&c.driver),
            at,
            x.paused.unwrap_or(c.paused),
            cap,
            sample,
            now_ms()
        ],
        story_row,
    )?;
    if crate::user_scripts_installed(tx)? {
        let offset = crate::calendar_offset(tx, &x.story_id)?;
        let mut checkpoint = crate::ClockState::of_story(tx, &x.story_id)?.checkpoint(offset);
        let meta: serde_json::Value = serde_json::from_str(&old.meta_json).map_err(|_| INVALID)?;
        if !meta["initialClockSnapshot"].is_object()
            && !crate::has_clock_checkpoints(tx, &x.story_id, None)?
        {
            checkpoint["prevClockSnapshot"] = crate::ClockState {
                driver: c.driver.clone(),
                clock_at_ms: c.stored_clock_at_ms,
                anchor_real_at_ms: c.anchor_real_at_ms,
                paused: c.paused,
                cap_hours: c.story_cap_hours.map(i64::from),
            }
            .checkpoint(offset);
        }
        let mut meta = serde_json::json!({"varScope":"story_public","clockSnapshot":checkpoint});
        let kind = if entries.is_empty() {
            "clock"
        } else {
            meta["scriptEffects"] = serde_json::json!(entries);
            "variables"
        };
        let meta = meta.to_string();
        crate::validate_reserved_event_meta("notice:variables", kind, &meta)?;
        crate::append_event(
            tx,
            crate::AppendEventInput {
                story_id: x.story_id,
                uid: None,
                channel: "notice:variables".into(),
                kind: kind.into(),
                actor_id: None,
                place: None,
                body: String::new(),
                at_ms: Some(at),
                audience_ids: audience.to_vec(),
                meta_json: Some(meta),
            },
        )?;
    }
    Ok(updated.clock)
}

/// Branches at `fork_seq`, or after everything the story holds, hidden bookkeeping included.
/// Only a branch from an earlier point looks for the clock of that point.
pub fn fork_story(
    tx: &Transaction<'_>,
    parent: &str,
    fork_seq: Option<i64>,
    title: &str,
) -> Result<StoryRecord> {
    let tip = tip_seq(tx, parent)?;
    let seq = fork_seq.unwrap_or(tip);
    if !(1..=tip).contains(&seq) {
        return Err(Error::Domain("FORK_SEQ_OUT_OF_RANGE"));
    }
    let rev = bump_revision(tx)?;
    let child=tx.query_row(
        "INSERT INTO story(id, title, parent_id, fork_seq, fork_revision, persona_id, clock_driver,
                 clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours, meta_json, created_at,
                 updated_at)
             SELECT ?1,?2, id,?3,?4, persona_id, clock_driver, clock_at, clock_anchor_real_at,
                 clock_paused, clock_cap_hours, meta_json,?5,?5 FROM story WHERE id=?6 RETURNING *",
        params![new_id(), title, seq, rev, now_ms(), parent],
        story_row,
    )?;
    crate::library::fork_library(tx, parent, &child.id, seq)?;
    crate::recompute_all_watermarks(tx, &child.id)?;
    if surfaces_installed(tx)? {
        fork_surfaces(tx, parent, &child.id, seq)?;
    }
    crate::copy_blob_grants(tx, parent, &child.id)?;
    if seq < tip && crate::has_clock_checkpoints(tx, parent, None)? {
        if let Some((clock, _)) =
            crate::reconstruct_branch_clock(tx, &child.id, seq, Some((parent, seq)))?
        {
            crate::set_initial_clock(tx, &child.id, &clock)?;
            crate::apply_clock(tx, &child.id, &clock)?;
            return story(tx, &child.id);
        }
    }
    story(tx, &child.id)
}

/// Only direct, unbranched conversations that can be proved to involve this one character.
/// A removed/deleted cast member or historical participant must not turn a shared story into a solo one.
pub fn solo_story_ids(tx: &Transaction<'_>, person_id: &str) -> Result<Vec<String>> {
    if person(tx, person_id)?.kind != "character" {
        return Err(INVALID);
    }
    let mut stmt = tx.prepare(
        "SELECT s.id FROM story_cast mine JOIN story s ON s.id=mine.story_id
         WHERE mine.person_id=?1 AND s.deleted_at IS NULL AND s.purged=0
         AND s.parent_id IS NULL AND NOT EXISTS (SELECT 1 FROM story child WHERE child.parent_id=s.id)
         AND EXISTS (SELECT 1 FROM person p WHERE p.id=s.persona_id AND p.kind='persona' AND p.deleted_at IS NULL)
         AND coalesce(json_extract(s.meta_json,'$.daily'),0)=0
         AND coalesce(json_extract(s.meta_json,'$.fromDaily'),0)=0
         AND json_extract(s.meta_json,'$.hostId') IS NULL
         AND NOT EXISTS (SELECT 1 FROM story_cast c WHERE c.story_id=s.id
             AND c.person_id<>?1 AND c.person_id<>coalesce(s.persona_id,''))
         AND NOT EXISTS (SELECT 1 FROM event e WHERE e.story_id=s.id AND
             (e.purged=1 OR e.channel LIKE 'group:%' OR e.channel LIKE 'board:%' OR e.channel='feed'
              OR (e.actor_id IS NULL AND e.actor_name IS NOT NULL)
              OR (e.actor_id IS NOT NULL AND e.actor_id<>?1 AND e.actor_id<>coalesce(s.persona_id,''))))
         AND NOT EXISTS (SELECT 1 FROM event_audience a WHERE a.story_id=s.id
             AND a.person_id<>?1 AND a.person_id<>coalesce(s.persona_id,''))
         AND NOT EXISTS (SELECT 1 FROM story_threads r WHERE r.story_id=s.id
             AND (r.surface_kind IN ('group','board') OR EXISTS (SELECT 1 FROM json_each(r.participant_ids_json) p
                WHERE p.type<>'text' OR (p.value<>?1 AND p.value<>coalesce(s.persona_id,'')))))
         ORDER BY s.id",
    )?;
    let rows = stmt.query_map([person_id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Both sets go into the ordinary recoverable trash in one caller-owned write transaction.
/// Exact revalidation prevents adding a story the person did not confirm or dropping a now-shared one.
pub fn trash_person_with_solo_stories(
    tx: &Transaction<'_>,
    person_id: &str,
    expected_ids: &[String],
) -> Result<()> {
    let mut expected = expected_ids.to_vec();
    expected.sort();
    if expected.is_empty() || solo_story_ids(tx, person_id)? != expected {
        return Err(Error::Domain("SOLO_STORIES_CHANGED"));
    }
    soft_delete_all(tx, "story", &expected)?;
    soft_delete(tx, "person", person_id)?;
    Ok(())
}

pub fn soft_delete(tx: &Transaction<'_>, kind: &str, id: &str) -> Result<i64> {
    soft_delete_all(tx, kind, std::slice::from_ref(&id))
}

/// Moves every listed item to the trash, or none when any of them is missing.
pub fn soft_delete_all<S: AsRef<str>>(tx: &Transaction<'_>, kind: &str, ids: &[S]) -> Result<i64> {
    let missing = match kind {
        "person" => PERSON_MISSING,
        "story" => STORY_MISSING,
        _ => return Err(INVALID),
    };
    if ids.is_empty() {
        return Err(INVALID);
    }
    let at = now_ms();
    let mut stmt = tx.prepare(&format!(
        "UPDATE {kind} SET deleted_at=?1,updated_at=?1 WHERE id=?2 AND deleted_at IS NULL"
    ))?;
    for id in ids {
        if stmt.execute(params![at, id.as_ref()])? == 0 {
            return Err(missing);
        }
    }
    if kind == "person" {
        for id in ids {
            crate::host::trash_host(tx, id.as_ref(), at)?;
        }
    } else {
        for id in ids {
            crate::forget_story_approvals(tx, id.as_ref())?;
        }
        crate::bump_visibility_epoch(tx)?;
    }
    bump_revision(tx)?;
    Ok(at)
}
