use super::*;
use serde_json::json;
fn item(kind: &str, id: &str, data: serde_json::Value) -> s::LibraryInput {
    s::LibraryInput {
        id: Some(id.into()),
        kind: kind.into(),
        scope: "story".into(),
        scope_id: Some("s".into()),
        enabled: true,
        name: id.into(),
        sort_order: 0,
        data_json: data.to_string(),
        raw_json: None,
    }
}
#[tokio::test]
async fn preview_and_send_rollover() {
    for mode in [0, 1, 2] {
        let env = Env::new(None).await;
        env.store
            .db
            .execute_write(move |tx| {
                for i in 1..=21 {
                    let mut e = event(&input("old"), "past".into(), None);
                    if (mode == 0 && i % 2 == 1) || (mode == 1 && i == 3) {
                        e.kind = "assistant".into();
                    }
                    s::append_event(tx, e)?;
                }
                Ok(())
            })
            .await
            .unwrap();
        let preview = preview_prompt(&env.store, input("r")).await.unwrap();
        let expected = [11, 3, 0][mode];
        assert_eq!(preview.zone1_history_count, [11, 2, 0][mode]);
        assert_eq!(env.count("SELECT count(*) FROM story_library_links").await, 0);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
        let before = prepare(&env.store, input("r")).await.unwrap();
        assert_eq!(preview.plan, ipc::ContextPlanResultV1::try_from(before.plan).unwrap());
        assert_eq!(preview.estimated_microusd, before.estimate.to_string());
        env.start("r").await;
        let done = env.wait("r").await;
        assert_eq!(done.status, TaskStatus::Completed);
        let (hash, epoch, cutoff) = env
            .store
            .db
            .execute_read(|tx| {
                let b = s::library_binding(tx, "s")?;
                Ok((
                    tx.query_row("SELECT prefix_hash FROM cache_diagnostics", [], |r| r.get::<_, String>(0))?,
                    b.epoch,
                    b.cutoff,
                ))
            })
            .await
            .unwrap();
        assert_eq!(preview.prefix_hash, hash);
        assert_eq!(preview.cache_epoch, epoch.to_string());
        assert_eq!(cutoff, i64::from(expected));
        env.close().await;
    }
}
#[tokio::test]
async fn author_note_goes_in_at_its_depth_and_is_not_counted_as_history() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            for body in ["first", "second"] {
                s::append_event(tx, event(&input("old"), body.into(), None))?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let plain = preview_prompt(&env.store, input("r")).await.unwrap();
    assert_eq!(plain.history_messages, 2);
    for (depth, place) in [(0, 2), (1, 1), (50, 0)] {
        let meta = json!({"memo":"only mine","authorNote":{"text":"{{char}} keeps a secret","depth":depth}}).to_string();
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE story SET meta_json=?", [meta])?;
                Ok(())
            })
            .await
            .unwrap();
        let zones = prepare(&env.store, input("r")).await.unwrap().request.zones;
        let at = zones.zone2_messages.iter().position(|m| m.text == "Yuna keeps a secret");
        assert_eq!(at, Some(place), "depth {depth}");
        let everything = format!("{}{}", zones.fixed_system, zones.dynamic_context);
        assert!(!everything.contains("only mine"));
        let preview = preview_prompt(&env.store, input("r")).await.unwrap();
        assert_eq!((preview.history_tokens, preview.history_messages), (plain.history_tokens, 2));
        assert!(preview.input_tokens > plain.input_tokens);
    }
    env.close().await;
}
/// A finished chapter of twelve lines, one of them heard by `heard` only, and two more lines after it.
async fn chapters(env: &Env, heard: &'static [&'static str]) {
    env.store
        .db
        .execute_write(move |tx| {
            for i in 1..=12 {
                let mut e = event(&input("old"), format!("line {i:02}"), None);
                if i == 2 {
                    e.audience_ids = heard.iter().map(|p| p.to_string()).collect();
                }
                s::append_event(tx, e)?;
            }
            for body in ["after one", "after two"] {
                s::append_event(tx, event(&input("old"), body.into(), None))?;
            }
            // Made later than it starts, as when a chapter is cut out of what was already written.
            s::split_chapter(tx, &memory_core::MemoryMutationHook, "s", 12, "Second", vec!["y".into(), "m".into()], false)?;
            Ok(())
        })
        .await
        .unwrap();
}
async fn summarize(env: &Env, chapters: serde_json::Value) -> String {
    let meta = json!({ "chapters": chapters }).to_string();
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE story SET meta_json=?", [meta])?;
            Ok(())
        })
        .await
        .unwrap();
    everything(&prepare(&env.store, input("r")).await.unwrap().request.zones)
}
#[tokio::test]
async fn a_finished_chapter_is_told_by_its_summary_and_latest_lines() {
    let env = Env::new(None).await;
    chapters(&env, &["y", "m"]).await;
    let recent = |n| {
        let patch = crate::app_settings::AppSettingsPatchV1 {
            chapter_recent: Some(n),
            ..Default::default()
        };
        env.store.settings.update(patch).unwrap().chapter_recent
    };
    assert_eq!((recent(99), recent(5)), (10, 5));
    let first = |text: &str, off: bool| json!({"summaries":{"0":{"text":text,"off":off}}});
    let texts = env
        .store
        .db
        .execute_read(|tx| Ok((chapter_text(tx, "s", 0)?, chapter_text(tx, "s", 15)?, chapter_text(tx, "s", 99).is_err())))
        .await
        .unwrap();
    assert!(texts.0.contains("line 01"), "{}", texts.0);
    assert!(texts.0.contains("line 12") && !texts.0.contains("after one"));
    assert!(texts.1.contains("after one") && !texts.1.contains("line 12") && !texts.1.contains("Second") && texts.2);
    let told = summarize(&env, first("They met at sea.", false)).await;
    assert!(told.contains("Chapter summary: They met at sea."), "{told}");
    assert!(!told.contains("line 07") && told.contains("line 08") && told.contains("after two"), "{told}");
    let off = |on| crate::app_settings::AppSettingsPatchV1::remembering(on);
    env.store.settings.update(off(false)).unwrap();
    let whole = summarize(&env, first("They met at sea.", false)).await;
    assert!(whole.contains("line 07") && !whole.contains("Chapter summary"), "{whole}");
    env.store.settings.update(off(true)).unwrap();
    assert!(!told.contains("Second"), "a chapter's name is not something anyone said: {told}");
    for whole in [
        first("They met at sea.", true),
        first("  ", false),
        json!({"summaries":{"15":{"text":"not over yet"}}}),
    ] {
        let told = summarize(&env, whole).await;
        assert!(told.contains("line 01") && !told.contains("Chapter summary"), "{told}");
    }
    env.close().await;
}
#[tokio::test]
async fn a_chapter_can_override_its_recent_originals_with_an_enabled_summary() {
    let env = Env::new(None).await;
    chapters(&env, &["y", "m"]).await;
    env.store
        .settings
        .update(crate::app_settings::AppSettingsPatchV1 {
            chapter_recent: Some(5),
            ..Default::default()
        })
        .unwrap();
    let chapter = |summary: serde_json::Value| json!({"summaries":{"0":summary, "15":{"text":"not finished", "recent":5}}});
    let legacy = summarize(&env, chapter(json!({"text":"They met at sea."}))).await;
    assert!(legacy.contains("line 08") && !legacy.contains("line 07"), "{legacy}");
    let more = summarize(&env, chapter(json!({"text":"They met at sea.", "recent":10}))).await;
    assert!(
        more.contains("Chapter summary: They met at sea.") && more.contains("line 03") && !more.contains("line 02"),
        "{more}"
    );
    assert!(
        more.contains("after one") && more.contains("after two") && !more.contains("not finished"),
        "{more}"
    );
    for recent in [json!(99), json!("bad"), json!(null)] {
        let fallback = summarize(&env, chapter(json!({"text":"They met at sea.", "recent":recent}))).await;
        assert!(
            fallback.contains("Chapter summary: They met at sea.") && fallback.contains("line 08") && !fallback.contains("line 07"),
            "{fallback}"
        );
    }
    for summary in [json!({"text":"They met at sea.", "off":true, "recent":5}), json!({"text":"", "recent":5})] {
        let whole = summarize(&env, chapter(summary)).await;
        assert!(whole.contains("line 01") && !whole.contains("Chapter summary"), "{whole}");
    }
    env.store.settings.update(crate::app_settings::AppSettingsPatchV1::remembering(false)).unwrap();
    let disabled = summarize(&env, chapter(json!({"text":"They met at sea.", "recent":10}))).await;
    assert!(disabled.contains("line 01") && !disabled.contains("Chapter summary"), "{disabled}");
    env.close().await;
}
#[tokio::test]
async fn a_chapter_summary_stands_for_all_of_it_whoever_was_there() {
    let env = Env::new(None).await;
    chapters(&env, &["m"]).await;
    let told = summarize(&env, json!({"summaries":{"0":{"text":"Minji hid the key."}}})).await;
    assert!(told.contains("hid the key") && !told.contains("line 01"), "{told}");
    env.close().await;
}
/// The persona and Yuna talk, Yuna confides in Minji, and Yuna writes to Minji.
async fn secrets(env: &Env) {
    env.store
        .db
        .execute_write(|tx| {
            tx.execute(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Traveler','persona',0,0)",
                [],
            )?;
            tx.execute("UPDATE story SET persona_id='me'", [])?;
            for (body, channel, heard) in [
                ("open talk", "scene", vec!["me", "y"]),
                ("whispered", "scene", vec!["y", "m"]),
                ("letter", "feed", vec!["me", "y", "m"]),
                ("a drawing of it", "notice:illustrations", vec!["me"]),
            ] {
                let mut e = event(&input("old"), body.into(), None);
                if channel == "notice:illustrations" {
                    e.kind = crate::media::ILLUSTRATION.into();
                }
                e.channel = channel.into();
                e.audience_ids = heard.into_iter().map(Into::into).collect();
                s::append_event(tx, e)?;
            }
            Ok(())
        })
        .await
        .unwrap();
}
pub(super) fn everything(z: &p::PromptZones) -> String {
    let turns: Vec<_> = z.zone1_history.iter().chain(&z.zone2_messages).map(|m| m.text.as_str()).collect();
    format!("{}\n{}\n{}", z.fixed_system, z.dynamic_context, turns.join("\n"))
}
#[tokio::test]
async fn every_way_of_telling_reads_everything_and_is_only_told_differently() {
    let env = Env::new(None).await;
    secrets(&env).await;
    use NarratorViewV1::*;
    let asked = prepare(&env.store, input("characters")).await.unwrap().request.zones;
    let prompt = everything(&asked);
    assert!(
        ["open talk", "whispered", "letter", "You are the author"]
            .iter()
            .all(|word| prompt.contains(word)),
        "{prompt}"
    );
    let mut told = vec![];
    for (view, focus, way) in [
        (Omniscient, None, "all-knowing"),
        (Limited, None, "close to Traveler"),
        (Observer, Some("m"), "camera beside Minji"),
        (FirstPerson, Some("y"), "voice of Yuna"),
    ] {
        let mut spec = input(&format!("{view:?}"));
        spec.speaker_ids = if view == Limited { vec![] } else { spec.speaker_ids };
        spec.audience_ids = vec!["me".into()];
        spec.user_message_body = None;
        spec.narrator = Some(NarratorV1 {
            view,
            focus_id: focus.map(Into::into),
        });
        let prompt = everything(&prepare(&env.store, spec.clone()).await.unwrap().request.zones);
        for word in ["open talk", "whispered", "letter", way] {
            assert!(prompt.contains(word), "{view:?} misses {word}: {prompt}");
        }
        assert!(!prompt.contains("a drawing of it") && !prompt.contains("You are the author"));
        assert!(prompt.contains("what Traveler says or does"));
        assert!(!prompt.contains("Speaker"));
        let id = spec.request_id.clone();
        admit(&env.store, &env.mgr, spec).await.unwrap();
        let done = env.wait(&id).await;
        assert_eq!(done.status, TaskStatus::Completed, "{:?}", done.error);
        told.push(id);
    }
    assert_eq!(
        env.count("SELECT count(*) FROM event WHERE kind='assistant' AND actor_id IS NULL").await,
        told.len() as i64
    );
    let mut nobody = input("nobody");
    nobody.speaker_ids.clear();
    assert!(admit(&env.store, &env.mgr, nobody).await.is_err());
    let mut phone = input("phone");
    phone.channel = "feed".into();
    phone.narrator = Some(NarratorV1 {
        view: Omniscient,
        focus_id: None,
    });
    assert!(admit(&env.store, &env.mgr, phone).await.is_err());
    env.close().await;
}
#[tokio::test]
async fn on_the_phone_someone_told_the_story_so_far_knows_what_the_teller_heard() {
    let env = Env::new(None).await;
    secrets(&env).await;
    let ask = |id: &str| {
        let mut spec = input(id);
        spec.channel = s::canonical_pair_channel("dm", "m", "me").unwrap();
        spec.user_actor_id = Some("me".into());
        spec.speaker_ids = vec!["m".into()];
        spec.audience_ids = vec!["m".into(), "me".into()];
        spec
    };
    env.store
        .db
        .execute_write(|tx| {
            memory_core::append_episode(
                tx,
                memory_core::SummaryInput {
                    story_id: "s".into(),
                    lineage_id: "e".into(),
                    start_seq: 1,
                    end_seq: 1,
                    summary: "a day summed up".into(),
                    source_seqs: vec![1],
                    witness_ids: None,
                },
                "episode",
                "1970-01-01",
            )
        })
        .await
        .unwrap();
    let before = everything(&prepare(&env.store, ask("a")).await.unwrap().request.zones);
    assert!(!before.contains("open talk") && !before.contains("a day summed up"));
    let scene = everything(&prepare(&env.store, input("scene")).await.unwrap().request.zones);
    assert!(scene.contains("a day summed up"));
    env.store
        .db
        .execute_write(|tx| {
            let mut told = event(&input("old"), "told".into(), None);
            told.kind = s::CAUGHT_UP.into();
            told.actor_id = Some("m".into());
            told.meta_json = Some(json!({"from":"me"}).to_string());
            s::append_event(tx, told)?;
            let mut later = event(&input("old"), "after she left".into(), None);
            later.audience_ids = vec!["me".into()];
            s::append_event(tx, later)
        })
        .await
        .unwrap();
    let after = everything(&prepare(&env.store, ask("b")).await.unwrap().request.zones);
    assert!(after.contains("a day summed up"), "{after}");
    assert!(!after.contains("after she left"));
    assert!(!after.contains("told\n") && !after.contains(": told"));
    env.close().await;
}
#[tokio::test]
async fn preset_regex_import_switch_and_legacy_copy_apply_once() {
    let env = Env::new(None).await;
    let script = json!({"scriptName":"Mailbox","findRegex":"우편함","replaceString":"우편함!","placement":[1,2],"markdownOnly":true,"promptOnly":true});
    let raw = json!({"prompts":[],"extensions":{"regex_scripts":[script,
        {"findRegex":"화면","replaceString":"표시","placement":[2],"markdownOnly":true},
        {"findRegex":"질문","replaceString":"전송","placement":[1],"promptOnly":true},
        {"findRegex":"답변","replaceString":"저장","placement":[2]},
        {"findRegex":"우편함","replaceString":"금지","placement":[1,2],"disabled":true}
    ]}});
    let decoded = crate::tavern_io::decode(raw.to_string().into_bytes(), "A", ("global", None)).unwrap();
    let (_, made) = crate::tavern_io::commit(&env.store, decoded, vec![]).await.unwrap();
    assert_eq!(made.len(), 1);
    let a = made[0].id.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::library_upsert(tx, item("preset", "B", json!({"prompts":[]})))?;
            let mut message = event(&input("old"), "우편함".into(), None);
            message.kind = "assistant".into();
            s::append_event(tx, message)?;
            Ok(())
        })
        .await
        .unwrap();
    for (id, visible, outgoing, stored) in [
        (Some(a.clone()), "우편함! 표시 질문", "우편함! 화면 전송", "우편함 질문 저장"),
        (Some("B".to_owned()), "우편함 화면 질문", "우편함 화면 질문", "우편함 질문 답변"),
        (None, "우편함 화면 질문", "우편함 화면 질문", "우편함 질문 답변"),
        (Some(a), "우편함! 표시 질문", "우편함! 화면 전송", "우편함 질문 저장"),
    ] {
        let shown = env
            .store
            .db
            .execute_write(move |tx| {
                s::story_bind_library(tx, "s", id.as_deref(), &[])?;
                assert_eq!(s::timeline(tx, "s", None, &[], 10)?.events[0].body, "우편함");
                Ok(crate::cards::look(tx, "s")?.draw("우편함 화면 질문", true, 0, false))
            })
            .await
            .unwrap();
        assert_eq!(shown[0].text, visible);
        let mut spec = input("preview");
        spec.user_message_body = Some("우편함 화면 질문".into());
        let prepared = prepare(&env.store, spec).await.unwrap();
        assert_eq!(prepared.request.zones.zone2_messages.last().unwrap().text, outgoing);
        let ctx = tavern::RegexContext {
            character: "Yuna",
            user: "User",
            depth: 0,
        };
        assert_eq!(
            tavern::lint_reply_preserving_open_boundary("우편함 질문 답변", &prepared.rules, &ctx).text,
            stored
        );
    }

    env.store
        .db
        .execute_write(move |tx| {
            let mut copy = item("regex", "global-copy", json!([script]));
            copy.scope = "global".into();
            copy.scope_id = None;
            s::library_upsert(tx, copy.clone())?;
            let mut data = json!({"prompts":[],"regexScripts":[script]});
            s::library_upsert(tx, item("preset", "legacy", data.clone()))?;
            s::story_bind_library(tx, "s", Some("legacy"), &[])?;
            let draw = || -> s::Result<String> { Ok(crate::cards::look(tx, "s")?.draw("우편함", true, 0, false)[0].text.clone()) };
            assert_eq!(draw()?, "우편함!");
            copy.enabled = false;
            s::library_upsert(tx, copy.clone())?;
            assert_eq!(draw()?, "우편함");
            data["regexEnabled"] = true.into();
            s::library_upsert(tx, item("preset", "legacy", data))?;
            assert_eq!(draw()?, "우편함!");
            copy.enabled = true;
            s::library_upsert(tx, copy)?;
            assert_eq!(draw()?, "우편함!");
            s::story_bind_library(tx, "s", None, &[])?;
            assert_eq!(draw()?, "우편함!");
            assert_eq!(s::library_list(tx, Some("regex"), false)?[0].id, "global-copy");
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn preset_regex_follows_selection_after_global_rules_in_prompt_and_display() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let mut global = item("regex", "common", json!({"findRegex":"seedword","replaceString":"commonword","placement":[1,2],"markdownOnly":true,"promptOnly":true}));
            global.scope = "global".into();
            global.scope_id = None;
            s::library_upsert(tx, global)?;
            s::library_upsert(tx, item("regex", "story", json!({"findRegex":"first","replaceString":"after-first","placement":[1,2],"markdownOnly":true,"promptOnly":true})))?;
            for name in ["first", "second", "legacy", "inactive"] {
                let mut data = json!({"prompts":[],"regexScripts":[{"findRegex":"commonword","replaceString":name,"placement":[1,2],"markdownOnly":true,"promptOnly":true}]});
                if name != "legacy" {
                    data["regexEnabled"] = true.into();
                }
                let mut preset = item("preset", name, data);
                preset.enabled = name != "inactive";
                s::library_upsert(tx, preset)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    for (id, expected) in [
        (Some("first"), "after-first"),
        (Some("second"), "second"),
        (None, "commonword"),
        (Some("legacy"), "commonword"),
        (Some("inactive"), "commonword"),
        (Some("first"), "after-first"),
    ] {
        let shown = env
            .store
            .db
            .execute_write(move |tx| {
                s::story_bind_library(tx, "s", id, &[])?;
                Ok(crate::cards::look(tx, "s")?.draw("seedword", true, 0, false))
            })
            .await
            .unwrap();
        let mut spec = input("preview");
        spec.user_message_body = Some("seedword".into());
        let request = prepare(&env.store, spec).await.unwrap().request;
        assert_eq!(request.zones.zone2_messages.last().unwrap().text, expected, "{id:?}");
        assert_eq!(shown[0].text, expected);
    }
    env.close().await;
}

#[tokio::test]
async fn card_fields_and_depth_stay_as_they_were_frozen() {
    let env = Env::new(None).await;
    env.store.db.execute_write(|tx|{
 tx.execute("UPDATE person SET card_json=?",[json!({"description":"allowed {{char}}","character_book":"hidden","extensions":{"regex_scripts":"hidden"},"creator_notes":"hidden","alternate_greetings":["hidden"]}).to_string()])?;
 let mut old=event(&input("old"),"before".into(),None);old.kind="assistant".into();s::append_event(tx,old)?;
 let mut lore=item("lorebook","book",json!({"entries":[{"keys":["secretword"],"content":"hidden"},{"keys":["rain"],"content":"x".repeat(60000)}]}));lore.scope="character".into();lore.scope_id=Some("y".into());s::library_upsert(tx,lore)?;
 for (id,f,r) in [("b","middle","after"),("a","before","middle")]{
 s::library_upsert(tx,item("regex",id,json!({"findRegex":f,"replaceString":r,"maxDepth":0,"placement":[2],"promptOnly":true})))?;}
 tx.execute("INSERT INTO story_library_links VALUES('s',NULL,1,0)",[])?;Ok(())}).await.unwrap();
    let mut spec = input("privacy");
    for _ in 0..2 {
        let before = prepare(&env.store, spec.clone()).await.unwrap();
        let z = &before.request.zones;
        assert!(z.fixed_system.contains("allowed Yuna"));
        assert!(!z.fixed_system.contains("hidden"));
        assert!(z.zone1_history[0].text.contains("after"));
        assert_eq!(before.keyword, 0);
        env.sql("UPDATE story SET clock_at=clock_at+86400000").await;
        let mut rain = spec.clone();
        rain.user_message_body = Some("RAIN".into());
        let after = prepare(&env.store, rain).await.unwrap();
        assert_eq!(after.keyword, 1);
        assert_eq!(z.zone1_history, after.request.zones.zone1_history);
        assert_eq!(before.snapshot.diag.prefix_hash, after.snapshot.diag.prefix_hash);
        if spec.speaker_ids.len() == 2 {
            for id in ["next", "again"] {
                env.start(id).await;
                assert_eq!(env.wait(id).await.status, TaskStatus::Completed);
                let new = prepare(&env.store, input("check")).await.unwrap();
                assert_eq!(before.snapshot.diag.prefix_hash, new.snapshot.diag.prefix_hash);
                assert_eq!(z.zone1_history, new.request.zones.zone1_history);
            }
        }
        spec.speaker_ids.pop();
    }
    let child = env.store.db.execute_write(|tx| Ok(s::fork_story(tx, "s", Some(1), "fork")?.id)).await.unwrap();
    let mut fork = input("child");
    fork.story_id = child;
    assert!(prepare(&env.store, fork).await.unwrap().request.zones.zone1_history[0].text.contains("after"));
    env.close().await;
}
#[tokio::test]
async fn invalid_persisted_spec_never_ensures_or_dispatches() {
    let env = Env::new(None).await;
    let mut spec = input("invalid");
    spec.audience_ids.pop();
    assert!(admit(&env.store, &env.mgr, spec.clone()).await.is_err());
    assert!(preview_prompt(&env.store, spec.clone()).await.is_err());
    env.mgr
        .submit_custom(
            "invalid".into(),
            GENERATE.into(),
            "story:s:scene".into(),
            1,
            serde_json::to_string(&spec).unwrap(),
        )
        .await
        .unwrap();
    let done = env.wait("invalid").await;
    assert_eq!(done.status, TaskStatus::Failed);
    assert_eq!(done.attempts[0].dispatch_state, DispatchState::NotDispatched);
    env.mgr.resume(&done.id, done.version, false).await.unwrap();
    let resumed = env.wait("invalid").await;
    assert_eq!(resumed.status, TaskStatus::Failed);
    assert_eq!(resumed.attempts.len(), 2);
    assert!(resumed.attempts.iter().all(|a| a.dispatch_state == DispatchState::NotDispatched));
    assert_eq!(env.count("SELECT count(*) FROM event").await, 0);
    env.close().await;
}
#[tokio::test]
async fn fingerprints_are_content_based_and_branch_local() {
    let env = Env::new(None).await;
    let mut spec = input("snapshot");
    spec.speaker_ids.pop();
    env.store
        .db
        .execute_write(|tx| {
            ensure(tx, &input("snapshot"), true)?;
            memory_core::upsert_character_memory(
                tx,
                memory_core::CharacterMemoryInput {
                    story_id: "s".into(),
                    owner_id: "y".into(),
                    topic_key: "t".into(),
                    summary: "first".into(),
                    origin_seq: Some(1),
                    ..Default::default()
                },
            )?;
            memory_core::append_episode(
                tx,
                memory_core::SummaryInput {
                    story_id: "s".into(),
                    lineage_id: "e".into(),
                    start_seq: 1,
                    end_seq: 1,
                    summary: "first".into(),
                    source_seqs: vec![1],
                    witness_ids: None,
                },
                "episode",
                "date",
            )?;
            let mut lore = item("lorebook", "book", json!({"entries":[]}));
            lore.scope = "character".into();
            lore.scope_id = Some("y".into());
            s::library_upsert(tx, lore)?;
            Ok(())
        })
        .await
        .unwrap();
    for (stmt, want) in [
        (
            "INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('other','other',0,0,0); UPDATE story_meta SET revision=revision+1",
            None,
        ),
        ("UPDATE character_memories SET summary='changed'", Some("memory_changed")),
        ("UPDATE episodes SET summary='changed'", Some("memory_changed")),
        (
            r#"UPDATE library_items SET data_json='{"entries":[{"content":"new","constant":true}]}'; UPDATE story SET cache_epoch=cache_epoch+1"#,
            Some("library_changed"),
        ),
    ] {
        let snap = prepare(&env.store, spec.clone()).await.unwrap().snapshot;
        env.sql(stmt).await;
        assert_eq!(
            env.store
                .db
                .execute_read(move |tx| Ok(snap.conflict(tx, &Default::default())?.0))
                .await
                .unwrap(),
            want
        );
    }
    env.close().await;
}
#[tokio::test]
async fn expanded_templates_fail_before_reservation() {
    for (index, (name, content)) in [
        ("7".repeat(2048), "{{char}}".repeat(129)),
        ("7".repeat(200), "{{char}}".repeat(600)),
        ("7".repeat(2000), "{{char}}".repeat(120)),
    ]
    .into_iter()
    .enumerate()
    {
        let env = Env::new(None).await;
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE person SET name=? WHERE id='y'", [name])?;
                let prompts = (0..if index == 2 { 10 } else { 1 })
                    .map(|i| json!({"identifier":i.to_string(),"content":content}))
                    .collect::<Vec<_>>();
                s::library_upsert(tx, item("preset", "large", json!({"prompts":prompts})))?;
                s::story_bind_library(tx, "s", Some("large"), &[])?;
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(preview_prompt(&env.store, input("limit")).await.unwrap_err().code(), "CONTEXT_LIMIT_EXCEEDED");
        env.start("limit").await;
        let done = env.wait("limit").await;
        assert_eq!(done.attempts[0].dispatch_state, DispatchState::NotDispatched);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
        env.close().await;
    }
}

#[tokio::test]
async fn expanded_lore_regex_and_claude_limit_are_mandatory() {
    for case in ["constant", "keyword", "regex", "claude"] {
        let env = Env::new(None).await;
        env.store
            .db
            .execute_write(move |tx| {
                if case == "claude" {
                    tx.execute(
                        "UPDATE provider_profiles SET provider_kind='claude',default_model='claude-opus-4-5',max_context_tokens=500000",
                        [],
                    )?;
                }
                if case == "regex" {
                    s::library_upsert(
                        tx,
                        item("regex", "r", json!({"findRegex":"/x/g","replaceString":"7".repeat(1000),"placement":[1]})),
                    )?;
                } else {
                    let text = if case == "claude" { "7".repeat(200001) } else { "{{char}}9999".repeat(26000) };
                    s::library_upsert(
                        tx,
                        item(
                            "lorebook",
                            "b",
                            json!({"entries":[{"content":text,"keys":["hello"],"constant":case!="keyword"}]}),
                        ),
                    )?;
                    s::story_bind_library(tx, "s", None, &["b".into()])?;
                }
                Ok(())
            })
            .await
            .unwrap();
        let mut spec = input(case);
        if case == "regex" {
            spec.user_message_body = Some("x".repeat(101))
        }
        assert_eq!(preview_prompt(&env.store, spec.clone()).await.unwrap_err().code(), "CONTEXT_LIMIT_EXCEEDED");
        admit(&env.store, &env.mgr, spec).await.unwrap();
        let task = env.wait(case).await;
        assert_eq!(task.attempts[0].dispatch_state, DispatchState::NotDispatched);
        assert_eq!(task.error.unwrap().code, "CONTEXT_LIMIT_EXCEEDED");
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
        env.close().await;
    }
}
struct NeverRead;
impl p::SecretStore for NeverRead {
    fn get(&self, _: &str) -> p::Result<Option<p::Secret>> {
        panic!("preview read secret")
    }
    fn set(&self, _: &str, _: Option<&str>) -> p::Result<()> {
        panic!("preview changed secret")
    }
}
#[tokio::test]
async fn preview_uses_bound_location_without_secret_access() {
    let mut env = Env::new(None).await;
    env.store.secrets = Arc::new(NeverRead);
    env.sql("UPDATE provider_profiles SET provider_kind='vertex',default_model='gemini-2.5-flash',base_url='global',secret_ref='legacy',secret_bound_target='vertex:global:us-central1'").await;
    let changes = env.count("SELECT total_changes()").await;
    let preview = preview_prompt(&env.store, input("v")).await.unwrap();
    assert_eq!(changes, env.count("SELECT total_changes()").await);
    env.sql("UPDATE provider_profiles SET secret_bound_target=NULL").await;
    let global = preview_prompt(&env.store, input("v")).await.unwrap();
    assert!(preview.estimated_microusd.parse::<i64>().unwrap() > global.estimated_microusd.parse::<i64>().unwrap());
    env.close().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_executor_filters_and_settles_conservatively() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    for case in ["429", "overflow", "complete", "frozen"] {
        let env = Env::new(None).await;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE provider_profiles SET provider_kind='openai',base_url=?,secret_ref='legacy'", [url])?;
                s::library_upsert(tx, item("regex", "r", json!({"findRegex":"original","replaceString":"stored","placement":[2]})))?;
                Ok(())
            })
            .await
            .unwrap();
        env.start(case).await;
        let (mut conn, _) = tokio::time::timeout(Duration::from_secs(3), async {
            server.set_nonblocking(true).unwrap();
            loop {
                if let Ok(pair) = server.accept() {
                    return pair;
                }
                tokio::time::sleep(Duration::from_millis(5)).await
            }
        })
        .await
        .unwrap();
        conn.set_nonblocking(false).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut buf = [0; 8192];
        let n = conn.read(&mut buf).unwrap();
        assert!(!String::from_utf8_lossy(&buf[..n]).to_lowercase().contains("authorization"));
        if case == "frozen" {
            env.sql("UPDATE library_items SET data_json=replace(data_json,'stored','changed'); UPDATE story SET cache_epoch=cache_epoch+1")
                .await;
        }
        let mut data = String::new();
        let mut frame = |content: &str| {
            data.push_str(&format!("data: {}\n\n", json!({"choices":[{"delta":{"content":content}}]})));
        };
        if case == "overflow" {
            for _ in 0..5 {
                frame(&"a".repeat(250000))
            }
        } else {
            for piece in ["<th", "ink>secret</thi", "nk>original", "<think>unfinished"] {
                frame(piece)
            }
        }
        data.push_str("data: {\"usage\":{\"prompt_tokens\":1,\"cached_tokens\":2,\"completion_tokens\":1}}\n\ndata: [DONE]\n\n");
        let code = if case == "429" { 429 } else { 200 };
        let _ = write!(
            conn,
            "HTTP/1.1 {code} Mock\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        );
        drop(conn);
        let task = env.wait(case).await;
        assert!(server.accept().is_err());
        match case {
            "429" | "overflow" => {
                assert_eq!(task.status, TaskStatus::Failed);
                assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='unresolved'").await, 1);
                assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 0);
            }
            "complete" => {
                assert_eq!(task.status, TaskStatus::Completed);
                assert_eq!(env.count("SELECT count(*) FROM event WHERE body='stored'").await, 1);
                assert_eq!(
                    env.count("SELECT count(*) FROM budget_ledger WHERE status='settled' AND input_tokens IS NULL AND settled_microusd=estimated_microusd")
                        .await,
                    1
                );
            }
            _ => {
                assert_eq!(task.status, TaskStatus::Completed);
                assert_eq!(
                    env.count("SELECT count(*) FROM held_drafts WHERE content='stored' AND conflict_reason='library_changed'")
                        .await,
                    1
                );
            }
        }
        env.close().await;
    }
}

/// Opt-in live multi-provider Phase 3 end-to-end test using free/dev APIs ONLY:
/// - `GEMINI_API_KEY` (`GeminiAiStudioAdapter`, `gemini-3-flash-preview`)
/// - `OPENROUTER_API_KEY` (`OpenAiCompatAdapter`, exact single `:free` model ONLY)
/// - `NVIDIA_API_KEY` (`OpenAiCompatAdapter`, `qwen/qwen4-35b-a3b`, verifying reasoning stripping)
/// Never logs secrets; always removes temporary Windows CredMan entries after each run.
#[tokio::test]
#[ignore = "live real free/dev multi-provider smoke test; run with --ignored --nocapture"]
async fn live_phase3_multi_provider_free_end_to_end() {
    async fn run_live_provider(
        label: &str,
        profile_id: &str,
        provider_kind: &str,
        base_url: Option<&str>,
        candidate_models: &[&str],
        secret: &str,
        expect_zero_cost: bool,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
        let store = StoryStore::open_file(dir.path()).unwrap();
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','User','persona',0,0),('yuna','Yuna','character',0,0);
                     INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('live-s','Live Phase 3','me',1766210400000,0,0);",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let secrets = store.secrets.clone();
        let pid = profile_id.to_owned();
        let profile_name = format!("Live {label}");
        let kind = provider_kind.to_owned();
        let url = base_url.map(str::to_owned);
        let default_model = candidate_models[0].to_owned();
        store
            .db
            .execute_write(move |tx| {
                let _ = provider_core::upsert_profile(
                    tx,
                    secrets.as_ref(),
                    provider_core::UpsertProviderProfileInput {
                        id: Some(pid),
                        name: profile_name,
                        provider_kind: kind,
                        base_url: url,
                        default_model,
                        max_context_tokens: 128_000,
                        max_output_tokens: 512,
                        enabled: true,
                    },
                )
                .unwrap();
                Ok(())
            })
            .await
            .unwrap();
        let secrets2 = store.secrets.clone();
        let pid2 = profile_id.to_owned();
        let secret_owned = secret.to_owned();
        let bound = store
            .db
            .execute_write(move |tx| Ok(provider_core::set_secret(tx, secrets2.as_ref(), &pid2, Some(&secret_owned)).unwrap()))
            .await
            .unwrap();
        assert!(bound, "[{label}] failed to store bound secret");
        initialize(&mgr, &store).await.unwrap();

        let listed = models(&store, profile_id.into()).await;
        let mut try_models: Vec<String> = candidate_models.iter().map(|s| (*s).to_owned()).collect();
        match &listed {
            Ok(list) => {
                println!("[LIVE {label}] list_models PASS: {} models", list.len());
                if label == "OPENROUTER" {
                    // Add discovered exact single `:free` models as fallbacks if primary is rate-limited.
                    for m in list {
                        if let Some((b, v)) = m.split_once(':') {
                            if !b.is_empty() && v == "free" && !b.contains(':') && !try_models.contains(m) {
                                try_models.push(m.clone());
                            }
                        }
                    }
                    try_models.truncate(6);
                }
            }
            Err(e) => println!("[LIVE {label}] list_models note: {e}"),
        }

        let mut succeeded = false;
        let mut last_err = String::new();
        for (idx, model_name) in try_models.iter().enumerate() {
            let req = GenerateTaskSpecV1 {
                expected_visibility_epoch: None,
                expected_restore_generation: None,
                request_id: format!("live-{profile_id}-{idx}"),
                story_id: "live-s".into(),
                channel: "scene".into(),
                profile_id: profile_id.into(),
                model_override: Some(model_name.clone()),
                speaker_ids: vec!["yuna".into()],
                audience_ids: vec!["me".into(), "yuna".into()],
                user_message_literal: false,
                user_message_body: Some("Reply with exactly one short line: SANDCASTLE_V3_OK".into()),
                user_actor_id: Some("me".into()),
                place: None,
                group_secret_filter: false,
                temperature_milli: Some(200),
                thinking_level: None,
                narrator: None,
                attachments: vec![],
                user_message_request_id: None,
                retry_of_attempt_id: None,
                acknowledge_unresolved_dispatch: None,
            };
            let prev = preview_prompt(&store, req.clone()).await.unwrap();
            assert_eq!(prev.resolved_model, *model_name);
            if expect_zero_cost {
                assert_eq!(prev.estimated_microusd, "0", "[{label}] free model must preview at 0 microusd");
            }
            admit(&store, &mgr, req.clone()).await.unwrap();
            let done = tokio::time::timeout(Duration::from_secs(60), async {
                loop {
                    if mgr.health_stats_sync().active_workers == 0 {
                        if let Some(t) = mgr
                            .snapshot()
                            .await
                            .unwrap()
                            .tasks
                            .into_iter()
                            .find(|t| t.request_id == req.request_id && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending))
                        {
                            return t;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .expect("live generation timed out");

            if done.status == TaskStatus::Completed {
                let (body, settled): (String, i64) = store
                    .db
                    .execute_control_read(|tx| {
                        let b: String = tx.query_row(
                            "SELECT body FROM event WHERE story_id='live-s' AND kind='assistant' ORDER BY seq DESC LIMIT 1",
                            [],
                            |r| r.get(0),
                        )?;
                        let s: i64 = tx.query_row(
                            "SELECT coalesce(settled_microusd,-1) FROM budget_ledger ORDER BY created_at DESC LIMIT 1",
                            [],
                            |r| r.get(0),
                        )?;
                        Ok((b, s))
                    })
                    .await
                    .unwrap();
                assert!(!body.trim().is_empty(), "[{label}] assistant body must be non-empty");
                assert!(!body.contains("<think>"), "[{label}] leaked <think> tag in stored body");
                if expect_zero_cost {
                    assert_eq!(settled, 0, "[{label}] free model must settle at 0 microusd");
                }
                println!(
                    "[LIVE {label}] PASS model={model_name} settled_microusd={settled} prefix_hash={}.. body={:?}",
                    &prev.prefix_hash[..12],
                    body
                );
                succeeded = true;
                break;
            } else {
                last_err = format!("{:?}", done.error);
                println!("[LIVE {label}] model={model_name} attempt failed ({last_err}), trying next candidate if any");
            }
        }

        // Always clean up temporary OS credential store entry before asserting.
        let secrets3 = store.secrets.clone();
        let pid3 = profile_id.to_owned();
        let _ = store
            .db
            .execute_write(move |tx| {
                let _ = provider_core::set_secret(tx, secrets3.as_ref(), &pid3, None);
                Ok(())
            })
            .await;
        let _ = mgr.shutdown(Duration::from_secs(5)).await;
        let _ = store.db.drain_and_close(Duration::from_secs(5)).await;
        assert!(succeeded, "[{label}] all live candidates failed; last_err={last_err}");
    }

    let mut ran_any = false;
    if let Some(key) = std::env::var("GEMINI_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
        ran_any = true;
        run_live_provider(
            "GEMINI_AI_STUDIO",
            "live-gemini",
            "gemini",
            Some(""),
            &["gemini-3-flash-preview", "gemini-3.1-flash-lite-preview"],
            &key,
            false,
        )
        .await;
    }
    if let Some(key) = std::env::var("OPENROUTER_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
        ran_any = true;
        run_live_provider(
            "OPENROUTER",
            "live-openrouter",
            "openai",
            Some("https://openrouter.ai/api/v1"),
            &["~recursive/flint-latest:free"],
            &key,
            true,
        )
        .await;
    }
    if let Some(key) = std::env::var("NVIDIA_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
        ran_any = true;
        run_live_provider(
            "NVIDIA_NIM",
            "live-nvidia",
            "openai",
            Some("https://integrate.api.nvidia.com/v1"),
            &["qwen/qwen4-35b-a3b", "z-ai/glm-5.3-flash"],
            &key,
            true,
        )
        .await;
    }
    assert!(ran_any, "Set at least one of GEMINI_API_KEY, OPENROUTER_API_KEY, or NVIDIA_API_KEY");
}

#[tokio::test]
async fn the_author_reads_each_memory_once_with_names_and_only_of_this_story() {
    let env = Env::new(None).await;
    secrets(&env).await;
    env.store
        .db
        .execute_write(|tx| {
            tx.execute(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('z','Stranger','character',0,0)",
                [],
            )?;
            let mut all = event(&input("old"), "everyone was there".into(), None);
            all.audience_ids = ["y", "m", "z", "me"].map(Into::into).to_vec();
            let seq = s::append_event(tx, all)?.seq;
            for (owner, value) in [("y", "the shop closes early"), ("m", "the shop closes early"), ("z", "someone else's business")] {
                memory_core::upsert_belief(
                    tx,
                    memory_core::UpsertBeliefInput {
                        story_id: "s".into(),
                        owner_id: owner.into(),
                        topic_key: "shop".into(),
                        value: value.into(),
                        detail: String::new(),
                        source_kind: "witnessed".into(),
                        origin_fact_id: None,
                        origin_seq: Some(seq),
                        is_private: false,
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let read = |id: &'static str| async { everything(&prepare(&env.store, input(id)).await.unwrap().request.zones) };
    let prompt = read("a").await;
    assert_eq!(prompt.matches("the shop closes early").count(), 1, "{prompt}");
    let told = |who: &str, what: &str| {
        let own = prompt.split_once(&format!("What {who} believes:\n")).map_or("", |(_, after)| after);
        own.split("What ").next().is_some_and(|own| own.contains(what))
    };
    assert!(["Yuna", "Minji"].iter().any(|who| told(who, "the shop closes early")), "{prompt}");
    assert!(told("Stranger", "someone else's business"), "{prompt}");

    env.sql("DELETE FROM story_cast WHERE person_id='z'; UPDATE story SET meta_json='{\"fromDaily\":true}'")
        .await;
    let prompt = read("b").await;
    assert!(
        prompt.contains("the shop closes early") && !prompt.contains("someone else's business"),
        "{prompt}"
    );
    env.close().await;
}

#[tokio::test]
async fn user_character_properties_do_not_change_prompt_or_exported_card() {
    let env = Env::new(None).await;
    let spec = input("private-properties");
    let before = crate::generation::prompt::prepare_for_test(&env.store, spec.clone()).await.unwrap();
    let (card_before, card_after) = env
        .store
        .db
        .execute_write(|tx| {
            let person = s::person(tx, "y")?;
            let card_before = serde_json::to_string(&crate::tavern_io::card_of(&person, &[])).map_err(|_| s::INVALID)?;
            let mut meta: serde_json::Value = serde_json::from_str(&person.meta_json).map_err(|_| s::INVALID)?;
            meta["userProperties"] = json!({
                "tags": ["synthetic_private_tag"],
                "documents": ["synthetic_private_document"],
                "fields": [{"id":"synthetic-id","name":"synthetic_private_name","type":"text","value":"synthetic_private_value"}]
            });
            let saved = s::update_person(
                tx,
                s::UpdatePersonInput {
                    id: person.id,
                    name: None,
                    card_json: None,
                    meta_json: Some(meta.to_string()),
                },
            )?;
            assert_eq!(person.card_json, saved.card_json);
            let card_after = serde_json::to_string(&crate::tavern_io::card_of(&saved, &[])).map_err(|_| s::INVALID)?;
            Ok((card_before, card_after))
        })
        .await
        .unwrap();
    let after = crate::generation::prompt::prepare_for_test(&env.store, spec).await.unwrap();
    assert_eq!(before, after);
    assert_eq!(card_before, card_after);
    assert!(!card_after.contains("synthetic_private"));
    env.close().await;
}
