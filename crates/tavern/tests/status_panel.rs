use serde_json::json;
use tavern::*;

fn state() -> VariableState {
    let panel = json!({"variables":[
        {"key":"hp","kind":"number","min":10,"max":90,"default":50,"aiWrite":true,"maxStep":5},
        {"key":"maxHp","kind":"number","default":50,"aiRead":true},
        {"key":"현재 체력","kind":"number","default":24},
        {"key":"a (and b)","default":"cat"},
        {"key":"android","default":"blue"},
        {"key":"secret","default":"private"},
        {"key":"score","kind":"number","aiWrite":true,"updateMode":"regex_bridge","maxStep":2,"min":1,"max":20},
        {"key":"locked","aiRead":true,"updateMode":"regex_bridge"}
    ]});
    VariableState::new([&parse_status_panel(panel.to_string().as_bytes()).unwrap()])
}
fn render(s: &str) -> RenderedPanelOutput {
    render_panel_with_diagnostics(s, &state(), "캐릭터", "사용자")
}

#[test]
fn event_baseline_and_source_authority() {
    let mut vars = state();
    let bridge = |key: &str, n: &str| BridgeEffect {
        key: key.to_owned(),
        value: json!(n),
    };
    vars.begin_event();
    for key in ["locked", "hp", "new"] {
        assert!(vars.apply_bridge_checked(&bridge(key, "100")).is_none());
    }
    assert!(vars.read(r#"<updateVar>{"set":{"score":3},"add":{"score":1},"bridge":{"score":10}}</updateVar>{{incvar::score}}"#,false).is_empty());
    assert!(vars.apply_bridge_checked(&bridge("score", "NaN")).is_none());
    assert_eq!(
        vars.apply_bridge_checked(&bridge("score", "200"))
            .unwrap()
            .to,
        json!(20)
    );
    for _ in 0..3 {
        vars.read("{{addvar::hp::4}}", false);
        vars.apply_bridge_checked(&bridge("score", "0")).unwrap();
    }
    assert_eq!(vars.get("hp"), Some(json!(55)));
    assert_eq!(vars.get("score"), Some(json!(18)));
    assert_eq!(
        vars.apply_checked(&Change::set("score", json!(-1)), true)
            .unwrap()
            .to,
        json!(1)
    );
    assert_eq!(
        vars.apply_bridge_checked(&bridge("score", "4")).unwrap().to,
        json!(18)
    );
    vars.end_event();
    vars.begin_event();
    assert_eq!(
        vars.apply_bridge_checked(&bridge("score", "4")).unwrap().to,
        json!(16)
    );
    vars.end_event();
    vars.read("{{addvar::hp::15}}{{addvar::hp::15}}", false);
    assert_eq!(vars.get("hp"), Some(json!(60)));
    vars.defs.get_mut("score").unwrap().update_mode = VariableUpdateMode::Native;
    assert!(vars.apply_bridge_checked(&bridge("score", "12")).is_none());
    assert!(vars
        .apply_checked(&Change::add("score", 1.), false)
        .is_some());
}

#[test]
fn prompt_authority_and_sections() {
    let mut vars = state();
    assert_eq!(vars.expand_for_prompt("{{setvar::free::hey}}{{getvar::free}}/{{getvar::secret}}/{{getvar::hp}}/{{getvar::maxHp}}"),"hey//50/50");
    let parts = vars.prompt_sections();
    assert_eq!(parts.native_lines.len(), 2);
    assert_eq!(parts.bridge_lines.len(), 2);
    assert!(parts.native_has_writable);
    vars.defs.remove("hp");
    assert!(!vars.prompt_sections().native_has_writable);
}

#[test]
fn comparisons_and_branching() {
    assert_eq!(render(r#"{{getvar::"현재 체력"}}"#).html, "24");
    assert_eq!(
        render("<style>a{background:url('path){{getvar::secret}}')}</style>{{getvar::hp}}").html,
        "<style>a{background:url('path)')}</style>50"
    );
    for expr in [
        "hp >= maxHp",
        "50 == \"50\"",
        "true == \"TRUE\"",
        "android contains 'lu'",
        "getvar::현재 체력 >= 24 and hp",
        "getvar::\"a (and b)\" == 'cat'",
        "not hp < maxHp",
        "!false && (true || missing)",
        "false or true and true",
        "true || (missing > 1)",
        "getvar::현재 체력 == 24 && android != 'red'",
    ] {
        let out = render(&format!("{{{{#if {expr}}}}}Y{{{{#else}}}}N{{{{/if}}}}"));
        assert_eq!(out.html, "Y", "{expr} {:?}", out.diagnostics);
        assert!(out.diagnostics.is_empty());
    }
    for expr in [
        "missing",
        "missing == missing2",
        "missing == \"\"",
        "\"0\"",
        "'false'",
        "'   '",
        "android contains ''",
        "'a' > 'b'",
        "false && hp",
        "android == blue",
    ] {
        assert_eq!(
            render(&format!("{{{{#if {expr}}}}}Y{{{{else}}}}N{{{{/if}}}}")).html,
            "N",
            "{expr}"
        );
    }
    assert_eq!(render("{{#if false}}a{{#elif false}}b{{else if hp}}c{{#unless missing}}{{user}}{{else}}d{{/unless}}{{#else}}e{{/if}}").html,"c사용자");
}

#[test]
fn syntax_recovery_is_local_and_never_inverts_errors() {
    for s in [
        "{{#unless hp < 4 < 5}}bad{{else}}fallback{{/unless}}",
        "{{#if true}}bad{{else}}bad{{#else}}bad{{/if}}",
        "{{#if false}}bad{{else}}bad{{#elif true}}bad{{/if}}",
        "{{#unless false}}bad{{#elif true}}bad{{/unless}}",
        "{{#if false || (}}bad{{/if}}",
        "{{#if true}}bad{{#elif (}}bad{{/if}}",
    ] {
        let out = render(&format!("a{s}b"));
        assert_eq!(out.html, "ab", "{s}");
        assert_eq!(out.diagnostics[0].severity, PanelDiagnosticSeverity::Error);
    }
    for raw in [
        "{{else}}",
        "{{#elif hp}}",
        "{{/unless}}",
        "{{/if}}",
        "{{#if true}}{{getvar::hp}}{{#if hp}}X{{/if}}",
        "{{#unless false}}{{char}}",
    ] {
        let out = render(&format!("밤{raw}"));
        assert_eq!(out.html, format!("밤{raw}"));
        assert_eq!(out.diagnostics[0].start_byte, 3);
        assert_eq!(out.diagnostics[0].end_byte as usize, 3 + raw.len());
    }
    assert_eq!(render("{{foo}}").html, "{{foo}}");
}

#[test]
fn percent_and_gauge_are_bounded_and_contextual() {
    assert_eq!(
        render("{{percent::hp}}/{{percent::hp::60}}/{{percent::hp::0::200}}").html,
        "50/80/25"
    );
    for args in ["hp::10::10", "hp::bad", "hp::NaN", "secret"] {
        let out = render(&format!("{{{{percent::{args}}}}}"));
        assert_eq!(out.html, "0");
        assert_eq!(
            out.diagnostics[0].severity,
            PanelDiagnosticSeverity::Warning
        );
    }
    for (args, tone, n) in [
        ("hp", "accent", 50),
        ("hp::PINK", "pink", 50),
        ("hp::60", "accent", 80),
        ("hp::60::blue", "blue", 80),
        ("hp::0::200", "accent", 25),
        ("hp::0::200::green", "green", 25),
    ] {
        let out = render(&format!("{{{{gauge::{args}}}}}"));
        assert!(out.html.contains(&format!("data-tone=\"{tone}\"")));
        assert!(out.html.contains(&format!("width:{n}%")));
        assert!(out.diagnostics.is_empty());
    }
    assert!(!render("{{gauge::hp::red\" onclick=\"attack}}")
        .html
        .contains("attack"));
    for s in [
        "<i {{gauge::hp}}>",
        "<i alt='{{gauge::hp}}'>",
        "<style>{{gauge::hp}}</style>",
        "<a href={{gauge::hp}}>",
    ] {
        let out = render(s);
        assert!(!out.html.contains("sc-gauge"));
        assert_eq!(out.diagnostics.len(), 1);
    }
    let all = "{{getvar::secret}}{{char}}{{user}}{{percent::hp}}{{gauge::hp}}{{#if true}}x{{/if}}{{#unless false}}y{{/unless}}";
    for (prefix, suffix) in [
        ("<img SRC = '", "'>"),
        ("<img srcset=", ">"),
        ("<a href=\"", "\">"),
        ("<p style='background:url(", ")'>"),
        ("<style>.x{background:URL( '", "' )}</style>"),
        ("[abc](", ")"),
        ("https://example/", " "),
    ] {
        let out = render(&format!("{prefix}{all}{suffix}{{{{getvar::hp}}}}"));
        assert_eq!(out.html, format!("{prefix}{suffix}50"), "{prefix}");
        assert_eq!(out.diagnostics.len(), 7);
    }
}

#[test]
fn limits_have_exact_boundaries() {
    let nested = |n| format!("{}Y{}", "{{#if true}}".repeat(n), "{{/if}}".repeat(n));
    assert_eq!(render(&nested(MAX_TEMPLATE_DEPTH)).html, "Y");
    assert_eq!(render(&nested(MAX_TEMPLATE_DEPTH + 1)).html, "");
    for n in [MAX_EXPR_DEPTH, MAX_EXPR_DEPTH + 1] {
        for expr in [
            format!("{}true{}", "(".repeat(n), ")".repeat(n)),
            format!("{}true", "!".repeat(n)),
        ] {
            let result = render(&format!("{{{{#if {expr}}}}}Y{{{{/if}}}}"));
            assert_eq!(result.diagnostics.is_empty(), n == MAX_EXPR_DEPTH);
        }
    }
    let expr = format!("!false{}", "||true".repeat(127));
    assert_eq!(render(&format!("{{{{#if {expr}}}}}Y{{{{/if}}}}")).html, "Y");
    assert!(!render(&format!("{{{{#if !{expr}}}}}Y{{{{/if}}}}"))
        .diagnostics
        .is_empty());
    assert!(!render(&"{{x}}".repeat(MAX_TEMPLATE_TOKENS)).truncated);
    assert!(render(&"{{x}}".repeat(MAX_TEMPLATE_TOKENS + 1)).truncated);
    assert!(render(&"a".repeat(MAX_TEMPLATE_BYTES + 1)).truncated);
    let out = render_panel_with_diagnostics(
        "<div>{{user}}{{user}}</div>",
        &state(),
        "",
        &"a".repeat(MAX_RENDERED_PANEL_BYTES / 2),
    );
    assert!(out.truncated && out.html.is_empty() && !out.diagnostics.is_empty());
}
