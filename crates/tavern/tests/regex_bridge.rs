use serde_json::{json, Value};
use tavern::*;

fn script(pattern: &str, repl: &str) -> RegexScript {
    RegexScript {
        find_regex: pattern.into(),
        replace_string: repl.into(),
        markdown_only: true,
        placement: vec![RegexPlacement::AiOutput],
        ..Default::default()
    }
}

fn sample() -> Value {
    json!({"conversionId":"id","conversionFingerprint":"hash","variables":[
        {"key":"hp","kind":"number","aiWrite":true,"updateMode":"regex_bridge"},
        {"key":"flag","kind":"boolean","aiWrite":true,"updateMode":"regex_bridge"}],
        "bridges":[{"id":"x","findRegex":r"/HP:([^\s,]+)(?:,(true|false))?/gi","trimStrings":["%"],
            "captures":[{"groupIndex":1,"key":"hp"},{"groupIndex":2,"key":"flag"}]}]})
}
fn parse(v: &Value) -> StatusPanel {
    parse_status_panel(v.to_string().as_bytes()).unwrap()
}

#[test]
fn bridge_validation_and_legacy_defaults() {
    let mut v = sample();
    let panel = parse(&v);
    assert!(panel.bridges[0].strip_match);
    assert_eq!(panel, parse(&serde_json::to_value(&panel).unwrap()));
    assert_eq!(
        parse(&json!({"variables":[{"key":"old"}]})).variables[0].update_mode,
        VariableUpdateMode::Native
    );
    let bad = |v: &Value| assert!(parse_status_panel(v.to_string().as_bytes()).is_err(), "{v}");
    for (path, value) in [
        ("/bridges/0/findRegex", json!("(")),
        ("/bridges/0/findRegex", json!("/(x)/gg")),
        ("/bridges/0/trimStrings", json!(vec!["x"; 17])),
        ("/bridges/0/trimStrings", json!(["밤".repeat(43)])),
        ("/bridges/0/captures/0/key", json!("unknown")),
        ("/bridges/0/captures/0/groupIndex", json!(0)),
        ("/bridges/0/captures/0/groupIndex", json!(3)),
        ("/variables/0/aiWrite", json!(false)),
        ("/variables/0/updateMode", json!("native")),
        ("/bridges", json!(vec![v["bridges"][0].clone(); 17])),
    ] {
        let mut invalid = v.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        bad(&invalid);
    }
    v["bridges"][0]["substituteRegex"] = json!("raw");
    bad(&v);
}

#[test]
fn matches_are_atomic_ordered_and_preserve_hidden_spans() {
    let panel = parse(&sample());
    let mut defs = VariableState::new([&panel]).defs;
    let run = |body: &str, count| {
        apply_regex_bridges(body, &panel.bridges, &defs, &RegexContext::default(), count)
    };
    let status = "HP:25%,false";
    assert_eq!(run(status, 0).clean_body, status);
    assert_eq!(run(status, 0).effects.len(), 2);
    let wrapped = "<p> HP:25%,false </p><note>hidden</note>";
    assert_eq!(run(wrapped, 0).clean_body, wrapped);
    assert_eq!(run(wrapped, 0).effects.len(), 2);
    let input = "a HP:25%,false b hp:30 c HP:no";
    let result = run(input, 0);
    assert_eq!(result.clean_body, "a  b  c HP:no");
    assert_eq!(
        serde_json::to_value(result.effects).unwrap(),
        json!([{"key":"flag","value":false},{"key":"hp","value":30}])
    );
    assert_eq!(run(input, 99).clean_body, "a HP:25%,false b  c HP:no");
    assert_eq!(run(input, 100).clean_body, input);
    assert!(run(input, 101).effects.is_empty());
    for tag in [
        "updateVar",
        "note",
        "recall",
        "think",
        "thought",
        "reasoning",
        "sms",
        "letter",
    ] {
        let private = format!("<{tag}> HP:1 </{tag}>");
        assert_eq!(run(&private, 0).effects, vec![]);
        assert_eq!(
            run(&format!("{private} HP:2"), 0).clean_body,
            format!("{private} HP:2")
        );
        assert!(run(&format!("<{tag}> HP:1 "), 0).effects.is_empty());
    }
    let hidden = "{{setvar::x:: HP:1 }}";
    assert_eq!(
        run(&format!("{hidden} ok HP:4"), 0).clean_body,
        format!("{hidden} ok ")
    );
    assert!(run(hidden, 0).effects.is_empty());
    let preview =
        preview_bridge_on_sample(input, &panel.bridges[0], &defs, &RegexContext::default());
    assert_eq!(preview.clean_body, result.clean_body);
    assert_eq!(&input[preview.removed_spans[0].clone()], status);
    defs.get_mut("hp").unwrap().update_mode = VariableUpdateMode::Native;
    defs.get_mut("flag").unwrap().ai_write = false;
    let rejected = apply_regex_bridges(input, &panel.bridges, &defs, &RegexContext::default(), 0);
    assert!(rejected.effects.is_empty());
    assert_eq!(rejected.clean_body, input);
}

#[test]
fn depth_non_global_and_macro_expansion() {
    let mut panel = parse(&sample());
    let defs = VariableState::new([&panel]).defs;
    let rule = &mut panel.bridges[0];
    rule.find_regex = r"/{{char}}:(\d+)(true)?/i".into();
    rule.substitute_regex = MacroMode::Escaped;
    rule.min_depth = Some(2);
    rule.max_depth = Some(2);
    let input = "<think>[a]:1</think> [A]:2 [a]:3";
    let ctx = RegexContext {
        character: "[a]",
        user: "",
        depth: 2,
    };
    assert_eq!(
        preview_bridge_on_sample(input, rule, &defs, &ctx).clean_body,
        "<think>[a]:1</think>  [a]:3"
    );
    rule.strip_match = false;
    let result = preview_bridge_on_sample(input, rule, &defs, &ctx);
    assert_eq!(result.clean_body, input);
    assert_eq!(result.effects[0].value, 2);
    for depth in [1, 3] {
        assert!(
            preview_bridge_on_sample(input, rule, &defs, &RegexContext { depth, ..ctx })
                .effects
                .is_empty()
        );
    }
}

#[test]
fn analyzer_uses_compiler_groups_and_runtime_tokens() {
    let ctx = RegexContext::default();
    let r = script(
        r"/(?:x)(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)/i",
        "$10:$01:$1:$$1:$$:$99",
    );
    let input = "xabcdefghij";
    let expected = RegexProcessor(std::slice::from_ref(&r))
        .apply(
            input,
            RegexPlacement::AiOutput,
            RegexTarget::Display,
            &ctx,
            false,
        )
        .text;
    assert_eq!(expected, "j:a:a:$1:$:");
    let analysis = analyze_regex_script(&r, &ctx);
    assert!(analysis
        .warnings
        .contains(&RegexBridgeWarning::OutOfRangeCapture));
    let panel = analysis.panel;
    assert_eq!(panel.variables.len(), 10);
    let mut vars = VariableState::new([&panel]);
    for effect in preview_bridge_on_sample(input, &panel.bridges[0], &vars.defs, &ctx).effects {
        vars.apply_bridge_checked(&effect).unwrap();
    }
    assert_eq!(render_panel(&panel.template, &vars, "", ""), expected);
    let whole = script("(a)", "$0 $1");
    assert_eq!(
        RegexProcessor(std::slice::from_ref(&whole))
            .apply(
                "a",
                RegexPlacement::AiOutput,
                RegexTarget::Display,
                &ctx,
                false
            )
            .text,
        "a a"
    );
    let analysis = analyze_regex_script(&whole, &ctx);
    assert!(analysis
        .warnings
        .contains(&RegexBridgeWarning::WholeMatchRef));
    assert_eq!(analysis.eligibility, RegexBridgeEligibility::TemplateOnly);
    assert!(analysis.panel.bridges.is_empty());
    assert_eq!(
        analysis.panel.template,
        "{{getvar::whole_match}} {{getvar::group_1}}"
    );
}

#[test]
fn analyzer_hints_warnings_and_eligibility() {
    use RegexBridgeEligibility::*;
    use RegexBridgeWarning::*;
    let ctx = RegexContext::default();
    let good = script(
        r"/HP:\s*(?<health>\d+)\/100 (?<open>true|false) Mood:(.*)/g",
        "$1 $2 $3",
    );
    let a = analyze_regex_script(&good, &ctx);
    assert_eq!(a.eligibility, Automatic);
    let defs = VariableState::new([&a.panel]).defs;
    assert_eq!(defs["health"].kind, VariableKind::Number);
    assert_eq!(
        (defs["health"].min, defs["health"].max),
        (Some(0.), Some(100.))
    );
    assert_eq!(defs["open"].kind, VariableKind::Boolean);
    assert_eq!(defs["Mood"].kind, VariableKind::Text);
    assert!(analyze_regex_script_with_defs(&good, &ctx, &defs)
        .warnings
        .contains(&ExistingKeyCollision));
    assert_eq!(
        analyze_regex_script(&script("(", "$1"), &ctx).eligibility,
        Unsupported
    );
    let none = analyze_regex_script(&script("x", "x"), &ctx);
    assert_eq!(none.eligibility, TemplateOnly);
    assert!(none.warnings.contains(&NoCapturesFound));
    let mut unsafe_script = script(
        "(abc)",
        r#"<script>alert(1)</script><p onclick="alert(2)">$1 {{random}}</p>"#,
    );
    unsafe_script.prompt_only = true;
    let review = analyze_regex_script(&unsafe_script, &ctx);
    assert_eq!(review.eligibility, ReviewRequired);
    assert!(!review.panel.template.contains("alert"));
    for warning in [
        PromptOverlapHint,
        UnsupportedCbs,
        StrippedScript,
        InlineEventHandler,
    ] {
        assert!(review.warnings.contains(&warning));
    }
    unsafe_script.substitute_regex = MacroMode::Raw;
    let raw = analyze_regex_script(&unsafe_script, &ctx);
    assert_eq!(raw.eligibility, TemplateOnly);
    assert!(raw.panel.bridges.is_empty() && raw.warnings.contains(&MacroModeRaw));
}
