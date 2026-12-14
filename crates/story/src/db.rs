use std::path::Path;

use rusqlite::{params, Connection, TransactionBehavior};

use crate::{clock, ClockDriver, Error, Result};

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_story.sql"),
    include_str!("../migrations/0002_usage.sql"),
    include_str!("../migrations/0003_tasks.sql"),
    include_str!("../migrations/0004_library.sql"),
    include_str!("../migrations/0005_settings.sql"),
    include_str!("../migrations/0006_bookmarks.sql"),
    include_str!("../migrations/0007_memory.sql"),
    include_str!("../migrations/0008_memory_search_chapters.sql"),
    include_str!("../migrations/0009_memory_panel_bundles.sql"),
    include_str!("../migrations/0010_app_pages.sql"),
    include_str!("../migrations/0011_story_actions.sql"),
    include_str!("../migrations/0012_ai_call_logs.sql"),
    include_str!("../migrations/0013_diary_override_source.sql"),
    include_str!("../migrations/0014_task_run_by.sql"),
    include_str!("../migrations/0015_ai_call_text.sql"),
    include_str!("../migrations/0016_story_core_cow.sql"),
    include_str!("../migrations/0017_trash_and_safe_delete.sql"),
    include_str!("../migrations/0018_three_layer_memory.sql"),
    include_str!("../migrations/0019_memory_hierarchy.sql"),
    include_str!("../migrations/0020_cache_epoch_and_diagnostics.sql"),
    include_str!("../migrations/0021_memory_branch_isolation.sql"),
];

pub struct Store(pub(crate) Connection);

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "secure_delete", true)?;
        Self::backup_before_migrate(&conn, path)?;
        Self::initialize(conn)
    }

    pub fn open_secondary(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path.as_ref())?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "secure_delete", true)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Self(conn))
    }

    pub fn in_memory() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn backup_before_migrate(conn: &Connection, path: &Path) -> Result<()> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let target = MIGRATIONS.len() as i64;
        if version <= 0 || version >= target {
            return Ok(());
        }
        let Some(parent) = path.parent() else {
            return Ok(());
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("story");
        let backup_dir = parent.join("backups");
        std::fs::create_dir_all(&backup_dir)?;
        let backup_path = backup_dir.join(format!("{stem}-pre-v{version}-to-v{target}.sqlite"));
        if backup_path.exists() {
            let _ = std::fs::remove_file(&backup_path);
        }
        conn.execute("VACUUM INTO ?", [backup_path.to_string_lossy().as_ref()])?;
        Ok(())
    }

    fn initialize(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=MIGRATIONS.len() as i64).contains(&version) {
            return Err(Error::Version(version));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        tx.commit()?;
        Ok(Self(conn))
    }

    pub fn add_person(&mut self, id: &str, kind: &str, name: &str) -> Result<()> {
        self.0.execute("INSERT INTO person(id, kind, name) VALUES (?, ?, ?)", [id, kind, name])?;
        Ok(())
    }

    pub fn create_story(&mut self, id: &str, title: &str, driver: ClockDriver, at: &str) -> Result<()> {
        clock::parse(at)?;
        self.0.execute(
            "INSERT INTO story(id, title, clock_mode, clock_driver, clock_at, clock_anchor_real_at)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![id, title, driver.compat_mode(), driver.as_str(), at, at],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, NOW};

    #[test]
    fn memory_enforces_schema() -> Result<()> {
        let mut db = Store::in_memory()?;
        assert!(db.add_person("p", "unknown", "P").is_err());
        db.add_person("p", "cast", "P")?;
        assert!(db.add_person("p", "persona", "P").is_err());
        assert!(db.create_story("s", "Story", ClockDriver::Realtime, "yesterday").is_err());
        Ok(())
    }

    #[test]
    fn file_reopens_without_reapplying_migrations() -> Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("story-{}.sqlite", std::process::id()));
        {
            let mut db = Store::open(&path)?;
            db.add_person("a", "character", "A")?;
            db.create_story("s", "Story", ClockDriver::Realtime, NOW)?;
            db.append("s", message("hello", &["a"]))?;
        }
        let db = Store::open(&path)?;
        assert_eq!(db.view("s", &["a"])?[0].body, "hello");
        let version: i64 = db.0.pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!(version, MIGRATIONS.len() as i64);
        drop(db);
        std::fs::remove_file(path).unwrap();
        Ok(())
    }

    #[test]
    fn upgrades_v1_without_losing_the_story() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(MIGRATIONS[0])?;
        conn.pragma_update(None, "user_version", 1)?;
        let mut old = Store(conn);
        old.add_person("a", "character", "A")?;
        old.0
            .execute("INSERT INTO story(id, title, clock_mode, clock_at) VALUES ('s', 'Story', 'real', ?1)", [NOW])?;
        old.0.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, body, meta) VALUES ('s', 1, ?1, ?1, 'scene', 'message', 'before', '{}')",
            [NOW],
        )?;
        old.0.execute("INSERT INTO event_audience(story, seq, person) VALUES ('s', 1, 'a')", [])?;
        let db = Store::initialize(old.0)?;
        assert_eq!(db.line("s")?[0].body, "before");
        assert_eq!(db.budget_limits()?, crate::BudgetLimits::default());
        assert!(db.task("a")?.is_none());
        Ok(())
    }

    #[test]
    fn upgrading_v10_keeps_existing_history_and_diary_overrides() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        for sql in &MIGRATIONS[..10] {
            conn.execute_batch(sql)?;
        }
        conn.pragma_update(None, "user_version", 10)?;
        let mut old = Store(conn);
        old.0
            .execute("INSERT INTO story(id, title, clock_mode, clock_at) VALUES ('s', 'Title', 'real', ?1)", [NOW])?;
        old.add_person("a", "persona", "Alice")?;
        old.0.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, body, meta) VALUES ('s', 1, ?1, ?1, 'scene', 'message', 'hello', '{}')",
            [NOW],
        )?;
        old.0.execute("INSERT INTO event_audience(story, seq, person) VALUES ('s', 1, 'a')", [])?;
        old.save_diary("s", "a", "2026-12-01", r#"[["s",1,0]]"#, "original")?;
        old.0.execute(
            "INSERT INTO diary_user_state(story,person,story_day,override_text,pinned) VALUES('s','a','2026-12-01','edited',1)",
            [],
        )?;
        let mut db = Store::initialize(old.0)?;
        assert!(!db.list_stories()?[0].pinned);
        assert!(db.list_ai_call_log_tasks()?.is_empty());
        assert!(db.memory_block("s", &["a"], "", 1000)?.text.contains("edited"));
        db.set_message_hidden("s", 1, true)?;
        assert!(db.memory_block("s", &["a"], "", 1000)?.text.is_empty());
        Ok(())
    }

    #[test]
    fn open_creates_pre_migration_backup_and_preserves_data() -> Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("backup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("story.sqlite");
        {
            let conn = Connection::open(&path)?;
            conn.pragma_update(None, "foreign_keys", true)?;
            for sql in &MIGRATIONS[..10] {
                conn.execute_batch(sql)?;
            }
            conn.pragma_update(None, "user_version", 10)?;
            let mut old = Store(conn);
            old.add_person("a", "persona", "Alice")?;
            old.0
                .execute("INSERT INTO story(id, title, clock_mode, clock_at) VALUES ('s', 'Title', 'real', ?1)", [NOW])?;
            old.0.execute(
                "INSERT INTO event(story, seq, at, real_at, channel, kind, body, meta) VALUES ('s', 1, ?1, ?1, 'scene', 'message', 'before upgrade', '{}')",
                [NOW],
            )?;
            old.0.execute("INSERT INTO event_audience(story, seq, person) VALUES ('s', 1, 'a')", [])?;
        }
        let upgraded = Store::open(&path)?;
        assert_eq!(upgraded.view("s", &["a"])?[0].body, "before upgrade");
        let target = MIGRATIONS.len();
        let backup_path = dir.join("backups").join(format!("story-pre-v10-to-v{target}.sqlite"));
        assert!(backup_path.exists(), "pre-migration backup must exist");
        let backup_conn = Connection::open(&backup_path)?;
        let backup_ver: i64 = backup_conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!(backup_ver, 10);
        let backup_body: String = backup_conn.query_row("SELECT body FROM event WHERE story='s' AND seq=1", [], |r| r.get(0))?;
        assert_eq!(backup_body, "before upgrade");
        drop(backup_conn);
        drop(upgraded);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn upgrades_v15_to_v17_backfills_uid_actor_name_fts_and_trash() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", true)?;
        for sql in &MIGRATIONS[..15] {
            conn.execute_batch(sql)?;
        }
        conn.pragma_update(None, "user_version", 15)?;
        conn.execute(
            "INSERT INTO person(id, kind, name, meta) VALUES
                ('a', 'persona', 'Alice', '{}'),
                ('b', 'character', 'Bob', '{}'),
                ('old', 'character', 'Retired', '{\"deleted\":true}')",
            [],
        )?;
        conn.execute(
            "INSERT INTO story(id, title, clock_mode, clock_at, deleted) VALUES
                ('s', 'Story', 'real', ?1, 0),
                ('s-del', 'Deleted Story', 'manual', ?1, 1)",
            [NOW],
        )?;
        conn.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, body, deleted) VALUES
                ('s', 1, ?1, ?1, 'scene', 'message', 'a', 'hello bob', 0),
                ('s', 2, ?1, ?1, 'scene', 'message', 'b', 'hello alice', 0),
                ('s', 3, ?1, ?1, 'scene', 'message', 'b', 'deleted line', 1)",
            [NOW],
        )?;
        conn.execute("INSERT INTO event_audience(story, seq, person) VALUES ('s',1,'a'),('s',2,'a'),('s',3,'a')", [])?;

        let db = Store::initialize(conn)?;
        let distinct_uids: i64 =
            db.0.query_row("SELECT count(DISTINCT uid) FROM event WHERE uid IS NOT NULL", [], |r| r.get(0))?;
        assert_eq!(distinct_uids, 3);
        let bob_name: String = db.0.query_row("SELECT actor_name FROM event WHERE story='s' AND seq=2", [], |r| r.get(0))?;
        assert_eq!(bob_name, "Bob");
        let fts_map_count: i64 = db.0.query_row("SELECT count(*) FROM event_fts_map", [], |r| r.get(0))?;
        let fts_count: i64 = db.0.query_row("SELECT count(*) FROM event_body_fts", [], |r| r.get(0))?;
        assert_eq!(fts_map_count, 2);
        assert_eq!(fts_count, 2);
        let (retired_at, retired_flag): (Option<i64>, Option<i64>) =
            db.0.query_row("SELECT deleted_at, json_extract(meta, '$.deleted') FROM person WHERE id='old'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        assert!(retired_at.is_some());
        assert!(retired_flag.is_none());
        assert_eq!(db.list_trash()?.len(), 2);
        let (driver, anchor): (String, Option<String>) = db.0.query_row("SELECT clock_driver, clock_anchor_real_at FROM story WHERE id='s'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        assert_eq!(driver, "realtime");
        assert_eq!(anchor.as_deref(), Some(NOW));
        let mut fk = db.0.prepare("PRAGMA foreign_key_check")?;
        let violations: Vec<String> = fk.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        assert!(violations.is_empty(), "foreign_key_check violations: {violations:?}");
        Ok(())
    }

    #[test]
    fn upgrades_v20_to_v21_backfills_lineage_status_and_note_witnesses() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", true)?;
        for sql in &MIGRATIONS[..20] {
            conn.execute_batch(sql)?;
        }
        conn.pragma_update(None, "user_version", 20)?;
        conn.execute(
            "INSERT INTO person(id, kind, name, meta) VALUES
                ('a', 'persona', 'Alice', '{}'),
                ('yuna', 'character', 'Yuna', '{}')",
            [],
        )?;
        conn.execute(
            "INSERT INTO story(id, title, clock_mode, clock_driver, clock_at, clock_anchor_real_at)
             VALUES ('s', 'Story', 'real', 'realtime', ?1, ?1)",
            [NOW],
        )?;
        conn.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, body, meta, uid)
             VALUES ('s', 1, ?1, ?1, 'scene', 'message', 'a', 'secret dm', '{}', 'u1')",
            [NOW],
        )?;
        conn.execute("INSERT INTO event_audience(story, seq, person) VALUES ('s', 1, 'a'), ('s', 1, 'yuna')", [])?;
        conn.execute(
            "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, origin_seq)
             VALUES ('n1', 's', 'goal', 'secret_goal', 'plan party', 1)",
            [],
        )?;
        conn.execute(
            "INSERT INTO episodes(id, story_id, start_seq, end_seq, story_date, title, summary)
             VALUES ('ep1', 's', 1, 1, '2026-12-01', 'Ep', 'Sum')",
            [],
        )?;
        conn.execute(
            "INSERT INTO arcs(id, story_id, tier, start_seq, end_seq, start_date, end_date, title)
             VALUES ('arc1', 's', 2, 1, 1, '2026-12-01', '2026-12-01', 'Arc')",
            [],
        )?;
        conn.execute(
            "INSERT INTO arc_blocks(id, arc_id, story_id, witness_key, summary)
             VALUES ('blk1', 'arc1', 's', 'a,yuna', 'Arc sum')",
            [],
        )?;
        conn.execute(
            "INSERT INTO character_beliefs(id, story_id, owner_id, topic_key, value)
             VALUES ('bel1', 's', 'yuna', 't', 'v')",
            [],
        )?;

        let db = Store::initialize(conn)?;
        let bel_status: String = db.0.query_row("SELECT status FROM character_beliefs WHERE id='bel1'", [], |r| r.get(0))?;
        assert_eq!(bel_status, "active");
        let ep_lin: String = db.0.query_row("SELECT lineage_id FROM episodes WHERE id='ep1'", [], |r| r.get(0))?;
        assert_eq!(ep_lin, "ep1");
        let arc_lin: String = db.0.query_row("SELECT lineage_id FROM arcs WHERE id='arc1'", [], |r| r.get(0))?;
        assert_eq!(arc_lin, "arc1");
        let blk_lin: String = db.0.query_row("SELECT lineage_id FROM arc_blocks WHERE id='blk1'", [], |r| r.get(0))?;
        assert_eq!(blk_lin, "blk1");

        let mut stmt =
            db.0.prepare("SELECT person_id FROM short_term_note_witnesses WHERE note_id='n1' ORDER BY person_id")?;
        let witnesses: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        assert_eq!(witnesses, vec!["a", "yuna"]);

        // Triggers enforce non-null lineage_id on new inserts.
        assert!(db
            .0
            .execute(
                "INSERT INTO episodes(id, story_id, start_seq, end_seq, story_date, title, summary)
                 VALUES ('ep2', 's', 1, 1, '2026-12-01', 'Ep2', 'Sum2')",
                [],
            )
            .is_err());
        assert!(db
            .0
            .execute(
                "INSERT INTO arcs(id, story_id, tier, start_seq, end_seq, start_date, end_date, title)
                 VALUES ('arc2', 's', 2, 1, 1, '2026-12-01', '2026-12-01', 'Arc2')",
                [],
            )
            .is_err());
        assert!(db
            .0
            .execute(
                "INSERT INTO arc_blocks(id, arc_id, story_id, witness_key, summary)
                 VALUES ('blk2', 'arc1', 's', 'a', 'Sum')",
                [],
            )
            .is_err());

        let mut fk = db.0.prepare("PRAGMA foreign_key_check")?;
        let violations: Vec<String> = fk.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        assert!(violations.is_empty(), "foreign_key_check violations: {violations:?}");
        Ok(())
    }

    #[test]
    fn refuses_newer_schema() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "user_version", 999)?;
        assert!(matches!(Store::initialize(conn), Err(Error::Version(999))));
        Ok(())
    }
}
