//! 어댑터·시나리오 시험용 가짜 공급자.
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{
    adapter::{AiProvider, Generation, OnDelta, ProviderCall},
    error::{AppError, ErrorCode, Result},
    models::ai_service::{ApiProfiles, PromptMessage},
};

#[derive(Debug, Clone)]
pub struct Captured {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Captured {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

pub enum Reply {
    Json(u16, Value),
    Sse(Vec<Vec<u8>>),
}

impl Reply {
    pub fn ok(v: Value) -> Self {
        Self::Json(200, v)
    }
    pub fn sse_lines(lines: &[&str]) -> Self {
        Self::Sse(lines.iter().map(|l| format!("{l}\n\n").into_bytes()).collect())
    }
}

pub struct FakeProvider {
    pub base: String,
    pub seen: Arc<Mutex<Vec<Captured>>>,
}

impl FakeProvider {
    pub fn requests(&self) -> Vec<Captured> {
        self.seen.lock().unwrap().clone()
    }
    pub fn last(&self) -> Captured {
        self.requests().pop().expect("요청이 없음")
    }
}

pub async fn serve(replies: Vec<Reply>) -> FakeProvider {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let queue = Arc::new(Mutex::new(replies.into_iter().collect::<VecDeque<_>>()));
    let (s, q) = (seen.clone(), queue);
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else { break };
            let (s, q) = (s.clone(), q.clone());
            tokio::spawn(async move { connection(sock, s, q).await });
        }
    });
    FakeProvider { base, seen }
}

async fn connection(mut sock: tokio::net::TcpStream, seen: Arc<Mutex<Vec<Captured>>>, queue: Arc<Mutex<VecDeque<Reply>>>) {
    let mut buf: Vec<u8> = vec![];
    loop {
        let head_end = loop {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break p + 4;
            }
            let mut tmp = [0u8; 65536];
            match sock.read(&mut tmp).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let mut lines = head.lines();
        let first: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        let headers: HashMap<String, String> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        while buf.len() < head_end + len {
            let mut tmp = [0u8; 65536];
            match sock.read(&mut tmp).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        let body = buf[head_end..head_end + len].to_vec();
        buf.drain(..head_end + len);
        seen.lock().unwrap().push(Captured {
            method: first.first().unwrap_or(&"").to_string(),
            path: first.get(1).unwrap_or(&"").to_string(),
            headers,
            body,
        });
        let reply = queue.lock().unwrap().pop_front();
        let ok = match reply {
            Some(Reply::Json(status, v)) => {
                let body = v.to_string();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                sock.write_all(head.as_bytes()).await.is_ok() && sock.write_all(body.as_bytes()).await.is_ok()
            }
            Some(Reply::Sse(chunks)) => {
                let mut ok = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n")
                    .await
                    .is_ok();
                for c in chunks {
                    ok = ok
                        && sock.write_all(format!("{:x}\r\n", c.len()).as_bytes()).await.is_ok()
                        && sock.write_all(&c).await.is_ok()
                        && sock.write_all(b"\r\n").await.is_ok();
                    let _ = sock.flush().await;
                    tokio::time::sleep(Duration::from_millis(4)).await;
                }
                ok && sock.write_all(b"0\r\n\r\n").await.is_ok()
            }
            None => sock.write_all(b"HTTP/1.1 500 X\r\nContent-Length: 0\r\n\r\n").await.is_ok(),
        };
        if !ok {
            return;
        }
    }
}

pub fn profile(base: &str, format_type: &str, model: &str) -> (reqwest::Client, ApiProfiles) {
    (
        reqwest::Client::new(),
        ApiProfiles {
            id: "p1".into(),
            name: "시험".into(),
            provider: format_type.into(),
            format_type: format_type.into(),
            base_url: base.into(),
            model: model.into(),
            custom_models: vec![],
            created_at: 0,
            updated_at: 0,
            verified: false,
        },
    )
}

#[derive(Debug, Clone)]
pub struct RecordedCall {
    pub model: String,
    pub format_type: String,
    pub prompt: PromptMessage,
}

#[derive(Debug, Clone)]
pub enum ScriptedReply {
    Text(String),
    Stream(Vec<String>),
    Generation { chunks: Vec<String>, generation: Generation },
    Error { code: ErrorCode, message: String, retryable: bool },
}

impl ScriptedReply {
    pub fn text(content: impl Into<String>) -> Self {
        Self::Text(content.into())
    }

    pub fn stream<I, S>(chunks: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::Stream(chunks.into_iter().map(Into::into).collect())
    }

    pub fn error(code: ErrorCode, message: impl Into<String>, retryable: bool) -> Self {
        Self::Error {
            code,
            message: message.into(),
            retryable,
        }
    }
}

/// 시나리오 시험용 결정적 가짜 `AiProvider`. 정해 둔 응답을 순서대로 돌려주고 받은 요청을 모두 기록한다.
#[derive(Default)]
pub struct ScriptedProvider {
    replies: Mutex<VecDeque<ScriptedReply>>,
    calls: Mutex<Vec<RecordedCall>>,
    models: Vec<String>,
}

impl ScriptedProvider {
    pub fn new(replies: impl IntoIterator<Item = ScriptedReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            calls: Mutex::new(vec![]),
            models: vec!["fake-model".into()],
        }
    }

    pub fn with_models<I, S>(mut self, models: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.models = models.into_iter().map(Into::into).collect();
        self
    }

    pub fn push(&self, reply: ScriptedReply) {
        self.replies.lock().unwrap().push_back(reply);
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    pub fn calls(&self) -> Vec<RecordedCall> {
        self.calls.lock().unwrap().clone()
    }

    pub fn last_call(&self) -> Option<RecordedCall> {
        self.calls.lock().unwrap().last().cloned()
    }
}

#[async_trait]
impl AiProvider for ScriptedProvider {
    async fn list_models(&self, _call: &ProviderCall<'_>) -> Result<Vec<String>> {
        Ok(self.models.clone())
    }

    async fn generate(&self, call: &ProviderCall<'_>, prompt: &PromptMessage, on_delta: &mut OnDelta<'_>) -> Result<Generation> {
        self.calls.lock().unwrap().push(RecordedCall {
            model: call.profile.model.clone(),
            format_type: call.profile.format_type.clone(),
            prompt: prompt.clone(),
        });
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| AppError::ai_provider(ErrorCode::AiProviderError, "예정된 가짜 응답이 없음", false))?;
        match reply {
            ScriptedReply::Text(text) => {
                if prompt.chat_options.stream && !text.is_empty() {
                    on_delta(&text);
                }
                Ok(Generation {
                    content: text,
                    finish_reason: Some("stop".into()),
                    ..Default::default()
                })
            }
            ScriptedReply::Stream(chunks) => {
                let mut content = String::new();
                for chunk in chunks {
                    if !chunk.is_empty() {
                        on_delta(&chunk);
                        content.push_str(&chunk);
                    }
                }
                Ok(Generation {
                    content,
                    finish_reason: Some("stop".into()),
                    ..Default::default()
                })
            }
            ScriptedReply::Generation { chunks, mut generation } => {
                let mut joined = String::new();
                for chunk in chunks {
                    if !chunk.is_empty() {
                        on_delta(&chunk);
                        joined.push_str(&chunk);
                    }
                }
                if generation.content.is_empty() {
                    generation.content = joined;
                }
                Ok(generation)
            }
            ScriptedReply::Error { code, message, retryable } => Err(AppError::ai_provider(code, message, retryable)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ai_service::{ChatOptions, PromptMessageItem, PromptRole};

    fn make_prompt(user_text: &str, stream: bool) -> PromptMessage {
        PromptMessage {
            chat_options: ChatOptions { stream, ..Default::default() },
            messages: vec![
                PromptMessageItem {
                    role: PromptRole::System,
                    content: "system prompt".into(),
                    token: 0,
                    images: vec![],
                },
                PromptMessageItem {
                    role: PromptRole::User,
                    content: user_text.into(),
                    token: 0,
                    images: vec![],
                },
            ],
        }
    }

    #[tokio::test]
    async fn scripted_provider_returns_responses_and_records_prompts() {
        let fake = ScriptedProvider::new([
            ScriptedReply::text("서점에서 5시에 만나자."),
            ScriptedReply::stream(["그때 ", "약속 ", "기억해."]),
            ScriptedReply::error(ErrorCode::AiProviderRateLimit, "limit", true),
        ]);
        let (http, prof) = profile("http://fake", "openai", "gpt-5");
        let call = ProviderCall {
            http: &http,
            profile: &prof,
            credential: "",
        };

        let mut deltas1 = vec![];
        let r1 = fake
            .generate(&call, &make_prompt("약속 몇 시야?", false), &mut |d| deltas1.push(d.to_string()))
            .await
            .unwrap();
        assert_eq!(r1.content, "서점에서 5시에 만나자.");
        assert!(deltas1.is_empty());

        let mut deltas2 = vec![];
        let r2 = fake
            .generate(&call, &make_prompt("기억나?", true), &mut |d| deltas2.push(d.to_string()))
            .await
            .unwrap();
        assert_eq!(r2.content, "그때 약속 기억해.");
        assert_eq!(deltas2, vec!["그때 ", "약속 ", "기억해."]);

        let err = fake.generate(&call, &make_prompt("세 번째", false), &mut |_| {}).await.unwrap_err();
        assert_eq!(err.to_response().code, ErrorCode::AiProviderRateLimit);

        // 예정된 응답이 끝나면 오류
        assert!(fake.generate(&call, &make_prompt("초과 호출", false), &mut |_| {}).await.is_err());

        assert_eq!(fake.call_count(), 4);
        let calls = fake.calls();
        assert_eq!(calls[0].model, "gpt-5");
        assert_eq!(calls[0].prompt.messages[1].content, "약속 몇 시야?");
        assert_eq!(calls[1].prompt.messages[1].content, "기억나?");
        assert_eq!(fake.last_call().unwrap().prompt.messages[1].content, "초과 호출");
    }
}
