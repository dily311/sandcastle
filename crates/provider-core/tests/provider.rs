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
            daily_limit_microusd: Some(10),
            monthly_limit_microusd: Some(13),
            updated_at_ms: 0,
        },
    )?;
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
        let result = stream_planned(&fake, &zones, &x, &mut |s| output.push_str(s.text())).await;
        assert!(matches!(
            result,
            Err(ProviderError::ContextLimitExceeded { .. })
        ));
        assert!(output.is_empty());
    }
    x.max_context_tokens = 3300;
    stream_planned(&fake, &zones, &x, &mut |s| output.push_str(s.text())).await?;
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

#[test]
fn multi_api_key_pool_lifecycle_promotion_legacy_sync_and_profile_delete() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA foreign_keys = ON;")?;
    db.execute_batch(SCHEMA_V1_SQL)?;
    db.execute_batch(MODEL_PRICES_SQL)?;
    db.execute_batch("ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT;")?;
    db.execute_batch(API_KEYS_SQL)?;
    let store = InMemorySecretStore::default();
    let tx = db.transaction()?;

    let p0 = upsert_profile(
        &tx,
        &store,
        UpsertProviderProfileInput {
            id: Some("p1".into()),
            name: "OpenAI".into(),
            provider_kind: "openai".into(),
            base_url: Some("https://api.openai.com/v1".into()),
            default_model: "gpt-4.1".into(),
            max_context_tokens: 128000,
            max_output_tokens: 4096,
            enabled: true,
        },
    )?;
    assert!(!p0.has_secret && p0.api_keys.is_empty() && p0.active_key_id.is_none());

    // First key becomes active even if activate=false.
    let p1 = add_api_key(&tx, &store, "p1", "  Primary  ", "sk-first-secret", false)?;
    assert!(p1.has_secret);
    assert_eq!(p1.api_keys.len(), 1);
    assert_eq!(p1.api_keys[0].label, "Primary");
    assert!(p1.api_keys[0].is_active);
    let k1_id = p1.api_keys[0].id.clone();
    assert_eq!(p1.active_key_id.as_deref(), Some(k1_id.as_str()));
    let (meta1, ref1) = profile_metadata(&tx, "p1")?;
    assert_eq!(
        meta1.credential(&store, ref1.as_deref())?.expose(),
        "sk-first-secret"
    );

    // Second key with activate=true becomes active; first becomes inactive.
    let p2 = add_api_key(&tx, &store, "p1", "Secondary", "sk-second-secret", true)?;
    assert_eq!(p2.api_keys.len(), 2);
    let k2_id = p2.api_keys[1].id.clone();
    assert_eq!(p2.active_key_id.as_deref(), Some(k2_id.as_str()));
    assert!(!p2.api_keys[0].is_active && p2.api_keys[1].is_active);
    let (meta2, ref2) = profile_metadata(&tx, "p1")?;
    assert_eq!(
        meta2.credential(&store, ref2.as_deref())?.expose(),
        "sk-second-secret"
    );
    assert!(store.has(ref1.as_deref().unwrap())?);

    // Third key with activate=false stays inactive.
    let p3 = add_api_key(&tx, &store, "p1", "", "sk-third-secret", false)?;
    assert_eq!(p3.api_keys.len(), 3);
    let k3_id = p3.api_keys[2].id.clone();
    assert_eq!(p3.active_key_id.as_deref(), Some(k2_id.as_str()));
    let ref3 = api_key_secret_ref(&tx, "p1", &k3_id)?.unwrap();
    assert!(!format!("{p3:?}").contains("sk-"));

    // Rename key & reject unknown key.
    let renamed = rename_api_key(&tx, &store, "p1", &k3_id, "  Backup 3 ")?;
    assert_eq!(renamed.api_keys[2].label, "Backup 3");
    assert!(rename_api_key(&tx, &store, "p1", "missing", "X").is_err());

    // Select key switches active key and updates provider_profiles.(secret_ref, secret_bound_target).
    let selected = select_api_key(&tx, &store, "p1", &k1_id)?;
    assert_eq!(selected.active_key_id.as_deref(), Some(k1_id.as_str()));
    let (meta_sel, ref_sel) = profile_metadata(&tx, "p1")?;
    assert_eq!(ref_sel, ref1);
    assert_eq!(
        meta_sel.credential(&store, ref_sel.as_deref())?.expose(),
        "sk-first-secret"
    );

    // Reject provider_kind / base_url change while any key exists in provider_api_keys.
    assert!(upsert_profile(
        &tx,
        &store,
        UpsertProviderProfileInput {
            id: Some("p1".into()),
            name: "OpenAI".into(),
            provider_kind: "openai".into(),
            base_url: Some("https://other.example/v1".into()),
            default_model: "gpt-4.1".into(),
            max_context_tokens: 128000,
            max_output_tokens: 4096,
            enabled: true,
        },
    )
    .is_err());

    // Delete inactive key (k3): active stays k1, ref3 erased from store.
    let after_del_inactive = delete_api_key(&tx, &store, "p1", &k3_id)?;
    assert_eq!(after_del_inactive.api_keys.len(), 2);
    assert_eq!(
        after_del_inactive.active_key_id.as_deref(),
        Some(k1_id.as_str())
    );
    assert!(!store.has(&ref3)?);
    assert!(store.has(ref1.as_deref().unwrap())?);

    // Delete active key (k1): promotes next remaining key (k2) and erases ref1.
    let after_del_active = delete_api_key(&tx, &store, "p1", &k1_id)?;
    assert_eq!(after_del_active.api_keys.len(), 1);
    assert_eq!(
        after_del_active.active_key_id.as_deref(),
        Some(k2_id.as_str())
    );
    assert!(!store.has(ref1.as_deref().unwrap())?);
    assert!(store.has(ref2.as_deref().unwrap())?);

    // Delete last key (k2): profile becomes keyless, base_url can now change.
    let after_del_last = delete_api_key(&tx, &store, "p1", &k2_id)?;
    assert!(!after_del_last.has_secret);
    assert!(after_del_last.api_keys.is_empty());
    assert!(after_del_last.active_key_id.is_none());
    assert!(!store.has(ref2.as_deref().unwrap())?);
    assert!(profile_metadata(&tx, "p1")?.1.is_none());

    upsert_profile(
        &tx,
        &store,
        UpsertProviderProfileInput {
            id: Some("p1".into()),
            name: "OpenRouter".into(),
            provider_kind: "openai".into(),
            base_url: Some("https://openrouter.ai/api/v1".into()),
            default_model: "gpt-4.1".into(),
            max_context_tokens: 128000,
            max_output_tokens: 4096,
            enabled: true,
        },
    )?;

    // Legacy set_secret(Some) inserts active key when pool is empty, then rotates active key in place.
    assert!(set_secret(&tx, &store, "p1", Some("sk-legacy-1"))?);
    let (p_leg1, r_leg1) = profile_metadata(&tx, "p1")?;
    assert_eq!(p_leg1.api_keys.len(), 1);
    let leg_key_id = p_leg1.api_keys[0].id.clone();
    add_api_key(&tx, &store, "p1", "Extra", "sk-extra", false)?;
    let extra_refs = profile_secret_refs(&tx, "p1")?;
    assert_eq!(extra_refs.len(), 2);

    assert!(set_secret(&tx, &store, "p1", Some("sk-legacy-2"))?);
    let (p_leg2, r_leg2) = profile_metadata(&tx, "p1")?;
    assert_eq!(p_leg2.api_keys.len(), 2);
    assert_eq!(p_leg2.active_key_id.as_deref(), Some(leg_key_id.as_str()));
    assert!(!store.has(r_leg1.as_deref().unwrap())?);
    assert_eq!(
        p_leg2.credential(&store, r_leg2.as_deref())?.expose(),
        "sk-legacy-2"
    );

    // Legacy set_secret(None) clears all pool keys and erases every secret_ref.
    let all_before_clear = profile_secret_refs(&tx, "p1")?;
    assert_eq!(all_before_clear.len(), 2);
    assert!(!set_secret(&tx, &store, "p1", None)?);
    let (p_cleared, r_cleared) = profile_metadata(&tx, "p1")?;
    assert!(!p_cleared.has_secret && p_cleared.api_keys.is_empty() && r_cleared.is_none());
    for r in &all_before_clear {
        assert!(!store.has(r)?);
    }

    // Soft-disabled delete_profile (referenced by budget_ledger) still wipes provider_api_keys and all secrets.
    add_api_key(&tx, &store, "p1", "A", "sk-a", true)?;
    add_api_key(&tx, &store, "p1", "B", "sk-b", false)?;
    let refs_before_soft = profile_secret_refs(&tx, "p1")?;
    assert_eq!(refs_before_soft.len(), 2);
    BudgetLedger::reserve(&tx, "p1", "req-hist", "main_generate", 0, Utc::now())?;
    let del_res = delete_profile(&tx, &store, "p1")?;
    assert_eq!(
        del_res,
        DeleteProfileResult {
            deleted: false,
            disabled_due_to_history: true,
        }
    );
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM provider_api_keys WHERE profile_id = 'p1'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    for r in &refs_before_soft {
        assert!(!store.has(r)?);
    }

    // Hard delete_profile (unreferenced) also erases all pool secrets and rows.
    upsert_profile(
        &tx,
        &store,
        UpsertProviderProfileInput {
            id: Some("p2".into()),
            name: "Claude".into(),
            provider_kind: "claude".into(),
            base_url: None,
            default_model: "claude-sonnet-4-5".into(),
            max_context_tokens: 200000,
            max_output_tokens: 4096,
            enabled: true,
        },
    )?;
    add_api_key(&tx, &store, "p2", "One", "sk-c1", true)?;
    add_api_key(&tx, &store, "p2", "Two", "sk-c2", false)?;
    let refs_p2 = profile_secret_refs(&tx, "p2")?;
    assert_eq!(
        delete_profile(&tx, &store, "p2")?,
        DeleteProfileResult {
            deleted: true,
            disabled_due_to_history: false,
        }
    );
    for r in &refs_p2 {
        assert!(!store.has(r)?);
    }
    Ok(())
}
