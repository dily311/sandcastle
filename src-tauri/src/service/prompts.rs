use std::collections::HashMap;

pub const KEYS: &[(&str, &str)] = &[
    ("channel.scene", "Continue the scene naturally."),
    ("channel.author_note", "[Author's note]\n{{note}}"),
    ("channel.scene.cast", "Write a single reply as the host card. The user is present with these characters only: {{present}}. Use only their shared experience. A mention does not bring anyone into the scene."),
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
    ("memory.diary_bundle", "Write a concise English summary of these dated diary entries from this person's point of view. Preserve uncertainty and beliefs, and do not add facts."),
    ("memory.chapter", "Write a concise English summary of this closed chapter from this person's point of view. Preserve uncertainty and beliefs from their experience. Keep quoted dialogue in its original language and append [event seq: N] immediately after each quotation. Do not invent facts."),
];

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptInfo {
    pub key: String,
    pub value: String,
    pub overridden: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PromptRegistry {
    overrides: HashMap<String, String>,
}

impl PromptRegistry {
    pub fn with_overrides(overrides: HashMap<String, String>) -> Self {
        Self { overrides }
    }

    pub fn from_store(store: &story::Store) -> story::Result<Self> {
        Ok(Self::with_overrides(store.prompt_overrides()?))
    }

    pub fn list(&self) -> Vec<(String, String, bool)> {
        KEYS.iter()
            .map(|(key, default)| {
                let custom = self.overrides.get(*key);
                ((*key).to_owned(), custom.cloned().unwrap_or_else(|| (*default).to_owned()), custom.is_some())
            })
            .collect()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.overrides
            .get(key)
            .map(String::as_str)
            .or_else(|| KEYS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
    }
}
