//! 서점 사례: 셋이 3시 → 나와 유나만 5시(민지 선물) → 민지에게 통화로 5시만. 한 달 뒤 같은 서점.
use crate::service::memory_graph::{
    recall, repo, ConfidenceLevel, EmbeddingThresholds, MemoryFrame, MemoryScope, MemorySubjectType, MemoryType, NodeOrigin, PromotionState, SourceRef,
};
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use std::collections::HashSet;

const STORY: &str = "story";
const YUNA: &str = "yuna_sms";
const MINJI: &str = "minji_call";
const GROUP: &str = "group";

fn phone(contact: serde_json::Value) -> String {
    serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "me" }, "contact": contact } }).to_string()
}

async fn setup() -> SqlitePool {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&db).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&db).await.unwrap();
    let group = serde_json::json!({
        "phone": {
            "owner": { "kind": "persona", "id": "me" },
            "contact": { "kind": "group", "id": "g" },
            "group": { "members": [{ "kind": "cast", "id": "yuna" }, { "kind": "cast", "id": "minji" }], "withOwner": true }
        }
    })
    .to_string();
    for (sql, binds) in [
        ("INSERT INTO characters (id,name,created_at,updated_at) VALUES ('card','서점 이야기',1,1)", vec![]),
        ("INSERT INTO personas (id,name,created_at,updated_at) VALUES ('me','나',1,1)", vec![]),
        (
            "INSERT INTO conversations (id,title,character_id,persona_id,mode,created_at,updated_at) VALUES ('story','본문','card','me','chat',1,1)",
            vec![],
        ),
        (
            "INSERT INTO cast_members (id,character_id,name,created_at) VALUES ('yuna','card','유나',1),('minji','card','민지',1)",
            vec![],
        ),
        (
            "INSERT INTO conversations (id,title,character_id,persona_id,mode,host_conversation_id,meta,created_at,updated_at) VALUES (?,?,'card','me','phone','story',?,1,1)",
            vec![YUNA.to_string(), "유나".into(), phone(serde_json::json!({ "kind": "cast", "id": "yuna" }))],
        ),
        (
            "INSERT INTO conversations (id,title,character_id,persona_id,mode,host_conversation_id,meta,created_at,updated_at) VALUES (?,?,'card','me','phone','story',?,1,1)",
            vec![MINJI.to_string(), "민지".into(), phone(serde_json::json!({ "kind": "cast", "id": "minji" }))],
        ),
        (
            "INSERT INTO conversations (id,title,character_id,persona_id,mode,host_conversation_id,meta,created_at,updated_at) VALUES (?,?,'card','me','phone','story',?,1,1)",
            vec![GROUP.to_string(), "셋".into(), group],
        ),
    ] {
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for b in binds {
            q = q.bind(b);
        }
        q.execute(&db).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    db
}

async fn say(db: &SqlitePool, room: &str, id: &str, seq: i64, role: &str, content: &str) {
    sqlx::query("INSERT INTO messages(id,conversation_id,seq,role,content,created_at,updated_at) VALUES(?,?,?,?,?,?,?)")
        .bind(id)
        .bind(room)
        .bind(seq)
        .bind(role)
        .bind(content)
        .bind(seq)
        .bind(seq)
        .execute(db)
        .await
        .unwrap();
}

async fn remember(db: &SqlitePool, room: &str, msg: &str, dedupe: Option<&str>, content: &str, keywords: &[&str]) {
    repo::create_node(
        db,
        repo::CreateNodeInput {
            character_id: "card".into(),
            persona_id: "me".into(),
            conversation_id: Some(room.into()),
            game_session_id: None,
            origin_scope: if room == STORY { MemoryScope::Chat } else { MemoryScope::PhoneMsg },
            frame: MemoryFrame::Story,
            dedupe_key: dedupe.map(str::to_string),
            promotion: PromotionState::Local,
            node_type: MemoryType::Fact,
            subject_type: MemorySubjectType::Event,
            content: content.into(),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            source_refs: vec![SourceRef::Message {
                conversation_id: room.into(),
                id: msg.into(),
                seq: 1,
                content_hash: "h".into(),
            }],
            created_source_seq: Some(1),
            importance: 0.8,
            confidence_level: ConfidenceLevel::Explicit,
            valid_from_real: None,
            valid_until_real: None,
            valid_from_story: None,
            valid_until_story: None,
            expires_at_real: None,
            valid_from_seq: None,
            valid_until_seq: None,
            expires_at_seq: None,
            event_status: None,
            decay: 0.0,
            pinned: false,
            locked: false,
            origin: NodeOrigin::Auto,
        },
    )
    .await
    .unwrap();
}

/// ① 셋이 본문에서 3시 합의, ② 유나와 문자로 5시(선물 이유), 부탁 ‘두 번’
async fn until_yuna(db: &SqlitePool) {
    say(db, STORY, "s1", 1, "assistant", "유나와 민지가 말했다. “토요일 세 시에 서점에서 보자.”").await;
    remember(db, STORY, "s1", Some("bookstore#time"), "서점 약속은 토요일 3시", &["서점", "약속"]).await;
    say(db, YUNA, "y1", 1, "assistant", "민지 선물 좀 고르게 다섯 시에 보자.").await;
    remember(
        db,
        YUNA,
        "y1",
        Some("bookstore#time"),
        "서점 약속은 5시로 바뀌었다 (민지 선물을 고르려고)",
        &["서점", "약속", "선물"],
    )
    .await;
    say(db, YUNA, "y2", 2, "user", "다음에는 네가 먼저 두 번 쳐 줘. 너인 줄 알게.").await;
    remember(
        db,
        YUNA,
        "y2",
        None,
        "나는 유나에게 서점 유리문을 먼저 두 번 두드려 달라고 부탁했다",
        &["서점", "유리문", "두 번"],
    )
    .await;
}

/// ③ 민지에게 통화로 5시만 전달
async fn tell_minji(db: &SqlitePool) {
    say(db, MINJI, "c1", 1, "user", "우리 다섯 시에 보기로 했어.").await;
    remember(db, MINJI, "c1", Some("bookstore#time"), "서점 약속은 5시", &["서점", "약속"]).await;
}

async fn recalled(db: &SqlitePool, room: &str, query: &str) -> String {
    let out = recall::recall_for_turn(db, None, None, None, room, query, &HashSet::new(), &EmbeddingThresholds::default(), 10, 1500)
        .await
        .unwrap();
    out.block.unwrap_or_default()
}

#[tokio::test]
async fn yuna_room_recalls_its_own_change_and_knock() {
    let db = setup().await;
    until_yuna(&db).await;
    let got = recalled(&db, YUNA, "서점 약속 몇 시였지? 유리문 두 번").await;
    assert!(got.contains("5시") && got.contains("두 번"), "{got}");
}

#[tokio::test]
#[ignore = "v1: 본문 actor는 카드 하나라 출연진이 폰에서 들은 변경이 반영되지 않음"]
async fn story_after_the_call_does_not_say_three() {
    let db = setup().await;
    until_yuna(&db).await;
    tell_minji(&db).await;
    let got = recalled(&db, STORY, "서점 약속 몇 시였지?").await;
    assert!(!got.contains("3시"), "셋 다 5시를 들은 뒤 본문 장면이 3시를 사실로 주지 않는다: {got}");
}

#[tokio::test]
#[ignore = "v1: 방 연결이 같은 actor끼리만이라 본문의 3시 합의가 민지 방에 닿지 않음"]
async fn minji_before_the_call_still_says_three() {
    let db = setup().await;
    until_yuna(&db).await;
    let got = recalled(&db, MINJI, "서점 약속 몇 시였지?").await;
    assert!(!got.contains("5시") && !got.contains("선물"), "민지는 아직 변경을 못 들었다: {got}");
    assert!(got.contains("3시"), "민지도 셋이 함께 정한 3시는 안다: {got}");
}

#[tokio::test]
async fn group_before_the_call_gets_no_time_and_no_gift() {
    let db = setup().await;
    until_yuna(&db).await;
    let got = recalled(&db, GROUP, "서점 약속 몇 시였지?").await;
    assert!(!got.contains("5시") && !got.contains("선물"), "단톡에 비밀 없음: {got}");
    assert!(!got.contains("3시"), "서로 다르게 알고 있으니 시각을 단정하지 않는다: {got}");
}

#[tokio::test]
#[ignore = "v1: 단톡은 actor가 없어 지식 구간도 연결도 없음"]
async fn group_after_the_call_agrees_on_five_without_the_reason() {
    let db = setup().await;
    until_yuna(&db).await;
    tell_minji(&db).await;
    let got = recalled(&db, GROUP, "서점 약속 몇 시였지?").await;
    assert!(got.contains("5시"), "셋이 모두 5시를 안다: {got}");
    assert!(!got.contains("선물"), "이유는 유나와 나만 안다: {got}");
}

#[tokio::test]
async fn story_scene_with_both_leaks_neither_gift_nor_stale_three() {
    let db = setup().await;
    until_yuna(&db).await;
    let got = recalled(&db, STORY, "서점 약속 몇 시였지?").await;
    assert!(!got.contains("선물"), "민지가 함께 있는 본문에 선물 이유 없음: {got}");
}

#[tokio::test]
#[ignore = "v1: 출연진 문자방 기억이 본문 회상 후보에 없음"]
async fn a_month_later_the_story_recalls_the_knock_from_the_sms() {
    let db = setup().await;
    until_yuna(&db).await;
    for i in 0..300 {
        say(
            &db,
            STORY,
            &format!("f{i}"),
            10 + i,
            if i % 2 == 0 { "user" } else { "assistant" },
            "날씨 이야기를 했다.",
        )
        .await;
    }
    let got = recalled(&db, STORY, "한 달 뒤, 나는 서점 앞에 섰다.").await;
    assert!(got.contains("두 번"), "유나와 둘이 서점에 돌아오면 문자로 한 부탁을 떠올린다: {got}");
}

#[tokio::test]
#[ignore = "v1: 만남 전환은 최근 12개 메시지만 싣는다"]
async fn meeting_from_the_sms_carries_the_knock_after_a_long_chat() {
    let db = setup().await;
    until_yuna(&db).await;
    for i in 0..300 {
        say(
            &db,
            YUNA,
            &format!("p{i}"),
            10 + i,
            if i % 2 == 0 { "user" } else { "assistant" },
            "오늘 뭐 먹었어?",
        )
        .await;
    }
    let room = crate::db::conversation::get_conversation(&db, YUNA).await.unwrap();
    let block = super::link::block_for(
        &db,
        &room,
        super::scene::MEETING_RECENT,
        super::scene::MEETING_BUDGET,
        false,
        None,
        &crate::service::app_prompts::PresetPrompts::default(),
    )
    .await
    .unwrap()
    .map(|b| b.text)
    .unwrap_or_default();
    assert!(block.contains("두 번"), "만나러 가는 장면에 부탁이 실린다: {block}");
}

#[tokio::test]
#[ignore = "v1: Mode::for_room이 memoryOff면 장면 전환을 끈다"]
async fn transition_context_survives_memory_off() {
    let db = setup().await;
    sqlx::query("UPDATE conversations SET meta=json_set(meta,'$.memoryOff',json('true')) WHERE id=?")
        .bind(YUNA)
        .execute(&db)
        .await
        .unwrap();
    let room = crate::db::conversation::get_conversation(&db, YUNA).await.unwrap();
    assert!(super::scene::Mode::for_room(&room).is_some(), "장기 기억을 꺼도 장면 전환은 동작한다");
}
