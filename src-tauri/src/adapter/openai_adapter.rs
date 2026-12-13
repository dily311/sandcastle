//! OpenAI 호환 Chat Completions (`/chat/completions`) + 임베딩 (`/embeddings`)
use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::{
    adapter::{
        capabilities::supports_stream_usage, ensure_success, net_err, parse_err, sse::read_sse, AiProvider, EmbedRequest, EmbedTask, Embeddings, Generation,
        OnDelta, ProviderCall,
    },
    error::Result,
    models::ai_service::PromptMessage,
};

pub struct OpenAIClient;

const EMBED_BATCH: usize = 100;

fn uses_max_completion_tokens(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    let m = m.rsplit('/').next().unwrap_or(&m);
    m.starts_with("gpt-5") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4")
}

impl OpenAIClient {
    #[cfg(test)]
    pub(crate) fn body(model: &str, prompt: &PromptMessage) -> Value {
        Self::body_with_opts(model, prompt, false)
    }

    pub(crate) fn body_with_opts(model: &str, prompt: &PromptMessage, stream_usage: bool) -> Value {
        let messages: Vec<Value> = prompt
            .messages
            .iter()
            .filter(|m| !m.content.is_empty() || !m.images.is_empty())
            .map(|m| {
                if m.images.is_empty() {
                    return json!({ "role": m.role.as_str(), "content": m.content });
                }
                let mut parts: Vec<Value> = vec![];
                if !m.content.trim().is_empty() {
                    parts.push(json!({ "type": "text", "text": m.content }));
                }
                for (mime, data) in m.images.iter().filter_map(|p| crate::adapter::load_image(p)) {
                    parts.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{data}") } }));
                }
                json!({ "role": m.role.as_str(), "content": parts })
            })
            .collect();
        let opts = &prompt.chat_options;
        let mut body = Map::new();
        body.insert("model".into(), json!(model));
        body.insert("messages".into(), Value::Array(messages));
        body.insert("stream".into(), json!(opts.stream));
        if stream_usage && opts.stream {
            body.insert("stream_options".into(), json!({ "include_usage": true }));
        }
        if let Some(v) = opts.temperature {
            body.insert("temperature".into(), json!(v));
        }
        if let Some(v) = opts.max_tokens {
            let key = if uses_max_completion_tokens(model) {
                "max_completion_tokens"
            } else {
                "max_tokens"
            };
            body.insert(key.into(), json!(v));
        }
        if let Some(v) = opts.top_p {
            body.insert("top_p".into(), json!(v));
        }
        if let Some(level) = &opts.reasoning_effort {
            body.insert("reasoning_effort".into(), json!(level));
        }
        Value::Object(body)
    }

    fn parse_response(json: &Value) -> Generation {
        let choice = &json["choices"][0];
        let msg = &choice["message"];
        let reason = choice["finish_reason"].as_str();
        Generation {
            content: msg["content"].as_str().unwrap_or_default().to_string(),
            finish_reason: reason.map(str::to_string),
            usage: super::usage_from(&json["usage"], "prompt_tokens", "completion_tokens"),
            cached_tokens: openai_cached_tokens(&json["usage"]),
            cache_write_tokens: None,
            input_excludes_cache: false,
        }
    }
}

fn openai_cached_tokens(usage: &Value) -> Option<u64> {
    usage["prompt_tokens_details"]["cached_tokens"]
        .as_u64()
        .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
        .or_else(|| usage["cached_tokens"].as_u64())
}

fn with_auth(req: reqwest::RequestBuilder, credential: &str) -> reqwest::RequestBuilder {
    let trimmed = credential.trim();
    if trimmed.is_empty() {
        req
    } else {
        req.bearer_auth(trimmed)
    }
}

#[async_trait]
impl AiProvider for OpenAIClient {
    async fn list_models(&self, call: &ProviderCall<'_>) -> Result<Vec<String>> {
        let resp = with_auth(call.http.get(call.url("models")), call.credential).send().await.map_err(net_err)?;
        let json: Value = ensure_success(resp).await?.json().await.map_err(|e| parse_err("모델 목록", e))?;
        Ok(json["data"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
            .unwrap_or_default())
    }

    async fn generate(&self, call: &ProviderCall<'_>, prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation> {
        let stream_usage = supports_stream_usage(&call.profile.base_url);
        let resp = with_auth(call.http.post(call.url("chat/completions")), call.credential)
            .json(&Self::body_with_opts(&call.profile.model, prompt, stream_usage))
            .send()
            .await
            .map_err(net_err)?;
        let resp = ensure_success(resp).await?;

        if !prompt.chat_options.stream {
            let json: Value = resp.json().await.map_err(|e| parse_err("OpenAI", e))?;
            return Ok(Self::parse_response(&json));
        }

        let mut out = Generation::default();
        read_sse(resp, |ev| {
            if ev.data.trim() == "[DONE]" {
                return Ok(false);
            }
            let json: Value = serde_json::from_str(ev.data).map_err(|e| parse_err("OpenAI 스트림", e))?;
            let choice = &json["choices"][0];
            if let Some(delta) = choice["delta"]["content"].as_str() {
                if !delta.is_empty() {
                    on_delta(delta);
                    out.content.push_str(delta);
                }
            }
            if let Some(reason) = choice["finish_reason"].as_str() {
                out.finish_reason = Some(reason.to_string());
            }
            if let Some(u) = super::usage_from(&json["usage"], "prompt_tokens", "completion_tokens") {
                out.usage = Some(u);
            }
            if let Some(c) = openai_cached_tokens(&json["usage"]) {
                out.cached_tokens = Some(c);
            }
            Ok(true)
        })
        .await?;
        Ok(out)
    }

    async fn embed(&self, call: &ProviderCall<'_>, req: &EmbedRequest<'_>) -> Result<Embeddings> {
        let _: EmbedTask = req.task;
        let mut out = Embeddings::default();
        let mut tokens: Option<u64> = None;
        for chunk in req.inputs.chunks(EMBED_BATCH) {
            let mut body = json!({ "model": req.model, "input": chunk, "encoding_format": "float" });
            if let Some(d) = req.dimensions {
                body["dimensions"] = json!(d);
            }
            let resp = with_auth(call.http.post(call.url("embeddings")), call.credential)
                .json(&body)
                .send()
                .await
                .map_err(net_err)?;
            let json: Value = ensure_success(resp).await?.json().await.map_err(|e| parse_err("임베딩", e))?;
            let mut rows: Vec<(usize, Vec<f32>)> = json["data"]
                .as_array()
                .ok_or_else(|| parse_err("임베딩", "data가 없음"))?
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let v = floats(&d["embedding"]).ok_or_else(|| parse_err("임베딩", "embedding이 숫자 목록이 아님"))?;
                    Ok((d["index"].as_u64().map_or(i, |n| n as usize), v))
                })
                .collect::<Result<_>>()?;
            if rows.len() != chunk.len() {
                return Err(parse_err("임베딩", format!("{}개를 보냈는데 {}개가 옴", chunk.len(), rows.len())));
            }
            rows.sort_by_key(|(i, _)| *i);
            out.vectors.extend(rows.into_iter().map(|(_, v)| v));
            if let Some(t) = json["usage"]["prompt_tokens"].as_u64().or_else(|| json["usage"]["total_tokens"].as_u64()) {
                *tokens.get_or_insert(0) += t;
            }
        }
        out.tokens = tokens;
        Ok(out)
    }
}

pub(crate) fn floats(v: &Value) -> Option<Vec<f32>> {
    v.as_array()?.iter().map(|x| x.as_f64().map(|f| f as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::testutil::{profile, serve, Reply};
    use crate::models::ai_service::{ChatOptions, PromptMessageItem, PromptRole};

    fn prompt(stream: bool) -> PromptMessage {
        PromptMessage {
            chat_options: ChatOptions {
                stream,
                max_tokens: Some(200),
                ..Default::default()
            },
            messages: vec![PromptMessageItem {
                role: PromptRole::User,
                content: "서울 날씨?".into(),
                token: 0,
                images: vec![],
            }],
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
    fn reasoning_effort_is_sent_only_when_set() {
        let mut p = prompt(false);
        assert!(OpenAIClient::body("m", &p).get("reasoning_effort").is_none());
        p.chat_options.reasoning_effort = Some("low".into());
        assert_eq!(OpenAIClient::body("m", &p)["reasoning_effort"], "low");
    }

    #[test]
    fn plain_requests_are_unchanged() {
        let b = OpenAIClient::body("m", &prompt(true));
        assert_eq!(
            b.as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>(),
            ["max_tokens", "messages", "model", "stream"].map(String::from).into()
        );
        assert!(OpenAIClient::body_with_opts("m", &prompt(true), false).get("stream_options").is_none());
        assert_eq!(OpenAIClient::body_with_opts("m", &prompt(true), true)["stream_options"]["include_usage"], true);
        assert!(OpenAIClient::body_with_opts("m", &prompt(false), true).get("stream_options").is_none());
    }

    #[test]
    fn gpt5_and_o_series_send_max_completion_tokens() {
        let p = prompt(false);
        for model in ["gpt-5", "gpt-5-mini", "GPT-5-nano", "openai/gpt-5", "o1", "o1-mini", "o3", "o3-mini", "o4-mini"] {
            let b = OpenAIClient::body(model, &p);
            assert_eq!(b["max_completion_tokens"], 200, "{model}");
            assert!(b.get("max_tokens").is_none(), "{model}: max_tokens를 같이 보내면 안 됨");
        }
    }

    #[test]
    fn other_models_send_max_tokens() {
        let p = prompt(false);
        for model in ["gpt-4o", "gpt-4.1", "gpt-3.5-turbo", "deepseek-chat", "openai/gpt-4o"] {
            let b = OpenAIClient::body(model, &p);
            assert_eq!(b["max_tokens"], 200, "{model}");
            assert!(b.get("max_completion_tokens").is_none(), "{model}: max_completion_tokens를 보내면 안 됨");
        }
    }

    #[tokio::test]
    async fn non_streaming_round_trip() {
        let srv = serve(vec![Reply::ok(json!({
            "choices": [{ "finish_reason": "stop", "message": { "content": "맑음" } }],
            "usage": { "prompt_tokens": 30, "completion_tokens": 12, "prompt_tokens_details": { "cached_tokens": 10 } }
        }))])
        .await;
        let (http, p) = profile(&format!("{}/v1", srv.base), "openai", "gpt-4o");
        let g = OpenAIClient.generate(&call_of(&http, &p), &prompt(false), &mut |_| {}).await.unwrap();
        assert_eq!(g.content, "맑음");
        assert_eq!(g.finish_reason.as_deref(), Some("stop"));
        assert_eq!(g.usage, Some((30, 12)));
        assert_eq!(g.cached_tokens, Some(10));
        let seen = srv.last();
        assert_eq!(seen.path, "/v1/chat/completions");
        assert_eq!(seen.headers["authorization"], "Bearer test-key");
        assert_eq!(seen.json()["max_tokens"], 200);
    }

    #[tokio::test]
    async fn streaming_fragments_across_chunk_boundaries() {
        let chunk = |v: Value| format!("data: {v}\n\n").into_bytes();
        let mut bytes: Vec<Vec<u8>> = vec![
            chunk(json!({ "choices": [{ "delta": { "role": "assistant", "content": "찾아" } }] })),
            chunk(json!({ "choices": [{ "delta": { "content": "볼게요" } }] })),
            chunk(json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] })),
            chunk(json!({ "choices": [], "usage": { "prompt_tokens": 40, "completion_tokens": 9 } })),
            b"data: [DONE]\n\n".to_vec(),
        ];
        // 한글 3바이트 문자 경계 분할 검증
        let whole = bytes.remove(0);
        let cut = whole.windows(3).position(|w| w == "찾".as_bytes()).unwrap() + 1;
        bytes.insert(0, whole[cut..].to_vec());
        bytes.insert(0, whole[..cut].to_vec());
        let srv = serve(vec![Reply::Sse(bytes)]).await;
        let (http, p) = profile(&srv.base, "openai", "gpt-4o");
        let mut text = String::new();
        let g = OpenAIClient
            .generate(&call_of(&http, &p), &prompt(true), &mut |d| text.push_str(d))
            .await
            .unwrap();
        assert_eq!(text, "찾아볼게요");
        assert_eq!(g.content, "찾아볼게요");
        assert_eq!(g.finish_reason.as_deref(), Some("stop"));
        assert_eq!(g.usage, Some((40, 9)));
    }

    #[tokio::test]
    async fn embeddings_are_batched_sorted_and_counted() {
        let reply = |n: usize, offset: usize, tokens: u64| {
            let data: Vec<Value> = (0..n).rev().map(|i| json!({ "index": i, "embedding": [(offset + i) as f64, 0.5] })).collect();
            Reply::ok(json!({ "data": data, "usage": { "prompt_tokens": tokens, "total_tokens": tokens } }))
        };
        let srv = serve(vec![reply(100, 0, 700), reply(5, 100, 40)]).await;
        let (http, p) = profile(&srv.base, "openai", "gpt-4o");
        let inputs: Vec<String> = (0..105).map(|i| format!("글 {i}")).collect();
        let e = OpenAIClient
            .embed(
                &call_of(&http, &p),
                &EmbedRequest {
                    model: "text-embedding-3-small",
                    inputs: &inputs,
                    task: EmbedTask::Document,
                    dimensions: Some(256),
                },
            )
            .await
            .unwrap();
        assert_eq!(e.vectors.len(), 105);
        assert_eq!(e.vectors[0][0], 0.0);
        assert_eq!(e.vectors[104][0], 104.0);
        assert_eq!(e.tokens, Some(740));
        let reqs = srv.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].path, "/embeddings");
        let b = reqs[0].json();
        assert_eq!(
            (b["model"].clone(), b["dimensions"].clone(), b["input"].as_array().unwrap().len()),
            (json!("text-embedding-3-small"), json!(256), 100)
        );
        let srv = serve(vec![Reply::ok(json!({ "data": [{ "index": 0, "embedding": [1.0] }] }))]).await;
        let (http, p) = profile(&srv.base, "openai", "m");
        let two = vec!["a".to_string(), "b".to_string()];
        assert!(OpenAIClient
            .embed(
                &call_of(&http, &p),
                &EmbedRequest {
                    model: "m",
                    inputs: &two,
                    task: EmbedTask::Query,
                    dimensions: None
                }
            )
            .await
            .is_err());
    }
}
