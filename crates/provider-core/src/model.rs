#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertProviderProfileInput {
    pub id: Option<String>,
    pub name: String,
    pub provider_kind: String,
    pub base_url: Option<String>,
    pub default_model: String,
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderApiKey {
    pub id: String,
    pub profile_id: String,
    pub label: String,
    pub is_active: bool,
    pub sort_order: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub provider_kind: String,
    pub base_url: String,
    pub default_model: String,
    pub has_secret: bool,
    pub(crate) secret_bound_target: Option<String>,
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub enabled: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    /// Prices saved for models of this profile.
    pub prices: std::collections::BTreeMap<String, crate::ModelPrice>,
    pub api_keys: Vec<ProviderApiKey>,
    pub active_key_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetPolicy {
    pub daily_limit_microusd: Option<i64>,
    pub monthly_limit_microusd: Option<i64>,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetSnapshot {
    pub policy: BudgetPolicy,
    pub daily_spent_microusd: i64,
    pub monthly_spent_microusd: i64,
    pub reserved_microusd: i64,
    pub unresolved_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPlanInput {
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub static_system_tokens: u32,
    pub current_user_input_tokens: u32,
    pub pinned_memory_tokens: u32,
    pub active_short_term_tokens: u32,
    pub recent_k_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPlanResult {
    pub available_tokens: u32,
    pub mandatory_tokens: u32,
    pub bucket1_used_tokens: u32,
    pub bucket2_dynamic_budget: u32,
    pub bucket3_zone1_summary_budget: u32,
    pub bucket4_zone1_history_budget: u32,
    pub total_allocated_tokens: u32,
}
