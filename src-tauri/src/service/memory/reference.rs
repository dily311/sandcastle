//! 요약·기억 추출 요청에 함께 보내는 참고 자료 (설정 > 메모리 > 함께 보낼 자료).
//!
//! 캐릭터 설명·페르소나 설명·월드인포를 보내면 모델이 이름·관계·배경을 알아서, 이미 정해진 설정을 기억으로 다시 적지 않는다.
//! 입력 토큰이 늘어나므로 각각 기본 꺼짐. 월드인포는 상시 항목 + 요약할 글에서 키워드가 맞은 항목만 보낸다.
use std::sync::{LazyLock, RwLock};

use sqlx::SqlitePool;

use crate::{
    models::{ai_service::ContextRequest, settings::MemorySetting},
    service::{
        app_prompts::{self, PresetPrompts},
        chat::context_manager::ContextManager,
        prompt::prompt_manager::{apply_context_macros, world_info_for_text},
    },
};

/// 월드인포에 쓸 토큰 상한 (요약 요청이 너무 커지지 않게)
const WORLD_INFO_BUDGET: usize = 2000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReferenceOptions {
    pub character: bool,
    pub persona: bool,
    pub world_info: bool,
    /// 대화별 프로필 고쳐 쓰기 (5-P-12). 켜면 캐릭터·페르소나는 참고 자료 대신 [Current profiles]로 간다
    pub profile: bool,
    /// 챕터 자동 나누기 (M53)
    pub chapters: bool,
    /// 관계도 스냅샷 (M60)
    pub relations: bool,
    /// 요약·기억 추출 호출의 출력 토큰 상한 (0이면 기본)
    pub output_tokens: u32,
}

/// 요약·기억 추출 출력 토큰 상한 기본값과 범위
pub const DEFAULT_OUTPUT_TOKENS: u32 = 3000;
pub const MIN_OUTPUT_TOKENS: u32 = 500;
pub const MAX_OUTPUT_TOKENS: u32 = 32_000;

/// 요약·기억 추출 호출 한 번의 출력 토큰 상한 (설정, 범위 안으로)
pub fn output_tokens() -> u32 {
    match options().output_tokens {
        0 => DEFAULT_OUTPUT_TOKENS,
        t => t.clamp(MIN_OUTPUT_TOKENS, MAX_OUTPUT_TOKENS),
    }
}

impl ReferenceOptions {
    pub fn of(cfg: &MemorySetting) -> Self {
        Self {
            character: cfg.summary_send_character,
            persona: cfg.summary_send_persona,
            world_info: cfg.summary_send_world_info,
            profile: cfg.profile_update,
            chapters: cfg.auto_chapters,
            relations: cfg.relation_snapshots,
            output_tokens: cfg.summary_output_tokens,
        }
    }
    fn any(&self) -> bool {
        self.sends_character() || self.sends_persona() || self.world_info
    }
    /// 프로필을 고쳐 쓰는 중이면 지금 프로필이 따로 가므로 원본은 보내지 않는다
    fn sends_character(&self) -> bool {
        self.character && !self.profile
    }
    fn sends_persona(&self) -> bool {
        self.persona && !self.profile
    }
}

static OPTIONS: LazyLock<RwLock<ReferenceOptions>> = LazyLock::new(Default::default);

/// 설정을 불러오거나 저장할 때 넣는다
pub fn set_options(cfg: &MemorySetting) {
    if let Ok(mut cur) = OPTIONS.write() {
        *cur = ReferenceOptions::of(cfg);
    }
}

pub fn options() -> ReferenceOptions {
    OPTIONS.read().map(|o| *o).unwrap_or_default()
}

/// 참고 자료 블록 (머리말 + 켠 항목). 켠 것이 없거나 내용이 비면 None. 불러오지 못하면 보내지 않고 None
pub async fn build(db: &SqlitePool, conversation_id: &str, character_id: &str, persona_id: &str, scan_text: &str, preset: &PresetPrompts) -> Option<String> {
    build_with(db, conversation_id, character_id, persona_id, scan_text, preset, options()).await
}

pub async fn build_with(
    db: &SqlitePool,
    conversation_id: &str,
    character_id: &str,
    persona_id: &str,
    scan_text: &str,
    preset: &PresetPrompts,
    opts: ReferenceOptions,
) -> Option<String> {
    if !opts.any() {
        return None;
    }
    let ctx = ContextManager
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
        .ok()?;
    let mut parts: Vec<String> = vec![];
    if opts.sends_character() {
        let desc = apply_context_macros(&ctx, ctx.character_info.as_deref().unwrap_or_default());
        if !desc.trim().is_empty() {
            parts.push(format!(
                "<character name=\"{}\">\n{}\n</character>",
                ctx.char_name.clone().unwrap_or_default(),
                desc.trim()
            ));
        }
    }
    if opts.sends_persona() {
        let desc = apply_context_macros(&ctx, &ctx.persona_info);
        if !desc.trim().is_empty() {
            parts.push(format!(
                "<persona name=\"{}\">\n{}\n</persona>",
                ctx.user_name.clone().unwrap_or_default(),
                desc.trim()
            ));
        }
    }
    if opts.world_info {
        let entries = world_info_for_text(&ctx, scan_text, WORLD_INFO_BUDGET);
        if !entries.is_empty() {
            parts.push(format!("<world_info>\n{}\n</world_info>", entries.join("\n\n")));
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("{}\n{}", app_prompts::memory_reference_header(preset), parts.join("\n")))
}
