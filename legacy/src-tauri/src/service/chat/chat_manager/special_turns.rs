//! 특수 턴 실행: 대필(`ghost`) · 조용한 생성(`quiet_gen`) · 폰 엿보기(`peek`) (감사 A-01 분리).
use super::*;

impl ChatManager {
    /// 대필 (5-D, ADR-018): 사용자의 다음 대사를 사용자의 말투로 쓴다. 메시지로 저장하지 않고 글만 돌려준다 (화면이 입력칸에 채움).
    /// 컨텍스트는 보통 응답과 같지만 자동 회상·정규식·linter·커뮤니티 프롬프트 훅은 거치지 않는다.
    /// 프리셋의 뒤쪽 블록(지침·prefill)이 마지막 말이 되지 않게, 지시를 **맨 끝 user 메시지**로 붙이고 끝의 assistant prefill은 뗀다.
    #[allow(clippy::too_many_arguments)]
    pub async fn ghost(
        &self,
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        settings: &SettingsState<AppSetting>,
        conversation_id: &str,
        brief: Option<String>,
        cfg: &crate::models::settings::GhostSetting,
        channel: Option<Channel<StreamPayload>>,
        cancel: &CancellationToken,
    ) -> Result<String> {
        let conv = match get_conversation(db, conversation_id).await {
            Ok(c) => c,
            Err(sqlx::Error::RowNotFound) => return Err(AppError::not_found("대화를 찾을 수 없음").into()),
            Err(e) => return Err(AppError::from(e).into()),
        };
        reject_read_mode(&conv)?;
        let mut fallback = current_conv_request(settings)?;
        phone_defaults(app, &conv.mode, &mut fallback);
        let api_profile_id = cfg
            .api_profile_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(conv.api_profile_id.clone().filter(|s| !s.is_empty()))
            .or(Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()))
            .ok_or_else(|| AppError::validation("API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None))?;
        let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
        if conv.character_id.is_empty() {
            return Err(AppError::validation("캐릭터가 지워진 대화", None).into());
        }
        let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
        let persona = get_persona(db, &persona_id).await.map_err(AppError::from)?;
        let preset_id = conv
            .prompt_preset_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| fallback.preset_id.clone());
        // 나/상대: 캐릭터 폰이면 주인 캐릭터와 연락처 — "내 대사"는 `me`의 것
        let (me, other, swap_sides) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;

        let mut context = ContextManager
            .build_context(
                db,
                ContextRequest {
                    conversation_id: conversation_id.to_string(),
                    character_id: conv.character_id.clone(),
                    persona_id: persona_id.clone(),
                    history_limit: HISTORY_FETCH_LIMIT,
                },
            )
            .await?;
        with_global_vars(app, &mut context);
        if swap_sides {
            phone_sides::apply_sides(&mut context, &me, &other);
        }
        let preset_prompts = crate::service::app_prompts::PresetPrompts::load(db, &preset_id).await;
        if matches!(ConversationMode::parse_or_default(&conv.mode), ConversationMode::Phone) {
            let stickers = super::super::phone_extras::sticker_names(app, conv.meta.as_ref());
            context.system_rules.push(super::super::phone_extras::rule(&other.name, &me.name, &stickers));
            context
                .system_rules
                .extend(phone_sides::group_rule(conv.meta.as_ref(), &me, &other, &preset_prompts));
        }
        let var_defs = ai_var_defs(app, db, &conv.character_id).await;
        let base_vars = super::super::vars::current_vars(conv.meta.as_ref());
        // 고급 기억: 보내기와 같은 원문 제외·줄거리 블록
        let mut memory_summary = super::context_preview::apply_memory_summary(Some(app), db, &conv, &preset_id, &preset_prompts, &mut context).await;
        let _ = super::context_preview::enrich_shared_context(
            Some(app),
            db,
            &conv,
            &fallback,
            Some(preset_id.as_str()),
            &preset_prompts,
            &var_defs,
            &base_vars,
            None,
            &mut context,
        )
        .await;
        super::context_preview::push_memory_summary(&mut memory_summary, &mut context);
        // 다인봇: 보내기와 같은 블록 (메인 캐릭터 감정 포함 — 프롬프트가 같아야 캐시도 맞음)
        let char_emotions = char_emotion_keys(app, db, settings, &conv, &other).await;
        let cast_members = super::super::cast::insert_multi_char(db, &conv, &char_emotions, &preset_prompts, &mut context).await;
        if let Some(rule) = super::super::vars::prompt_rule(&var_defs, &base_vars, &preset_prompts) {
            context.util_prompts.insert("vars".into(), rule);
        }
        let history: Vec<(String, String)> = context.history.iter().map(|h| (h.role.clone(), h.content.clone())).collect();
        // 여러 캐릭터 대화: 출연진 이름으로도 자른다 (AI가 그 사람 몫을 이어 쓴 것)
        let cast = super::super::cast::cast_names(&cast_members);
        let samples = super::super::ghost::style_samples(&history);
        let instruction = super::super::ghost::build_instruction(&me.name, &other.name, brief.as_deref(), &samples, cfg, &preset_prompts);

        // 프롬프트: 입력 없이(user_message 비움) Impersonate로 짜서 프리셋이 대필용 블록을 고르게 하고, 마지막에 지시를 붙인다
        let mut prompt = PromptManager
            .build_with_db(
                db,
                PromptRequest {
                    context,
                    user_message: String::new(),
                    preset_id: Some(preset_id),
                    context_limit: DEFAULT_CONTEXT_LIMIT,
                    world_info_ratio: DEFAULT_WORLD_INFO_RATIO,
                    generation_type: GenerationType::Impersonate,
                },
            )
            .await?;
        super::super::ghost::finish_prompt(&mut prompt, instruction, &cfg.length, channel.is_some());

        let ai = app
            .try_state::<Arc<AiService>>()
            .ok_or_else(|| AppError::internal("AiService가 초기화되지 않았습니다"))?
            .inner()
            .clone();
        let response = ai
            .generate(
                AiRequest {
                    profile_id: api_profile_id,
                    // 대필 API를 따로 정했으면 대필 모델(비우면 그 API의 기본), 아니면 이 대화의 모델
                    model: if cfg.api_profile_id.as_deref().is_some_and(|s| !s.is_empty()) {
                        Some(cfg.model.trim().to_string()).filter(|m| !m.is_empty())
                    } else {
                        conv_model(&conv)
                    },
                    prompt,
                },
                cancel,
                |d| {
                    if let Some(ch) = &channel {
                        let _ = ch.send(StreamPayload { chunk: d.to_string() });
                    }
                },
            )
            .await?;
        let others: Vec<&str> = std::iter::once(other.name.as_str()).chain(cast.iter().map(String::as_str)).collect();
        super::super::ghost::clean_output(&response.content, &me.name, &others)
            .ok_or_else(|| AppError::validation("대필 결과가 비어 있음 — 다시 눌러 보세요", None).into())
    }

    /// 슬래시 커맨드 /gen (5-E-20-5): 이 대화의 맥락(프리셋·캐릭터·기록·메모) 끝에 지시를 붙여 글만 받는다.
    /// 메시지로 저장하지 않는다 (스크립트가 결과를 어떻게 쓸지 정함).
    #[allow(clippy::too_many_arguments)]
    pub async fn quiet_gen(
        &self,
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        settings: &SettingsState<AppSetting>,
        conversation_id: &str,
        instruction: &str,
        raw: Option<Option<String>>,
        cancel: &CancellationToken,
    ) -> Result<(String, bool, Value)> {
        let conv = match get_conversation(db, conversation_id).await {
            Ok(c) => c,
            Err(sqlx::Error::RowNotFound) => return Err(AppError::not_found("대화를 찾을 수 없음").into()),
            Err(e) => return Err(AppError::from(e).into()),
        };
        reject_read_mode(&conv)?;
        let mut fallback = current_conv_request(settings)?;
        phone_defaults(app, &conv.mode, &mut fallback);
        let fb_model = fallback.model.clone();
        let (profile_id, prompt) = match raw {
            // /genraw: 대화 맥락 없이 (system=이 있으면 시스템 글 + 지시만)
            Some(system) => raw_prompt(&conv, fallback, instruction, system.as_deref())?,
            None => quiet_prompt(db, Some(app), &conv, fallback, instruction).await?,
        };
        // 보낸 프롬프트 (QR로 만든 메시지에도 '보낸 프롬프트'를 남기게, 5-E-20-6-10)
        let sent = serde_json::to_value(&prompt).unwrap_or(Value::Null);
        let ai = app
            .try_state::<Arc<AiService>>()
            .ok_or_else(|| AppError::internal("AiService가 초기화되지 않았습니다"))?
            .inner()
            .clone();
        let response = ai
            .generate(
                AiRequest {
                    profile_id,
                    model: conv_model(&conv).or(fb_model),
                    prompt,
                },
                cancel,
                |_| {},
            )
            .await?;
        // 응답 길이 한도에서 잘렸는가 (5-E-20-6-6)
        Ok((response.content.trim().to_string(), is_truncated(response.finish_reason.as_deref()), sent))
    }

    /// 폰 엿보기: 두 사람 몫을 AI가 모두 이어서 쓰고, 말풍선 메시지로 나눠 저장한다.
    /// 취소되면 받은 데까지 나눠 저장한다.
    pub async fn peek(
        &self,
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        settings: &SettingsState<AppSetting>,
        conversation_id: &str,
        channel: Option<Channel<StreamPayload>>,
        cancel: &CancellationToken,
    ) -> Result<Vec<Message>> {
        let conv = match get_conversation(db, conversation_id).await {
            Ok(c) => c,
            Err(sqlx::Error::RowNotFound) => return Err(AppError::not_found("대화를 찾을 수 없음").into()),
            Err(e) => return Err(AppError::from(e).into()),
        };
        if conv.mode != "phone" {
            return Err(AppError::validation("엿보기는 폰 대화에서만 됨", None).into());
        }
        let mut fallback = current_conv_request(settings)?;
        phone_defaults(app, &conv.mode, &mut fallback);
        let api_profile_id = conv
            .api_profile_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()))
            .ok_or_else(|| AppError::validation("API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None))?;
        let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
        let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
        let persona = get_persona(db, &persona_id).await.map_err(AppError::from)?;
        let preset_id = conv
            .prompt_preset_id
            .clone()
            .filter(|s| !s.is_empty())
            .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| fallback.preset_id.clone());
        let (me, other, _) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;
        if other.kind == "group" {
            return Err(AppError::validation("단체 채팅방은 엿볼 수 없습니다", None).into());
        }

        let mut context = ContextManager
            .build_context(
                db,
                ContextRequest {
                    conversation_id: conversation_id.to_string(),
                    character_id: conv.character_id.clone(),
                    persona_id: persona_id.clone(),
                    history_limit: HISTORY_FETCH_LIMIT,
                },
            )
            .await?;
        with_global_vars(app, &mut context);
        phone_sides::apply_sides(&mut context, &me, &other);
        phone_sides::peek_history(&mut context.history, &me, &other);
        for item in context.history.iter_mut() {
            item.content = strip_cg_tags(&item.content);
        }
        let preset_prompts = crate::service::app_prompts::PresetPrompts::load(db, &preset_id).await;
        let stickers = super::super::phone_extras::sticker_names(app, conv.meta.as_ref());
        context.system_rules.push(super::super::phone_extras::rule(&other.name, &me.name, &stickers));
        let var_defs = ai_var_defs(app, db, &conv.character_id).await;
        let base_vars = super::super::vars::current_vars(conv.meta.as_ref());
        let mut memory_summary = super::context_preview::apply_memory_summary(Some(app), db, &conv, &preset_id, &preset_prompts, &mut context).await;
        let _ = super::context_preview::enrich_shared_context(
            Some(app),
            db,
            &conv,
            &fallback,
            Some(preset_id.as_str()),
            &preset_prompts,
            &var_defs,
            &base_vars,
            None,
            &mut context,
        )
        .await;
        super::context_preview::push_memory_summary(&mut memory_summary, &mut context);
        // 엿보기 요약 (5-H-5, ADR-034 ⓒ): 요약 플러그인이 켜졌고 일반 대화와 이어졌을 때만 — 보낼 곳이 없으면 토큰만 늚
        let with_summary = crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::SUMMARY)
            && !super::super::link::related(db, &conv).await.unwrap_or_default().is_empty();
        // 지시 글은 앱 프롬프트 peekSummary (프리셋 > 전역 > 기본값, 5-H-9)
        let summary_rule = with_summary.then(|| crate::service::app_prompts::peek_summary(&preset_prompts));
        // 엿보기 전용 규칙은 dynamic_rules에 두어 일반 폰 대화의 정적 시스템 앞부분(Breakpoint 1) 캐시를 공유한다
        context.dynamic_rules.push(phone_sides::peek_rule(&me, &other, summary_rule.as_deref()));

        let gen_started = now_ms();
        let mut received = String::new();
        let streaming = channel.is_some();
        let outcome = {
            let mut sink = |delta: &str| {
                received.push_str(delta);
                if let Some(ch) = &channel {
                    let _ = ch.send(StreamPayload { chunk: delta.to_string() });
                }
            };
            self.generate_with(
                app,
                db,
                api_profile_id.clone(),
                conv_model(&conv).or_else(|| fallback_model(&conv, &fallback.model)),
                conv_effort(conv.meta.as_ref(), fallback.reasoning_effort.as_deref()),
                Some(preset_id.clone()),
                context,
                format!("(Continue the messenger chat between {} and {})", me.name, other.name),
                GenerationType::Normal,
                cancel,
                streaming,
                &mut sink,
            )
            .await
        };
        let (raw, model, cancelled) = match outcome {
            Ok((AiResponse { content, model, .. }, _)) => (content, model, false),
            Err(_) if cancel.is_cancelled() && !received.trim().is_empty() => (received, String::new(), true),
            Err(e) => return Err(e),
        };
        let info = json!({
            "apiProfileId": api_profile_id,
            "presetId": preset_id,
            "model": model,
            "genStarted": gen_started,
            "genFinished": now_ms(),
            "cancelled": cancelled,
            "peek": true,
        });

        // <summary>는 말풍선에 보이지 않게 떼어 마지막 엿보기 메시지 meta(peekSummary)에 둔다
        let (raw, peek_summary) = phone_sides::take_peek_summary(&raw);
        let peek_summary = peek_summary.filter(|_| with_summary);
        let lines = phone_sides::parse_peek(&strip_cg_tags(&raw), &me.name, &other.name);
        let last = lines.len().saturating_sub(1);
        let mut saved = vec![];
        for (i, (mine, text)) in lines.into_iter().enumerate() {
            let side: &Side = if mine { &me } else { &other };
            let role = if mine { "user" } else { "assistant" };
            let msg = chat_ui::push_message(
                db,
                MessageInput {
                    conversation_id: conversation_id.to_string(),
                    seq: 0,
                    role: role.into(),
                    name: Some(side.name.clone()),
                    content: text,
                    character_id: side.character_id().map(str::to_string),
                    meta: Some({
                        let mut m = json!({
                            "sender": { "type": role, "name": side.name, "id": side.id, "kind": side.kind },
                            "info": info,
                        });
                        if let (true, Some(s)) = (i == last, &peek_summary) {
                            m["peekSummary"] = json!(s);
                        }
                        m
                    }),
                },
            )
            .await
            .map_err(AppError::from)?;
            saved.push(msg);
        }
        if saved.is_empty() {
            return Err(AppError::validation("AI가 메시지를 쓰지 않았음. 다시 시도해 보세요", None).into());
        }
        Ok(saved)
    }
}

/// /genraw 프롬프트: 맥락 없이 지시만 (system=이 있으면 그 앞에 시스템 글). (API 프로필 id, 프롬프트)
pub(super) fn raw_prompt(
    conv: &crate::models::conversation::Conversation,
    fallback: ChatRequest,
    instruction: &str,
    system: Option<&str>,
) -> Result<(String, crate::models::ai_service::PromptMessage)> {
    use crate::models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole};
    let api_profile_id = conv
        .api_profile_id
        .clone()
        .filter(|s| !s.is_empty())
        .or(Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()))
        .ok_or_else(|| AppError::validation("API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None))?;
    let item = |role, content: &str| PromptMessageItem {
        role,
        content: content.to_string(),
        token: 0,
        images: vec![],
        source: Some(crate::models::ai_service::PromptSource::of("qr")),
    };
    let mut messages = vec![];
    if let Some(s) = system.map(str::trim).filter(|s| !s.is_empty()) {
        messages.push(item(PromptRole::System, s));
    }
    messages.push(item(PromptRole::User, instruction));
    Ok((
        api_profile_id,
        PromptMessage {
            chat_options: ChatOptions {
                stream: false,
                ..Default::default()
            },
            messages,
        },
    ))
}

/// /gen 프롬프트: 대화 맥락(Quiet 생성 유형) + 맨 끝 사용자 차례에 지시. (API 프로필 id, 프롬프트)
pub(super) async fn quiet_prompt(
    db: &crate::db::conn::DbPool,
    app: Option<&AppHandle>,
    conv: &crate::models::conversation::Conversation,
    fallback: ChatRequest,
    instruction: &str,
) -> Result<(String, crate::models::ai_service::PromptMessage)> {
    let api_profile_id = conv
        .api_profile_id
        .clone()
        .filter(|s| !s.is_empty())
        .or(Some(fallback.api_profile_id.clone()).filter(|s| !s.is_empty()))
        .ok_or_else(|| AppError::validation("API를 먼저 고르세요 (대화 설정 또는 설정 > API 키)", None))?;
    let persona_id = resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
    if conv.character_id.is_empty() {
        return Err(AppError::validation("캐릭터가 지워진 대화", None).into());
    }
    let character = get_character(db, &conv.character_id).await.map_err(AppError::from)?;
    let persona = get_persona(db, &persona_id).await.map_err(AppError::from)?;
    let (me, other, swap_sides) = phone_sides::sides(db, conv.meta.as_ref(), &character, &persona).await?;
    let preset_id = conv
        .prompt_preset_id
        .clone()
        .filter(|s| !s.is_empty())
        .or(character.default_prompt_preset_id.clone().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| fallback.preset_id.clone());
    let mut context = ContextManager
        .build_context(
            db,
            ContextRequest {
                conversation_id: conv.id.clone(),
                character_id: conv.character_id.clone(),
                persona_id,
                history_limit: HISTORY_FETCH_LIMIT,
            },
        )
        .await?;
    if let Some(app) = app {
        with_global_vars(app, &mut context);
    }
    if swap_sides {
        phone_sides::apply_sides(&mut context, &me, &other);
    }
    let preset_prompts = crate::service::app_prompts::PresetPrompts::load(db, &preset_id).await;
    let var_defs = match app {
        Some(a) => ai_var_defs(a, db, &conv.character_id).await,
        None => vec![],
    };
    let base_vars = super::super::vars::current_vars(conv.meta.as_ref());
    // 고급 기억: 보내기와 같은 원문 제외·줄거리 블록
    let mut memory_summary = super::context_preview::apply_memory_summary(app, db, conv, &preset_id, &preset_prompts, &mut context).await;
    let _ = super::context_preview::enrich_shared_context(
        app,
        db,
        conv,
        &fallback,
        Some(preset_id.as_str()),
        &preset_prompts,
        &var_defs,
        &base_vars,
        None,
        &mut context,
    )
    .await;
    super::context_preview::push_memory_summary(&mut memory_summary, &mut context);
    if let Some(rule) = super::super::vars::prompt_rule(&var_defs, &base_vars, &preset_prompts) {
        context.util_prompts.insert("vars".into(), rule);
    }
    // 마지막 AI 답장도 맥락이라 지우지 않는다 (대필과 달리 이어 쓸 자리가 아님).
    // 지시를 user_message로 넘겨 월드인포 키워드 스캔·토큰 예산에 포함시키고, Quiet 생성이므로 프롬프트 맨 끝에 붙인다.
    let mut prompt = PromptManager
        .build_with_db(
            db,
            PromptRequest {
                context,
                user_message: instruction.to_string(),
                preset_id: Some(preset_id),
                context_limit: DEFAULT_CONTEXT_LIMIT,
                world_info_ratio: DEFAULT_WORLD_INFO_RATIO,
                generation_type: GenerationType::Quiet,
            },
        )
        .await?;
    prompt.chat_options.stream = false;
    Ok((api_profile_id, prompt))
}
