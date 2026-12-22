use super::*;
use chrono::{DateTime, NaiveDate};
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
                out.insert(run.to_lowercase());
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
    fn new<'a>(corpus: &[String], memories: impl Iterator<Item = &'a HashSet<String>>) -> Self {
        let mut said = HashMap::new();
        if let Some((last, before)) = corpus.split_last() {
            said.extend(before.iter().flat_map(|text| terms(text)).map(|t| (t, 1)));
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
pub struct Record {
    pub reference: UsedMemoryRef,
    pub line: String,
    pub pinned: bool,
}

pub fn rank_and_format_memories(m: &MemorySnapshot, corpus: &[String], now: i64) -> Vec<Record> {
    let today = DateTime::from_timestamp_millis(now).map(|dt| dt.date_naive());
    let mut found = vec![];
    let mut add = |kind: &str,
                   id: &str,
                   priority: u8,
                   pinned: bool,
                   seq: i64,
                   date: &str,
                   label: &str,
                   body: String| {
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
        let about = terms(&format!("{label} {body}"));
        let record = Record {
            reference,
            line,
            pinned,
        };
        found.push((priority, seq, about, record));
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
    let query = Query::new(corpus, found.iter().map(|(_, _, about, _)| about));
    let mut ranked: Vec<_> = found
        .into_iter()
        .map(|(priority, seq, about, record)| {
            let score = query.score(&about);
            let priority = match priority {
                _ if record.pinned => 0,
                3 if score == 0 => 4,
                known => known,
            };
            let relevance = if matches!(priority, 2 | 3) { score } else { 0 };
            let order = if priority == 1 {
                seq
            } else {
                seq.saturating_neg()
            };
            let id = record.reference.memory_id.clone();
            ((priority, Reverse(relevance), order, id), record)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    ranked.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        rank_and_format_memories(&m, &corpus, 0)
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
}
