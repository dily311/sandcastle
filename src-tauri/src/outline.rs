//! What is asked of a story as a whole: its contents, the number of an entry, and its pictures.
//! Answered here, so that a long story does not have to go to the screen for it.

use std::collections::HashSet;

use story_core::{self as s, StoryTransaction as Tx};

use crate::generation::prompt::CHAPTER;

/// First words of an entry. A tag is never cut in half.
const WORDS: usize = 160;

/// Whose eyes the story is read with.
struct Reader {
    persona: Option<String>,
    /// Given for a story that began on the everyday phone: talks with others came along, and are not part of it.
    cast: Option<Vec<String>>,
}
impl Reader {
    fn of(tx: &Tx<'_>, id: &str) -> s::Result<Self> {
        let story = s::story(tx, id)?;
        let cast = if crate::generation::came_from_phone(&story) {
            Some(s::list_cast(tx, id)?.into_iter().map(|c| c.person_id).collect())
        } else {
            None
        };
        Ok(Self {
            persona: story.persona_id,
            cast,
        })
    }
    fn sees(&self, tx: &Tx<'_>, e: &s::Skimmed) -> s::Result<bool> {
        if e.channel == "scene" {
            return Ok(true);
        }
        let heard = e.audience(tx)?;
        let known = |id: &String| self.persona.as_ref() == Some(id) || self.cast.as_ref().is_none_or(|cast| cast.contains(id));
        if e.channel.starts_with("notice:") && heard.is_empty() {
            return Ok(true);
        }
        Ok(self.persona.as_ref().is_some_and(|id| heard.contains(id)) && heard.iter().all(known))
    }
    /// The entries of a story, which are what is numbered.
    fn entries(&self, tx: &Tx<'_>, id: &str, look: s::Look<'_>) -> s::Result<Vec<s::Skimmed>> {
        let mut all = vec![];
        for e in s::skim(tx, id, look)? {
            if !s::BOOKKEEPING.contains(&e.kind.as_str()) && self.sees(tx, &e)? {
                all.push(e);
            }
        }
        Ok(all)
    }
}

#[derive(Default)]
pub struct Ask {
    /// Entries of this chapter alone. Without it, of all of them.
    pub chapter: Option<i64>,
    pub after: i64,
    /// None gives the chapters and their counts alone.
    pub limit: usize,
    pub query: String,
    /// Nothing but these.
    pub only: Option<HashSet<i64>>,
    /// These match whatever their words are.
    pub hits: HashSet<i64>,
}
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub number: u32,
    pub seq: i64,
    pub channel: String,
    pub words: String,
}
/// A chapter starts at its own event. What came before the first one has 0.
#[derive(Debug, Default, PartialEq)]
pub struct Chapter {
    pub seq: i64,
    pub title: String,
    /// The number of its first entry.
    pub first: u32,
    pub entries: u32,
    pub matched: u32,
}
pub struct Outline {
    pub chapters: Vec<Chapter>,
    pub entries: Vec<Entry>,
    pub next: Option<i64>,
    pub total: u32,
    pub matched: u32,
}

/// Where each chapter starts, in the order of the story.
fn chapters(tx: &Tx<'_>, id: &str) -> s::Result<Vec<(i64, Chapter)>> {
    let marks = s::scenes_of_kind(tx, id, CHAPTER)?;
    let mut all: Vec<_> = marks.iter().map(s::parse_chapter_marker).map(|m| (m.after_seq, m.seq, m.title)).collect();
    all.sort();
    let named = all.into_iter().map(|(after, seq, title)| {
        (
            after,
            Chapter {
                seq,
                title,
                ..Chapter::default()
            },
        )
    });
    Ok(std::iter::once((0, Chapter::default())).chain(named).collect())
}

pub fn outline(tx: &Tx<'_>, id: &str, ask: &Ask) -> s::Result<Outline> {
    let reader = Reader::of(tx, id)?;
    let mut chapters = chapters(tx, id)?;
    let query = ask.query.trim().to_lowercase();
    let has = |body: &str| plain(body, usize::MAX).to_lowercase().contains(&query);
    let look = if query.is_empty() { s::Look::Nothing } else { s::Look::Body(&has) };
    let all = reader.entries(tx, id, look)?;
    let (mut at, mut matched) = (0, 0);
    let (mut picked, mut more) = (vec![], false);
    for (number, e) in (1..).zip(&all) {
        while chapters.get(at + 1).is_some_and(|(after, _)| e.seq > *after) {
            at += 1;
        }
        let chapter = &mut chapters[at].1;
        if chapter.entries == 0 {
            chapter.first = number;
        }
        chapter.entries += 1;
        if ask.only.as_ref().is_some_and(|only| !only.contains(&e.seq)) || !(e.fits || ask.hits.contains(&e.seq)) {
            continue;
        }
        matched += 1;
        chapter.matched += 1;
        if e.seq > ask.after && ask.chapter.is_none_or(|seq| seq == chapter.seq) {
            if picked.len() < ask.limit {
                picked.push((number, e.seq));
            } else {
                more = true;
            }
        }
    }
    let mut entries = vec![];
    for (number, seq) in picked {
        let e = s::winner(tx, id, seq)?;
        let words = Some(plain(&e.body, WORDS)).filter(|w| !w.is_empty()).or(e.actor_name).unwrap_or_default();
        entries.push(Entry {
            number,
            seq,
            channel: e.channel,
            words,
        });
    }
    let mut chapters: Vec<_> = chapters.into_iter().map(|(_, chapter)| chapter).collect();
    if chapters[0].entries == 0 {
        chapters.remove(0);
    }
    let next = entries.last().filter(|_| more).map(|e| e.seq);
    Ok(Outline {
        chapters,
        entries,
        next,
        total: all.len() as u32,
        matched,
    })
}

/// How many entries a story has, and how many of them are at or before `seq`.
pub fn numbers(tx: &Tx<'_>, id: &str, seq: i64) -> s::Result<(u32, u32)> {
    let all = Reader::of(tx, id)?.entries(tx, id, s::Look::Nothing)?;
    Ok((all.len() as u32, all.partition_point(|e| e.seq <= seq) as u32))
}

#[derive(Debug, PartialEq)]
pub struct Shot {
    pub seq: i64,
    pub at_ms: i64,
    pub sha256: String,
    pub channel: String,
    /// The chapter it was shown in.
    pub chapter: i64,
}
pub struct Shots {
    pub shots: Vec<Shot>,
    /// Asks for what is older.
    pub next: Option<i64>,
    pub total: u32,
}

/// Pictures that were sent or drawn, newest first. Those of one entry stay together.
pub fn pictures(tx: &Tx<'_>, id: &str, before: Option<i64>, limit: usize) -> s::Result<Shots> {
    let reader = Reader::of(tx, id)?;
    let chapters = chapters(tx, id)?;
    let (mut shots, mut total, mut more) = (vec![], 0, false);
    let drawn = |meta: &str| meta.contains("\"attachments\"") || meta.contains("lobSha256\"");
    let events = s::skim(tx, id, s::Look::Meta(&drawn))?;
    for e in events.iter().rev().filter(|e| e.fits) {
        if !reader.sees(tx, e)? {
            continue;
        }
        let e = s::winner(tx, id, e.seq)?;
        let (found, anchor) = pictures_of(&e);
        total += found.len() as u32;
        if found.is_empty() || before.is_some_and(|before| e.seq >= before) {
            continue;
        }
        if shots.len() < limit {
            let chapter = chapters.iter().rfind(|(after, _)| e.seq > *after).map_or(0, |(_, c)| c.seq);
            // Illustrations live on the notice channel but inherit their source's blob grant.
            let mut channel = &e.channel;
            if let Some(index) = anchor.and_then(|seq| events.binary_search_by_key(&seq, |event| event.seq).ok()) {
                let source = &events[index];
                if reader.sees(tx, source)? {
                    channel = &source.channel;
                }
            }
            shots.extend(found.into_iter().map(|sha256| Shot {
                seq: e.seq,
                at_ms: e.at_ms,
                sha256,
                channel: channel.clone(),
                chapter,
            }));
        } else {
            more = true;
        }
    }
    let next = shots.last().filter(|_| more).map(|shot| shot.seq);
    Ok(Shots { shots, next, total })
}
fn pictures_of(e: &s::EventRecord) -> (Vec<String>, Option<i64>) {
    let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().map(str::to_owned);
    if e.kind == crate::media::ILLUSTRATION {
        let after = &meta["afterSeq"];
        let anchor = after.as_i64().or_else(|| after.as_str()?.parse().ok());
        return (text(&meta["blobSha256"]).into_iter().collect(), anchor);
    }
    (meta["attachments"].as_array().into_iter().flatten().filter_map(text).collect(), None)
}

/// The words of an entry without marks and cards. Phone tags stay, because the screen has words for them in its own language.
pub fn plain(body: &str, most: usize) -> String {
    let stripped = tavern::strip_variables(body);
    let mut out = String::new();
    let (mut length, mut rest) = (0, stripped.as_str());
    let mut gap = false;
    while let Some(c) = rest.chars().next() {
        if length >= most {
            break;
        }
        let rest_of = rest;
        if let Some((tag, after)) = c.eq(&'<').then(|| rest.split_once('>')).flatten() {
            rest = after;
            if let Some((kept, after)) = phone_tag(tag, rest_of, after) {
                out.push(' ');
                out.push_str(kept);
                length += 1;
                rest = after;
            }
            gap = true;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c.is_whitespace() {
            gap = true;
        } else if !matches!(c, '*' | '_' | '`' | '#' | '>') {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
            length += 1;
        }
    }
    out.trim().to_owned()
}
/// `<sticker>name</sticker>`, `<transfer amount="…">`, and `<call>`, as they were written, and what follows.
fn phone_tag<'a>(tag: &str, from: &'a str, after: &'a str) -> Option<(&'a str, &'a str)> {
    let name = tag[1..].split_whitespace().next()?.to_ascii_lowercase();
    match name.as_str() {
        "transfer" | "call" => Some((&from[..tag.len() + 1], after)),
        "sticker" => {
            let end = after.find('<').filter(|at| after[*at..].to_ascii_lowercase().starts_with("</sticker>"))?;
            let whole = tag.len() + 1 + end + "</sticker>".len();
            Some((&from[..whole], &from[whole..]))
        }
        _ => None,
    }
}
