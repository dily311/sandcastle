//! The fork cutoff cannot express a moved suffix. Copy the visible versions
//! of each affected key, then retire just the previous winners on the source.
//! Temporary maps live for one relocation and roll back with the caller.
use super::*;
use memory_core::Version;

const TABLES: &[(&str, &str)] = &[
    ("short_term_note", "short_term_notes"),
    ("episode", "episodes"),
    ("world_fact", "world_facts"),
    ("character_belief", "character_beliefs"),
    ("character_memory", "character_memories"),
    ("arc", "arcs"),
    ("arc_block", "arc_blocks"),
];

fn columns(tx: &Transaction<'_>, table: &str) -> Result<Vec<String>> {
    let mut st = tx.prepare("SELECT name FROM pragma_table_info(?) ORDER BY cid")?;
    let rows = st.query_map([table], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn suffix(tx: &Transaction<'_>, m: &Version, k: i64) -> Result<bool> {
    Ok(m.anchor>=k || tx.prepare("SELECT 1 FROM memory_sources WHERE memory_kind=?1 AND memory_id=?2 AND event_seq>=?3 UNION ALL SELECT 1 FROM short_term_note_sources WHERE ?1='short_term_note' AND note_id=?2 AND event_seq>=?3")?.exists((&m.kind,&m.id,k))?)
}
pub(super) fn clone_suffix(
    tx: &Transaction<'_>,
    from: &str,
    f: &str,
    k: i64,
    children: &[String],
) -> Result<Vec<Version>> {
    let mut losing = vec![];
    for m in memory_core::winners_including_deleted(tx, from, None)? {
        if suffix(tx, &m, k)? {
            losing.push(m);
        }
    }
    tx.execute_batch("CREATE TEMP TABLE sc_map(kind TEXT, old TEXT, fresh TEXT,PRIMARY KEY(kind,old)) WITHOUT ROWID;
 CREATE TEMP TABLE sc_tree(story_id TEXT PRIMARY KEY) WITHOUT ROWID;")?;
    for c in children {
        tx.execute("WITH RECURSIVE tree(id) AS (SELECT ? UNION SELECT s.id FROM story s JOIN tree t ON t.id=s.parent_id) INSERT OR IGNORE INTO sc_tree SELECT id FROM tree",[c])?;
    }
    let line = sc::LINE;
    let mut query=tx.prepare(&format!("{line}, visible AS (
 SELECT v.* FROM line l JOIN memory_versions v USING(story_id) WHERE v.created_rev<=l.upto_rev AND v.anchor<=l.upto_seq),
 affected AS (SELECT memory_kind,key1,key2 FROM visible v WHERE anchor>=?2 OR EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind=v.memory_kind AND memory_id=v.id AND event_seq>=?2) OR (v.memory_kind='short_term_note' AND EXISTS(SELECT 1 FROM short_term_note_sources WHERE note_id=v.id AND event_seq>=?2)))
 SELECT DISTINCT v.memory_kind,v.id FROM visible v JOIN affected a ON a.memory_kind=v.memory_kind AND a.key1=v.key1 AND a.key2 IS v.key2
 UNION ALL SELECT 'span',s.id FROM memory_extraction_spans s JOIN line l USING(story_id) WHERE s.end_seq BETWEEN ?2 AND l.upto_seq AND s.created_rev<=l.upto_rev"))?;
    for row in query.query_map((from, k), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (kind, id) = row?;
        let new = deterministic("syncclone", &format!("{f}\0{kind}\0{id}"), 32);
        tx.execute("INSERT INTO sc_map VALUES(?,?,?)", (kind, id, new))?;
    }
    drop(query);
    for &(kind, table) in TABLES
        .iter()
        .chain([("span", "memory_extraction_spans")].iter())
    {
        let fields=columns(tx,table)?.iter().map(|c|match c.as_str(){
 "id"=>"m.fresh".into(),"story_id"=>"?1".into(),
 "arc_id"=>"coalesce((SELECT fresh FROM sc_map WHERE kind='arc' AND old=t.arc_id),t.arc_id)".into(),
 "origin_fact_id"=>"coalesce((SELECT fresh FROM sc_map WHERE kind='world_fact' AND old=t.origin_fact_id),t.origin_fact_id)".into(),
 _=>format!("t.{c}")}).collect::<Vec<String>>().join(",");
        tx.execute(&format!("INSERT INTO {table} SELECT {fields} FROM {table} t JOIN sc_map m ON m.kind=?2 AND m.old=t.id"),(f,kind))?;
    }
    for (kind, table, id, field) in [
        (
            "short_term_note",
            "short_term_note_witnesses",
            "note_id",
            "person_id",
        ),
        ("episode", "episode_witnesses", "episode_id", "person_id"),
        ("world_fact", "world_fact_witnesses", "fact_id", "person_id"),
        ("arc_block", "arc_block_witnesses", "block_id", "person_id"),
        (
            "span",
            "memory_extraction_span_events",
            "span_id",
            "event_seq",
        ),
    ] {
        tx.execute(&format!("INSERT INTO {table} SELECT fresh,{field} FROM {table} JOIN sc_map ON kind=? AND old={id}"),[kind])?;
    }
    for sql in [
 "INSERT INTO short_term_note_sources SELECT fresh,?2,event_seq FROM short_term_note_sources JOIN sc_map ON kind='short_term_note' AND old=note_id",
 "INSERT INTO memory_sources SELECT memory_kind,fresh,?2,event_seq FROM memory_sources JOIN sc_map ON kind=memory_kind AND old=memory_id",
 "INSERT INTO memory_invalidations SELECT DISTINCT memory_kind,fresh,?2,created_rev,source_event_seq FROM memory_invalidations JOIN line USING(story_id) JOIN sc_map ON kind=memory_kind AND old=memory_id WHERE created_rev<=upto_rev AND source_event_seq<=upto_seq",
 "INSERT INTO memory_extraction_span_invalidations SELECT DISTINCT fresh,?2,created_rev,source_event_seq FROM memory_extraction_span_invalidations JOIN line USING(story_id) JOIN sc_map ON kind='span' AND old=span_id WHERE created_rev<=upto_rev AND source_event_seq<=upto_seq",
 "INSERT INTO memory_edges SELECT DISTINCT parent_kind,parent_lineage_id,child_kind,child_lineage_id,?2 FROM memory_edges JOIN line USING(story_id)",
 "INSERT INTO memory_version_edges SELECT DISTINCT parent_kind,coalesce(p.fresh,parent_id),child_kind,coalesce(c.fresh,child_id),?2,created_rev FROM memory_version_edges JOIN line USING(story_id) LEFT JOIN sc_map p ON p.kind=parent_kind AND p.old=parent_id LEFT JOIN sc_map c ON c.kind=child_kind AND c.old=child_id WHERE created_rev<=upto_rev AND (p.fresh IS NOT NULL OR c.fresh IS NOT NULL)"
 ]{tx.execute(&format!("{line} {sql}"),(from,f))?;}
    // Explicit fail-closed exclusion: `memory_provenance_seal` and `memory_provenance_deps`
    // are intentionally not copied/forged for cloned conflict-suffix IDs so post-conflict
    // cloned memories stay excluded by Story Assistant until locally re-extracted.
    tx.execute_batch("INSERT INTO memory_auto_origins SELECT kind,fresh FROM memory_auto_origins JOIN sc_map ON kind=memory_kind AND old=memory_id;
 INSERT INTO arc_version_sources SELECT a.fresh,coalesce(b.fresh,source_arc_id) FROM arc_version_sources JOIN sc_map a ON a.kind='arc' AND a.old=arc_id LEFT JOIN sc_map b ON b.kind='arc' AND b.old=source_arc_id;
 INSERT INTO arc_block_memberships SELECT coalesce(a.fresh,arc_id),coalesce(b.fresh,block_id) FROM arc_block_memberships LEFT JOIN sc_map a ON a.kind='arc' AND a.old=arc_id LEFT JOIN sc_map b ON b.kind='arc_block' AND b.old=block_id WHERE a.fresh IS NOT NULL OR b.fresh IS NOT NULL;")?;
    for (table, col, kind) in [
        ("arc_blocks", "arc_id", "'arc'"),
        ("memory_invalidations", "memory_id", "memory_kind"),
        ("memory_extraction_span_invalidations", "span_id", "'span'"),
        ("memory_version_edges", "parent_id", "parent_kind"),
        ("memory_version_edges", "child_id", "child_kind"),
        ("character_beliefs", "origin_fact_id", "'world_fact'"),
        ("memory_generation_usages", "memory_id", "memory_kind"),
    ] {
        tx.execute(&format!("UPDATE {table} SET {col}=m.fresh FROM sc_map m WHERE story_id IN sc_tree AND m.kind={kind} AND {col}=m.old"),[])?;
    }
    tx.execute_batch("UPDATE arc_version_sources SET source_arc_id=m.fresh FROM sc_map m WHERE m.kind='arc' AND source_arc_id=m.old AND arc_id IN (SELECT id FROM arcs WHERE story_id IN sc_tree);
 UPDATE arc_block_memberships SET block_id=m.fresh FROM sc_map m WHERE m.kind='arc_block' AND block_id=m.old AND arc_id IN (SELECT id FROM arcs WHERE story_id IN sc_tree);
 UPDATE arc_block_memberships SET arc_id=m.fresh FROM sc_map m WHERE m.kind='arc' AND arc_id=m.old AND block_id IN (SELECT id FROM arc_blocks WHERE story_id IN sc_tree);")?;
    Ok(losing)
}

pub(super) fn retire(
    tx: &Transaction<'_>,
    target: &str,
    f: &str,
    k: i64,
    losing: Vec<Version>,
) -> Result<()> {
    tx.execute("UPDATE memory_generation_usages SET memory_id=m.fresh FROM sc_map m WHERE story_id=? AND m.kind=memory_kind AND memory_id=m.old",[f])?;
    tx.execute_batch("DROP TABLE temp.sc_tree; DROP TABLE temp.sc_map;")?;
    for m in losing {
        let table = TABLES.iter().find(|r| r.0 == m.kind).ok_or_else(invalid)?.1;
        let fields = columns(tx, table)?
            .iter()
            .map(|col| {
                match col.as_str() {
                    "id" => "?1",
                    "story_id" => "?2",
                    "created_rev" => "?3",
                    "origin_seq" | "start_seq" | "end_seq" => "?4",
                    "updated_at" => "?5",
                    "user_override" | "pinned" => "0",
                    "suppressed" => "1",
                    "status" if m.kind == "short_term_note" => "'expired'",
                    "status" => "'stale'",
                    c => c,
                }
                .to_owned()
            })
            .collect::<Vec<_>>()
            .join(",");
        let id = deterministic(
            "syncretire",
            &format!("{target}\0{f}\0{}\0{}", m.kind, m.id),
            24,
        );
        tx.execute(
            &format!("INSERT INTO {table} SELECT {fields} FROM {table} WHERE id=?6"),
            params![id, target, bump_revision(tx)?, k, now_ms(), m.id],
        )?;
    }
    Ok(())
}
