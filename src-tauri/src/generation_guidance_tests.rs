use super::phase3::everything;
use super::*;
use crate::app_settings::{AppSettingsPatchV1, UtilityPromptsPatchV1};
use ipc::{stage12_contract::GenerateActionInputV1, GenerateActionModeV1 as Mode};
use serde_json::json;

/// Two stories of the same people, each with a preset of its own.
async fn two_stories(said: [serde_json::Value; 2]) -> (Env, String) {
    let env = Env::new(None).await;
    let other = env
        .store
        .db
        .execute_write(move |tx| {
            ensure(tx, &input("first"), true)?;
            let panel = json!({"variables":[{"key":"hp","kind":"number","default":50,"aiWrite":true}]});
            library(tx, "status_panel", panel)?;
            let other = s::fork_story(tx, "s", Some(1), "other")?.id;
            for (story, said) in ["s", &other].into_iter().zip(said) {
                let preset = library(tx, "preset", json!({ "prompts": [], "utilityPrompts": said }))?;
                s::story_bind_library(tx, story, Some(&preset), &[])?;
            }
            Ok(other)
        })
        .await
        .unwrap();
    (env, other)
}
fn library(tx: &Tx<'_>, kind: &str, data: serde_json::Value) -> s::Result<String> {
    let input = s::LibraryInput {
        id: None,
        kind: kind.into(),
        name: kind.into(),
        scope: "global".into(),
        scope_id: None,
        enabled: true,
        sort_order: 0,
        data_json: data.to_string(),
        raw_json: None,
    };
    Ok(s::library_upsert(tx, input)?.id)
}
fn cards_on(env: &Env, on: bool) {
    let patch = AppSettingsPatchV1 {
        story_cards: Some(on),
        ..Default::default()
    };
    env.store.settings.update(patch).unwrap();
}
async fn sent(env: &Env, story: &str) -> String {
    let mut spec = input("look");
    spec.story_id = story.into();
    everything(&prepare(&env.store, spec).await.unwrap().request.zones)
}
async fn asked(env: &Env, story: &str, action: Mode) -> String {
    let base = input("ask");
    let spec = GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: base.request_id,
        story_id: story.into(),
        channel: base.channel,
        profile_id: base.profile_id,
        model_override: None,
        speaker_ids: base.speaker_ids,
        audience_ids: base.audience_ids,
        group_secret_filter: false,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action,
    };
    let direction = actions::direct(&env.store, &spec).await.unwrap();
    let prepared = prompt::prepare_directed(&env.store, actions::to_base_spec(&spec), direction).await.unwrap();
    everything(&prepared.request.zones)
}

#[tokio::test]
async fn each_story_is_told_by_its_own_preset() {
    let (env, other) = two_stories([
        json!({"regenerateReply":{"text":"Shorter, please."}}),
        json!({"regenerateReply":{"text":"With more rain."},"ghostwrite":{"on":false}}),
    ])
    .await;
    let again = || Mode::Regenerate { target_event_seq: "9".into() };
    let (one, two) = tokio::join!(asked(&env, "s", again()), asked(&env, &other, again()));
    assert!(one.contains("Shorter, please.") && !one.contains("With more rain."));
    assert!(two.contains("With more rain.") && !two.contains("Shorter, please."));
    assert!(!one.contains("alternative in-character"));

    // What the preset does not say is told by the app, and a whole request cannot be turned off.
    let draft = asked(&env, &other, Mode::Ghostwrite { hint: Some("angrily".into()) }).await;
    assert!(draft.contains("user persona's point of view") && draft.contains("angrily"));
    env.close().await;
}

#[tokio::test]
async fn a_block_is_sent_only_when_it_was_said_to_be() {
    let (env, _) = two_stories([json!({}), json!({})]).await;
    let block = |name: &str, when: &[&str]| json!({"identifier": name, "content": format!("block-{name}"), "injectionTrigger": when});
    let blocks = [
        block("ever", &[]),
        block("send", &["normal"]),
        block("more", &["continue"]),
        block("again", &["swipe"]),
        block("mine", &["impersonate"]),
        block("other", &["quiet"]),
    ];
    env.store
        .db
        .execute_write(move |tx| {
            let preset = library(tx, "preset", json!({ "prompts": blocks }))?;
            s::story_bind_library(tx, "s", Some(&preset), &[])
        })
        .await
        .unwrap();
    let found = |text: String| {
        ["ever", "send", "more", "again", "mine", "other"]
            .into_iter()
            .filter(|name| text.contains(&format!("block-{name}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(found(sent(&env, "s").await), ["ever", "send"]);
    assert_eq!(found(asked(&env, "s", Mode::Continue { target_event_seq: "1".into() }).await), ["ever", "more"]);
    assert_eq!(
        found(asked(&env, "s", Mode::Regenerate { target_event_seq: "9".into() }).await),
        ["ever", "again"]
    );
    assert_eq!(found(asked(&env, "s", Mode::Ghostwrite { hint: None }).await), ["ever", "mine"]);
    env.close().await;
}

#[tokio::test]
async fn a_preset_turns_instructions_off_but_no_feature_on() {
    let (env, other) = two_stories([
        json!({"variables":{"on":false},"author":{"on":false},"cards":{"on":true}}),
        json!({"cards":{"on":false}}),
    ])
    .await;
    let quiet = sent(&env, "s").await;
    assert!(!quiet.contains("Current story state") && !quiet.contains("You are the author"));
    assert!(!quiet.contains("can hold a small screen"));
    assert!(sent(&env, &other).await.contains("Current story state"));

    cards_on(&env, true);
    assert!(sent(&env, "s").await.contains("can hold a small screen"));
    assert!(!sent(&env, &other).await.contains("can hold a small screen"));
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn memories_are_asked_for_in_the_words_of_the_person() {
    let (env, _) = two_stories([json!({"memoryExtract":{"text":"Only promises."}}), json!({})]).await;
    let server = phase4::loopback(&env).await;
    let ask = |id: &str| {
        crate::generation::memory_jobs::Job::Extract(ipc::StartMemoryExtractInputV1 {
            expected_visibility_epoch: None,
            expected_restore_generation: None,
            story_id: "s".into(),
            request_id: id.into(),
            channel: "scene".into(),
            profile_id: "p".into(),
            model_override: None,
            start_seq: None,
            end_seq: None,
            include_episode: false,
        })
    };
    // The preset wins over the app, and what the answer looks like is always told.
    let patch = AppSettingsPatchV1 {
        utility_prompts: Some(UtilityPromptsPatchV1 {
            memory_extract: Some("Only places.".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    env.store.settings.update(patch).unwrap();
    memory_jobs::admit(&env.store, &env.mgr, ask("own")).await.unwrap();
    let request = phase4::reply(&server, 200, "{}").await;
    assert!(request.contains("Only promises.") && request.contains("short_term_notes"));
    assert!(!request.contains("Only places.") && !request.contains("durable facts"));
    assert_eq!(env.wait("own").await.status, TaskStatus::Completed);
    env.close().await;
}

#[tokio::test]
async fn regeneration_rewinds_state_and_prompts_keep_bridge_keys_out_of_write_instructions() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            ensure(tx, &input("start"), true)?;
            library(
                tx,
                "status_panel",
                json!({"variables":[
                    {"key":"private","default":"DoNotDisclose","aiRead":false,"aiWrite":false},
                    {"key":"ro","default":"visible","aiRead":true},
                    {"key":"hp","kind":"number","default":17,"aiWrite":true,"updateMode":"regex_bridge"}
                ]}),
            )?;
            let preset = library(
                tx,
                "preset",
                json!({"prompts":[{"identifier":"main","role":"system","content":"Secret={{getvar::private}} Health={{getvar::hp}}"}]}),
            )?;
            s::story_bind_library(tx, "s", Some(&preset), &[])?;
            let mut e = event(&input("start"), "Past.".into(), Some("old"));
            e.meta_json = Some(json!({"bridgeEffects":[{"key":"hp","value":49}]}).to_string());
            s::append_event(tx, e)?;
            Ok(())
        })
        .await
        .unwrap();
    let normal = sent(&env, "s").await;
    assert!(normal.contains("Health=49") && normal.contains("visible"), "{normal}");
    assert!(!normal.contains("DoNotDisclose") && !normal.contains("<updateVar>"));
    let regen = asked(&env, "s", Mode::Regenerate { target_event_seq: "2".into() }).await;
    assert!(regen.contains("Health=17") && !regen.contains("Health=49"), "{regen}");
    env.store
        .db
        .execute_write(|tx| {
            library(tx, "status_panel", json!({"variables":[{"key":"mana","aiWrite":true}]}))?;
            Ok(())
        })
        .await
        .unwrap();
    let mixed = sent(&env, "s").await;
    let (native, read_only) = mixed.split_once("Current story state (read-only):").unwrap();
    assert!(native.contains("mana") && native.contains("<updateVar>") && !native.contains("- hp ("));
    assert!(read_only.contains("- hp (number, regex bridge): 49"));
    env.close().await;
}
