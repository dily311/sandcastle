use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCategory {
    Validation,
    AiProvider,
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InternalError,
    InvalidInput,
    AiProviderError,
    AiProviderRateLimit,
    AiProviderAuthFailed,
    AiProviderModelNotFound,
    AiProviderTimeout,
    AiProviderConnectionFailed,
    AiFeatureUnsupported,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppErrorResponse {
    pub code: ErrorCode,
    pub category: ErrorCategory,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub details: Option<Value>,
}

#[derive(Error, Debug, specta::Type)]
pub enum AppError {
    #[error("validation error: {message}")]
    Validation { code: ErrorCode, message: String, details: Option<Value> },

    #[error("ai provider error: {message}")]
    AiProvider {
        code: ErrorCode,
        message: String,
        retryable: bool,
        details: Option<Value>,
    },

    #[error("internal error: {message}")]
    Internal { message: String },
}

impl AppError {
    pub fn to_response(&self) -> AppErrorResponse {
        let (code, category, message, retryable, details) = match self {
            Self::Validation { code, message, details } => (*code, ErrorCategory::Validation, message.clone(), false, details.clone()),
            Self::AiProvider {
                code,
                message,
                retryable,
                details,
            } => (*code, ErrorCategory::AiProvider, message.clone(), *retryable, details.clone()),
            Self::Internal { message } => (ErrorCode::InternalError, ErrorCategory::Internal, message.clone(), false, None),
        };
        AppErrorResponse {
            code,
            category,
            message,
            retryable,
            details,
        }
    }

    pub fn validation(message: impl Into<String>, details: Option<Value>) -> Self {
        Self::Validation {
            code: ErrorCode::InvalidInput,
            message: message.into(),
            details,
        }
    }

    pub fn ai_provider(code: ErrorCode, message: impl Into<String>, retryable: bool) -> Self {
        Self::AiProvider {
            code,
            message: message.into(),
            retryable,
            details: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal { message: message.into() }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_response().serialize(serializer)
    }
}
