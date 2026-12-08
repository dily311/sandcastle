//! 출연진 ↔ 캐릭터 복사 (M48-9). 둘 다 복사라 원본은 그대로 둔다.
//! - 출연진 → 캐릭터: 이름·설명·색·프사(파일 복사, 위치·확대) + 주인 캐릭터 에셋 중 그 사람 것(`이름_감정`, 별칭 포함)을 새 캐릭터의 `감정` 에셋으로.
//!   감정이 없는 기본 그림(`이름`)은 새 캐릭터 이름 키로 둔다.
//! - 캐릭터 → 출연진: 이름·설명·색·프사 + 그 캐릭터의 에셋을 주인 캐릭터의 `이름_키` 에셋으로.
use std::path::{Path, PathBuf};

use crate::{
    db::{self, cast as db_cast, conn::DbPool},
    error::{AppError, Result},
    models::{
        cast::{CastMember, CastMemberInput},
        conversation::{AvatarFit, Character, CharacterInput},
    },
    service::chat::{
        cast::{asset_names, split_person, upsert_member},
        chat_images::add_images_keyed,
    },
};

fn avatars_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("characters").join("avatars")
}

/// 프사 파일이 있으면 앱 아바타 폴더로 복사한 새 경로
fn copy_avatar_file(app_data_dir: &Path, src: Option<&str>, prefix: &str) -> Result<Option<String>> {
    match src.filter(|p| Path::new(p).is_file()) {
        Some(p) => Ok(Some(crate::commands::conversation::copy_avatar(&avatars_dir(app_data_dir), p, prefix)?)),
        None => Ok(None),
    }
}

/// 출연진의 주인 캐릭터 (대화방 출연진이면 그 대화방의 캐릭터)
async fn owner_character(db: &DbPool, m: &crate::models::cast::CastMemberRow) -> Result<String> {
    if let Some(c) = &m.character_id {
        return Ok(c.clone());
    }
    let conv = m.conversation_id.as_deref().unwrap_or_default();
    Ok(db::conversation::get_conversation(db, conv).await?.character_id)
}

pub async fn cast_to_character(db: &DbPool, app_data_dir: &Path, cast_id: &str) -> Result<Character> {
    let m = db_cast::get_cast_member(db, cast_id)
        .await
        .map_err(|_| AppError::not_found("출연진을 찾을 수 없습니다"))?;
    let owner_id = owner_character(db, &m).await?;
    let owner = db::conversation::get_character(db, &owner_id)
        .await
        .map_err(|_| AppError::not_found("캐릭터를 찾을 수 없습니다"))?;
    let ch = db::conversation::create_character(
        db,
        CharacterInput {
            name: m.name.trim().to_string(),
            avatar: None,
            description: m.description.clone(),
            alternate_descriptions: vec![],
            first_message: None,
            alternate_first_message: vec![],
            example_dialogue: None,
            system_prompt_override: None,
            creator_notes: None,
            world_info_ids: vec![],
            tags: vec![],
            color: m.color.clone(),
            category: None,
            default_persona_id: None,
            default_prompt_preset_id: None,
            favorite: false,
        },
    )
    .await?;
    if let Some(avatar) = copy_avatar_file(app_data_dir, m.avatar.as_deref(), "character")? {
        db::conversation::set_character_avatar(db, &ch.id, Some(&avatar)).await?;
        let fit = m.avatar_fit.as_deref().and_then(|f| serde_json::from_str::<AvatarFit>(f).ok());
        db::conversation::set_avatar_fit(db, "characters", &ch.id, fit).await?;
    }
    let people = vec![vec![owner.name.trim().to_string()], asset_names(&m)];
    let items: Vec<(PathBuf, String, Option<String>)> = db::character_image::get_character_images(db, &owner_id, false)
        .await?
        .into_iter()
        .filter_map(|r| match split_person(&r.key, &people) {
            Some((1, e)) => Some((
                app_data_dir.join(&r.file_path),
                r.folder,
                Some(if e.is_empty() { m.name.trim().to_string() } else { e }),
            )),
            _ => None,
        })
        .collect();
    if !items.is_empty() {
        add_images_keyed(db, app_data_dir, &ch.id, &items).await?;
    }
    Ok(db::conversation::get_character(db, &ch.id).await?)
}

pub async fn character_to_cast(db: &DbPool, app_data_dir: &Path, character_id: &str, owner_character_id: &str) -> Result<CastMember> {
    if character_id == owner_character_id {
        return Err(AppError::validation("자기 자신은 출연진이 될 수 없습니다", None));
    }
    let src = db::conversation::get_character(db, character_id)
        .await
        .map_err(|_| AppError::not_found("캐릭터를 찾을 수 없습니다"))?;
    let avatar = copy_avatar_file(app_data_dir, src.avatar.as_deref(), "cast")?;
    let name = src.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let member = upsert_member(
        db,
        CastMemberInput {
            id: None,
            character_id: Some(owner_character_id.to_string()),
            conversation_id: None,
            name: name.clone(),
            description: src.description.clone(),
            avatar_fit: avatar.as_ref().and(src.avatar_fit.as_ref()).and_then(|f| serde_json::to_string(f).ok()),
            avatar,
            color: src.color.clone(),
            status: String::new(),
            always_active: false,
            keys: vec![],
            aliases: vec![],
            enabled: true,
        },
    )
    .await?;
    let items: Vec<(PathBuf, String, Option<String>)> = db::character_image::get_character_images(db, character_id, false)
        .await?
        .into_iter()
        .map(|r| (app_data_dir.join(&r.file_path), r.folder, Some(format!("{name}_{}", r.key))))
        .collect();
    if !items.is_empty() {
        add_images_keyed(db, app_data_dir, owner_character_id, &items).await?;
    }
    Ok(member)
}
