//! Anthropic Messages API (`/messages`)
use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde_json::{json, Map, Value};

use crate::{
    adapter::{ensure_success, load_image, net_err, parse_err, split_system, sse::read_sse, AiProvider, Generation, OnDelta, ProviderCall},
    error::{AppError, ErrorCode, Result},
    models::ai_service::PromptMessage,
};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u32 = 1024;

pub struct ClaudeClient;

fn mark_history_breakpoint(messages: &mut [Value]) {
    let n = messages.len();
    if n < 2 {
        return;
    }
    let m = &mut messages[n - 2];
    let mut blocks = match m["content"].take() {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(a) => a,
        other => {
            m["content"] = other;
            return;
        }
    };
    if let Some(last) = blocks.last_mut() {
        last["cache_control"] = json!({ "type": "ephemeral" });
    }
    m["content"] = Value::Array(blocks);
}

impl ClaudeClient {
    fn auth(req: RequestBuilder, call: &ProviderCall<'_>) -> RequestBuilder {
        req.header("x-api-key", call.credential).header("anthropic-version", ANTHROPIC_VERSION)
    }

    pub(crate) fn body(model: &str, prompt: &PromptMessage) -> Value {
        let (system, turns) = split_system(prompt);
        let opts = &prompt.chat_options;
        let mut body = Map::new();
        body.insert("model".into(), json!(model));
        body.insert("max_tokens".into(), json!(opts.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS)));
        body.insert("stream".into(), json!(opts.stream));
        if let Some(system) = system {
            if opts.prompt_cache {
                body.insert(
                    "system".into(),
                    json!([{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }]),
                );
            } else {
                body.insert("system".into(), json!(system));
            }
        }
        let mut messages: Vec<Value> = turns
            .iter()
            .map(|t| {
                if t.images.is_empty() {
                    return json!({ "role": t.role.as_str(), "content": t.content });
                }
                let mut parts: Vec<Value> = t
                    .images
                    .iter()
                    .filter_map(|p| load_image(p))
                    .map(|(mime, data)| json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } }))
                    .collect();
                if !t.content.trim().is_empty() {
                    parts.push(json!({ "type": "text", "text": t.content }));
                }
                json!({ "role": t.role.as_str(), "content": parts })
            })
            .collect();
        if opts.prompt_cache {
            mark_history_breakpoint(&mut messages);
        }
        body.insert("messages".into(), Value::Array(messages));
        if let Some(v) = opts.temperature {
            body.insert("temperature".into(), json!(v));
        }
        if let Some(v) = opts.top_p {
            body.insert("top_p".into(), json!(v));
        }
        if let Some(v) = opts.top_k {
            body.insert("top_k".into(), json!(v));
        }
        if let Some(level) = &opts.reasoning_effort {
            body.insert("output_config".into(), json!({ "effort": level }));
        }
        Value::Object(body)
    }
}

#[async_trait]
impl AiProvider for ClaudeClient {
    async fn list_models(&self, call: &ProviderCall<'_>) -> Result<Vec<String>> {
        let resp = Self::auth(call.http.get(call.url("models")), call).send().await.map_err(net_err)?;
        let json: Value = ensure_success(resp).await?.json().await.map_err(|e| parse_err("모델 목록", e))?;
        Ok(json["data"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
            .unwrap_or_default())
    }

    async fn generate(&self, call: &ProviderCall<'_>, prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation> {
        let resp = Self::auth(call.http.post(call.url("messages")), call)
            .json(&Self::body(&call.profile.model, prompt))
            .send()
            .await
            .map_err(net_err)?;
        let resp = ensure_success(resp).await?;

        if !prompt.chat_options.stream {
            let json: Value = resp.json().await.map_err(|e| parse_err("Claude", e))?;
            let blocks = json["content"].as_array().cloned().unwrap_or_default();
            let content = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<String>();
            let reason = json["stop_reason"].as_str();
            return Ok(Generation {
                content,
                finish_reason: reason.map(str::to_string),
                usage: super::usage_from(&json["usage"], "input_tokens", "output_tokens"),
                cached_tokens: json["usage"]["cache_read_input_tokens"].as_u64(),
                cache_write_tokens: json["usage"]["cache_creation_input_tokens"].as_u64(),
                input_excludes_cache: true,
            });
        }

        let mut out = Generation {
            input_excludes_cache: true,
            ..Generation::default()
        };
        read_sse(resp, |ev| {
            let json: Value = serde_json::from_str(ev.data).map_err(|e| parse_err("Claude 스트림", e))?;
            match json["type"].as_str().unwrap_or(ev.event.unwrap_or_default()) {
                "content_block_delta" => {
                    let delta = &json["delta"];
                    match delta["type"].as_str() {
                        Some("thinking_delta" | "signature_delta" | "citations_delta" | "input_json_delta") => {}
                        _ => {
                            if let Some(text) = delta["text"].as_str() {
                                on_delta(text);
                                out.content.push_str(text);
                            }
                        }
                    }
                }
                "message_start" => {
                    if let Some((i, o)) = super::usage_from(&json["message"]["usage"], "input_tokens", "output_tokens") {
                        out.usage = Some((i, o));
                    }
                    if let Some(c) = json["message"]["usage"]["cache_read_input_tokens"].as_u64() {
                        out.cached_tokens = Some(c);
                    }
                    if let Some(c) = json["message"]["usage"]["cache_creation_input_tokens"].as_u64() {
                        out.cache_write_tokens = Some(c);
                    }
                }
                "message_delta" => {
                    if let Some(reason) = json["delta"]["stop_reason"].as_str() {
                        out.finish_reason = Some(reason.to_string());
                    }
                    if let Some(o) = json["usage"]["output_tokens"].as_u64() {
                        let input = out.usage.map_or(0, |(i, _)| i);
                        out.usage = Some((input, o));
                    }
                    if let Some(c) = json["usage"]["cache_read_input_tokens"].as_u64() {
                        out.cached_tokens = Some(c);
                    }
                }
                "message_stop" => return Ok(false),
                "error" => {
                    let message = json["error"]["message"].as_str().unwrap_or("스트림 오류");
                    let overloaded = json["error"]["type"] == "overloaded_error";
                    return Err(AppError::ai_provider(ErrorCode::AiProviderError, message.to_string(), overloaded));
                }
                _ => {}
            }
            Ok(true)
        })
        .await?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::testutil::{profile, serve, Reply};
    use crate::adapter::{EmbedRequest, EmbedTask};
    use crate::models::ai_service::{ChatOptions, PromptMessageItem, PromptRole};

    fn prompt(stream: bool) -> PromptMessage {
        PromptMessage {
            chat_options: ChatOptions {
                stream,
                max_tokens: Some(300),
                ..Default::default()
            },
            messages: vec![
                PromptMessageItem {
                    role: PromptRole::System,
                    content: "규칙".into(),
                    token: 0,
                    images: vec![],
                },
                PromptMessageItem {
                    role: PromptRole::User,
                    content: "서울 날씨?".into(),
                    token: 0,
                    images: vec![],
                },
            ],
        }
    }

    fn call_of<'a>(http: &'a reqwest::Client, p: &'a crate::models::ai_service::ApiProfiles) -> ProviderCall<'a> {
        ProviderCall {
            http,
            profile: p,
            credential: "test-key",
        }
    }

    #[test]
    fn prompt_cache_marks_system_and_message_before_last() {
        let mut p = prompt(false);
        let off = ClaudeClient::body("claude-opus-5-5", &p);
        assert_eq!(off["system"], "규칙");
        assert!(!off.to_string().contains("cache_control"));

        p.messages.push(PromptMessageItem {
            role: PromptRole::Assistant,
            content: "맑아요".into(),
            token: 0,
            images: vec![],
        });
        p.messages.push(PromptMessageItem {
            role: PromptRole::User,
            content: "내일은?".into(),
            token: 0,
            images: vec![],
        });
        p.chat_options.prompt_cache = true;
        let on = ClaudeClient::body("claude-opus-5-5", &p);
        assert_eq!(on["system"][0]["text"], "규칙");
        assert_eq!(on["system"][0]["cache_control"]["type"], "ephemeral");
        let msgs = on["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["content"][0]["text"], "맑아요");
        assert_eq!(msgs[1]["content"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(msgs[2]["content"], "내일은?");
        assert_eq!(on.to_string().matches("cache_control").count(), 2);
    }

    #[test]
    fn reasoning_effort_goes_to_output_config() {
        let mut p = prompt(false);
        assert!(ClaudeClient::body("claude-opus-5-5", &p).get("output_config").is_none());
        p.chat_options.reasoning_effort = Some("high".into());
        assert_eq!(ClaudeClient::body("claude-opus-5-5", &p)["output_config"]["effort"], "high");
    }

    #[tokio::test]
    async fn non_streaming_round_trip() {
        let srv = serve(vec![Reply::ok(json!({
            "content": [{ "type": "text", "text": "맑아요" }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 20, "output_tokens": 8, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 50 }
        }))])
        .await;
        let (http, p) = profile(&format!("{}/v1", srv.base), "claude", "claude-sonnet-5-5");
        let g = ClaudeClient.generate(&call_of(&http, &p), &prompt(false), &mut |_| {}).await.unwrap();
        assert_eq!(g.content, "맑아요");
        assert_eq!(g.finish_reason.as_deref(), Some("end_turn"));
        assert_eq!(g.usage, Some((20, 8)));
        assert_eq!(g.cached_tokens, Some(100));
        assert_eq!(g.cache_write_tokens, Some(50));
        assert_eq!(g.prompt_tokens(), Some(170));
        let seen = srv.last();
        assert_eq!(seen.path, "/v1/messages");
        assert_eq!(
            (seen.headers["x-api-key"].as_str(), seen.headers["anthropic-version"].as_str()),
            ("test-key", "2023-06-01")
        );
    }

    #[tokio::test]
    async fn streaming_text_and_usage() {
        let ev = |name: &str, v: Value| format!("event: {name}\ndata: {v}\n\n").into_bytes();
        let srv = serve(vec![Reply::Sse(vec![
            ev(
                "message_start",
                json!({ "type": "message_start", "message": { "usage": { "input_tokens": 25, "output_tokens": 1 } } }),
            ),
            ev(
                "content_block_delta",
                json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "생각" } }),
            ),
            ev(
                "content_block_delta",
                json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "찾아" } }),
            ),
            ev(
                "content_block_delta",
                json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "볼게요" } }),
            ),
            ev(
                "message_delta",
                json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 33 } }),
            ),
            ev("message_stop", json!({ "type": "message_stop" })),
        ])])
        .await;
        let (http, p) = profile(&srv.base, "claude", "claude-sonnet-5-5");
        let mut text = String::new();
        let g = ClaudeClient
            .generate(&call_of(&http, &p), &prompt(true), &mut |d| text.push_str(d))
            .await
            .unwrap();
        assert_eq!(text, "찾아볼게요");
        assert_eq!(g.content, "찾아볼게요");
        assert_eq!(g.finish_reason.as_deref(), Some("end_turn"));
        assert_eq!(g.usage, Some((25, 33)));
    }

    #[tokio::test]
    async fn claude_has_no_embeddings() {
        let (http, p) = profile("http://127.0.0.1:1", "claude", "m");
        let e = ClaudeClient
            .embed(
                &call_of(&http, &p),
                &EmbedRequest {
                    model: "x",
                    inputs: &["a".to_string()],
                    task: EmbedTask::Document,
                    dimensions: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(e.to_response().code, ErrorCode::AiFeatureUnsupported);
    }
}
