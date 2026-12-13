//! 챕터 자동 나누기 (M53): 요약할 때 같은 호출에서 장면이 바뀐 메시지와 챕터 제목을 받아 메시지 meta `chapter`에 붙인다.
//!
//! - 켜기: 메모리 설정 `auto_chapters` (기본 꺼짐). 따로 부르지 않으므로 추가 요금은 그 호출의 출력 몇 토큰뿐.
//! - 가리키기: 간단 요약은 줄 앞 `[#N]`(이번에 보낸 묶음 안 번호), 고급 조각 요약은 줄의 `(seq:N)`.
//! - 받기: 간단 요약은 글 뒤 `<chapter at="N">제목</chapter>`, 고급은 구조화 결과 `chapters: [{at, title}]`.
//! - 붙이기: 이미 챕터가 있는 메시지는 건드리지 않는다 (사용자가 붙이거나 고친 것을 지킴).
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::service::app_prompts::{self, PresetPrompts};

/// 챕터를 붙였을 때 화면에 알리는 이벤트 (`{ conversationId }`)
pub const EVENT: &str = "chat:chapters";
/// 제목 최대 글자 수
const MAX_TITLE_CHARS: usize = 40;
/// 한 번에 붙일 최대 챕터 수 (모델이 줄마다 나누는 것을 막음)
const MAX_PER_RUN: usize = 4;

const TAG: &str = "chapter";
const OUTPUT_TAGS: &str = "Output: after the summary, put each new chapter as <chapter at=\"N\">Title</chapter>, where N is the number in [#N] at the start of the line where that chapter begins. Leave it out when no new chapter begins.";
const OUTPUT_JSON: &str = "Output: put `chapters`: a list of {at, title}, where `at` is the seq number of the message where that chapter begins. Use an empty list when no new chapter begins.";

#[derive(Debug, Clone, Copy)]
pub enum OutputFormat {
    /// 간단 요약 (글 뒤에 태그)
    Tags,
    /// 고급 조각 요약 (구조화 결과 칸)
    Json,
}

/// 받은 챕터 하나: 가리킨 번호와 제목
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub at: i64,
    pub title: String,
}

pub fn enabled() -> bool {
    super::reference::options().chapters
}

/// 켜졌으면 시스템 지시 끝에 붙일 글
pub fn request(preset: &PresetPrompts, format: OutputFormat) -> Option<String> {
    enabled().then(|| instruction(preset, format))
}

pub fn instruction(preset: &PresetPrompts, format: OutputFormat) -> String {
    let output = match format {
        OutputFormat::Tags => OUTPUT_TAGS,
        OutputFormat::Json => OUTPUT_JSON,
    };
    app_prompts::memory_chapters(preset).replace("{{chapter_output}}", output)
}

fn clean_title(s: &str) -> Option<String> {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c: char| c == '"' || c == '\'' || c == '「' || c == '」').trim();
    (!t.is_empty()).then(|| t.chars().take(MAX_TITLE_CHARS).collect())
}

/// 글에서 `<chapter at="N">제목</chapter>`를 모두 떼어 낸다
pub fn take_tags(text: &str) -> (String, Vec<Mark>) {
    let mut rest = text.to_string();
    let mut marks = vec![];
    let open = format!("<{TAG}");
    let close = format!("</{TAG}>");
    while let Some(open_at) = rest.find(&open) {
        let Some(head_end) = rest[open_at..].find('>').map(|i| open_at + i) else {
            break;
        };
        let Some(close_at) = rest[head_end..].find(&close).map(|i| head_end + i) else {
            break;
        };
        let head = &rest[open_at + open.len()..head_end];
        let at = head
            .split("at=")
            .nth(1)
            .map(|v| v.trim_start_matches(['"', '\'']).chars().take_while(char::is_ascii_digit).collect::<String>())
            .and_then(|n| n.parse::<i64>().ok());
        let title = clean_title(&rest[head_end + 1..close_at]);
        if let (Some(at), Some(title)) = (at, title) {
            marks.push(Mark { at, title });
        }
        rest.replace_range(open_at..close_at + close.len(), "");
    }
    (rest.trim().to_string(), marks)
}

pub fn from_json(value: &Value) -> Vec<Mark> {
    value
        .get("chapters")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    let at = e.get("at").and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))?;
                    Some(Mark {
                        at,
                        title: clean_title(e.get("title")?.as_str()?)?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 스키마에 `chapters` 칸을 더한다 (선택)
pub fn add_schema_field(schema: &mut crate::adapter::ResponseSchema) {
    if let Some(props) = schema.schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "chapters".into(),
            json!({ "type": ["array", "null"], "items": { "type": "object", "properties": { "at": { "type": "integer" }, "title": { "type": "string" } }, "required": ["at", "title"] } }),
        );
    }
}

/// 받은 표시를 메시지 id로 바꾼다. 같은 메시지는 처음 것만, 많으면 앞에서부터 `MAX_PER_RUN`개
pub fn resolve<'a>(marks: &[Mark], id_of: impl Fn(i64) -> Option<&'a str>) -> Vec<(&'a str, String)> {
    let mut out: Vec<(&str, String)> = vec![];
    for m in marks {
        if let Some(id) = id_of(m.at) {
            if !out.iter().any(|(i, _)| *i == id) {
                out.push((id, m.title.clone()));
            }
        }
        if out.len() >= MAX_PER_RUN {
            break;
        }
    }
    out
}

/// 챕터가 없는 메시지에만 붙인다. 붙인 수를 돌려준다
pub async fn apply(db: &SqlitePool, conversation_id: &str, marks: &[(&str, String)]) -> crate::error::Result<usize> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut n = 0;
    for (id, title) in marks {
        let r = sqlx::query(
            "UPDATE messages SET meta = json_set(COALESCE(meta, '{}'), '$.chapter', ?), updated_at = ?
             WHERE id = ? AND conversation_id = ? AND json_extract(COALESCE(meta, '{}'), '$.chapter') IS NULL",
        )
        .bind(title)
        .bind(now)
        .bind(id)
        .bind(conversation_id)
        .execute(db)
        .await?;
        n += r.rows_affected() as usize;
    }
    Ok(n)
}

/// 붙인 것이 있으면 화면에 알린다
pub fn notify(app: &tauri::AppHandle, conversation_id: &str, added: usize) {
    use tauri::Emitter;
    if added > 0 {
        let _ = app.emit(EVENT, json!({ "conversationId": conversation_id }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_chapter_tags_and_leaves_the_summary() {
        let (rest, marks) = take_tags("요약 글\n<chapter at=\"3\"> 숲을 떠나며 </chapter>\n<chapter at='7'>「성문 앞」</chapter>\n<chapter>빈 번호</chapter>");
        assert_eq!(rest, "요약 글");
        assert_eq!(
            marks,
            vec![
                Mark {
                    at: 3,
                    title: "숲을 떠나며".into()
                },
                Mark {
                    at: 7,
                    title: "성문 앞".into()
                }
            ]
        );
    }

    #[test]
    fn reads_json_chapters_and_resolves_ids_once_each() {
        let v = json!({ "chapters": [{ "at": 12, "title": "밤" }, { "at": "12", "title": "또 밤" }, { "at": 99, "title": "없는 곳" }, { "at": 14, "title": " " }] });
        let marks = from_json(&v);
        assert_eq!(marks.len(), 3);
        let ids = [(12, "m12"), (14, "m14")];
        let got = resolve(&marks, |at| ids.iter().find(|(s, _)| *s == at).map(|(_, id)| *id));
        assert_eq!(got, vec![("m12", "밤".to_string())]);
    }

    #[test]
    fn instruction_fills_the_output_format() {
        let s = instruction(&PresetPrompts::default(), OutputFormat::Tags);
        assert!(s.contains("<chapter at=\"N\">"));
        assert!(!s.contains("{{chapter_output}}"));
    }
}
