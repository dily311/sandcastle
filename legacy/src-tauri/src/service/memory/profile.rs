//! 대화별 프로필 (5-P-12): 이야기가 바꾼 캐릭터·페르소나의 "지금 상태"를 대화마다 남긴다.
//!
//! - 저장: 대화 meta `memoryProfile = { character, persona, cast: { 이름: 글 }, updatedAt }`. 원본 설명은 그대로 두고, 비우면 원본으로 돌아간다.
//! - 갱신: 간단 요약은 요약 요청에 지시와 [Current profiles]를 붙여 같은 호출에서 `<character_profile>` 태그로 받는다.
//!   고급(조각 요약)은 같은 호출에서 `profileChanged`(고쳐 써야 하는지)만 받고, true일 때만 프로필 고쳐 쓰기를 따로 불러
//!   `characterProfile`·`personaProfile`로 받는다 (M82 — 한 호출에 일을 몰아넣지 않게).
//! - 다인봇(M48-10): 나오는 출연진마다 지금 상태도 같은 호출에서 받는다(`<cast_profile name>`·`castProfiles`). 다인봇 캐릭터 설명(세계관)은 그대로.
//! - 넣기: 기본은 대화 기록 바로 앞 블록(앞부분 캐시 유지). 설정에서 원본 설명 자리에 바꿔 넣을 수도 있다.
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::{
    models::ai_service::{ChatContext, ContextRequest},
    service::{
        app_prompts::{self, PresetPrompts},
        chat::context_manager::ContextManager,
        prompt::prompt_manager::apply_context_macros,
    },
};

pub const META_KEY: &str = "memoryProfile";
/// 프로필 하나의 최대 글자 수 (모델이 길게 늘여 쓰는 것을 막음)
const MAX_CHARS: usize = 6000;
/// 프로필을 받을 때 늘릴 출력 토큰
pub const EXTRA_OUTPUT_TOKENS: u32 = 2000;

const TAG_CHARACTER: &str = "character_profile";
const TAG_PERSONA: &str = "persona_profile";
const TAG_CAST: &str = "cast_profile";
const OUTPUT_TAGS: &str = "Output: after the summary, put each rewritten profile inside <character_profile>…</character_profile> or <persona_profile>…</persona_profile>. Leave a tag out when that profile did not change.";
const OUTPUT_TAGS_CAST: &str = " For a cast member, use <cast_profile name=\"their name\">…</cast_profile> with the name exactly as given.";
const OUTPUT_JSON: &str = "Output: put each rewritten profile in `characterProfile` or `personaProfile`. Use null when that profile did not change.";
const OUTPUT_JSON_CAST: &str = " For cast members, put `castProfiles`: a list of {name, profile} with the name exactly as given, only for those that changed.";

/// 대화에 남은 프로필 (빈 글은 없는 것)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profiles {
    pub character: Option<String>,
    pub persona: Option<String>,
    /// 다인봇 출연진 이름 → 지금 상태
    pub cast: std::collections::BTreeMap<String, String>,
}

impl Profiles {
    pub fn is_empty(&self) -> bool {
        self.character.is_none() && self.persona.is_none() && self.cast.is_empty()
    }
}

/// 프로필을 받을 출연진: 이름과 원본 설명
#[derive(Debug, Clone, Default)]
pub struct CastSide {
    pub name: String,
    pub description: String,
}

fn text_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(MAX_CHARS).collect())
}

pub fn from_meta(meta: Option<&Value>) -> Profiles {
    let p = meta.and_then(|m| m.get(META_KEY));
    Profiles {
        character: text_of(p.and_then(|p| p.get("character"))),
        persona: text_of(p.and_then(|p| p.get("persona"))),
        cast: p
            .and_then(|p| p.get("cast"))
            .and_then(Value::as_object)
            .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), text_of(Some(v))?))).collect())
            .unwrap_or_default(),
    }
}

#[derive(Debug, Clone, Copy)]
pub enum OutputFormat {
    /// 간단 요약 (글 뒤에 태그)
    Tags,
    /// 고급 조각 요약 (구조화 결과 칸)
    Json,
}

/// 요약 요청에 붙일 것: 시스템 지시 + 사용자 글 앞에 넣을 [Current profiles]
#[derive(Debug, Clone)]
pub struct ProfileRequest {
    pub instruction: String,
    pub current: String,
}

/// 조각 요약 결과에서 프로필을 고쳐 써야 하는지 읽는 칸 (M82)
pub const CHANGED_FIELD: &str = "profileChanged";

/// 프로필 고쳐 쓰기가 켜졌으면 조각 요약 호출에 붙일 '고쳐 써야 하는지' 지시 (M82).
/// 고급 기억은 한 호출에 프로필 전체를 다시 쓰게 하지 않고 이 값만 받아, true일 때만 고쳐 쓰기를 따로 부른다
pub fn check_instruction(char_name: &str, user_name: &str, preset: &PresetPrompts) -> Option<String> {
    super::reference::options().profile.then(|| {
        app_prompts::memory_profile_check(preset)
            .replace("{{char}}", char_name)
            .replace("{{user}}", user_name)
    })
}

/// 조각 요약 결과가 프로필을 고쳐 써야 한다고 했는지
pub fn changed_in(value: &Value) -> bool {
    value.get(CHANGED_FIELD).and_then(Value::as_bool).unwrap_or(false)
}

/// 프로필 고쳐 쓰기가 켜졌으면 요청을 만든다. 지금 프로필 = 이 대화에 남은 것, 없으면 원본 설명
pub async fn request(
    db: &SqlitePool,
    conversation_id: &str,
    character_id: &str,
    persona_id: &str,
    preset: &PresetPrompts,
    format: OutputFormat,
) -> Option<ProfileRequest> {
    if !super::reference::options().profile {
        return None;
    }
    let ctx = load_context(db, conversation_id, character_id, persona_id).await?;
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await.ok()?;
    let saved = from_meta(conv.meta.as_ref());
    let cast: Vec<CastSide> = crate::service::chat::cast::active_cast(db, conversation_id, character_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|m| CastSide {
            name: m.name.trim().to_string(),
            description: m.description.trim().to_string(),
        })
        .filter(|c| !c.name.is_empty())
        .collect();
    Some(build_request(&ctx, &saved, &cast, preset, format))
}

async fn load_context(db: &SqlitePool, conversation_id: &str, character_id: &str, persona_id: &str) -> Option<ChatContext> {
    ContextManager
        .build_context(
            db,
            ContextRequest {
                conversation_id: conversation_id.to_string(),
                character_id: character_id.to_string(),
                persona_id: persona_id.to_string(),
                history_limit: 0,
            },
        )
        .await
        .ok()
}

pub fn build_request(ctx: &ChatContext, saved: &Profiles, cast: &[CastSide], preset: &PresetPrompts, format: OutputFormat) -> ProfileRequest {
    let char_name = ctx.char_name.clone().unwrap_or_default();
    let user_name = ctx.user_name.clone().unwrap_or_default();
    let character = saved
        .character
        .clone()
        .unwrap_or_else(|| apply_context_macros(ctx, ctx.character_info.as_deref().unwrap_or_default()).trim().to_string());
    let persona = saved
        .persona
        .clone()
        .unwrap_or_else(|| apply_context_macros(ctx, &ctx.persona_info).trim().to_string());
    let instruction = app_prompts::memory_profile_update(preset)
        .replace("{{char}}", &char_name)
        .replace("{{user}}", &user_name)
        .replace("{{profile_output}}", &{
            let (base, more) = match format {
                OutputFormat::Tags => (OUTPUT_TAGS, OUTPUT_TAGS_CAST),
                OutputFormat::Json => (OUTPUT_JSON, OUTPUT_JSON_CAST),
            };
            if cast.is_empty() {
                base.to_string()
            } else {
                format!("{base}{more}")
            }
        });
    let mut current = format!(
        "[Current profiles]\n<{TAG_CHARACTER} name=\"{char_name}\">\n{}\n</{TAG_CHARACTER}>\n<{TAG_PERSONA} name=\"{user_name}\">\n{}\n</{TAG_PERSONA}>",
        if character.is_empty() { "(empty)" } else { &character },
        if persona.is_empty() { "(empty)" } else { &persona },
    );
    for c in cast {
        let text = saved
            .cast
            .get(&c.name)
            .cloned()
            .unwrap_or_else(|| apply_context_macros(ctx, &c.description).trim().to_string());
        current.push_str(&format!(
            "\n<{TAG_CAST} name=\"{}\">\n{}\n</{TAG_CAST}>",
            c.name,
            if text.is_empty() { "(empty)" } else { &text }
        ));
    }
    ProfileRequest { instruction, current }
}

/// 간단 요약 응답에서 프로필 태그를 떼어 낸다 (남은 글, 받은 프로필)
pub fn take_tags(text: &str) -> (String, Profiles) {
    let mut rest = text.to_string();
    let mut take = |tag: &str| -> Option<String> {
        let open_at = rest.find(&format!("<{tag}"))?;
        let body_at = open_at + rest[open_at..].find('>')? + 1;
        let close = format!("</{tag}>");
        let close_at = body_at + rest[body_at..].find(&close)?;
        let body = rest[body_at..close_at].trim().to_string();
        rest.replace_range(open_at..close_at + close.len(), "");
        Some(body)
    };
    let character = take(TAG_CHARACTER);
    let persona = take(TAG_PERSONA);
    let clean = |s: Option<String>| text_of(s.map(Value::String).as_ref()).filter(|s| s != "(empty)");
    let mut cast = std::collections::BTreeMap::new();
    while let Some((name, body)) = take_cast_tag(&mut rest) {
        if let (false, Some(b)) = (name.is_empty(), clean(Some(body))) {
            cast.insert(name, b);
        }
    }
    (
        rest.trim().to_string(),
        Profiles {
            character: clean(character),
            persona: clean(persona),
            cast,
        },
    )
}

/// `<cast_profile name="이름">…</cast_profile>` 하나를 떼어 낸다
fn take_cast_tag(rest: &mut String) -> Option<(String, String)> {
    let open_at = rest.find(&format!("<{TAG_CAST}"))?;
    let head_end = open_at + rest[open_at..].find('>')?;
    let head = &rest[open_at..head_end];
    let name = head
        .split_once("name=\"")
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(n, _)| n.trim().to_string())
        .unwrap_or_default();
    let close = format!("</{TAG_CAST}>");
    let close_at = head_end + 1 + rest[head_end + 1..].find(&close)?;
    let body = rest[head_end + 1..close_at].trim().to_string();
    rest.replace_range(open_at..close_at + close.len(), "");
    Some((name, body))
}

/// 고급 조각 요약 결과에서 프로필 칸을 읽는다
pub fn from_json(value: &Value) -> Profiles {
    let clean = |k: &str| text_of(value.get(k)).filter(|s| s != "(empty)");
    let cast = value
        .get("castProfiles")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    let name = e.get("name").and_then(Value::as_str)?.trim().to_string();
                    let text = text_of(e.get("profile")).filter(|s| s != "(empty)")?;
                    (!name.is_empty()).then_some((name, text))
                })
                .collect()
        })
        .unwrap_or_default();
    Profiles {
        character: clean("characterProfile"),
        persona: clean("personaProfile"),
        cast,
    }
}

/// 받은 프로필을 대화 meta에 저장한다 (받은 쪽만 바꿈). 바꾼 것이 있으면 true
pub async fn save(db: &SqlitePool, conversation_id: &str, got: &Profiles) -> crate::error::Result<bool> {
    if got.is_empty() {
        return Ok(false);
    }
    let mut p = serde_json::Map::new();
    if let Some(c) = &got.character {
        p.insert("character".into(), json!(c));
    }
    if let Some(c) = &got.persona {
        p.insert("persona".into(), json!(c));
    }
    if !got.cast.is_empty() {
        // json_patch라 받은 이름만 바뀐다
        p.insert("cast".into(), json!(got.cast));
    }
    p.insert("updatedAt".into(), json!(chrono::Utc::now().timestamp_millis()));
    crate::db::chat_ui::patch_conversation_meta(db, conversation_id, &json!({ META_KEY: Value::Object(p) })).await?;
    Ok(true)
}

/// 보낼 때: 남은 프로필을 컨텍스트에 넣는다. `replace`면 원본 설명 자리에, 아니면 대화 기록 바로 앞 블록으로
pub fn apply_to_context(ctx: &mut ChatContext, saved: &Profiles, replace: bool, preset: &PresetPrompts) {
    if saved.is_empty() {
        return;
    }
    let mut block = app_prompts::memory_profile_header(preset);
    if replace {
        if let Some(c) = &saved.character {
            ctx.character_info = Some(c.clone());
        }
        if let Some(p) = &saved.persona {
            ctx.persona_info = p.clone();
        }
    } else {
        if let Some(c) = &saved.character {
            block.push_str(&format!(
                "\n<character name=\"{}\">\n{c}\n</character>",
                ctx.char_name.clone().unwrap_or_default()
            ));
        }
        if let Some(p) = &saved.persona {
            block.push_str(&format!("\n<persona name=\"{}\">\n{p}\n</persona>", ctx.user_name.clone().unwrap_or_default()));
        }
    }
    // 출연진 설명은 월드인포 항목이라 바꿔 넣지 않고 늘 이 블록으로 (지금 나오는 사람만 — 부르는 쪽이 거름)
    for (name, text) in &saved.cast {
        block.push_str(&format!("\n<cast name=\"{name}\">\n{text}\n</cast>"));
    }
    if replace && saved.cast.is_empty() {
        return;
    }
    // 정적 기억 블록 뒤, 요약·줄거리 앞 (요약보다 덜 바뀐다)
    let at = ctx.memory_blocks.iter().take_while(|(k, _)| k == "memory_graph").count();
    ctx.memory_blocks.insert(at, ("memory_profile".into(), block));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_tags_pulls_profiles_out_of_summary() {
        let (rest, got) = take_tags("- A met B.\n<character_profile name=\"A\">\nA is now a knight.\n</character_profile>\n- They left.");
        assert_eq!(rest, "- A met B.\n\n- They left.");
        assert_eq!(got.character.as_deref(), Some("A is now a knight."));
        assert_eq!(got.persona, None);
        let (rest, got) = take_tags("- nothing changed");
        assert_eq!(rest, "- nothing changed");
        assert!(got.is_empty());
    }

    #[test]
    fn json_and_meta_ignore_empty_values() {
        let got = from_json(&json!({ "characterProfile": "  ", "personaProfile": "Min is tired." }));
        assert_eq!(
            got,
            Profiles {
                character: None,
                persona: Some("Min is tired.".into()),
                ..Default::default()
            }
        );
        let meta = json!({ "memoryProfile": { "character": "Knight", "persona": "" } });
        assert_eq!(
            from_meta(Some(&meta)),
            Profiles {
                character: Some("Knight".into()),
                persona: None,
                ..Default::default()
            }
        );
    }

    #[test]
    fn block_goes_after_static_memory_or_replaces_descriptions() {
        let saved = Profiles {
            character: Some("Now a knight.".into()),
            persona: None,
            ..Default::default()
        };
        let mut ctx = ChatContext {
            char_name: Some("Aria".into()),
            character_info: Some("A farm girl.".into()),
            memory_blocks: vec![("memory_graph".into(), "g".into()), ("summary".into(), "s".into())],
            ..Default::default()
        };
        apply_to_context(&mut ctx, &saved, false, &PresetPrompts::default());
        assert_eq!(ctx.memory_blocks[1].0, "memory_profile");
        assert!(ctx.memory_blocks[1].1.contains("<character name=\"Aria\">\nNow a knight.\n</character>"));
        assert_eq!(ctx.character_info.as_deref(), Some("A farm girl."));

        let mut ctx2 = ChatContext {
            character_info: Some("A farm girl.".into()),
            ..Default::default()
        };
        apply_to_context(&mut ctx2, &saved, true, &PresetPrompts::default());
        assert_eq!(ctx2.character_info.as_deref(), Some("Now a knight."));
        assert!(ctx2.memory_blocks.is_empty());
    }

    #[test]
    fn request_uses_saved_profile_before_original() {
        let ctx = ChatContext {
            char_name: Some("Aria".into()),
            user_name: Some("Min".into()),
            character_info: Some("{{char}} is a farm girl.".into()),
            persona_info: "{{user}} is a traveler.".into(),
            ..Default::default()
        };
        let saved = Profiles {
            character: Some("Aria is a knight.".into()),
            persona: None,
            ..Default::default()
        };
        let r = build_request(&ctx, &saved, &[], &PresetPrompts::default(), OutputFormat::Json);
        assert!(r.current.contains("Aria is a knight."));
        assert!(r.current.contains("Min is a traveler."));
        assert!(r.instruction.contains("of Aria and Min") && r.instruction.contains("characterProfile"));
        assert!(!r.instruction.contains("{{"));
    }

    #[test]
    fn cast_profiles_round_trip_through_tags_json_and_block() {
        let ctx = ChatContext {
            char_name: Some("World".into()),
            user_name: Some("Min".into()),
            character_info: Some("A floating city.".into()),
            ..Default::default()
        };
        let mut saved = Profiles::default();
        saved.cast.insert("Yuna".into(), "Yuna is now a captain.".into());
        let cast = [
            CastSide {
                name: "Yuna".into(),
                description: "A cadet.".into(),
            },
            CastSide {
                name: "Ren".into(),
                description: "{{user}}'s rival.".into(),
            },
        ];
        let r = build_request(&ctx, &saved, &cast, &PresetPrompts::default(), OutputFormat::Tags);
        assert!(r.current.contains(
            "<cast_profile name=\"Yuna\">
Yuna is now a captain.
</cast_profile>"
        ));
        assert!(r.current.contains(
            "<cast_profile name=\"Ren\">
Min's rival.
</cast_profile>"
        ));
        assert!(r.instruction.contains("cast_profile"));
        assert!(!build_request(&ctx, &saved, &[], &PresetPrompts::default(), OutputFormat::Tags)
            .instruction
            .contains("cast_profile"));

        let (rest, got) = take_tags(
            "- Ren lost.
<cast_profile name=\"Ren\">
Ren is injured.
</cast_profile>
<cast_profile name=\"Yuna\">(empty)</cast_profile>",
        );
        assert_eq!(rest, "- Ren lost.");
        assert_eq!(got.cast.len(), 1);
        assert_eq!(got.cast.get("Ren").map(String::as_str), Some("Ren is injured."));

        let got = from_json(&json!({ "castProfiles": [{ "name": "Yuna", "profile": "Captain." }, { "name": "", "profile": "x" }] }));
        assert_eq!(got.cast.get("Yuna").map(String::as_str), Some("Captain."));
        assert_eq!(got.cast.len(), 1);
        let meta = json!({ "memoryProfile": { "cast": { "Yuna": "Captain.", "Ren": " " } } });
        assert_eq!(from_meta(Some(&meta)).cast.len(), 1);

        let mut ctx2 = ctx.clone();
        apply_to_context(&mut ctx2, &saved, true, &PresetPrompts::default());
        assert_eq!(ctx2.character_info.as_deref(), Some("A floating city."));
        assert!(ctx2.memory_blocks[0].1.contains(
            "<cast name=\"Yuna\">
Yuna is now a captain.
</cast>"
        ));
    }
}
