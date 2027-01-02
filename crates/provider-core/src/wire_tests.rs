use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
#[test]
fn endpoint_rules() {
    for url in [
        "http://127.1",
        "http://0x7f000001",
        "https://localhost",
        "https://127.0.0.1",
        "https://foo.home.arpa",
        "https://foo.internal",
        "https://a.local",
        "https://user@a.test",
        "https://abc",
        "http://a.test",
        "https://a.test/?q=1",
        "https://a.test/#x",
    ] {
        assert!(validate_openai_base_url(url).is_err(), "{url}");
    }
    for addr in [
        "::",
        "::1",
        "fc00::1",
        "fe80::1",
        "ff00::1",
        "2001:db8::1",
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "198.18.1.1",
        "10.0.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "192.0.2.1",
    ] {
        assert!(!global(addr.parse().unwrap()), "{addr}");
    }
    for addr in ["1.1.1.1", "2606:4700:4700::1111"] {
        assert!(global(addr.parse().unwrap()));
    }
    assert_eq!(
        validate_openai_base_url("http://[::1]:123/v1/").unwrap(),
        "http://[::1]:123/v1"
    );
}
fn server(code: u16, data: String) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (
        url,
        thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = [0; 8192];
            let n = conn.read(&mut buf).unwrap();
            let _ = write!(
                conn,
                "HTTP/1.1 {code} Mock\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            );
            let at = data.find('한').map_or(0, |n| n + 1);
            let _ = conn.write_all(&data.as_bytes()[..at]);
            let _ = conn.write_all(&data.as_bytes()[at..]);
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_err());
            String::from_utf8_lossy(&buf[..n]).into_owned()
        }),
    )
}
fn req() -> GenerateRequest {
    GenerateRequest {
        max_output_tokens: 100,
        zones: PromptZones {
            fixed_system: "sys".into(),
            zone1_history: vec![Message {
                images: vec![],
                model: true,
                text: "old".into(),
            }],
            dynamic_context: "today".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
#[tokio::test]
async fn wire_streams() {
    let cases=[
 (Wire::OpenAi,"gpt-5","data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"secret\",\"content\":\"한국\"}}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n"),
 (Wire::NovelAi,"glm-4-6","data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"secret\",\"content\":\"한국\"}}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n"),
 (Wire::Claude,"claude-opus-4-5","data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":4,\"cache_read_input_tokens\":1,\"cache_creation_input_tokens\":1}}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"secret\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"한국\"}}\n\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":2}}\n\ndata: {\"type\":\"message_stop\"}\n\n"),
 (Wire::Gemini,"gemini-2.5-pro","data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"secret\",\"thought\":true},{\"text\":\"한국\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":2}}\n\n")];
    for (wire, model, data) in cases {
        for code in [200, 429] {
            let (base, join) = server(code, data.into());
            let client: Box<dyn ProviderAdapter> = match wire {
                Wire::OpenAi => Box::new(OpenAiCompatAdapter::new(&base, Some("TOKEN")).unwrap()),
                Wire::Gemini => {
                    Box::new(GeminiAiStudioAdapter::new_with_test_endpoint(base, "TOKEN"))
                }
                Wire::Claude => Box::new(ClaudeAdapter::new_with_test_endpoint(base, "TOKEN")),
                Wire::NovelAi => Box::new(NovelAiAdapter::new_with_test_endpoint(base, "TOKEN")),
            };
            let mut r = req();
            r.model = model.into();
            let (mut out, mut thought) = (String::new(), String::new());
            let result = client
                .stream_generate(&r, &CancellationToken::new(), &mut |s| match s {
                    Piece::Text(s) => out.push_str(s),
                    Piece::Thought(s) => thought.push_str(s),
                })
                .await;
            let sent = join.join().unwrap().to_lowercase();
            assert!(!sent.lines().next().unwrap().contains("token"));
            if wire == Wire::OpenAi {
                assert!(!sent.contains("authorization"))
            } else if wire == Wire::NovelAi {
                assert!(sent.contains("authorization: bearer token"))
            } else {
                assert!(sent.contains("key: token"))
            }
            if code == 429 {
                assert_eq!(
                    result.unwrap_err().billing_certainty,
                    BillingCertainty::Uncertain
                );
                continue;
            }
            let u = result.unwrap().unwrap();
            assert_eq!(thought, "secret");
            assert_eq!(
                (u.input_tokens, u.output_tokens, u.input_excludes_cache),
                (4, 2, wire == Wire::Claude)
            );
            assert_eq!(out, "한국");
        }
    }
}
#[test]
fn request_breakpoints() {
    let mut r = req();
    for model in ["gpt-5", "vendor/o3-mini", "o1", "o4-mini"] {
        r.model = model.into();
        assert_eq!(
            openai_body(&r, "api.openai.com")["max_completion_tokens"],
            100
        );
    }
    let b = claude_body(&r);
    assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
    // req() has assistant-only zone1_history, so wire_zone1_history prepends the fixed user anchor
    assert_eq!(b["messages"][0]["role"], "user");
    assert_eq!(b["messages"][0]["content"][0]["text"], "[Story begins]");
    assert!(b["messages"][0]["content"][0]["cache_control"].is_null());
    assert_eq!(b["messages"][1]["role"], "assistant");
    assert_eq!(
        b["messages"][1]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(b["messages"][2]["role"], "user");
    assert!(b["messages"][2]["content"][0]["cache_control"].is_null());
}

#[test]
fn wire_prefix_bytes_stay_identical_when_zone2_trims_under_full_context() {
    let profile = ProviderProfile {
        prices: Default::default(),
        id: "p".into(),
        name: "tight".into(),
        provider_kind: "vertex".into(),
        base_url: "global".into(),
        default_model: "gemini-3.8-flash".into(),
        has_secret: false,
        secret_bound_target: None,
        max_context_tokens: 4_000,
        max_output_tokens: 400,
        enabled: true,
        created_at_ms: 0,
        updated_at_ms: 0,
        api_keys: Vec::new(),
        active_key_id: None,
    };
    let system = format!("Fixed system prompt: {}", "1".repeat(600));
    let history = vec![
        Message {
            images: vec![],
            model: false,
            text: format!("[2025-01-01] User: {}", "2".repeat(500)),
        },
        Message {
            images: vec![],
            model: true,
            text: format!("[2025-01-01] Yuna: {}", "3".repeat(500)),
        },
    ];

    let mut recent = Vec::new();
    let mut baseline_hash = None::<String>;
    let mut baseline_gemini_prefix = None::<(Value, Vec<Value>)>;
    let mut baseline_claude_prefix = None::<(Value, Vec<Value>)>;
    let mut baseline_openai_prefix = None::<Vec<Value>>;
    let mut trimmed_turns = 0usize;

    for turn in 0..6 {
        // Grow Zone 2 recent history well past remaining context budget (~1,900 bytes).
        recent.push(Message {
            images: vec![],
            model: false,
            text: format!("[2025-01-02] User turn {turn}: {}", "4".repeat(450)),
        });
        recent.push(Message {
            images: vec![],
            model: true,
            text: format!("[2025-01-02] Yuna turn {turn}: {}", "5".repeat(450)),
        });
        let raw_recent_len = recent.len();
        let (mut req, diag, _plan, _sel) = PromptZones::assemble(
            PromptInput {
                system: system.clone(),
                dynamic: format!(
                    "Story time: 2025-01-02T00:{turn:02}:00Z\nKeyword lore #{turn}\nMemory:\n"
                ),
                memories: [
                    (Share::Pinned, "[pinned] Harbor oath\n".to_owned()),
                    (
                        Share::ShortTerm,
                        format!("[goal] Turn {turn} active objective\n"),
                    ),
                    (
                        Share::Recalled,
                        format!("[recall] Turn {turn} recalled fact\n"),
                    ),
                ]
                .map(|(share, text)| Remembered {
                    share,
                    order: 0,
                    head: String::new(),
                    day: String::new(),
                    text,
                })
                .into(),
                history: history.clone(),
                recent: recent.clone(),
                input_images: vec![],
                input: format!("Current user input #{turn}: {}", "6".repeat(200)),
                injections: vec![],
            },
            &profile,
            1,
        )
        .unwrap();

        // Confirm total tokens stay within available budget and recent messages were trimmed.
        assert!(
            diag.prefix_tokens + diag.dynamic_tokens
                <= profile.max_context_tokens - profile.max_output_tokens
        );
        if req.zones.zone2_messages.len() < raw_recent_len + 1 {
            trimmed_turns += 1;
        }
        let z1_len = req.zones.zone1_history.len();
        assert_eq!(z1_len, 2);

        // 1) Prefix hash must stay 100% identical across all turns
        match &baseline_hash {
            None => baseline_hash = Some(diag.prefix_hash.clone()),
            Some(expected) => assert_eq!(
                &diag.prefix_hash, expected,
                "prefix_hash drifted on turn {turn}"
            ),
        }

        // 2) Gemini wire body: systemInstruction + contents[..z1_len] byte-for-byte identical
        let g = crate::gemini_wire::body(&req);
        let g_prefix = (
            g["systemInstruction"].clone(),
            g["contents"].as_array().unwrap()[..z1_len].to_vec(),
        );
        match &baseline_gemini_prefix {
            None => baseline_gemini_prefix = Some(g_prefix),
            Some(expected) => assert_eq!(
                &g_prefix, expected,
                "Gemini wire prefix drifted on turn {turn}"
            ),
        }
        // Dynamic context starts a fresh user turn after Zone 1's model turn (never merged into Zone 1)
        assert_eq!(g["contents"][z1_len - 1]["role"], "model");
        assert_eq!(g["contents"][z1_len]["role"], "user");

        // 3) Claude wire body: system + messages[..z1_len] (with ephemeral cache_control) identical
        req.model = "claude-sonnet-4-5".into();
        let c = claude_body(&req);
        assert_eq!(c["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(
            c["messages"][z1_len - 1]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        assert!(c["messages"][z1_len]["content"][0]["cache_control"].is_null());
        let c_prefix = (
            c["system"].clone(),
            c["messages"].as_array().unwrap()[..z1_len].to_vec(),
        );
        match &baseline_claude_prefix {
            None => baseline_claude_prefix = Some(c_prefix),
            Some(expected) => assert_eq!(
                &c_prefix, expected,
                "Claude wire prefix drifted on turn {turn}"
            ),
        }

        // 4) OpenAI wire body: messages[0..=z1_len] (system + zone1_history) identical
        req.model = "gpt-4o".into();
        let o = openai_body(&req, "api.openai.com");
        let o_prefix = o["messages"].as_array().unwrap()[..=z1_len].to_vec();
        match &baseline_openai_prefix {
            None => baseline_openai_prefix = Some(o_prefix),
            Some(expected) => assert_eq!(
                &o_prefix, expected,
                "OpenAI wire prefix drifted on turn {turn}"
            ),
        }
    }
    assert!(
        trimmed_turns >= 4,
        "expected Zone 2 trimming under full context on >=4 turns, saw {trimmed_turns}"
    );
}
#[test]
fn thoughts_are_asked_for_only_where_there_are_some() {
    let asked = |model: &str, show_thoughts| {
        let r = GenerateRequest {
            model: model.into(),
            show_thoughts,
            ..req()
        };
        let gemini = gemini_wire::body(&r)["generationConfig"]["thinkingConfig"].clone();
        (claude_body(&r)["thinking"].clone(), gemini)
    };
    let shown = json!({"type":"adaptive","display":"summarized"});
    assert_eq!(asked("claude-opus-5-6", true).0, shown);
    assert!(asked("claude-opus-5-6", false).0.is_null());
    // It would start to think, and that costs money.
    assert!(asked("claude-opus-4-8", true).0.is_null());
    let included = json!({"includeThoughts":true});
    assert_eq!(asked("gemini-2.5-flash", true).1, included);
    assert_eq!(asked("gemini-3-pro-preview", true).1, included);
    assert!(asked("gemini-2.0-flash", true).1.is_null());
    assert!(asked("gemini-3-pro-preview", false).1.is_null());
}
#[tokio::test]
async fn novelai_request_shape_and_model_fallback() {
    let mut r = req();
    r.model = "glm-4-6".into();
    r.top_k = Some(40);
    let body = novelai_body(&r);
    assert_eq!(
        body["messages"][0],
        json!({"role":"system","content":"sys"})
    );
    assert_eq!(body["top_k"], 40);
    assert_eq!(body["enable_thinking"], false);
    for unsupported in [
        "stream_options",
        "reasoning_effort",
        "max_completion_tokens",
    ] {
        assert!(body.get(unsupported).is_none());
    }
    let (url, join) = server(200, r#"{"object":"list","data":[]}"#.into());
    let adapter = NovelAiAdapter::new_with_test_endpoint(url, "TOKEN");
    let models = adapter
        .list_models(&CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(models, NOVELAI_MODELS);
    join.join().unwrap();
    assert!(NovelAiAdapter::new("https://elsewhere.test", "TOKEN").is_err());
}
#[test]
fn novelai_never_runs_without_a_person() {
    let mut db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(SCHEMA_V1_SQL).unwrap();
    db.execute_batch(MODEL_PRICES_SQL).unwrap();
    db.execute_batch(
        "INSERT INTO provider_profiles VALUES('n','N','novelai','','glm-4-6',NULL,8000,500,1,0,0);",
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    let reserve = |kind: &str| BudgetLedger::reserve(&tx, "n", kind, kind, 0, chrono::Utc::now());
    for kind in ["memory_extract", "memory_compress", "proactive_contact"] {
        assert!(matches!(reserve(kind), Err(ProviderError::ManualOnly)));
    }
    reserve("main_generate").unwrap();
}
#[tokio::test]
async fn caps_and_listing() {
    for data in [
        "x".repeat(MAX_SSE_FRAME_BYTES + 1),
        ": ping\n\n".repeat(MAX_STREAM_TOTAL_BYTES / 8 + 1),
    ] {
        let mut s = Sse::default();
        assert!(s.push(Wire::OpenAi, data.as_bytes(), &mut |_| {}).is_err());
    }
    for large in [true, false] {
        let (url, join) = server(
            200,
            if large {
                " ".repeat(MAX_MODELS_BODY_BYTES + 1)
            } else {
                r#"{"data":[{"id":"z"},{"id":"a"}]}"#.into()
            },
        );
        let result = OpenAiCompatAdapter::new(&url, Some("TOKEN"))
            .unwrap()
            .list_models(&CancellationToken::new())
            .await;
        if large {
            assert!(result.is_err())
        } else {
            assert_eq!(result.unwrap(), ["a", "z"])
        }
        assert!(!join
            .join()
            .unwrap()
            .to_lowercase()
            .contains("authorization"));
    }
}

#[tokio::test]
async fn trusted_lists_and_no_production_override() {
    assert!(ClaudeAdapter::new("https://host.test", "TOKEN").is_err());
    assert!(GeminiAiStudioAdapter::new("https://host.test", "TOKEN").is_err());
    let (url,join)=server(200,r#"{"models":[{"name":"models/a","supportedGenerationMethods":["generateContent"]},{"name":"models/b","supportedGenerationMethods":["embedContent"]}]}"#.into());
    let a = GeminiAiStudioAdapter::new_with_test_endpoint(url, "TOKEN");
    assert_eq!(
        a.list_models(&CancellationToken::new()).await.unwrap(),
        ["a"]
    );
    let sent = join.join().unwrap().to_lowercase();
    assert!(sent.contains("get /v1beta/models?pagesize=1000 "));
    assert!(sent.contains("x-goog-api-key: token"));
    let (url, join) = server(200, r#"{"data":[{"id":"z"},{"id":"a"}]}"#.into());
    let a = ClaudeAdapter::new_with_test_endpoint(url, "TOKEN");
    assert_eq!(
        a.list_models(&CancellationToken::new()).await.unwrap(),
        ["a", "z"]
    );
    let sent = join.join().unwrap().to_lowercase();
    assert!(sent.contains("get /v1/models "));
    assert!(sent.contains("anthropic-version: 2023-06-01"));
}

#[test]
fn leading_assistant_zone1_wire_starts_with_user_for_all_providers() {
    let profile = ProviderProfile {
        prices: Default::default(),
        id: "p-asst".into(),
        name: "Leading Assistant Test".into(),
        provider_kind: "claude".into(),
        base_url: String::new(),
        default_model: "claude-sonnet-4-5".into(),
        has_secret: false,
        secret_bound_target: None,
        max_context_tokens: 2_000,
        max_output_tokens: 200,
        enabled: true,
        created_at_ms: 0,
        updated_at_ms: 0,
        api_keys: Vec::new(),
        active_key_id: None,
    };

    // Case 1: Assistant-only greeting/monologue frozen into Zone 1
    // Case 2: User/assistant history where 60% cap cuts right before an assistant message
    let cases = vec![
        (
            "assistant_only",
            vec![
                Message {
                    images: vec![],
                    model: true,
                    text: "[2026-01-01] Yuna: Welcome to Port Aurelia.".into(),
                },
                Message {
                    images: vec![],
                    model: true,
                    text: "[2026-01-01] Yuna: The lanterns are lit.".into(),
                },
            ],
        ),
        (
            "odd_cap_truncation",
            vec![
                Message {
                    images: vec![],
                    model: false,
                    text: format!("User 1: {}", "4".repeat(800)),
                },
                Message {
                    images: vec![],
                    model: true,
                    text: "Yuna 1: Short reply.".into(),
                },
                Message {
                    images: vec![],
                    model: false,
                    text: format!("User 2: {}", "4".repeat(500)),
                },
                Message {
                    images: vec![],
                    model: true,
                    text: "Yuna 2: Another short reply.".into(),
                },
            ],
        ),
    ];

    for (label, history) in cases {
        let mut baseline_hash = None::<String>;
        for turn in 0..3 {
            let (mut req, diag, _, _) = PromptZones::assemble(
                PromptInput {
                    system: "Fixed system prompt.".into(),
                    dynamic: format!("Story time: 2026-01-02T00:{turn:02}:00Z\nMemory:\n"),
                    memories: vec![],
                    history: history.clone(),
                    recent: vec![Message {
                        images: vec![],
                        model: true,
                        text: format!("Recent turn {turn}"),
                    }],
                    input_images: vec![],
                    input: "Continue the story.".into(),
                    injections: vec![],
                },
                &profile,
                1,
            )
            .unwrap();
            let z1 = &req.zones.zone1_history;
            assert!(!z1.is_empty(), "{label}: expected non-empty zone1_history");
            assert!(
                z1.last().unwrap().model,
                "{label}: zone1_history must end on assistant role"
            );

            let wire_z1 = wire_zone1_history(&req.zones);
            assert!(
                !wire_z1[0].model,
                "{label}: wire zone1_history[0] must be user role"
            );
            assert_eq!(
                wire_z1[0].text, "[Story begins]",
                "{label}: expected fixed synthetic user anchor"
            );
            assert!(
                wire_z1.last().unwrap().model,
                "{label}: wire zone1_history must end on assistant role"
            );

            if let Some(h) = &baseline_hash {
                assert_eq!(
                    h, &diag.prefix_hash,
                    "{label}: prefix_hash drifted on turn {turn}"
                );
            } else {
                baseline_hash = Some(diag.prefix_hash.clone());
            }

            let z1_len = wire_z1.len();
            // Claude wire: messages[0] MUST be "user", last Zone 1 msg has ephemeral cache breakpoint
            let c = claude_body(&req);
            assert_eq!(
                c["messages"][0]["role"], "user",
                "{label}: Claude messages[0] must be user"
            );
            assert_eq!(c["messages"][z1_len - 1]["role"], "assistant");
            assert_eq!(
                c["messages"][z1_len - 1]["content"][0]["cache_control"]["type"],
                "ephemeral"
            );
            assert_eq!(c["messages"][z1_len]["role"], "user");

            // Gemini wire: contents[0] MUST be "user"
            req.model = "gemini-4-neon".into();
            let g = crate::gemini_wire::body(&req);
            assert_eq!(
                g["contents"][0]["role"], "user",
                "{label}: Gemini contents[0] must be user"
            );
            assert_eq!(g["contents"][z1_len - 1]["role"], "model");
            assert_eq!(g["contents"][z1_len]["role"], "user");

            // OpenAI wire: messages[0] is system, messages[1] MUST be "user"
            req.model = "gpt-4o".into();
            let o = openai_body(&req, "api.openai.com");
            assert_eq!(o["messages"][0]["role"], "system");
            assert_eq!(
                o["messages"][1]["role"], "user",
                "{label}: OpenAI messages[1] must be user"
            );
            assert_eq!(o["messages"][z1_len]["role"], "assistant");
        }
    }
}

#[tokio::test]
#[ignore = "live Gemini 4 family implicit caching diagnostic (AI Studio + Vertex AI)"]
async fn live_gemini4_implicit_caching_probe() {
    fn build_lore(chapters: usize) -> String {
        let mut s = String::from(
            "The Obsidian Citadel of Veyra stands atop a volcanic caldera with twelve concentric archives. ",
        );
        for i in 1..=chapters {
            s.push_str(&format!(
                "Chronicle {i:03}: Archivist Sera recorded basalt fissure #{i}, obsidian mirror angle, geothermal vent pressure, brass astrolabe alignment, courier pigeon timestamps, and guild treasury ledger checksums across ward {i}. "
            ));
        }
        s
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_probe(
        label: &str,
        url: &str,
        api_key: Option<&str>,
        bearer: Option<&str>,
        provider_kind: &str,
        model: &str,
        chapters: usize,
        turns: usize,
        max_ctx: u32,
        leading_assistant_only: bool,
    ) {
        let client = builder().build().unwrap();
        let profile = ProviderProfile {
            prices: Default::default(),
            id: "probe".into(),
            name: label.into(),
            provider_kind: provider_kind.into(),
            base_url: if provider_kind == "vertex" {
                "global".into()
            } else {
                String::new()
            },
            default_model: model.into(),
            has_secret: false,
            secret_bound_target: None,
            max_context_tokens: max_ctx,
            max_output_tokens: 256,
            enabled: true,
            created_at_ms: 0,
            updated_at_ms: 0,
            api_keys: Vec::new(),
            active_key_id: None,
        };
        let system = build_lore(chapters);
        let history = if leading_assistant_only {
            vec![Message { images: vec![],
                model: true,
                text: "[2026-01-01] Sera: Welcome to the Obsidian Citadel. The caldera vents are calm today.".into(),
            }]
        } else {
            vec![
                Message { images: vec![],
                    model: false,
                    text: "[2026-01-01] User: Sera, open Chronicle 001 and check the basalt mirror alignment.".into(),
                },
                Message { images: vec![],
                    model: true,
                    text: "[2026-01-01] Sera: Chronicle 001 is open. All twelve concentric archives report nominal readings.".into(),
                },
            ]
        };

        let mut recent = Vec::new();
        for idx in 1..=6 {
            recent.push(Message {
                images: vec![],
                model: idx % 2 == 0,
                text: format!(
                    "[2026-01-02] {}: Patrol log #{idx} across caldera ward {idx}. {}",
                    if idx % 2 == 0 { "Sera" } else { "User" },
                    "Caldera telemetry verified. ".repeat(60)
                ),
            });
        }

        let mut first_hash = None::<String>;
        for turn in 1..=turns {
            recent.push(Message {
                images: vec![],
                model: false,
                text: format!(
                    "[2026-01-02] User: Patrol update {turn} for ward {turn}. {}",
                    "Extra live turn payload. ".repeat(40)
                ),
            });
            let raw_recent = recent.len();
            let (mut req, diag, _, _) = PromptZones::assemble(
                PromptInput {
                    system: system.clone(),
                    dynamic: format!("Story time: 2026-01-02T01:{turn:02}:00Z\nMemory:\n"),
                    memories: vec![],
                    history: history.clone(),
                    recent: recent.clone(),
                    input_images: vec![],
                    input: format!(
                        "Turn {turn}: Reply in one short sentence confirming ward {turn} status."
                    ),
                    injections: vec![],
                },
                &profile,
                1,
            )
            .unwrap();
            req.temperature_milli = Some(100);
            req.thinking_level = Some("low".into());
            let trimmed = req.zones.zone2_messages.len() < raw_recent + 1;
            if let Some(h) = &first_hash {
                assert_eq!(
                    h, &diag.prefix_hash,
                    "{label} prefix_hash drifted on turn {turn}"
                );
            } else {
                first_hash = Some(diag.prefix_hash.clone());
            }

            let mut req_builder = client.post(url).json(&crate::gemini_wire::body(&req));
            if let Some(k) = api_key {
                req_builder = req_builder.header("x-goog-api-key", k);
            }
            if let Some(b) = bearer {
                req_builder = req_builder.bearer_auth(b);
            }
            let resp = match req_builder.send().await {
                Ok(r) => r,
                Err(e) => {
                    println!("[GEMINI4 PROBE] {label} turn={turn} SEND_ERR={e}");
                    return;
                }
            };
            let status = resp.status();
            let raw_body = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                println!(
                    "[GEMINI4 PROBE] {label} turn={turn} HTTP={} body={}",
                    status.as_u16(),
                    raw_body.chars().take(300).collect::<String>()
                );
                return;
            }
            let mut sse = Sse::default();
            let mut reply = String::new();
            let mut parsed_err = None;
            if let Err(e) = sse.push(Wire::Gemini, raw_body.as_bytes(), &mut |chunk| {
                reply.push_str(chunk.text());
            }) {
                parsed_err = Some(e);
            }
            let usage = sse.usage(Wire::Gemini);
            let raw_usage: Option<String> = raw_body
                .lines()
                .rev()
                .find(|l| l.contains("usageMetadata"))
                .map(|l| l.chars().take(350).collect());
            println!(
                "[GEMINI4 PROBE] {label} turn={turn} trimmed={trimmed} prefix_bytes={} usage={usage:?} err={parsed_err:?} hash={}.. reply_len={} raw_usage={raw_usage:?}",
                diag.prefix_tokens,
                &diag.prefix_hash[..10],
                reply.len()
            );
            recent.push(Message {
                images: vec![],
                model: true,
                text: format!("[2026-01-02] Sera: {}", reply.trim()),
            });
            tokio::time::sleep(Duration::from_secs(6)).await;
        }
    }

    if let Ok(path) = std::env::var("GOOGLE_APPLICATION_CREDENTIALS") {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                if let Some(project) = val.get("project_id").and_then(Value::as_str) {
                    if let Ok(sa) = gcp_auth::CustomServiceAccount::from_json(&raw) {
                        use gcp_auth::TokenProvider;
                        if let Ok(tok) = sa
                            .token(&["https://www.googleapis.com/auth/cloud-platform"])
                            .await
                        {
                            let bearer = tok.as_str();
                            let vurl = |loc: &str, m: &str| {
                                let host = if loc == "global" {
                                    "https://aiplatform.googleapis.com".to_owned()
                                } else {
                                    format!("https://{loc}-aiplatform.googleapis.com")
                                };
                                format!(
                                    "{host}/v1/projects/{project}/locations/{loc}/publishers/google/models/{m}:streamGenerateContent?alt=sse"
                                )
                            };
                            // 1) Gentle paced 5-turn test on vertex global gemini-4-neon (~5.5k tokens, > 4096 floor)
                            run_probe(
                                "vertex/global/gemini-4-neon/large(~5.5k)",
                                &vurl("global", "gemini-4-neon"),
                                None,
                                Some(bearer),
                                "vertex",
                                "gemini-4-neon",
                                110,
                                5,
                                34_000,
                                false,
                            )
                            .await;
                            // 2) Test leading-assistant turn on vertex global gemini-4-neon
                            run_probe(
                                "vertex/global/gemini-4-neon/leading-asst",
                                &vurl("global", "gemini-4-neon"),
                                None,
                                Some(bearer),
                                "vertex",
                                "gemini-4-neon",
                                10,
                                1,
                                24_000,
                                true,
                            )
                            .await;
                            // 3) Check gemini-4-hydrogen & gemini-helium on global (1 turn check if capacity open, 4 turns if 200)
                            run_probe(
                                "vertex/global/gemini-4-hydrogen/large(~5.5k)",
                                &vurl("global", "gemini-4-hydrogen"),
                                None,
                                Some(bearer),
                                "vertex",
                                "gemini-4-hydrogen",
                                110,
                                4,
                                34_000,
                                false,
                            )
                            .await;
                            run_probe(
                                "vertex/global/gemini-helium/large(~5.5k)",
                                &vurl("global", "gemini-helium"),
                                None,
                                Some(bearer),
                                "vertex",
                                "gemini-helium",
                                110,
                                4,
                                34_000,
                                false,
                            )
                            .await;
                        }
                    }
                }
            }
        }
    }
    if let Ok(key) = std::env::var("GEMINI_API_KEY") {
        if !key.is_empty() {
            let surl =
                |m: &str| format!("{STUDIO}/v1beta/models/{m}:streamGenerateContent?alt=sse");
            run_probe(
                "studio/gemini-helium/large(~5.5k)",
                &surl("gemini-helium"),
                Some(&key),
                None,
                "gemini",
                "gemini-helium",
                110,
                4,
                34_000,
                false,
            )
            .await;
            run_probe(
                "studio/gemini-4-hydrogen/large(~5.5k)",
                &surl("gemini-4-hydrogen"),
                Some(&key),
                None,
                "gemini",
                "gemini-4-hydrogen",
                110,
                4,
                34_000,
                false,
            )
            .await;
        }
    }
}

#[test]
fn new_claude_models_get_effort_instead_of_sampling() {
    let request = |model: &str| GenerateRequest {
        model: model.into(),
        max_output_tokens: 10,
        temperature_milli: Some(700),
        top_p: Some(0.5),
        thinking_level: Some("low".into()),
        ..Default::default()
    };
    for model in ["claude-sonnet-5-6", "claude-opus-4-7", "claude-fable-6"] {
        let body = claude_body(&request(model));
        assert!(
            body["temperature"].is_null() && body["top_p"].is_null(),
            "{model}"
        );
        assert_eq!(body["output_config"]["effort"], "low");
    }
    for model in [
        "claude-haiku-4-5-20251001",
        "claude-opus-4-20250514",
        "claude-3-haiku",
    ] {
        let body = claude_body(&request(model));
        assert_eq!(body["temperature"], 0.7, "{model}");
        assert!(body["output_config"].is_null());
    }
}

#[test]
fn claude_prices_follow_the_model_name() {
    let price = |model: &str| Pricing::resolve("claude", model, "", 0).map(|p| p.base.input);
    assert_eq!(price("claude-opus-5-6").unwrap(), 4_000_000);
    assert_eq!(price("claude-haiku-4-5-20251001").unwrap(), 1_000_000);
    assert_eq!(price("claude-sonnet-5-6-20261101").unwrap(), 2_000_000);
    assert!(price("claude-sonnet-9").is_err());
}

#[test]
fn pictures_go_with_the_words_they_came_with() {
    let picture = Picture {
        sha256: "a".into(),
        mime_type: "image/webp".into(),
        data: "QUJD".into(),
    };
    let look = Message {
        model: false,
        text: "look".into(),
        images: vec![picture],
    };
    let counter = TokenCounter::new("fake", "");
    assert!(look.tokens(counter) > PICTURE_TOKENS);
    let req = GenerateRequest {
        zones: PromptZones {
            dynamic_context: "now".into(),
            zone2_messages: vec![look],
            ..Default::default()
        },
        model: "m".into(),
        ..Default::default()
    };
    let last = |body: Value, key: &str| body[key].as_array().unwrap().last().unwrap().clone();
    let gemini = last(crate::gemini_wire::body(&req), "contents");
    assert_eq!(
        gemini["parts"][0]["inlineData"],
        json!({"mimeType":"image/webp","data":"QUJD"})
    );
    assert_eq!(gemini["parts"][1]["text"], "now\n\nlook");
    let openai = last(openai_body(&req, "x"), "messages");
    assert_eq!(openai["content"][0]["text"], "now\n\nlook");
    assert_eq!(
        openai["content"][1]["image_url"]["url"],
        "data:image/webp;base64,QUJD"
    );
    let claude = last(claude_body(&req), "messages");
    assert_eq!(
        claude["content"][0]["source"],
        json!({"type":"base64","media_type":"image/webp","data":"QUJD"})
    );
    assert_eq!(claude["content"][1]["text"], "now\n\nlook");
    assert_eq!(
        last(novelai_body(&req), "messages")["content"],
        "now\n\nlook"
    );
}
