use std::collections::HashMap;

pub const KEYS: &[(&str, &str)] = &[
    ("channel.scene", "Continue the scene naturally."),
    ("channel.dm", "Reply in a private message."),
    ("channel.group", "Reply to the group using only what everyone present knows."),
    ("channel.call", "Continue the phone call naturally."),
    ("channel.feed", "Write a post for the feed."),
];

#[derive(Debug, Clone, Default)]
pub struct PromptRegistry {
    overrides: HashMap<String, String>,
}

impl PromptRegistry {
    pub fn with_overrides(overrides: HashMap<String, String>) -> Self {
        Self { overrides }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.overrides
            .get(key)
            .map(String::as_str)
            .or_else(|| KEYS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
    }
}
