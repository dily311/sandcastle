use super::*;
use gcp_auth::{CustomServiceAccount, TokenProvider};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
#[path = "vertex_tests.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingCertainty {
    DefinitivelyUnbilled,
    Uncertain,
}
#[derive(Debug)]
pub struct ProviderCallError {
    pub error: ProviderError,
    pub billing_certainty: BillingCertainty,
}
impl ProviderCallError {
    fn unbilled(error: ProviderError) -> Self {
        Self {
            error,
            billing_certainty: BillingCertainty::DefinitivelyUnbilled,
        }
    }
    pub(crate) fn uncertain(error: ProviderError) -> Self {
        Self {
            error,
            billing_certainty: BillingCertainty::Uncertain,
        }
    }
}
pub type CallResult = std::result::Result<Option<Usage>, ProviderCallError>;

fn slug(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn validate_location(s: &str) -> Result<&str> {
    if s.is_empty() {
        Ok("global")
    } else if slug(s, 2, 32) {
        Ok(s)
    } else {
        Err(ProviderError::Validation)
    }
}
pub struct VertexCredential {
    project: String,
    location: String,
    key: String,
}
impl VertexCredential {
    pub fn parse(raw: &str, base_url: &str) -> Result<Self> {
        let base = validate_location(base_url)?;
        let outer: Value = serde_json::from_str(raw).map_err(|_| ProviderError::Auth)?;
        let wrapped = outer
            .get("service_account")
            .or_else(|| outer.get("serviceAccount"));
        let project = outer
            .get("project_id")
            .or_else(|| outer.get("projectId"))
            .and_then(Value::as_str)
            .filter(|s| slug(s, 5, 30))
            .ok_or(ProviderError::Auth)?
            .to_owned();
        let location = match (wrapped, outer.get("location")) {
            (Some(_), Some(Value::String(s))) if !s.is_empty() => validate_location(s)?,
            (Some(_), Some(Value::String(_))) | (_, None) | (None, _) => base,
            _ => return Err(ProviderError::Validation),
        }
        .to_owned();
        let mut sa = match wrapped {
            Some(Value::String(s)) => serde_json::from_str(s).map_err(|_| ProviderError::Auth)?,
            Some(v) => v.clone(),
            None => outer,
        };
        if sa["type"] != "service_account"
            || ["private_key", "client_email"]
                .iter()
                .any(|k| sa[*k].as_str().is_none_or(|s| s.trim().is_empty()))
            || sa
                .get("project_id")
                .is_some_and(|p| p.as_str().is_none_or(|s| !slug(s, 5, 30)))
        {
            return Err(ProviderError::Auth);
        }
        const DEFAULT: &str = "https://oauth2.googleapis.com/token";
        if sa.get("token_uri").is_none() {
            sa["token_uri"] = json!(DEFAULT)
        }
        if !matches!(
            sa["token_uri"].as_str(),
            Some(DEFAULT | "https://accounts.google.com/o/oauth2/token")
        ) {
            return Err(ProviderError::Auth);
        }
        Ok(Self {
            project,
            location,
            key: sa.to_string(),
        })
    }
}
#[derive(Default)]
pub struct VertexAuthCache(Mutex<HashMap<String, Arc<CustomServiceAccount>>>);
impl VertexAuthCache {
    pub fn clear(&self, id: &str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    }
    fn account(&self, id: &str, key: &str) -> Result<Arc<CustomServiceAccount>> {
        let mut map = self.0.lock().map_err(|_| ProviderError::Auth)?;
        if let Some(a) = map.get(id) {
            return Ok(a.clone());
        }
        let a = Arc::new(CustomServiceAccount::from_json(key).map_err(|_| ProviderError::Auth)?);
        map.insert(id.into(), a.clone());
        Ok(a)
    }
}

enum Auth {
    Google(Arc<CustomServiceAccount>),
    #[cfg(test)]
    Static(String),
}
pub struct VertexGeminiAdapter {
    client: reqwest::Client,
    host: String,
    location: String,
    project: String,
    auth: Auth,
}
impl VertexGeminiAdapter {
    fn client() -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| ProviderError::Http)
    }
    pub fn new(id: &str, credential: VertexCredential, cache: &VertexAuthCache) -> Result<Self> {
        let VertexCredential {
            project,
            location,
            key,
        } = credential;
        let host = if location == "global" {
            "https://aiplatform.googleapis.com".into()
        } else {
            format!("https://{location}-aiplatform.googleapis.com")
        };
        Ok(Self {
            client: Self::client()?,
            host,
            project,
            location,
            auth: Auth::Google(cache.account(id, &key)?),
        })
    }
    pub fn location(&self) -> &str {
        &self.location
    }
    #[cfg(test)]
    fn new_with_test_endpoint(base_url: String, static_bearer_token: String) -> Result<Self> {
        Ok(Self {
            client: Self::client()?,
            host: base_url,
            location: "global".into(),
            project: "demo-project".into(),
            auth: Auth::Static(static_bearer_token),
        })
    }
    async fn token(&self, cancel: &CancellationToken) -> Result<String> {
        match &self.auth {
            Auth::Google(account) => tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(ProviderError::Cancelled),
                token = account.token(&["https://www.googleapis.com/auth/cloud-platform"]) =>
                    token.map(|t|t.as_str().to_owned()).map_err(|_|ProviderError::Auth),
            },
            #[cfg(test)]
            Auth::Static(s) => Ok(s.clone()),
        }
    }
    async fn send(
        &self,
        req: &GenerateRequest,
        token: String,
        cancel: &CancellationToken,
        sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> CallResult {
        let url = format!(
            "{}/v1/projects/{}/locations/{}/publishers/google/models/{}:streamGenerateContent?alt=sse",
            self.host, self.project, self.location, req.model
        );
        let mut response = self
            .client
            .post(url)
            .bearer_auth(token)
            .json(&body(req))
            .send()
            .await
            .map_err(|_| ProviderCallError::uncertain(ProviderError::Http))?;
        if !response.status().is_success() {
            return Err(match response.status().as_u16() {
                400 | 401 | 403 | 404 | 429 => ProviderCallError::unbilled(ProviderError::Http),
                _ => ProviderCallError::uncertain(ProviderError::Http),
            });
        }
        let mut stream = Sse::default();
        loop {
            let next = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(ProviderCallError::uncertain(ProviderError::Cancelled)),
                chunk = response.chunk() => chunk.map_err(|_| ProviderCallError::uncertain(ProviderError::Stream))?,
            };
            let Some(chunk) = next else { break };
            stream
                .push(&chunk, sink)
                .map_err(ProviderCallError::uncertain)?;
        }
        if !stream.finished || !stream.visible || !stream.buffer.is_empty() {
            return Err(ProviderCallError::uncertain(ProviderError::Stream));
        }
        Ok(stream.usage())
    }
}

fn body(req: &GenerateRequest) -> Value {
    let mut turns: Vec<(bool, String)> = vec![];
    for m in &req.messages {
        if m.text.is_empty() {
            continue;
        }
        if let Some((_, text)) = turns.last_mut().filter(|(model, _)| *model == m.model) {
            text.push_str("\n\n");
            text.push_str(&m.text)
        } else {
            turns.push((m.model, m.text.clone()))
        }
    }
    if turns.is_empty() {
        turns.push((false, req.zones.dynamic_suffix.clone()))
    }
    let contents: Vec<_> = turns
        .into_iter()
        .map(|(model, text)| json!({"role":if model{"model"}else{"user"},"parts":[{"text":text}]}))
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
    let mut body = json!({"contents":contents,"generationConfig":config});
    if !req.zones.fixed_prefix.is_empty() {
        body["systemInstruction"] = json!({"parts":[{"text":req.zones.fixed_prefix}]})
    }
    body
}

#[async_trait::async_trait]
impl ProviderAdapter for VertexGeminiAdapter {
    async fn stream(
        &self,
        _: &PromptZones,
        _: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<()> {
        // Real generation requires an explicitly priced model and output cap.
        Err(ProviderError::Validation)
    }
    async fn list_models(&self, cancel: &CancellationToken) -> Result<Vec<String>> {
        let bearer = self.token(cancel).await?;
        let fetch = async {
            let url = format!("{}/v1beta1/publishers/google/models", self.host);
            let res = self
                .client
                .get(url)
                .header("x-goog-user-project", &self.project)
                .bearer_auth(bearer)
                .send()
                .await
                .map_err(|_| ProviderError::Http)?;
            if !res.status().is_success() {
                return Err(ProviderError::Http);
            }
            let data: Value = res.json().await.map_err(|_| ProviderError::Http)?;
            let models = data
                .get("publisherModels")
                .or_else(|| data.get("models"))
                .and_then(Value::as_array)
                .ok_or(ProviderError::Http)?;
            Ok(models
                .iter()
                .filter_map(|m| m["name"].as_str()?.rsplit('/').next().map(str::to_owned))
                .collect())
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ProviderError::Cancelled),
            result = fetch => result,
        }
    }
    async fn stream_generate(
        &self,
        req: &GenerateRequest,
        cancel: &CancellationToken,
        sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> CallResult {
        Pricing::resolve(
            "vertex",
            &req.model,
            &self.location,
            chrono::Utc::now().timestamp_millis(),
        )
        .map_err(ProviderCallError::unbilled)?;
        if req.max_output_tokens == 0
            || req.temperature_milli.is_some_and(|t| t > 2000)
            || (req.messages.iter().all(|m| m.text.is_empty())
                && req.zones.dynamic_suffix.is_empty())
        {
            return Err(ProviderCallError::unbilled(ProviderError::Validation));
        }
        let token = self
            .token(cancel)
            .await
            .map_err(ProviderCallError::unbilled)?;
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ProviderCallError::uncertain(ProviderError::Cancelled)),
            result = self.send(req, token, cancel, sink) => result,
        }
    }
}

#[derive(Default)]
struct Sse {
    buffer: Vec<u8>,
    input: Option<u32>,
    candidates: Option<u32>,
    thoughts: u32,
    cached: Option<u32>,
    finished: bool,
    visible: bool,
}
impl Sse {
    // Metadata may arrive incrementally. Counts are cumulative. With no
    // complete usage, leave the caller's conservative estimate in effect.
    fn usage(&self) -> Option<Usage> {
        Some(Usage {
            input_tokens: self.input?,
            output_tokens: self.candidates?.saturating_add(self.thoughts),
            cached_tokens: self.cached,
            cache_write_tokens: None,
        })
    }
    fn push(&mut self, bytes: &[u8], sink: &mut (dyn for<'a> FnMut(&'a str) + Send)) -> Result<()> {
        for &b in bytes {
            self.buffer.push(b);
            if self.buffer.len() > 8 * 1024 * 1024 {
                return Err(ProviderError::Stream);
            }
            if b == b'\n' && (self.buffer.ends_with(b"\n\n") || self.buffer.ends_with(b"\r\n\r\n"))
            {
                let event = std::str::from_utf8(&self.buffer).map_err(|_| ProviderError::Stream)?;
                let payload = event
                    .lines()
                    .filter_map(|line| line.strip_prefix("data:"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if payload.trim() == "[DONE]" {
                    self.finished = true
                } else if !payload.is_empty() {
                    let v: Value =
                        serde_json::from_str(&payload).map_err(|_| ProviderError::Stream)?;
                    if v.get("error").is_some()
                        || (v.get("candidates").is_none() && v.get("usageMetadata").is_none())
                    {
                        return Err(ProviderError::Stream);
                    }
                    let candidate = &v["candidates"][0];
                    if let Some(parts) = candidate["content"]["parts"].as_array() {
                        for part in parts {
                            if part["thought"] == true {
                                continue;
                            }
                            if let Some(text) = part["text"].as_str() {
                                self.visible |= !text.is_empty();
                                sink(text);
                            }
                        }
                    }
                    self.finished |= candidate["finishReason"].is_string();
                    if let Some(meta) = v.get("usageMetadata") {
                        let count = |name: &str| -> Result<Option<u32>> {
                            meta.get(name)
                                .map(|x| {
                                    x.as_u64()
                                        .and_then(|n| u32::try_from(n).ok())
                                        .ok_or(ProviderError::Stream)
                                })
                                .transpose()
                        };
                        self.input = count("promptTokenCount")?.or(self.input);
                        self.candidates = count("candidatesTokenCount")?.or(self.candidates);
                        self.thoughts = count("thoughtsTokenCount")?.unwrap_or(self.thoughts);
                        self.cached = count("cachedContentTokenCount")?.or(self.cached);
                    }
                }
                self.buffer.clear();
            }
        }
        Ok(())
    }
}
