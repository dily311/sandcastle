use std::cell::RefCell;

use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::service::{
    app_prompts::{self, NO_PRESET},
    chat::link::{self, link},
};
use crate::{db::conversation as conv, models::conversation::ConversationInput};

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('t', 'T', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn new_conv(pool: &SqlitePool, mode: &str) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: None,
            title: "x".into(),
            character_id: "t".into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: mode.into(),
            meta: None,
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn get(pool: &SqlitePool, id: &str) -> Conversation {
    conv::get_conversation(pool, id).await.unwrap()
}

/// 분 단위 시각 (seq분)
fn at(seq: i64) -> i64 {
    1_800_000_000_000 + seq * 60_000
}

async fn say(pool: &SqlitePool, conv_id: &str, seq: i64, role: &str, content: &str, meta: Option<serde_json::Value>) {
    conv::insert_message_at(
        pool,
        crate::models::conversation::MessageInput {
            conversation_id: conv_id.into(),
            seq,
            role: role.into(),
            name: None,
            content: content.into(),
            character_id: None,
            meta,
        },
        at(seq),
    )
    .await
    .unwrap();
}

/// 가짜 공급자: 받은 지시를 적어 두고 정해진 글을 돌려준다
async fn run(pool: &SqlitePool, from: &str, to: &str, now: i64, reply: Result<String>, seen: &RefCell<Vec<String>>) -> Result<Option<Handoff>> {
    let (f, t) = (get(pool, from).await, get(pool, to).await);
    summarize(pool, &f, &t, &NO_PRESET, now, |instruction| {
        seen.borrow_mut().push(instruction);
        async move { reply }
    })
    .await
}

#[tokio::test]
async fn summary_goes_to_the_other_side_and_marks_when_we_left() {
    let pool = pool().await;
    let chat = new_conv(&pool, "chat").await;
    let phone = new_conv(&pool, "phone").await;
    link(&pool, &chat, &phone).await.unwrap();
    say(&pool, &chat, 1, "user", "역 앞에서 헤어지자", None).await;
    say(&pool, &chat, 2, "assistant", "응, 도착하면 문자할게", None).await;

    let seen = RefCell::new(vec![]);
    let h = run(&pool, &chat, &phone, at(3), Ok("They parted at the station.".into()), &seen)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        h,
        Handoff {
            text: "They parted at the station.".into(),
            from: "chat".into(),
            at: at(3)
        }
    );
    // 지시: 폰으로 넘어감 + 범위의 첫 메시지
    let ins = seen.borrow()[0].clone();
    assert!(ins.contains("text messages on the phone") && ins.contains("역 앞에서 헤어지자"), "{ins}");

    assert_eq!(handoff_of(get(&pool, &phone).await.meta.as_ref()), Some(h));
    assert_eq!(get(&pool, &chat).await.meta.unwrap()[SWITCHED_KEY], json!(at(3)));
    // 연결 글 맨 앞에 요약 한 줄 (폰 쪽이 받음)
    let p = link::prompt_for(&pool, &get(&pool, &phone).await, 10, 2000, false, false, &NO_PRESET)
        .await
        .unwrap()
        .unwrap();
    let text = p.block.unwrap().text;
    assert!(
        text.starts_with("[What just happened in person, right before this] They parted at the station.\n"),
        "{text}"
    );
    assert!(text.contains("응, 도착하면 문자할게"));
    // 일반 대화 쪽은 받은 요약이 없으므로 줄이 없다
    let back = link::prompt_for(&pool, &get(&pool, &chat).await, 10, 2000, false, false, &NO_PRESET)
        .await
        .unwrap();
    assert!(back.and_then(|p| p.block).is_none_or(|b| !b.text.contains("What just happened")));
}

#[tokio::test]
async fn range_starts_after_the_last_arrival_or_departure() {
    let pool = pool().await;
    let chat = new_conv(&pool, "chat").await;
    let phone = new_conv(&pool, "phone").await;
    link(&pool, &chat, &phone).await.unwrap();
    say(&pool, &chat, 1, "user", "옛날 일", None).await;
    let seen = RefCell::new(vec![]);
    run(&pool, &chat, &phone, at(2), Ok("A".into()), &seen).await.unwrap();

    // 폰에서 이야기하고 돌아감: 범위는 폰으로 넘어온 뒤부터
    say(&pool, &phone, 3, "user", "잘 도착했어?", None).await;
    say(&pool, &phone, 4, "assistant", "응!", Some(json!({ "info": { "peek": true } }))).await;
    run(&pool, &phone, &chat, at(5), Ok("B".into()), &seen).await.unwrap();
    assert!(seen.borrow()[1].contains("잘 도착했어?") && seen.borrow()[1].contains("back to meeting in person"));
    assert_eq!(handoff_of(get(&pool, &chat).await.meta.as_ref()).unwrap().from, "phone");

    // 일반 대화로 돌아온 뒤 새 대화: 옛날 일이 아니라 돌아온 뒤부터
    say(&pool, &chat, 6, "user", "다시 만났네", None).await;
    run(&pool, &chat, &phone, at(7), Ok("C".into()), &seen).await.unwrap();
    assert!(seen.borrow()[2].contains("다시 만났네") && !seen.borrow()[2].contains("옛날 일"));
}

#[tokio::test]
async fn nothing_new_means_no_call_and_failure_writes_nothing() {
    let pool = pool().await;
    let chat = new_conv(&pool, "chat").await;
    let phone = new_conv(&pool, "phone").await;
    link(&pool, &chat, &phone).await.unwrap();
    let seen = RefCell::new(vec![]);
    // 대화가 없으면 부르지 않고 떠난 시각만
    assert_eq!(run(&pool, &chat, &phone, at(1), Ok("X".into()), &seen).await.unwrap(), None);
    assert!(seen.borrow().is_empty());
    assert_eq!(get(&pool, &chat).await.meta.unwrap()[SWITCHED_KEY], json!(at(1)));

    // 실패·빈 글: 요약도 떠난 시각도 바꾸지 않음
    say(&pool, &chat, 2, "user", "안녕", None).await;
    assert!(run(&pool, &chat, &phone, at(3), Err(AppError::validation("down", None)), &seen).await.is_err());
    assert!(run(&pool, &chat, &phone, at(3), Ok("  ".into()), &seen).await.is_err());
    assert_eq!(handoff_of(get(&pool, &phone).await.meta.as_ref()), None);
    assert_eq!(get(&pool, &chat).await.meta.unwrap()[SWITCHED_KEY], json!(at(1)));
}

#[test]
fn offer_tag_is_taken_off_in_any_form() {
    assert_eq!(take_offer("그럼 이따 문자할게!\n<switch/>"), ("그럼 이따 문자할게!".into(), true));
    assert_eq!(take_offer("응 <SWITCH /> 끝"), ("응  끝".into(), true));
    assert_eq!(take_offer("<switch></switch>안녕"), ("안녕".into(), true));
    assert_eq!(take_offer("a < b, <i>em</i>"), ("a < b, <i>em</i>".into(), false));
    assert_eq!(take_offer("no tag"), ("no tag".into(), false));
}

#[test]
fn offer_rule_names_where_the_story_goes() {
    assert!(app_prompts::switch_offer("phone", &NO_PRESET).contains("to text messages on the phone"));
    assert!(app_prompts::switch_offer("chat", &NO_PRESET).contains("meeting in person"));
}

#[tokio::test]
async fn edit_and_clear_handoff() {
    let pool = pool().await;
    let chat = new_conv(&pool, "chat").await;
    let phone = new_conv(&pool, "phone").await;
    link(&pool, &chat, &phone).await.unwrap();
    say(&pool, &chat, 1, "user", "안녕", None).await;
    run(&pool, &chat, &phone, at(2), Ok("원래".into()), &RefCell::new(vec![])).await.unwrap();

    edit_handoff(&pool, &get(&pool, &phone).await, " 고침 ").await.unwrap();
    let h = handoff_of(get(&pool, &phone).await.meta.as_ref()).unwrap();
    assert_eq!((h.text.as_str(), h.at), ("고침", at(2)));
    edit_handoff(&pool, &get(&pool, &phone).await, "").await.unwrap();
    let meta = get(&pool, &phone).await.meta.unwrap();
    assert!(meta.get(HANDOFF_KEY).is_none() && meta.get("phoneLink").is_some(), "{meta}");
}
