//! Prices saved on a profile, and the model list that offers them.
//!
//! A paid call needs a price, because the budget is reserved before it. The built-in list covers
//! a few models. Any other price comes from the provider's own list or from the person.

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Micro-USD per million tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ModelPrice {
    pub input: u32,
    pub output: u32,
    /// Unknown cache prices count as plain input.
    pub cache_read: Option<u32>,
    pub cache_write: Option<u32>,
    pub long: Option<LongPrice>,
}
/// Replaces the whole price for a prompt above `above_tokens`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct LongPrice {
    pub above_tokens: u32,
    pub input: u32,
    pub output: u32,
    pub cache_read: Option<u32>,
    pub cache_write: Option<u32>,
}
fn rates(input: u32, output: u32, read: Option<u32>, write: Option<u32>) -> PricingRates {
    PricingRates {
        input: input.into(),
        output: output.into(),
        cache_read: read.unwrap_or(input).into(),
        cache_write: write.unwrap_or(input).into(),
    }
}
impl From<ModelPrice> for Pricing {
    fn from(p: ModelPrice) -> Self {
        Self {
            base: rates(p.input, p.output, p.cache_read, p.cache_write),
            long_context_threshold: p.long.map(|l| l.above_tokens),
            long_context: p
                .long
                .map(|l| rates(l.input, l.output, l.cache_read, l.cache_write)),
            max_supported_context_tokens: None,
        }
    }
}
impl From<Pricing> for ModelPrice {
    fn from(p: Pricing) -> Self {
        let n = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        Self {
            input: n(p.base.input),
            output: n(p.base.output),
            cache_read: Some(n(p.base.cache_read)),
            cache_write: Some(n(p.base.cache_write)),
            long: p
                .long_context
                .zip(p.long_context_threshold)
                .map(|(r, above_tokens)| LongPrice {
                    above_tokens,
                    input: n(r.input),
                    output: n(r.output),
                    cache_read: Some(n(r.cache_read)),
                    cache_write: Some(n(r.cache_write)),
                }),
        }
    }
}

pub(crate) fn saved(db: &Connection, profile: &str) -> Result<BTreeMap<String, ModelPrice>> {
    let mut stmt = db.prepare("SELECT model,price_json FROM model_prices WHERE profile_id=?")?;
    let rows = stmt.query_map([profile], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (model, json) = row?;
        let price = serde_json::from_str(&json).map_err(|_| ProviderError::Validation)?;
        out.insert(model, price);
    }
    Ok(out)
}
pub fn set_model_price(
    tx: &Transaction<'_>,
    profile: &str,
    model: &str,
    price: Option<ModelPrice>,
) -> Result<()> {
    let model = model.trim();
    profile_metadata(tx, profile)?;
    if model.is_empty()
        || price
            .and_then(|p| p.long)
            .is_some_and(|l| l.above_tokens == 0)
    {
        return Err(ProviderError::Validation);
    }
    match price {
        Some(price) => tx.execute(
            "INSERT INTO model_prices(profile_id,model,price_json,updated_at) VALUES(?1,?2,?3,?4)
             ON CONFLICT DO UPDATE SET price_json=?3,updated_at=?4",
            params![
                profile,
                model,
                serde_json::to_string(&price).map_err(|_| ProviderError::Validation)?,
                chrono::Utc::now().timestamp_millis()
            ],
        )?,
        None => tx.execute(
            "DELETE FROM model_prices WHERE profile_id=? AND model=?",
            [profile, model],
        )?,
    };
    Ok(())
}

impl ProviderProfile {
    /// A price saved here wins over the built-in one.
    pub fn pricing(&self, model: &str, now_ms: i64) -> Result<Pricing> {
        match self.prices.get(model) {
            Some(price) => Ok((*price).into()),
            None => Pricing::resolve(&self.provider_kind, model, &self.pricing_target()?, now_ms),
        }
    }
}

/// A model as the provider lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListedModel {
    pub id: String,
    pub context_tokens: Option<u32>,
    pub max_output_tokens: Option<u32>,
    pub price: Option<ModelPrice>,
}

/// Dollars per token, as text, to micro-USD per million tokens, rounded up.
fn per_million(value: &Value) -> Option<u32> {
    let dollars: f64 = match value {
        Value::String(s) => s.trim().parse().ok()?,
        other => other.as_f64()?,
    };
    let micro = (dollars * 1e12 - 1e-3).ceil().max(0.0);
    (dollars.is_finite() && dollars >= 0.0 && micro <= f64::from(u32::MAX)).then_some(micro as u32)
}
/// OpenRouter's `pricing`. Models with a charge per request cannot be budgeted by tokens.
fn listed_price(pricing: &Value) -> Option<ModelPrice> {
    let fee = &pricing["request"];
    if !fee.is_null() && per_million(fee) != Some(0) {
        return None;
    }
    let long = pricing["overrides"].as_array().and_then(|tiers| {
        // The dearest tier from the first threshold on, so the estimate is never low.
        let above_tokens = tiers
            .iter()
            .filter_map(|t| t["min_prompt_tokens"].as_u64())
            .min()?;
        let dearest = tiers
            .iter()
            .max_by_key(|t| per_million(&t["prompt"]).unwrap_or(0))?;
        Some(LongPrice {
            above_tokens: above_tokens.try_into().ok()?,
            input: per_million(&dearest["prompt"])?,
            output: per_million(&dearest["completion"])?,
            cache_read: per_million(&dearest["input_cache_read"]),
            cache_write: per_million(&dearest["input_cache_write"]),
        })
    });
    Some(ModelPrice {
        input: per_million(&pricing["prompt"])?,
        output: per_million(&pricing["completion"])?,
        cache_read: per_million(&pricing["input_cache_read"]),
        cache_write: per_million(&pricing["input_cache_write"]),
        long: long.filter(|l| l.above_tokens > 0),
    })
}
pub(crate) fn listed(m: &Value, id: &str) -> ListedModel {
    let tokens = |names: &[&Value]| {
        names
            .iter()
            .find_map(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    ListedModel {
        id: id.to_owned(),
        context_tokens: tokens(&[
            &m["context_length"],
            &m["inputTokenLimit"],
            &m["max_input_tokens"],
        ]),
        max_output_tokens: tokens(&[
            &m["top_provider"]["max_completion_tokens"],
            &m["outputTokenLimit"],
            &m["max_tokens"],
        ]),
        price: listed_price(&m["pricing"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openrouter_prices_become_budget_prices() {
        let m = json!({"id":"anthropic/claude-haiku-5.5","context_length":1000000,"top_provider":{"max_completion_tokens":128000},
            "pricing":{"prompt":"0.0000001","completion":"0.0000005","input_cache_read":"0.00000001","input_cache_write":"0.000000125",
            "overrides":[{"min_prompt_tokens":100000,"prompt":"0.0000005","completion":"0.0000025"}]}});
        let model = listed(&m, "anthropic/claude-haiku-5.5");
        assert_eq!(
            (model.context_tokens, model.max_output_tokens),
            (Some(1_000_000), Some(128_000))
        );
        let price = model.price.unwrap();
        assert_eq!((price.input, price.output), (100_000, 500_000));
        assert_eq!(
            (price.cache_read, price.cache_write),
            (Some(10_000), Some(125_000))
        );
        let pricing = Pricing::from(price);
        // The input may all be written to the cache, which costs more here.
        assert_eq!(
            pricing.estimate_reservation(1_000, 0, 1_000).unwrap(),
            125 + 500
        );
        assert_eq!(
            pricing.estimate_reservation(200_000, 0, 1_000).unwrap(),
            100_000 + 2_500
        );
        assert_eq!(Pricing::from(ModelPrice::from(pricing)).base, pricing.base);
    }

    #[test]
    fn unusable_prices_are_not_offered() {
        for pricing in [
            json!({"prompt":"-1","completion":"-1"}),
            json!({"prompt":"0.000001"}),
            json!({"prompt":"0","completion":"0","request":"0.01"}),
            Value::Null,
        ] {
            assert_eq!(listed_price(&pricing), None, "{pricing}");
        }
        let free = listed_price(&json!({"prompt":"0","completion":"0"})).unwrap();
        assert_eq!((free.input, free.output), (0, 0));
    }

    #[test]
    fn saved_prices_win_and_go_with_the_profile() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        db.execute_batch(SCHEMA_V1_SQL).unwrap();
        db.execute_batch(MODEL_PRICES_SQL).unwrap();
        db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT")
            .unwrap();
        let store = InMemorySecretStore::default();
        let tx = db.transaction().unwrap();
        let input = UpsertProviderProfileInput {
            id: Some("p".into()),
            name: "P".into(),
            provider_kind: "openai".into(),
            base_url: Some("https://openrouter.ai/api/v1".into()),
            default_model: "a/b".into(),
            max_context_tokens: 10_000,
            max_output_tokens: 100,
            enabled: true,
        };
        let profile = upsert_profile(&tx, &store, input.clone()).unwrap();
        assert!(matches!(
            profile.pricing("a/b", 0),
            Err(ProviderError::ModelUnpriced)
        ));
        let price = ModelPrice {
            input: 5,
            output: 7,
            ..Default::default()
        };
        set_model_price(&tx, "p", " a/b ", Some(price)).unwrap();
        let profile = upsert_profile(&tx, &store, input).unwrap();
        assert_eq!(profile.pricing("a/b", 0).unwrap().base.output, 7);
        assert!(profile.pricing("a/c", 0).is_err());
        assert!(set_model_price(&tx, "nobody", "a", Some(price)).is_err());
        delete_profile(&tx, &store, "p").unwrap();
        let left: i64 = tx
            .query_row("SELECT count(*) FROM model_prices", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}
