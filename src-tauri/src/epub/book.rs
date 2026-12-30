//! What a book holds, read in one transaction. Sizes are checked in SQL before
//! any body is loaded, and an illustration's prompt is never read at all.
use std::collections::{BTreeSet, HashMap};

use serde_json::Value;
use sha2::{Digest, Sha256};
use story_core::{self as s, rusqlite::OptionalExtension, StoryCoreError::Domain, StoryTransaction as Tx};

use super::sanitize::{sanitize_epub_text, sanitize_line, unmark, SanitizeOutcome};
use crate::{
    app_settings::ReasoningSettingsV1,
    generation::prompt::CHAPTER,
    ipc::epub_contract::{EpubBlockV1, EpubEntryKindV1, EpubWarningV1},
    media::{ILLUSTRATION, ILLUSTRATIONS},
    outline,
};

pub(crate) const EPUB_PROSE_KINDS: &[&str] = &["user", "assistant"];
pub(crate) const MAX_UNIQUE_IMAGES: usize = 2_000;
pub(crate) const MAX_IMAGE_PLACEMENTS: usize = 50_000;
const MAX_CHAPTERS: usize = 2_000;
const MAX_CHAPTER_BODY: i64 = 512;
const MAX_CHAPTER_META: i64 = 64 * 1024;
const MAX_ILLUSTRATION_META: i64 = 64 * 1024;
const MAX_EVENT_BODY: i64 = 2 * 1024 * 1024;
const MAX_EVENT_META: i64 = 512 * 1024;
const MAX_ACTOR_NAME: i64 = 256;
const MAX_TITLE_CHARS: usize = 300;
const DISPATCH_NOTICES: [&str; 2] = ["[Sent a message]", "[Sent a letter]"];

#[derive(Clone)]
pub(crate) struct Ask {
    pub story_id: String,
    pub viewer_id: Option<String>,
    /// None selects every chapter.
    pub selected: Option<BTreeSet<i64>>,
    pub include_illustrations: bool,
    pub cover: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub reasoning: ReasoningSettingsV1,
}

pub(crate) struct Entry {
    pub seq: i64,
    pub chapter_seq: i64,
    pub kind: EpubEntryKindV1,
    pub blocks: Vec<EpubBlockV1>,
    /// Indexes into `Book::candidates`, in reading order, duplicates kept.
    pub images: Vec<u32>,
}

pub(crate) struct ChapterOut {
    pub seq: i64,
    pub title: String,
    pub virtual_opening: bool,
    pub selected: bool,
    pub prose_count: u32,
    pub image_count: u32,
    /// Kept for selected chapters alone.
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: u64,
    pub source_seq: i64,
    pub chapter_seq: i64,
    pub is_story_cover: bool,
}

pub(crate) struct Book {
    pub title: String,
    pub author: String,
    pub language: &'static str,
    pub chapters: Vec<ChapterOut>,
    pub candidates: Vec<Candidate>,
    pub cover: Option<u32>,
    pub include_illustrations: bool,
    pub warnings: Vec<EpubWarningV1>,
    pub dropped: u32,
    pub selection_digest: String,
    pub fence: s::VisibilityFence,
    pub tip_seq: i64,
    pub story: s::StoryRecord,
}

impl Book {
    pub(crate) fn prose_blocks(&self) -> usize {
        self.output_chapters().map(|c| c.entries.len()).sum()
    }
    pub(crate) fn output_chapters(&self) -> impl Iterator<Item = &ChapterOut> {
        self.chapters.iter().filter(|c| c.selected && !c.entries.is_empty())
    }
    /// Stage 2: only these are ever read from disk.
    pub(crate) fn active(&self) -> BTreeSet<u32> {
        if self.include_illustrations {
            (0..self.candidates.len() as u32).collect()
        } else {
            self.cover.into_iter().collect()
        }
    }
}

struct Row {
    seq: i64,
    owner: String,
    uid: String,
    origin_uid: Option<String>,
    rev: i64,
    channel: String,
    kind: String,
    body_len: i64,
    meta_len: i64,
    actor_len: i64,
}

/// The living winner of every position in the line, without bodies.
fn lineage_rows(tx: &Tx<'_>, id: &str) -> s::Result<Vec<Row>> {
    let mut stmt = tx.prepare_cached(&format!(
        "{} SELECT e.seq,e.story_id,e.uid,e.origin_uid,e.rev,e.channel,e.kind,e.deleted=0 AND e.purged=0,
            CASE WHEN e.channel='scene' THEN COALESCE(length(CAST(e.body AS BLOB)),0) ELSE 0 END,COALESCE(length(CAST(e.meta_json AS BLOB)),0),
            CASE WHEN e.channel='scene' THEN length(CAST(COALESCE(e.actor_name,'') AS BLOB)) ELSE 0 END
         FROM line l CROSS JOIN event e ON e.story_id=l.story_id AND e.seq<=l.upto_seq ORDER BY e.seq,l.depth",
        s::LINE
    ))?;
    let mut rows = stmt.query([id])?;
    let mut out: Vec<Row> = vec![];
    let mut last = None;
    while let Some(r) = rows.next()? {
        let seq: i64 = r.get(0)?;
        if last == Some(seq) {
            continue;
        }
        last = Some(seq);
        if !r.get::<_, bool>(7)? {
            continue;
        }
        out.push(Row {
            seq,
            owner: r.get(1)?,
            uid: r.get(2)?,
            origin_uid: r.get(3)?,
            rev: r.get(4)?,
            channel: r.get(5)?,
            kind: r.get(6)?,
            body_len: r.get(8)?,
            meta_len: r.get(9)?,
            actor_len: r.get(10)?,
        });
    }
    Ok(out)
}

fn check_sizes(rows: &[Row]) -> s::Result<()> {
    let mut markers = 0;
    for r in rows {
        match (r.channel.as_str(), r.kind.as_str()) {
            ("scene", CHAPTER) => {
                markers += 1;
                if markers > MAX_CHAPTERS {
                    return Err(Domain("EPUB_CHAPTER_LIMIT"));
                }
                if r.body_len > MAX_CHAPTER_BODY || r.meta_len > MAX_CHAPTER_META {
                    return Err(Domain("EPUB_CHAPTER_TOO_LARGE"));
                }
            }
            (ILLUSTRATIONS, ILLUSTRATION) if r.meta_len > MAX_ILLUSTRATION_META => return Err(Domain("EPUB_EVENT_TOO_LARGE")),
            ("scene", _) if r.body_len > MAX_EVENT_BODY || r.meta_len > MAX_EVENT_META || r.actor_len > MAX_ACTOR_NAME => {
                return Err(Domain("EPUB_EVENT_TOO_LARGE"))
            }
            _ => {}
        }
    }
    Ok(())
}

/// Every field that makes an event this event and no other copy of it.
fn identity(hash: &mut Sha256, r: &Row) {
    let logical = s::sync_logical_identity(&r.uid, r.origin_uid.as_deref());
    for part in [r.owner.as_str(), r.uid.as_str(), logical, &r.rev.to_string(), &r.seq.to_string()] {
        field(hash, part);
    }
}
pub(crate) fn field(hash: &mut Sha256, part: &str) {
    hash.update((part.len() as u64).to_le_bytes());
    hash.update(part.as_bytes());
}
fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Names that open a spoken line, as `cards::look` knows them, with their aliases.
fn speakers(tx: &Tx<'_>, story: &s::StoryRecord) -> s::Result<HashMap<String, ()>> {
    let mut names = HashMap::new();
    for member in s::list_cast(tx, &story.id)? {
        if member.kind != "persona" {
            let tie = s::tie_of(&s::person(tx, &member.person_id)?).unwrap_or_default();
            for name in tie.aliases {
                names.insert(name.trim().to_lowercase(), ());
            }
        }
        names.insert(member.name.trim().to_lowercase(), ());
    }
    if let Some(persona) = &story.persona_id {
        names.insert(s::person_name(tx, persona)?.trim().to_lowercase(), ());
    }
    names.remove("");
    Ok(names)
}

pub(crate) struct Blocks<'a> {
    pub names: &'a HashMap<String, ()>,
    pub reasoning: &'a ReasoningSettingsV1,
}
impl Blocks<'_> {
    /// Spoken lines of a known name become dialogue. Everything else is narration.
    pub(crate) fn parse(&self, text: &str, seq: i64, warnings: &mut Vec<EpubWarningV1>, dropped: &mut u32) -> Vec<EpubBlockV1> {
        let mut out: Vec<EpubBlockV1> = vec![];
        for line in text.lines() {
            if let Some((name, _, words)) = tavern::speech_line(line).filter(|(name, _, _)| self.names.contains_key(&name.trim().to_lowercase())) {
                let speaker = match sanitize_line(name, self.reasoning, MAX_TITLE_CHARS) {
                    SanitizeOutcome::Ok(speaker) if !speaker.is_empty() => speaker,
                    SanitizeOutcome::Ok(_) => continue,
                    SanitizeOutcome::BudgetExceeded => {
                        *dropped += 1;
                        warnings.push(EpubWarningV1::SanitizeBudgetExceeded {
                            target: "speaker".into(),
                            event_seq: Some(seq.to_string()),
                        });
                        continue;
                    }
                };
                let words = unmark(words);
                if words.is_empty() {
                    continue;
                }
                out.push(EpubBlockV1::Dialogue {
                    speaker,
                    paragraphs: vec![words],
                });
                continue;
            }
            let words = unmark(line);
            if words.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(EpubBlockV1::Narration { paragraphs }) => paragraphs.push(words),
                _ => out.push(EpubBlockV1::Narration { paragraphs: vec![words] }),
            }
        }
        out
    }
}

/// Stage 1 authorization of a picture for this story's scene. Unknown, oversized
/// or grant-less (legacy) pictures are never offered.
pub(crate) fn authorize_epub_blob_metadata(tx: &Tx<'_>, story: &str, sha: &str) -> s::Result<Option<(String, u64)>> {
    if !sync_core::blobs::valid_hash(sha) {
        return Ok(None);
    }
    let Some((mime, len)) = tx
        .prepare_cached("SELECT mime_type,byte_len FROM sync_blobs WHERE sha256=?")?
        .query_row([sha], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    if !mime.starts_with("image/") || !(1..=sync_core::blobs::MAX_BLOB_BYTES as i64).contains(&len) {
        return Ok(None);
    }
    match s::authorize_blob_read(tx, sha, Some(story), Some("scene"), None) {
        Ok(()) => {}
        Err(Domain(_)) => return Ok(None),
        Err(e) => return Err(e),
    }
    let granted: bool = tx
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM blob_visibility WHERE sha256=?1 AND (visibility_scope='global'
               OR (visibility_scope='story_public' AND story_id=?2)
               OR (visibility_scope='audience' AND story_id=?2 AND channel='scene')))",
        )?
        .query_row([sha, story], |r| r.get(0))?;
    Ok(granted.then_some((mime, len as u64)))
}

fn after_seq(meta: &Value, seq: i64) -> Option<Option<i64>> {
    let Some(after) = meta.get("afterSeq") else {
        return Some(None);
    };
    let parsed = after.as_i64().or_else(|| after.as_str()?.parse().ok())?;
    (parsed > 0 && parsed < seq).then_some(Some(parsed))
}

fn sanitized_or(raw: &str, ask: &Ask, target: &str, seq: Option<i64>, warnings: &mut Vec<EpubWarningV1>, dropped: &mut u32) -> String {
    match sanitize_line(raw, &ask.reasoning, MAX_TITLE_CHARS) {
        SanitizeOutcome::Ok(text) => text,
        SanitizeOutcome::BudgetExceeded => {
            *dropped += 1;
            warnings.push(EpubWarningV1::SanitizeBudgetExceeded {
                target: target.into(),
                event_seq: seq.map(|s| s.to_string()),
            });
            String::new()
        }
    }
}

fn hangul(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c) || ('\u{3131}'..='\u{318e}').contains(&c))
}

pub(crate) fn collect(tx: &Tx<'_>, ask: &Ask) -> s::Result<Book> {
    let id = ask.story_id.as_str();
    let story = s::story(tx, id)?;
    if let Some(viewer) = &ask.viewer_id {
        s::authorize_viewer(tx, id, viewer)?;
    }
    let fence = s::VisibilityFence::capture(tx)?;
    let reader = outline::Reader::of(tx, id)?;
    let rows = lineage_rows(tx, id)?;
    check_sizes(&rows)?;
    let partition = outline::chapters(tx, id)?;
    if let Some(selected) = &ask.selected {
        if selected.iter().any(|seq| !partition.iter().any(|(_, c)| c.seq == *seq)) {
            return Err(s::INVALID);
        }
    }
    let (mut warnings, mut dropped) = (vec![], 0);
    let names = speakers(tx, &story)?;
    let blocks = Blocks {
        names: &names,
        reasoning: &ask.reasoning,
    };
    let mut chapters: Vec<ChapterOut> = partition
        .iter()
        .map(|(_, c)| ChapterOut {
            seq: c.seq,
            title: if c.seq == 0 {
                String::new()
            } else {
                sanitized_or(&c.title, ask, "chapterTitle", Some(c.seq), &mut warnings, &mut dropped)
            },
            virtual_opening: c.seq == 0,
            selected: ask.selected.as_ref().is_none_or(|s| s.contains(&c.seq)),
            prose_count: 0,
            image_count: 0,
            entries: vec![],
        })
        .collect();
    let mut digest = Sha256::new();
    let mut korean = hangul(&story.title);
    let story_cover = serde_json::from_str::<Value>(&story.meta_json)
        .ok()
        .and_then(|m| m["assets"]["backgroundBlobSha256"].as_str().map(str::to_owned));
    let mut authorized: HashMap<String, Option<(String, u64)>> = HashMap::new();
    let mut candidates: Vec<Candidate> = vec![];
    let mut interned: HashMap<String, u32> = HashMap::new();
    let mut placements = 0;

    // Attach directly to the selected entry. Never accumulate unbounded
    // per-placement hash strings before checking the two independent limits.
    let mut place = |chapter: &mut ChapterOut, entry_index: usize, seq: i64, hash: &str| -> s::Result<()> {
        if !sync_core::blobs::valid_hash(hash) {
            return Ok(());
        }
        if !authorized.contains_key(hash) {
            let found = authorize_epub_blob_metadata(tx, id, hash)?;
            authorized.insert(hash.to_owned(), found);
        }
        let Some(Some((mime, len))) = authorized.get(hash) else { return Ok(()) };
        chapter.image_count += 1;
        if !chapter.selected {
            return Ok(());
        }
        let slot = match interned.get(hash) {
            Some(&slot) => slot,
            None => {
                let slot = candidates.len() as u32;
                candidates.push(Candidate {
                    is_story_cover: story_cover.as_deref() == Some(hash),
                    sha256: hash.to_owned(),
                    mime_type: mime.clone(),
                    byte_len: *len,
                    source_seq: seq,
                    chapter_seq: chapter.seq,
                });
                interned.insert(hash.to_owned(), slot);
                if ask.include_illustrations && candidates.len() > MAX_UNIQUE_IMAGES {
                    return Err(Domain("EPUB_IMAGE_LIMIT"));
                }
                slot
            }
        };
        if ask.include_illustrations {
            placements += 1;
            if placements > MAX_IMAGE_PLACEMENTS {
                return Err(Domain("EPUB_PLACEMENT_LIMIT"));
            }
            chapter.entries[entry_index].images.push(slot);
        }
        Ok(())
    };
    let mut at_seq = HashMap::new();
    let mut tip_seq = 0;
    for r in &rows {
        tip_seq = r.seq;
        let prose = r.channel == "scene" && EPUB_PROSE_KINDS.contains(&r.kind.as_str());
        let marker = r.channel == "scene" && r.kind == CHAPTER;
        if !prose && !marker {
            continue;
        }
        let e = s::winner(tx, id, r.seq)?;
        let index = outline::chapter_index(&partition, e.seq);
        if marker || chapters[index].selected {
            identity(&mut digest, r);
            for part in [
                &partition[index].1.seq.to_string(),
                e.actor_name.as_deref().unwrap_or(""),
                &hex(e.body.as_bytes()),
                &hex(e.meta_json.as_bytes()),
            ] {
                field(&mut digest, part);
            }
        }
        if marker || DISPATCH_NOTICES.contains(&e.body.trim()) {
            continue;
        }
        let text = match sanitize_epub_text(&e.body, &ask.reasoning) {
            SanitizeOutcome::Ok(text) => text,
            SanitizeOutcome::BudgetExceeded => {
                dropped += 1;
                warnings.push(EpubWarningV1::SanitizeBudgetExceeded {
                    target: "event".into(),
                    event_seq: Some(e.seq.to_string()),
                });
                continue;
            }
        };
        if DISPATCH_NOTICES.contains(&text.trim()) {
            continue;
        }
        let parsed = blocks.parse(&text, e.seq, &mut warnings, &mut dropped);
        if parsed.is_empty() {
            continue;
        }
        korean |= hangul(&text);
        let meta: Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
        let kind = if e.kind == "user" {
            EpubEntryKindV1::User
        } else {
            EpubEntryKindV1::Assistant
        };
        let chapter = &mut chapters[index];
        chapter.prose_count += 1;
        let entry_index = chapter.entries.len();
        if chapter.selected {
            chapter.entries.push(Entry {
                seq: e.seq,
                chapter_seq: chapter.seq,
                kind,
                blocks: parsed,
                images: vec![],
            });
        }
        at_seq.insert(e.seq, (index, entry_index));
        for hash in meta["attachments"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            place(chapter, entry_index, e.seq, hash)?;
        }
    }
    for r in rows.iter().filter(|r| r.channel == ILLUSTRATIONS && r.kind == ILLUSTRATION) {
        let meta_json: String = tx
            .prepare_cached("SELECT meta_json FROM event WHERE story_id=? AND seq=?")?
            .query_row((&r.owner, r.seq), |row| row.get(0))?;
        let audience: Vec<String> = tx
            .prepare_cached("SELECT person_id FROM event_audience WHERE story_id=? AND seq=? ORDER BY person_id")?
            .query_map((&r.owner, r.seq), |row| row.get(0))?
            .collect::<s::rusqlite::Result<_>>()?;
        if !reader.sees_fields(ILLUSTRATIONS, &audience) {
            continue;
        }
        identity(&mut digest, r);
        field(&mut digest, &hex(meta_json.as_bytes()));
        field(&mut digest, &audience.join("\u{1f}"));
        let meta: Value = serde_json::from_str(&meta_json).unwrap_or_default();
        let (Some(hash), Some(Some(source))) = (meta["blobSha256"].as_str(), after_seq(&meta, r.seq)) else {
            continue;
        };
        if let Some(&(index, entry_index)) = at_seq.get(&source) {
            place(&mut chapters[index], entry_index, source, hash)?;
        }
    }
    let cover = match &ask.cover {
        Some(hash) => Some(*interned.get(hash).ok_or(Domain("EPUB_UNAUTHORIZED_COVER"))?),
        None => None,
    };
    let language = if korean { "ko" } else { "en" };
    let title = match &ask.title {
        Some(raw) => sanitized_or(raw, ask, "title", None, &mut warnings, &mut dropped),
        None => sanitized_or(&story.title, ask, "title", None, &mut warnings, &mut dropped),
    };
    let author = match (&ask.author, &story.persona_id) {
        (Some(raw), _) => sanitized_or(raw, ask, "author", None, &mut warnings, &mut dropped),
        (None, Some(persona)) => sanitized_or(&s::person_name(tx, persona)?, ask, "author", None, &mut warnings, &mut dropped),
        (None, None) => String::new(),
    };
    let unchaptered = chapters.len() == 1;
    if let Some(opening) = chapters.first_mut() {
        opening.title = match (unchaptered, korean) {
            (true, _) => title.clone(),
            (false, true) => "프롤로그 / 시작".into(),
            (false, false) => "Opening".into(),
        };
    }
    if !unchaptered && chapters.first().is_some_and(|c| c.prose_count == 0) {
        chapters.remove(0);
    }
    for c in chapters.iter().filter(|c| c.selected && c.entries.is_empty()) {
        warnings.push(EpubWarningV1::EmptyChapterOmitted {
            chapter_seq: c.seq.to_string(),
            title: c.title.clone(),
        });
    }
    Ok(Book {
        title,
        author,
        language,
        chapters,
        candidates,
        cover,
        include_illustrations: ask.include_illustrations,
        warnings,
        dropped,
        selection_digest: format!("{:x}", digest.finalize()),
        fence,
        tip_seq,
        story,
    })
}
