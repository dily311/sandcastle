//! AI 한 주 일과 만들기 (5-J-4, ADR-038 ④): 캐릭터 이름·설명과 프롬프트만 보내 JSON 칸 목록을 받는다.
//! 사용자가 편집 창에서 누를 때만(작업, `run_by = user`). 결과는 편집 창에 채우고 저장은 사용자가 한다.
use serde_json::{json, Value};

use super::schedule::ScheduleSlot;
use crate::adapter::ResponseSchema;

fn parse_slots_array(raw: &[serde_json::Value]) -> Vec<ScheduleSlot> {
    let hhmm = |v: Option<&serde_json::Value>| -> Option<String> {
        let s = v?.as_str()?.trim();
        let (h, m) = s.split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
    };
    let mut out = Vec::new();
    for v in raw.iter().take(64) {
        let mut days: Vec<u8> = v
            .get("days")
            .and_then(|d| d.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_u64()).filter(|d| *d < 7).map(|d| d as u8).collect())
            .unwrap_or_default();
        days.sort_unstable();
        days.dedup();
        let (Some(start), Some(end)) = (hhmm(v.get("start")), hhmm(v.get("end"))) else {
            continue;
        };
        if days.is_empty() || start == end {
            continue;
        }
        let sleep = v.get("sleep").and_then(|s| s.as_bool()).unwrap_or(false);
        let busy = if sleep {
            0
        } else {
            v.get("busy").and_then(|b| b.as_f64()).unwrap_or(50.0).round().clamp(1.0, 100.0) as u8
        };
        let activity: String = v.get("activity").and_then(|s| s.as_str()).unwrap_or("").trim().chars().take(80).collect();
        out.push(ScheduleSlot {
            days,
            start,
            end,
            activity,
            busy,
            sleep,
        });
    }
    out
}

/// 응답에서 칸 목록을 읽는다. 코드 울타리·앞뒤 글은 무시하고 첫 `[`부터 마지막 `]`까지.
/// 칸마다 검사: 요일 0~6(겹치면 하나), 시각 HH:MM, 시작 ≠ 끝, 바쁨 0~100(자는 중이면 0), 하는 일 80자. 틀린 칸은 버리고 64칸까지
pub fn parse_week(text: &str) -> Result<Vec<ScheduleSlot>, String> {
    let (Some(a), Some(b)) = (text.find('['), text.rfind(']')) else {
        return Err("응답에 일과 목록(JSON 배열)이 없음".into());
    };
    if b <= a {
        return Err("응답에 일과 목록(JSON 배열)이 없음".into());
    }
    let raw: Vec<serde_json::Value> = serde_json::from_str(&text[a..=b]).map_err(|e| format!("일과 목록을 읽지 못함: {e}"))?;
    let out = parse_slots_array(&raw);
    if out.is_empty() {
        return Err("쓸 수 있는 일과 칸이 없음".into());
    }
    Ok(out)
}

/// 한 사람 몫 출력 한도. 1024(기본)에서는 한 주 칸 목록이 잘려 JSON이 깨졌다 — 단체도 같은 값 (사용자 결정 2026-12-09)
pub const MAX_TOKENS: u32 = 8000;

/// 칸 하나의 스키마. 타입만 묶고 값 범위는 `parse_slots_array`가 본다(틀린 칸만 버리고 나머지는 쓴다)
fn slot_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "days": { "type": "array", "items": { "type": "integer" }, "description": "0-6, 0 = Sunday" },
            "start": { "type": "string", "description": "HH:MM" },
            "end": { "type": "string", "description": "HH:MM" },
            "activity": { "type": "string" },
            "busy": { "type": "number", "description": "0-100" },
            "sleep": { "type": "boolean" }
        },
        "required": ["days", "start", "end", "activity", "busy", "sleep"],
        "additionalProperties": false
    })
}

/// 한 사람의 한 주 일과 응답 모양: `{"slots": [...]}`
pub fn week_schema() -> ResponseSchema {
    ResponseSchema {
        name: "weekly_routine".into(),
        description: Some("One character's weekly routine as time blocks".into()),
        schema: json!({
            "type": "object",
            "properties": { "slots": { "type": "array", "items": slot_schema() } },
            "required": ["slots"],
            "additionalProperties": false
        }),
    }
}

/// 출연진 단체 일과 응답 모양: `{"schedules": [{"id", "name", "slots": [...]}]}`
pub fn group_schema() -> ResponseSchema {
    ResponseSchema {
        name: "group_weekly_routines".into(),
        description: Some("Weekly routines for several characters in one world".into()),
        schema: json!({
            "type": "object",
            "properties": {
                "schedules": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "slots": { "type": "array", "items": slot_schema() }
                        },
                        "required": ["id", "name", "slots"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["schedules"],
            "additionalProperties": false
        }),
    }
}

/// 구조화 출력 값(`week_schema`) → 칸 목록
pub fn week_from_value(v: &Value) -> Result<Vec<ScheduleSlot>, String> {
    let arr = v.get("slots").and_then(Value::as_array).ok_or("응답에 일과 목록이 없음")?;
    let out = parse_slots_array(arr);
    if out.is_empty() {
        return Err("쓸 수 있는 일과 칸이 없음".into());
    }
    Ok(out)
}

/// 구조화 출력 값(`group_schema`) → `(member_id, 칸 목록)`. 출연진은 id로, 없으면 이름으로 찾고 모르는 사람·겹친 사람은 버린다
pub fn group_from_value(v: &Value, members: &[(String, String)]) -> Result<Vec<(String, Vec<ScheduleSlot>)>, String> {
    let items = v.get("schedules").and_then(Value::as_array).ok_or("응답에 단체 일과 목록이 없음")?;
    let find = |item: &Value| -> Option<String> {
        let id = item.get("id").and_then(Value::as_str).map(str::trim).unwrap_or("");
        let name = item.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
        members
            .iter()
            .find(|(mid, _)| !id.is_empty() && mid == id)
            .or_else(|| members.iter().find(|(_, mname)| !name.is_empty() && mname.trim().eq_ignore_ascii_case(name)))
            .map(|(mid, _)| mid.clone())
    };
    let mut out: Vec<(String, Vec<ScheduleSlot>)> = Vec::new();
    for item in items {
        let Some(mid) = find(item) else { continue };
        if out.iter().any(|(m, _)| *m == mid) {
            continue;
        }
        let slots = item.get("slots").and_then(Value::as_array).map(|a| parse_slots_array(a)).unwrap_or_default();
        if !slots.is_empty() {
            out.push((mid, slots));
        }
    }
    if out.is_empty() {
        return Err("쓸 수 있는 단체 일과가 없음".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_week_and_drops_broken_blocks() {
        let text = r#"여기 일과예요
```json
[
  {"days":[1,2,3,4,5],"start":"9:00","end":"18:00","activity":"출근","busy":85},
  {"days":[0,6,6],"start":"23:30","end":"08:00","activity":"잠","sleep":true,"busy":40},
  {"days":[9],"start":"10:00","end":"11:00","activity":"틀린 요일"},
  {"days":[1],"start":"25:00","end":"11:00","activity":"틀린 시각"},
  {"days":[1],"start":"10:00","end":"10:00","activity":"같은 시각"},
  {"days":[3],"start":"19:00","end":"21:00","activity":"헬스","busy":300}
]
```"#;
        let w = parse_week(text).unwrap();
        assert_eq!(w.len(), 3);
        assert_eq!((w[0].start.as_str(), w[0].busy, w[0].days.len()), ("09:00", 85, 5));
        assert_eq!(
            (w[1].days.clone(), w[1].sleep, w[1].busy),
            (vec![0, 6], true, 0),
            "자는 중은 바쁨 0, 요일 겹침은 하나"
        );
        assert_eq!(w[2].busy, 100, "0~100으로 자름");
    }

    #[test]
    fn errors_when_nothing_usable() {
        assert!(parse_week("일과를 만들 수 없어요").is_err());
        assert!(parse_week("[]").is_err());
        assert!(parse_week("[{\"days\":[1]}]").is_err());
    }

    #[test]
    fn reads_structured_week_and_group_values() {
        let w = week_from_value(&json!({"slots":[{"days":[1],"start":"9:00","end":"18:00","activity":"출근","busy":85,"sleep":false}]})).unwrap();
        assert_eq!((w[0].start.as_str(), w[0].busy), ("09:00", 85));
        assert!(week_from_value(&json!({"slots":[]})).is_err());

        let members = vec![("m1".into(), "유나".into()), ("m2".into(), "민수".into())];
        let v = json!({"schedules":[
            {"id":"","name":"유나","slots":[{"days":[1,2,3,4,5],"start":"09:00","end":"17:00","activity":"출근","busy":85,"sleep":false}]},
            {"id":"m2","name":"아무개","slots":[{"days":[0,1,2,3,4,5,6],"start":"23:00","end":"07:00","activity":"잠","busy":0,"sleep":true}]},
            {"id":"m1","name":"유나","slots":[{"days":[6],"start":"10:00","end":"12:00","activity":"겹침","busy":10,"sleep":false}]},
            {"id":"x","name":"모름","slots":[{"days":[6],"start":"10:00","end":"12:00","activity":"모름","busy":10,"sleep":false}]}
        ]});
        let res = group_from_value(&v, &members).unwrap();
        assert_eq!(
            res.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
            ["m1", "m2"],
            "이름으로도 찾고, 겹친 사람·모르는 사람은 버림"
        );
        assert!(res[1].1[0].sleep);
    }

    #[test]
    fn schemas_validate_their_own_shape() {
        let ok = json!({"slots":[{"days":[1],"start":"09:00","end":"10:00","activity":"a","busy":50,"sleep":false}]});
        assert!(crate::adapter::schema::validate(&week_schema().schema, &ok).is_empty());
        assert!(
            !crate::adapter::schema::validate(&week_schema().schema, &json!([ok["slots"][0]])).is_empty(),
            "맨 배열은 받지 않음"
        );
        let g = json!({"schedules":[{"id":"m1","name":"유나","slots":ok["slots"]}]});
        assert!(crate::adapter::schema::validate(&group_schema().schema, &g).is_empty());
        assert!(
            crate::adapter::schema::is_strict_ready(&week_schema().schema) && crate::adapter::schema::is_strict_ready(&group_schema().schema),
            "OpenAI strict 가능"
        );
    }
}
