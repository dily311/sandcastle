use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::models::conversation::Character;
use crate::{
    models::ai_service::{ChatContext, GenerationType, PromptRequest, PromptRole},
    service::prompt::PromptManager,
};

async fn pool() -> DbPool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    pool
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[tokio::test]
async fn imports_png_card_with_book_regex_and_avatar() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let encoded = BASE64_STANDARD.encode(card::tests::v2_card().to_string());
    let path = write(dir.path(), "aria.png", &card::tests::png_with_text("chara", &encoded));

    let SillyTavernImport::Character {
        character,
        world_info_book_id,
        regex_count,
        warnings,
        ..
    } = import_file(&db, dir.path(), &path, None).await.unwrap()
    else {
        panic!("캐릭터여야 함")
    };
    assert_eq!(character.name, "Aria");
    assert_eq!(regex_count, 1);
    assert_eq!(warnings.len(), 1);
    let avatar = character.avatar.expect("아바타 저장");
    assert!(std::path::Path::new(&avatar).is_file());

    // 로어북이 캐릭터에 연결되어 있음
    let book_id = world_info_book_id.unwrap();
    let linked = db::conversation::get_character_world_info_ids(&db, &character.id).await.unwrap();
    assert_eq!(linked, vec![book_id.clone()]);
    let entries = db::conversation::get_all_worldinfo_entries(&db, &book_id).await.unwrap();
    assert_eq!(entries[0].content, "Her sword.");

    // 정규식은 캐릭터 범위
    let scripts = db::regex::get_regex_scripts_for(&db, Some(&character.id), None).await.unwrap();
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].source_format, "sillytavern");
}

#[tokio::test]
async fn imported_preset_drives_prompt_assembly() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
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
    let path = write(dir.path(), "My Preset.json", preset_json.to_string().as_bytes());

    let SillyTavernImport::Preset {
        preset_id,
        name,
        block_count,
        regex_count,
        warnings,
        ..
    } = import_file(&db, dir.path(), &path, None).await.unwrap()
    else {
        panic!("프리셋이어야 함")
    };
    assert_eq!(name, "My Preset");
    assert_eq!(block_count, 4);
    assert_eq!(regex_count, 0, "컴파일 안 되는 정규식은 건너뜀");
    assert_eq!(warnings.len(), 1);

    let loaded = PromptManager::load_preset(&db, Some(&preset_id)).await.unwrap().unwrap();
    let request = |gen| PromptRequest {
        context: ChatContext {
            user_images: vec![],
            char_name: Some("Aria".into()),
            ..Default::default()
        },
        user_message: "hi".into(),
        preset_id: Some(preset_id.clone()),
        context_limit: 0,
        world_info_ratio: 0.5,
        generation_type: gen,
    };
    let p = PromptManager.build(request(GenerationType::Normal), Some(&loaded)).unwrap();
    let texts: Vec<_> = p.messages.iter().map(|m| (m.role, m.content.as_str())).collect();
    assert_eq!(
        texts,
        vec![
            (PromptRole::System, "You are Aria."),
            (PromptRole::User, "hi"),
            (PromptRole::System, "Reply in Korean."),
        ]
    );
    assert_eq!(p.chat_options.max_tokens, Some(200));
    assert!(!p.chat_options.stream);

    // continue 생성에서만 nudge 블록이 들어감 (triggers가 제대로 저장됐는지 확인)
    let p = PromptManager.build(request(GenerationType::Continue), Some(&loaded)).unwrap();
    assert!(p.messages.iter().any(|m| m.content == "Keep going"));
}

#[tokio::test]
async fn imports_standalone_regex_and_world_info() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();

    let path = write(
        dir.path(),
        "regex.json",
        json!([{ "scriptName": "Asterisks", "findRegex": "/\\*/g", "replaceString": "", "placement": [2] }])
            .to_string()
            .as_bytes(),
    );
    let SillyTavernImport::Regex { scripts, .. } = import_file(&db, dir.path(), &path, None).await.unwrap() else {
        panic!("정규식이어야 함")
    };
    assert_eq!(scripts[0].scope, RegexScope::Global);
    assert_eq!(scripts[0].name, "Asterisks");

    let path = write(
        dir.path(),
        "lore.json",
        json!({ "entries": { "0": { "key": ["moon"], "content": "The moon is red.", "order": 3 } } })
            .to_string()
            .as_bytes(),
    );
    let SillyTavernImport::WorldInfo { book, entry_count, .. } = import_file(&db, dir.path(), &path, Some("달".into())).await.unwrap() else {
        panic!("월드인포여야 함")
    };
    assert_eq!(book.name, "달");
    assert_eq!(entry_count, 1);
}

#[test]
fn detect_kinds() {
    let kind = |v: Value| detect(v.to_string().as_bytes()).map(|(k, _)| k);
    assert_eq!(kind(json!({ "spec": "chara_card_v3", "data": {} })).unwrap(), SillyTavernKind::Character);
    assert_eq!(kind(json!({ "name": "a", "first_mes": "b" })).unwrap(), SillyTavernKind::Character);
    assert_eq!(kind(json!({ "prompts": [] })).unwrap(), SillyTavernKind::Preset);
    assert_eq!(kind(json!({ "findRegex": "/a/" })).unwrap(), SillyTavernKind::Regex);
    assert_eq!(kind(json!({ "entries": {} })).unwrap(), SillyTavernKind::WorldInfo);
    assert_eq!(
        detect(
            b"{\"user_name\":\"u\",\"character_name\":\"c\",\"chat_metadata\":{}}
{\"mes\":\"x\"}"
        )
        .unwrap()
        .0,
        SillyTavernKind::Chat
    );
    assert!(kind(json!({ "hello": 1 })).is_err());
    assert!(detect(b"not json").is_err());
}

// =======================================
// 실제 SillyTavern 배포 파일 (tests/sillyTavern)
// =======================================

fn st_sample(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sillyTavern").join(rel)
}

async fn import_seraphina(db: &DbPool, dir: &Path) -> (Character, String) {
    let SillyTavernImport::Character {
        character,
        world_info_book_id,
        regex_count,
        warnings,
        ..
    } = import_file(db, dir, &st_sample("character/default_Seraphina.png"), None).await.unwrap()
    else {
        panic!("캐릭터여야 함")
    };
    assert_eq!(regex_count, 0);
    assert!(warnings.is_empty(), "{warnings:?}");
    (character, world_info_book_id.expect("character_book → 로어북"))
}

#[tokio::test]
async fn st_seraphina_card() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let (character, book_id) = import_seraphina(&db, dir.path()).await;

    assert_eq!(character.name, "Seraphina");
    assert!(character.description.starts_with("[Seraphina's Personality="));
    assert!(character.first_message.as_deref().unwrap().starts_with("*You wake with a start"));
    assert!(std::path::Path::new(character.avatar.as_deref().unwrap()).is_file());

    let entries = db::conversation::get_all_worldinfo_entries(&db, &book_id).await.unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|e| e.enabled && !e.keys.is_empty()));
    assert_eq!(db::conversation::get_character_world_info_ids(&db, &character.id).await.unwrap(), vec![book_id]);
}

#[tokio::test]
async fn st_default_preset() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let SillyTavernImport::Preset {
        preset_id,
        name,
        block_count,
        warnings,
        ..
    } = import_file(&db, dir.path(), &st_sample("presets/Default.json"), None).await.unwrap()
    else {
        panic!("프리셋이어야 함")
    };
    assert_eq!(name, "Default");
    assert_eq!(block_count, 12);
    assert_eq!(warnings.len(), 1, "{warnings:?}");

    let preset = db::ai_service::get_prompt_preset(&db, &preset_id).await.unwrap();
    let settings = preset.settings_json.unwrap();
    assert_eq!(settings["max_tokens"], 300);
    assert_eq!(settings["context_size"], 4095);
    let compat = preset.compatibility_json.unwrap();
    assert!(compat.get("proxy_password").is_none(), "비밀번호는 저장하지 않음");
    assert!(compat["prompt_order"].is_array());
}

/// Seraphina + Default 프리셋으로 조립한 프롬프트가 ST와 같은 순서인지
#[tokio::test]
async fn st_seraphina_prompt_matches_sillytavern_order() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let (character, book_id) = import_seraphina(&db, dir.path()).await;
    let SillyTavernImport::Preset { preset_id, .. } = import_file(&db, dir.path(), &st_sample("presets/Default.json"), None).await.unwrap() else {
        panic!()
    };
    let preset = PromptManager::load_preset(&db, Some(&preset_id)).await.unwrap().unwrap();
    let p = PromptManager
        .build(
            PromptRequest {
                context: ChatContext {
                    user_images: vec![],
                    char_name: Some(character.name.clone()),
                    user_name: Some("Min".into()),
                    character_info: Some(character.description.clone()),
                    persona_info: "A lost traveler.".into(),
                    world_info: db::conversation::get_all_worldinfo_entries(&db, &book_id).await.unwrap(),
                    history: vec![crate::models::ai_service::HistoryItem {
                        images: vec![],
                        role: "assistant".into(),
                        content: character.first_message.clone().unwrap(),
                        source: None,
                        message_id: None,
                    }],
                    ..Default::default()
                },
                user_message: "Where am I? Is this the forest?".into(),
                preset_id: Some(preset_id),
                context_limit: 0,
                world_info_ratio: 0.5,
                generation_type: GenerationType::Normal,
            },
            Some(&preset),
        )
        .unwrap();

    // main → worldInfoBefore → personaDescription → charDescription → chatHistory (빈 블록은 빠짐)
    let m = &p.messages;
    assert_eq!(m.len(), 6, "{:#?}", m.iter().map(|x| &x.content[..x.content.len().min(40)]).collect::<Vec<_>>());
    assert_eq!(m[0].content, "Write Seraphina's next reply in a fictional chat between Seraphina and Min.");
    assert!(m[1].content.starts_with("Min: \"What is Eldoria?\""), "로어북 매크로 치환 + 'forest' 키워드");
    assert_eq!(m[2].content, "A lost traveler.");
    assert!(m[3].content.starts_with("[Seraphina's Personality="));
    assert_eq!((m[4].role, m[5].role), (PromptRole::Assistant, PromptRole::User));
    assert!(m[..4].iter().all(|x| x.role == PromptRole::System));

    assert_eq!(p.chat_options.max_tokens, Some(300));
    assert_eq!(p.chat_options.temperature, Some(1.0));
    assert_eq!(p.chat_options.top_k, None, "top_k 0 = 사용 안 함");
    assert!(p.total_tokens() < 4095 - 300, "프리셋 컨텍스트(4095) 안에 들어감");
}

/// ST 표정 스프라이트 폴더 → 채팅 이미지 (파일 이름 = 키)
#[tokio::test]
async fn st_expression_sprites_become_chat_images() {
    if !crate::test_fixtures::present() {
        return;
    }
    use crate::service::chat::chat_images::{add_images, image_rules, sanitize_cg_tags};

    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let (character, _) = import_seraphina(&db, dir.path()).await;

    let mut sprites: Vec<_> = std::fs::read_dir(st_sample("character/Seraphina"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    sprites.sort();
    let added = add_images(&db, dir.path(), &character.id, &sprites).await.unwrap();
    assert_eq!(added.len(), 28);
    let keys: Vec<_> = added.iter().map(|i| i.key.as_str()).collect();
    assert!(keys.contains(&"joy") && keys.contains(&"anger") && keys.contains(&"neutral"));
    assert!(added.iter().all(|i| std::path::Path::new(&i.path).is_file()));

    let rules = image_rules(&added, &Default::default()).unwrap();
    assert!(rules.contains("admiration, amusement, anger"));
    let (text, refs) = sanitize_cg_tags("*smiles* <cg>Joy</cg> <cg>happy</cg>", &added);
    assert_eq!(text, "*smiles* <cg>joy</cg> ");
    assert_eq!(refs.len(), 1);
}

#[tokio::test]
async fn st_persona_avatar_is_not_a_card() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let err = import_file(&db, dir.path(), &st_sample("persona/user-default.png"), None)
        .await
        .err()
        .expect("데이터 없는 PNG는 거부");
    assert!(err.to_response().message.contains("캐릭터 카드 데이터"));
}

fn st_chat_sample() -> std::path::PathBuf {
    let dir = st_sample("chats/Seraphina");
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .expect("채팅 샘플")
}

#[tokio::test]
async fn st_chat_attaches_to_character_by_name() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let (character, _) = import_seraphina(&db, dir.path()).await;

    let SillyTavernImport::Chat {
        conversation,
        message_count,
        hidden_count,
        warnings,
    } = import_file(&db, dir.path(), &st_chat_sample(), None).await.unwrap()
    else {
        panic!("채팅이어야 함")
    };
    assert_eq!(conversation.character_id, character.id);
    assert_eq!(conversation.mode, "chat");
    assert!(conversation.title.starts_with("Seraphina - 2026-03-18"));
    assert_eq!((message_count, hidden_count), (12, 3));
    assert_eq!(conversation.message_count, 12);
    assert_eq!(warnings.len(), 1, "첫 메시지의 swipe_id(5)가 스와이프 수와 맞지 않음: {warnings:?}");
    assert_eq!(conversation.meta.as_ref().unwrap()["importedFrom"], "sillytavern");

    let msgs = db::conversation::get_messages(&db, &conversation.id, 100, None).await.unwrap();
    assert_eq!(
        msgs.iter().map(|m| m.seq).collect::<Vec<_>>(),
        (1..=12).collect::<Vec<_>>(),
        "시간 순서 = 원래 순서"
    );
    assert_eq!(msgs[0].content, "mes content <cg>amusement</cg>");
    assert_eq!(msgs[0].character_id.as_deref(), Some(character.id.as_str()));
    let meta0 = msgs[0].meta.as_ref().unwrap();
    assert_eq!(meta0["hidden"], true);
    assert_eq!(meta0["sender"]["id"], character.id.as_str());
    assert_eq!(msgs[5].role, "user");
    assert_eq!(msgs[5].character_id, None);
    assert_eq!(msgs[2].meta.as_ref().unwrap()["info"]["model"], "gemini-3.7-flash");

    // 5-E-3: 목록 시각은 마지막 메시지 시각, 메시지의 updated_at은 가져온 때 (동기화가 바뀐 행으로 고르게)
    let last = msgs.iter().map(|m| m.created_at).max().unwrap();
    assert_eq!(conversation.last_message_at, Some(last));
    assert!(last < conversation.created_at, "샘플은 예전 대화");
    assert!(msgs.iter().all(|m| m.updated_at >= conversation.created_at));

    // 프롬프트용 기록에서는 숨긴 메시지(3개)가 빠진다
    let ctx = crate::service::chat::context_manager::ContextManager
        .build_context(
            &db,
            crate::models::ai_service::ContextRequest {
                conversation_id: conversation.id.clone(),
                character_id: character.id.clone(),
                persona_id: conversation.persona_id.clone(),
                history_limit: 100,
            },
        )
        .await
        .unwrap();
    assert_eq!(ctx.history.len(), 9);
    assert_eq!(ctx.world_info.len(), 4, "캐릭터에 연결된 Eldoria 로어북");
    assert!(ctx.history.iter().all(|h| !h.content.contains("<cg>amusement")));
}

#[tokio::test]
async fn st_chat_needs_a_character() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    // 캐릭터가 없으면 화자 목록과 함께 거부
    let err = import_file(&db, dir.path(), &st_chat_sample(), None).await.err().unwrap().to_response();
    assert_eq!(err.details.unwrap()["speakers"], json!(["Seraphina"]));

    // 직접 고르면 이름이 달라도 그 캐릭터에 붙는다
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('other', 'Someone', 0, 0)")
        .execute(&db)
        .await
        .unwrap();
    let SillyTavernImport::Chat { conversation, .. } = import_file_with(
        &db,
        dir.path(),
        &st_chat_sample(),
        ImportOptions {
            name: Some("가져온 대화".into()),
            character_id: Some("other".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!((conversation.character_id.as_str(), conversation.title.as_str()), ("other", "가져온 대화"));
    let msgs = db::conversation::get_messages(&db, &conversation.id, 100, None).await.unwrap();
    assert_eq!(msgs[0].character_id.as_deref(), Some("other"));
}

// =======================================
// SillyTavern 전체 데이터 zip (5-E-20-4-1)
// =======================================

#[tokio::test]
async fn st_data_zip_imports_everything_and_links_by_file_name() {
    if !crate::test_fixtures::present() {
        return;
    }
    use std::io::Write;
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let u = src.path();
    for d in [
        "characters",
        "chats/default_Seraphina",
        "worlds",
        "OpenAI Settings",
        "TextGen Settings",
        "User Avatars",
        "groups",
    ] {
        std::fs::create_dir_all(u.join(d)).unwrap();
    }
    std::fs::copy(st_sample("character/default_Seraphina.png"), u.join("characters/default_Seraphina.png")).unwrap();
    write(
        &u.join("characters"),
        "kai.json",
        json!({ "spec": "chara_card_v2", "data": { "name": "카이", "first_mes": "안녕", "extensions": { "world": "Moon" } } })
            .to_string()
            .as_bytes(),
    );
    std::fs::copy(st_chat_sample(), u.join("chats/default_Seraphina/chat 1.jsonl")).unwrap();
    write(
        &u.join("worlds"),
        "Moon.json",
        json!({ "entries": { "0": { "key": ["달"], "content": "달이 붉다" } } }).to_string().as_bytes(),
    );
    std::fs::copy(st_sample("presets/Default.json"), u.join("OpenAI Settings/Default.json")).unwrap();
    write(&u.join("TextGen Settings"), "Sampler.json", b"{}");
    std::fs::copy(st_sample("persona/user-default.png"), u.join("User Avatars/user-default.png")).unwrap();
    write(&u.join("groups"), "g.json", b"{}");
    write(
        u,
        "settings.json",
        json!({
            "extension_settings": { "regex": [{ "scriptName": "Asterisks", "findRegex": "/\\*/g", "replaceString": "", "placement": [2] }] },
            "power_user": {
                "personas": { "user-default.png": "Min" },
                "persona_descriptions": { "user-default.png": { "description": "숲을 헤매는 여행자" } }
            }
        })
        .to_string()
        .as_bytes(),
    );

    // 폴더째 압축한 모양: backup/data/default-user/...
    let zip_path = app.path().join("st.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let mut stack = vec![u.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path.strip_prefix(u).unwrap().to_string_lossy().replace('\\', "/");
            zip.start_file(format!("backup/data/default-user/{rel}"), zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&std::fs::read(&path).unwrap()).unwrap();
        }
    }
    zip.start_file("../evil.txt", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"x").unwrap();
    zip.finish().unwrap();

    let r = data::import_data_zip(&db, app.path(), &zip_path).await.unwrap();
    assert_eq!(
        (r.characters, r.chats, r.books, r.presets, r.regex, r.personas),
        (2, 1, 1, 1, 1, 1),
        "{:?}",
        r.warnings
    );
    assert!(r.warnings.iter().any(|w| w.starts_with("TextGen Settings")), "{:?}", r.warnings);
    assert!(r.warnings.iter().any(|w| w.contains("단체 채팅")), "{:?}", r.warnings);
    assert!(!app.path().parent().unwrap().join("evil.txt").exists(), "zip 밖으로 풀지 않음");

    let chars = crate::db::conversation::get_all_characters(&db).await.unwrap();
    let kai = chars.iter().find(|c| c.name == "카이").unwrap();
    let books = crate::db::conversation::get_all_worldinfo_books(&db).await.unwrap();
    let moon = books.iter().find(|b| b.name == "Moon").unwrap();
    assert_eq!(kai.world_info_ids, vec![moon.id.clone()], "카드의 extensions.world → 로어북 연결");
    let sera = chars.iter().find(|c| c.name == "Seraphina").unwrap();
    let convs = crate::db::conversation::get_all_conversations(&db).await.unwrap();
    assert!(convs.iter().any(|c| c.character_id == sera.id), "chats/<카드 파일 이름> → 그 캐릭터");
    let personas = crate::db::conversation::get_all_personas(&db).await.unwrap();
    let min = personas.iter().find(|p| p.name == "Min").unwrap();
    assert_eq!(min.description, "숲을 헤매는 여행자");
    assert!(min.avatar.as_deref().is_some_and(|a| std::path::Path::new(a).is_file()));
}

#[test]
fn st_user_root_is_found_under_wrapping_folders() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("a/data/default-user/characters")).unwrap();
    std::fs::create_dir_all(dir.path().join("a/other")).unwrap();
    assert_eq!(data::find_user_root(dir.path()).unwrap(), dir.path().join("a/data/default-user"));
    assert!(data::find_user_root(&dir.path().join("a/other")).is_none());
}

/// 가져올 파일 2개(각 1000바이트) + 가져오지 않는 큰 파일 1개짜리 zip
fn st_zip_for_space_tests(dir: &Path) -> PathBuf {
    use std::io::Write;
    let zip_path = dir.join("st.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, len) in [("u/characters/a.png", 1000usize), ("u/chats/a/c.jsonl", 1000), ("u/extensions/big.bin", 50_000)] {
        zip.start_file(name, opt).unwrap();
        zip.write_all(&vec![7u8; len]).unwrap();
    }
    zip.finish().unwrap();
    zip_path
}

#[test]
fn st_zip_limits_allow_100gb() {
    const GB: u64 = 1024 * 1024 * 1024;
    assert_eq!(data::ZIP_LIMITS.zip_bytes, 100 * GB);
    assert_eq!(data::ZIP_LIMITS.total_bytes, 100 * GB);
    // 압축 폭탄 방어는 그대로
    assert_eq!(data::ZIP_LIMITS.file_bytes, 50 * 1024 * 1024);
    assert_eq!(data::ZIP_LIMITS.ratio, 200);
}

#[test]
fn st_free_space_check_counts_temp_and_final_copy() {
    let planned = 10 * 1024 * 1024 * 1024u64;
    let need = data::required_space(planned);
    assert!(need > planned * 2, "임시 한 벌 + 앱 폴더 한 벌 + 여유분");
    assert!(data::check_free_space(planned, need).is_ok());
    let err = data::check_free_space(planned, need - 1).unwrap_err().to_string();
    assert!(err.contains("디스크 공간이 모자랍니다"), "{err}");
    assert!(data::check_free_space(u64::MAX, u64::MAX - 1).is_err(), "아주 큰 값도 넘침(panic) 없이 계산");
}

#[test]
fn st_zip_stops_before_extracting_when_disk_is_short() {
    let dir = tempfile::tempdir().unwrap();
    let zip_path = st_zip_for_space_tests(dir.path());
    let out = dir.path().join("out");
    // 가져올 파일만(2000바이트) 셈한다 — 가져오지 않는 50KB는 계산에 넣지 않음
    let need = data::required_space(2000);
    let seen = std::sync::Mutex::new(None);
    let short = |p: &Path| {
        *seen.lock().unwrap() = Some(p.to_path_buf());
        Ok(need - 1)
    };
    let err = data::extract_zip_checked(&zip_path, &out, data::ZIP_LIMITS, &|_| {}, &short).unwrap_err();
    assert!(err.to_string().contains("디스크 공간이 모자랍니다"), "{err}");
    assert!(!out.exists(), "공간이 모자라면 아무것도 풀지 않는다");
    assert_eq!(
        seen.lock().unwrap().as_deref(),
        Some(dir.path()),
        "아직 없는 out 대신 있는 상위 폴더에서 공간을 잰다"
    );

    let enough = |_: &Path| Ok(need);
    data::extract_zip_checked(&zip_path, &out, data::ZIP_LIMITS, &|_| {}, &enough).unwrap();
    assert!(out.join("u/characters/a.png").is_file());
    assert!(!out.join("u/extensions/big.bin").exists());

    // 공간을 못 읽는 파일 시스템이면 막지 않는다
    let unknown = |_: &Path| Err(std::io::Error::other("unsupported"));
    data::extract_zip_checked(&zip_path, &dir.path().join("o2"), data::ZIP_LIMITS, &|_| {}, &unknown).unwrap();
}

#[test]
fn st_zip_rejects_oversized_total_before_extracting() {
    let dir = tempfile::tempdir().unwrap();
    let zip_path = st_zip_for_space_tests(dir.path());
    let out = dir.path().join("out");
    let limits = data::ZipLimits {
        total_bytes: 1500,
        ..data::ZIP_LIMITS
    };
    let err = data::extract_zip(&zip_path, &out, limits).unwrap_err();
    assert!(err.to_string().contains("가져올 파일만 풀어도"), "{err}");
    assert!(!out.exists(), "합계가 넘으면 반쯤 풀다 멈추지 않고 처음부터 거절");
}

#[test]
fn st_zip_unpacks_only_what_it_imports_and_skips_oversized() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let zip_path = dir.path().join("st.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let opt = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        ("u/characters/a.png", vec![1u8; 10]),
        ("u/characters/a/joy.png", vec![1; 10]),
        ("u/characters/a/v2/sad.png", vec![1; 10]),
        ("u/chats/a/c.jsonl", vec![1; 10]),
        ("u/backgrounds/bg.png", vec![1; 10]),
        ("u/QuickReplies/qr.json", b"{}".to_vec()),
        ("u/extensions/ext/index.js", vec![1; 10]),
        ("u/settings.json", b"{}".to_vec()),
        ("u/worlds/big.json", vec![b' '; 5000]),
    ] {
        zip.start_file(name, opt).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
    let out = dir.path().join("out");
    let limits = data::ZipLimits {
        file_bytes: 1000,
        ..data::ZIP_LIMITS
    };
    let skipped = data::extract_zip(&zip_path, &out, limits).unwrap();
    assert!(out.join("u/characters/a.png").is_file());
    assert!(out.join("u/characters/a/joy.png").is_file(), "캐릭터 에셋 이미지는 푼다");
    assert!(out.join("u/characters/a/v2/sad.png").is_file(), "하위 버전 폴더 에셋도 푼다");
    assert!(out.join("u/chats/a/c.jsonl").is_file());
    assert!(out.join("u/backgrounds/bg.png").is_file(), "배경 이미지는 푼다");
    assert!(out.join("u/QuickReplies/qr.json").is_file(), "빠른 답장은 푼다");
    assert!(out.join("u/settings.json").is_file());
    assert!(!out.join("u/extensions").exists(), "확장 프로그램은 풀지 않음");
    assert!(!out.join("u/worlds/big.json").exists());
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].starts_with("u/worlds/big.json"));

    let too_big = data::ZipLimits {
        zip_bytes: 10,
        ..data::ZIP_LIMITS
    };
    assert!(data::extract_zip(&zip_path, &dir.path().join("o2"), too_big).is_err());
}

// =======================================
// 샌드캐슬 → SillyTavern 폴더 모양 zip (5-E-20-4-2)
// =======================================

#[tokio::test]
async fn st_data_export_round_trips_through_our_own_import() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let (sera, _) = import_seraphina(&db, dir.path()).await;
    let opts = ImportOptions {
        character_id: Some(sera.id.clone()),
        ..Default::default()
    };
    import_file_with(&db, dir.path(), &st_chat_sample(), opts).await.unwrap();
    let regex = write(
        dir.path(),
        "r.json",
        json!([{ "scriptName": "Asterisks", "findRegex": "/\\*/g", "replaceString": "", "placement": [2], "markdownOnly": true }])
            .to_string()
            .as_bytes(),
    );
    import_file(&db, dir.path(), &regex, None).await.unwrap();
    let before_personas = crate::db::conversation::get_all_personas(&db).await.unwrap().len();

    let zip_path = dir.path().join("out.zip");
    let r = data_export::export_data_zip(&db, dir.path(), &zip_path).await.unwrap();
    assert_eq!((r.characters, r.chats, r.books, r.regex), (1, 1, 1, 1), "{:?}", r.warnings);
    assert_eq!(r.personas, before_personas);

    // zip 안 모양
    let mut z = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_string()).collect();
    assert!(names.contains(&"default-user/characters/Seraphina.png".to_string()), "{names:?}");
    assert!(
        names.iter().any(|n| n.starts_with("default-user/chats/Seraphina/") && n.ends_with(".jsonl")),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.ends_with("settings.json")), "SillyTavern 설정은 만들지 않음");
    let mut rx = String::new();
    std::io::Read::read_to_string(&mut z.by_name("default-user/regex/sandcastle-regex.json").unwrap(), &mut rx).unwrap();
    let rx: serde_json::Value = serde_json::from_str(&rx).unwrap();
    assert_eq!(rx[0]["scriptName"], "Asterisks");
    assert_eq!(rx[0]["placement"], json!([2]));
    assert_eq!(rx[0]["markdownOnly"], true);

    // 우리 가져오기로 되읽기: 카드·채팅이 다시 이어진다
    let db2 = pool().await;
    let app2 = tempfile::tempdir().unwrap();
    let back = data::import_data_zip(&db2, app2.path(), &zip_path).await.unwrap();
    assert_eq!((back.characters, back.chats, back.books), (1, 1, 1), "{:?}", back.warnings);
    let c2 = crate::db::conversation::get_all_characters(&db2).await.unwrap();
    let convs = crate::db::conversation::get_all_conversations(&db2).await.unwrap();
    assert!(convs.iter().any(|v| v.character_id == c2[0].id), "chats/<카드 파일 이름> → 그 캐릭터");
}

/// 샘플 채팅으로 분기 파일 만들기: 헤더에 main_chat, 앞 메시지 n개는 같고 마지막 하나만 다름
fn branch_of_sample(parent: &str, n: usize) -> Vec<u8> {
    let text = std::fs::read_to_string(st_chat_sample()).unwrap();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let mut header: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    header["chat_metadata"]["main_chat"] = json!(parent);
    let msgs: Vec<serde_json::Value> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
    let mut out = vec![header.to_string()];
    out.extend(msgs.iter().take(n).map(|m| m.to_string()));
    let mut other = msgs[n].clone();
    other["mes"] = json!("분기에서 다르게 한 말");
    out.push(other.to_string());
    out.join("\n").into_bytes()
}

#[tokio::test]
async fn st_data_links_branches_and_keeps_chats_without_a_card() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let u = src.path();
    for d in ["characters", "chats/default_Seraphina", "chats/Ghost"] {
        std::fs::create_dir_all(u.join(d)).unwrap();
    }
    std::fs::copy(st_sample("character/default_Seraphina.png"), u.join("characters/default_Seraphina.png")).unwrap();
    std::fs::copy(st_chat_sample(), u.join("chats/default_Seraphina/main.jsonl")).unwrap();
    write(&u.join("chats/default_Seraphina"), "Branch #2.jsonl", &branch_of_sample("main", 2));
    write(&u.join("chats/default_Seraphina"), "Branch #9.jsonl", &branch_of_sample("없는 채팅", 2));

    let r = data::import_data_dir(&db, app.path(), u).await.unwrap();
    assert_eq!(r.chats, 3, "{:?}", r.warnings);
    assert!(r.warnings.iter().any(|w| w.contains("없는 채팅")), "{:?}", r.warnings);
    let convs = crate::db::conversation::get_all_conversations(&db).await.unwrap();
    let main = convs.iter().find(|c| c.title == "main").unwrap();
    let branch = convs.iter().find(|c| c.title == "Branch #2").unwrap();
    let b = &branch.meta.as_ref().unwrap()["branch"];
    assert_eq!(b["parentId"], json!(main.id));
    let parent_msgs = crate::db::conversation::get_messages(&db, &main.id, 100, None).await.unwrap();
    assert_eq!(b["messageId"], json!(parent_msgs[1].id), "같은 메시지 두 개 뒤에서 갈라짐");
    assert!(convs
        .iter()
        .find(|c| c.title == "Branch #9")
        .unwrap()
        .meta
        .as_ref()
        .unwrap()
        .get("branch")
        .is_none());

    // 카드 없는 채팅 → 이름만 있는 캐릭터를 만들어 붙임 (다른 DB: 이름으로 찾을 캐릭터가 없게)
    let db2 = pool().await;
    let src2 = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(src2.path().join("chats/Ghost")).unwrap();
    std::fs::copy(st_chat_sample(), src2.path().join("chats/Ghost/old.jsonl")).unwrap();
    let r2 = data::import_data_dir(&db2, app.path(), src2.path()).await.unwrap();
    assert_eq!((r2.characters, r2.chats), (1, 1), "{:?}", r2.warnings);
    let made = crate::db::conversation::get_all_characters(&db2).await.unwrap();
    assert_eq!(made.len(), 1);
    assert!(r2.warnings.iter().any(|w| w.contains("이름만 있는 캐릭터")), "{:?}", r2.warnings);
}

#[tokio::test]
async fn exported_card_carries_its_character_regex() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let card = write(
        dir.path(),
        "c.json",
        json!({ "spec": "chara_card_v2", "data": { "name": "카이", "first_mes": "안녕", "extensions": {
            "regex_scripts": [{ "scriptName": "숨김", "findRegex": "/<x>/g", "replaceString": "", "placement": [2], "promptOnly": true }]
        } } })
        .to_string()
        .as_bytes(),
    );
    let SillyTavernImport::Character { character, regex_count, .. } = import_file(&db, dir.path(), &card, None).await.unwrap() else {
        panic!("캐릭터여야 함")
    };
    assert_eq!(regex_count, 1);
    let bytes = crate::service::data::card::card_bytes(&db, &character.id, "json").await.unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let rx = &v["data"]["extensions"]["regex_scripts"];
    assert_eq!(rx[0]["scriptName"], "숨김");
    assert_eq!(rx[0]["promptOnly"], true);
    assert_eq!(rx[0]["placement"], json!([2]));
}

// =======================================
// 프리셋 → SillyTavern (5-E-20-4-3)
// =======================================

#[tokio::test]
async fn st_preset_round_trips_blocks_settings_and_regex() {
    if !crate::test_fixtures::present() {
        return;
    }
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();
    let mut original: serde_json::Value = serde_json::from_slice(&std::fs::read(st_sample("presets/Default.json")).unwrap()).unwrap();
    original["extensions"]["regex_scripts"] = json!([{ "scriptName": "프리셋 정규식", "findRegex": "/a/g", "replaceString": "b", "placement": [1] }]);
    let path = write(dir.path(), "Default.json", original.to_string().as_bytes());
    let SillyTavernImport::Preset { preset_id, .. } = import_file(&db, dir.path(), &path, None).await.unwrap() else {
        panic!("프리셋이어야 함")
    };
    let before = crate::db::ai_service::get_prompt_blocks_by_preset(&db, &preset_id).await.unwrap();

    let (name, st) = preset::preset_st_json(&db, &preset_id).await.unwrap();
    assert_eq!(name, "Default");
    assert_eq!(st["prompt_order"][0]["character_id"], 100001);
    assert_eq!(st["extensions"]["regex_scripts"][0]["scriptName"], "프리셋 정규식");
    assert_eq!(st["temperature"], original["temperature"]);
    assert_eq!(st["openai_max_tokens"], original["openai_max_tokens"]);
    let history = st["prompts"].as_array().unwrap().iter().find(|p| p["identifier"] == "chatHistory").unwrap();
    assert_eq!(history["marker"], true);
    assert!(history.get("content").is_none(), "자리 표시 블록은 내용 없음");

    // 내보낸 것을 다시 가져오면 같은 블록 (식별자·켜짐·역할·내용·위치·깊이, 순서)
    let again = write(dir.path(), "again.json", st.to_string().as_bytes());
    let SillyTavernImport::Preset {
        preset_id: id2, regex_count, ..
    } = import_file(&db, dir.path(), &again, None).await.unwrap()
    else {
        panic!("프리셋이어야 함")
    };
    assert_eq!(regex_count, 1);
    let after = crate::db::ai_service::get_prompt_blocks_by_preset(&db, &id2).await.unwrap();
    let key = |b: &crate::models::ai_service::PromptBlocks| (b.identifier.clone(), b.enabled, b.role.clone(), b.content.clone(), b.position.clone(), b.depth);
    assert_eq!(after.iter().map(key).collect::<Vec<_>>(), before.iter().map(key).collect::<Vec<_>>());
}

#[test]
fn native_preset_becomes_an_st_preset() {
    use crate::models::ai_service::{PromptBlocks, PromptPresets};
    let preset = PromptPresets {
        id: "p".into(),
        name: "내 프리셋".into(),
        description: None,
        preset_type: "chat_completion".into(),
        source_format: "native".into(),
        config_json: json!({}),
        settings_json: Some(json!({ "temperature": 0.7, "max_tokens": 900 })),
        compatibility_json: None,
        created_at: 0,
        updated_at: 0,
    };
    let block = |id: &str, ident: &str, content: &str, order: i64, position: &str, depth: i64| PromptBlocks {
        id: id.into(),
        preset_id: "p".into(),
        name: ident.into(),
        identifier: ident.into(),
        block_type: "text".into(),
        role: "system".into(),
        content: content.into(),
        enabled: true,
        position: position.into(),
        depth,
        sort_order: order,
        triggers_json: json!([]),
        extra_json: None,
        created_at: 0,
        updated_at: 0,
    };
    let blocks = vec![
        block("2", "chat_history", "", 2, "relative", 0),
        block("1", "main", "너는 이야기꾼이다", 1, "relative", 0),
        block("3", "note", "짧게", 3, "in_chat", 2),
    ];
    let st = preset::preset_to_st(&preset, &blocks, &[]);
    let ids: Vec<&str> = st["prompt_order"][0]["order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["identifier"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["main", "chatHistory", "note"], "순서대로, 자리 표시는 ST 이름으로");
    let note = &st["prompts"][2];
    assert_eq!((note["injection_position"].clone(), note["injection_depth"].clone()), (json!(1), json!(2)));
    assert_eq!(st["prompts"][0]["system_prompt"], true);
    assert_eq!(st["openai_max_tokens"], 900);
    assert!(st["extensions"].get("regex_scripts").is_none());
}

#[tokio::test]
async fn st_data_does_not_duplicate_worldinfo_when_card_has_both_character_book_and_linked_world() {
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let u = src.path();
    std::fs::create_dir_all(u.join("characters")).unwrap();
    std::fs::create_dir_all(u.join("worlds")).unwrap();

    // SillyTavern에서 카드를 임포트하면 character_book을 worlds/<world>.json으로 꺼내 두고
    // 카드에는 character_book과 extensions.world가 둘 다 남아 있다.
    write(
        &u.join("worlds"),
        "Eldoria.json",
        json!({ "entries": { "0": { "key": ["forest"], "content": "Updated world entry" } } })
            .to_string()
            .as_bytes(),
    );
    write(
        &u.join("characters"),
        "aria.json",
        json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Aria",
                "first_mes": "Hello",
                "character_book": {
                    "name": "Eldoria",
                    "entries": [{ "keys": ["forest"], "content": "Old embedded entry", "enabled": true }]
                },
                "extensions": { "world": "Eldoria" }
            }
        })
        .to_string()
        .as_bytes(),
    );
    // worlds에 파일이 없는 경우에는 카드 안의 character_book을 그대로 가져와야 한다.
    write(
        &u.join("characters"),
        "solo.json",
        json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Solo",
                "first_mes": "Hi",
                "character_book": {
                    "name": "Solo Lore",
                    "entries": [{ "keys": ["star"], "content": "Star lore", "enabled": true }]
                },
                "extensions": { "world": "MissingWorld" }
            }
        })
        .to_string()
        .as_bytes(),
    );

    let r = data::import_data_dir(&db, app.path(), u).await.unwrap();
    assert_eq!((r.characters, r.books), (2, 1), "{:?}", r.warnings);

    let books = crate::db::conversation::get_all_worldinfo_books(&db).await.unwrap();
    assert_eq!(
        books.len(),
        2,
        "Eldoria(worlds) + Solo Lore(embedded)만 있어야 함: {:?}",
        books.iter().map(|b| &b.name).collect::<Vec<_>>()
    );

    let chars = crate::db::conversation::get_all_characters(&db).await.unwrap();
    let aria = chars.iter().find(|c| c.name == "Aria").unwrap();
    assert_eq!(aria.world_info_ids.len(), 1, "월드인포가 중복 연결되지 않아야 함");
    let aria_entries = crate::db::conversation::get_all_worldinfo_entries(&db, &aria.world_info_ids[0]).await.unwrap();
    assert_eq!(aria_entries.len(), 1);
    assert_eq!(aria_entries[0].content, "Updated world entry", "worlds 폴더의 최신 월드인포가 연결되어야 함");

    let solo = chars.iter().find(|c| c.name == "Solo").unwrap();
    assert_eq!(solo.world_info_ids.len(), 1, "worlds에 없으면 character_book으로 대체");
    let solo_entries = crate::db::conversation::get_all_worldinfo_entries(&db, &solo.world_info_ids[0]).await.unwrap();
    assert_eq!(solo_entries[0].content, "Star lore");
}

#[tokio::test]
async fn st_data_export_and_import_emit_progress_up_to_total() {
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let u = src.path();
    std::fs::create_dir_all(u.join("characters")).unwrap();
    std::fs::create_dir_all(u.join("worlds")).unwrap();

    write(
        &u.join("worlds"),
        "LoreA.json",
        json!({ "entries": { "0": { "key": ["hero"], "content": "Hero lore" } } })
            .to_string()
            .as_bytes(),
    );
    write(
        &u.join("characters"),
        "hero.json",
        json!({ "spec": "chara_card_v2", "data": { "name": "Hero", "first_mes": "Greetings" } })
            .to_string()
            .as_bytes(),
    );

    let import_events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let import_sink = import_events.clone();
    let imported = data::import_data_dir_with_progress(&db, app.path(), u, &move |p| {
        import_sink.lock().unwrap().push(p);
    })
    .await
    .unwrap();
    assert_eq!((imported.characters, imported.books), (1, 1));
    {
        let evs = import_events.lock().unwrap();
        assert!(evs.iter().any(|p| p.kind == "import" && p.phase == "books"));
        assert!(evs.iter().any(|p| p.kind == "import" && p.phase == "characters"));
        let last = evs.last().expect("가져오기 진행률 이벤트가 있어야 함");
        assert_eq!(last.current, Some(2));
        assert_eq!(last.total, Some(2));
    }

    let zip_path = app.path().join("exported-st.zip");
    let export_events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let export_sink = export_events.clone();
    let exported = data_export::export_data_zip_with_progress(&db, app.path(), &[], &zip_path, &move |p| {
        export_sink.lock().unwrap().push(p);
    })
    .await
    .unwrap();
    assert!(exported.characters >= 1 && exported.books >= 1);
    {
        let evs = export_events.lock().unwrap();
        assert!(evs.iter().any(|p| p.kind == "export" && p.phase == "characters"));
        assert!(evs.iter().any(|p| p.kind == "export" && p.phase == "finishing"));
        let last = evs.last().expect("내보내기 진행률 이벤트가 있어야 함");
        assert!(last.total.unwrap_or(0) > 0);
        assert_eq!(last.current, last.total);
    }

    let db2 = pool().await;
    let zip_import_events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let zip_sink = zip_import_events.clone();
    let reimported = data::import_data_zip_with_progress(
        &db2,
        app.path(),
        &zip_path,
        std::sync::Arc::new(move |p| {
            zip_sink.lock().unwrap().push(p);
        }),
    )
    .await
    .unwrap();
    assert!(reimported.characters >= 1 && reimported.books >= 1);
    {
        let evs = zip_import_events.lock().unwrap();
        assert!(evs.iter().any(|p| p.phase == "extracting" && p.current == p.total && p.total.unwrap_or(0) > 0));
    }
}

#[tokio::test]
async fn st_data_round_trips_persona_alias_connections_assets_backgrounds_quick_replies_and_fav() {
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let u = src.path();
    for d in ["worlds", "characters/Aria/v2", "chats/Aria", "User Avatars", "backgrounds", "QuickReplies"] {
        std::fs::create_dir_all(u.join(d)).unwrap();
    }

    let mut png_bytes = vec![];
    image::RgbImage::from_pixel(4, 4, image::Rgb([12, 34, 56]))
        .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();

    write(
        &u.join("worlds"),
        "Academy.json",
        json!({ "entries": { "0": { "key": ["halo"], "content": "Neutral zone academy" } } })
            .to_string()
            .as_bytes(),
    );
    write(
        &u.join("characters"),
        "Aria.json",
        json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Aria",
                "first_mes": "Welcome.",
                "fav": true,
                "extensions": { "world": "Academy" }
            }
        })
        .to_string()
        .as_bytes(),
    );
    write(&u.join("characters/Aria"), "smile.png", &png_bytes);
    write(&u.join("characters/Aria/v2"), "happy.png", &png_bytes);
    let chat_jsonl = format!(
        "{}\n{}\n",
        json!({ "user_name": "Po", "character_name": "Aria", "chat_metadata": {} }),
        json!({ "name": "Aria", "is_user": false, "is_system": false, "send_date": "2026-03-18T12:00:00Z", "mes": "Hello Po!" }),
    );
    write(&u.join("chats/Aria"), "episode1.jsonl", chat_jsonl.as_bytes());
    write(&u.join("User Avatars"), "po.png", &png_bytes);
    write(&u.join("backgrounds"), "night.png", &png_bytes);
    write(
        &u.join("QuickReplies"),
        "Actions.json",
        json!({
            "version": 2,
            "name": "Actions",
            "disableSend": true,
            "qrList": [{ "label": "Nod", "message": "*nods*", "isHidden": false }]
        })
        .to_string()
        .as_bytes(),
    );
    write(
        u,
        "settings.json",
        json!({
            "power_user": {
                "default_persona": "po.png",
                "personas": { "po.png": "Po" },
                "persona_descriptions": {
                    "po.png": {
                        "description": "Fallen angel",
                        "title": "천지청:시민상담부",
                        "lorebook": "Academy",
                        "connections": [
                            { "type": "character", "id": "Aria.png" },
                            { "type": "chat", "id": "episode1" }
                        ]
                    }
                }
            }
        })
        .to_string()
        .as_bytes(),
    );

    let r = data::import_data_dir(&db, app.path(), u).await.unwrap();
    assert_eq!(
        (r.characters, r.character_images, r.chats, r.books, r.personas, r.backgrounds, r.quick_replies),
        (1, 2, 1, 1, 1, 1, 1),
        "{:?}",
        r.warnings
    );
    assert_eq!(r.imported_backgrounds.len(), 1);
    assert!(std::path::Path::new(&r.imported_backgrounds[0]).is_file());

    let chars = crate::db::conversation::get_all_characters(&db).await.unwrap();
    let aria = chars.iter().find(|c| c.name == "Aria").unwrap();
    let personas = crate::db::conversation::get_all_personas(&db).await.unwrap();
    let po = personas.iter().find(|p| p.name == "Po").unwrap();
    let books = crate::db::conversation::get_all_worldinfo_books(&db).await.unwrap();
    let academy = books.iter().find(|b| b.name == "Academy").unwrap();
    let convs = crate::db::conversation::get_all_conversations(&db).await.unwrap();
    let ep1 = convs.iter().find(|c| c.title == "episode1").unwrap();
    let imgs = crate::db::character_image::get_character_images(&db, &aria.id, false).await.unwrap();
    let qrs = crate::db::quick_reply::get_all_quick_reply_sets(&db).await.unwrap();

    assert!(aria.favorite, "카드 fav → favorite");
    assert_eq!(
        aria.default_persona_id.as_deref(),
        Some(po.id.as_str()),
        "character connection → default_persona_id"
    );
    assert_eq!(ep1.persona_id, po.id, "chat connection → conversation.persona_id");
    assert_eq!(po.alias.as_deref(), Some("천지청:시민상담부"), "ST title → SC alias");
    assert_eq!(po.world_info_ids, vec![academy.id.clone()], "ST lorebook → persona.world_info_ids");
    assert!(po.is_system_default, "ST default_persona → is_system_default");
    assert!(imgs.iter().any(|i| i.key == "smile" && i.folder.is_empty()));
    assert!(imgs.iter().any(|i| i.key == "happy" && i.folder == "v2"));
    assert_eq!(qrs.len(), 1);
    assert_eq!(qrs[0].name, "Actions");
    assert!(!qrs[0].auto_send);

    // 내보내기 → 다시 가져오기로 왕복 검증
    let zip_path = app.path().join("roundtrip-st.zip");
    let exported = data_export::export_data_zip_with_progress(&db, app.path(), &r.imported_backgrounds, &zip_path, &|_| {})
        .await
        .unwrap();
    assert_eq!(
        (
            exported.characters,
            exported.character_images,
            exported.chats,
            exported.books,
            exported.backgrounds,
            exported.quick_replies,
        ),
        (1, 2, 1, 1, 1, 1),
        "{:?}",
        exported.warnings
    );

    let mut z = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let mut pjson = String::new();
    std::io::Read::read_to_string(&mut z.by_name("default-user/personas.json").unwrap(), &mut pjson).unwrap();
    let pval: serde_json::Value = serde_json::from_str(&pjson).unwrap();
    assert_eq!(pval["default_persona"], "Po.png");
    assert_eq!(pval["persona_descriptions"]["Po.png"]["title"], "천지청:시민상담부");
    assert_eq!(pval["persona_descriptions"]["Po.png"]["lorebook"], "Academy");
    let conns = pval["persona_descriptions"]["Po.png"]["connections"].as_array().unwrap();
    assert!(conns.iter().any(|c| c["type"] == "character" && c["id"] == "Aria.png"));
    assert!(conns.iter().any(|c| c["type"] == "chat" && c["id"] == "episode1"));

    let db2 = pool().await;
    let app2 = tempfile::tempdir().unwrap();
    let back = data::import_data_zip(&db2, app2.path(), &zip_path).await.unwrap();
    assert_eq!(
        (
            back.characters,
            back.character_images,
            back.chats,
            back.books,
            back.backgrounds,
            back.quick_replies
        ),
        (1, 2, 1, 1, 1, 1),
        "{:?}",
        back.warnings
    );
    let chars2 = crate::db::conversation::get_all_characters(&db2).await.unwrap();
    let aria2 = chars2.iter().find(|c| c.name == "Aria").unwrap();
    let personas2 = crate::db::conversation::get_all_personas(&db2).await.unwrap();
    let po2 = personas2.iter().find(|p| p.name == "Po").unwrap();
    let convs2 = crate::db::conversation::get_all_conversations(&db2).await.unwrap();
    let ep1_2 = convs2.iter().find(|c| c.title == "episode1").unwrap();
    let imgs2 = crate::db::character_image::get_character_images(&db2, &aria2.id, false).await.unwrap();
    assert!(aria2.favorite);
    assert_eq!(aria2.default_persona_id.as_deref(), Some(po2.id.as_str()));
    assert_eq!(ep1_2.persona_id, po2.id);
    assert_eq!(po2.alias.as_deref(), Some("천지청:시민상담부"));
    assert!(po2.is_system_default);
    assert_eq!(po2.world_info_ids.len(), 1);
    assert!(imgs2.iter().any(|i| i.key == "smile" && i.folder.is_empty()));
    assert!(imgs2.iter().any(|i| i.key == "happy" && i.folder == "v2"));
}

#[tokio::test]
async fn quick_replies_roundtrip_across_global_preset_character_scopes() {
    let db = pool().await;
    let src = tempfile::tempdir().unwrap();
    let app = tempfile::tempdir().unwrap();
    let u = src.path();
    for d in ["characters", "OpenAI Settings", "QuickReplies"] {
        std::fs::create_dir_all(u.join(d)).unwrap();
    }

    let card = json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": { "name": "Aria", "description": "Knight", "first_mes": "Hello." }
    });
    let card_png = card::tests::png_with_text("chara", &BASE64_STANDARD.encode(card.to_string()));
    std::fs::write(u.join("characters/Aria.png"), card_png).unwrap();

    let preset_json = json!({
        "prompts": [{ "identifier": "main", "name": "Main", "role": "system", "content": "System" }],
        "prompt_order": [{ "character_id": 100001, "order": [{ "identifier": "main", "enabled": true }] }],
        "extensions": {
            "SPreset": {
                "QuickReplyBinding": { "setList": [{ "set": "PresetQR", "isVisible": true }] }
            }
        }
    });
    std::fs::write(u.join("OpenAI Settings/RP.json"), preset_json.to_string()).unwrap();

    for (name, label_txt, msg_txt) in [
        ("GlobalQR", "공통", "/echo global"),
        ("PresetQR", "프리셋용", "/echo preset"),
        ("CharQR", "아리아용", "/echo aria"),
    ] {
        std::fs::write(
            u.join(format!("QuickReplies/{name}.json")),
            json!({
                "version": 2,
                "name": name,
                "disableSend": false,
                "qrList": [{ "label": label_txt, "message": msg_txt, "isHidden": false }]
            })
            .to_string(),
        )
        .unwrap();
    }

    std::fs::write(
        u.join("settings.json"),
        json!({
            "extension_settings": {
                "quickReplyV2": {
                    "config": { "setList": [{ "set": "GlobalQR", "isVisible": true }] },
                    "charConfig": {
                        "Aria.png": { "setList": [{ "set": "CharQR", "isVisible": true }] }
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    let r = data::import_data_dir(&db, app.path(), u).await.unwrap();
    assert_eq!((r.characters, r.presets, r.quick_replies), (1, 1, 3), "{:?}", r.warnings);

    let aria = crate::db::conversation::get_all_characters(&db)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Aria")
        .unwrap();
    let rp_preset = crate::db::ai_service::get_all_prompt_presets(&db)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.name == "RP")
        .unwrap();
    let qrs = crate::db::quick_reply::get_all_quick_reply_sets(&db).await.unwrap();
    assert_eq!(qrs.len(), 3);
    assert!(qrs.iter().any(|s| s.name == "GlobalQR" && s.scope == "global" && s.scope_id.is_none()));
    assert!(qrs
        .iter()
        .any(|s| s.name == "PresetQR" && s.scope == "preset" && s.scope_id.as_deref() == Some(rp_preset.id.as_str())));
    assert!(qrs
        .iter()
        .any(|s| s.name == "CharQR" && s.scope == "character" && s.scope_id.as_deref() == Some(aria.id.as_str())));

    // 단일 카드·단일 프리셋 내보내기 → 가져오기 시에도 전용 빠른 답장이 유지되는지 확인
    let card_out = app.path().join("aria-exported.png");
    crate::service::data::card::export_card(&db, &aria.id, "png", &card_out).await.unwrap();
    let (_, preset_st) = preset::preset_st_json(&db, &rp_preset.id).await.unwrap();
    let preset_out = write(app.path(), "rp-exported.json", preset_st.to_string().as_bytes());

    let db_single = pool().await;
    let app_single = tempfile::tempdir().unwrap();
    let SillyTavernImport::Character {
        character: aria_re,
        quick_reply_count: char_qr_n,
        ..
    } = import_file(&db_single, app_single.path(), &card_out, None).await.unwrap()
    else {
        panic!("캐릭터여야 함")
    };
    assert_eq!(char_qr_n, 1);
    let SillyTavernImport::Preset {
        preset_id: rp_re_id,
        quick_reply_count: preset_qr_n,
        ..
    } = import_file(&db_single, app_single.path(), &preset_out, None).await.unwrap()
    else {
        panic!("프리셋이어야 함")
    };
    assert_eq!(preset_qr_n, 1);
    let single_qrs = crate::db::quick_reply::get_all_quick_reply_sets(&db_single).await.unwrap();
    assert_eq!(single_qrs.len(), 2);
    assert!(single_qrs
        .iter()
        .any(|s| s.name == "CharQR" && s.scope == "character" && s.scope_id.as_deref() == Some(aria_re.id.as_str())));
    assert!(single_qrs
        .iter()
        .any(|s| s.name == "PresetQR" && s.scope == "preset" && s.scope_id.as_deref() == Some(rp_re_id.as_str())));

    // 전체 데이터 zip 내보내기 → 다시 가져와도 중복 없이 전역/프리셋/캐릭터 범위가 그대로 유지됨
    let zip_path = app.path().join("qr-scopes.zip");
    let exported = data_export::export_data_zip(&db, app.path(), &zip_path).await.unwrap();
    assert_eq!(exported.quick_replies, 3);

    let db2 = pool().await;
    let app2 = tempfile::tempdir().unwrap();
    let back = data::import_data_zip(&db2, app2.path(), &zip_path).await.unwrap();
    assert_eq!(back.quick_replies, 3, "{:?}", back.warnings);
    let qrs2 = crate::db::quick_reply::get_all_quick_reply_sets(&db2).await.unwrap();
    assert_eq!(qrs2.len(), 3);
    assert_eq!(qrs2.iter().filter(|s| s.scope == "global").count(), 1);
    assert_eq!(qrs2.iter().filter(|s| s.scope == "preset").count(), 1);
    assert_eq!(qrs2.iter().filter(|s| s.scope == "character").count(), 1);
}

#[tokio::test]
async fn conflict_check_and_overwrite_preserve_ids_for_character_worldinfo_preset_regex_qr_chat() {
    let db = pool().await;
    let dir = tempfile::tempdir().unwrap();

    // 1. 캐릭터 카드 덮어쓰기: ID·즐겨찾기·아바타(JSON 재가져오기 시) 유지 + 내용 갱신
    let card_v1 = json!({
        "spec": "chara_card_v2",
        "data": {
            "name": "Aria",
            "description": "Old description",
            "first_mes": "Hello v1",
            "character_book": {
                "name": "Aria Lore",
                "entries": [{ "keys": ["k1"], "content": "old entry", "enabled": true }]
            }
        }
    });
    let png_path = write(
        dir.path(),
        "aria.png",
        &card::tests::png_with_text("chara", &BASE64_STANDARD.encode(card_v1.to_string())),
    );
    let c0 = check_file_conflicts(&db, &png_path, None, None, None).await.unwrap();
    assert_eq!(c0.kind, SillyTavernKind::Character);
    assert!(c0.conflicting_names.is_empty());

    let SillyTavernImport::Character {
        character: ch1,
        world_info_book_id: book1_id,
        ..
    } = import_file(&db, dir.path(), &png_path, None).await.unwrap()
    else {
        panic!("캐릭터여야 함")
    };
    let book1_id = book1_id.unwrap();
    db::conversation::update_character_is_favorite(&db, &ch1.id, true).await.unwrap();

    let card_v2 = json!({
        "spec": "chara_card_v2",
        "data": {
            "name": "Aria",
            "description": "New description v2",
            "first_mes": "Hello v2",
            "character_book": {
                "name": "Aria Lore",
                "entries": [
                    { "keys": ["k2"], "content": "new entry 1", "enabled": true },
                    { "keys": ["k3"], "content": "new entry 2", "enabled": true }
                ]
            }
        }
    });
    let json_card_path = write(dir.path(), "aria.json", card_v2.to_string().as_bytes());
    let c1 = check_file_conflicts(&db, &json_card_path, None, None, None).await.unwrap();
    assert_eq!(c1.conflicting_names, vec!["Aria"]);

    let SillyTavernImport::Character {
        character: ch2,
        world_info_book_id: book2_id,
        ..
    } = import_file_with(
        &db,
        dir.path(),
        &json_card_path,
        ImportOptions {
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    else {
        panic!("캐릭터여야 함")
    };
    assert_eq!(ch2.id, ch1.id, "덮어쓰기 시 캐릭터 ID 유지");
    assert_eq!(ch2.description, "New description v2");
    assert!(ch2.favorite, "기존 즐겨찾기 유지");
    assert_eq!(ch2.avatar, ch1.avatar, "JSON 카드 덮어쓰기 시 기존 아바타 유지");
    assert_eq!(book2_id.as_deref(), Some(book1_id.as_str()), "연결된 같은 이름 로어북 ID 유지");
    assert_eq!(db::conversation::get_all_characters(&db).await.unwrap().len(), 1);
    assert_eq!(db::conversation::get_all_worldinfo_entries(&db, &book1_id).await.unwrap().len(), 2);

    // 2. 로어북 덮어쓰기: ID 유지 + 항목 교체
    let wi_v1 = json!({ "name": "World", "entries": { "0": { "key": ["a"], "content": "one" } } });
    let wi_v2 = json!({
        "name": "World",
        "entries": {
            "0": { "key": ["b"], "content": "two" },
            "1": { "key": ["c"], "content": "three" }
        }
    });
    let wi1_path = write(dir.path(), "world.json", wi_v1.to_string().as_bytes());
    let wi2_path = write(dir.path(), "world2.json", wi_v2.to_string().as_bytes());
    let SillyTavernImport::WorldInfo { book: b1, .. } = import_file(&db, dir.path(), &wi1_path, None).await.unwrap() else {
        panic!("로어북이어야 함")
    };
    let wc = check_file_conflicts(&db, &wi2_path, None, None, None).await.unwrap();
    assert_eq!(wc.kind, SillyTavernKind::WorldInfo);
    assert_eq!(wc.conflicting_names, vec!["World"]);

    let SillyTavernImport::WorldInfo { book: b2, entry_count, .. } = import_file_with(
        &db,
        dir.path(),
        &wi2_path,
        ImportOptions {
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap() else {
        panic!("로어북이어야 함")
    };
    assert_eq!(b2.id, b1.id, "로어북 ID 유지");
    assert_eq!(entry_count, 2);
    assert_eq!(db::conversation::get_all_worldinfo_entries(&db, &b1.id).await.unwrap().len(), 2);

    // 3. 프리셋 덮어쓰기: ID 유지 + 블록 교체
    let preset_v1 = json!({
        "prompts": [{ "identifier": "main", "name": "Main", "role": "system", "content": "v1" }],
        "prompt_order": [{ "character_id": 100001, "order": [{ "identifier": "main", "enabled": true }] }]
    });
    let preset_v2 = json!({
        "prompts": [
            { "identifier": "main", "name": "Main", "role": "system", "content": "v2" },
            { "identifier": "extra", "name": "Extra", "role": "system", "content": "extra" }
        ],
        "prompt_order": [{
            "character_id": 100001,
            "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "extra", "enabled": true }
            ]
        }]
    });
    let p_path = write(dir.path(), "MyPreset.json", preset_v1.to_string().as_bytes());
    let SillyTavernImport::Preset { preset_id: pid1, .. } = import_file(&db, dir.path(), &p_path, None).await.unwrap() else {
        panic!("프리셋이어야 함")
    };
    write(dir.path(), "MyPreset.json", preset_v2.to_string().as_bytes());
    let pc = check_file_conflicts(&db, &p_path, None, None, None).await.unwrap();
    assert_eq!(pc.kind, SillyTavernKind::Preset);
    assert_eq!(pc.conflicting_names, vec!["MyPreset"]);

    let SillyTavernImport::Preset {
        preset_id: pid2, block_count, ..
    } = import_file_with(
        &db,
        dir.path(),
        &p_path,
        ImportOptions {
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    else {
        panic!("프리셋이어야 함")
    };
    assert_eq!(pid2, pid1, "프리셋 ID 유지");
    assert_eq!(block_count, 2);
    let blocks = db::ai_service::get_prompt_blocks_by_preset(&db, &pid1).await.unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].content, "v2");

    // 4. 정규식 덮어쓰기: 같은 이름 스크립트 ID 유지 + 교체
    let rx_v1 = json!({ "scriptName": "Clean", "findRegex": "/foo/g", "replaceString": "bar", "placement": [2] });
    let rx_v2 = json!({ "scriptName": "Clean", "findRegex": "/foo/g", "replaceString": "baz", "placement": [2] });
    let rx_path = write(dir.path(), "clean.json", rx_v1.to_string().as_bytes());
    let SillyTavernImport::Regex { scripts: r1, .. } = import_file(&db, dir.path(), &rx_path, None).await.unwrap() else {
        panic!("정규식이어야 함")
    };
    write(dir.path(), "clean.json", rx_v2.to_string().as_bytes());
    let rc = check_file_conflicts(&db, &rx_path, None, None, None).await.unwrap();
    assert_eq!(rc.conflicting_names, vec!["Clean"]);
    let SillyTavernImport::Regex { scripts: r2, .. } = import_file_with(
        &db,
        dir.path(),
        &rx_path,
        ImportOptions {
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap() else {
        panic!("정규식이어야 함")
    };
    assert_eq!(r2[0].id, r1[0].id);
    assert_eq!(r2[0].replace_string, "baz");

    // 5. 빠른 답장 덮어쓰기
    let qr_v1 = json!({ "name": "Actions", "qrList": [{ "label": "Hi", "message": "hello" }] });
    let qr_v2 = json!({ "name": "Actions", "qrList": [{ "label": "Bye", "message": "goodbye" }] });
    let qr_path = write(dir.path(), "actions.json", qr_v1.to_string().as_bytes());
    let SillyTavernImport::QuickReply { sets: q1, .. } = import_file(&db, dir.path(), &qr_path, None).await.unwrap() else {
        panic!("빠른 답장이어야 함")
    };
    write(dir.path(), "actions.json", qr_v2.to_string().as_bytes());
    let qc = check_file_conflicts(&db, &qr_path, None, None, None).await.unwrap();
    assert_eq!(qc.conflicting_names, vec!["Actions"]);
    let SillyTavernImport::QuickReply { sets: q2, .. } = import_file_with(
        &db,
        dir.path(),
        &qr_path,
        ImportOptions {
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap() else {
        panic!("빠른 답장이어야 함")
    };
    assert_eq!(q2[0].id, q1[0].id);
    assert_eq!(q2[0].items[0].label, "Bye");

    // 6. 채팅(.jsonl) 덮어쓰기: 같은 캐릭터의 같은 제목 대화 ID 유지 + 메시지 교체
    let chat_v1 = format!(
        "{}\n{}\n",
        json!({ "user_name": "You", "character_name": "Aria" }),
        json!({ "name": "Aria", "is_user": false, "mes": "first" }),
    );
    let chat_v2 = format!(
        "{}\n{}\n{}\n",
        json!({ "user_name": "You", "character_name": "Aria" }),
        json!({ "name": "Aria", "is_user": false, "mes": "updated 1" }),
        json!({ "name": "You", "is_user": true, "mes": "updated 2" }),
    );
    let chat_path = write(dir.path(), "log1.jsonl", chat_v1.as_bytes());
    let SillyTavernImport::Chat { conversation: conv1, .. } = import_file_with(
        &db,
        dir.path(),
        &chat_path,
        ImportOptions {
            character_id: Some(ch1.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap() else {
        panic!("채팅이어야 함")
    };
    write(dir.path(), "log1.jsonl", chat_v2.as_bytes());
    let cc = check_file_conflicts(&db, &chat_path, None, Some(ch1.id.clone()), None).await.unwrap();
    assert_eq!(cc.kind, SillyTavernKind::Chat);
    assert_eq!(cc.conflicting_names, vec!["log1"]);
    let SillyTavernImport::Chat {
        conversation: conv2,
        message_count,
        ..
    } = import_file_with(
        &db,
        dir.path(),
        &chat_path,
        ImportOptions {
            character_id: Some(ch1.id.clone()),
            conflict: ImportConflictMode::Overwrite,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    else {
        panic!("채팅이어야 함")
    };
    assert_eq!(conv2.id, conv1.id, "대화 ID 유지");
    assert_eq!(message_count, 2);
    assert_eq!(db::conversation::get_messages(&db, &conv1.id, 100, None).await.unwrap().len(), 2);
}

#[tokio::test]
async fn st_data_detects_duplicate_personas_and_applies_per_character_mappings() {
    let db = pool().await;
    let app = tempfile::tempdir().unwrap();
    let st_dir = tempfile::tempdir().unwrap();
    let root = st_dir.path();
    std::fs::create_dir_all(root.join("characters")).unwrap();
    std::fs::create_dir_all(root.join("chats/Alice")).unwrap();
    std::fs::create_dir_all(root.join("chats/Bob")).unwrap();

    // 두 캐릭터 카드
    let card_a = json!({ "spec": "chara_card_v2", "data": { "name": "Alice", "description": "A", "first_mes": "Hi" } });
    let card_b = json!({ "spec": "chara_card_v2", "data": { "name": "Bob", "description": "B", "first_mes": "Hey" } });
    write(&root.join("characters"), "Alice.json", card_a.to_string().as_bytes());
    write(&root.join("characters"), "Bob.json", card_b.to_string().as_bytes());

    // settings.json: 같은 이름 "Luna" 페르소나 2개(현대/판타지) + 유일한 이름 "Solo" 1개
    let settings = json!({
        "power_user": {
            "personas": {
                "luna_modern.png": "Luna",
                "luna_fantasy.png": "Luna",
                "solo.png": "Solo"
            },
            "persona_descriptions": {
                "luna_modern.png": { "title": "현대", "description": "현대 도시의 루나" },
                "luna_fantasy.png": { "title": "판타지", "description": "마법사의 루나" },
                "solo.png": { "title": "단독", "description": "유일한 페르소나" }
            }
        }
    });
    write(root, "settings.json", settings.to_string().as_bytes());

    // Alice 대화 1: 잠금 없음, "Luna" + "Solo" 메시지
    let alice_chat = format!(
        "{}\n{}\n{}\n",
        json!({ "user_name": "Luna", "character_name": "Alice" }),
        json!({ "name": "Luna", "is_user": true, "mes": "안녕 앨리스" }),
        json!({ "name": "Solo", "is_user": true, "mes": "솔로 인사" }),
    );
    write(&root.join("chats/Alice"), "ep1.jsonl", alice_chat.as_bytes());

    // Alice 대화 2: chat_metadata.persona로 명시적으로 잠긴 대화 → 모호 항목에서 제외되어야 함
    let alice_locked = format!(
        "{}\n{}\n",
        json!({ "user_name": "Luna", "character_name": "Alice", "chat_metadata": { "persona": "luna_modern.png" } }),
        json!({ "name": "Luna", "is_user": true, "mes": "잠긴 대화" }),
    );
    write(&root.join("chats/Alice"), "ep2_locked.jsonl", alice_locked.as_bytes());

    // Bob 대화: 잠금 없음, "Luna" 메시지 2개
    let bob_chat = format!(
        "{}\n{}\n{}\n",
        json!({ "user_name": "Luna", "character_name": "Bob" }),
        json!({ "name": "Luna", "is_user": true, "mes": "안녕 밥 1" }),
        json!({ "name": "Luna", "is_user": true, "mes": "안녕 밥 2" }),
    );
    write(&root.join("chats/Bob"), "ep1.jsonl", bob_chat.as_bytes());

    let res = data::import_data_dir(&db, app.path(), root).await.unwrap();
    assert_eq!(res.personas, 3);
    assert_eq!(res.duplicate_persona_groups.len(), 1);
    assert_eq!(res.duplicate_persona_groups[0].name, "Luna");
    assert_eq!(res.duplicate_persona_groups[0].persona_ids.len(), 2);

    // Alice(ep1만)와 Bob(ep1) 두 캐릭터만 모호 목록에 올라와야 함 (잠긴 ep2_locked와 유일한 Solo는 제외)
    assert_eq!(res.ambiguous_personas.len(), 2);
    let amb_alice = res.ambiguous_personas.iter().find(|a| a.character_name == "Alice").unwrap();
    let amb_bob = res.ambiguous_personas.iter().find(|a| a.character_name == "Bob").unwrap();
    assert_eq!(amb_alice.conversation_ids.len(), 1);
    assert_eq!(amb_alice.message_count, 1);
    assert_eq!(amb_bob.conversation_ids.len(), 1);
    assert_eq!(amb_bob.message_count, 2);

    let personas = db::conversation::get_all_personas(&db).await.unwrap();
    let luna_modern = personas.iter().find(|p| p.alias.as_deref() == Some("현대")).unwrap();
    let luna_fantasy = personas.iter().find(|p| p.alias.as_deref() == Some("판타지")).unwrap();
    let solo = personas.iter().find(|p| p.name == "Solo").unwrap();

    // 유일 이름 Solo는 자동으로 정확히 연결됨
    let alice_msgs = db::conversation::get_messages(&db, &amb_alice.conversation_ids[0], 100, None).await.unwrap();
    let solo_msg = alice_msgs.iter().find(|m| m.name.as_deref() == Some("Solo")).unwrap();
    assert_eq!(solo_msg.meta.as_ref().unwrap()["sender"]["id"], solo.id.as_str());

    // 사용자가 Alice→현대 루나, Bob→판타지 루나로 매핑 적용
    let updated = data::apply_character_persona_mappings(
        &db,
        vec![
            data::CharacterPersonaMapping {
                character_id: amb_alice.character_id.clone(),
                persona_name: amb_alice.persona_name.clone(),
                persona_id: luna_modern.id.clone(),
                conversation_ids: amb_alice.conversation_ids.clone(),
                bind_character: true,
            },
            data::CharacterPersonaMapping {
                character_id: amb_bob.character_id.clone(),
                persona_name: amb_bob.persona_name.clone(),
                persona_id: luna_fantasy.id.clone(),
                conversation_ids: amb_bob.conversation_ids.clone(),
                bind_character: true,
            },
        ],
    )
    .await
    .unwrap();
    assert_eq!(updated, 3);

    // 반영 검증: 메시지 sender.id + 캐릭터 기본 페르소나
    let alice_msgs_after = db::conversation::get_messages(&db, &amb_alice.conversation_ids[0], 100, None).await.unwrap();
    let alice_luna_msg = alice_msgs_after.iter().find(|m| m.name.as_deref() == Some("Luna")).unwrap();
    assert_eq!(alice_luna_msg.meta.as_ref().unwrap()["sender"]["id"], luna_modern.id.as_str());
    let alice_solo_msg = alice_msgs_after.iter().find(|m| m.name.as_deref() == Some("Solo")).unwrap();
    assert_eq!(
        alice_solo_msg.meta.as_ref().unwrap()["sender"]["id"],
        solo.id.as_str(),
        "다른 페르소나 메시지는 건드리지 않음"
    );

    let bob_msgs_after = db::conversation::get_messages(&db, &amb_bob.conversation_ids[0], 100, None).await.unwrap();
    assert!(bob_msgs_after
        .iter()
        .all(|m| m.meta.as_ref().unwrap()["sender"]["id"] == luna_fantasy.id.as_str()));

    let alice_char = db::conversation::get_character(&db, &amb_alice.character_id).await.unwrap();
    let bob_char = db::conversation::get_character(&db, &amb_bob.character_id).await.unwrap();
    assert_eq!(alice_char.default_persona_id.as_deref(), Some(luna_modern.id.as_str()));
    assert_eq!(bob_char.default_persona_id.as_deref(), Some(luna_fantasy.id.as_str()));

    // 단일 메시지 화자 전환(update_message_speaker): 기존 meta 보존 + name·sender 갱신
    let target_msg = &bob_msgs_after[0];
    let mut new_meta = target_msg.meta.clone().unwrap_or_else(|| json!({}));
    new_meta["chapter"] = json!("Ch1");
    new_meta["sender"] = json!({ "type": "user", "name": solo.name, "id": solo.id, "kind": "persona" });
    assert!(db::conversation::update_message_speaker(&db, &target_msg.id, Some(&solo.name), &new_meta)
        .await
        .unwrap());
    let switched = crate::db::chat_ui::get_message(&db, &target_msg.id).await.unwrap();
    assert_eq!(switched.name.as_deref(), Some("Solo"));
    assert_eq!(switched.meta.as_ref().unwrap()["sender"]["id"], solo.id.as_str());
    assert_eq!(switched.meta.as_ref().unwrap()["chapter"], "Ch1");
}
