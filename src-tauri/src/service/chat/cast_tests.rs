//! 등장인물 그림 저장 (5-F-2-2) — 실제 DB·임시 폴더, 실제 그림 파일
use std::path::{Path, PathBuf};

use super::*;

struct Env {
    db: DbPool,
    base: PathBuf,
    _dir: tempfile::TempDir,
}

async fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("appdata");
    let db = crate::db::conn::init_pool(base.clone()).await.unwrap();
    sqlx::query("INSERT INTO worldinfo_books (id, name, created_at, updated_at) VALUES ('b1', 'B', 0, 0)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO worldinfo_entries (id, book_id, keys, content, comment, category) VALUES ('e1', 'b1', '[\"유나\"]', '', '유나', '캐릭터')")
        .execute(&db)
        .await
        .unwrap();
    Env { db, base, _dir: dir }
}

/// 진짜 그림 파일 (webp로 바꿔 저장하므로 디코딩되는 그림이어야 함)
fn png(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    image::RgbaImage::new(4, 4).save(&p).unwrap();
    p
}

async fn emotions(e: &Env) -> Vec<String> {
    crate::db::worldinfo_image::get_all_worldinfo_entry_images(&e.db, &["e1".to_string()])
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.emotion)
        .collect()
}

#[tokio::test]
async fn images_take_the_file_name_as_emotion_and_replace_the_same_emotion() {
    let e = env().await;
    let src = e._dir.path();
    let added = add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png"), png(src, "cry.png")])
        .await
        .unwrap();
    assert_eq!(emotions(&e).await, vec!["smile", "cry"]);
    assert!(Path::new(&added[0].path).exists());
    assert!(added[0].path.replace('\\', "/").contains("characters/cast/b1/e1/"), "{}", added[0].path);

    // 같은 감정이면 그 그림을 바꿈 (id·순서 그대로)
    let again = add_entry_images(&e.db, &e.base, "e1", &[png(src, "Smile.png")]).await.unwrap();
    assert_eq!(again[0].id, added[0].id);
    assert_eq!(emotions(&e).await, vec!["smile", "cry"]);
}

#[tokio::test]
async fn emotion_rename_rejects_duplicates_and_format_characters() {
    let e = env().await;
    let src = e._dir.path();
    let added = add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png"), png(src, "cry.png")])
        .await
        .unwrap();
    // 빈 글 = 기본 그림
    set_entry_image_emotion(&e.db, &e.base, &added[1].id, " ").await.unwrap();
    assert_eq!(emotions(&e).await, vec!["smile", ""]);
    assert!(set_entry_image_emotion(&e.db, &e.base, &added[1].id, "SMILE").await.is_err(), "같은 감정");
    assert!(set_entry_image_emotion(&e.db, &e.base, &added[1].id, "a|b").await.is_err(), "형식 문자");
    assert!(set_entry_image_emotion(&e.db, &e.base, &added[1].id, "a:b").await.is_err(), "형식 문자");
}

#[tokio::test]
async fn deleting_an_image_or_the_entry_cleans_up() {
    let e = env().await;
    let src = e._dir.path();
    let added = add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png"), png(src, "cry.png")])
        .await
        .unwrap();
    delete_entry_image(&e.db, &e.base, &added[0].id).await.unwrap();
    assert_eq!(emotions(&e).await, vec!["cry"]);
    assert!(!Path::new(&added[0].path).exists(), "파일도 지움");

    // 항목을 지우면 행은 FK로, 폴더는 remove_entry_dir로
    crate::db::conversation::delete_worldinfo_entry(&e.db, "e1").await.unwrap();
    assert!(emotions(&e).await.is_empty());
    remove_entry_dir(&e.base, "b1", "e1");
    assert!(!e.base.join("characters/cast/b1/e1").exists());
}

/// 로어북을 휴지통에 넣으면 등장인물 그림 행·폴더도 같이 가고, 되살리면 같이 돌아온다
#[tokio::test]
async fn book_trash_takes_and_restores_cast_images() {
    use crate::service::data::trash::{move_to_trash, restore, TrashKind};
    let e = env().await;
    let src = e._dir.path();
    let added = add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png")]).await.unwrap();
    let item = move_to_trash(&e.db, &e.base, TrashKind::WorldinfoBook, "b1").await.unwrap();
    assert!(emotions(&e).await.is_empty());
    assert!(!Path::new(&added[0].path).exists(), "폴더가 휴지통으로");
    restore(&e.db, &e.base, &item.id).await.unwrap();
    assert_eq!(emotions(&e).await, vec!["smile"]);
    assert!(Path::new(&added[0].path).exists(), "파일도 돌아옴");
}

/// 5-F-2-1·5-F-2-3: 등장인물이 있을 때만 다인봇 지시, 그림이 있는 감정(기본 그림 빼고)을 사람마다, 메인 캐릭터 감정도
#[tokio::test]
async fn multi_char_prompt_lists_emotions_per_person() {
    let e = env().await;
    let none = crate::service::app_prompts::PresetPrompts::default();
    assert_eq!(multi_char_prompt(&e.db, &[], &[], &none).await, None);
    let entry = crate::models::conversation::WorldInfoEntry {
        id: "e1".into(),
        book_id: "b1".into(),
        keys: vec!["유나".into()],
        secondary_keys: vec![],
        content: String::new(),
        enabled: true,
        priority: 0,
        constant: false,
        comment: "유나".into(),
        category: CAST_CATEGORY.into(),
        cast_name: String::new(),
    };
    let plain = multi_char_prompt(&e.db, std::slice::from_ref(&entry), &[], &none)
        .await
        .expect("등장인물이 있음");
    assert!(plain.contains("these characters can appear in this story: 유나. "), "{plain}");
    assert!(plain.contains("Besides {{char}}, these"), "메인 감정이 없으면 빈 글: {plain}");

    let src = e._dir.path();
    let added = add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png"), png(src, "cry.png"), png(src, "base.png")])
        .await
        .unwrap();
    set_entry_image_emotion(&e.db, &e.base, &added[2].id, "").await.unwrap();
    let p = multi_char_prompt(&e.db, &[entry], &["joy".into()], &none).await.unwrap();
    assert!(p.contains("유나 (emotions: smile, cry)"), "{p}");
    assert!(p.contains("{{char}} (emotions: joy)"), "{p}");
    assert!(p.contains("`Name|emotion: text`"), "{p}");
}

/// 5-F-2-4: 대화에 걸린 로어북(캐릭터에 걸린 것 포함)의 등장인물과 그 그림
#[tokio::test]
async fn conversation_cast_comes_from_linked_lorebooks() {
    let e = env().await;
    sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', 'Aria', 0, 0)")
        .execute(&e.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO character_worldinfo (character_id, book_id) VALUES ('c1', 'b1')")
        .execute(&e.db)
        .await
        .unwrap();
    let conv = crate::db::conversation::create_conversation(
        &e.db,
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
    .unwrap();
    let src = e._dir.path();
    add_entry_images(&e.db, &e.base, "e1", &[png(src, "smile.png")]).await.unwrap();
    let cast = conversation_cast(&e.db, &e.base, &conv.id).await.unwrap();
    assert_eq!(cast.len(), 1);
    assert_eq!(cast[0].name, "유나");
    assert_eq!(cast[0].images.iter().map(|i| i.emotion.as_str()).collect::<Vec<_>>(), vec!["smile"]);
}

#[test]
fn folders_refuse_path_characters() {
    assert_eq!(entry_dir("b1", "../x"), None);
    assert_eq!(book_dir("a/b"), None);
    assert_eq!(book_dir("b1"), Some(PathBuf::from("characters").join("cast").join("b1")));
}
