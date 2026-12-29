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
    let fresh = |text: &str| worth_keeping(None, text, text);
    assert!(fresh("비가 왔다. <bgm>rain</bgm>"));
    assert!(!fresh("<bgm>off</bgm>"));
    assert!(!fresh("  <bgm>rain</bgm>\n<note key=\"k\" done />"));
    assert!(!fresh("{{setvar::hp::90}}"), "a new reply still needs words");
    let more = |before: &str, added: &str| worth_keeping(Some(before), &tavern::concat_continuation(before, added), added);
    assert!(more("앞.", "뒤."));
    assert!(!more("앞.", "<bgm>off</bgm>"));
    assert!(!more("앞 <bgm>", "rain</bgm>"));
    assert!(more("앞 <bgm>", " 계속"));
    assert!(more("앞.", "{{setvar::hp::90}}"), "a continuation may only change values");
    assert!(!more("앞.", "{{setvar::hp::90}}<bgm>off</bgm>"), "but never the music without words");
}
