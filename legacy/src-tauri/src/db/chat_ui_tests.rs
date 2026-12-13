//! 대화 화면용 쿼리 (폴더·분기·메시지 번호·보낸 프롬프트)
use sqlx::sqlite::SqlitePoolOptions;

use crate::{
    db::{chat_ui as ui, conversation as conv},
    models::conversation::{ConversationInput, ConversationOptions, MessageInput},
};

async fn pool() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON").execute(&pool).await.unwrap();
    sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', 'Aria', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn new_conv(pool: &sqlx::SqlitePool) -> String {
    conv::create_conversation(
        pool,
        ConversationInput {
            host_conversation_id: None,
            title: "본편".into(),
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

fn msg(conv: &str, role: &str, content: &str) -> MessageInput {
    MessageInput {
        conversation_id: conv.into(),
        seq: 0,
        role: role.into(),
        name: None,
        content: content.into(),
        character_id: None,
        meta: None,
    }
}

#[tokio::test]
async fn push_message_numbers_messages_in_order() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    let a = ui::push_message(&pool, msg(&c, "user", "안녕")).await.unwrap();
    let b = ui::push_message(&pool, msg(&c, "assistant", "반가워")).await.unwrap();
    assert_eq!((a.seq, b.seq), (1, 2));
    assert_eq!(ui::last_message(&pool, &c).await.unwrap().unwrap().id, b.id);
}

#[tokio::test]
async fn deleting_folder_keeps_conversations() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    let f = ui::create_folder(&pool, "c1", "본편").await.unwrap();
    let f2 = ui::create_folder(&pool, "c1", "외전").await.unwrap();
    assert_eq!((f.sort_order, f2.sort_order), (0, 1));
    ui::move_to_folder(&pool, &c, Some(&f.id)).await.unwrap();
    assert_eq!(conv::get_conversation(&pool, &c).await.unwrap().folder_id.as_deref(), Some(f.id.as_str()));

    assert!(ui::delete_folder(&pool, &f.id).await.unwrap());
    let after = conv::get_conversation(&pool, &c).await.unwrap();
    assert_eq!(after.folder_id, None);
    assert_eq!(ui::list_folders(&pool, "c1").await.unwrap().len(), 1);
}

#[tokio::test]
async fn branch_copies_messages_up_to_the_chosen_one() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    ui::set_pinned(&pool, &c, true).await.unwrap();
    ui::set_options(
        &pool,
        &c,
        &ConversationOptions {
            persona_id: "default".into(),
            prompt_preset_id: None,
            api_profile_id: None,
            model: None,
        },
    )
    .await
    .unwrap();
    let _m1 = ui::push_message(&pool, msg(&c, "user", "1")).await.unwrap();
    let m2 = ui::push_message(&pool, msg(&c, "assistant", "2")).await.unwrap();
    let _m3 = ui::push_message(&pool, msg(&c, "user", "3")).await.unwrap();

    let b = ui::copy_conversation(&pool, &c, "분기", Some(&m2.id)).await.unwrap();
    let copied = conv::get_messages(&pool, &b, 100, None).await.unwrap();
    assert_eq!(copied.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    let bc = conv::get_conversation(&pool, &b).await.unwrap();
    assert_eq!(bc.title, "분기");
    assert!(!bc.pinned, "복사본은 고정하지 않음");
    // 다음 메시지 번호는 복사본 안에서 이어진다
    assert_eq!(ui::next_seq(&pool, &b).await.unwrap(), 3);

    let all = ui::copy_conversation(&pool, &c, "복제", None).await.unwrap();
    assert_eq!(conv::get_messages(&pool, &all, 100, None).await.unwrap().len(), 3);

    assert!(ui::copy_conversation(&pool, &c, "x", Some("없는 메시지")).await.is_err());
}

// 대화의 모델(ADR-020): API가 같으면 유지, API를 바꾸면 NULL로 초기화, 분기·복제에 따라간다
#[tokio::test]
async fn conversation_model_follows_its_api_and_is_copied_on_branch() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    for id in ["a1", "a2"] {
        sqlx::query("INSERT INTO api_profiles (id, name, provider, format_type, base_url, model, created_at, updated_at) VALUES (?, ?, 'openai', 'openai', '', 'm', 0, 0)")
            .bind(id)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    let opts = |api: Option<&str>, model: Option<&str>| ConversationOptions {
        persona_id: "default".into(),
        prompt_preset_id: None,
        api_profile_id: api.map(Into::into),
        model: model.map(Into::into),
    };
    let model_of = |id: String| {
        let pool = pool.clone();
        async move { conv::get_conversation(&pool, &id).await.unwrap().model }
    };
    assert_eq!(model_of(c.clone()).await, None, "시작할 때는 프로필의 기본 모델을 따라감");
    // API를 정하고 모델을 고름 (API가 처음 정해지는 저장이라 모델은 초기화되지 않게 한 번에 보낸다)
    ui::set_options(&pool, &c, &opts(Some("a1"), None)).await.unwrap();
    ui::set_options(&pool, &c, &opts(Some("a1"), Some(" my-model "))).await.unwrap();
    assert_eq!(model_of(c.clone()).await.as_deref(), Some("my-model"));
    // 같은 API로 다른 설정만 저장해도 모델은 그대로 보낸 값
    ui::set_options(&pool, &c, &opts(Some("a1"), Some("my-model"))).await.unwrap();
    assert_eq!(model_of(c.clone()).await.as_deref(), Some("my-model"));
    // 분기·복제는 모델도 가져감
    let b = ui::copy_conversation(&pool, &c, "복제", None).await.unwrap();
    assert_eq!(model_of(b).await.as_deref(), Some("my-model"));
    // API를 바꿔도 모델은 독립적으로 유지된다
    ui::set_options(&pool, &c, &opts(Some("a2"), Some("my-model"))).await.unwrap();
    assert_eq!(model_of(c.clone()).await.as_deref(), Some("my-model"));
    // 빈 이름은 NULL
    ui::set_options(&pool, &c, &opts(Some("a2"), Some("  "))).await.unwrap();
    assert_eq!(model_of(c).await, None);
}

#[tokio::test]
async fn prompt_snapshot_is_replaced_and_removed_with_message() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    let m = ui::push_message(&pool, msg(&c, "assistant", "응답")).await.unwrap();
    ui::save_prompt(&pool, &m.id, &serde_json::json!({ "v": 1 })).await.unwrap();
    ui::save_prompt(&pool, &m.id, &serde_json::json!({ "v": 2 })).await.unwrap();
    assert_eq!(ui::get_prompt(&pool, &m.id).await.unwrap().unwrap()["v"], 2);
    conv::delete_message(&pool, &m.id).await.unwrap();
    assert!(ui::get_prompt(&pool, &m.id).await.unwrap().is_none());
}

#[tokio::test]
async fn message_content_and_meta_updates_work() {
    let pool = pool().await;
    let c = new_conv(&pool).await;
    let m = ui::push_message(&pool, msg(&c, "assistant", "a")).await.unwrap();
    assert!(conv::update_message_content(&pool, &m.id, "b").await.unwrap());
    assert!(conv::update_message_meta(&pool, &m.id, serde_json::json!({ "hidden": true })).await.unwrap());
    let got = ui::get_message(&pool, &m.id).await.unwrap();
    assert_eq!(got.content, "b");
    assert_eq!(got.meta.unwrap()["hidden"], true);
}

#[tokio::test]
async fn persona_world_info_and_avatar_are_saved() {
    let pool = pool().await;
    for b in ["b1", "b2"] {
        sqlx::query("INSERT INTO worldinfo_books (id, name, created_at, updated_at) VALUES (?, ?, 0, 0)")
            .bind(b)
            .bind(b)
            .execute(&pool)
            .await
            .unwrap();
    }
    let input = |books: Vec<&str>| crate::models::conversation::PersonaInput {
        name: "민".into(),
        alias: None,
        avatar: None,
        description: "대학생".into(),
        world_info_ids: books.into_iter().map(String::from).collect(),
        tags: vec!["학생".into()],
        color: "#2f8f8a".into(),
        is_system_default: false,
    };

    let mut tx = pool.begin().await.unwrap();
    let p = conv::create_persona(&mut *tx, input(vec!["b1", "b2"])).await.unwrap();
    conv::replace_persona_worldinfo(&mut tx, &p.id, &p.world_info_ids).await.unwrap();
    tx.commit().await.unwrap();
    let mut got = conv::get_persona(&pool, &p.id).await.unwrap().world_info_ids;
    got.sort();
    assert_eq!(got, vec!["b1", "b2"]);

    // 바꾸면 빠진 책은 연결이 끊김
    let mut tx = pool.begin().await.unwrap();
    conv::update_persona(&mut *tx, &p.id, input(vec!["b2"])).await.unwrap();
    conv::replace_persona_worldinfo(&mut tx, &p.id, &["b2".to_string()]).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(conv::get_persona(&pool, &p.id).await.unwrap().world_info_ids, vec!["b2"]);

    conv::set_persona_avatar(&pool, &p.id, Some("C:/a/persona-x.png")).await.unwrap();
    assert_eq!(conv::get_persona(&pool, &p.id).await.unwrap().avatar.as_deref(), Some("C:/a/persona-x.png"));
    conv::set_persona_avatar(&pool, &p.id, None).await.unwrap();
    assert_eq!(conv::get_persona(&pool, &p.id).await.unwrap().avatar, None);
}

#[tokio::test]
async fn phone_contacts_are_per_persona() {
    use crate::db::phone;
    let pool = pool().await;
    sqlx::query("INSERT INTO personas (id, name, created_at, updated_at) VALUES ('p2', '하루', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();

    use phone::Who;
    let me = Who {
        kind: "persona",
        id: "default",
    };
    let c1 = Who { kind: "character", id: "c1" };

    phone::add_contact(&pool, me, c1).await.unwrap();
    // 두 번 넣어도 하나
    phone::add_contact(&pool, me, c1).await.unwrap();
    assert_eq!(phone::list_contacts(&pool, me).await.unwrap().len(), 1);
    assert!(phone::list_contacts(&pool, Who { kind: "persona", id: "p2" }).await.unwrap().is_empty());

    assert!(phone::set_status(&pool, me, c1, "훈련 중").await.unwrap());
    // 선톡 스위치 (5-A): 기본 꺼짐
    let contact = phone::list_contacts(&pool, me)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.contact_id == c1.id)
        .unwrap();
    assert!(!contact.proactive);
    // 수다스러움 (ADR-038 ③): 캐릭터마다, 기본 50, 0~100으로 자름
    assert_eq!(phone::get_character_talkativeness(&pool, c1.id).await.unwrap(), 50);
    assert!(phone::set_character_talkativeness(&pool, c1.id, 250).await.unwrap());
    assert_eq!(phone::get_character_talkativeness(&pool, c1.id).await.unwrap(), 100);
    assert!(!phone::set_character_talkativeness(&pool, "없음", 10).await.unwrap());
    phone::set_character_talkativeness(&pool, c1.id, 50).await.unwrap();
    assert!(phone::set_proactive(&pool, me, c1, true).await.unwrap());
    // 스케줄: 저장·읽기, 빈 목록이면 지움
    use crate::service::chat::schedule::ScheduleSlot;
    let slots = vec![ScheduleSlot {
        days: vec![1, 2],
        start: "09:00".into(),
        end: "18:00".into(),
        activity: "수업".into(),
        busy: 85,
        sleep: false,
    }];
    phone::upsert_phone_schedules(&pool, c1.id, &slots).await.unwrap();
    assert_eq!(phone::get_phone_schedules(&pool, c1.id).await.unwrap(), slots);
    // AI 일과 고치기 (5-J-5): 오늘 잠깐 바꾸기, 주간 일과는 이전 것을 남기고 한 단계 되돌리기
    use crate::service::chat::schedule::ScheduleOverride;
    let over = ScheduleOverride {
        activity: "저녁 약속".into(),
        busy: 40,
        sleep: false,
        from: 100,
        until: 200,
        set_at: 5,
    };
    assert!(phone::set_phone_schedule_override(&pool, c1.id, Some(&over)).await.unwrap());
    assert_eq!(phone::get_phone_schedule_override(&pool, c1.id).await.unwrap(), Some(over));
    assert!(!phone::has_phone_schedule_prev(&pool, c1.id).await.unwrap());
    let mut new_week = slots.clone();
    new_week[0].activity = "회사".into();
    assert!(phone::replace_phone_schedules_keep_prev(&pool, c1.id, &new_week).await.unwrap());
    assert_eq!(phone::get_phone_schedules(&pool, c1.id).await.unwrap(), new_week);
    assert!(phone::has_phone_schedule_prev(&pool, c1.id).await.unwrap());
    assert!(phone::restore_phone_schedules_prev(&pool, c1.id).await.unwrap());
    assert_eq!(phone::get_phone_schedules(&pool, c1.id).await.unwrap(), slots);
    assert!(!phone::restore_phone_schedules_prev(&pool, c1.id).await.unwrap(), "한 단계만");
    assert!(!phone::set_phone_schedule_override(&pool, "없음", None).await.unwrap(), "일과가 없으면 못 바꿈");
    phone::upsert_phone_schedules(&pool, c1.id, &[]).await.unwrap();
    assert!(phone::get_phone_schedules(&pool, c1.id).await.unwrap().is_empty());
    assert_eq!(phone::list_contacts(&pool, me).await.unwrap()[0].status, "훈련 중");

    // 캐릭터 폰: 주인 = 캐릭터, 연락처 = 페르소나
    let char_owner = Who { kind: "character", id: "c1" };
    phone::add_contact(&pool, char_owner, Who { kind: "persona", id: "p2" }).await.unwrap();
    assert_eq!(phone::list_contacts(&pool, char_owner).await.unwrap()[0].contact_kind, "persona");

    // 캐릭터가 지워지면 그 캐릭터가 주인인 폰과 연락처 모두 사라짐 (트리거)
    sqlx::query("DELETE FROM characters WHERE id = 'c1'").execute(&pool).await.unwrap();
    assert!(phone::list_contacts(&pool, me).await.unwrap().is_empty());
    assert!(phone::list_contacts(&pool, char_owner).await.unwrap().is_empty());
    assert!(!phone::remove_contact(&pool, me, c1).await.unwrap());
}

#[tokio::test]
async fn proactive_candidates_counts_and_conversations() {
    use crate::db::phone::{self, Who};
    use crate::service::chat::schedule::ScheduleSlot;
    let pool = pool().await;
    let me = Who {
        kind: "persona",
        id: "default",
    };
    let c1 = Who { kind: "character", id: "c1" };
    phone::add_contact(&pool, me, c1).await.unwrap();
    // 선톡을 켜면 일과가 없어도 후보 (ADR-038: 스케줄 없으면 늘 한가함)
    phone::set_proactive(&pool, me, c1, true).await.unwrap();
    assert_eq!(phone::get_all_proactive_links(&pool).await.unwrap().len(), 1);
    let slot = ScheduleSlot {
        days: vec![0, 1, 2, 3, 4, 5, 6],
        start: "09:00".into(),
        end: "10:00".into(),
        activity: "산책".into(),
        busy: 10,
        sleep: false,
    };
    phone::upsert_phone_schedules(&pool, c1.id, &[slot]).await.unwrap();
    let links = phone::get_all_proactive_links(&pool).await.unwrap();
    assert_eq!((links.len(), links[0].talkativeness, links[0].last_proactive_at), (1, 50, None));
    phone::set_last_proactive_at(&pool, me, c1, 1234).await.unwrap();
    assert_eq!(phone::get_all_proactive_links(&pool).await.unwrap()[0].last_proactive_at, Some(1234));

    // 폰 대화만 (일반 대화·캐릭터 폰 제외), 마지막이 답 없는 선톡인지
    new_conv(&pool).await;
    let phone_conv = conv::create_conversation(
        &pool,
        ConversationInput {
            host_conversation_id: None,
            title: "폰".into(),
            character_id: "c1".into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: "phone".into(),
            meta: None,
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id;
    let mut pro = msg(&phone_conv, "assistant", "뭐 해?");
    pro.meta = Some(serde_json::json!({ "info": { "proactive": true } }));
    ui::push_message(&pool, pro).await.unwrap();
    let convs = phone::get_phone_conversations_of(&pool, "c1").await.unwrap();
    assert_eq!(convs, vec![(phone_conv.clone(), Some("default".to_string()), true)]);
    assert_eq!(
        phone::get_proactive_counts_since(&pool, 0, i64::MAX).await.unwrap(),
        vec![("c1".to_string(), 1)]
    );
    assert!(
        phone::get_proactive_counts_since(&pool, i64::MAX - 1, i64::MAX).await.unwrap().is_empty(),
        "오늘 것만"
    );
    // 미리 쓴 선톡(5-A-6-3)은 보일 시각의 날에 센다: 내일 보일 것은 오늘 수에 없음
    let day = 86_400_000_i64;
    let today = chrono::Utc::now().timestamp_millis() / day * day;
    let mut later = msg(&phone_conv, "assistant", "내일 봐");
    later.meta = Some(serde_json::json!({ "info": { "proactive": true, "deliverAt": today + day + 1000 } }));
    ui::push_message(&pool, later).await.unwrap();
    assert_eq!(
        phone::get_proactive_counts_since(&pool, today, today + day).await.unwrap(),
        vec![("c1".to_string(), 1)]
    );
    assert_eq!(
        phone::get_proactive_counts_since(&pool, today + day, today + 2 * day).await.unwrap(),
        vec![("c1".to_string(), 1)]
    );
    // 아직 보이지 않은 미리 쓴 선톡 목록 (5-A-6-4·5): 보일 시각이 지나면 빠짐
    let pending = phone::get_all_pending_proactive(&pool, today).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(
        (pending[0].1.as_str(), pending[0].2.as_deref(), pending[0].3),
        (phone_conv.as_str(), Some("c1"), today + day + 1000)
    );
    assert!(phone::get_all_pending_proactive(&pool, today + day + 1000).await.unwrap().is_empty());
    // 답하면 더는 "답 없는 선톡"이 아님
    ui::push_message(&pool, msg(&phone_conv, "user", "산책 중")).await.unwrap();
    assert!(!phone::get_phone_conversations_of(&pool, "c1").await.unwrap()[0].2);
}

#[tokio::test]
async fn hosted_phone_proactive_candidates_and_cast_counts() {
    use crate::db::phone;
    let pool = pool().await;
    let host = new_conv(&pool).await;
    let room_phone = |meta: Option<serde_json::Value>| ConversationInput {
        host_conversation_id: Some(host.clone()),
        title: "폰".into(),
        character_id: "c1".into(),
        persona_id: "default".into(),
        world_info_ids: vec![],
        mode: "phone".into(),
        meta,
        images_enabled: None,
    };
    let char_conv = conv::create_conversation(&pool, room_phone(None)).await.unwrap().id;
    let cast_meta = serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": "m1" } } });
    let cast_conv = conv::create_conversation(&pool, room_phone(Some(cast_meta))).await.unwrap().id;
    assert!(phone::get_hosted_proactive(&pool).await.unwrap().is_empty(), "기본 꺼짐");

    for id in [&char_conv, &cast_conv] {
        ui::patch_conversation_meta(&pool, id, &serde_json::json!({ "phone": { "proactive": true } }))
            .await
            .unwrap();
    }
    ui::patch_conversation_meta(&pool, &cast_conv, &serde_json::json!({ "phone": { "lastProactiveAt": 99 } }))
        .await
        .unwrap();
    let mut rows = phone::get_hosted_proactive(&pool).await.unwrap();
    rows.sort_by(|a, b| a.contact_kind.cmp(&b.contact_kind));
    let got: Vec<_> = rows
        .iter()
        .map(|r| (r.contact_kind.as_str(), r.contact_id.as_str(), r.talkativeness, r.last_proactive_at))
        .collect();
    assert_eq!(got, vec![("cast", "m1", 50, Some(99)), ("character", "c1", 50, None)]);
    // 주인·상대 meta는 그대로 (json_patch는 깊이 합침)
    assert_eq!(rows[0].conversation_id, cast_conv);

    // 하루 수: 출연진은 cast:<id>, 캐릭터는 캐릭터 id로 따로 센다
    let mut pro = msg(&cast_conv, "assistant", "뭐 해?");
    pro.meta = Some(serde_json::json!({ "info": { "proactive": true } }));
    ui::push_message(&pool, pro).await.unwrap();
    let mut pro = msg(&char_conv, "assistant", "안녕");
    pro.meta = Some(serde_json::json!({ "info": { "proactive": true } }));
    ui::push_message(&pool, pro).await.unwrap();
    let mut counts = phone::get_proactive_counts_since(&pool, 0, i64::MAX).await.unwrap();
    counts.sort();
    assert_eq!(counts, vec![("c1".to_string(), 1), ("cast:m1".to_string(), 1)]);
    assert!(phone::get_hosted_proactive(&pool).await.unwrap().iter().all(|r| r.unanswered));

    // 끄면 빠짐
    ui::patch_conversation_meta(&pool, &cast_conv, &serde_json::json!({ "phone": { "proactive": false } }))
        .await
        .unwrap();
    assert_eq!(phone::get_hosted_proactive(&pool).await.unwrap().len(), 1);
}

#[tokio::test]
async fn character_update_saves_notes_links_and_defaults() {
    let pool = pool().await;
    sqlx::query("INSERT INTO worldinfo_books (id, name, created_at, updated_at) VALUES ('b1', 'b1', 0, 0)")
        .execute(&pool)
        .await
        .unwrap();
    let input = crate::models::conversation::CharacterInput {
        name: "Aria".into(),
        avatar: None,
        description: "기사 지망생".into(),
        alternate_descriptions: vec![],
        first_message: Some("안녕!".into()),
        alternate_first_message: vec!["반가워".into()],
        example_dialogue: None,
        system_prompt_override: None,
        creator_notes: Some("<b>v2</b> 업데이트".into()),
        world_info_ids: vec!["b1".into()],
        tags: vec!["기사".into()],
        color: Some("#c94f78".into()),
        category: None,
        default_persona_id: Some("default".into()),
        default_prompt_preset_id: None,
        favorite: true,
    };
    let mut tx = pool.begin().await.unwrap();
    conv::update_character(&mut *tx, "c1", &input).await.unwrap();
    conv::replace_character_worldinfo(&mut tx, "c1", &input.world_info_ids).await.unwrap();
    tx.commit().await.unwrap();

    let c = conv::get_character(&pool, "c1").await.unwrap();
    assert_eq!(c.creator_notes.as_deref(), Some("<b>v2</b> 업데이트"));
    assert_eq!(c.world_info_ids, vec!["b1"]);
    assert_eq!(c.default_persona_id.as_deref(), Some("default"));
    assert_eq!(c.alternate_first_message, vec!["반가워"]);
    assert!(c.favorite);

    // 새로 만들 때도 기본 페르소나·제작자 메모가 저장됨
    let created = conv::create_character(&pool, input).await.unwrap();
    let got = conv::get_character(&pool, &created.id).await.unwrap();
    assert_eq!(got.default_persona_id.as_deref(), Some("default"));
    assert_eq!(got.creator_notes.as_deref(), Some("<b>v2</b> 업데이트"));
}

#[tokio::test]
async fn conversation_meta_patch_merges_and_removes() {
    let pool = pool().await;
    let id = new_conv(&pool).await;
    ui::patch_conversation_meta(
        &pool,
        &id,
        &serde_json::json!({ "branch": { "parentId": "p1", "seq": 3 }, "authorNote": "비 오는 밤" }),
    )
    .await
    .unwrap();
    ui::patch_conversation_meta(&pool, &id, &serde_json::json!({ "authorNote": null, "memory": "열쇠를 잃어버림" }))
        .await
        .unwrap();
    let meta = conv::get_conversation(&pool, &id).await.unwrap().meta.unwrap();
    assert_eq!(meta["branch"]["parentId"], "p1");
    assert_eq!(meta["memory"], "열쇠를 잃어버림");
    assert!(meta.get("authorNote").is_none());
}

/// 대화 페르소나는 대화에 고정한 값, 아니면 시스템 기본(사이드바 전역)을 쓴다.
#[tokio::test]
async fn conversation_persona_uses_conversation_then_global() {
    let pool = pool().await;
    for id in ["p-char", "p-mine", "p-global"] {
        sqlx::query("INSERT INTO personas (id, name, created_at, updated_at) VALUES (?, ?, 0, 0)")
            .bind(id)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE conv_settings SET default_persona_id = 'p-global' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let id = new_conv(&pool).await;
    // 빈 페르소나로 저장 = 풀림 (FK라 NULL로 들어간다)
    let opts = |p: &str| ConversationOptions {
        persona_id: p.into(),
        prompt_preset_id: None,
        api_profile_id: None,
        model: None,
    };
    ui::set_options(&pool, &id, &opts("")).await.unwrap();
    let c = conv::get_conversation(&pool, &id).await.unwrap();
    assert_eq!(c.persona_id, "");
    assert_eq!(
        conv::resolve_conv_persona(&pool, &c.persona_id, &c.character_id).await,
        "p-global",
        "캐릭터 기본이 없으면 전역"
    );
    sqlx::query("UPDATE characters SET default_persona_id = 'p-char' WHERE id = 'c1'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        conv::resolve_conv_persona(&pool, &c.persona_id, &c.character_id).await,
        "p-global",
        "existing conversations use the global default rather than a character default"
    );
    ui::set_options(&pool, &id, &opts("p-mine")).await.unwrap();
    let c = conv::get_conversation(&pool, &id).await.unwrap();
    assert_eq!(
        conv::resolve_conv_persona(&pool, &c.persona_id, &c.character_id).await,
        "p-mine",
        "잠근 대화의 값이 맨 앞"
    );
    // 캐릭터가 지워진 대화는 전역
    assert_eq!(conv::resolve_conv_persona(&pool, "", "").await, "p-global");
}

/// 캐릭터 변수 정의 저장·읽기 (5-F-4-3): 빈 목록은 NULL, 없는 캐릭터는 저장하지 않음
#[tokio::test]
async fn character_var_defs_round_trip() {
    use crate::models::conversation::{VarDef, VarKind};
    let pool = pool().await;
    assert!(conv::get_character_var_defs(&pool, "c1").await.unwrap().is_empty());
    let defs = vec![VarDef {
        key: "호감".into(),
        description: "아리아의 호감".into(),
        kind: VarKind::Number,
        default_value: Some("0".into()),
        min: Some(0.0),
        max: Some(10.0),
        max_step: Some(1.0),
        ai_read: true,
        ai_write: false,
        triggers: vec![],
    }];
    assert!(conv::upsert_character_var_defs(&pool, "c1", &defs).await.unwrap());
    assert_eq!(conv::get_character_var_defs(&pool, "c1").await.unwrap(), defs);
    assert!(conv::upsert_character_var_defs(&pool, "c1", &[]).await.unwrap());
    let raw: Option<String> = sqlx::query_scalar("SELECT var_defs FROM characters WHERE id = 'c1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(raw, None, "빈 목록은 NULL");
    assert!(!conv::upsert_character_var_defs(&pool, "nope", &defs).await.unwrap());
    assert!(conv::get_character_var_defs(&pool, "nope").await.is_err());
}

/// AI 변수 되돌리기 (5-F-4-4-2): 스와이프 넘기기 = 앞 몫 되돌리고 새 몫, 지우기 = 그 몫 되돌림, 분기 = 분기 뒤 몫을 되돌린 값
#[tokio::test]
async fn ai_var_changes_follow_swipes_deletes_and_branches() {
    use crate::service::chat::vars::{branch_vars, revert_messages, swap_changes, VarChange};
    let pool = pool().await;
    let id = new_conv(&pool).await;
    let vars = |c: &crate::models::conversation::Conversation| crate::service::chat::vars::current_vars(c.meta.as_ref());
    let ch = |k: &str, from: Option<&str>, to: &str| VarChange {
        key: k.into(),
        from: from.map(str::to_string),
        to: to.into(),
    };
    ui::patch_conversation_meta(&pool, &id, &serde_json::json!({ "variables": { "hp": "80" } }))
        .await
        .unwrap();
    // 두 응답: 100→90 (첫째), 90→80 (둘째)
    let first = vec![ch("hp", Some("100"), "90")];
    let second = vec![ch("hp", Some("90"), "80")];
    let mut a = msg(&id, "assistant", "첫째");
    a.meta = Some(serde_json::json!({ "varChanges": first }));
    let m1 = ui::push_message(&pool, a).await.unwrap();
    let mut b = msg(&id, "assistant", "둘째");
    b.meta = Some(serde_json::json!({ "varChanges": second }));
    let m2 = ui::push_message(&pool, b).await.unwrap();

    // 분기를 첫째에서 나누면 둘째의 몫이 되돌려진 90
    let branch = ui::copy_conversation(&pool, &id, "분기", Some(&m1.id)).await.unwrap();
    branch_vars(&pool, &id, &branch, m1.seq).await.unwrap();
    assert_eq!(vars(&conv::get_conversation(&pool, &branch).await.unwrap())["hp"], "90");
    assert_eq!(vars(&conv::get_conversation(&pool, &id).await.unwrap())["hp"], "80", "원래 대화는 그대로");

    // 둘째의 다른 스와이프(90→70)로 넘김
    let other = vec![ch("hp", Some("90"), "70")];
    swap_changes(&pool, &id, &second, &other).await.unwrap();
    assert_eq!(vars(&conv::get_conversation(&pool, &id).await.unwrap())["hp"], "70");
    swap_changes(&pool, &id, &other, &second).await.unwrap();
    assert_eq!(vars(&conv::get_conversation(&pool, &id).await.unwrap())["hp"], "80");

    // 두 메시지를 지우면 뒤에서부터 되돌려 처음 값(100)
    revert_messages(&pool, &id, &[m1, m2]).await.unwrap();
    assert_eq!(vars(&conv::get_conversation(&pool, &id).await.unwrap())["hp"], "100");
}

#[tokio::test]
async fn read_mode_conversation_refuses_generation() {
    // 5-E-6-2 (ADR-031): 읽기 모드로 바꾼 대화는 보내기·다시 생성·대필·/gen이 거절된다
    let pool = pool().await;
    let id = new_conv(&pool).await;
    let c = conv::get_conversation(&pool, &id).await.unwrap();
    assert!(crate::service::chat::chat_manager::reject_read_mode(&c).is_ok());
    assert!(ui::set_read_mode(&pool, &id, true).await.unwrap());
    let c = conv::get_conversation(&pool, &id).await.unwrap();
    assert!(crate::service::chat::chat_manager::reject_read_mode(&c).is_err());
    // 읽기 화면의 "여기서 분기해 채팅하기": 새 대화는 채팅 모드로 (read_mode를 옮기지 않음)
    let b = ui::copy_conversation(&pool, &id, "분기", None).await.unwrap();
    assert!(!conv::get_conversation(&pool, &b).await.unwrap().read_mode);
}

#[tokio::test]
async fn transfer_cards_are_accepted_or_returned_once() {
    use crate::service::chat::phone_extras::{apply_action, set_transfer_status, TransferAction};
    let pool = pool().await;
    let conv = new_conv(&pool).await;
    let card = ui::push_message(&pool, msg(&conv, "user", "밥값\n<transfer amount=\"30000\" memo=\"점심\"/>"))
        .await
        .unwrap();
    let plain = ui::push_message(&pool, msg(&conv, "user", "그냥 말")).await.unwrap();
    // 카드가 아닌 메시지는 바뀌지 않음
    assert!(!set_transfer_status(&pool, &plain.id, "accepted").await.unwrap());
    assert!(set_transfer_status(&pool, &card.id, "nope").await.is_err());
    // AI가 받기 → 내 마지막 대기 송금
    assert!(apply_action(&pool, &conv, TransferAction::Accept).await.unwrap());
    let m = ui::get_message(&pool, &card.id).await.unwrap();
    assert_eq!(
        m.meta.as_ref().and_then(|v| v.pointer("/transfer/status")).and_then(|v| v.as_str()),
        Some("accepted")
    );
    // 한 번만
    assert!(!set_transfer_status(&pool, &card.id, "returned").await.unwrap());
    assert!(!apply_action(&pool, &conv, TransferAction::Return).await.unwrap(), "대기 송금이 없음");
}
