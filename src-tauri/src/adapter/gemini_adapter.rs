//! Google Gemini (AI Studio) — `models/{model}:generateContent` + `batchEmbedContents`
use async_trait::async_trait;
use reqwest::Response;
use serde_json::{json, Map, Value};

use crate::{
    adapter::{
        ensure_success, l2_normalize, load_image, net_err, openai_adapter::floats, parse_err, split_system, sse::read_sse, AiProvider, EmbedRequest, EmbedTask,
        Embeddings, Generation, OnDelta, ProviderCall,
    },
    error::{AppError, ErrorCode, Result},
    models::ai_service::{PromptMessage, PromptRole},
};

pub struct GeminiClient;

const EMBED_BATCH: usize = 100;

pub(crate) fn model_id(model: &str) -> &str {
    model.trim_start_matches("models/").trim_end_matches('/')
}

pub(crate) fn gemini_usage(meta: &Value) -> Option<(u64, u64)> {
    let i = meta["promptTokenCount"].as_u64();
    let c = meta["candidatesTokenCount"].as_u64();
    let t = meta["thoughtsTokenCount"].as_u64();
    (i.is_some() || c.is_some()).then(|| (i.unwrap_or(0), c.unwrap_or(0) + t.unwrap_or(0)))
}

pub(crate) fn gemini_body(prompt: &PromptMessage) -> Value {
    let (system, turns) = split_system(prompt);
    let opts = &prompt.chat_options;
    let mut body = Map::new();
    if let Some(system) = system {
        body.insert("systemInstruction".into(), json!({ "parts": [{ "text": system }] }));
    }
    let contents: Vec<Value> = turns
        .iter()
        .map(|t| {
            let role = if t.role == PromptRole::Assistant { "model" } else { "user" };
            let mut parts: Vec<Value> = t
                .images
                .iter()
                .filter_map(|p| load_image(p))
                .map(|(mime, data)| json!({ "inlineData": { "mimeType": mime, "data": data } }))
                .collect();
            if !t.content.trim().is_empty() || parts.is_empty() {
                parts.push(json!({ "text": t.content }));
            }
            json!({ "role": role, "parts": parts })
        })
        .collect();
    body.insert("contents".into(), Value::Array(contents));

    let mut config = Map::new();
    if let Some(v) = opts.temperature {
        config.insert("temperature".into(), json!(v));
    }
    if let Some(v) = opts.max_tokens {
        config.insert("maxOutputTokens".into(), json!(v));
    }
    if let Some(v) = opts.top_p {
        config.insert("topP".into(), json!(v));
    }
    if let Some(v) = opts.top_k {
        config.insert("topK".into(), json!(v));
    }
    if let Some(level) = &opts.reasoning_effort {
        config.insert("thinkingConfig".into(), json!({ "thinkingLevel": level }));
    }
    if !config.is_empty() {
        body.insert("generationConfig".into(), Value::Object(config));
    }
    Value::Object(body)
}

#[derive(Default)]
struct Acc {
    content: String,
    reason: Option<String>,
    usage: Option<(u64, u64)>,
    cached_tokens: Option<u64>,
}

fn absorb(json: &Value, acc: &mut Acc, on_delta: &mut OnDelta<'_>) {
    let cand = &json["candidates"][0];
    if let Some(parts) = cand["content"]["parts"].as_array() {
        for part in parts {
            if part["thought"] != true {
                if let Some(text) = part["text"].as_str() {
                    if !text.is_empty() {
                        on_delta(text);
                        acc.content.push_str(text);
                    }
                }
            }
        }
    }
    if let Some(r) = cand["finishReason"].as_str() {
        acc.reason = Some(r.to_string());
    }
    if let Some(u) = gemini_usage(&json["usageMetadata"]) {
        acc.usage = Some(u);
    }
    if let Some(c) = json["usageMetadata"]["cachedContentTokenCount"].as_u64() {
        acc.cached_tokens = Some(c);
    }
}

fn finish(acc: Acc) -> Result<Generation> {
    if let Some(r @ ("MALFORMED_FUNCTION_CALL" | "UNEXPECTED_TOOL_CALL")) = acc.reason.as_deref() {
        return Err(AppError::ai_provider(
            ErrorCode::AiProviderError,
            format!("모델이 올바르지 않은 도구 호출을 만들었음 ({r})"),
            false,
        ));
    }
    Ok(Generation {
        content: acc.content,
        finish_reason: acc.reason,
        usage: acc.usage,
        cached_tokens: acc.cached_tokens,
        cache_write_tokens: None,
        input_excludes_cache: false,
    })
}

pub(crate) async fn read_gemini_response(resp: Response, stream: bool, on_delta: &mut OnDelta<'_>) -> Result<Generation> {
    let resp = ensure_success(resp).await?;
    let mut acc = Acc::default();
    if !stream {
        let json: Value = resp.json().await.map_err(|e| parse_err("Gemini", e))?;
        absorb(&json, &mut acc, on_delta);
        return finish(acc);
    }
    read_sse(resp, |ev| {
        let json: Value = serde_json::from_str(ev.data).map_err(|e| parse_err("Gemini 스트림", e))?;
        absorb(&json, &mut acc, on_delta);
        Ok(true)
    })
    .await?;
    finish(acc)
}

pub(crate) fn task_type(task: EmbedTask) -> &'static str {
    match task {
        EmbedTask::Document => "RETRIEVAL_DOCUMENT",
        EmbedTask::Query => "RETRIEVAL_QUERY",
    }
}

pub(crate) fn embed_body(model: &str, chunk: &[String], task: EmbedTask, dimensions: Option<u32>) -> Value {
    let requests: Vec<Value> = chunk
        .iter()
        .map(|t| {
            let mut r = json!({ "model": format!("models/{model}"), "content": { "parts": [{ "text": t }] }, "taskType": task_type(task) });
            if let Some(d) = dimensions {
                r["outputDimensionality"] = json!(d);
            }
            r
        })
        .collect();
    json!({ "requests": requests })
}

pub(crate) fn parse_embeddings(json: &Value, expect: usize, normalize: bool) -> Result<Vec<Vec<f32>>> {
    let rows = json["embeddings"].as_array().ok_or_else(|| parse_err("임베딩", "embeddings가 없음"))?;
    if rows.len() != expect {
        return Err(parse_err("임베딩", format!("{expect}개를 보냈는데 {}개가 옴", rows.len())));
    }
    rows.iter()
        .map(|r| {
            let mut v = floats(&r["values"]).ok_or_else(|| parse_err("임베딩", "values가 숫자 목록이 아님"))?;
            if normalize {
                l2_normalize(&mut v);
            }
            Ok(v)
        })
        .collect()
}

#[async_trait]
impl AiProvider for GeminiClient {
    async fn list_models(&self, call: &ProviderCall<'_>) -> Result<Vec<String>> {
        let resp = call
            .http
            .get(call.url("models"))
            .header("x-goog-api-key", call.credential)
            .query(&[("pageSize", "1000")])
            .send()
            .await
            .map_err(net_err)?;
        let json: Value = ensure_success(resp).await?.json().await.map_err(|e| parse_err("모델 목록", e))?;
        Ok(json["models"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter(|m| {
                        m["supportedGenerationMethods"]
                            .as_array()
                            .map(|ms| ms.iter().any(|x| x == "generateContent"))
                            .unwrap_or(true)
                    })
                    .filter_map(|m| m["name"].as_str().map(|n| model_id(n).to_string()))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn generate(&self, call: &ProviderCall<'_>, prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation> {
        let stream = prompt.chat_options.stream;
        let model = model_id(&call.profile.model);
        let url = if stream {
            call.url(&format!("models/{model}:streamGenerateContent?alt=sse"))
        } else {
            call.url(&format!("models/{model}:generateContent"))
        };
        let resp = call
            .http
            .post(url)
            .header("x-goog-api-key", call.credential)
            .json(&gemini_body(prompt))
            .send()
            .await
            .map_err(net_err)?;
        read_gemini_response(resp, stream, on_delta).await
    }

    async fn embed(&self, call: &ProviderCall<'_>, req: &EmbedRequest<'_>) -> Result<Embeddings> {
        let model = model_id(req.model);
        let mut out = Embeddings::default();
        for chunk in req.inputs.chunks(EMBED_BATCH) {
            let resp = call
                .http
                .post(call.url(&format!("models/{model}:batchEmbedContents")))
                .header("x-goog-api-key", call.credential)
                .json(&embed_body(model, chunk, req.task, req.dimensions))
                .send()
                .await
                .map_err(net_err)?;
            let json: Value = ensure_success(resp).await?.json().await.map_err(|e| parse_err("임베딩", e))?;
            out.vectors.extend(parse_embeddings(&json, chunk.len(), req.dimensions.is_some())?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::testutil::{profile, serve, Reply};
    use crate::models::ai_service::{ChatOptions, PromptMessageItem};

    fn prompt(stream: bool) -> PromptMessage {
        PromptMessage {
            chat_options: ChatOptions {
                stream,
                max_tokens: Some(300),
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
    fn usage_counts_thinking_tokens_as_output() {
        assert_eq!(
            gemini_usage(&json!({ "promptTokenCount": 10, "candidatesTokenCount": 5, "thoughtsTokenCount": 40 })),
            Some((10, 45))
        );
        assert_eq!(gemini_usage(&json!({ "promptTokenCount": 10 })), Some((10, 0)));
        assert_eq!(gemini_usage(&json!({})), None);
    }

    #[test]
    fn body_includes_generation_config_and_thinking_level() {
        let mut p = prompt(false);
        let plain = gemini_body(&p);
        assert_eq!(plain["generationConfig"]["maxOutputTokens"], 300);
        assert!(plain["generationConfig"].get("thinkingConfig").is_none());
        p.chat_options.reasoning_effort = Some("low".into());
        assert_eq!(gemini_body(&p)["generationConfig"]["thinkingConfig"]["thinkingLevel"], "low");
    }

    #[tokio::test]
    async fn non_streaming_round_trip() {
        let srv = serve(vec![Reply::ok(json!({
            "candidates": [{ "finishReason": "STOP", "content": { "role": "model", "parts": [
                { "text": "생각", "thought": true },
                { "text": "맑아요" }
            ] } }],
            "usageMetadata": { "promptTokenCount": 12, "candidatesTokenCount": 6, "thoughtsTokenCount": 30 }
        }))])
        .await;
        let (http, p) = profile(&srv.base, "gemini", "models/gemini-2.5-flash");
        let g = GeminiClient.generate(&call_of(&http, &p), &prompt(false), &mut |_| {}).await.unwrap();
        assert_eq!(g.content, "맑아요");
        assert_eq!(g.finish_reason.as_deref(), Some("STOP"));
        assert_eq!(g.usage, Some((12, 36)));
        let seen = srv.last();
        assert_eq!(seen.path, "/models/gemini-2.5-flash:generateContent");
        assert_eq!(seen.headers["x-goog-api-key"], "test-key");
    }

    #[test]
    fn vertex_and_gemini_keep_cache_usage_across_chunks() {
        let mut acc = Acc::default();
        absorb(
            &json!({"usageMetadata":{"promptTokenCount":6000,"cachedContentTokenCount":4096}}),
            &mut acc,
            &mut |_| {},
        );
        absorb(
            &json!({"usageMetadata":{"promptTokenCount":6000,"candidatesTokenCount":5}}),
            &mut acc,
            &mut |_| {},
        );
        let result = finish(acc).unwrap();
        assert_eq!(result.cached_tokens, Some(4096));
        assert_eq!(result.usage, Some((6000, 5)));
    }

    #[tokio::test]
    async fn streaming_text_and_usage() {
        let chunk = |v: Value| format!("data: {v}\n\n").into_bytes();
        let srv = serve(vec![Reply::Sse(vec![
            chunk(json!({ "candidates": [{ "content": { "parts": [{ "text": "찾아" }] } }] })),
            chunk(json!({ "candidates": [{ "content": { "parts": [{ "text": "볼게요" }] }, "finishReason": "STOP" }], "usageMetadata": { "promptTokenCount": 9, "candidatesTokenCount": 4 } })),
        ])])
        .await;
        let (http, p) = profile(&srv.base, "gemini", "gemini-2.5-flash");
        let mut text = String::new();
        let g = GeminiClient
            .generate(&call_of(&http, &p), &prompt(true), &mut |d| text.push_str(d))
            .await
            .unwrap();
        assert_eq!(text, "찾아볼게요");
        assert_eq!(g.content, "찾아볼게요");
        assert_eq!(g.finish_reason.as_deref(), Some("STOP"));
        assert_eq!(g.usage, Some((9, 4)));
        assert_eq!(srv.last().path, "/models/gemini-2.5-flash:streamGenerateContent?alt=sse");
    }

    #[tokio::test]
    async fn malformed_function_call_and_truncation() {
        let srv = serve(vec![
            Reply::ok(json!({ "candidates": [{ "finishReason": "MALFORMED_FUNCTION_CALL" }] })),
            Reply::ok(json!({ "candidates": [{ "finishReason": "MAX_TOKENS", "content": { "parts": [{ "text": "{\"a\": " }] } }] })),
        ])
        .await;
        let (http, p) = profile(&srv.base, "gemini", "gemini-2.5-flash");
        let e = GeminiClient.generate(&call_of(&http, &p), &prompt(false), &mut |_| {}).await.unwrap_err();
        assert!(e.to_string().contains("MALFORMED_FUNCTION_CALL"));
        let g = GeminiClient.generate(&call_of(&http, &p), &prompt(false), &mut |_| {}).await.unwrap();
        assert_eq!(g.finish_reason.as_deref(), Some("MAX_TOKENS"));
    }

    #[tokio::test]
    async fn embeddings_request_shape_and_normalization() {
        let srv = serve(vec![Reply::ok(json!({ "embeddings": [{ "values": [3.0, 4.0] }, { "values": [0.0, 2.0] }] }))]).await;
        let (http, p) = profile(&srv.base, "gemini", "gemini-2.5-flash");
        let inputs = vec!["a".to_string(), "b".to_string()];
        let e = GeminiClient
            .embed(
                &call_of(&http, &p),
                &EmbedRequest {
                    model: "models/gemini-embedding-001",
                    inputs: &inputs,
                    task: EmbedTask::Query,
                    dimensions: Some(2),
                },
            )
            .await
            .unwrap();
        assert_eq!(e.vectors[0], vec![0.6, 0.8]);
        assert_eq!(e.vectors[1], vec![0.0, 1.0]);
        assert_eq!(e.tokens, None);
        let seen = srv.last();
        assert_eq!(seen.path, "/models/gemini-embedding-001:batchEmbedContents");
        let r = &seen.json()["requests"][0];
        assert_eq!(
            (
                r["model"].clone(),
                r["taskType"].clone(),
                r["outputDimensionality"].clone(),
                r["content"]["parts"][0]["text"].clone()
            ),
            (json!("models/gemini-embedding-001"), json!("RETRIEVAL_QUERY"), json!(2), json!("a"))
        );
        assert_eq!(
            parse_embeddings(&json!({ "embeddings": [{ "values": [3.0, 4.0] }] }), 1, false).unwrap()[0],
            vec![3.0, 4.0]
        );
        assert!(parse_embeddings(&json!({ "embeddings": [] }), 1, false).is_err());
    }
}
