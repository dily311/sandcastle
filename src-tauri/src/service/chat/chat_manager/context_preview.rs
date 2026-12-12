//! 컨텍스트 보강·프롬프트 캐시 진단·컨텍스트 사용량/미리보기·회상 계획 (감사 A-01 분리).
use super::*;

/// 조립된 프롬프트를 시스템(규칙·캐릭터·프리셋·월드인포·노트 등)과 실제 대화 기록으로 나눠 센다.
/// 시스템은 출처별(월드인포·기본·기능 규칙과 플러그인)로도 나눈다 (M97-13)
pub(crate) fn count_prompt_parts(p: &PromptMessage) -> (u32, u32, u32, crate::commands::chat::SystemParts) {
    use crate::models::ai_service::PromptRole;
    let (mut system, mut history, mut history_count) = (0u32, 0u32, 0u32);
    let mut parts = crate::commands::chat::SystemParts::default();
    for m in &p.messages {
        let t = m.token.max(0) as u32;
        let kind = m.source.as_ref().map(|s| s.kind.as_str());
        let is_chat = match kind {
            Some("chat" | "user_input" | "recall" | "memory_graph") => true,
            Some(_) => false,
            None => m.role != PromptRole::System,
        };
        if is_chat {
            history += t;
            history_count += 1;
            continue;
        }
        system += t;
        match kind {
            Some("world_info") => parts.world_info += t,
            Some("system_rules" | "dynamic_rules" | "plugin" | "ghost") => parts.plugins += t,
            _ => parts.base += t,
        }
    }
    (system, history, history_count, parts)
}

pub(super) struct EnrichedContext {
    pub(super) scene: Option<super::super::scene::Mode>,
    pub(super) images: Vec<CharacterImage>,
    pub(super) auto_image: bool,
    pub(super) summary_use: Option<crate::service::summary::SummaryUse>,
    pub(super) memory_static_hash: Option<String>,
    pub(super) memory_static_ids: std::collections::HashSet<String>,
    /// 메모 블록에 든 메모 글 (그래프 회상이 같은 내용을 빼는 데 씀)
    pub(super) note_texts: Vec<String>,
}

/// 텍스트 안에 캐시를 깨뜨리는 변동 매크로(고정되지 않은 실시간 시각·변수)가 들어 있는가
pub(super) fn has_volatile_macro(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let time_volatile =
        !crate::service::prompt::prompt_manager::is_phone_clock_fixed() && (lower.contains("{{phone_time}}") || lower.contains("{{phone_datetime}}"));
    time_volatile || lower.contains("{{getvar::") || lower.contains("{{getglobalvar::")
}

/// 폰 모드 기본 시스템 프롬프트 주입: 정적이면 `system_rules`, 실시간 시각·변수 매크로가 있으면 캐시 보호를 위해 `dynamic_rules`에 넣는다.
pub(super) fn push_phone_mode_prompt(conv: &crate::models::conversation::Conversation, fallback: &ChatRequest, context: &mut ChatContext) {
    if let Some(prompt) = ConversationMode::parse_or_default(&conv.mode).system_prompt(&fallback.phone_mode_prompt) {
        if has_volatile_macro(&prompt) {
            context.dynamic_rules.push(prompt);
        } else {
            context.system_rules.push(prompt);
        }
    }
}

fn side_schedule_key(side: &Side) -> Option<String> {
    match side.kind.as_str() {
        "character" => Some(side.id.clone()),
        "cast" => Some(format!("cast:{}", side.id)),
        _ => None,
    }
}

/// 대화 참가자(단일 캐릭터·출연진 폰 또는 다인봇 활성 출연진)의 일과·약속 규칙 상태
pub(super) struct TurnScheduleState {
    pub life_sched: super::super::schedule::CharSchedule,
    pub participants: Vec<super::super::schedule_edit::ParticipantSchedule>,
    pub all_people: Vec<(String, String, Vec<String>)>,
    pub other_key: Option<String>,
    /// 대화별 일과(M97-12)를 찾을 대화방: 폰 대화면 딸린 대화방, 아니면 이 대화
    pub host: String,
    pub is_multi: bool,
    pub schedule_wm: u32,
    pub schedule_edit_enabled: bool,
    pub schedule_rule: Option<String>,
    pub appointment_rule: Option<String>,
}

impl TurnScheduleState {
    /// 이름·별칭으로 참가자의 스케줄/약속 키를 찾는다.
    /// 다인봇에서는 메인 봇이 세계관 카드이므로 일치하는 출연진이 없을 때 메인 봇으로 떨어지지 않는다.
    pub fn resolve_person_key<'a>(&'a self, who: Option<&str>, fallback: &'a str) -> Option<&'a str> {
        let Some(q) = who.map(str::trim).filter(|s| !s.is_empty()) else {
            return if self.is_multi {
                (self.all_people.len() == 1).then(|| self.all_people[0].0.as_str())
            } else {
                Some(fallback)
            };
        };
        let found = self
            .all_people
            .iter()
            .find(|(_, name, aliases)| name.trim().eq_ignore_ascii_case(q) || aliases.iter().any(|a| a.trim().eq_ignore_ascii_case(q)))
            .map(|(k, _, _)| k.as_str());
        if self.is_multi {
            found
        } else {
            found.or(Some(fallback))
        }
    }
}

impl TurnScheduleState {
    /// 폰 대화에서 생활감 규칙도 일과 고치기 규칙도 없을 때 지금 하는 일만 (스케줄 기능이 켜졌으면 생활감 옵션과 상관없이)
    pub(super) fn phone_status_rule(&self, phone_mode: bool, has_life: bool) -> Option<String> {
        if !phone_mode || has_life || self.schedule_rule.is_some() {
            return None;
        }
        super::super::schedule_edit::status_only_rule(&self.participants)
    }
}

pub(super) async fn load_turn_schedule_state(
    app: &AppHandle,
    db: &crate::db::conn::DbPool,
    conv: &crate::models::conversation::Conversation,
    me: &Side,
    other: &Side,
    phone_mode: bool,
) -> TurnScheduleState {
    let other_key = side_schedule_key(other);
    let host = conv.host_conversation_id.clone().unwrap_or_else(|| conv.id.clone());
    let life_sched = match other_key.as_deref() {
        Some(key) => super::super::proactive::schedule_in(app, db, key, Some(&host)).await,
        None => super::super::schedule::CharSchedule::default(),
    };
    let cast = if !phone_mode && other.kind == "character" {
        super::super::cast::active_cast(db, &conv.id, &conv.character_id).await.unwrap_or_default()
    } else {
        vec![]
    };
    let is_multi = !cast.is_empty();
    let schedule_wm = super::super::schedule::now_week_minute();
    let now = now_ms();

    let mut all_people = Vec::new();
    let mut participants = Vec::new();
    if is_multi {
        // 다인봇에서는 메인 봇이 세계관 설명이므로 활성 출연진만 일과·약속 대상으로 포함한다
        for m in &cast {
            let key = format!("cast:{}", m.id);
            let name = m.name.trim().to_string();
            let aliases = super::super::cast::asset_names(m);
            all_people.push((key.clone(), name.clone(), aliases.clone()));
            let sched = super::super::proactive::schedule_in(app, db, &key, Some(&host)).await;
            if !sched.slots.is_empty() {
                participants.push(super::super::schedule_edit::ParticipantSchedule {
                    key,
                    name,
                    aliases,
                    slots: sched.slots.clone(),
                    status: sched.status(schedule_wm, now),
                });
            }
        }
    } else if let Some(key) = other_key.clone() {
        all_people.push((key.clone(), other.name.clone(), vec![]));
        if !life_sched.slots.is_empty() {
            participants.push(super::super::schedule_edit::ParticipantSchedule {
                key,
                name: other.name.clone(),
                aliases: vec![],
                slots: life_sched.slots.clone(),
                status: life_sched.status(schedule_wm, now),
            });
        }
    }

    let (ai_edit_opt, ai_appointments_opt) = app
        .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|g| (g.schedule.ai_edit, g.schedule.ai_appointments)))
        .unwrap_or((false, false));

    // 일과는 폰 대화에만: 채팅방은 이야기 속 시간이 금방 흘러 지금 시각의 일과가 맞지 않는다 (다인봇은 채팅방 전용이라 여기 오지 않음)
    let can_schedule = phone_mode && other_key.is_some() && !participants.is_empty();
    let schedule_edit_enabled = can_schedule && ai_edit_opt;
    let schedule_rule = schedule_edit_enabled.then(|| super::super::schedule_edit::rule(&other.name, &life_sched.slots, &life_sched.status(schedule_wm, now)));

    let appointment_rule =
        (other_key.is_some() && me.kind == "persona" && crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::SCHEDULE) && ai_appointments_opt).then(
            || {
                if !is_multi {
                    super::super::appointments::ai_rule(&other.name, &me.name, now)
                } else {
                    let names: Vec<String> = all_people.iter().map(|(_, n, _)| n.clone()).collect();
                    super::super::appointments::ai_rule_multi(&names, &me.name, now)
                }
            },
        );

    TurnScheduleState {
        life_sched,
        participants,
        all_people,
        other_key,
        host,
        is_multi,
        schedule_wm,
        schedule_edit_enabled,
        schedule_rule,
        appointment_rule,
    }
}

/// 대화 턴과 컨텍스트 미리보기가 공통으로 주입하는 정적/동적 모드·스케줄·약속 규칙.
/// - 정적 규칙(`phone_extras::rule`) → `system_rules` (앞부분 캐시 유지)
/// - 동적 규칙(`phone_life::rule`, `schedule_edit::rule`, `appointments::ai_rule`) → `dynamic_rules` (대화 뒤 꼬리)
pub(super) async fn apply_preview_turn_rules(
    app: &AppHandle,
    db: &crate::db::conn::DbPool,
    conv: &crate::models::conversation::Conversation,
    me: &Side,
    other: &Side,
    context: &mut ChatContext,
) {
    let phone_mode = matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone);
    let turn_sched = load_turn_schedule_state(app, db, conv, me, other, phone_mode).await;
    let life = super::super::phone_life::load(db, phone_mode, (&me.kind, &me.id), (&other.kind, &other.id), turn_sched.life_sched.clone(), 0).await;

    if phone_mode {
        let stickers = super::super::phone_extras::sticker_names(app, conv.meta.as_ref());
        context.system_rules.push(super::super::phone_extras::rule(&other.name, &me.name, &stickers));
        let clock = context
            .phone_clock
            .clone()
            .unwrap_or_else(crate::service::prompt::prompt_manager::current_phone_datetime);
        context
            .dynamic_rules
            .push(super::super::phone_extras::clock_rule(&clock, &other.name, &me.name));
    }
    if let Some(l) = &life {
        context.dynamic_rules.push(super::super::phone_life::rule(l, &other.name, &me.name));
    }
    if let Some(r) = turn_sched.phone_status_rule(phone_mode, life.is_some()) {
        context.dynamic_rules.push(r);
    }
    if let Some(r) = &turn_sched.schedule_rule {
        context.dynamic_rules.push(r.clone());
    }
    if let Some(r) = &turn_sched.appointment_rule {
        context.dynamic_rules.push(r.clone());
    }
}

/// 모든 특수 턴(대필·/gen·엿보기)과 일반 턴이 공유하는 컨텍스트 보강:
/// 작가 노트·약속(동적)·변수 트리거(동적)·요약·정적 기억·대화별 프로필·폰 연결·폰 모드 프롬프트.
#[allow(clippy::too_many_arguments)]
pub(super) async fn enrich_shared_context(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    conv: &crate::models::conversation::Conversation,
    fallback: &ChatRequest,
    preset_id: Option<&str>,
    preset_prompts: &crate::service::app_prompts::PresetPrompts,
    var_defs: &[crate::models::conversation::VarDef],
    base_vars: &Map<String, Value>,
    notes_exclude: Option<&str>,
    context: &mut ChatContext,
) -> (
    Option<crate::service::summary::SummaryUse>,
    Option<String>,
    std::collections::HashSet<String>,
    Vec<String>,
) {
    // 대화별 메모·작가 노트 (오른쪽 패널)
    crate::service::chat::notes::apply(context, conv.meta.as_ref());
    // 약속 (5-O-6-2, ADR-041 ⑥): 현재 시각(`Now:`)이 매 분 바뀌므로 캐시 보호를 위해 `dynamic_rules`에 넣는다
    if app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::SCHEDULE)) {
        let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
        let (char_name, user_name) = (context.char_name.clone().unwrap_or_default(), context.user_name.clone().unwrap_or_default());
        let participants: Vec<(String, String)> = if matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone) {
            if super::super::phone::group_members(conv.meta.as_ref()).is_some() {
                // 단체 채팅방 (M68): 약속은 1:1 대화에서만
                vec![]
            } else if let Some(m) = super::super::phone::phone_meta(conv.meta.as_ref()).filter(|m| m.contact_kind == "cast") {
                vec![(format!("cast:{}", m.contact_id), char_name)]
            } else {
                vec![(conv.character_id.clone(), char_name)]
            }
        } else {
            let cast = super::super::cast::active_cast(db, &conv.id, &conv.character_id).await.unwrap_or_default();
            if cast.is_empty() {
                vec![(conv.character_id.clone(), char_name)]
            } else {
                cast.into_iter().map(|m| (format!("cast:{}", m.id), m.name.trim().to_string())).collect()
            }
        };
        if let Some(rule) = super::super::appointments::rule_for_participants(db, &participants, &persona_id, &user_name).await {
            context.dynamic_rules.push(rule);
        }
    }
    // 변수 트리거 (5-O-5, ADR-041 ⑤): 상태창·변수 플러그인이 켜졌을 때만
    if app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::STATUS)) {
        super::super::vars::apply_triggers(context, var_defs, base_vars);
    }

    // 대화 요약 (3-D, ADR-016): 켜져 있으면 대화 기록 바로 앞에
    let summary_on = app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::SUMMARY));
    let summary_use = if summary_on {
        match crate::service::summary::block_for(db, &conv.id).await {
            Some((block, used)) => {
                context.memory_blocks.push(("summary".into(), block));
                Some(used)
            }
            None => None,
        }
    } else {
        None
    };

    // 기억 그래프 정적 스냅샷 (5-P-3, 5-P-9, ADR-042): 켜져 있을 때만 Tier 0 pinned + Tier 1 shared를 고정 순서로 주입
    let (memory_static_hash, memory_static_ids) = if app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::MEMORY_GRAPH)) {
        match crate::service::memory_graph::static_block::get_or_build_static_snapshot_with_preset(db, &conv.id, preset_prompts).await {
            Ok(snap) => {
                if let Some(block) = snap.block {
                    // 정적 기억은 줄거리보다 덜 바뀌므로 먼저 (줄거리 블록은 push_memory_summary가 뒤에 붙임)
                    context.memory_blocks.insert(0, ("memory_graph".into(), block));
                }
                (snap.hash, snap.included_ids)
            }
            Err(e) => {
                eprintln!("[memory_graph] 정적 기억 스냅샷을 만들지 못함: {e}");
                (None, std::collections::HashSet::new())
            }
        }
    } else {
        (None, std::collections::HashSet::new())
    };

    // 대화별 프로필 (5-P-12): 메모리가 켜지고 프로필 고쳐 쓰기를 켰을 때, 이 대화에 남은 프로필을 넣는다
    if let Some(a) = app.filter(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::MEMORY)) {
        let (on, replace) = a
            .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
            .and_then(|s| s.0.lock().ok().map(|p| (p.memory.profile_update, p.memory.profile_replace)))
            .unwrap_or((false, false));
        if on {
            let mut saved = crate::service::memory::profile::from_meta(conv.meta.as_ref());
            if !saved.cast.is_empty() {
                // 지금 나오는 출연진의 것만 (뺀 사람의 남은 상태는 넣지 않는다)
                let here: Vec<String> = crate::service::chat::cast::active_cast(db, &conv.id, &conv.character_id)
                    .await
                    .unwrap_or_default()
                    .iter()
                    .map(|m| m.name.trim().to_string())
                    .collect();
                saved.cast.retain(|name, _| here.contains(name));
            }
            crate::service::memory::profile::apply_to_context(context, &saved, replace, preset_prompts);
        }
    }

    // 폰 ↔ 대화 연결 (5-H-2, ADR-034, 폰 개편 2단계): 대화방 폰과 호스트 대화방 사이에서만 상대 대화를 읽는다. 새 AI 호출은 없다
    // 전역 폰은 이어진 대화가 없다 (prompt_for가 None)
    if let Some(a) = app.filter(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::PHONE)) {
        let (recent, percent, ai_vars_setting, sns_link) = a
            .try_state::<SettingsState<crate::models::settings::PluginSetting>>()
            .and_then(|s| {
                s.0.lock()
                    .ok()
                    .map(|p| (p.phone.link_recent, p.phone.link_budget_percent, p.status.ai_vars, p.phone.sns_link))
            })
            .unwrap_or((10, 10, false, false));
        // SNS ↔ 메신저 (M48-12): 폰 대화면 상대의 최근 SNS 활동을 대화 기록 바로 앞에 (AI 호출 없음)
        if sns_link && !crate::service::timeline::policy_pending(db, &conv.id).await.unwrap_or(true) {
            let me = context.user_name.clone().unwrap_or_default();
            let them = context.char_name.clone().unwrap_or_default();
            if let Some(block) = crate::service::sns_link::messenger_block(db, conv, &me, &them, preset_prompts).await {
                context.memory_blocks.push(("sns_link".into(), block));
            }
        }
        let ai_vars = ai_vars_setting && crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::STATUS);
        let limit = match preset_id {
            Some(id) => PromptManager::load_preset(db, Some(id))
                .await
                .ok()
                .flatten()
                .and_then(|p| crate::service::prompt::prompt_manager::context_limit_from(&p.preset)),
            None => None,
        }
        .unwrap_or(DEFAULT_CONTEXT_LIMIT);
        let budget = limit as usize * percent.min(100) as usize / 100;
        // 상대 쪽을 읽지 못해도 보내기는 막지 않는다 (연결 글만 빠짐)
        match super::super::link::prompt_for(db, conv, recent, budget, summary_on, ai_vars, preset_prompts).await {
            Ok(Some(p)) => {
                context.phone_link = p.block.map(|b| crate::models::ai_service::PhoneLinkPrompt {
                    sources: b.sources,
                    text: b.text,
                    from: b.from.into(),
                });
                context.phone_clock = p.clock;
            }
            Ok(None) => {}
            Err(e) => eprintln!("[phone-link] 연결 글을 만들지 못함: {e}"),
        }
    }

    // AI 메모 (M49): 지금까지의 메모를 대화 뒤 꼬리에 (새 메모가 생겨도 앞부분 캐시가 깨지지 않게). 원문이 대화 기록에 있는 사건은 뺀다
    // 블록을 넣는 곳은 여기 하나뿐이다. 다시 만드는 답변이 남긴 메모는 `notes_exclude`로 뺀다
    let mut note_texts = vec![];
    if let Some(a) = app.filter(|a| crate::service::memory::ai_notes::enabled(a, conv)) {
        let mut window: std::collections::HashSet<String> = context.history.iter().filter_map(|h| h.message_id.clone()).collect();
        if let Some(block) = &context.phone_link {
            window.extend(block.sources.iter().cloned());
        }
        note_texts = crate::service::memory::ai_notes::push_block(db, conv, notes_exclude, &window, preset_prompts, &mut context.dynamic_rules).await;
        crate::service::memory::ai_notes::push_linked_block(a, db, conv, preset_prompts, &mut context.dynamic_rules, &window, &mut note_texts).await;
    }

    push_phone_mode_prompt(conv, fallback, context);
    (summary_use, memory_static_hash, memory_static_ids, note_texts)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn enrich_context(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    settings: &SettingsState<AppSetting>,
    conv: &crate::models::conversation::Conversation,
    fallback: &ChatRequest,
    other: &Side,
    preset_id: Option<&str>,
    preset_prompts: &crate::service::app_prompts::PresetPrompts,
    var_defs: &[crate::models::conversation::VarDef],
    base_vars: &Map<String, Value>,
    notes_exclude: Option<&str>,
    context: &mut ChatContext,
) -> Result<EnrichedContext> {
    let (summary_use, memory_static_hash, memory_static_ids, note_texts) =
        enrich_shared_context(app, db, conv, fallback, preset_id, preset_prompts, var_defs, base_vars, notes_exclude, context).await;

    let images_on = conv.images_enabled && app.is_some_and(images_feature_on);
    let loaded_images = match (app, other.character_id()) {
        (Some(a), Some(cid)) if images_on => load_enabled_images(a, db, cid).await?,
        _ => LoadedCharacterImages {
            prompt: vec![],
            resolvable: vec![],
        },
    };
    let group_cg = settings.0.lock().map(|s| s.cg_group_variants).unwrap_or(false);
    let prompt_images = if group_cg {
        super::super::chat_images::group_variants(loaded_images.prompt)
    } else {
        loaded_images.prompt
    };
    let images = if group_cg {
        super::super::chat_images::group_variants(loaded_images.resolvable)
    } else {
        loaded_images.resolvable
    };
    // 출연진 에셋 (M47-4): `출연진이름_감정` 키는 그 사람의 감정 그림이라 메인 캐릭터 `<cg>` 목록에서 뺀다 (다인봇 지시에는 아래에서 감정으로 들어감)
    let asset_keys: Vec<String> = prompt_images.iter().map(|i| i.key.clone()).collect();
    let cast_names = super::super::cast::room_cast_names(db, &conv.id, &conv.character_id).await;
    let char_name = context.char_name.clone().unwrap_or_default();
    let prompt_images: Vec<_> = prompt_images
        .into_iter()
        .filter(|i| !super::super::cast::is_cast_asset(&i.key, &char_name, &cast_names))
        .collect();
    match image_rules(&prompt_images, preset_prompts) {
        Some(rules) => {
            context.image_prompt = Some(rules);
            context.image_keys = super::super::chat_images::image_keys(&prompt_images);
        }
        None if images.is_empty() => {
            for item in context.history.iter_mut() {
                item.content = strip_cg_tags(&item.content);
            }
        }
        None => {}
    }

    // 유틸 지시문은 프리셋 블록의 매크로 자리에만 들어간다 (ADR-030 추가: {{auto_image}}·{{multi_char}}·{{vars}})
    // 이미지 자동 생성: 글쓰기 AI에게 응답 끝 <image> 그림 프롬프트를 쓰게 한다 (imagegen 플러그인 + 기기 전용 autoGenerate 옵션)
    let auto_image = app.is_some_and(crate::sys::plugins::is_auto_image_enabled);
    if auto_image {
        context
            .util_prompts
            .insert("auto_image".into(), crate::service::app_prompts::auto_image(preset_prompts));
    }
    // 다인봇 (5-F-2-1, M46): 다인봇 스위치가 켜졌고 나오는 출연진이 있으면 그 이름들을 알린다 (설명은 월드인포로 이미 들어감)
    // 메인 캐릭터의 감정 = 이 대화에 쓰는 에셋 키 (5-F-2-3, 캐릭터 이미지 기능이 켜졌을 때)
    super::super::cast::insert_multi_char(db, conv, &asset_keys, preset_prompts, context).await;
    // AI 변수 (5-F-4-4): 보이는 변수의 지금 값과 <updateVar> 쓰는 법 (스위치가 켜졌을 때만 — 응답마다 토큰이 늚)
    if let Some(rule) = super::super::vars::prompt_rule(var_defs, base_vars, preset_prompts) {
        context.util_prompts.insert("vars".into(), rule);
    }

    let scene = if app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::PHONE)) {
        super::super::scene::Mode::for_room(db, conv).await
    } else {
        None
    };
    Ok(EnrichedContext {
        scene,
        images,
        auto_image,
        summary_use,
        memory_static_hash,
        memory_static_ids,
        note_texts,
    })
}

/// 프리셋에서 대화 기록(`chatHistory`) 뒤에 배치된 고정 슬롯 목록을 구한다 (대화 기록이 0개일 때 뒤쪽 블록이 고정 앞부분에 섞이지 않도록 구분).
pub(crate) fn post_chat_sources(preset: Option<&crate::service::prompt::prompt_manager::LoadedPreset>) -> Vec<(&'static str, Option<String>)> {
    let Some(p) = preset.filter(|p| !p.blocks.is_empty()) else {
        return vec![];
    };
    let mut rel: Vec<_> = p.blocks.iter().filter(|b| b.enabled && b.position != "in_chat").collect();
    rel.sort_by_key(|b| b.sort_order);
    let mut after_chat = false;
    let mut out = vec![];
    for b in rel {
        let norm = b.identifier.to_ascii_lowercase().replace('_', "");
        if !after_chat {
            if norm == "chathistory" {
                after_chat = true;
            }
            continue;
        }
        match norm.as_str() {
            "chardescription" => out.push(("character", None)),
            "personadescription" => out.push(("persona", None)),
            "dialogueexamples" | "mesexamples" => out.push(("examples", None)),
            "worldinfo" | "worldinfobefore" | "worldinfoafter" => out.push(("world_info", None)),
            "chathistory" => {}
            _ => out.push(("preset", Some(b.name.clone()))),
        }
    }
    out
}

/// 조립된 프롬프트에서 다음 턴에도 바뀌지 않고 유지되는 앞부분 토큰 수와 중간 주입 여부를 센다.
/// 다음 요청에도 그대로일 고정 앞부분의 지문. 직전 요청과 비교해 캐시가 이어지는지 본다.
/// 대화 기록·끼워 넣은 블록 앞까지 해시하고, 보낼 때만 붙는 블록(플러그인·고스트)은 빼서 다시 계산한 프롬프트와 같은 값이 나오게 한다.
fn fixed_prefix_part_key(m: &crate::models::ai_service::PromptMessageItem) -> String {
    let Some(src) = m.source.as_ref() else {
        return "system".to_string();
    };
    if src.kind == "preset" {
        if let Some(name) = src.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return format!("preset:{name}");
        }
    }
    src.kind.clone()
}

/// 고정 앞부분의 블록별 지문 (어느 항목이 바뀌어 캐시가 끊겼는지 특정용)
pub(crate) fn fixed_prefix_part_hashes(prompt: &PromptMessage) -> std::collections::BTreeMap<String, String> {
    use std::collections::BTreeMap;
    use std::hash::{Hash, Hasher};
    let mut acc: BTreeMap<String, std::collections::hash_map::DefaultHasher> = BTreeMap::new();
    for m in &prompt.messages {
        let src = m.source.as_ref();
        if src.is_some_and(|s| s.kind == "world_info" && s.name.as_deref() == Some("dynamic")) {
            break;
        }
        match src.map(|s| s.kind.as_str()) {
            Some("chat" | "author_note" | "inject" | "user_input" | "recall" | "qr" | "regen_extra" | "dynamic_rules") => break,
            Some("plugin" | "ghost") => continue,
            _ => {}
        }
        let h = acc.entry(fixed_prefix_part_key(m)).or_default();
        format!("{:?}", m.role).hash(h);
        m.content.hash(h);
    }
    acc.into_iter().map(|(k, h)| (k, format!("{:016x}", h.finish()))).collect()
}

pub(crate) fn diff_prefix_parts(before: &std::collections::BTreeMap<String, String>, after: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    let mut changed = Vec::new();
    for (k, v) in after {
        if before.get(k) != Some(v) {
            changed.push(k.clone());
        }
    }
    for k in before.keys() {
        if !after.contains_key(k) {
            changed.push(k.clone());
        }
    }
    changed
}

fn parse_prefix_part_hashes(meta: &Value) -> Option<std::collections::BTreeMap<String, String>> {
    let obj = meta.pointer("/info/prefixPartHashes")?.as_object()?;
    let mut map = std::collections::BTreeMap::new();
    for (k, v) in obj {
        if let Some(s) = v.as_str() {
            map.insert(k.clone(), s.to_string());
        }
    }
    Some(map)
}

pub(crate) fn fixed_prefix_hash(prompt: &PromptMessage) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in &prompt.messages {
        let src = m.source.as_ref();
        if src.is_some_and(|s| s.kind == "world_info" && s.name.as_deref() == Some("dynamic")) {
            break;
        }
        match src.map(|s| s.kind.as_str()) {
            Some("chat" | "author_note" | "inject" | "user_input" | "recall" | "qr" | "regen_extra" | "dynamic_rules") => break,
            Some("plugin" | "ghost") => continue,
            _ => {}
        }
        format!("{:?}", m.role).hash(&mut h);
        m.content.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

pub(crate) fn compute_prompt_cache_diag(prompt: &PromptMessage, history_truncated: bool, post_chat: &[(&str, Option<String>)]) -> (u32, bool) {
    let mut seen_chat = false;
    let mut stable = 0u32;
    let mut mid_chat_injection = false;
    for (idx, m) in prompt.messages.iter().enumerate() {
        let t = m.token.max(0) as u32;
        let src = m.source.as_ref();
        let kind = src.map(|s| s.kind.as_str());
        let is_dynamic_wi = src.is_some_and(|s| s.kind == "world_info" && s.name.as_deref() == Some("dynamic"));
        if !seen_chat {
            if is_dynamic_wi {
                break;
            }
            match kind {
                Some("chat") => {
                    seen_chat = true;
                    if history_truncated {
                        break;
                    }
                    stable += t;
                }
                Some("author_note" | "inject") => {
                    if prompt
                        .messages
                        .iter()
                        .skip(idx + 1)
                        .any(|x| x.source.as_ref().map(|s| s.kind.as_str()) == Some("chat"))
                    {
                        mid_chat_injection = true;
                    }
                    break;
                }
                Some("user_input" | "recall" | "memory_graph" | "qr" | "regen_extra" | "dynamic_rules") => break,
                _ => {
                    let src_name = src.and_then(|s| s.name.as_deref());
                    if let Some(k) = kind {
                        if post_chat.iter().any(|(pk, pn)| *pk == k && pn.as_deref() == src_name) {
                            break;
                        }
                    }
                    stable += t;
                }
            }
        } else if kind == Some("chat") {
            stable += t;
        } else {
            if !is_dynamic_wi
                && kind != Some("dynamic_rules")
                && prompt
                    .messages
                    .iter()
                    .skip(idx + 1)
                    .any(|x| x.source.as_ref().map(|s| s.kind.as_str()) == Some("chat"))
            {
                mid_chat_injection = true;
            }
            break;
        }
    }
    (stable, mid_chat_injection)
}

fn inspect_prefix_volatility(
    character: &crate::models::conversation::Character,
    persona: &crate::models::conversation::Persona,
    preset: Option<&crate::service::prompt::prompt_manager::LoadedPreset>,
    context: &ChatContext,
) -> (bool, bool, bool) {
    let clock_fixed = crate::service::prompt::prompt_manager::is_phone_clock_fixed();
    let has_time = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.contains("{{phone_time}}") || l.contains("{{phone_datetime}}")
    };
    let has_var = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.contains("{{getvar::") || l.contains("{{getglobalvar::")
    };
    let has_vars_slot = |s: &str| s.to_ascii_lowercase().contains("{{vars}}");

    let mut prefix_texts: Vec<&str> = vec![character.description.as_str(), persona.description.as_str()];
    for rule in &context.system_rules {
        prefix_texts.push(rule.as_str());
    }
    if let Some(s) = character.system_prompt_override.as_deref() {
        prefix_texts.push(s);
    }
    if let Some(s) = character.example_dialogue.as_deref() {
        prefix_texts.push(s);
    }

    // 동적(키워드·재귀) 월드인포는 worldInfoAfter가 명시적으로 chatHistory 앞에 있을 때만 앞부분에 들어간다.
    // 기본 배치·default 프리셋처럼 worldInfoBefore만 있으면 PromptManager가 동적 항목을 자동으로 대화 뒤 동적 꼬리에 배치한다.
    let mut const_wi_before_chat = true;
    let mut dynamic_wi_before_chat = false;
    let mut vars_slot_in_prefix = false;

    if let Some(p) = preset.filter(|p| !p.blocks.is_empty()) {
        let mut rel: Vec<_> = p.blocks.iter().filter(|b| b.enabled && b.position != "in_chat").collect();
        rel.sort_by_key(|b| b.sort_order);
        let mut wi_before_idx = None;
        let mut wi_after_idx = None;
        let mut ch_idx = None;
        for (i, b) in rel.iter().enumerate() {
            let norm = b.identifier.to_ascii_lowercase().replace('_', "");
            match norm.as_str() {
                "worldinfo" | "worldinfobefore" if wi_before_idx.is_none() => wi_before_idx = Some(i),
                "worldinfoafter" if wi_after_idx.is_none() => wi_after_idx = Some(i),
                "chathistory" if ch_idx.is_none() => ch_idx = Some(i),
                _ => {}
            }
            if ch_idx.is_none() {
                prefix_texts.push(b.content.as_str());
                if context.util_prompts.contains_key("vars") && has_vars_slot(&b.content) {
                    vars_slot_in_prefix = true;
                }
            }
        }
        const_wi_before_chat = match (wi_before_idx.or(wi_after_idx), ch_idx) {
            (None, _) => true,
            (Some(w), Some(c)) => w < c,
            (Some(_), None) => true,
        };
        dynamic_wi_before_chat = match (wi_after_idx, ch_idx) {
            (Some(w), Some(c)) => w < c,
            (Some(_), None) => true,
            (None, _) => false,
        };
    }

    let has_dynamic_wi_before_chat = dynamic_wi_before_chat && context.world_info.iter().any(|e| e.enabled && !e.constant && !e.content.trim().is_empty());
    for e in context.world_info.iter().filter(|e| e.enabled) {
        if (e.constant && const_wi_before_chat) || (!e.constant && dynamic_wi_before_chat) {
            prefix_texts.push(e.content.as_str());
        }
    }

    let has_volatile_time_macro = !clock_fixed && prefix_texts.iter().any(|s| has_time(s));
    let has_vars_in_system = vars_slot_in_prefix || prefix_texts.iter().any(|s| has_var(s));
    (has_volatile_time_macro, has_dynamic_wi_before_chat, has_vars_in_system)
}

/// 지금 대화·설정 상태로 컨텍스트 사용량을 계산한다 (외부 호출·저장 부작용 없음).
pub async fn compute_context_usage(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    settings: &SettingsState<AppSetting>,
    conversation_id: &str,
) -> std::result::Result<crate::commands::chat::ContextUsage, AppError> {
    compute_context(app, db, settings, conversation_id, "").await.map(|(u, _)| u)
}

/// 보낼 프롬프트 미리보기 (5-O-1, ADR-041 ①): 컨텍스트 계산과 같은 조립에 입력칸 글을 이번 사용자 메시지로 넣어 돌려준다 (AI 호출 없음).
/// 보낼 때만 도는 자동 회상·커뮤니티 플러그인 훅은 들어 있지 않다
pub async fn preview_prompt(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    settings: &SettingsState<AppSetting>,
    conversation_id: &str,
    draft: &str,
) -> std::result::Result<PromptMessage, AppError> {
    compute_context(app, db, settings, conversation_id, draft)
        .await?
        .1
        .ok_or_else(|| AppError::validation("프롬프트가 컨텍스트 한도를 넘어 조립하지 못함", None))
}

/// 컨텍스트 계산 (+ 조립한 프롬프트). `draft`는 이번 사용자 메시지 자리 (사용량 계산은 빈 글)
async fn compute_context(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    settings: &SettingsState<AppSetting>,
    conversation_id: &str,
    draft: &str,
) -> std::result::Result<(crate::commands::chat::ContextUsage, Option<PromptMessage>), AppError> {
    use crate::error::ErrorCode;
    use crate::service::prompt::prompt_manager::{chat_options_from, context_limit_from};

    let conv = get_conversation(db, conversation_id).await?;
    let mut fallback = current_conv_request(settings).map_err(|e| e.downcast::<AppError>().unwrap_or_else(|e| AppError::internal(e.to_string())))?;
    if let Some(a) = app {
        phone_defaults(a, &conv.mode, &mut fallback);
    }
    let character = if conv.character_id.is_empty() {
        None
    } else {
        get_character(db, &conv.character_id).await.ok()
    };
    let char_default = character.as_ref().and_then(|c| c.default_prompt_preset_id.clone());
    let preset_id = conv
        .prompt_preset_id
        .clone()
        .filter(|s| !s.is_empty())
        .or(char_default.filter(|s| !s.is_empty()))
        .or(Some(fallback.preset_id.clone()).filter(|s| !s.is_empty()));
    let preset = PromptManager::load_preset(db, preset_id.as_deref()).await?;
    let limit = preset.as_ref().and_then(|p| context_limit_from(&p.preset)).unwrap_or(DEFAULT_CONTEXT_LIMIT);
    let reserved = preset.as_ref().and_then(|p| chat_options_from(&p.preset).max_tokens).unwrap_or(0);
    let preset_name = preset.as_ref().map(|p| p.preset.name.clone());

    let api_id = conv
        .api_profile_id
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()));
    let active_api = match api_id.as_deref() {
        Some(id) => crate::db::ai_service::get_api_profile(db, id).await.ok(),
        None => None,
    };
    let api_format = active_api.as_ref().map(|p| p.format_type.clone());
    let base_url = active_api.as_ref().map(|p| p.base_url.clone());

    let Some(character) = character else {
        return Ok((
            crate::commands::chat::ContextUsage {
                used: None,
                unsummarized_dropped: 0,
                system: 0,
                system_parts: Default::default(),
                history: 0,
                history_count: 0,
                limit,
                reserved,
                preset_id,
                preset_name,
                api_format,
                base_url,
                plugins: vec![],
                memory_recall: None,
                memory_graph_recall: None,
                summary: None,
                memory_summary: None,
                cache: None,
            },
            None,
        ));
    };

    let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
    let persona = get_persona(db, &persona_id).await.unwrap_or_else(|_| crate::models::conversation::Persona {
        id: persona_id.clone(),
        name: "User".into(),
        alias: None,
        avatar: None,
        avatar_fit: None,
        description: String::new(),
        world_info_ids: vec![],
        tags: vec![],
        color: String::new(),
        is_system_default: false,
        created_at: 0,
        updated_at: 0,
    });
    let (me, other, swap_sides) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;

    let mut context = match ContextManager
        .build_context(
            db,
            ContextRequest {
                conversation_id: conversation_id.to_string(),
                character_id: conv.character_id.clone(),
                persona_id: persona.id.clone(),
                history_limit: HISTORY_FETCH_LIMIT,
            },
        )
        .await
    {
        Ok(ctx) => ctx,
        Err(_) => {
            let messages = crate::db::conversation::get_messages(db, conversation_id, HISTORY_FETCH_LIMIT, None)
                .await
                .unwrap_or_default();
            let mut world_info = crate::db::conversation::get_all_conv_worldinfo_book_with_entries(db, conversation_id, &conv.character_id, &persona.id)
                .await
                .unwrap_or_default();
            let cast = crate::service::chat::cast::active_cast(db, conversation_id, &conv.character_id)
                .await
                .unwrap_or_default();
            world_info.extend(crate::service::chat::cast::cast_world_info(&cast));
            let variables = conv.meta.as_ref().and_then(|m| m.get("variables")).cloned().unwrap_or_else(|| json!({}));
            ChatContext {
                char_name: Some(character.name.clone()),
                user_name: Some(persona.name.clone()),
                character_info: Some(character.description.clone()),
                example_dialogue: character.example_dialogue.clone(),
                main_prompt: character.system_prompt_override.clone().filter(|s| !s.trim().is_empty()),
                persona_info: persona.description.clone(),
                world_info,
                history: messages
                    .into_iter()
                    .filter(|m| !is_hidden(m.meta.as_ref()))
                    .map(|m| crate::models::ai_service::HistoryItem {
                        images: super::super::context_manager::attachments_of(m.meta.as_ref()),
                        role: m.role,
                        content: m.content,
                        source: None,
                        message_id: Some(m.id),
                    })
                    .collect(),
                extra_data: json!({ "variables": variables }),
                ..Default::default()
            }
        }
    };
    if let Some(a) = app {
        with_global_vars(a, &mut context);
    }
    if swap_sides {
        phone_sides::apply_sides(&mut context, &me, &other);
    }

    let preset_prompts = crate::service::app_prompts::PresetPrompts::load(db, preset_id.as_deref().unwrap_or_default()).await;
    let stamp_times =
        app.is_some() && matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone) && super::super::phone_times::enabled();
    if let Some(a) = app {
        apply_preview_turn_rules(a, db, &conv, &me, &other, &mut context).await;
        if matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone) {
            context
                .system_rules
                .extend(phone_sides::group_rule(conv.meta.as_ref(), &me, &other, &preset_prompts));
            if super::super::phone_room::ai_invite_enabled(a) {
                context
                    .system_rules
                    .extend(super::super::phone_room::invite_rule(db, &conv, &other.name, &preset_prompts).await);
            }
        }
        if stamp_times {
            context.system_rules.push(crate::service::app_prompts::phone_message_times(&preset_prompts));
        }
        // AI 메모 규칙 (M49): 보내기와 같게
        if crate::service::memory::ai_notes::enabled(a, &conv) {
            context
                .dynamic_rules
                .push(crate::service::memory::ai_notes::rule(&other.name, &me.name, &preset_prompts));
            crate::service::memory::ai_notes::attach_to_history(db, &conv.id, &mut context.history).await;
        }
    }
    let var_defs = match app {
        Some(a) => ai_var_defs(a, db, &conv.character_id).await,
        None => vec![],
    };
    let base_vars = super::super::vars::current_vars(conv.meta.as_ref());
    let mut memory_summary = apply_memory_summary(app, db, &conv, preset_id.as_deref().unwrap_or_default(), &preset_prompts, &mut context).await;
    let EnrichedContext {
        scene,
        summary_use,
        memory_static_hash,
        ..
    } = enrich_context(
        app,
        db,
        settings,
        &conv,
        &fallback,
        &other,
        preset_id.as_deref(),
        &preset_prompts,
        &var_defs,
        &base_vars,
        None,
        &mut context,
    )
    .await
    .map_err(|e| e.downcast::<AppError>().unwrap_or_else(|e| AppError::internal(e.to_string())))?;
    if let Some(scene) = scene {
        context.dynamic_rules.push(scene.rule(&preset_prompts));
    }
    push_memory_summary(&mut memory_summary, &mut context);

    let regex = RegexProcessor::load(
        db,
        Some(&conv.character_id),
        preset_id.as_deref(),
        RegexMacros {
            char_name: other.name.clone(),
            user_name: me.name.clone(),
        },
    )
    .await?;
    let _ = apply_prompt_regex(&regex, &mut context, "", &[RegexTarget::Prompt]);
    let mut draft = draft.to_string();
    if stamp_times {
        let current = (!draft.trim().is_empty()).then_some((&mut draft, None));
        super::super::phone_times::stamp_history(db, &mut context.history, current).await;
    }

    let raw_chat_count = context
        .history
        .iter()
        .filter(|h| h.source.is_none() && (!h.content.trim().is_empty() || !h.images.is_empty()))
        .count() as u32;
    let (has_volatile_time_macro, has_dynamic_wi_before_chat, has_vars_in_system) = inspect_prefix_volatility(&character, &persona, preset.as_ref(), &context);

    let history_summarized = context.history_summarized;
    let mut built = None;
    let mut system_parts = crate::commands::chat::SystemParts::default();
    let (used, system, history, history_count, stable_prefix_tokens, history_truncated, mid_chat_injection, prefix_hash, prefix_part_hashes) =
        match PromptManager.build(
            PromptRequest {
                context,
                user_message: draft,
                preset_id: preset_id.clone(),
                context_limit: DEFAULT_CONTEXT_LIMIT,
                world_info_ratio: DEFAULT_WORLD_INFO_RATIO,
                generation_type: GenerationType::Normal,
            },
            preset.as_ref(),
        ) {
            Ok(prompt) => {
                let (s, h, c, parts) = count_prompt_parts(&prompt);
                system_parts = parts;
                let truncated = c < raw_chat_count;
                let post_chat = post_chat_sources(preset.as_ref());
                let (stable, mid_inj) = compute_prompt_cache_diag(&prompt, truncated, &post_chat);
                let hash = fixed_prefix_hash(&prompt);
                let part_hashes = fixed_prefix_part_hashes(&prompt);
                built = Some(prompt);
                (Some(s + h), s, h, c, stable, truncated, mid_inj, Some(hash), Some(part_hashes))
            }
            Err(AppError::Validation {
                code: ErrorCode::AiContextOverflow,
                details,
                ..
            }) => {
                let fixed = details.as_ref().and_then(|d| d.get("fixedTokens")).and_then(Value::as_u64).unwrap_or(0) as u32;
                // 넘쳐서 조립 못 함: 나눔은 모르니 모두 기본으로
                system_parts.base = fixed;
                (Some(fixed), fixed, 0, 0, fixed, raw_chat_count > 0, false, None, None)
            }
            Err(e) => return Err(e),
        };

    // 보내기 시점에만 도는 플러그인 훅·자동 회상 및 직전 응답의 실제 캐시 적중 정보 조회
    let community_on = app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::COMMUNITY));
    let memory_graph_on = app.is_some_and(|a| crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::MEMORY_GRAPH));
    let recall_on = app.is_some_and(|a| {
        crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::MEMORY_GRAPH)
            && a.try_state::<SettingsState<crate::models::settings::PluginSetting>>()
                .and_then(|s| s.0.lock().ok().map(|g| g.memory.auto_recall))
                .unwrap_or(false)
            && crate::service::memory::is_eligible(conv.meta.as_ref().map(|m| m.to_string()).as_deref())
    });
    let mut plugins = vec![];
    let mut memory_recall = None;
    let mut memory_graph_recall = None;
    let mut last_cached_tokens = None;
    let mut last_model = None;
    let mut last_response_at = None;
    let mut prefix_changed = false;
    let mut prefix_changed_parts = vec![];
    let mut last_miss_changed_parts = vec![];
    let mut last_miss_gap_ms = None;
    let mut memory_static_changed = false;
    let mut memory_cache_break_reason = None;
    let recent = crate::db::conversation::get_messages(db, conversation_id, 30, None).await.unwrap_or_default();
    // 최근 응답들의 캐시 기록 (오래된 것부터)
    let mut cache_recent: Vec<crate::commands::chat::CacheTurn> = recent
        .iter()
        .rev()
        .filter(|m| m.role == "assistant" && !is_hidden(m.meta.as_ref()))
        .take(10)
        .filter_map(|m| {
            let info = m.meta.as_ref()?.get("info")?;
            let num = |k: &str| info.get(k).and_then(Value::as_u64);
            Some(crate::commands::chat::CacheTurn {
                message_id: m.id.clone(),
                at: info.get("genFinished").and_then(Value::as_i64),
                model: info
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                input_tokens: num("inputTokens"),
                cached_tokens: num("cachedTokens"),
                cache_write_tokens: num("cacheWriteTokens"),
            })
        })
        .collect();
    cache_recent.reverse();
    let mut replies = recent.iter().rev().filter(|m| m.role == "assistant" && !is_hidden(m.meta.as_ref()));
    let last_reply = replies.next();
    let prev_reply = replies.next();
    // 그보다 앞선 응답 중 캐시를 쓴 것이 있었나 (캐싱이 "끊겼다"와 "아직 시작 전"을 가름)
    let had_earlier_hit = prev_reply.into_iter().chain(replies).any(|m| {
        m.meta
            .as_ref()
            .and_then(|v| v.pointer("/info/cachedTokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
    });
    if let Some(m) = last_reply {
        if let Some(meta) = m.meta.as_ref() {
            last_cached_tokens = meta.pointer("/info/cachedTokens").and_then(Value::as_u64);
            last_response_at = meta.pointer("/info/genFinished").and_then(Value::as_i64);
            // 직전 요청의 고정 앞부분과 지금 것이 다르면 다음 요청은 캐시를 새로 만든다 (지문이 없는 옛 응답은 비교하지 않음)
            prefix_changed = match (meta.pointer("/info/prefixHash").and_then(Value::as_str), prefix_hash.as_deref()) {
                (Some(before), Some(now)) => before != now,
                _ => false,
            };
            if prefix_changed {
                if let (Some(before_parts), Some(now_parts)) = (parse_prefix_part_hashes(meta), prefix_part_hashes.as_ref()) {
                    prefix_changed_parts = diff_prefix_parts(&before_parts, now_parts);
                }
            }
            // 앞에서는 캐시를 썼는데 직전 응답이 미적중이면, 바로 앞 응답과 비교해 어떤 블록/시간 간격 때문에 끊겼는지 찾는다
            if had_earlier_hit && last_cached_tokens.unwrap_or(0) == 0 {
                if let Some(prev_meta) = prev_reply.and_then(|p| p.meta.as_ref()) {
                    if let (Some(prev_parts), Some(last_parts)) = (parse_prefix_part_hashes(prev_meta), parse_prefix_part_hashes(meta)) {
                        last_miss_changed_parts = diff_prefix_parts(&prev_parts, &last_parts);
                    }
                    if let (Some(prev_end), Some(last_start)) = (
                        prev_meta.pointer("/info/genFinished").and_then(Value::as_i64),
                        meta.pointer("/info/genStarted").and_then(Value::as_i64),
                    ) {
                        if last_start >= prev_end {
                            last_miss_gap_ms = Some(last_start - prev_end);
                        }
                    }
                }
            }
            if memory_graph_on {
                let prev_static = meta.pointer("/info/staticMemoryHash").and_then(Value::as_str);
                let has_prev_key = meta.pointer("/info/staticMemoryHash").is_some();
                if has_prev_key && prev_static != memory_static_hash.as_deref() {
                    memory_static_changed = true;
                    memory_cache_break_reason = Some(
                        crate::service::memory_graph::static_block::last_change_reason(conversation_id)
                            .map(|r| r.as_str().to_string())
                            .unwrap_or_else(|| "snapshot_changed".to_string()),
                    );
                }
                memory_graph_recall = meta.pointer("/info/memoryGraphRecall").and_then(|v| serde_json::from_value(v.clone()).ok());
            }
            last_model = meta
                .pointer("/info/model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if community_on {
                plugins = meta
                    .pointer("/info/pluginPrompt")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
            }
            if recall_on {
                memory_recall = meta.pointer("/info/memoryRecall").and_then(|v| serde_json::from_value(v.clone()).ok());
            }
        }
    }

    // 요약이 켜졌는데 예산 때문에 빠진 메시지 = 아직 요약 안 돼 원문도 요약도 들어가지 않는 메시지 (M79)
    let unsummarized_dropped = if history_summarized {
        raw_chat_count.saturating_sub(history_count)
    } else {
        0
    };
    let usage = crate::commands::chat::ContextUsage {
        used,
        unsummarized_dropped,
        system,
        system_parts,
        history,
        history_count,
        limit,
        reserved,
        preset_id,
        preset_name,
        api_format,
        base_url,
        plugins,
        memory_recall,
        memory_graph_recall,
        summary: summary_use,
        memory_summary,
        cache: Some(crate::commands::chat::ContextCacheDiag {
            stable_prefix_tokens,
            history_truncated,
            mid_chat_injection,
            has_volatile_time_macro,
            has_dynamic_wi_before_chat,
            has_vars_in_system,
            last_cached_tokens,
            last_model,
            last_response_at,
            prefix_changed,
            prefix_changed_parts,
            last_miss_changed_parts,
            last_miss_gap_ms,
            had_earlier_hit,
            memory_static_changed,
            memory_cache_break_reason,
            recent: cache_recent,
        }),
    };
    Ok((usage, built))
}

/// 요약이 덮은 원문을 history에서 뺀다 (간단: 대화 요약이 덮은 데까지, 고급: 유효 요약 조각이 덮은 메시지 모두).
/// 요약이 새로 돌 때만 빠지는 범위가 바뀌므로 그 사이 턴에는 대화 기록의 시작이 그대로다(프롬프트 캐시 유지).
/// 회상 창이 줄어든 history 기준이 되도록 `recall_setup` 전에 부른다. 고급 방식의 줄거리 블록을 돌려주고, `push_memory_summary`로 정적 블록 뒤에 넣는다
pub(super) async fn apply_memory_summary(
    app: Option<&AppHandle>,
    db: &crate::db::conn::DbPool,
    conv: &crate::models::conversation::Conversation,
    preset_id: &str,
    preset_prompts: &crate::service::app_prompts::PresetPrompts,
    context: &mut ChatContext,
) -> Option<crate::service::memory_graph::summarize::SummaryApplied> {
    let a = app?;
    if crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::SUMMARY) {
        crate::service::summary::exclude_covered(db, &conv.id, &mut context.history).await;
        context.history_summarized = true;
    }
    if !crate::sys::plugins::is_enabled(a, crate::sys::plugins::id::MEMORY_GRAPH) {
        return None;
    }
    context.history_summarized = true;
    let (keep_raw, state_snapshot) = {
        use tauri::Manager;
        a.try_state::<crate::sys::settings::SettingsState<crate::models::settings::PluginSetting>>()
            .and_then(|s| s.0.lock().ok().map(|p| (p.memory_graph.keep_raw(), p.memory_graph.state_snapshot)))
            .unwrap_or((8, false))
    };
    // 줄거리 블록 상한은 프리셋 컨텍스트 크기에 맞춘다 (M89)
    let (limit, _) = crate::service::summary::hooks::preset_of(db, preset_id).await;
    let opts = crate::service::memory_graph::summarize::ApplyOptions {
        keep_raw,
        state_snapshot,
        story_max_tokens: crate::service::memory_graph::summarize::story_cap(limit),
    };
    crate::service::memory_graph::summarize::apply_to_context(db, &conv.id, preset_prompts, &opts, context).await
}

/// 줄거리 블록을 기억 블록 끝(정적 기억 블록 뒤, 대화 기록 바로 앞)에 넣는다
pub(super) fn push_memory_summary(applied: &mut Option<crate::service::memory_graph::summarize::SummaryApplied>, context: &mut ChatContext) {
    if let Some(block) = applied.as_mut().and_then(|a| a.block.take()) {
        context.memory_blocks.push(("summary".into(), block));
    }
}

/// 자동 회상에 필요한 것 (3-C-5)
pub(super) struct RecallPlan {
    pub(super) cfg: crate::models::settings::MemorySetting,
    pub(super) profile: crate::models::ai_service::ApiProfiles,
    pub(super) window: std::collections::HashSet<String>,
    pub(super) reuse: Option<Vec<crate::service::memory::recall::MemoryRef>>,
    pub(super) last_assistant: Option<String>,
}

/// 켜져 있고 쓸 수 있을 때만 계획을 만든다 (꺼져 있으면 아무것도 읽지 않음). 다시 만들기는 이전 응답에서 떠올린 참조를 이어 쓴다
pub(super) async fn recall_setup(
    app: &AppHandle,
    db: &crate::db::conn::DbPool,
    conv: &crate::models::conversation::Conversation,
    kind: &TurnKind,
    target: &Option<Message>,
    context: &ChatContext,
    preset_id: &str,
) -> Option<RecallPlan> {
    use crate::service::memory::{self, recall::RecallMeta};
    if !crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::MEMORY_GRAPH) {
        return None;
    }
    let cfg = app
        .try_state::<SettingsState<crate::models::settings::PluginSetting>>()?
        .0
        .lock()
        .ok()?
        .memory
        .clone();
    if !cfg.auto_recall || !memory::is_eligible(conv.meta.as_ref().map(|m| m.to_string()).as_deref()) {
        return None;
    }
    let profile_id = memory::check_config(&cfg).ok()?;
    let profile = app.state::<Arc<AiService>>().load_profile(&profile_id).await.ok()?;
    let reuse = match (kind, target) {
        (TurnKind::Regenerate { .. }, Some(old)) => {
            let prev: Option<RecallMeta> = old
                .meta
                .as_ref()
                .and_then(|m| m.pointer("/info/memoryRecall"))
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            Some(prev.filter(|m| m.status == "used").map(|m| m.hits).unwrap_or_default())
        }
        (TurnKind::Regenerate { .. }, None) => Some(vec![]),
        _ => None,
    };
    let loaded = PromptManager::load_preset(db, Some(preset_id)).await.ok().flatten();
    let limit = loaded
        .as_ref()
        .and_then(|p| crate::service::prompt::prompt_manager::context_limit_from(&p.preset))
        .unwrap_or(DEFAULT_CONTEXT_LIMIT);
    let hist: Vec<(Option<String>, usize)> = context
        .history
        .iter()
        .map(|h| (h.message_id.clone(), crate::service::prompt::token::count_tokens(&h.content)))
        .collect();
    let window = memory::recall::window_ids(&hist, limit as usize);
    let last_assistant = context.history.last().filter(|h| h.role == "assistant").map(|h| h.content.clone());
    Some(RecallPlan {
        cfg,
        profile,
        window,
        reuse,
        last_assistant,
    })
}

#[cfg(test)]
mod phone_status_tests {
    use super::super::super::schedule::{Band, CharSchedule, ScheduleStatus};
    use super::super::super::schedule_edit::ParticipantSchedule;
    use super::TurnScheduleState;

    fn state(schedule_rule: Option<String>) -> TurnScheduleState {
        TurnScheduleState {
            life_sched: CharSchedule::default(),
            participants: vec![ParticipantSchedule {
                key: "c1".into(),
                name: "세라".into(),
                aliases: vec![],
                slots: vec![],
                status: ScheduleStatus {
                    activity: "수업".into(),
                    busy: 70,
                    sleep: false,
                    band: Band::Busy,
                },
            }],
            all_people: vec![],
            other_key: Some("c1".into()),
            host: "conv".into(),
            is_multi: false,
            schedule_wm: 0,
            schedule_edit_enabled: false,
            schedule_rule,
            appointment_rule: None,
        }
    }

    #[test]
    fn phone_gets_schedule_status_without_reply_life() {
        let r = state(None).phone_status_rule(true, false).expect("status");
        assert!(r.contains("세라") && r.contains("수업"), "{r}");
        // 생활감 규칙이나 일과 고치기 규칙이 이미 지금 상태를 주면, 일반 대화면 넣지 않음
        assert!(state(None).phone_status_rule(true, true).is_none());
        assert!(state(Some("edit".into())).phone_status_rule(true, false).is_none());
        assert!(state(None).phone_status_rule(false, false).is_none());
    }
}
