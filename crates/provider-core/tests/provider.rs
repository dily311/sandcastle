use chrono::{TimeZone, Utc};
use provider_core::*;
use rusqlite::{Connection, Transaction};

fn profile(tx: &Transaction<'_>, store: &dyn SecretStore) -> Result<ProviderProfile> {
    upsert_profile(
        tx,
        store,
        UpsertProviderProfileInput {
            id: Some("id".into()),
            name: "Test".into(),
            provider_kind: "fake".into(),
            base_url: None,
            default_model: "test".into(),
            max_context_tokens: 100,
            max_output_tokens: 10,
            enabled: true,
        },
    )
}

#[test]
fn only_opaque_secret_reference_reaches_sqlite() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("provider.db");
    let store = InMemorySecretStore::default();
    let secret = "private-test-value-123456789";
    let mut db = Connection::open(&path)?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(MODEL_PRICES_SQL)?;
    db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT")?;
    let tx = db.transaction()?;
    assert!(!profile(&tx, &store)?.has_secret);
    assert!(set_secret(&tx, &store, "id", Some(secret))?);
    assert!(profile(&tx, &store)?.has_secret);
    let key: String = tx.query_row("SELECT secret_ref FROM provider_profiles", [], |r| r.get(0))?;
    assert_eq!(store.get(&key)?.unwrap().expose(), secret);
    assert!(!format!("{:?}", list_profiles(&tx, &store)?).contains(secret));
    let err = set_secret(&tx, &store, "missing", Some(secret)).unwrap_err();
    assert!(!format!("{err:?} {err}").contains(secret));
    assert!(!set_secret(&tx, &store, "id", Some(""))?);
    assert!(!list_profiles(&tx, &store)?[0].has_secret);
    tx.commit()?;
    drop(db);
    assert!(!std::fs::read(path)
        .unwrap()
        .windows(secret.len())
        .any(|w| w == secret.as_bytes()));
    Ok(())
}
#[test]
fn hard_daily_monthly_caps_include_unresolved_and_settled() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(MODEL_PRICES_SQL)?;
    db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT")?;
    let tx = db.transaction()?;
    profile(&tx, &InMemorySecretStore::default())?;
    let now = Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap();
    let tomorrow = now + chrono::Duration::days(1);
    let next = tomorrow + chrono::Duration::days(1);
    BudgetLedger::set_policy(
        &tx,
        BudgetPolicy {
            auto_paid_enabled: false,
            daily_limit_microusd: Some(10),
            monthly_limit_microusd: Some(13),
            updated_at_ms: 0,
        },
    )?;
    for kind in ["memory_extract", "memory_compress", "proactive_contact"] {
        assert!(matches!(
            BudgetLedger::reserve(&tx, "id", "blocked", kind, 1, now),
            Err(ProviderError::PaidCallDisabled)
        ));
    }
    assert_eq!(AUTO_RETRIES, 0);
    assert!(!tx.prepare("SELECT 1 FROM budget_ledger")?.exists([])?);
    let reserve = |key, n, at| BudgetLedger::reserve(&tx, "id", key, "main_generate", n, at);
    reserve("zero", 0, now)?;
    assert!(BudgetLedger::finish(&tx, "zero", "released", Some(1), now).is_err());
    BudgetLedger::finish(&tx, "zero", "released", Some(0), now)?;
    assert!(tx.query_row(
        "SELECT settled_microusd IS NULL FROM budget_ledger WHERE request_id='zero'",
        [],
        |r| r.get::<_, bool>(0)
    )?);
    reserve("a", 8, now)?;
    BudgetLedger::finish(&tx, "a", "settled", Some(5), now)?;
    reserve("b", 3, now)?;
    BudgetLedger::finish(&tx, "b", "unresolved", None, now)?;
    reserve("c", 2, now)?;
    assert!(matches!(
        reserve("d", 1, now),
        Err(ProviderError::BudgetExceeded)
    ));
    let snapshot = BudgetLedger::snapshot(&tx, now)?;
    assert_eq!(
        (
            snapshot.daily_spent_microusd,
            snapshot.reserved_microusd,
            snapshot.unresolved_count
        ),
        (10, 2, 1)
    );
    reserve("d", 3, tomorrow)?;
    assert!(matches!(
        reserve("e", 1, tomorrow),
        Err(ProviderError::BudgetExceeded)
    ));
    BudgetLedger::finish(&tx, "c", "released", None, tomorrow)?;
    reserve("e", 2, tomorrow)?;
    reserve("f", 10, next)?;
    assert_eq!(
        BudgetLedger::snapshot(&tx, tomorrow)?.monthly_spent_microusd,
        13
    );
    assert_eq!(
        BudgetLedger::snapshot(&tx, next)?.monthly_spent_microusd,
        10
    );
    Ok(())
}

#[tokio::test]
async fn hard_stop_before_stream_and_disjoint_history() -> Result<()> {
    let mut x = ContextPlanInput {
        max_context_tokens: 12000,
        max_output_tokens: 2000,
        static_system_tokens: 800,
        current_user_input_tokens: 200,
        pinned_memory_tokens: 300,
        active_short_term_tokens: 200,
        recent_k_tokens: 500,
    };
    let plan = plan_four_buckets(&x)?;
    assert_eq!(
        (
            plan.bucket1_used_tokens,
            plan.bucket2_dynamic_budget,
            plan.bucket3_zone1_summary_budget,
            plan.bucket4_zone1_history_budget
        ),
        (1000, 1600, 2000, 4400)
    );
    for budget in [1300, 1700, 2000, 10000, u32::MAX - 2000] {
        x.max_context_tokens = budget + 2000;
        let p = plan_four_buckets(&x)?;
        let (recent, earlier) = history_ranges(&p, &x, 6000);
        assert!(earlier.end <= recent.start && earlier.end <= 5500);
        assert!(
            p.mandatory_tokens
                + p.bucket1_used_tokens
                + p.bucket2_dynamic_budget
                + p.bucket3_zone1_summary_budget
                + p.bucket4_zone1_history_budget
                <= p.available_tokens
        );
    }
    let fake = FakeProviderAdapter {
        chunks: vec!["a".into(), "b".into()],
    };
    let zones = PromptZones {
        fixed_system: "fixed".into(),
        dynamic_context: "user".into(),
        ..Default::default()
    };
    let mut output = String::new();
    for budget in [999, 1299] {
        x.max_context_tokens = budget + 2000;
        let result = stream_planned(&fake, &zones, &x, &mut |s| output.push_str(s)).await;
        assert!(matches!(
            result,
            Err(ProviderError::ContextLimitExceeded { .. })
        ));
        assert!(output.is_empty());
    }
    x.max_context_tokens = 3300;
    stream_planned(&fake, &zones, &x, &mut |s| output.push_str(s)).await?;
    assert_eq!(output, "ab");
    x.static_system_tokens = u32::MAX;
    assert!(matches!(
        plan_four_buckets(&x),
        Err(ProviderError::ContextLimitExceeded { .. })
    ));
    Ok(())
}

#[test]
fn settlement_records_usage_and_is_immune_to_reconciliation() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(MODEL_PRICES_SQL)?;
    db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT")?;
    let tx = db.transaction()?;
    profile(&tx, &InMemorySecretStore::default())?;
    let now = Utc::now();
    let rates = Pricing {
        base: PricingRates {
            input: 1_000_000,
            cache_write: 1_000_000,
            cache_read: 500_000,
            output: 2_000_000,
        },
        ..Default::default()
    };
    let estimate = rates.estimate_reservation(50, 0, 10)?;
    BudgetLedger::reserve(&tx, "id", "attempt:a", "main_generate", estimate, now)?;
    let usage = Usage {
        input_tokens: 30,
        output_tokens: 4,
        cached_tokens: Some(10),
        cache_write_tokens: Some(3),
        input_excludes_cache: false,
    };
    BudgetLedger::finish_with_usage(
        &tx,
        "attempt:a",
        "settled",
        Some(rates.settle(&usage)?),
        Some(&usage),
        now,
    )?;
    assert!(!BudgetLedger::reconcile_if_reserved(
        &tx,
        "attempt:a",
        true,
        now
    )?);
    let actual:(i64,i64,i64,i64,i64,i64)=tx.query_row("SELECT estimated_microusd,settled_microusd,input_tokens,output_tokens,cached_tokens,cache_write_tokens FROM budget_ledger",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
    assert_eq!(actual, (70, 33, 30, 4, 10, 3));
    Ok(())
}
