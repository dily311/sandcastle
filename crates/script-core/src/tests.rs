use super::*;

fn sample() -> StoryScriptData {
    StoryScriptData {
        schema_version: 1,
        logical_id: "7f3c9d1a-4b2e-4f8a-9c1d-2e5f6a7b8c9d".into(),
        language: ScriptLanguage::Stscript,
        hooks: vec![ScriptHook::DayChanged],
        channels: vec!["scene".into()],
        watch_vars: vec!["hp".into()],
        permissions: ScriptPermissions {
            read_vars: vec!["hp".into()],
            ..Default::default()
        },
        code: "/echo hi".into(),
    }
}

#[test]
fn schema_and_logical_identity() {
    let mut data = sample();
    assert_eq!(data.validate(), Ok(()));
    for version in [0, 2, u32::MAX] {
        data.schema_version = version;
        assert_eq!(data.validate(), Err(ValidationError::SchemaVersion));
    }
    data.schema_version = 1;
    for invalid in ["", " ", "x", "7f3c9d1a-4b2e-4f8a-9c1d-2e5f6a7b8c9z"] {
        data.logical_id = invalid.into();
        assert_eq!(data.validate(), Err(ValidationError::LogicalId));
    }
}

#[test]
fn limits_count_utf8_bytes_inclusively() {
    let mut data = sample();
    for (language, cap) in [
        (ScriptLanguage::Stscript, 16_384),
        (ScriptLanguage::Javascript, 32_768),
    ] {
        data.language = language;
        data.code = "a".repeat(cap - 3) + "힘";
        assert_eq!(data.validate(), Ok(()));
        data.code.push('x');
        assert_eq!(data.validate(), Err(ValidationError::SourceTooLarge));
    }
}

#[test]
fn watching_requires_read_access_to_every_key() {
    let mut data = sample();
    data.watch_vars.push("secret".into());
    data.permissions.write_vars.push("*".into());
    assert!(data.permissions.can_write("secret"));
    assert_eq!(data.validate(), Err(ValidationError::WatchVars));
    data.permissions.read_vars.push("secret".into());
    assert_eq!(data.validate(), Ok(()));
    data.watch_vars.push("unknown".into());
    data.permissions.read_vars.push("*".into());
    assert_eq!(data.validate(), Ok(()));
    data.permissions.read_vars.clear();
    data.watch_vars.clear();
    assert_eq!(data.validate(), Ok(()));
}

#[test]
fn channels_are_exact_or_scoped_wildcards_and_never_notices() {
    let mut data = sample();
    assert!(data.matches_hook(ScriptHook::DayChanged));
    assert!(!data.matches_hook(ScriptHook::Manual));
    data.channels.clear();
    assert_eq!(data.validate(), Err(ValidationError::Channel));
    for bad in [
        "",
        "scene:*",
        "feed:*",
        "dm:",
        "dm:  ",
        "dm:\0",
        "x:y",
        "notice:*",
        "notice:variables",
    ] {
        data.channels = vec!["*".into(), bad.into()];
        assert_eq!(data.validate(), Err(ValidationError::Channel));
        assert!(!data.matches_channel(bad));
    }
    for kind in ["dm", "group", "call", "board", "letter"] {
        let room = format!("{kind}:abc");
        data.channels = vec![format!("{kind}:*")];
        assert_eq!(data.validate(), Ok(()));
        assert!(data.matches_channel(&room));
        assert!(!data.matches_channel("feed"));
        data.channels = vec![room.clone()];
        assert_eq!(data.validate(), Ok(()));
        assert!(data.matches_channel(&room));
        assert!(!data.matches_channel(&format!("{room}2")));
    }
    data.channels = vec!["*".into()];
    for room in ["feed", "scene", "dm:abc"] {
        assert!(data.matches_channel(room));
    }
}

#[test]
fn execution_order_has_two_tie_breakers() {
    let mut rows = [(2, "a", "b"), (2, "b", "a"), (1, "c", "a"), (2, "a", "a")];
    rows.sort_by_key(|&(order, key, id)| script_order(order, key, id));
    assert_eq!(
        rows,
        [(1, "c", "a"), (2, "a", "a"), (2, "a", "b"), (2, "b", "a")]
    );
}

#[test]
fn canonical_digest_covers_every_approval_field() {
    let data = sample();
    let hash = data.approval_sha256();
    assert_eq!(
        hash,
        "be173bd227063574e1356d3f179605afecec71c09e7f7a9533a405c1a2f27125"
    );
    let restored: StoryScriptData = serde_json::from_value(json!(data)).unwrap();
    assert_eq!(hash, restored.approval_sha256());
    let edits: &[fn(&mut StoryScriptData)] = &[
        |d| d.logical_id.replace_range(0..1, "8"),
        |d| d.language = ScriptLanguage::Javascript,
        |d| d.code.push(' '),
        |d| d.hooks.push(ScriptHook::BeforeGenerate),
        |d| d.channels.push("feed".into()),
        |d| d.watch_vars.clear(),
        |d| d.permissions.read_vars.push("x".into()),
        |d| d.permissions.write_vars.push("x".into()),
        |d| d.permissions.inject_prompt = true,
        |d| d.permissions.emit_notice = true,
        |d| d.permissions.emit_narrate = true,
        |d| d.permissions.suggest_draft = true,
        |d| d.permissions.block_send = true,
    ];
    for edit in edits {
        let mut other = data.clone();
        edit(&mut other);
        assert_ne!(other.approval_sha256(), hash, "{other:?}");
    }
}

#[test]
fn effect_wire_tags_are_snake_case() {
    assert_eq!(
        json!(ScriptEffect::CancelSend {
            reason: "wait".into()
        }),
        json!({"type":"cancel_send","reason":"wait"})
    );
    assert!(serde_json::from_value::<ScriptEffect>(json!({"type":"send"})).is_err());
}
