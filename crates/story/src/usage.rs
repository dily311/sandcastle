use rusqlite::{params, Connection, OptionalExtension};

use crate::{Result, Store};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetLimits {
    pub daily_usd: Option<f64>,
    pub monthly_usd: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    pub daily_usd: f64,
    pub monthly_usd: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPrice {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
}

impl ModelPrice {
    pub fn model_key(model: &str) -> String {
        let last = model.rsplit('/').next().unwrap_or(model);
        last.trim().to_ascii_lowercase().replace(['.', ' '], "-")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

#[derive(Debug, PartialEq)]
pub struct Usage {
    pub request_id: String,
    pub at: i64,
    pub provider: String,
    pub model: String,
    pub tokens: Tokens,
    pub cost_usd: Option<f64>,
    pub estimated: bool,
    pub purpose: String,
}

impl Usage {
    pub fn new(request_id: &str, provider: &str, model: &str, purpose: &str) -> Self {
        Self {
            request_id: request_id.into(),
            at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64,
            provider: provider.into(),
            model: model.into(),
            tokens: Tokens::default(),
            cost_usd: None,
            estimated: true,
            purpose: purpose.into(),
        }
    }

    pub(crate) fn insert(&self, db: &Connection) -> Result<()> {
        db.execute(
            "INSERT INTO usage(request_id, at, provider, model, input_tokens, output_tokens, cache_read_tokens,
                               cache_write_tokens, cost_usd, estimated, purpose)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                self.request_id,
                self.at,
                self.provider,
                self.model,
                self.tokens.input,
                self.tokens.output,
                self.tokens.cache_read,
                self.tokens.cache_write,
                self.cost_usd,
                self.estimated,
                self.purpose,
            ],
        )?;
        Ok(())
    }
}

impl Store {
    pub fn record_usage(&mut self, usage: &Usage) -> Result<()> {
        usage.insert(&self.0)
    }

    pub fn usage(&self, request_id: &str) -> Result<Option<Usage>> {
        Ok(self
            .0
            .query_row(
                "SELECT at, provider, model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                    cost_usd, estimated, purpose FROM usage WHERE request_id = ?",
                [request_id],
                |row| {
                    Ok(Usage {
                        request_id: request_id.into(),
                        at: row.get(0)?,
                        provider: row.get(1)?,
                        model: row.get(2)?,
                        tokens: Tokens {
                            input: row.get(3)?,
                            output: row.get(4)?,
                            cache_read: row.get(5)?,
                            cache_write: row.get(6)?,
                        },
                        cost_usd: row.get(7)?,
                        estimated: row.get(8)?,
                        purpose: row.get(9)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn budget_limits(&self) -> Result<BudgetLimits> {
        Ok(self.0.query_row("SELECT daily_usd, monthly_usd FROM budget_limits WHERE id = 1", [], |row| {
            Ok(BudgetLimits {
                daily_usd: row.get(0)?,
                monthly_usd: row.get(1)?,
            })
        })?)
    }

    pub fn set_budget_limits(&mut self, limits: BudgetLimits) -> Result<()> {
        if [limits.daily_usd, limits.monthly_usd].into_iter().flatten().any(|n| !n.is_finite() || n < 0.0) {
            return Err(crate::Error::InvalidBudgetLimit);
        }
        self.0.execute(
            "UPDATE budget_limits SET daily_usd = ?, monthly_usd = ? WHERE id = 1",
            params![limits.daily_usd, limits.monthly_usd],
        )?;
        Ok(())
    }

    pub fn spent(&self) -> Result<Spent> {
        Ok(self.0.query_row(
            "SELECT total(cost_usd) FILTER (WHERE at >= unixepoch('now', 'localtime', 'start of day', 'utc')),
                    total(cost_usd) FROM usage
             WHERE at >= unixepoch('now', 'localtime', 'start of month', 'utc') AND at <= unixepoch()",
            [],
            |row| {
                Ok(Spent {
                    daily_usd: row.get(0)?,
                    monthly_usd: row.get(1)?,
                })
            },
        )?)
    }

    pub fn local_date(&self) -> Result<String> {
        Ok(self.0.query_row("SELECT date('now', 'localtime')", [], |row| row.get(0))?)
    }

    pub fn model_price(&self, provider: &str, model: &str) -> Result<Option<ModelPrice>> {
        Ok(self
            .0
            .query_row(
                "SELECT input_per_mtok, output_per_mtok FROM model_prices WHERE provider = ? AND model = ?",
                [provider, &ModelPrice::model_key(model)],
                |row| {
                    Ok(ModelPrice {
                        input_per_mtok: row.get(0)?,
                        output_per_mtok: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn set_model_price(&mut self, provider: &str, model: &str, price: ModelPrice) -> Result<()> {
        self.0.execute(
            "INSERT INTO model_prices(provider, model, input_per_mtok, output_per_mtok) VALUES (?, ?, ?, ?)
             ON CONFLICT(provider, model) DO UPDATE SET input_per_mtok = excluded.input_per_mtok, output_per_mtok = excluded.output_per_mtok",
            params![provider, ModelPrice::model_key(model), price.input_per_mtok, price.output_per_mtok],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_limit_cannot_silently_disable_the_budget() -> Result<()> {
        let mut db = Store::in_memory()?;
        let limits = BudgetLimits {
            daily_usd: Some(0.0),
            monthly_usd: Some(2.0),
        };
        db.set_budget_limits(limits)?;
        for invalid in [f64::NAN, f64::INFINITY, -1.0] {
            assert!(db
                .set_budget_limits(BudgetLimits {
                    daily_usd: Some(invalid),
                    monthly_usd: None
                })
                .is_err());
        }
        assert_eq!(db.budget_limits()?, limits);
        Ok(())
    }

    #[test]
    fn totals_use_local_calendar_and_keep_original_costs() -> Result<()> {
        let mut db = Store::in_memory()?;
        assert_eq!(db.budget_limits()?, BudgetLimits::default());
        let mut usage = Usage::new("now", "p", "m", "diary");
        usage.cost_usd = Some(0.25);
        db.record_usage(&usage)?;
        assert!(db.record_usage(&usage).is_err());
        assert_eq!(db.usage("now")?, Some(usage));
        let mut prior = Usage::new("prior", "p", "m", "scene");
        prior.at =
            db.0.query_row("SELECT unixepoch('now','localtime','start of month','utc') - 1", [], |r| r.get(0))?;
        prior.cost_usd = Some(10.0);
        db.record_usage(&prior)?;
        db.set_model_price(
            "p",
            "m",
            ModelPrice {
                input_per_mtok: 1.0,
                output_per_mtok: 2.0,
            },
        )?;
        assert_eq!(
            db.spent()?,
            Spent {
                daily_usd: 0.25,
                monthly_usd: 0.25
            }
        );
        Ok(())
    }
}
