//! 대화 기록 및 월드 인포, system role을 가져오는 매니저
//! 게임 NPC 대화의 컨텍스트는 game::npc가 따로 만든다
//! return: ChatContext
use crate::{
    db::{conn::DbPool, conversation::*},
    error::Result,
    models::ai_service::{ChatContext, ContextRequest, HistoryItem},
};

pub struct ContextManager;
impl ContextManager {
    pub async fn build_context(&self, pool: &DbPool, request: ContextRequest) -> Result<ChatContext> {
        // chat history 불러오기
        let (character, persona, messages, mut world_info, conv) = futures::try_join!(
            get_character(pool, &request.character_id),
            get_persona(pool, &request.persona_id),
            get_messages(pool, &request.conversation_id, request.history_limit, None),
            get_all_conv_worldinfo_book_with_entries(pool, &request.conversation_id, &request.character_id, &request.persona_id),
            get_conversation(pool, &request.conversation_id)
        )?;
        // 다인봇 출연진 설명 (M46): 스위치가 켜졌을 때 로어북처럼 상시·키워드로
        let cast = crate::service::chat::cast::active_cast(pool, &request.conversation_id, &request.character_id).await?;
        world_info.extend(crate::service::chat::cast::cast_world_info(&cast));
        // 이 대화의 변수 ({{getvar::x}}, ADR-029). 전역 변수는 설정에 있어 부르는 쪽이 넣는다 (with_global_vars)
        let variables = conv
            .meta
            .as_ref()
            .and_then(|m| m.get("variables"))
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));

        let now_ms = chrono::Utc::now().timestamp_millis();
        // 숨긴 메시지(meta.hidden, SillyTavern의 is_system)는 화면에만 남고 AI에게는 보내지 않는다
        let history = messages
            .into_iter()
            .filter(|m| !is_hidden(m.meta.as_ref()))
            // 미리 쓴 선톡·미도착 지연 답장: 보일 시각 전에는 AI 기록에도 없다
            .filter(|m| !crate::service::chat::phone_life::pending_delivery(m.meta.as_ref(), now_ms))
            // 읽씹(5-A-5): 글 없는 응답은 AI에게 보내지 않는다
            .filter(|m| {
                !m.meta
                    .as_ref()
                    .and_then(|v| v.pointer("/info/seenOnly"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            })
            .map(|m| HistoryItem {
                images: attachments_of(m.meta.as_ref()),
                // 송금 카드는 지금 상태를 붙여서 (5-K-2)
                // 사용자 삽화는 AI에 보내지 않는다 (5-O-4)
                content: crate::service::chat::phone_extras::with_transfer_status(&crate::service::chat::illust::strip(&m.content), m.meta.as_ref()),
                role: m.role,
                source: None,
                message_id: Some(m.id),
            })
            .collect();

        // 현재 대화 중인 캐릭터의 데이터 불러오기
        Ok(ChatContext {
            user_images: vec![],
            image_prompt: None,
            image_keys: None,
            util_prompts: Default::default(),
            phone_link: None,
            phone_clock: None,
            memory_blocks: vec![],
            history_summarized: false,
            system_rules: vec![],
            dynamic_rules: vec![],
            char_name: Some(character.name.clone()),
            user_name: Some(persona.name.clone()),
            character_info: Some(character.description),
            example_dialogue: character.example_dialogue,
            main_prompt: character.system_prompt_override.filter(|s| !s.trim().is_empty()),
            persona_info: persona.description,
            world_info,
            history,
            extra_data: serde_json::json!({ "variables": variables }),
        })
    }
}

/// 메시지 meta.attachments의 이미지 경로
pub fn attachments_of(meta: Option<&serde_json::Value>) -> Vec<String> {
    meta.and_then(|m| m.get("attachments"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// 메시지 meta의 hidden 플래그
pub fn is_hidden(meta: Option<&serde_json::Value>) -> bool {
    meta.and_then(|m| m.get("hidden")).and_then(serde_json::Value::as_bool).unwrap_or(false)
}
