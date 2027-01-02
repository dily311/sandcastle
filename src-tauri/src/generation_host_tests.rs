use super::phase3::everything;
use super::*;
use crate::ipc::LoreOriginalV1 as Original;
use s::{MemberInput, StartFrom, StartInput};
use serde_json::json;

fn tie(always: bool, words: &[&str]) -> s::HostTie {
    s::HostTie {
        id: "h".into(),
        always,
        keys: words.iter().map(|w| w.to_string()).collect(),
        ..Default::default()
    }
}
fn add(tx: &Tx<'_>, name: &str, about: &str, always: bool, words: &[&str]) -> s::Result<String> {
    let card = json!({ "description": about }).to_string();
    let input = MemberInput {
        id: None,
        name: name.into(),
        card_json: Some(card),
        tie: tie(always, words),
    };
    Ok(s::upsert_member(tx, input)?.id)
}
fn own(tx: &Tx<'_>, kind: &str, scope: &str, owner: &str, data: serde_json::Value) -> s::Result<s::LibraryItem> {
    let input = s::LibraryInput {
        id: None,
        kind: kind.into(),
        name: kind.into(),
        scope: scope.into(),
        scope_id: Some(owner.into()),
        enabled: true,
        sort_order: 0,
        data_json: data.to_string(),
        raw_json: None,
    };
    s::library_upsert(tx, input)
}
fn lore(text: &str) -> serde_json::Value {
    json!({"entries":[{"uid":"1","constant":true,"content":text}]})
}
fn from_card() -> StartInput {
    StartInput {
        from: StartFrom::Host("h".into()),
        title: None,
        persona_id: Some("me".into()),
        cast_ids: None,
        opener_id: None,
        openings: vec!["비가 온다.".into(), "눈이 온다.".into()],
        meta_json: None,
        writes_first: false,
    }
}
fn cast_names(tx: &Tx<'_>, story: &str) -> s::Result<Vec<String>> {
    Ok(s::list_cast(tx, story)?.into_iter().filter(|c| c.kind != "persona").map(|c| c.name).collect())
}
/// A card of three people with a lorebook and a regex.
async fn card(env: &Env) -> Vec<String> {
    env.sql(
        "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('h','비 오는 거리','character',0,0),('me','나','persona',0,0);
 UPDATE person SET card_json='{\"description\":\"{{char}}: 비가 그치지 않는다\"}' WHERE id='h';",
    )
    .await;
    env.store
        .db
        .execute_write(|tx| {
            own(tx, "lorebook", "character", "h", lore("우산은 금지다"))?;
            own(
                tx,
                "regex",
                "character",
                "h",
                json!([{"scriptName":"r","findRegex":"/비가/g","replaceString":"장대비가","placement":[2]}]),
            )?;
            Ok(vec![
                add(tx, "하나", "{{char}}는 우체부", true, &[])?,
                add(tx, "두리", "두리는 요리사", false, &["수프"])?,
                add(tx, "세나", "세나는 고양이", true, &[])?,
            ])
        })
        .await
        .unwrap()
}
async fn told(env: &Env, story: &str, channel: &str, speakers: &[String], words: &str) -> Prepared {
    let spec = GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        story_id: story.into(),
        channel: channel.into(),
        speaker_ids: speakers.to_vec(),
        audience_ids: speakers.iter().cloned().chain(["me".into()]).collect(),
        user_actor_id: Some("me".into()),
        place: None,
        user_message_literal: false,
        user_message_body: Some(words.into()),
        ..input("told")
    };
    prepare(&env.store, spec).await.unwrap()
}

#[tokio::test]
async fn a_card_starts_a_story_with_its_people_lore_and_rules() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let story = env
        .store
        .db
        .execute_write(|tx| {
            let story = s::start_story(tx, from_card())?;
            assert_eq!(story.title, "비 오는 거리");
            assert_eq!(cast_names(tx, &story.id)?, ["하나", "두리", "세나"]);
            let opening = &s::timeline(tx, &story.id, None, &[], 9)?.events[0];
            assert_eq!((opening.actor_id.as_deref(), opening.audience_ids.len()), (None, 4));
            Ok(story.id)
        })
        .await
        .unwrap();
    let all = told(&env, &story, "scene", &people, "안녕").await.request.zones;
    let text = everything(&all);
    for words in [
        "비 오는 거리: 비가 그치지",
        "우산은 금지다",
        "하나는 우체부",
        "[Name|mood]",
        "하나, 두리, 세나",
        "장대비가 온다",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(!text.contains("두리는 요리사"));
    let soup = told(&env, &story, "scene", &people, "수프 냄새가 난다").await.request.zones;
    assert!(soup.dynamic_context.contains("두리는 요리사"));
    assert_eq!(soup.fixed_system, all.fixed_system);

    let one = told(&env, &story, "scene", &people[..1], "안녕").await.request.zones;
    assert_eq!(one.fixed_system, all.fixed_system);
    assert!(one.dynamic_context.contains("only 하나 speaks"));
    env.close().await;
}

#[tokio::test]
async fn changing_the_lore_of_a_card_reaches_every_story_of_it() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let stories = env
        .store
        .db
        .execute_write(|tx| {
            let stories = [s::start_story(tx, from_card())?.id, s::start_story(tx, from_card())?.id];
            let book = s::library_list(tx, Some("lorebook"), false)?.remove(0);
            s::library_upsert(
                tx,
                s::LibraryInput {
                    id: Some(book.id),
                    kind: book.kind,
                    name: book.name,
                    scope: book.scope,
                    scope_id: book.scope_id,
                    enabled: true,
                    sort_order: 0,
                    data_json: lore("우산은 비싸다").to_string(),
                    raw_json: None,
                },
            )?;
            Ok(stories)
        })
        .await
        .unwrap();
    for story in stories {
        let text = everything(&told(&env, &story, "scene", &people, "안녕").await.request.zones);
        assert!(text.contains("우산은 비싸다") && !text.contains("금지다"));
    }
    env.close().await;
}

#[tokio::test]
async fn on_the_phone_someone_absent_does_not_know_the_scene() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let (first, second, gone) = (people[0].clone(), people[1].clone(), people[1..].to_vec());
    let story = env
        .store
        .db
        .execute_write(move |tx| {
            let id = s::start_story(tx, from_card())?.id;
            assert!(s::absent(tx, &id)?.is_empty());
            let left = s::set_absent(tx, &id, gone.clone(), "두리와 세나가 나갔다".into())?;
            assert_eq!((left.audience_ids.len(), s::absent(tx, &id)?), (4, gone));
            let secret = s::AppendEventInput {
                story_id: id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "user".into(),
                actor_id: Some("me".into()),
                place: None,
                body: "금고 번호는 7이야".into(),
                audience_ids: vec!["me".into(), first],
                at_ms: None,
                meta_json: None,
            };
            s::append_event(tx, secret)?;
            Ok(id)
        })
        .await
        .unwrap();
    let mut pair = ["me".to_owned(), second.clone()];
    pair.sort();
    let channel = env
        .store
        .db
        .execute_read(move |_| s::canonical_pair_channel("dm", &pair[0], &pair[1]))
        .await
        .unwrap();
    let text = everything(&told(&env, &story, &channel, &[second], "번호 알아?").await.request.zones);
    assert!(
        !text.contains("금고 번호는 7") && text.contains("비가 그치지") && !text.contains("하나는 우체부"),
        "{text}"
    );
    let scene = everything(&told(&env, &story, "scene", &people[1..2], "번호 알아?").await.request.zones);
    assert!(scene.contains("금고 번호는 7"));
    env.close().await;
}

#[tokio::test]
async fn someone_added_to_a_card_joins_its_stories_except_where_taken_out() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let gone = people[2].clone();
    env.store
        .db
        .execute_write(move |tx| {
            let (one, two) = (s::start_story(tx, from_card())?.id, s::start_story(tx, from_card())?.id);
            let plain = s::start_story(
                tx,
                StartInput {
                    from: StartFrom::People(vec!["y".into()]),
                    openings: vec![],
                    ..from_card()
                },
            )?
            .id;
            s::soft_delete(tx, "story", &two)?;
            s::remove_cast_member(tx, &one, &gone)?;
            add(tx, "네오", "네오는 새 손님", true, &[])?;
            s::settle_hosts(tx)?;
            assert!(!s::settle_hosts(tx)?);
            s::extras::restore_trash(tx, "story", &two)?;
            assert_eq!(cast_names(tx, &one)?, ["하나", "두리", "네오"]);
            let mut both = cast_names(tx, &two)?;
            both.sort();
            assert_eq!(both, ["네오", "두리", "세나", "하나"]);
            assert_eq!(cast_names(tx, &plain)?, ["Yuna"]);

            s::add_cast_member(tx, &one, &gone)?;
            assert!(cast_names(tx, &one)?.contains(&"세나".to_owned()));
            s::release_member(tx, &gone)?;
            assert!(cast_names(tx, &one)?.contains(&"세나".to_owned()));
            assert_eq!(s::host_cast(tx, "h")?.len(), 3);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn a_memory_is_found_by_another_name_of_the_person() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let (first, everyone) = (people[0].clone(), people.clone());
    let story = env
        .store
        .db
        .execute_write(move |tx| {
            let known = s::person(tx, &first)?;
            let tie = s::HostTie {
                aliases: vec!["우체통".into()],
                ..tie(true, &[])
            };
            s::upsert_member(
                tx,
                MemberInput {
                    id: Some(first.clone()),
                    name: known.name,
                    card_json: None,
                    tie,
                },
            )?;
            let story = s::start_story(tx, from_card())?.id;
            // Alike but for whose they are.
            for (topic, summary, owner) in [("a", "빵을 샀다", 1), ("b", "편지를 읽었다", 0), ("c", "길을 걸었다", 2)] {
                memory_core::upsert_character_memory(
                    tx,
                    memory_core::CharacterMemoryInput {
                        story_id: story.clone(),
                        owner_id: everyone[owner].clone(),
                        topic_key: topic.into(),
                        summary: summary.into(),
                        origin_seq: Some(1),
                        ..Default::default()
                    },
                )?;
            }
            Ok(story)
        })
        .await
        .unwrap();
    let ready = told(&env, &story, "scene", &people, "우체통한테 물어볼까").await;
    assert_eq!(ready.snapshot.recall.used_memories[0].label, "b");
    env.close().await;
}

#[tokio::test]
async fn entries_of_a_lorebook_become_people_and_are_turned_off() {
    let env = Env::new(None).await;
    card(&env).await;
    env.store
        .db
        .execute_write(|tx| {
            let book = json!({"entries":{"0":{"uid":0,"key":["미나"],"comment":"미나","content":"미나는 화가"},"1":{"uid":1,"key":["거리"],"comment":"거리","content":"긴 거리"},"2":{"uid":2,"key":["준"],"comment":"","content":"준은 기자","disable":false}}});
            let id = own(tx, "lorebook", "character", "h", book)?.id;
            let entries = |tx: &Tx<'_>| {
                let item = s::library_list(tx, Some("lorebook"), false)?.into_iter().find(|i| i.id == id).unwrap();
                let book = tavern::parse_lorebook(item.data_json.as_bytes()).unwrap();
                Ok::<_, s::StoryCoreError>(book.entries.into_iter().map(|e| (e.uid, e.enabled)).collect::<Vec<_>>())
            };
            crate::ipc::host_commands::from_lorebook(tx, "h", &id, &["0".into(), "2".into()], Original::Disable)?;
            assert_eq!(entries(tx)?, [("0".into(), false), ("1".into(), true), ("2".into(), false)]);
            let names: Vec<_> = s::host_cast(tx, "h")?.into_iter().map(|(p, t)| (p.name, t.keys)).collect();
            assert_eq!(names[3..], [("미나".to_owned(), vec!["미나".to_owned()]), ("준".to_owned(), vec!["준".to_owned()])]);
            crate::ipc::host_commands::from_lorebook(tx, "h", &id, &["1".into()], Original::Delete)?;
            assert_eq!(entries(tx)?.len(), 2);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn copies_stand_alone_and_a_card_goes_to_the_trash_with_its_people() {
    let env = Env::new(None).await;
    let people = card(&env).await;
    let first = people[0].clone();
    env.store
        .db
        .execute_write(move |tx| {
            own(tx, "lorebook", "character", "y", lore("유나의 비밀"))?;
            let copy = s::copy_person(tx, "y", Some("h"))?;
            assert_eq!((copy.kind.as_str(), s::tie_of(&copy).unwrap().order), ("cast", 3));
            assert_eq!(s::person(tx, "y")?.kind, "character");
            let out = s::copy_person(tx, &first, None)?;
            assert_eq!((out.kind.as_str(), s::tie_of(&out)), ("character", None));
            let books = |tx: &Tx<'_>| Ok::<_, s::StoryCoreError>(s::library_list(tx, Some("lorebook"), false)?.len());
            assert_eq!(books(tx)?, 3);

            let story = s::start_story(tx, from_card())?.id;
            s::soft_delete(tx, "person", "h")?;
            assert!(s::host_cast(tx, "h")?.is_empty());
            assert_eq!(books(tx)?, 1);
            assert_eq!(s::timeline(tx, &story, None, &[], 9)?.events.len(), 1);
            s::extras::restore_trash(tx, "person", "h")?;
            assert_eq!((s::host_cast(tx, "h")?.len(), books(tx)?), (4, 3));
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn starting_again_keeps_the_setup_and_nothing_that_happened() {
    let env = Env::new(None).await;
    card(&env).await;
    env.store
        .db
        .execute_write(|tx| {
            let old = s::start_story(
                tx,
                StartInput {
                    meta_json: Some(json!({"generation":{"profileId":"p"},"authorNote":{"text":"x"}}).to_string()),
                    ..from_card()
                },
            )?;
            let left = s::list_cast(tx, &old.id)?.into_iter().find(|c| c.name == "두리").unwrap().person_id;
            s::remove_cast_member(tx, &old.id, &left)?;
            let rule = own(
                tx,
                "regex",
                "story",
                &old.id,
                json!([{"scriptName":"a","findRegex":"a","replaceString":"b","placement":[2]}]),
            )?;
            let sena = s::list_cast(tx, &old.id)?.into_iter().find(|c| c.name == "세나").unwrap().person_id;
            let sleep = s::schedule::Routine {
                id: "r".into(),
                precedence: String::new(),
                scope: "*".into(),
                mask: 127,
                start: 0,
                end: 60,
                status: "sleep".into(),
                place: String::new(),
                label: String::new(),
            };
            s::schedule::upsert_routine(tx, &old.id, &sena, &sleep)?;

            let new = s::start_story(
                tx,
                StartInput {
                    from: StartFrom::Story(old.id.clone()),
                    persona_id: None,
                    openings: vec![],
                    ..from_card()
                },
            )?;
            assert_eq!(cast_names(tx, &new.id)?, ["하나", "세나"]);
            assert_eq!(new.persona_id.as_deref(), Some("me"));
            assert!(new.meta_json.contains("profileId") && !new.meta_json.contains("authorNote"));
            assert!(s::timeline(tx, &new.id, None, &[], 9)?.events.is_empty());
            assert_eq!(s::schedule::list_routines(tx, &new.id, None)?.len(), 1);
            s::library_soft_delete(tx, &rule.id)?;
            let rules = s::library_in_scope(tx, &new.id, "regex")?;
            assert_eq!(rules.iter().filter(|i| i.scope == "story").count(), 1);
            let before = s::list_stories(tx, false)?.len();
            let broken = StartInput {
                cast_ids: Some(vec!["nobody".into()]),
                ..from_card()
            };
            assert!(s::start_story(tx, broken).is_err());
            assert_eq!(s::list_stories(tx, false)?.len(), before);
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}
