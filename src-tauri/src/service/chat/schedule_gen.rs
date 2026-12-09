//! AI 한 주 일과 만들기 (5-J-4, ADR-038 ④): 캐릭터 이름·설명과 프롬프트만 보내 JSON 칸 목록을 받는다.
//! 사용자가 편집 창에서 누를 때만(작업, `run_by = user`). 결과는 편집 창에 채우고 저장은 사용자가 한다.
use super::schedule::ScheduleSlot;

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

/// 다인봇 단체 AI 일과 응답을 파싱한다.
/// 지원 형식:
/// 1) JSON 배열: `[{"name": "이름", "slots": [...]}]` (또는 `"id"` 포함)
/// 2) JSON 객체: `{"이름": [...], ...}` 또는 `{"schedules": [...]}`
/// 반환값: `(member_id, Vec<ScheduleSlot>)`
pub fn parse_multi_week(text: &str, members: &[(String, String)]) -> Result<Vec<(String, Vec<ScheduleSlot>)>, String> {
    let match_member = |id_hint: Option<&str>, name_hint: Option<&str>| -> Option<String> {
        if let Some(id) = id_hint.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((mid, _)) = members.iter().find(|(mid, _)| mid == id) {
                return Some(mid.clone());
            }
        }
        if let Some(name) = name_hint.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((mid, _)) = members.iter().find(|(_, mname)| mname.trim().eq_ignore_ascii_case(name)) {
                return Some(mid.clone());
            }
        }
        None
    };

    // 가장 바깥 JSON({…} 또는 […])을 찾는다
    let first_obj = text.find('{');
    let first_arr = text.find('[');
    let val: serde_json::Value = match (first_obj, first_arr) {
        (Some(o), Some(a)) if a < o => {
            let b = text.rfind(']').ok_or_else(|| "응답에 JSON이 없음".to_string())?;
            serde_json::from_str(&text[a..=b]).map_err(|e| format!("단체 일과 목록을 읽지 못함: {e}"))?
        }
        (Some(o), _) => {
            let b = text.rfind('}').ok_or_else(|| "응답에 JSON이 없음".to_string())?;
            serde_json::from_str(&text[o..=b]).map_err(|e| format!("단체 일과 목록을 읽지 못함: {e}"))?
        }
        (None, Some(a)) => {
            let b = text.rfind(']').ok_or_else(|| "응답에 JSON이 없음".to_string())?;
            serde_json::from_str(&text[a..=b]).map_err(|e| format!("단체 일과 목록을 읽지 못함: {e}"))?
        }
        (None, None) => return Err("응답에 일과 목록(JSON)이 없음".into()),
    };

    let mut out: Vec<(String, Vec<ScheduleSlot>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push_items = |items: &[serde_json::Value]| {
        for item in items {
            let id_hint = item.get("id").and_then(|v| v.as_str());
            let name_hint = item.get("name").or_else(|| item.get("character")).and_then(|v| v.as_str());
            let Some(mid) = match_member(id_hint, name_hint) else {
                continue;
            };
            if !seen.insert(mid.clone()) {
                continue;
            }
            let Some(arr) = item.get("slots").or_else(|| item.get("schedule")).and_then(|v| v.as_array()) else {
                continue;
            };
            let slots = parse_slots_array(arr);
            if !slots.is_empty() {
                out.push((mid, slots));
            }
        }
    };

    match &val {
        serde_json::Value::Array(items) => push_items(items),
        serde_json::Value::Object(map) => {
            if let Some(arr) = map.get("schedules").or_else(|| map.get("characters")).and_then(|v| v.as_array()) {
                push_items(arr);
            } else {
                for (k, v) in map {
                    let Some(mid) = match_member(Some(k), Some(k)) else {
                        continue;
                    };
                    if !seen.insert(mid.clone()) {
                        continue;
                    }
                    let Some(arr) = v.as_array() else {
                        continue;
                    };
                    let slots = parse_slots_array(arr);
                    if !slots.is_empty() {
                        out.push((mid, slots));
                    }
                }
            }
        }
        _ => {}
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
    fn parses_multi_week_array_and_object_formats() {
        let members = vec![("m1".into(), "유나".into()), ("m2".into(), "민수".into())];
        let arr_json = r#"```json
[
  {"name":"유나","slots":[{"days":[1,2,3,4,5],"start":"09:00","end":"17:00","activity":"출근","busy":85,"sleep":false}]},
  {"id":"m2","name":"민수","slots":[{"days":[0,1,2,3,4,5,6],"start":"23:00","end":"07:00","activity":"잠","busy":0,"sleep":true}]}
]
```"#;
        let res = parse_multi_week(arr_json, &members).unwrap();
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].0, "m1");
        assert_eq!(res[1].0, "m2");
        assert!(res[1].1[0].sleep);

        let obj_json = r#"{"유나":[{"days":[1],"start":"10:00","end":"12:00","activity":"회의","busy":80}]}"#;
        let res2 = parse_multi_week(obj_json, &members).unwrap();
        assert_eq!(res2.len(), 1);
        assert_eq!(res2[0].0, "m1");
        assert_eq!(res2[0].1[0].activity, "회의");
    }
}
