use crate::*;
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{json, Value};
use std::{
    future::Future,
    net::IpAddr,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;

pub const MAX_SSE_FRAME_BYTES: usize = 512 * 1024;
pub const MAX_STREAM_TOTAL_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_MODELS_BODY_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const STUDIO: &str = "https://generativelanguage.googleapis.com";
pub(crate) const ANTHROPIC: &str = "https://api.anthropic.com";
pub(crate) const NOVELAI: &str = "https://text.novelai.net/oa/v1";
// The listing endpoint is empty for some subscription tiers.
const NOVELAI_MODELS: [&str; 2] = ["glm-4-6", "xialong-v1"];
/// What arrives while a model writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// Reasoning the provider keeps apart from the answer.
    Thought(&'a str),
}
impl<'a> Piece<'a> {
    pub fn text(self) -> &'a str {
        match self {
            Self::Text(text) => text,
            Self::Thought(_) => "",
        }
    }
}
pub type Sink<'a> = dyn for<'b> FnMut(Piece<'b>) + Send + 'a;
pub(crate) fn builder() -> reqwest::ClientBuilder {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .timeout(Duration::from_secs(600))
}
pub fn validate_openai_base_url(raw: &str) -> Result<String> {
    if raw.is_empty() {
        return Ok("https://api.openai.com/v1".into());
    }
    let invalid = ProviderError::Validation;
    let url = Url::parse(raw).map_err(|_| ProviderError::Validation)?;
    let authority = raw
        .split_once("://")
        .and_then(|(_, s)| s.split('/').next())
        .ok_or(ProviderError::Validation)?;
    if raw.contains('\\')
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || authority.contains('@')
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid);
    }
    let host = url.host_str().ok_or(ProviderError::Validation)?;
    match url.scheme() {
        "http"
            if matches!(host, "localhost" | "127.0.0.1" | "[::1]")
                && authority
                    .strip_prefix(host)
                    .is_some_and(|s| s.is_empty() || s.starts_with(':')) => {}
        "https"
            if url.domain().is_some()
                && host.contains('.')
                && host != "home.arpa"
                && ![".local", ".internal", ".home.arpa", ".localhost"]
                    .iter()
                    .any(|x| host.ends_with(x))
                && host.split('.').all(|s| {
                    !s.is_empty()
                        && s.len() <= 63
                        && !s.starts_with('-')
                        && !s.ends_with('-')
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }) => {}
        _ => return Err(invalid),
    }
    Ok(url.as_str().trim_end_matches('/').into())
}
fn global(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_documentation()
                || a == 0
                || a >= 224
                || a == 100 && (64..128).contains(&b)
                || a == 198 && matches!(b, 18 | 19)
                || a == 192 && matches!((b, c), (0, 0) | (88, 99)))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8)
                    || a == 0x2002
                    || a & 0xfff0 == 0x3ff0)
        }
    }
}
async fn pinned(url: &Url) -> Result<Client> {
    let host = url
        .host_str()
        .ok_or(ProviderError::Validation)?
        .trim_matches(['[', ']']);
    let port = url
        .port_or_known_default()
        .ok_or(ProviderError::Validation)?;
    let addrs: Vec<_> = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| ProviderError::Unreachable)?
    .map_err(|_| ProviderError::Unreachable)?
    .collect();
    if addrs.is_empty()
        || !addrs.iter().all(|a| {
            if url.scheme() == "http" {
                a.ip().is_loopback()
            } else {
                global(a.ip())
            }
        })
    {
        return Err(ProviderError::Validation);
    }
    builder()
        .resolve_to_addrs(host, &addrs)
        .build()
        .map_err(|_| ProviderError::Http)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wire {
    OpenAi,
    NovelAi,
    Gemini,
    Claude,
}
struct Endpoint {
    base: String,
    key: Option<String>,
    wire: Wire,
}
pub struct OpenAiCompatAdapter(Endpoint);
pub struct GeminiAiStudioAdapter(Endpoint);
pub struct ClaudeAdapter(Endpoint);
pub struct NovelAiAdapter(Endpoint);
impl OpenAiCompatAdapter {
    pub fn new(base: &str, key: Option<&str>) -> Result<Self> {
        let base = validate_openai_base_url(base)?;
        let key = if base.starts_with("http://") {
            None
        } else {
            Some(
                key.filter(|s| !s.is_empty())
                    .ok_or(ProviderError::SecretMissing)?
                    .to_owned(),
            )
        };
        Ok(Self(Endpoint {
            base,
            key,
            wire: Wire::OpenAi,
        }))
    }
}
macro_rules! fixed_endpoint {
    ($adapter:ident,$base:expr,$wire:expr) => {
        impl $adapter {
            pub fn new(base: &str, key: &str) -> Result<Self> {
                if !base.is_empty() || key.is_empty() {
                    return Err(ProviderError::Validation);
                }
                Ok(Self(Endpoint {
                    base: $base.into(),
                    key: Some(key.into()),
                    wire: $wire,
                }))
            }
            #[cfg(test)]
            fn new_with_test_endpoint(base: String, key: &str) -> Self {
                Self(Endpoint {
                    base,
                    key: Some(key.into()),
                    wire: $wire,
                })
            }
        }
    };
}
fixed_endpoint!(ClaudeAdapter, ANTHROPIC, Wire::Claude);
fixed_endpoint!(GeminiAiStudioAdapter, STUDIO, Wire::Gemini);
fixed_endpoint!(NovelAiAdapter, NOVELAI, Wire::NovelAi);
fn novelai_body(req: &GenerateRequest) -> Value {
    let mut body = json!({"model":req.model,"messages":openai_messages(req, false),"stream":true,
        "max_tokens":req.max_output_tokens,"enable_thinking":req.thinking_level.is_some()});
    if let Some(k) = req.top_k {
        body["top_k"] = k.into();
    }
    options(&mut body, req);
    body
}
/// Without `pictures` only the words are sent, for services that cannot look.
fn openai_messages(req: &GenerateRequest, pictures: bool) -> Vec<Value> {
    let mut messages = vec![];
    if !req.zones.fixed_system.is_empty() {
        messages.push(json!({"role":"system","content":req.zones.fixed_system}));
    }
    for m in wire_zone1_history(&req.zones)
        .into_iter()
        .chain(req.zones.suffix())
    {
        let content = if m.images.is_empty() || !pictures {
            json!(m.text)
        } else {
            let shown = m.images.iter().map(|i| {
                let url = format!("data:{};base64,{}", i.mime_type, i.data);
                json!({"type":"image_url","image_url":{"url":url}})
            });
            [json!({"type":"text","text":m.text})]
                .into_iter()
                .chain(shown)
                .collect()
        };
        messages.push(json!({"role":if m.model{"assistant"}else{"user"},"content":content}));
    }
    messages
}
fn openai_body(req: &GenerateRequest, host: &str) -> Value {
    let mut body = json!({"model":req.model,"messages":openai_messages(req, true),"stream":true});
    if matches!(
        host,
        "api.openai.com" | "openrouter.ai" | "integrate.api.nvidia.com" | "api.deepseek.com"
    ) {
        body["stream_options"] = json!({"include_usage":true});
    }
    let model = req.model.rsplit('/').next().unwrap_or_default();
    let cap = if ["gpt-5", "o1", "o3", "o4"]
        .iter()
        .any(|s| model.starts_with(s))
    {
        "max_completion_tokens"
    } else {
        "max_tokens"
    };
    body[cap] = req.max_output_tokens.into();
    if let Some(level) = &req.thinking_level {
        body["reasoning_effort"] = json!(level);
    }
    options(&mut body, req);
    body
}
fn options(body: &mut Value, req: &GenerateRequest) {
    if let Some(t) = req.temperature_milli {
        body["temperature"] = json!(f64::from(t) / 1000.0)
    }
    if let Some(p) = req.top_p {
        body["top_p"] = p.into();
    }
}
fn claude_body(req: &GenerateRequest) -> Value {
    let block = |text: &str, cache: bool| {
        let mut block = json!({"type":"text","text":text});
        if cache {
            block["cache_control"] = json!({"type":"ephemeral"})
        }
        block
    };
    let mut body = json!({"model":req.model,"max_tokens":req.max_output_tokens,"stream":true});
    let adaptive = claude_version(&req.model).is_none_or(|v| v >= (4, 7));
    if let Some(level) = req.thinking_level.as_ref().filter(|_| adaptive) {
        body["output_config"] = json!({"effort":level});
    }
    // These think anyway, and only leave out what they thought. The others are not made to think.
    if req.show_thoughts && claude_version(&req.model).is_some_and(|v| v >= (5, 0)) {
        body["thinking"] = json!({"type":"adaptive","display":"summarized"});
    }
    if !req.zones.fixed_system.is_empty() {
        body["system"] = json!([block(&req.zones.fixed_system, true)])
    }
    let history = wire_zone1_history(&req.zones);
    let n = history.len();
    body["messages"]=Value::Array(history.into_iter().chain(req.zones.suffix()).enumerate().map(|(i,m)|{
        let pictures = m.images.iter().map(|p| json!({"type":"image","source":{"type":"base64","media_type":p.mime_type,"data":p.data}}));
        let content: Vec<_> = pictures.chain([block(&m.text,i+1==n)]).collect();
        json!({"role":if m.model{"assistant"}else{"user"},"content":content})
    }).collect());
    // From 4.7 on, sampling parameters are an error.
    if !adaptive {
        options(&mut body, req);
    }
    body
}
/// `claude-haiku-4-5-20251001` is (4, 5). Names from before Claude 4 count as old.
pub(crate) fn claude_version(model: &str) -> Option<(u32, u32)> {
    let model = model.rsplit('/').next()?.strip_prefix("claude-")?;
    if model.starts_with(|c: char| c.is_ascii_digit()) {
        return Some((3, 0));
    }
    let mut parts = model.split(['-', '.']).skip(1).map(str::parse::<u32>);
    let major = parts.next()?.ok()?;
    let minor = parts.next().and_then(|n| n.ok()).filter(|n| *n < 100);
    Some((major, minor.unwrap_or(0)))
}
impl Endpoint {
    async fn request(&self, req: Option<&GenerateRequest>) -> Result<RequestBuilder> {
        let url = Url::parse(&self.base).map_err(|_| ProviderError::Validation)?;
        let client = if self.wire == Wire::OpenAi {
            pinned(&url).await?
        } else {
            builder().build().map_err(|_| ProviderError::Http)?
        };
        let request = if let Some(r) = req {
            let (path, body) = match self.wire {
                Wire::OpenAi => (
                    "/chat/completions".to_owned(),
                    openai_body(r, url.host_str().unwrap_or_default()),
                ),
                Wire::NovelAi => ("/chat/completions".into(), novelai_body(r)),
                Wire::Claude => ("/v1/messages".into(), claude_body(r)),
                Wire::Gemini => (
                    format!("/v1beta/models/{}:streamGenerateContent?alt=sse", r.model),
                    gemini_wire::body(r),
                ),
            };
            client.post(format!("{}{path}", self.base)).json(&body)
        } else {
            let path = match self.wire {
                Wire::OpenAi | Wire::NovelAi => "/models",
                Wire::Claude => "/v1/models",
                Wire::Gemini => "/v1beta/models?pageSize=1000",
            };
            client.get(format!("{}{path}", self.base))
        };
        let Some(key) = &self.key else {
            return Ok(request);
        };
        let mut header =
            reqwest::header::HeaderValue::from_str(key).map_err(|_| ProviderError::Auth)?;
        header.set_sensitive(true);
        Ok(match self.wire {
            Wire::OpenAi | Wire::NovelAi => request.bearer_auth(key),
            Wire::Claude => request
                .header("x-api-key", header)
                .header("anthropic-version", "2023-06-01"),
            Wire::Gemini => request.header("x-goog-api-key", header),
        })
    }
    async fn models(&self, cancel: &CancellationToken) -> Result<Vec<ListedModel>> {
        let data = list(self.request(None).await?, cancel).await?;
        let studio = self.wire == Wire::Gemini;
        let mut models: Vec<ListedModel> = data[if studio { "models" } else { "data" }]
            .as_array()
            .ok_or(ProviderError::Http)?
            .iter()
            .filter_map(|m| {
                if studio {
                    if !m["supportedGenerationMethods"]
                        .as_array()?
                        .iter()
                        .any(|v| v == "generateContent")
                    {
                        return None;
                    }
                    let id = m["name"].as_str()?.trim_start_matches("models/");
                    Some(prices::listed(m, id))
                } else {
                    Some(prices::listed(m, m["id"].as_str()?))
                }
            })
            .collect();
        if self.wire == Wire::NovelAi && models.is_empty() {
            models = NOVELAI_MODELS
                .map(|id| prices::listed(&Value::Null, id))
                .into();
        }
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }
    async fn generate(
        &self,
        r: &GenerateRequest,
        cancel: &CancellationToken,
        sink: &mut Sink<'_>,
    ) -> CallResult {
        if r.max_output_tokens == 0 || r.temperature_milli.is_some_and(|t| t > 2000) {
            return Err(ProviderCallError::unbilled(ProviderError::Validation));
        }
        let (kind, base) = match self.wire {
            Wire::OpenAi => ("openai", self.base.as_str()),
            Wire::Gemini => ("gemini", ""),
            Wire::Claude => ("claude", ""),
            Wire::NovelAi => ("novelai", ""),
        };
        r.require_price(kind, base)
            .map_err(ProviderCallError::unbilled)?;
        let request = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(ProviderCallError::unbilled(ProviderError::Cancelled)),
            res = self.request(Some(r)) => res.map_err(ProviderCallError::unbilled)?,
        };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(600);
        stream_with_check(
            request,
            self.wire,
            deadline,
            r.pre_send_check.as_ref(),
            r.first_poll_runner.as_ref(),
            cancel,
            sink,
        )
        .await
    }
}
macro_rules! adapter {
    ($name:ident) => {
        #[async_trait::async_trait]
        impl ProviderAdapter for $name {
            async fn stream(&self, _: &PromptZones, _: &mut Sink<'_>) -> Result<()> {
                // A real request requires a priced model and an output cap.
                Err(ProviderError::Validation)
            }
            async fn stream_generate(
                &self,
                r: &GenerateRequest,
                cancel: &CancellationToken,
                sink: &mut Sink<'_>,
            ) -> CallResult {
                self.0.generate(r, cancel, sink).await
            }
            async fn list_models(&self, cancel: &CancellationToken) -> Result<Vec<String>> {
                let models = self.catalog(cancel).await?;
                Ok(models.into_iter().map(|m| m.id).collect())
            }
            async fn catalog(&self, cancel: &CancellationToken) -> Result<Vec<ListedModel>> {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => Err(ProviderError::Cancelled),
                    result = tokio::time::timeout(Duration::from_secs(30), self.0.models(cancel)) =>
                        result.map_err(|_| ProviderError::Http)?,
                }
            }
        }
    };
}
adapter!(OpenAiCompatAdapter);
adapter!(ClaudeAdapter);
adapter!(GeminiAiStudioAdapter);
adapter!(NovelAiAdapter);
pub(crate) async fn list(req: RequestBuilder, cancel: &CancellationToken) -> Result<Value> {
    let read = async {
        let mut res = req
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| ProviderError::Http)?;
        if !res.status().is_success() {
            return Err(ProviderError::Http);
        }
        let mut bytes = vec![];
        while let Some(chunk) = res.chunk().await.map_err(|_| ProviderError::Http)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_MODELS_BODY_BYTES {
                return Err(ProviderError::Http);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| ProviderError::Http)
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ProviderError::Cancelled),
        result = read => result,
    }
}
pub(crate) async fn run_pre_send_check(
    check: Option<&PreSendCheck>,
    cancel: &CancellationToken,
) -> std::result::Result<Option<PreSendPermit>, ProviderCallError> {
    let Some(check) = check else {
        return Ok(None);
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ProviderCallError::unbilled(ProviderError::Cancelled)),
        res = tokio::time::timeout(Duration::from_secs(30), check()) => {
            match res {
                Ok(Ok(permit)) => Ok(Some(permit)),
                Ok(Err(err)) => Err(ProviderCallError::unbilled(err)),
                Err(_) => Err(ProviderCallError::unbilled(ProviderError::Stream)),
            }
        }
    }
}

pub(crate) struct StartedSend<F, E, M> {
    fut: Pin<Box<F>>,
    permit: Option<PreSendPermit>,
    first_poll_runner: Option<FirstPollRunner>,
    cancel: CancellationToken,
    started: Arc<AtomicBool>,
    polled: bool,
    map_err: M,
    _marker: std::marker::PhantomData<E>,
}

impl<F, T, E, M> StartedSend<F, E, M>
where
    F: Future<Output = std::result::Result<T, E>>,
    M: Fn(E) -> ProviderError,
{
    pub(crate) fn new(
        fut: F,
        permit: Option<PreSendPermit>,
        first_poll_runner: Option<FirstPollRunner>,
        cancel: CancellationToken,
        started: Arc<AtomicBool>,
        map_err: M,
    ) -> Self {
        Self {
            fut: Box::pin(fut),
            permit,
            first_poll_runner,
            cancel,
            started,
            polled: false,
            map_err,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<F, E, M> Unpin for StartedSend<F, E, M> {}

impl<F, T, E, M> Future for StartedSend<F, E, M>
where
    F: Future<Output = std::result::Result<T, E>>,
    M: Fn(E) -> ProviderError,
{
    type Output = std::result::Result<T, ProviderCallError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if !this.polled {
            this.polled = true;
            let mut poll_result: Option<Poll<std::result::Result<T, E>>> = None;
            let mut do_first_poll = || -> std::result::Result<(), ProviderError> {
                if this.cancel.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                this.started.store(true, Ordering::SeqCst);
                poll_result = Some(this.fut.as_mut().poll(cx));
                Ok(())
            };
            let run_res = if let Some(runner) = this.first_poll_runner.take() {
                runner(&mut do_first_poll)
            } else {
                do_first_poll()
            };
            // Always drop the pre-send permit synchronously before leaving the first poll.
            drop(this.permit.take());
            if let Err(err) = run_res {
                return Poll::Ready(Err(ProviderCallError::unbilled(err)));
            }
            return match poll_result {
                Some(Poll::Ready(Ok(val))) => Poll::Ready(Ok(val)),
                Some(Poll::Ready(Err(err))) => {
                    let mapped = (this.map_err)(err);
                    if this.started.load(Ordering::SeqCst) {
                        Poll::Ready(Err(ProviderCallError::uncertain(mapped)))
                    } else {
                        Poll::Ready(Err(ProviderCallError::unbilled(mapped)))
                    }
                }
                Some(Poll::Pending) | None => Poll::Pending,
            };
        }
        match this.fut.as_mut().poll(cx) {
            Poll::Ready(Ok(val)) => Poll::Ready(Ok(val)),
            Poll::Ready(Err(err)) => Poll::Ready(Err(ProviderCallError::uncertain((this.map_err)(
                err,
            )))),
            Poll::Pending => Poll::Pending,
        }
    }
}

pub(crate) async fn stream_with_check(
    req: RequestBuilder,
    wire: Wire,
    deadline: tokio::time::Instant,
    pre_send_check: Option<&PreSendCheck>,
    first_poll_runner: Option<&FirstPollRunner>,
    cancel: &CancellationToken,
    sink: &mut Sink<'_>,
) -> CallResult {
    if cancel.is_cancelled() {
        return Err(ProviderCallError::unbilled(ProviderError::Cancelled));
    }
    let permit = run_pre_send_check(pre_send_check, cancel).await?;
    let started = Arc::new(AtomicBool::new(false));
    let send_fut = StartedSend::new(
        req.send(),
        permit,
        first_poll_runner.cloned(),
        cancel.clone(),
        Arc::clone(&started),
        |e: reqwest::Error| {
            if e.is_connect() {
                ProviderError::Unreachable
            } else {
                ProviderError::Http
            }
        },
    );
    let mut res = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            return Err(if started.load(Ordering::SeqCst) {
                ProviderCallError::uncertain(ProviderError::Cancelled)
            } else {
                ProviderCallError::unbilled(ProviderError::Cancelled)
            });
        }
        _ = tokio::time::sleep_until(deadline) => {
            return Err(if started.load(Ordering::SeqCst) {
                ProviderCallError::uncertain(ProviderError::Stream)
            } else {
                ProviderCallError::unbilled(ProviderError::Stream)
            });
        }
        res = send_fut => match res {
            Ok(r) => r,
            Err(e) => {
                if matches!(e.error, ProviderError::Unreachable) {
                    return Err(ProviderCallError::unbilled(ProviderError::Unreachable));
                }
                return Err(e);
            }
        },
    };
    if !res.status().is_success() {
        return Err(match res.status().as_u16() {
            400 | 401 | 403 | 404 => ProviderCallError::unbilled(ProviderError::Http),
            _ => ProviderCallError::uncertain(ProviderError::Http),
        });
    }
    let mut s = Sse::default();
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                return Err(ProviderCallError::uncertain_with_usage(
                    ProviderError::Cancelled,
                    s.final_usage_snapshot,
                ));
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err(ProviderCallError::uncertain_with_usage(
                    ProviderError::Stream,
                    s.final_usage_snapshot,
                ));
            }
            chunk = res.chunk() => chunk,
        };
        let chunk = match next {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(_) => {
                return Err(ProviderCallError::uncertain_with_usage(
                    ProviderError::Stream,
                    s.final_usage_snapshot,
                ));
            }
        };
        if cancel.is_cancelled() {
            return Err(ProviderCallError::uncertain_with_usage(
                ProviderError::Cancelled,
                s.final_usage_snapshot,
            ));
        }
        if let Err(err) = s.push(wire, &chunk, sink) {
            return Err(ProviderCallError::uncertain_with_usage(
                err,
                s.final_usage_snapshot,
            ));
        }
    }
    if !s.finished || !s.visible || !s.buffer.is_empty() {
        return Err(ProviderCallError::uncertain_with_usage(
            ProviderError::Stream,
            s.final_usage_snapshot,
        ));
    }
    Ok(s.final_usage_snapshot)
}

#[derive(Default)]
pub(crate) struct Sse {
    buffer: Vec<u8>,
    total: usize,
    visible: bool,
    write: Option<u32>,
    pub input: Option<u32>,
    pub output: Option<u32>,
    pub cached: Option<u32>,
    pub thoughts: u32,
    pub finished: bool,
    pub saw_finish: bool,
    pub pending_usage: Option<Usage>,
    pub final_usage_snapshot: Option<Usage>,
}
pub(crate) fn count(v: &Value, key: &str) -> Result<Option<u32>> {
    v.get(key)
        .filter(|n| !n.is_null())
        .map(|x| {
            x.as_u64()
                .and_then(|n| n.try_into().ok())
                .ok_or(ProviderError::Stream)
        })
        .transpose()
}
impl Sse {
    #[cfg(test)]
    pub(crate) fn usage(&self, _wire: Wire) -> Option<Usage> {
        self.final_usage_snapshot
    }
    fn validated_usage(&self, wire: Wire) -> Option<Usage> {
        let u = Usage {
            input_tokens: self.input?,
            output_tokens: self.output?.checked_add(self.thoughts)?,
            cached_tokens: self.cached,
            cache_write_tokens: self.write,
            input_excludes_cache: wire == Wire::Claude,
        };
        u.validate_and_normalize().ok()?;
        Some(u)
    }
    pub fn emit(&mut self, v: &Value, sink: &mut Sink<'_>) -> bool {
        if let Some(text) = v.as_str().filter(|t| !t.is_empty()) {
            self.visible = true;
            sink(Piece::Text(text));
            return true;
        }
        false
    }
    /// A reply can end while the model still thinks. That much was said and paid for.
    pub fn think(&mut self, v: &Value, sink: &mut Sink<'_>) -> bool {
        if let Some(text) = v.as_str().filter(|t| !t.is_empty()) {
            self.visible = true;
            sink(Piece::Thought(text));
            return true;
        }
        false
    }
    fn frame(&mut self, wire: Wire, v: &Value, sink: &mut Sink<'_>) -> Result<()> {
        if v.get("error").is_some() {
            return Err(ProviderError::Stream);
        }
        match wire {
            Wire::Gemini => gemini_wire::delta(self, v, sink)?,
            Wire::Claude => match v["type"].as_str() {
                Some("message_start") => {
                    let u = &v["message"]["usage"];
                    self.input = count(u, "input_tokens")?;
                    self.cached = count(u, "cache_read_input_tokens")?;
                    self.write = count(u, "cache_creation_input_tokens")?;
                }
                Some("content_block_delta") => match v["delta"]["type"].as_str() {
                    Some("text_delta") => {
                        if self.emit(&v["delta"]["text"], sink) {
                            self.pending_usage = None;
                        }
                    }
                    Some("thinking_delta") => {
                        if self.think(&v["delta"]["thinking"], sink) {
                            self.pending_usage = None;
                        }
                    }
                    _ => {}
                },
                Some("message_delta") => {
                    let frame_out = count(&v["usage"], "output_tokens")?;
                    self.output = frame_out.or(self.output);
                    let valid = if frame_out.is_some() {
                        self.validated_usage(Wire::Claude)
                    } else {
                        None
                    };
                    self.pending_usage = valid;
                    let has_stop_reason = v["delta"]["stop_reason"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty());
                    if has_stop_reason {
                        if let Some(u) = valid {
                            self.final_usage_snapshot = Some(u);
                        }
                    }
                }
                Some("message_stop") => {
                    self.finished = true;
                    if let Some(u) = self.pending_usage {
                        self.final_usage_snapshot = Some(u);
                    }
                }
                Some("error") => return Err(ProviderError::Stream),
                _ => {}
            },
            Wire::OpenAi | Wire::NovelAi => {
                let choice = &v["choices"][0];
                let delta = &choice["delta"];
                // Some services send the same words under both names.
                let thought = Some(&delta["reasoning_content"]).filter(|t| t.is_string());
                let emitted_thought = self.think(thought.unwrap_or(&delta["reasoning"]), sink);
                let emitted_text = self.emit(&delta["content"], sink);
                if emitted_thought || emitted_text {
                    self.pending_usage = None;
                }
                if choice["finish_reason"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    self.saw_finish = true;
                }
                if let Some(u) = v.get("usage").filter(|v| !v.is_null()) {
                    let frame_input = count(u, "prompt_tokens")?;
                    let frame_output = count(u, "completion_tokens")?;
                    let frame_cached = count(&u["prompt_tokens_details"], "cached_tokens")?
                        .or(count(u, "prompt_cache_hit_tokens")?)
                        .or(count(u, "cached_tokens")?);
                    let valid = match (frame_input, frame_output) {
                        (Some(input_tokens), Some(output_tokens)) => {
                            let candidate = Usage {
                                input_tokens,
                                output_tokens,
                                cached_tokens: frame_cached,
                                cache_write_tokens: None,
                                input_excludes_cache: false,
                            };
                            candidate.validate_and_normalize().ok().map(|_| candidate)
                        }
                        _ => None,
                    };
                    self.pending_usage = valid;
                    if self.saw_finish {
                        if let Some(valid_u) = valid {
                            self.final_usage_snapshot = Some(valid_u);
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn push(&mut self, wire: Wire, bytes: &[u8], sink: &mut Sink<'_>) -> Result<()> {
        self.total = self.total.saturating_add(bytes.len());
        if self.total > MAX_STREAM_TOTAL_BYTES {
            return Err(ProviderError::Stream);
        }
        for &b in bytes {
            if self.buffer.len() >= MAX_SSE_FRAME_BYTES {
                return Err(ProviderError::Stream);
            }
            self.buffer.push(b);
            if b == b'\n' && (self.buffer.ends_with(b"\n\n") || self.buffer.ends_with(b"\r\n\r\n"))
            {
                let payload = std::str::from_utf8(&self.buffer)
                    .map_err(|_| ProviderError::Stream)?
                    .lines()
                    .filter_map(|s| s.strip_prefix("data:"))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.buffer.clear();
                if payload.trim() == "[DONE]" && matches!(wire, Wire::OpenAi | Wire::NovelAi) {
                    self.finished = true;
                    if let Some(u) = self.pending_usage {
                        self.final_usage_snapshot = Some(u);
                    }
                } else if !payload.is_empty() {
                    self.frame(
                        wire,
                        &serde_json::from_str(&payload).map_err(|_| ProviderError::Stream)?,
                        sink,
                    )?;
                }
            }
        }
        Ok(())
    }
}
