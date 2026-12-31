use chrono::{Local, TimeZone};
use rusqlite::{Connection, Transaction};
use std::time::Duration;
use story_core::*;

struct Hook(bool);
impl EventMutationHook for Hook {
    fn before_event_mutated(&self, _: &Transaction<'_>, _: &MutationContext<'_>) -> Result<()> {
        if self.0 {
            Err(INVALID)
        } else {
            Ok(())
        }
    }
}
fn seed(tx: &Transaction<'_>) -> Result<()> {
    create_person(
        tx,
        CreatePersonInput {
            id: Some("p".into()),
            kind: "persona".into(),
            name: "Me".into(),
            card_json: None,
            meta_json: None,
        },
    )?;
    create_story(
        tx,
        CreateStoryInput {
            id: Some("A".into()),
            title: "Book".into(),
            persona_id: Some("p".into()),
            clock_driver: "manual".into(),
            initial_clock_at_ms: 7,
            clock_cap_hours: None,
            meta_json: None,
        },
    )?;
    append(tx, "A", "original")?;
    Ok(())
}
fn append(tx: &Transaction<'_>, id: &str, body: &str) -> Result<EventRecord> {
    append_event(
        tx,
        AppendEventInput {
            story_id: id.into(),
            uid: None,
            channel: "dm:p".into(),
            kind: "turn".into(),
            actor_id: Some("p".into()),
            place: None,
            body: body.into(),
            audience_ids: vec!["p".into()],
            at_ms: None,
            meta_json: None,
        },
    )
}
fn first(tx: &Transaction<'_>, id: &str) -> EventRecord {
    timeline(tx, id, None, &[], 99).unwrap().events.remove(0)
}
#[tokio::test]
async fn imported_event_keeps_original_time_without_backdating_story_update() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("story.db"), vec![STORY_MIGRATION])?;
    db.execute_write(|tx| {
        seed(tx)?;
        let before = now_ms();
        let timestamp = 1_714_568_709_120;
        let input = AppendEventInput {
            story_id: "A".into(),
            uid: None,
            channel: "dm:p".into(),
            kind: "turn".into(),
            actor_id: Some("p".into()),
            place: None,
            body: "imported".into(),
            audience_ids: vec!["p".into()],
            at_ms: Some(timestamp),
            meta_json: None,
        };
        let imported = append_imported_event(tx, input.clone(), Some(timestamp))?;
        assert_eq!(imported.at_ms, timestamp);
        assert_eq!(imported.real_at_ms, timestamp);
        assert_eq!(winner(tx, "A", imported.seq)?.real_at_ms, timestamp);
        assert!(story(tx, "A")?.updated_at_ms >= before);
        assert!(append_imported_event(tx, input.clone(), None)?.real_at_ms >= before);
        assert!(append_imported_event(tx, input, Some(i64::MAX))?.real_at_ms >= before);
        assert!(append(tx, "A", "live")?.real_at_ms >= before);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn nested_cow_and_purge_fts_hygiene() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("story.db"), vec![STORY_MIGRATION])?;
    db.execute_write(|tx| {
        seed(tx)?;
        append(tx, "A", "second")?;
        for seq in [-1, 0, 3] {
            assert_eq!(
                fork_story(tx, "A", Some(seq), "oops").unwrap_err().code(),
                "FORK_SEQ_OUT_OF_RANGE"
            );
        }
        let b = fork_story(tx, "A", Some(2), "B")?.id;
        let c = fork_story(tx, &b, Some(2), "C")?.id;
        let a = first(tx, "A");
        let before = timeline(tx, &b, None, &[], 5)?;
        assert_eq!(before.story.fork_revision, Some(before.revision - 1));
        let shadow = mutate_event(
            tx,
            &Hook(false),
            &b,
            1,
            EventMutation::EditBody("edited text".into()),
        )?;
        let after = timeline(tx, &b, None, &[], 5)?;
        assert_eq!(after.revision, before.revision + 1);
        assert_eq!(after.story.cache_epoch, 2);
        let child = first(tx, &c);
        for row in [&child, &shadow] {
            assert_ne!(row.uid, a.uid);
            assert_eq!(row.origin_uid.as_ref(), Some(&a.uid));
            assert_eq!(row.audience_ids, a.audience_ids);
        }
        assert_ne!(shadow.uid, child.uid);
        assert_eq!(child.body, a.body);
        assert_eq!(append(tx, &b, "next")?.seq, 3);
        assert!(search(tx, &b, "original", &[], 10)?.is_empty());
        assert_eq!(search(tx, &c, "original", &["p".into()], 10)?.len(), 1);
        assert!(search(tx, &b, "edited", &["absent".into()], 10)?.is_empty());
        assert_eq!(search(tx, &b, "edited", &[], 10)?.len(), 1);
        assert!(timeline(tx, &b, Some("feed"), &[], 10)?.events.is_empty());
        mutate_event(tx, &Hook(false), &b, 1, EventMutation::SoftDelete)?;
        assert!(search(tx, &b, "edited", &[], 10)?.is_empty());
        assert_eq!(first(tx, &b).seq, 2);
        let purged = mutate_event(tx, &Hook(false), &b, 1, EventMutation::Purge)?;
        assert!(
            purged.purged
                && purged.deleted
                && purged.body.is_empty()
                && purged.audience_ids.is_empty()
        );
        assert_eq!(first(tx, "A"), a);
        mutate_event(tx, &Hook(false), "A", 1, EventMutation::Purge)?;
        assert!(search(tx, "A", "original", &[], 10)?.is_empty());
        assert_eq!(first(tx, &c), child);
        assert_eq!(
            tx.query_row(
                "SELECT count(*) FROM event_body_fts WHERE event_body_fts MATCH 'original'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        assert!(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?);
        soft_delete(tx, "person", "p")?;
        assert!(list_people(tx, false)?.is_empty());
        assert_eq!(first(tx, &c).actor_name.as_deref(), Some("Me"));
        soft_delete(tx, "story", &b)?;
        assert_eq!(list_stories(tx, false)?.len(), 2);
        assert_eq!(list_stories(tx, true)?.len(), 3);
        Ok(())
    })
    .await?;
    assert!(db.drain_and_close(Duration::from_secs(1)).await);
    Ok(())
}
#[tokio::test]
async fn hook_error_rolls_back_snapshots_and_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("story.db"), vec![STORY_MIGRATION])?;
    let b = db
        .execute_write(|tx| {
            seed(tx)?;
            Ok(fork_story(tx, "A", Some(1), "B")?.id)
        })
        .await?;
    let before = db
        .execute_read(|tx| timeline(tx, "A", None, &[], 10))
        .await?;
    assert!(db
        .execute_write(|tx| mutate_event(tx, &Hook(true), "A", 1, EventMutation::Purge))
        .await
        .is_err());
    db.execute_read(move |tx| {
        assert_eq!(before, timeline(tx, "A", None, &[], 10)?);
        assert_eq!(first(tx, &b).owner_story_id, "A");
        Ok(())
    })
    .await?;
    assert!(db.drain_and_close(Duration::from_secs(1)).await);
    Ok(())
}

#[test]
fn clock_drivers_caps_and_fork_independence() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute("INSERT INTO story_meta VALUES(1,'db',1,0)", [])?;
    let tx = db.transaction()?;
    seed(&tx)?;
    let b = fork_story(&tx, "A", Some(1), "B")?.id;
    let mut clock = set_clock(
        &tx,
        SetClockInput {
            story_id: b,
            driver: Some("realtime".into()),
            clock_at_ms: Some(123),
            paused: None,
            story_cap_hours: Some(1),
            clear_story_cap: None,
        },
    )?;
    assert_eq!(
        timeline(&tx, "A", None, &[], 0)?
            .story
            .clock
            .stored_clock_at_ms,
        7
    );
    clock.anchor_real_at_ms = Some(100);
    let hour = 3600000;
    let now = 100 + 96 * hour;
    assert_eq!(effective_clock(&clock, 99), (123, false));
    assert_eq!(effective_clock(&clock, now), (123 + hour, true));
    for unlimited in [None, Some(0)] {
        clock.story_cap_hours = unlimited;
        assert_eq!(effective_clock(&clock, now), (123 + 96 * hour, false));
    }
    clock.paused = true;
    assert_eq!(effective_clock(&clock, now), (123, false));
    clock.paused = false;
    for driver in ["narrative", "manual"] {
        clock.driver = driver.into();
        assert_eq!(effective_clock(&clock, now), (123, false));
    }
    Ok(())
}

/// The phone was opened days ago. What is said there now is said today.
#[test]
fn a_story_in_real_time_never_falls_behind() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute("INSERT INTO story_meta VALUES(1,'db',1,0)", [])?;
    let tx = db.transaction()?;
    seed(&tx)?;
    let opened = now_ms() - 4 * schedule::DAY;
    tx.execute(
        "UPDATE story SET clock_driver='realtime',clock_at=?1,clock_anchor_real_at=?1 WHERE id='A'",
        [opened],
    )?;
    let said = append(&tx, "A", "나흘 만이야")?;
    assert!(
        (said.at_ms - now_ms()).abs() < 60_000,
        "{} ms behind",
        now_ms() - said.at_ms
    );
    Ok(())
}

/// The instant at which a clock on this device shows that hour, as a date field on the screen gives it.
fn shown(day: u32, hour: u32, minute: u32) -> i64 {
    let at = Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0);
    at.unwrap().timestamp_millis()
}

/// Sleeps from 23 to 7 and works from 9 to 18 on weekdays.
#[test]
fn routines_and_days_are_read_on_the_clock_of_the_device() -> Result<()> {
    let part = |status: &str, mask, start: u32, end: u32| schedule::Routine {
        id: format!("{status}{start}"),
        precedence: status.into(),
        scope: "*".into(),
        mask,
        start: start * 60,
        end: end * 60,
        status: status.into(),
        place: String::new(),
        label: String::new(),
    };
    let week = [
        part("sleep", 127, 23, 24),
        part("sleep", 127, 0, 7),
        part("busy", 0b001_1111, 9, 18),
    ];
    // The 23rd of December 2026 is a Wednesday, and the 26th a Saturday.
    for (day, hour, expected) in [
        (23, 6, "sleep"),
        (23, 8, "free"),
        (23, 9, "busy"),
        (23, 17, "busy"),
        (23, 22, "free"),
        (23, 23, "sleep"),
        (26, 9, "free"),
    ] {
        let now = schedule::evaluate_routine_at(&week, shown(day, hour, 0), "dm:x");
        let found = now.map_or("free", |r| r.status.as_str());
        assert_eq!(found, expected, "on the {day}th at {hour}:00");
    }
    assert_eq!(story_date(shown(23, 0, 5)), "2026-12-23");
    assert_eq!(story_date(shown(23, 23, 55)), "2026-12-23");
    Ok(())
}
#[tokio::test]
async fn backup_fk_rollback_retention_and_future_guard() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("story.db");
    let open = |sql| {
        StoryDbActor::open_file(
            path.clone(),
            vec![
                STORY_MIGRATION,
                SchemaMigration {
                    needs_fk_rebuild: false,
                    id: 2,
                    name: "test",
                    sql,
                },
            ],
        )
    };
    let db = StoryDbActor::open_file(path.clone(), vec![STORY_MIGRATION])?;
    db.execute_write(seed).await?;
    assert!(db.drain_and_close(Duration::from_secs(1)).await);
    for _ in 0..6 {
        assert!(matches!(open("CREATE TABLE bad(id TEXT REFERENCES person(id) DEFERRABLE INITIALLY DEFERRED); INSERT INTO bad VALUES('missing');"),Err(StoryCoreError::MigrationIntegrityFailed)));
    }
    let backups =
        std::fs::read_dir(dir.path().join("backups"))?.collect::<std::io::Result<Vec<_>>>()?;
    assert_eq!(backups.len(), 5);
    for file in backups.iter().map(|e| e.path()).chain([path.clone()]) {
        let conn = Connection::open(file)?;
        assert_eq!(
            conn.query_row("SELECT schema_version FROM story_meta", [], |r| r
                .get::<_, u32>(0))?,
            1
        );
        assert!(!conn
            .prepare("SELECT 1 FROM sqlite_master WHERE name='bad'")?
            .exists([])?);
        assert!(conn
            .prepare("SELECT 1 FROM event WHERE body='original'")?
            .exists([])?);
    }
    let upgraded = open("CREATE TABLE extra(id INTEGER);")?;
    assert!(upgraded.drain_and_close(Duration::from_secs(1)).await);
    assert!(matches!(
        StoryDbActor::open_file(path, vec![STORY_MIGRATION]),
        Err(StoryCoreError::SchemaTooNew {
            found: 2,
            supported: 1
        })
    ));
    Ok(())
}

#[tokio::test]
async fn full_queue_still_drains_and_refuses_late_submissions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::with_capacity(dir.path().join("story.db"), vec![STORY_MIGRATION], 1)?;
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    let actor = db.clone();
    let first = tokio::spawn(async move {
        actor
            .execute_write(move |tx| {
                let _ = entered.send(());
                blocked.recv_timeout(Duration::from_secs(3)).unwrap();
                seed(tx)
            })
            .await
    });
    waiting.await.unwrap();
    let actor = db.clone();
    let queued = tokio::spawn(async move { actor.execute_read(|tx| tip_seq(tx, "A")).await });
    tokio::task::yield_now().await;
    assert!(matches!(
        db.execute_read(|_| Ok(())).await,
        Err(StoryCoreError::QueueFull)
    ));
    let done = db.begin_close().unwrap();
    assert!(matches!(
        db.execute_read(|_| Ok(())).await,
        Err(StoryCoreError::Unavailable)
    ));
    release.send(()).unwrap();
    first.await.unwrap()?;
    assert_eq!(queued.await.unwrap()?, 1);
    assert!(done.await.unwrap());
    Ok(())
}
#[tokio::test]
async fn actor_disconnect_fails_current_and_future_requests() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("story.db"), vec![STORY_MIGRATION])?;
    let lost = db
        .execute_write::<()>(|_| panic!("simulated actor loss"))
        .await;
    assert!(matches!(lost, Err(StoryCoreError::ActorLost)));
    assert!(matches!(
        db.execute_read(|_| Ok(())).await,
        Err(StoryCoreError::ActorLost)
    ));
    Ok(())
}
