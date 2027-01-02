use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const SYNC_BACKUP_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 8,
    name: "0008_sync_backup_v1",
    sql: include_str!("../0008_sync_backup_v1.sql"),
};
pub const LAN_PEER_SYNC_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 20,
    name: "0020_lan_peer_sync_v1",
    sql: include_str!("../0020_lan_peer_sync_v1.sql"),
};
pub const MAX_FORK_CHAIN_DEPTH: usize = 64;
pub fn sync_v8_installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_device_config'")?
        .exists([])?)
}
pub(crate) fn initialize(tx: &Transaction<'_>) -> Result<()> {
    tx.execute("INSERT OR IGNORE INTO sync_device_config(id,device_id,config_generation,target_kind,last_sync_status,updated_at) VALUES(1,?,1,'none','idle',?)",(new_id(),now_ms()))?;
    let mut stmt=tx.prepare("SELECT story_id,seq,origin_uid FROM event JOIN story s ON s.id=story_id WHERE s.parent_id IS NOT NULL AND seq<=s.fork_seq AND origin_uid IS NOT NULL AND uid NOT LIKE 'shadow-%' AND uid NOT LIKE 'syncevt-%' AND uid NOT LIKE 'synccont-%'")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, seq, origin) in rows {
        tx.execute(
            "UPDATE event SET uid=? WHERE story_id=? AND seq=?",
            (det_shadow_uid(&id, seq, &origin), id, seq),
        )?;
    }
    for (table, seq) in [
        ("event_swipes", "seq"),
        ("event_audience", "seq"),
        ("memory_generation_usages", "event_seq"),
        ("read_annotations", "event_seq"),
    ] {
        tx.execute(&format!("DELETE FROM {table} WHERE (story_id,{seq}) IN (SELECT story_id,seq FROM event WHERE purged)"),[])?;
    }
    Ok(())
}
fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn det_shadow_uid(target: &str, seq: i64, origin: &str) -> String {
    format!(
        "shadow-{}",
        &digest(format!("sandcastle-shadow-v1\0{target}\0{seq}\0{origin}"))[..32]
    )
}
pub fn det_swipe_id(target: &str, seq: i64, index: i64) -> String {
    format!(
        "swipe-{}",
        &digest(format!("sandcastle-swipe-v1\0{target}\0{seq}\0{index}"))[..32]
    )
}
pub fn sync_logical_identity<'a>(uid: &'a str, origin: Option<&'a str>) -> &'a str {
    if uid.starts_with("syncevt-") || uid.starts_with("synccont-") {
        origin.unwrap_or(uid)
    } else {
        uid
    }
}
pub fn conflict_family_stories(tx: &Transaction<'_>, story: &str) -> Result<Vec<String>> {
    let mut root = story.to_string();
    for _ in 0..MAX_FORK_CHAIN_DEPTH {
        if !root.starts_with("syncfork-") {
            break;
        }
        let parent: Option<String> = tx.query_row(
            "SELECT coalesce(conflict_source_story_id,parent_id) FROM story WHERE id=?",
            [&root],
            |r| r.get(0),
        )?;
        let Some(parent) = parent else { break };
        root = parent;
    }
    let mut st=tx.prepare("WITH RECURSIVE family(id) AS (SELECT ?1 UNION SELECT s.id FROM story s JOIN family f ON coalesce(s.conflict_source_story_id,s.parent_id)=f.id WHERE s.id GLOB 'syncfork-*') SELECT id FROM family")?;
    let rows = st.query_map([root], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub type SyncSwipe = (i64, String, bool);
pub fn event_version_hash(
    e: &EventRecord,
    swipes: &[SyncSwipe],
    parent: Option<&str>,
) -> Result<String> {
    let mut fields = json!({"channel":e.channel,"kind":e.kind,"at_ms":e.at_ms,"real_at_ms":e.real_at_ms,"body":e.body,
 "meta_json":e.meta_json,"place":e.place,"actor_id":e.actor_id,"actor_name":e.actor_name,"deleted":e.deleted,
 "purged":e.purged,"sorted_audience_ids":e.audience_ids,"sorted_swipes":swipes});
    if e.purged {
        for (k, v) in [
            ("body", json!("")),
            ("meta_json", json!("{}")),
            ("actor_name", Value::Null),
            ("place", Value::Null),
            ("deleted", json!(true)),
            ("sorted_audience_ids", json!([])),
            ("sorted_swipes", json!([])),
        ] {
            fields[k] = v;
        }
    }
    fields.sort_all_objects();
    Ok(digest(format!(
        "sandcastle-ev-v2\0{}\0{}",
        parent.unwrap_or_default(),
        fields
    )))
}
pub fn sync_swipes(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<Vec<SyncSwipe>> {
    let mut st=tx.prepare("SELECT swipe_index,body,is_active FROM event_swipes WHERE story_id=? AND seq=? ORDER BY swipe_index")?;
    let rows = st.query_map((id, seq), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn seed_event_hash(
    tx: &Transaction<'_>,
    id: &str,
    seq: i64,
    parent: Option<&str>,
) -> Result<String> {
    let e = winner(tx, id, seq)?;
    let hash = event_version_hash(&e, &sync_swipes(tx, id, seq)?, parent)?;
    tx.execute("INSERT INTO event_version_ancestry SELECT story_id,seq,?1,?2,rev,origin_device_id,coalesce(?3,real_at_ms) FROM event WHERE story_id=?4 AND seq=?5",params![hash,parent,parent.map(|_|now_ms()),id,seq])?;
    Ok(hash)
}
pub fn current_event_hash(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<String> {
    if let Some(hash)=tx.prepare_cached("SELECT version_hash FROM event_version_ancestry WHERE story_id=? AND seq=? ORDER BY rev DESC LIMIT 1")?.query_row((id,seq),|r|r.get(0)).optional()?{return Ok(hash)}
    seed_event_hash(tx, id, seq, None)
}
pub fn finalize_initial_event_hash(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<()> {
    if sync_v8_installed(tx)? {
        tx.execute(
            "DELETE FROM event_version_ancestry WHERE story_id=? AND seq=? AND rev=1",
            (id, seq),
        )?;
        seed_event_hash(tx, id, seq, None)?;
    }
    Ok(())
}

// Table, provenance kind, logical key columns. This allowlist also defines the
// replicated columns. Local MVCC cutoffs and cache epochs never vote in LWW.
pub const ENTITIES: &[(&str, &str, &[&str])] = &[
    ("person", "person", &["id"]),
    ("library_items", "library_item", &["id"]),
    ("story", "story", &["id"]),
    ("story_cast", "story_cast", &["story_id", "person_id"]),
    ("story_era_settings", "story_era_settings", &["story_id"]),
    ("proactive_policies", "proactive_policy", &["story_id"]),
    ("story_library_links", "story_library_links", &["story_id"]),
    (
        "story_lorebooks",
        "story_lorebook",
        &["story_id", "lorebook_id"],
    ),
    ("story_threads", "story_thread", &["story_id", "channel"]),
    ("threads", "legacy_thread", &["story_id", "channel"]),
    ("character_routines", "character_routine", &["id"]),
    ("read_annotations", "read_annotation", &["id"]),
];
pub fn wire_field(col: &str) -> String {
    let mut parts = col.split('_');
    let mut field = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let mut chars = part.chars();
        if let Some(c) = chars.next() {
            field.push(c.to_ascii_uppercase());
            field.extend(chars)
        }
    }
    field
}
pub fn entity_columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut st = db.prepare(
        "SELECT name FROM pragma_table_info(?) WHERE name NOT IN ('cache_epoch','fork_revision')",
    )?;
    let rows = st.query_map([table], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn payload_hash(payload: &Value) -> String {
    let mut value = payload.clone();
    value.sort_all_objects();
    digest(value.to_string())
}

// Connection-local triggers cover SQL written by every domain module. They
// disappear on close, so a VACUUM copy has no dependency on custom functions.
pub(crate) fn install_provenance(db: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    db.create_scalar_function(
        "sc_hash",
        1,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_UTF8,
        |ctx| {
            let value: Value = ctx.get(0)?;
            Ok(payload_hash(&value))
        },
    )?;
    db.create_scalar_function("sc_now", 0, FunctionFlags::SQLITE_UTF8, |_| Ok(now_ms()))?;
    let tx = db.unchecked_transaction()?;
    if !sync_v8_installed(&tx)? {
        return Ok(());
    }
    for &(table, kind, keys) in ENTITIES {
        let cols = entity_columns(db, table)?;
        let key = keys
            .iter()
            .map(|k| format!("NEW.{k}"))
            .collect::<Vec<_>>()
            .join("||char(0)||");
        // What a JSON function made is still marked as JSON here, but the table keeps plain text.
        let mut fields = cols
            .iter()
            .map(|c| {
                let value = format!("iif(typeof(NEW.{c})='text',NEW.{c}||'',NEW.{c})");
                format!("'{}',{value}", wire_field(c))
            })
            .collect::<Vec<_>>()
            .join(",");
        if table == "story_lorebooks" {
            fields.push_str(",'active',json('true')");
        }
        let deleted = if cols.iter().any(|c| c == "deleted_at") {
            "NEW.deleted_at"
        } else {
            "NULL"
        };
        let stamp=match table{
 "story_lorebooks"=>"coalesce((SELECT updated_at FROM story_library_links WHERE story_id=NEW.story_id),(SELECT updated_at FROM story WHERE id=NEW.story_id),0)",
 "story_cast"=>"NEW.added_at","threads"=>"NEW.created_at",_=>"NEW.updated_at"};
        let values=format!("'{kind}',{key},(SELECT device_id FROM sync_device_config WHERE id=1),{stamp},sc_hash(json_object({fields})),{deleted}");
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO sync_entity_provenance SELECT {values} FROM {table} AS NEW"
            ),
            [],
        )?;
        let upsert="ON CONFLICT(entity_kind,entity_id) DO UPDATE SET provenance_device_id=excluded.provenance_device_id,updated_at=max(excluded.updated_at,sync_entity_provenance.updated_at+1),payload_sha256=excluded.payload_sha256,deleted_at=excluded.deleted_at WHERE payload_sha256!=excluded.payload_sha256";
        for op in ["INSERT", "UPDATE"] {
            let values = values.replacen(stamp, "sc_now()", 1);
            tx.execute_batch(&format!("CREATE TEMP TRIGGER sc_{table}_{op} AFTER {op} ON {table} BEGIN INSERT INTO sync_entity_provenance VALUES({values}) {upsert}; END;"))?;
        }
        if table == "story_lorebooks" {
            tx.execute_batch(&format!("CREATE TEMP TRIGGER sc_unbind AFTER DELETE ON story_lorebooks BEGIN INSERT INTO sync_entity_provenance VALUES('story_lorebook',OLD.story_id||char(0)||OLD.lorebook_id,(SELECT device_id FROM sync_device_config WHERE id=1),sc_now(),sc_hash(json_object('storyId',OLD.story_id,'lorebookId',OLD.lorebook_id,'active',json('false'))),sc_now()) {upsert}; END;"))?;
        }
    }
    tx.commit()?;
    Ok(())
}
