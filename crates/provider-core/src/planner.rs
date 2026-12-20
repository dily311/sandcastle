use super::*;
use sha2::{Digest, Sha256};
use std::ops::Range;

pub struct PromptZones {
    pub fixed_prefix: String,
    pub dynamic_suffix: String,
}

pub struct CacheDiagnostics {
    pub epoch: i64,
    pub prefix_hash: String,
    pub prefix_tokens: u32,
    pub dynamic_tokens: u32,
    pub actual_cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub break_reason: Option<String>,
}

impl CacheDiagnostics {
    pub fn new(zones: &PromptZones, epoch: i64, prefix_tokens: u32, dynamic_tokens: u32) -> Self {
        Self {
            epoch,
            prefix_hash: format!("{:x}", Sha256::digest(zones.fixed_prefix.as_bytes())),
            prefix_tokens,
            dynamic_tokens,
            actual_cached_tokens: None,
            cache_write_tokens: None,
            break_reason: None,
        }
    }
    pub fn record(&self, tx: &Transaction<'_>, story_id: &str) -> Result<()> {
        tx.execute(
            "INSERT INTO cache_diagnostics(id, story_id, epoch, prefix_hash, prefix_tokens,
                 dynamic_tokens, actual_cached_tokens, cache_write_tokens, break_reason, created_at)
             VALUES(?,?,?,?,?,?,?,?,?,?)",
            params![
                Uuid::new_v4().to_string(),
                story_id,
                self.epoch,
                self.prefix_hash,
                self.prefix_tokens,
                self.dynamic_tokens,
                self.actual_cached_tokens,
                self.cache_write_tokens,
                self.break_reason,
                chrono::Utc::now().timestamp_millis(),
            ],
        )?;
        Ok(())
    }
}

/// Token offsets within confirmed history only. The current input is mandatory,
/// and the entire recent window is excluded from earlier history even if clipped.
pub fn history_ranges(
    plan: &ContextPlanResult,
    x: &ContextPlanInput,
    confirmed: u32,
) -> (Range<u32>, Range<u32>) {
    let split = confirmed.saturating_sub(x.recent_k_tokens);
    let recent = plan
        .bucket1_used_tokens
        .saturating_sub(x.pinned_memory_tokens)
        .saturating_sub(x.active_short_term_tokens)
        .min(x.recent_k_tokens);
    (
        confirmed.saturating_sub(recent)..confirmed,
        split.saturating_sub(plan.bucket4_zone1_history_budget)..split,
    )
}

pub fn plan_four_buckets(x: &ContextPlanInput) -> Result<ContextPlanResult> {
    let available = x.max_context_tokens.saturating_sub(x.max_output_tokens);
    let mandatory = u64::from(x.static_system_tokens) + u64::from(x.current_user_input_tokens);
    let pinned = x.pinned_memory_tokens;
    if mandatory + u64::from(pinned) > u64::from(available) {
        return Err(ProviderError::ContextLimitExceeded {
            mandatory,
            pinned,
            available,
        });
    }
    let mandatory = mandatory as u32;
    let b1 = pinned
        .saturating_add(x.active_short_term_tokens)
        .saturating_add(x.recent_k_tokens)
        .min(available - mandatory);
    let after = available - mandatory - b1;
    let b2 = 2500.min(after / 5);
    let b3 = 4000.min(after / 4);
    let b4 = after - b2 - b3;
    Ok(ContextPlanResult {
        available_tokens: available,
        mandatory_tokens: mandatory,
        bucket1_used_tokens: b1,
        bucket2_dynamic_budget: b2,
        bucket3_zone1_summary_budget: b3,
        bucket4_zone1_history_budget: b4,
        total_allocated_tokens: mandatory + b1 + b2 + b3 + b4,
    })
}

#[async_trait::async_trait]
pub trait ProviderAdapter: Send + Sync {
    async fn stream(
        &self,
        zones: &PromptZones,
        sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<()>;
}

#[derive(Default)]
pub struct FakeProviderAdapter {
    pub chunks: Vec<String>,
}

#[async_trait::async_trait]
impl ProviderAdapter for FakeProviderAdapter {
    async fn stream(
        &self,
        _zones: &PromptZones,
        sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<()> {
        for chunk in &self.chunks {
            sink(chunk)
        }
        Ok(())
    }
}

pub async fn stream_planned(
    adapter: &dyn ProviderAdapter,
    zones: &PromptZones,
    input: &ContextPlanInput,
    sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
) -> Result<()> {
    plan_four_buckets(input)?;
    adapter.stream(zones, sink).await
}
