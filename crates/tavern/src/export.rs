//! SillyTavern character card (JSON & PNG tEXt), lorebook JSON, and bundle exporters.

use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Minimal valid 1x1 transparent RGBA PNG (67 bytes) used when exporting a character
/// card as PNG without a custom avatar image.
const MINIMAL_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, // PNG signature
    0x00, 0x00, 0x00, 0x0d, b'I', b'H', b'D', b'R', // IHDR
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, // IHDR CRC
    0x00, 0x00, 0x00, 0x0a, b'I', b'D', b'A', b'T', // IDAT
    0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d,
    0xb4, // IDAT CRC
    0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', // IEND
    0xae, 0x42, 0x60, 0x82, // IEND CRC
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedLorebookEntry {
    pub id: String,
    pub name: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedRegexBundleItem {
    pub id: String,
    pub name: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TavernBundle {
    pub format: String,
    pub format_version: u32,
    pub exported_at_ms: i64,
    pub character_card: Value,
    pub character_png_b64: Option<String>,
    pub lorebooks: Vec<ExportedLorebookEntry>,
    pub regex_scripts: Vec<ExportedRegexBundleItem>,
}

fn canonical_lorebook_value(book: &Lorebook) -> Value {
    let mut entries: Vec<&LoreEntry> = book.entries.iter().collect();
    entries.sort_by(|a, b| {
        b.order
            .cmp(&a.order)
            .then_with(|| match (a.uid.parse::<i64>(), b.uid.parse::<i64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                (Err(_), Err(_)) => a.uid.cmp(&b.uid),
            })
            .then_with(|| a.uid.cmp(&b.uid))
            .then_with(|| a.content.cmp(&b.content))
    });
    let mut map = Map::new();
    for (idx, e) in entries.into_iter().enumerate() {
        let uid_key = if e.uid.trim().is_empty() {
            idx.to_string()
        } else {
            e.uid.clone()
        };
        let mut obj = Map::new();
        obj.insert("uid".into(), json!(uid_key));
        obj.insert("key".into(), json!(e.keys));
        obj.insert("keysecondary".into(), json!(e.secondary_keys));
        obj.insert("comment".into(), json!(e.comment));
        obj.insert("content".into(), json!(e.content));
        obj.insert("constant".into(), json!(e.constant));
        obj.insert("selective".into(), json!(e.selective));
        obj.insert("selectiveLogic".into(), json!(e.selective_logic));
        obj.insert("order".into(), json!(e.order));
        obj.insert("disable".into(), json!(!e.enabled));
        if !e.position.is_null() {
            obj.insert("position".into(), e.position.clone());
        }
        if let Some(d) = e.depth {
            obj.insert("depth".into(), json!(d));
        }
        map.insert(idx.to_string(), Value::Object(obj));
    }
    json!({ "entries": Value::Object(map) })
}

pub fn export_lorebook_json(book: &Lorebook) -> Result<String> {
    Ok(serde_json::to_string_pretty(&canonical_lorebook_value(
        book,
    ))?)
}

/// SillyTavern stores these two enums as numbers.
pub fn export_regex_value(scripts: &[RegexScript]) -> Value {
    let placement = |p: &RegexPlacement| match p {
        RegexPlacement::UserInput => Some(1),
        RegexPlacement::AiOutput => Some(2),
        RegexPlacement::WorldInfo => Some(5),
        RegexPlacement::Prompt => Some(6),
        RegexPlacement::Other => None,
    };
    scripts
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "scriptName": r.script_name,
                "findRegex": r.find_regex,
                "replaceString": r.replace_string,
                "trimStrings": r.trim_strings,
                "placement": r.placement.iter().filter_map(placement).collect::<Vec<u8>>(),
                "disabled": r.disabled,
                "markdownOnly": r.markdown_only,
                "promptOnly": r.prompt_only,
                "runOnEdit": r.run_on_edit,
                "substituteRegex": match r.substitute_regex {
                    MacroMode::None => 0,
                    MacroMode::Raw => 1,
                    MacroMode::Escaped => 2,
                },
                "minDepth": r.min_depth,
                "maxDepth": r.max_depth,
            })
        })
        .collect()
}

/// Writes the edited values over `raw`, which keeps the settings this app does not use.
pub fn export_preset_value(preset: &Preset, raw: &str) -> Value {
    let mut out = serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    out["prompts"] = preset
        .prompts
        .iter()
        .map(|p| {
            json!({
                "identifier": p.identifier,
                "name": p.name,
                "role": p.role,
                "content": p.content,
                "enabled": p.enabled,
                "marker": p.marker,
                "injection_position": p.injection_position,
                "injection_depth": p.injection_depth,
                "injection_trigger": p.injection_trigger,
            })
        })
        .collect();
    let enabled = |id: &String| {
        preset
            .prompts
            .iter()
            .find(|p| p.identifier == *id)
            .is_none_or(|p| p.enabled)
    };
    let mut order = preset.prompt_order.clone();
    if order.is_empty() {
        order = preset
            .prompts
            .iter()
            .map(|p| p.identifier.clone())
            .collect();
    }
    let order: Vec<_> = order
        .iter()
        .map(|id| json!({"identifier": id, "enabled": enabled(id)}))
        .collect();
    // The id SillyTavern uses for the order shared by all characters.
    out["prompt_order"] = json!([{"character_id": 100001, "order": order}]);
    for (key, value) in [
        ("temperature", json!(preset.temperature)),
        ("openai_max_tokens", json!(preset.max_tokens)),
        ("top_p", json!(preset.top_p)),
        ("top_k", json!(preset.top_k)),
    ] {
        if !value.is_null() {
            out[key] = value;
        }
    }
    // Replace every spelling the importer recognizes, including rules deleted in the editor.
    if let Some(Value::Object(ext)) = out.get_mut("extensions") {
        ext.remove("regex_scripts");
        ext.remove("regexScripts");
    }
    let said = &preset.utility_prompts;
    if !said.is_empty() || !preset.regex_scripts.is_empty() {
        for path in ["/extensions", "/extensions/sandcastle"] {
            if !out.pointer(path).is_some_and(Value::is_object) {
                match path {
                    "/extensions" => out["extensions"] = json!({}),
                    _ => out["extensions"]["sandcastle"] = json!({}),
                }
            }
        }
    }
    if let Some(Value::Object(ours)) = out.pointer_mut("/extensions/sandcastle") {
        ours.remove("utilityPrompts");
        ours.remove("regexEnabled");
        if !said.is_empty() {
            ours.insert("utilityPrompts".into(), json!(said));
        }
        if !preset.regex_scripts.is_empty() {
            ours.insert(
                "regexEnabled".into(),
                json!(preset.regex_enabled.unwrap_or(false)),
            );
        }
    }
    if let Some(extensions) = out.get_mut("extensions").and_then(Value::as_object_mut) {
        extensions.remove("regex_scripts");
        extensions.remove("regexScripts");
    }
    if !preset.regex_scripts.is_empty() {
        out["extensions"]["regex_scripts"] = export_regex_value(&preset.regex_scripts);
    }
    for own_spelling in [
        "promptOrder",
        "maxTokens",
        "topP",
        "topK",
        "regexScripts",
        "regex_scripts",
        "regexEnabled",
        "utilityPrompts",
    ] {
        if let Some(map) = out.as_object_mut() {
            map.remove(own_spelling);
        }
    }
    out
}

pub fn export_quick_replies_value(set: &QuickReplySet) -> Value {
    let list: Vec<_> = set
        .entries
        .iter()
        .enumerate()
        .map(
            |(i, q)| json!({"id": i + 1, "label": q.label, "message": q.message, "title": q.title}),
        )
        .collect();
    json!({"version": 2, "name": set.name, "qrList": list})
}

pub fn export_card_value(card: &Card, v3: bool) -> Result<Value> {
    if card.name.trim().is_empty() {
        return Err(TavernError::Invalid);
    }
    let mut data = json!({
        "name": card.name,
        "description": card.description,
        "personality": card.personality,
        "scenario": card.scenario,
        "first_mes": card.first_mes,
        "alternate_greetings": card.alternate_greetings,
        "mes_example": card.mes_example,
        "system_prompt": card.system_prompt,
        "post_history_instructions": card.post_history_instructions,
        "creator_notes": card.creator_notes,
        "tags": card.tags,
        "extensions": {}
    });
    if let Some(book) = &card.character_book {
        data["character_book"] = canonical_lorebook_value(book);
    }
    if !card.regex_scripts.is_empty() {
        data["extensions"]["regex_scripts"] = export_regex_value(&card.regex_scripts);
    }
    Ok(json!({
        "spec": if v3 { "chara_card_v3" } else { "chara_card_v2" },
        "spec_version": if v3 { "3.0" } else { "2.0" },
        "data": data
    }))
}

pub fn export_card_json(card: &Card, v3: bool) -> Result<String> {
    let v = export_card_value(card, v3)?;
    let out = serde_json::to_string_pretty(&v)?;
    if out.len() > MAX_CARD_JSON_BYTES {
        return Err(TavernError::Limit);
    }
    Ok(out)
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    let len = u32::try_from(data.len()).map_err(|_| TavernError::Limit)?;
    out.extend_from_slice(&len.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32fast::hash(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
    Ok(())
}

fn text_chunk_data(keyword: &str, value: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(keyword.len() + 1 + value.len());
    data.extend_from_slice(keyword.as_bytes());
    data.push(0);
    data.extend_from_slice(value.as_bytes());
    data
}

/// Embeds a SillyTavern character card JSON as base64 `tEXt` chunks (`chara` / `ccv3`)
/// inside a valid PNG image. Uses a minimal 1x1 PNG if `base_png` is `None`.
pub fn export_card_png(card: &Card, base_png: Option<&[u8]>, v3: bool) -> Result<Vec<u8>> {
    let source = base_png.unwrap_or(MINIMAL_1X1_PNG);
    if source.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    let Some(mut rest) = source.strip_prefix(png::PNG) else {
        return Err(TavernError::InvalidChunk);
    };

    let v2_b64 = STANDARD.encode(export_card_json(card, false)?.as_bytes());
    let v3_b64 = if v3 {
        Some(STANDARD.encode(export_card_json(card, true)?.as_bytes()))
    } else {
        None
    };

    let mut out = Vec::with_capacity(source.len() + v2_b64.len() + 128);
    out.extend_from_slice(png::PNG);

    let mut saw_iend = false;
    for idx in 0..MAX_PNG_CHUNKS {
        let Some((len_bytes, after_len)) = rest.split_at_checked(4) else {
            return Err(TavernError::InvalidChunk);
        };
        let len = u32::from_be_bytes(
            len_bytes
                .try_into()
                .map_err(|_| TavernError::InvalidChunk)?,
        );
        if len > 0x7fff_ffff {
            return Err(TavernError::InvalidChunk);
        }
        let body_len = (len as usize)
            .checked_add(4)
            .ok_or(TavernError::InvalidChunk)?;
        let Some((frame, after_frame)) = after_len.split_at_checked(body_len) else {
            return Err(TavernError::InvalidChunk);
        };
        let Some((crc_bytes, next_rest)) = after_frame.split_at_checked(4) else {
            return Err(TavernError::InvalidChunk);
        };
        let expected_crc = u32::from_be_bytes(
            crc_bytes
                .try_into()
                .map_err(|_| TavernError::InvalidChunk)?,
        );
        if crc32fast::hash(frame) != expected_crc {
            return Err(TavernError::InvalidChunk);
        }
        let (kind, data) = frame.split_at(4);
        if (idx == 0) != (kind == b"IHDR") {
            return Err(TavernError::InvalidChunk);
        }
        rest = next_rest;

        // Strip any pre-existing chara/ccv3 chunks before inserting fresh metadata.
        if matches!(kind, b"tEXt" | b"iTXt") {
            if let Some(nul) = data.iter().position(|&b| b == 0) {
                let key = &data[..nul];
                if matches!(key, b"chara" | b"ccv3") {
                    continue;
                }
            }
        }

        if kind == b"IEND" {
            if !rest.is_empty() || len != 0 {
                return Err(TavernError::InvalidChunk);
            }
            push_chunk(&mut out, b"tEXt", &text_chunk_data("chara", &v2_b64))?;
            if let Some(ref b64) = v3_b64 {
                push_chunk(&mut out, b"tEXt", &text_chunk_data("ccv3", b64))?;
            }
            push_chunk(&mut out, b"IEND", &[])?;
            saw_iend = true;
            break;
        }

        let kind_arr: [u8; 4] = kind.try_into().map_err(|_| TavernError::InvalidChunk)?;
        push_chunk(&mut out, &kind_arr, data)?;
    }

    if !saw_iend || out.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::InvalidChunk);
    }
    Ok(out)
}

pub fn encode_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn export_bundle_json(bundle: &TavernBundle) -> Result<String> {
    let out = serde_json::to_string_pretty(bundle)?;
    if out.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_card() -> Card {
        Card {
            name: "Yuna".into(),
            description: "Harbor archivist of Port Aurelia".into(),
            personality: "Calm and observant".into(),
            scenario: "Lantern pier at dusk".into(),
            first_mes: "The tide bell just rang.".into(),
            alternate_greetings: vec!["Good evening, traveler.".into()],
            mes_example: "<START>\n{{user}}: Hi\n{{char}}: Welcome.".into(),
            system_prompt: "Stay in character.".into(),
            post_history_instructions: "End with sensory detail.".into(),
            creator_notes: "Export test".into(),
            tags: vec!["harbor".into(), "fantasy".into()],
            character_book: Some(Lorebook {
                entries: vec![
                    LoreEntry {
                        uid: "10".into(),
                        keys: vec!["pier".into()],
                        content: "Pier 7 holds the lantern archive.".into(),
                        constant: true,
                        enabled: true,
                        order: 100,
                        ..Default::default()
                    },
                    LoreEntry {
                        uid: "2".into(),
                        keys: vec!["bell".into()],
                        content: "The tidal bell rings at dusk.".into(),
                        constant: false,
                        enabled: true,
                        order: 100,
                        ..Default::default()
                    },
                ],
            }),
            regex_scripts: vec![RegexScript {
                script_name: "strip-note".into(),
                find_regex: "/\\[ooc:.*?\\]/gi".into(),
                replace_string: String::new(),
                placement: vec![RegexPlacement::AiOutput],
                prompt_only: true,
                ..Default::default()
            }],
        }
    }

    #[test]
    fn card_json_and_png_export_round_trip_v2_and_v3() {
        let card = sample_card();
        for v3 in [false, true] {
            let json_str = export_card_json(&card, v3).unwrap();
            let parsed_json = parse_card(json_str.as_bytes()).unwrap();
            assert_eq!(parsed_json.name, "Yuna");
            assert_eq!(parsed_json.description, card.description);
            assert_eq!(
                parsed_json.character_book.as_ref().unwrap().entries.len(),
                2
            );
            assert_eq!(parsed_json.regex_scripts.len(), 1);

            let png_bytes = export_card_png(&card, None, v3).unwrap();
            assert_eq!(detect(&png_bytes).unwrap(), Kind::Character);
            let parsed_png = parse_card(&png_bytes).unwrap();
            assert_eq!(parsed_png.name, "Yuna");
            assert_eq!(parsed_png.first_mes, card.first_mes);
            assert_eq!(parsed_png.character_book.as_ref().unwrap().entries.len(), 2);
            assert_eq!(parsed_png.regex_scripts.len(), 1);

            // Re-exporting from an already-tagged PNG strips old chunks cleanly
            let png_bytes2 = export_card_png(&card, Some(&png_bytes), v3).unwrap();
            let parsed_png2 = parse_card(&png_bytes2).unwrap();
            assert_eq!(parsed_png2.name, "Yuna");
        }
    }

    #[test]
    fn presets_scripts_and_replies_use_sillytavern_spelling() {
        let raw = r#"{"temperature":1,"openai_max_tokens":300,"wi_format":"{0}","prompts":[
            {"identifier":"main","role":"system","content":"old","enabled":true},
            {"identifier":"nsfw","role":"system","content":"x"}],
            "prompt_order":[{"character_id":100001,"order":[{"identifier":"nsfw","enabled":false},{"identifier":"main","enabled":true}]}]}"#;
        let mut preset = parse_preset(raw.as_bytes()).unwrap();
        preset.prompts[0].content = "edited".into();
        let out = export_preset_value(&preset, raw);
        assert_eq!(out["wi_format"], "{0}");
        let again = parse_preset(out.to_string().as_bytes()).unwrap();
        assert_eq!(again.prompts[0].content, "edited");
        assert!(!again.prompts[1].enabled);
        assert_eq!(again.prompt_order, ["nsfw", "main"]);
        assert_eq!(again.max_tokens, Some(300));

        let scripts = export_regex_value(&sample_card().regex_scripts);
        assert_eq!(scripts[0]["placement"], json!([2]));
        assert_eq!(scripts[0]["substituteRegex"], 0);
        assert_eq!(
            parse_regex_scripts(scripts.to_string().as_bytes()).unwrap()[0].placement,
            [RegexPlacement::AiOutput]
        );

        let set = QuickReplySet {
            name: "a".into(),
            entries: vec![QuickReply {
                label: "l".into(),
                message: "m".into(),
                title: String::new(),
            }],
        };
        let set =
            parse_quick_replies(export_quick_replies_value(&set).to_string().as_bytes()).unwrap();
        assert_eq!(set.entries[0].message, "m");
    }

    #[test]
    fn lorebook_and_bundle_export_round_trip_and_canonical_order() {
        let card = sample_card();
        let book = card.character_book.as_ref().unwrap();
        let lore_json = export_lorebook_json(book).unwrap();
        assert_eq!(detect(lore_json.as_bytes()).unwrap(), Kind::Lorebook);
        let parsed = parse_lorebook(lore_json.as_bytes()).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        // Canonical numeric UID tie-breaking puts uid 2 before uid 10
        assert_eq!(parsed.entries[0].uid, "2");
        assert_eq!(parsed.entries[1].uid, "10");

        let bundle = TavernBundle {
            format: "sandcastle_tavern_bundle".into(),
            format_version: 1,
            exported_at_ms: 1_766_210_400_000,
            character_card: export_card_value(&card, true).unwrap(),
            character_png_b64: Some(STANDARD.encode(export_card_png(&card, None, true).unwrap())),
            lorebooks: vec![ExportedLorebookEntry {
                id: "lb-1".into(),
                name: "Port Aurelia".into(),
                data: serde_json::from_str(&lore_json).unwrap(),
            }],
            regex_scripts: vec![],
        };
        let bundle_json = export_bundle_json(&bundle).unwrap();
        let decoded: TavernBundle = serde_json::from_str(&bundle_json).unwrap();
        assert_eq!(decoded.format, "sandcastle_tavern_bundle");
        assert_eq!(decoded.lorebooks.len(), 1);
    }
}
