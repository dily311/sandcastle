//! One SQLite write transaction per fork. No partially built room is visible.
use crate::{
    db::conversation,
    error::{AppError, Result},
    models::conversation::Conversation,
    service::{
        chat::{cast, vars},
        memory::ai_notes,
        memory_graph,
    },
};
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use uuid::Uuid;
type Ids = HashMap<String, String>;
fn id() -> String {
    Uuid::new_v4().to_string()
}
fn invalid(msg: &str) -> AppError {
    AppError::validation(msg, None)
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub async fn flush(c: &mut SqliteConnection) -> Result<()> {
    sqlx::query(
        "INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
      SELECT 'message:'||message_id,timeline_id,seq,room,'message',message_id,due FROM timeline_due",
    )
    .execute(&mut *c)
    .await?;
    sqlx::query("DELETE FROM timeline_pending WHERE EXISTS(SELECT 1 FROM timeline_events WHERE id='message:'||timeline_pending.message_id)")
        .execute(&mut *c)
        .await?;
    Ok(())
}

async fn previous(c: &mut SqliteConnection, op: &str, request: &Value) -> Result<Option<String>> {
    if op.trim().is_empty() {
        return Err(invalid("요청 ID가 필요합니다"));
    }
    let row: Option<(String, String)> = sqlx::query_as("SELECT request,result FROM timeline_operations WHERE id=?")
        .bind(op)
        .fetch_optional(c)
        .await?;
    match row {
        Some((req, result)) if req == request.to_string() => Ok(Some(result)),
        Some(_) => Err(invalid("이미 다른 작업에 사용한 요청입니다")),
        None => Ok(None),
    }
}
async fn remember(c: &mut SqliteConnection, op: &str, request: &Value, result: &str) -> Result<()> {
    sqlx::query("INSERT INTO timeline_operations VALUES(?,?,?)")
        .bind(op)
        .bind(request.to_string())
        .bind(result)
        .execute(c)
        .await?;
    Ok(())
}

/// The optional reply lets a retried request return its first result without another provider call.
pub(crate) async fn meeting_reply(db: &mut SqliteConnection, from: &str, host: &str, op: &str) -> Result<Option<crate::models::conversation::Message>> {
    if let Some(mid) = previous(db, op, &json!(["meet", from, host])).await? {
        let reply = crate::db::chat_ui::get_message(db, &mid).await?;
        if reply.conversation_id != host {
            return Err(invalid("전환한 대화를 확인할 수 없습니다"));
        }
        return Ok(Some(reply));
    }
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM conversations p JOIN conversations h ON h.id=p.host_conversation_id
         JOIN timeline_channels c ON c.room=p.id AND c.timeline_id=h.id
         WHERE p.id=? AND h.id=? AND p.mode='phone' AND h.mode='chat' AND p.persona_id IS h.persona_id)",
    )
    .bind(from)
    .bind(host)
    .fetch_one(db)
    .await?;
    if !valid {
        return Err(invalid("이 폰과 연결된 일반 대화와 페르소나를 확인하세요"));
    }
    Ok(None)
}

pub(crate) async fn remember_meeting(db: &mut SqliteConnection, from: &str, host: &str, op: &str, message: &str) -> Result<()> {
    remember(db, op, &json!(["meet", from, host]), message).await
}

#[cfg(test)]
pub async fn transition(db: &SqlitePool, from: &str, to: &str, summary: &str, op: &str) -> Result<()> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let req = json!(["transition", from, to, summary]);
    if previous(&mut tx, op, &req).await?.is_some() {
        return Ok(());
    }
    transition_in(&mut tx, from, to, summary).await?;
    remember(&mut tx, op, &req, to).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn transition_in(tx: &mut SqliteConnection, from: &str, to: &str, summary: &str) -> Result<()> {
    if from == to || summary.chars().count() > 500 {
        return Err(invalid("전환할 방과 상황을 확인하세요"));
    }
    flush(tx).await?;
    let r = sqlx::query(
        "INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at,payload)
 SELECT ?,a.timeline_id,a.head+1,a.room,'transition',b.room,?,?
 FROM timeline_channels a JOIN timeline_channels b USING(timeline_id)
 WHERE a.room=? AND b.room=? AND (a.room=a.timeline_id OR b.room=b.timeline_id)",
    )
    .bind(id())
    .bind(now())
    .bind(summary.trim())
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() != 1 {
        return Err(invalid("같은 이야기의 일반 대화와 폰 사이에서만 전환할 수 있습니다"));
    }
    Ok(())
}

pub(crate) fn remap(v: &mut Value, ids: &Ids) {
    match v {
        Value::Object(m) => {
            for (key, v) in m {
                if matches!(key.as_str(), "id" | "voiceCallId" | "messageId" | "replyTo" | "castId" | "conversationId") {
                    if let Some(new) = v.as_str().and_then(|x| ids.get(x)) {
                        *v = json!(new);
                    }
                } else {
                    remap(v, ids)
                }
            }
        }
        Value::Array(a) => {
            for v in a {
                remap(v, ids)
            }
        }
        _ => {}
    }
}

pub async fn fork(db: &SqlitePool, room: &str, at: Option<&str>, op: &str) -> Result<Conversation> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let req = json!(["fork", room, at]);
    if let Some(result) = previous(&mut tx, op, &req).await? {
        return Ok(conversation::get_conversation(&mut *tx, &result).await?);
    }
    flush(&mut tx).await?;
    let src = conversation::get_conversation(&mut *tx, room).await?;
    let global = src.mode == "phone" && src.host_conversation_id.is_none();
    let (root, cut) = if global {
        // Standalone phones have no shared event stream. Their local sequence is the boundary.
        let stop: i64 =
            sqlx::query_scalar("SELECT seq FROM messages WHERE conversation_id=? AND id=? AND COALESCE(json_extract(meta,'$.info.deliverAt'),0)<=?")
                .bind(room)
                .bind(at)
                .bind(now())
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| invalid("도착한 메시지만 분기할 수 있습니다"))?;
        (room.to_owned(), stop)
    } else {
        let (root, head): (String, i64) = sqlx::query_as("SELECT timeline_id,head FROM timeline_channels WHERE room=?")
            .bind(room)
            .fetch_one(&mut *tx)
            .await?;
        let cut = if let Some(mid) = at {
            sqlx::query_scalar::<_,i64>("SELECT e.seq FROM timeline_events e JOIN messages m ON e.source_id=m.id AND m.conversation_id=e.room WHERE e.kind='message' AND e.room=? AND e.timeline_id=? AND m.id=?")
                .bind(room).bind(&root).bind(mid).fetch_optional(&mut *tx).await?.ok_or_else(||invalid("이 방에 도착한 메시지만 분기할 수 있습니다"))?
        } else {
            head
        };
        (root, cut)
    };
    let mut rooms: Vec<String> = sqlx::query_scalar(
        "SELECT c.id FROM conversations c WHERE c.host_conversation_id=? AND c.mode='phone' AND
 EXISTS(SELECT 1 FROM timeline_events e WHERE e.timeline_id=? AND e.room=c.id AND e.seq<=?) ORDER BY c.id",
    )
    .bind(&root)
    .bind(&root)
    .bind(cut)
    .fetch_all(&mut *tx)
    .await?;
    rooms.insert(0, root.clone());
    let mut ids: Ids = rooms.iter().map(|r| (r.clone(), id())).collect();
    let child = ids[&root].clone();
    let focus = ids.get(room).cloned().ok_or_else(|| invalid("분기할 폰을 찾지 못했습니다"))?;
    sqlx::query("INSERT INTO timeline_guards VALUES ('fork')").execute(&mut *tx).await?;
    let events = sqlx::query("SELECT * FROM timeline_events WHERE timeline_id=? AND seq<=? ORDER BY seq")
        .bind(&root)
        .bind(cut)
        .fetch_all(&mut *tx)
        .await?;
    for e in &events {
        if matches!(e.get::<&str, _>("kind"), "message" | "post" | "comment") {
            ids.insert(e.get("source_id"), id());
        }
    }
    if global {
        let included: Vec<String> =
            sqlx::query_scalar("SELECT id FROM messages WHERE conversation_id=? AND seq<=? AND COALESCE(json_extract(meta,'$.info.deliverAt'),0)<=?")
                .bind(room)
                .bind(cut)
                .bind(now())
                .fetch_all(&mut *tx)
                .await?;
        ids.extend(included.into_iter().map(|mid| (mid, id())));
    }
    let mut cast_map = Ids::new();
    for old in &rooms {
        let dest = ids[old].clone();
        let src = conversation::get_conversation(&mut *tx, old).await?;
        let title = if old != &root {
            src.title.clone()
        } else if at.is_some() {
            format!("{} · #{} 분기", src.title, cut)
        } else {
            format!("{} (복제)", src.title)
        };
        let new_host = (old != &root).then_some(&child);
        sqlx::query("INSERT INTO conversations (id,title,character_id,persona_id,prompt_preset_id,world_info_ids,mode,pinned,images_enabled,folder_id,api_profile_id,model,created_at,updated_at,host_conversation_id)
 SELECT ?,?,character_id,persona_id,prompt_preset_id,world_info_ids,mode,0,images_enabled,folder_id,api_profile_id,model,?,?,? FROM conversations WHERE id=?")
 .bind(&dest).bind(title).bind(now()).bind(now()).bind(new_host).bind(old).execute(&mut *tx).await?;
        if old == &root && !global {
            sqlx::query(
                "INSERT INTO conversation_timelines(id,parent_timeline_id,fork_event_seq,head_event_seq,policy_version)
 SELECT ?,id,?,?,policy_version FROM conversation_timelines WHERE id=?",
            )
            .bind(&child)
            .bind(cut)
            .bind(cut)
            .bind(&root)
            .execute(&mut *tx)
            .await?;
            cast_map = cast::copy_room_cast(&mut tx, &root, &child).await?;
            ids.extend(cast_map.clone());
            sqlx::query("INSERT INTO chat_phone_contacts(host_conversation_id,character_id,status,sort_order,created_at)
 SELECT ?,character_id,status,sort_order,created_at FROM chat_phone_contacts WHERE host_conversation_id=? AND created_at<=COALESCE((SELECT visible_at FROM timeline_events WHERE timeline_id=? AND seq=?),?)")
 .bind(&child).bind(&root).bind(&root).bind(cut).bind(now()).execute(&mut *tx).await?;
        }
        let mut meta = src.meta.clone().filter(Value::is_object).unwrap_or_else(|| json!({}));
        let mut variables = vars::current_vars(Some(&meta));
        let mut max_seq = 0;
        let mut times = serde_json::Map::new();
        let mut anchor = None;
        let mut hole = false;
        let rows=sqlx::query("SELECT m.id,m.seq,m.meta,(SELECT json_extract(payload,'$.previous') FROM timeline_events e WHERE e.room=m.conversation_id AND e.kind='edit' AND e.source_id=m.id AND e.seq>? ORDER BY e.seq LIMIT 1) previous FROM messages m WHERE m.conversation_id=? ORDER BY seq DESC")
 .bind(cut).bind(old).fetch_all(&mut *tx).await?;
        // Undo excluded changes newest first, but insert included rows in source order
        // so equal display timestamps keep their original relative order.
        for row in &rows {
            let seq: i64 = row.get("seq");
            if ids.contains_key(row.get::<&str, _>("id")) {
                max_seq = max_seq.max(seq);
                continue;
            }
            let data: Option<Value> = row.get::<Option<String>, _>("meta").and_then(|x| serde_json::from_str(&x).ok());
            vars::revert(&mut variables, &vars::changes_of(data.as_ref()));
            hole |= max_seq > seq;
        }
        for row in rows.into_iter().rev() {
            let mid: String = row.get("id");
            let mut data: Option<Value> = row.get::<Option<String>, _>("meta").and_then(|x| serde_json::from_str(&x).ok());
            let Some(new_mid) = ids.get(&mid).cloned() else {
                continue;
            };
            anchor = Some(mid.clone());
            if let Some(v) = data.as_mut() {
                if let Some(call) = v.get("voiceCallId").or_else(|| v.pointer("/info/voiceCallId")).and_then(Value::as_str) {
                    let new_call = ids.entry(call.to_string()).or_insert_with(id);
                    if let Some(info) = meta.get("phoneCalls").and_then(|x| x.get(call)).filter(|x| {
                        at.is_none()
                            || x.get("endedAt").and_then(Value::as_i64).unwrap_or(0) <= events.last().map_or(0, |e| e.get("visible_at"))
                            || old == room && at == Some(mid.as_str())
                    }) {
                        times.insert(new_call.clone(), info.clone());
                    }
                }
                if let Some(m) = v.as_object_mut() {
                    for key in ["taskId", "pendingReply"] {
                        m.remove(key);
                    }
                }
                remap(v, &ids);
                if let Some(info) = v.get_mut("info").and_then(Value::as_object_mut) {
                    for key in ["taskId", "routeRevision", "proactive", "memoryGraphRecall", "memoryRecall", "memorySummary"] {
                        info.remove(key);
                    }
                }
            }
            let prior: Option<String> = row.get("previous");
            hole |= prior.is_some();
            sqlx::query("INSERT INTO messages(id,conversation_id,seq,role,name,content,character_id,meta,created_at,updated_at) SELECT ?,?,seq,role,name,COALESCE(?,content),character_id,?,created_at,updated_at FROM messages WHERE id=?")
 .bind(new_mid).bind(&dest).bind(prior).bind(data.map(|v|v.to_string())).bind(&mid).execute(&mut *tx).await?;
        }
        if let Some(m) = meta.as_object_mut() {
            for key in ["pendingReply", "phoneCalls", "branch", "taskId", ai_notes::MOVED_KEY] {
                m.remove(key);
            }
        }
        if let Some(p) = meta.get_mut("phone").and_then(Value::as_object_mut) {
            p.remove("lastProactiveAt");
        }
        if !global && src.meta.as_ref().and_then(|m| m.pointer("/phone/proactive")).and_then(Value::as_bool) == Some(true) {
            if let Some(key) = actor(&src) {
                let key = meta.get("callerOrigin").and_then(Value::as_str).unwrap_or(&key);
                sqlx::query("INSERT OR IGNORE INTO proactive_routes(id,room) VALUES(?,?)")
                    .bind(key)
                    .bind(old)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        if actor(&src).is_some_and(|x| x.starts_with("cast:")) && meta.get("callerOrigin").is_none() {
            meta["callerOrigin"] = json!(actor(&src));
        }
        remap(&mut meta, &ids);
        if !times.is_empty() {
            meta["phoneCalls"] = Value::Object(times);
        }
        meta["variables"] = Value::Object(variables);
        meta[ai_notes::MANUAL_KEY] = json!(ai_notes::manual_for_branch(src.meta.as_ref(), max_seq));
        meta["branch"] = json!({"parentId":old,"messageId":anchor,"seq":max_seq,"forkEventSeq":cut});
        sqlx::query("UPDATE conversations SET meta=? WHERE id=?")
            .bind(meta.to_string())
            .bind(&dest)
            .execute(&mut *tx)
            .await?;
        if max_seq > 0 {
            if !hole {
                sqlx::query("INSERT INTO conversation_summaries(conversation_id,text,covered_until_id,covered_count,rev,edited_by_user,tokens,updated_at)
 SELECT ?,s.text,b.id,s.covered_count,1,s.edited_by_user,s.tokens,? FROM conversation_summaries s JOIN messages a ON a.id=s.covered_until_id JOIN messages b ON b.seq=a.seq AND b.conversation_id=? WHERE s.conversation_id=?")
 .bind(&dest).bind(now()).bind(&dest).bind(old).execute(&mut *tx).await?;
                memory_graph::summarize::copy_in(&mut tx, old, &dest, max_seq).await?;
            }
            memory_graph::branch::clone_in(&mut tx, old, &dest, max_seq, false, vec![], &mut ids).await?;
        }
    }
    let id_json = json!(ids).to_string();
    for e in events {
        let kind: &str = e.get("kind");
        let old: &str = e.get("room");
        let source: &str = e.get("source_id");
        let Some(target) = ids.get(old) else { continue };
        let Some(new_source) = ids.get(source) else { continue };
        if kind == "post" {
            sqlx::query("INSERT INTO sns_posts(id,app,owner_kind,owner_id,author_kind,author_id,author_name,handle,caption,image_prompt,image_path,location,likes,liked,meta,created_at,host_conversation_id)
 SELECT ?,app,owner_kind,owner_id,author_kind,COALESCE(json_extract(?, '$.'||author_id),author_id),author_name,handle,caption,image_prompt,image_path,location,likes,liked,meta,created_at,? FROM sns_posts WHERE id=?")
 .bind(new_source).bind(json!(cast_map).to_string()).bind(&child).bind(source).execute(&mut *tx).await?;
        }
        if kind == "comment" {
            sqlx::query("INSERT INTO sns_comments(id,post_id,author_kind,author_id,author_name,text,created_at)
 SELECT ?,json_extract(?, '$.'||post_id),author_kind,COALESCE(json_extract(?, '$.'||author_id),author_id),author_name,text,created_at FROM sns_comments WHERE id=?")
 .bind(new_source).bind(&id_json).bind(json!(cast_map).to_string()).bind(source).execute(&mut *tx).await?;
        }
        let eid = match kind {
            "room" | "message" | "post" | "comment" => format!("{kind}:{new_source}"),
            _ => id(),
        };
        sqlx::query(
            "INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at,payload,origin_event_id)
 SELECT ?,?,seq,?,kind,?,visible_at,payload,id FROM timeline_events WHERE id=?",
        )
        .bind(eid)
        .bind(&child)
        .bind(target)
        .bind(new_source)
        .bind(e.get::<&str, _>("id"))
        .execute(&mut *tx)
        .await?;
    }
    if !global {
        sqlx::query(
            "INSERT INTO timeline_policies(id,version,private_rooms)
            SELECT ?1,version,(SELECT json_group_array(room) FROM timeline_private_rooms WHERE timeline_id=?1)
            FROM timeline_policies WHERE id=?2 AND NOT EXISTS(SELECT 1 FROM timeline_policy_pending WHERE id=?2)",
        )
        .bind(&child)
        .bind(&root)
        .execute(&mut *tx)
        .await?;
        crate::service::memory::knowledge::copy(&mut tx, &root, &child, cut, &ids).await?;
    }
    sqlx::query("DELETE FROM timeline_guards WHERE id='fork'").execute(&mut *tx).await?;
    remember(&mut tx, op, &req, &focus).await?;
    let result = conversation::get_conversation(&mut *tx, &focus).await?;
    tx.commit().await?;
    Ok(result)
}

/// The host character id is not the identity of a cast contact.
pub fn actor(room: &Conversation) -> Option<String> {
    let meta = room.meta.as_ref();
    if let Some(p) = crate::service::chat::phone::phone_meta(meta) {
        return match p.contact_kind.as_str() {
            "cast" => Some(format!("cast:{}", p.contact_id)),
            "character" => Some(p.contact_id),
            _ => None,
        };
    }
    (!room.character_id.is_empty()).then(|| room.character_id.clone())
}

pub async fn policy_pending(db: &SqlitePool, room: &str) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM timeline_channels c JOIN timeline_policy_pending p ON p.id=c.timeline_id WHERE c.room=?)")
            .bind(room)
            .fetch_one(db)
            .await?,
    )
}

pub async fn scene(db: &SqlitePool, room: &str, others: &[Conversation]) -> Result<Option<String>> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT room,source_id,COALESCE(payload,'') FROM timeline_events WHERE kind='transition' AND (room=? OR source_id=?) ORDER BY seq DESC LIMIT 1",
    )
    .bind(room)
    .bind(room)
    .fetch_optional(db)
    .await?;
    let Some((from, to, summary)) = row else { return Ok(None) };
    let Some(other) = others.iter().find(|c| c.id == from || c.id == to) else {
        return Ok(None);
    };
    let phone = (other.mode == "phone") == (other.id == to);
    let kind = if phone {
        "헤어진 뒤 문자로 이어지는 중"
    } else {
        "직접 만나 대화를 이어가는 중"
    };
    Ok(Some(format!("[장면 전환] {kind} {summary}")))
}

pub async fn choose_route(db: &SqlitePool, room: &str, active: bool) -> Result<()> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let conv = conversation::get_conversation(&mut *tx, room).await?;
    let key = actor(&conv)
        .filter(|_| conv.mode == "phone")
        .ok_or_else(|| invalid("일대일 폰 방을 선택하세요"))?;
    let key = conv.meta.as_ref().and_then(|m| m.get("callerOrigin")).and_then(Value::as_str).unwrap_or(&key);
    sqlx::query("INSERT INTO proactive_routes(id,room) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET room=excluded.room, revision=revision+1,expected_head=NULL")
        .bind(key)
        .bind(active.then_some(room))
        .execute(&mut *tx)
        .await?;
    if active && conv.host_conversation_id.is_some() {
        sqlx::query("UPDATE conversations SET meta=json_set(COALESCE(meta,'{}'),'$.phone.proactive',json('true')) WHERE id=?")
            .bind(room)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn route_status(db: &SqlitePool, room: &str) -> Result<Value> {
    let conv = conversation::get_conversation(db, room).await?;
    let key = actor(&conv);
    let key = conv
        .meta
        .as_ref()
        .and_then(|m| m.get("callerOrigin"))
        .and_then(Value::as_str)
        .or(key.as_deref());
    let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM proactive_routes WHERE id=? AND room=?)")
        .bind(key)
        .bind(room)
        .fetch_one(db)
        .await?;
    Ok(json!({"active":active,"policyPending":policy_pending(db,room).await?}))
}

pub async fn validate_route(db: &SqlitePool, room: &str, invite: bool) -> Result<()> {
    let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM proactive_routes r LEFT JOIN timeline_channels c ON c.room=r.room WHERE r.room=? AND r.expected_head+CASE WHEN c.head IS NULL THEN 0 ELSE ? END=COALESCE(c.head,0))")
 .bind(room).bind(i64::from(invite)).fetch_one(db).await?;
    if ok {
        Ok(())
    } else {
        Err(invalid("먼저 연락할 방이나 대화 내용이 변경되었습니다"))
    }
}
