use super::*;
use sha2::{Digest, Sha256};
use std::ops::Range;

use tokio_util::sync::CancellationToken;
#[derive(Default)]
pub struct PromptZones {
    pub fixed_system: String,
    pub zone1_history: Vec<Message>,
    pub dynamic_context: String,
    pub zone2_messages: Vec<Message>,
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
    pub fn new(
        kind: &str,
        zones: &PromptZones,
        epoch: i64,
        prefix_tokens: u32,
        dynamic_tokens: u32,
    ) -> Self {
        Self {
            epoch,
            prefix_hash: format!(
                "{:x}",
                Sha256::digest(
                    serde_json::json!([
                        kind,
                        zones.fixed_system,
                        zones
                            .zone1_history
                            .iter()
                            .map(|m| (m.model, &m.text))
                            .collect::<Vec<_>>()
                    ])
                    .to_string()
                )
            ),
            prefix_tokens,
            dynamic_tokens,
            actual_cached_tokens: None,
            cache_write_tokens: None,
            break_reason: None,
        }
    }
    /// `request` is the call's id in the budget ledger, which has what the provider counted.
    pub fn record(&self, tx: &Transaction<'_>, story_id: &str, request: &str) -> Result<()> {
        tx.execute(
            "INSERT INTO cache_diagnostics(id, story_id, epoch, prefix_hash, prefix_tokens,
                 dynamic_tokens, actual_cached_tokens, cache_write_tokens, break_reason, created_at)
             VALUES(?,?,?,?,?,?,?,?,?,?)",
            params![
                request,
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
    /// Models with whatever else the provider says about them.
    async fn catalog(&self, cancel: &CancellationToken) -> Result<Vec<ListedModel>> {
        let ids = self.list_models(cancel).await?;
        Ok(ids
            .into_iter()
            .map(|id| ListedModel {
                id,
                ..Default::default()
            })
            .collect())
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
    /// The whole prompt as the provider counted it, cached part included.
    pub input_tokens: Option<u32>,
    pub data: CacheDiagnostics,
}
pub fn list_cache_diagnostics(
    db: &Connection,
    id: &str,
    limit: u32,
) -> Result<Vec<DiagnosticRecord>> {
    let mut stmt = db.prepare(
        "SELECT c.*, nullif(l.input_tokens + CASE p.provider_kind WHEN 'claude' THEN
             coalesce(l.cached_tokens,0) + coalesce(l.cache_write_tokens,0) ELSE 0 END, 0) AS input_tokens
         FROM cache_diagnostics c
         LEFT JOIN budget_ledger l ON l.request_id=c.id
         LEFT JOIN provider_profiles p ON p.id=l.profile_id
         WHERE c.story_id=? ORDER BY c.created_at DESC,c.rowid DESC LIMIT ?",
    )?;
    let rows = stmt.query_map(params![id, limit], |r| {
        Ok(DiagnosticRecord {
            id: r.get("id")?,
            created_at_ms: r.get("created_at")?,
            input_tokens: r.get("input_tokens")?,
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

    pub model: String,
    pub max_output_tokens: u32,
    pub temperature_milli: Option<u32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
    pub thinking_level: Option<String>,
    /// What the budget was reserved with. Without it the built-in list must know the model.
    pub pricing: Option<Pricing>,
}
impl GenerateRequest {
    /// Adapters refuse to send a request nobody has priced.
    pub(crate) fn require_price(&self, kind: &str, endpoint: &str) -> Result<()> {
        match self.pricing {
            Some(_) => Ok(()),
            None => Pricing::resolve(
                kind,
                &self.model,
                endpoint,
                chrono::Utc::now().timestamp_millis(),
            )
            .map(drop),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub model: bool,
    pub text: String,
    pub images: Vec<Picture>,
}
/// A picture shown to the model. `data` is base64, and empty until it is read for sending.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    pub sha256: String,
    pub mime_type: String,
    pub data: String,
}
/// About the most any provider counts for one picture of the size this app sends.
pub const PICTURE_TOKENS: u32 = 1600;
impl Message {
    pub fn tokens(&self, counter: TokenCounter) -> u32 {
        let pictures = PICTURE_TOKENS.saturating_mul(self.images.len() as u32);
        counter
            .count(&self.text)
            .saturating_add(8)
            .saturating_add(pictures)
    }
}
fn charge(counter: TokenCounter, msgs: &[Message]) -> u32 {
    msgs.iter()
        .fold(0u32, |sum, m| sum.saturating_add(m.tokens(counter)))
}
fn tail_split(counter: TokenCounter, msgs: &[Message], mut budget: u32) -> (usize, u32) {
    let mut split = msgs.len();
    for m in msgs.iter().rev() {
        let Some(left) = budget.checked_sub(m.tokens(counter)) else {
            break;
        };
        budget = left;
        split -= 1;
    }
    (split, budget)
}
fn tail(counter: TokenCounter, mut msgs: Vec<Message>, budget: u32) -> Vec<Message> {
    let (split, _) = tail_split(counter, &msgs, budget);
    msgs.split_off(split)
}
pub(crate) const LEADING_USER_ANCHOR: &str = "[Story begins]";
pub(crate) fn wire_zone1_history(zones: &PromptZones) -> Vec<Message> {
    let mut history = merged(zones.zone1_history.clone());
    if history.first().is_some_and(|m| m.model) {
        history.insert(
            0,
            Message {
                images: vec![],
                model: false,
                text: LEADING_USER_ANCHOR.into(),
            },
        );
    }
    history
}
fn zone1_tail(counter: TokenCounter, mut history: Vec<Message>, cap: u32) -> (Vec<Message>, u32) {
    let (mut split, left) = tail_split(counter, &history, cap);
    let first_is_model = |s: &[Message]| {
        s.iter()
            .find(|m| !m.text.is_empty())
            .is_some_and(|m| m.model)
    };
    if !first_is_model(&history[split..]) {
        return (merged(history.split_off(split)), 0);
    }
    let anchor_tokens = counter.count(LEADING_USER_ANCHOR).saturating_add(8);
    if left < anchor_tokens {
        let Some(reduced) = cap.checked_sub(anchor_tokens) else {
            return (vec![], 0);
        };
        split = tail_split(counter, &history, reduced).0;
    }
    let kept = merged(history.split_off(split));
    let extra = if kept.first().is_some_and(|m| m.model) {
        anchor_tokens
    } else {
        0
    };
    (kept, extra)
}
pub(crate) fn merged(msgs: impl IntoIterator<Item = Message>) -> Vec<Message> {
    let mut out: Vec<Message> = vec![];
    for m in msgs {
        if m.text.is_empty() && m.images.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut().filter(|x| x.model == m.model) {
            last.text.push_str("\n\n");
            last.text.push_str(&m.text);
            last.images.extend(m.images)
        } else {
            out.push(m)
        }
    }
    out
}
#[derive(Default)]
pub struct PromptInput {
    pub system: String,
    pub dynamic: String,
    pub pinned: Vec<String>,
    pub short_term: Vec<String>,
    pub recalled_memory: Vec<String>,
    pub history: Vec<Message>,
    pub recent: Vec<Message>,
    pub input: String,
    pub input_images: Vec<Picture>,
    pub injections: Vec<(usize, Message)>,
}
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SelectedMemoryIndices {
    pub pinned_indices: Vec<usize>,
    pub short_term_indices: Vec<usize>,
    pub recalled_indices: Vec<usize>,
}

pub fn select_fitting_records(
    counter: TokenCounter,
    items: &[String],
    mut budget: u32,
) -> (Vec<usize>, u32) {
    let mut accepted = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(left) = budget.checked_sub(counter.count(item)) {
            accepted.push(index);
            budget = left;
        }
    }
    (accepted, budget)
}
pub fn select_memory_for_buckets(
    counter: TokenCounter,
    pinned: &[String],
    short_term: &[String],
    recalled: &[String],
    short_budget: u32,
    recall_budget: u32,
) -> (SelectedMemoryIndices, u32) {
    let (short_term_indices, left) = select_fitting_records(counter, short_term, short_budget);
    let (recalled_indices, _) = select_fitting_records(counter, recalled, recall_budget);
    (
        SelectedMemoryIndices {
            pinned_indices: (0..pinned.len()).collect(),
            short_term_indices,
            recalled_indices,
        },
        left,
    )
}
impl PromptZones {
    pub(crate) fn suffix(&self) -> Vec<Message> {
        merged(
            std::iter::once(Message {
                images: vec![],
                model: false,
                text: self.dynamic_context.clone(),
            })
            .chain(self.zone2_messages.iter().cloned()),
        )
    }
    pub fn assemble(
        x: PromptInput,
        p: &ProviderProfile,
        epoch: i64,
    ) -> Result<(
        GenerateRequest,
        CacheDiagnostics,
        ContextPlanResult,
        SelectedMemoryIndices,
    )> {
        Self::assemble_ranked(x, p, &p.default_model, epoch, &[])
    }
    pub fn assemble_ranked(
        x: PromptInput,
        p: &ProviderProfile,
        model: &str,
        epoch: i64,
        short_term_ranks: &[usize],
    ) -> Result<(
        GenerateRequest,
        CacheDiagnostics,
        ContextPlanResult,
        SelectedMemoryIndices,
    )> {
        let counter = TokenCounter::new(&p.provider_kind, model);
        let fixed = counter.count(&x.system).saturating_add(16);
        let available = p.max_context_tokens.saturating_sub(p.max_output_tokens);
        let cap = (u64::from(available.saturating_sub(fixed)) * 3 / 5) as u32;
        let (zone1_history, anchor_tokens) = zone1_tail(counter, x.history, cap);
        let prefix = fixed
            .saturating_add(charge(counter, &zone1_history))
            .saturating_add(anchor_tokens);
        let mut dynamic = x.dynamic;
        let input = Message {
            images: x.input_images,
            model: false,
            text: x.input,
        };
        let sum = |v: &[String]| {
            v.iter()
                .fold(0u32, |a, m| a.saturating_add(counter.count(m)))
        };
        let mandatory = x
            .injections
            .iter()
            .fold(input.tokens(counter), |n, (_, m)| {
                n.saturating_add(m.tokens(counter))
            });
        let config = ContextPlanInput {
            max_context_tokens: p.max_context_tokens,
            max_output_tokens: p.max_output_tokens,
            static_system_tokens: prefix
                .saturating_add(counter.count(&dynamic))
                .saturating_add(16),
            current_user_input_tokens: mandatory,
            pinned_memory_tokens: sum(&x.pinned),
            active_short_term_tokens: sum(&x.short_term),
            recent_k_tokens: charge(counter, &x.recent),
        };
        let plan = plan_four_buckets(&config)?;
        let (selected, left) = select_memory_for_buckets(
            counter,
            &x.pinned,
            &x.short_term,
            &x.recalled_memory,
            plan.bucket1_used_tokens - config.pinned_memory_tokens,
            plan.bucket2_dynamic_budget,
        );
        for line in &x.pinned {
            dynamic.push_str(line)
        }
        // Each short-term rank counts recalled records preceding it before budget selection.
        let mut recalled = selected.recalled_indices.iter().copied().peekable();
        for &i in &selected.short_term_indices {
            while let Some(j) =
                recalled.next_if(|&j| j < short_term_ranks.get(i).copied().unwrap_or_default())
            {
                dynamic.push_str(&x.recalled_memory[j]);
            }
            dynamic.push_str(&x.short_term[i]);
        }
        for j in recalled {
            dynamic.push_str(&x.recalled_memory[j]);
        }
        let mut messages = tail(counter, x.recent, left);
        messages.push(input);
        let len = messages.len();
        let mut inserts = x.injections;
        inserts.sort_by_key(|(depth, _)| len.saturating_sub(*depth));
        for (i, (depth, msg)) in inserts.into_iter().enumerate() {
            messages.insert(len.saturating_sub(depth) + i, msg)
        }
        let suffix = counter
            .count(&dynamic)
            .saturating_add(16)
            .saturating_add(charge(counter, &messages));
        let zones = Self {
            fixed_system: x.system,
            zone1_history,
            dynamic_context: dynamic,
            zone2_messages: messages,
        };
        let diag = CacheDiagnostics::new(&p.provider_kind, &zones, epoch, prefix, suffix);
        Ok((
            GenerateRequest {
                zones,
                model: model.into(),
                max_output_tokens: p.max_output_tokens,
                ..Default::default()
            },
            diag,
            plan,
            selected,
        ))
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;
    #[test]
    fn whole_records_and_independent_budgets() {
        // 4, 1, 3 and 1 tokens.
        let records = ["one two three four", "one", "one two three", "two"].map(String::from);
        let counter = TokenCounter::new("fake", "");
        assert_eq!(
            select_fitting_records(counter, &records, 3),
            (vec![1, 3], 1)
        );
        let (accepted, left) =
            select_memory_for_buckets(counter, &["pin".into()], &records, &records, 1, 4);
        assert_eq!(accepted.pinned_indices, [0]);
        assert_eq!(accepted.short_term_indices, [1]);
        assert_eq!(accepted.recalled_indices, [0]);
        assert_eq!(left, 0);
    }
}
