//! What a phone as a whole needs: emptying rooms, which story is the phone, whose phone holds how much, and what one person lived through.

use crate::*;
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::Value;

/// Takes the messages of rooms out of the story, and what was kept for those rooms with them.
/// What people remember stays, and so do the rooms of branches that were made earlier.
pub fn clear_rooms(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    channels: &[String],
) -> Result<u32> {
    let mut meta: serde_json::Map<String, Value> =
        serde_json::from_str(&story(tx, story_id)?.meta_json).map_err(|_| INVALID)?;
    let mut cleared = 0;
    let mut gone = vec![];
    for channel in channels {
        validate_channel(channel)?;
        if !["dm:", "group:", "call:"]
            .iter()
            .any(|room| channel.starts_with(room))
        {
            return Err(INVALID);
        }
        let mut seqs = vec![];
        walk(tx, story_id, Some(channel), &[], (1, i64::MAX), true, |e| {
            seqs.push(e.seq);
            Ok(true)
        })?;
        cleared += u32::try_from(seqs.len()).map_err(|_| INVALID)?;
        gone.extend(seqs);
        tx.execute(
            "UPDATE story_threads SET deleted_at=?3,updated_at=?3 WHERE story_id=?1 AND channel=?2 AND deleted_at IS NULL",
            params![story_id, channel, now_ms()],
        )?;
        tx.execute(
            "UPDATE scheduled_events SET status='cancelled',updated_at=?3 WHERE story_id=?1 AND channel=?2 AND status='pending'",
            params![story_id, channel, now_ms()],
        )?;
        if let Some(Value::Object(rooms)) = meta.get_mut("rooms") {
            rooms.remove(channel);
        }
        if let Some(Value::Array(later)) = meta.get_mut("later") {
            later.retain(|one| one["channel"] != channel.as_str());
        }
    }
    delete_events(tx, hook, story_id, &gone)?;
    tx.execute(
        "UPDATE story SET meta_json=?,updated_at=? WHERE id=?",
        params![Value::Object(meta).to_string(), now_ms(), story_id],
    )?;
    bump_revision(tx)?;
    Ok(cleared)
}

/// Two devices that wrote on one phone leave a branch of it. That is a story like any other: it is
/// listed, and nobody writes first in it. Only when the phone was given up for it is it the phone.
/// Every device comes to the same answer, whatever it hears of last.
pub fn settle_phones(tx: &Transaction<'_>) -> Result<()> {
    let branches = tx
        .prepare(
            "SELECT b.id FROM story b JOIN story p ON p.id=coalesce(b.parent_id,b.conflict_source_story_id)
             WHERE json_extract(b.meta_json,'$.daily')=1 AND json_extract(p.meta_json,'$.daily')=1
             AND p.deleted_at IS NULL AND p.purged=0",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for id in branches {
        leave_phone(tx, &id)?;
    }
    let given_up = tx
        .prepare(
            "SELECT id FROM story p WHERE id='daily-'||persona_id AND (deleted_at IS NOT NULL OR purged=1)
             AND NOT EXISTS(SELECT 1 FROM story WHERE persona_id=p.persona_id AND deleted_at IS NULL
             AND purged=0 AND json_extract(meta_json,'$.daily')=1)",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for id in given_up {
        let family = serde_json::json!(conflict_family_stories(tx, &id)?);
        let latest = tx
            .query_row(
                "SELECT coalesce(parent_id,conflict_source_story_id),id FROM story
                 WHERE id IN (SELECT value FROM json_each(?)) AND deleted_at IS NULL AND purged=0
                 ORDER BY fork_seq DESC,id LIMIT 1",
                [family],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        if let Some((left, branch)) = latest {
            take_over(tx, &left, &branch)?;
        }
    }
    Ok(())
}
/// Makes a branch of the phone a story like any other.
pub fn leave_phone(tx: &Transaction<'_>, branch: &str) -> Result<()> {
    let left = tx.execute(
        "UPDATE story SET meta_json=json_remove(meta_json,'$.daily')
         WHERE id=? AND json_extract(meta_json,'$.daily')=1",
        [branch],
    )?;
    if left == 1 {
        tx.execute(
            "UPDATE proactive_policies SET enabled=0 WHERE story_id=?",
            [branch],
        )?;
    }
    Ok(())
}
/// The person keeps a branch and not the story it left. If that was the phone, now the branch is.
pub fn move_phone(tx: &Transaction<'_>, from: &str, to: &str) -> Result<()> {
    if tx
        .prepare("SELECT 1 FROM story WHERE id=? AND json_extract(meta_json,'$.daily')=1")?
        .exists([from])?
    {
        take_over(tx, from, to)?;
    }
    Ok(())
}
/// Whoever may write first on the phone still may.
fn take_over(tx: &Transaction<'_>, phone: &str, branch: &str) -> Result<()> {
    tx.execute(
        "UPDATE story SET meta_json=json_set(meta_json,'$.daily',json('true')) WHERE id=?",
        [branch],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO proactive_policies
         SELECT ?2,enabled,quiet_start_minute,quiet_end_minute,min_cooldown_ms,busy_debounce_ms,
         max_daily_proactive,chattiness_milli,updated_at FROM proactive_policies WHERE story_id=?1",
        [phone, branch],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneOwner {
    pub persona_id: String,
    /// None until the phone was opened once.
    pub story_id: Option<String>,
    pub contacts: u32,
    pub rooms: u32,
    pub messages: u32,
    /// Pictures that were sent or hang on a wall. One that is used twice counts once.
    pub picture_bytes: i64,
}
/// The phones outside of stories, one for each persona.
pub fn phone_owners(tx: &Transaction<'_>) -> Result<Vec<PhoneOwner>> {
    let personas = tx
        .prepare(
            "SELECT p.id,(SELECT s.id FROM story s WHERE s.persona_id=p.id AND s.deleted_at IS NULL AND s.purged=0
               AND json_extract(s.meta_json,'$.daily')=1 ORDER BY s.created_at,s.id LIMIT 1)
             FROM person p WHERE p.kind='persona' AND p.deleted_at IS NULL ORDER BY p.created_at,p.id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, Option<String>)>>>()?;
    personas
        .into_iter()
        .map(|(persona_id, story_id)| match story_id {
            Some(id) => measured(tx, persona_id, id),
            None => Ok(PhoneOwner {
                persona_id,
                ..Default::default()
            }),
        })
        .collect()
}
fn measured(tx: &Transaction<'_>, persona_id: String, id: String) -> Result<PhoneOwner> {
    let contacts = tx.query_row(
        "SELECT count(*) FROM story_cast c JOIN person p ON p.id=c.person_id JOIN story s ON s.id=c.story_id
         WHERE c.story_id=? AND p.deleted_at IS NULL AND p.kind<>'persona' AND p.id NOT IN
         (SELECT value FROM json_each(coalesce(json_extract(s.meta_json,'$.contacts.hidden'),'[]')))",
        [&id],
        |r| r.get(0),
    )?;
    let (rooms, messages) = tx.query_row(
        "SELECT count(DISTINCT channel),count(*) FROM event WHERE story_id=? AND deleted=0 AND purged=0
         AND (channel GLOB 'dm:*' OR channel GLOB 'group:*') AND kind NOT IN ('variables','caught_up','chapter','illustration')",
        [&id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let picture_bytes = tx
        .query_row(
            "WITH used(sha) AS (
               SELECT j.value FROM event e,json_tree(e.meta_json) j WHERE e.story_id=?1 AND e.deleted=0 AND e.purged=0
                 AND length(e.meta_json)>64 AND j.type='text' AND length(j.value)=64
               UNION SELECT j.value FROM story s,json_tree(s.meta_json) j WHERE s.id=?1 AND j.type='text' AND length(j.value)=64)
             SELECT coalesce(sum(byte_len),0) FROM sync_blobs WHERE mime_type LIKE 'image/%' AND sha256 IN (SELECT sha FROM used)",
            [&id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(PhoneOwner {
        persona_id,
        story_id: Some(id),
        contacts,
        rooms,
        messages,
        picture_bytes,
    })
}

const FURTHEST_LOOK: usize = 2_000;
/// The latest entries that `person` was part of or was told about, oldest first.
pub fn lived_by(
    tx: &Transaction<'_>,
    story_id: &str,
    person: &str,
    most: usize,
    counts: impl Fn(&EventRecord) -> bool,
) -> Result<Vec<EventRecord>> {
    let viewers = [person.to_owned()];
    let mut found = vec![];
    walk_known(tx, story_id, "scene", &viewers, (1, i64::MAX), true, |e| {
        if counts(&e) {
            found.push(e);
        }
        Ok(found.len() < most)
    })?;
    let (mut looked, mut heard) = (0, 0);
    walk_outside(tx, story_id, "scene", |e| {
        looked += 1;
        if e.audience_ids.iter().any(|id| id == person) && counts(&e) {
            heard += 1;
            found.push(e);
        }
        Ok(heard < most && looked < FURTHEST_LOOK)
    })?;
    found.sort_by_key(|e| e.seq);
    Ok(found.split_off(found.len().saturating_sub(most)))
}
