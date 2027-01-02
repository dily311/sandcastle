use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
fn png(parts: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], d: &[u8]| {
        b.extend((d.len() as u32).to_be_bytes());
        b.extend(kind);
        b.extend(d);
        b.extend(crc32fast::hash(&b[b.len() - 4 - d.len()..]).to_be_bytes());
    };
    chunk(b"IHDR", &[0; 13]);
    for (k, d) in parts {
        chunk(k, d)
    }
    chunk(b"IEND", b"");
    b
}
#[test]
fn cards_and_security() {
    let card=br#"{"spec":"chara_card_v2","data":{"name":"A","alternate_greetings":["x"],"character_book":{"entries":{"0":{"key":["a"],"content":"hello"}}},"extensions":{"regex_scripts":[{"findRegex":"a"}]}}}"#;
    let t = format!("chara\0{}", STANDARD.encode(card));
    for file in [card.to_vec(), png(&[(b"tEXt", t.as_bytes())])] {
        let c = parse_card(&file).unwrap();
        assert_eq!(c.alternate_greetings, ["x"]);
        assert_eq!(c.regex_scripts.len(), 1);
        assert_eq!(c.character_book.unwrap().entries[0].keys, ["a"]);
    }
    let i = format!(
        "ccv3\0\0\0\0\0{}",
        STANDARD.encode(br#"{"spec":"chara_card_v3","data":{"name":"B"}}"#)
    );
    let mut file = png(&[(b"tEXt", t.as_bytes()), (b"iTXt", i.as_bytes())]);
    assert_eq!(parse_card(&file).unwrap().name, "B");
    file.push(1);
    assert!(parse_card(&file).is_err());
    file.pop();
    file[30] ^= 1;
    assert!(matches!(parse_card(&file), Err(TavernError::InvalidChunk)));
    file[30] ^= 1;
    file.pop();
    assert!(parse_card(&file).is_err());
    for k in [b"iTXt", b"zTXt"] {
        assert!(matches!(
            parse_card(&png(&[(k, b"x\0\x01\0"), (b"tEXt", t.as_bytes())])),
            Err(TavernError::UnsupportedCompressedChunk)
        ));
    }
    let large = format!("chara\0{}", STANDARD.encode(vec![0; 2097153]));
    assert!(matches!(
        parse_card(&png(&[(b"tEXt", large.as_bytes()); 2])),
        Err(TavernError::Limit)
    ));
    assert!(matches!(
        decode_import(&"!".repeat(22 * 1024 * 1024 + 1)),
        Err(TavernError::Limit)
    ));
    assert!(decode_import(&STANDARD.encode(vec![0; 16777217])).is_err());
}
#[test]
fn accepts_legacy_png_card_keywords_and_wrapped_base64() {
    let encoded = STANDARD.encode(br#"{"name":"Legacy","description":"old card"}"#);
    let wrapped = format!("{}\r\n {}", &encoded[..8], &encoded[8..]);
    let text = format!("ChArA\0{wrapped}");
    assert_eq!(
        parse_card(&png(&[(b"tEXt", text.as_bytes())]))
            .unwrap()
            .name,
        "Legacy"
    );
    let text = format!("chara\0{wrapped}");
    assert_eq!(
        parse_card(&png(&[(b"tEXt", text.as_bytes())]))
            .unwrap()
            .name,
        "Legacy"
    );
}
#[test]
fn legacy_cards_can_have_null_optional_fields() {
    let card = parse_card(br#"{"name":"Legacy","description":null,"personality":null,"first_mes":null,"alternate_greetings":null,"tags":null}"#).unwrap();
    assert_eq!(card.name, "Legacy");
    assert!(card.description.is_empty());
    assert!(card.personality.is_empty());
    assert!(card.first_mes.is_empty());
    assert!(card.alternate_greetings.is_empty());
    assert!(card.tags.is_empty());
    assert!(parse_card(br#"{"name":null}"#).is_err());
    assert!(parse_card(br#"{"name":"Legacy","description":42}"#).is_err());
}
#[test]
fn preset_regex_export_replaces_stale_rules_and_honors_deletion() {
    let raw = r#"{"prompts":[],"extensions":{"other":1,"regex_scripts":[{"findRegex":"old","placement":[2]}]}}"#;
    let mut preset = parse_preset(raw.as_bytes()).unwrap();
    preset.regex_scripts[0].find_regex = "edited".into();
    let file = export_preset_value(&preset, raw);
    assert_eq!(file["extensions"]["other"], 1);
    assert_eq!(file["extensions"]["regex_scripts"][0]["placement"][0], 2);
    assert_eq!(
        parse_preset(file.to_string().as_bytes())
            .unwrap()
            .regex_scripts[0]
            .find_regex,
        "edited"
    );
    preset.regex_scripts.clear();
    let empty = export_preset_value(&preset, raw);
    assert!(parse_preset(empty.to_string().as_bytes())
        .unwrap()
        .regex_scripts
        .is_empty());
}

#[test]
fn a_preset_carries_what_it_says_instead_of_the_app() {
    let raw = r#"{"prompts":[],"extensions":{"other":1,"sandcastle":{"utilityPrompts":{"variables":{"on":false},"regenerateReply":{"text":"Shorter."},"broken":3}}}}"#;
    let preset = parse_preset(raw.as_bytes()).unwrap();
    assert_eq!(preset.utility_prompts.len(), 2);
    assert_eq!(preset.utility_prompts["variables"].on, Some(false));

    // The app keeps it as its own, and a file gets it back where others leave it alone.
    let kept = serde_json::to_string(&preset).unwrap();
    let again = parse_preset(kept.as_bytes()).unwrap();
    assert_eq!(again.utility_prompts, preset.utility_prompts);
    let file = export_preset_value(&again, raw);
    assert_eq!(file["extensions"]["other"], 1);
    assert!(file["utilityPrompts"].is_null());
    let back = parse_preset(file.to_string().as_bytes()).unwrap();
    assert_eq!(back.utility_prompts, preset.utility_prompts);

    let plain = parse_preset(br#"{"prompts":[]}"#).unwrap();
    assert!(!serde_json::to_string(&plain)
        .unwrap()
        .contains("utilityPrompts"));
    assert!(
        export_preset_value(&plain, raw)["extensions"]["sandcastle"]["utilityPrompts"].is_null()
    );
}
#[test]
fn assets() {
    let p=parse_preset(br#"{"prompts":[{"identifier":"x","injection_position":"in_chat"}],"prompt_order":[{"order":[{"identifier":"x","enabled":true}]}],"temp_openai":0.4,"openai_max_tokens":65}"#).unwrap();
    assert_eq!(p.prompts[0].injection_position, 1);
    let told = parse_preset(br#"{"prompts":[{"identifier":"x","injection_trigger":["continue","swipe"]},{"identifier":"y","injection_trigger":null}]}"#).unwrap();
    assert_eq!(told.prompts[0].injection_trigger, ["continue", "swipe"]);
    assert!(told.prompts[1].injection_trigger.is_empty());
    let kept = serde_json::to_string(&told).unwrap();
    assert_eq!(
        parse_preset(kept.as_bytes()).unwrap().prompts[0].injection_trigger,
        ["continue", "swipe"]
    );
    assert_eq!(
        export_preset_value(&told, "{}")["prompts"][0]["injection_trigger"],
        serde_json::json!(["continue", "swipe"])
    );
    assert_eq!(p.prompt_order, ["x"]);
    assert_eq!((p.temperature, p.max_tokens), (Some(0.4), Some(65)));
    assert_eq!(
        parse_quick_replies(br#"{"name":"q","qrList":[{"message":"hi"}]}"#)
            .unwrap()
            .entries[0]
            .message,
        "hi"
    );
    assert_eq!(
        parse_lorebook(br#"{"entries":[{"content":"x","disable":true}]}"#)
            .unwrap()
            .entries
            .len(),
        1
    );
}
fn rule(f: &str, r: &str) -> RegexScript {
    parse_regex_scripts(
        serde_json::json!({"findRegex":f,"replaceString":r,"placement":[2]})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
    .remove(0)
}
#[test]
fn bounds() {
    for (f, r, s) in [
        (r"^(a+)+\1$", String::new(), "a".repeat(26) + "b"),
        ("/a/g", "x".repeat(4096), "a".repeat(100)),
        ("/a/g", "".into(), "a".repeat(1025)),
        ("a", "{{char}}".into(), "a".into()),
    ] {
        let o = lint_assistant_response(
            &s,
            &[rule(f, &r)],
            &RegexContext {
                character: &"큰".repeat(1024 * 1024),
                ..Default::default()
            },
            false,
        );
        assert_eq!((o.skipped_rules, o.text), (1, s));
    }
    assert_eq!(
        lint_assistant_response("가", &[rule("/^/g", "x")], &Default::default(), false).text,
        "x가"
    );
}
#[test]
fn split_reasoning() {
    let mut f = StreamingThinkFilter::default();
    assert_eq!(f.push("<th"), "");
    assert_eq!(f.push("ink>secret</thi"), "");
    assert_eq!(f.push("nk>Hello<THINK>hidden"), "Hello");
    assert_eq!(f.finish(), "");
    assert_eq!((f.thought(), f.answers()), ("secret\n\nhidden", true));
    let mut prompt = rule("x", "bad");
    prompt.prompt_only = true;
    assert_eq!(
        lint_assistant_response(
            &normalize_response(" <think>hi</think>x\r\n\n\nz "),
            &[prompt, rule("x", "ok")],
            &Default::default(),
            false
        )
        .text,
        "ok\n\nz"
    );
}

/// The reply and the reasoning, however the text is cut.
fn told_apart(own: Option<(&str, &str)>, text: &str) -> (String, String) {
    let new = || StreamingThinkFilter::with(own.map(|(a, b)| (a.into(), b.into())));
    let read = |pieces: Vec<String>| {
        let (mut f, mut seen) = (new(), String::new());
        for piece in pieces {
            let more = f.push(&piece);
            if f.took_back() {
                seen.clear();
            }
            seen += &more;
        }
        seen += &f.finish();
        assert_eq!(seen, f.answer());
        (seen, f.thought().to_owned())
    };
    let whole = read(vec![text.into()]);
    assert_eq!(read(text.chars().map(String::from).collect()), whole);
    whole
}
#[test]
fn reasoning_is_told_from_the_reply() {
    let read = |text: &str| told_apart(None, text);
    let both = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    for tag in ["think", "Thinking", "REASONING", "thought"] {
        let (reply, thought) = read(&format!("\n<{tag}>a < b</{tag}>안녕"));
        assert_eq!((reply.trim(), thought.as_str()), ("안녕", "a < b"));
        assert_eq!(
            read(&format!("<{tag}>생각하다가 끝")),
            both("", "생각하다가 끝")
        );
        // Without the opening tag.
        let unopened = format!("생각만 하다가</{tag}>안녕");
        assert_eq!(read(&unopened), both("안녕", "생각만 하다가"));
        assert_eq!(normalize_response(&unopened), "안녕");
    }
    // What someone in the story thinks stays in the story.
    let told = "그가 웃었다. <thought>거짓말이야.</thought>";
    assert_eq!(read(told), both(told, ""));
    assert_eq!(normalize_response(told), told);
    // So do tags in code, and anything that only looks like one.
    let code = "이렇게 쓴다.\n```\n<think>a</think>\n```\n끝";
    assert_eq!(read(code), both(code, ""));
    let plain = "<thin air> and <b>bold</b> <<think";
    assert_eq!(read(plain), both(plain, ""));
    assert_eq!(normalize_response("only this</think>"), "only this</think>");
}
#[test]
fn no_part_of_a_tag_is_ever_on_the_screen() {
    let own = Some(("◁생각▷".into(), "◁끝▷".into()));
    let mut f = StreamingThinkFilter::with(own);
    for c in "◁생각▷흠◁끝▷안녕 <think>음</think>하세요".chars() {
        f.push(c.encode_utf8(&mut [0; 4]));
        assert!(!f.answer().contains(['<', '◁', '흠', '음']));
    }
    assert_eq!((f.answer(), f.thought()), ("안녕 하세요", "흠\n\n음"));
}
#[test]
fn a_model_can_have_marks_of_its_own() {
    let own = Some(("◁think▷", "◁/think▷"));
    let both = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        told_apart(own, "◁think▷흠 ◁◁/think▷안녕 ◁"),
        both("안녕 ◁", "흠 ◁")
    );
    assert_eq!(told_apart(own, "흠◁/think▷안녕"), both("안녕", "흠"));
    assert_eq!(told_apart(own, "안녕 ◁think▷"), both("안녕 ◁think▷", ""));
    assert_eq!(told_apart(own, "<think>흠</think>안녕"), both("안녕", "흠"));

    // Reasoning that came apart leaves the tags of the story alone.
    let mut f = StreamingThinkFilter::default();
    f.think("흠");
    f.push("<thought>거짓말이야.</thought> 그가 웃었다.");
    assert_eq!(f.answer(), "<thought>거짓말이야.</thought> 그가 웃었다.");
    assert_eq!(f.thought(), "흠");
}

#[test]
fn runtime_rule_limits() {
    for find in ["/a/q", "/a/gg", "(", "/a/iggi"] {
        assert!(
            parse_regex_scripts(serde_json::json!({"findRegex":find}).to_string().as_bytes())
                .is_err()
        );
    }
    let s = "a".repeat(1024);
    let rules = vec![rule("/a/g", "a"); 9];
    let out = lint_assistant_response(&s, &rules, &Default::default(), false);
    assert_eq!((out.applied_rules, out.skipped_rules), (8, 1));
    let mut macro_rule = rule("/{{user}}/g", "bad");
    macro_rule.substitute_regex = MacroMode::Escaped;
    let ctx = RegexContext {
        user: &"u".repeat(4000000),
        ..Default::default()
    };
    assert_eq!(
        lint_assistant_response("u", &[macro_rule], &ctx, false).skipped_rules,
        1
    );
    let out = lint_assistant_response("안녕", &[rule("/(?=.)/g", "a")], &Default::default(), false);
    assert_eq!(out.text, "a안a녕");
}

#[test]
fn structural_limits_and_validations() {
    let text = format!(
        "chara\0{}",
        STANDARD.encode(br#"{"name":"A","description":"ok"}"#)
    );
    let mut chunks = vec![(b"tEXt", text.as_bytes())];
    chunks.resize(4095, (b"tEXt", b"k\0v"));
    assert!(matches!(parse_card(&png(&chunks)), Err(TavernError::Limit)));
    let mut bytes = png(&chunks[..1]);
    bytes[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(parse_card(&bytes), Err(TavernError::InvalidChunk)));
    assert!(matches!(
        parse_card(&vec![0; MAX_CARD_JSON_BYTES + 1]),
        Err(TavernError::Limit)
    ));
    let mut f = StreamingThinkFilter::default();
    let mut visible = String::new();
    for c in "OK<ThInK>hidden</tHiNk>tail<thi".chars() {
        visible.push_str(&f.push(&c.to_string()));
    }
    visible += &f.finish();
    assert_eq!(visible, "OKtail<thi");
}

#[test]
fn import_compatibility_keeps_original_and_limits_executable_rules() {
    let first = serde_json::json!({"scriptName":null,"findRegex":"hello","replaceString":"world","substituteRegex":true,"minDepth":-1,"trimStrings":null,"placement":[2]});
    let mut rules = vec![
        first.clone(),
        serde_json::json!({"scriptName":"bad format","findRegex":false}),
    ];
    rules.extend(
        (2..=MAX_RULES).map(
            |_| serde_json::json!({"findRegex":"word", "replaceString":"text", "placement":[2]}),
        ),
    );
    let source = serde_json::json!({"name":"Example","description":"Plain text","extensions":{"regex_scripts":rules}});
    let bytes = source.to_string();
    assert!(parse_card(bytes.as_bytes()).is_err());
    let imported = parse_card_import(bytes.as_bytes()).unwrap();
    assert_eq!(
        imported.original_regex.unwrap(),
        source["extensions"]["regex_scripts"]
    );
    assert_eq!(imported.value.regex_scripts.len(), MAX_RULES - 1);
    let normalized = &imported.value.regex_scripts[0];
    assert_eq!(normalized.substitute_regex, MacroMode::Raw);
    assert_eq!(normalized.min_depth, None);
    assert!(normalized.trim_strings.is_empty());
    assert_eq!(imported.warnings.len(), 2);
    assert!(imported.warnings[1].contains("above the 128 rule limit"));
    assert!(parse_regex_scripts(serde_json::to_string(&first).unwrap().as_bytes()).is_err());
}

#[test]
fn preset_import_quarantine_never_reappears_in_normal_export() {
    let rejected = serde_json::json!({"findRegex":"hello", "replaceString":"x".repeat(MAX_REPLACEMENT_BYTES+1), "placement":[2]});
    let source = serde_json::json!({"prompts":[],"extensions":{"regexScripts":[rejected.clone()],"untouched":"value"}});
    let bytes = source.to_string();
    assert!(parse_preset(bytes.as_bytes()).is_err());
    let imported = parse_preset_import(bytes.as_bytes()).unwrap();
    assert_eq!(
        imported.original_regex.unwrap(),
        serde_json::json!([rejected])
    );
    assert_eq!(imported.warnings.len(), 1);
    assert!(imported.value.regex_scripts.is_empty());
    let exported = export_preset_value(&imported.value, &bytes);
    assert!(exported["extensions"].get("regexScripts").is_none());
    assert!(exported["extensions"].get("regex_scripts").is_none());
    assert_eq!(exported["extensions"]["untouched"], "value");
    assert!(parse_preset(exported.to_string().as_bytes())
        .unwrap()
        .regex_scripts
        .is_empty());
}
