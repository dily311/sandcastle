use serde_json::json;

use super::*;
use crate::models::ai_service::HistoryItem;

fn ctx() -> ChatContext {
    ChatContext {
        user_images: vec![],
        image_prompt: None,
        image_keys: None,
        util_prompts: Default::default(),
        phone_link: None,
        phone_clock: None,
        system_rules: vec!["Stay in character as {{char}}.".into()],
        dynamic_rules: vec![],
        char_name: Some("Aria".into()),
        user_name: Some("Min".into()),
        character_info: Some("{{char}} is a knight who protects {{user}}.".into()),
        persona_info: "A traveler.".into(),
        example_dialogue: None,
        main_prompt: None,
        world_info: vec![],
        history: vec![],
        extra_data: Value::Null,
        memory_blocks: vec![],
    }
}

fn request(context: ChatContext, user_message: &str) -> PromptRequest {
    PromptRequest {
        context,
        user_message: user_message.into(),
        preset_id: None,
        context_limit: 0,
        world_info_ratio: 0.5,
        generation_type: GenerationType::Normal,
    }
}

fn hist(role: &str, content: &str) -> HistoryItem {
    HistoryItem {
        images: vec![],
        role: role.into(),
        content: content.into(),
        source: None,
        message_id: None,
    }
}

fn wi(id: &str, keys: &[&str], content: &str, constant: bool, priority: i64) -> WorldInfoEntry {
    WorldInfoEntry {
        comment: String::new(),
        category: String::new(),
        id: id.into(),
        book_id: "b".into(),
        keys: keys.iter().map(|s| s.to_string()).collect(),
        secondary_keys: vec![],
        content: content.into(),
        enabled: true,
        priority,
        constant,
    }
}

fn shape(p: &PromptMessage) -> Vec<(PromptRole, String)> {
    p.messages.iter().map(|m| (m.role, m.content.clone())).collect()
}

fn block(identifier: &str, role: &str, content: &str, order: i64) -> PromptBlocks {
    PromptBlocks {
        id: format!("blk-{identifier}-{order}"),
        preset_id: "p".into(),
        name: identifier.into(),
        identifier: identifier.into(),
        block_type: "text".into(),
        role: role.into(),
        content: content.into(),
        enabled: true,
        position: "relative".into(),
        depth: 0,
        sort_order: order,
        triggers_json: json!([]),
        extra_json: None,
        created_at: 0,
        updated_at: 0,
    }
}

fn preset(blocks: Vec<PromptBlocks>, settings: Value) -> LoadedPreset {
    LoadedPreset {
        preset: PromptPresets {
            id: "p".into(),
            name: "test".into(),
            description: None,
            preset_type: "chat_completion".into(),
            source_format: "native".into(),
            config_json: json!({}),
            settings_json: Some(settings),
            compatibility_json: None,
            created_at: 0,
            updated_at: 0,
        },
        blocks,
    }
}

#[test]
fn default_layout_puts_rules_first_and_user_last() {
    let mut c = ctx();
    c.history = vec![hist("user", "hello"), hist("assistant", "greetings")];
    let p = PromptManager.build(request(c, "how are you?"), None).unwrap();
    let s = shape(&p);

    assert_eq!(s[0], (PromptRole::System, "Stay in character as Aria.".into()));
    assert_eq!(s[1], (PromptRole::System, "[Character: Aria]\nAria is a knight who protects Min.".into()));
    assert_eq!(s[2], (PromptRole::System, "[User: Min]\nA traveler.".into()));
    assert_eq!(s[3], (PromptRole::User, "hello".into()));
    assert_eq!(s[4], (PromptRole::Assistant, "greetings".into()));
    assert_eq!(s.last().unwrap(), &(PromptRole::User, "how are you?".into()));
    assert!(p.messages.iter().all(|m| m.token > 0));
}

#[test]
fn memory_blocks_go_right_before_history_not_first() {
    let mut c = ctx();
    c.history = vec![hist("user", "hello")];
    c.memory_blocks = vec![
        ("memory_graph".into(), "{{char}} owes {{user}} a favor.".into()),
        ("summary".into(), "Story so far.".into()),
    ];
    let p = PromptManager.build(request(c, "hi"), None).unwrap();
    let s = shape(&p);
    // 앞부분(규칙·캐릭터·페르소나)은 기억이 바뀌어도 그대로 → 프롬프트 캐시 유지
    assert_eq!(s[0], (PromptRole::System, "Stay in character as Aria.".into()));
    let at = s.iter().position(|l| l.1 == "Aria owes Min a favor.").expect("정적 기억");
    assert_eq!(s[at + 1], (PromptRole::System, "Story so far.".into()));
    assert_eq!(s[at + 2], (PromptRole::User, "hello".into()), "기억 블록 바로 뒤가 대화 기록");
    let kinds: Vec<_> = p.messages.iter().filter_map(|m| m.source.as_ref().map(|x| x.kind.as_str())).collect();
    assert!(kinds.contains(&"memory_graph") && kinds.contains(&"summary"));
}

#[test]
fn history_is_trimmed_from_oldest() {
    let mut c = ctx();
    c.history = (0..50).map(|i| hist("user", &format!("message number {i}"))).collect();
    let mut req = request(c.clone(), "latest");
    // 히스토리 없이 들어가는 고정 부분 + 메시지 3개 정도만 들어갈 예산
    let fixed = PromptManager
        .build(
            request(
                ChatContext {
                    user_images: vec![],
                    history: vec![],
                    ..c
                },
                "latest",
            ),
            None,
        )
        .unwrap()
        .total_tokens() as u32;
    let per_msg = count_message_tokens("message number 49") as u32;
    req.context_limit = fixed + per_msg * 3 + 1 + ChatOptions::default().max_tokens.unwrap();

    let p = PromptManager.build(req, None).unwrap();
    let s = shape(&p);
    let hist_msgs: Vec<_> = s.iter().filter(|(_, c)| c.starts_with("message number")).collect();
    // 오래된 것부터 잘리고, 단위로 자르므로 예산(3개)보다 덜 채울 수 있다
    assert!((1..=3).contains(&hist_msgs.len()), "{hist_msgs:?}");
    assert_eq!(hist_msgs.last().unwrap().1, "message number 49");
    let first: usize = hist_msgs[0].1.trim_start_matches("message number ").parse().unwrap();
    assert_eq!(first, 50 - hist_msgs.len(), "최근 것이 이어서 남는다");
    assert_eq!(s.last().unwrap().1, "latest");
}

#[test]
fn world_info_uses_keywords_constants_and_priority() {
    let mut c = ctx();
    c.history = vec![hist("assistant", "The DRAGON roars.")];
    let mut secondary = wi("w4", &["castle"], "Castle needs secondary key.", false, 0);
    secondary.secondary_keys = vec!["gate".into()];
    let mut disabled = wi("w5", &[], "Disabled.", true, 0);
    disabled.enabled = false;
    c.world_info = vec![
        wi("w1", &["dragon"], "Dragons breathe fire.", false, 1),
        wi("w2", &[], "The kingdom is at war.", true, 0),
        wi("w3", &["elf"], "Elves are tall.", false, 9),
        secondary,
        disabled,
        wi("w1", &["dragon"], "Dragons breathe fire.", false, 1), // 중복 id
    ];
    let p = PromptManager.build(request(c, "we reach the castle"), None).unwrap();
    let wi_msgs: Vec<&PromptMessageItem> = p.messages.iter().filter(|m| m.content.starts_with("[World Info]")).collect();
    assert_eq!(
        wi_msgs.len(),
        2,
        "상시 월드인포는 앞부분, 키워드 월드인포는 대화 뒤 동적 꼬리로 분리: {wi_msgs:?}"
    );
    assert_eq!(wi_msgs[0].content, "[World Info]\nThe kingdom is at war.");
    assert_eq!(wi_msgs[1].content, "[World Info]\nDragons breathe fire.");
    assert_eq!(wi_msgs[1].source.as_ref().and_then(|s| s.name.as_deref()), Some("dynamic"));
    let chat_pos = p.messages.iter().position(|m| m.content == "we reach the castle").unwrap();
    let dyn_pos = p.messages.iter().position(|m| m.content.contains("Dragons breathe fire.")).unwrap();
    assert!(dyn_pos > chat_pos, "키워드 월드인포는 프롬프트 캐시 보호를 위해 대화 뒤 배치");
}

#[test]
fn quiet_generation_scans_instruction_for_world_info_and_places_it_last() {
    let mut c = ctx();
    c.history = vec![hist("user", "hello"), hist("assistant", "hi")];
    c.world_info = vec![wi("w1", &["phoenix"], "Phoenix rises from ashes.", false, 1)];
    let pr = preset(
        vec![
            block("main", "system", "You are {{char}}.", 0),
            block("worldInfoBefore", "system", "", 1),
            block("chatHistory", "user", "", 2),
            block("postHistory", "system", "Reminder after history.", 3),
        ],
        json!({}),
    );
    let mut req = request(c, "Tell me about the phoenix");
    req.generation_type = GenerationType::Quiet;
    let p = PromptManager.build(req, Some(&pr)).unwrap();
    let contents: Vec<_> = p.messages.iter().map(|m| m.content.as_str()).collect();
    assert!(
        contents.contains(&"Phoenix rises from ashes."),
        "Quiet 지시 키워드로 월드인포 발동: {contents:?}"
    );
    assert_eq!(contents.last(), Some(&"Tell me about the phoenix"), "Quiet 지시는 postHistory 뒤 맨 끝");

    // 각 메시지에 주입 출처(source)가 붙는다
    let sources: Vec<_> = p
        .messages
        .iter()
        .map(|m| m.source.as_ref().map(|s| (s.kind.as_str(), s.name.as_deref())))
        .collect();
    assert_eq!(
        sources,
        vec![
            Some(("system_rules", None)),
            Some(("preset", Some("main"))),
            Some(("chat", None)),
            Some(("chat", None)),
            Some(("world_info", Some("dynamic"))),
            Some(("preset", Some("postHistory"))),
            Some(("qr", None)),
        ]
    );
}

#[test]
fn world_info_respects_budget_ratio() {
    let mut c = ctx();
    c.world_info = vec![wi("big", &[], &"lore ".repeat(400), true, 10), wi("small", &[], "Short fact.", true, 0)];
    let mut req = request(c.clone(), "hi");
    let fixed = PromptManager
        .build(
            request(
                ChatContext {
                    user_images: vec![],
                    world_info: vec![],
                    ..c
                },
                "hi",
            ),
            None,
        )
        .unwrap()
        .total_tokens() as u32;
    req.context_limit = fixed + 100 + ChatOptions::default().max_tokens.unwrap();
    req.world_info_ratio = 0.5;

    let p = PromptManager.build(req, None).unwrap();
    let wi_msg = p.messages.iter().find(|m| m.content.starts_with("[World Info]")).unwrap();
    // 큰 항목은 예산(약 50토큰)을 넘어 빠지고 작은 항목만 남음
    assert_eq!(wi_msg.content, "[World Info]\nShort fact.");
}

#[test]
fn preset_blocks_markers_in_chat_and_triggers() {
    let mut c = ctx();
    c.history = vec![hist("user", "h1"), hist("assistant", "h2"), hist("user", "h3")];
    let mut in_chat_d1 = block("authorNote", "system", "Note for {{char}}", 10);
    in_chat_d1.position = "in_chat".into();
    in_chat_d1.depth = 1;
    let mut in_chat_d0 = block("jailbreak", "system", "Final instruction", 11);
    in_chat_d0.position = "in_chat".into();
    let mut only_continue = block("continueNudge", "system", "Continue the last reply", 3);
    only_continue.triggers_json = json!(["continue"]);
    let mut disabled = block("disabled", "system", "should not appear", 4);
    disabled.enabled = false;

    let pr = preset(
        vec![
            block("chatHistory", "user", "", 5),
            block("main", "system", "You are {{char}}.", 0),
            block("charDescription", "system", "", 1),
            only_continue,
            disabled,
            in_chat_d1,
            in_chat_d0,
            block("postHistory", "system", "Reply briefly.", 6),
        ],
        json!({ "temperature": 0.7, "openai_max_tokens": 300, "stream_openai": false, "top_k": 0 }),
    );

    let p = PromptManager.build(request(c, "now"), Some(&pr)).unwrap();
    let s: Vec<_> = shape(&p).into_iter().map(|(_, c)| c).collect();
    assert_eq!(
        s,
        vec![
            "Stay in character as Aria.",
            "You are Aria.",
            "Aria is a knight who protects Min.",
            "h1",
            "h2",
            "h3",
            "Note for Aria",
            "now",
            "Final instruction",
            "Reply briefly.",
        ]
    );
    assert_eq!(p.chat_options.temperature, Some(0.7));
    assert_eq!(p.chat_options.max_tokens, Some(300));
    assert!(!p.chat_options.stream);
    assert_eq!(p.chat_options.top_k, None);
}

#[test]
fn preset_without_history_marker_appends_history() {
    let pr = preset(vec![block("main", "system", "Main.", 0)], json!({}));
    let p = PromptManager.build(request(ctx(), "hi"), Some(&pr)).unwrap();
    let s = shape(&p);
    assert_eq!(s[1].1, "Main.");
    assert_eq!(s.last().unwrap(), &(PromptRole::User, "hi".into()));
}

#[test]
fn overflow_when_fixed_part_exceeds_budget() {
    let mut req = request(ctx(), "hi");
    req.context_limit = 1100; // 응답 몫 1024를 빼면 76토큰
    req.context.character_info = Some("long ".repeat(500));
    let err = PromptManager.build(req, None).unwrap_err();
    assert_eq!(err.to_response().code, ErrorCode::AiContextOverflow);
}

#[test]
fn macros_leave_unknown_and_unclosed_tags() {
    let m = Macros::from_context(&ctx());
    assert_eq!(m.apply("{{ CHAR }} & {{user}}"), "Aria & Min");
    assert_eq!(m.apply("{{unknown}} {{char"), "{{unknown}} {{char");
    assert_eq!(m.apply("a{{newline}}b{{trim}}"), "a\nb");
}

/// {{getvar::x}}·{{getglobalvar::x}} (ADR-029, 5-F-4-1): 이름은 대소문자 그대로, 매크로 이름은 대소문자 무시, 없는 변수는 빈 글
#[test]
fn variable_macros_read_conversation_and_global_variables() {
    let mut c = ctx();
    c.extra_data = json!({ "variables": { "hp": "7", "Bag": ["a", "b"] }, "globalVariables": { "mood": "good" } });
    c.character_info = Some("HP {{getvar::hp}}, bag {{GETVAR:: Bag }}, mood {{getglobalvar::mood}}, none[{{getvar::nope}}]".into());
    let m = Macros::from_context(&c);
    assert_eq!(m.apply("{{getvar::hp}}/{{getvar::HP}}"), "7/", "변수 이름은 대소문자를 가림");
    let built = PromptManager.build(request(c, "hi"), None).unwrap();
    let all: String = built.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
    assert!(all.contains(r#"HP 7, bag ["a","b"], mood good, none[]"#), "{all}");
    // 변수가 없는 컨텍스트(게임·옛 경로)에서도 빈 글
    assert_eq!(Macros::from_context(&ctx()).apply("[{{getvar::hp}}]"), "[]");
}

#[test]
fn preset_context_size_overrides_request_limit() {
    let mut req = request(ctx(), "hi");
    req.context_limit = 1_000_000;
    req.context.character_info = Some("long ".repeat(500));
    // 프리셋 컨텍스트 1100 - 응답 1024 = 76토큰 → 넘침
    let pr = preset(
        vec![block("main", "system", "Main.", 0), block("charDescription", "system", "", 1)],
        json!({ "context_size": 1100 }),
    );
    let err = PromptManager.build(req, Some(&pr)).unwrap_err();
    assert_eq!(err.to_response().code, ErrorCode::AiContextOverflow);
}

/// 캐릭터의 시스템 프롬프트 덮어쓰기는 프리셋의 main 블록 내용만 바꾼다
#[test]
fn character_main_prompt_replaces_main_block() {
    use crate::models::ai_service::{PromptBlocks, PromptPresets};
    let block = |id: &str, content: &str, order: i64| PromptBlocks {
        id: id.into(),
        preset_id: "p".into(),
        name: id.into(),
        identifier: id.into(),
        block_type: "text".into(),
        role: "system".into(),
        content: content.into(),
        enabled: true,
        position: "relative".into(),
        depth: 0,
        sort_order: order,
        triggers_json: serde_json::json!([]),
        extra_json: None,
        created_at: 0,
        updated_at: 0,
    };
    let preset = LoadedPreset {
        preset: PromptPresets {
            id: "p".into(),
            name: "p".into(),
            description: None,
            preset_type: "chat_completion".into(),
            source_format: "native".into(),
            config_json: serde_json::json!({}),
            settings_json: None,
            compatibility_json: None,
            created_at: 0,
            updated_at: 0,
        },
        blocks: vec![block("main", "기본 지시", 0), block("tail", "마무리", 1)],
    };
    let mut c = ctx();
    c.main_prompt = Some("{{char}} 전용 지시".into());
    let out = PromptManager.build(request(c, "안녕"), Some(&preset)).unwrap();
    let all: String = out.messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>().join("\n");
    assert!(all.contains("전용 지시"), "{all}");
    assert!(!all.contains("기본 지시"), "{all}");
    assert!(all.contains("마무리"));
}

#[test]
fn attached_images_ride_along_with_their_messages() {
    let mut c = ctx();
    c.history = vec![
        HistoryItem {
            images: vec!["a.png".into()],
            role: "user".into(),
            content: "".into(),
            source: None,
            message_id: None,
        },
        hist("assistant", "nice picture"),
    ];
    c.user_images = vec!["b.jpg".into()];
    let p = PromptManager.build(request(c, "and this one?"), None).unwrap();
    let with_images: Vec<_> = p
        .messages
        .iter()
        .filter(|m| !m.images.is_empty())
        .map(|m| (m.content.as_str(), m.images.clone()))
        .collect();
    assert_eq!(with_images, vec![("", vec!["a.png".to_string()]), ("and this one?", vec!["b.jpg".to_string()])]);

    // 글 없이 이미지만 보내도 사용자 차례가 생김
    let mut c = ctx();
    c.user_images = vec!["only.png".into()];
    let p = PromptManager.build(request(c, ""), None).unwrap();
    assert_eq!(p.messages.last().map(|m| m.images.clone()), Some(vec!["only.png".to_string()]));
}

#[test]
fn world_info_ratio_reads_fraction_or_percent() {
    assert_eq!(world_info_ratio_from(&preset(vec![], json!({ "worldInfoRatio": 0.3 })).preset), Some(0.3));
    assert_eq!(world_info_ratio_from(&preset(vec![], json!({ "world_info_budget": 25 })).preset), Some(0.25));
    assert_eq!(world_info_ratio_from(&preset(vec![], json!({ "world_info_budget": 250 })).preset), Some(1.0));
    assert_eq!(world_info_ratio_from(&preset(vec![], json!({})).preset), None);
}

#[test]
fn reasoning_effort_comes_from_the_preset_and_auto_means_unset() {
    let with = |settings: Value| chat_options_from(&preset(vec![], settings).preset).reasoning_effort;
    assert_eq!(with(json!({ "reasoning_effort": "High" })).as_deref(), Some("high"));
    assert_eq!(with(json!({ "reasoning_effort": "auto" })), None);
    assert_eq!(with(json!({ "temperature": 1 })), None);
}

#[test]
fn image_rules_auto_inject_when_missing_and_follow_img_inprompt_when_placed() {
    let mut c = ctx();
    c.image_prompt = Some("[이미지] {{char}}: 키 {{img_keys}}".into());
    c.image_keys = Some("smile, cry".into());
    c.util_prompts.insert("vars".into(), "[변수] {{char}} hp 3".into());
    c.util_prompts.insert("multi_char".into(), "[여럿]".into());
    // 프리셋에 {{img_inprompt}}/{{img_keys}}가 없으면 캐릭터 에셋 프롬프트는 charDescription 바로 뒤에 자동 주입된다
    let plain = preset(
        vec![
            block("main", "system", "You are {{char}}.", 0),
            block("charDescription", "system", "", 1),
            block("personaDescription", "system", "", 2),
            block("chatHistory", "user", "", 3),
        ],
        json!({}),
    );
    let p = PromptManager.build(request(c.clone(), "hi"), Some(&plain)).unwrap();
    let s_plain: Vec<_> = shape(&p).into_iter().map(|(_, c)| c).collect();
    assert_eq!(s_plain.iter().filter(|x| x.contains("[이미지]")).count(), 1, "{s_plain:?}");
    assert!(s_plain.contains(&"[이미지] Aria: 키 smile, cry".to_string()), "{s_plain:?}");
    let char_idx = p
        .messages
        .iter()
        .position(|m| m.source.as_ref().map(|s| s.kind.as_str()) == Some("character"))
        .unwrap();
    let img_idx = p
        .messages
        .iter()
        .position(|m| m.source.as_ref().map(|s| s.kind.as_str()) == Some("chat_images"))
        .unwrap();
    assert_eq!(img_idx, char_idx + 1, "캐릭터 설명 바로 뒤에 주입되어야 함");
    let all_plain: String = s_plain.join("\n");
    assert!(!all_plain.contains("[변수]") && !all_plain.contains("[여럿]"), "{all_plain}");
    // {{img_inprompt}}가 있으면 그 블록 안에서만 중복 없이 들어가고, {{img_keys}}도 프리셋에서 쓸 수 있다
    let placed = preset(
        vec![
            block("main", "system", "You are {{char}}.", 0),
            block("imgs", "system", "그림 규칙:\n{{img_inprompt}}\n키만 {{IMG_KEYS}} 중에서", 1),
            block("utils", "system", "{{vars}}|{{auto_image}}", 2),
            block("chatHistory", "user", "", 3),
        ],
        json!({}),
    );
    let p = PromptManager.build(request(c, "hi"), Some(&placed)).unwrap();
    let s: Vec<_> = shape(&p).into_iter().map(|(_, c)| c).collect();
    assert_eq!(s.iter().filter(|x| x.contains("[이미지]")).count(), 1);
    assert!(
        s.contains(&"그림 규칙:\n[이미지] Aria: 키 smile, cry\n키만 smile, cry 중에서".to_string()),
        "{s:?}"
    );
    // 다른 유틸 매크로도 그 자리에서 풀리고, 이번 대화에 없는 것(auto_image)은 빈 글
    assert!(s.iter().any(|x| x.starts_with("[변수] Aria hp 3|")), "{s:?}");
}

/// 5-H-2 (ADR-034 ⓔ): 연결 글은 {{phone_link}} 자리에만, 블록 바로 뒤에 따로 된 메시지로 (출처 phone_link)
#[test]
fn phone_link_goes_only_where_the_preset_puts_the_macro() {
    let mut c = ctx();
    c.util_prompts.insert("vars".into(), "[변수]".into());
    c.phone_link = Some(crate::models::ai_service::PhoneLinkPrompt {
        text: "[Linked phone chat]\nAria: 내일 7시 역 앞".into(),
        from: "phone".into(),
    });
    let plain = preset(
        vec![block("main", "system", "You are {{char}}.", 0), block("chatHistory", "user", "", 1)],
        json!({}),
    );
    let p = PromptManager.build(request(c.clone(), "hi"), Some(&plain)).unwrap();
    assert!(p.messages.iter().all(|m| !m.content.contains("역 앞")));

    let placed = preset(
        vec![
            block("main", "system", "You are {{char}}.", 0),
            block("utils", "system", "{{vars}}\n{{Phone_Link}}", 1),
            block("chatHistory", "user", "", 2),
        ],
        json!({}),
    );
    let p = PromptManager.build(request(c.clone(), "hi"), Some(&placed)).unwrap();
    let i = p.messages.iter().position(|m| m.content.trim() == "[변수]").expect("utils block");
    let link = &p.messages[i + 1];
    assert_eq!(link.content, "[Linked phone chat]\nAria: 내일 7시 역 앞");
    assert_eq!(link.source, Some(PromptSource::named("phone_link", "phone")));
    assert_eq!(p.messages.iter().filter(|m| m.content.contains("역 앞")).count(), 1);

    // 연결이 없으면 자리만 비고 메시지는 생기지 않음
    c.phone_link = None;
    let p = PromptManager.build(request(c.clone(), "hi"), Some(&placed)).unwrap();
    assert!(p.messages.iter().all(|m| m.source.as_ref().is_none_or(|s| s.kind != "phone_link")));

    // 프리셋이 없을 때의 기본 배치에도 자리가 있다 (기본 프리셋 utils 블록과 같게)
    c.phone_link = Some(crate::models::ai_service::PhoneLinkPrompt {
        text: "[Linked main story]".into(),
        from: "chat".into(),
    });
    let p = PromptManager.build(request(c, "hi"), None).unwrap();
    assert!(p
        .messages
        .iter()
        .any(|m| m.content == "[Linked main story]" && m.source == Some(PromptSource::named("phone_link", "chat"))));
}

/// 5-H-4: 연결된 짝의 이야기 시각이 있으면 {{phone_*}} 매크로가 그 시각
#[test]
fn phone_clock_macros_follow_the_linked_story_clock() {
    let mut c = ctx();
    c.system_rules = vec!["{{phone_date}}|{{phone_time}}|{{phone_datetime}}".into()];
    c.phone_clock = Some("2026-03-02 19:30".into());
    let p = PromptManager.build(request(c, "hi"), None).unwrap();
    assert!(
        p.messages.iter().any(|m| m.content.contains("2026-03-02|19:30|2026-03-02 19:30")),
        "{:?}",
        shape(&p)
    );
}

/// 페르소나 설명에 있는 키워드도 로어북 항목을 켠다 (사용자 보고 버그)
#[test]
fn persona_description_triggers_world_info() {
    let mut c = ctx();
    c.persona_info = "A traveler from the Silver Harbor.".into();
    c.world_info = vec![
        wi("w1", &["silver harbor"], "The Silver Harbor is a busy port.", false, 0),
        wi("w2", &["desert"], "Not mentioned.", false, 0),
    ];
    let p = select_world_info_with(&c, "Hello.", usize::MAX, &Macros::from_context(&c), 2, 0);
    assert_eq!(p.iter().map(|(_, h)| h.entry_id.as_str()).collect::<Vec<_>>(), ["w1"]);
    assert_eq!(p[0].1.key.as_deref(), Some("silver harbor"));
}

/// 5-O-2: 월드인포 메시지 출처에 켜진 항목과 이유 (상시·키워드·재귀, 맞은 키)
#[test]
fn world_info_source_records_which_entries_fired_and_why() {
    let mut c = ctx();
    let mut titled = wi("w1", &["castle"], "The castle has a [[dragon gate]].", false, 0);
    titled.comment = "Castle".into();
    c.world_info = vec![
        wi("w0", &[], "The kingdom is at peace.", true, 0),
        titled,
        wi("w2", &["dragon gate"], "The gate opens at dawn.", false, 0),
        wi("w3", &["sea"], "Not mentioned.", false, 0),
    ];
    let p = select_world_info_with(&c, "We reach the CASTLE.", usize::MAX, &Macros::from_context(&c), 2, 1);
    let hits: Vec<(String, String, String, Option<String>)> = p
        .iter()
        .map(|(_, h)| (h.entry_id.clone(), h.title.clone(), h.reason.clone(), h.key.clone()))
        .collect();
    assert_eq!(
        hits,
        [
            ("w0".into(), String::new(), "constant".into(), None),
            ("w1".into(), "Castle".into(), "keyword".into(), Some("castle".into())),
            ("w2".into(), "dragon gate".into(), "recursive".into(), Some("dragon gate".into())),
        ]
    );

    let prompt = PromptManager.build(request(c, "We reach the castle."), None).unwrap();
    let wi_entries: Vec<&WorldInfoHit> = prompt
        .messages
        .iter()
        .filter_map(|m| m.source.as_ref().filter(|s| s.kind == "world_info"))
        .flat_map(|s| s.entries.iter())
        .collect();
    assert_eq!(wi_entries.len(), 2, "재귀 깊이 기본 0이면 상시·키워드 둘: {wi_entries:?}");
    assert_eq!(wi_entries[0].reason, "constant");
    assert_eq!(wi_entries[1].reason, "keyword");
}

#[test]
fn world_info_for_text_scans_only_the_given_text() {
    let mut c = ctx();
    // 대화 기록의 키워드는 보지 않는다 (요약할 글만)
    c.history = vec![hist("assistant", "an elf appears")];
    c.world_info = vec![
        wi("w1", &["dragon"], "Dragons breathe fire.", false, 1),
        wi("w2", &[], "The kingdom is at war.", true, 0),
        wi("w3", &["elf"], "Elves are tall.", false, 9),
    ];
    let got = world_info_for_text(&c, "the dragon wakes", 2000);
    assert_eq!(got, vec!["The kingdom is at war.".to_string(), "Dragons breathe fire.".to_string()]);
    assert!(world_info_for_text(&c, "the dragon wakes", 0).is_empty());
}

#[test]
fn character_main_prompt_is_injected_without_preset_or_main_block() {
    let mut c = ctx();
    c.main_prompt = Some("Always speak like a knight, {{char}}.".into());
    // 1. 프리셋이 없는 기본 배치에서도 정적 앞부분에 주입됨
    let p_none = PromptManager.build(request(c.clone(), "hi"), None).unwrap();
    assert_eq!(p_none.messages[1].content, "Always speak like a knight, Aria.");
    assert_eq!(p_none.messages[1].source, Some(PromptSource::named("character", "system_prompt")));

    // 2. 프리셋에 활성 main 블록이 없어도 누락되지 않고 앞부분에 주입됨
    let mut disabled_main = block("main", "system", "Disabled main", 0);
    disabled_main.enabled = false;
    let pr = preset(
        vec![disabled_main, block("charDescription", "system", "", 1), block("chatHistory", "user", "", 2)],
        json!({}),
    );
    let p_no_main = PromptManager.build(request(c, "hi"), Some(&pr)).unwrap();
    let idx = p_no_main
        .messages
        .iter()
        .position(|m| m.content == "Always speak like a knight, Aria.")
        .expect("main_prompt fallback injected");
    let chat_idx = p_no_main.messages.iter().position(|m| m.content == "hi").unwrap();
    assert!(idx < chat_idx, "정적 앞부분에 위치해야 캐시가 유지됨");
}

#[test]
fn dynamic_rules_go_after_user_input_and_preserve_cache_prefix() {
    let mut c1 = ctx();
    c1.history = vec![hist("user", "hello"), hist("assistant", "greetings")];
    c1.dynamic_rules = vec!["[Appointments] Now: 2026-03-02 10:00".into()];

    let mut c2 = c1.clone();
    c2.dynamic_rules = vec!["[Appointments] Now: 2026-03-02 10:05".into()];

    let mut in_chat_d0 = block("prefill", "assistant", "Sure, ", 10);
    in_chat_d0.position = "in_chat".into();
    in_chat_d0.depth = 0;
    let pr = preset(
        vec![
            block("main", "system", "You are {{char}}.", 0),
            block("charDescription", "system", "", 1),
            block("chatHistory", "user", "", 2),
            in_chat_d0,
            block("postHistory", "system", "Stay concise.", 3),
        ],
        json!({}),
    );

    let p1 = PromptManager.build(request(c1, "how are you?"), Some(&pr)).unwrap();
    let p2 = PromptManager.build(request(c2, "how are you?"), Some(&pr)).unwrap();

    // 1. dynamic_rules는 이번 사용자 입력 뒤, depth=0 in_chat 블록과 postHistory 앞에 위치
    let user_pos = p1.messages.iter().position(|m| m.content == "how are you?").unwrap();
    let dyn_pos = p1.messages.iter().position(|m| m.source == Some(PromptSource::of("dynamic_rules"))).unwrap();
    let prefill_pos = p1.messages.iter().position(|m| m.content == "Sure, ").unwrap();
    let post_pos = p1.messages.iter().position(|m| m.content == "Stay concise.").unwrap();
    assert!(user_pos < dyn_pos && dyn_pos < prefill_pos && prefill_pos < post_pos);

    // 2. 시간이 바뀌어도 앞부분 캐시(Claude/Gemini split_system의 system 및 fixed_prefix_hash)가 100% 동일
    let (sys1, turns1) = crate::adapter::split_system(&p1);
    let (sys2, turns2) = crate::adapter::split_system(&p2);
    assert_eq!(sys1, sys2, "system 앞부분 캐시(Breakpoint 1)가 100% 유지됨");
    assert_eq!(turns1[0].content, turns2[0].content);
    assert_eq!(turns1[1].content, turns2[1].content, "직전 응답(Breakpoint 2)까지 100% 유지됨");
    assert_eq!(
        crate::service::chat::chat_manager::fixed_prefix_hash(&p1),
        crate::service::chat::chat_manager::fixed_prefix_hash(&p2)
    );

    // 3. 첫 턴(history가 비어 있을 때)에도 dynamic_rules가 system 블록에 합쳐지지 않음
    let mut first_turn = ctx();
    first_turn.dynamic_rules = vec!["Now: 10:00".into()];
    let p_first = PromptManager.build(request(first_turn, "first message"), Some(&pr)).unwrap();
    let (sys_first, _) = crate::adapter::split_system(&p_first);
    assert!(!sys_first.unwrap_or_default().contains("Now: 10:00"));
}

#[test]
fn world_info_after_slot_receives_dynamic_entries_while_before_keeps_constants() {
    let mut c = ctx();
    c.world_info = vec![
        wi("c1", &[], "Constant lore.", true, 1),
        wi("d1", &["dragon"], "Dynamic dragon lore.", false, 1),
    ];
    let pr = preset(
        vec![
            block("main", "system", "Main.", 0),
            block("worldInfoBefore", "system", "", 1),
            block("charDescription", "system", "", 2),
            block("chatHistory", "user", "", 3),
            block("worldInfoAfter", "system", "", 4),
        ],
        json!({}),
    );
    let p = PromptManager.build(request(c, "I see a dragon"), Some(&pr)).unwrap();
    let const_pos = p.messages.iter().position(|m| m.content == "Constant lore.").unwrap();
    let char_pos = p.messages.iter().position(|m| m.content.contains("knight")).unwrap();
    let chat_pos = p.messages.iter().position(|m| m.content == "I see a dragon").unwrap();
    let dyn_pos = p.messages.iter().position(|m| m.content == "Dynamic dragon lore.").unwrap();
    assert!(const_pos < char_pos && char_pos < chat_pos && chat_pos < dyn_pos);
}

#[test]
fn world_info_budget_stays_stable_when_dynamic_rules_or_input_grow() {
    let lore = "lore ".repeat(180);
    let mut c1 = ctx();
    c1.world_info = vec![wi("const_lore", &[], &lore, true, 10)];

    // 기준 정적 토큰 계산 후, 상시 월드인포가 wi_budget(50%) 경계 바로 안쪽에 들어오도록 컨텍스트 한도 설정
    let base_prompt = PromptManager.build(request(c1.clone(), ""), None).unwrap();
    let wi_tokens = base_prompt.messages.iter().find(|m| m.content.starts_with("[World Info]")).unwrap().token as u32;
    let static_tokens = base_prompt.total_tokens() as u32 - wi_tokens;
    let max_out = ChatOptions::default().max_tokens.unwrap();
    // static_remaining = wi_tokens * 2 + 20 → wi_budget = wi_tokens + 10 (경계 바로 위)
    let limit = static_tokens + wi_tokens * 2 + 20 + max_out;

    let mut req1 = request(c1.clone(), "hi");
    req1.context_limit = limit;
    req1.world_info_ratio = 0.5;

    let mut c2 = c1;
    c2.dynamic_rules = vec!["status ".repeat(120)];
    let mut req2 = request(c2, &"user message ".repeat(40));
    req2.context_limit = limit;
    req2.world_info_ratio = 0.5;

    let p1 = PromptManager.build(req1, None).unwrap();
    let p2 = PromptManager.build(req2, None).unwrap();

    // dynamic_rules·user_message가 늘어도 상시 월드인포가 예산 경계에서 밀리지 않고 앞부분 해시가 동일해야 함
    assert!(p1.messages.iter().any(|m| m.content.contains("lore")));
    assert!(p2.messages.iter().any(|m| m.content.contains("lore")));
    assert_eq!(
        crate::service::chat::chat_manager::fixed_prefix_hash(&p1),
        crate::service::chat::chat_manager::fixed_prefix_hash(&p2)
    );
}

#[test]
fn history_trim_cuts_in_steps_so_the_start_stays_put() {
    // 다 들어가면 자르지 않는다
    assert_eq!(history_keep_from(&[10, 10, 10], 30, 25), 0);
    // 메시지 10토큰씩, 예산 100, 자르는 단위 25: 한 턴에 2개씩 늘어도 시작은 단위가 찰 때까지 그대로다
    let starts: Vec<usize> = (11..=20).map(|n| history_keep_from(&vec![10; n], 100, 25)).collect();
    for (i, &k) in starts.iter().enumerate() {
        let n = 11 + i;
        assert!((n - k) * 10 <= 100, "예산 안 ({n}개 중 {k}부터)");
    }
    let changes = starts.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes <= 4, "한 줄씩 밀리지 않는다: {starts:?}");
    // 크게 자르면 아무것도 안 남을 때는 최소로
    assert_eq!(history_keep_from(&[10, 90], 90, 1000), 1);
}

#[test]
fn same_world_info_entries_come_out_in_the_same_order_whatever_order_they_load_in() {
    let entries = vec![
        wi("b", &["sea"], "Sea lore.", false, 0),
        wi("a", &["sea"], "Harbor lore.", false, 0),
        wi("k", &[], "Kingdom lore.", true, 0),
        wi("j", &[], "Jewel lore.", true, 0),
        wi("p", &["sea"], "Pirate lore.", false, 5),
    ];
    let build = |list: Vec<WorldInfoEntry>| {
        let mut c = ctx();
        c.world_info = list;
        PromptManager.build(request(c, "to the sea"), None).unwrap()
    };
    let mut reversed = entries.clone();
    reversed.reverse();
    let p1 = build(entries);
    let p2 = build(reversed);
    let texts = |p: &PromptMessage| p.messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&p1), texts(&p2), "불러온 순서가 달라도 같은 프롬프트");
    let all = texts(&p1).join("\n");
    // 상시(id 순) → 키워드: 우선순위 높은 것 → 같은 우선순위는 id 순
    let pos = |s: &str| all.find(s).unwrap();
    assert!(pos("Jewel lore.") < pos("Kingdom lore."));
    assert!(pos("Pirate lore.") < pos("Harbor lore.") && pos("Harbor lore.") < pos("Sea lore."));
}

#[test]
fn keyword_world_info_never_goes_before_chat_even_if_the_after_slot_does() {
    // SillyTavern 기본처럼 worldInfoAfter가 chatHistory 앞에 있어도 키워드 항목은 대화 뒤로
    let mut c = ctx();
    c.world_info = vec![
        wi("c1", &[], "Constant lore.", true, 1),
        wi("d1", &["dragon"], "Dynamic dragon lore.", false, 1),
    ];
    let pr = preset(
        vec![
            block("main", "system", "Main.", 0),
            block("worldInfoBefore", "system", "", 1),
            block("charDescription", "system", "", 2),
            block("worldInfoAfter", "system", "", 3),
            block("chatHistory", "user", "", 4),
        ],
        json!({}),
    );
    let p = PromptManager.build(request(c, "I see a dragon"), Some(&pr)).unwrap();
    let const_pos = p.messages.iter().position(|m| m.content == "Constant lore.").unwrap();
    let chat_pos = p.messages.iter().position(|m| m.content == "I see a dragon").unwrap();
    let dyn_pos = p.messages.iter().position(|m| m.content.contains("Dynamic dragon lore.")).unwrap();
    assert!(const_pos < chat_pos && chat_pos < dyn_pos);
}
