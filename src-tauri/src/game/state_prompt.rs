//! 게임 상태를 프롬프트 글로 (4-A-1).
//!
//! NPC 대화·씬 입력의 컨텍스트(`extra_data`)에는 장소·변수·관계·같은 장소의 인물·연출 목록·줄 수 있는 아이템이 담기지만,
//! 프롬프트 빌더는 `extra_data`를 `{{getvar::}}` 매크로에만 써서 AI는 이 목록을 보지 못했다.
//! 게임 규칙(app_prompts::DEFAULT_GAME_RULES·SCENE_RULES)이 가리키는 이름('변수 목록', '관계 목록', '같은 장소에 있는 인물',
//! '표정 목록', '현재 씬', '줄 수 있는 아이템')으로 절을 나눠 캐릭터 설정 뒤에 붙인다. 빈 절은 쓰지 않는다.
use serde_json::Value;

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn join_names(v: &Value) -> String {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

/// 게임 상태 절. 쓸 것이 없으면 None
pub fn state_block(extra: &Value) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();

    if let Some(scene) = extra.get("scene") {
        let name = text(scene, "name");
        let desc = text(scene, "description");
        if name.is_some() || desc.is_some() {
            parts.push(format!("[현재 씬]\n{}", [name, desc].into_iter().flatten().collect::<Vec<_>>().join(" — ")));
        }
    }

    let place: Vec<String> = [
        ("장소", text(extra, "location")),
        ("지역", text(extra, "zone")),
        ("시간대", text(extra, "time_period").or_else(|| text(extra, "timePeriod"))),
        ("날씨", text(extra, "weather")),
    ]
    .into_iter()
    .filter_map(|(label, v)| v.map(|v| format!("{label}: {v}")))
    .collect();
    if !place.is_empty() {
        parts.push(format!("[지금]\n{}", place.join(" · ")));
    }

    let vars: Vec<String> = list(extra, "variables")
        .iter()
        .filter_map(|v| {
            let key = text(v, "key")?;
            let mut line = format!("- {key}");
            if let Some(d) = text(v, "description") {
                line.push_str(&format!(" ({d})"));
            }
            line.push_str(&format!(": {}", v.get("value").cloned().unwrap_or(Value::Null)));
            if v.get("writable").and_then(Value::as_bool) == Some(true) {
                let mut rule = vec!["writable".to_string()];
                if let (Some(min), Some(max)) = (v.get("min").filter(|x| !x.is_null()), v.get("max").filter(|x| !x.is_null())) {
                    rule.push(format!("{min}~{max}"));
                }
                if let Some(step) = v.get("maxStep").filter(|x| !x.is_null()) {
                    rule.push(format!("±{step} at a time"));
                }
                line.push_str(&format!(" [{}]", rule.join(", ")));
            } else {
                line.push_str(" [read only]");
            }
            Some(line)
        })
        .collect();
    if !vars.is_empty() {
        parts.push(format!("[변수 목록]\n{}", vars.join("\n")));
    }

    let rels: Vec<String> = list(extra, "relationships")
        .iter()
        .filter_map(|r| {
            let from = text(r, "from")?;
            let to = text(r, "to")?;
            let values = r
                .get("values")
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            Some(format!("- {from} → {to}: {values}"))
        })
        .collect();
    if !rels.is_empty() {
        parts.push(format!("[관계 목록]\n{}", rels.join("\n")));
    }

    let present: Vec<String> = list(extra, "presentCharacters")
        .iter()
        .filter_map(|c| {
            let name = text(c, "name")?;
            Some(match text(c, "description") {
                Some(d) => format!("- {name}: {d}"),
                None => format!("- {name}"),
            })
        })
        .collect();
    if !present.is_empty() {
        parts.push(format!("[같은 장소에 있는 인물]\n{}", present.join("\n")));
    }

    if let Some(stage) = extra.get("stage") {
        let emotions: Vec<String> = stage
            .get("emotions")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(name, list)| format!("- {name}: {}", join_names(list))).collect())
            .unwrap_or_default();
        if !emotions.is_empty() {
            parts.push(format!("[표정 목록]\n{}", emotions.join("\n")));
        }
        let mut staging: Vec<String> = Vec::new();
        for (label, key) in [("sfx", "sfx"), ("bgm", "bgmMoods"), ("effects", "effects"), ("motion", "motions")] {
            let names = stage.get(key).map(join_names).unwrap_or_default();
            if !names.is_empty() {
                staging.push(format!("- {label}: {names}"));
            }
        }
        let cgs: Vec<String> = list(stage, "cgs")
            .iter()
            .filter_map(|c| {
                let key = text(c, "key")?;
                Some(match text(c, "description") {
                    Some(d) => format!("{key} ({d})"),
                    None => key,
                })
            })
            .collect();
        if !cgs.is_empty() {
            staging.push(format!("- cg: {}", cgs.join(", ")));
        }
        if !staging.is_empty() {
            parts.push(format!("[연출 목록]\n{}", staging.join("\n")));
        }
    }

    let items: Vec<String> = list(extra, "givableItems")
        .iter()
        .filter_map(|i| {
            let name = text(i, "name")?;
            Some(match text(i, "description") {
                Some(d) => format!("- {name}: {d}"),
                None => format!("- {name}"),
            })
        })
        .collect();
    if !items.is_empty() {
        parts.push(format!("[줄 수 있는 아이템]\n{}", items.join("\n")));
    }

    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// AI가 플레이어에게 줄 수 있는 아이템 (4-A-2): 소지품 기능이 켜져 있고, 제작자가 `settings_json.aiGivable`로 허용한 것만
pub fn givable_items(def: &crate::game::runtime::GameDefinition) -> Vec<Value> {
    if !def.capabilities().inventory {
        return vec![];
    }
    let mut items: Vec<&crate::models::game::GameItems> = def.items.values().filter(|i| ai_givable(i)).collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
        .into_iter()
        .take(20)
        .map(|i| serde_json::json!({ "name": i.name, "description": i.description.clone().unwrap_or_default().chars().take(120).collect::<String>() }))
        .collect()
}

pub fn ai_givable(item: &crate::models::game::GameItems) -> bool {
    item.settings_json.get("aiGivable").and_then(Value::as_bool).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_sections_named_like_the_rules() {
        let extra = json!({
            "scene": { "name": "숲 입구", "description": "길을 잃음" },
            "location": "숲 입구", "time_period": "아침", "weather": null,
            "variables": [
                { "key": "affection", "description": "호감", "value": 3, "writable": true, "min": 0, "max": 10, "maxStep": 2 },
                { "key": "day", "value": 1, "writable": false }
            ],
            "relationships": [{ "from": "엘리안", "to": "플레이어", "values": { "affection": 2, "trust": 0 } }],
            "presentCharacters": [{ "name": "미라", "description": "약초꾼" }],
            "stage": { "emotions": { "엘리안": ["normal", "smile"] }, "sfx": [], "bgmMoods": ["calm"], "cgs": [], "effects": [], "motions": [] },
            "givableItems": [{ "name": "약초", "description": "상처에 바름" }],
        });
        let b = state_block(&extra).expect("절이 있음");
        for label in [
            "[현재 씬]",
            "[지금]",
            "[변수 목록]",
            "[관계 목록]",
            "[같은 장소에 있는 인물]",
            "[표정 목록]",
            "[연출 목록]",
            "[줄 수 있는 아이템]",
        ] {
            assert!(b.contains(label), "{label} 없음:\n{b}");
        }
        assert!(b.contains("- affection (호감): 3 [writable, 0~10, ±2 at a time]"));
        assert!(b.contains("- day: 1 [read only]"));
        assert!(b.contains("엘리안 → 플레이어"));
        assert!(b.contains("- 엘리안: normal, smile"));
        assert!(b.contains("- bgm: calm"));
        assert!(!b.contains("날씨"), "빈 값은 쓰지 않음");
        assert!(!b.contains("sfx:"), "빈 목록은 쓰지 않음");
    }

    #[test]
    fn nothing_to_say_is_none() {
        assert_eq!(state_block(&json!({ "variables": [], "relationships": [] })), None);
        assert_eq!(state_block(&Value::Null), None);
    }
}
