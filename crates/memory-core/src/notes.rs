use super::*;
use std::collections::HashSet;
use story_core as s;

pub const MAX_NOTES_PER_REPLY: usize = 2;
pub const MAX_NOTE_BODY_CHARS: usize = 200;
const MAX_NOTE_KEY_CHARS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedNote {
    pub explicit_kind: Option<String>,
    pub key: String,
    pub body: String,
    pub done: bool,
}

fn normalize_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "goal" => "goal".into(),
        "intent" => "intent".into(),
        "rule" => "rule".into(),
        _ => "turn".into(),
    }
}

fn parse_attrs(mut s: &str) -> (Option<String>, Option<String>, bool) {
    let mut kind = None;
    let mut key = None;
    let mut done = false;
    while !s.is_empty() {
        s = s.trim_start();
        if s.is_empty() || s == "/" {
            break;
        }
        let name_end = s
            .find(|c: char| c == '=' || c == '/' || c.is_whitespace())
            .unwrap_or(s.len());
        if name_end == 0 {
            s = &s[1..];
            continue;
        }
        let name = s[..name_end].to_ascii_lowercase();
        s = s[name_end..].trim_start();
        let val = if let Some(after_eq) = s.strip_prefix('=') {
            s = after_eq.trim_start();
            if let Some(quote) = s.chars().next().filter(|&c| c == '"' || c == '\'') {
                let rest = &s[quote.len_utf8()..];
                if let Some(end) = rest.find(quote) {
                    let v = &rest[..end];
                    s = &rest[end + quote.len_utf8()..];
                    Some(v.to_owned())
                } else {
                    Some(rest.to_owned())
                }
            } else {
                let end = s
                    .find(|c: char| c.is_whitespace() || c == '/')
                    .unwrap_or(s.len());
                let v = &s[..end];
                s = &s[end..];
                Some(v.to_owned())
            }
        } else {
            None
        };
        match name.as_str() {
            "kind" => {
                if let Some(v) = val.filter(|v| !v.trim().is_empty()) {
                    kind = Some(normalize_kind(&v));
                }
            }
            "key" => {
                if let Some(v) = val {
                    let trimmed = v.trim();
                    if !trimmed.is_empty()
                        && trimmed.chars().count() <= MAX_NOTE_KEY_CHARS
                        && !trimmed.chars().any(char::is_control)
                    {
                        key = Some(trimmed.to_owned());
                    }
                }
            }
            "done" => {
                done = val.as_deref().map(str::trim).is_none_or(|v| {
                    !matches!(v.to_ascii_lowercase().as_str(), "false" | "0" | "no")
                });
            }
            _ => {}
        }
    }
    (kind, key, done)
}

/// Extracts up to 2 valid `<note ...>...</note>` or `<note ... done />` tags from a reply body.
pub fn parse_notes(body: &str) -> Vec<ParsedNote> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() && out.len() < MAX_NOTES_PER_REPLY {
        let Some(pos) = body[i..].find('<') else {
            break;
        };
        let at = i + pos;
        let from_lt = &body[at..];
        let is_note = from_lt.len() >= 5
            && from_lt.is_char_boundary(5)
            && from_lt[..5].eq_ignore_ascii_case("<note")
            && from_lt[5..]
                .chars()
                .next()
                .is_some_and(|c| c == '>' || c == '/' || c.is_ascii_whitespace());
        if !is_note {
            i = at + 1;
            continue;
        }
        let after_head = &from_lt[5..];
        let Some(gt) = after_head.find('>') else {
            break;
        };
        let attr_str = &after_head[..gt];
        let self_closing = attr_str.trim_end().ends_with('/');
        let (explicit_kind, key, done) = parse_attrs(attr_str.trim_end_matches('/'));
        i = at + 5 + gt + 1;
        let inner = if self_closing {
            String::new()
        } else {
            let close_pat = "</note";
            let mut cursor = i;
            let mut found_end = None;
            while let Some(cpos) = body[cursor..].find('<') {
                let cand = cursor + cpos;
                let tail = &body[cand..];
                if tail.len() >= close_pat.len()
                    && tail.is_char_boundary(close_pat.len())
                    && tail[..close_pat.len()].eq_ignore_ascii_case(close_pat)
                {
                    let after_close = &tail[close_pat.len()..];
                    if after_close.starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
                        if let Some(end_gt) = after_close.find('>') {
                            found_end = Some((cand, cand + close_pat.len() + end_gt + 1));
                        }
                        break;
                    }
                }
                cursor = cand + 1;
            }
            let Some((inner_end, next_i)) = found_end else {
                break;
            };
            let raw_inner = body[i..inner_end]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            i = next_i;
            raw_inner
        };

        let Some(key) = key else {
            continue;
        };
        if !done && (inner.is_empty() || inner.chars().count() > MAX_NOTE_BODY_CHARS) {
            continue;
        }
        out.push(ParsedNote {
            explicit_kind,
            key,
            body: if done { String::new() } else { inner },
            done,
        });
    }
    out
}

fn sql_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn scoped_key(key: &str, scene: bool, audience: &[String]) -> Result<String> {
    let suffix = if scene {
        "scene".to_owned()
    } else {
        compress::witness_key(audience)?[..8].to_owned()
    };
    Ok(format!("{key}~{suffix}"))
}

/// A change confined to <note> must not retire an entire extraction span.
/// Only retire automatic versions written by the old reply's note keys.
pub(crate) fn invalidate_reply_notes(
    tx: &Transaction<'_>,
    ctx: &MutationContext<'_>,
    old: &s::EventRecord,
    previous: &[ParsedNote],
) -> Result<()> {
    if previous.is_empty() {
        return Ok(());
    }
    let room = if crate::read::scoped_notes(tx)? {
        format!(
            " AND n.channel={} AND n.audience_key={}",
            sql_text(&old.channel),
            sql_text(&s::audience_key(&old.channel, &old.audience_ids))
        )
    } else {
        String::new()
    };
    let mut keys = Vec::new();
    for note in previous {
        keys.push(note.key.clone());
        keys.push(scoped_key(
            &note.key,
            old.channel == "scene",
            &old.audience_ids,
        )?);
    }
    tx.execute(
        &format!(
            "{LINE} INSERT OR IGNORE INTO memory_invalidations
         SELECT 'short_term_note',n.id,?1,?3,?2 FROM short_term_notes n
         JOIN line l USING(story_id)
         JOIN memory_auto_origins a ON a.memory_kind='short_term_note' AND a.memory_id=n.id
         WHERE n.origin_seq=?2 AND n.origin_seq<=l.upto_seq AND n.created_rev<=l.upto_rev
           AND NOT n.user_override AND n.note_key IN (SELECT value FROM json_each(?4)){room}"
        ),
        params![ctx.branch_id, ctx.seq, ctx.new_rev, serde_json::json!(keys)],
    )?;
    Ok(())
}

fn insert_done_note(
    tx: &Transaction<'_>,
    story_id: &str,
    (kind, note_key): (&str, &str),
    body: &str,
    origin_seq: i64,
    pinned: bool,
    witnesses: &[String],
) -> Result<String> {
    let id = s::new_id();
    let rev = s::bump_revision(tx)?;
    let now = s::now_ms();
    tx.execute(
        "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, status, origin_seq,
                 pinned, created_rev, created_at, updated_at)
         VALUES(?1,?2,?3,?4,?5,'done',?6,?7,?8,?9,?9)",
        params![id, story_id, kind, note_key, body, origin_seq, pinned, rev, now],
    )?;
    set_room(tx, &id, story_id, origin_seq, witnesses)?;
    write::track(
        tx,
        story_id,
        "short_term_note",
        &id,
        &[],
        witnesses.iter().cloned(),
    )?;
    mark_auto(tx, "short_term_note", &id)?;
    tx.execute(
        "INSERT INTO short_term_note_sources VALUES(?,?,?)",
        params![id, story_id, origin_seq],
    )?;
    Ok(id)
}

fn set_room(
    tx: &Transaction<'_>,
    id: &str,
    story: &str,
    seq: i64,
    people: &[String],
) -> Result<()> {
    if crate::read::scoped_notes(tx)? {
        let channel = crate::write::note_channel(tx, story, seq)?;
        tx.execute(
            "UPDATE short_term_notes SET channel=?2,audience_key=?3 WHERE id=?1",
            params![id, channel, s::audience_key(&channel, people)],
        )?;
    }
    Ok(())
}

fn same_audience(
    tx: &Transaction<'_>,
    caught: &s::CaughtUp,
    is_scene: bool,
    now_witnesses: &[String],
    old: &Version,
    is_done: bool,
) -> Result<bool> {
    let before = witnesses(tx, "short_term_note", &old.id)?;
    if is_scene {
        return Ok(before.is_empty() || is_done);
    }
    if crate::read::scoped_notes(tx)? {
        // Only the same people in the same room may change or close a note of a room.
        let mut before = before;
        before.sort();
        before.dedup();
        return Ok(before == now_witnesses);
    }
    let knew = caught.all_know(now_witnesses, old.anchor, &before);
    let shared = !before.is_empty() && before.iter().all(|id| now_witnesses.contains(id));
    Ok(knew && (shared || is_done || matches!(old.status.as_str(), "stale" | "expired")))
}

fn chapter_floor(tx: &Transaction<'_>, story: &str) -> Result<i64> {
    Ok(s::scenes_of_kind(tx, story, "chapter")?
        .iter()
        .map(s::parse_chapter_marker)
        .map(|m| m.after_seq)
        .max()
        .unwrap_or(0))
}

/// Parses `<note>` tags from a committed assistant event and writes them to `short_term_notes`.
pub fn apply_event_notes(tx: &Transaction<'_>, event: &s::EventRecord) -> Result<u32> {
    if event.deleted
        || event.purged
        || event.kind != "assistant"
        || s::literal_draft(&event.meta_json)
    {
        return Ok(0);
    }
    let parsed = parse_notes(&event.body);
    if parsed.is_empty() {
        return Ok(0);
    }
    let is_scene = event.channel == "scene";
    let mut now_witnesses = if is_scene {
        Vec::new()
    } else {
        event.audience_ids.clone()
    };
    now_witnesses.sort();
    now_witnesses.dedup();

    let story_id = &event.story_id;
    let caught = s::CaughtUp::load(tx, story_id)?;
    let mut written = 0u32;

    let scoped = crate::read::scoped_notes(tx)?;
    let room = crate::read::note_scope(
        &event.channel,
        s::audience_key(&event.channel, &now_witnesses),
    );
    for note in parsed {
        let mut prior = winners(tx, story_id, Some("short_term_note"))?;
        if scoped {
            prior.retain(|v| v.in_scope(&room));
        }
        let mut target_key = note.key.clone();
        let any_collision = prior
            .iter()
            .filter(|v| v.key2.as_deref() == Some(target_key.as_str()))
            .collect::<Vec<_>>();
        if !any_collision.is_empty() {
            let mut shares = false;
            for old in &any_collision {
                if same_audience(tx, &caught, is_scene, &now_witnesses, old, note.done)? {
                    shares = true;
                    break;
                }
            }
            if !shares {
                if note.done {
                    continue;
                }
                target_key = scoped_key(&note.key, is_scene, &now_witnesses)?;
            }
        }

        let mut matching = Vec::new();
        for old in prior
            .iter()
            .filter(|v| v.key2.as_deref() == Some(target_key.as_str()))
        {
            if same_audience(tx, &caught, is_scene, &now_witnesses, old, note.done)? {
                matching.push(old);
            }
        }

        let mut blocked = false;
        for old in &matching {
            if protected(tx, old)? || old.suppressed {
                blocked = true;
                break;
            }
            if !matches!(old.status.as_str(), "stale" | "expired") && old.anchor > event.seq {
                blocked = true;
                break;
            }
        }
        if blocked {
            continue;
        }

        let active_olds: Vec<&Version> = matching
            .iter()
            .copied()
            .filter(|v| v.status == "active" && !v.suppressed)
            .collect();

        if note.done {
            for old in active_olds {
                let prev = short_term_note(tx, &old.id)?;
                insert_done_note(
                    tx,
                    story_id,
                    (&old.key1, &target_key),
                    &prev.body,
                    event.seq,
                    old.pinned,
                    &now_witnesses,
                )?;
                written += 1;
            }
            continue;
        }

        let primary_old = active_olds
            .first()
            .copied()
            .or_else(|| matching.first().copied());
        let chosen_kind = note
            .explicit_kind
            .clone()
            .or_else(|| primary_old.map(|o| o.key1.clone()))
            .unwrap_or_else(|| "turn".into());
        let pinned = primary_old.is_some_and(|o| o.pinned);
        // Editing or switching an old reply must not re-open a finished chapter.
        if !pinned
            && matches!(chosen_kind.as_str(), "intent" | "rule")
            && event.seq <= chapter_floor(tx, story_id)?
        {
            continue;
        }

        for old in &active_olds {
            if old.key1 != chosen_kind {
                let prev = short_term_note(tx, &old.id)?;
                insert_done_note(
                    tx,
                    story_id,
                    (&old.key1, &target_key),
                    &prev.body,
                    event.seq,
                    false,
                    &now_witnesses,
                )?;
            }
        }

        let created = upsert_short_term(
            tx,
            UpsertShortTermNoteInput {
                story_id: story_id.clone(),
                kind: chosen_kind,
                note_key: target_key,
                body: note.body,
                origin_seq: Some(event.seq),
                witness_ids: Some(now_witnesses.clone()),
                pinned: Some(pinned),
            },
        )?;
        mark_auto(tx, "short_term_note", &created.id)?;
        tx.execute(
            "INSERT INTO short_term_note_sources VALUES(?,?,?)",
            params![created.id, story_id, event.seq],
        )?;
        written += 1;
    }
    Ok(written)
}

pub(crate) fn sync_mutated_event_notes(
    tx: &Transaction<'_>,
    ctx: &MutationContext<'_>,
    write_notes: bool,
) -> Result<()> {
    if !s::memory_ops_installed(tx)? {
        return Ok(());
    }
    if !ctx.is_delete && write_notes {
        if let Ok(ev) = s::winner(tx, ctx.branch_id, ctx.seq) {
            if !ev.deleted && !ev.purged && ev.kind == "assistant" {
                apply_event_notes(tx, &ev)?;
            }
        }
    }

    let expired_keys: Vec<(String, String, (String, String))> =
        winners_including_deleted(tx, ctx.branch_id, Some("short_term_note"))?
            .into_iter()
            .filter(|v| v.status == "expired")
            .filter_map(|v| {
                let room = v.scope.unwrap_or(("scene".into(), String::new()));
                Some((v.key1, v.key2?, room))
            })
            .collect();
    if expired_keys.is_empty() {
        return Ok(());
    }

    let chapter_floor = if expired_keys
        .iter()
        .any(|(kind, ..)| matches!(kind.as_str(), "intent" | "rule"))
    {
        chapter_floor(tx, ctx.branch_id)?
    } else {
        0
    };

    let inv_sql = format!(
        "{LINE}
         SELECT DISTINCT i.memory_id
         FROM line l
         JOIN memory_invalidations i ON i.story_id = l.story_id
         WHERE i.memory_kind = 'short_term_note'
           AND i.created_rev <= l.upto_rev
           AND i.source_event_seq <= l.upto_seq"
    );
    let invalidated: HashSet<String> = {
        let mut stmt = tx.prepare_cached(&inv_sql)?;
        let rows = stmt.query_map([ctx.branch_id], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };

    let room = if crate::read::scoped_notes(tx)? {
        "t.channel = ?4 AND t.audience_key = ?5"
    } else {
        "?4 IS NOT NULL AND ?5 IS NOT NULL"
    };
    let candidate_sql = format!(
        "{LINE}
         SELECT t.id, t.body, t.status, t.pinned, t.user_override, t.suppressed, t.origin_seq
         FROM line l
         JOIN short_term_notes t ON t.story_id = l.story_id
         WHERE t.kind = ?2 AND t.note_key = ?3 AND {room}
           AND t.origin_seq <= l.upto_seq
           AND t.created_rev <= l.upto_rev
         ORDER BY l.depth ASC, t.created_rev DESC"
    );
    let mut cand_stmt = tx.prepare_cached(&candidate_sql)?;

    for (kind, note_key, (channel, audience)) in expired_keys {
        let chapter_scoped = matches!(kind.as_str(), "intent" | "rule");
        let rows: Vec<(String, String, String, bool, bool, bool, i64)> = cand_stmt
            .query_map(
                params![ctx.branch_id, kind, note_key, channel, audience],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        let mut restore = None;
        for row in rows {
            let (ref prev_id, _, _, pinned, user_override, _, origin_seq) = row;
            if !user_override && invalidated.contains(prev_id) {
                continue;
            }
            if chapter_scoped && !pinned && !user_override && origin_seq <= chapter_floor {
                continue;
            }
            if origin_seq > 0 {
                let Ok(ev) = s::winner(tx, ctx.branch_id, origin_seq) else {
                    continue;
                };
                if ev.deleted || ev.purged {
                    continue;
                }
            }
            restore = Some(row);
            break;
        }
        if let Some((prev_id, body, status, pinned, user_override, suppressed, origin_seq)) =
            restore
        {
            let prev_witnesses = witnesses(tx, "short_term_note", &prev_id)?;
            let was_auto = tx
                .prepare_cached(
                    "SELECT 1 FROM memory_auto_origins WHERE memory_kind='short_term_note' AND memory_id=?",
                )?
                .exists([&prev_id])?;
            let new_id = s::new_id();
            let rev = s::bump_revision(tx)?;
            let now = s::now_ms();
            tx.execute(
                "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, status, origin_seq,
                         pinned, user_override, suppressed, created_rev, created_at, updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
                params![
                    new_id,
                    ctx.branch_id,
                    kind,
                    note_key,
                    body,
                    status,
                    origin_seq,
                    pinned,
                    user_override,
                    suppressed,
                    rev,
                    now
                ],
            )?;
            if crate::read::scoped_notes(tx)? {
                tx.execute(
                    "UPDATE short_term_notes SET channel=?2,audience_key=?3 WHERE id=?1",
                    params![new_id, channel, audience],
                )?;
            }
            write::track(
                tx,
                ctx.branch_id,
                "short_term_note",
                &new_id,
                &[],
                prev_witnesses,
            )?;
            if was_auto {
                mark_auto(tx, "short_term_note", &new_id)?;
            }
            tx.execute(
                "INSERT INTO short_term_note_sources SELECT ?1, ?2, event_seq FROM short_term_note_sources WHERE note_id = ?3",
                params![new_id, ctx.branch_id, prev_id],
            )?;
        }
    }
    Ok(())
}
