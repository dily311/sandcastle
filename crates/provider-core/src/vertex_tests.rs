use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

#[test]
fn credentials_validate_before_auth() {
    let mut sa = json!({"project_id":"demo-project","type":"service_account","client_email":"demo@example.com","private_key":"NEVER_PRINT"});
    for base in [
        "https://evil.example",
        "http://localhost",
        "evil.example",
        "a/b",
        "ab:443",
        "US",
        "a",
    ] {
        assert!(matches!(
            VertexCredential::parse(&sa.to_string(), base),
            Err(ProviderError::Validation)
        ));
    }
    let a = VertexCredential::parse(&sa.to_string(), "").unwrap();
    assert_eq!(a.location, "global");
    for wrapper in [
        json!({"serviceAccount":sa,"projectId":"outer-project","location":"us-central1"}),
        json!({"service_account":sa.to_string(),"project_id":"outer-project","location":"us-central1"}),
    ] {
        let b = VertexCredential::parse(&wrapper.to_string(), "").unwrap();
        assert_eq!(b.location, "us-central1");
        assert_eq!(b.project, "outer-project");
    }
    for uri in [
        "http://oauth2.googleapis.com/token",
        "https://evil.example",
        "https://oauth2.googleapis.com/token?x",
    ] {
        sa["token_uri"] = json!(uri);
        let err = VertexCredential::parse(&sa.to_string(), "").err().unwrap();
        assert_eq!(err.to_string(), "PROVIDER_AUTH_FAILED");
        assert!(!format!("{err:?}").contains("NEVER_PRINT"));
    }
}
#[test]
fn effective_price_boundary_and_flat_long_context() {
    let rates = |t, loc| Pricing::resolve("vertex", "gemini-3.8-flash", loc, t).unwrap();
    let early = rates(1798761599999, "global");
    assert_eq!(
        (early.base.input, early.base.cache_read, early.base.output),
        (750000, 75000, 3750000)
    );
    assert_eq!(
        early
            .settle(&Usage {
                input_tokens: 1_000_000,
                cached_tokens: Some(0),
                output_tokens: 0,
                ..Default::default()
            })
            .unwrap(),
        750_000
    );
    assert_eq!(
        early
            .settle(&Usage {
                input_tokens: 1_000_000,
                cached_tokens: Some(1_000_000),
                output_tokens: 1_000_000,
                ..Default::default()
            })
            .unwrap(),
        3_825_000
    );
    let late = rates(1798761600000, "global");
    assert_eq!(
        (late.base.input, late.base.cache_read, late.base.output),
        (1500000, 150000, 7500000)
    );
    assert_eq!(
        rates(1798761600000, "us-east1")
            .settle(&Usage {
                input_tokens: 1_000_000,
                cached_tokens: Some(0),
                output_tokens: 1_000_000,
                ..Default::default()
            })
            .unwrap(),
        9_900_000
    );
    assert_eq!(
        late.settle(&Usage {
            input_tokens: 2,
            cached_tokens: Some(1),
            output_tokens: 1,
            ..Default::default()
        })
        .unwrap(),
        11
    );
    assert!(matches!(
        Pricing::resolve("vertex", "other", "global", 0),
        Err(ProviderError::ModelUnpriced)
    ));
}
const DATA:&str="data: {\"candidates\":[{\"content\":{\"parts\":[{\"thought\":true,\"text\":\"secret\"},{\"text\":\"안녕\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":12,\"candidatesTokenCount\":2,\"thoughtsTokenCount\":5,\"cachedContentTokenCount\":4}}\r\n\r\n";
fn server(
    status: u16,
    body: &'static str,
    stall: bool,
) -> (VertexGeminiAdapter, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let client =
        VertexGeminiAdapter::new_with_test_endpoint(format!("http://{addr}"), "TOKEN".into())
            .unwrap();
    (
        client,
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 8192];
            let n = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            write!(stream,"HTTP/1.1 {status} Mock\r\nLocation: http://{addr}/leak\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()+usize::from(stall)).unwrap();
            let cut = body.find('안').map_or(0, |i| i + 1);
            stream.write_all(&body.as_bytes()[..cut]).unwrap();
            thread::sleep(Duration::from_millis(10));
            let _ = stream.write_all(&body.as_bytes()[cut..]);
            if stall {
                thread::sleep(Duration::from_millis(350));
            }
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_err(), "retried request");
            request
        }),
    )
}
fn request() -> GenerateRequest {
    GenerateRequest {
        model: "gemini-3.8-flash".into(),
        max_output_tokens: 128,
        zones: PromptZones {
            fixed_system: "system".into(),
            dynamic_context: "question".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
#[tokio::test]
async fn split_korean_thoughts_and_usage() {
    let (client, join) = server(200, DATA, false);
    let mut text = String::new();
    let usage = client
        .stream_generate(&request(), &CancellationToken::new(), &mut |s| {
            text.push_str(s.text())
        })
        .await
        .unwrap()
        .unwrap();
    assert!(join
        .join()
        .unwrap()
        .contains(":streamGenerateContent?alt=sse"));
    assert_eq!(text, "안녕");
    assert_eq!(
        (usage.input_tokens, usage.output_tokens, usage.cached_tokens),
        (12, 7, Some(4))
    );
}
#[tokio::test]
async fn no_redirect_retry_or_credential_leak() {
    for status in [400, 401, 403, 404, 429, 500, 302, 200] {
        let (client, join) = server(status, "data: {\"bad\":", false);
        let err = tokio::time::timeout(
            Duration::from_secs(2),
            client.stream_generate(&request(), &CancellationToken::new(), &mut |_| {}),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(!format!("{err:?}").contains("TOKEN"));
        assert_eq!(
            err.billing_certainty,
            if matches!(status, 400 | 401 | 403 | 404) {
                BillingCertainty::DefinitivelyUnbilled
            } else {
                BillingCertainty::Uncertain
            }
        );
        join.join().unwrap();
    }
}
#[tokio::test]
async fn cancellation_drops_stalled_body() {
    let (client, join) = server(200, DATA, true);
    let token = CancellationToken::new();
    let err = tokio::time::timeout(
        Duration::from_millis(250),
        client.stream_generate(&request(), &token, &mut |_| token.cancel()),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(token.is_cancelled());
    assert_eq!(err.billing_certainty, BillingCertainty::Uncertain);
    join.join().unwrap();
}

#[tokio::test]
async fn list_models_on_trusted_path_with_quota_project() {
    let (client, join) = server(
        200,
        r#"{"publisherModels":[{"name":"publishers/google/models/gemini-3.8-flash"}]}"#,
        false,
    );
    let models = client.list_models(&CancellationToken::new()).await.unwrap();
    assert_eq!(models, ["gemini-3.8-flash"]);
    let req = join.join().unwrap().to_lowercase();
    assert!(req.contains("get /v1beta1/publishers/google/models "));
    assert!(req.contains("x-goog-user-project: demo-project"));
}
#[test]
fn merges_turns_and_encodes_generation_options() {
    let mut req = request();
    req.zones.dynamic_context.clear();
    req.zones.zone2_messages = vec![
        Message {
            images: vec![],
            model: false,
            text: "A".into(),
        },
        Message {
            images: vec![],
            model: false,
            text: "B".into(),
        },
        Message {
            images: vec![],
            model: true,
            text: "C".into(),
        },
    ];
    req.temperature_milli = Some(700);
    req.thinking_level = Some("LOW".into());
    let data = body(&req);
    assert_eq!(
        data["contents"],
        json!([{"role":"user","parts":[{"text":"A\n\nB"}]},{"role":"model","parts":[{"text":"C"}]}])
    );
    assert_eq!(
        data["generationConfig"],
        json!({"maxOutputTokens":128,"temperature":0.7,"thinkingConfig":{"thinkingLevel":"LOW"}})
    );
    assert_eq!(data["systemInstruction"]["parts"][0]["text"], "system");
}
#[tokio::test]
async fn premature_eof_is_not_a_completed_response() {
    let (client, join) = server(
        200,
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n",
        false,
    );
    let err = client
        .stream_generate(&request(), &CancellationToken::new(), &mut |_| {})
        .await
        .unwrap_err();
    assert_eq!(err.billing_certainty, BillingCertainty::Uncertain);
    assert_eq!(err.error.to_string(), "PROVIDER_STREAM_ERROR");
    join.join().unwrap();
}

#[test]
fn a_sign_in_that_never_got_through_is_not_a_wrong_key() {
    let offline = std::io::Error::other("no route");
    let lost = gcp_auth::Error::Other("could not connect", Box::new(offline));
    assert!(matches!(sign_in_error(&lost), ProviderError::Unreachable));
    let refused = gcp_auth::Error::Str("invalid grant");
    assert!(matches!(sign_in_error(&refused), ProviderError::Auth));
}
