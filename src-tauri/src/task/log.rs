use crate::models::ai_service::PromptMessage;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AppLogEntry {
    #[specta(type = f64)]
    pub time: i64,
    pub level: &'static str,
    pub source: &'static str,
    pub message: &'static str,
}

#[derive(Default, Clone)]
pub struct AppLog(Arc<Mutex<VecDeque<AppLogEntry>>>);

impl AppLog {
    pub fn push(&self, level: &'static str, source: &'static str, message: &'static str) {
        let mut entries = self.0.lock().unwrap();
        entries.push_back(AppLogEntry {
            time: chrono::Utc::now().timestamp_millis(),
            level,
            source,
            message,
        });
        if entries.len() > 500 {
            entries.pop_front();
        }
    }

    pub fn tail(&self, limit: u32) -> Vec<AppLogEntry> {
        self.0.lock().unwrap().iter().rev().take(limit as usize).cloned().collect()
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

pub fn request_summary(prompt: &PromptMessage) -> String {
    let messages = prompt
        .messages
        .iter()
        .map(|m| {
            serde_json::json!({
                "role":m.role,
                "content":format!("{} characters",m.content.chars().count()),
                "images":m.images.len()
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({"messages":messages,"stream":prompt.chat_options.stream,"maxTokens":prompt.chat_options.max_tokens}).to_string()
}

pub fn finish_reason(reason: &str) -> &'static str {
    match reason.to_ascii_lowercase().as_str() {
        "stop" => "stop",
        "end_turn" => "end_turn",
        "stop_sequence" => "stop_sequence",
        "max_tokens" => "max_tokens",
        "length" => "length",
        "safety" => "safety",
        "content_filter" => "content_filter",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_log_is_bounded_and_only_known_finish_reasons_survive() {
        let log = AppLog::default();
        log.push("warn", "app", "old");
        for _ in 0..500 {
            log.push("info", "app", "new");
        }
        let entries = log.tail(u32::MAX);
        assert_eq!(entries.len(), 500);
        assert!(entries.iter().all(|e| e.message == "new"));
        assert_eq!(finish_reason("Authorization: Bearer token"), "other");
        assert_eq!(finish_reason("MAX_TOKENS"), "max_tokens");
    }
}
