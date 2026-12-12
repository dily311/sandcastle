use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::service::app_prompts::{self, NO_PRESET};
use crate::{db::conversation as conv, models::conversation::ConversationInput};

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    for (id, name) in [("t", "T"), ("u", "U")] {
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES (?, ?, 0, 0)")
            .bind(id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool
}

async fn new_conv(pool: &SqlitePool, character: &str, mode: &str, meta: Option<serde_json::Value>) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: None,
            title: "x".into(),
            character_id: character.into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: mode.into(),
            meta,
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

/// 대화방에 딸린 폰 대화
async fn hosted(pool: &SqlitePool, character: &str, host: &str) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: Some(host.into()),
            title: "p".into(),
            character_id: character.into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: "phone".into(),
            meta: None,
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id
}

/// 이어진 첫 대화 쪽 글 (이어진 대화가 없으면 None)
async fn blk(pool: &SqlitePool, c: &Conversation, recent: u32, budget: usize, summary: bool) -> Option<LinkBlock> {
    let o = related(pool, c).await.unwrap().into_iter().next()?;
    block_for(pool, &o, recent, budget, summary, None, &NO_PRESET).await.unwrap()
}

async fn related_of(pool: &SqlitePool, id: &str) -> Vec<String> {
    related(pool, &get(pool, id).await).await.unwrap().into_iter().map(|c| c.id).collect()
}

/// 대화방 폰은 호스트와, 호스트는 딸린 폰들과 저절로 이어진다. 전역 폰은 어디와도 이어지지 않는다
#[tokio::test]
async fn room_phones_and_host_are_linked_automatically() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let other_chat = new_conv(&pool, "t", "chat", None).await;
    let p1 = hosted(&pool, "t", &chat).await;
    let p2 = hosted(&pool, "u", &chat).await;
    let global = new_conv(&pool, "t", "phone", None).await;

    assert_eq!(related_of(&pool, &p1).await, vec![chat.clone()]);
    assert!(related_of(&pool, &p2).await.is_empty());
    assert_eq!(related_of(&pool, &chat).await, vec![p1.clone()]);
    assert!(related_of(&pool, &global).await.is_empty(), "전역 폰은 일반 대화와 나뉜다");
    assert!(related_of(&pool, &other_chat).await.is_empty(), "다른 대화방의 폰은 섞이지 않는다");
    assert_eq!(related_ids(&pool, &p1).await, vec![chat.clone()]);

    // 호스트를 지우면 폰도 지워져 이어진 것이 없다
    sqlx::query("DELETE FROM conversations WHERE id = ?").bind(&chat).execute(&pool).await.unwrap();
    assert!(related_ids(&pool, &p1).await.is_empty());
}

/// 같은 타임라인에서도 다른 인물의 비공개 문자는 공유하지 않는다
#[tokio::test]
async fn host_only_gets_text_from_its_participant() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let p1 = hosted(&pool, "t", &chat).await;
    let p2 = hosted(&pool, "u", &chat).await;
    hosted(&pool, "u", &chat).await;
    say(&pool, &p1, 1, "assistant", "T의 문자", None).await;
    say(&pool, &p2, 1, "assistant", "U의 문자", None).await;
    let p = prompt_for(&pool, &get(&pool, &chat).await, 10, 10_000, false, false, &NO_PRESET)
        .await
        .unwrap()
        .unwrap();
    let text = p.block.unwrap().text;
    assert!(text.contains("T: T의 문자") && !text.contains("U의 문자"), "{text}");
    assert_eq!(text.matches("[Phone clock now: ").count(), 1, "시각 줄은 한 번만: {text}");
    // 전역 폰은 아무것도 받지 않는다
    let global = new_conv(&pool, "t", "phone", None).await;
    say(&pool, &global, 1, "user", "hi", None).await;
    assert_eq!(
        prompt_for(&pool, &get(&pool, &global).await, 10, 10_000, false, false, &NO_PRESET)
            .await
            .unwrap(),
        None
    );
}

fn phone_stamp(seq: i64) -> String {
    chrono::DateTime::from_timestamp_millis(1_800_000_000_000 + seq * 60_000)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("[%Y-%m-%d %H:%M]")
        .to_string()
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
        1_800_000_000_000 + seq * 60_000,
    )
    .await
    .unwrap();
}

/// 5-H-2: 폰에서 정한 일이 일반 대화 쪽 글에, 일반 대화의 장면이 폰 쪽 글에 (양방향, 이름은 상대 대화에서 본 이름)
#[tokio::test]
async fn block_carries_recent_messages_both_ways() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;
    say(&pool, &phone, 1, "user", "내일 몇 시?", None).await;
    say(&pool, &phone, 2, "assistant", "내일 7시 역 앞", None).await;
    say(&pool, &phone, 3, "assistant", "안 보이는 메모", Some(json!({ "hidden": true }))).await;
    say(&pool, &chat, 1, "assistant", "*T가 문을 연다*", None).await;

    let to_chat = blk(&pool, &get(&pool, &chat).await, 10, 10_000, false).await.unwrap();
    assert_eq!(to_chat.from, "phone");
    assert!(to_chat.text.starts_with("[Linked phone chat"), "{}", to_chat.text);
    assert!(
        to_chat
            .text
            .contains(&format!("{} user: 내일 몇 시?\n{} T: 내일 7시 역 앞", phone_stamp(1), phone_stamp(2))),
        "{}",
        to_chat.text
    );
    assert!(!to_chat.text.contains("안 보이는 메모"));

    let to_phone = blk(&pool, &get(&pool, &phone).await, 10, 10_000, false).await.unwrap();
    assert_eq!(to_phone.from, "chat");
    assert!(to_phone.text.contains("T: *T가 문을 연다*"), "{}", to_phone.text);
}

/// ⓓ: 최근 N개, 예산(토큰) 안에서 최근 것부터 — 넘치면 오래된 것이 빠진다
#[tokio::test]
async fn block_keeps_the_newest_within_count_and_budget() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;
    for i in 1..=5 {
        say(&pool, &phone, i, "assistant", &format!("메시지 {i}"), None).await;
    }
    let c = get(&pool, &chat).await;

    let two = blk(&pool, &c, 2, 10_000, false).await.unwrap().text;
    assert!(
        two.contains(&format!("메시지 4\n{} T: 메시지 5", phone_stamp(5))) && !two.contains("메시지 3"),
        "{two}"
    );

    // 틀(머리말·마지막 시각 줄)이 먼저 예산을 쓴다
    let header = crate::service::prompt::token::count_tokens(&app_prompts::fill_lines(
        app_prompts::DEFAULT_PHONE_LINK_PHONE,
        &[
            ("{{link_me}}", "user"),
            ("{{link_them}}", "T"),
            ("{{link_summary}}", ""),
            ("{{link_messages}}", ""),
            ("{{link_last}}", "0000-00-00 00:00"),
            ("{{link_clock}}", ""),
        ],
    ));
    let line = crate::service::prompt::token::count_tokens(&format!("{} T: 메시지 5", phone_stamp(5)));
    let tight = blk(&pool, &c, 10, header + line, false).await.unwrap().text;
    assert!(tight.contains("메시지 5") && !tight.contains("메시지 4"), "{tight}");
    // 머리말도 안 들어가면 없음
    assert_eq!(blk(&pool, &c, 10, 1, false).await, None);
}

/// 5-H-3: 요약 플러그인이 켜졌으면 상대 쪽에 이미 만든 요약을 덧붙인다(바꾸지 않음). 꺼졌으면 없음
#[tokio::test]
async fn summary_is_appended_only_when_the_summary_plugin_is_on() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;
    say(&pool, &phone, 1, "assistant", "내일 7시 역 앞", None).await;
    crate::service::summary::save_user(&pool, &phone, "둘은 주말에 만나기로 했다").await.unwrap();
    let c = get(&pool, &chat).await;

    let off = blk(&pool, &c, 10, 10_000, false).await.unwrap().text;
    assert!(!off.contains("주말에"), "{off}");

    let on = blk(&pool, &c, 10, 10_000, true).await.unwrap().text;
    let (s, m) = (
        on.find("둘은 주말에 만나기로 했다").expect("summary"),
        on.find("T: 내일 7시 역 앞").expect("recent"),
    );
    assert!(s < m, "요약이 최근 메시지 앞: {on}");
    assert!(on.contains("[Summary of earlier events there]"));

    // 요약 쪽 대화(일반 대화)에는 요약이 없으니 원문만
    let back = blk(&pool, &get(&pool, &phone).await, 10, 10_000, true).await;
    assert_eq!(back, None, "일반 대화에 메시지·요약이 없으면 건넬 글이 없음");
}

fn clock_def() -> crate::models::conversation::VarDef {
    crate::models::conversation::VarDef {
        key: "datetime".into(),
        description: String::new(),
        kind: Default::default(),
        default_value: Some("2026-03-01 09:00".into()),
        min: None,
        max: None,
        max_step: None,
        ai_read: true,
        ai_write: true,
        triggers: vec![],
    }
}

/// 5-H-4 (ⓑ): AI 변수가 켜져 있고 `datetime`이 있으면 일반 대화의 그 값이 두 쪽의 시각, 변수가 바뀌면 폰 쪽도 따라감
#[tokio::test]
async fn both_sides_share_the_story_clock_when_ai_vars_are_on() {
    let pool = pool().await;
    conv::upsert_character_var_defs(&pool, "t", &[clock_def()]).await.unwrap();
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;

    let at = |c: Conversation| {
        let pool = pool.clone();
        async move { prompt_for(&pool, &c, 10, 10_000, false, true, &NO_PRESET).await.unwrap().unwrap().clock }
    };
    // 값이 없으면 정의의 처음 값
    assert_eq!(at(get(&pool, &chat).await).await.as_deref(), Some("2026-03-01 09:00"));
    assert_eq!(at(get(&pool, &phone).await).await.as_deref(), Some("2026-03-01 09:00"));
    // 일반 대화 AI가 <updateVar>로 바꾼 뒤 (= meta.variables) 폰 쪽 시각이 따라감
    crate::db::chat_ui::patch_conversation_meta(&pool, &chat, &json!({ "variables": { "datetime": "2026-03-02 19:30" } }))
        .await
        .unwrap();
    assert_eq!(at(get(&pool, &phone).await).await.as_deref(), Some("2026-03-02 19:30"));
    assert_eq!(at(get(&pool, &chat).await).await.as_deref(), Some("2026-03-02 19:30"));
    // 시각이 함께 맞으면 일반 대화 쪽에 폰 시각 줄을 따로 넣지 않음
    let p = prompt_for(&pool, &get(&pool, &chat).await, 10, 10_000, false, true, &NO_PRESET)
        .await
        .unwrap()
        .unwrap();
    assert!(p.block.is_none_or(|b| !b.text.contains("Phone clock")));
}

/// AI 변수가 꺼졌거나 `datetime`이 없으면: 두 쪽 모두 앱 전체 폰 시각, 일반 대화 쪽 글에 그 시각 한 줄
#[tokio::test]
async fn without_story_clock_the_chat_side_gets_the_phone_clock_line() {
    let pool = pool().await;
    conv::upsert_character_var_defs(&pool, "t", &[clock_def()]).await.unwrap();
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;

    let c = prompt_for(&pool, &get(&pool, &chat).await, 10, 10_000, false, false, &NO_PRESET)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c.clock, None);
    assert_eq!(c.scene_target.as_deref(), Some(phone.as_str()));
    let line = c.block.expect("메시지가 없어도 시각 줄은 있음").text;
    assert!(line.starts_with("[Linked phone chat") && line.contains("\n[Phone clock now: "), "{line}");
    assert!(!line.contains("[Last message") && !line.contains("[Summary"), "빈 자리표시 줄은 빠짐: {line}");
    let p = prompt_for(&pool, &get(&pool, &phone).await, 10, 10_000, false, false, &NO_PRESET)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        p,
        LinkPrompt {
            block: None,
            clock: None,
            scene_target: Some(chat.clone())
        }
    );
    // 딸린 폰이 없는 대화방은 아무것도 (시각 줄도 없음)
    let lone = new_conv(&pool, "t", "chat", None).await;
    assert_eq!(
        prompt_for(&pool, &get(&pool, &lone).await, 10, 10_000, false, false, &NO_PRESET).await.unwrap(),
        None
    );
}

/// 5-H-5 (ⓒ·⑤): 엿보기 원문은 건네지 않고, 요약이 켜졌을 때 그 턴의 요약만
#[tokio::test]
async fn peek_originals_stay_out_and_only_their_summary_goes() {
    let pool = pool().await;
    let chat = new_conv(&pool, "t", "chat", None).await;
    let phone = hosted(&pool, "t", &chat).await;
    say(&pool, &phone, 1, "user", "내가 보낸 말", None).await;
    say(&pool, &phone, 2, "assistant", "엿보기 원문 하나", Some(json!({ "info": { "peek": true } }))).await;
    say(
        &pool,
        &phone,
        3,
        "assistant",
        "엿보기 원문 둘",
        Some(json!({ "info": { "peek": true }, "peekSummary": "They agreed to meet at the station." })),
    )
    .await;
    let c = get(&pool, &chat).await;

    let off = blk(&pool, &c, 10, 10_000, false).await.unwrap().text;
    assert!(
        off.contains("내가 보낸 말") && !off.contains("엿보기 원문") && !off.contains("station"),
        "{off}"
    );
    let on = blk(&pool, &c, 10, 10_000, true).await.unwrap().text;
    assert!(!on.contains("엿보기 원문"), "{on}");
    assert!(on.contains("[Summary of a chat they had: They agreed to meet at the station.]"), "{on}");
}
