use super::*;
use crate::story_bgm::{resolve_active_bgm, ResolvedBgm};
use serde_json::json;

const TRACK: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";

fn bgm(auto_switch: bool) -> serde_json::Value {
    json!({
        "enabled": true,
        "autoSwitch": auto_switch,
        "defaultTrackId": TRACK,
        "cues": [{"label": "Rainy Night", "mood": "quiet rain"}, {"label": "Battle", "mood": "drums"}]
    })
}

async fn set_meta(env: &Env, meta: serde_json::Value) {
    let meta = meta.to_string();
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [&meta])?;
            Ok(())
        })
        .await
        .unwrap();
}

async fn say(env: &Env, turn: &'static str, bodies: &'static [(&'static str, &'static str)]) {
    env.store
        .db
        .execute_write(move |tx| {
            for (i, (kind, body)) in bodies.iter().enumerate() {
                let attempt = (*kind != "user").then(|| format!("{turn}{i}"));
                let mut e = event(&input("talk"), (*body).into(), attempt.as_deref());
                if *kind == "literal" {
                    e.meta_json = Some(r#"{"literalDraft":true}"#.into());
                }
                s::append_event(tx, e)?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

async fn active(env: &Env) -> crate::story_bgm::ActiveBgm {
    env.store
        .db
        .execute_read(|tx| resolve_active_bgm(tx, "s", s::VisibilityFence::default()))
        .await
        .unwrap()
}

async fn conflict_of(env: &Env, snap: GenerationSnapshot, prompts: crate::app_settings::UtilityPromptsV1) -> (Option<&'static str>, GenerationSnapshot) {
    env.store.db.execute_read(move |tx| Ok((snap.conflict(tx, &prompts)?.0, snap))).await.unwrap()
}

#[tokio::test]
async fn the_prompt_tells_the_cues_and_a_change_holds_the_reply() {
    let env = Env::new(None).await;
    let spec = input("bgm");
    let plain = prepare(&env.store, spec.clone()).await.unwrap();
    assert_eq!(plain.snapshot.bgm_prompt_fingerprint, None);
    assert!(!plain.request.zones.fixed_system.contains("<bgm>"));

    set_meta(&env, json!({"bgm": bgm(true)})).await;
    let prepared = prepare(&env.store, spec.clone()).await.unwrap();
    assert!(prepared.snapshot.bgm_prompt_fingerprint.is_some());
    assert!(prepared.request.zones.fixed_system.contains("- rainy night: quiet rain\n- battle: drums"));
    let prompts = env.store.settings.get().utility_prompts;
    let (reason, snap) = conflict_of(&env, prepared.snapshot, prompts.clone()).await;
    assert_eq!(reason, None);
    let mut edited = prompts.clone();
    edited.bgm = "Music: {{bgm}}".into();
    let (reason, snap) = conflict_of(&env, snap, edited).await;
    assert_eq!(reason, Some("bgm_changed"));
    set_meta(&env, json!({"bgm": bgm(true), "memo": "unrelated"})).await;
    let (reason, snap) = conflict_of(&env, snap, prompts.clone()).await;
    assert_eq!(reason, None);
    set_meta(&env, json!({"bgm": bgm(false)})).await;
    let (reason, _) = conflict_of(&env, snap, prompts).await;
    assert_eq!(reason, Some("bgm_changed"));

    let kept = keep::KeptSnapshot::json(&prepare(&env.store, spec).await.unwrap().snapshot, "demo").unwrap();
    let mut old: serde_json::Value = serde_json::from_str(&kept).unwrap();
    old.as_object_mut().unwrap().remove("bgmPromptFingerprint");
    assert_eq!(keep::KeptSnapshot::parse(&old.to_string()).unwrap().bgm_prompt_fingerprint, None);
    env.close().await;
}

#[tokio::test]
async fn the_newest_scene_tag_decides_what_plays() {
    let env = Env::new(None).await;
    assert_eq!(active(&env).await.resolved, ResolvedBgm::Disabled);
    say(
        &env,
        "a",
        &[
            ("user", "hi"),
            ("assistant", "비. <bgm>rainy  night</bgm>"),
            ("assistant", "칼. <bgm>made up</bgm>"),
        ],
    )
    .await;
    assert_eq!(active(&env).await.resolved, ResolvedBgm::Disabled);

    set_meta(&env, json!({"bgm": {"enabled": "broken"}})).await;
    let broken = active(&env).await;
    assert_eq!((broken.resolved, broken.invalid), (ResolvedBgm::Disabled, true));

    set_meta(&env, json!({"bgm": bgm(true)})).await;
    let now = active(&env).await;
    match now.resolved {
        ResolvedBgm::Cue(cue) => assert_eq!(cue.label, "Rainy Night"),
        other => panic!("{other:?}"),
    }
    let (uid, _) = now.last_scene.unwrap();
    assert_eq!(uid, "gen:a2", "the newest reply is reported even when its tag names nothing");

    set_meta(&env, json!({"bgm": bgm(false)})).await;
    assert!(matches!(active(&env).await.resolved, ResolvedBgm::Default { track_id: Some(_), .. }));

    set_meta(&env, json!({"bgm": bgm(true)})).await;
    say(&env, "b", &[("assistant", "끝. <bgm>off</bgm>"), ("literal", "<bgm>Battle</bgm> 직접 쓴 글")]).await;
    assert_eq!(active(&env).await.resolved, ResolvedBgm::Stop, "silence never falls back to the default");

    say(&env, "c", &[("assistant", "싸움. <bgm>Battle</bgm> 그리고 <bgm>rainy night</bgm>")]).await;
    match active(&env).await.resolved {
        ResolvedBgm::Cue(cue) => assert_eq!(cue.label, "Rainy Night", "the last tag of a reply wins"),
        other => panic!("{other:?}"),
    }

    let mut no_default = bgm(true);
    no_default.as_object_mut().unwrap().remove("defaultTrackId");
    let fresh = Env::new(None).await;
    set_meta(&fresh, json!({"bgm": no_default})).await;
    say(&fresh, "a", &[("assistant", "그냥 이야기")]).await;
    assert_eq!(active(&fresh).await.resolved, ResolvedBgm::None);
    fresh.close().await;
    env.close().await;
}

#[test]
fn a_reply_of_tags_alone_is_never_kept() {
    let fresh = |text: &str| worth_keeping(None, text, text, Some(&[]));
    assert!(fresh("비가 왔다. <bgm>rain</bgm>"));
    assert!(!fresh("<bgm>off</bgm>"));
    assert!(!fresh("  <bgm>rain</bgm>\n<note key=\"k\" done />"));
    assert!(!fresh("{{setvar::hp::90}}"), "a new reply still needs words");
    let more = |before: &str, added: &str| worth_keeping(Some(before), &tavern::concat_continuation(before, added), added, Some(&[]));
    assert!(more("앞.", "뒤."));
    assert!(!more("앞.", "<bgm>off</bgm>"));
    assert!(!more("앞 <bgm>", "rain</bgm>"));
    assert!(more("앞 <bgm>", " 계속"));
    assert!(more("앞.", "{{setvar::hp::90}}"), "a continuation may only change values");
    assert!(!more("앞.", "{{setvar::hp::90}}<bgm>off</bgm>"), "but never the music without words");
}

const REJECTED: &str = "<sms to='unknown'>hi</sms><bgm>off</bgm>";
const EMPTY_CARD: &str = "<Text></Text><bgm>off</bgm>";
const PRIVATE: &str = "<bgm>off</bgm><sms to='m'>hi</sms>";

async fn room() -> Env {
    let env = Env::new(None).await;
    env.sql("INSERT INTO story_cast VALUES('s','y',0),('s','m',0)").await;
    set_meta(&env, json!({"bgm": bgm(true)})).await;
    env
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn invisible_replies_never_replace_the_scene_or_stop_its_music() {
    use ipc::GenerateActionModeV1 as Mode;
    for words in [REJECTED, EMPTY_CARD] {
        let env = room().await;
        let server = phase4::loopback(&env).await;
        say(&env, "first", &[("assistant", "Words <bgm>Battle</bgm>")]).await;
        let original = active(&env).await;
        for (id, mode) in [
            ("regen", Mode::Regenerate { target_event_seq: "1".into() }),
            ("continue", Mode::Continue { target_event_seq: "1".into() }),
        ] {
            let task = scripts_flow::act(&env, &server, id, mode, words).await;
            assert_eq!(task.error.unwrap().code, UNANSWERED);
        }
        env.start("new").await;
        phase4::reply(&server, 200, words).await;
        assert_eq!(env.wait("new").await.error.unwrap().code, UNANSWERED);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 3);
        assert_eq!(env.count("SELECT count(*) FROM event_swipes").await, 0);
        assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 1);
        assert_eq!(active(&env).await.last_scene, original.last_scene);
        assert_eq!(active(&env).await.resolved, original.resolved);
        env.close().await;
    }
}

#[tokio::test]
async fn invisible_held_replies_cannot_be_adopted() {
    for words in [REJECTED, EMPTY_CARD] {
        let env = room().await;
        let id = env
            .store
            .db
            .execute_write(move |tx| {
                let (text, dispatches) = tavern::extract_surface_tags(words);
                let draft = event(&input("hold"), text, Some("held"));
                let id = s::insert_held_draft(tx, "held", &draft, "channel_advanced", 0, 0, s::HeldMode::REPLY)?;
                // Simulate a recipient who was in the cast when the draft was held.
                for d in dispatches {
                    tx.execute(
                        "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES(?,'Former','character',0,0)",
                        [&d.recipient],
                    )?;
                    tx.execute(
                        "INSERT INTO held_draft_dispatches VALUES(?,0,'sms','dm:unknown:y','y',?,?)",
                        [&id, &d.recipient, &d.body],
                    )?;
                }
                Ok(id)
            })
            .await
            .unwrap();
        let result = held::resolve(&env.store, id, ipc::HeldDraftActionV1::CommitAnyway, Default::default()).await;
        assert_eq!(result.unwrap_err().code(), UNANSWERED);
        assert_eq!(env.count("SELECT count(*) FROM event").await, 0);
        assert!(matches!(active(&env).await.resolved, ResolvedBgm::Default { .. }));
        env.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn only_authorized_dispatches_can_stand_alone_and_never_switch_music() {
    let env = room().await;
    let server = phase4::loopback(&env).await;
    env.start("invalid").await;
    phase4::reply(&server, 200, REJECTED).await;
    assert_eq!(env.wait("invalid").await.error.unwrap().code, UNANSWERED);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    env.start("private").await;
    phase4::reply(&server, 200, PRIVATE).await;
    let task = env.wait("private").await;
    assert_eq!(task.status, TaskStatus::Completed, "{:?}", task.error);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE channel LIKE 'dm:%' AND body='hi'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='[Sent a message]'").await, 1);
    env.start("letter").await;
    phase4::reply(&server, 200, "<sms to='unknown'>x</sms><letter to='m'>letter</letter>").await;
    assert_eq!(env.wait("letter").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='[Sent a letter]'").await, 1);
    assert!(matches!(active(&env).await.resolved, ResolvedBgm::Default { .. }));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn swipe_and_split_continuation_recheck_the_scene_after_dispatch_authorization() {
    use ipc::GenerateActionModeV1 as Mode;
    let env = room().await;
    let server = phase4::loopback(&env).await;
    say(&env, "first", &[("assistant", "Words <bgm>")]).await;
    let regen = Mode::Regenerate { target_event_seq: "1".into() };
    let more = Mode::Continue { target_event_seq: "1".into() };
    let split = r#"off</bgm><updateVar>{"set":{"hp":3}}</updateVar><sms to='unknown'>hi</sms>"#;
    for (id, mode, words) in [("again", regen, REJECTED), ("more", more, split)] {
        let task = scripts_flow::act(&env, &server, id, mode, words).await;
        assert_eq!(task.error.unwrap().code, UNANSWERED);
    }
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='Words <bgm>'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM event_swipes").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 2);
    let more = Mode::Continue { target_event_seq: "1".into() };
    let allowed = split.replace("unknown", "m");
    let task = scripts_flow::act(&env, &server, "allowed", more, &allowed).await;
    assert_eq!(task.status, TaskStatus::Completed, "{:?}", task.error);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='Words <bgm>'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='hi'").await, 1);
    env.close().await;
}

#[tokio::test]
async fn held_adoption_rechecks_the_recipient_and_suppresses_music() {
    let env = room().await;
    let id = env
        .store
        .db
        .execute_write(|tx| {
            let draft = event(&input("hold"), "<bgm>off</bgm>".into(), Some("held"));
            let id = s::insert_held_draft(tx, "held", &draft, "channel_advanced", 0, 0, s::HeldMode::REPLY)?;
            s::Dispatch {
                sender: "y".into(),
                recipient: "m".into(),
                kind: "sms".into(),
                body: "hi".into(),
            }
            .save(tx, "s", Some(&id), 0)?;
            Ok(id)
        })
        .await
        .unwrap();
    let adopt = || held::resolve(&env.store, id.clone(), ipc::HeldDraftActionV1::CommitAnyway, Default::default());
    env.sql("DELETE FROM story_cast WHERE person_id='m'").await;
    assert_eq!(adopt().await.unwrap_err().code(), UNANSWERED);
    env.sql("INSERT INTO story_cast VALUES('s','m',0)").await;
    assert_eq!(adopt().await.unwrap().1.unwrap().body, "[Sent a message]");
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='hi'").await, 1);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn keeping_a_partial_rechecks_dispatches_and_suppresses_music() {
    for (words, allowed) in [(REJECTED, false), (EMPTY_CARD, false), (PRIVATE, true), ("<sms to='m'>hi</sms>", true)] {
        let env = room().await;
        let server = phase4::loopback(&env).await;
        let t = keep_flow::broken(&env, &server, words).await;
        let kept = keep_flow::accept(&env, &t.attempts[0].id).await;
        if allowed {
            assert_eq!(kept.unwrap().0.body, "[Sent a message]");
        } else {
            assert_eq!(kept.unwrap_err().code, "PARTIAL_REPLY_UNAVAILABLE");
        }
        assert_eq!(env.count("SELECT count(*) FROM event WHERE body='hi'").await, i64::from(allowed));
        assert!(matches!(active(&env).await.resolved, ResolvedBgm::Default { .. }));
        env.close().await;
    }
}

/// Entries with where they happen. Returns the anchor for one of them.
async fn at_places(env: &Env, bodies: &'static [(&'static str, Option<&'static str>)]) {
    env.store
        .db
        .execute_write(move |tx| {
            for (body, place) in bodies {
                let attempt = s::new_id();
                let mut e = event(&input("talk"), (*body).into(), Some(&attempt));
                e.place = place.map(Into::into);
                s::append_event(tx, e)?;
            }
            Ok(())
        })
        .await
        .unwrap();
}
async fn anchor(env: &Env, seq: i64, text_offset: u32) -> crate::story_bgm::Anchor {
    env.store
        .db
        .execute_read(move |tx| {
            let e = s::winner(tx, "s", seq)?;
            Ok(crate::story_bgm::Anchor {
                text_hash: crate::script_runtime::body_sha256(&e.body),
                active_swipe: 0,
                event_uid: e.uid,
                seq,
                text_offset,
            })
        })
        .await
        .unwrap()
}
async fn playing(env: &Env, at: Option<crate::story_bgm::Anchor>, preview: Option<&'static str>) -> (String, crate::story_bgm::ActiveBgm) {
    let now = env
        .store
        .db
        .execute_read(move |tx| crate::story_bgm::resolve_game_bgm(tx, "s", s::VisibilityFence::default(), at.as_ref(), preview))
        .await
        .unwrap();
    let name = match &now.resolved {
        ResolvedBgm::Cue(cue) => cue.label.clone(),
        ResolvedBgm::Default { .. } => "default".into(),
        ResolvedBgm::Stop => "stop".into(),
        other => format!("{other:?}"),
    };
    (name, now)
}

#[tokio::test]
async fn in_a_game_music_follows_the_reader_the_place_and_the_scene() {
    let env = Env::new(None).await;
    let game = |scenes: serde_json::Value| {
        json!({"bgm": bgm(true), "game": {
            "version": 1, "scenes": scenes,
            "variables": [{"key": "love", "type": "number", "initial": "0", "visibility": "public"}],
            "placeAliases": {"the cafe": "cafe"}, "placeBgmCues": {"cafe": "Rainy Night"},
        }})
    };
    set_meta(&env, game(json!([]))).await;
    at_places(
        &env,
        &[
            ("Morning.", None),
            ("At the cafe.", Some("the cafe")),
            ("A fight! <bgm>Battle</bgm>", None),
            ("Quiet. <bgm>off</bgm>", None),
            ("Out at sea.", Some("sea")),
        ],
    )
    .await;
    let name = async |seq| playing(&env, Some(anchor(&env, seq, 0).await), None).await.0;
    assert_eq!(
        [name(1).await, name(2).await, name(3).await, name(4).await, name(5).await],
        ["default", "Rainy Night", "Battle", "stop", "default"]
    );
    // Looking at another place ends what was asked for here, and coming back brings it again.
    let fight = anchor(&env, 3, 0).await;
    assert_eq!(playing(&env, Some(fight.clone()), Some("sea")).await.0, "default");
    assert_eq!(playing(&env, Some(fight.clone()), Some("the cafe")).await.0, "Battle");

    // The staging of the words on screen, over the place.
    let hook = env.store.hook.clone();
    let hash = anchor(&env, 2, 0).await.text_hash;
    let cues = json!({"version": 1, "textHash": hash, "swipe": 0, "cues": [{"textOffset": 3, "bgmCue": "Battle"}]});
    let staged = cues.clone();
    env.store
        .db
        .execute_write(move |tx| {
            let set = |hash: &str, stage| crate::game::set_stage(tx, hook.as_ref(), "s", 2, 0, hash, stage);
            assert_eq!(set(&"0".repeat(64), Some(staged.clone())).unwrap_err().code(), "STAGE_STALE");
            set(&hash, Some(staged)).map(drop)
        })
        .await
        .unwrap();
    let (before, first) = playing(&env, Some(anchor(&env, 2, 0).await), None).await;
    let (after, second) = playing(&env, Some(anchor(&env, 2, 3).await), None).await;
    assert_eq!((before.as_str(), after.as_str()), ("Rainy Night", "Battle"));
    assert_ne!(first.context, second.context);

    // Turning pages in one place asks for nothing new, so what the person picked goes on.
    let still = [playing(&env, Some(anchor(&env, 5, 0).await), None).await.1, playing(&env, None, None).await.1];
    assert_eq!(still[0].context, still[1].context);

    let scenes = json!([
        {"id": "a", "title": "", "next": [{"sceneId": "b", "when": [{"variable": "love", "op": ">=", "value": 1}]}]},
        {"id": "b", "title": "", "bgmCue": "Battle"},
    ]);
    set_meta(&env, game(scenes)).await;
    at_places(&env, &[("Closer. <updateVar>{\"add\":{\"love\":1}}</updateVar>", None), ("Still there.", None)]).await;
    assert_eq!([name(5).await, name(6).await, name(7).await], ["default", "Battle", "Battle"]);
    env.close().await;
}

#[tokio::test]
async fn a_place_in_the_text_is_found_again_or_begins_the_entry() {
    let env = Env::new(None).await;
    set_meta(&env, json!({"bgm": bgm(true), "game": {"version": 1}})).await;
    at_places(&env, &[("One. <bgm>Battle</bgm>", None), ("Two. <bgm>off</bgm>", None)]).await;
    let mut at = anchor(&env, 1, 2).await;
    assert!(playing(&env, Some(at.clone()), None).await.1.anchor_matched);
    at.seq = 9;
    let (name, moved) = playing(&env, Some(at.clone()), None).await;
    assert_eq!((name.as_str(), moved.anchor_matched), ("Battle", false));
    at.event_uid = "gone".into();
    assert_eq!(playing(&env, Some(at.clone()), None).await.0, "stop");
    at.seq = 1;
    let (name, gone) = playing(&env, Some(at), None).await;
    assert_eq!((name.as_str(), gone.anchor_matched), ("Battle", false));
    env.close().await;
}

#[tokio::test]
async fn a_game_goes_from_its_first_scene_to_an_ending_without_a_call() {
    let env = Env::new(None).await;
    let at_least = |n: i64| json!([{"variable": "love", "op": ">=", "value": n}]);
    set_meta(
        &env,
        json!({"game": {
            "version": 1,
            "variables": [{"key": "love", "type": "number", "initial": "0", "visibility": "public"}],
            "scenes": [
                {"id": "meet", "title": "First day", "brief": "They meet by {{getvar::love}} chance.", "next": [{"sceneId": "close", "when": at_least(2)}]},
                {"id": "close", "title": "Closer", "when": at_least(2)},
            ],
            "endings": [
                {"id": "unfinished", "title": "?", "when": [], "order": 0},
                {"id": "good", "title": "Together", "when": at_least(3), "order": 2},
                {"id": "best", "title": "Forever", "when": at_least(4), "order": 1},
            ],
        }}),
    )
    .await;
    let play = |on| {
        let patch = crate::app_settings::AppSettingsPatchV1 {
            game_enabled: Some(on),
            ..Default::default()
        };
        env.store.settings.update(patch).unwrap();
    };
    let now = async |story: &'static str| {
        let read = move |tx: &Tx<'_>| {
            let game = crate::game::StoryGameMeta::of(&s::story(tx, "s")?.meta_json).unwrap();
            game.progress(tx, story, i64::MAX, None, true)
        };
        env.store.db.execute_read(read).await.unwrap()
    };
    at_places(&env, &[("Hello. {{addvar::love::1}}", None)]).await;
    assert_eq!((now("s").await.scene.as_deref(), now("s").await.endings.len()), (Some("meet"), 0));
    let sent = |on| {
        play(on);
        let (store, spec) = (env.store.clone(), input("next"));
        async move { prepare(&store, spec).await.unwrap().request.zones.dynamic_context }
    };
    assert!(sent(true).await.contains("at this scene now: First day. They meet by 1 chance."));
    assert!(!sent(false).await.contains("First day"));
    play(true);
    at_places(
        &env,
        &[
            ("Closer. {{addvar::love::1}}", None),
            ("Together. {{addvar::love::1}}", None),
            ("Forever. {{addvar::love::1}}", None),
        ],
    )
    .await;
    let done = now("s").await;
    assert_eq!(done.scene.as_deref(), Some("close"));
    assert_eq!(done.endings, [("good".into(), 3), ("best".into(), 4)]);
    // Another try at the last entry never came to that ending.
    let hook = env.store.hook.clone();
    env.store
        .db
        .execute_write(move |tx| s::append_swipe(tx, hook.as_ref(), "s", 4, "Goodbye.".into()).map(drop))
        .await
        .unwrap();
    assert_eq!(now("s").await.endings, [("good".into(), 3)]);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.close().await;
}
