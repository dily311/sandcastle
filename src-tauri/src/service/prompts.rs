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
        "Use <open id=\"id\">text</open>, <close id=\"id\"/>, <chapter title=\"title\">, and <note kind=\"intent|goal|rule|turn\" key=\"key\">text</note> to track story memory.",
    ),
    ("memory.relative_time", "days ago"),
    ("memory.diary", "Write a concise English diary entry from this person's point of view. Preserve uncertainty and beliefs from their own experience. Keep quoted dialogue in its original language and append [event seq: N] immediately after each quotation. Do not invent facts."),
    ("memory.diary_bundle", "Write a concise English summary of these dated diary entries from this person's point of view. Preserve uncertainty and beliefs, and do not add facts."),
    ("memory.chapter", "Write a concise English summary of this closed chapter from this person's point of view. Preserve uncertainty and beliefs from their experience. Keep quoted dialogue in its original language and append [event seq: N] immediately after each quotation. Do not invent facts."),
    (
        "memory.episode_extract",
        "Extract structured JSON memory from the transcript in a single pass. Return ONLY valid JSON with keys: world_episode ({title, summary, quotes}), world_facts ([{kind:'event'|'place'|'item'|'promise', fact_key, title, status:'ongoing'|'done'|'cancelled', detail, volatile, origin_seq}]), character_beliefs ([{owner_id, topic_key, value, detail, source_kind:'witnessed'|'heard'|'inferred', is_private, origin_seq}]), character_memories ([{owner_id, topic_key, op:'create'|'update'|'resolve'|'noop', summary, emotion, tension, is_private, origin_seq}]). Always use proper character names (never ambiguous pronouns). Preserve unresolved tension, awkwardness, hesitation, and exact original-language key quotes with [event seq: N]. Do not invent facts or smooth over conflict.",
    ),
    (
        "memory.arc_compress",
        "Compress these chronological Tier 1 episodes into one concise Tier 2 Arc summary for this exact visibility scope. Return ONLY valid JSON: {\"title\": \"...\", \"summary\": \"...\", \"quotes\": [\"...\"]}. Always use proper character names (never ambiguous pronouns). Preserve unresolved conflicts, emotional tension, promises, and exact original-language key quotes with [event seq: N]. Do not invent facts or mention events outside the provided episodes.",
    ),
    (
        "memory.chronicle_compress",
        "Compress these chronological Tier 2 Arc summaries into one concise Tier 3 Chronicle entry for this exact visibility scope. Return ONLY valid JSON: {\"title\": \"...\", \"summary\": \"...\", \"quotes\": [\"...\"]}. Always use proper character names (never ambiguous pronouns). Preserve long-term relationship shifts, unresolved tensions, and major milestones with [event seq: N]. Do not invent facts or mention events outside the provided arcs.",
    ),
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
