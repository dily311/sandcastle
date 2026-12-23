use super::*;
use serde_json::{json, Value};
/// Models before 2.5 refuse to be asked about thoughts.
fn thinks(model: &str) -> bool {
    let name = model.rsplit('/').next().unwrap_or_default();
    let version = name
        .strip_prefix("gemini-")
        .and_then(|v| v.split('-').next());
    version
        .and_then(|v| v.parse::<f32>().ok())
        .is_some_and(|v| v >= 2.5)
}
pub(crate) fn body(req: &GenerateRequest) -> Value {
    let turns = wire_zone1_history(&req.zones)
        .into_iter()
        .chain(req.zones.suffix());
    let contents: Vec<_> = turns
        .map(|m| {
            let pictures = m
                .images
                .iter()
                .map(|i| json!({"inlineData":{"mimeType":i.mime_type,"data":i.data}}));
            let parts: Vec<_> = pictures.chain([json!({"text":m.text})]).collect();
            json!({"role":if m.model{"model"}else{"user"},"parts":parts})
        })
        .collect();
    let mut config = json!({"maxOutputTokens":req.max_output_tokens});
    if let Some(t) = req.temperature_milli {
        config["temperature"] = json!(f64::from(t) / 1000.0)
    }
    if let Some(p) = req.top_p {
        config["topP"] = json!(p)
    }
    if let Some(k) = req.top_k {
        config["topK"] = json!(k)
    }
    if let Some(level) = &req.thinking_level {
        config["thinkingConfig"] = json!({"thinkingLevel":level})
    }
    if req.show_thoughts && thinks(&req.model) {
        config["thinkingConfig"]["includeThoughts"] = json!(true);
    }
    let mut body = json!({"contents":contents,"generationConfig":config});
    if !req.zones.fixed_system.is_empty() {
        body["systemInstruction"] = json!({"parts":[{"text":req.zones.fixed_system}]})
    }
    body
}

pub(crate) fn delta(s: &mut wire::Sse, v: &Value, sink: &mut wire::Sink<'_>) -> Result<()> {
    if v.get("candidates").is_none() && v.get("usageMetadata").is_none() {
        return Err(ProviderError::Stream);
    }
    let candidate = &v["candidates"][0];
    if let Some(parts) = candidate["content"]["parts"].as_array() {
        for part in parts {
            if part["thought"] == true {
                s.think(&part["text"], sink);
            } else {
                s.emit(&part["text"], sink);
            }
        }
    }
    s.finished |= candidate["finishReason"].is_string();
    if let Some(meta) = v.get("usageMetadata") {
        s.input = wire::count(meta, "promptTokenCount")?.or(s.input);
        s.output = wire::count(meta, "candidatesTokenCount")?.or(s.output);
        s.thoughts = wire::count(meta, "thoughtsTokenCount")?.unwrap_or(s.thoughts);
        s.cached = wire::count(meta, "cachedContentTokenCount")?.or(s.cached);
    }
    Ok(())
}
