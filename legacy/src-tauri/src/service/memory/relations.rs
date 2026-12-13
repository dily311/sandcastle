//! 관계도 스냅샷 (M60): 고급 기억의 조각 끝 시점의 인물 관계도를 받아 조각에 붙인다.
//!
//! - 켜기: 메모리 설정 `relation_snapshots` (기본 꺼짐).
//! - 두 단계 (M91): 조각 요약 호출에서는 관계가 바뀌었는지(`relationsChanged`)만 받고, true일 때만 관계도를 따로 부른다.
//!   관계가 그대로인 조각에는 관계도를 붙이지 않는다 (가장 가까운 앞 조각의 것이 지금 관계도).
//! - 이어 받기: 직전 조각의 관계도를 지시에 넣어, 모델이 바뀐 것만 고쳐 관계도 전체를 다시 돌려준다.
//! - 받기: 구조화 결과 `relations: [{from, to, label, tone}]` — `from`이 `to`를 어떻게 여기는지.
//! - 저장: `memory_summaries.relations` (JSON). 요약이 없으면 `memory_relations_without_summary`에 저장한다.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::service::app_prompts::{self, PresetPrompts};

/// 관계도 한 장의 최대 선 수 (그림이 읽히는 만큼)
pub const MAX_EDGES: usize = 16;
const MAX_NAME_CHARS: usize = 24;
const MAX_LABEL_CHARS: usize = 40;
/// 관계도를 받을 때 늘리는 출력 몫
pub const EXTRA_OUTPUT_TOKENS: u32 = 600;

const OUTPUT_JSON: &str = "Output: put `relations`: a list of {from, to, label, tone}. `from` and `to` are character names exactly as used in the story, `label` says how `from` sees or treats `to` in a few words (in the language of the conversation), and `tone` is one of positive, negative, neutral, mixed. Use an empty list when there are no relationships yet.";

/// 관계 선 하나 (`from` → `to`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    pub from: String,
    pub to: String,
    pub label: String,
    /// positive / negative / neutral / mixed
    pub tone: String,
}

pub fn enabled() -> bool {
    super::reference::options().relations
}

/// 조각 요약 결과에서 관계가 바뀌었는지 읽는 칸 (M91)
pub const CHANGED_FIELD: &str = "relationsChanged";

fn prev_text(prev: &[Relation]) -> String {
    if prev.is_empty() {
        "Previous relationship map: (none yet)".to_string()
    } else {
        let lines: Vec<String> = prev.iter().map(|r| format!("- {} -> {}: {} ({})", r.from, r.to, r.label, r.tone)).collect();
        format!("Previous relationship map:\n{}", lines.join("\n"))
    }
}

/// 켜졌으면 조각 요약 호출에 붙일 '관계가 바뀌었는지' 지시 (M91, 직전 관계도를 넣어 비교하게)
pub fn check_request(preset: &PresetPrompts, prev: &[Relation]) -> Option<String> {
    enabled().then(|| app_prompts::memory_relations_check(preset).replace("{{relations_prev}}", &prev_text(prev)))
}

/// 조각 요약 결과가 관계가 바뀌었다고 했는지
pub fn changed_in(value: &Value) -> bool {
    value.get(CHANGED_FIELD).and_then(Value::as_bool).unwrap_or(false)
}

/// 스키마에 '관계가 바뀌었는지' 칸을 더한다 (M91)
pub fn add_check_field(schema: &mut crate::adapter::ResponseSchema) {
    if let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(CHANGED_FIELD.into(), json!({ "type": "boolean" }));
    }
}

/// 관계도를 따로 받을 때의 시스템 지시 (직전 관계도를 넣어 이어 받는다)
pub fn instruction(preset: &PresetPrompts, prev: &[Relation]) -> String {
    app_prompts::memory_relations(preset)
        .replace("{{relations_prev}}", &prev_text(prev))
        .replace("{{relations_output}}", OUTPUT_JSON)
}

fn clean(s: &str, max: usize) -> Option<String> {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim();
    (!t.is_empty()).then(|| t.chars().take(max).collect())
}

fn tone_of(s: Option<&str>) -> String {
    match s.map(|t| t.trim().to_ascii_lowercase()) {
        Some(t) if ["positive", "negative", "neutral", "mixed"].contains(&t.as_str()) => t,
        _ => "neutral".into(),
    }
}

/// 구조화 결과의 `relations`. 칸이 없으면 None (받지 못함), 빈 목록이면 Some(빈 것)
pub fn from_json(value: &Value) -> Option<Vec<Relation>> {
    let list = value.get("relations")?.as_array()?;
    let mut out: Vec<Relation> = vec![];
    for e in list {
        let (Some(from), Some(to)) = (
            e.get("from").and_then(Value::as_str).and_then(|s| clean(s, MAX_NAME_CHARS)),
            e.get("to").and_then(Value::as_str).and_then(|s| clean(s, MAX_NAME_CHARS)),
        ) else {
            continue;
        };
        if from == to || out.iter().any(|r| r.from == from && r.to == to) {
            continue;
        }
        let label = e
            .get("label")
            .and_then(Value::as_str)
            .and_then(|s| clean(s, MAX_LABEL_CHARS))
            .unwrap_or_default();
        out.push(Relation {
            from,
            to,
            label,
            tone: tone_of(e.get("tone").and_then(Value::as_str)),
        });
        if out.len() >= MAX_EDGES {
            break;
        }
    }
    Some(out)
}

/// 저장된 JSON 글 → 관계도 (읽지 못하면 빈 것)
pub fn parse_stored(raw: Option<&str>) -> Vec<Relation> {
    raw.and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default()
}

/// 스키마에 `relations` 칸을 더한다 (선택)
pub fn add_schema_field(schema: &mut crate::adapter::ResponseSchema) {
    if let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "relations".into(),
            json!({
                "type": ["array", "null"],
                "items": {
                    "type": "object",
                    "properties": {
                        "from": { "type": "string" },
                        "to": { "type": "string" },
                        "label": { "type": "string" },
                        "tone": { "type": "string", "enum": ["positive", "negative", "neutral", "mixed"] }
                    },
                    "required": ["from", "to", "label", "tone"]
                }
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_asks_only_for_a_flag_and_shows_the_previous_map() {
        assert!(changed_in(&json!({ "relationsChanged": true })));
        assert!(!changed_in(&json!({ "relationsChanged": false })));
        assert!(!changed_in(&json!({})));
        let mut schema = crate::adapter::ResponseSchema {
            name: "x".into(),
            description: None,
            schema: json!({ "type": "object", "properties": {} }),
        };
        add_check_field(&mut schema);
        assert_eq!(schema.schema["properties"][CHANGED_FIELD]["type"], "boolean");
        assert!(schema.schema["properties"].get("relations").is_none());
        let prev = vec![Relation {
            from: "A".into(),
            to: "B".into(),
            label: "trusts".into(),
            tone: "positive".into(),
        }];
        let text = app_prompts::memory_relations_check(&app_prompts::NO_PRESET).replace("{{relations_prev}}", &prev_text(&prev));
        assert!(text.contains("- A -> B: trusts (positive)") && text.contains("relationsChanged"));
    }

    #[test]
    fn reads_relations_and_drops_bad_ones() {
        let v = json!({ "relations": [
            { "from": " 세라 ", "to": "민", "label": "믿지만  조심스러움", "tone": "Mixed" },
            { "from": "민", "to": "민", "label": "자기 자신", "tone": "neutral" },
            { "from": "세라", "to": "민", "label": "겹침", "tone": "positive" },
            { "from": "", "to": "아리아", "label": "빈 이름", "tone": "positive" },
            { "from": "아리아", "to": "세라", "label": "경쟁", "tone": "angry" }
        ]});
        let got = from_json(&v).unwrap();
        assert_eq!(
            got,
            vec![
                Relation {
                    from: "세라".into(),
                    to: "민".into(),
                    label: "믿지만 조심스러움".into(),
                    tone: "mixed".into()
                },
                Relation {
                    from: "아리아".into(),
                    to: "세라".into(),
                    label: "경쟁".into(),
                    tone: "neutral".into()
                },
            ]
        );
        assert_eq!(from_json(&json!({ "summary": "x" })), None);
        assert_eq!(from_json(&json!({ "relations": [] })), Some(vec![]));
    }

    #[test]
    fn instruction_carries_previous_map() {
        let preset = PresetPrompts::default();
        let prev = vec![Relation {
            from: "A".into(),
            to: "B".into(),
            label: "friends".into(),
            tone: "positive".into(),
        }];
        let t = instruction(&preset, &prev);
        assert!(t.contains("- A -> B: friends (positive)"), "{t}");
        assert!(t.contains("`relations`"));
        assert!(instruction(&preset, &[]).contains("(none yet)"));
        assert_eq!(
            parse_stored(Some("[{\"from\":\"A\",\"to\":\"B\",\"label\":\"x\",\"tone\":\"neutral\"}]")).len(),
            1
        );
        assert!(parse_stored(Some("oops")).is_empty() && parse_stored(None).is_empty());
    }
}
