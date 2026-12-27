use crate::*;
use rusqlite::params;
use script_core::{is_script_channel, ScriptHook, ScriptRunStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const RETAIN_RUNS: u32 = 200;

/// Only diagnostics go into the local log. No variable values, drafts or prompt text.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptRunSummary {
    pub changed_keys: Vec<String>,
    pub effect_count: u32,
    pub error_code: Option<String>,
    pub skip_code: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScriptRun {
    pub id: String,
    pub script_id: String,
    pub logical_script_id: String,
    pub script_version: i64,
    pub hook: ScriptHook,
    pub channel: String,
    pub trigger_key: Option<String>,
    pub cause_seq: Option<i64>,
    pub status: ScriptRunStatus,
    pub duration_ms: i64,
    pub summary: ScriptRunSummary,
    pub created_at: i64,
}

/// A scene is public. Every other channel needs an immutable audience, even the feed.
pub fn insert_script_run(
    tx: &Transaction<'_>,
    owner: &str,
    run: &ScriptRun,
    audience: &[String],
) -> Result<()> {
    story(tx, owner)?;
    if !is_script_channel(&run.channel) {
        return Err(INVALID);
    }
    let scope = if is_private_channel(&run.channel) {
        authorize_visibility_scope(tx, owner, Some(&run.channel), Some(audience))?;
        "audience"
    } else {
        if !audience.is_empty() {
            return Err(INVALID);
        }
        "story_public"
    };
    tx.execute(
        "INSERT INTO user_script_runs(id,story_id,script_id,logical_script_id,script_version,
          hook,channel,visibility_scope,audience_ids_json,trigger_key,cause_seq,status,
          duration_ms,summary_json,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            run.id,
            owner,
            run.script_id,
            run.logical_script_id,
            run.script_version,
            json!(run.hook).as_str().ok_or(INVALID)?,
            run.channel,
            scope,
            json!(audience),
            run.trigger_key,
            run.cause_seq,
            json!(run.status).as_str().ok_or(INVALID)?,
            run.duration_ms,
            json!(run.summary),
            run.created_at
        ],
    )?;
    tx.execute(
        "DELETE FROM user_script_runs WHERE rowid IN (
           SELECT rowid FROM user_script_runs WHERE story_id=?
           ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?)",
        params![owner, RETAIN_RUNS],
    )?;
    Ok(())
}

pub fn list_script_runs(
    tx: &Transaction<'_>,
    owner: &str,
    channel: Option<&str>,
    limit: u32,
) -> Result<Vec<ScriptRun>> {
    if channel.is_some_and(|c| !is_script_channel(c)) {
        return Err(INVALID);
    }
    let sight = authorize_visibility_scope(tx, owner, channel, None)?;
    let mut stmt = tx.prepare_cached(
        "SELECT * FROM user_script_runs WHERE story_id=?1 AND (?2 IS NULL OR channel=?2)
         ORDER BY created_at DESC, rowid DESC",
    )?;
    let mut rows = stmt.query(params![owner, channel])?;
    let mut runs = Vec::new();
    // Scan at most the retained history. A hidden row cannot consume a page slot
    // or expose anything through a summary, a parse error or the latest-run preview.
    while runs.len() < limit as usize {
        let Some(row) = rows.next()? else { break };
        let room: String = row.get("channel")?;
        let scope: String = row.get("visibility_scope")?;
        match scope.as_str() {
            "story_public" if room == "scene" => {}
            "audience" if is_script_channel(&room) && is_private_channel(&room) => {
                let Ok(ids) = serde_json::from_str::<Vec<String>>(
                    &row.get::<_, String>("audience_ids_json")?,
                ) else {
                    continue;
                };
                if !persona_may_see(sight.persona.as_deref(), &room, &ids)
                    || !sight.viewers.iter().all(|id| ids.contains(id))
                {
                    continue;
                }
            }
            _ => continue,
        }
        runs.push(ScriptRun {
            id: row.get("id")?,
            script_id: row.get("script_id")?,
            logical_script_id: row.get("logical_script_id")?,
            script_version: row.get("script_version")?,
            hook: serde_json::from_value(Value::String(row.get("hook")?)).map_err(|_| INVALID)?,
            channel: room,
            trigger_key: row.get("trigger_key")?,
            cause_seq: row.get("cause_seq")?,
            status: serde_json::from_value(Value::String(row.get("status")?))
                .map_err(|_| INVALID)?,
            duration_ms: row.get("duration_ms")?,
            summary: serde_json::from_value(row.get("summary_json")?).map_err(|_| INVALID)?,
            created_at: row.get("created_at")?,
        });
    }
    Ok(runs)
}
