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

pub const RECENT_RAW_TARGET: usize = 10;
pub const BUCKET2_DYNAMIC_MAX_TOKENS: u32 = 2_500;
pub const BUCKET3_HISTORY_MAX_TOKENS: u32 = 4_000;

/// Disjoint 4-bucket context budget allocation (Checklist D4 / D5 / S7-C).
///
/// Exact accounting (zero overlap between Bucket 1 and Bucket 4):
/// - `available = limit - reserved_output`
/// - `mandatory = fixed_system + current_user_input`
///   -> If `mandatory > available`, S7-C hard-blocks the AI call (0 provider calls).
/// - `remaining = available - mandatory`
/// - **Bucket 1 (Priority)**: pinned memories + active short-term notes + latest `K <= 10` raw messages
///   (excluding `current_user_input`, which is already accounted in `mandatory`).
/// - `after_b1 = remaining - bucket1_priority`
/// - **Bucket 2 (Zone 2 Dynamic Memory)**: `min(2_500, floor(after_b1 * 20%))`
/// - **Bucket 3 (Zone 1 Closed Story History, frozen per Cache Epoch)**: `min(4_000, floor(after_b1 * 25%))`
/// - **Bucket 4 (Zone 1 Older Confirmed Chat History, strictly older than Bucket 1's K)**:
///   `after_b1 - bucket2 - bucket3` (>= 55% of `after_b1`).
///
/// Invariant: `mandatory + b1 + b2 + b3 + b4 <= available` and `Bucket 1 ∩ Bucket 4 = ∅`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetPlan {
    pub available: u32,
    pub mandatory: u32,
    pub bucket1_priority: u32,
    pub bucket2_dynamic_cap: u32,
    pub bucket3_history_cap: u32,
    pub bucket4_older_cap: u32,
    pub recent_raw_kept: u32,
}

#[allow(clippy::too_many_arguments)]
pub fn plan_four_buckets(
    limit: u32,
    reserved_output: u32,
    fixed_system_tokens: u32,
    current_user_tokens: u32,
    pinned_tokens: u32,
    short_term_tokens: u32,
    recent_raw_msg_tokens: &[u32],
) -> story::Result<BudgetPlan> {
    let available = if limit == u32::MAX { u32::MAX } else { limit.saturating_sub(reserved_output) };
    let mandatory = fixed_system_tokens.saturating_add(current_user_tokens);
    if limit < u32::MAX && mandatory > available {
        return Err(story::Error::ContextLimitExceeded { used: mandatory, available });
    }
    let remaining = available.saturating_sub(mandatory);

    // Bucket 1: pinned (best-effort within limit) -> short-term -> recent raw K (newest first).
    let pinned_used = pinned_tokens.min(remaining);
    let rem_after_pin = remaining.saturating_sub(pinned_used);
    let short_used = short_term_tokens.min(rem_after_pin);
    let mut rem_for_recent = rem_after_pin.saturating_sub(short_used);
    let mut recent_used = 0u32;
    let mut recent_kept = 0u32;
    for &tok in recent_raw_msg_tokens.iter().rev().take(RECENT_RAW_TARGET) {
        if tok <= rem_for_recent {
            rem_for_recent -= tok;
            recent_used = recent_used.saturating_add(tok);
            recent_kept += 1;
        } else {
            break;
        }
    }
    let bucket1_priority = pinned_used.saturating_add(short_used).saturating_add(recent_used);
    let after_b1 = remaining.saturating_sub(bucket1_priority);

    let bucket2_dynamic_cap = ((u64::from(after_b1) * 20) / 100).min(u64::from(BUCKET2_DYNAMIC_MAX_TOKENS)) as u32;
    let bucket3_history_cap = ((u64::from(after_b1) * 25) / 100).min(u64::from(BUCKET3_HISTORY_MAX_TOKENS)) as u32;
    let bucket4_older_cap = after_b1.saturating_sub(bucket2_dynamic_cap).saturating_sub(bucket3_history_cap);

    Ok(BudgetPlan {
        available,
        mandatory,
        bucket1_priority,
        bucket2_dynamic_cap,
        bucket3_history_cap,
        bucket4_older_cap,
        recent_raw_kept: recent_kept,
    })
}

/// Minimum prefix token threshold for prompt caching by provider format/model.
pub fn provider_min_cache_tokens(api_format: Option<&str>, model: Option<&str>) -> u32 {
    let m = model.unwrap_or_default().to_ascii_lowercase();
    match api_format.unwrap_or_default() {
        "claude" | "anthropic" => {
            if m.contains("haiku") || m.contains("4-5") || m.contains("4.5") {
                2048
            } else {
                1024
            }
        }
        "gemini" | "vertexai" => 1024,
        _ => 1024,
    }
}

#[derive(Debug, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextCacheDiag {
    pub epoch: u32,
    pub prefix_hash: String,
    pub stable_prefix_tokens: u32,
    pub dynamic_tokens: u32,
    pub provider_min_cache_tokens: u32,
    pub history_truncated: bool,
    pub mid_chat_injection: bool,
    pub has_volatile_time_macro: bool,
    pub has_dynamic_wi_before_chat: bool,
    pub has_vars_in_system: bool,
    pub last_cached_tokens: Option<u32>,
    pub last_cache_write_tokens: Option<u32>,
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
    pub(super) fn from_prompt(store: &story::Store, story_id: &str, prompt: &PromptMessage, mut parts: SystemParts, data: &Resources) -> Self {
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

        let zone1_text = prompt.messages.first().map(|m| m.content.as_str()).unwrap_or_default();
        let prefix_hash = story::prefix_hash_bytes(zone1_text.as_bytes());
        let dynamic_tokens = (prompt.total_tokens().max(0) as u32).saturating_sub(parts.stable_prefix_tokens);
        let epoch_state = store.cache_epoch_state(story_id).ok();
        let diag_history = store.recent_cache_diagnostics(story_id, 10).unwrap_or_default();
        let last_diag = diag_history.first();
        let model_name = data.profile.as_ref().map(|p| p.model.as_str());
        let min_cache = provider_min_cache_tokens(usage.api_format.as_deref(), model_name);
        let prefix_changed = last_diag.is_some_and(|d| d.prefix_hash != prefix_hash);
        let had_earlier_hit = diag_history.iter().any(|d| d.actual_cached_tokens.unwrap_or(0) > 0);
        let break_reason = if parts.memory_before_chat {
            Some("동적 기억이 대화 기록 위에 배치되어 프리픽스 캐시가 깨집니다".into())
        } else if let Some(reason) = last_diag.and_then(|d| d.break_reason.clone()) {
            Some(reason)
        } else if let Some(reason) = epoch_state.as_ref().and_then(|s| s.last_break_reason.clone()) {
            Some(reason)
        } else if parts.stable_prefix_tokens > 0 && parts.stable_prefix_tokens < min_cache {
            Some(format!("provider_min_tokens ({} < {})", parts.stable_prefix_tokens, min_cache))
        } else {
            None
        };
        let recent = diag_history
            .iter()
            .map(|d| CacheTurn {
                message_id: d.task_id.clone().unwrap_or_default(),
                at: Some((d.created_at as f64) * 1000.0),
                model: model_name.map(str::to_owned),
                input_tokens: Some(d.prefix_tokens.saturating_add(d.dynamic_tokens)),
                cached_tokens: d.actual_cached_tokens,
                cache_write_tokens: d.cache_write_tokens,
            })
            .collect();

        let cache = ContextCacheDiag {
            epoch: epoch_state.as_ref().map_or(1, |s| s.epoch.min(u64::from(u32::MAX)) as u32),
            prefix_hash,
            stable_prefix_tokens: parts.stable_prefix_tokens,
            dynamic_tokens,
            provider_min_cache_tokens: min_cache,
            has_dynamic_wi_before_chat: parts.has_dynamic_wi_before_chat,
            last_cached_tokens: last_diag.and_then(|d| d.actual_cached_tokens),
            last_cache_write_tokens: last_diag.and_then(|d| d.cache_write_tokens),
            last_model: model_name.map(str::to_owned),
            last_response_at: last_diag.map(|d| (d.created_at as f64) * 1000.0),
            prefix_changed,
            had_earlier_hit,
            memory_cache_break_reason: break_reason,
            recent,
            ..Default::default()
        };
        usage.system_parts = parts;
        usage.cache = Some(cache);
        usage
    }
}
