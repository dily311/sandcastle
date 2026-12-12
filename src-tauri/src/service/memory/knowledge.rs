//! Materialized per-actor intervals. Evidence always belongs to an actual delivered message.
use crate::{
    db::conversation::get_conversation,
    error::Result,
    service::{
        memory_graph::{MemoryNode, NodeLifecycle, SourceRef},
        timeline,
    },
};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::HashSet;

pub async fn record(db: &mut SqliteConnection, node: &MemoryNode) -> Result<()> {
    let Some(room) = node.conversation_id.as_deref() else { return Ok(()) };
    if node.source_stale || node.lifecycle != NodeLifecycle::Active {
        return Ok(());
    }
    let Some((root, head)) = sqlx::query_as::<_, (String, i64)>("SELECT timeline_id,head FROM timeline_channels WHERE room=?")
        .bind(room)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(());
    };
    let conv = get_conversation(&mut *db, room).await?;
    let Some(actor) = timeline::actor(&conv) else { return Ok(()) };
    let mut sources = vec![];
    for src in &node.source_refs {
        let SourceRef::Message { conversation_id, id, .. } = src else { continue };
        if conversation_id != room {
            return Ok(());
        }
        let Some(event)=sqlx::query_as::<_,(i64,String)>("SELECT e.seq,e.id FROM timeline_events e JOIN messages m ON m.id=e.source_id WHERE e.timeline_id=? AND e.room=? AND e.id='message:'||? AND e.kind='message'").bind(&root).bind(room).bind(id).fetch_optional(&mut *db).await? else{return Ok(())};
        sources.push(event);
    }
    sources.sort();
    let Some((learned, via)) = sources.last() else { return Ok(()) };
    // Only a stable fact key can unify claims from different rooms. A name is not a key.
    let key = node.dedupe_key.as_deref().unwrap_or(&node.id);
    let key = key.strip_prefix("fact:").and_then(|k| k.split_once(':')).map(|(_, key)| key).unwrap_or(key);
    let (fact, field) = key.rsplit_once('#').unwrap_or((key, "value"));
    let fact = serde_json::json!([node.persona_id, fact]).to_string();
    sqlx::query("INSERT OR IGNORE INTO memory_facts(timeline_id,fact_id,field) VALUES(?,?,?)")
        .bind(&root)
        .bind(&fact)
        .bind(field)
        .execute(&mut *db)
        .await?;
    for (_, source) in &sources {
        sqlx::query("INSERT OR IGNORE INTO memory_evidence VALUES(?,?,?,?,?,?)")
            .bind(&root)
            .bind(&fact)
            .bind(field)
            .bind(&node.id)
            .bind(node.rev)
            .bind(source)
            .execute(&mut *db)
            .await?;
    }
    let at = if node.rev > 0 && node.origin == crate::service::memory_graph::NodeOrigin::User {
        head
    } else {
        *learned
    };
    let next: Option<i64> =
        sqlx::query_scalar("SELECT MIN(learned_seq) FROM memory_knowledge WHERE timeline_id=? AND actor_id=? AND fact_id=? AND field=? AND learned_seq>?")
            .bind(&root)
            .bind(&actor)
            .bind(&fact)
            .bind(field)
            .bind(at)
            .fetch_one(&mut *db)
            .await?;
    sqlx::query("UPDATE memory_knowledge SET until_seq=?5 WHERE timeline_id=?1 AND actor_id=?2 AND fact_id=?3 AND field=?4 AND learned_seq<?5 AND (until_seq IS NULL OR until_seq>?5)")
    .bind(&root).bind(&actor).bind(&fact).bind(field).bind(at).execute(&mut *db).await?;
    let prior: Option<String> =
        sqlx::query_scalar("SELECT node_id FROM memory_knowledge WHERE timeline_id=? AND actor_id=? AND fact_id=? AND field=? AND learned_seq=?")
            .bind(&root)
            .bind(&actor)
            .bind(&fact)
            .bind(field)
            .bind(at)
            .fetch_optional(&mut *db)
            .await?;
    if let Some(existing) = prior {
        if existing == node.id {
            sqlx::query("UPDATE memory_knowledge SET rev=?1,via_event_id=?2 WHERE node_id=?3 AND learned_seq=?4 AND rev<?1")
                .bind(node.rev)
                .bind(via)
                .bind(&node.id)
                .bind(at)
                .execute(db)
                .await?;
        }
        return Ok(());
    }
    sqlx::query("INSERT INTO memory_knowledge VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(root)
        .bind(actor)
        .bind(fact)
        .bind(field)
        .bind(&node.id)
        .bind(node.rev)
        .bind(via)
        .bind(at)
        .bind(next)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn inactive(db: &SqlitePool, room: &str) -> Result<HashSet<String>> {
    let nodes: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT e.node_id FROM memory_evidence e JOIN timeline_channels c ON c.timeline_id=e.timeline_id WHERE c.room=? AND NOT EXISTS
 (SELECT 1 FROM memory_knowledge k WHERE k.node_id=e.node_id AND k.learned_seq<=c.head AND (k.until_seq IS NULL OR k.until_seq>c.head))",
    )
    .bind(room)
    .fetch_all(db)
    .await?;
    Ok(nodes.into_iter().collect())
}

pub async fn copy(db: &mut SqliteConnection, root: &str, child: &str, cut: i64, ids: &std::collections::HashMap<String, String>) -> Result<()> {
    let map = serde_json::json!(ids).to_string();
    sqlx::query("INSERT INTO memory_facts SELECT DISTINCT ?,k.fact_id,k.field,NULL FROM memory_knowledge k WHERE k.timeline_id=? AND k.learned_seq<=?")
        .bind(child)
        .bind(root)
        .bind(cut)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO memory_evidence
 SELECT ?1,e.fact_id,e.field,m.value,0,t.id FROM memory_evidence e JOIN json_each(?2) m ON m.key=e.node_id
 JOIN timeline_events t ON t.timeline_id=?1 AND t.origin_event_id=e.event_id
 JOIN memory_facts f ON f.timeline_id=?1 AND f.fact_id=e.fact_id AND f.field=e.field
 WHERE e.timeline_id=?3",
    )
    .bind(child)
    .bind(&map)
    .bind(root)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "INSERT INTO memory_knowledge
 SELECT ?1,COALESCE('cast:'||a.value,k.actor_id),k.fact_id,k.field,m.value,0,t.id,k.learned_seq,
 CASE WHEN k.until_seq<=?4 THEN k.until_seq END
 FROM memory_knowledge k JOIN json_each(?2) m ON m.key=k.node_id
 LEFT JOIN json_each(?2) a ON 'cast:'||a.key=k.actor_id
 JOIN timeline_events t ON t.timeline_id=?1 AND t.origin_event_id=k.via_event_id
 WHERE k.timeline_id=?3 AND k.learned_seq<=?4",
    )
    .bind(child)
    .bind(&map)
    .bind(root)
    .bind(cut)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn covered_nodes(db: &SqlitePool, visible: &HashSet<String>) -> Result<Vec<String>> {
    if visible.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_scalar(
        "SELECT s.node_id FROM memory_node_sources s JOIN json_each(?1) v ON v.value=s.source_id
 WHERE s.source_kind='message' AND NOT EXISTS (SELECT 1 FROM memory_node_sources x WHERE x.node_id=s.node_id
 AND (x.source_kind<>'message' OR x.source_id NOT IN (SELECT value FROM json_each(?1))))",
    )
    .bind(serde_json::json!(visible).to_string())
    .fetch_all(db)
    .await?)
}
