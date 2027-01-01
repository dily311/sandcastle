use crate::*;
use rusqlite::{params, OptionalExtension, Row};
use std::collections::HashMap;

pub const LIBRARY_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 5,
    name: "0005_library_v1",
    sql: include_str!("../0005_library_v1.sql"),
};
pub const LIBRARY_KINDS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 9,
    name: "0009_library_kinds_v1",
    sql: include_str!("../0009_library_kinds_v1.sql"),
};
pub const TRANSLATION_CACHE_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 10,
    name: "0010_translation_cache_v1",
    sql: include_str!("../0010_translation_cache_v1.sql"),
};
pub const STORY_CARDS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 11,
    name: "0011_story_cards_v1",
    sql: include_str!("../0011_story_cards_v1.sql"),
};
pub const THEMES_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 13,
    name: "0013_themes_v1",
    sql: include_str!("../0013_themes_v1.sql"),
};
pub const SYNC_PIECES_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 14,
    name: "0014_sync_pieces_v1",
    sql: include_str!("../0014_sync_pieces_v1.sql"),
};
pub const EVENT_LOOKUP_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 15,
    name: "0015_event_lookup_v1",
    sql: include_str!("../0015_event_lookup_v1.sql"),
};
pub const HELD_DRAFT_META_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 16,
    name: "0016_held_draft_meta_v1",
    sql: include_str!("../0016_held_draft_meta_v1.sql"),
};
pub const WRITINGS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 18,
    name: "0018_library_writings_v1",
    sql: include_str!("../0018_library_writings_v1.sql"),
};
/// Kinds the model is never shown by itself, so a change to them leaves the cached prompt as it is.
const APART: [&str; 4] = ["document", "user_script", "agent_chat", "story_script"];
const MISSING: StoryCoreError = StoryCoreError::Domain("LIBRARY_ITEM_NOT_FOUND");
/// Story-scoped automated scripts kept apart from the general library: approving one is a decision of its own.
pub const STORY_SCRIPT: &str = "story_script";
/// Purged tombstones are not in the library, once the schema knows them.
fn live(tx: &Transaction<'_>) -> Result<&'static str> {
    Ok(if user_scripts_installed(tx)? {
        " AND purged=0"
    } else {
        ""
    })
}
pub(crate) fn installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='event_swipes'")?
        .exists([])?)
}
#[derive(Clone, Debug)]
pub struct LibraryInput {
    pub id: Option<String>,
    pub kind: String,
    pub name: String,
    pub scope: String,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub data_json: String,
    pub raw_json: Option<String>,
}
#[derive(Clone, Debug)]
pub struct LibraryItem {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub scope: String,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub order_key: String,
    pub data_json: String,
    pub raw_json: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}
fn row(r: &Row<'_>) -> rusqlite::Result<LibraryItem> {
    Ok(LibraryItem {
        id: r.get("id")?,
        kind: r.get("kind")?,
        name: r.get("name")?,
        scope: r.get("scope")?,
        scope_id: r.get("scope_id")?,
        enabled: r.get("enabled")?,
        sort_order: r.get("sort_order")?,
        order_key: r.get("order_key")?,
        data_json: r.get("data_json")?,
        raw_json: r.get("raw_json")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        deleted_at: r.get("deleted_at")?,
    })
}
pub fn library_list(
    tx: &Transaction<'_>,
    kind: Option<&str>,
    deleted: bool,
) -> Result<Vec<LibraryItem>> {
    let mut stmt=tx.prepare(&format!("SELECT * FROM library_items WHERE (?1 IS NULL OR kind=?1) AND kind<>'story_script'{} AND (?2 OR deleted_at IS NULL) ORDER BY CASE scope WHEN 'global' THEN 0 WHEN 'character' THEN 1 ELSE 2 END,sort_order,order_key,id",live(tx)?))?;
    let rows = stmt.query_map(params![kind, deleted], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// Enabled items a story uses, most specific last. A branch has its own copies of what the story
/// it came from had.
pub fn library_in_scope(tx: &Transaction<'_>, story: &str, kind: &str) -> Result<Vec<LibraryItem>> {
    let owners = library_owners(tx, story)?;
    let mut items = library_list(tx, Some(kind), false)?;
    items.retain(|item| {
        item.enabled
            && match item.scope.as_str() {
                "global" => true,
                "character" => item.scope_id.as_ref().is_some_and(|id| owners.contains(id)),
                _ => item.scope_id.as_deref() == Some(story),
            }
    });
    Ok(items)
}
fn invalidate(tx: &Transaction<'_>, item: &LibraryItem) -> Result<()> {
    bump_revision(tx)?;
    if APART.contains(&item.kind.as_str()) {
        return Ok(());
    }
    tx.execute("UPDATE story SET cache_epoch=cache_epoch+1 WHERE deleted_at IS NULL AND purged=0 AND
 (?1='character' OR (?1='story' AND id=?2) OR (?1='global' AND
 (?3 IN ('regex','sticker_pack','status_panel','story_card') OR (?3='preset' AND id IN (SELECT story_id FROM story_library_links WHERE preset_id=?4))
 OR (?3='lorebook' AND id IN (SELECT story_id FROM story_lorebooks WHERE lorebook_id=?4)))))",params![item.scope,item.scope_id,item.kind,item.id])?;
    Ok(())
}
pub fn library_upsert(tx: &Transaction<'_>, x: LibraryInput) -> Result<LibraryItem> {
    if x.kind == STORY_SCRIPT {
        return Err(INVALID);
    }
    match (x.scope.as_str(), x.scope_id.as_deref()) {
        ("global", None) => {}
        ("character", Some(id))
            if tx
                .prepare("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?
                .exists([id])? => {}
        ("story", Some(id))
            if tx
                .prepare("SELECT 1 FROM story WHERE id=? AND deleted_at IS NULL AND purged=0")?
                .exists([id])? => {}
        _ => return Err(INVALID),
    }
    let item=tx.query_row(&format!("INSERT INTO library_items(id,kind,name,scope,scope_id,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at)
 VALUES(?1,?2,?3,?4,?5,?6,?7,?1,?8,coalesce(?9,?8),?10,?10)
 ON CONFLICT(id) DO UPDATE SET name=?3,enabled=?6,sort_order=?7,data_json=?8,raw_json=coalesce(?9,raw_json),updated_at=?10
 WHERE kind=?2 AND scope=?4 AND scope_id IS ?5 AND deleted_at IS NULL{} RETURNING *",live(tx)?),params![x.id.unwrap_or_else(new_id),x.kind,x.name,x.scope,x.scope_id,x.enabled,x.sort_order,x.data_json,x.raw_json,now_ms()],row).optional()?.ok_or(INVALID)?;
    invalidate(tx, &item)?;
    Ok(item)
}
pub fn library_soft_delete(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    if tx
        .prepare("SELECT 1 FROM library_items WHERE id=? AND kind=?")?
        .exists([id, STORY_SCRIPT])?
    {
        return Err(INVALID);
    }
    let now = now_ms();
    let item=tx.query_row("UPDATE library_items SET deleted_at=?1,updated_at=?1 WHERE id=?2 AND deleted_at IS NULL RETURNING *",params![now,id],row).optional()?.ok_or(MISSING)?;
    invalidate(tx, &item)?;
    Ok(now)
}
pub struct Binding {
    pub story_id: String,
    pub preset_id: Option<String>,
    pub lorebook_ids: Vec<String>,
    pub cutoff: i64,
    pub fallback: bool,
    pub epoch: i64,
}
pub fn library_binding(tx: &Transaction<'_>, id: &str) -> Result<Binding> {
    let epoch = story(tx, id)?.cache_epoch;
    let (preset_id,cutoff,fallback)=tx.query_row("SELECT l.preset_id,l.zone1_cutoff_seq,i.id IS NULL FROM story_library_links l LEFT JOIN library_items i ON i.id=l.preset_id AND i.kind='preset' AND i.enabled AND i.deleted_at IS NULL AND (i.scope!='story' OR i.scope_id=l.story_id) WHERE l.story_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.unwrap_or((None,0,true));
    let lorebook_ids=tx.prepare("SELECT lorebook_id FROM story_lorebooks WHERE story_id=? ORDER BY sort_order,lorebook_id")?.query_map([id],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(Binding {
        story_id: id.into(),
        preset_id,
        lorebook_ids,
        cutoff,
        fallback,
        epoch,
    })
}
/// What the preset of a story holds, when it has one that is in use.
pub fn story_preset(tx: &Transaction<'_>, id: &str) -> Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT i.data_json FROM story_library_links l JOIN library_items i ON i.id=l.preset_id
             WHERE l.story_id=? AND i.kind='preset' AND i.enabled AND i.deleted_at IS NULL
             AND (i.scope!='story' OR i.scope_id=l.story_id)",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}
pub fn story_bind_library(
    tx: &Transaction<'_>,
    id: &str,
    preset: Option<&str>,
    books: &[String],
) -> Result<Binding> {
    tip_seq(tx, id)?;
    let mut check=tx.prepare("SELECT 1 FROM library_items WHERE id=? AND kind=? AND deleted_at IS NULL AND (scope!='story' OR scope_id=?)")?;
    for (item, kind) in preset
        .into_iter()
        .map(|p| (p, "preset"))
        .chain(books.iter().map(|b| (b.as_str(), "lorebook")))
    {
        if !check.exists([item, kind, id])? {
            return Err(INVALID);
        }
    }
    tx.execute("INSERT INTO story_library_links(story_id,preset_id,updated_at) VALUES(?1,?2,?3) ON CONFLICT(story_id) DO UPDATE SET preset_id=?2,updated_at=?3",params![id,preset,now_ms()])?;
    tx.execute("DELETE FROM story_lorebooks WHERE story_id=?", [id])?;
    for (n, book) in books.iter().enumerate() {
        tx.execute(
            "INSERT INTO story_lorebooks VALUES(?,?,?)",
            params![id, book, n as i64],
        )?;
    }
    tx.execute(
        "UPDATE story SET cache_epoch=cache_epoch+1 WHERE id=?",
        [id],
    )?;
    bump_revision(tx)?;
    library_binding(tx, id)
}
pub(crate) fn fork_library(
    tx: &Transaction<'_>,
    parent: &str,
    child: &str,
    seq: i64,
) -> Result<()> {
    if !installed(tx)? {
        return Ok(());
    }
    let mut remap = HashMap::new();
    let ids=tx.prepare(&format!("SELECT id FROM library_items WHERE scope='story' AND scope_id=? AND kind<>'agent_chat' AND deleted_at IS NULL{}",live(tx)?))?.query_map([parent],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        let copy = new_id();
        tx.execute("INSERT INTO library_items(id,kind,name,scope,scope_id,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at)
 SELECT ?,kind,name,scope,?,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at FROM library_items WHERE id=?",params![copy,child,id])?;
        if user_scripts_installed(tx)? {
            tx.execute("INSERT INTO user_script_approvals SELECT ?3,?4,approved_sha256,approved_at FROM user_script_approvals
 WHERE story_id=?1 AND script_id=?2",params![parent,id,child,copy])?;
        }
        remap.insert(id, copy);
    }
    // Status display preferences are presentation only. Copy exact story-scoped IDs using
    // the same fork mapping; shared IDs remain stable. Ignore disabled, deleted and out-of-scope items.
    let mut meta: serde_json::Value =
        serde_json::from_str(&story(tx, child)?.meta_json).map_err(|_| INVALID)?;
    if let Some(displays) = meta
        .get_mut("statusDisplays")
        .and_then(serde_json::Value::as_array_mut)
    {
        if !displays.is_empty() {
            let allowed = library_in_scope(tx, parent, "status_panel")?;
            displays.retain_mut(|display| {
                let Some(id) = display.get("panelId").and_then(serde_json::Value::as_str) else {
                    return false;
                };
                let Some(panel) = allowed.iter().find(|panel| panel.id == id) else {
                    return false;
                };
                if panel.scope == "story" {
                    let Some(copy) = remap.get(id) else {
                        return false;
                    };
                    display["panelId"] = serde_json::Value::String(copy.clone());
                }
                true
            });
            tx.execute(
                "UPDATE story SET meta_json=? WHERE id=?",
                params![meta.to_string(), child],
            )?;
        }
    }
    // Questions about a story may be about what the branch leaves out, so they stay behind.
    // Deleted or foreign story items cannot be referenced by the child.
    let resolve = |id: String, scope: String| {
        if scope == "story" {
            remap.get(&id).cloned()
        } else {
            Some(id)
        }
    };
    if let Some((preset,scope,cutoff))=tx.query_row("SELECT preset_id,coalesce(scope,''),min(zone1_cutoff_seq,?) FROM story_library_links LEFT JOIN library_items ON id=preset_id WHERE story_id=?",params![seq,parent],|r|Ok((r.get::<_,Option<String>>(0)?,r.get(1)?,r.get::<_,i64>(2)?))).optional()?{
 tx.execute("INSERT INTO story_library_links VALUES(?,?,?,?)",params![child,preset.and_then(|p|resolve(p,scope)),cutoff,now_ms()])?;
 }
    let mut stmt=tx.prepare("SELECT lorebook_id,scope,b.sort_order FROM story_lorebooks b JOIN library_items ON id=lorebook_id WHERE story_id=?")?;
    let books = stmt.query_map([parent], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?))
    })?;
    for book in books {
        let (old, scope, order) = book?;
        if let Some(key) = resolve(old, scope) {
            tx.execute(
                "INSERT INTO story_lorebooks VALUES(?,?,?)",
                params![child, key, order],
            )?;
        }
    }
    Ok(())
}
pub fn story_create_with_greeting(
    tx: &Transaction<'_>,
    input: CreateStoryInput,
    character: String,
    audience: Vec<String>,
    body: String,
    alternates: Vec<String>,
) -> Result<StoryTimeline> {
    if !audience.contains(&character)
        || body.trim().is_empty()
        || !tx
            .prepare("SELECT 1 FROM person WHERE id=? AND kind='character' AND deleted_at IS NULL")?
            .exists([&character])?
    {
        return Err(INVALID);
    }
    let id = create_story(tx, input)?.id;
    open_story(tx, &id, Some(character), audience, body, alternates)?;
    timeline(tx, &id, None, &[], 1)
}
/// The first words of a story. The others can be swiped to.
pub(crate) fn open_story(
    tx: &Transaction<'_>,
    id: &str,
    actor_id: Option<String>,
    audience: Vec<String>,
    body: String,
    alternates: Vec<String>,
) -> Result<()> {
    let event = append_event(
        tx,
        AppendEventInput {
            story_id: id.to_owned(),
            actor_id,
            audience_ids: audience,
            channel: "scene".into(),
            kind: "assistant".into(),
            uid: None,
            at_ms: None,
            place: None,
            meta_json: None,
            body,
        },
    )?;
    for (index, text) in std::iter::once(event.body).chain(alternates).enumerate() {
        tx.execute(
            "INSERT INTO event_swipes VALUES(?,?,?,?,?,?,?)",
            params![
                new_id(),
                id,
                event.seq,
                index as i64,
                text,
                index == 0,
                event.real_at_ms
            ],
        )?;
    }
    finalize_initial_event_hash(tx, id, event.seq)
}
