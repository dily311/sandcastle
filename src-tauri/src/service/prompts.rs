use std::collections::HashMap;

pub const KEYS: &[(&str, &str)] = &[
    ("channel.scene", "Continue the scene naturally."),
    ("channel.dm", "Reply in a private message."),
    ("channel.group", "Reply to the group using only what everyone present knows."),
    ("channel.call", "Continue the phone call naturally."),
    ("channel.feed", "Write a post for the feed."),
    (
        "plugin.phone.scene",
        "Mark a scene transition with [[scene:description]] when the scene changes.",
    ),
    ("plugin.phone.tags", "You may include messages as <sms from=\"Person Name\">message</sms>."),
    (
        "plugin.memory.tags",
        "Use <open id=\"id\">text</open>, <close id=\"id\"/>, and <chapter title=\"title\"> to mark story memory.",
    ),
    ("memory.relative_time", "days ago"),
    ("memory.diary", "Write a concise English diary entry from this person's point of view. Preserve uncertainty and beliefs from their own experience. Keep quoted dialogue in its original language and append [event seq: N] immediately after each quotation. Do not invent facts."),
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
