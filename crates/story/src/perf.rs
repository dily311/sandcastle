use std::time::{Duration, Instant};

use crate::{fixture::store, Result};

#[test]
#[ignore = "release timing for a 100,000-event story"]
fn perf_single_viewer() -> Result<()> {
    let db = store()?;
    db.0.execute_batch(
        "
        BEGIN;
        WITH RECURSIVE numbers(n) AS (
            VALUES(1) UNION ALL SELECT n + 1 FROM numbers WHERE n < 100000
        )
        INSERT INTO event(story, seq, at, real_at, channel, kind, actor, body)
        SELECT 'root', n, '2026-12-01T12:00:00Z', '2026-12-01T12:00:00Z',
               'scene', 'message', 'a', '서점에서 보자.' FROM numbers;
        INSERT INTO event_audience SELECT story, seq, 'a' FROM event;
        INSERT INTO event_audience SELECT story, seq, 'b' FROM event WHERE seq % 4 = 0;
        COMMIT;
    ",
    )?;
    let start = Instant::now();
    let events = db.view("root", &["b"])?;
    let elapsed = start.elapsed();
    eprintln!(
        "view: {} visible / 100000 events in {elapsed:?}",
        events.len()
    );
    assert_eq!(events.len(), 25_000);
    assert_eq!(events[0].seq, 4);
    assert_eq!(events.last().unwrap().seq, 100_000);
    assert!(
        elapsed < Duration::from_millis(100),
        "view took {elapsed:?}"
    );
    Ok(())
}
