//! 다인봇 출연진 (M46) — 실제 DB·임시 폴더, 실제 그림 파일
use std::path::{Path, PathBuf};

use super::*;
use crate::models::cast::CastMemberInput;

struct Env {
    db: DbPool,
    base: PathBuf,
    conv: String,
    _dir: tempfile::TempDir,
}

async fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("appdata");
    let db = crate::db::conn::init_pool(base.clone()).await.unwrap();
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', 'Aria', 0, 0)")
        .execute(&db)
        .await
        .unwrap();
    let conv = crate::db::conversation::create_conversation(
        &db,
        crate::models::conversation::ConversationInput {
            host_conversation_id: None,
            title: "t".into(),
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
    .id;
    Env { db, base, conv, _dir: dir }
}

fn input(name: &str) -> CastMemberInput {
    CastMemberInput {
        id: None,
        character_id: None,
        conversation_id: None,
        name: name.into(),
        description: String::new(),
        avatar: None,
        avatar_fit: None,
        color: None,
        status: String::new(),
        always_active: false,
        keys: vec![],
        enabled: true,
    }
}

async fn of_character(e: &Env, name: &str) -> CastMember {
    upsert_member(
        &e.db,
        CastMemberInput {
            character_id: Some("c1".into()),
            ..input(name)
        },
    )
    .await
    .unwrap()
}

async fn of_room(e: &Env, name: &str) -> CastMember {
    upsert_member(
        &e.db,
        CastMemberInput {
            conversation_id: Some(e.conv.clone()),
            ..input(name)
        },
    )
    .await
    .unwrap()
}

/// 진짜 그림 파일 (webp로 바꿔 저장하므로 디코딩되는 그림이어야 함)
fn png(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    image::RgbaImage::new(4, 4).save(&p).unwrap();
    p
}

async fn emotions(e: &Env, member: &str) -> Vec<String> {
    crate::db::cast::get_cast_images(&e.db, &[member.to_string()])
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.emotion)
        .collect()
}

fn names(rows: &[CastMemberRow]) -> Vec<&str> {
    rows.iter().map(|m| m.name.as_str()).collect()
}

#[tokio::test]
async fn a_member_belongs_to_exactly_one_owner() {
    let e = env().await;
    assert!(upsert_member(&e.db, input("유나")).await.is_err(), "주인 없음");
    let both = CastMemberInput {
        character_id: Some("c1".into()),
        conversation_id: Some(e.conv.clone()),
        ..input("유나")
    };
    assert!(upsert_member(&e.db, both).await.is_err(), "주인 둘");
    assert!(
        upsert_member(
            &e.db,
            CastMemberInput {
                character_id: Some("c1".into()),
                ..input("a|b")
            }
        )
        .await
        .is_err(),
        "형식 문자"
    );

    // 고칠 때 주인은 그대로
    let m = of_character(&e, "유나").await;
    let moved = upsert_member(
        &e.db,
        CastMemberInput {
            id: Some(m.id.clone()),
            conversation_id: Some(e.conv.clone()),
            description: "  동생  ".into(),
            ..input("유나")
        },
    )
    .await
    .unwrap();
    assert_eq!(moved.character_id.as_deref(), Some("c1"));
    assert_eq!(moved.conversation_id, None);
    assert_eq!(moved.description, "동생");
}

/// A안: 대화방 출연진 = 캐릭터 출연진(대화방에서 끈 것 빼고) + 대화방 출연진, 실시간. 스위치가 꺼지면 아무도 없음
#[tokio::test]
async fn room_cast_is_the_live_union_behind_the_switch() {
    let e = env().await;
    let yuna = of_character(&e, "유나").await;
    let sera = of_character(&e, "세라").await;
    of_room(&e, "민호").await;

    assert!(active_cast(&e.db, &e.conv, "c1").await.unwrap().is_empty(), "기본은 꺼짐");
    crate::db::cast::set_character_multi_char(&e.db, "c1", true).await.unwrap();
    assert_eq!(names(&active_cast(&e.db, &e.conv, "c1").await.unwrap()), vec!["유나", "세라", "민호"]);

    // 대화방에서 캐릭터 출연진 하나 끄기
    crate::db::cast::set_cast_off(&e.db, &e.conv, &sera.id, true, 1).await.unwrap();
    assert_eq!(names(&active_cast(&e.db, &e.conv, "c1").await.unwrap()), vec!["유나", "민호"]);

    // 캐릭터에 나중에 더한 출연진도 바로 보인다 (복사가 아니라 합집합)
    of_character(&e, "지호").await;
    assert_eq!(names(&active_cast(&e.db, &e.conv, "c1").await.unwrap()), vec!["유나", "지호", "민호"]);

    // 출연진 자체를 끄면 어디서도 안 나온다
    upsert_member(
        &e.db,
        CastMemberInput {
            id: Some(yuna.id.clone()),
            enabled: false,
            ..input("유나")
        },
    )
    .await
    .unwrap();
    assert_eq!(names(&active_cast(&e.db, &e.conv, "c1").await.unwrap()), vec!["지호", "민호"]);

    // 대화방이 덮어쓰기: 끔 → 아무도 없음, 따름(None) → 캐릭터 값
    crate::db::cast::set_conversation_multi_char(&e.db, &e.conv, Some(false)).await.unwrap();
    assert!(active_cast(&e.db, &e.conv, "c1").await.unwrap().is_empty());
    crate::db::cast::set_conversation_multi_char(&e.db, &e.conv, None).await.unwrap();
    assert_eq!(active_cast(&e.db, &e.conv, "c1").await.unwrap().len(), 2);

    let room = room_cast(&e.db, &e.base, &e.conv).await.unwrap();
    assert!(room.character_enabled && room.enabled && room.conversation_enabled.is_none());
    assert_eq!(room.members.len(), 4, "화면에는 꺼진 것도 보임");
    assert!(room.members.iter().find(|m| m.member.id == sera.id).unwrap().off_here);
}

/// 폰은 1:1 문자: 캐릭터가 다인봇을 켜 두어도 폰 대화(출연진 연락처 포함)에는 출연진이 없다 (M47-1)
#[tokio::test]
async fn phone_conversations_have_no_cast() {
    let e = env().await;
    crate::db::cast::set_character_multi_char(&e.db, "c1", true).await.unwrap();
    let yuna = of_character(&e, "유나").await;
    let phone = crate::db::conversation::create_conversation(
        &e.db,
        crate::models::conversation::ConversationInput {
            host_conversation_id: Some(e.conv.clone()),
            title: "유나".into(),
            character_id: "c1".into(),
            persona_id: "default".into(),
            world_info_ids: vec![],
            mode: "phone".into(),
            meta: Some(serde_json::json!({ "phone": { "owner": { "kind": "persona", "id": "default" }, "contact": { "kind": "cast", "id": yuna.id } } })),
            images_enabled: None,
        },
    )
    .await
    .unwrap()
    .id;
    assert!(active_cast(&e.db, &phone, "c1").await.unwrap().is_empty());
    assert_eq!(active_cast(&e.db, &e.conv, "c1").await.unwrap().len(), 1, "호스트 대화방은 그대로");
}

#[tokio::test]
async fn same_name_in_the_room_wins_over_the_character() {
    let e = env().await;
    crate::db::cast::set_character_multi_char(&e.db, "c1", true).await.unwrap();
    of_character(&e, "유나").await;
    let mine = of_room(&e, "유나").await;
    let cast = active_cast(&e.db, &e.conv, "c1").await.unwrap();
    assert_eq!(cast.len(), 1);
    assert_eq!(cast[0].id, mine.id);
}

/// 설명은 월드인포처럼: 상시면 constant, 아니면 키워드(없으면 이름). 설명이 없으면 넣지 않음
#[tokio::test]
async fn descriptions_become_world_info_entries() {
    let e = env().await;
    let mk = |name: &str, desc: &str, always: bool, keys: &[&str]| CastMemberInput {
        character_id: Some("c1".into()),
        description: desc.into(),
        always_active: always,
        keys: keys.iter().map(|k| k.to_string()).collect(),
        ..input(name)
    };
    for i in [
        mk("유나", "동생", true, &[]),
        mk("세라", "친구", false, &["S", " "]),
        mk("민호", "", false, &[]),
        mk("지호", "선배", false, &[]),
    ] {
        upsert_member(&e.db, i).await.unwrap();
    }
    let rows = crate::db::cast::list_character_cast(&e.db, "c1").await.unwrap();
    let wi = cast_world_info(&rows);
    assert_eq!(wi.len(), 3);
    assert!(wi[0].constant && wi[0].content == "유나: 동생");
    assert_eq!(wi[1].keys, vec!["S"]);
    assert!(!wi[1].constant);
    assert_eq!(wi[2].keys, vec!["지호"], "키워드가 없으면 이름");
    assert_eq!(wi[2].book_id, CAST_BOOK_ID);
}

#[tokio::test]
async fn images_take_the_file_name_as_emotion_and_replace_the_same_emotion() {
    let e = env().await;
    let m = of_character(&e, "유나").await;
    let src = e._dir.path();
    let added = add_images(&e.db, &e.base, &m.id, &[png(src, "smile.png"), png(src, "cry.png")]).await.unwrap();
    assert_eq!(emotions(&e, &m.id).await, vec!["smile", "cry"]);
    assert!(Path::new(&added[0].path).exists());
    assert!(
        added[0].path.replace('\\', "/").contains(&format!("characters/c1/cast/{}/", m.id)),
        "{}",
        added[0].path
    );

    // 같은 감정이면 그 그림을 바꿈 (id·순서 그대로)
    let again = add_images(&e.db, &e.base, &m.id, &[png(src, "Smile.png")]).await.unwrap();
    assert_eq!(again[0].id, added[0].id);
    assert_eq!(emotions(&e, &m.id).await, vec!["smile", "cry"]);

    set_image_emotion(&e.db, &e.base, &added[1].id, " ").await.unwrap();
    assert_eq!(emotions(&e, &m.id).await, vec!["smile", ""], "빈 글 = 기본 그림");
    assert!(set_image_emotion(&e.db, &e.base, &added[1].id, "SMILE").await.is_err(), "같은 감정");
    assert!(set_image_emotion(&e.db, &e.base, &added[1].id, "a|b").await.is_err(), "형식 문자");

    delete_image(&e.db, &e.base, &added[0].id).await.unwrap();
    assert!(!Path::new(&added[0].path).exists(), "파일도 지움");

    // 출연진을 지우면 그림 행은 FK로, 폴더는 같이
    delete_member(&e.db, &e.base, &m.id).await.unwrap();
    assert!(emotions(&e, &m.id).await.is_empty());
    assert!(!e.base.join(format!("characters/c1/cast/{}", m.id)).exists());
}

/// 대화방을 휴지통에 넣으면 대화방 출연진·그림 폴더도 같이 가고, 되살리면 같이 돌아온다
#[tokio::test]
async fn conversation_trash_takes_and_restores_room_cast() {
    use crate::service::data::trash::{move_to_trash, restore, TrashKind};
    let e = env().await;
    let m = of_room(&e, "민호").await;
    let added = add_images(&e.db, &e.base, &m.id, &[png(e._dir.path(), "smile.png")]).await.unwrap();
    assert!(added[0].path.replace('\\', "/").contains(&format!("characters/cast/{}/{}/", e.conv, m.id)));
    let item = move_to_trash(&e.db, &e.base, TrashKind::Conversation, &e.conv).await.unwrap();
    assert!(emotions(&e, &m.id).await.is_empty());
    assert!(!Path::new(&added[0].path).exists(), "폴더가 휴지통으로");
    restore(&e.db, &e.base, &item.id).await.unwrap();
    assert_eq!(emotions(&e, &m.id).await, vec!["smile"]);
    assert!(Path::new(&added[0].path).exists(), "파일도 돌아옴");
}

/// 5-F-2-1·5-F-2-3: 출연진이 있을 때만 다인봇 지시, 그림이 있는 감정(기본 그림 빼고)을 사람마다, 메인 캐릭터 감정도
#[tokio::test]
async fn multi_char_prompt_lists_emotions_per_person() {
    let e = env().await;
    let none = crate::service::app_prompts::PresetPrompts::default();
    assert_eq!(multi_char_prompt(&e.db, &[], &[], &none).await, None);
    let m = of_character(&e, "유나").await;
    let rows = crate::db::cast::list_character_cast(&e.db, "c1").await.unwrap();
    let plain = multi_char_prompt(&e.db, &rows, &[], &none).await.expect("출연진이 있음");
    assert!(plain.contains("these characters can appear in this story: 유나. "), "{plain}");
    assert!(plain.contains("Besides {{char}}, these"), "메인 감정이 없으면 빈 글: {plain}");

    let src = e._dir.path();
    let added = add_images(&e.db, &e.base, &m.id, &[png(src, "smile.png"), png(src, "cry.png"), png(src, "base.png")])
        .await
        .unwrap();
    set_image_emotion(&e.db, &e.base, &added[2].id, "").await.unwrap();
    let p = multi_char_prompt(&e.db, &rows, &["joy".into()], &none).await.unwrap();
    assert!(p.contains("유나 (emotions: smile, cry)"), "{p}");
    assert!(p.contains("{{char}} (emotions: joy)"), "{p}");
    assert!(p.contains("`Name|emotion: text`"), "{p}");
}

/// 대화방 분기: 대화방 출연진(그림째)·끈 캐릭터 출연진·스위치가 새 대화방으로 복사되고, 원래 것과 따로 논다
#[tokio::test]
async fn branch_copies_room_cast() {
    let e = env().await;
    let sera = of_character(&e, "세라").await;
    let m = of_room(&e, "민호").await;
    add_images(&e.db, &e.base, &m.id, &[png(e._dir.path(), "smile.png")]).await.unwrap();
    crate::db::cast::set_cast_off(&e.db, &e.conv, &sera.id, true, 1).await.unwrap();
    crate::db::cast::set_conversation_multi_char(&e.db, &e.conv, Some(true)).await.unwrap();

    let b = crate::db::chat_ui::copy_conversation(&e.db, &e.conv, "분기", None).await.unwrap();
    copy_room_cast(&e.db, &e.base, &e.conv, &b).await.unwrap();
    let room = room_cast(&e.db, &e.base, &b).await.unwrap();
    assert_eq!(room.conversation_enabled, Some(true));
    assert!(room.members.iter().find(|x| x.member.id == sera.id).unwrap().off_here);
    let copy = room.members.iter().find(|x| x.member.name == "민호").unwrap();
    assert_ne!(copy.member.id, m.id);
    assert_eq!(copy.images.len(), 1);
    assert!(Path::new(&copy.images[0].path).is_file());
    assert!(copy.images[0]
        .path
        .replace('\\', "/")
        .contains(&format!("characters/cast/{b}/{}/", copy.member.id)));

    // 원래 대화방 출연진을 지워도 분기의 것은 남는다
    delete_member(&e.db, &e.base, &m.id).await.unwrap();
    assert!(Path::new(&copy.images[0].path).is_file());
}

/// 로어북 → 출연진: 캐릭터의 로어북 항목만 후보, 이름 = 제목 → 첫 키워드, 원본은 두기·끄기·지우기
#[tokio::test]
async fn lorebook_entries_become_cast() {
    let e = env().await;
    for sql in [
        "INSERT INTO worldinfo_books (id, name, created_at, updated_at) VALUES ('b1', 'B', 0, 0), ('b2', 'Other', 0, 0)",
        "INSERT INTO character_worldinfo (character_id, book_id) VALUES ('c1', 'b1')",
        r#"INSERT INTO worldinfo_entries (id, book_id, keys, content, constant, comment, category) VALUES
           ('e1', 'b1', '["유나"]', '동생', 1, '유나', '캐릭터'),
           ('e2', 'b1', '["세라", "S"]', '친구', 0, '', '캐릭터'),
           ('e3', 'b1', '["a"]', '이상한 이름', 0, 'x|y: z', ''),
           ('e4', 'b2', '["숲"]', '안 붙은 책', 0, '숲', '')"#,
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&e.db).await.unwrap();
    }
    let c = lorebook_candidates(&e.db, Some("c1"), None).await.unwrap();
    assert_eq!(c.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["유나", "세라", "x y z"]);
    assert_eq!(c[0].category, "캐릭터");
    // 대화방 범위도 캐릭터 로어북을 포함
    assert_eq!(lorebook_candidates(&e.db, None, Some(&e.conv)).await.unwrap().len(), 3);

    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let got = import_from_lorebook(&e.db, Some("c1".into()), None, &ids(&["e1", "e2"]), CastSourceAction::Disable)
        .await
        .unwrap();
    assert_eq!(got.len(), 2);
    assert!(got[0].always_active && got[0].keys.is_empty(), "이름과 같은 키워드 하나는 비움");
    assert_eq!((got[1].name.as_str(), got[1].description.as_str()), ("세라", "친구"));
    assert_eq!(got[1].keys, vec!["세라", "S"]);
    let enabled: Vec<i64> = sqlx::query_scalar("SELECT enabled FROM worldinfo_entries WHERE id IN ('e1','e2')")
        .fetch_all(&e.db)
        .await
        .unwrap();
    assert_eq!(enabled, vec![0, 0], "원본 끔");

    import_from_lorebook(&e.db, None, Some(e.conv.clone()), &ids(&["e3"]), CastSourceAction::Delete)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM worldinfo_entries WHERE id = 'e3'")
        .fetch_one(&e.db)
        .await
        .unwrap();
    assert_eq!(left, 0, "원본 지움");
    assert_eq!(crate::db::cast::list_conversation_cast(&e.db, &e.conv).await.unwrap()[0].name, "x y z");
    assert!(import_from_lorebook(&e.db, None, None, &ids(&["e4"]), CastSourceAction::Keep).await.is_err());
}

#[test]
fn folders_refuse_path_characters() {
    assert_eq!(conversation_dir("a/b"), None);
    assert_eq!(conversation_dir("v1"), Some(PathBuf::from("characters").join("cast").join("v1")));
}
