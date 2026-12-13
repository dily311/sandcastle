use story::{ModelPrice, Result, Store};

/// 100만 토큰당 달러
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub long: Option<(u64, f64, f64)>,
}

impl Price {
    const fn new(input: f64, output: f64) -> Self {
        Self { input, output, long: None }
    }

    const fn with_long(mut self, above: u64, input: f64, output: f64) -> Self {
        self.long = Some((above, input, output));
        self
    }

    pub fn cost(self, input_tokens: u64, output_tokens: u64) -> f64 {
        let (input, output) = match self.long {
            Some((above, input, output)) if input_tokens > above => (input, output),
            _ => (self.input, self.output),
        };
        (input_tokens as f64 * input + output_tokens as f64 * output) / 1_000_000.0
    }
}

const DEFAULTS: &[(&str, &str, Price)] = &[
    ("claude-fable-5-1", "", Price::new(10.0, 50.0)),
    ("claude-opus-5-5", "", Price::new(4.0, 20.0)),
    ("claude-opus-5", "", Price::new(5.0, 25.0)),
    ("claude-opus-4-8", "", Price::new(5.0, 25.0)),
    ("claude-opus-4-7", "", Price::new(5.0, 25.0)),
    ("claude-sonnet-5-5", "", Price::new(2.0, 10.0)),
    ("claude-sonnet-5", "", Price::new(2.0, 10.0)),
    ("claude-sonnet-4-6", "", Price::new(3.0, 15.0)),
    ("claude-haiku-5-5", "", Price::new(0.1, 0.5).with_long(100000, 0.5, 2.5)),
    ("claude-haiku-4-5", "", Price::new(1.0, 5.0)),
    ("gpt-6-2-astra", "", Price::new(8.0, 40.0)),
    ("gpt-6-2-sol", "", Price::new(2.0, 10.0)),
    ("gpt-6-1-terra", "", Price::new(1.0, 5.0)),
    ("gpt-6-luna", "", Price::new(0.1, 0.5)),
    ("gpt-4o", "", Price::new(2.5, 10.0)),
    ("gpt-4o-mini", "", Price::new(0.15, 0.6)),
    ("gpt-4-1", "", Price::new(2.0, 8.0)),
    ("gpt-4-1-mini", "", Price::new(0.4, 1.6)),
    ("gpt-4-1-nano", "", Price::new(0.1, 0.4)),
    ("text-embedding-3-small", "", Price::new(0.02, 0.0)),
    ("text-embedding-3-large", "", Price::new(0.13, 0.0)),
    ("gemini-4-carbon", "", Price::new(2.0, 10.0)),
    ("gemini-4-carbon", "2026-12-01", Price::new(4.0, 20.0)),
    ("gemini-4-argon", "", Price::new(2.0, 10.0)),
    ("gemini-4-argon", "2026-12-01", Price::new(4.0, 20.0)),
    ("gemini-4-neon", "", Price::new(3.0, 15.0)),
    ("gemini-4-hydrogen", "", Price::new(1.5, 7.5)),
    ("gemini-3-8-flash", "", Price::new(0.75, 3.75)),
    ("gemini-3-8-flash", "2027-01-01", Price::new(1.5, 7.5)),
    ("gemini-3-7-flash", "", Price::new(0.75, 3.75)),
    ("gemini-3-7-flash", "2027-01-01", Price::new(1.5, 7.5)),
    ("gemini-3-5-flash", "", Price::new(1.5, 9.0)),
    ("gemini-3-5-flash-lite", "", Price::new(0.35, 2.5)),
    ("gemini-3-1-pro", "", Price::new(2.0, 12.0).with_long(200000, 4.0, 18.0)),
    ("gemini-2-5-pro", "", Price::new(1.25, 10.0).with_long(200000, 2.5, 15.0)),
    ("gemini-2-5-flash", "", Price::new(0.3, 2.5)),
    ("gemini-2-5-flash-lite", "", Price::new(0.1, 0.4)),
    ("deepseek-v4-1-flash", "", Price::new(0.3, 1.2)),
    ("deepseek-v4-pro", "", Price::new(1.32, 3.96)),
];

/// id 뒤에 올 수 있는 꼬리: 날짜(-20250929, -2024-08-06), -latest, @버전, :태그. 그 밖(-mini, -5 …)은 다른 모델이다
fn is_variant_suffix(rest: &str) -> bool {
    if rest.is_empty() || rest.starts_with('@') || rest.starts_with(':') || rest == "-latest" {
        return true;
    }
    let Some(d) = rest.strip_prefix('-') else { return false };
    let b = d.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r).is_some_and(|s| s.iter().all(u8::is_ascii_digit));
    (b.len() == 8 && digits(0..8)) || (b.len() == 10 && digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10))
}

pub fn default_price_on(model: &str, today: &str) -> Option<Price> {
    let name = ModelPrice::model_key(model);
    DEFAULTS
        .iter()
        .copied()
        .filter(|&(id, from, _)| from <= today && name.strip_prefix(id).is_some_and(is_variant_suffix))
        .max_by_key(|&(id, from, _)| (id.len(), from))
        .map(|(_, _, price)| price)
        .or_else(|| catalog_price(model))
}

fn catalog_price(model: &str) -> Option<Price> {
    let p = crate::adapter::catalog::meta(model)?.pricing.as_ref()?;
    Some(Price {
        input: p.input,
        output: p.output,
        long: p.long.as_ref().map(|l| (l.above, l.input, l.output)),
    })
}

pub fn lookup(db: &Store, provider: &str, model: &str) -> Result<Option<Price>> {
    if let Some(price) = db.model_price(provider, model)? {
        return Ok(Some(Price::new(price.input_per_mtok, price.output_per_mtok)));
    }
    Ok(default_price_on(model, &db.local_date()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-11-19";

    #[test]
    fn matches_exact_and_dated_but_not_other_variants() {
        assert_eq!(default_price_on("claude-opus-5-5", TODAY).map(|p| p.output), Some(20.0));
        assert_eq!(default_price_on("claude-opus-5-5-20260922", TODAY).map(|p| p.output), Some(20.0));
        assert_eq!(default_price_on("anthropic/claude-sonnet-4.6", TODAY).map(|p| p.input), Some(3.0));

        assert_eq!(default_price_on("claude-opus-5", TODAY).map(|p| p.input), Some(5.0));

        assert!(default_price_on("claude-opus-5-6", TODAY).is_none());
        assert!(default_price_on("gpt-4o-audio-preview", TODAY).is_none());
        assert_eq!(default_price_on("gpt-4o-mini", TODAY).map(|p| p.input), Some(0.15));
        assert_eq!(default_price_on("gpt-4o", TODAY).map(|p| p.input), Some(2.5));
        assert_eq!(default_price_on("models/gemini-2.5-flash-lite", TODAY).map(|p| p.output), Some(0.4));
        assert!(default_price_on("", TODAY).is_none());

        assert_eq!(default_price_on("gpt-4o-2024-08-06", TODAY).map(|p| p.input), Some(2.5));
        assert_eq!(default_price_on("gpt-4o-mini-2024-07-18", TODAY).map(|p| p.input), Some(0.15));
        assert!(default_price_on("gpt-4o-2024-08", TODAY).is_none());
    }

    #[test]
    fn cost_is_tokens_times_price_per_million() {
        let p = Price {
            input: 4.0,
            output: 20.0,
            long: None,
        };
        assert!((p.cost(500_000, 100_000) - 4.0).abs() < 1e-9);
        assert_eq!(p.cost(0, 0), 0.0);
    }

    #[test]
    fn long_inputs_use_the_higher_tier() {
        let haiku = default_price_on("claude-haiku-5-5", TODAY).unwrap();

        assert!((haiku.cost(100_000, 1_000_000) - (0.01 + 0.5)).abs() < 1e-9);
        assert!((haiku.cost(100_001, 1_000_000) - (0.050_000_5 + 2.5)).abs() < 1e-9);
    }

    #[test]
    fn announced_price_changes_apply_from_their_date() {
        assert_eq!(default_price_on("gemini-4-argon", "2026-11-30").map(|p| p.input), Some(2.0));
        assert_eq!(default_price_on("gemini-4-argon", "2026-12-01").map(|p| (p.input, p.output)), Some((4.0, 20.0)));
        assert_eq!(default_price_on("gemini-3.8-flash", "2026-12-31").map(|p| p.input), Some(0.75));
        assert_eq!(default_price_on("gemini-3.8-flash", "2027-01-01").map(|p| p.input), Some(1.5));
    }

    #[test]
    fn dots_and_dashes_are_the_same_in_model_names() {
        assert_eq!(default_price_on("GPT-6.2-Astra", TODAY).map(|p| p.input), Some(8.0));
        assert_eq!(default_price_on("gpt-6-2-sol", TODAY).map(|p| p.input), Some(2.0));
        assert_eq!(default_price_on("deepseek/deepseek-v4.1-flash", TODAY).map(|p| p.output), Some(1.2));

        assert!(default_price_on("gpt-6-2-astra-2", TODAY).is_none());
    }

    #[test]
    fn falls_back_to_the_model_list_pricing_when_the_default_table_has_none() {
        assert!(DEFAULTS.iter().all(|&(id, _, _)| id != "claude-fable-5-2" && id != "deepseek-flash"));
        assert_eq!(default_price_on("claude-fable-5-2", TODAY).map(|p| (p.input, p.output)), Some((8.0, 40.0)));
        assert_eq!(default_price_on("deepseek-flash", TODAY).map(|p| (p.input, p.output)), Some((0.3, 1.2)));

        assert_eq!(default_price_on("gemini-4-argon", "2026-12-01").map(|p| p.input), Some(4.0));

        assert!(default_price_on("gpt-5.6-luna", TODAY).is_none());
    }

    #[test]
    fn default_table_parses() {
        assert!(DEFAULTS.len() > 20);
        assert!(DEFAULTS.iter().all(|(_, _, e)| e.input >= 0.0 && e.output >= 0.0));
    }

    #[test]
    fn overrides_are_scoped_to_the_provider_and_model() -> Result<()> {
        let mut db = Store::in_memory()?;
        db.set_model_price(
            "custom",
            "gpt-4o",
            story::ModelPrice {
                input_per_mtok: 6.0,
                output_per_mtok: 9.0,
            },
        )?;
        assert_eq!(lookup(&db, "CUSTOM", "models/GPT-4O")?, Some(Price::new(6.0, 9.0)));
        assert_eq!(lookup(&db, "openai", "gpt-4o")?, Some(Price::new(2.5, 10.0)));
        assert_eq!(lookup(&db, "custom", "unlisted")?, None);
        Ok(())
    }
}
