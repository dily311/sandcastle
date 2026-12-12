//! AI 메모 (M49) 시험: 정리·걸러내기, 살아 있는 메모 모으기, 블록 순서·예산, 고치기·고정·분기 (태그 읽기는 `note_scanner` 시험)
use std::collections::HashSet;

use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::{
    db::{chat_ui as ui, conversation as conv},
    models::conversation::{ConversationInput, MessageInput},
    service::app_prompts::PresetPrompts,
};

fn raw(kind: &str, key: &str, text: &str) -> RawNote {
    RawNote {
        kind: Some(kind.into()),
        key: Some(key.into()),
        text: text.into(),
        ..RawNote::default()
    }
}

fn done(kind: Option<&str>, key: &str, reason: &str) -> RawNote {
    RawNote {
        kind: kind.map(str::to_string),
        key: Some(key.into()),
        done: Some(reason.into()),
        ..RawNote::default()
    }
}

fn note(kind: NoteKind, key: &str, text: &str, at: i64) -> Note {
    Note {
        id: format!("{}-{key}-{at}", kind.as_str()),
        kind,
        key: key.into(),
        text: text.into(),
        source: NoteSource::Ai,
        created_at: at,
        updated_at: at,
        done: None,
        into: None,
        anchor_seq: None,
        edited: false,
    }
}

fn live(kind: NoteKind, key: &str, text: &str, seq: i64) -> LiveNote {
    LiveNote {
        note: note(kind, key, text, seq),
        message_id: Some(format!("m{seq}")),
        seq: Some(seq),
        order: None,
        pinned: false,
    }
}

fn book_of(notes: &[LiveNote]) -> Notebook {
    Notebook {
        live: notes.to_vec(),
        ended: vec![],
    }
}

fn none() -> HashSet<String> {
    HashSet::new()
}

#[test]
fn normalizes_keys_to_ascii() {
    assert_eq!(normalize_key("  Find Sister!! "), "find-sister");
    assert_eq!(normalize_key("spec_format--v2"), "spec-format-v2");
    assert_eq!(normalize_key("언니-찾기"), "");
    assert_eq!(normalize_key(&"a".repeat(80)).len(), MAX_KEY_CHARS);
}

#[test]
fn english_only_but_names_are_fine() {
    assert!(is_english("Mina wants to find her sister."));
    assert!(is_english("민지 trusts the innkeeper no more."));
    assert!(!is_english("미나는 언니를 찾고 싶어 한다."));
    let (kept, dropped) = filter(&[raw("goal", "g", "언니를 찾는다")], &Notebook::default(), 1);
    assert!(kept.is_empty());
    assert_eq!(dropped[0].reason, "not_english");
}

#[test]
fn filter_gives_ids_times_and_limits() {
    let raws = vec![
        raw("goal", "find-sister", "Find the sister."),
        raw("rule", "tone", "Speak casually."),
        raw("rule", "extra", "Third note."),
    ];
    let (kept, dropped) = filter(&raws, &Notebook::default(), 42);
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|n| !n.id.is_empty() && n.created_at == 42 && n.source == NoteSource::Ai));
    assert_ne!(kept[0].id, kept[1].id);
    assert_eq!(dropped[0].reason, "limit");
    let (_, d) = filter(&[raw("plan", "k", "x"), raw("goal", "", "no key")], &Notebook::default(), 1);
    assert_eq!(d.iter().map(|d| d.reason.as_str()).collect::<Vec<_>>(), vec!["bad_kind", "no_key"]);
}

#[test]
fn kind_and_key_together_are_the_identity() {
    let b = book_of(&[live(NoteKind::Goal, "tone", "Keep a calm tone in the story.", 1)]);
    // 같은 키라도 rule은 다른 메모
    let (kept, _) = filter(&[raw("rule", "tone", "Keep a calm tone in the story.")], &b, 2);
    assert_eq!(kept.len(), 1, "다른 종류는 반복이 아님");
    let (_, d) = filter(&[raw("goal", "tone", "keep a calm  tone in the story.")], &b, 2);
    assert_eq!(d[0].reason, "repeat");
    // done의 kind가 없으면 그 키가 하나뿐일 때만
    let (kept, _) = filter(&[done(None, "tone", "completed")], &b, 2);
    assert_eq!(kept[0].kind, NoteKind::Goal);
    let two = book_of(&[live(NoteKind::Goal, "tone", "a b c", 1), live(NoteKind::Rule, "tone", "d e f", 2)]);
    let (_, d) = filter(&[done(None, "tone", "")], &two, 3);
    assert_eq!(d[0].reason, "no_kind");
    let (_, d) = filter(&[done(Some("rule"), "missing", "")], &two, 3);
    assert_eq!(d[0].reason, "unknown_key");
}

#[test]
fn done_records_reason_and_into() {
    let b = book_of(&[
        live(NoteKind::Goal, "find-sister", "Find the sister.", 1),
        live(NoteKind::Goal, "rescue", "Rescue everyone.", 2),
    ]);
    let (kept, _) = filter(&[done(Some("goal"), "find-sister", "merged")], &b, 3);
    assert_eq!(kept[0].done, Some(EndReason::Merged));
    let r = RawNote {
        into: Some("Rescue".into()),
        ..done(Some("goal"), "find-sister", "merged")
    };
    let (kept, _) = filter(&[r], &b, 3);
    assert_eq!(kept[0].into.as_deref(), Some("rescue"));
    let mut book = b.clone();
    book.apply(&kept[0], Some("m3"), Some(3), None, &none());
    assert_eq!(book.live.len(), 1);
    assert_eq!(book.ended[0].reason, EndReason::Merged);
    assert_eq!(book.ended[0].note.text, "Find the sister.");
    assert_eq!(EndReason::parse(""), EndReason::Completed);
    assert_eq!(EndReason::parse("whatever"), EndReason::Other);
}

#[test]
fn turns_are_limited_by_event_not_by_message_gap() {
    let b = book_of(&[live(NoteKind::Turn, "inn-betrayal", "The innkeeper sold them out.", 1)]);
    let (_, d) = filter(&[raw("turn", "inn-betrayal", "The innkeeper betrayed them again.")], &b, 2);
    assert_eq!(d[0].reason, "repeat_event");
    let (kept, d) = filter(
        &[raw("turn", "storm", "A storm hit the harbor."), raw("turn", "fire", "The inn burned down.")],
        &b,
        2,
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(d[0].reason, "one_turn");
    // 키를 빠뜨린 turn은 글에서 키를 만든다
    let (kept, _) = filter(&[raw("turn", "", "Mina left the village at dawn.")], &Notebook::default(), 1);
    assert_eq!(kept[0].key, "mina-left-the-village-at");
}

#[test]
fn similar_notes_are_kept_not_dropped() {
    let b = book_of(&[live(NoteKind::Goal, "find-sister", "Mina must find her missing sister.", 1)]);
    let (kept, dropped) = filter(&[raw("goal", "search-sister", "Mina must find her lost sister.")], &b, 2);
    assert_eq!(kept.len(), 1);
    assert!(dropped.is_empty());
    assert!(similarity("Mina must find her missing sister.", "Mina must find her lost sister.") >= SIMILAR);
    assert!(similarity("Find the sister.", "Write specs as numbered lists.") < SIMILAR);
}

#[test]
fn pinned_note_can_still_be_closed_and_pin_follows_identity() {
    let b = book_of(&[live(NoteKind::Goal, "find-sister", "Find the sister.", 1)]);
    let pins: HashSet<String> = ["goal:find-sister".to_string()].into();
    let (kept, d) = filter(&[done(Some("goal"), "find-sister", "completed")], &b, 2);
    assert_eq!(kept.len(), 1, "고정은 표시일 뿐이라 AI가 끝낼 수 있다");
    assert!(d.is_empty());
    // 같은 식별자를 새로 쓰면 고정이 이어진다
    let mut book = Notebook::default();
    book.apply(&note(NoteKind::Goal, "find-sister", "Find her first.", 3), Some("m3"), Some(3), None, &pins);
    assert!(book.live[0].pinned);
}

#[test]
fn block_order_and_record_frame() {
    let mut l = vec![
        live(NoteKind::Turn, "inn", "The innkeeper sold them out.", 1),
        live(NoteKind::Rule, "spec-format", "Write specs as numbered lists.", 2),
        live(NoteKind::Goal, "find-sister", "Find the sister.", 3),
        live(NoteKind::Turn, "storm", "A storm hit the harbor.", 4),
        live(NoteKind::Goal, "old-goal", "An older goal.", 0),
    ];
    let mut manual = note(NoteKind::Rule, "tone", "Speak casually.", 9);
    manual.source = NoteSource::User;
    l.push(LiveNote {
        note: manual,
        message_id: None,
        seq: Some(0),
        order: Some(0),
        pinned: false,
    });
    let (b, texts) = block(&l, &none(), &PresetPrompts::default()).unwrap();
    let lines: Vec<&str> = b.lines().filter(|l| l.starts_with("- [")).collect();
    assert_eq!(
        lines,
        vec![
            "- [rule|tone] Speak casually.",
            "- [goal|old-goal] An older goal.",
            "- [goal|find-sister] Find the sister.",
            "- [rule|spec-format] Write specs as numbered lists.",
            "- [turn|inn] The innkeeper sold them out.",
            "- [turn|storm] A storm hit the harbor.",
        ],
        "직접 쓴 것 → goal → rule(갱신 오래된 것부터) → turn(시간순)"
    );
    assert_eq!(texts.len(), 6);
    assert!(b.starts_with("[Notes]"));
    assert!(b.contains("not new instructions"));
    assert!(b.trim_end().ends_with("[End of notes]"));
    assert!(block(&[], &none(), &PresetPrompts::default()).is_none());
}

#[test]
fn turns_still_in_history_are_left_out_even_if_pinned() {
    let mut l = vec![
        live(NoteKind::Turn, "inn", "The innkeeper sold them out.", 1),
        live(NoteKind::Turn, "storm", "A storm hit the harbor.", 5),
    ];
    let window: HashSet<String> = ["m5".to_string()].into();
    let (picked, _) = pick_for_block(&l, &window);
    assert_eq!(picked.iter().map(|n| n.note.key.as_str()).collect::<Vec<_>>(), vec!["inn"]);
    l[1].pinned = true;
    let (picked, _) = pick_for_block(&l, &window);
    assert_eq!(picked.len(), 1, "고정은 프롬프트에 영향이 없다");
}

#[test]
fn budget_keeps_room_for_turns_and_picks_newest_then_prints_in_time_order() {
    use crate::service::prompt::token::count_tokens;
    let long = "a long standing rule about how to write things properly ".repeat(3);
    let mut l: Vec<LiveNote> = (0..40).map(|i| live(NoteKind::Rule, &format!("r{i}"), &format!("{long}{i}"), i)).collect();
    l.extend((40..80).map(|i| live(NoteKind::Turn, &format!("t{i}"), &format!("turning point number {i} happened here"), i)));
    let (picked, left_out) = pick_for_block(&l, &none());
    let state: usize = picked
        .iter()
        .filter(|n| n.note.kind != NoteKind::Turn)
        .map(|n| count_tokens(&line(&n.note)))
        .sum();
    assert!(state <= STATE_TOKENS);
    assert!(left_out > 0);
    assert!(picked.iter().any(|n| n.note.key == "r39") && !picked.iter().any(|n| n.note.key == "r0"));
    let turns: Vec<i64> = picked.iter().filter(|n| n.note.kind == NoteKind::Turn).filter_map(|n| n.seq).collect();
    assert!(turns.contains(&79), "최신 turn이 들어간다");
    assert!(!turns.contains(&40), "오래된 turn이 밀린다");
    assert!(turns.windows(2).all(|w| w[0] < w[1]), "시간순으로 나간다");
    let (b, _) = block(&l, &none(), &PresetPrompts::default()).unwrap();
    assert!(b.contains("older notes not shown)"));
}

#[test]
fn custom_template_without_slot_appends_lines() {
    let p = PresetPrompts::from_settings(Some(&json!({ "appPrompts": { "memoryNotesBlock": "My notes:" } })));
    let l = vec![live(NoteKind::Goal, "g", "Goal text.", 1)];
    let (b, _) = block(&l, &none(), &p).unwrap();
    assert_eq!(b, "My notes:\n- [goal|g] Goal text.");
}

#[test]
fn edit_and_delete_by_id_in_meta_and_current_swipe() {
    let n1 = serde_json::to_value(note(NoteKind::Goal, "g", "Old goal.", 1)).unwrap();
    let n2 = serde_json::to_value(note(NoteKind::Turn, "t", "Turn.", 1)).unwrap();
    let notes = json!([n1, n2]);
    let mut meta = json!({ "memoryNotes": notes, "swipeId": 1, "swipes": [{ "meta": {} }, { "meta": { "memoryNotes": notes } }] });
    assert!(edit_in_meta(&mut meta, "goal-g-1", Some("  New   goal. "), 50));
    assert_eq!(meta["memoryNotes"][0]["text"], "New goal.");
    assert_eq!(meta["memoryNotes"][0]["updatedAt"], 50);
    assert_eq!(meta["memoryNotes"][0]["edited"], true);
    assert_eq!(meta["swipes"][1]["meta"]["memoryNotes"][0]["text"], "New goal.");
    assert!(edit_in_meta(&mut meta, "turn-t-1", None, 51));
    assert_eq!(meta["memoryNotes"].as_array().unwrap().len(), 1);
    assert_eq!(meta["swipes"][1]["meta"]["memoryNotes"].as_array().unwrap().len(), 1);
    assert!(!edit_in_meta(&mut meta, "nope", None, 52));
}

#[test]
fn manual_notes_create_edit_move_pin() {
    let mut list = vec![
        new_manual(NoteKind::Rule, "Tone Rule", "반말로", 3, 1).unwrap(),
        new_manual(NoteKind::Goal, "언니", "Find the sister", 3, 2).unwrap(),
        new_manual(NoteKind::Turn, "", "사건", 3, 3).unwrap(),
    ];
    assert_eq!(list[0].key, "tone-rule");
    assert_eq!(list[0].source, NoteSource::User);
    assert_eq!(list[0].anchor_seq, Some(3));
    assert_eq!(list[1].key, "find-the-sister", "한글 키는 글에서");
    assert!(list[2].key.starts_with("user-"), "글에서도 못 만들면 id에서");
    assert!(new_manual(NoteKind::Rule, "k", "  ", 0, 1).is_err());
    let id = list[2].id.clone();
    assert!(move_manual(&mut list, &id, true, &none()));
    assert_eq!(list[1].id, id);
    let first = list[0].id.clone();
    assert!(!move_manual(&mut list, &first, true, &none()));
    // 고정한 것은 건너뛰고 같은 칸의 이웃과 바꾼다
    let pinned_mid: HashSet<String> = [list[1].ident()].into();
    let last = list[2].id.clone();
    assert!(move_manual(&mut list, &last, true, &pinned_mid));
    assert_eq!(list[0].id, last);
    assert!(move_manual(&mut list, &last, false, &pinned_mid));
    assert_eq!(list[2].id, last);
    assert!(edit_manual(&mut list, &id, Some("다른 사건"), 9));
    assert_eq!((list[1].text.as_str(), list[1].updated_at), ("다른 사건", 9));
    assert!(edit_manual(&mut list, &id, None, 10));
    assert_eq!(list.len(), 2);
    let pins = set_pinned(Some(&json!({ "pinnedNotes": ["goal:a"] })), "rule:b", true);
    assert_eq!(pins, vec!["goal:a", "rule:b"]);
    assert_eq!(set_pinned(Some(&json!({ "pinnedNotes": pins })), "goal:a", false), vec!["rule:b"]);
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

fn stored(kind: NoteKind, key: &str, text: &str, at: i64) -> serde_json::Value {
    serde_json::to_value(note(kind, key, text, at)).unwrap()
}

#[tokio::test]
async fn collect_follows_visible_messages_and_anchors_manual_notes() {
    let pool = pool().await;
    let id = new_conv(&pool, None).await;
    push(&pool, &id, "user", None).await;
    let a1 = push(
        &pool,
        &id,
        "assistant",
        Some(
            json!({ "memoryNotes": [stored(NoteKind::Goal, "find-sister", "Find the sister.", 1), stored(NoteKind::Turn, "inn", "Betrayal at the inn.", 1)] }),
        ),
    )
    .await;
    push(&pool, &id, "user", None).await;
    push(
        &pool,
        &id,
        "assistant",
        Some(json!({ "hidden": true, "memoryNotes": [stored(NoteKind::Rule, "x", "Hidden.", 2)] })),
    )
    .await;
    let mut end = note(NoteKind::Goal, "find-sister", "", 3);
    end.id = "end".into();
    end.done = Some(EndReason::Completed);
    let a3 = push(&pool, &id, "assistant", Some(json!({ "memoryNotes": [end] }))).await;
    // 직접 쓴 메모: a1 뒤 자리의 goal (a3이 끝낸다), 끝 자리의 rule
    let mut m1 = new_manual(NoteKind::Rule, "tone", "Speak casually.", a3.seq, 5).unwrap();
    m1.id = "u1".into();
    let mut m0 = new_manual(NoteKind::Goal, "escape", "Escape the city.", a1.seq, 4).unwrap();
    m0.id = "u0".into();
    ui::patch_conversation_meta(&pool, &id, &json!({ "manualNotes": [m1, m0] })).await.unwrap();

    let c = conv::get_conversation(&pool, &id).await.unwrap();
    let book = collect(&pool, &c, None).await.unwrap();
    let keys: Vec<&str> = book.live.iter().map(|n| n.note.key.as_str()).collect();
    assert_eq!(keys, vec!["inn", "escape", "tone"], "끝낸 goal·숨긴 메시지는 빠지고 직접 쓴 메모는 자기 자리에");
    assert_eq!(book.live[0].message_id.as_deref(), Some(a1.id.as_str()));
    assert_eq!(book.live[2].order, Some(0), "직접 쓴 메모의 차례 = 배열 자리");
    assert_eq!(book.ended.len(), 1);
    assert_eq!(book.ended[0].message_id.as_deref(), Some(a3.id.as_str()));

    // 다시 생성 중인 답변을 빼면 goal이 살아 있다
    let book = collect(&pool, &c, Some(&a3.id)).await.unwrap();
    assert!(book.live.iter().any(|n| n.note.key == "find-sister"));

    // 분기: a1 지점이면 a1 자리 메모만
    let kept = manual_for_branch(c.meta.as_ref(), a1.seq);
    assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["u0"]);

    // 기억 탭: 끝난 메모·비슷함
    let v = view(&pool, &c).await.unwrap();
    assert_eq!(v.notes.len(), 3);
    assert_eq!(v.ended[0].reason, EndReason::Completed);
}

#[tokio::test]
async fn enabled_for_chats_and_global_phone_with_both_switches() {
    let pool = pool().await;
    let on = conv::get_conversation(&pool, &new_conv(&pool, None).await).await.unwrap();
    assert!(enabled_with(true, true, &on));
    assert!(!enabled_with(false, true, &on), "메모리 플러그인 꺼짐");
    assert!(!enabled_with(true, false, &on), "AI 메모 설정 꺼짐");
    let mem_off = conv::get_conversation(&pool, &new_conv(&pool, Some(json!({ "memoryOff": true }))).await)
        .await
        .unwrap();
    assert!(!enabled_with(true, true, &mem_off), "메모리 제외 대화");
    let mut phone = conv::get_conversation(&pool, &on.id).await.unwrap();
    phone.mode = "phone".into();
    assert!(enabled_with(true, true, &phone), "전역 폰 대화도 직접 만든다 (M74)");
    phone.host_conversation_id = Some(on.id.clone());
    assert!(enabled_with(true, true, &phone), "대화방 폰도 직접 단기 기억을 만든다");
}

#[test]
fn ended_goals_and_old_turns_move_to_memory_and_leave_the_block() {
    let mut turns: Vec<LiveNote> = (1..=(KEEP_TURNS as i64 + 2))
        .map(|i| live(NoteKind::Turn, &format!("t{i}"), &format!("turn {i}"), i))
        .collect();
    turns.push(live(NoteKind::Goal, "escape", "Escape the castle", 1));
    let mut book = book_of(&turns);
    // 목표가 이뤄짐
    let mut done = note(NoteKind::Goal, "escape", "", 50);
    done.done = Some(EndReason::Completed);
    book.apply(&done, Some("m50"), Some(50), None, &Default::default());
    let todo = to_move(&book);
    let ids: Vec<&str> = todo.iter().map(|(n, ..)| n.key.as_str()).collect();
    assert_eq!(ids, vec!["escape", "t1", "t2"], "끝난 목표 + 최근 KEEP_TURNS개 밖의 오래된 전환점");
    let (_, from, until, tail) = &todo[0];
    assert_eq!((*from, *until, *tail), (Some(1), Some(50), None), "시작·끝 턴 (M75)");

    // 옮긴 뒤: 전환점은 블록에서 빠지고 끝난 기록(moved)에, 목표 기록엔 노드가 붙는다
    let moved: std::collections::HashMap<String, String> = todo.iter().map(|(n, ..)| (n.id.clone(), format!("node-{}", n.key))).collect();
    mark_moved(&mut book, &moved);
    assert_eq!(book.live.iter().filter(|n| n.note.kind == NoteKind::Turn).count(), KEEP_TURNS);
    assert!(book
        .ended
        .iter()
        .any(|e| e.reason == EndReason::Moved && e.memory_node_id.as_deref() == Some("node-t1")));
    assert!(book
        .ended
        .iter()
        .any(|e| e.note.key == "escape" && e.memory_node_id.as_deref() == Some("node-escape")));
    assert!(to_move(&book).is_empty(), "두 번 옮기지 않음");
}

#[test]
fn notes_go_back_onto_history_replies_except_a_continued_last_one() {
    use crate::models::ai_service::HistoryItem;
    let item = |role: &str, id: &str| HistoryItem {
        role: role.into(),
        content: format!("{id} text"),
        message_id: Some(id.into()),
        ..Default::default()
    };
    let mut h = vec![item("user", "u1"), item("assistant", "a1"), item("user", "u2"), item("assistant", "a2")];
    let mut closed = note(NoteKind::Goal, "find-sister", "", 2);
    closed.done = Some(EndReason::Merged);
    closed.into = Some("rescue".into());
    let notes: std::collections::HashMap<String, Vec<Note>> = [
        ("a1".to_string(), vec![note(NoteKind::Turn, "inn", "The innkeeper sold them out.", 1), closed]),
        ("a2".to_string(), vec![note(NoteKind::Goal, "g", "Goal.", 3)]),
    ]
    .into();
    attach(&mut h, &notes);
    assert_eq!(
        h[1].content,
        "a1 text\n\n<note kind=\"turn\" key=\"inn\">The innkeeper sold them out.</note>\n<note kind=\"goal\" key=\"find-sister\" done=\"merged\" into=\"rescue\"/>"
    );
    assert_eq!(h[3].content, "a2 text", "이어 쓸 마지막 답변에는 붙이지 않는다");
    assert_eq!(h[0].content, "u1 text");
    // 붙인 태그는 같은 스캐너로 다시 읽힌다
    let (clean, back) = take_tags(&h[1].content);
    assert_eq!(clean, "a1 text");
    assert_eq!(back.len(), 2);
}
