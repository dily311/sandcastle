//! 대화별 프로필 (5-P-12): 이야기가 바꾼 캐릭터·페르소나의 "지금 상태"를 대화마다 남긴다.
//!
//! - 저장: 대화 meta `memoryProfile = { character, persona, updatedAt }`. 원본 설명은 그대로 두고, 비우면 원본으로 돌아간다.
//! - 갱신: 따로 부르지 않는다. 요약(간단)·조각 요약(고급) 요청에 지시와 [Current profiles]를 붙여 같은 호출에서 받는다.
//!   간단 요약은 글이라 `<character_profile>` 태그로, 고급은 구조화 결과의 `characterProfile`·`personaProfile`로.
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
const OUTPUT_TAGS: &str = "Output: after the summary, put each rewritten profile inside <character_profile>…</character_profile> or <persona_profile>…</persona_profile>. Leave a tag out when that profile did not change.";
const OUTPUT_JSON: &str = "Output: put each rewritten profile in `characterProfile` or `personaProfile`. Use null when that profile did not change.";

/// 대화에 남은 프로필 (빈 글은 없는 것)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profiles {
    pub character: Option<String>,
    pub persona: Option<String>,
}

impl Profiles {
    pub fn is_empty(&self) -> bool {
        self.character.is_none() && self.persona.is_none()
    }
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
    Some(build_request(&ctx, &saved, preset, format))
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

pub fn build_request(ctx: &ChatContext, saved: &Profiles, preset: &PresetPrompts, format: OutputFormat) -> ProfileRequest {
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
        .replace(
            "{{profile_output}}",
            match format {
                OutputFormat::Tags => OUTPUT_TAGS,
                OutputFormat::Json => OUTPUT_JSON,
            },
        );
    let current = format!(
        "[Current profiles]\n<{TAG_CHARACTER} name=\"{char_name}\">\n{}\n</{TAG_CHARACTER}>\n<{TAG_PERSONA} name=\"{user_name}\">\n{}\n</{TAG_PERSONA}>",
        if character.is_empty() { "(empty)" } else { &character },
        if persona.is_empty() { "(empty)" } else { &persona },
    );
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
    (
        rest.trim().to_string(),
        Profiles {
            character: clean(character),
            persona: clean(persona),
        },
    )
}

/// 고급 조각 요약 결과에서 프로필 칸을 읽는다
pub fn from_json(value: &Value) -> Profiles {
    let clean = |k: &str| text_of(value.get(k)).filter(|s| s != "(empty)");
    Profiles {
        character: clean("characterProfile"),
        persona: clean("personaProfile"),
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
    p.insert("updatedAt".into(), json!(chrono::Utc::now().timestamp_millis()));
    crate::db::chat_ui::patch_conversation_meta(db, conversation_id, &json!({ META_KEY: Value::Object(p) })).await?;
    Ok(true)
}

/// 보낼 때: 남은 프로필을 컨텍스트에 넣는다. `replace`면 원본 설명 자리에, 아니면 대화 기록 바로 앞 블록으로
pub fn apply_to_context(ctx: &mut ChatContext, saved: &Profiles, replace: bool, preset: &PresetPrompts) {
    if saved.is_empty() {
        return;
    }
    if replace {
        if let Some(c) = &saved.character {
            ctx.character_info = Some(c.clone());
        }
        if let Some(p) = &saved.persona {
            ctx.persona_info = p.clone();
        }
        return;
    }
    let mut block = app_prompts::memory_profile_header(preset);
    if let Some(c) = &saved.character {
        block.push_str(&format!(
            "\n<character name=\"{}\">\n{c}\n</character>",
            ctx.char_name.clone().unwrap_or_default()
        ));
    }
    if let Some(p) = &saved.persona {
        block.push_str(&format!("\n<persona name=\"{}\">\n{p}\n</persona>", ctx.user_name.clone().unwrap_or_default()));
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
                persona: Some("Min is tired.".into())
            }
        );
        let meta = json!({ "memoryProfile": { "character": "Knight", "persona": "" } });
        assert_eq!(
            from_meta(Some(&meta)),
            Profiles {
                character: Some("Knight".into()),
                persona: None
            }
        );
    }

    #[test]
    fn block_goes_after_static_memory_or_replaces_descriptions() {
        let saved = Profiles {
            character: Some("Now a knight.".into()),
            persona: None,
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
        };
        let r = build_request(&ctx, &saved, &PresetPrompts::default(), OutputFormat::Json);
        assert!(r.current.contains("Aria is a knight."));
        assert!(r.current.contains("Min is a traveler."));
        assert!(r.instruction.contains("of Aria and Min") && r.instruction.contains("characterProfile"));
        assert!(!r.instruction.contains("{{"));
    }
}
