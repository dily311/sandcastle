use super::*;
use chrono::{DateTime, NaiveDate};
use std::{cmp::Reverse, collections::HashSet};
use story_core::{self as s, GenerationTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedMemoryRef {
    pub position: u32,
    pub memory_kind: String,
    pub memory_id: String,
    pub label: String,
    pub story_date: String,
}
pub fn record(
    tx: &Transaction<'_>,
    target: &GenerationTarget<'_>,
    used: &[UsedMemoryRef],
) -> Result<()> {
    match target {
        GenerationTarget::Event(e) => {
            let mut stmt =
                tx.prepare_cached("INSERT INTO memory_generation_usages VALUES(?,?,?,?,?,?,?)")?;
            for u in used {
                stmt.execute(params![
                    e.story_id,
                    e.seq,
                    u.position,
                    u.memory_kind,
                    u.memory_id,
                    u.label,
                    u.story_date
                ])?;
            }
        }
        GenerationTarget::Draft(id) => {
            let mut stmt =
                tx.prepare_cached("INSERT INTO held_draft_memory_usages VALUES(?,?,?,?,?,?)")?;
            for u in used {
                stmt.execute(params![
                    id,
                    u.position,
                    u.memory_kind,
                    u.memory_id,
                    u.label,
                    u.story_date
                ])?;
            }
        }
    }
    Ok(())
}
pub fn used_for_event(tx: &Transaction<'_>, story: &str, seq: i64) -> Result<Vec<UsedMemoryRef>> {
    s::story(tx, story)?;
    let e = s::winner(tx, story, seq)?;
    if e.deleted || e.purged {
        return Err(s::EVENT_NOT_FOUND);
    }
    let mut stmt = tx.prepare_cached(
        "SELECT position,memory_kind,memory_id,label,story_date FROM memory_generation_usages
         WHERE story_id=? AND event_seq=? ORDER BY position",
    )?;
    let rows = stmt.query_map(params![e.owner_story_id, seq], |r| {
        Ok(UsedMemoryRef {
            position: r.get(0)?,
            memory_kind: r.get(1)?,
            memory_id: r.get(2)?,
            label: r.get(3)?,
            story_date: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn tokens(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn relative(date: &str, today: Option<NaiveDate>) -> String {
    let Some(today) = today else {
        return String::new();
    };
    let Ok(day) = NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
        return String::new();
    };
    match (today - day).num_days() {
        0 => "today".into(),
        1 => "1 day ago".into(),
        n if n > 1 => format!("{n} days ago"),
        _ => date.into(),
    }
}
pub struct Record {
    pub reference: UsedMemoryRef,
    pub line: String,
    pub pinned: bool,
}

pub fn rank_and_format_memories(m: &MemorySnapshot, corpus: &[String], now: i64) -> Vec<Record> {
    let query: HashSet<_> = corpus.iter().flat_map(|s| tokens(s)).collect();
    let today = DateTime::from_timestamp_millis(now).map(|dt| dt.date_naive());
    let mut matched = HashSet::new();
    let mut ranked = vec![];
    let mut add = |kind: &str,
                   id: &str,
                   mut priority: u8,
                   pinned: bool,
                   seq: i64,
                   date: &str,
                   label: &str,
                   body: String| {
        let score = if query.is_empty() {
            0
        } else {
            matched.clear();
            for text in [label, body.as_str()] {
                for raw in text
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|s| !s.is_empty())
                {
                    let lower = raw.to_lowercase();
                    if query.contains(&lower) {
                        matched.insert(lower);
                    }
                }
            }
            matched.len()
        };
        if pinned {
            priority = 0
        } else if priority == 3 && score == 0 {
            priority = 4
        }
        let relevance = if matches!(priority, 2 | 3) { score } else { 0 };
        let order = if priority == 1 {
            seq
        } else {
            seq.saturating_neg()
        };
        let date = if date.is_empty() {
            m.origin_dates.get(&seq).map_or("", String::as_str)
        } else {
            date
        };
        let reference = UsedMemoryRef {
            position: 0,
            memory_kind: kind.into(),
            memory_id: id.into(),
            label: label.into(),
            story_date: date.into(),
        };
        let time = relative(date, today);
        let time = match (date.is_empty(), time.is_empty() || date == time.as_str()) {
            (true, _) => String::new(),
            (_, true) => format!(" [{date}]"),
            _ => format!(" [{date}, {time}]"),
        };
        let layer = match kind {
            "character_memory" => "character_memories",
            "shared_belief" => "shared_beliefs",
            "character_belief" => "character_beliefs",
            "world_fact" => "world_facts",
            "short_term_note" => "short_term_notes",
            "episode" => "episodes",
            "arc_block" => "arc_blocks",
            _ => kind,
        };
        let line = format!("{layer}{time}: {label} — {body}\n");
        ranked.push((
            (priority, Reverse(relevance), order, id.to_owned()),
            Record {
                reference,
                line,
                pinned,
            },
        ));
    };
    for n in &m.short_term_notes {
        if !n.suppressed && n.status == "active" {
            add(
                "short_term_note",
                &n.id,
                2,
                n.pinned,
                n.origin_seq,
                "",
                &n.note_key,
                n.body.clone(),
            );
        }
    }
    for f in &m.world_facts {
        if !f.suppressed && f.status == "ongoing" {
            add(
                "world_fact",
                &f.id,
                if f.kind == "promise" { 1 } else { 2 },
                f.pinned,
                f.origin_seq,
                &f.story_date,
                &f.title,
                format!("{} {}", f.kind, f.detail),
            );
        }
    }
    for b in &m.beliefs {
        if !b.suppressed && b.status == "active" {
            add(
                "character_belief",
                &b.id,
                3,
                b.pinned,
                b.origin_seq,
                "",
                &b.topic_key,
                format!("{}: {} {}", b.owner_id, b.value, b.detail),
            );
        }
    }
    for b in &m.shared_beliefs {
        add(
            "shared_belief",
            &b.topic_key,
            3,
            false,
            0,
            "",
            &b.topic_key,
            b.value.clone(),
        );
    }
    for c in &m.character_memories {
        if !c.suppressed && c.status == "active" {
            add(
                "character_memory",
                &c.id,
                3,
                c.pinned,
                c.origin_seq,
                &c.story_date,
                &c.topic_key,
                format!("{}: {} {} {}", c.owner_id, c.summary, c.emotion, c.tension),
            );
        }
    }
    for item in m.episodes.iter().chain(&m.arc_blocks) {
        let v = &item.version;
        if !v.suppressed && v.status == "active" {
            add(
                &v.kind,
                &v.id,
                3,
                v.pinned,
                item.end_seq,
                &item.story_date,
                &item.title,
                item.summary.clone(),
            );
        }
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    ranked.into_iter().map(|(_, r)| r).collect()
}
