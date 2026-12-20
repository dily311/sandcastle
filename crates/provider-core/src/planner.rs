use super::*;
use sha2::{Digest, Sha256};
use std::ops::Range;

use tokio_util::sync::CancellationToken;
#[derive(Default)]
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
    async fn list_models(&self, _cancel: &CancellationToken) -> Result<Vec<String>> {
        Ok(vec!["fake".into()])
    }
    async fn stream_generate(
        &self,
        request: &GenerateRequest,
        cancel: &CancellationToken,
        sink: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> CallResult {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ProviderCallError::uncertain(ProviderError::Cancelled)),
            result = self.stream(&request.zones, sink) =>
                result.map(|_| None).map_err(ProviderCallError::uncertain),
        }
    }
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
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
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

pub struct DiagnosticRecord {
    pub id: String,
    pub created_at_ms: i64,
    pub data: CacheDiagnostics,
}
pub fn list_cache_diagnostics(
    db: &Connection,
    id: &str,
    limit: u32,
) -> Result<Vec<DiagnosticRecord>> {
    let mut stmt=db.prepare("SELECT * FROM cache_diagnostics WHERE story_id=? ORDER BY created_at DESC,rowid DESC LIMIT ?")?;
    let rows = stmt.query_map(params![id, limit], |r| {
        Ok(DiagnosticRecord {
            id: r.get("id")?,
            created_at_ms: r.get("created_at")?,
            data: CacheDiagnostics {
                epoch: r.get("epoch")?,
                prefix_hash: r.get("prefix_hash")?,
                prefix_tokens: r.get("prefix_tokens")?,
                dynamic_tokens: r.get("dynamic_tokens")?,
                actual_cached_tokens: r.get("actual_cached_tokens")?,
                cache_write_tokens: r.get("cache_write_tokens")?,
                break_reason: r.get("break_reason")?,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Default)]
pub struct GenerateRequest {
    pub zones: PromptZones,
    pub messages: Vec<Message>,
    pub model: String,
    pub max_output_tokens: u32,
    pub temperature_milli: Option<u32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
    pub thinking_level: Option<String>,
}
pub struct Message {
    pub model: bool,
    pub text: String,
}
pub struct Turn {
    pub at_ms: i64,
    pub model: bool,
    pub text: String,
}
pub struct PromptInput {
    pub system: String,
    pub clock_ms: i64,
    pub pinned: Vec<String>,
    pub memory: Vec<String>,
    pub history: Vec<Turn>,
    pub input: Option<String>,
}

// Charge one token per UTF-8 byte plus framing. Clip only at whole-record
// boundaries, keeping pinned items and the current input mandatory.
fn tokens(s: &str) -> u32 {
    u32::try_from(s.len()).unwrap_or(u32::MAX)
}
fn count(items: &[String]) -> u32 {
    items.iter().fold(0u32, |n, s| n.saturating_add(tokens(s)))
}
fn take_tail(items: Vec<String>, mut budget: u32) -> Vec<String> {
    let mut out = vec![];
    for s in items.into_iter().rev() {
        let Some(left) = budget.checked_sub(tokens(&s)) else {
            break;
        };
        budget = left;
        out.push(s)
    }
    out.reverse();
    out
}
impl PromptZones {
    pub fn assemble(
        x: PromptInput,
        p: &ProviderProfile,
        epoch: i64,
    ) -> Result<(GenerateRequest, CacheDiagnostics)> {
        let clock =
            chrono::DateTime::from_timestamp_millis(x.clock_ms).ok_or(ProviderError::Validation)?;
        let mut dynamic = format!(
            "Story time: {}\nMemory:\n",
            clock.format("%Y-%m-%dT%H:%M:%S%.3fZ")
        );
        let input = x.input.unwrap_or_else(|| "Continue the story.".into());
        let mut older = vec![];
        let mut recent = vec![];
        let split = x.history.len().saturating_sub(10);
        for (i, turn) in x.history.into_iter().enumerate() {
            let d = chrono::DateTime::from_timestamp_millis(turn.at_ms)
                .ok_or(ProviderError::Validation)?;
            let text = format!("\n[{}] {}\n", d.format("%Y-%m-%d"), turn.text);
            if i < split {
                older.push(text)
            } else {
                recent.push(Message {
                    model: turn.model,
                    text,
                })
            }
        }
        let config = ContextPlanInput {
            max_context_tokens: p.max_context_tokens,
            max_output_tokens: p.max_output_tokens,
            static_system_tokens: tokens(&x.system)
                .saturating_add(tokens(&dynamic))
                .saturating_add(32),
            current_user_input_tokens: tokens(&input).saturating_add(8),
            pinned_memory_tokens: count(&x.pinned),
            active_short_term_tokens: count(&x.memory),
            recent_k_tokens: recent.iter().fold(0u32, |n, m| {
                n.saturating_add(tokens(&m.text)).saturating_add(8)
            }),
        };
        let plan = plan_four_buckets(&config)?;
        let mut fixed = x.system;
        for item in take_tail(older, plan.bucket4_zone1_history_budget) {
            fixed.push_str(&item)
        }
        for item in x.pinned {
            dynamic.push_str(&item)
        }
        let mut available = plan.bucket1_used_tokens - config.pinned_memory_tokens;
        for item in x.memory {
            if let Some(left) = available.checked_sub(tokens(&item)) {
                dynamic.push_str(&item);
                available = left
            }
        }
        let mut messages = vec![];
        for msg in recent.into_iter().rev() {
            let Some(left) = available.checked_sub(tokens(&msg.text).saturating_add(8)) else {
                break;
            };
            available = left;
            messages.push(msg);
        }
        messages.reverse();
        messages.push(Message {
            model: false,
            text: input,
        });
        let mut suffix = dynamic.clone();
        for msg in &messages {
            suffix.push_str("\n\n");
            suffix.push_str(&msg.text)
        }
        messages.insert(
            0,
            Message {
                model: false,
                text: dynamic,
            },
        );
        let zones = Self {
            fixed_prefix: fixed,
            dynamic_suffix: suffix,
        };
        let diag = CacheDiagnostics::new(
            &zones,
            epoch,
            tokens(&zones.fixed_prefix).saturating_add(16),
            tokens(&zones.dynamic_suffix).saturating_add(16 + 6 * (messages.len() as u32 - 1)),
        );
        Ok((
            GenerateRequest {
                zones,
                messages,
                max_output_tokens: p.max_output_tokens,
                model: p.default_model.clone(),
                ..Default::default()
            },
            diag,
        ))
    }
}
