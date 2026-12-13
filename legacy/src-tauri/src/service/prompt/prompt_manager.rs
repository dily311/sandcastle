//! 프롬프트 조립기.
//!
//! 입력: ChatContext(규칙·캐릭터·페르소나·월드인포·대화기록) + 사용자 메시지 + 프리셋
//! 출력: 공급자와 무관한 PromptMessage (역할이 붙은 메시지 목록 + 생성 옵션)
//!
//! ## 조립 순서
//! 1. 앱 고정 규칙(`system_rules`) — 항상 맨 앞. 프리셋/게임이 바꿀 수 없다 (ADR-003)
//! 2. 프리셋의 relative 블록을 sort_order 순으로 배치
//!    - 마커 블록(identifier)은 컨텍스트 값으로 채운다: charDescription, personaDescription,
//!      dialogueExamples, worldInfo(Before/After), chatHistory
//!    - 그 외 블록은 content를 매크로 치환해 그대로 넣는다
//! 3. chatHistory 위치에 기억 블록(`memory_blocks`: 요약·정적 기억·줄거리) → 대화 기록 + 이번 사용자 메시지, 그 사이에 in_chat 블록을 depth만큼 앞에 끼움
//!
//! ## 토큰 예산
//! `context_limit - max_tokens(응답 몫)`을 넘지 않도록
//! 1. 고정 부분(규칙, 블록, 설명, 사용자 메시지)을 먼저 잡고 — 이것만으로 넘치면 오류
//! 2. 남은 예산의 `world_info_ratio`만큼 월드인포 (상시 항목 → 우선순위 순)
//! 3. 나머지를 최근 대화부터 채운다
//!
//! 컨텍스트 크기와 월드인포 비율은 프리셋 값이 우선이고, 없으면 아래 기본값이다.
//! 대화 기록은 DB에서 넉넉히(HISTORY_FETCH_LIMIT) 읽어 오고, 실제로 들어갈 양은 여기서 토큰으로 정한다.
use serde_json::Value;

use crate::{
    db::{self, conn::DbPool},
    error::{AppError, ErrorCode, Result},
    models::{
        ai_service::{
            ChatContext, ChatOptions, GenerationType, PromptBlocks, PromptMessage, PromptMessageItem, PromptPresets, PromptRequest, PromptRole, PromptSource,
            WorldInfoHit,
        },
        conversation::WorldInfoEntry,
    },
    service::prompt::token::{count_message_tokens, count_tokens},
};

/// 월드인포 키워드를 찾을 최근 대화 수 (기본값)
const WORLD_INFO_SCAN_DEPTH: usize = 2;

static WI_SCAN_DEPTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(WORLD_INFO_SCAN_DEPTH);
static WI_MAX_DEPTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 앱 설정에서 월드인포 스캔 깊이·재귀 최대 깊이를 반영한다
pub fn set_world_info_config(scan_depth: u32, max_recursion_depth: u32) {
    WI_SCAN_DEPTH.store(scan_depth.clamp(1, 200) as usize, std::sync::atomic::Ordering::Relaxed);
    WI_MAX_DEPTH.store(max_recursion_depth.clamp(0, 10) as usize, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Default, Clone)]
struct PhoneClockConfig {
    enabled: bool,
    date: String,
    time: String,
}

static PHONE_CLOCK: std::sync::OnceLock<std::sync::RwLock<PhoneClockConfig>> = std::sync::OnceLock::new();

/// 폰 설정에서 사용자 지정 날짜·시간을 반영한다 (프롬프트 {{phone_date}}, {{phone_time}}, {{phone_datetime}} 매크로용)
pub fn set_phone_clock(enabled: bool, date: String, time: String) {
    let lock = PHONE_CLOCK.get_or_init(|| std::sync::RwLock::new(PhoneClockConfig::default()));
    if let Ok(mut g) = lock.write() {
        g.enabled = enabled;
        g.date = date;
        g.time = time;
    }
}

/// 폰 시각이 사용자 지정 값으로 고정되어 있는지 (꺼져 있으면 시스템 현재 시각을 써서 매 분 바뀐다)
pub fn is_phone_clock_fixed() -> bool {
    PHONE_CLOCK
        .get()
        .and_then(|l| l.read().ok())
        .is_some_and(|g| g.enabled && !g.time.trim().is_empty())
}

/// 지금 앱 전체 폰 시각 "YYYY-MM-DD HH:MM"
pub fn current_phone_datetime() -> String {
    current_phone_clock().2
}

pub(crate) fn current_phone_clock() -> (String, String, String) {
    let now = chrono::Local::now();
    let sys_date = now.format("%Y-%m-%d").to_string();
    let sys_time = now.format("%H:%M").to_string();
    let cfg = PHONE_CLOCK.get().and_then(|l| l.read().ok()).map(|g| g.clone()).unwrap_or_default();
    let date = if cfg.enabled && !cfg.date.trim().is_empty() {
        cfg.date.trim().to_string()
    } else {
        sys_date
    };
    let time = if cfg.enabled && !cfg.time.trim().is_empty() {
        cfg.time.trim().to_string()
    } else {
        sys_time
    };
    let datetime = format!("{date} {time}");
    (date, time, datetime)
}

/// 프리셋에 컨텍스트 크기가 없을 때
pub const DEFAULT_CONTEXT_LIMIT: u32 = 8192;
/// 프리셋에 월드인포 비율이 없을 때 (남은 예산 중 월드인포 몫)
pub const DEFAULT_WORLD_INFO_RATIO: f32 = 0.5;
/// 프롬프트를 만들 때 DB에서 읽어 올 최근 메시지 수 상한. 실제로 들어가는 양은 토큰 예산이 정한다.
pub const HISTORY_FETCH_LIMIT: i64 = 500;
/// 대화 기록이 예산을 넘을 때 자르는 단위: 예산의 1/이만큼 (한 줄씩 밀어내지 않고 크게 한 번에 잘라 대화 기록의 시작을 오래 그대로 둔다)
const HISTORY_TRIM_STEPS: usize = 8;

/// 예산 안에 남길 대화 기록의 시작 자리 (`tokens`: 오래된 것부터 메시지별 토큰).
/// 맞추려면 앞에서 최소 `c_min`개를 빼야 할 때, 맨 앞부터 센 누적 토큰이 `step`의 배수를 처음 넘는 자리에서 자른다.
/// 그 자리는 앞쪽 메시지가 그대로인 한 턴마다 같아서, 새 메시지가 `step`만큼 쌓일 때까지 시작이 바뀌지 않는다(프롬프트 캐시 유지).
/// 대가로 예산보다 최대 `step`만큼 덜 채운다
pub(crate) fn history_keep_from(tokens: &[usize], budget: usize, step: usize) -> usize {
    let total: usize = tokens.iter().sum();
    if total <= budget {
        return 0;
    }
    let mut cum = Vec::with_capacity(tokens.len() + 1);
    cum.push(0usize);
    for t in tokens {
        cum.push(cum.last().copied().unwrap_or(0) + t);
    }
    let n = tokens.len();
    let c_min = (0..=n).find(|&c| total - cum[c] <= budget).unwrap_or(n);
    let step = step.max(1);
    let target = cum[c_min].div_ceil(step) * step;
    let c = (c_min..=n).find(|&c| cum[c] >= target).unwrap_or(n);
    // 크게 자르면 하나도 안 남는데 최소로 자르면 남는다면 최소로
    if c == n && c_min < n {
        c_min
    } else {
        c
    }
}

/// DB에서 불러온 프리셋 + 블록
#[derive(Debug, Clone)]
pub struct LoadedPreset {
    pub preset: PromptPresets,
    pub blocks: Vec<PromptBlocks>,
}

pub struct PromptManager;

impl PromptManager {
    /// 프리셋 로드. id가 없거나 DB에 없으면 None (기본 배치 사용)
    pub async fn load_preset(db: &DbPool, preset_id: Option<&str>) -> Result<Option<LoadedPreset>> {
        let Some(id) = preset_id.filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let preset = match db::ai_service::get_prompt_preset(db, id).await {
            Ok(p) => p,
            Err(sqlx::Error::RowNotFound) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let blocks = db::ai_service::get_prompt_blocks_by_preset(db, id).await?;
        Ok(Some(LoadedPreset { preset, blocks }))
    }

    /// 프리셋을 DB에서 불러와 조립
    pub async fn build_with_db(&self, db: &DbPool, request: PromptRequest) -> Result<PromptMessage> {
        let preset = Self::load_preset(db, request.preset_id.as_deref()).await?;
        self.build(request, preset.as_ref())
    }

    /// 순수 조립 (DB 접근 없음)
    pub fn build(&self, request: PromptRequest, preset: Option<&LoadedPreset>) -> Result<PromptMessage> {
        let ctx = &request.context;
        let macros = Macros::from_context(ctx);
        let options = preset.map(|p| chat_options_from(&p.preset)).unwrap_or_default();

        // ---- 배치 결정
        let (mut layout, in_chat) = match preset {
            Some(p) if !p.blocks.is_empty() => layout_from_preset(p, request.generation_type, &macros, ctx.main_prompt.as_deref()),
            _ => (default_layout(&macros, ctx.main_prompt.as_deref()), vec![]),
        };
        if !layout.iter().any(|s| {
            matches!(
                s,
                Slot::Section {
                    section: Section::ChatHistory,
                    ..
                }
            )
        }) {
            layout.push(Slot::Section {
                section: Section::ChatHistory,
                role: PromptRole::User,
                label: None,
            });
        }

        // ---- 고정 내용
        // 유틸 지시문(자동 그림·다인봇·변수)은 프리셋 블록의 매크로 자리에만 — 단, 캐릭터 에셋(chat_images)은
        // 프리셋에 {{img_inprompt}}/{{img_keys}} 자리가 없을 때 캐릭터 설명(charDescription) 바로 뒤에 자동 주입한다.
        let rules = macros.apply(ctx.system_rules.join("\n").trim());
        let dynamic_rules = macros.apply(ctx.dynamic_rules.join("\n\n").trim());
        let mut auto_chat_images = if !uses_image_macro(ctx, preset, request.generation_type) {
            macros.value("img_inprompt").filter(|s| !s.trim().is_empty()).map(str::to_string)
        } else {
            None
        };
        let sections = SectionValues {
            char_description: ctx.character_info.as_deref().map(|s| macros.apply(s)),
            persona_description: Some(macros.apply(&ctx.persona_info)),
            dialogue_examples: ctx.example_dialogue.as_deref().map(|s| macros.apply(s)),
        };
        let user_message = request.user_message.trim().to_string();
        // 기억 블록: 대화 기록 바로 앞 (앞부분 프롬프트 캐시를 깨지 않게 — 줄거리·요약은 자주 바뀜)
        let memory_blocks: Vec<Line> = ctx
            .memory_blocks
            .iter()
            .map(|(kind, text)| (kind, macros.apply(text.trim())))
            .filter(|(_, t)| !t.is_empty())
            .map(|(kind, t)| (PromptRole::System, t, vec![], Some(PromptSource::of(kind))))
            .collect();

        // ---- 예산 (프리셋에 컨텍스트 크기가 있으면 그 값이 우선)
        let context_limit = preset.and_then(|p| context_limit_from(&p.preset)).unwrap_or(request.context_limit);
        let budget = if context_limit == 0 {
            usize::MAX
        } else {
            (context_limit as usize).saturating_sub(options.max_tokens.unwrap_or(0) as usize)
        };

        let auto_chat_images_tokens = auto_chat_images.as_deref().map(token_if).unwrap_or(0);
        let mut static_fixed = token_if(&rules) + auto_chat_images_tokens;
        let mut seen_chat_slot = false;
        let mut layout_tokens = 0usize;
        for slot in &layout {
            let t = match slot {
                Slot::Text { content, .. } => token_if(content),
                Slot::Section { section, label, .. } => {
                    if *section == Section::ChatHistory {
                        seen_chat_slot = true;
                    }
                    sections.get(*section).map(|v| token_if(&with_label(label.as_deref(), v))).unwrap_or(0)
                }
            };
            layout_tokens += t;
            if !seen_chat_slot {
                static_fixed += t;
            }
        }
        let in_chat_tokens: usize = in_chat.iter().map(|b| token_if(&b.content)).sum();
        let fixed = token_if(&rules)
            + auto_chat_images_tokens
            + token_if(&dynamic_rules)
            + token_if(&user_message)
            + memory_blocks.iter().map(|l| token_if(&l.1)).sum::<usize>()
            + layout_tokens
            + in_chat_tokens;

        if fixed > budget {
            return Err(AppError::Validation {
                code: ErrorCode::AiContextOverflow,
                message: format!(
                    "고정 프롬프트({fixed} 토큰)가 사용 가능한 컨텍스트({budget} 토큰)를 넘습니다. 컨텍스트 크기를 늘리거나 응답 길이를 줄여 주세요"
                ),
                details: Some(serde_json::json!({ "fixedTokens": fixed, "budget": budget })),
            });
        }
        let remaining = budget - fixed;

        // ---- 월드인포 (상시 항목은 고정 앞부분에, 키워드/재귀 동적 항목은 캐시 보호를 위해 worldInfoAfter 또는 대화 뒤 동적 꼬리에 배치)
        // 매 턴 길이가 변하는 요소(dynamic_rules·user_message·memory_blocks·chatHistory 뒤 블록·in_chat)가
        // 월드인포 예산 경계를 흔들어 상시 월드인포가 들락날락하지 않도록 정적 앞부분 기준으로 예산을 산정한다.
        let ratio = preset
            .and_then(|p| world_info_ratio_from(&p.preset))
            .unwrap_or(request.world_info_ratio)
            .clamp(0.0, 1.0) as f64;
        let wi_budget = if budget == usize::MAX {
            usize::MAX
        } else {
            let static_remaining = budget.saturating_sub(static_fixed);
            ((static_remaining as f64 * ratio) as usize).min(remaining)
        };
        let selected_wi = select_world_info(ctx, &user_message, wi_budget, &macros);
        let mut const_wi_texts = Vec::new();
        let mut const_wi_hits = Vec::new();
        let mut dyn_wi_texts = Vec::new();
        let mut dyn_wi_hits = Vec::new();
        for (text, hit) in selected_wi {
            if hit.reason == "constant" {
                const_wi_texts.push(text);
                const_wi_hits.push(hit);
            } else {
                dyn_wi_texts.push(text);
                dyn_wi_hits.push(hit);
            }
        }
        let wi_before_idx = layout.iter().position(|s| {
            matches!(
                s,
                Slot::Section {
                    section: Section::WorldInfo | Section::WorldInfoBefore,
                    ..
                }
            )
        });
        let wi_after_idx = layout.iter().position(|s| {
            matches!(
                s,
                Slot::Section {
                    section: Section::WorldInfoAfter,
                    ..
                }
            )
        });
        let chat_idx = layout.iter().position(|s| {
            matches!(
                s,
                Slot::Section {
                    section: Section::ChatHistory,
                    ..
                }
            )
        });
        let wi_before_is_after_chat = matches!((wi_before_idx, chat_idx), (Some(w), Some(c)) if w > c);
        // 동적 월드인포 배치:
        // 1) 프리셋에 worldInfoAfter 슬롯이 있으면 그 자리에 (대화 앞이든 뒤든 프리셋이 정한 대로)
        // 2) worldInfo/worldInfoBefore 자체가 chatHistory 뒤에 있으면 그 자리에 합쳐서
        // 3) 그 외(기본 배치·worldInfoBefore가 chatHistory 앞)에는 앞부분 캐시 보호를 위해 대화 뒤 동적 꼬리에
        let dyn_wi_in_after_slot = wi_after_idx.is_some();
        let dyn_wi_merged_into_before = !dyn_wi_in_after_slot && wi_before_is_after_chat;
        let dyn_wi_in_tail = !dyn_wi_in_after_slot && !dyn_wi_merged_into_before;
        if dyn_wi_merged_into_before {
            const_wi_texts.extend(std::mem::take(&mut dyn_wi_texts));
            const_wi_hits.extend(std::mem::take(&mut dyn_wi_hits));
        }
        let wi_before_label = wi_before_idx.and_then(|i| match &layout[i] {
            Slot::Section { label, .. } => label.clone(),
            _ => None,
        });
        let wi_after_label = wi_after_idx.and_then(|i| match &layout[i] {
            Slot::Section { label, .. } => label.clone(),
            _ => None,
        });
        let const_wi_source = PromptSource {
            entries: const_wi_hits,
            ..PromptSource::of("world_info")
        };
        let dyn_wi_source = PromptSource {
            entries: dyn_wi_hits,
            ..if dyn_wi_in_tail {
                PromptSource::named("world_info", "dynamic")
            } else {
                PromptSource::of("world_info")
            }
        };
        let const_wi_text = (!const_wi_texts.is_empty()).then(|| with_label(wi_before_label.as_deref(), &const_wi_texts.join("\n")));
        let dyn_wi_label = if dyn_wi_in_after_slot {
            wi_after_label.as_deref()
        } else {
            wi_before_label.as_deref()
        };
        let dyn_wi_text = (!dyn_wi_texts.is_empty()).then(|| with_label(dyn_wi_label, &dyn_wi_texts.join("\n")));
        let wi_used = const_wi_text.as_deref().map(token_if).unwrap_or(0) + dyn_wi_text.as_deref().map(token_if).unwrap_or(0);

        // ---- 대화 기록 (최근부터)
        let history_budget = remaining.saturating_sub(wi_used);
        let items: Vec<_> = ctx
            .history
            .iter()
            .filter(|item| !(item.content.trim().is_empty() && item.images.is_empty()))
            .collect();
        let tokens: Vec<usize> = items.iter().map(|item| count_message_tokens(&item.content)).collect();
        // 자르는 단위는 매 턴 같은 값(전체 예산)에서 — 매 턴 바뀌는 남은 예산으로 정하면 자르는 자리가 흔들린다.
        // 요약이 켜져 있으면 잘리는 건 아직 요약 안 된 메시지라 캐시보다 내용을 지킨다: 꼭 필요한 만큼만 (M79)
        let step = if budget == usize::MAX {
            usize::MAX
        } else if ctx.history_summarized {
            1
        } else {
            (budget / HISTORY_TRIM_STEPS).max(1)
        };
        let keep_from = history_keep_from(&tokens, history_budget, step);
        let mut history: Vec<Line> = items[keep_from..]
            .iter()
            .map(|item| {
                let source = item.source.clone().or_else(|| Some(PromptSource::of("chat")));
                (PromptRole::from_history(&item.role), item.content.clone(), item.images.clone(), source)
            })
            .collect();
        // Quiet(/gen) 지시는 월드인포 키워드 스캔·토큰 예산에는 포함하되, postHistory 등 모든 프리셋 블록 뒤 맨 끝에 둔다
        let quiet_tail = if request.generation_type == GenerationType::Quiet {
            (!user_message.is_empty() || !ctx.user_images.is_empty())
                .then(|| (PromptRole::User, user_message, ctx.user_images.clone(), Some(PromptSource::of("qr"))))
        } else {
            if !user_message.is_empty() || !ctx.user_images.is_empty() {
                history.push((PromptRole::User, user_message, ctx.user_images.clone(), Some(PromptSource::of("user_input"))));
            }
            None
        };

        // 대화 뒤 동적 꼬리 (동적 월드인포 + 동적 시스템 규칙)
        let mut tail_dynamic: Vec<Line> = vec![];
        if dyn_wi_in_tail {
            if let Some(wi) = &dyn_wi_text {
                tail_dynamic.push((PromptRole::System, wi.clone(), vec![], Some(dyn_wi_source.clone())));
            }
        }
        if !dynamic_rules.is_empty() {
            tail_dynamic.push((PromptRole::System, dynamic_rules, vec![], Some(PromptSource::of("dynamic_rules"))));
        }

        // ---- 조립
        let mut out: Vec<Line> = vec![];
        if !rules.is_empty() {
            out.push((PromptRole::System, rules, vec![], Some(PromptSource::of("system_rules"))));
        }
        let has_any_wi_slot = wi_before_idx.is_some() || wi_after_idx.is_some();
        if !has_any_wi_slot {
            if let Some(wi) = &const_wi_text {
                out.push((PromptRole::System, wi.clone(), vec![], Some(const_wi_source.clone())));
            }
        }

        let mut const_wi_placed = false;
        let mut dyn_wi_placed = false;
        let mut history_placed = false;
        for slot in layout {
            match slot {
                Slot::Text { role, content, source } => {
                    if !content.trim().is_empty() {
                        out.push((role, content, vec![], Some(source)));
                    }
                }
                Slot::Section {
                    section: Section::WorldInfo | Section::WorldInfoBefore,
                    role,
                    ..
                } => {
                    if !const_wi_placed {
                        if let Some(wi) = &const_wi_text {
                            out.push((role, wi.clone(), vec![], Some(const_wi_source.clone())));
                        }
                        const_wi_placed = true;
                    }
                }
                Slot::Section {
                    section: Section::WorldInfoAfter,
                    role,
                    ..
                } => {
                    // worldInfoBefore 없이 worldInfoAfter만 있는 프리셋이면 상시 항목도 여기에 둔다
                    if wi_before_idx.is_none() && !const_wi_placed {
                        if let Some(wi) = &const_wi_text {
                            out.push((role, wi.clone(), vec![], Some(const_wi_source.clone())));
                        }
                        const_wi_placed = true;
                    }
                    if dyn_wi_in_after_slot && !dyn_wi_placed {
                        if let Some(wi) = &dyn_wi_text {
                            out.push((role, wi.clone(), vec![], Some(dyn_wi_source.clone())));
                        }
                        dyn_wi_placed = true;
                    }
                }
                Slot::Section {
                    section: Section::ChatHistory, ..
                } => {
                    if !history_placed {
                        // charDescription 슬롯이 없는 프리셋이면 대화 기록 바로 앞에 자동 주입
                        if let Some(img_rule) = auto_chat_images.take() {
                            out.push((PromptRole::System, img_rule, vec![], Some(PromptSource::of("chat_images"))));
                        }
                        out.extend(memory_blocks.iter().cloned());
                        out.extend(interleave_in_chat(std::mem::take(&mut history), &in_chat, std::mem::take(&mut tail_dynamic)));
                        history_placed = true;
                    }
                }
                Slot::Section { section, role, label } => {
                    if let Some(v) = sections.get(section) {
                        out.push((role, with_label(label.as_deref(), v), vec![], Some(section.source())));
                    }
                    if section == Section::CharDescription {
                        if let Some(img_rule) = auto_chat_images.take() {
                            out.push((PromptRole::System, img_rule, vec![], Some(PromptSource::of("chat_images"))));
                        }
                    }
                }
            }
        }
        if !tail_dynamic.is_empty() {
            out.extend(tail_dynamic);
        }
        if let Some(tail) = quiet_tail {
            out.push(tail);
        }

        Ok(PromptMessage {
            chat_options: options,
            messages: out
                .into_iter()
                .map(|(role, content, images, source)| PromptMessageItem {
                    token: count_message_tokens(&content) as i64,
                    role,
                    content,
                    images,
                    source,
                })
                .collect(),
        })
    }
}

// =======================================
// 배치
// =======================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    CharDescription,
    PersonaDescription,
    DialogueExamples,
    WorldInfo,
    WorldInfoBefore,
    WorldInfoAfter,
    ChatHistory,
}

impl Section {
    fn from_identifier(id: &str) -> Option<Self> {
        match id.to_ascii_lowercase().replace('_', "").as_str() {
            "chardescription" => Some(Self::CharDescription),
            "personadescription" => Some(Self::PersonaDescription),
            "dialogueexamples" | "mesexamples" => Some(Self::DialogueExamples),
            "worldinfo" => Some(Self::WorldInfo),
            "worldinfobefore" => Some(Self::WorldInfoBefore),
            "worldinfoafter" => Some(Self::WorldInfoAfter),
            "chathistory" => Some(Self::ChatHistory),
            _ => None,
        }
    }

    fn source(self) -> PromptSource {
        PromptSource::of(match self {
            Self::CharDescription => "character",
            Self::PersonaDescription => "persona",
            Self::DialogueExamples => "examples",
            Self::WorldInfo | Self::WorldInfoBefore | Self::WorldInfoAfter => "world_info",
            Self::ChatHistory => "chat",
        })
    }
}

enum Slot {
    Text {
        role: PromptRole,
        content: String,
        source: PromptSource,
    },
    Section {
        section: Section,
        role: PromptRole,
        label: Option<String>,
    },
}

/// 대화 기록 사이에 끼우는 블록
struct InChat {
    depth: usize,
    role: PromptRole,
    content: String,
    name: String,
}

struct SectionValues {
    char_description: Option<String>,
    persona_description: Option<String>,
    dialogue_examples: Option<String>,
}

impl SectionValues {
    /// 고정 섹션의 내용 (비어 있으면 None). WorldInfo/ChatHistory는 예산 단계에서 따로 채움
    fn get(&self, section: Section) -> Option<&str> {
        let v = match section {
            Section::CharDescription => self.char_description.as_deref(),
            Section::PersonaDescription => self.persona_description.as_deref(),
            Section::DialogueExamples => self.dialogue_examples.as_deref(),
            Section::WorldInfo | Section::WorldInfoBefore | Section::WorldInfoAfter | Section::ChatHistory => None,
        };
        v.map(str::trim).filter(|s| !s.is_empty())
    }
}

/// 프리셋이 없을 때의 기본 배치 (캐시 보호: 정적 유틸은 chatHistory 앞, 동적 유틸 {{vars}}·{{phone_link}}는 chatHistory 뒤)
fn default_layout(macros: &Macros, main_override: Option<&str>) -> Vec<Slot> {
    let section = |section, label: &str| Slot::Section {
        section,
        role: PromptRole::System,
        label: Some(macros.apply(label)),
    };
    let mut out = vec![];
    if let Some(o) = main_override.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(Slot::Text {
            role: PromptRole::System,
            content: macros.apply(o),
            source: PromptSource::named("character", "system_prompt"),
        });
    }
    out.extend([
        section(Section::WorldInfoBefore, "[World Info]"),
        section(Section::CharDescription, "[Character: {{char}}]"),
        section(Section::PersonaDescription, "[User: {{user}}]"),
        section(Section::DialogueExamples, "[Example Dialogue]"),
    ]);
    // 정적 유틸 지시문 자리 (꺼진 기능은 빈 글이라 빠짐)
    out.extend(text_slots(PromptRole::System, DEFAULT_STATIC_UTILS_BLOCK, "유틸 지시문", macros));
    out.push(Slot::Section {
        section: Section::ChatHistory,
        role: PromptRole::User,
        label: None,
    });
    // 매 턴 변할 수 있는 동적 유틸 지시문({{vars}}·{{phone_link}})은 대화 기록 뒤에 두어 앞부분 캐시를 보호한다
    out.extend(text_slots(PromptRole::System, DEFAULT_DYNAMIC_UTILS_BLOCK, "동적 유틸 지시문", macros));
    out
}

/// 글 블록 하나. `{{phone_link}}` 자리가 있으면 그 글은 블록 바로 뒤에 따로 된 메시지로 둔다
/// (출처를 "폰"/"대화"로 보이고, 블록의 나머지와 섞이지 않게 — 5-H-2)
fn contains_image_macro(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("{{img_inprompt}}") || lower.contains("{{img_keys}}")
}

/// 프리셋·캐릭터·규칙 어딘가에 `{{img_inprompt}}` 또는 `{{img_keys}}` 자리가 이미 놓여 있는지
fn uses_image_macro(ctx: &ChatContext, preset: Option<&LoadedPreset>, generation_type: GenerationType) -> bool {
    if let Some(p) = preset.filter(|p| !p.blocks.is_empty()) {
        for b in p.blocks.iter().filter(|b| b.enabled && trigger_matches(&b.triggers_json, generation_type)) {
            let raw = match ctx.main_prompt.as_deref() {
                Some(o) if b.identifier.eq_ignore_ascii_case("main") => o,
                _ => b.content.as_str(),
            };
            if contains_image_macro(raw) {
                return true;
            }
        }
    } else if ctx.main_prompt.as_deref().is_some_and(contains_image_macro) {
        return true;
    }
    ctx.system_rules.iter().any(|r| contains_image_macro(r))
        || ctx.dynamic_rules.iter().any(|r| contains_image_macro(r))
        || ctx.character_info.as_deref().is_some_and(contains_image_macro)
        || contains_image_macro(&ctx.persona_info)
        || ctx.example_dialogue.as_deref().is_some_and(contains_image_macro)
}

fn text_slots(role: PromptRole, raw: &str, name: &str, macros: &Macros) -> Vec<Slot> {
    let preset = || PromptSource::named("preset", name);
    let Some(at) = raw.to_ascii_lowercase().find(PHONE_LINK_MACRO) else {
        return vec![Slot::Text {
            role,
            content: macros.apply(raw),
            source: preset(),
        }];
    };
    let rest = format!("{}{}", &raw[..at], &raw[at + PHONE_LINK_MACRO.len()..]);
    let mut out = text_slots(role, &rest, name, macros);
    if let Some(link) = &macros.phone_link {
        out.push(Slot::Text {
            role,
            content: link.text.clone(),
            source: PromptSource::named("phone_link", link.from.clone()),
        });
    }
    out
}

fn layout_from_preset(preset: &LoadedPreset, generation_type: GenerationType, macros: &Macros, main_override: Option<&str>) -> (Vec<Slot>, Vec<InChat>) {
    let mut blocks: Vec<&PromptBlocks> = preset
        .blocks
        .iter()
        .filter(|b| b.enabled && trigger_matches(&b.triggers_json, generation_type))
        .collect();
    blocks.sort_by_key(|b| b.sort_order);

    let mut layout = vec![];
    let mut in_chat = vec![];
    let mut main_override_used = false;
    for b in blocks {
        let role = PromptRole::from_history(&b.role);
        let block_name = if b.name.trim().is_empty() { b.identifier.clone() } else { b.name.clone() };
        if b.position == "in_chat" {
            let raw = match main_override {
                Some(o) if b.identifier.eq_ignore_ascii_case("main") => {
                    main_override_used = true;
                    o
                }
                _ => b.content.as_str(),
            };
            let content = macros.apply(raw);
            if !content.trim().is_empty() {
                in_chat.push(InChat {
                    depth: b.depth.max(0) as usize,
                    role,
                    content,
                    name: block_name,
                });
            }
            continue;
        }
        match Section::from_identifier(&b.identifier) {
            Some(section) => layout.push(Slot::Section { section, role, label: None }),
            None => {
                // 캐릭터가 시스템 프롬프트를 덮어쓰면 main 블록 내용 대신 씀 (SillyTavern과 같은 동작)
                let content = match main_override {
                    Some(o) if b.identifier.eq_ignore_ascii_case("main") => {
                        main_override_used = true;
                        o
                    }
                    _ => b.content.as_str(),
                };
                layout.extend(text_slots(role, content, &block_name, macros))
            }
        }
    }
    // 프리셋에 활성 main 블록이 없더라도 캐릭터의 system_prompt_override가 누락되지 않도록 정적 앞부분 맨 앞에 주입한다
    if !main_override_used {
        if let Some(o) = main_override.map(str::trim).filter(|s| !s.is_empty()) {
            layout.insert(
                0,
                Slot::Text {
                    role: PromptRole::System,
                    content: macros.apply(o),
                    source: PromptSource::named("character", "system_prompt"),
                },
            );
        }
    }
    (layout, in_chat)
}

/// triggers_json이 비었거나 배열이 아니면 모든 생성에서 사용
fn trigger_matches(triggers: &Value, generation_type: GenerationType) -> bool {
    match triggers.as_array() {
        Some(arr) if !arr.is_empty() => arr.iter().any(|t| t.as_str() == Some(generation_type.as_str())),
        _ => true,
    }
}

/// in_chat 블록을 "끝에서 depth번째 메시지 앞"에 끼운다. depth 0 = 맨 끝.
/// 같은 위치의 블록은 프리셋 순서를 유지한다.
/// 프롬프트 한 줄: 역할, 내용, 붙인 이미지, 출처
type Line = (PromptRole, String, Vec<String>, Option<PromptSource>);

fn interleave_in_chat(chat: Vec<Line>, in_chat: &[InChat], tail_dynamic: Vec<Line>) -> Vec<Line> {
    let n = chat.len();
    let at = |pos: usize| {
        in_chat
            .iter()
            .filter(move |b| n - b.depth.min(n) == pos)
            .map(|b| (b.role, b.content.clone(), vec![], Some(PromptSource::named("preset", &b.name))))
    };
    let mut out = Vec::with_capacity(n + in_chat.len() + tail_dynamic.len());
    for (i, msg) in chat.into_iter().enumerate() {
        out.extend(at(i));
        out.push(msg);
    }
    out.extend(tail_dynamic);
    out.extend(at(n));
    out
}

// =======================================
// 월드인포
// =======================================

fn select_world_info(ctx: &ChatContext, user_message: &str, budget: usize, macros: &Macros) -> Vec<(String, WorldInfoHit)> {
    let scan_depth = WI_SCAN_DEPTH.load(std::sync::atomic::Ordering::Relaxed);
    let max_depth = WI_MAX_DEPTH.load(std::sync::atomic::Ordering::Relaxed);
    select_world_info_with(ctx, user_message, budget, macros, scan_depth, max_depth)
}

/// 요약·기억 추출에 함께 보낼 월드인포: 상시 항목 + `scan` 글에서 키워드가 맞은 항목 (매크로 적용, 예산 안에서)
pub(crate) fn world_info_for_text(ctx: &ChatContext, scan: &str, budget: usize) -> Vec<String> {
    let macros = Macros::from_context(ctx);
    let max_depth = WI_MAX_DEPTH.load(std::sync::atomic::Ordering::Relaxed);
    select_world_info_with(ctx, scan, budget, &macros, 0, max_depth)
        .into_iter()
        .map(|(c, _)| c)
        .collect()
}

/// {{char}}·{{user}} 같은 매크로를 이 대화 기준으로 바꾼다 (프롬프트 밖에서 캐릭터·페르소나 글을 보낼 때)
pub(crate) fn apply_context_macros(ctx: &ChatContext, text: &str) -> String {
    Macros::from_context(ctx).apply(text)
}

/// 켤 항목의 (글, 켜진 이유). 예산을 넘는 항목은 건너뛴다
fn select_world_info_with(
    ctx: &ChatContext,
    user_message: &str,
    budget: usize,
    macros: &Macros,
    scan_depth: usize,
    max_depth: usize,
) -> Vec<(String, WorldInfoHit)> {
    if budget == 0 || ctx.world_info.is_empty() {
        return vec![];
    }
    let mut scan = user_message.to_lowercase();
    for item in ctx.history.iter().rev().take(scan_depth) {
        scan.push('\n');
        scan.push_str(&item.content.to_lowercase());
    }
    // 페르소나 설명도 키워드를 찾는 글에 (사용자 보고 버그: 페르소나에 적은 이름·장소가 로어북을 켜지 않았음)
    if !ctx.persona_info.trim().is_empty() {
        scan.push('\n');
        scan.push_str(&macros.apply(&ctx.persona_info).to_lowercase());
    }

    // 중복 id 제거된 유효 항목 목록
    let mut seen_ids = std::collections::HashSet::new();
    let candidates: Vec<(usize, &WorldInfoEntry)> = ctx
        .world_info
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enabled && !e.content.trim().is_empty())
        .filter(|(_, e)| seen_ids.insert(e.id.clone()))
        .collect();

    let mut active_indices = std::collections::HashSet::new();
    // (원래 순서, 항목, 이유, 맞은 키)
    let mut active: Vec<(usize, &WorldInfoEntry, &'static str, Option<String>)> = Vec::new();
    let mut newly_added: Vec<&WorldInfoEntry> = Vec::new();

    // 1차 스캔: 상시 항목 + 대화/사용자 메시지 키워드 매칭
    for &(idx, e) in &candidates {
        if e.constant {
            active_indices.insert(idx);
            active.push((idx, e, "constant", None));
        } else if let Some(key) = world_info_match(e, &scan) {
            active_indices.insert(idx);
            active.push((idx, e, "keyword", Some(key)));
            newly_added.push(e);
        }
    }

    // 재귀 스캔 (max_depth > 0): 방금 발동된 항목의 내용에서 다른 항목의 키워드를 연쇄 탐색
    for _ in 0..max_depth {
        if newly_added.is_empty() {
            break;
        }
        let mut rec_scan = String::new();
        for e in &newly_added {
            rec_scan.push('\n');
            rec_scan.push_str(&e.content.to_lowercase());
        }
        newly_added.clear();
        for &(idx, e) in &candidates {
            if active_indices.contains(&idx) {
                continue;
            }
            if let Some(key) = world_info_match(e, &rec_scan) {
                active_indices.insert(idx);
                active.push((idx, e, "recursive", Some(key)));
                newly_added.push(e);
            }
        }
    }

    // 상시 항목 먼저, 그다음 우선순위 높은 순, 같으면 로어북·항목 id 순 — 불러온 순서(DB가 돌려준 순서)에 기대지 않아야
    // 같은 항목들이 매 턴 같은 순서로 들어가 프롬프트 캐시가 깨지지 않는다
    active.sort_by(|(_, a, ..), (_, b, ..)| {
        b.constant
            .cmp(&a.constant)
            .then(b.priority.cmp(&a.priority))
            .then_with(|| a.book_id.cmp(&b.book_id))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut used = crate::service::prompt::token::MESSAGE_OVERHEAD;
    let mut out = vec![];
    for (_, e, reason, key) in active {
        let content = macros.apply(e.content.trim());
        let t = count_tokens(&content) + 1;
        if used.saturating_add(t) > budget {
            continue; // 큰 항목 하나 때문에 작은 항목까지 빠지지 않도록 건너뛰기만 함
        }
        used += t;
        let title = Some(e.comment.trim())
            .filter(|t| !t.is_empty())
            .or_else(|| e.keys.first().map(|k| k.trim()))
            .unwrap_or("")
            .to_string();
        out.push((
            content,
            WorldInfoHit {
                entry_id: e.id.clone(),
                book_id: e.book_id.clone(),
                title,
                reason: reason.to_string(),
                key,
            },
        ));
    }
    out
}

/// 맞은 첫 키워드 (보조 키가 있으면 그것도 맞아야 함). 안 맞으면 None
fn world_info_match(entry: &WorldInfoEntry, scan: &str) -> Option<String> {
    let first = |keys: &[String]| {
        keys.iter()
            .map(|k| k.trim())
            .find(|k| !k.is_empty() && scan.contains(&k.to_lowercase()))
            .map(str::to_string)
    };
    let key = first(&entry.keys)?;
    (entry.secondary_keys.is_empty() || first(&entry.secondary_keys).is_some()).then_some(key)
}

// =======================================
// 생성 옵션
// =======================================

/// 프리셋 설정 → ChatOptions. settings_json이 config_json보다 우선.
/// 네이티브 키와 SillyTavern 키를 모두 읽는다.
pub(crate) fn chat_options_from(preset: &PromptPresets) -> ChatOptions {
    let mut o = ChatOptions::default();
    for src in [Some(&preset.config_json), preset.settings_json.as_ref()].into_iter().flatten() {
        if let Some(v) = num(src, &["temperature", "temp_openai"]) {
            o.temperature = Some(v as f32);
        }
        if let Some(v) = num(src, &["max_tokens", "maxTokens", "openai_max_tokens", "max_response_length"]) {
            if v > 0.0 {
                o.max_tokens = Some(v as u32);
            }
        }
        if let Some(v) = num(src, &["top_p", "topP"]) {
            o.top_p = Some(v as f32);
        }
        if let Some(v) = num(src, &["top_k", "topK"]) {
            o.top_k = (v > 0.0).then_some(v as u32);
        }
        // "auto"·빈 값은 정하지 않음 (SillyTavern 프리셋의 "auto"도 여기로 들어옴)
        if let Some(v) = ["reasoning_effort", "reasoningEffort"].iter().find_map(|k| src.get(*k).and_then(Value::as_str)) {
            let v = v.trim();
            o.reasoning_effort = (!v.is_empty() && !v.eq_ignore_ascii_case("auto")).then(|| v.to_ascii_lowercase());
        }
        if let Some(v) = ["stream", "stream_openai", "streaming"]
            .iter()
            .find_map(|k| src.get(*k).and_then(Value::as_bool))
        {
            o.stream = v;
        }
    }
    o
}

/// 프리셋의 컨텍스트 크기 (settings_json 우선, 없으면 config_json)
pub(crate) fn context_limit_from(preset: &PromptPresets) -> Option<u32> {
    [preset.settings_json.as_ref(), Some(&preset.config_json)]
        .into_iter()
        .flatten()
        .find_map(|src| num(src, &["context_size", "contextSize", "openai_max_context"]))
        // 0은 "제한 없음"(프리셋 편집기의 안내와 같음), 음수는 무시
        .filter(|v| *v >= 0.0)
        .map(|v| v as u32)
}

/// 월드인포 비율 (0~1). SillyTavern의 world_info_budget처럼 퍼센트(1 초과)로 적힌 값은 100으로 나눈다.
pub(crate) fn world_info_ratio_from(preset: &PromptPresets) -> Option<f32> {
    [preset.settings_json.as_ref(), Some(&preset.config_json)]
        .into_iter()
        .flatten()
        .find_map(|src| num(src, &["world_info_ratio", "worldInfoRatio", "world_info_budget"]))
        .filter(|v| *v >= 0.0)
        .map(|v| if v > 1.0 { (v / 100.0).min(1.0) } else { v } as f32)
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(*k).and_then(Value::as_f64))
}

// =======================================
// 매크로
// =======================================

/// `{{getvar::이름}}`·`{{getglobalvar::이름}}` (SillyTavern과 같음, ADR-029). `raw`는 `{{ }}` 안의 글.
/// 변수 매크로가 아니면 None, 맞으면 값(없는 변수는 빈 글). 값은 컨텍스트 `extra_data`의
/// `variables`(이 대화)·`globalVariables`(전역)에서 — 글자가 아닌 값은 JSON 글로
pub fn var_macro(raw: &str, extra: &serde_json::Value) -> Option<String> {
    let (bucket, name) = if let Some(n) = strip_prefix_ci(raw, "getvar::") {
        ("variables", n)
    } else {
        ("globalVariables", strip_prefix_ci(raw, "getglobalvar::")?)
    };
    let v = extra.get(bucket).and_then(|b| b.get(name.trim()));
    Some(match v {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s.is_char_boundary(prefix.len()) && s[..prefix.len()].eq_ignore_ascii_case(prefix)).then(|| &s[prefix.len()..])
}

/// 대화 유틸 지시문 매크로 (ChatContext.util_prompts의 키). `{{img_inprompt}}`와 함께 프리셋이 자리를 정한다 (ADR-030 추가)
/// `sns_rules`·`sns_accounts`: 폰 SNS 프리셋 (5-M-11) — 대화에서는 비어 있음
pub const UTIL_MACROS: &[&str] = &["auto_image", "multi_char", "vars", "sns_rules", "sns_accounts"];
/// 프리셋이 없을 때의 정적 유틸 자리 (캐시 앞부분)
const DEFAULT_STATIC_UTILS_BLOCK: &str = "{{img_inprompt}}\n{{multi_char}}\n{{auto_image}}";
/// 프리셋이 없을 때의 동적 유틸 자리 (chatHistory 뒤, 캐시 보호)
const DEFAULT_DYNAMIC_UTILS_BLOCK: &str = "{{vars}}\n{{phone_link}}";
/// 폰 ↔ 대화 연결 자리 (5-H-2, ADR-034 ⓔ). 소문자로 찾는다
const PHONE_LINK_MACRO: &str = "{{phone_link}}";

/// `{{char}}`, `{{user}}`, `{{getvar::x}}` 등 치환. 모르는 매크로는 그대로 둔다.
struct Macros {
    values: Vec<(&'static str, String)>,
    /// 변수 매크로용 (ChatContext.extra_data)
    extra: serde_json::Value,
    /// {{phone_link}} (글 블록에서는 따로 된 메시지로 — text_slots)
    phone_link: Option<crate::models::ai_service::PhoneLinkPrompt>,
}

impl Macros {
    fn from_context(ctx: &ChatContext) -> Self {
        // 연결된 짝의 이야기 시각이 있으면 그것, 없으면 앱 전체 폰 시각 (5-H-4)
        let (phone_date, phone_time, phone_datetime) = match ctx.phone_clock.as_deref().and_then(|c| c.split_once(' ')) {
            Some((d, t)) => (d.to_string(), t.to_string(), format!("{d} {t}")),
            None => current_phone_clock(),
        };
        let base = Self {
            phone_link: None,
            extra: ctx.extra_data.clone(),
            values: vec![
                ("char", ctx.char_name.clone().unwrap_or_else(|| "Assistant".into())),
                ("user", ctx.user_name.clone().unwrap_or_else(|| "User".into())),
                ("phone_date", phone_date),
                ("phone_time", phone_time),
                ("phone_datetime", phone_datetime),
                ("newline", "\n".into()),
                ("trim", String::new()),
                ("noop", String::new()),
            ],
        };
        // 설명 안의 {{char}}/{{user}}도 풀어 둔 뒤 {{description}} 등으로 쓸 수 있게
        let description = base.apply(ctx.character_info.as_deref().unwrap_or_default());
        let persona = base.apply(&ctx.persona_info);
        let examples = base.apply(ctx.example_dialogue.as_deref().unwrap_or_default());
        let img_keys = ctx.image_keys.clone().unwrap_or_default();
        let img_inprompt = ctx
            .image_prompt
            .as_deref()
            .map(|p| base.apply(p).replace("{{img_keys}}", &img_keys))
            .unwrap_or_default();
        let utils: Vec<(&'static str, String)> = UTIL_MACROS
            .iter()
            .map(|k| (*k, ctx.util_prompts.get(*k).map(|t| base.apply(t)).unwrap_or_default()))
            .collect();
        let extra = base.extra;
        let mut values = base.values;
        values.extend(utils);
        values.push(("description", description));
        values.push(("persona", persona));
        values.push(("mesexamples", examples));
        values.push(("img_keys", img_keys));
        values.push(("img_inprompt", img_inprompt));
        // 대화 중간(in_chat) 블록에서는 글 그대로 바꾼다
        values.push(("phone_link", ctx.phone_link.as_ref().map(|l| l.text.clone()).unwrap_or_default()));
        Self {
            values,
            extra,
            phone_link: ctx.phone_link.clone(),
        }
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.values.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
    }

    fn apply(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            match after.find("}}") {
                Some(end) => {
                    if let Some(v) = var_macro(after[..end].trim(), &self.extra) {
                        out.push_str(&v);
                        rest = &after[end + 2..];
                        continue;
                    }
                    let key = after[..end].trim().to_ascii_lowercase();
                    match self.values.iter().find(|(k, _)| *k == key) {
                        Some((_, v)) => out.push_str(v),
                        None => out.push_str(&rest[start..start + 2 + end + 2]),
                    }
                    rest = &after[end + 2..];
                }
                None => {
                    out.push_str(&rest[start..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        out
    }
}

// =======================================
// 도우미
// =======================================

fn token_if(text: &str) -> usize {
    if text.trim().is_empty() {
        0
    } else {
        count_message_tokens(text)
    }
}

fn with_label(label: Option<&str>, value: &str) -> String {
    match label {
        Some(l) if !l.is_empty() => format!("{l}\n{value}"),
        _ => value.to_string(),
    }
}

#[cfg(test)]
mod tests;
