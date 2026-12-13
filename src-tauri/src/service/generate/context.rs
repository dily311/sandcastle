use super::{PromptMessage, PromptRole, Resources};

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SystemParts {
    pub world_info: u32,
    pub base: u32,
    pub plugins: u32,
    #[serde(skip)]
    pub stable_prefix_tokens: u32,
    #[serde(skip)]
    pub has_dynamic_wi_before_chat: bool,
    #[serde(skip)]
    pub memory_before_chat: bool,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub used: Option<u32>,
    pub system: u32,
    pub system_parts: SystemParts,
    pub history: u32,
    pub history_count: u32,
    pub limit: u32,
    pub reserved: u32,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    pub api_format: Option<String>,
    pub base_url: Option<String>,
    pub plugins: Vec<PluginPromptUse>,
    pub memory_recall: Option<RecallMeta>,
    pub memory_graph_recall: Option<GraphRecallMeta>,
    pub summary: Option<SummaryUse>,
    pub memory_summary: Option<SummaryApplied>,
    pub unsummarized_dropped: u32,
    pub cache: Option<ContextCacheDiag>,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginPromptUse {
    pub plugin_id: String,
    pub name: String,
    pub blocks: u32,
    pub tokens: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecallMeta {
    pub status: String,
    pub reason: Option<String>,
    pub hits: Vec<MemoryRef>,
    pub tokens: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRef {
    pub conversation_id: String,
    pub conversation_title: String,
    pub first_message_id: String,
    pub last_message_id: String,
    pub score: Option<f64>,
    pub tokens: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecallMeta {
    pub status: String,
    pub reason: Option<String>,
    pub hits: Vec<GraphRecallHit>,
    pub tokens: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GraphRecallHit {
    pub node_id: String,
    pub content: String,
    pub score: Option<f64>,
    pub via: String,
    pub tokens: u32,
    pub quote: Option<String>,
    pub quote_message_id: Option<String>,
    pub quote_conversation_id: Option<String>,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryUse {
    pub rev: u32,
    pub tokens: u32,
    pub covered_count: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SummaryApplied {
    pub excluded: u32,
    pub chunks: u32,
    pub tokens: u32,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextCacheDiag {
    pub stable_prefix_tokens: u32,
    pub history_truncated: bool,
    pub mid_chat_injection: bool,
    pub has_volatile_time_macro: bool,
    pub has_dynamic_wi_before_chat: bool,
    pub has_vars_in_system: bool,
    pub last_cached_tokens: Option<u32>,
    pub last_model: Option<String>,
    pub last_response_at: Option<f64>,
    pub prefix_changed: bool,
    pub prefix_changed_parts: Vec<String>,
    pub last_miss_changed_parts: Vec<String>,
    pub last_miss_gap_ms: Option<f64>,
    pub had_earlier_hit: bool,
    pub memory_static_changed: bool,
    pub memory_cache_break_reason: Option<String>,
    pub recent: Vec<CacheTurn>,
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheTurn {
    pub message_id: String,
    pub at: Option<f64>,
    pub model: Option<String>,
    pub input_tokens: Option<u32>,
    pub cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
}

pub(super) fn tokens(text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    tiktoken::get_encoding("cl100k_base").map_or_else(|| text.chars().count(), |enc| enc.count(text)) as u32
}

/// 프리셋의 컨텍스트 크기(토큰). 정하지 않았으면 8192, 0은 제한 없음(1.0과 같다)
pub(super) fn context_limit(preset: Option<&tavern::Preset>) -> u32 {
    match preset.and_then(|p| {
        ["context_size", "contextSize", "openai_max_context"]
            .iter()
            .find_map(|key| p.settings[key].as_u64().or_else(|| p.raw[key].as_u64()))
    }) {
        Some(0) => u32::MAX,
        Some(n) => u32::try_from(n).unwrap_or(u32::MAX),
        None => 8192,
    }
}

impl ContextUsage {
    pub(super) fn from_prompt(prompt: &PromptMessage, mut parts: SystemParts, data: &Resources) -> Self {
        let mut usage = Self {
            used: Some(prompt.total_tokens() as u32),
            reserved: prompt.chat_options.max_tokens.unwrap_or_default(),
            limit: context_limit(data.preset.as_ref()),
            preset_id: data.preset_id.clone(),
            preset_name: data.preset_name.clone(),
            api_format: data.profile.as_ref().and_then(|p| crate::adapter::format_of(&p.provider)).map(str::to_owned),
            base_url: data.profile.as_ref().and_then(|p| p.base_url.clone()),
            ..Default::default()
        };
        for m in &prompt.messages {
            if m.role == PromptRole::System {
                usage.system += m.token as u32;
            } else {
                usage.history += m.token as u32;
                usage.history_count += 1;
            }
        }
        parts.world_info = parts.world_info.min(usage.system);
        parts.plugins = parts.plugins.min(usage.system - parts.world_info);
        parts.base = usage.system - parts.world_info - parts.plugins;
        let cache = ContextCacheDiag {
            stable_prefix_tokens: parts.stable_prefix_tokens,
            has_dynamic_wi_before_chat: parts.has_dynamic_wi_before_chat,
            memory_cache_break_reason: parts
                .memory_before_chat
                .then(|| "동적 기억이 대화 기록 위에 배치되어 프리픽스 캐시가 깨집니다".into()),
            ..Default::default()
        };
        usage.system_parts = parts;
        usage.cache = Some(cache);
        usage
    }
}
