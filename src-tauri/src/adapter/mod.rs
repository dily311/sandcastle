//! AI 공급자 어댑터.
use async_trait::async_trait;
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;

use crate::{
    error::{AppError, ErrorCode, Result},
    models::ai_service::{ApiProfiles, PromptMessage, PromptRole},
};

pub mod claude_adapter;
pub mod gemini_adapter;
pub mod openai_adapter;
pub mod vertexai_adapter;

pub mod capabilities;
pub mod catalog;
#[cfg(test)]
pub mod testutil;

mod sse;

pub struct ProviderCall<'a> {
    pub http: &'a Client,
    pub profile: &'a ApiProfiles,
    pub credential: &'a str,
}

impl ProviderCall<'_> {
    pub fn url(&self, path: &str) -> String {
        format!("{}/{}", self.profile.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }
}

pub type OnDelta<'a> = dyn for<'s> FnMut(&'s str) + Send + 'a;

#[derive(Debug, Clone, Default)]
pub struct Generation {
    pub content: String,
    pub finish_reason: Option<String>,
    pub usage: Option<(u64, u64)>,
    pub cached_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub input_excludes_cache: bool,
}

impl Generation {
    pub fn prompt_tokens(&self) -> Option<u64> {
        let (i, _) = self.usage?;
        Some(if self.input_excludes_cache {
            i + self.cached_tokens.unwrap_or(0) + self.cache_write_tokens.unwrap_or(0)
        } else {
            i
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EmbedTask {
    #[default]
    Document,
    Query,
}

pub struct EmbedRequest<'a> {
    pub model: &'a str,
    pub inputs: &'a [String],
    pub task: EmbedTask,
    pub dimensions: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Embeddings {
    pub vectors: Vec<Vec<f32>>,
    pub tokens: Option<u64>,
}

pub(crate) fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
}

pub(crate) fn unsupported(what: &str, why: &str) -> AppError {
    AppError::ai_provider(
        ErrorCode::AiFeatureUnsupported,
        format!("이 API 형식은 {what}을(를) 지원하지 않음: {why}"),
        false,
    )
}

pub(crate) fn usage_from(v: &serde_json::Value, input_key: &str, output_key: &str) -> Option<(u64, u64)> {
    let i = v.get(input_key).and_then(serde_json::Value::as_u64);
    let o = v.get(output_key).and_then(serde_json::Value::as_u64);
    (i.is_some() || o.is_some()).then(|| (i.unwrap_or(0), o.unwrap_or(0)))
}

#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn list_models(&self, call: &ProviderCall<'_>) -> Result<Vec<String>>;

    async fn generate(&self, call: &ProviderCall<'_>, prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation>;

    async fn embed(&self, _call: &ProviderCall<'_>, _req: &EmbedRequest<'_>) -> Result<Embeddings> {
        Err(unsupported("임베딩", "이 공급자에는 임베딩 API가 없음"))
    }
}

/// 공급자 이름(설정의 provider)을 어댑터 형식으로
pub fn format_of(provider: &str) -> Option<&'static str> {
    Some(match provider.to_ascii_lowercase().as_str() {
        "openai" | "openrouter" | "deepseek" | "ollama" | "lmstudio" | "local" => "openai",
        "anthropic" | "claude" => "anthropic",
        "google" | "gemini" => "gemini",
        "vertexai" | "vertex" => "vertexai",
        _ => return None,
    })
}

pub fn provider_for(format_type: &str) -> Result<&'static dyn AiProvider> {
    static OPENAI: openai_adapter::OpenAIClient = openai_adapter::OpenAIClient;
    static CLAUDE: claude_adapter::ClaudeClient = claude_adapter::ClaudeClient;
    static GEMINI: gemini_adapter::GeminiClient = gemini_adapter::GeminiClient;
    static VERTEX: vertexai_adapter::VertexAIClient = vertexai_adapter::VertexAIClient;

    match format_type {
        "openai" => Ok(&OPENAI),
        "anthropic" => Ok(&CLAUDE),
        "gemini" => Ok(&GEMINI),
        "vertexai" => Ok(&VERTEX),
        other => Err(AppError::validation(format!("지원하지 않는 API 형식입니다: {other}"), None)),
    }
}

pub(crate) struct Turn {
    pub role: PromptRole,
    pub content: String,
    pub images: Vec<String>,
}

pub(crate) fn load_image(path: &str) -> Option<(String, String)> {
    use base64::Engine;
    const MAX: u64 = 20 * 1024 * 1024;
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX {
        eprintln!("[ai] 첨부 이미지가 너무 커서 건너뜀: {path}");
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    };
    Some((mime.to_string(), base64::engine::general_purpose::STANDARD.encode(bytes)))
}

pub(crate) fn split_system(prompt: &PromptMessage) -> (Option<String>, Vec<Turn>) {
    let mut system_parts: Vec<&str> = vec![];
    let mut turns: Vec<Turn> = vec![];
    let mut leading = true;

    for m in &prompt.messages {
        if m.content.trim().is_empty() && m.images.is_empty() {
            continue;
        }
        if leading && m.role == PromptRole::System && m.images.is_empty() {
            system_parts.push(&m.content);
            continue;
        }
        leading = false;
        let role = match m.role {
            PromptRole::System => PromptRole::User,
            r => r,
        };
        match turns.last_mut() {
            Some(last) if last.role == role => {
                if !m.content.trim().is_empty() {
                    last.content.push_str("\n\n");
                    last.content.push_str(&m.content);
                }
                last.images.extend(m.images.iter().cloned());
            }
            _ => turns.push(Turn {
                role,
                content: m.content.clone(),
                images: m.images.clone(),
            }),
        }
    }

    if turns.first().map(|t| t.role) != Some(PromptRole::User) {
        turns.insert(
            0,
            Turn {
                role: PromptRole::User,
                content: "[Start]".to_string(),
                images: vec![],
            },
        );
    }

    let system = if system_parts.is_empty() { None } else { Some(system_parts.join("\n\n")) };
    (system, turns)
}

pub(crate) fn net_err(e: reqwest::Error) -> AppError {
    if e.is_timeout() {
        AppError::ai_provider(ErrorCode::AiProviderTimeout, "AI 서버 응답 시간이 초과되었습니다", true)
    } else if e.is_connect() {
        AppError::ai_provider(ErrorCode::AiProviderConnectionFailed, format!("AI 서버에 연결할 수 없습니다: {e}"), true)
    } else {
        AppError::ai_provider(ErrorCode::AiProviderError, e.to_string(), false)
    }
}

pub(crate) async fn ensure_success(resp: Response) -> Result<Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    Err(http_error(status, &body))
}

pub(crate) fn http_error(status: StatusCode, body: &str) -> AppError {
    let detail = provider_message(body);
    let (code, retryable, label) = match status.as_u16() {
        401 | 403 => (ErrorCode::AiProviderAuthFailed, false, "API 인증에 실패했습니다"),
        404 => (ErrorCode::AiProviderModelNotFound, false, "요청한 모델을 찾을 수 없습니다"),
        408 => (ErrorCode::AiProviderTimeout, true, "AI 서버 응답 시간이 초과되었습니다"),
        429 => (ErrorCode::AiProviderRateLimit, true, "API 요청 한도를 초과했습니다"),
        500..=599 => (ErrorCode::AiProviderError, true, "AI 서버에서 오류가 발생했습니다"),
        _ => (ErrorCode::AiProviderError, false, "AI 요청이 거부되었습니다"),
    };
    let message = if detail.is_empty() {
        format!("{label} ({status})")
    } else {
        format!("{label} ({status}): {detail}")
    };
    AppError::AiProvider {
        code,
        message,
        retryable,
        details: Some(serde_json::json!({ "status": status.as_u16() })),
    }
}

fn provider_message(body: &str) -> String {
    let msg = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.trim().to_string());
    truncate(&msg, 500)
}

pub(crate) fn parse_err(what: &str, e: impl std::fmt::Display) -> AppError {
    AppError::ai_provider(ErrorCode::AiProviderError, format!("{what} 응답을 해석할 수 없습니다: {e}"), false)
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_tokens_counts_cache_only_when_provider_excludes_it() {
        let claude = Generation {
            usage: Some((100, 10)),
            cached_tokens: Some(2000),
            cache_write_tokens: Some(300),
            input_excludes_cache: true,
            ..Default::default()
        };
        assert_eq!(claude.prompt_tokens(), Some(2400));
        let openai = Generation {
            usage: Some((2400, 10)),
            cached_tokens: Some(2000),
            ..Default::default()
        };
        assert_eq!(openai.prompt_tokens(), Some(2400));
        assert_eq!(Generation::default().prompt_tokens(), None);
    }

    #[test]
    fn http_error_maps_status_and_message() {
        let e = http_error(StatusCode::TOO_MANY_REQUESTS, r#"{"error":{"message":"slow down"}}"#);
        let r = e.to_response();
        assert_eq!(r.code, ErrorCode::AiProviderRateLimit);
        assert!(r.retryable);
        assert!(r.message.contains("slow down"));

        let r = http_error(StatusCode::UNAUTHORIZED, "nope").to_response();
        assert_eq!(r.code, ErrorCode::AiProviderAuthFailed);
        assert!(!r.retryable);
    }

    #[test]
    fn split_system_merges_turns() {
        use crate::models::ai_service::{ChatOptions, PromptMessageItem};
        let item = |role, c: &str| PromptMessageItem {
            images: vec![],
            role,
            content: c.into(),
            token: 0,
        };
        let prompt = PromptMessage {
            chat_options: ChatOptions::default(),
            messages: vec![
                item(PromptRole::System, "rules"),
                item(PromptRole::System, "char"),
                item(PromptRole::Assistant, "hello"),
                item(PromptRole::User, "hi"),
                item(PromptRole::System, "note"),
                item(PromptRole::Assistant, "ok"),
            ],
        };
        let (system, turns) = split_system(&prompt);
        assert_eq!(system.as_deref(), Some("rules\n\nchar"));
        let shape: Vec<_> = turns.iter().map(|t| (t.role, t.content.as_str())).collect();
        assert_eq!(
            shape,
            vec![
                (PromptRole::User, "[Start]"),
                (PromptRole::Assistant, "hello"),
                (PromptRole::User, "hi\n\nnote"),
                (PromptRole::Assistant, "ok"),
            ]
        );
    }

    #[test]
    fn images_reach_every_request_format() {
        use crate::models::ai_service::{ChatOptions, PromptMessageItem};
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("x.png");
        std::fs::write(&png, [137u8, 80, 78, 71]).unwrap();
        let png = png.to_string_lossy().into_owned();
        let prompt = PromptMessage {
            chat_options: ChatOptions::default(),
            messages: vec![
                PromptMessageItem {
                    images: vec![],
                    role: PromptRole::System,
                    content: "rules".into(),
                    token: 0,
                },
                PromptMessageItem {
                    images: vec![png.clone(), "missing.png".into()],
                    role: PromptRole::User,
                    content: "look".into(),
                    token: 0,
                },
            ],
        };
        let (_, turns) = split_system(&prompt);
        assert_eq!(turns[0].images.len(), 2);

        let openai = openai_adapter::OpenAIClient::body("m", &prompt).to_string();
        assert!(openai.contains("data:image/png;base64,iVBORw=="), "{openai}");
        let claude = claude_adapter::ClaudeClient::body("m", &prompt).to_string();
        assert!(
            claude.contains(r#""media_type":"image/png""#) && claude.contains(r#""text":"look""#),
            "{claude}"
        );
        let gemini = gemini_adapter::gemini_body(&prompt).to_string();
        assert!(gemini.contains("inlineData") && !gemini.contains("missing"), "{gemini}");
    }

    #[test]
    fn unknown_format_is_rejected() {
        assert!(provider_for("openai").is_ok());
        for name in ["openrouter", "OpenRouter", "deepseek", "ollama", "lmstudio", "local", "OpenAI"] {
            assert_eq!(format_of(name), Some("openai"), "{name}");
        }
        assert_eq!(format_of("VertexAI"), Some("vertexai"));
        assert_eq!(format_of("Anthropic"), Some("anthropic"));
        assert_eq!(format_of("google"), Some("gemini"));
        assert_eq!(format_of("elevenlabs"), None);
        for name in ["openrouter", "VertexAI", "Anthropic", "google"] {
            assert!(provider_for(format_of(name).unwrap()).is_ok());
        }
        assert!(provider_for("unknown").is_err());
    }
}
