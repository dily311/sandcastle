//! Remap a divergent, complete incoming story before the existing row merger runs.
//! Only identifiers are retained between scans, not the message bodies.
use super::*;

#[derive(Default)]
pub(super) struct Forks {
    pub cuts: HashMap<String, (i64, String)>,
    pub ids: HashMap<String, String>,
    fresh: HashSet<String>,
}

fn derive(seed: &str, old: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(serde_json::json!([seed, old]).to_string());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash[..16]);
    uuid::Uuid::from_bytes(bytes).to_string()
}

impl Forks {
    pub fn conflict(&mut self, root: &str, seq: i64, eid: &str) {
        let slot = self.cuts.entry(root.into()).or_insert((seq, eid.into()));
        if slot.0 > seq {
            *slot = (seq, eid.into())
        }
    }
    pub async fn prepare(&mut self, conn: &mut SqliteConnection, ctx: &mut Ctx<'_>, src: &mut Src<'_>, data: &BundleData) -> Result<()> {
        if self.cuts.is_empty() {
            return Ok(());
        }
        if data.manifest.since.is_some() {
            return Err(AppError::validation("사건 순서가 달라 전체 동기화 파일이 있어야 분기할 수 있습니다", None));
        }
        if data
            .tombstones
            .iter()
            .any(|t| matches!(t.tbl.as_str(), "messages" | "conversations" | "timeline_events" | "conversation_timelines"))
        {
            return Err(AppError::validation(
                "삭제와 분기가 겹쳐 동기화를 보류했습니다. 두 기기의 원본을 유지합니다.",
                None,
            ));
        }
        for (root, (first, seed)) in &self.cuts {
            let child = derive(seed, root);
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM conversation_timelines WHERE id=?)")
                .bind(&child)
                .fetch_one(&mut *conn)
                .await?;
            if !exists {
                record_conflict(
                    conn,
                    ctx,
                    "branch",
                    "conversations",
                    &key_text(&[Value::from(root.clone())]),
                    None,
                    Some(serde_json::json!({"branchId":child,"fromSeq":first})),
                )
                .await?;
                ctx.report.branches += 1;
                self.fresh.insert(child.clone());
            }
            self.ids.insert(root.clone(), child);
        }
        let mut received = HashSet::new();
        for table in ["conversations", "timeline_events", "cast_members"] {
            if !data.table_names.iter().any(|t| t == table) {
                continue;
            }
            let mut chunks = src.chunks(table)?;
            while let Some(rows) = chunks.next()? {
                for row in rows.iter() {
                    let Some(id) = row.get("id").and_then(Value::as_str) else { continue };
                    if table == "conversations" && self.cuts.contains_key(id) {
                        received.insert(id.to_owned());
                    }
                    let owner = match table {
                        "conversations" => "host_conversation_id",
                        "timeline_events" => "timeline_id",
                        _ => "conversation_id",
                    };
                    let Some((_, seed)) = row.get(owner).and_then(Value::as_str).and_then(|id| self.cuts.get(id)) else {
                        continue;
                    };
                    let new = if table == "timeline_events" {
                        let source = row["source_id"].as_str().unwrap_or_default();
                        let kind = row["kind"].as_str().unwrap_or_default();
                        let mapped = self.ids.entry(source.to_owned()).or_insert_with(|| derive(seed, source)).clone();
                        match kind {
                            "room" | "message" | "post" | "comment" => format!("{kind}:{mapped}"),
                            _ => derive(seed, id),
                        }
                    } else {
                        derive(seed, id)
                    };
                    self.ids.insert(id.to_owned(), new);
                }
            }
        }
        if received.len() != self.cuts.len() {
            return Err(AppError::validation("분기하려면 대화 전체가 포함된 동기화 파일이 필요합니다", None));
        }
        Ok(())
    }
    pub fn rewrite(&self, table: &str, row: &mut Map<String, Value>, now: i64) {
        if !matches!(
            table,
            "conversations"
                | "conversation_timelines"
                | "timeline_events"
                | "timeline_policies"
                | "messages"
                | "message_bookmarks"
                | "sns_posts"
                | "sns_comments"
                | "cast_members"
                | "conversation_cast_off"
                | "chat_phone_contacts"
        ) {
            return;
        }
        let original = row.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let mut changed = false;
        for (key, value) in row.iter_mut() {
            if !matches!(
                key.as_str(),
                "id" | "conversation_id"
                    | "host_conversation_id"
                    | "message_id"
                    | "timeline_id"
                    | "room"
                    | "source_id"
                    | "post_id"
                    | "author_id"
                    | "cast_member_id"
            ) {
                continue;
            }
            if let Some(new) = value.as_str().and_then(|id| self.ids.get(id)) {
                *value = Value::String(new.clone());
                changed = true;
            }
        }
        if !changed {
            return;
        }
        if !self.fresh.is_empty() {
            row.insert("updated_at".into(), now.into());
        }
        if table == "conversation_timelines" {
            if let Some((first, _)) = self.cuts.get(&original) {
                row.insert("parent_timeline_id".into(), original.into());
                row.insert("fork_event_seq".into(), (first - 1).into());
            }
        } else if table == "timeline_policies" {
            if let Some(mut rooms) = row
                .get("private_rooms")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            {
                for room in &mut rooms {
                    if let Some(mapped) = self.ids.get(room) {
                        *room = mapped.clone();
                    }
                }
                row.insert("private_rooms".into(), serde_json::json!(rooms).to_string().into());
            }
        } else if table == "conversations" {
            let title = format!("{} · 다른 기기", row.get("title").and_then(Value::as_str).unwrap_or_default());
            row.insert("title".into(), title.into());
            let mut meta = row
                .get("meta")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .filter(Value::is_object)
                .unwrap_or_else(|| serde_json::json!({}));
            crate::service::timeline::remap(&mut meta, &self.ids);
            if let Some(m) = meta.as_object_mut() {
                m.remove("pendingReply");
            }
            meta["branch"] = serde_json::json!({"parentId":original});
            row.insert("meta".into(), meta.to_string().into());
        } else if table == "messages" {
            if let Some(mut meta) = row.get("meta").and_then(Value::as_str).and_then(|s| serde_json::from_str::<Value>(s).ok()) {
                crate::service::timeline::remap(&mut meta, &self.ids);
                if let Some(info) = meta.get_mut("info").and_then(Value::as_object_mut) {
                    info.remove("proactive");
                }
                row.insert("meta".into(), meta.to_string().into());
            }
        } else if table == "timeline_events" {
            row.insert("origin_event_id".into(), original.into());
        }
    }
}
