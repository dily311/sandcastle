use super::*;
use chrono::NaiveDate;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};
use story_core::{self as s, GenerationTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedMemoryRef {
    pub position: u32,
    pub memory_kind: String,
    pub memory_id: String,
    pub label: String,
    pub story_date: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub seq: i64,
    pub actor_name: Option<String>,
    pub at_ms: i64,
    pub body: String,
}

const MAX_RECALLED_EVENTS: usize = 5;
const MAX_EVENT_CANDIDATES: usize = 64;
const EVENT_SNIPPET_CHARS: usize = 240;
const EVENT_LABEL_CHARS: usize = 140;

pub fn keep_recalled_meta(meta_json: &str, used: &[UsedMemoryRef]) -> Result<String> {
    let mut meta: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(meta_json).map_err(|_| s::INVALID)?;
    let recalled: Vec<i64> = used
        .iter()
        .filter(|u| u.memory_kind == "event")
        .filter_map(|u| u.memory_id.parse::<i64>().ok())
        .collect();
    if recalled.is_empty() {
        meta.remove("recalled");
    } else {
        meta.insert("recalled".into(), serde_json::json!(recalled));
    }
    Ok(serde_json::Value::Object(meta).to_string())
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
            for u in used.iter().filter(|u| u.memory_kind != "event") {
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
        GenerationTarget::Draft(_) => {}
        GenerationTarget::Held(id) => {
            let mut stmt =
                tx.prepare_cached("INSERT INTO held_draft_memory_usages VALUES(?,?,?,?,?,?)")?;
            for u in used.iter().filter(|u| u.memory_kind != "event") {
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

pub fn replace_for_event(
    tx: &Transaction<'_>,
    event: &s::EventRecord,
    used: &[UsedMemoryRef],
) -> Result<()> {
    tx.execute(
        "DELETE FROM memory_generation_usages WHERE story_id=? AND event_seq=?",
        params![event.owner_story_id, event.seq],
    )?;
    record(tx, &GenerationTarget::Event(event), used)
}

fn format_event_label(actor_name: Option<&str>, body: &str, max_chars: usize) -> String {
    let clean = s::strip_hidden_tags(body);
    let collapsed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = match actor_name.filter(|n| !n.trim().is_empty()) {
        Some(name) => format!("{name}: {collapsed}"),
        None => collapsed,
    };
    let mut chars = whole.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// What a held reply recalled, raw conversation included.
pub fn used_for_held(tx: &Transaction<'_>, draft: &s::HeldDraft) -> Result<Vec<UsedMemoryRef>> {
    let mut stmt = tx.prepare_cached(
        "SELECT position,memory_kind,memory_id,label,story_date FROM held_draft_memory_usages
         WHERE draft_id=? ORDER BY position",
    )?;
    let rows = stmt.query_map([&draft.id], |r| {
        Ok(UsedMemoryRef {
            position: r.get(0)?,
            memory_kind: r.get(1)?,
            memory_id: r.get(2)?,
            label: r.get(3)?,
            story_date: r.get(4)?,
        })
    })?;
    let mut out: Vec<UsedMemoryRef> = rows.collect::<rusqlite::Result<_>>()?;
    let meta: serde_json::Value = serde_json::from_str(&draft.meta_json).unwrap_or_default();
    for seq in meta["recalled"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_i64)
    {
        out.push(UsedMemoryRef {
            position: out.last().map_or(0, |u| u.position + 1),
            memory_kind: "event".into(),
            memory_id: seq.to_string(),
            label: String::new(),
            story_date: String::new(),
        });
    }
    Ok(out)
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
    let mut out: Vec<UsedMemoryRef> = rows.collect::<rusqlite::Result<_>>()?;
    if let Ok(meta) = serde_json::from_str::<serde_json::Value>(&e.meta_json) {
        if let Some(seqs) = meta["recalled"].as_array() {
            let mut next_pos = out.last().map_or(0, |u| u.position + 1);
            for rseq in seqs.iter().filter_map(serde_json::Value::as_i64) {
                let Ok(ev) = s::winner(tx, story, rseq) else {
                    continue;
                };
                if ev.deleted || ev.purged {
                    continue;
                }
                out.push(UsedMemoryRef {
                    position: next_pos,
                    memory_kind: "event".into(),
                    memory_id: rseq.to_string(),
                    label: format_event_label(
                        ev.actor_name.as_deref(),
                        &ev.body,
                        EVENT_LABEL_CHARS,
                    ),
                    story_date: s::story_date(ev.at_ms),
                });
                next_pos += 1;
            }
        }
    }
    Ok(out)
}

/// Longer ones first, so that the whole particle comes off.
const PARTICLES: [&str; 32] = [
    "에서는",
    "에게서",
    "이라는",
    "으로",
    "에서",
    "에게",
    "한테",
    "까지",
    "부터",
    "처럼",
    "보다",
    "이랑",
    "하고",
    "라는",
    "에는",
    "이나",
    "이야",
    "은",
    "는",
    "이",
    "가",
    "을",
    "를",
    "에",
    "의",
    "와",
    "과",
    "도",
    "로",
    "만",
    "랑",
    "야",
];
/// Endings nearly every sentence has. They say nothing about what it is about.
const ENDINGS: [&str; 24] = [
    "했다", "었다", "았다", "였다", "있다", "없다", "이다", "한다", "된다", "는다", "겠다", "니다",
    "습니", "어요", "아요", "해요", "에요", "예요", "하는", "하고", "했어", "었어", "았어", "있어",
];
/// Words that say nothing about what a text is about.
const COMMON: [&str; 42] = [
    "a", "an", "the", "and", "or", "but", "of", "to", "in", "on", "at", "for", "with", "from",
    "by", "as", "not", "is", "are", "was", "were", "be", "been", "it", "its", "this", "that", "he",
    "she", "they", "him", "her", "his", "them", "their", "i", "you", "we", "my", "your", "our",
    "me",
];
/// One form for a word and its usual endings: `promise`, `promises` and `promised`.
fn stem(word: &str) -> String {
    if !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return word.into();
    }
    let short = ["ing", "ed", "es", "s", "e"]
        .iter()
        .find_map(|end| word.strip_suffix(end).filter(|rest| rest.len() >= 3))
        .unwrap_or(word);
    let mut out = short.to_owned();
    if let [.., a, b] = short.as_bytes() {
        if a == b && short.len() > 3 {
            out.pop();
        }
    }
    if out.ends_with('y') {
        out.pop();
        out.push('i');
    }
    out
}
const fn is_hangul(c: char) -> bool {
    matches!(c, '가'..='힣')
}
/// What a text is about. Korean words carry particles and endings, so they are compared by pairs
/// of syllables. Everything else is compared by word.
fn terms(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<char> = word.chars().collect();
        for run in chars.chunk_by(|a, b| is_hangul(*a) == is_hangul(*b)) {
            let run: String = run.iter().collect();
            if !run.starts_with(is_hangul) {
                let word = run.to_lowercase();
                if !COMMON.contains(&word.as_str()) {
                    out.insert(stem(&word));
                }
                continue;
            }
            let stem = PARTICLES
                .iter()
                .find_map(|p| run.strip_suffix(p))
                .unwrap_or(&run);
            let stem: Vec<char> = stem.chars().collect();
            if stem.len() == 1 {
                out.insert(stem.iter().collect());
            }
            // A word this short may end in what only looks like a particle.
            let whole: Vec<char> = run.chars().collect();
            let kept = if stem.len() < 2 { &whole } else { &stem };
            for pair in kept.windows(2) {
                let pair: String = pair.iter().collect();
                if !ENDINGS.contains(&pair.as_str()) {
                    out.insert(pair);
                }
            }
        }
    }
    out
}
/// How much each thing now talked about says. What few memories mention says more, and so does
/// what was said last.
struct Query(HashMap<String, u64>);
impl Query {
    const LAST: u64 = 3;
    /// Below what was said itself, because these are only a guess at it.
    const LOOKED_FOR: u64 = 2;
    fn new<'a>(
        corpus: &[String],
        words: &str,
        memories: impl Iterator<Item = &'a HashSet<String>>,
    ) -> Self {
        let mut said = HashMap::new();
        if let Some((last, before)) = corpus.split_last() {
            said.extend(before.iter().flat_map(|text| terms(text)).map(|t| (t, 1)));
            said.extend(terms(words).into_iter().map(|t| (t, Self::LOOKED_FOR)));
            said.extend(terms(last).into_iter().map(|t| (t, Self::LAST)));
        }
        let mut found: HashMap<&str, u64> = HashMap::new();
        let mut count = 0u64;
        for memory in memories {
            count += 1;
            for term in memory.iter().filter(|t| said.contains_key(*t)) {
                *found.entry(term).or_default() += 1;
            }
        }
        let weight = |times: u64| ((1.0 + count as f64 / times as f64).ln() * 1000.0) as u64;
        Self(
            found
                .into_iter()
                .map(|(term, times)| (term.to_owned(), weight(times) * said[term]))
                .collect(),
        )
    }
    fn score(&self, memory: &HashSet<String>) -> u64 {
        memory.iter().filter_map(|t| self.0.get(t)).sum()
    }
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
const PROMISE: u8 = 1;
/// One memory in words, under a head and a day it shares with others.
pub struct Record {
    pub reference: UsedMemoryRef,
    pub head: String,
    pub day: String,
    pub text: String,
    pub pinned: bool,
    /// An open promise. It comes before the others.
    pub promise: bool,
    /// The place it would have if promises did not come first.
    pub order: usize,
}
fn joined(parts: &[&str], by: &str) -> String {
    let said: Vec<_> = parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    said.join(by)
}

fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle))
}

struct Needles {
    hangul: Vec<String>,
    ascii: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    other: Vec<String>,
}

impl Needles {
    fn from_terms(wanted: &HashSet<String>) -> Self {
        let mut hangul = Vec::new();
        let mut ascii = Vec::new();
        let mut other = Vec::new();
        for term in wanted {
            if term.is_empty() {
                continue;
            }
            if term.starts_with(is_hangul) {
                hangul.push(term.clone());
            } else if term.is_ascii() {
                let alt = term.strip_suffix('i').filter(|p| !p.is_empty()).map(|p| {
                    let mut y = p.as_bytes().to_vec();
                    y.push(b'y');
                    y
                });
                ascii.push((term.as_bytes().to_vec(), alt));
            } else {
                other.push(term.clone());
            }
        }
        Self {
            hangul,
            ascii,
            other,
        }
    }

    fn is_empty(&self) -> bool {
        self.hangul.is_empty() && self.ascii.is_empty() && self.other.is_empty()
    }

    fn matches(&self, text: &str) -> bool {
        if self.hangul.iter().any(|h| text.contains(h.as_str())) {
            return true;
        }
        let bytes = text.as_bytes();
        if self.ascii.iter().any(|(n, alt)| {
            contains_ascii_ci(bytes, n) || alt.as_ref().is_some_and(|y| contains_ascii_ci(bytes, y))
        }) {
            return true;
        }
        if !self.other.is_empty() {
            let lower = text.to_lowercase();
            if self.other.iter().any(|o| lower.contains(o.as_str())) {
                return true;
            }
        }
        false
    }

    fn first_char_match(&self, text: &str) -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut consider = |byte_idx: usize| {
            let char_idx = text[..byte_idx].chars().count();
            best = Some(best.map_or(char_idx, |b| b.min(char_idx)));
        };
        for h in &self.hangul {
            if let Some(idx) = text.find(h.as_str()) {
                consider(idx);
            }
        }
        let bytes = text.as_bytes();
        for (n, alt) in &self.ascii {
            if !n.is_empty() && bytes.len() >= n.len() {
                if let Some(idx) = bytes
                    .windows(n.len())
                    .position(|w| w.eq_ignore_ascii_case(n))
                {
                    if text.is_char_boundary(idx) {
                        consider(idx);
                    }
                }
            }
            if let Some(y) = alt {
                if bytes.len() >= y.len() {
                    if let Some(idx) = bytes
                        .windows(y.len())
                        .position(|w| w.eq_ignore_ascii_case(y))
                    {
                        if text.is_char_boundary(idx) {
                            consider(idx);
                        }
                    }
                }
            }
        }
        best
    }
}

fn snippet_around(body: &str, needles: &Needles, max_chars: usize) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() <= max_chars {
        return collapsed;
    }
    let at = needles.first_char_match(&collapsed).unwrap_or(0);
    let from = at
        .saturating_sub(max_chars / 3)
        .min(chars.len() - max_chars);
    let end = (from + max_chars).min(chars.len());
    let slice: String = chars[from..end].iter().collect();
    match (from > 0, end < chars.len()) {
        (true, true) => format!("…{slice}…"),
        (true, false) => format!("…{slice}"),
        (false, true) => format!("{slice}…"),
        (false, false) => slice,
    }
}

pub struct RawEventScope<'a> {
    pub excluded: &'a HashSet<i64>,
    pub viewers: &'a [String],
    pub destination: &'a [String],
    pub only_cast: Option<&'a HashSet<String>>,
}

pub fn find_raw_events(
    tx: &Transaction<'_>,
    story: &str,
    query_texts: &[String],
    words: &str,
    scope: RawEventScope<'_>,
) -> Result<Vec<RawEvent>> {
    let mut wanted: HashSet<String> = query_texts.iter().flat_map(|t| terms(t)).collect();
    wanted.extend(terms(words));
    let needles = Needles::from_terms(&wanted);
    if needles.is_empty() {
        return Ok(Vec::new());
    }
    let candidates = s::scan_events_for_recall(
        tx,
        story,
        scope.excluded,
        scope.viewers,
        scope.destination,
        scope.only_cast,
        |body| needles.matches(body),
    )?;
    if candidates.len() <= MAX_EVENT_CANDIDATES {
        return Ok(candidates
            .into_iter()
            .map(|c| RawEvent {
                seq: c.seq,
                actor_name: c.actor_name,
                at_ms: c.at_ms,
                body: c.body,
            })
            .collect());
    }
    let abouts: Vec<HashSet<String>> = candidates.iter().map(|c| terms(&c.body)).collect();
    let query = Query::new(query_texts, words, abouts.iter());
    let mut scored: Vec<_> = candidates
        .into_iter()
        .zip(abouts)
        .filter_map(|(c, about)| {
            let score = query.score(&about);
            (score > 0).then_some(((Reverse(score), Reverse(c.seq)), c))
        })
        .collect();
    scored.sort_by_key(|a| a.0);
    scored.truncate(MAX_EVENT_CANDIDATES);
    Ok(scored
        .into_iter()
        .map(|(_, c)| RawEvent {
            seq: c.seq,
            actor_name: c.actor_name,
            at_ms: c.at_ms,
            body: c.body,
        })
        .collect())
}

pub fn has_matching_terms(text: &str, words: &str) -> bool {
    let wanted = terms(words);
    !wanted.is_empty() && !terms(text).is_disjoint(&wanted)
}

/// `words` are looked for besides what the corpus says.
pub fn rank_and_format_memories(
    m: &MemorySnapshot,
    corpus: &[String],
    words: &str,
    now: i64,
) -> Vec<Record> {
    rank_and_format_with_events(m, &[], corpus, words, now)
}

pub fn rank_and_format_with_events(
    m: &MemorySnapshot,
    raw_events: &[RawEvent],
    corpus: &[String],
    words: &str,
    now: i64,
) -> Vec<Record> {
    let today = s::local_time(now).map(|t| t.date_naive());
    let mut found = vec![];
    let make = |kind: &str,
                id: &str,
                priority: u8,
                pinned: bool,
                seq: i64,
                date: &str,
                label: &str,
                (who, head): (&str, &str),
                text: String| {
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
        let ago = relative(date, today);
        let day = match (date.is_empty(), ago.is_empty() || date == ago) {
            (true, _) => String::new(),
            (_, true) => format!("{date}\n"),
            _ => format!("{date} ({ago})\n"),
        };
        let about = terms(&format!("{label} {who} {text}"));
        let line: Vec<_> = text.split_whitespace().collect();
        let record = Record {
            reference,
            head: if who.is_empty() {
                format!("{head}:\n")
            } else {
                format!("What {who} {head}:\n")
            },
            day,
            text: format!("- {}\n", line.join(" ")),
            pinned,
            promise: priority == PROMISE && !pinned,
            order: 0,
        };
        (priority, seq, about, record)
    };
    {
        let mut add = |kind: &str,
                       id: &str,
                       priority: u8,
                       pinned: bool,
                       seq: i64,
                       date: &str,
                       label: &str,
                       head: (&str, &str),
                       text: String| {
            found.push(make(
                kind, id, priority, pinned, seq, date, label, head, text,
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
                    ("", "Notes"),
                    joined(&[&n.note_key, &n.body], ": "),
                );
            }
        }
        for f in &m.world_facts {
            if !f.suppressed && f.status == "ongoing" {
                add(
                    "world_fact",
                    &f.id,
                    if f.kind == "promise" { PROMISE } else { 2 },
                    f.pinned,
                    f.origin_seq,
                    &f.story_date,
                    &f.title,
                    (
                        "",
                        if f.kind == "promise" {
                            "Open promises"
                        } else {
                            "Facts"
                        },
                    ),
                    joined(&[&f.title, &f.detail], ": "),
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
                    (&b.owner_id, "believes"),
                    format!("{}: {}", b.topic_key, joined(&[&b.value, &b.detail], ". ")),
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
                ("", "What everyone here believes"),
                joined(&[&b.topic_key, &b.value], ": "),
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
                    (&c.owner_id, "remembers"),
                    match joined(&[&c.emotion, &c.tension], "; ") {
                        felt if felt.is_empty() => c.summary.clone(),
                        felt => format!("{} ({felt})", c.summary),
                    },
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
                    ("", "What happened"),
                    joined(&[&item.title, &item.summary], ": "),
                );
            }
        }
    }
    let raw_to_add = if !raw_events.is_empty() {
        let mut focus_terms: HashSet<String> =
            corpus.last().map_or_else(HashSet::new, |s| terms(s));
        focus_terms.extend(terms(words));
        let needles = Needles::from_terms(&focus_terms);
        // RawEvent is also accepted directly. Score and excerpt the same visible
        // body even when the caller did not use the database candidate scanner.
        let visible: Vec<_> = raw_events
            .iter()
            .map(|ev| {
                let body = if ev.body.contains(['<', '{']) {
                    std::borrow::Cow::Owned(s::strip_hidden_tags(&ev.body))
                } else {
                    std::borrow::Cow::Borrowed(ev.body.as_str())
                };
                (ev, body)
            })
            .collect();
        let event_abouts: Vec<HashSet<String>> = visible
            .iter()
            .map(|(ev, body)| match &ev.actor_name {
                Some(who) => terms(&format!("{who} {body}")),
                None => terms(body),
            })
            .collect();
        let focus_corpus: Vec<String> = corpus.last().cloned().into_iter().collect();
        let existing_abouts: Vec<&HashSet<String>> =
            found.iter().map(|(_, _, about, _)| about).collect();
        let event_query = Query::new(
            &focus_corpus,
            words,
            existing_abouts.into_iter().chain(event_abouts.iter()),
        );
        let mut matched_events: Vec<_> = visible
            .into_iter()
            .zip(event_abouts)
            .filter_map(|((ev, body), about)| {
                let score = event_query.score(&about);
                (score > 0 && !body.trim().is_empty()).then_some((
                    (Reverse(score), Reverse(ev.seq)),
                    ev,
                    body,
                ))
            })
            .collect();
        matched_events.sort_by_key(|a| a.0);
        matched_events.truncate(MAX_RECALLED_EVENTS);
        matched_events
            .into_iter()
            .map(|(_, ev, body)| {
                let date = s::story_date(ev.at_ms);
                let snippet = snippet_around(&body, &needles, EVENT_SNIPPET_CHARS);
                let line_text = match ev.actor_name.as_deref().filter(|n| !n.trim().is_empty()) {
                    Some(name) => format!("{name}: {snippet}"),
                    None => snippet,
                };
                let label = format_event_label(ev.actor_name.as_deref(), &body, EVENT_LABEL_CHARS);
                (ev.seq, date, label, line_text)
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    for (seq, date, label, line_text) in raw_to_add {
        found.push(make(
            "event",
            &seq.to_string(),
            3,
            false,
            seq,
            &date,
            &label,
            ("", "Earlier conversation"),
            line_text,
        ));
    }
    let query = Query::new(corpus, words, found.iter().map(|(_, _, about, _)| about));
    let mut ranked: Vec<_> = found
        .into_iter()
        .map(|(priority, seq, about, record)| {
            let score = query.score(&about);
            let priority = match priority {
                _ if record.pinned => 0,
                PROMISE => 2,
                3 if score == 0 => 4,
                known => known,
            };
            let relevance = if matches!(priority, 2 | 3) { score } else { 0 };
            let id = record.reference.memory_id.clone();
            ((priority, Reverse(relevance), Reverse(seq), id), record)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    let mut ranked: Vec<_> = ranked.into_iter().map(|(_, r)| r).collect();
    for (order, record) in ranked.iter_mut().enumerate() {
        record.order = order;
    }
    ranked.sort_by_key(|r| (!r.pinned, !r.promise));
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recall_scores_labels_and_snippets_use_only_visible_words() {
        let events = [RawEvent {
            seq: 1,
            actor_name: None,
            at_ms: 0,
            body: "Lantern <bgm>rain</bgm> here <bgm>still visible".into(),
        }];
        let query = |words: &str| {
            rank_and_format_with_events(
                &MemorySnapshot::default(),
                &events,
                &[words.to_owned()],
                "",
                0,
            )
        };
        assert!(query("rain").is_empty());
        let found = query("lantern");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].reference.label, "Lantern here <bgm>still visible");
        assert_eq!(found[0].text, "- Lantern here <bgm>still visible\n");
    }

    fn note(id: &str, summary: &str, seq: i64) -> CharacterMemory {
        CharacterMemory {
            id: id.into(),
            owner_id: "유나".into(),
            topic_key: "일".into(),
            summary: summary.into(),
            status: "active".into(),
            origin_seq: seq,
            ..Default::default()
        }
    }
    fn first(memories: Vec<CharacterMemory>, corpus: &[&str]) -> String {
        let m = MemorySnapshot {
            character_memories: memories,
            ..Default::default()
        };
        let corpus: Vec<_> = corpus.iter().map(|s| s.to_lowercase()).collect();
        rank_and_format_memories(&m, &corpus, "", 0)
            .remove(0)
            .reference
            .memory_id
    }

    #[test]
    fn korean_words_meet_whatever_particle_they_carry() {
        for (asked, kept) in [
            ("등대 기억나?", "등대에서 처음 만난 일"),
            ("우리 고양이는 잘 있어?", "길에서 고양이를 데려왔다"),
            ("비가 오네", "비를 맞으며 걸었다"),
            ("민지한테 물어봐", "민지가 문을 잠갔다"),
            ("그 편지 어디 뒀어", "편지는 서랍 안에 숨겼다"),
            ("Lighthouse 갔던 날", "the lighthouse was cold"),
        ] {
            let others = ["아침에 빵을 먹었다", "새 신발을 샀다", "버스를 놓쳤다"];
            let mut all = vec![note("kept", kept, 1)];
            all.extend(
                others
                    .iter()
                    .zip(2..)
                    .map(|(text, i)| note(&format!("o{i}"), text, i)),
            );
            assert_eq!(first(all, &[asked]), "kept", "{asked}");
        }
        assert!(terms("먹었다 갔습니다").is_disjoint(&terms("있었다 합니다")));
    }

    #[test]
    fn an_old_promise_is_found_among_five_hundred_memories() {
        let mut all = vec![note("promise", "첫눈이 오면 등대에서 만나기로 약속했다", 1)];
        for i in 2..=500 {
            all.push(note(
                &format!("m{i}"),
                &format!("{i}번째 날 서점에서 유나가 책을 정리하고 커피를 마셨다"),
                i,
            ));
        }
        let talk = [
            "서점에서 책을 정리했다",
            "커피를 마셨다",
            "그런데 첫눈이 오면 뭐 하기로 했지?",
        ];
        assert_eq!(first(all, &talk), "promise");
    }

    #[test]
    fn a_memory_is_told_under_who_and_when_without_empty_places() {
        let mut felt = note("a", "Lent an umbrella.", 1);
        felt.story_date = "1970-01-01".into();
        felt.emotion = "fluttered".into();
        let m = MemorySnapshot {
            character_memories: vec![felt, note("b", "Met\nat  noon.", 2)],
            beliefs: vec![CharacterBelief {
                owner_id: "유나".into(),
                topic_key: "coffee".into(),
                value: "dislikes it".into(),
                status: "active".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let day = 86_400_000;
        let mut told: Vec<_> = rank_and_format_memories(&m, &[], "", day)
            .into_iter()
            .map(|r| format!("{}{}{}", r.head, r.day, r.text))
            .collect();
        told.sort();
        assert_eq!(
            told,
            [
                "What 유나 believes:\n- coffee: dislikes it\n",
                "What 유나 remembers:\n- Met at noon.\n",
                "What 유나 remembers:\n1970-01-01 (1 day ago)\n- Lent an umbrella. (fluttered)\n",
            ]
        );
    }

    #[test]
    fn promises_come_first_and_the_one_talked_about_before_the_rest() {
        let fact = |id: &str, kind: &str, title: &str, seq| WorldFact {
            id: id.into(),
            kind: kind.into(),
            title: title.into(),
            status: "ongoing".into(),
            origin_seq: seq,
            ..Default::default()
        };
        let m = MemorySnapshot {
            world_facts: vec![
                fact("old", "promise", "등대에서 만나기", 1),
                fact("new", "promise", "책 돌려주기", 9),
                fact("place", "place", "등대", 5),
            ],
            ..Default::default()
        };
        let ranked = rank_and_format_memories(&m, &["등대 기억나?".into()], "", 0);
        let ids: Vec<_> = ranked
            .iter()
            .map(|r| r.reference.memory_id.as_str())
            .collect();
        assert_eq!(ids, ["old", "new", "place"]);
        assert!(ranked[2].order < ranked[1].order, "it fits the talk better");
    }

    #[test]
    fn english_words_meet_in_their_usual_forms() {
        for forms in [
            &["umbrella", "umbrellas"][..],
            &["promise", "promises", "promised", "promising"],
            &["lend", "lending"],
            &["stop", "stopped", "stopping"],
            &["call", "calls", "called"],
            &["story", "stories"],
            &["house", "houses"],
            &["kiss", "kisses", "kissed"],
        ] {
            let stems: HashSet<_> = forms.iter().map(|w| stem(w)).collect();
            assert_eq!(stems.len(), 1, "{stems:?}");
        }
        assert_ne!(stem("station"), stem("state"));
        assert!(terms("It was the").is_empty());
    }
}
