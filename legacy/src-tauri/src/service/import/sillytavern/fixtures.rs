//! 시험용 SillyTavern 파일을 코드로 만든다. 실제 배포 파일(카드·채팅·프리셋)은 저장소에 넣을 수 없어서,
//! 가져오기 시험에 필요한 모양만 같게 만든다: Seraphina 카드(로어북 항목 4개), 12개짜리 채팅(숨김 3개), 표정 그림, OpenAI 프리셋.
use std::path::{Path, PathBuf};

use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::{json, Value};

use super::card::tests::png_with_text;

/// ST가 붙이는 채팅 파일 이름 모양 (제목은 파일 이름에서)
pub const CHAT_FILE: &str = "Seraphina - 2026-03-18@10h00m00s.jsonl";

/// 캐릭터 카드 (v2). 로어북 항목 4개, 정규식 없음, 가져올 때 경고 없음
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

/// 카드 데이터가 없는 그냥 그림 (표정 그림·페르소나 프사)
pub fn plain_png() -> Vec<u8> {
    let mut img = vec![];
    image::RgbImage::from_pixel(4, 4, image::Rgb([9, 8, 7]))
        .write_to(&mut std::io::Cursor::new(&mut img), image::ImageFormat::Png)
        .unwrap();
    img
}

/// 채팅 줄 (첫 줄은 머리). 짝수 = Seraphina, 홀수 = Min. 0·1·3은 숨김,
/// 0은 swipe_id(5)가 스와이프 수와 맞지 않음(경고 하나), 2는 모델 기록이 있음
pub fn chat_lines() -> Vec<Value> {
    let mut out = vec![json!({ "user_name": "Min", "character_name": "Seraphina", "create_date": "2026-03-18@10h00m00s", "chat_metadata": {} })];
    for i in 0..12 {
        let user = i % 2 == 1;
        let mes = if i == 0 {
            "mes content <cg>amusement</cg>".to_string()
        } else {
            format!("message {i}")
        };
        let mut m = json!({
            "name": if user { "Min" } else { "Seraphina" },
            "is_user": user,
            "is_system": matches!(i, 0 | 1 | 3),
            "send_date": format!("2026-03-18T10:{i:02}:00.000Z"),
            "mes": mes,
        });
        if i == 0 {
            m["swipe_id"] = json!(5);
            m["swipes"] = json!([mes]);
        }
        if i == 2 {
            m["extra"] = json!({ "api": "makersuite", "model": "gemini-3.7-flash" });
        }
        out.push(m);
    }
    out
}

pub fn chat_jsonl() -> String {
    chat_lines().iter().map(Value::to_string).collect::<Vec<_>>().join("\n")
}

/// OpenAI(채팅 완성) 프리셋: main → worldInfoBefore → personaDescription → charDescription → worldInfoAfter → chatHistory → jailbreak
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

/// 가져오기용 파일들을 `dir`에 쓴다
pub struct Files {
    pub card: PathBuf,
    pub chat: PathBuf,
    /// joy·anger·neutral·admiration·amusement 표정 그림
    pub sprites: Vec<PathBuf>,
    pub preset: PathBuf,
    pub persona: PathBuf,
}

pub fn write_files(dir: &Path) -> Files {
    let put = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p
    };
    Files {
        card: put("default_Seraphina.png", &card_png()),
        chat: put(&format!("chats/{CHAT_FILE}"), chat_jsonl().as_bytes()),
        sprites: ["joy", "anger", "neutral", "admiration", "amusement"]
            .iter()
            .map(|n| put(&format!("Seraphina/{n}.png"), &plain_png()))
            .collect(),
        preset: put("Default.json", preset_json().to_string().as_bytes()),
        persona: put("user-default.png", &plain_png()),
    }
}
