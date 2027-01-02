#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! Story automation definitions shared by storage, the IPC contract and the executor.
mod interpreter;
mod javascript;
#[cfg(feature = "heap-probe")]
pub use javascript::measure_thread_heap;
mod syntax;
pub use interpreter::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum ScriptLanguage {
    Stscript,
    Javascript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ScriptHook {
    Manual,
    StoryCreated,
    BeforeSend,
    BeforeGenerate,
    AfterReply,
    ClockChanged,
    DayChanged,
    PlaceChanged,
    VariablesChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ScriptRunStatus {
    Ok,
    Skipped,
    Cancelled,
    Error,
    Timeout,
    Denied,
    Unapproved,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScriptEffect {
    Set {
        key: String,
        #[cfg_attr(feature="specta",specta(type=ScriptValue))]
        value: Value,
    },
    Add {
        key: String,
        delta: f64,
    },
    Prompt {
        text: String,
    },
    Notice {
        text: String,
    },
    Narrate {
        text: String,
    },
    Draft {
        text: String,
        literal: bool,
    },
    CancelSend {
        reason: String,
    },
}

/// The JSON scalars accepted by Tavern variables. Specta's general JSON number
/// includes native 64-bit integers that cannot cross this IPC boundary.
#[cfg(feature = "specta")]
#[derive(specta::Type, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScriptValue {
    Text(String),
    Number(f64),
    Boolean(bool),
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptPermissions {
    pub read_vars: Vec<String>,
    pub write_vars: Vec<String>,
    pub inject_prompt: bool,
    pub emit_notice: bool,
    pub emit_narrate: bool,
    pub suggest_draft: bool,
    pub block_send: bool,
}

impl ScriptPermissions {
    pub fn can_read(&self, key: &str) -> bool {
        self.read_vars.iter().any(|v| v == "*" || v == key)
    }

    pub fn can_write(&self, key: &str) -> bool {
        self.write_vars.iter().any(|v| v == "*" || v == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoryScriptData {
    pub schema_version: u32,
    pub logical_id: String,
    pub language: ScriptLanguage,
    pub hooks: Vec<ScriptHook>,
    pub channels: Vec<String>,
    pub watch_vars: Vec<String>,
    pub permissions: ScriptPermissions,
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("Unsupported script schema")]
    SchemaVersion,
    #[error("Expected a UUID for logicalId")]
    LogicalId,
    #[error("Script exceeds its language's source byte limit")]
    SourceTooLarge,
    #[error("Missing, invalid or reserved channel")]
    Channel,
    #[error("Watching a variable requires read permission")]
    WatchVars,
}

/// Shared grammar behind story_core::validate_channel. Notices are internal story channels.
pub fn is_story_channel(channel: &str) -> bool {
    matches!(channel, "scene" | "feed")
        || channel.split_once(':').is_some_and(|(p, v)| {
            matches!(p, "dm" | "group" | "call" | "board" | "letter" | "notice")
                && !v.trim().is_empty()
                && !v.starts_with('\0')
        })
}

pub fn is_script_channel(channel: &str) -> bool {
    is_story_channel(channel) && !channel.starts_with("notice:")
}

impl StoryScriptData {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version != 1 {
            return Err(ValidationError::SchemaVersion);
        }
        uuid::Uuid::parse_str(&self.logical_id).map_err(|_| ValidationError::LogicalId)?;
        let max_bytes = match self.language {
            ScriptLanguage::Stscript => 16_384,
            ScriptLanguage::Javascript => 32_768,
        };
        if self.code.len() > max_bytes {
            return Err(ValidationError::SourceTooLarge);
        }
        if self.channels.is_empty()
            || self
                .channels
                .iter()
                .any(|c| c != "*" && !is_script_channel(c))
        {
            return Err(ValidationError::Channel);
        }
        if !self
            .watch_vars
            .iter()
            .all(|key| self.permissions.can_read(key))
        {
            return Err(ValidationError::WatchVars);
        }
        Ok(())
    }

    pub fn matches_hook(&self, hook: ScriptHook) -> bool {
        self.hooks.contains(&hook)
    }

    pub fn matches_channel(&self, channel: &str) -> bool {
        is_script_channel(channel)
            && self.channels.iter().any(|pattern| {
                pattern == "*"
                    || pattern == channel
                    || pattern
                        .strip_suffix(":*")
                        .is_some_and(|kind| channel.split_once(':').is_some_and(|(p, _)| p == kind))
            })
    }

    /// Array order is significant. Sort object keys even if another dependency enables
    /// serde_json's preserve_order feature in the application.
    pub fn approval_sha256(&self) -> String {
        let mut value = json!([
            self.logical_id,
            self.language,
            self.code,
            self.hooks,
            self.channels,
            self.watch_vars,
            self.permissions
        ]);
        value.sort_all_objects();
        format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
    }
}

pub fn script_order<'a>(
    sort_order: i32,
    order_key: &'a str,
    id: &'a str,
) -> (i32, &'a str, &'a str) {
    (sort_order, order_key, id)
}

#[cfg(test)]
mod tests;
