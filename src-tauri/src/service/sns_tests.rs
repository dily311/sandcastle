use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::{
    db::conversation as conv,
    models::conversation::{ConversationInput, MessageInput},
};

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    sqlx::query("INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('sera', 'Seraphina', 'A forest guardian who loves herbs.', 0, 0), ('aria', 'Aria', 'A knight in training.', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO personas (id, name, created_at, updated_at) VALUES ('min', 'Min', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    for c in ["sera", "aria"] {
        phone::add_contact(&pool, Who { kind: "persona", id: "min" }, Who { kind: "character", id: c })
            .await
            .unwrap();
    }
    pool
}

async fn new_conv(pool: &SqlitePool, character: &str, mode: &str, title: &str) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: None,
            title: title.into(),
            character_id: character.into(),
            persona_id: "min".into(),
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

async fn say(pool: &SqlitePool, conv_id: &str, seq: i64, role: &str, content: &str, meta: Option<serde_json::Value>) {
    conv::insert_message_at(
        pool,
        MessageInput {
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

#[tokio::test]
async fn prompt_carries_accounts_summaries_and_recent_lines_but_not_hidden_peek_or_excluded() {
    let db = pool().await;
    let phone_conv = new_conv(&db, "sera", "phone", "Seraphina").await;
    let chat = new_conv(&db, "sera", "chat", "숲에서 깨어남").await;
    // 대화방 폰은 전역 SNS의 출처가 아니다
    sqlx::query("INSERT INTO conversations (id, title, character_id, persona_id, mode, host_conversation_id, created_at, updated_at) VALUES ('room', 'r', 'sera', 'min', 'phone', ?, 0, 0)")
        .bind(&chat)
        .execute(&db)
        .await
        .unwrap();
    let aria_phone = new_conv(&db, "aria", "phone", "Aria").await;
    say(&db, &phone_conv, 1, "user", "내일 장 보러 갈래?", None).await;
    say(&db, &phone_conv, 2, "assistant", "좋아요, 약초도 사요", None).await;
    say(&db, &phone_conv, 3, "assistant", "비밀 메모", Some(json!({ "hidden": true }))).await;
    say(&db, &phone_conv, 4, "assistant", "엿보기 원문", Some(json!({ "info": { "peek": true } }))).await;
    say(&db, &chat, 5, "assistant", "*늑대가 운다*", None).await;
    crate::service::summary::save_user(&db, &chat, "Min woke up in Seraphina's cottage.")
        .await
        .unwrap();
    say(&db, &aria_phone, 6, "user", "검술 연습 어땠어?", None).await;

    let accounts = accounts(&db, "persona", "min").await.unwrap();
    assert_eq!(accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Seraphina", "Aria"]);
    let sources = sources(&db, "persona", "min", &accounts).await.unwrap();
    let kinds: Vec<_> = sources.iter().map(|s| (s.conversation_id.as_str(), s.kind.as_str())).collect();
    assert_eq!(
        kinds,
        [(phone_conv.as_str(), "phone"), (aria_phone.as_str(), "phone")],
        "전역 폰만 (이어진 일반 대화·대화방 폰 없음)"
    );

    let now = HashMap::from([("sera".to_string(), "picking herbs".to_string())]);
    let (parts, used) = feed_parts(&db, "instagram", "Min", 10, &accounts, &sources, std::slice::from_ref(&aria_phone), &now)
        .await
        .unwrap();
    assert!(parts.rules.contains("10 new posts") && parts.rules.contains("Min sees"), "{}", parts.rules);
    assert!(
        parts.accounts.contains("- Seraphina (now: picking herbs): A forest guardian"),
        "{}",
        parts.accounts
    );
    let text = &parts.message;
    assert!(text.contains("Min: 내일 장 보러 갈래?") && text.contains("Seraphina: 좋아요, 약초도 사요"));
    assert!(!text.contains("Min woke up") && !text.contains("*늑대가 운다*"), "일반 대화는 넣지 않음");
    assert!(!text.contains("비밀 메모") && !text.contains("엿보기 원문"), "숨김·엿보기는 빠짐");
    assert!(!text.contains("검술 연습"), "끈 대화는 읽지 않음");
    assert_eq!(used.iter().map(|s| s.conversation_id.clone()).collect::<Vec<_>>(), [phone_conv]);
}

#[test]
fn parse_maps_accounts_extras_and_drops_owner_lines() {
    let accounts = vec![Account {
        id: "sera".into(),
        name: "Seraphina".into(),
        description: String::new(),
    }];
    let text = r#"```json
{"posts":[
 {"author":"seraphina","caption":"오늘 딴 약초 🌿","image":"herbs on a wooden table","likes":"31","minutesAgo":20,
  "comments":[{"author":"Min","text":"예쁘다"},{"author":"forest_cafe","text":"우리 가게에도 와요"}]},
 {"author":"Forest Cafe","handle":"@forest.cafe","caption":"신메뉴","image":"","minutesAgo":999999},
 {"author":"Min","caption":"내가 쓴 척"},
 {"author":"","caption":"이름 없음"}
]}
```"#;
    let now = 1_800_000_000_000;
    let items = parse_posts(text, "instagram", "persona", "min", "Min", &accounts, now).unwrap();
    assert_eq!(items.len(), 2);
    let (p, comments) = &items[0];
    assert_eq!(
        (p.author_kind.as_str(), p.author_id.as_deref(), p.author_name.as_str()),
        ("character", Some("sera"), "Seraphina")
    );
    assert_eq!((p.handle.as_str(), p.likes, p.created_at), ("seraphina", 31, Some(now - 20 * 60_000)));
    assert_eq!(
        comments.iter().map(|c| c.author_name.as_str()).collect::<Vec<_>>(),
        ["forest_cafe"],
        "폰 주인 댓글은 버림"
    );
    let (extra, _) = &items[1];
    assert_eq!(
        (extra.author_kind.as_str(), extra.author_id.as_deref(), extra.handle.as_str()),
        ("extra", None, "forest.cafe")
    );
    assert_eq!(extra.created_at, Some(now - 7 * 24 * 60 * 60_000), "몇 분 전은 일주일까지");
    assert!(parse_posts("no json", "instagram", "persona", "min", "Min", &accounts, now).is_err());
    assert!(parse_posts(r#"{"posts":[]}"#, "instagram", "persona", "min", "Min", &accounts, now).is_err());
}

#[tokio::test]
async fn save_posts_stores_comments_newest_post_first() {
    let db = pool().await;
    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let text = r#"{"posts":[{"author":"Aria","caption":"old","minutesAgo":90},{"author":"Seraphina","caption":"new","minutesAgo":5,"comments":[{"author":"Aria","text":"👍"}]}]}"#;
    let items = parse_posts(text, "instagram", "persona", "min", "Min", &accounts, 1_800_000_000_000).unwrap();
    let saved = save_posts(&db, items).await.unwrap();
    assert_eq!(saved.iter().map(|p| p.caption.as_str()).collect::<Vec<_>>(), ["new", "old"]);
    assert_eq!(saved[0].comments[0].author_id.as_deref(), Some("aria"));
    assert_eq!(sns::get_all_sns_posts(&db, "instagram", "persona", "min").await.unwrap().len(), 2);
}

#[test]
fn truncated_or_chatty_responses_still_give_complete_posts() {
    let accounts = vec![Account {
        id: "sera".into(),
        name: "Seraphina".into(),
        description: String::new(),
    }];
    let now = 1_800_000_000_000;
    // 한도에서 잘림: 끝까지 온 두 개만
    let cut = r#"Sure! ```json
{"posts":[{"author":"Seraphina","caption":"하나","minutesAgo":1},
 {"author":"Cafe","caption":"둘, {괄호} 포함","minutesAgo":2},
 {"author":"Seraphina","caption":"셋인데 잘"#;
    let items = parse_posts(cut, "instagram", "persona", "min", "Min", &accounts, now).unwrap();
    assert_eq!(items.iter().map(|(p, _)| p.caption.as_str()).collect::<Vec<_>>(), ["하나", "둘, {괄호} 포함"]);
    // JSON 뒤에 덧붙인 말
    let chatty = r#"{"posts":[{"author":"Seraphina","caption":"끝"}]} 이렇게 만들었어요 :)"#;
    assert_eq!(parse_posts(chatty, "instagram", "persona", "min", "Min", &accounts, now).unwrap().len(), 1);
    // JSON이 아예 없음 → 설명에 받은 글이 붙음
    let e = parse_posts("죄송하지만 만들 수 없어요", "instagram", "persona", "min", "Min", &accounts, now).unwrap_err();
    let r = explain(e, "죄송하지만 만들 수 없어요", false).to_response();
    assert!(r.message.contains("JSON이 없음"), "{}", r.message);
    assert_eq!(r.details.unwrap()["response"], "죄송하지만 만들 수 없어요");
    // 잘렸으면 잘렸다고
    let e = parse_posts("{\"posts\":[{\"author\":\"Sera", "instagram", "persona", "min", "Min", &accounts, now).unwrap_err();
    assert!(explain(e, "x", true).to_response().message.contains("한도에서 잘려"));
}

#[test]
fn handle_from_name() {
    assert_eq!(handle_of("Forest Cafe"), "forest_cafe");
    assert_eq!(handle_of("세라"), "세라");
}

#[tokio::test]
async fn reply_and_react_prompts_and_parsing() {
    let db = pool().await;
    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let text = r#"{"posts":[{"author":"Seraphina","caption":"약초 말리는 중","image":"herbs","minutesAgo":5,"comments":[{"author":"Aria","text":"좋다"}]}]}"#;
    let saved = save_posts(
        &db,
        parse_posts(text, "instagram", "persona", "min", "Min", &accounts, 1_800_000_000_000).unwrap(),
    )
    .await
    .unwrap();
    let post = saved[0].clone();

    let r = reply_parts(&db, &post, "Min").await.unwrap();
    assert!(r.rules.contains("You are Seraphina") && r.rules.contains("Min just left"), "{}", r.rules);
    assert!(r.accounts.contains("- Seraphina: A forest guardian"), "{}", r.accounts);
    let m = &r.message;
    assert!(m.contains("Post by Seraphina: 약초 말리는 중") && m.contains("(Photo: herbs)") && m.contains("Aria: 좋다"));
    assert_eq!(clean_reply("\"Seraphina: 고마워요! 놀러 와요\"", "Seraphina"), "고마워요! 놀러 와요");

    let k = react_parts(&post, "Min", &accounts);
    assert!(k.rules.contains("Min just posted") && k.accounts.contains("- Aria: A knight in training.") && k.message.starts_with("[Post]"));
    let outcome = parse_react(
        r#"{"likes":"12","comments":[{"author":"aria","text":"멋져요"},{"author":"Min","text":"자화자찬"},{"author":"bakery","text":"🍞"}]}"#,
        &post.id,
        "Min",
        &accounts,
        5,
    )
    .unwrap();
    assert_eq!(outcome.likes, Some(12));
    assert_eq!(
        outcome
            .comments
            .iter()
            .map(|c| (c.author_kind.as_str(), c.author_name.as_str()))
            .collect::<Vec<_>>(),
        [("character", "Aria"), ("extra", "bakery")]
    );
    assert!(parse_react("{}", &post.id, "Min", &accounts, 5).is_err());

    let after = save_react(&db, &post, outcome).await.unwrap();
    assert_eq!((after.likes, after.comments.len()), (12, 3));
}

/// 5-M-11: 기본 SNS 프리셋으로 조립 — 지시·계정 자리, 월드인포(캐릭터 로어북의 상시 항목·최근 일 키워드), 프리셋의 응답 몫
#[tokio::test]
async fn assembles_with_the_sns_preset_and_world_info() {
    let db = pool().await;
    let phone_conv = new_conv(&db, "sera", "phone", "Seraphina").await;
    say(&db, &phone_conv, 1, "user", "약초 시장 같이 가요", None).await;
    sqlx::query("INSERT INTO worldinfo_books (id, name) VALUES ('b1', 'Eldoria'), ('b2', 'Other')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO character_worldinfo (character_id, book_id) VALUES ('sera', 'b1')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO worldinfo_entries (id, book_id, keys, content, constant) VALUES
         ('e1', 'b1', '[]', 'Eldoria is a quiet forest kingdom.', 1),
         ('e2', 'b1', '[\"약초 시장\"]', 'The herb market opens on Sundays.', 0),
         ('e3', 'b1', '[\"용\"]', 'Dragons sleep in the north.', 0),
         ('e4', 'b2', '[]', 'Not attached to anyone.', 1)",
    )
    .execute(&db)
    .await
    .unwrap();

    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let sources = sources(&db, "persona", "min", &accounts).await.unwrap();
    let (parts, _) = feed_parts(&db, "instagram", "Min", 10, &accounts, &sources, &[], &HashMap::new())
        .await
        .unwrap();
    let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
    let wi = world_info(&db, "persona", "min", &ids, &sources).await.unwrap();
    assert_eq!(wi.len(), 3, "붙은 로어북(b1)의 켜진 항목만");

    let prompt = assemble(&db, DEFAULT_PRESET, "Min", parts, wi).await.unwrap();
    let all: Vec<&str> = prompt.messages.iter().map(|m| m.content.as_str()).collect();
    let joined = all.join("\n---\n");
    assert!(all[0].contains("10 new posts"), "지시가 맨 앞 블록: {joined}");
    assert!(
        joined.contains("Eldoria is a quiet forest kingdom.") && joined.contains("The herb market opens on Sundays."),
        "{joined}"
    );
    assert!(
        !joined.contains("Dragons sleep") && !joined.contains("Not attached"),
        "키워드 없는 항목·안 붙은 로어북은 빠짐"
    );
    assert!(joined.contains("[Accounts]\n- Seraphina") && joined.contains("Write the feed now."), "{joined}");
    assert_eq!((prompt.chat_options.max_tokens, prompt.chat_options.stream), (Some(16000), false));

    assert!(
        assemble(&db, "nope", "Min", react_parts(&saved_post(&db).await, "Min", &accounts), vec![])
            .await
            .is_err(),
        "프리셋이 없으면 오류"
    );
}

async fn saved_post(db: &SqlitePool) -> SnsPost {
    let accounts = accounts(db, "persona", "min").await.unwrap();
    let items = parse_posts(
        r#"{"posts":[{"author":"Seraphina","caption":"x"}]}"#,
        "instagram",
        "persona",
        "min",
        "Min",
        &accounts,
        1,
    )
    .unwrap();
    save_posts(db, items).await.unwrap().remove(0)
}

#[tokio::test]
async fn user_registered_image_reaches_react_and_reply_prompts() {
    let db = pool().await;
    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let mut post = saved_post(&db).await;
    post.caption = String::new();
    post.image_prompt = String::new();
    post.image_path = Some("/tmp/user_photo.png".into());

    let react = react_parts(&post, "Min", &accounts);
    assert_eq!(react.images, vec!["/tmp/user_photo.png"]);
    assert!(react.message.contains("(Photo attached)"), "{}", react.message);

    let react_prompt = assemble(&db, DEFAULT_PRESET, "Min", react, vec![]).await.unwrap();
    let user_msg = react_prompt
        .messages
        .iter()
        .find(|m| m.role == crate::models::ai_service::PromptRole::User)
        .expect("user message");
    assert_eq!(user_msg.images, vec!["/tmp/user_photo.png"]);

    let reply = reply_parts(&db, &post, "Min").await.unwrap();
    assert_eq!(reply.images, vec!["/tmp/user_photo.png"]);
    let reply_prompt = assemble(&db, DEFAULT_PRESET, "Min", reply, vec![]).await.unwrap();
    let reply_user = reply_prompt
        .messages
        .iter()
        .find(|m| m.role == crate::models::ai_service::PromptRole::User)
        .expect("reply user message");
    assert_eq!(reply_user.images, vec!["/tmp/user_photo.png"]);
}

#[tokio::test]
async fn x_and_threadic_parse_meta_prompts_and_replies() {
    let db = pool().await;
    let accounts = accounts(&db, "persona", "min").await.unwrap();
    let sources = sources(&db, "persona", "min", &accounts).await.unwrap();
    let now = 1_800_000_000_000;

    // X feed prompt & metadata parsing (reposts, views, verified, quoted)
    let (x_parts, _) = feed_parts(&db, "x", "Min", 8, &accounts, &sources, &[], &HashMap::new()).await.unwrap();
    assert!(x_parts.rules.contains("X (formerly Twitter)") && x_parts.rules.contains("8 new posts"));
    let x_json = r#"{"posts":[{"author":"Seraphina","handle":"sera_leaf","caption":"비 온 뒤 숲 냄새 너무 좋다 #엘도리아","likes":55,"reposts":14,"views":2100,"verified":true,"quoted":{"author":"Aria","handle":"@aria_k","text":"오늘 훈련 취소됨!!"},"minutesAgo":10}]}"#;
    let x_items = parse_posts(x_json, "x", "persona", "min", "Min", &accounts, now).unwrap();
    let x_saved = save_posts(&db, x_items).await.unwrap();
    let x_post = &x_saved[0];
    let x_meta = x_post.meta.as_ref().unwrap();
    assert_eq!(x_meta["reposts"], 14);
    assert_eq!(x_meta["views"], 2100);
    assert_eq!(x_meta["verified"], true);
    assert_eq!(x_meta["quoted"]["handle"], "aria_k");

    // X reaction updates reposts in meta
    let x_react = parse_react(
        r#"{"likes":20,"reposts":5,"comments":[{"author":"Aria","text":"RT함"}]}"#,
        &x_post.id,
        "Min",
        &accounts,
        now,
    )
    .unwrap();
    let x_after = save_react(&db, x_post, x_react).await.unwrap();
    assert_eq!(x_after.meta.as_ref().unwrap()["reposts"], 14); // max(prev 14, new 5)
    let x_react2 = parse_react(r#"{"likes":99,"reposts":30,"comments":[]}"#, &x_after.id, "Min", &accounts, now).unwrap();
    let x_after2 = save_react(&db, &x_after, x_react2).await.unwrap();
    assert_eq!(x_after2.meta.as_ref().unwrap()["reposts"], 30);

    // Threadic feed prompt & metadata parsing (board, title, anonymous default, >>N format)
    let (th_parts, _) = feed_parts(&db, "threadic", "Min", 6, &accounts, &sources, &[], &HashMap::new()).await.unwrap();
    assert!(th_parts.rules.contains("Threadic") && th_parts.message.contains("Write the threads now."));
    let th_json = r#"{"posts":[{"board":"잡담","title":"오늘 숲길에서 본 사람","author":"","caption":"약초 바구니 들고 가던데 분위기 미침","likes":9,"minutesAgo":15,"comments":[{"author":"","text":">>1 세라피나 아님?"}]}]}"#;
    let th_items = parse_posts(th_json, "threadic", "persona", "min", "Min", &accounts, now).unwrap();
    let th_saved = save_posts(&db, th_items).await.unwrap();
    let th_post = &th_saved[0];
    assert_eq!(th_post.author_name, "이름없음");
    assert_eq!(th_post.meta.as_ref().unwrap()["board"], "잡담");
    assert_eq!(th_post.meta.as_ref().unwrap()["title"], "오늘 숲길에서 본 사람");
    assert_eq!(th_post.comments[0].author_name, "이름없음");

    let th_reply_parts = reply_parts(&db, th_post, "Min").await.unwrap();
    assert!(th_reply_parts.message.contains("[Board: 잡담] 오늘 숲길에서 본 사람"));
    assert!(th_reply_parts.message.contains(">>1 (이름없음):"));
    assert!(th_reply_parts.message.contains(">>2 (이름없음): >>1 세라피나 아님?"));
    assert_eq!(
        parse_threadic_replies(
            r#"{"comments":[{"author":"스레주","text":">>2 헐 맞음!"},{"author":"이름없음","text":">>3 나도 아까 봄ㅋㅋ"},{"author":"Min","text":">>1 내 이름이면 익명 폴백"}]}"#,
            th_post,
            "Min"
        ),
        vec![
            ("스레주".to_string(), ">>2 헐 맞음!".to_string()),
            ("이름없음".to_string(), ">>3 나도 아까 봄ㅋㅋ".to_string()),
            ("이름없음".to_string(), ">>1 내 이름이면 익명 폴백".to_string()),
        ]
    );
    assert_eq!(
        parse_threadic_replies(r#"{"author":"스레주","text":">>2 단일 객체 호환"}"#, th_post, "Min"),
        vec![("스레주".to_string(), ">>2 단일 객체 호환".to_string())]
    );
    assert_eq!(
        parse_threadic_replies(
            r#"[{"author":"","text":">>2 배열 형식"},{"author":"스레주","text":">>3 두번째"}]"#,
            th_post,
            "Min"
        ),
        vec![
            ("이름없음".to_string(), ">>2 배열 형식".to_string()),
            ("스레주".to_string(), ">>3 두번째".to_string()),
        ]
    );
}
