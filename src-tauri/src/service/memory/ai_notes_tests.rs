//! AI 메모 (M49) 시험: 태그 떼기, 정리·걸러내기, 살아 있는 메모 모으기
use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::{
    db::{chat_ui as ui, conversation as conv},
    models::conversation::{ConversationInput, MessageInput},
};

fn raw(kind: &str, key: &str, text: &str) -> RawNote {
    RawNote {
        kind: Some(kind.into()),
        key: Some(key.into()),
        text: text.into(),
        done: false,
    }
}

fn live(kind: NoteKind, key: &str, text: &str, seq: i64) -> LiveNote {
    LiveNote {
        kind,
        key: key.into(),
        text: text.into(),
        message_id: Some(format!("m{seq}")),
        manual_id: None,
        seq: Some(seq),
        at: seq,
    }
}

#[test]
fn takes_tags_at_the_end_and_cleans_blank_lines() {
    let (body, notes) = take_tags("미나가 고개를 끄덕였다.\n\n<note kind=\"goal\" key=\"find-sister\">축제 전에 언니 찾기</note>\n");
    assert_eq!(body, "미나가 고개를 끄덕였다.");
    assert_eq!(
        notes,
        vec![RawNote {
            kind: Some("goal".into()),
            key: Some("find-sister".into()),
            text: "축제 전에 언니 찾기".into(),
            done: false
        }]
    );
}

#[test]
fn reads_attributes_in_any_order_case_and_quotes() {
    let (body, notes) = take_tags("A<NOTE key='spec-format' KIND=rule>번호 목록</Note> B");
    assert_eq!(body, "A B");
    assert_eq!(notes[0].kind.as_deref(), Some("rule"));
    assert_eq!(notes[0].key.as_deref(), Some("spec-format"));
    assert_eq!(notes[0].text, "번호 목록");
}

#[test]
fn self_closing_done() {
    let (body, notes) = take_tags("끝.\n<note key=\"find-sister\" done/>");
    assert_eq!(body, "끝.");
    assert!(notes[0].done);
    assert_eq!(notes[0].text, "");
    let (_, notes) = take_tags("<note key=\"x\" done=\"false\"/>");
    assert!(!notes[0].done);
}

#[test]
fn keeps_notes_inside_code() {
    let text = "예시:\n```xml\n<note kind=\"rule\" key=\"a\">x</note>\n```\n인라인 `<note>` 도 그대로";
    let (body, notes) = take_tags(text);
    assert_eq!(body, text);
    assert!(notes.is_empty());
    // 코드 밖의 것만 뗀다
    let (body, notes) = take_tags("```\n<note kind=\"turn\">a</note>\n```\n본문<note kind=\"turn\" key=\"b\">진짜</note>");
    assert_eq!(body, "```\n<note kind=\"turn\">a</note>\n```\n본문");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text, "진짜");
}

#[test]
fn ignores_words_that_only_start_like_note() {
    let text = "<notebook>은 태그가 아님 <notes> 도";
    assert_eq!(take_tags(text), (text.to_string(), vec![]));
}

#[test]
fn drops_unclosed_note_and_what_follows() {
    let (body, notes) = take_tags("본문\n<note kind=\"turn\" key=\"x\">잘린 메");
    assert_eq!(body, "본문");
    assert!(notes.is_empty());
    let (body, _) = take_tags("본문 <note kind=\"turn\" key=\"잘린");
    assert_eq!(body, "본문");
}

#[test]
fn long_korean_key_fits_open_tag() {
    let key = "스펙-작성-규칙-변경-그리고-더-긴-키-이름";
    let (body, notes) = take_tags(&format!("본문<note kind=\"rule\" key=\"{key}\">규칙</note>"));
    assert_eq!(body, "본문");
    assert_eq!(normalize_key(notes[0].key.as_deref().unwrap()), key);
}

#[test]
fn normalizes_keys() {
    assert_eq!(normalize_key("  Spec Format!! "), "spec-format");
    assert_eq!(normalize_key("a  -  b"), "a-b");
    assert_eq!(normalize_key(&"k".repeat(80)).chars().count(), MAX_KEY_CHARS);
}

#[test]
fn filter_limits_and_rejects_bad_notes() {
    let raws = vec![raw("goal", "a", "하나"), raw("mood", "b", "둘"), raw("rule", "c", "셋")];
    let (kept, dropped) = filter(&raws, &[], true);
    assert_eq!(kept.len(), 1);
    assert_eq!(dropped.iter().map(|d| d.reason.as_str()).collect::<Vec<_>>(), vec!["bad_kind", "limit"]);
    let (kept, dropped) = filter(&[raw("goal", "", "키 없음"), raw("turn", "x", "  ")], &[], true);
    assert!(kept.is_empty());
    assert_eq!(dropped.iter().map(|d| d.reason.as_str()).collect::<Vec<_>>(), vec!["no_key", "empty"]);
}

#[test]
fn filter_drops_repeats_and_near_duplicates_under_another_key() {
    let now = vec![live(
        NoteKind::Rule,
        "spec-format",
        "Write specs as numbered lists with acceptance criteria.",
        1,
    )];
    let (kept, dropped) = filter(
        &[raw("rule", "spec-format", "write specs as numbered lists  with acceptance criteria.")],
        &now,
        true,
    );
    assert!(kept.is_empty());
    assert_eq!(dropped[0].reason, "repeat");
    let (kept, dropped) = filter(
        &[raw("rule", "output-style", "Write specs as numbered lists with acceptance criteria!")],
        &now,
        true,
    );
    assert!(kept.is_empty());
    assert_eq!(dropped[0].reason, "duplicate");
    // 같은 키로 글을 바꾸면 갱신
    let (kept, _) = filter(&[raw("rule", "spec-format", "Write specs as tables.")], &now, true);
    assert_eq!(kept.len(), 1);
}

#[test]
fn filter_turn_gap_and_one_turn_per_reply() {
    let (kept, dropped) = filter(&[raw("turn", "a", "배신당함")], &[], false);
    assert!(kept.is_empty());
    assert_eq!(dropped[0].reason, "too_soon");
    let (kept, dropped) = filter(&[raw("turn", "a", "배신당함"), raw("turn", "b", "도망침")], &[], true);
    assert_eq!(kept.len(), 1);
    assert_eq!(dropped[0].reason, "too_soon");
    // goal·rule에는 간격이 없다
    let (kept, _) = filter(&[raw("goal", "a", "탈출")], &[], false);
    assert_eq!(kept.len(), 1);
}

#[test]
fn filter_done_needs_a_live_goal_or_rule() {
    let done = RawNote {
        kind: None,
        key: Some("find-sister".into()),
        text: String::new(),
        done: true,
    };
    let (_, dropped) = filter(std::slice::from_ref(&done), &[], true);
    assert_eq!(dropped[0].reason, "unknown_key");
    let now = vec![live(NoteKind::Goal, "find-sister", "언니 찾기", 1)];
    let (kept, _) = filter(&[done], &now, true);
    assert!(kept[0].done);
}

#[test]
fn apply_replaces_goals_by_key_and_stacks_turns() {
    let mut l = vec![];
    let n = |kind, key: &str, text: &str| Note {
        kind: Some(kind),
        key: key.into(),
        text: text.into(),
        done: false,
    };
    apply(&mut l, &n(NoteKind::Goal, "g", "첫 목표"), Some("m1"), None, Some(1), 1);
    apply(&mut l, &n(NoteKind::Turn, "motive", "첫 전환"), Some("m1"), None, Some(1), 1);
    apply(&mut l, &n(NoteKind::Goal, "g", "바뀐 목표"), Some("m2"), None, Some(2), 2);
    apply(&mut l, &n(NoteKind::Turn, "motive", "둘째 전환"), Some("m2"), None, Some(2), 2);
    assert_eq!(
        l.iter().filter(|x| x.kind == NoteKind::Goal).map(|x| x.text.as_str()).collect::<Vec<_>>(),
        vec!["바뀐 목표"]
    );
    assert_eq!(l.iter().filter(|x| x.kind == NoteKind::Turn).count(), 2, "turn은 같은 키여도 쌓인다");
    apply(
        &mut l,
        &Note {
            kind: None,
            key: "g".into(),
            text: String::new(),
            done: true,
        },
        Some("m3"),
        None,
        Some(3),
        3,
    );
    assert!(l.iter().all(|x| x.kind == NoteKind::Turn));
}

async fn pool() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', 'Aria', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn new_conv(pool: &sqlx::SqlitePool, meta: Option<serde_json::Value>) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: None,
            title: "본편".into(),
            character_id: "c1".into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: "chat".into(),
            meta,
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn push(pool: &sqlx::SqlitePool, conv_id: &str, role: &str, meta: Option<serde_json::Value>) -> crate::models::conversation::Message {
    ui::push_message(
        pool,
        MessageInput {
            conversation_id: conv_id.into(),
            seq: 0,
            role: role.into(),
            name: None,
            content: "글".into(),
            character_id: None,
            meta,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn collect_follows_visible_messages_and_manual_notes() {
    let pool = pool().await;
    let manual = json!({ "manualNotes": [{ "id": "u1", "kind": "rule", "key": "tone", "text": "반말", "createdAt": 0 }] });
    let id = new_conv(&pool, Some(manual)).await;
    push(&pool, &id, "user", None).await;
    let a1 = push(
        &pool,
        &id,
        "assistant",
        Some(json!({ "memoryNotes": [
        { "kind": "goal", "key": "find-sister", "text": "언니 찾기" },
        { "kind": "turn", "key": "inn", "text": "여관 주인이 배신" }
    ] })),
    )
    .await;
    push(&pool, &id, "user", None).await;
    push(
        &pool,
        &id,
        "assistant",
        Some(json!({ "hidden": true, "memoryNotes": [{ "kind": "rule", "key": "x", "text": "숨긴 메시지" }] })),
    )
    .await;
    let a3 = push(
        &pool,
        &id,
        "assistant",
        Some(json!({ "memoryNotes": [{ "key": "find-sister", "done": true }] })),
    )
    .await;

    let c = conv::get_conversation(&pool, &id).await.unwrap();
    let l = collect(&pool, &c, None).await.unwrap();
    let keys: Vec<&str> = l.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, vec!["tone", "inn"], "직접 쓴 메모 + turn, 끝낸 goal·숨긴 메시지는 빠짐");
    assert_eq!(l[1].message_id.as_deref(), Some(a1.id.as_str()));

    // 끝낸 메시지를 빼면 goal이 살아 있다 (다시 생성 중인 답변)
    let l = collect(&pool, &c, Some(&a3.id)).await.unwrap();
    assert!(l.iter().any(|n| n.key == "find-sister"));

    // turn 간격: 마지막 turn 뒤 사용자 메시지 1개
    assert!(!turn_gap_ok(&pool, &id, &l).await);
    push(&pool, &id, "user", None).await;
    push(&pool, &id, "user", None).await;
    assert!(turn_gap_ok(&pool, &id, &l).await);
}

#[test]
fn block_shows_kind_and_key_in_goal_rule_turn_order() {
    let l = vec![
        live(NoteKind::Turn, "inn", "여관 주인이 배신", 1),
        live(NoteKind::Rule, "spec-format", "번호 목록으로", 2),
        live(NoteKind::Goal, "find-sister", "언니 찾기", 3),
    ];
    let b = block(&l, &crate::service::app_prompts::PresetPrompts::default()).unwrap();
    let lines: Vec<&str> = b.lines().skip(1).collect();
    assert_eq!(
        lines,
        vec![
            "- [goal|find-sister] 언니 찾기",
            "- [rule|spec-format] 번호 목록으로",
            "- [turn|inn] 여관 주인이 배신"
        ]
    );
    assert!(block(&[], &crate::service::app_prompts::PresetPrompts::default()).is_none());
}

#[test]
fn block_caps_goals_and_rules_and_keeps_room_for_turns() {
    use crate::service::prompt::token::count_tokens;
    let long = "a long standing rule about how to write things properly ".repeat(3);
    let mut l: Vec<LiveNote> = (0..40).map(|i| live(NoteKind::Rule, &format!("r{i}"), &format!("{long}{i}"), i)).collect();
    l.extend((40..44).map(|i| live(NoteKind::Turn, &format!("t{i}"), &format!("turning point number {i}"), i)));
    let (picked, left_out) = pick_for_block(&l);
    let state_tokens: usize = picked.iter().filter(|n| n.kind != NoteKind::Turn).map(|n| count_tokens(&line(n))).sum();
    assert!(state_tokens <= STATE_TOKENS);
    assert_eq!(picked.iter().filter(|n| n.kind == NoteKind::Turn).count(), 4, "turn 몫이 남는다");
    assert!(left_out > 0);
    // 최신 rule이 남는다
    assert!(picked.iter().any(|n| n.key == "r39"));
    assert!(!picked.iter().any(|n| n.key == "r0"));
    let b = block(&l, &crate::service::app_prompts::PresetPrompts::default()).unwrap();
    assert!(b.ends_with("older notes not shown)"));
    assert!(count_tokens(&b) <= BLOCK_TOKENS + 60);
}

#[test]
fn edit_in_meta_changes_top_level_and_current_swipe() {
    let notes = json!([{ "kind": "goal", "key": "g", "text": "옛 목표" }, { "kind": "turn", "key": "t", "text": "전환" }]);
    let mut meta = json!({ "memoryNotes": notes, "swipeId": 1, "swipes": [{ "meta": {} }, { "meta": { "memoryNotes": notes } }] });
    assert!(edit_in_meta(&mut meta, NoteKind::Goal, "g", Some("  새   목표 ")));
    assert_eq!(meta["memoryNotes"][0]["text"], "새 목표");
    assert_eq!(meta["swipes"][1]["meta"]["memoryNotes"][0]["text"], "새 목표");
    assert!(edit_in_meta(&mut meta, NoteKind::Turn, "t", None));
    assert_eq!(meta["memoryNotes"].as_array().unwrap().len(), 1);
    assert_eq!(meta["swipes"][1]["meta"]["memoryNotes"].as_array().unwrap().len(), 1);
    assert!(!edit_in_meta(&mut meta, NoteKind::Rule, "없음", None));
}

#[test]
fn new_manual_needs_key_for_goal_and_rule() {
    assert!(new_manual(NoteKind::Rule, "", "반말", 1).is_err());
    let m = new_manual(NoteKind::Rule, "Tone Rule", "반말로", 1).unwrap();
    assert_eq!((m.key.as_str(), m.text.as_str()), ("tone-rule", "반말로"));
    assert_eq!(new_manual(NoteKind::Turn, "", "사건", 1).unwrap().key, "turn");
}

#[tokio::test]
async fn enabled_only_for_regular_chats_with_both_switches() {
    let pool = pool().await;
    let on = conv::get_conversation(&pool, &new_conv(&pool, None).await).await.unwrap();
    assert!(enabled_with(true, true, &on));
    assert!(!enabled_with(false, true, &on), "메모리 플러그인 꺼짐");
    assert!(!enabled_with(true, false, &on), "AI 메모 설정 꺼짐");
    let off_here = conv::get_conversation(&pool, &new_conv(&pool, Some(json!({ "memoryNotesOff": true }))).await)
        .await
        .unwrap();
    assert!(!enabled_with(true, true, &off_here), "이 대화만 끔");
    let mem_off = conv::get_conversation(&pool, &new_conv(&pool, Some(json!({ "memoryOff": true }))).await)
        .await
        .unwrap();
    assert!(!enabled_with(true, true, &mem_off), "메모리 제외 대화");
    let mut phone = conv::get_conversation(&pool, &on.id).await.unwrap();
    phone.mode = "phone".into();
    assert!(!enabled_with(true, true, &phone), "폰 대화");
}
