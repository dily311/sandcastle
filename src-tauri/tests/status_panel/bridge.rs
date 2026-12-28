use super::*;

async fn item(d: &Device, kind: &str, data: Value) -> LibraryItemV1 {
    library_upsert_v1(
        d.state(),
        dto(json!({
            "kind":kind, "scope":"character","scopeId":"y","name":"Test","enabled":true,"sortOrder":2,
            "dataJson":data.to_string(), "rawJson":"{\"original\":true}"
        })),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn preview_analysis_conversion_and_retry_share_the_live_script() {
    let d = Device::new().await;
    let preview = status_panel_preview_v1(
        json!({
            "variables":[{"key":"hp","kind":"number","default":5,"max":10}],
            "template":"{{#if hp > 0}}{{char}} {{percent::hp}}%{{/if}}{{else}}"
        })
        .to_string(),
        "<A>".into(),
        "U".into(),
    )
    .unwrap();
    assert!(preview.html.contains("&lt;A&gt; 50%"));
    assert!(!preview.diagnostics.is_empty() && !preview.truncated);
    let first = json!({"findRegex":"first","replaceString":"x","extra":1});
    let script = json!({"id":"second","scriptName":"Meter","findRegex":r"HP:(\d+)", "replaceString":"HP: $1",
        "markdownOnly":true,"minDepth":0,"maxDepth":7,"trimStrings":["!"],"substituteRegex":"escaped","extra":2});
    let source = item(&d, "regex", json!([first, script])).await;
    let detect = || regex_detect_status_panels_v1(d.state(), vec!["missing".into(), source.id.clone()]);
    let candidates = detect().await.unwrap();
    let candidate = candidates.iter().find(|c| c.script_index == 1).unwrap();
    assert_eq!(candidate.variable_count, 1);
    assert!(!candidate.already_converted);
    let analyze = || regex_analyze_status_panel_v1(d.state(), source.id.clone(), 1, Some("hi HP:33".into()));
    let plan = analyze().await.unwrap();
    assert_eq!(plan.source_hash.len(), 64);
    assert_eq!(plan.source_hash, candidate.source_hash);
    let sample = plan.sample.unwrap();
    assert_eq!(sample.clean_body, "hi ");
    assert_eq!(sample.removed_spans[0].start_byte, 3);
    assert_eq!(sample.effects.len(), 1);
    let mut panel: Value = serde_json::from_str(&plan.panel_json).unwrap();
    panel["bridges"][0]["findRegex"] = json!("BAD");
    panel["bridges"][0]["trimStrings"] = json!([]);
    panel["bridges"][0]["minDepth"] = json!(4);
    panel["bridges"][0]["maxDepth"] = json!(9);
    panel["bridges"][0]["substituteRegex"] = json!("raw");
    let input = RegexConvertInputV1 {
        source_item_id: source.id.clone(),
        script_index: 1,
        conversion_id: "bridge".into(),
        expected_source_hash: plan.source_hash.clone(),
        mode: RegexConvertModeV1::Bridge,
        panel_json: panel.to_string(),
        disable_original: true,
    };
    let convert = |input| regex_convert_to_status_panel_v1(d.state(), input);
    let mut invalid = panel.clone();
    invalid["variables"][0]["aiWrite"] = json!(false);
    assert!(convert(RegexConvertInputV1 {
        panel_json: invalid.to_string(),
        ..input.clone()
    })
    .await
    .is_err());
    let result = convert(input.clone()).await.unwrap();
    assert_eq!(
        convert(RegexConvertInputV1 {
            panel_json: serde_json::to_string_pretty(&panel).unwrap(),
            ..input.clone()
        })
        .await
        .unwrap(),
        result
    );
    assert_eq!(
        convert(RegexConvertInputV1 {
            disable_original: false,
            ..input.clone()
        })
        .await
        .unwrap_err()
        .code,
        "CONFLICT"
    );
    assert_eq!(
        convert(RegexConvertInputV1 {
            conversion_id: "stale".into(),
            ..input.clone()
        })
        .await
        .unwrap_err()
        .code,
        "CONFLICT"
    );
    let panels = || library_list_v1(d.state(), Some(LibraryKindV1::StatusPanel), false);
    let saved = panels().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].scope_id, source.scope_id);
    let data: Value = serde_json::from_str(&saved[0].data_json).unwrap();
    let rule = &data["bridges"][0];
    assert_eq!(rule["sourceItemId"], source.id);
    assert_eq!(rule["sourceHash"], plan.source_hash);
    for field in ["findRegex", "minDepth", "maxDepth", "trimStrings", "substituteRegex"] {
        assert_eq!(rule[field], script[field]);
    }
    let updated = library_list_v1(d.state(), Some(LibraryKindV1::Regex), false).await.unwrap().remove(0);
    assert_eq!(updated.raw_json, source.raw_json);
    let data: Value = serde_json::from_str(&updated.data_json).unwrap();
    assert_eq!(data[0], first);
    assert_eq!(data[1]["disabled"], true);
    assert_eq!(data[1]["extra"], 2);
    assert!(detect().await.unwrap().iter().any(|c| c.script_index == 1 && c.already_converted));
    let again = analyze().await.unwrap();
    assert!(again.warnings.contains(&RegexBridgeWarningV1::ExistingKeyCollision));
    let pure = RegexConvertInputV1 {
        conversion_id: "pure".into(),
        mode: RegexConvertModeV1::Pure,
        expected_source_hash: again.source_hash,
        disable_original: false,
        ..input
    };
    let result = convert(pure.clone()).await.unwrap();
    assert_eq!(convert(pure).await.unwrap(), result);
    let saved = panels().await.unwrap().into_iter().find(|i| i.id == result.panel_item_id).unwrap();
    let data = tavern::parse_status_panel(saved.data_json.as_bytes()).unwrap();
    assert!(data.bridges.is_empty());
    assert_eq!(data.variables[0].update_mode, tavern::VariableUpdateMode::Native);
    d.close().await;
}

#[tokio::test]
async fn history_preserves_segment_order_and_room_visibility() {
    use VariableStepSourceV1::*;
    let d = Device::new().await;
    item(
        &d,
        "status_panel",
        json!({"variables":[
            {"key":"hp","kind":"number","default":10,"maxStep":5,"aiWrite":true,"updateMode":"regex_bridge"}
        ]}),
    )
    .await;
    let dm = pair("dm", "y");
    story_append_event_v1(d.state(), event(&dm, "Hello")).await.unwrap();
    d.set(&dm, "private", json!(1)).await;
    let prefix = "Hello {{setvar::a::1}}<think>secret</think>";
    let body = format!("{prefix} world {{{{setvar::a::2}}}}");
    let e = story_append_event_v1(d.state(), event(&dm, &body)).await.unwrap();
    let seq = e.seq.parse().unwrap();
    d.db.execute_write(move |tx| {
        let seg = |end, n| {
            json!({"bodyEndByte":end,"bridgeEffects":[{"key":"hp","value":n}],
            "scriptEffects":[{"logicalScriptId":"x","triggerKey":format!("t{n}"),"ops":[{"type":"add","key":"score","delta":1}]}]})
        };
        let meta = json!({"continuationJournal":[seg(prefix.len(),14),seg(body.len(),25)]});
        s::mutate_event(tx, &memory_core::MemoryMutationHook, "s", seq, s::EventMutation::EditMeta(meta.to_string()))?;
        Ok(())
    })
    .await
    .unwrap();
    let history = |channel| story_variable_history_v1(d.state(), "s".into(), Some(channel));
    for room in ["scene".into(), pair("dm", "m")] {
        assert!(history(room).await.unwrap().is_empty());
    }
    let steps = history(dm.clone()).await.unwrap();
    assert_eq!(steps[0].source, Manual);
    assert_eq!(steps[0].excerpt, None);
    assert_eq!(steps.len(), 7);
    for (i, (step, expected)) in steps[1..].iter().zip([Message, RegexBridge, Script, Message, RegexBridge, Script]).enumerate() {
        assert_eq!((step.ordinal, step.source), (i as u32, expected));
        assert_eq!(step.seq, e.seq);
        assert_eq!(step.actor_name.as_deref(), Some("Yuna"));
        assert_eq!(step.excerpt.as_deref(), Some("Hello world"));
    }
    assert_eq!(steps[5].to_json, "15");
    d.db.execute_write(move |tx| {
        s::mutate_event(
            tx,
            &memory_core::MemoryMutationHook,
            "s",
            seq,
            s::EventMutation::EditBody("Edited {{setvar::a::3}}".into()),
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let steps = history(dm).await.unwrap();
    assert_eq!(
        steps[1..].iter().map(|x| x.source).collect::<Vec<_>>(),
        [Message, RegexBridge, RegexBridge, Script, Script]
    );
    assert!(steps[1..].iter().all(|x| x.excerpt.as_deref() == Some("Edited")));
    d.close().await;
}
