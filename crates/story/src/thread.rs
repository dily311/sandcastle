use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    read::{LINE, WINS},
    Error, NewEvent, Result, Store,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadState {
    pub id: String,
    pub story_id: String,
    pub channel: String,
    pub skin: String,
    pub title: Option<String>,
    pub members: Vec<String>,
    pub deleted: bool,
    pub created_at: i64,
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Some(patch_obj) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(serde_json::Map::new());
    }
    let target_obj = target.as_object_mut().unwrap();
    for (k, v) in patch_obj {
        if v.is_null() {
            target_obj.remove(k);
        } else if v.is_object() {
            let entry = target_obj.entry(k.clone()).or_insert_with(|| Value::Object(serde_json::Map::new()));
            merge_patch(entry, v);
        } else {
            target_obj.insert(k.clone(), v.clone());
        }
    }
}

impl Store {
    pub fn create_thread(&mut self, story: &str, channel: &str, skin: &str, title: Option<&str>, members: &[&str], at: &str) -> Result<String> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let thread_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO threads(id, story_id, channel, skin) VALUES (?1, ?2, ?3, ?4)",
            params![thread_id, story, channel, skin],
        )?;
        let mut uniq_members: Vec<&str> = Vec::with_capacity(members.len());
        for &m in members {
            if !uniq_members.contains(&m) {
                uniq_members.push(m);
            }
        }
        let mut ev = NewEvent::new(at, channel, "thread", title.unwrap_or(""), &uniq_members);
        ev.meta = json!({"threadId": thread_id, "op": "create"});
        let seq = Self::insert_event(&tx, story, ev, false)?;
        let payload = json!({
            "title": title,
            "members": uniq_members,
            "skin": skin,
        });
        tx.execute(
            "INSERT INTO thread_events(story_id, seq, thread_id, op, payload) VALUES (?1, ?2, ?3, 'create', ?4)",
            params![story, seq, thread_id, payload.to_string()],
        )?;
        tx.commit()?;
        Ok(thread_id)
    }

    pub fn invite_to_thread(&mut self, story: &str, thread_id: &str, person: &str, at: &str) -> Result<i64> {
        self.append_thread_op(story, thread_id, "invite", Some(person), json!({"person": person}), "", at)
    }

    pub fn leave_thread(&mut self, story: &str, thread_id: &str, person: &str, at: &str) -> Result<i64> {
        self.append_thread_op(story, thread_id, "leave", Some(person), json!({"person": person}), "", at)
    }

    pub fn rename_thread(&mut self, story: &str, thread_id: &str, title: &str, at: &str) -> Result<i64> {
        self.append_thread_op(story, thread_id, "rename", None, json!({"title": title}), title, at)
    }

    pub fn delete_thread(&mut self, story: &str, thread_id: &str, at: &str) -> Result<i64> {
        self.append_thread_op(story, thread_id, "delete", None, json!({}), "", at)
    }

    #[allow(clippy::too_many_arguments)]
    fn append_thread_op(&mut self, story: &str, thread_id: &str, op: &str, extra_person: Option<&str>, payload: Value, body: &str, at: &str) -> Result<i64> {
        let state = self.threads(story)?.into_iter().find(|t| t.id == thread_id).ok_or(Error::MissingEvent)?;
        let mut audience: Vec<String> = state.members.clone();
        if let Some(p) = extra_person {
            if !audience.iter().any(|m| m == p) {
                audience.push(p.to_owned());
            }
        }
        let audience_refs: Vec<&str> = audience.iter().map(String::as_str).collect();
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut ev = NewEvent::new(at, &state.channel, "thread", body, &audience_refs);
        ev.meta = json!({"threadId": thread_id, "op": op});
        let seq = Self::insert_event(&tx, story, ev, false)?;
        tx.execute(
            "INSERT INTO thread_events(story_id, seq, thread_id, op, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![story, seq, thread_id, op, payload.to_string()],
        )?;
        tx.commit()?;
        Ok(seq)
    }

    pub fn threads(&self, story: &str) -> Result<Vec<ThreadState>> {
        let sql = format!(
            "{LINE}
             SELECT t.id, t.story_id, t.channel, t.skin, t.created_at, te.op, te.payload, e.seq
             FROM line l
             JOIN event e ON e.story = l.id AND e.seq <= l.upto
             JOIN thread_events te ON te.story_id = e.story AND te.seq = e.seq
             JOIN threads t ON t.id = te.thread_id
             WHERE {WINS} AND e.deleted = 0 AND e.kind = 'thread'
             ORDER BY e.seq ASC"
        );
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map([story], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;

        let mut map: BTreeMap<String, ThreadState> = BTreeMap::new();
        for row in rows {
            let (id, story_id, channel, skin, created_at, op, payload_str) = row?;
            let payload: Value = serde_json::from_str(&payload_str).unwrap_or_else(|_| json!({}));
            match op.as_str() {
                "create" => {
                    let title = payload.get("title").and_then(Value::as_str).map(str::to_owned);
                    let members = payload
                        .get("members")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default();
                    let skin_val = payload.get("skin").and_then(Value::as_str).unwrap_or(&skin).to_owned();
                    map.insert(
                        id.clone(),
                        ThreadState {
                            id,
                            story_id,
                            channel,
                            skin: skin_val,
                            title,
                            members,
                            deleted: false,
                            created_at,
                        },
                    );
                }
                "invite" => {
                    if let (Some(st), Some(person)) = (map.get_mut(&id), payload.get("person").and_then(Value::as_str)) {
                        if !st.members.iter().any(|m| m == person) {
                            st.members.push(person.to_owned());
                        }
                    }
                }
                "leave" => {
                    if let (Some(st), Some(person)) = (map.get_mut(&id), payload.get("person").and_then(Value::as_str)) {
                        st.members.retain(|m| m != person);
                    }
                }
                "rename" => {
                    if let (Some(st), Some(title)) = (map.get_mut(&id), payload.get("title").and_then(Value::as_str)) {
                        st.title = Some(title.to_owned());
                    }
                }
                "delete" => {
                    if let Some(st) = map.get_mut(&id) {
                        st.deleted = true;
                    }
                }
                _ => {}
            }
        }
        Ok(map.into_values().filter(|t| !t.deleted).collect())
    }

    pub fn thread_prefs(&self, story: &str, thread_id: &str) -> Result<Value> {
        let sql = format!(
            "{LINE}
             SELECT p.prefs
             FROM line l
             JOIN thread_prefs p ON p.story_id = l.id AND p.thread_id = ?2
             ORDER BY l.depth DESC"
        );
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt
            .query_map(params![story, thread_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut merged = json!({});
        for raw in rows {
            if let Ok(patch) = serde_json::from_str::<Value>(&raw) {
                merge_patch(&mut merged, &patch);
            }
        }
        Ok(merged)
    }

    pub fn set_thread_prefs(&mut self, story: &str, thread_id: &str, patch: Value) -> Result<()> {
        if !patch.is_object() {
            return Err(Error::InvalidSetting("thread_prefs"));
        }
        let exists: Option<i64> = self.0.query_row("SELECT 1 FROM threads WHERE id = ?1", [thread_id], |r| r.get(0)).optional()?;
        if exists.is_none() {
            return Err(Error::MissingEvent);
        }
        let raw = patch.to_string();
        self.0.execute(
            "INSERT INTO thread_prefs(story_id, thread_id, prefs) VALUES (?1, ?2, ?3)
             ON CONFLICT(story_id, thread_id) DO UPDATE SET prefs = json_patch(thread_prefs.prefs, excluded.prefs)",
            params![story, thread_id, raw],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        fixture::{store, NOW},
        Result,
    };

    #[test]
    fn s10_thread_members_rename_delete_and_prefs_are_branch_isolated() -> Result<()> {
        let mut db = store()?;
        db.add_person("yuna", "character", "Yuna")?;

        let tid = db.create_thread("root", "group:g", "phone", Some("Study Group"), &["a", "b"], NOW)?;
        let create_seq: i64 = db.0.query_row("SELECT max(seq) FROM event WHERE story = 'root'", [], |r| r.get(0))?;

        db.invite_to_thread("root", &tid, "yuna", NOW)?;
        let root_threads = db.threads("root")?;
        assert_eq!(root_threads.len(), 1);
        assert_eq!(root_threads[0].members, vec!["a", "b", "yuna"]);

        // Fork before invite: B does NOT have yuna.
        let b = db.fork("root", create_seq, NOW)?;
        let b_threads = db.threads(&b)?;
        assert_eq!(b_threads.len(), 1);
        assert_eq!(b_threads[0].members, vec!["a", "b"]);
        assert_eq!(b_threads[0].title.as_deref(), Some("Study Group"));

        // Rename in B does not affect A.
        db.rename_thread(&b, &tid, "Branch Group", NOW)?;
        assert_eq!(db.threads(&b)?[0].title.as_deref(), Some("Branch Group"));
        assert_eq!(db.threads("root")?[0].title.as_deref(), Some("Study Group"));

        // Prefs inherit from ancestor and override per-key on child without mutating ancestor.
        db.set_thread_prefs("root", &tid, json!({"bg": 1}))?;
        assert_eq!(db.thread_prefs(&b, &tid)?, json!({"bg": 1}));
        db.set_thread_prefs(&b, &tid, json!({"font": 2}))?;
        assert_eq!(db.thread_prefs(&b, &tid)?, json!({"bg": 1, "font": 2}));
        assert_eq!(db.thread_prefs("root", &tid)?, json!({"bg": 1}));

        // Delete in B hides thread in B while A keeps it.
        db.delete_thread(&b, &tid, NOW)?;
        assert!(db.threads(&b)?.is_empty());
        assert_eq!(db.threads("root")?.len(), 1);
        Ok(())
    }
}
