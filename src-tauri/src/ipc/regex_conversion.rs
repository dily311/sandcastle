//! A conversion always inherits the live source's scope. The client selects captures,
//! never the executable pattern or the identity of the created library item.
use super::*;
use serde_json::{json, Value};
use story_core::{LibraryItem, StoryTransaction as Tx};
use tavern as t;

const CONFLICT: s::StoryCoreError = s::StoryCoreError::Domain("CONFLICT");
const CONTEXT: t::RegexContext<'static> = t::RegexContext {
    character: "char",
    user: "user",
    depth: 0,
};

struct Source {
    id: String,
    name: String,
    scope: String,
    scope_id: Option<String>,
    enabled: bool,
    sort_order: i32,
    data: String,
}

impl Source {
    fn load(tx: &Tx<'_>, id: &str) -> s::Result<Option<Self>> {
        let mut stmt = tx.prepare_cached(
            "SELECT name,scope,scope_id,enabled,sort_order,data_json FROM library_items
            WHERE id=? AND kind='regex' AND deleted_at IS NULL AND purged=0",
        )?;
        let mut rows = stmt.query([id])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        Ok(Some(Self {
            id: id.into(),
            name: row.get(0)?,
            scope: row.get(1)?,
            scope_id: row.get(2)?,
            enabled: row.get(3)?,
            sort_order: row.get(4)?,
            data: row.get(5)?,
        }))
    }

    fn script(&self, index: u32) -> s::Result<t::RegexScript> {
        t::parse_regex_scripts(self.data.as_bytes())
            .map_err(|_| s::INVALID)?
            .into_iter()
            .nth(index as usize)
            .ok_or(CONFLICT)
    }

    fn name(&self, script: &t::RegexScript) -> String {
        if script.script_name.trim().is_empty() {
            self.name.clone()
        } else {
            script.script_name.clone()
        }
    }

    fn same_scope(&self, item: &LibraryItem) -> bool {
        self.scope == item.scope && self.scope_id == item.scope_id
    }

    fn overlaps(&self, tx: &Tx<'_>, item: &LibraryItem) -> s::Result<bool> {
        let (story, person) = match (self.scope.as_str(), item.scope.as_str()) {
            ("story", "story") => return Ok(self.same_scope(item)),
            ("story", "character") => (&self.scope_id, &item.scope_id),
            ("character", "story") => (&item.scope_id, &self.scope_id),
            // Global panels and different members of a cast can take effect together.
            _ => return Ok(true),
        };
        Ok(s::library_owners(tx, story.as_deref().ok_or(s::INVALID)?)?.contains(person.as_ref().ok_or(s::INVALID)?))
    }

    fn disable(self, tx: &Tx<'_>, index: u32) -> s::Result<()> {
        // Preserve unknown extension fields and siblings, even on non-normalized imports.
        let mut data: Value = serde_json::from_str(&self.data).map_err(|_| s::INVALID)?;
        let scripts = if data.get("regex_scripts").is_some_and(|v| !v.is_null()) {
            &mut data["regex_scripts"]
        } else if data.get("regexScripts").is_some_and(|v| !v.is_null()) {
            &mut data["regexScripts"]
        } else {
            &mut data
        };
        let script = match scripts {
            Value::Array(a) => a.get_mut(index as usize).ok_or(s::INVALID)?,
            value if index == 0 => value,
            _ => return Err(s::INVALID),
        };
        script.as_object_mut().ok_or(s::INVALID)?.insert("disabled".into(), true.into());
        s::library_upsert(
            tx,
            s::LibraryInput {
                id: Some(self.id),
                name: self.name,
                kind: "regex".into(),
                scope: self.scope,
                scope_id: self.scope_id,
                enabled: self.enabled,
                sort_order: self.sort_order,
                data_json: data.to_string(),
                raw_json: None,
            },
        )?;
        Ok(())
    }
}

fn source_hash(script: &t::RegexScript) -> String {
    s::payload_hash(&json!(script))
}

fn eligibility(value: t::RegexBridgeEligibility) -> RegexBridgeEligibilityV1 {
    use t::RegexBridgeEligibility::*;
    match value {
        Automatic => RegexBridgeEligibilityV1::Automatic,
        ReviewRequired => RegexBridgeEligibilityV1::ReviewRequired,
        TemplateOnly => RegexBridgeEligibilityV1::TemplateOnly,
        Unsupported => RegexBridgeEligibilityV1::Unsupported,
    }
}

fn warning(value: t::RegexBridgeWarning) -> RegexBridgeWarningV1 {
    use t::RegexBridgeWarning::*;
    match value {
        StrippedScript => RegexBridgeWarningV1::StrippedScript,
        InlineEventHandler => RegexBridgeWarningV1::InlineEventHandler,
        UnsupportedCbs => RegexBridgeWarningV1::UnsupportedCbs,
        MacroModeRaw => RegexBridgeWarningV1::MacroModeRaw,
        WholeMatchRef => RegexBridgeWarningV1::WholeMatchRef,
        OutOfRangeCapture => RegexBridgeWarningV1::OutOfRangeCapture,
        NoCapturesFound => RegexBridgeWarningV1::NoCapturesFound,
        PromptOverlapHint => RegexBridgeWarningV1::PromptOverlapHint,
        ExistingKeyCollision => RegexBridgeWarningV1::ExistingKeyCollision,
    }
}

pub(super) fn detect(tx: &Tx<'_>, ids: Vec<String>) -> s::Result<Vec<DetectedRegexStatusPanelV1>> {
    let mut found = vec![];
    let mut seen = std::collections::HashSet::new();
    let panels = s::library_list(tx, Some("status_panel"), false)?
        .into_iter()
        .filter_map(|item| {
            let panel = serde_json::from_str::<t::StatusPanel>(&item.data_json).ok()?;
            let provenance: Value = serde_json::from_str(&item.raw_json).unwrap_or_default();
            Some((item, panel, provenance))
        })
        .collect::<Vec<_>>();
    for id in ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(source) = Source::load(tx, &id)? else { continue };
        let Ok(scripts) = t::parse_regex_scripts(source.data.as_bytes()) else {
            continue;
        };
        for (index, script) in scripts.iter().enumerate() {
            let analysis = t::analyze_regex_script(script, &CONTEXT);
            if analysis.eligibility == t::RegexBridgeEligibility::Unsupported {
                continue;
            }
            let hash = source_hash(script);
            let already_converted = panels.iter().any(|(item, panel, raw)| {
                source.same_scope(item)
                    && (panel
                        .bridges
                        .iter()
                        .any(|r| r.source_item_id.as_ref() == Some(&id) && r.source_hash.as_ref() == Some(&hash))
                        || (raw["sourceItemId"] == id
                            && raw["scriptIndex"] == index
                            && raw["sourceHash"] == hash
                            && panel.conversion_fingerprint.as_deref().is_some_and(|f| raw["conversionFingerprint"] == f)))
            });
            found.push(DetectedRegexStatusPanelV1 {
                item_id: id.clone(),
                script_index: index as u32,
                source_hash: hash,
                name: source.name(script),
                eligibility: eligibility(analysis.eligibility),
                variable_count: analysis.panel.variables.len() as u32,
                already_converted,
            });
        }
    }
    Ok(found)
}

pub(super) fn analyze(tx: &Tx<'_>, id: &str, index: u32, sample: Option<&str>) -> s::Result<RegexBridgePlanV1> {
    if sample.is_some_and(|s| s.len() > t::MAX_INPUT_BYTES) {
        return Err(s::INVALID);
    }
    let source = Source::load(tx, id)?.ok_or(s::INVALID)?;
    let script = source.script(index)?;
    let mut defs = std::collections::BTreeMap::new();
    for item in s::library_list(tx, Some("status_panel"), false)? {
        if source.overlaps(tx, &item)? {
            if let Ok(panel) = t::parse_status_panel(item.data_json.as_bytes()) {
                defs.extend(panel.variables.into_iter().map(|v| (v.key.clone(), v)));
            }
        }
    }
    let analysis = t::analyze_regex_script_with_defs(&script, &CONTEXT, &defs);
    let panel = analysis.panel;
    let sample = sample.zip(panel.bridges.first()).map(|(text, rule)| {
        let state = t::VariableState::new([&panel]);
        let preview = t::preview_bridge_on_sample(text, rule, &state.defs, &CONTEXT);
        RegexBridgeSampleV1 {
            clean_body: preview.clean_body,
            effects: preview
                .effects
                .into_iter()
                .map(|e| VariableValueV1 {
                    key: e.key,
                    value_json: e.value.to_string(),
                })
                .collect(),
            removed_spans: preview
                .removed_spans
                .into_iter()
                .map(|r| RegexBridgeSpanV1 {
                    start_byte: r.start as u32,
                    end_byte: r.end as u32,
                })
                .collect(),
        }
    });
    Ok(RegexBridgePlanV1 {
        item_id: id.into(),
        script_index: index,
        source_hash: source_hash(&script),
        name: source.name(&script),
        markdown_only: script.markdown_only,
        prompt_only: script.prompt_only,
        eligibility: eligibility(analysis.eligibility),
        warnings: analysis.warnings.into_iter().map(warning).collect(),
        panel_json: serde_json::to_string(&panel).map_err(|_| s::INVALID)?,
        sample,
    })
}

pub(super) fn convert(tx: &Tx<'_>, input: RegexConvertInputV1) -> s::Result<RegexConvertResultV1> {
    let source = Source::load(tx, &input.source_item_id)?.ok_or(s::INVALID)?;
    if input.conversion_id.trim().is_empty() || input.panel_json.len() > t::MAX_IMPORT_BYTES {
        return Err(s::INVALID);
    }
    let request: Value = serde_json::from_str(&input.panel_json).map_err(|_| s::INVALID)?;
    let fingerprint = s::payload_hash(&json!([source.id, input.script_index, input.mode, request, input.disable_original]));
    let result = |panel_item_id| RegexConvertResultV1 {
        panel_item_id,
        source_item_id: input.source_item_id.clone(),
        script_index: input.script_index,
        conversion_id: input.conversion_id.clone(),
    };
    // A retry may arrive after the first attempt changed or disabled the source.
    {
        let mut stmt = tx.prepare_cached(
            "SELECT id, json_extract(data_json,'$.conversionFingerprint') FROM library_items
             WHERE kind='status_panel' AND deleted_at IS NULL AND purged=0 AND scope=? AND scope_id IS ?
             AND json_extract(data_json,'$.conversionId')=?",
        )?;
        let mut rows = stmt.query((&source.scope, &source.scope_id, &input.conversion_id))?;
        if let Some(row) = rows.next()? {
            return if row.get::<_, Option<String>>(1)?.as_ref() == Some(&fingerprint) {
                Ok(result(row.get(0)?))
            } else {
                Err(CONFLICT)
            };
        }
    }
    let mut script = source.script(input.script_index)?;
    let hash = source_hash(&script);
    if hash != input.expected_source_hash {
        return Err(CONFLICT);
    }
    let mut panel: t::StatusPanel = serde_json::from_value(request).map_err(|_| s::INVALID)?;
    panel.conversion_id = Some(input.conversion_id.clone());
    panel.conversion_fingerprint = Some(fingerprint.clone());
    match input.mode {
        RegexConvertModeV1::Pure => {
            panel.bridges.clear();
            for def in &mut panel.variables {
                def.update_mode = t::VariableUpdateMode::Native;
            }
        }
        RegexConvertModeV1::Bridge => {
            let [rule] = panel.bridges.as_mut_slice() else { return Err(s::INVALID) };
            if rule.captures.is_empty() || script.substitute_regex == t::MacroMode::Raw {
                return Err(s::INVALID);
            }
            *rule = t::RegexBridgeRule {
                id: script.id.clone(),
                source_item_id: Some(source.id.clone()),
                source_hash: Some(hash),
                find_regex: script.find_regex.clone(),
                trim_strings: script.trim_strings.clone(),
                substitute_regex: script.substitute_regex,
                min_depth: script.min_depth,
                max_depth: script.max_depth,
                captures: std::mem::take(&mut rule.captures),
                strip_match: rule.strip_match,
            };
        }
    }
    let data_json = serde_json::to_string(&panel).map_err(|_| s::INVALID)?;
    t::parse_status_panel(data_json.as_bytes()).map_err(|_| s::INVALID)?;
    // Pure panels have no rule. Keep their provenance and the post-disable hash
    // separately so detection can recognize both modes without executing a rule.
    script.disabled |= input.disable_original;
    let raw = json!({"sourceItemId":source.id, "scriptIndex":input.script_index, "sourceHash":source_hash(&script), "conversionFingerprint":fingerprint});
    let item = s::library_upsert(
        tx,
        s::LibraryInput {
            id: None,
            kind: "status_panel".into(),
            name: source.name(&script),
            scope: source.scope.clone(),
            scope_id: source.scope_id.clone(),
            enabled: true,
            sort_order: source.sort_order,
            data_json,
            raw_json: Some(raw.to_string()),
        },
    )?;
    if input.disable_original {
        source.disable(tx, input.script_index)?;
    }
    Ok(result(item.id))
}
