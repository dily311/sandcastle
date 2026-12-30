use super::phase4::{loopback, reply};
use super::*;
use crate::{ipc::phone_contract::ThreadExportFormatV1, phone};
use serde_json::{json, Value};

/// The phone of Me with two people. Yuna and Minji each have a room of their own.
pub(super) async fn daily() -> Env {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "UPDATE person SET card_json='{\"data\":{\"description\":\"등대지기의 딸\"}}' WHERE id='y'; UPDATE person SET name='Me',kind='persona' WHERE id='m';
                 INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('n','Minji','character',0,0),('gone','Sora','character',0,0),('other','Other','persona',9,0);",
            )?;
            let daily = s::CreateStoryInput {
                id: Some("daily-m".into()),
                title: "폰".into(),
                persona_id: Some("m".into()),
                clock_driver: "realtime".into(),
                initial_clock_at_ms: 0,
                clock_cap_hours: None,
                meta_json: Some(json!({"daily":true,"contacts":{"hidden":["gone"]}}).to_string()),
            };
            s::create_story(tx, daily)?;
            for who in ["y", "n", "gone"] {
                s::add_cast_member(tx, "daily-m", who)?;
            }
            let mut rooms = json!({});
            for (who, words) in [("y", ["비가 와", "우산 가져갈게"]), ("n", ["비밀인데", "말하지 마"])] {
                let input = s::ThreadInput {
                    id: None,
                    story_id: "daily-m".into(),
                    channel: "dm:new".into(),
                    kind: "dm".into(),
                    title: who.into(),
                    participants: vec!["m".into(), who.into()],
                    muted: false,
                };
                let room = s::upsert_thread(tx, input)?.input.channel;
                for (i, body) in words.into_iter().enumerate() {
                    say(tx, &room, if i == 0 { who } else { "m" }, &["m", who], body)?;
                }
                rooms[&room] = json!({"pinned":true});
            }
            let mut meta: Value = serde_json::from_str(&s::story(tx, "daily-m")?.meta_json).unwrap();
            meta["later"] = rooms.as_object().unwrap().keys().map(|room| json!({"channel":room,"body":"later"})).collect();
            meta["rooms"] = rooms;
            tx.execute("UPDATE story SET meta_json=? WHERE id='daily-m'", [meta.to_string()])?;
            Ok(())
        })
        .await
        .unwrap();
    env
}
fn say(tx: &Tx<'_>, room: &str, who: &str, audience: &[&str], body: &str) -> s::Result<i64> {
    let event = s::AppendEventInput {
        story_id: "daily-m".into(),
        uid: None,
        channel: room.into(),
        kind: if who == "m" { "user" } else { "assistant" }.into(),
        actor_id: Some(who.into()),
        place: None,
        body: body.into(),
        audience_ids: audience.iter().map(|x| x.to_string()).collect(),
        at_ms: None,
        meta_json: None,
    };
    Ok(s::append_event(tx, event)?.seq)
}
fn room_with(tx: &Tx<'_>, who: &str) -> s::Result<String> {
    Ok(tx.query_row("SELECT channel FROM story_threads WHERE story_id='daily-m' AND title=?", [who], |r| r.get(0))?)
}

#[tokio::test]
async fn rooms_are_emptied_together_and_leave_the_others_alone() {
    let env = daily().await;
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let (yuna, minji) = (room_with(tx, "y")?, room_with(tx, "n")?);
            let rooms = s::list_threads(tx, "daily-m", "m")?;
            let room = rooms.iter().find(|x| x.input.channel == yuna).unwrap();
            let (seq, words) = room.said.clone().unwrap();
            assert_eq!((words.as_str(), room.unread), ("우산 가져갈게", 2), "a list of rooms shows what was said last");
            let id = room.input.id.clone().unwrap();
            assert_eq!(s::mark_thread_read(tx, "daily-m", &id, "m", Some(seq - 1))?.unread, 1);
            let branch = s::fork_story(tx, "daily-m", Some(s::timeline(tx, "daily-m", None, &[], 1)?.events[0].seq), "만남")?.id;
            assert_eq!(s::clear_rooms(tx, hook.as_ref(), "daily-m", std::slice::from_ref(&yuna))?, 2);
            let said = |story: &str, room: &str| s::timeline(tx, story, Some(room), &[], 9).unwrap().events.len();
            assert_eq!([said("daily-m", &yuna), said("daily-m", &minji), said(&branch, &yuna)], [0, 2, 2]);
            assert_eq!(s::list_threads(tx, "daily-m", "m")?.len(), 1);
            let meta: Value = serde_json::from_str(&s::story(tx, "daily-m")?.meta_json).unwrap();
            assert_eq!(meta["rooms"], json!({ &minji: {"pinned":true} }));
            assert_eq!(meta["later"].as_array().unwrap().len(), 1);
            // One room that cannot be emptied keeps all of them.
            assert!(s::clear_rooms(tx, hook.as_ref(), "daily-m", &["scene".into()]).is_err());
            Ok(())
        })
        .await
        .unwrap();
    let hook = env.store.hook.clone();
    let failed = env.store.db.execute_write(move |tx| {
        let minji = room_with(tx, "n")?;
        s::clear_rooms(tx, hook.as_ref(), "daily-m", &[minji, "feed".into()])
    });
    assert!(failed.await.is_err());
    assert_eq!(env.count("SELECT count(*) FROM event WHERE story_id='daily-m' AND deleted=0").await, 2);
    env.close().await;
}

#[tokio::test]
async fn owners_tell_how_much_each_phone_holds() {
    let env = daily().await;
    let owners = env
        .store
        .db
        .execute_write(|tx| {
            let (wall, unused) = ("a".repeat(64), "b".repeat(64));
            for (sha, size) in [(&wall, 700), (&unused, 9_000)] {
                tx.execute(
                    "INSERT INTO sync_blobs(sha256,mime_type,byte_len,created_at) VALUES(?,'image/png',?,0)",
                    (sha, size),
                )?;
            }
            let room = room_with(tx, "y")?;
            let seq = say(tx, &room, "m", &["m", "y"], "")?;
            tx.execute(
                "UPDATE event SET meta_json=? WHERE story_id='daily-m' AND seq=?",
                (json!({"attachments":[wall]}).to_string(), seq),
            )?;
            tx.execute(
                "UPDATE story SET meta_json=json_set(meta_json,'$.phoneLook',json(?)) WHERE id='daily-m'",
                [json!({"wall":wall}).to_string()],
            )?;
            s::phone_owners(tx)
        })
        .await
        .unwrap();
    let mine = owners.iter().find(|o| o.persona_id == "m").unwrap();
    assert_eq!((mine.contacts, mine.rooms, mine.messages, mine.picture_bytes), (2, 2, 5, 700));
    let other = owners.iter().find(|o| o.persona_id == "other").unwrap();
    assert_eq!((other.story_id.as_deref(), other.contacts, other.messages), (None, 0, 0));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_profile_is_written_from_what_the_person_lived_through() {
    let env = daily().await;
    let server = loopback(&env).await;
    let write = |env: &Env| {
        let store = env.store.clone();
        tokio::spawn(async move { phone::write_profile(&store, "daily-m".into(), "y".into(), "p".into(), None).await })
    };
    let asked = write(&env);
    let sent = reply(
        &server,
        200,
        "```json\n{\"status\":\"비 오는 날\",\"note\":\"우산은\\n하나면 돼\",\"songTitle\":\"Rain\",\"songArtist\":\"\"}\n```",
    )
    .await;
    let words = asked.await.unwrap().unwrap();
    assert_eq!(
        (words.status.as_deref(), words.note.as_deref()),
        (Some("비 오는 날"), Some("우산은\n하나면 돼"))
    );
    assert_eq!((words.song_title.as_deref(), words.song_artist), (Some("Rain"), None));
    assert!(sent.contains("등대지기의 딸") && sent.contains("우산 가져갈게") && sent.contains("in Korean"));
    assert!(!sent.contains("비밀인데"), "what Minji said is not Yuna's to know");
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 1);

    let asked = write(&env);
    reply(&server, 200, "I cannot do that.").await;
    assert_eq!(asked.await.unwrap().unwrap_err().code(), "PROFILE_UNREADABLE");
    env.close().await;
}

#[test]
fn a_broken_profile_still_gives_what_can_be_read() {
    let read = |raw: &str| phone::profile_in(raw).map(|p| [p.status, p.note, p.song_title, p.song_artist].map(Option::unwrap_or_default));
    let [cut, loose] = [
        r#"{"status": "말해 \"뭐해\"", "note": "끊긴"#,
        r#"status: "안녕", 'songTitle' : 'Blue', "note": null}"#,
    ];
    assert_eq!(read(cut).unwrap(), ["말해 \"뭐해\"", "끊긴", "", ""]);
    assert_eq!(read(loose).unwrap(), ["안녕", "", "Blue", ""]);
    for bad in ["", "status", "{\"status\":3}", "{\"status\":\"\"}"] {
        assert!(read(bad).is_none(), "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn refreshing_feed_writes_posts_comments_and_likes_only_for_visible_contacts() {
    let env = daily().await;
    let existing_seq = env
        .store
        .db
        .execute_write(|tx| {
            let ev = s::sns_create_post(
                tx,
                s::SnsPostInput {
                    story_id: "daily-m".into(),
                    channel: "feed".into(),
                    actor_id: "m".into(),
                    audience_ids: vec!["m".into(), "y".into(), "n".into()],
                    body: "오늘 바다 예쁘다".into(),
                    tags: vec![],
                    repost_of_seq: None,
                    at_ms: None,
                },
            )?;
            Ok(ev.seq)
        })
        .await
        .unwrap();
    let server = loopback(&env).await;
    let refresh = |env: &Env| {
        let store = env.store.clone();
        tokio::spawn(async move {
            let fence = store.db.execute_read(|tx| s::VisibilityFence::default().pinned(tx)).await.unwrap();
            phone::refresh_feed(&store, "daily-m".into(), "p".into(), None, fence).await
        })
    };
    let asked = refresh(&env);
    let body = json!({
        "posts": [
            {"author": "Yuna", "body": "비 그친 뒤 등대 앞이 맑다"},
            {"author": "Sora", "body": "숨겨진 연락처 글은 무시되어야 한다"},
            {"author": "Me", "body": "사용자 사칭 글도 무시되어야 한다"}
        ],
        "comments": [
            {"postSeq": existing_seq.to_string(), "author": "Minji", "body": "나도 가고 싶다!"}
        ],
        "likes": [
            {"postSeq": existing_seq, "author": "Yuna"},
            {"postSeq": existing_seq, "author": "Yuna"}
        ]
    });
    let sent = reply(&server, 200, &format!("```json\n{body}\n```")).await;
    let added = asked.await.unwrap().unwrap();
    assert_eq!((added.posts, added.comments, added.reactions), (1, 1, 1));
    assert!(sent.contains("Yuna") && sent.contains("Minji") && sent.contains("오늘 바다 예쁘다"));
    assert!(!sent.contains("Sora"), "hidden contact must stay out of the feed prompt");

    let feed = env
        .store
        .db
        .execute_read(|tx| s::sns_list_feed(tx, "daily-m", "feed", &["m".into()], 20))
        .await
        .unwrap();
    assert_eq!(feed.len(), 2);
    assert!(feed
        .iter()
        .any(|p| p.event.actor_id.as_deref() == Some("y") && p.event.body == "비 그친 뒤 등대 앞이 맑다"));
    let mine = feed.iter().find(|p| p.event.seq == existing_seq).unwrap();
    assert_eq!(mine.comments.len(), 1);
    assert_eq!(mine.comments[0].event.actor_id.as_deref(), Some("n"));
    assert_eq!(mine.reactions.get("like").map(Vec::as_slice), Some(&["y".to_string()][..]));

    // A second refresh asking Yuna to like the same post does not unlike it.
    let asked = refresh(&env);
    let again = json!({
        "posts": [{"author": "Minji", "body": "저녁 산책"}],
        "likes": [{"postSeq": existing_seq, "author": "Yuna"}]
    });
    reply(&server, 200, &again.to_string()).await;
    let added = asked.await.unwrap().unwrap();
    assert_eq!((added.posts, added.comments, added.reactions), (1, 0, 0));
    let feed = env
        .store
        .db
        .execute_read(|tx| s::sns_list_feed(tx, "daily-m", "feed", &["m".into()], 20))
        .await
        .unwrap();
    let mine = feed.iter().find(|p| p.event.seq == existing_seq).unwrap();
    assert_eq!(mine.reactions.get("like").map(Vec::as_slice), Some(&["y".to_string()][..]));

    let asked = refresh(&env);
    reply(&server, 200, "not json").await;
    assert_eq!(asked.await.unwrap().unwrap_err().code(), "FEED_UNREADABLE");
    env.close().await;
}

#[tokio::test]
async fn a_room_is_saved_as_a_file() {
    let env = daily().await;
    let [txt, jsonl] = env
        .store
        .db
        .execute_read(|tx| {
            let room = room_with(tx, "y")?;
            Ok([ThreadExportFormatV1::Txt, ThreadExportFormatV1::Jsonl].map(|format| phone::export_room(tx, "daily-m", &room, format).unwrap()))
        })
        .await
        .unwrap();
    assert_eq!(txt.0, "y");
    assert!(txt.1.contains("] Yuna: 비가 와\n") && txt.1.ends_with("우산 가져갈게\n") && !txt.1.contains("비밀"));
    assert_eq!(jsonl.1.lines().count(), 3);
    env.close().await;
}

/// cargo test -p sandcastle --release --lib a_long_room -- --ignored --nocapture
#[tokio::test]
#[ignore = "measures how long emptying a room takes"]
async fn a_long_room_is_emptied_quickly() {
    let env = Env::new(None).await;
    scale::long_story(&env, 50_000, 0).await;
    let hook = env.store.hook.clone();
    let at = std::time::Instant::now();
    let one = hook.clone();
    let deleted = env
        .store
        .db
        .execute_write(move |tx| s::mutate_event(tx, one.as_ref(), "s", 49_999, s::EventMutation::SoftDelete));
    deleted.await.unwrap();
    println!("one message of 50,000: {} ms", at.elapsed().as_millis());
    let at = std::time::Instant::now();
    let cleared = env
        .store
        .db
        .execute_write(move |tx| s::clear_rooms(tx, hook.as_ref(), "s", &["dm:p_scale".into()]))
        .await
        .unwrap();
    println!("{cleared} messages of 50,000: {} ms", at.elapsed().as_millis());
    env.close().await;
}
