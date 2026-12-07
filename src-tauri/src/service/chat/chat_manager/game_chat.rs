//! 게임 대화 턴 (`ChatManager::game_chat`) 및 세션 마지막 프롬프트 캐시 (감사 A-01 분리).
use super::*;

/// 게임 대화를 어느 세션 설정으로 부를지 (비운 값은 앱 기본값)
pub struct GameChatTarget {
    pub session_id: String,
    pub api_profile_id: Option<String>,
    pub prompt_preset_id: Option<String>,
    /// 이 플레이에서 고른 모델 (ADR-020). 플레이에 API가 정해져 있을 때만 쓴다
    pub model: Option<String>,
}

#[derive(Clone)]
pub(crate) struct LastGamePrompt {
    pub prompt: PromptMessage,
    pub cached_tokens: Option<u64>,
    pub model: String,
}

/// 게임 세션별 마지막으로 보낸 프롬프트 (컨텍스트 사용량 표시용, 앱을 끄면 사라짐)
pub(crate) static LAST_GAME_PROMPT: LazyLock<Mutex<HashMap<String, LastGamePrompt>>> = LazyLock::new(Default::default);

impl ChatManager {
    /// 게임 대화: 컨텍스트는 GameRuntime(game::npc)이 만들어 넘긴다.
    pub async fn game_chat(
        &self,
        app: AppHandle,
        state: &State<'_, AppState>,
        settings: &State<'_, SettingsState<AppSetting>>,
        _game_conversation_id: String,
        message: String,
        context: ChatContext,
        on_delta: Option<&mut (dyn FnMut(&str) + Send)>,
        target: GameChatTarget,
    ) -> Result<String> {
        let chat_req = current_conv_request(settings)?;
        let session_api = target.api_profile_id.filter(|s| !s.is_empty());
        let game_model = game_model(session_api.as_deref(), target.model, &chat_req.api_profile_id, chat_req.model.clone());
        let effort = conv_effort(None, chat_req.reasoning_effort.as_deref());
        let profile = session_api.unwrap_or(chat_req.api_profile_id);
        let preset = target.prompt_preset_id.filter(|s| !s.is_empty()).unwrap_or(chat_req.preset_id);
        // 스트리밍: 받은 조각은 호출자(game::npc)가 태그를 걸러 화면으로 보낸다
        let streaming = on_delta.is_some();
        let mut noop = |_: &str| {};
        let sink: &mut (dyn FnMut(&str) + Send) = match on_delta {
            Some(f) => f,
            None => &mut noop,
        };
        // 작업으로 실행: 실행 기록·사용량에 남고, 실행 중 목록에서 멈출 수 있다
        let tasks = app
            .try_state::<Arc<crate::task::TaskManager>>()
            .ok_or_else(|| AppError::internal("TaskManager가 초기화되지 않았습니다"))?
            .inner()
            .clone();
        let job = crate::task::CreateTaskRequest::inline(
            crate::task::TaskType::GameDialogue,
            crate::task::TaskOwner::Game,
            crate::sys::plugins::id::GAME,
            "게임 대사",
            false,
        )
        .owner_ref(target.session_id.clone());
        let (response, prompt) = tasks
            .run_inline(job, |cancel| async move {
                self.generate_with(
                    &app,
                    &state.db,
                    profile,
                    game_model,
                    effort,
                    Some(preset),
                    context,
                    message,
                    GenerationType::Normal,
                    &cancel,
                    streaming,
                    sink,
                )
                .await
                .map_err(crate::commands::chat::into_app_error)
            })
            .await?;
        if let Ok(mut map) = LAST_GAME_PROMPT.lock() {
            map.insert(
                target.session_id,
                LastGamePrompt {
                    prompt,
                    cached_tokens: response.cached_tokens,
                    model: response.model.clone(),
                },
            );
        }
        Ok(response.content)
    }

    /// 프롬프트를 만들고 AI를 부른다. 보낸 프롬프트도 함께 돌려준다 ("보낸 컨텍스트 보기").
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn generate_with(
        &self,
        app: &AppHandle,
        db: &crate::db::conn::DbPool,
        profile_id: String,
        model: Option<String>,
        effort: Option<String>,
        preset_id: Option<String>,
        context: ChatContext,
        message: String,
        generation_type: GenerationType,
        cancel: &CancellationToken,
        stream: bool,
        on_delta: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(AiResponse, PromptMessage)> {
        let mut prompt = PromptManager
            .build_with_db(
                db,
                PromptRequest {
                    context,
                    user_message: message,
                    preset_id,
                    context_limit: DEFAULT_CONTEXT_LIMIT,
                    world_info_ratio: DEFAULT_WORLD_INFO_RATIO,
                    generation_type,
                },
            )
            .await?;
        // 프리셋에서 스트리밍을 꺼 두었으면 채널이 있어도 비스트리밍으로 보낸다
        prompt.chat_options.stream = stream && prompt.chat_options.stream;
        // 대화에서 고른 추론 강도가 프리셋 값보다 앞선다 (5-E-7). 모델이 받지 않는 값이면 AiService가 거른다
        if let Some(e) = effort {
            prompt.chat_options.reasoning_effort = Some(e);
        }
        // 대화 응답만 캐시 지점을 넣는다 (요약·추출 같은 한 번짜리 호출은 다시 읽지 않아 쓰기 비용만 듦)
        prompt.chat_options.prompt_cache = crate::sys::plugins::is_enabled(app, crate::sys::plugins::id::PROMPT_CACHE);

        let ai = app
            .try_state::<Arc<AiService>>()
            .ok_or_else(|| AppError::internal("AiService가 초기화되지 않았습니다"))?
            .inner()
            .clone();

        let response = ai
            .generate(
                AiRequest {
                    profile_id,
                    model,
                    prompt: prompt.clone(),
                },
                cancel,
                |d| on_delta(d),
            )
            .await?;
        Ok((response, prompt))
    }
}
