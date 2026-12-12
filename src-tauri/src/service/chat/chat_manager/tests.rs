//! ChatManager 단위 테스트 모음 (감사 A-01 분리).
#[allow(unused_imports)]
use super::*;

#[cfg(test)]
mod asset_version_tests {
    use super::{in_version, partition_version_images};
    use crate::models::character_image::CharacterImage;

    fn mk(id: &str, key: &str, folder: &str) -> CharacterImage {
        CharacterImage {
            id: id.into(),
            character_id: "c1".into(),
            key: key.into(),
            path: format!("/data/{id}.webp"),
            thumbnail_path: None,
            enabled: true,
            sort_order: 0,
            created_at: 0,
            updated_at: 0,
            folder: folder.into(),
        }
    }

    #[test]
    fn default_uses_only_root_assets_and_selected_uses_only_that_folder() {
        // 미선택(기본): 루트("")만 포함, 하위 폴더는 제외
        assert!(in_version("", None));
        assert!(in_version("", Some("")));
        assert!(!in_version("v1", None));
        assert!(!in_version("v2/summer", None));

        // 특정 버전 선택: 해당 폴더만 포함, 루트·다른 폴더 제외
        assert!(in_version("v1", Some("v1")));
        assert!(in_version("V1", Some("v1")));
        assert!(!in_version("", Some("v1")));
        assert!(!in_version("v2", Some("v1")));
        assert!(in_version("v2/summer", Some("v2/summer")));
    }

    #[test]
    fn resolvable_images_prefer_selected_version_and_fallback_to_default_root() {
        let all = vec![
            mk("r-smile", "smile", ""),
            mk("r-cry", "cry", ""),
            mk("v1-winter", "winter", "v1"),
            mk("v2-smile", "smile", "v2"),
            mk("v2-special", "special", "v2"),
        ];
        let p = partition_version_images(&all, Some("v2"));
        assert_eq!(p.prompt.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["v2-smile", "v2-special"]);
        assert_eq!(
            p.resolvable.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            vec!["v2-smile", "v2-special", "r-cry"]
        );
    }
}

#[cfg(test)]
mod quiet_gen_tests {
    use super::*;

    #[tokio::test]
    async fn gen_prompt_is_the_chat_context_with_the_instruction_last() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::conn::init_pool(dir.path().to_path_buf()).await.unwrap();
        for sql in [
            "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('ch', '세라피나', '숲의 수호자', 1, 1)",
            "INSERT INTO conversations (id, title, character_id) VALUES ('c', '대화', 'ch')",
            "INSERT INTO messages (id, conversation_id, seq, role, content) VALUES ('m1', 'c', 1, 'user', '안녕'), ('m2', 'c', 2, 'assistant', '반가워요')",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&db)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }
        let conv = get_conversation(&db, "c").await.unwrap();
        let fallback = ChatRequest {
            api_profile_id: "p".into(),
            model: None,
            preset_id: String::new(),
            phone_mode_prompt: String::new(),
            reasoning_effort: None,
        };
        let (profile, prompt) = quiet_prompt(&db, None, &conv, fallback, "다음 장면을 한 줄로 요약해").await.unwrap();
        assert_eq!(profile, "p");
        let last = prompt.messages.last().unwrap();
        assert_eq!(last.role, crate::models::ai_service::PromptRole::User);
        assert_eq!(last.content, "다음 장면을 한 줄로 요약해");
        let all: String = prompt.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            all.contains("반가워요") && all.contains("숲의 수호자"),
            "대화 기록·캐릭터가 맥락에 들어감: {all}"
        );
        assert!(!prompt.chat_options.stream);

        // /genraw: 맥락 없이 시스템 글 + 지시만
        let fb = || ChatRequest {
            api_profile_id: "p".into(),
            model: None,
            preset_id: String::new(),
            phone_mode_prompt: String::new(),
            reasoning_effort: None,
        };
        let (_, raw) = raw_prompt(&conv, fb(), "한 줄 요약", Some("너는 요약가")).unwrap();
        assert_eq!(
            raw.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(),
            vec!["너는 요약가", "한 줄 요약"]
        );

        // API가 없으면 부르지 않고 알린다
        let none = ChatRequest {
            api_profile_id: String::new(),
            model: None,
            preset_id: String::new(),
            phone_mode_prompt: String::new(),
            reasoning_effort: None,
        };
        assert!(quiet_prompt(&db, None, &conv, none, "x").await.is_err());
    }

    #[tokio::test]
    async fn gen_prompt_includes_world_info_matched_by_instruction_keyword() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::conn::init_pool(dir.path().to_path_buf()).await.unwrap();
        for sql in [
            "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('ch', '세라피나', '숲의 수호자', 1, 1)",
            "INSERT INTO worldinfo_books (id, name, description) VALUES ('b1', '세계관', '')",
            "INSERT INTO character_worldinfo (character_id, book_id) VALUES ('ch', 'b1')",
            r#"INSERT INTO worldinfo_entries (id, book_id, keys, secondary_keys, content, comment, enabled, priority, constant) VALUES ('e1', 'b1', '["엘도리아"]', '[]', '엘도리아는 고대의 숲이다.', '숲', 1, 10, 0)"#,
            r#"INSERT INTO worldinfo_entries (id, book_id, keys, secondary_keys, content, comment, enabled, priority, constant) VALUES ('e2', 'b1', '["바다"]', '[]', '끝없는 푸른 바다.', '바다', 1, 10, 0)"#,
            "INSERT INTO conversations (id, title, character_id, prompt_preset_id) VALUES ('c', '대화', 'ch', 'default')",
            "INSERT INTO messages (id, conversation_id, seq, role, content) VALUES ('m1', 'c', 1, 'user', '안녕'), ('m2', 'c', 2, 'assistant', '반가워요')",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&db)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }
        let conv = get_conversation(&db, "c").await.unwrap();
        let fallback = ChatRequest {
            api_profile_id: "p".into(),
            model: None,
            preset_id: "default".into(),
            phone_mode_prompt: String::new(),
            reasoning_effort: None,
        };
        let (_, prompt) = quiet_prompt(&db, None, &conv, fallback, "프롬프트 내용 : 엘도리아에 대해 설명해줘")
            .await
            .unwrap();
        let all: String = prompt.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        assert!(all.contains("엘도리아는 고대의 숲이다."), "QR 지시 키워드에 걸린 월드인포가 포함됨: {all}");
        assert!(!all.contains("끝없는 푸른 바다."), "걸리지 않은 월드인포는 빠짐: {all}");
        let last = prompt.messages.last().unwrap();
        assert_eq!(last.role, crate::models::ai_service::PromptRole::User);
        assert_eq!(last.content, "프롬프트 내용 : 엘도리아에 대해 설명해줘");
        assert!(last.token > 0);
    }

    #[tokio::test]
    async fn quiet_prompt_injects_phone_mode_prompt_and_character_phone_sides() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::conn::init_pool(dir.path().to_path_buf()).await.unwrap();
        for sql in [
            "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('owner', '아리아', '주인 기사', 1, 1)",
            "INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('contact', '세라', '연락처 마법사', 1, 1)",
            r#"INSERT INTO conversations (id, title, character_id, mode, meta) VALUES ('p1', '폰', 'owner', 'phone', '{"phone":{"owner":{"kind":"character","id":"owner"},"contact":{"kind":"character","id":"contact"}}}')"#,
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&db).await.unwrap();
        }
        let conv = get_conversation(&db, "p1").await.unwrap();
        let fallback = ChatRequest {
            api_profile_id: "p".into(),
            model: None,
            preset_id: String::new(),
            phone_mode_prompt: "[Phone mode for {{char}} and {{user}}]".into(),
            reasoning_effort: None,
        };
        let (_, prompt) = quiet_prompt(&db, None, &conv, fallback, "프로필을 만들어줘").await.unwrap();
        let all: String = prompt.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            all.contains("[Phone mode for 세라 and 아리아]"),
            "캐릭터 폰의 {{char}}/{{user}} 및 폰 모드 프롬프트 적용: {all}"
        );
        assert!(all.contains("연락처 마법사") && all.contains("주인 기사"), "{all}");
    }
}

#[cfg(test)]
mod image_tag_tests {
    use super::take_image_tag;

    #[test]
    fn strips_image_tag_and_keeps_prompt() {
        let (body, p) = take_image_tag("그녀가 웃었다.\n<image>1girl, smile, forest</image>");
        assert_eq!(body, "그녀가 웃었다.");
        assert_eq!(p.as_deref(), Some("1girl, smile, forest"));
        let (body, p) = take_image_tag("태그 없음");
        assert_eq!((body.as_str(), p), ("태그 없음", None));
        let (body, p) = take_image_tag("끊김 <IMAGE>1girl, night");
        assert_eq!(body, "끊김");
        assert_eq!(p.as_deref(), Some("1girl, night"));
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn extra_instruction_is_trimmed_capped_and_empty_means_none() {
        assert_eq!(clean_extra("  묘사는 짧게  ").as_deref(), Some("묘사는 짧게"));
        assert_eq!(clean_extra("   \n "), None);
        assert_eq!(clean_extra(&"가".repeat(5000)).unwrap().chars().count(), MAX_EXTRA_CHARS);
    }
}

#[cfg(test)]
mod continue_tests {
    use super::*;

    fn msg(meta: Value) -> Message {
        Message {
            id: "m1".into(),
            conversation_id: "c1".into(),
            seq: 2,
            role: "assistant".into(),
            name: None,
            content: "앞부분".into(),
            character_id: None,
            meta: Some(meta),
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn continue_updates_current_swipe_and_keeps_other_marks() {
        let old = msg(json!({
            "chapter": "1장",
            "lint": { "findings": [] },
            "images": [{ "key": "a" }],
            "swipeId": 1,
            "swipes": [
                { "content": "첫째", "meta": {} },
                { "content": "앞부분", "meta": { "lint": {} } }
            ]
        }));
        let info = json!({ "model": "m" });
        let m = continue_meta(&old, "앞부분 뒷부분", &info, &[]);
        assert_eq!(m["chapter"], "1장");
        assert!(m.get("lint").is_none());
        assert_eq!(m["info"], info);
        assert_eq!(m["images"], json!([{ "key": "a" }]));
        assert_eq!(m["swipes"][0]["content"], "첫째");
        assert_eq!(m["swipes"][1]["content"], "앞부분 뒷부분");
        assert_eq!(m["swipes"][1]["meta"]["info"], info);
        assert!(m["swipes"][1]["meta"].get("lint").is_none());
    }

    /// AI 변수 몫 (5-F-4-4): 새 스와이프는 앞 응답의 몫을 첫 스와이프로 옮기고 위에서 뺀다, 처음부터 다시는 지운다
    #[test]
    fn swipes_keep_var_changes_per_swipe() {
        let changes = json!([{ "key": "hp", "from": "100", "to": "90" }]);
        let old = msg(json!({ "info": { "model": "m" }, "varChanges": changes }));
        let m = push_swipe(&old, "새 응답", &json!({}), &json!([]));
        assert!(m.get("varChanges").is_none(), "새 스와이프의 몫은 저장 뒤 따로 넣는다");
        assert_eq!(m["swipes"][0]["meta"]["varChanges"], changes);
        assert_eq!(m["swipeId"], 1);
        let r = replace_meta(&old, &json!({}), &json!([]));
        assert!(r.get("varChanges").is_none());
    }

    /// AI 메모 (M49): 변수 몫처럼 스와이프마다 — 앞 응답의 메모는 첫 스와이프로, 처음부터 다시는 지운다
    #[test]
    fn swipes_keep_memory_notes_per_swipe() {
        let notes = json!([{ "kind": "goal", "key": "g", "text": "목표" }]);
        let dropped = json!([{ "key": "x", "text": "", "reason": "limit" }]);
        let old = msg(json!({ "memoryNotes": notes, "memoryNotesDropped": dropped }));
        let m = push_swipe(&old, "새 응답", &json!({}), &json!([]));
        assert!(m.get("memoryNotes").is_none() && m.get("memoryNotesDropped").is_none());
        assert_eq!(m["swipes"][0]["meta"]["memoryNotes"], notes);
        assert_eq!(m["swipes"][0]["meta"]["memoryNotesDropped"], dropped);
        let r = replace_meta(&old, &json!({}), &json!([]));
        assert!(r.get("memoryNotes").is_none() && r.get("memoryNotesDropped").is_none());
        // 이어 쓰기는 메모를 그대로 둔다 (새 메모는 저장 뒤 앞 몫 뒤에 더함)
        let c = continue_meta(&old, "앞 뒤", &json!({}), &[]);
        assert_eq!(c["memoryNotes"], notes);
    }

    #[test]
    fn continue_join_adds_space_only_after_sentence_end() {
        assert_eq!(join_continue("굳는다.", "세라피나가"), "굳는다. 세라피나가");
        assert_eq!(
            join_continue(
                "굳는다.",
                "

세라피나가"
            ),
            "굳는다.

세라피나가"
        );
        assert_eq!(join_continue("세라피", "나가"), "세라피나가");
        assert_eq!(join_continue("\"좋아\"", "그녀가"), "\"좋아\" 그녀가");
        assert_eq!(join_continue("", "처음"), "처음");
    }

    #[test]
    fn conversation_effort_overrides_only_when_set() {
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": "high" })), None).as_deref(), Some("high"));
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": "auto" })), None), None);
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": null })), None), None);
        assert_eq!(conv_effort(None, None), None);
        // 자물쇠를 풀어 둔 대화는 전역, 잠근 대화는 auto여도 전역을 따르지 않음 (5-E-29-3)
        assert_eq!(conv_effort(None, Some("low")).as_deref(), Some("low"));
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": null })), Some("low")).as_deref(), Some("low"));
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": "auto" })), Some("low")), None);
        assert_eq!(conv_effort(Some(&json!({ "reasoningEffort": "high" })), Some("low")).as_deref(), Some("high"));
    }

    #[test]
    fn continue_without_swipes_only_sets_info() {
        let m = continue_meta(&msg(json!({})), "합친 글", &json!({ "model": "m" }), &[]);
        assert!(m.get("swipes").is_none());
        assert_eq!(m["images"], json!([]));
    }
}

#[cfg(test)]
mod context_usage_tests {
    use super::*;
    use crate::models::conversation::{ConversationInput, ConversationOptions, MessageInput};
    use sqlx::sqlite::SqlitePoolOptions;

    async fn test_pool() -> sqlx::SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
        sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO characters (id, name, description, created_at, updated_at) VALUES ('c1', 'Aria', '숲의 마법사 Aria이다.', 0, 0)")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    async fn create_conv(pool: &sqlx::SqlitePool) -> String {
        crate::db::conversation::create_conversation(
            pool,
            ConversationInput {
                host_conversation_id: None,
                title: "시험".into(),
                character_id: "c1".into(),
                persona_id: "default".into(),
                world_info_ids: vec![],
                mode: "chat".into(),
                meta: None,
                images_enabled: None,
            },
        )
        .await
        .unwrap()
        .id
    }

    #[tokio::test]
    async fn computes_live_usage_without_sent_prompt_and_tracks_changes() {
        let pool = test_pool().await;
        let settings = SettingsState(Mutex::new(AppSetting::default()));
        let conv_id = create_conv(&pool).await;

        // 1. 아직 보낸 적 없는 새 대화도 지금 상태(캐릭터·페르소나·프리셋)로 바로 계산한다
        let u0 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert!(u0.used.is_some() && u0.system > 0);
        assert_eq!(u0.history, 0);
        assert_eq!(u0.history_count, 0);
        assert_eq!(u0.used, Some(u0.system));

        // 2. 메시지를 넣거나 숨기면 보낸 프롬프트 기록 없이도 대화 토큰·개수가 바로 바뀐다
        let m1 = chat_ui::push_message(
            &pool,
            MessageInput {
                conversation_id: conv_id.clone(),
                seq: 0,
                role: "user".into(),
                name: None,
                content: "안녕하세요! 오늘 숲의 날씨는 어떤가요?".into(),
                character_id: None,
                meta: None,
            },
        )
        .await
        .unwrap();
        let u1 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert_eq!(u1.history_count, 1);
        assert!(u1.history > 0);
        assert_eq!(u1.used, Some(u1.system + u1.history));

        // 숨긴 메시지는 프롬프트에서 빠지므로 계산에서도 빠진다
        crate::db::conversation::update_message_meta(&pool, &m1.id, json!({ "hidden": true }))
            .await
            .unwrap();
        let u_hidden = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert_eq!(u_hidden.history_count, 0);
        assert_eq!(u_hidden.history, 0);

        // 3. 작가 노트를 적으면 설정·캐릭터(system) 토큰이 늘고 메시지 수(history_count)는 늘지 않는다
        chat_ui::patch_conversation_meta(
            &pool,
            &conv_id,
            &json!({ "authorNote": { "text": "{{char}}는 비밀을 숨기고 있다.", "depth": 2 } }),
        )
        .await
        .unwrap();
        let u_note = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert!(u_note.system > u0.system);
        assert_eq!(u_note.history_count, 0);

        // 4. 프리셋에 assistant 역할 prefill 블록이 있어도 대화 메시지 수로 세지 않고, 한도 초과 시에도 오류 대신 사용량을 돌려준다
        sqlx::query("INSERT INTO prompt_presets (id, name, config_json, settings_json, created_at, updated_at) VALUES ('p1', '작은창', '{}', ?, 0, 0)")
            .bind(json!({ "context_size": 4096, "max_tokens": 512 }).to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO prompt_blocks (id, preset_id, identifier, name, role, content, enabled, position, depth, sort_order, triggers_json, extra_json, created_at, updated_at)
             VALUES ('b1', 'p1', 'charDescription', '캐릭터', 'system', '', 1, 'relative', 0, 0, '[]', '{}', 0, 0),
                    ('b2', 'p1', 'chatHistory', '기록', 'system', '', 1, 'relative', 0, 10, '[]', '{}', 0, 0),
                    ('b3', 'p1', 'prefill', '프리필', 'assistant', '물론이죠, ', 1, 'in_chat', 0, 20, '[]', '{}', 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        chat_ui::set_options(
            &pool,
            &conv_id,
            &ConversationOptions {
                persona_id: "default".into(),
                prompt_preset_id: Some("p1".into()),
                api_profile_id: None,
                model: None,
            },
        )
        .await
        .unwrap();
        let u_preset = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert_eq!((u_preset.limit, u_preset.reserved), (4096, 512));
        assert_eq!(u_preset.preset_name.as_deref(), Some("작은창"));
        assert_eq!(u_preset.history_count, 0, "프리셋 prefill 블록은 대화 메시지 수에 들어가지 않음");

        // 고정 프롬프트가 한도를 넘어도 오류 대신 고정 토큰을 돌려준다
        sqlx::query("UPDATE prompt_presets SET settings_json = ? WHERE id = 'p1'")
            .bind(json!({ "context_size": 100, "max_tokens": 95 }).to_string())
            .execute(&pool)
            .await
            .unwrap();
        let u_over = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        assert!(u_over.used.unwrap_or(0) > 5);
        assert_eq!(u_over.history_count, 0);
    }

    #[tokio::test]
    async fn computes_context_cache_diagnostics_for_prefix_and_volatility() {
        let pool = test_pool().await;
        let settings = SettingsState(Mutex::new(AppSetting::default()));
        let conv_id = create_conv(&pool).await;

        let u0 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        let c0 = u0.cache.expect("initial cache diag present");
        assert!(
            c0.stable_prefix_tokens > 0 && c0.stable_prefix_tokens < u0.system,
            "대화 기록 뒤 블록(Reminder)은 고정 앞부분에서 제외됨"
        );

        chat_ui::push_message(
            &pool,
            MessageInput {
                conversation_id: conv_id.clone(),
                seq: 0,
                role: "user".into(),
                name: None,
                content: "안녕하세요!".into(),
                character_id: None,
                meta: None,
            },
        )
        .await
        .unwrap();
        chat_ui::push_message(
            &pool,
            MessageInput {
                conversation_id: conv_id.clone(),
                seq: 0,
                role: "assistant".into(),
                name: None,
                content: "반갑습니다, 여행자님.".into(),
                character_id: None,
                meta: Some(json!({ "info": { "model": "gpt-4o", "cachedTokens": 1280 } })),
            },
        )
        .await
        .unwrap();

        let u1 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        let c1 = u1.cache.expect("cache diag present");
        assert_eq!(
            c1.stable_prefix_tokens,
            c0.stable_prefix_tokens + u1.history,
            "대화 기록이 잘리지 않으면 상단 고정 앞부분 + 대화 기록 전체가 고정 앞부분이 됨"
        );
        assert!(!c1.history_truncated);
        assert!(!c1.mid_chat_injection);
        assert!(!c1.has_volatile_time_macro);
        assert_eq!(c1.last_cached_tokens, Some(1280));
        assert_eq!(c1.last_model.as_deref(), Some("gpt-4o"));

        // 깊이 1 작가 노트는 마지막 메시지 앞에 끼어들어 고정 앞부분을 자른다
        chat_ui::patch_conversation_meta(
            &pool,
            &conv_id,
            &json!({ "authorNote": { "text": "분위기를 차분하게 유지할 것.", "depth": 1 } }),
        )
        .await
        .unwrap();
        let u2 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        let c2 = u2.cache.expect("cache diag present");
        assert!(c2.mid_chat_injection);
        assert!(c2.stable_prefix_tokens < c1.stable_prefix_tokens);

        // 캐릭터 설명에 실시간 시각 매크로가 있으면 변동 경고 플래그가 켜진다
        sqlx::query("UPDATE characters SET description = '지금 시각은 {{phone_time}}이다.' WHERE id = 'c1'")
            .execute(&pool)
            .await
            .unwrap();
        let u3 = compute_context_usage(None, &pool, &settings, &conv_id).await.unwrap();
        let c3 = u3.cache.expect("cache diag present");
        assert!(c3.has_volatile_time_macro);
        assert!(!c3.prefix_changed, "지문이 없는 옛 응답은 비교하지 않음");
        assert!(!c3.had_earlier_hit, "앞선 응답이 없음");
        assert_eq!(c3.last_response_at, None);

        // 캐시를 쓴 응답 뒤에 다른 앞부분으로 보낸 응답(적중 0): 앞선 적중이 있었고, 앞부분이 바뀜, 끝난 시각
        chat_ui::push_message(
            &pool,
            MessageInput {
                conversation_id: conv_id.clone(),
                seq: 0,
                role: "assistant".into(),
                name: None,
                content: "다음 응답.".into(),
                character_id: None,
                meta: Some(json!({ "info": { "model": "gpt-4o", "cachedTokens": 0, "genFinished": 123, "prefixHash": "다른 지문" } })),
            },
        )
        .await
        .unwrap();
        let c4 = compute_context_usage(None, &pool, &settings, &conv_id)
            .await
            .unwrap()
            .cache
            .expect("cache diag present");
        assert_eq!(c4.last_cached_tokens, Some(0));
        assert!(c4.had_earlier_hit);
        assert!(c4.prefix_changed);
        assert_eq!(c4.last_response_at, Some(123));
    }
}

#[cfg(test)]
mod prefix_hash_tests {
    use super::fixed_prefix_hash;
    use crate::models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole, PromptSource};

    fn item(kind: &str, content: &str) -> PromptMessageItem {
        PromptMessageItem {
            role: PromptRole::System,
            content: content.into(),
            token: 1,
            images: vec![],
            source: Some(PromptSource::of(kind)),
        }
    }
    fn prompt(items: Vec<PromptMessageItem>) -> PromptMessage {
        PromptMessage {
            chat_options: ChatOptions::default(),
            messages: items,
        }
    }

    #[test]
    fn system_tokens_split_by_source() {
        use super::context_preview::count_prompt_parts;
        let p = prompt(vec![
            item("preset", "규칙"),
            item("character", "세라"),
            item("world_info", "로어"),
            item("world_info", "출연진"),
            item("system_rules", "폰 규칙"),
            item("plugin", "커뮤니티"),
            item("chat", "안녕"),
        ]);
        let (system, history, count, parts) = count_prompt_parts(&p);
        assert_eq!((system, history, count), (6, 1, 1));
        assert_eq!((parts.base, parts.world_info, parts.plugins), (2, 2, 2));
    }

    #[test]
    fn hashes_only_the_fixed_part_before_chat() {
        let base = fixed_prefix_hash(&prompt(vec![item("preset", "규칙"), item("character", "세라"), item("chat", "안녕")]));
        // 대화 기록이 늘어도, 보낼 때만 붙는 플러그인 블록이 있어도 같음
        assert_eq!(
            base,
            fixed_prefix_hash(&prompt(vec![
                item("preset", "규칙"),
                item("plugin", "x"),
                item("character", "세라"),
                item("chat", "다른 말")
            ]))
        );
        // 앞부분이 바뀌면 다름
        assert_ne!(
            base,
            fixed_prefix_hash(&prompt(vec![item("preset", "규칙"), item("character", "세라피나"), item("chat", "안녕")]))
        );
        // 대화 뒤 동적 규칙·동적 월드인포가 달라져도 고정 앞부분 해시는 같음
        let dyn_wi_a = PromptMessageItem {
            role: PromptRole::System,
            content: "동적 A".into(),
            token: 1,
            images: vec![],
            source: Some(PromptSource::named("world_info", "dynamic")),
        };
        let dyn_wi_b = PromptMessageItem {
            role: PromptRole::System,
            content: "동적 B".into(),
            token: 1,
            images: vec![],
            source: Some(PromptSource::named("world_info", "dynamic")),
        };
        assert_eq!(
            fixed_prefix_hash(&prompt(vec![
                item("preset", "규칙"),
                item("character", "세라"),
                dyn_wi_a,
                item("dynamic_rules", "Now: 10:00"),
            ])),
            fixed_prefix_hash(&prompt(vec![
                item("preset", "규칙"),
                item("character", "세라"),
                dyn_wi_b,
                item("dynamic_rules", "Now: 10:05"),
            ]))
        );
    }

    #[test]
    fn part_hashes_identify_exact_changed_prefix_blocks() {
        use super::context_preview::{diff_prefix_parts, fixed_prefix_part_hashes};
        let named = |kind: &str, name: &str, content: &str| PromptMessageItem {
            role: PromptRole::System,
            content: content.into(),
            token: 1,
            images: vec![],
            source: Some(PromptSource::named(kind, name)),
        };
        let p1 = prompt(vec![
            named("preset", "① 프레임", "frame v1"),
            item("world_info", "lore A"),
            item("character", "세라"),
            item("chat", "안녕"),
        ]);
        let p2 = prompt(vec![
            named("preset", "① 프레임", "frame v2"),
            item("world_info", "lore B"),
            item("character", "세라"),
            item("chat", "다른 말"),
        ]);
        let diff = diff_prefix_parts(&fixed_prefix_part_hashes(&p1), &fixed_prefix_part_hashes(&p2));
        assert_eq!(diff, vec!["preset:① 프레임".to_string(), "world_info".to_string()]);
    }
}

#[cfg(test)]
mod game_model_tests {
    use super::game_model;

    fn m(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[test]
    fn game_follows_the_app_model_unless_the_play_picks_another_api() {
        // 앱 기본 API를 따라가는 플레이: 앱에서 고른 모델 (Vertex처럼 기본 모델이 빈 프로필의 404를 막음)
        assert_eq!(game_model(None, None, "vertex", m("gemini-3.8-flash")), m("gemini-3.8-flash"));
        assert_eq!(game_model(Some(""), None, "vertex", m("gemini-3.8-flash")), m("gemini-3.8-flash"));
        // 플레이가 고른 모델이 먼저
        assert_eq!(game_model(Some("vertex"), m("gemini-pro"), "vertex", m("gemini-3.8-flash")), m("gemini-pro"));
        // 앱 기본과 같은 API를 정해 두고 모델을 안 골랐으면 앱 모델
        assert_eq!(game_model(Some("vertex"), None, "vertex", m("gemini-3.8-flash")), m("gemini-3.8-flash"));
        // 다른 API를 정해 두고 모델을 안 골랐으면 그 API의 기본 모델
        assert_eq!(game_model(Some("openai"), None, "vertex", m("gemini-3.8-flash")), None);
        // 빈 이름은 고르지 않은 것
        assert_eq!(game_model(None, None, "vertex", m("  ")), None);
    }
}
