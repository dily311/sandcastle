//! 폰 대화의 "나"와 "상대".
//!
//! - 페르소나 폰(기본): 나 = 페르소나, 상대(AI) = 캐릭터 — 일반 대화와 같음
//! - 캐릭터 폰: 대화 meta.phone = { owner: {kind:"character", id}, contact: {kind, id} }
//!   나 = 주인 캐릭터, 상대(AI) = 연락처(다른 캐릭터나 페르소나)
//! - 출연진 연락처(대화방 폰): meta.phone = { owner: {kind:"persona", id}, contact: {kind:"cast", id} }
//!   상대(AI) = `cast_members`의 인물 (캐릭터 카드 아님). 대화의 character_id는 호스트 대화방의 캐릭터
//! - 엿보기: 두 사람 몫을 AI가 모두 "이름: 메시지" 줄로 쓰고, 여기서 말풍선으로 나눈다
//! - 단체 채팅방 (M68): meta.phone = { owner, contact: {kind:"group", id}, group: { members: [{kind:"character"|"cast", id}] } }
//!   상대(AI) = 멤버 모두 (`group_side`). 답장은 `이름: 메시지` 줄로 — 화면이 사람별 말풍선으로 나눈다
use serde_json::Value;

use crate::{
    db::{
        conn::DbPool,
        conversation::{get_character, get_persona},
    },
    error::AppError,
    models::{
        ai_service::{ChatContext, HistoryItem},
        conversation::{Character, Persona},
    },
};

/// 대화의 한쪽
#[derive(Debug, Clone)]
pub struct Side {
    /// "persona" | "character"
    pub kind: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub example_dialogue: Option<String>,
    pub main_prompt: Option<String>,
}

impl Side {
    pub fn character(c: &Character) -> Self {
        Self {
            kind: "character".into(),
            id: c.id.clone(),
            name: c.name.clone(),
            description: c.description.clone(),
            example_dialogue: c.example_dialogue.clone(),
            main_prompt: c.system_prompt_override.clone().filter(|s| !s.trim().is_empty()),
        }
    }
    pub fn persona(p: &Persona) -> Self {
        Self {
            kind: "persona".into(),
            id: p.id.clone(),
            name: p.name.clone(),
            description: p.description.clone(),
            example_dialogue: None,
            main_prompt: None,
        }
    }
    pub fn cast(c: &crate::models::cast::CastMemberRow) -> Self {
        Self {
            kind: "cast".into(),
            id: c.id.clone(),
            name: c.name.clone(),
            description: c.description.clone(),
            example_dialogue: None,
            main_prompt: None,
        }
    }
    /// 캐릭터면 id (메시지의 character_id, 이미지 에셋용)
    pub fn character_id(&self) -> Option<&str> {
        (self.kind == "character").then_some(self.id.as_str())
    }
}

/// meta.phone.owner / contact
#[derive(Debug, Clone, PartialEq)]
pub struct PhoneMeta {
    pub owner_kind: String,
    pub owner_id: String,
    pub contact_kind: String,
    pub contact_id: String,
}

pub fn phone_meta(meta: Option<&Value>) -> Option<PhoneMeta> {
    let p = meta?.get("phone")?;
    let s = |a: &str, b: &str| p.get(a)?.get(b)?.as_str().map(str::to_string);
    Some(PhoneMeta {
        owner_kind: s("owner", "kind")?,
        owner_id: s("owner", "id")?,
        contact_kind: s("contact", "kind")?,
        contact_id: s("contact", "id")?,
    })
}

async fn load_side(db: &DbPool, kind: &str, id: &str) -> Result<Side, AppError> {
    match kind {
        "character" => get_character(db, id)
            .await
            .map(|c| Side::character(&c))
            .map_err(|_| AppError::validation("연락처 캐릭터가 지워짐", None)),
        "persona" => get_persona(db, id)
            .await
            .map(|p| Side::persona(&p))
            .map_err(|_| AppError::validation("연락처 페르소나가 지워짐", None)),
        "cast" => crate::db::cast::get_cast_member(db, id)
            .await
            .map(|c| Side::cast(&c))
            .map_err(|_| AppError::validation("출연진 연락처가 지워짐", None)),
        _ => Err(AppError::validation(format!("알 수 없는 종류: {kind}"), None)),
    }
}

/// 단체 채팅방의 멤버 (종류, id). 단체 채팅방이 아니면 None
pub fn group_members(meta: Option<&Value>) -> Option<Vec<(String, String)>> {
    let p = meta?.get("phone")?;
    if p.get("contact")?.get("kind")?.as_str()? != "group" {
        return None;
    }
    let list = p.get("group").and_then(|g| g.get("members")).and_then(Value::as_array);
    Some(
        list.into_iter()
            .flatten()
            .filter_map(|m| Some((m.get("kind")?.as_str()?.to_string(), m.get("id")?.as_str()?.to_string())))
            .collect(),
    )
}

/// 단체 채팅방에 폰 주인(나)도 있는가 (M69, 없으면 기본 있음). 빼면 멤버끼리 대화하고 나는 읽기만
pub fn group_with_owner(meta: Option<&Value>) -> bool {
    meta.and_then(|m| m.get("phone")?.get("group")?.get("withOwner")?.as_bool()).unwrap_or(true)
}

/// 단체 채팅방의 상대 쪽: 이름은 멤버 이름을 쉼표로, 설명은 멤버마다 `이름: 설명`. 지워진 멤버는 건너뜀
pub async fn group_side(db: &DbPool, members: &[(String, String)]) -> Result<Side, AppError> {
    let mut names = Vec::new();
    let mut descriptions = Vec::new();
    for (kind, id) in members {
        let Ok(s) = load_side(db, kind, id).await else { continue };
        let name = s.name.trim().to_string();
        if !s.description.trim().is_empty() {
            descriptions.push(format!("{name}: {}", s.description.trim()));
        }
        names.push(name);
    }
    if names.is_empty() {
        return Err(AppError::validation("단체 채팅방에 멤버가 없습니다", None));
    }
    Ok(Side {
        kind: "group".into(),
        id: String::new(),
        name: names.join(", "),
        description: descriptions.join("\n\n"),
        example_dialogue: None,
        main_prompt: None,
    })
}

/// 단체 채팅방 지시 (상대가 단체일 때만). 나를 뺀 방이면 멤버끼리 대화하는 지시
pub fn group_rule(meta: Option<&Value>, me: &Side, other: &Side, preset: &crate::service::app_prompts::PresetPrompts) -> Option<String> {
    if other.kind != "group" {
        return None;
    }
    Some(if group_with_owner(meta) {
        crate::service::app_prompts::phone_group_chat(&other.name, &me.name, preset)
    } else {
        crate::service::app_prompts::phone_group_watch(&other.name, &me.name, preset)
    })
}

/// (나, 상대, 바꿔 넣기). 캐릭터 폰이면 주인 캐릭터와 연락처, 출연진 연락처면 페르소나와 그 인물, 아니면 페르소나와 캐릭터.
/// 세 번째 값이 true면 컨텍스트의 {{char}}/{{user}}·설명을 두 쪽으로 바꿔야 한다 (`apply_sides`)
pub async fn sides(db: &DbPool, meta: Option<&Value>, character: &Character, persona: &Persona) -> Result<(Side, Side, bool), AppError> {
    if let Some(members) = group_members(meta) {
        let m = phone_meta(meta).ok_or_else(|| AppError::validation("단체 채팅방 정보가 깨짐", None))?;
        let me = if m.owner_kind == "persona" && m.owner_id == persona.id {
            Side::persona(persona)
        } else {
            load_side(db, &m.owner_kind, &m.owner_id).await?
        };
        return Ok((me, group_side(db, &members).await?, true));
    }
    match phone_meta(meta) {
        Some(m) if m.owner_kind == "character" => {
            let me = load_side(db, &m.owner_kind, &m.owner_id).await?;
            let other = load_side(db, &m.contact_kind, &m.contact_id).await?;
            Ok((me, other, true))
        }
        // 대화방 폰의 출연진 연락처: 나는 대화의 페르소나 그대로
        Some(m) if m.contact_kind == "cast" => {
            let other = load_side(db, &m.contact_kind, &m.contact_id).await?;
            Ok((Side::persona(persona), other, true))
        }
        _ => Ok((Side::persona(persona), Side::character(character), false)),
    }
}

/// 컨텍스트의 {{char}}/{{user}}와 설명을 두 쪽에 맞게 바꿈
pub fn apply_sides(ctx: &mut ChatContext, me: &Side, other: &Side) {
    ctx.char_name = Some(other.name.clone());
    ctx.user_name = Some(me.name.clone());
    ctx.character_info = Some(other.description.clone());
    ctx.persona_info = me.description.clone();
    ctx.example_dialogue = other.example_dialogue.clone();
    ctx.main_prompt = other.main_prompt.clone();
}

/// 엿보기 응답에서 `<summary>` 태그를 뗀다 (본문, 요약). 여러 개면 마지막 것
pub fn take_peek_summary(text: &str) -> (String, Option<String>) {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut summary = None;
    let mut i = 0;
    while let Some(start) = lower[i..].find("<summary>").map(|p| p + i) {
        out.push_str(&text[i..start]);
        let body = start + "<summary>".len();
        match lower[body..].find("</summary>") {
            Some(end) => {
                summary = Some(text[body..body + end].trim().to_string()).filter(|s| !s.is_empty());
                i = body + end + "</summary>".len();
            }
            // 닫는 태그가 없으면 끝까지 요약으로 (응답이 잘린 경우)
            None => {
                summary = Some(text[body..].trim().to_string()).filter(|s| !s.is_empty());
                i = text.len();
            }
        }
    }
    out.push_str(&text[i..]);
    (out, summary)
}

/// 엿보기용 규칙. 두 사람 모두 AI가 씀. `summary_rule`(앱 프롬프트 `peekSummary`)이 있으면 형식 목록 끝에 붙임
pub fn peek_rule(me: &Side, other: &Side, summary_rule: Option<&str>) -> String {
    let rule = format!(
        "[Messenger peek]\nContinue the smartphone messenger chat between {me} and {other}. You write the messages of both people.\n\
         - Write the next 2 to 6 messages. One person may send several in a row.\n\
         - One message per line, always in the form `{me}: text` or `{other}: text`.\n\
         - No narration, action descriptions or explanations — only the messages actually sent. Write in the language of the conversation.\n\n\
         [{me}]\n{me_desc}\n\n[{other}]\n{other_desc}",
        me = me.name,
        other = other.name,
        me_desc = me.description.trim(),
        other_desc = other.description.trim(),
    );
    match summary_rule.map(str::trim).filter(|r| !r.is_empty()) {
        // 지시 줄은 형식 목록 끝(인물 설명 앞)에
        Some(r) => rule.replacen("\n\n[", &format!("\n{r}\n\n["), 1),
        None => rule,
    }
}

/// 엿보기 기록: 대화 기록을 "이름: 내용" 줄로 (AI가 같은 형식으로 이어 쓰게)
pub fn peek_history(history: &mut [HistoryItem], me: &Side, other: &Side) {
    for h in history.iter_mut() {
        let name = if h.role == "user" { &me.name } else { &other.name };
        h.content = h
            .content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| format!("{name}: {}", l.trim()))
            .collect::<Vec<_>>()
            .join("\n");
        h.role = "assistant".into();
    }
}

/// AI가 쓴 "이름: 내용" 줄 → (내 쪽인지, 내용). 같은 사람이 연달아 쓴 줄은 한 메시지(줄바꿈)로 묶음
pub fn parse_peek(text: &str, me: &str, other: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let line = line.trim_start_matches(['-', '*', '•']).trim();
        let speaker = line.split_once(':').or_else(|| line.split_once('：')).and_then(|(n, rest)| {
            let n = n.trim().trim_matches(['*', '"', '「', '」']);
            if n == me {
                Some((true, rest.trim()))
            } else if n == other {
                Some((false, rest.trim()))
            } else {
                None
            }
        });
        match (speaker, out.last_mut()) {
            (Some((mine, body)), Some((last_mine, last))) if *last_mine == mine => {
                if !body.is_empty() {
                    last.push('\n');
                    last.push_str(body);
                }
            }
            (Some((mine, body)), _) => {
                if !body.is_empty() {
                    out.push((mine, body.to_string()));
                }
            }
            // 이름 없는 줄은 앞 메시지에 붙임 (첫 줄이면 상대 말로)
            (None, Some((_, last))) => {
                last.push('\n');
                last.push_str(line);
            }
            (None, None) => out.push((false, line.to_string())),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_phone_meta() {
        let m = json!({ "phone": { "owner": { "kind": "character", "id": "c1" }, "contact": { "kind": "persona", "id": "p1" } } });
        let p = phone_meta(Some(&m)).unwrap();
        assert_eq!(p.owner_id, "c1");
        assert_eq!(p.contact_kind, "persona");
        assert!(phone_meta(Some(&json!({}))).is_none());
    }

    #[test]
    fn splits_peek_lines_by_speaker() {
        let text = "Aria: 내일 훈련 몇 시야?\nAria: 늦으면 안 돼\nSeraphina: 해 뜰 때요\n- Aria: 알았어!\n그럼 자러 간다";
        let got = parse_peek(text, "Aria", "Seraphina");
        assert_eq!(
            got,
            vec![
                (true, "내일 훈련 몇 시야?\n늦으면 안 돼".to_string()),
                (false, "해 뜰 때요".to_string()),
                (true, "알았어!\n그럼 자러 간다".to_string()),
            ]
        );
    }

    #[test]
    fn peek_history_labels_lines() {
        let me = Side {
            kind: "character".into(),
            id: "a".into(),
            name: "Aria".into(),
            description: String::new(),
            example_dialogue: None,
            main_prompt: None,
        };
        let other = Side {
            name: "Sera".into(),
            ..me.clone()
        };
        let mut h = vec![HistoryItem {
            images: vec![],
            role: "user".into(),
            content: "안녕\n뭐 해?".into(),
            source: None,
            message_id: None,
        }];
        peek_history(&mut h, &me, &other);
        assert_eq!(h[0].content, "Aria: 안녕\nAria: 뭐 해?");
    }

    /// 5-H-5: <summary>는 떼어 내고(말풍선에 안 보임) 내용을 돌려준다
    #[test]
    fn peek_summary_tag_is_taken_out() {
        let (body, s) = take_peek_summary("Aria: 내일 봐\nSera: 7시!\n<summary>Aria and Sera agreed to meet at 7.</summary>");
        assert_eq!(s.as_deref(), Some("Aria and Sera agreed to meet at 7."));
        assert_eq!(
            parse_peek(&body, "Aria", "Sera"),
            vec![(true, "내일 봐".to_string()), (false, "7시!".to_string())]
        );
        // 없으면 그대로, 잘려 닫는 태그가 없으면 끝까지
        assert_eq!(take_peek_summary("Aria: 안녕"), ("Aria: 안녕".to_string(), None));
        assert_eq!(take_peek_summary("Aria: 응\n<SUMMARY>They said hi").1.as_deref(), Some("They said hi"));
    }

    /// 요약이 꺼지면 지시가 없다 (토큰이 늘지 않음)
    #[test]
    fn peek_rule_asks_for_summary_only_when_on() {
        let me = Side {
            kind: "character".into(),
            id: "a".into(),
            name: "Aria".into(),
            description: "기사".into(),
            example_dialogue: None,
            main_prompt: None,
        };
        let other = Side {
            name: "Sera".into(),
            ..me.clone()
        };
        let off = peek_rule(&me, &other, None);
        let on = peek_rule(&me, &other, Some(crate::service::app_prompts::DEFAULT_PEEK_SUMMARY));
        assert!(!off.contains("<summary>"));
        // 형식 목록까지는 같고, 요약 지시가 인물 설명 앞에 더해짐
        let head = &off[..off.find("\n\n[").unwrap()];
        assert!(on.contains("<summary>") && on.starts_with(head));
        assert!(on.find("<summary>").unwrap() < on.find("[Aria]").unwrap(), "{on}");
    }
}
