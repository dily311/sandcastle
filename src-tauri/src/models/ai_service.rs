use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApiProfiles {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub format_type: String,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub custom_models: Vec<String>,
    #[serde(default)]
    pub verified: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptMessage {
    pub chat_options: ChatOptions,
    pub messages: Vec<PromptMessageItem>,
}

impl PromptMessage {
    pub fn total_tokens(&self) -> i64 {
        self.messages.iter().map(|m| m.token).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptRole {
    System,
    User,
    Assistant,
}

impl PromptRole {
    pub fn from_history(role: &str) -> Self {
        match role.to_ascii_lowercase().as_str() {
            "system" => Self::System,
            "assistant" | "ai" | "char" | "model" | "narrator" => Self::Assistant,
            _ => Self::User,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptMessageItem {
    pub role: PromptRole,
    pub content: String,
    pub token: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatOptions {
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
    pub stream: bool,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(skip)]
    pub prompt_cache: bool,
}

impl Default for ChatOptions {
    fn default() -> Self {
        Self {
            temperature: None,
            max_tokens: Some(1024),
            top_p: None,
            top_k: None,
            stream: true,
            reasoning_effort: None,
            prompt_cache: false,
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct VertexChatRequestAPIKey {
    pub service_account: String,
    pub location: String,
    pub project_id: String,
}
