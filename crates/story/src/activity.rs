use crate::{Result, Store};
use rusqlite::params;
use serde::Serialize;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskHistoryItem {
    pub id: String,
    pub task_type: String,
    pub story: String,
    pub status: String,
    pub error_message: Option<String>,
    #[specta(type = Option<f64>)]
    pub started_at: Option<i64>,
    #[specta(type = Option<f64>)]
    pub finished_at: Option<i64>,
    pub calls: u32,
    pub model: Option<String>,
    #[specta(type = f64)]
    pub input_tokens: i64,
    #[specta(type = f64)]
    pub output_tokens: i64,
    pub cost_usd: Option<f64>,
    pub estimated: bool,
    #[specta(type = f64)]
    pub created_at: i64,
    pub run_by: String,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AiCallLog {
    #[specta(type = f64)]
    pub id: i64,
    pub task_id: String,
    pub profile_id: String,
    pub request_json: String,
    pub response_text: String,
    pub finish_reason: Option<String>,
    pub error: Option<String>,
    #[specta(type = f64)]
    pub duration_ms: i64,
    pub model: Option<String>,
    #[specta(type = f64)]
    pub input_tokens: i64,
    #[specta(type = f64)]
    pub output_tokens: i64,
    pub cost_usd: Option<f64>,
    pub estimated: bool,
    #[specta(type = f64)]
    pub created_at: i64,
}

impl Store {
    pub fn list_active_tasks(&self) -> Result<Vec<TaskHistoryItem>> {
        self.activity(true, -1)
    }

    pub fn list_task_history(&self, limit: u32) -> Result<Vec<TaskHistoryItem>> {
        self.activity(false, i64::from(limit.min(1000)))
    }

    fn activity(&self, running: bool, limit: i64) -> Result<Vec<TaskHistoryItem>> {
        let mut stmt = self.0.prepare(
            "SELECT t.id,t.kind,t.story,t.state,t.error,t.created_at*1000,t.updated_at*1000,
            u.model,u.input_tokens,u.output_tokens,u.cost_usd,u.estimated,u.request_id IS NOT NULL,t.run_by
            FROM task t LEFT JOIN usage u ON u.request_id=t.id WHERE (t.state='running')=?
            ORDER BY t.created_at DESC,t.rowid DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![running, limit], |row| {
            let created_at = row.get(5)?;
            let calls = row.get(12)?;
            Ok(TaskHistoryItem {
                id: row.get(0)?,
                task_type: row.get(1)?,
                story: row.get(2)?,
                status: row.get(3)?,
                error_message: row.get(4)?,
                created_at,
                started_at: (calls != 0).then_some(created_at),
                finished_at: if running { None } else { Some(row.get(6)?) },
                calls,
                model: row.get(7)?,
                input_tokens: row.get::<_, Option<i64>>(8)?.unwrap_or_default(),
                output_tokens: row.get::<_, Option<i64>>(9)?.unwrap_or_default(),
                cost_usd: row.get(10)?,
                estimated: row.get::<_, Option<bool>>(11)?.unwrap_or_default(),
                run_by: row.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn record_ai_call(&mut self, task: &crate::Task, profile_id: &str, request_json: &str, finish_reason: Option<&str>, duration_ms: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO ai_call_logs(task_id,profile_id,request_json,response_chars,response_text,finish_reason,duration_ms) VALUES(?,?,?,?,?,?,?)",
            params![
                task.id,
                profile_id,
                request_json,
                task.draft.chars().count() as i64,
                task.draft,
                finish_reason,
                duration_ms
            ],
        )?;
        tx.execute(
            "DELETE FROM ai_call_logs WHERE id <= (SELECT id FROM ai_call_logs ORDER BY id DESC LIMIT 1 OFFSET 200)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_ai_call_log_tasks(&self) -> Result<Vec<String>> {
        let mut stmt = self.0.prepare("SELECT task_id FROM ai_call_logs ORDER BY id DESC")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_ai_call_logs(&self, id: &str) -> Result<Vec<AiCallLog>> {
        let mut stmt = self.0.prepare(
            "SELECT l.id,l.task_id,l.profile_id,l.request_json,l.response_text,l.finish_reason,t.error,l.duration_ms,
            u.model,u.input_tokens,u.output_tokens,u.cost_usd,u.estimated,t.created_at*1000
            FROM ai_call_logs l JOIN task t ON t.id=l.task_id JOIN usage u ON u.request_id=t.id WHERE l.task_id=?",
        )?;
        let rows = stmt.query_map([id], |row| {
            Ok(AiCallLog {
                id: row.get(0)?,
                task_id: row.get(1)?,
                profile_id: row.get(2)?,
                request_json: row.get(3)?,
                response_text: row.get(4)?,
                finish_reason: row.get(5)?,
                error: row.get(6)?,
                duration_ms: row.get(7)?,
                model: row.get(8)?,
                input_tokens: row.get(9)?,
                output_tokens: row.get(10)?,
                cost_usd: row.get(11)?,
                estimated: row.get(12)?,
                created_at: row.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_ai_call_logs(&mut self) -> Result<u32> {
        Ok(self.0.execute("DELETE FROM ai_call_logs", [])? as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fixture::store, RunBy, TaskState, Usage};

    #[test]
    fn recent_and_running_tasks_are_independent_of_call_cache() -> Result<()> {
        let mut db = store()?;
        let usage = Usage::new("request", "local", "model", "scene");
        db.begin_task("root", &usage, RunBy::User)?;
        assert_eq!(db.list_active_tasks()?[0].id, "request");
        assert_eq!(db.list_active_tasks()?[0].run_by, "user");
        assert!(db.list_task_history(10)?.is_empty());
        db.finish_task(&usage, TaskState::Completed, "private draft", None)?;
        db.deny_task("denied", "memory.diary", "root", "budget", RunBy::Auto)?;
        assert!(db.list_active_tasks()?.is_empty());
        assert_eq!(db.list_task_history(1)?[0].status, "denied");
        assert_eq!(db.list_task_history(1)?[0].run_by, "auto");
        let rows = db.list_task_history(10)?;
        assert_eq!(rows[1].model.as_deref(), Some("model"));
        assert_eq!(rows[1].calls, 1);
        assert_eq!(rows[0].calls, 0);
        assert!(!serde_json::to_string(&rows).unwrap().contains("private draft"));
        assert!(db.list_ai_call_log_tasks()?.is_empty());
        Ok(())
    }

    #[test]
    fn call_cache_is_bounded_and_removable_without_losing_charges() -> Result<()> {
        let mut db = store()?;
        for i in 0..201 {
            let usage = Usage::new(&format!("r{i}"), "local", "model", "scene");
            db.begin_task("root", &usage, RunBy::User)?;
            let task = db.finish_task(&usage, TaskState::Completed, "hello", None)?;
            db.record_ai_call(&task, "profile", "{}", Some("stop"), 123)?;
        }
        assert_eq!(db.list_ai_call_log_tasks()?.len(), 200);
        assert!(db.get_ai_call_logs("r0")?.is_empty());
        assert_eq!(db.get_ai_call_logs("r200")?[0].duration_ms, 123);
        assert_eq!(db.clear_ai_call_logs()?, 200);
        assert!(db.get_ai_call_logs("r200")?.is_empty());
        assert!(db.usage("r200")?.is_some());
        assert_eq!(db.list_task_history(1)?[0].id, "r200");
        Ok(())
    }
}
