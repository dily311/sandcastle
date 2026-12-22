//! Host cards: a card that holds a world with its own cast, and starting stories from one.
//!
//! Belonging to a card is not something that happened in a story, so it is no event. It is kept in
//! the metadata of the member and of the story, which sync and backup already carry.

use crate::*;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// What ties a member to its card, under `host` in the metadata of the person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HostTie {
    pub id: String,
    pub order: i64,
    /// Sends the description every time. Otherwise only when a key, an alias, or the name comes up.
    pub always: bool,
    pub keys: Vec<String>,
    pub aliases: Vec<String>,
}

fn meta(text: &str) -> serde_json::Map<String, Value> {
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => map,
        _ => Default::default(),
    }
}
pub fn tie_of(person: &PersonRecord) -> Option<HostTie> {
    let tie: HostTie = serde_json::from_value(meta(&person.meta_json).remove("host")?).ok()?;
    (!tie.id.is_empty()).then_some(tie)
}
fn with_tie(meta_json: &str, tie: Option<&HostTie>) -> Result<String> {
    let mut map = meta(meta_json);
    match tie {
        Some(tie) => map.insert(
            "host".into(),
            serde_json::to_value(tie).map_err(|_| INVALID)?,
        ),
        None => map.remove("host"),
    };
    Ok(Value::Object(map).to_string())
}

/// The people of a card, in its order.
pub fn host_cast(tx: &Transaction<'_>, host: &str) -> Result<Vec<(PersonRecord, HostTie)>> {
    let ids = tx
        .prepare("SELECT id FROM person WHERE deleted_at IS NULL AND json_extract(meta_json,'$.host.id')=?")?
        .query_map([host], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut cast = vec![];
    for id in ids {
        let member = person(tx, &id)?;
        if let Some(tie) = tie_of(&member) {
            cast.push((member, tie));
        }
    }
    cast.sort_by(|(a, x), (b, y)| {
        (x.order, a.created_at_ms, &a.id).cmp(&(y.order, b.created_at_ms, &b.id))
    });
    Ok(cast)
}
/// The card a story was started from, while the card is still there.
pub fn story_host(tx: &Transaction<'_>, story_id: &str) -> Result<Option<PersonRecord>> {
    // Also asked about a story that has just gone to the trash.
    let host = tx
        .query_row(
            "SELECT json_extract(meta_json,'$.hostId') FROM story WHERE id=?",
            [story_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?;
    match host.flatten() {
        Some(id) => match person(tx, &id) {
            Err(StoryCoreError::Domain("PERSON_NOT_FOUND")) => Ok(None),
            found => found.map(Some),
        },
        None => Ok(None),
    }
}
/// Everyone whose own library items a story uses: its cast, and its card.
pub fn library_owners(tx: &Transaction<'_>, story_id: &str) -> Result<Vec<String>> {
    let mut ids: Vec<_> = list_cast(tx, story_id)?
        .into_iter()
        .map(|c| c.person_id)
        .collect();
    ids.extend(story_host(tx, story_id)?.map(|h| h.id));
    Ok(ids)
}

fn left_out(story_meta: &str) -> Vec<String> {
    strings(meta(story_meta).get("castOff"))
}
fn strings(list: Option<&Value>) -> Vec<String> {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(|v| v.as_str().map(str::to_owned)).collect()
}
/// Remembers that someone was taken out of one story, or lets them back in.
pub(crate) fn leave_out(
    tx: &Transaction<'_>,
    story_id: &str,
    person_id: &str,
    out: bool,
) -> Result<()> {
    let text = story(tx, story_id)?.meta_json;
    let mut map = meta(&text);
    if !map.contains_key("hostId") {
        return Ok(());
    }
    let mut ids = left_out(&text);
    if ids.iter().any(|id| id == person_id) == out {
        return Ok(());
    }
    ids.retain(|id| id != person_id);
    if out {
        ids.push(person_id.into());
        ids.sort();
    }
    map.insert("castOff".into(), json!(ids));
    tx.execute(
        "UPDATE story SET meta_json=?,updated_at=? WHERE id=?",
        params![Value::Object(map).to_string(), now_ms(), story_id],
    )?;
    Ok(())
}
/// Lets every story of a card know everyone in it, except those taken out there. Doing it again
/// changes nothing, on this device or on another one.
pub fn settle_hosts(tx: &Transaction<'_>) -> Result<bool> {
    let mut stmt = tx.prepare(
        "SELECT s.id,s.meta_json,p.id,p.created_at FROM story s
         JOIN person p ON json_extract(p.meta_json,'$.host.id')=json_extract(s.meta_json,'$.hostId')
         WHERE s.purged=0 AND p.deleted_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM story_cast c WHERE c.story_id=s.id AND c.person_id=p.id)",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut changed = false;
    for row in rows.collect::<rusqlite::Result<Vec<_>>>()? {
        let (story_id, story_meta, person_id, at) = row;
        if !left_out(&story_meta).contains(&person_id) {
            tx.execute(
                "INSERT OR IGNORE INTO story_cast(story_id,person_id,added_at) VALUES(?,?,?)",
                params![story_id, person_id, at],
            )?;
            changed = true;
        }
    }
    Ok(changed)
}

pub struct MemberInput {
    /// Absent makes a new person.
    pub id: Option<String>,
    pub name: String,
    pub card_json: Option<String>,
    pub tie: HostTie,
}
pub fn upsert_member(tx: &Transaction<'_>, x: MemberInput) -> Result<PersonRecord> {
    let host = person(tx, &x.tie.id)?;
    if host.kind != "character" || x.name.trim().is_empty() {
        return Err(INVALID);
    }
    let mut tie = x.tie;
    let saved = match x.id {
        Some(id) => {
            let now = person(tx, &id)?;
            if now.kind != "cast" || tie_of(&now).is_some_and(|t| t.id != tie.id) {
                return Err(INVALID);
            }
            update_person(
                tx,
                UpdatePersonInput {
                    id,
                    name: Some(x.name),
                    card_json: x.card_json,
                    meta_json: Some(with_tie(&now.meta_json, Some(&tie))?),
                },
            )?
        }
        None => {
            tie.order = next_order(tx, &tie.id)?;
            create_person(
                tx,
                CreatePersonInput {
                    id: None,
                    kind: "cast".into(),
                    name: x.name,
                    card_json: x.card_json,
                    meta_json: Some(with_tie("{}", Some(&tie))?),
                },
            )?
        }
    };
    settle_hosts(tx)?;
    bump_revision(tx)?;
    Ok(saved)
}
fn next_order(tx: &Transaction<'_>, host: &str) -> Result<i64> {
    Ok(host_cast(tx, host)?
        .last()
        .map_or(0, |(_, tie)| tie.order + 1))
}
pub fn order_members(tx: &Transaction<'_>, host: &str, ids: &[String]) -> Result<()> {
    for (member, mut tie) in host_cast(tx, host)? {
        let at = ids.iter().position(|id| *id == member.id).ok_or(INVALID)? as i64;
        if tie.order != at {
            tie.order = at;
            tx.execute(
                "UPDATE person SET meta_json=?,updated_at=? WHERE id=?",
                params![
                    with_tie(&member.meta_json, Some(&tie))?,
                    now_ms(),
                    member.id
                ],
            )?;
        }
    }
    bump_revision(tx)?;
    Ok(())
}
/// Stories they are already in keep them: what they lived through does not go away.
pub fn release_member(tx: &Transaction<'_>, id: &str) -> Result<()> {
    let member = person(tx, id)?;
    if tie_of(&member).is_none() {
        return Err(INVALID);
    }
    tx.execute(
        "UPDATE person SET meta_json=?,updated_at=? WHERE id=?",
        params![with_tie(&member.meta_json, None)?, now_ms(), id],
    )?;
    bump_revision(tx)?;
    Ok(())
}
/// Copies someone into a card, or out of one as a character. Pictures and their own library come along.
pub fn copy_person(tx: &Transaction<'_>, id: &str, host: Option<&str>) -> Result<PersonRecord> {
    let source = person(tx, id)?;
    if source.kind == "persona" {
        return Err(INVALID);
    }
    let tie = match host {
        Some(host) => Some(HostTie {
            id: person(tx, host)?.id,
            order: next_order(tx, host)?,
            ..tie_of(&source).unwrap_or(HostTie {
                always: true,
                ..Default::default()
            })
        }),
        None => None,
    };
    let made = create_person(
        tx,
        CreatePersonInput {
            id: None,
            kind: if host.is_some() { "cast" } else { "character" }.into(),
            name: source.name,
            card_json: Some(source.card_json),
            meta_json: Some(with_tie(&source.meta_json, tie.as_ref())?),
        },
    )?;
    let own = library_list(tx, None, false)?
        .into_iter()
        .filter(|i| i.scope == "character" && i.scope_id.as_deref() == Some(id));
    for item in own {
        library_upsert(
            tx,
            LibraryInput {
                id: None,
                kind: item.kind,
                name: item.name,
                scope: item.scope,
                scope_id: Some(made.id.clone()),
                enabled: item.enabled,
                sort_order: item.sort_order,
                data_json: item.data_json,
                raw_json: Some(item.raw_json),
            },
        )?;
    }
    if host.is_some() {
        settle_hosts(tx)?;
        bump_revision(tx)?;
    }
    Ok(made)
}

/// Follows a card into the trash, with its people and what belongs to it.
pub(crate) fn trash_host(tx: &Transaction<'_>, id: &str, at: i64) -> Result<()> {
    let cast: Vec<_> = host_cast(tx, id)?.into_iter().map(|(p, _)| p.id).collect();
    if cast.is_empty() {
        return Ok(());
    }
    for member in &cast {
        tx.execute(
            "UPDATE person SET deleted_at=?1,updated_at=?1 WHERE id=?2",
            params![at, member],
        )?;
    }
    for owner in cast.iter().map(String::as_str).chain([id]) {
        tx.execute(
            "UPDATE library_items SET deleted_at=?1,updated_at=?1 WHERE scope='character' AND scope_id=?2 AND deleted_at IS NULL",
            params![at, owner],
        )?;
    }
    Ok(())
}
/// The people that went into the trash together with their card.
pub(crate) fn trashed_with(tx: &Transaction<'_>, host: &str) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "SELECT m.id FROM person m JOIN person h ON h.id=?1 AND m.deleted_at=h.deleted_at
         WHERE json_extract(m.meta_json,'$.host.id')=?1 AND m.id<>?1",
    )?;
    let rows = stmt.query_map([host], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// Call before the card itself comes back. What went at the same moment comes back with it.
pub(crate) fn restore_host(tx: &Transaction<'_>, id: &str, now: i64) -> Result<()> {
    let cast = trashed_with(tx, id)?;
    if cast.is_empty() {
        return Ok(());
    }
    for owner in cast.iter().map(String::as_str).chain([id]) {
        tx.execute(
            "UPDATE library_items SET deleted_at=NULL,updated_at=?1 WHERE scope='character' AND scope_id=?2
             AND deleted_at=(SELECT deleted_at FROM person WHERE id=?3)",
            params![now, owner, id],
        )?;
    }
    for member in &cast {
        tx.execute(
            "UPDATE person SET deleted_at=NULL,updated_at=?1 WHERE id=?2",
            params![now, member],
        )?;
    }
    Ok(())
}

pub enum StartFrom {
    Host(String),
    People(Vec<String>),
    /// The setup of a story, with none of what happened in it.
    Story(String),
}
pub struct StartInput {
    pub from: StartFrom,
    pub title: Option<String>,
    pub persona_id: Option<String>,
    /// Absent takes everyone.
    pub cast_ids: Option<Vec<String>>,
    /// Who says the opening. Nobody does when a card tells it.
    pub opener_id: Option<String>,
    /// The first is told, the others wait as other openings.
    pub openings: Vec<String>,
    /// Added to the metadata, such as which model writes.
    pub meta_json: Option<String>,
    pub writes_first: bool,
}
/// What another story takes over from one with the same setup.
const SETUP: [&str; 7] = [
    "hostId",
    "castOff",
    "castOrder",
    "narrator",
    "generation",
    "look",
    "theme",
];

/// Makes a story with everything in place, or none at all.
pub fn start_story(tx: &Transaction<'_>, x: StartInput) -> Result<StoryRecord> {
    let mut setup = serde_json::Map::new();
    let (title, cast, preset, source) = match &x.from {
        StartFrom::Host(id) => {
            let host = person(tx, id)?;
            setup.insert("hostId".into(), json!(id));
            let cast = host_cast(tx, id)?
                .into_iter()
                .map(|(p, _)| p.id)
                .collect::<Vec<_>>();
            if host.kind != "character" || cast.is_empty() {
                return Err(INVALID);
            }
            let preset = meta(&host.meta_json)
                .get("presetId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            (host.name, cast, preset, None)
        }
        StartFrom::People(ids) => {
            let names = ids.iter().map(|id| person_name(tx, id));
            let title = names.collect::<Result<Vec<_>>>()?.join(", ");
            (title, ids.clone(), None, None)
        }
        StartFrom::Story(id) => {
            let source = story(tx, id)?;
            let saved = meta(&source.meta_json);
            setup.extend(
                SETUP
                    .iter()
                    .filter_map(|key| Some(((*key).to_owned(), saved.get(*key)?.clone()))),
            );
            let cast = list_cast(tx, id)?
                .into_iter()
                .filter(|c| c.kind != "persona")
                .map(|c| c.person_id)
                .collect();
            (source.title.clone(), cast, None, Some(source))
        }
    };
    let chosen = match x.cast_ids {
        Some(ids) if ids.iter().any(|id| !cast.contains(id)) => return Err(INVALID),
        Some(ids) => ids,
        None => cast.clone(),
    };
    if setup.contains_key("hostId") {
        let mut off: Vec<_> = cast.into_iter().filter(|id| !chosen.contains(id)).collect();
        off.extend(source.iter().flat_map(|s| left_out(&s.meta_json)));
        off.sort();
        off.dedup();
        setup.insert("castOff".into(), json!(off));
    }
    setup.extend(x.meta_json.as_deref().map(meta).unwrap_or_default());
    let made = create_story(
        tx,
        CreateStoryInput {
            id: None,
            title: x.title.filter(|t| !t.trim().is_empty()).unwrap_or(title),
            persona_id: x
                .persona_id
                .or(source.as_ref().and_then(|s| s.persona_id.clone())),
            clock_driver: source
                .as_ref()
                .map_or("narrative".into(), |s| s.clock.driver.clone()),
            initial_clock_at_ms: now_ms(),
            clock_cap_hours: source.as_ref().and_then(|s| s.clock.story_cap_hours),
            meta_json: Some(Value::Object(setup).to_string()),
        },
    )?;
    for (at, id) in (now_ms()..).zip(&chosen) {
        person_name(tx, id)?;
        tx.execute(
            "INSERT OR IGNORE INTO story_cast(story_id,person_id,added_at) VALUES(?,?,?)",
            params![made.id, id, at],
        )?;
    }
    match (&source, preset) {
        (Some(source), _) => {
            crate::library::fork_library(tx, &source.id, &made.id, 0)?;
            for r in schedule::list_routines(tx, &source.id, None)? {
                if chosen.contains(&r.person_id) {
                    let routine = schedule::Routine {
                        id: new_id(),
                        precedence: String::new(),
                        scope: r.scope,
                        mask: r.mask,
                        start: r.start,
                        end: r.end,
                        status: r.status,
                        place: r.place,
                        label: r.label,
                    };
                    schedule::upsert_routine(tx, &made.id, &r.person_id, &routine)?;
                }
            }
        }
        (None, Some(preset))
            if tx
                .prepare("SELECT 1 FROM library_items WHERE id=? AND kind='preset' AND deleted_at IS NULL")?
                .exists([&preset])? =>
        {
            story_bind_library(tx, &made.id, Some(&preset), &[])?;
        }
        _ => {}
    }
    if let Some((first, others)) = x.openings.split_first() {
        let mut audience = chosen.clone();
        audience.extend(made.persona_id.clone());
        crate::library::open_story(
            tx,
            &made.id,
            x.opener_id,
            audience,
            first.clone(),
            others.to_vec(),
        )?;
    }
    if x.writes_first {
        let mut policy = schedule::policy(tx, &made.id)?.0;
        policy.enabled = true;
        schedule::set_policy(tx, &made.id, &policy)?;
    }
    story(tx, &made.id)
}

/// Whether a prompt that says `recent` should tell about someone who is not always described.
pub fn comes_up(name: &str, tie: &HostTie, recent: &[String]) -> bool {
    tie.always
        || std::iter::once(name)
            .chain(tie.keys.iter().chain(&tie.aliases).map(String::as_str))
            .map(|key| key.trim().to_lowercase())
            .filter(|key| !key.is_empty())
            .any(|key| recent.iter().any(|text| text.contains(&key)))
}

pub const PRESENCE: &str = "presence";
/// The people of a story who are not in the scene now. Someone who joins later is.
pub fn absent(tx: &Transaction<'_>, story_id: &str) -> Result<Vec<String>> {
    let lineage: Vec<_> = lineage_of(tx, story_id)?
        .into_iter()
        .map(|(id, ..)| id)
        .collect();
    let seqs = tx
        .prepare(
            "SELECT DISTINCT seq FROM event WHERE kind=? AND channel='scene'
             AND story_id IN (SELECT value FROM json_each(?)) ORDER BY seq DESC",
        )?
        .query_map((PRESENCE, json!(lineage).to_string()), |r| {
            r.get::<_, i64>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for seq in seqs {
        let e = match winner(tx, story_id, seq) {
            Err(StoryCoreError::Domain("EVENT_NOT_FOUND")) => continue,
            found => found?,
        };
        // A branch can hold something else at the same place.
        if e.kind == PRESENCE && !e.deleted && !e.purged {
            return Ok(strings(meta(&e.meta_json).get("absentIds")));
        }
    }
    Ok(vec![])
}
/// Writes down who is not in the scene from here on. Everyone who sees the change has lived
/// through it.
pub fn set_absent(
    tx: &Transaction<'_>,
    story_id: &str,
    ids: Vec<String>,
    body: String,
) -> Result<EventRecord> {
    let cast: Vec<_> = list_cast(tx, story_id)?
        .into_iter()
        .filter(|c| c.kind != "persona")
        .map(|c| c.person_id)
        .collect();
    if ids.iter().any(|id| !cast.contains(id)) {
        return Err(INVALID);
    }
    let before = absent(tx, story_id)?;
    let saw = |id: &String| !before.contains(id) || !ids.contains(id);
    let mut audience: Vec<_> = cast.into_iter().filter(saw).collect();
    audience.extend(story(tx, story_id)?.persona_id);
    append_event(
        tx,
        AppendEventInput {
            story_id: story_id.into(),
            uid: None,
            channel: "scene".into(),
            kind: PRESENCE.into(),
            actor_id: None,
            place: None,
            body,
            audience_ids: audience,
            at_ms: None,
            meta_json: Some(json!({ "absentIds": ids }).to_string()),
        },
    )
}
