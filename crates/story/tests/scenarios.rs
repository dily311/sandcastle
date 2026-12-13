use story::{clock, ClockMode, Event, NewEvent, Result, Store};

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
    db.create_story("book", "서점", ClockMode::Manual, START)?;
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
    assert_eq!(
        bodies(&db.channel("book", &["me"], "dm:yuna")?),
        [GIFT, KNOCK]
    );
    assert!(db.channel("book", &["minji"], "dm:yuna")?.is_empty());

    let mut call = NewEvent::new(START, "call:minji", "message", CALL, &["me", "minji"]);
    call.actor = Some("me");
    db.append("book", call)?;
    assert_eq!(db.view("book", &["yuna"])?, yuna);
    assert_eq!(bodies(&db.view("book", &["minji"])?), [THREE, CALL]);
    assert_eq!(
        bodies(&db.view("book", &["me"])?),
        [THREE, GIFT, KNOCK, CALL]
    );
    // Both heard 5시 in separate events. D-6 will share only the value.
    assert_eq!(bodies(&db.view("book", &["yuna", "minji"])?), [THREE]);
    assert_eq!(bodies(&db.view("book", ALL)?), [THREE]);

    let branch = db.fork("book", first)?;
    assert_eq!(
        db.append(&branch, NewEvent::new(START, "scene", "message", FOUR, ALL))?,
        2
    );
    for person in ALL {
        assert_eq!(bodies(&db.view(&branch, &[person])?), [THREE, FOUR]);
    }
    let line = db.line(&branch)?;
    assert_eq!(line[0].story, "book");
    assert_eq!(line.iter().filter(|e| e.story == branch).count(), 1);

    for channel in ["dm:yuna", "scene"] {
        for _ in 0..300 {
            db.append(
                "book",
                NewEvent::new(START, channel, "message", "날씨 이야기", PAIR),
            )?;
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
    db.append(
        "book",
        NewEvent::new(START, "scene", "message", "잘 자.", ALL),
    )?;
    let real = "2026-12-01T23:31:00+09:00";
    db.next_day("book", real, ALL)?;
    db.append(
        "book",
        NewEvent::new(real, "scene", "message", "다음 날", ALL),
    )?;
    let events = db.view("book", ALL)?;
    assert_eq!(events.len(), 3);
    assert_eq!(events[1].kind, "clock");
    assert_eq!(events[1].real_at, real);
    assert_eq!(events[1].at, events[2].at);
    assert!(clock::day_changed(&events[0].at, &events[2].at)?);
    assert_eq!(
        clock::elapsed(&events[0].at, &events[2].at)?.num_seconds(),
        86400
    );
    Ok(())
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 D"]
fn s7_recall_a_month_later() {
    // TODO: After 300 events only Yuna recalls the scarf DM with a 30-day age label.
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 D"]
fn s8_open_promise() {
    // TODO: Keep an open promise first after a month and drop it on close.
}

#[test]
#[ignore = "아직 구현 안 됨: 단계 E"]
fn s9_reread() {
    // TODO: Group scenes, bubbles, stickers and calls by chapter and time for one persona.
}
