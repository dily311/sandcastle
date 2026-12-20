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
 (Wire::Claude,"claude-opus-4-5","data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":4,\"cache_read_input_tokens\":1,\"cache_creation_input_tokens\":1}}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"한국\"}}\n\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":2}}\n\ndata: {\"type\":\"message_stop\"}\n\n"),
 (Wire::Gemini,"gemini-2.5-pro","data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"한국\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":2}}\n\n")];
    for (wire, model, data) in cases {
        for code in [200, 429] {
            let (base, join) = server(code, data.into());
            let client: Box<dyn ProviderAdapter> = match wire {
                Wire::OpenAi => Box::new(OpenAiCompatAdapter::new(&base, Some("TOKEN")).unwrap()),
                Wire::Gemini => {
                    Box::new(GeminiAiStudioAdapter::new_with_test_endpoint(base, "TOKEN"))
                }
                Wire::Claude => Box::new(ClaudeAdapter::new_with_test_endpoint(base, "TOKEN")),
            };
            let mut r = req();
            r.model = model.into();
            let mut out = String::new();
            let result = client
                .stream_generate(&r, &CancellationToken::new(), &mut |s| out.push_str(s))
                .await;
            let sent = join.join().unwrap().to_lowercase();
            assert!(!sent.lines().next().unwrap().contains("token"));
            if wire == Wire::OpenAi {
                assert!(!sent.contains("authorization"))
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
    assert_eq!(
        b["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(b["messages"][1]["role"], "user");
    assert!(b["messages"][1]["content"][0]["cache_control"].is_null());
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
