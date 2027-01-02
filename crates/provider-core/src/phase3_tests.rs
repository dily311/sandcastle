use super::*;
use serde_json::json;
#[test]
fn tier_and_endpoint_prices() -> Result<()> {
    for (k, loc) in [("gemini", ""), ("vertex", "global")] {
        let p = Pricing::resolve(k, "gemini-2.5-pro", loc, 0)?;
        assert_eq!(p.estimate_reservation(200000, 0, 1)?, 250010);
        assert_eq!(
            p.settle(&Usage {
                input_tokens: 200001,
                cached_tokens: Some(1),
                output_tokens: 1,
                ..Default::default()
            })?,
            500016
        );
    }
    let p = Pricing::resolve("claude", "claude-opus-4-5", "", 0)?;
    assert_eq!(p.estimate_reservation(100, 10, 1)?, 700);
    assert!(p.estimate_reservation(200000, 1, 1).is_err());
    let mut u = Usage {
        input_tokens: 10,
        output_tokens: 1,
        cached_tokens: Some(2),
        cache_write_tokens: Some(4),
        input_excludes_cache: true,
    };
    assert_eq!(p.settle(&u)?, 101);
    u.input_tokens = u32::MAX;
    assert!(matches!(p.settle(&u), Err(ProviderError::InvalidUsage)));
    u.input_excludes_cache = false;
    u.cached_tokens = Some(u32::MAX);
    assert!(p.settle(&u).is_err());
    for (url, model, ok) in [
        ("https://api.openai.com/v1", "gpt-5", true),
        ("https://other.example/v1", "gpt-5", false),
        ("https://openrouter.ai/api/v1", "a:free", true),
        ("https://openrouter.ai/api/v1", "a:online:free", false),
        ("https://openrouter.ai/api/v1", "x:free:online", false),
        (
            "https://integrate.api.nvidia.com/v1",
            "qwen/qwen4-35b-a3b",
            true,
        ),
        ("https://integrate.api.nvidia.com/v1", "other", false),
        ("http://localhost:1234/v1", "local", true),
    ] {
        assert_eq!(Pricing::resolve("openai", model, url, 0).is_ok(), ok);
    }
    // Gemini 4 family pricing (95% cache read discount) & 4,096 min implicit cache tokens
    for (model, exp_in, exp_cache, exp_out) in [
        ("gemini-helium", 1_500_000, 75_000, 7_500_000),
        ("gemini-4-helium", 1_500_000, 75_000, 7_500_000),
        ("gemini-4-hydrogen", 1_500_000, 75_000, 7_500_000),
        ("gemini-4-neon", 3_000_000, 150_000, 15_000_000),
        ("gemini-4-carbon", 4_000_000, 200_000, 20_000_000),
    ] {
        for (kind, loc) in [("gemini", ""), ("vertex", "global")] {
            let p = Pricing::resolve(kind, model, loc, 0)?;
            assert_eq!(p.base.input, exp_in);
            assert_eq!(p.base.cache_read, exp_cache);
            assert_eq!(p.base.output, exp_out);
            assert_eq!(provider_min_cache_tokens(kind, model), 4096);
        }
        let reg = Pricing::resolve("vertex", model, "us-central1", 0)?;
        assert_eq!(reg.base.input, (exp_in * 110).div_ceil(100));
    }
    assert_eq!(
        provider_min_cache_tokens("vertex", "gemini-3.8-flash"),
        4096
    );
    assert_eq!(
        provider_min_cache_tokens("gemini", "gemini-2.5-flash"),
        2048
    );
    Ok(())
}
struct NoReads;
impl SecretStore for NoReads {
    fn get(&self, _: &str) -> Result<Option<Secret>> {
        panic!("unverified secret read")
    }
    fn set(&self, _: &str, _: Option<&str>) -> Result<()> {
        Ok(())
    }
}
#[test]
fn binding_guard() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(MODEL_PRICES_SQL)?;
    db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT")?;
    let tx = db.transaction()?;
    let save = |kind: &str, base: &str| {
        upsert_profile(
            &tx,
            &NoReads,
            UpsertProviderProfileInput {
                id: Some("p".into()),
                name: "test".into(),
                provider_kind: kind.into(),
                base_url: Some(base.into()),
                default_model: "m".into(),
                max_context_tokens: 100,
                max_output_tokens: 2,
                enabled: true,
            },
        )
    };
    for k in ["gemini", "claude"] {
        assert!(save(k, "https://host.test").is_err());
    }
    save("openai", "http://localhost:5000")?;
    assert!(set_secret(&tx, &NoReads, "p", Some("key")).is_err());
    let meta = || profile_metadata(&tx, "p");
    let old = meta()?.1;
    let p = save("openai", "")?;
    assert_ne!(old, meta()?.1);
    assert!(matches!(
        p.credential(&NoReads, meta()?.1.as_deref()),
        Err(ProviderError::SecretMissing)
    ));
    set_secret(&tx, &NoReads, "p", Some("key"))?;
    assert!(list_profiles(&tx, &NoReads)?[0].has_secret);
    assert!(save("openai", "https://api.openai.com/v1/")?.has_secret);
    assert!(save("openai", "https://other.test").is_err());
    assert!(save("claude", "").is_err());
    tx.execute(
        "UPDATE provider_profiles SET base_url='https://else.test'",
        [],
    )?;
    let (p, key) = meta()?;
    assert!(!p.has_secret);
    assert!(matches!(
        p.credential(&NoReads, key.as_deref()),
        Err(ProviderError::SecretMissing)
    ));
    set_secret(&tx, &NoReads, "p", None)?;
    assert_ne!(key, meta()?.1);
    save("vertex", "global")?;
    let sa = json!({"projectId":"outer-project","location":"us-central1","serviceAccount":{"type":"service_account","client_email":"x","private_key":"x"}});
    set_secret(&tx, &NoReads, "p", Some(&sa.to_string()))?;
    assert_eq!(meta()?.0.pricing_target()?, "us-central1");
    let p = meta()?.0;
    assert_eq!(verified_bound_target(&p)?, "vertex:global:us-central1");
    assert_eq!(
        incoming_bound_target(&p, &sa.to_string())?,
        verified_bound_target(&p)?
    );
    assert!(incoming_bound_target(&p, &sa.to_string().replace("us-central1", "us-east1")).is_err());
    Ok(())
}

#[test]
fn official_fixed_hosts_and_aliases() {
    for (kind, model, url) in [
        (
            "gemini",
            "gemini-2.5-pro",
            "https://generativelanguage.googleapis.com",
        ),
        ("claude", "claude-haiku-4-5", "https://api.anthropic.com"),
    ] {
        assert!(Pricing::resolve(kind, model, url, 0).is_ok());
        assert!(Pricing::resolve(kind, model, "https://elsewhere.example", 0).is_err());
        assert!(Pricing::resolve(kind, "gemini-flash-latest", "", 0).is_err());
    }
    assert_eq!(
        provider_min_cache_tokens("claude", "claude-haiku-4-5"),
        2048
    );
    assert_eq!(provider_min_cache_tokens("claude", "claude-opus-4-5"), 1024);
    assert_eq!(provider_min_cache_tokens("fake", "demo"), 0);
}
