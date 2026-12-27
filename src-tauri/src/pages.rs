//! Lists that come a page at a time. Looking for something, narrowing down, and ordering happen here,
//! and only what a list shows is sent. What is written on a card or in a book comes when it is opened.

use std::cmp::Ordering;

use serde_json::Value;
use story_core::{
    self as s,
    rusqlite::{self, Row},
    StoryTransaction as Tx,
};

use crate::ipc::pages_contract::{LibraryRowV1, ListSortV1, PersonRowV1, StoryRowV1};

const INTRO: usize = 120;

#[derive(Clone)]
pub struct Ask {
    pub query: String,
    pub sort: ListSortV1,
    pub descending: bool,
    /// Where the last page ended.
    pub cursor: Option<Place>,
    pub limit: usize,
    /// Hangul stands before other letters in Korean.
    pub korean: bool,
}
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<Place>,
    pub total: u32,
    pub matched: u32,
}
/// Where something stands in a list. The id keeps the order the same when all else is equal,
/// so that no page skips or repeats anything.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    /// Pinned ones come first, whatever the order.
    after_pinned: bool,
    key: String,
    id: String,
}

/// What the order is made of.
struct Known<'a> {
    id: &'a str,
    name: &'a str,
    pinned: bool,
    created: i64,
    updated: i64,
}
impl Ask {
    fn place(&self, x: &Known<'_>) -> Place {
        let key = match self.sort {
            ListSortV1::Name => self.letters(x.name),
            ListSortV1::Recent => format!("{:020}", x.updated.max(0)),
            ListSortV1::Created => format!("{:020}", x.created.max(0)),
        };
        Place {
            after_pinned: !x.pinned,
            key,
            id: x.id.to_owned(),
        }
    }
    fn letters(&self, name: &str) -> String {
        let hangul = |c: char| self.korean && matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ');
        name.trim()
            .to_lowercase()
            .chars()
            .flat_map(|c| hangul(c).then_some('\u{1}').into_iter().chain([c]))
            .collect()
    }
    fn compare(&self, a: &Place, b: &Place) -> Ordering {
        let key = a.key.cmp(&b.key);
        a.after_pinned
            .cmp(&b.after_pinned)
            .then(if self.descending { key.reverse() } else { key })
            .then_with(|| a.id.cmp(&b.id))
    }
    fn finds(&self, words: &str) -> bool {
        words.to_lowercase().contains(&self.query.trim().to_lowercase())
    }
    fn page<T>(&self, mut found: Vec<(Place, T)>, total: usize) -> Page<T> {
        let matched = found.len();
        found.sort_by(|a, b| self.compare(&a.0, &b.0));
        if let Some(cursor) = &self.cursor {
            found.retain(|(place, _)| self.compare(place, cursor) == Ordering::Greater);
        }
        let more = found.len() > self.limit;
        found.truncate(self.limit);
        let next = found.last().filter(|_| more).map(|(place, _)| place.clone());
        Page {
            items: found.into_iter().map(|(_, item)| item).collect(),
            next,
            total: total as u32,
            matched: matched as u32,
        }
    }
}

fn json(row: &Row<'_>, column: &str) -> rusqlite::Result<Value> {
    let text: Option<String> = row.get(column)?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
}
fn named<T: serde::de::DeserializeOwned>(value: String) -> s::Result<T> {
    serde_json::from_value(Value::String(value)).map_err(|_| s::INVALID)
}
fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
}
fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(text).collect()
}

#[derive(Default)]
pub struct PeopleFilter {
    /// `character`, `persona`, or `cast`.
    pub kind: Option<String>,
    pub favorite: bool,
    pub tag: Option<String>,
}
pub fn people(tx: &Tx<'_>, ask: &Ask, filter: &PeopleFilter) -> s::Result<Page<PersonRowV1>> {
    let mut stmt = tx.prepare(
        "SELECT id,name,kind,created_at,updated_at,meta_json,
           CASE WHEN json_type(meta_json,'$.tags') IS NULL THEN coalesce(card_json->'$.data.tags',card_json->'$.tags') END card_tags
         FROM person WHERE deleted_at IS NULL AND (?1 IS NULL OR kind=?1)",
    )?;
    let mut rows = stmt.query([&filter.kind])?;
    let (mut total, mut found) = (0, vec![]);
    while let Some(row) = rows.next()? {
        total += 1;
        let (meta, card_tags) = (json(row, "meta_json")?, json(row, "card_tags")?);
        let person = PersonRowV1 {
            id: row.get("id")?,
            name: row.get("name")?,
            kind: named(row.get("kind")?)?,
            intro: String::new(),
            tags: texts(if card_tags.is_null() { &meta["tags"] } else { &card_tags }),
            avatar_blob_sha256: text(&meta["assets"]["avatarBlobSha256"]),
            favorite: meta["favorite"] == true,
            updated_at_ms: row.get::<_, i64>("updated_at")?.to_string(),
        };
        let fits = (!filter.favorite || person.favorite) && filter.tag.as_ref().is_none_or(|tag| person.tags.contains(tag));
        if fits && ask.finds(&format!("{} {}", person.name, person.tags.join(" "))) {
            let known = Known {
                id: &person.id,
                name: &person.name,
                pinned: false,
                created: row.get("created_at")?,
                updated: row.get("updated_at")?,
            };
            found.push((ask.place(&known), person));
        }
    }
    let mut page = ask.page(found, total);
    let mut card = tx.prepare("SELECT coalesce(card_json->>'$.data.description',card_json->>'$.description','') FROM person WHERE id=?")?;
    for person in &mut page.items {
        let about: String = card.query_row([&person.id], |r| r.get(0))?;
        person.intro = crate::outline::plain(&about, INTRO).replace("{{char}}", &person.name);
    }
    Ok(page)
}

#[derive(Default)]
pub struct LibraryFilter {
    pub kind: Option<String>,
    pub scope: Option<String>,
    pub scope_id: Option<String>,
    pub enabled: Option<bool>,
}
/// Books are looked through as well as their names.
pub fn library(tx: &Tx<'_>, ask: &Ask, filter: &LibraryFilter) -> s::Result<Page<LibraryRowV1>> {
    let mut stmt = tx.prepare(
        "SELECT id,kind,name,scope,scope_id,enabled,sort_order,created_at,updated_at,
           json_array_length(data_json,CASE kind WHEN 'preset' THEN '$.prompts' WHEN 'lorebook' THEN '$.entries' WHEN 'quick_reply' THEN '$.entries'
             WHEN 'sticker_pack' THEN '$.stickers' WHEN 'status_panel' THEN '$.variables' WHEN 'story_card' THEN '$.attributes'
             WHEN 'font' THEN '$.faces' ELSE '$' END) listed,
           CASE WHEN kind='lorebook' AND json_type(data_json,'$.entries')='object' THEN (SELECT count(*) FROM json_each(data_json,'$.entries')) END keyed,
           CASE WHEN kind='lorebook' AND ?5<>'' THEN data_json ELSE '' END words
         FROM library_items WHERE deleted_at IS NULL AND purged=0 AND kind<>'story_script' AND (?1 IS NULL OR kind=?1) AND (?2 IS NULL OR scope=?2) AND (?3 IS NULL OR scope_id=?3)
           AND (?4 IS NULL OR enabled=?4)",
    )?;
    let mut rows = stmt.query((&filter.kind, &filter.scope, &filter.scope_id, filter.enabled, ask.query.trim()))?;
    let (mut total, mut found) = (0, vec![]);
    while let Some(row) = rows.next()? {
        total += 1;
        let name: String = row.get("name")?;
        if !ask.finds(&name) && !ask.finds(row.get_ref("words")?.as_str().unwrap_or_default()) {
            continue;
        }
        let item = LibraryRowV1 {
            id: row.get("id")?,
            kind: named(row.get("kind")?)?,
            scope: named(row.get("scope")?)?,
            scope_id: row.get("scope_id")?,
            enabled: row.get("enabled")?,
            sort_order: row.get("sort_order")?,
            entries: row.get::<_, Option<u32>>("keyed")?.or(row.get("listed")?).unwrap_or(0),
            updated_at_ms: row.get::<_, i64>("updated_at")?.to_string(),
            name,
        };
        let known = Known {
            id: &item.id,
            name: &item.name,
            pinned: false,
            created: row.get("created_at")?,
            updated: row.get("updated_at")?,
        };
        found.push((ask.place(&known), item));
    }
    Ok(ask.page(found, total))
}

#[derive(Default)]
pub struct StoryFilter {
    pub persona_id: Option<String>,
    /// Stories someone is in.
    pub person_id: Option<String>,
    pub folder: Option<String>,
    pub branched: bool,
}
/// Stories that stand on their own. Branches are counted in the one they left, and phones are not listed.
pub fn stories(tx: &Tx<'_>, ask: &Ask, filter: &StoryFilter) -> s::Result<Page<StoryRowV1>> {
    let mut stmt = tx.prepare(
        "WITH live AS (
           SELECT id,title,persona_id,parent_id,created_at,updated_at,meta_json,
             coalesce(meta_json->>'$.daily',0)=1 daily, coalesce(meta_json->>'$.copy',0)=1 copied
           FROM story WHERE deleted_at IS NULL AND purged=0),
         inside AS (SELECT b.id,b.parent_id FROM live b JOIN live p ON p.id=b.parent_id WHERE NOT b.copied AND NOT p.daily)
         SELECT live.*,(SELECT count(*) FROM inside WHERE inside.parent_id=live.id) branches,
           (SELECT json_group_array(p.id) FROM story_cast c JOIN person p ON p.id=c.person_id WHERE c.story_id=live.id) members,
           (SELECT group_concat(p.name,' ') FROM story_cast c JOIN person p ON p.id=c.person_id WHERE c.story_id=live.id) names
         FROM live WHERE NOT daily AND id NOT IN (SELECT id FROM inside)",
    )?;
    let mut rows = stmt.query([])?;
    let (mut total, mut found) = (0, vec![]);
    while let Some(row) = rows.next()? {
        total += 1;
        let meta = json(row, "meta_json")?;
        let story = StoryRowV1 {
            id: row.get("id")?,
            title: row.get("title")?,
            persona_id: row.get("persona_id")?,
            cast_ids: texts(&json(row, "members")?),
            cover_blob_sha256: text(&meta["assets"]["backgroundBlobSha256"]),
            folder: text(&meta["folder"]),
            pinned: meta["pinned"] == true,
            branches: row.get("branches")?,
            last_words: String::new(),
            updated_at_ms: row.get::<_, i64>("updated_at")?.to_string(),
        };
        let is = |wanted: &Option<String>, value: &Option<String>| wanted.is_none() || wanted == value;
        let fits = is(&filter.persona_id, &story.persona_id)
            && is(&filter.folder, &story.folder)
            && filter.person_id.as_ref().is_none_or(|id| story.cast_ids.contains(id))
            && (!filter.branched || story.branches > 0);
        let names = row.get::<_, Option<String>>("names")?.unwrap_or_default();
        if fits && ask.finds(&format!("{} {} {names}", story.title, story.folder.as_deref().unwrap_or_default())) {
            let known = Known {
                id: &story.id,
                name: &story.title,
                pinned: story.pinned,
                created: row.get("created_at")?,
                updated: row.get("updated_at")?,
            };
            found.push((ask.place(&known), story));
        }
    }
    let mut page = ask.page(found, total);
    for story in &mut page.items {
        story.last_words = crate::previews::last_words(tx, &story.id)?;
    }
    Ok(page)
}
