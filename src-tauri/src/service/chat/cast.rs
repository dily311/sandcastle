//! 다인봇의 등장인물 (5-F-2, ADR-023): 대화에 걸린 로어북의 '캐릭터' 분류 항목.
//! 등장인물이 있으면 다인봇 지시(`{{multi_char}}`)를 보내고(5-F-2-1), 대필은 그 이름들에서 자른다(5-D-1).

use std::path::{Path, PathBuf};

use crate::{
    db::{conn::DbPool, worldinfo_image as wi_img},
    error::{AppError, Result},
    models::worldinfo_image::{WorldinfoEntryImage, WorldinfoEntryImageRow},
    service::chat::chat_images::{key_from_path, remove_image_files, store_image_in},
};

/// 등장인물로 보는 로어북 분류 (ADR-023)
pub const CAST_CATEGORY: &str = "캐릭터";

/// 등장인물 (이름, 그 이름의 항목 id들). 켜진 로어북 '캐릭터' 분류 항목의 대사 이름(5-F-2-6) → 제목 → 첫 키워드. 같은 이름은 한 사람
fn cast_entries(entries: &[crate::models::conversation::WorldInfoEntry]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for e in entries.iter().filter(|e| e.enabled && e.category.trim() == CAST_CATEGORY) {
        let name = [e.cast_name.trim(), e.comment.trim(), e.keys.first().map(|k| k.trim()).unwrap_or_default()]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or_default()
            .to_string();
        if name.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, ids)) => ids.push(e.id.clone()),
            None => out.push((name, vec![e.id.clone()])),
        }
    }
    out
}

/// 화면용 등장인물 (5-F-2-4): 이름과 그 사람의 그림들
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    pub name: String,
    pub images: Vec<WorldinfoEntryImage>,
}

/// 이 대화의 등장인물과 그림 (대화·캐릭터·페르소나에 걸린 켜진 로어북 — 보낼 때와 같은 범위)
pub async fn conversation_cast(db: &DbPool, base: &Path, conversation_id: &str) -> Result<Vec<CastMember>> {
    let conv = crate::db::conversation::get_conversation(db, conversation_id).await?;
    let persona_id = crate::db::conversation::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
    let entries = crate::db::conversation::get_all_conv_worldinfo_book_with_entries(db, conversation_id, &conv.character_id, &persona_id).await?;
    let cast = cast_entries(&entries);
    let ids: Vec<String> = cast.iter().flat_map(|(_, ids)| ids.clone()).collect();
    let rows = wi_img::get_all_worldinfo_entry_images(db, &ids).await?;
    Ok(cast
        .into_iter()
        .map(|(name, ids)| CastMember {
            name,
            images: rows
                .iter()
                .filter(|r| ids.contains(&r.entry_id))
                .cloned()
                .map(|r| WorldinfoEntryImage::from_row(r, base))
                .collect(),
        })
        .collect())
}

/// 여러 캐릭터 대화의 등장인물 이름 (겹치면 한 번)
pub fn cast_names(entries: &[crate::models::conversation::WorldInfoEntry]) -> Vec<String> {
    cast_entries(entries).into_iter().map(|(n, _)| n).collect()
}

/// 감정 목록 글: 비었으면 빈 글, 있으면 ` (emotions: smile, cry)`
pub fn emotions_text(emotions: &[String]) -> String {
    match emotions.is_empty() {
        true => String::new(),
        false => format!(" (emotions: {})", emotions.join(", ")),
    }
}

/// 다인봇 지시 (프리셋 블록의 `{{multi_char}}` 자리, 5-F-2-1·5-F-2-3). 등장인물이 없으면 None — 지시를 보내지 않는다.
/// 사람마다 그림이 있는 감정 이름을 붙이고(`{{names}}`), 메인 캐릭터는 `char_emotions`(지금 판의 켜진 에셋 키, `{{char_emotions}}`)
pub async fn multi_char_prompt(
    db: &DbPool,
    entries: &[crate::models::conversation::WorldInfoEntry],
    char_emotions: &[String],
    preset: &crate::service::app_prompts::PresetPrompts,
) -> Option<String> {
    let cast = cast_entries(entries);
    if cast.is_empty() {
        return None;
    }
    let ids: Vec<String> = cast.iter().flat_map(|(_, ids)| ids.clone()).collect();
    let images = wi_img::get_all_worldinfo_entry_images(db, &ids).await.unwrap_or_default();
    let names: Vec<String> = cast
        .iter()
        .map(|(name, ids)| {
            let mut emotions: Vec<String> = vec![];
            for r in images.iter().filter(|r| ids.contains(&r.entry_id) && !r.emotion.is_empty()) {
                if !emotions.iter().any(|e| e.eq_ignore_ascii_case(&r.emotion)) {
                    emotions.push(r.emotion.clone());
                }
            }
            format!("{name}{}", emotions_text(&emotions))
        })
        .collect();
    Some(crate::service::app_prompts::multi_char(
        &names.join(", "),
        &emotions_text(char_emotions),
        preset,
    ))
}

// ---------------------------------------------------------------------------
// 등장인물 그림 (5-F-2-2): 로어북 '캐릭터' 항목의 감정 이름별 그림
// ---------------------------------------------------------------------------

/// 등장인물 그림 폴더 (앱 데이터 폴더 기준). id에 경로 문자가 있으면 None
pub fn entry_dir(book_id: &str, entry_id: &str) -> Option<PathBuf> {
    let safe = |s: &str| !s.is_empty() && !s.contains(['/', '\\', '.']);
    (safe(book_id) && safe(entry_id)).then(|| PathBuf::from("characters").join("cast").join(book_id).join(entry_id))
}

/// 로어북 하나의 등장인물 그림 폴더
pub fn book_dir(book_id: &str) -> Option<PathBuf> {
    (!book_id.is_empty() && !book_id.contains(['/', '\\', '.'])).then(|| PathBuf::from("characters").join("cast").join(book_id))
}

/// 감정 이름 정리: 빈 글 = 기본 그림. `|`·`:`·태그 문자는 형식(`이름|감정:`)을 깨므로 못 씀
pub fn normalize_emotion(raw: &str) -> Result<String> {
    let e = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if e.chars().any(|c| matches!(c, '|' | ':' | '：' | '<' | '>' | '/' | '\\' | ',')) {
        return Err(AppError::validation("감정 이름에는 | : < > / \\ , 를 쓸 수 없습니다", None));
    }
    if e.chars().count() > 40 {
        return Err(AppError::validation("감정 이름은 40자 이하로 정해 주세요", None));
    }
    Ok(e)
}

async fn book_of(db: &DbPool, entry_id: &str) -> Result<String> {
    sqlx::query_scalar::<_, String>("SELECT book_id FROM worldinfo_entries WHERE id = ?")
        .bind(entry_id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| AppError::not_found("로어북 항목을 찾을 수 없습니다"))
}

/// 그림 넣기: 감정 이름은 파일 이름(SillyTavern 표정 스프라이트처럼 `smile.png` → smile). 같은 감정이 있으면 그 그림을 바꿈
pub async fn add_entry_images(db: &DbPool, base: &Path, entry_id: &str, paths: &[PathBuf]) -> Result<Vec<WorldinfoEntryImage>> {
    let book_id = book_of(db, entry_id).await?;
    let dir = entry_dir(&book_id, entry_id).ok_or_else(|| AppError::validation("잘못된 항목 id", None))?;
    let mut existing_rows = wi_img::get_all_worldinfo_entry_images(db, &[entry_id.to_string()]).await?;
    let mut next_order = wi_img::next_worldinfo_entry_image_order(db, entry_id).await?;
    let mut out = vec![];
    for source in paths {
        let emotion = normalize_emotion(&key_from_path(source)).unwrap_or_default();
        let existing_idx = existing_rows.iter().position(|r| r.emotion.eq_ignore_ascii_case(&emotion));
        let existing = existing_idx.map(|i| existing_rows[i].clone());
        let id = existing.as_ref().map(|r| r.id.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let (file_path, thumb_path) = {
            let (base, dir, id, source) = (base.to_path_buf(), dir.clone(), id.clone(), source.clone());
            tokio::task::spawn_blocking(move || store_image_in(&base, &dir, &id, &source))
                .await
                .map_err(|e| AppError::internal(e.to_string()))??
        };
        let now = chrono::Utc::now().timestamp_millis();
        let sort_order = match &existing {
            Some(r) => r.sort_order,
            None => {
                let o = next_order;
                next_order += 1;
                o
            }
        };
        let row = WorldinfoEntryImageRow {
            id,
            entry_id: entry_id.to_string(),
            // 바꿀 때는 원래 감정 이름(대소문자 포함)을 그대로
            emotion: existing.as_ref().map(|r| r.emotion.clone()).unwrap_or(emotion),
            file_path,
            thumb_path: Some(thumb_path),
            sort_order,
            created_at: existing.as_ref().map(|r| r.created_at).unwrap_or(now),
            updated_at: now,
        };
        if let Some(i) = existing_idx {
            existing_rows[i] = row.clone();
        } else {
            existing_rows.push(row.clone());
        }
        wi_img::upsert_worldinfo_entry_image(db, &row).await?;
        out.push(WorldinfoEntryImage::from_row(row, base));
    }
    Ok(out)
}

/// 감정 이름 바꾸기 (같은 항목에 같은 이름이 있으면 거절)
pub async fn set_entry_image_emotion(db: &DbPool, base: &Path, id: &str, emotion: &str) -> Result<WorldinfoEntryImage> {
    let mut row = wi_img::get_worldinfo_entry_image(db, id).await?;
    let emotion = normalize_emotion(emotion)?;
    if wi_img::worldinfo_entry_emotion_exists(db, &row.entry_id, &emotion, Some(id)).await? {
        return Err(AppError::validation(format!("이 인물에 이미 같은 감정이 있습니다: {emotion}"), None));
    }
    row.emotion = emotion;
    row.updated_at = chrono::Utc::now().timestamp_millis();
    wi_img::upsert_worldinfo_entry_image(db, &row).await?;
    Ok(WorldinfoEntryImage::from_row(row, base))
}

pub async fn delete_entry_image(db: &DbPool, base: &Path, id: &str) -> Result<()> {
    let row = wi_img::get_worldinfo_entry_image(db, id).await?;
    wi_img::delete_worldinfo_entry_image(db, id).await?;
    remove_image_files(base, &[&row.file_path, row.thumb_path.as_deref().unwrap_or_default()]);
    Ok(())
}

/// 항목을 지웠을 때 그 그림 폴더 (행은 FK로 같이 지워짐)
pub fn remove_entry_dir(base: &Path, book_id: &str, entry_id: &str) {
    if let Some(d) = entry_dir(book_id, entry_id) {
        let _ = std::fs::remove_dir_all(base.join(d));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_names_come_from_enabled_character_entries() {
        let e = |comment: &str, keys: &[&str], category: &str, enabled: bool| crate::models::conversation::WorldInfoEntry {
            id: comment.into(),
            book_id: "b".into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
            secondary_keys: vec![],
            content: String::new(),
            enabled,
            priority: 0,
            constant: false,
            comment: comment.into(),
            category: category.into(),
            cast_name: String::new(),
        };
        let entries = [
            e("유나", &["유나"], "캐릭터", true),
            e("", &["세라", "S"], "캐릭터", true),
            e("유나", &[], "캐릭터", true),
            e("숲", &["숲"], "장소", true),
            e("꺼짐", &["꺼짐"], "캐릭터", false),
        ];
        assert_eq!(cast_names(&entries), vec!["유나".to_string(), "세라".to_string()]);
        // 대사 이름이 있으면 그것 (5-F-2-6)
        let named = crate::models::conversation::WorldInfoEntry {
            cast_name: "Yuna".into(),
            ..e("유나", &["유나"], "캐릭터", true)
        };
        assert_eq!(cast_names(&[named]), vec!["Yuna".to_string()]);
    }
}

#[cfg(test)]
#[path = "cast_tests.rs"]
mod storage_tests;
