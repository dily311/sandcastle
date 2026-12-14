use story::{clock, ClockDriver, Event, NewEvent, Result, Store};

const START: &str = "2026-12-01T23:30:00+09:00";
const ALL: &[&str] = &["me", "yuna", "minji"];
const PAIR: &[&str] = &["me", "yuna"];
const THREE: &str = "토요일 3시에 서점에서 보자.";
const GIFT: &str = "민지 선물을 고르려고 토요일 서점 약속을 5시로 옮겼어.";
const KNOCK: &str = "다음에는 네가 먼저 유리문을 두 번 쳐 줘. 너인 줄 알게.";
const CALL: &str = "우리 토요일 5시에 보기로 했어.";
const FOUR: &str = "그럼 서점에서 4시에 만나.";

fn setup() -> Result<Store> {
    let mut db = Store::in_memory()?;
    db.add_person("me", "persona", "나")?;
    db.add_person("yuna", "cast", "유나")?;
    db.add_person("minji", "cast", "민지")?;
    db.create_story("book", "서점", ClockDriver::Manual, START)?;
    Ok(db)
}

fn bodies(events: &[Event]) -> Vec<&str> {
    events.iter().map(|e| e.body.as_str()).collect()
}

#[test]
fn s1_bookstore_promise() -> Result<()> {
    let mut db = setup()?;
    let first = db.append("book", NewEvent::new(START, "scene", "message", THREE, ALL))?;
    let mut change = NewEvent::new(START, "dm:yuna", "message", GIFT, PAIR);
    change.actor = Some("yuna");
    db.append("book", change)?;
    let mut request = NewEvent::new(START, "dm:yuna", "message", KNOCK, PAIR);
    request.actor = Some("me");
    db.append("book", request)?;

    let yuna = db.view("book", &["yuna"])?;
    assert_eq!(bodies(&yuna), [THREE, GIFT, KNOCK]);
    assert_eq!(db.view("book", PAIR)?, yuna);
    let minji = db.view("book", &["minji"])?;
    assert_eq!(bodies(&minji), [THREE]);
    assert_eq!(minji[0].meta, serde_json::json!({}));
    assert_eq!(bodies(&db.view("book", ALL)?), [THREE]);
    assert_eq!(bodies(&db.channel("book", &["me"], "dm:yuna")?), [GIFT, KNOCK]);
    assert!(db.channel("book", &["minji"], "dm:yuna")?.is_empty());

    let mut call = NewEvent::new(START, "call:minji", "message", CALL, &["me", "minji"]);
    call.actor = Some("me");
    db.append("book", call)?;
    assert_eq!(db.view("book", &["yuna"])?, yuna);
    assert_eq!(bodies(&db.view("book", &["minji"])?), [THREE, CALL]);
    assert_eq!(bodies(&db.view("book", &["me"])?), [THREE, GIFT, KNOCK, CALL]);
    // Both heard 5시 in separate events. D-6 will share only the value.
    assert_eq!(bodies(&db.view("book", &["yuna", "minji"])?), [THREE]);
    assert_eq!(bodies(&db.view("book", ALL)?), [THREE]);

    let branch = db.fork("book", first, START)?;
    assert_eq!(db.append(&branch, NewEvent::new(START, "scene", "message", FOUR, ALL))?, 2);
    for person in ALL {
        assert_eq!(bodies(&db.view(&branch, &[person])?), [THREE, FOUR]);
    }
    let line = db.line(&branch)?;
    assert_eq!(line[0].story, "book");
    assert_eq!(line.iter().filter(|e| e.story == branch).count(), 1);

    for channel in ["dm:yuna", "scene"] {
        for _ in 0..300 {
            db.append("book", NewEvent::new(START, channel, "message", "날씨 이야기", PAIR))?;
        }
        let mut meeting = NewEvent::new(START, "scene", "meet", "서점 앞에 섰다.", PAIR);
        meeting.at = Some("2026-12-31T23:30:00+09:00");
        db.append("book", meeting)?;
        let scene = db.view("book", PAIR)?;
        let meeting = scene.last().unwrap();
        assert_eq!(meeting.kind, "meet");
        assert_eq!(clock::elapsed(&scene[2].at, &meeting.at)?.num_days(), 30);
        assert_eq!(scene.iter().filter(|e| e.body == KNOCK).count(), 1);
        assert_eq!(bodies(&db.view("book", &["minji"])?), [THREE, CALL]);
        assert_eq!(bodies(&db.view("book", ALL)?), [THREE]);
        assert_eq!(bodies(&db.view(&branch, PAIR)?), [THREE, FOUR]);
    }
    Ok(())
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 E"]
fn s2_meet_from_phone() {
    // TODO: No call until confirmation, then continue the phone exchange in the first scene.
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 E"]
fn s3_sms_inside_scene() {
    // TODO: Extract one SMS, show it in the right DM, and omit it from the scene body.
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 F"]
fn s4_first_contact() {
    // TODO: Schedule and notify only when enabled, free and in budget. No retries.
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 G"]
fn s5_two_devices_diverge() {
    // TODO: Merge conflicting sequences as a fork and replay the bundle idempotently.
}

#[test]
fn s6_a_day_passes() -> Result<()> {
    let mut db = setup()?;
    db.append("book", NewEvent::new(START, "scene", "message", "잘 자.", ALL))?;
    let real = "2026-12-01T23:31:00+09:00";
    db.next_day("book", real, ALL)?;
    db.append("book", NewEvent::new(real, "scene", "message", "다음 날", ALL))?;
    let events = db.view("book", ALL)?;
    assert_eq!(events.len(), 3);
    assert_eq!(events[1].kind, "clock");
    assert_eq!(events[1].real_at, real);
    assert_eq!(events[1].at, events[2].at);
    assert!(clock::day_changed(&events[0].at, &events[2].at)?);
    assert_eq!(clock::elapsed(&events[0].at, &events[2].at)?.num_seconds(), 86400);
    Ok(())
}

#[test]
fn s7_recall_a_month_later() -> Result<()> {
    let mut db = setup()?;
    db.append("book", NewEvent::new(START, "scene", "message", "The story begins", ALL))?;
    db.append("book", NewEvent::new(START, "dm:yuna", "message", "Buy Minji a red scarf as her gift", PAIR))?;
    for day in 2..=31 {
        let at = format!("2026-12-{:02}T23:30:00+09:00", day);
        for _ in 0..10 {
            let mut event = NewEvent::new(&at, "scene", "message", "weather and ordinary chat", ALL);
            event.at = Some(&at);
            db.append("book", event)?;
        }
    }
    assert_eq!(db.line("book")?.len(), 302);
    let yuna = db.recall("book", &["yuna"], "scarf gift", 10)?;
    assert_eq!(yuna.len(), 1);
    assert_eq!(yuna[0].relative_time, "30 days ago");
    assert!(db.recall("book", &["minji"], "scarf gift", 10)?.is_empty());
    assert!(db.recall("book", &["yuna", "minji"], "scarf gift", 10)?.is_empty());
    let block = db.memory_block("book", &["yuna"], "what gift?", 600)?;
    assert!(block.char_count <= 600);
    let (source, events) = db.diary_source("book", "yuna", "2026-12-01")?;
    assert_eq!(events.len(), 2);
    assert!(db.cached_diary("book", "yuna", "2026-12-01", &source)?.is_none());
    assert!(!db
        .diary_source("book", "minji", "2026-12-01")?
        .1
        .iter()
        .any(|event| event.body.contains("scarf")));
    let mut first_run_calls = 0;
    for day in 1..=31 {
        let date = format!("2026-12-{day:02}");
        let (key, _) = db.diary_source("book", "yuna", &date)?;
        if db.cached_diary("book", "yuna", &date, &key)?.is_none() {
            first_run_calls += 1;
            db.save_diary("book", "yuna", &date, &key, "Yuna's day.")?;
        }
    }
    assert_eq!(first_run_calls, 31);
    let mut second_run_calls = 0;
    for day in 1..=31 {
        let date = format!("2026-12-{day:02}");
        let (key, _) = db.diary_source("book", "yuna", &date)?;
        second_run_calls += usize::from(db.cached_diary("book", "yuna", &date, &key)?.is_none());
    }
    assert_eq!(second_run_calls, 0);
    let fork_seq = db.view("book", ALL)?.iter().find(|event| event.at.starts_with("2026-12-10")).unwrap().seq;
    let fork = db.fork("book", fork_seq, START)?;
    let mut fork_calls = 0;
    for day in 1..=9 {
        let date = format!("2026-12-{day:02}");
        let (key, _) = db.diary_source(&fork, "yuna", &date)?;
        fork_calls += usize::from(db.cached_diary(&fork, "yuna", &date, &key)?.is_none());
    }
    let (changed_key, _) = db.diary_source(&fork, "yuna", "2026-12-10")?;
    fork_calls += usize::from(db.cached_diary(&fork, "yuna", "2026-12-10", &changed_key)?.is_none());
    assert_eq!(fork_calls, 1);
    let minji_day_one = db.diary_source("book", "minji", "2026-12-01")?.1;
    assert!(!minji_day_one.iter().any(|event| event.body.contains("scarf")));
    Ok(())
}

#[test]
fn s8_open_promise() -> Result<()> {
    let mut db = setup()?;
    let promise = NewEvent::new(START, "scene", "open", "promise-1\nSaturday 3pm bookstore", ALL);
    db.append("book", promise)?;
    for day in 1..=30 {
        let at = format!("2027-01-{:02}T23:30:00+09:00", day);
        for _ in 0..10 {
            let mut event = NewEvent::new(&at, "scene", "message", "ordinary", ALL);
            event.at = Some(&at);
            db.append("book", event)?;
        }
    }
    let items = db.open_items("book", &["minji"])?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].text, "Saturday 3pm bookstore");
    let block = db.memory_block("book", &["minji"], "", 600)?;
    assert!(block.text.starts_with("Open: Saturday 3pm bookstore"));
    assert!(block.char_count <= 600);
    db.append("book", NewEvent::new("2027-01-31T23:30:00+09:00", "scene", "close", "promise-1", ALL))?;
    assert!(db.open_items("book", &["minji"])?.is_empty());
    Ok(())
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 E"]
fn s9_reread() {
    // TODO: Group scenes, bubbles, stickers and calls by chapter and time for one persona.
}
