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
        INSERT INTO event(story, seq, at, real_at, channel, kind, actor, body, uid)
        SELECT 'root', n, '2026-12-01T12:00:00Z', '2026-12-01T12:00:00Z',
               'scene', 'message', 'a', '서점에서 보자.', lower(hex(randomblob(16))) FROM numbers;
        INSERT INTO event_audience SELECT story, seq, 'a' FROM event;
        INSERT INTO event_audience SELECT story, seq, 'b' FROM event WHERE seq % 4 = 0;
        COMMIT;
    ",
    )?;
    let start = Instant::now();
    let events = db.view("root", &["b"])?;
    let view_elapsed = start.elapsed();
    eprintln!("baseline view: {} visible / 100000 events in {view_elapsed:?}", events.len());
    assert_eq!(events.len(), 25_000);
    assert_eq!(events[0].seq, 4);
    assert_eq!(events.last().unwrap().seq, 100_000);

    let mem_start = Instant::now();
    let block = db.memory_block("root", &["b"], "서점", 2_500)?;
    let mem_elapsed = mem_start.elapsed();
    eprintln!("baseline memory_block: {} chars in {mem_elapsed:?}", block.char_count);
    assert!(view_elapsed < Duration::from_millis(500), "view took {view_elapsed:?}");
    Ok(())
}

#[test]
fn page_100k_with_depth3_fork_and_shadows_is_under_10ms() -> Result<()> {
    let mut db = store()?;
    db.0.execute_batch(
        "
        BEGIN;
        WITH RECURSIVE numbers(n) AS (
            VALUES(1) UNION ALL SELECT n + 1 FROM numbers WHERE n < 100000
        )
        INSERT INTO event(story, seq, at, real_at, channel, kind, actor, body, uid)
        SELECT 'root', n, '2026-12-01T12:00:00Z', '2026-12-01T12:00:00Z',
               'scene', 'message', 'a', 'msg ' || n, lower(hex(randomblob(16))) FROM numbers;
        INSERT INTO event_audience SELECT story, seq, 'a' FROM event;
        INSERT INTO event_audience SELECT story, seq, 'b' FROM event WHERE seq % 4 = 0;
        COMMIT;
    ",
    )?;

    let b1 = db.fork("root", 99_900, crate::fixture::NOW)?;
    for i in 0..30 {
        let seq = 20_000 - i * 4;
        db.edit(&b1, seq, &format!("b1 shadow {seq}"))?;
    }
    let b2 = db.fork(&b1, 99_800, crate::fixture::NOW)?;
    for i in 0..30 {
        let seq = 50_000 - i * 4;
        db.edit(&b2, seq, &format!("b2 shadow {seq}"))?;
    }
    let b3 = db.fork(&b2, 99_700, crate::fixture::NOW)?;
    for i in 0..40 {
        let seq = 99_700 - i * 4;
        db.edit(&b3, seq, &format!("b3 shadow {seq}"))?;
    }
    // Also delete one inherited tail event in b3 to verify tombstones don't resurrect.
    db.delete(&b3, 99_696)?;

    // Verify exact equivalence with view() tail 50 and preceding 50.
    let all = db.view(&b3, &["b"])?;
    let expected_p1 = &all[all.len() - 50..];
    let expected_p2 = &all[all.len() - 100..all.len() - 50];

    let mut tail_times = Vec::with_capacity(5);
    let mut mid_times = Vec::with_capacity(5);
    let mut first_page = None;
    let mut second_page = None;
    for _ in 0..5 {
        let t0 = Instant::now();
        let p1 = db.page(&b3, &["b"], None, None, 50)?;
        tail_times.push(t0.elapsed());

        let t1 = Instant::now();
        let p2 = db.page(&b3, &["b"], None, p1.next_before, 50)?;
        mid_times.push(t1.elapsed());

        first_page = Some(p1);
        second_page = Some(p2);
    }
    tail_times.sort();
    mid_times.sort();
    let tail_med = tail_times[2];
    let mid_med = mid_times[2];
    eprintln!("page(100k, depth3+100shadows): tail median={tail_med:?}, mid median={mid_med:?}");

    let p1 = first_page.unwrap();
    let p2 = second_page.unwrap();
    assert_eq!(p1.events, expected_p1);
    assert_eq!(p2.events, expected_p2);
    assert_eq!(p1.next_before, Some(expected_p1[0].seq));
    assert!(p2.next_before.is_some());

    // Mid-cursor deep in history (~seq 50_000 with b2 shadows).
    let t_deep = Instant::now();
    let p_deep = db.page(&b3, &["b"], None, Some(50_004), 50)?;
    let deep_elapsed = t_deep.elapsed();
    eprintln!("page(100k, mid=50004): {deep_elapsed:?}");
    assert_eq!(p_deep.events.len(), 50);
    assert_eq!(p_deep.events.last().unwrap().body, "b2 shadow 50000");

    assert!(tail_med < Duration::from_millis(10), "tail page median {tail_med:?} >= 10ms");
    assert!(mid_med < Duration::from_millis(10), "mid page median {mid_med:?} >= 10ms");
    assert!(deep_elapsed < Duration::from_millis(10), "deep mid page {deep_elapsed:?} >= 10ms");
    Ok(())
}
