//! 서점 이야기 execute 시험. 가짜 OpenAI 서버 + 실제 임시 DB·시험 키 저장소 (실제 공급자에 요청하지 않는다)
use super::*;
use crate::{
    adapter::testutil::{serve, FakeProvider, Reply},
    db,
    models::ai_service::ApiProfilesInput,
    service::secret_store::{api_key_name, SecretStore},
};
use serde_json::json;

struct Env {
    ai: AiService,
    db: DbPool,
    profile: String,
    srv: FakeProvider,
    _dir: tempfile::TempDir,
}

async fn env(replies: Vec<Reply>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = db::conn::init_pool(dir.path().join("a")).await.unwrap();
    initialize(&db).await.unwrap();
    let srv = serve(replies).await;
    let p = db::ai_service::create_api_profile(
        &db,
        ApiProfilesInput {
            name: "시험".into(),
            provider: "openai".into(),
            format_type: "openai".into(),
            base_url: format!("{}/v1", srv.base),
            model: "gpt-4o".into(),
        },
    )
    .await
    .unwrap();
    SecretStore::set(&api_key_name(&p.id), "test-key").unwrap();
    Env {
        ai: AiService::new(db.clone(), reqwest::Client::new()),
        db,
        profile: p.id,
        srv,
        _dir: dir,
    }
}

fn reply(content: &str, finish: &str) -> Reply {
    Reply::ok(json!({
        "id": "x", "object": "chat.completion", "model": "gpt-4o",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": finish }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
    }))
}

fn action(e: &Env, op: BookOp, party: u8, text: &str) -> BookAction {
    BookAction {
        branch: "main".into(),
        head: "opening".into(),
        request_id: uid(),
        op,
        party,
        text: text.into(),
        profile: Some(e.profile.clone()),
        preset: "Stay in character.".into(),
    }
}

async fn run(e: &Env, a: &BookAction) -> Result<BookView> {
    execute(&e.db, &e.ai, a, &CancellationToken::new()).await
}

fn user_content(e: &Env) -> String {
    e.srv.last().json()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"].as_str().unwrap_or_default().to_owned())
        .collect()
}

async fn attempt_state(e: &Env, id: &str) -> String {
    sqlx::query_scalar("SELECT state FROM book_attempts WHERE id=?")
        .bind(id)
        .fetch_one(&e.db)
        .await
        .unwrap()
}

async fn unchanged(e: &Env) {
    let v = load(&e.db, "main").await.unwrap();
    assert_eq!((v.head.as_str(), v.lines.len()), ("opening", 3));
}

fn tail(v: &BookView, n: usize) -> Vec<(&str, &str, &str, u8)> {
    v.lines[v.lines.len() - n..]
        .iter()
        .map(|l| (l.channel.as_str(), l.author.as_str(), l.text.as_str(), l.audience))
        .collect()
}

#[tokio::test]
async fn write_splits_narration_and_explicit_yuna_sms() {
    let e = env(vec![reply("유나가 골목을 돌았다.\n<sms from=\"유나\">책갈피 넣어 뒀어.</sms>", "stop")]).await;
    let a = action(&e, BookOp::Write, ALL, "서점 앞을 서성인다");
    let v = run(&e, &a).await.unwrap();
    assert_eq!(v.head, a.request_id);
    assert_eq!(
        tail(&v, 3),
        vec![
            ("scene", "나", "서점 앞을 서성인다", ALL),
            ("scene", "서술", "유나가 골목을 돌았다.", ALL),
            ("sms", "유나", "책갈피 넣어 뒀어.", YUNA),
        ]
    );
    assert_eq!(e.srv.requests().len(), 1);
    assert_eq!(attempt_state(&e, &a.request_id).await, "done");
}

#[tokio::test]
async fn reply_records_my_text_then_partner_answer() {
    let e = env(vec![reply("응, 두 번 두드릴게.", "stop")]).await;
    let a = action(&e, BookOp::Reply, YUNA, "지금 문 열게");
    let v = run(&e, &a).await.unwrap();
    assert_eq!(
        tail(&v, 2),
        vec![("sms", "나", "지금 문 열게", YUNA), ("sms", "유나", "응, 두 번 두드릴게.", YUNA)]
    );
    assert!(user_content(&e).contains("지금 문 열게"));
}

#[tokio::test]
async fn meet_with_empty_input_sends_phone_history_without_fake_me_line() {
    let e = env(vec![reply("톡, 톡. 유나가 웃고 있었다.", "stop")]).await;
    let a = action(&e, BookOp::Meet, YUNA, "");
    let v = run(&e, &a).await.unwrap();
    assert!(user_content(&e).contains("나 왔어. 안에서 두 번만 두드려 줘."));
    assert_eq!(v.lines.len(), 4);
    assert_eq!(tail(&v, 1), vec![("scene", "서술", "톡, 톡. 유나가 웃고 있었다.", YUNA)]);
    assert!(!v.lines.iter().any(|l| l.author == "나"));
}

#[tokio::test]
async fn same_request_id_replay_returns_view_without_another_call() {
    let e = env(vec![reply("응.", "stop")]).await;
    let a = action(&e, BookOp::Reply, YUNA, "도착했어");
    let first = run(&e, &a).await.unwrap();
    let again = run(&e, &a).await.unwrap();
    assert_eq!((again.head.as_str(), again.lines.len()), (first.head.as_str(), first.lines.len()));
    assert_eq!(e.srv.requests().len(), 1);
}

#[tokio::test]
async fn truncated_output_is_not_committed() {
    let e = env(vec![reply("유나가 문을", "length")]).await;
    let a = action(&e, BookOp::Meet, YUNA, "");
    assert!(run(&e, &a).await.is_err());
    assert_eq!(e.srv.requests().len(), 1);
    unchanged(&e).await;
    assert_eq!(attempt_state(&e, &a.request_id).await, "failed");
}

#[tokio::test]
async fn canceled_token_makes_no_call_and_no_commit() {
    let e = env(vec![reply("응.", "stop")]).await;
    let a = action(&e, BookOp::Reply, YUNA, "어디야?");
    let token = CancellationToken::new();
    token.cancel();
    assert!(execute(&e.db, &e.ai, &a, &token).await.is_err());
    assert!(e.srv.requests().is_empty());
    unchanged(&e).await;
    assert_eq!(attempt_state(&e, &a.request_id).await, "failed");
}

#[tokio::test]
async fn only_the_confirmed_time_reaches_minji_and_group() {
    let e = env(vec![]).await;
    let change = action(&e, BookOp::Change, YUNA, "");
    let changed = run(&e, &change).await.unwrap();
    let request = |v: &BookView, party| {
        let a = action(&e, BookOp::Reply, party, "몇 시야?");
        prompt(&a, v, 1).unwrap().messages.into_iter().map(|m| m.content).collect::<String>()
    };
    let yuna = request(&changed, YUNA);
    assert!(yuna.contains("5 pm") && yuna.contains("선물"));
    let minji = request(&changed, MINJI);
    assert!(minji.contains("3 pm") && !minji.contains("선물"));
    let group = request(&changed, ALL);
    for banned in ["3 pm", "5 pm", "선물", "세 시", "다섯 시"] {
        assert!(!group.contains(banned));
    }
    let mut call = action(&e, BookOp::Call, MINJI, "");
    call.head = changed.head.clone();
    let after = run(&e, &call).await.unwrap();
    for party in [MINJI, ALL] {
        let p = request(&after, party);
        assert!(p.contains("5 pm") && !p.contains("선물") && !p.contains("다섯 시"));
    }
    let mut fork = action(&e, BookOp::Fork, ALL, &after.lines[0].id);
    fork.head = after.head.clone();
    let child = run(&e, &fork).await.unwrap();
    assert_eq!(child.lines.len(), 1);
    assert!(request(&child, ALL).contains("3 pm"));
    assert!(e.srv.requests().is_empty());
    initialize(&e.db).await.unwrap();
    let reopened = load(&e.db, "main").await.unwrap();
    assert_eq!(request(&reopened, ALL), request(&after, ALL));
    assert_eq!(reopened.lines[2].id, after.lines[2].id);
}

#[tokio::test]
async fn a_pinned_request_returns_one_month_later_on_the_same_branch() {
    let e = env(vec![]).await;
    let mut a = action(&e, BookOp::Reply, YUNA, "다음에는 네가 먼저 두 번 쳐 줘.");
    a.profile = None;
    let first = run(&e, &a).await.unwrap();
    let request = &first.lines[3];
    a = BookAction {
        op: BookOp::Pin,
        request_id: uid(),
        text: request.id.clone(),
        head: first.head,
        ..a
    };
    let pinned = run(&e, &a).await.unwrap();
    let filler = BookAction {
        request_id: uid(),
        head: pinned.head,
        ..a.clone()
    };
    let lines = (0..300).map(|_| line("scene", "서술", "다른 이야기", ALL, 1, None)).collect();
    record(&e.db, &filler, bundle(lines), false, &CancellationToken::new()).await.unwrap();
    a = BookAction {
        op: BookOp::Later,
        request_id: uid(),
        text: String::new(),
        head: filler.request_id,
        ..a
    };
    let later = run(&e, &a).await.unwrap();
    for party in [YUNA, MINJI, ALL] {
        let sent = memory(&later.lines, party, 31).quotes.join("\n");
        assert_eq!(sent.matches("두 번 쳐").count(), usize::from(party == YUNA));
    }
    a = BookAction {
        op: BookOp::Meet,
        request_id: uid(),
        head: later.head,
        ..a
    };
    let reunion = run(&e, &a).await.unwrap();
    assert!(reunion.lines.last().unwrap().text.starts_with("톡, 톡."));
    assert!(e.srv.requests().is_empty());
}

#[tokio::test]
async fn private_scene_write_stays_private_and_keeps_sms_inside() {
    let e = env(vec![reply("민지가 골목을 돌았다.\n<sms from=\"민지\">나도 갈게.</sms>", "stop")]).await;
    let mut meet = action(&e, BookOp::Meet, YUNA, "");
    meet.profile = None;
    let met = run(&e, &meet).await.unwrap();
    let mut write = action(&e, BookOp::Write, ALL, "책장을 같이 본다");
    write.head = met.head.clone();
    assert!(run(&e, &write).await.is_err());
    assert!(e.srv.requests().is_empty());
    write = BookAction {
        party: YUNA,
        request_id: uid(),
        ..write
    };
    let v = run(&e, &write).await.unwrap();
    assert_eq!(e.srv.requests().len(), 1);
    assert!(v.lines[met.lines.len()..].iter().all(|l| l.audience == YUNA));
    assert!(!v.lines.iter().any(|l| l.audience == MINJI || l.author == "민지"));
    let mut later = action(&e, BookOp::Later, YUNA, "");
    later.head = v.head;
    let later = run(&e, &later).await.unwrap();
    let mut group = action(&e, BookOp::Write, YUNA, "");
    group.profile = None;
    group.head = later.head;
    assert!(run(&e, &group).await.is_err());
    group = BookAction {
        party: ALL,
        request_id: uid(),
        ..group
    };
    assert!(run(&e, &group).await.is_ok());
}

#[tokio::test]
async fn sample_follows_scene_audience_and_knock_needs_my_sms() {
    let e = env(vec![]).await;
    let mut a = action(&e, BookOp::Meet, YUNA, "");
    a.profile = None;
    let start = load(&e.db, "main").await.unwrap();
    assert!(prompt(&a, &start, 1).unwrap().messages[1].content.contains("sms | 유나: 나 왔어."));
    let met = run(&e, &a).await.unwrap();
    assert!(!met.lines.last().unwrap().text.starts_with("톡, 톡."), "Yuna's own opening is not my request");
    a = BookAction {
        op: BookOp::Write,
        request_id: uid(),
        head: met.head,
        ..a
    };
    let wrote = run(&e, &a).await.unwrap();
    assert_eq!(
        tail(&wrote, 2),
        vec![
            ("scene", "서술", "유나가 골목 모퉁이를 돌았다. 잠시 뒤 휴대폰이 짧게 울렸다.", YUNA),
            ("sms", "유나", "책갈피, 네 책 안에 넣어 뒀어.", YUNA),
        ]
    );
    a = BookAction {
        op: BookOp::Reply,
        request_id: uid(),
        head: wrote.head,
        text: "다음엔 네가 먼저 두 번 쳐 줘.".into(),
        ..a
    };
    let replied = run(&e, &a).await.unwrap();
    assert_eq!(replied.lines.last().unwrap().text, "알았어. 다음엔 내가 먼저 두 번. 잊지 않을게.");
    a = BookAction {
        op: BookOp::Later,
        request_id: uid(),
        head: replied.head,
        text: String::new(),
        ..a
    };
    let later = run(&e, &a).await.unwrap();
    a = BookAction {
        op: BookOp::Meet,
        party: MINJI,
        request_id: uid(),
        head: later.head,
        ..a
    };
    let met = run(&e, &a).await.unwrap();
    a = BookAction {
        op: BookOp::Write,
        request_id: uid(),
        head: met.head,
        ..a
    };
    let wrote = run(&e, &a).await.unwrap();
    assert_eq!(
        tail(&wrote, 2),
        vec![
            ("scene", "서술", "민지가 골목 모퉁이를 돌았다. 잠시 뒤 휴대폰이 짧게 울렸다.", MINJI),
            ("sms", "민지", "책갈피, 네 책 안에 넣어 뒀어.", MINJI),
        ]
    );
    assert!(e.srv.requests().is_empty());
}

#[tokio::test]
async fn concurrent_confirm_and_stale_commit_are_safe() {
    let e = env(vec![reply("문이 열렸다.", "stop")]).await;
    let a = action(&e, BookOp::Meet, YUNA, "");
    let mut b = a.clone();
    b.request_id = uid();
    let (first, second) = tokio::join!(run(&e, &a), run(&e, &b));
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(e.srv.requests().len(), 1);
    let stale = action(&e, BookOp::Meet, YUNA, "");
    assert!(record(&e.db, &stale, bundle(vec![]), false, &CancellationToken::new()).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM book_bundles").fetch_one(&e.db).await.unwrap();
    assert_eq!(count, 3);
}
