use super::*;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    future::Future,
    ops::Range,
    pin::Pin,
    sync::Arc,
};

pub struct PreSendPermit {
    _guard: Box<dyn std::any::Any + Send + 'static>,
}
impl PreSendPermit {
    pub fn new<T: Send + 'static>(guard: T) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

pub type PreSendFuture =
    Pin<Box<dyn Future<Output = std::result::Result<PreSendPermit, ProviderError>> + Send>>;
pub type PreSendCheck = Arc<dyn Fn() -> PreSendFuture + Send + Sync>;
pub type FirstPollRunner = Arc<
    dyn Fn(
            &mut dyn FnMut() -> std::result::Result<(), ProviderError>,
        ) -> std::result::Result<(), ProviderError>
        + Send
        + Sync,
>;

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

impl PromptZones {
    /// Optional scripts use only the room left after history, recall and output
    /// have been reserved. Never evict or re-plan the cacheable prefix.
    pub fn append_script_prompt(
        &mut self,
        text: &str,
        counter: TokenCounter,
        diag: &mut CacheDiagnostics,
        available: u32,
    ) -> bool {
        if text.is_empty() {
            return true;
        }
        let suffix = format!("\n{text}");
        let tokens = counter.count(&suffix);
        if tokens
            > available
                .saturating_sub(diag.prefix_tokens)
                .saturating_sub(diag.dynamic_tokens)
        {
            return false;
        }
        self.dynamic_context.push_str(&suffix);
        diag.dynamic_tokens += tokens;
        true
    }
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
        sink: &mut Sink<'_>,
    ) -> CallResult {
        if cancel.is_cancelled() {
            return Err(ProviderCallError::unbilled(ProviderError::Cancelled));
        }
        let permit = wire::run_pre_send_check(request.pre_send_check.as_ref(), cancel).await?;
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
        let fut = wire::StartedSend::new(
            self.stream(&request.zones, sink),
            permit,
            request.first_poll_runner.clone(),
            cancel.clone(),
            Arc::clone(&started),
            |e| e,
        );
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                if started.load(std::sync::atomic::Ordering::SeqCst) {
                    Err(ProviderCallError::uncertain(ProviderError::Cancelled))
                } else {
                    Err(ProviderCallError::unbilled(ProviderError::Cancelled))
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                if started.load(std::sync::atomic::Ordering::SeqCst) {
                    Err(ProviderCallError::uncertain(ProviderError::Stream))
                } else {
                    Err(ProviderCallError::unbilled(ProviderError::Stream))
                }
            }
            result = fut => {
                match result {
                    Ok(()) => Ok(None),
                    Err(ProviderCallError { error, billing_certainty, usage }) => {
                        if billing_certainty == BillingCertainty::DefinitivelyUnbilled {
                            Err(ProviderCallError::unbilled(error))
                        } else {
                            Err(ProviderCallError::uncertain_with_usage(error, usage))
                        }
                    }
                }
            }
        }
    }
    async fn stream(&self, zones: &PromptZones, sink: &mut Sink<'_>) -> Result<()>;
}

#[derive(Default)]
pub struct FakeProviderAdapter {
    pub chunks: Vec<String>,
}

#[async_trait::async_trait]
impl ProviderAdapter for FakeProviderAdapter {
    async fn stream(&self, _zones: &PromptZones, sink: &mut Sink<'_>) -> Result<()> {
        for chunk in &self.chunks {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            sink(Piece::Text(chunk))
        }
        Ok(())
    }
}

pub async fn stream_planned(
    adapter: &dyn ProviderAdapter,
    zones: &PromptZones,
    input: &ContextPlanInput,
    sink: &mut Sink<'_>,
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
    /// Asks for what the model thinks anyway. It does not make a model think.
    pub show_thoughts: bool,
    /// What the budget was reserved with. Without it the built-in list must know the model.
    pub pricing: Option<Pricing>,
    /// Optional pre-send verification hook run right before HTTP dispatch.
    pub pre_send_check: Option<PreSendCheck>,
    /// Optional synchronous wrapper executed around the very first poll of HTTP send.
    pub first_poll_runner: Option<FirstPollRunner>,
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
fn zone1_split(counter: TokenCounter, history: &[Message], cap: u32) -> (usize, u32) {
    let (mut split, left) = tail_split(counter, history, cap);
    let first_is_model = |s: &[Message]| {
        s.iter()
            .find(|m| !m.text.is_empty())
            .is_some_and(|m| m.model)
    };
    if !first_is_model(&history[split..]) {
        return (split, 0);
    }
    let anchor_tokens = counter.count(LEADING_USER_ANCHOR).saturating_add(8);
    if left < anchor_tokens {
        let Some(reduced) = cap.checked_sub(anchor_tokens) else {
            return (history.len(), 0);
        };
        split = tail_split(counter, history, reduced).0;
    }
    let extra = if first_is_model(&history[split..]) {
        anchor_tokens
    } else {
        0
    };
    (split, extra)
}

fn zone1_tail(counter: TokenCounter, mut history: Vec<Message>, cap: u32) -> (Vec<Message>, u32) {
    let (split, extra) = zone1_split(counter, &history, cap);
    let kept = merged(history.split_off(split));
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
    /// In the order they are told.
    pub memories: Vec<Remembered>,
    pub history: Vec<Message>,
    pub recent: Vec<Message>,
    pub input: String,
    pub input_images: Vec<Picture>,
    pub injections: Vec<(usize, Message)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    /// Always told.
    Pinned,
    ShortTerm,
    /// Goes before other recalled ones, in up to half of their room.
    Promise,
    Recalled,
}
/// One memory, told under a head and a day it may share with others.
#[derive(Clone, Debug)]
pub struct Remembered {
    pub share: Share,
    /// Which recalled one is taken first, counted without what promises have before the others.
    pub order: usize,
    pub head: String,
    pub day: String,
    pub text: String,
}
/// Takes what fits. A head and a day cost only the first one told under them.
struct Room<'a> {
    counter: TokenCounter,
    items: &'a [Remembered],
    told: HashSet<(&'a str, Option<&'a str>)>,
}
impl<'a> Room<'a> {
    fn new(counter: TokenCounter, items: &'a [Remembered]) -> Self {
        Self {
            counter,
            items,
            told: HashSet::new(),
        }
    }
    fn take(&mut self, index: usize, budget: &mut u32) -> bool {
        let item = &self.items[index];
        let lines = [
            ((item.head.as_str(), None), &item.head),
            ((item.head.as_str(), Some(item.day.as_str())), &item.day),
        ];
        let mut cost = self.counter.count(&item.text);
        for (key, line) in lines {
            if !line.is_empty() && !self.told.contains(&key) {
                cost = cost.saturating_add(self.counter.count(line));
            }
        }
        let Some(left) = budget.checked_sub(cost) else {
            return false;
        };
        *budget = left;
        self.told.extend(lines.map(|(key, _)| key));
        true
    }
}
fn of(items: &[Remembered], wanted: Share) -> impl Iterator<Item = usize> + '_ {
    (0..items.len()).filter(move |&i| items[i].share == wanted)
}
pub fn memory_tokens(counter: TokenCounter, items: &[Remembered], share: Share) -> u32 {
    let mut room = Room::new(counter, items);
    let mut left = u32::MAX;
    for i in of(items, share) {
        room.take(i, &mut left);
    }
    u32::MAX - left
}
/// Which memories are told, and what is left of the first budget.
pub fn select_memories(
    counter: TokenCounter,
    items: &[Remembered],
    mut short_budget: u32,
    recall_budget: u32,
) -> (Vec<usize>, u32) {
    let mut taken: Vec<_> = of(items, Share::Pinned).collect();
    let mut room = Room::new(counter, items);
    taken.extend(of(items, Share::ShortTerm).filter(|&i| room.take(i, &mut short_budget)));

    let mut room = Room::new(counter, items);
    let mut half = recall_budget / 2;
    let mut left = recall_budget - half;
    let promised: Vec<_> = of(items, Share::Promise)
        .filter(|&i| room.take(i, &mut half))
        .collect();
    left += half;
    let mut others: Vec<_> = of(items, Share::Promise)
        .chain(of(items, Share::Recalled))
        .filter(|i| !promised.contains(i))
        .collect();
    others.sort_by_key(|&i| items[i].order);
    taken.extend(others.into_iter().filter(|&i| room.take(i, &mut left)));
    taken.extend(promised);
    taken.sort_unstable();
    (taken, short_budget)
}
/// Heads in the order they first come up, and days from the oldest.
pub fn tell_memories(items: &[Remembered], taken: &[usize]) -> String {
    let mut heads: Vec<(&str, BTreeMap<&str, String>)> = vec![];
    for item in taken.iter().map(|&i| &items[i]) {
        let at = heads
            .iter()
            .position(|(head, _)| *head == item.head)
            .unwrap_or_else(|| {
                heads.push((&item.head, BTreeMap::new()));
                heads.len() - 1
            });
        heads[at]
            .1
            .entry(&item.day)
            .or_default()
            .push_str(&item.text);
    }
    let mut out = String::new();
    for (head, days) in heads {
        out.push_str(head);
        for (day, lines) in days {
            out.push_str(day);
            out.push_str(&lines);
        }
    }
    out
}
impl PromptZones {
    /// Returns `(kept_history_count, kept_recent_count)` of unmerged `history` and `recent` slices
    /// that fit in the prompt window. Independent of `Share::Recalled`.
    pub fn window_counts(
        (system, dynamic): (&str, &str),
        memories: &[Remembered],
        history: &[Message],
        recent: &[Message],
        mandatory_input_tokens: u32,
        p: &ProviderProfile,
        model: &str,
    ) -> Result<(usize, usize)> {
        let counter = TokenCounter::new(&p.provider_kind, model);
        let fixed = counter.count(system).saturating_add(16);
        let available = p.max_context_tokens.saturating_sub(p.max_output_tokens);
        let cap = (u64::from(available.saturating_sub(fixed)) * 3 / 5) as u32;
        let (h_split, anchor_tokens) = zone1_split(counter, history, cap);
        let kept_history = merged(history[h_split..].iter().cloned());
        let prefix = fixed
            .saturating_add(charge(counter, &kept_history))
            .saturating_add(anchor_tokens);
        let pinned_tokens = memory_tokens(counter, memories, Share::Pinned);
        let config = ContextPlanInput {
            max_context_tokens: p.max_context_tokens,
            max_output_tokens: p.max_output_tokens,
            static_system_tokens: prefix
                .saturating_add(counter.count(dynamic))
                .saturating_add(16),
            current_user_input_tokens: mandatory_input_tokens,
            pinned_memory_tokens: pinned_tokens,
            active_short_term_tokens: memory_tokens(counter, memories, Share::ShortTerm),
            recent_k_tokens: charge(counter, recent),
        };
        let plan = plan_four_buckets(&config)?;
        let (_, left) = select_memories(
            counter,
            memories,
            plan.bucket1_used_tokens - pinned_tokens,
            plan.bucket2_dynamic_budget,
        );
        let (r_split, _) = tail_split(counter, recent, left);
        Ok((history.len() - h_split, recent.len() - r_split))
    }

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
        Vec<usize>,
    )> {
        Self::assemble_for(x, p, &p.default_model, epoch)
    }
    pub fn assemble_for(
        x: PromptInput,
        p: &ProviderProfile,
        model: &str,
        epoch: i64,
    ) -> Result<(
        GenerateRequest,
        CacheDiagnostics,
        ContextPlanResult,
        Vec<usize>,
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
            pinned_memory_tokens: memory_tokens(counter, &x.memories, Share::Pinned),
            active_short_term_tokens: memory_tokens(counter, &x.memories, Share::ShortTerm),
            recent_k_tokens: charge(counter, &x.recent),
        };
        let plan = plan_four_buckets(&config)?;
        let (selected, left) = select_memories(
            counter,
            &x.memories,
            plan.bucket1_used_tokens - config.pinned_memory_tokens,
            plan.bucket2_dynamic_budget,
        );
        dynamic.push_str(&tell_memories(&x.memories, &selected));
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
    fn all(share: Share, texts: &[&str]) -> Vec<Remembered> {
        let one = |(order, text): (usize, &&str)| Remembered {
            share,
            order,
            head: String::new(),
            day: String::new(),
            text: text.to_string(),
        };
        texts.iter().enumerate().map(one).collect()
    }
    fn under(mut item: Remembered, head: &str, day: &str) -> Remembered {
        (item.head, item.day) = (head.into(), day.into());
        item
    }
    fn counter() -> TokenCounter {
        TokenCounter::new("fake", "")
    }
    #[test]
    fn whole_records_and_independent_budgets() {
        // 4, 1, 3 and 1 tokens.
        let texts = ["one two three four", "one", "one two three", "two"];
        let mut items = all(Share::Pinned, &["pin"]);
        items.extend(all(Share::ShortTerm, &texts));
        items.extend(all(Share::Recalled, &texts));
        assert_eq!(
            select_memories(counter(), &items, 3, 4),
            (vec![0, 2, 4, 5], 1)
        );
        assert_eq!(select_memories(counter(), &items, 1, 0), (vec![0, 2], 0));
    }
    #[test]
    fn many_promises_leave_room_for_what_is_talked_about() {
        let mut items = all(Share::Promise, &["promise"; 60]);
        items.extend(all(Share::Recalled, &["umbrella"]));
        items[60].order = 0;
        for (i, promise) in items[..60].iter_mut().enumerate() {
            promise.order = i + 1;
        }
        let (taken, _) = select_memories(counter(), &items, 0, 10);
        assert_eq!(taken, [0, 1, 2, 3, 4, 5, 6, 7, 8, 60]);
        // A few of them all fit, whatever else there is.
        let (taken, _) = select_memories(counter(), &items[57..], 0, 10);
        assert_eq!(taken, [0, 1, 2, 3]);
    }
    #[test]
    fn a_head_and_a_day_are_told_and_paid_once() {
        let mut items = all(Share::Recalled, &["- b\n", "- x\n", "- a\n", "- c\n"]);
        let days = [
            ("Yuna:\n", "02\n"),
            ("Facts:\n", ""),
            ("Yuna:\n", "01\n"),
            ("Yuna:\n", "02\n"),
        ];
        for (item, (head, day)) in items.iter_mut().zip(days) {
            *item = under(item.clone(), head, day);
        }
        let told = tell_memories(&items, &[0, 1, 2, 3]);
        assert_eq!(told, "Yuna:\n01\n- a\n02\n- b\n- c\nFacts:\n- x\n");
        let whole = memory_tokens(counter(), &items, Share::Recalled);
        assert!(whole >= counter().count(&told));
        assert_eq!(select_memories(counter(), &items, 0, whole * 2).0.len(), 4);
        let apart: u32 = items
            .iter()
            .map(|i| memory_tokens(counter(), std::slice::from_ref(i), i.share))
            .sum();
        assert!(whole < apart);
    }
}
