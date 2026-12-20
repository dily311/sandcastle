use super::*;
use chrono::{DateTime, Datelike, Utc};

pub struct BudgetLedger;
pub const AUTO_RETRIES: u32 = 0;
impl BudgetLedger {
    pub fn policy(db: &Connection) -> Result<BudgetPolicy> {
        Ok(
            db.query_row("SELECT * FROM budget_policy WHERE id=1", [], |r| {
                Ok(BudgetPolicy {
                    auto_paid_enabled: r.get("auto_paid_enabled")?,
                    daily_limit_microusd: r.get("daily_limit_microusd")?,
                    monthly_limit_microusd: r.get("monthly_limit_microusd")?,
                    updated_at_ms: r.get("updated_at")?,
                })
            })?,
        )
    }
    pub fn set_policy(tx: &Transaction<'_>, policy: BudgetPolicy) -> Result<BudgetPolicy> {
        tx.execute(
            "UPDATE budget_policy SET auto_paid_enabled=?, daily_limit_microusd=?,
                 monthly_limit_microusd=?, updated_at=? WHERE id=1",
            params![
                policy.auto_paid_enabled,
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
        if !p.auto_paid_enabled
            && matches!(
                kind,
                "memory_extract" | "memory_compress" | "proactive_contact"
            )
        {
            return Err(ProviderError::PaidCallDisabled);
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

#[derive(Debug, Default, Clone, Copy)]
pub struct Usage {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
}
#[derive(Debug, Default, Clone, Copy)]
pub struct Pricing {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
}
impl Pricing {
    pub fn resolve(kind: &str, model: &str, location: &str, now_ms: i64) -> Result<Self> {
        if kind == "fake" {
            return Ok(Self::default());
        }
        if kind != "vertex" || model != "gemini-3.8-flash" {
            return Err(ProviderError::ModelUnpriced);
        }
        let factor = if now_ms >= 1_798_761_600_000 { 2 } else { 1 };
        let rate = |base: u64| {
            let n = base * factor;
            if location == "global" {
                n
            } else {
                (n * 110).div_ceil(100)
            }
        };
        Ok(Self {
            input: rate(750_000),
            cached: rate(75_000),
            output: rate(3_750_000),
        })
    }
    pub fn cost(&self, input: u32, cached: u32, output: u32) -> i64 {
        let cached = input.min(cached);
        let price =
            |tokens: u32, rate: u64| u64::from(tokens).saturating_mul(rate).div_ceil(1_000_000);
        price(input - cached, self.input)
            .saturating_add(price(cached, self.cached))
            .saturating_add(price(output, self.output))
            .min(i64::MAX as u64) as i64
    }
}
