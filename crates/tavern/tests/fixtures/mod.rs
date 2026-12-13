use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::{json, Value};
pub fn card_json() -> Value {
    let entry = |keys: &[&str], content: &str| json!({ "keys": keys, "content": content, "enabled": true });
    json!({
        "spec": "chara_card_v2", "spec_version": "2.0",
        "data": {
            "name": "Seraphina",
            "description": "[Seraphina's Personality= \"caring\", \"protective\", \"gentle\"]",
            "personality": "", "scenario": "",
            "first_mes": "*You wake with a start, deep in the forest.* \"You are safe now,\" Seraphina says.",
            "mes_example": "", "alternate_greetings": [], "system_prompt": "", "post_history_instructions": "", "tags": [],
            "character_book": { "name": "Eldoria", "entries": [
                entry(&["Eldoria", "forest"], "{{user}}: \"What is Eldoria?\" {{char}}: \"An ancient forest.\""),
                entry(&["glade"], "The glade is Seraphina's home."),
                entry(&["shadow"], "Shadowfangs roam at night."),
                entry(&["magic"], "Seraphina heals with light magic."),
            ] },
            "extensions": {}
        }
    })
}

pub fn card_png() -> Vec<u8> {
    png_with_text("chara", &BASE64_STANDARD.encode(card_json().to_string()))
}

pub fn preset_json() -> Value {
    let marker = |id: &str, name: &str| json!({ "identifier": id, "name": name, "system_prompt": true, "marker": true });
    let order = [
        "main",
        "worldInfoBefore",
        "personaDescription",
        "charDescription",
        "worldInfoAfter",
        "chatHistory",
        "jailbreak",
    ];
    json!({
        "temperature": 1, "top_p": 1, "top_k": 0,
        "openai_max_tokens": 300, "openai_max_context": 4095,
        "proxy_password": "secret",
        "prompts": [
            { "identifier": "main", "name": "Main Prompt", "system_prompt": true, "role": "system",
              "content": "Write {{char}}'s next reply in a fictional chat between {{char}} and {{user}}." },
            marker("worldInfoBefore", "World Info (before)"),
            marker("personaDescription", "Persona Description"),
            marker("charDescription", "Char Description"),
            marker("worldInfoAfter", "World Info (after)"),
            marker("chatHistory", "Chat History"),
            { "identifier": "jailbreak", "name": "Post-History Instructions", "system_prompt": true, "role": "system", "content": "" },
        ],
        "prompt_order": [{ "character_id": 100001, "order": order.iter().map(|id| json!({ "identifier": id, "enabled": true })).collect::<Vec<_>>() }]
    })
}

pub fn plain_png() -> Vec<u8> {
    BASE64_STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
        .unwrap()
}

pub fn insert_chunk(img: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let iend = img.len() - 12;
    let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    chunk.extend_from_slice(&[0; 4]);
    img.splice(iend..iend, chunk);
}

pub fn png_with_text(keyword: &str, text: &str) -> Vec<u8> {
    let mut img = plain_png();
    insert_chunk(&mut img, b"tEXt", format!("{keyword}\0{text}").as_bytes());
    img
}
pub(crate) fn v2_card() -> Value {
    json!({
        "spec": "chara_card_v2", "spec_version": "2.0",
        "data": {
            "name": "Aria", "description": "A knight.", "personality": "Brave", "scenario": "",
            "first_mes": "Hello.", "mes_example": "<START>", "alternate_greetings": ["Hi", " "],
            "system_prompt": "", "post_history_instructions": "Stay brave", "tags": ["fantasy"],
            "character_book": { "entries": [ { "keys": ["sword"], "content": "Her sword.", "enabled": true } ] },
            "extensions": { "regex_scripts": [ { "scriptName": "r", "findRegex": "/a/g", "placement": [2] } ] }
        }
    })
}
