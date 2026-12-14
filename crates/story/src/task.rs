use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::{Result, Store, Usage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Completed,
    Failed,
    Cancelled,
    Denied,
    Unknown,
}

/// 사용자가 누른 호출과 앱이 스스로 한 호출(자동 일기 등)을 나눈다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunBy {
    User,
    Auto,
}

impl RunBy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub kind: String,
    pub story: String,
    pub state: TaskState,
    pub created_at: i64,
    pub updated_at: i64,
    pub error: Option<String>,
    pub draft: String,
    pub held_reason: Option<String>,
    pub snapshot: Option<String>,
}

fn read_task_row(row: &rusqlite::Row<'_>, id: String) -> rusqlite::Result<Task> {
    let state = match row.get_ref(2)?.as_str()? {
        "running" => TaskState::Running,
        "completed" => TaskState::Completed,
        "failed" => TaskState::Failed,
        "cancelled" => TaskState::Cancelled,
        "denied" => TaskState::Denied,
        "unknown" => TaskState::Unknown,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(Task {
        id,
        kind: row.get(0)?,
        story: row.get(1)?,
        state,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
        error: row.get(5)?,
        draft: row.get(6)?,
        held_reason: row.get(7)?,
        snapshot: row.get(8)?,
    })
}

fn read_task(db: &Connection, id: &str) -> rusqlite::Result<Task> {
    db.query_row(
        "SELECT kind, story, state, created_at, updated_at, error, draft, held_reason, snapshot FROM task WHERE id = ?",
        [id],
        |row| read_task_row(row, id.into()),
    )
}

impl Store {
    pub fn task(&self, id: &str) -> Result<Option<Task>> {
        Ok(read_task(&self.0, id).optional()?)
    }

    pub fn begin_task(&mut self, story: &str, estimate: &Usage, run_by: RunBy) -> Result<Task> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO task(id, kind, story, state, run_by) VALUES (?, ?, ?, 'running', ?)",
            params![estimate.request_id, estimate.purpose, story, run_by.as_str()],
        )?;
        estimate.insert(&tx)?;
        let task = read_task(&tx, &estimate.request_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn deny_task(&mut self, id: &str, kind: &str, story: &str, reason: &str, run_by: RunBy) -> Result<Task> {
        self.0.execute(
            "INSERT INTO task(id, kind, story, state, error, run_by) VALUES (?, ?, ?, 'denied', ?, ?)",
            [id, kind, story, reason, run_by.as_str()],
        )?;
        Ok(read_task(&self.0, id)?)
    }

    pub fn save_draft(&mut self, id: &str, draft: &str) -> Result<()> {
        self.0.execute(
            "UPDATE task SET draft = ?, updated_at = unixepoch() WHERE id = ? AND state = 'running'",
            [draft, id],
        )?;
        Ok(())
    }

    pub fn set_task_snapshot(&mut self, id: &str, snapshot_json: &str) -> Result<()> {
        self.0
            .execute("UPDATE task SET snapshot = ?, updated_at = unixepoch() WHERE id = ?", [snapshot_json, id])?;
        Ok(())
    }

    pub fn hold_task(&mut self, id: &str, reason: &str) -> Result<()> {
        self.0
            .execute("UPDATE task SET held_reason = ?, updated_at = unixepoch() WHERE id = ?", [reason, id])?;
        Ok(())
    }

    pub fn clear_held_task(&mut self, id: &str) -> Result<()> {
        self.0
            .execute("UPDATE task SET held_reason = NULL, updated_at = unixepoch() WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn list_held_tasks(&self, story: &str) -> Result<Vec<Task>> {
        let mut stmt = self.0.prepare(
            "SELECT kind, story, state, created_at, updated_at, error, draft, held_reason, snapshot, id
             FROM task
             WHERE story = ?1 AND state = 'completed' AND held_reason IS NOT NULL
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt
            .query_map([story], |row| {
                let id: String = row.get(9)?;
                read_task_row(row, id)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn finish_task(&mut self, usage: &Usage, state: TaskState, draft: &str, error: Option<&str>) -> Result<Task> {
        let state = match state {
            TaskState::Completed => "completed",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "cancelled",
            _ => return Err(rusqlite::Error::InvalidQuery.into()),
        };
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE task SET state = ?, draft = ?, error = ?, updated_at = unixepoch() WHERE id = ? AND state = 'running'",
            params![state, draft, error, usage.request_id],
        )?;
        if changed == 1 {
            tx.execute(
                "UPDATE usage SET input_tokens = ?, output_tokens = ?, cache_read_tokens = ?, cache_write_tokens = ?,
                                  cost_usd = ?, estimated = ? WHERE request_id = ?",
                params![
                    usage.tokens.input,
                    usage.tokens.output,
                    usage.tokens.cache_read,
                    usage.tokens.cache_write,
                    usage.cost_usd,
                    usage.estimated,
                    usage.request_id
                ],
            )?;
        }
        let task = read_task(&tx, &usage.request_id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn cancel_unsent(&mut self, id: &str) -> Result<Task> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE task SET state = 'cancelled', updated_at = unixepoch() WHERE id = ? AND state = 'running'",
            [id],
        )? == 1
        {
            tx.execute("DELETE FROM usage WHERE request_id = ?", [id])?;
        }
        let task = read_task(&tx, id)?;
        tx.commit()?;
        Ok(task)
    }

    pub fn recover_tasks(&mut self) -> Result<usize> {
        Ok(self
            .0
            .execute("UPDATE task SET state = 'unknown', updated_at = unixepoch() WHERE state = 'running'", [])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::store;

    #[test]
    fn task_and_charge_are_atomic_and_recovery_is_final() -> Result<()> {
        let mut db = store()?;
        let mut usage = Usage::new("a", "p", "m", "scene");
        usage.cost_usd = Some(0.5);
        db.record_usage(&usage)?;
        assert!(db.begin_task("root", &usage, RunBy::User).is_err());
        assert!(db.task("a")?.is_none());
        usage.request_id = "b".into();
        db.begin_task("root", &usage, RunBy::User)?;
        db.save_draft("b", "partial")?;
        assert_eq!(db.recover_tasks()?, 1);
        assert_eq!(db.recover_tasks()?, 0);
        usage.cost_usd = Some(1.0);
        let task = db.finish_task(&usage, TaskState::Completed, "late", None)?;
        assert_eq!(task.state, TaskState::Unknown);
        assert_eq!(task.draft, "partial");
        assert_eq!(db.usage("b")?.unwrap().cost_usd, Some(0.5));
        Ok(())
    }
}
