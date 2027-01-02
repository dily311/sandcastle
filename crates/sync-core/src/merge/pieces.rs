//! Everything a device has, as lines cut into pieces. Where a cut falls depends on the lines
//! around it alone, so a change leaves the pieces before and after it as they were.
use super::*;
use crate::memory;
use rusqlite::Connection;

const PIECE_BYTES: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Line {
    Person(Entity),
    Library(Entity),
    Story(Story),
    Event(Event),
    Note(Entity),
    /// The revision a story branched at, as this device counts them.
    Fork(String, i64),
    Memory(String, Vec<Value>),
}

struct Packer<F> {
    keep: F,
    piece: Vec<u8>,
}
impl<F: FnMut(Vec<u8>) -> Result<()>> Packer<F> {
    fn push(&mut self, key: &str, line: &Line) -> Result<()> {
        let text = serde_json::to_vec(line).map_err(|_| invalid())?;
        if self.piece.len() + text.len() > PIECE_BYTES {
            self.cut()?;
        }
        self.piece.extend(text);
        self.piece.push(b'\n');
        if sha(key.as_bytes()).starts_with("00") {
            self.cut()?;
        }
        Ok(())
    }
    fn cut(&mut self) -> Result<()> {
        if self.piece.is_empty() {
            return Ok(());
        }
        (self.keep)(std::mem::take(&mut self.piece))
    }
}

/// Hands over the pieces in order, holding one at a time.
pub fn pack(tx: &Transaction<'_>, keep: impl FnMut(Vec<u8>) -> Result<()>) -> Result<()> {
    let head = entities::snapshot(tx)?;
    head.validate_head()?;
    let mut out = Packer {
        keep,
        piece: vec![],
    };
    let stories: Vec<_> = head
        .stories
        .iter()
        .map(|s| s.id().map(str::to_owned))
        .collect::<Result<_>>()?;
    for e in head.people {
        out.push(&e.key(&["id"])?, &Line::Person(e))?;
    }
    for e in head.library_items {
        out.push(&e.key(&["id"])?, &Line::Library(e))?;
    }
    for (id, s) in stories.iter().zip(head.stories) {
        out.push(id, &Line::Story(s))?;
    }
    let mut seqs = tx.prepare("SELECT seq FROM event WHERE story_id=? ORDER BY seq")?;
    for id in &stories {
        for k in seqs.query_map([id], |r| r.get::<_, i64>(0))? {
            let e = Event::load(tx, id, k?)?;
            e.validate()?;
            out.push(&format!("{id}\0{}", e.row.seq), &Line::Event(e))?;
        }
    }
    for e in head.read_annotations {
        out.push(&e.key(&["id"])?, &Line::Note(e))?;
    }
    for (id, rev) in memory::forks(tx)? {
        out.push(&id.clone(), &Line::Fork(id, rev))?;
    }
    for table in memory::TABLES {
        let mut stmt = tx.prepare(&format!("SELECT * FROM {table}"))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let line = Line::Memory((*table).into(), memory::fields(row)?);
            let key = serde_json::to_string(&line).map_err(|_| invalid())?;
            out.push(&key, &line)?;
        }
    }
    out.cut()
}

/// Reads the pieces of another device. Its memories go to a database of their own, because they
/// keep that device's numbering until they are taken over.
pub fn unpack(pieces: impl Iterator<Item = Result<Vec<u8>>>) -> Result<(Domain, Connection)> {
    let mut domain = Domain::default();
    let mut forks = HashMap::new();
    let memories = memory::Memories::new()?;
    for piece in pieces {
        for line in piece?.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            match serde_json::from_slice(line).map_err(|_| invalid())? {
                Line::Person(e) => domain.people.push(e),
                Line::Library(e) => domain.library_items.push(e),
                Line::Story(s) => domain.stories.push(s),
                Line::Event(e) => domain.events.push(e),
                Line::Note(e) => domain.read_annotations.push(e),
                Line::Fork(id, rev) => drop(forks.insert(id, rev)),
                Line::Memory(table, fields) => memories.add(&table, fields)?,
            }
        }
    }
    domain.validate()?;
    for s in &domain.stories {
        let id = s.id()?;
        let fork = s.parent().map(|parent| (parent, s.cutoff()));
        memories.story(id, fork, forks.get(id).copied())?;
    }
    Ok((domain, memories.finish()?))
}
