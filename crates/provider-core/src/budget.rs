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
        if !matches!(status, "settled" | "released" | "unresolved")
            || (status == "settled") != settled.is_some()
        {
            return Err(ProviderError::Validation);
        }
        let changed = tx.execute(
            "UPDATE budget_ledger SET status=?, settled_microusd=?,
                 settled_at=? WHERE request_id=? AND status IN ('reserved', 'unresolved')",
            params![status, settled, now.timestamp_millis(), request],
        )?;
        if changed == 0 {
            return Err(ProviderError::Validation);
        }
        Ok(())
    }
}
