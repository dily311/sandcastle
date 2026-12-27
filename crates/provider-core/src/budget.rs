use super::*;
use chrono::{DateTime, Datelike, Utc};

pub struct BudgetLedger;
pub const AUTO_RETRIES: u32 = 0;
impl BudgetLedger {
    pub fn policy(db: &Connection) -> Result<BudgetPolicy> {
        Ok(
            db.query_row("SELECT * FROM budget_policy WHERE id=1", [], |r| {
                Ok(BudgetPolicy {
                    daily_limit_microusd: r.get("daily_limit_microusd")?,
                    monthly_limit_microusd: r.get("monthly_limit_microusd")?,
                    updated_at_ms: r.get("updated_at")?,
                })
            })?,
        )
    }
    pub fn set_policy(tx: &Transaction<'_>, policy: BudgetPolicy) -> Result<BudgetPolicy> {
        tx.execute(
            "UPDATE budget_policy SET daily_limit_microusd=?,
                 monthly_limit_microusd=?, updated_at=? WHERE id=1",
            params![
                policy.daily_limit_microusd,
                policy.monthly_limit_microusd,
                policy.updated_at_ms,
            ],
        )?;
        Self::policy(tx)
    }
    pub fn snapshot(db: &Connection, now: DateTime<Utc>) -> Result<BudgetSnapshot> {
        let day = now.date_naive();
        let month = day.with_day(1).ok_or(ProviderError::Validation)?;
        let midnight = |d: chrono::NaiveDate| {
            d.and_time(chrono::NaiveTime::MIN)
                .and_utc()
                .timestamp_millis()
        };
        let spend = |start| {
            db.query_row(
                "SELECT coalesce(sum(CASE WHEN status='settled'
                      THEN coalesce(settled_microusd, estimated_microusd)
                      ELSE estimated_microusd END), 0)
                 FROM budget_ledger
                 WHERE created_at BETWEEN ? AND ?
                   AND status IN ('reserved','settled','unresolved')",
                params![start, now.timestamp_millis()],
                |r| r.get(0),
            )
        };
        let (reserved_microusd, unresolved_count) = db.query_row(
            "SELECT coalesce(sum(estimated_microusd) FILTER (WHERE status='reserved'),0),
             count(*) FILTER (WHERE status='unresolved') FROM budget_ledger",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(BudgetSnapshot {
            policy: Self::policy(db)?,
            daily_spent_microusd: spend(midnight(day))?,
            monthly_spent_microusd: spend(midnight(month))?,
            reserved_microusd,
            unresolved_count,
        })
    }
    /// NovelAI's terms require a person to start every generation.
    pub fn allow_unasked(tx: &Transaction<'_>, profile: &str) -> Result<()> {
        if tx
            .prepare("SELECT 1 FROM provider_profiles WHERE id=? AND provider_kind='novelai'")?
            .exists([profile])?
        {
            return Err(ProviderError::ManualOnly);
        }
        Ok(())
    }
    pub fn reserve(
        tx: &Transaction<'_>,
        profile: &str,
        request: &str,
        kind: &str,
        estimate: i64,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if estimate < 0 {
            return Err(ProviderError::Validation);
        }
        let snap = Self::snapshot(tx, now)?;
        let p = snap.policy;
        if matches!(
            kind,
            "memory_extract" | "memory_compress" | "proactive_contact"
        ) {
            Self::allow_unasked(tx, profile)?;
        }
        for (spent, limit) in [
            (snap.daily_spent_microusd, p.daily_limit_microusd),
            (snap.monthly_spent_microusd, p.monthly_limit_microusd),
        ] {
            if spent
                .checked_add(estimate)
                .is_none_or(|total| total > limit.unwrap_or(i64::MAX))
            {
                return Err(ProviderError::BudgetExceeded);
            }
        }
        tx.execute(
            "INSERT INTO budget_ledger(id, request_id, profile_id, call_kind, status,
                 estimated_microusd, created_at)
             VALUES(?,?,?,?, 'reserved',?,?)",
            params![
                Uuid::new_v4().to_string(),
                request,
                profile,
                kind,
                estimate,
                now.timestamp_millis(),
            ],
        )?;
        Ok(())
    }
    /// Reprice a still-undispatched reservation in place. Budget checks see
    /// the replacement exactly once, including when the new estimate is lower.
    pub fn reprice(
        tx: &Transaction<'_>,
        request: &str,
        estimate: i64,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if estimate<0 || tx.execute("UPDATE budget_ledger SET estimated_microusd=? WHERE request_id=? AND status='reserved'",params![estimate,request])?!=1 {
            return Err(ProviderError::Validation);
        }
        let snap = Self::snapshot(tx, now)?;
        if snap
            .policy
            .daily_limit_microusd
            .is_some_and(|n| snap.daily_spent_microusd > n)
            || snap
                .policy
                .monthly_limit_microusd
                .is_some_and(|n| snap.monthly_spent_microusd > n)
        {
            return Err(ProviderError::BudgetExceeded);
        }
        Ok(())
    }
    pub fn finish(
        tx: &Transaction<'_>,
        request: &str,
        status: &str,
        settled: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        Self::finish_with_usage(tx, request, status, settled, None, now)
    }
    pub fn finish_with_usage(
        tx: &Transaction<'_>,
        request: &str,
        status: &str,
        settled: Option<i64>,
        usage: Option<&Usage>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let amount = match (status, settled) {
            ("settled", Some(n)) if n >= 0 => Some(n),
            ("released", None | Some(0)) | ("unresolved", None) => None,
            _ => return Err(ProviderError::Validation),
        };
        let changed = tx.execute(
            "UPDATE budget_ledger SET status=?,settled_microusd=?,settled_at=?,
        input_tokens=?,output_tokens=?,cached_tokens=?,cache_write_tokens=?
        WHERE request_id=? AND status IN ('reserved','unresolved')",
            params![
                status,
                amount,
                now.timestamp_millis(),
                usage.map(|u| u.input_tokens),
                usage.map(|u| u.output_tokens),
                usage.and_then(|u| u.cached_tokens),
                usage.and_then(|u| u.cache_write_tokens),
                request
            ],
        )?;
        if changed == 0 {
            return Err(ProviderError::Validation);
        }
        Ok(())
    }
    pub fn pending_attempts(db: &Connection) -> Result<Vec<String>> {
        let mut stmt = db.prepare(
            "SELECT substr(request_id,9) FROM budget_ledger
              WHERE status='reserved' AND request_id GLOB 'attempt:*'",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn reconcile_if_reserved(
        tx: &Transaction<'_>,
        request: &str,
        not_dispatched: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(tx.execute(
            "UPDATE budget_ledger SET status=CASE WHEN ? THEN 'released' ELSE 'unresolved' END,
            settled_microusd=NULL,settled_at=? WHERE request_id=? AND status='reserved'",
            params![not_dispatched, now.timestamp_millis(), request],
        )? > 0)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub input_excludes_cache: bool, // true ONLY for Claude raw wire counts
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedUsage {
    pub total_input_tokens: u32,
    pub uncached_input_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_write_tokens: u32,
    pub output_tokens: u32,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PricingRates {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pricing {
    pub base: PricingRates,
    pub long_context_threshold: Option<u32>,
    pub long_context: Option<PricingRates>,
    pub max_supported_context_tokens: Option<u32>,
}
impl Usage {
    pub fn validate_and_normalize(&self) -> Result<NormalizedUsage> {
        let read = self.cached_tokens.unwrap_or_default();
        let write = self.cache_write_tokens.unwrap_or_default();
        let cached = read.checked_add(write).ok_or(ProviderError::InvalidUsage)?;
        let (total, uncached) = if self.input_excludes_cache {
            (
                self.input_tokens
                    .checked_add(cached)
                    .ok_or(ProviderError::InvalidUsage)?,
                self.input_tokens,
            )
        } else {
            (
                self.input_tokens,
                self.input_tokens
                    .checked_sub(cached)
                    .ok_or(ProviderError::InvalidUsage)?,
            )
        };
        Ok(NormalizedUsage {
            total_input_tokens: total,
            uncached_input_tokens: uncached,
            cache_read_tokens: read,
            cache_write_tokens: write,
            output_tokens: self.output_tokens,
        })
    }
}
pub fn provider_min_cache_tokens(kind: &str, model: &str) -> u32 {
    match kind {
        "fake" => 0,
        "claude" if model.contains("haiku") => 2048,
        "gemini" | "vertex"
            if model.starts_with("gemini-4")
                || model.starts_with("gemini-3")
                || model == "gemini-helium" =>
        {
            4096
        }
        "gemini" | "vertex" if model.starts_with("gemini-2.5") => 2048,
        _ => 1024,
    }
}
fn rates(input: u64, cache_read: u64, cache_write: u64, output: u64) -> PricingRates {
    PricingRates {
        input,
        cache_read,
        cache_write,
        output,
    }
}
fn price(n: u32, rate: u64) -> u128 {
    (u128::from(n) * u128::from(rate)).div_ceil(1_000_000)
}
impl Pricing {
    pub fn resolve(kind: &str, model: &str, endpoint: &str, now_ms: i64) -> Result<Self> {
        use ProviderError::ModelUnpriced;
        let mut p = Self::default();
        // Fixed-host profiles store an empty base. Pricing also accepts the exact
        // provider endpoint when called directly with the resolved target.
        let target = match (kind, endpoint) {
            ("gemini", wire::STUDIO) | ("claude", wire::ANTHROPIC) => endpoint.to_owned(),
            _ => canonical_base(kind, endpoint).map_err(|_| ModelUnpriced)?,
        };
        let regional = kind == "vertex" && target != "global";
        let region = |mut r: PricingRates| {
            if regional {
                for x in [
                    &mut r.input,
                    &mut r.output,
                    &mut r.cache_read,
                    &mut r.cache_write,
                ] {
                    *x = (*x * 110).div_ceil(100);
                }
            }
            r
        };
        p.base = region(match kind {
            // NovelAI text is covered by the subscription.
            "fake" | "novelai" => return Ok(p),
            "vertex" | "gemini" => match model {
                "gemini-helium" | "gemini-4-helium" | "gemini-4-hydrogen" => {
                    rates(1500000, 75000, 0, 7500000)
                }
                "gemini-4-neon" => rates(3000000, 150000, 0, 15000000),
                "gemini-4-carbon" => rates(4000000, 200000, 0, 20000000),
                "gemini-3.8-flash" if kind == "vertex" => {
                    if now_ms < 1_798_761_600_000 {
                        rates(750000, 75000, 0, 3750000)
                    } else {
                        rates(1500000, 150000, 0, 7500000)
                    }
                }
                "gemini-3-flash-preview" if kind == "gemini" => rates(500000, 50000, 0, 3000000),
                "gemini-3.1-flash-lite-preview" if kind == "gemini" => {
                    rates(250000, 25000, 0, 1500000)
                }
                "gemini-2.5-flash" => rates(300000, 30000, 0, 2500000),
                // Output of the models below is sound or pictures.
                "gemini-3.8-flash-tts" => {
                    if now_ms < 1_798_761_600_000 {
                        rates(500000, 0, 0, 9000000)
                    } else {
                        rates(1000000, 0, 0, 18000000)
                    }
                }
                "gemini-3.1-flash-tts-preview" => rates(1000000, 0, 0, 20000000),
                "gemini-2.5-flash-image" => rates(300000, 0, 0, 30000000),
                "gemini-3.1-flash-lite-image" => rates(250000, 0, 0, 30000000),
                "gemini-3.1-flash-image" => rates(500000, 0, 0, 60000000),
                "gemini-3-pro-image" => rates(2000000, 0, 0, 120000000),
                "gemini-2.5-pro" => {
                    p.long_context_threshold = Some(200000);
                    p.long_context = Some(region(rates(2500000, 250000, 0, 15000000)));
                    rates(1250000, 125000, 0, 10000000)
                }
                _ => return Err(ModelUnpriced),
            },
            "claude" => {
                // Dated names are the same model.
                let name = model
                    .rsplit_once('-')
                    .filter(|(_, date)| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
                    .map_or(model, |(name, _)| name);
                if matches!(
                    name,
                    "claude-opus-4"
                        | "claude-opus-4-1"
                        | "claude-opus-4-5"
                        | "claude-sonnet-4"
                        | "claude-sonnet-4-5"
                        | "claude-haiku-4-5"
                ) {
                    p.max_supported_context_tokens = Some(200000);
                }
                match name {
                    "claude-fable-5-2" => rates(8000000, 200000, 10000000, 40000000),
                    "claude-fable-5-1" => rates(10000000, 250000, 12500000, 50000000),
                    "claude-fable-5" => rates(10000000, 1000000, 12500000, 50000000),
                    "claude-opus-5-6" | "claude-opus-5-5" => {
                        rates(4000000, 200000, 5000000, 20000000)
                    }
                    "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6"
                    | "claude-opus-4-5" => rates(5000000, 500000, 6250000, 25000000),
                    "claude-opus-4-1" | "claude-opus-4" => {
                        rates(15000000, 1500000, 18750000, 75000000)
                    }
                    "claude-sonnet-5-6" | "claude-sonnet-5-5" => {
                        rates(2000000, 100000, 2500000, 10000000)
                    }
                    "claude-sonnet-5" => rates(2000000, 200000, 2500000, 10000000),
                    "claude-sonnet-4-6" | "claude-sonnet-4-5" | "claude-sonnet-4" => {
                        rates(3000000, 300000, 3750000, 15000000)
                    }
                    "claude-haiku-5-5" => {
                        p.long_context_threshold = Some(100000);
                        p.long_context = Some(rates(500000, 50000, 625000, 2500000));
                        rates(100000, 10000, 125000, 500000)
                    }
                    "claude-haiku-4-5" => rates(1000000, 100000, 1250000, 5000000),
                    _ => return Err(ModelUnpriced),
                }
            }
            "openai" => match target.as_str() {
                t if t.starts_with("http://") => return Ok(p),
                "https://openrouter.ai/api/v1"
                    if model.split_once(':').is_some_and(|(base, v)| {
                        !base.is_empty() && v == "free" && !model.chars().any(char::is_whitespace)
                    }) =>
                {
                    return Ok(p)
                }
                "https://integrate.api.nvidia.com/v1"
                    if matches!(
                        model,
                        "qwen/qwen4-35b-a3b"
                            | "z-ai/glm-5.3-flash"
                            | "nvidia/nemotron-3.5-bolt-e4b"
                            | "nvidia/nemotron-3.5-lightning-30b-a3b"
                            | "nvidia/nemotron-3.5-super-vl-120b-a12b"
                            | "moonshotai/kimi-k3.1-pro"
                    ) =>
                {
                    return Ok(p)
                }
                "https://api.openai.com/v1" => match model {
                    "gpt-4o-mini" => rates(150000, 75000, 0, 600000),
                    "gpt-4o" => rates(2500000, 1250000, 0, 10000000),
                    "gpt-4.1-mini" => rates(400000, 100000, 0, 1600000),
                    "gpt-4.1" => rates(2000000, 500000, 0, 8000000),
                    "gpt-5-mini" => rates(250000, 25000, 0, 2000000),
                    "gpt-5" => rates(1250000, 125000, 0, 10000000),
                    _ => return Err(ModelUnpriced),
                },
                _ => return Err(ModelUnpriced),
            },
            _ => return Err(ModelUnpriced),
        });
        Ok(p)
    }
    fn tier(&self, total: u32) -> Result<PricingRates> {
        if self.long_context_threshold.is_some_and(|n| total > n) {
            self.long_context.ok_or(ProviderError::ModelUnpriced)
        } else {
            Ok(self.base)
        }
    }
    pub fn estimate_reservation(&self, z1: u32, z2: u32, output: u32) -> Result<i64> {
        let total = z1.saturating_add(z2);
        if let Some(available) = self.max_supported_context_tokens.filter(|&n| total > n) {
            return Err(ProviderError::ContextLimitExceeded {
                mandatory: total.into(),
                pinned: 0,
                available,
            });
        }
        let r = self.tier(total)?;
        (price(z1, r.input.max(r.cache_write)) + price(z2, r.input) + price(output, r.output))
            .try_into()
            .map_err(|_| ProviderError::InvalidUsage)
    }
    pub fn settle(&self, u: &Usage) -> Result<i64> {
        let n = u.validate_and_normalize()?;
        let r = self.tier(n.total_input_tokens)?;
        (price(n.uncached_input_tokens, r.input)
            + price(n.cache_read_tokens, r.cache_read)
            + price(n.cache_write_tokens, r.cache_write)
            + price(n.output_tokens, r.output))
        .try_into()
        .map_err(|_| ProviderError::InvalidUsage)
    }
}
