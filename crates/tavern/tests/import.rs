mod fixtures;
use base64::{prelude::BASE64_STANDARD, Engine};
use fixtures::*;
use serde_json::{json, Value};
use tavern::*;

#[test]
fn imported_preset_preserves_prompt_inputs() {
    let preset_json = json!({
        "temperature": 0.5, "openai_max_tokens": 200, "openai_max_context": 4000, "stream_openai": false,
        "prompts": [
            { "identifier": "main", "name": "Main", "role": "system", "content": "You are {{char}}." },
            { "identifier": "chatHistory", "marker": true },
            { "identifier": "jailbreak", "role": "system", "content": "Reply in Korean." },
            { "identifier": "nudge", "role": "system", "content": "Keep going", "injection_trigger": ["continue"] }
        ],
        "prompt_order": [ { "character_id": 100001, "order": [
            { "identifier": "main", "enabled": true },
            { "identifier": "chatHistory", "enabled": true },
            { "identifier": "nudge", "enabled": true },
            { "identifier": "jailbreak", "enabled": true }
        ]}],
        "extensions": { "regex_scripts": [ { "scriptName": "bad", "findRegex": "/(unclosed/", "placement": [2] } ] }
    });
    let p = parse_preset(&bytes(&preset_json), "My Preset").unwrap();
    assert_eq!(p.blocks.len(), 4);
    assert_eq!(p.blocks[0].content, "You are {{char}}.");
    assert_eq!(p.blocks[2].triggers, json!(["continue"]));
    assert_eq!(p.blocks[3].content, "Reply in Korean.");
    assert_eq!(p.settings["stream"], false);
    assert_eq!(p.settings["max_tokens"], 200);
    assert_eq!(p.regex[0].find_regex, "/(unclosed/");
}

#[test]
fn v3_text_and_json_round_trip() {
    let raw = json!({"spec":"chara_card_v3","data":{"name":"나","extensions":{"unknown":[1,2]}}});
    let png = png_with_text("ccv3", &BASE64_STANDARD.encode(bytes(&raw)));
    let c = parse_card(&png).unwrap();
    assert_eq!(c, parse_card(&bytes(&raw)).unwrap());
    let restored: Card = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
    assert_eq!(restored.raw, raw);
    assert!(matches!(
        parse_card(&png_with_text("chara", "!")),
        Err(Error::Base64(_))
    ));
}

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

#[test]
fn st_seraphina_card() {
    let c = parse_card(&card_png()).unwrap();
    assert_eq!(c.raw, card_json());
    assert_eq!(c.name, "Seraphina");
    assert!(c.description.starts_with("[Seraphina's Personality="));
    assert!(c
        .first_message
        .unwrap()
        .starts_with("*You wake with a start"));
    assert!(c.regex.is_empty() && c.warnings.is_empty());
    let book = c.book.unwrap();
    assert_eq!(book.name, "Eldoria");
    assert_eq!(book.entries.len(), 4);
    assert!(book.entries.iter().all(|e| e.enabled && !e.keys.is_empty()));
}

#[test]
fn st_default_preset() {
    let p = parse_preset(&bytes(&preset_json()), "Default").unwrap();
    assert_eq!(p.name, "Default");
    assert_eq!(p.raw, preset_json());
    assert!(p.warnings.is_empty());
    assert_eq!(p.settings["max_tokens"], 300);
    assert_eq!(p.settings["context_size"], 4095);
    assert!(p.sanitized_raw().get("proxy_password").is_none());
    assert!(p.raw["prompt_order"].is_array());
    assert_eq!(
        p.blocks
            .iter()
            .map(|b| b.identifier.as_str())
            .collect::<Vec<_>>(),
        [
            "main",
            "worldInfoBefore",
            "personaDescription",
            "charDescription",
            "worldInfoAfter",
            "chatHistory",
            "jailbreak"
        ]
    );
}

#[test]
fn st_persona_avatar_is_not_a_card() {
    assert!(matches!(parse_card(&plain_png()), Err(Error::MissingCard)));
}

#[test]
fn imports_standalone_regex_and_world_info() {
    let r = parse_regex_scripts(&bytes(
        &json!([{"scriptName":"Asterisks","findRegex":"/\\*/g","placement":[2]}]),
    ))
    .unwrap();
    assert_eq!(r.scripts[0].name, "Asterisks");
    assert_eq!(r.scripts[0].scope, Scope::Global);
    let b = parse_lorebook(
        &bytes(&json!({"entries":{"0":{"key":["moon"],"content":"The moon is red.","order":3}}})),
        "달",
    )
    .unwrap();
    assert_eq!(b.name, "달");
    assert_eq!(b.entries.len(), 1);
}

#[test]
fn detects_kinds() {
    let kind = |v: Value| detect(&bytes(&v));
    assert_eq!(
        kind(json!({ "spec": "chara_card_v3", "data": {} })).unwrap(),
        Kind::Character
    );
    assert_eq!(
        kind(json!({ "name": "a", "first_mes": "b" })).unwrap(),
        Kind::Character
    );
    assert_eq!(kind(json!({ "prompts": [] })).unwrap(), Kind::Preset);
    assert_eq!(kind(json!({ "findRegex": "/a/" })).unwrap(), Kind::Regex);
    assert_eq!(kind(json!({ "entries": {} })).unwrap(), Kind::WorldInfo);

    assert_eq!(kind(json!({"message":"hi"})).unwrap(), Kind::QuickReply);
    assert!(kind(json!({"hello":1})).is_err());
    assert!(detect(b"not json").is_err());
}

#[test]
fn reads_card_from_png_preferring_ccv3() {
    let mut img = png_with_text("chara", &BASE64_STANDARD.encode(bytes(&v2_card())));
    let c = parse_card(&img).unwrap();
    assert_eq!(c.name, "Aria");
    assert_eq!(c.book.unwrap().entries[0].content, "Her sword.");
    assert_eq!(c.regex.len(), 1);
    assert_eq!(c.warnings.len(), 1);
    let v3 = json!({"spec":"chara_card_v3","data":{"name":"V3"}});
    insert_chunk(
        &mut img,
        b"iTXt",
        format!(
            "CCV3\0\0\0ko\0name\0 {}\n",
            BASE64_STANDARD.encode(bytes(&v3))
        )
        .as_bytes(),
    );
    assert_eq!(parse_card(&img).unwrap().raw, v3);
    assert!(parse_card(&png_with_text("Comment", "hi")).is_err());
    assert!(parse_card(&img[..img.len() - 16]).is_err());
}

#[test]
fn maps_v2_card() {
    let c = parse_card(&bytes(&v2_card())).unwrap();
    assert_eq!(c.name, "Aria");
    assert_eq!(c.description, "A knight.\n\n[Personality]\nBrave");
    assert_eq!(c.first_message.as_deref(), Some("Hello."));
    assert_eq!(c.alternate_first_message, vec!["Hi"]);
    assert_eq!(c.system_prompt_override, None);
    let book = c.book.unwrap();
    assert_eq!(book.name, "Aria 로어북");
    assert_eq!(book.entries[0].keys, vec!["sword"]);
    assert_eq!(c.regex.len(), 1);
    assert_eq!(c.regex[0].scope, Scope::Character);
    assert_eq!(c.warnings.len(), 1, "{:?}", c.warnings);
}

#[test]
fn maps_v1_card_and_requires_name() {
    let c = parse_card(&bytes(
        &json!({ "name": "Old", "description": "d", "first_mes": "" }),
    ))
    .unwrap();
    assert_eq!(c.name, "Old");
    assert_eq!(c.first_message, None);
    assert!(parse_card(&bytes(&json!({ "description": "no name" }))).is_err());
}

#[test]
fn embedded_replies_and_favorite() {
    let mut v = v2_card();
    v["data"]["extensions"]["fav"] = json!("TRUE");
    v["data"]["extensions"]["quickReply"] = json!({"message":"hello","isHidden":true});
    let c = parse_card(&bytes(&v)).unwrap();
    assert!(c.favorite);
    assert!(c.quick_replies[0].items[0].hidden);
    assert_eq!(c.quick_replies[0].scope, Scope::Character);
    let set = json!({"name":"go","qrList":[{"message":"go"}]});
    let p = parse_preset(
        &bytes(
            &json!({"prompts":[],"extensions":{"quick_replies":[set],"SPreset":{"sets":[set]}}}),
        ),
        "p",
    )
    .unwrap();
    assert_eq!(p.quick_replies.len(), 1);
    assert_eq!(p.quick_replies[0].scope, Scope::Preset);
}

#[test]
fn mixed_buttons_and_sets() {
    let v = json!([{"message":"hello"},{"name":"set","qrList":[]},{"title":"other","message":"!"}]);
    let q = parse_quick_replies(&bytes(&v), "buttons").unwrap();
    assert_eq!(q.raw, v);
    assert_eq!(q.sets.len(), 2);
    assert_eq!(q.sets[1].items.len(), 2);
    assert!(!q.sets[1].auto_send);
}
