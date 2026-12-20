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
        fixed_prefix: "fixed".into(),
        dynamic_suffix: "user".into(),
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
