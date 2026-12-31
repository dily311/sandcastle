use super::*;
use crate::gemini_wire::body;
use gcp_auth::{CustomServiceAccount, TokenProvider};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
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
    pub usage: Option<Usage>,
}
impl ProviderCallError {
    pub(crate) fn unbilled(error: ProviderError) -> Self {
        Self {
            error,
            billing_certainty: BillingCertainty::DefinitivelyUnbilled,
            usage: None,
        }
    }
    pub(crate) fn uncertain(error: ProviderError) -> Self {
        Self {
            error,
            billing_certainty: BillingCertainty::Uncertain,
            usage: None,
        }
    }
    pub(crate) fn uncertain_with_usage(error: ProviderError, usage: Option<Usage>) -> Self {
        Self {
            error,
            billing_certainty: BillingCertainty::Uncertain,
            usage,
        }
    }
    pub(crate) fn unsent(err: &reqwest::Error) -> Self {
        if err.is_connect() {
            Self::unbilled(ProviderError::Unreachable)
        } else {
            Self::uncertain(ProviderError::Http)
        }
    }
}
pub type CallResult = std::result::Result<Option<Usage>, ProviderCallError>;

/// The library that signs in does not say whether it got through, but what kept it from it does.
fn sign_in_error(err: &(dyn std::error::Error + 'static)) -> ProviderError {
    let mut causes = std::iter::successors(Some(err), |e| e.source());
    if causes.any(|e| e.is::<std::io::Error>()) {
        ProviderError::Unreachable
    } else {
        ProviderError::Auth
    }
}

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
    pub fn project(&self) -> &str {
        &self.project
    }
    pub fn location(&self) -> &str {
        &self.location
    }
    fn digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.project.as_bytes());
        h.update([0]);
        h.update(self.location.as_bytes());
        h.update([0]);
        h.update(self.key.as_bytes());
        format!("{:x}", h.finalize())
    }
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
pub struct VertexAuthCache(Mutex<HashMap<(String, String), Arc<CustomServiceAccount>>>);
impl VertexAuthCache {
    /// A replace restore invalidates every previous profile reference.
    pub fn clear_all(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn clear(&self, id: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(k_id, _), _| k_id != id);
    }
    fn account(&self, id: &str, digest: &str, key: &str) -> Result<Arc<CustomServiceAccount>> {
        let mut map = self.0.lock().map_err(|_| ProviderError::Auth)?;
        let cache_key = (id.to_owned(), digest.to_owned());
        if let Some(a) = map.get(&cache_key) {
            return Ok(a.clone());
        }
        let a = Arc::new(CustomServiceAccount::from_json(key).map_err(|_| ProviderError::Auth)?);
        map.insert(cache_key, a.clone());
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
        wire::builder().build().map_err(|_| ProviderError::Http)
    }
    pub fn new(id: &str, credential: VertexCredential, cache: &VertexAuthCache) -> Result<Self> {
        let digest = credential.digest();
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
            auth: Auth::Google(cache.account(id, &digest, &key)?),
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
                    token.map(|t| t.as_str().to_owned()).map_err(|e| sign_in_error(&e)),
            },
            #[cfg(test)]
            Auth::Static(s) => Ok(s.clone()),
        }
    }
    fn model_url(&self, model: &str, method: &str) -> String {
        format!(
            "{}/v1/projects/{}/locations/{}/publishers/google/models/{model}:{method}",
            self.host, self.project, self.location
        )
    }
    /// An authorized request for a method that answers in one piece.
    pub(crate) async fn model_request(
        &self,
        model: &str,
        method: &str,
        cancel: &CancellationToken,
    ) -> Result<reqwest::RequestBuilder> {
        let token = tokio::time::timeout(std::time::Duration::from_secs(60), self.token(cancel))
            .await
            .map_err(|_| ProviderError::Auth)??;
        Ok(self
            .client
            .post(self.model_url(model, method))
            .bearer_auth(token))
    }
    async fn send(
        &self,
        req: &GenerateRequest,
        token: String,
        deadline: tokio::time::Instant,
        cancel: &CancellationToken,
        sink: &mut Sink<'_>,
    ) -> CallResult {
        let url = self.model_url(&req.model, "streamGenerateContent?alt=sse");
        let request = self.client.post(url).bearer_auth(token).json(&body(req));
        wire::stream_with_check(
            request,
            wire::Wire::Gemini,
            deadline,
            req.pre_send_check.as_ref(),
            req.first_poll_runner.as_ref(),
            cancel,
            sink,
        )
        .await
    }
}
#[async_trait::async_trait]
impl ProviderAdapter for VertexGeminiAdapter {
    async fn stream(&self, _: &PromptZones, _: &mut Sink<'_>) -> Result<()> {
        // Real generation requires an explicitly priced model and output cap.
        Err(ProviderError::Validation)
    }
    async fn list_models(&self, cancel: &CancellationToken) -> Result<Vec<String>> {
        let fetch = async {
            let bearer = self.token(cancel).await?;
            let url = format!("{}/v1beta1/publishers/google/models", self.host);
            let data = wire::list(
                self.client
                    .get(url)
                    .header("x-goog-user-project", &self.project)
                    .bearer_auth(bearer),
                cancel,
            )
            .await?;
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
            result = tokio::time::timeout(std::time::Duration::from_secs(30),fetch) => result.map_err(|_|ProviderError::Http)?,
        }
    }
    async fn stream_generate(
        &self,
        req: &GenerateRequest,
        cancel: &CancellationToken,
        sink: &mut Sink<'_>,
    ) -> CallResult {
        req.require_price("vertex", &self.location)
            .map_err(ProviderCallError::unbilled)?;
        if req.max_output_tokens == 0
            || req.temperature_milli.is_some_and(|t| t > 2000)
            || (req.zones.zone2_messages.is_empty() && req.zones.dynamic_context.is_empty())
        {
            return Err(ProviderCallError::unbilled(ProviderError::Validation));
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
        let token = tokio::time::timeout(std::time::Duration::from_secs(60), self.token(cancel))
            .await
            .map_err(|_| ProviderCallError::unbilled(ProviderError::Auth))?
            .map_err(ProviderCallError::unbilled)?;
        self.send(req, token, deadline, cancel, sink).await
    }
}
