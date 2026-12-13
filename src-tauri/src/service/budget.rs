use story::{BudgetLimits, Spent};

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(Reason),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Reason {
    #[error("하루 예산 초과")]
    Daily,
    #[error("월 예산 초과")]
    Monthly,
    #[error("예상 비용을 확인할 수 없음")]
    UnknownCost,
}

pub fn check(limits: BudgetLimits, spent: Spent, estimated_usd: Option<f64>) -> Decision {
    use Decision::{Allow, Deny};
    if limits.daily_usd.is_none() && limits.monthly_usd.is_none() {
        return Allow;
    }
    let Some(cost) = estimated_usd.filter(|n| n.is_finite() && *n >= 0.0) else {
        return Deny(Reason::UnknownCost);
    };
    if cost == 0.0 {
        return Allow;
    }
    for (limit, used, reason) in [
        (limits.daily_usd, spent.daily_usd, Reason::Daily),
        (limits.monthly_usd, spent.monthly_usd, Reason::Monthly),
    ] {
        if let Some(limit) = limit {
            if !limit.is_finite() || !used.is_finite() || used < 0.0 || used >= limit || used + cost > limit {
                return Deny(reason);
            }
        }
    }
    Allow
}

#[cfg(test)]
mod tests {
    use super::{Decision::*, *};

    #[test]
    fn paid_calls_must_fit_both_limits() {
        let limits = BudgetLimits {
            daily_usd: Some(2.0),
            monthly_usd: Some(5.0),
        };
        let mut spent = Spent {
            daily_usd: 1.5,
            monthly_usd: 4.0,
        };
        assert_eq!(check(limits, spent, Some(0.5)), Allow);
        assert_eq!(check(limits, spent, Some(0.51)), Deny(Reason::Daily));
        spent.monthly_usd = 5.0;
        assert_eq!(check(limits, spent, Some(0.01)), Deny(Reason::Monthly));
        assert_eq!(check(limits, spent, Some(0.0)), Allow);
    }

    #[test]
    fn limits_require_a_known_estimate() {
        let limits = BudgetLimits {
            daily_usd: Some(0.0),
            monthly_usd: None,
        };
        for cost in [None, Some(f64::NAN), Some(f64::INFINITY), Some(-0.1)] {
            assert_eq!(check(limits, Spent::default(), cost), Deny(Reason::UnknownCost));
        }
        assert_eq!(check(BudgetLimits::default(), Spent::default(), None), Allow);
        assert_eq!(check(limits, Spent::default(), Some(0.01)), Deny(Reason::Daily));
    }
}
