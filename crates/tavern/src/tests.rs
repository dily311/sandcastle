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
    assert_eq!(f.unanswered(), None);
    let mut prompt = rule("x", "bad");
    prompt.prompt_only = true;
    assert_eq!(
        lint_assistant_response(
            " <think>hi</think>x\r\n\n\nz ",
            &[prompt, rule("x", "ok")],
            &Default::default(),
            false
        )
        .text,
        "ok\n\nz"
    );
}

#[test]
fn reasoning_is_told_from_the_reply() {
    let read = |text: &str| {
        let mut f = StreamingThinkFilter::default();
        // However it is cut, it reads the same.
        let mut seen: String = text
            .chars()
            .map(|c| f.push(c.encode_utf8(&mut [0; 4])))
            .collect();
        seen += &f.finish();
        let mut whole = StreamingThinkFilter::default();
        assert_eq!(whole.push(text) + &whole.finish(), seen);
        (seen, f.unanswered().map(str::to_owned))
    };
    for tag in ["think", "Thinking", "REASONING", "thought"] {
        assert_eq!(
            read(&format!("\n<{tag}>a < b</{tag}>안녕")).0.trim(),
            "안녕"
        );
        let cut = read(&format!("<{tag}>생각하다가 끝"));
        assert_eq!(cut, (String::new(), Some("생각하다가 끝".into())));
        assert_eq!(
            normalize_response(&format!("생각만 하다가</{tag}>\n안녕")),
            "안녕"
        );
    }
    // What someone in the story thinks stays in the story.
    let told = "그가 웃었다. <thought>거짓말이야.</thought>";
    assert_eq!(read(told), (told.into(), None));
    assert_eq!(normalize_response(told), told);
    assert_eq!(
        read("<thin air> and <b>bold</b>").0,
        "<thin air> and <b>bold</b>"
    );
    assert_eq!(normalize_response("only this</think>"), "only this</think>");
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
