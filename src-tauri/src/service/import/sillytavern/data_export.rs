//! 샌드캐슬 → SillyTavern 사용자 폴더 모양 zip (5-E-20-4-2, ADR-024).
//! zip 안 `default-user/` 아래를 SillyTavern의 `data/default-user`에 그대로 넣으면 된다.
//!
//! - characters/<이름>.png — 카드(아바타 그림 안에 카드 JSON). 파일 이름이 채팅 폴더 이름이 된다
//! - characters/<이름>/[버전 폴더/]<키>.webp — 캐릭터 이미지 에셋 (버전 폴더 유지)
//! - chats/<이름>/<대화 제목>.jsonl — 그 캐릭터의 대화(폰 대화 포함)
//! - worlds/<로어북 이름>.json
//! - User Avatars/<파일>.png + personas.json — 페르소나 그림과 "페르소나 관리 > 복원"용 백업 (별칭·로어북·봇/채팅 연결 포함)
//! - OpenAI Settings/<프리셋 이름>.json — Chat Completion 프리셋(프리셋에 묶인 정규식 포함, 5-E-20-4-3)
//! - regex/sandcastle-regex.json — 전역 정규식 ("정규식 > 가져오기"로 넣음)
//! - backgrounds/<파일> — 배경 이미지
//! - QuickReplies/<세트 이름>.json — 빠른 답장 세트
//!
//! `settings.json`은 만들지 않는다 (사용자의 SillyTavern 설정을 덮어쓰지 않게).
//! 게임·위젯·상태 같은 샌드캐슬 전용 기능은 넣지 않는다.
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    path::{Path, PathBuf},
};

use serde::Serialize;
use serde_json::{json, Map, Value};

use super::{
    export::{to_jsonl, JsonlChat, JsonlOptions},
    StProgress, StProgressThrottle,
};
use crate::{
    db::{self, conn::DbPool},
    error::{AppError, Result},
    models::regex::RegexScope,
};

const ROOT: &str = "default-user";

#[derive(Debug, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SillyTavernDataExport {
    pub characters: usize,
    pub character_images: usize,
    pub chats: usize,
    pub books: usize,
    pub presets: usize,
    pub personas: usize,
    pub regex: usize,
    pub backgrounds: usize,
    pub quick_replies: usize,
    /// 넣지 못한 것 (이름: 이유)
    pub warnings: Vec<String>,
}

/// 파일 이름으로 쓸 수 없는 글자를 바꾸고, 같은 폴더 안에서 겹치지 않게 " (2)"…를 붙인다
fn unique_name(raw: &str, taken: &mut HashSet<String>) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let base = if clean.is_empty() {
        "unnamed".to_string()
    } else {
        clean.chars().take(80).collect()
    };
    let mut name = base.clone();
    let mut n = 2;
    while !taken.insert(name.to_lowercase()) {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}

struct Zip {
    w: zip::ZipWriter<std::io::BufWriter<std::fs::File>>,
}
impl Zip {
    fn add(&mut self, rel: &str, bytes: &[u8]) -> Result<()> {
        let opt = zip::write::SimpleFileOptions::default().large_file(bytes.len() as u64 > u32::MAX as u64);
        self.w
            .start_file(format!("{ROOT}/{rel}"), opt)
            .map_err(|e| AppError::io(format!("zip에 쓸 수 없습니다: {e}")))?;
        self.w.write_all(bytes).map_err(|e| AppError::io(format!("zip에 쓸 수 없습니다: {e}")))
    }
}

fn sanitize_folder_rel(raw: &str) -> String {
    raw.split(['/', '\\'])
        .map(|seg| {
            let clean: String = seg
                .chars()
                .map(|c| {
                    if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            clean.trim().trim_matches('.').trim().to_string()
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn collect_export_backgrounds(app_data_dir: &Path, configured: &[String]) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<PathBuf> = vec![];
    let mut push_if_valid = |p: PathBuf| {
        if !p.is_file() {
            return;
        }
        let key = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if seen.insert(key) {
            out.push(p);
        }
    };
    for s in configured {
        push_if_valid(PathBuf::from(s));
    }
    if let Ok(entries) = std::fs::read_dir(app_data_dir.join("backgrounds")) {
        let mut extra: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        extra.sort();
        for p in extra {
            push_if_valid(p);
        }
    }
    out
}

pub async fn export_data_zip(db: &DbPool, app_data_dir: &Path, path: &Path) -> Result<SillyTavernDataExport> {
    export_data_zip_with_progress(db, app_data_dir, &[], path, &|_| {}).await
}

pub async fn export_data_zip_with_progress(
    db: &DbPool,
    app_data_dir: &Path,
    backgrounds: &[String],
    path: &Path,
    progress: &(dyn Fn(StProgress) + Send + Sync),
) -> Result<SillyTavernDataExport> {
    let throttle = StProgressThrottle::new(progress);
    throttle.emit(StProgress::step("export", "preparing"));
    tokio::task::yield_now().await;

    let file = std::fs::File::create(path).map_err(|e| AppError::io(format!("파일을 만들 수 없습니다: {e}")))?;
    let mut zip = Zip {
        w: zip::ZipWriter::new(std::io::BufWriter::new(file)),
    };
    let mut out = SillyTavernDataExport::default();
    let personas = db::conversation::get_all_personas(db).await?;
    let system_default_persona = db::conversation::get_system_default_persona(db).await.ok();
    let convs = db::conversation::get_all_conversations(db).await?;
    let characters = db::conversation::get_all_characters(db).await?;
    let books = db::conversation::get_all_worldinfo_books(db).await?;
    let presets = db::ai_service::get_all_prompt_presets(db).await?;
    let qr_sets = db::quick_reply::get_all_quick_reply_sets(db).await?;
    let bg_files = collect_export_backgrounds(app_data_dir, backgrounds);
    let scripts: Vec<Value> = db::regex::get_all_regex_scripts(db)
        .await?
        .iter()
        .filter(|r| r.scope == RegexScope::Global)
        .map(super::regex::regex_to_st)
        .collect();

    // 페르소나 파일 이름 선계산 (채팅의 chat_metadata.persona와 personas.json이 같은 이름을 쓰도록)
    let mut persona_files_taken = HashSet::new();
    let persona_file_by_id: HashMap<String, String> = personas
        .iter()
        .map(|p| (p.id.clone(), format!("{}.png", unique_name(&p.name, &mut persona_files_taken))))
        .collect();

    // 캐릭터별 이미지 에셋 미리 조회
    let mut images_by_char: HashMap<String, Vec<crate::models::character_image::CharacterImageRow>> = HashMap::new();
    let mut total_char_images = 0usize;
    for c in &characters {
        if let Ok(rows) = db::character_image::get_character_images(db, &c.id, false).await {
            total_char_images += rows.len();
            if !rows.is_empty() {
                images_by_char.insert(c.id.clone(), rows);
            }
        }
    }

    let char_ids: HashSet<&str> = characters.iter().map(|c| c.id.as_str()).collect();
    let conv_count = convs.iter().filter(|v| char_ids.contains(v.character_id.as_str())).count();
    let total = (characters.len()
        + total_char_images
        + conv_count
        + books.len()
        + presets.len()
        + personas.len()
        + usize::from(!scripts.is_empty())
        + bg_files.len()
        + qr_sets.len()
        + 1) as u32;
    let mut done = 0u32;
    throttle.emit(StProgress::counted("export", "preparing", 0, total));
    tokio::task::yield_now().await;

    // 캐릭터 + 이미지 에셋 + 그 캐릭터의 대화
    let mut char_names = HashSet::new();
    let mut char_stem_by_id: HashMap<String, String> = HashMap::new();
    let mut chat_stem_by_id: HashMap<String, String> = HashMap::new();
    for c in &characters {
        let char_convs: Vec<_> = convs.iter().filter(|v| v.character_id == c.id).collect();
        let char_imgs = images_by_char.remove(&c.id).unwrap_or_default();
        let png = match crate::service::data::card::card_bytes(db, &c.id, "png").await {
            Ok(b) => b,
            Err(e) => {
                out.warnings.push(format!("캐릭터 {}: {e}", c.name));
                done += 1 + char_imgs.len() as u32 + char_convs.len() as u32;
                if throttle.emit(StProgress::counted("export", "characters", done, total)) {
                    tokio::task::yield_now().await;
                }
                continue;
            }
        };
        let stem = unique_name(&c.name, &mut char_names);
        zip.add(&format!("characters/{stem}.png"), &png)?;
        char_stem_by_id.insert(c.id.clone(), stem.clone());
        out.characters += 1;
        done += 1;
        if throttle.emit(StProgress::counted("export", "characters", done, total)) {
            tokio::task::yield_now().await;
        }

        // 캐릭터 이미지 에셋: characters/<이름>/[버전 폴더/]<키>.<ext>
        let mut taken_per_folder: HashMap<String, HashSet<String>> = HashMap::new();
        for img in char_imgs {
            let abs = app_data_dir.join(&img.file_path);
            match std::fs::read(&abs) {
                Ok(bytes) => {
                    let ext = abs.extension().and_then(|e| e.to_str()).unwrap_or("webp").to_ascii_lowercase();
                    let folder = sanitize_folder_rel(&img.folder);
                    let taken = taken_per_folder.entry(folder.clone()).or_default();
                    let img_stem = unique_name(&img.key, taken);
                    let rel = if folder.is_empty() {
                        format!("characters/{stem}/{img_stem}.{ext}")
                    } else {
                        format!("characters/{stem}/{folder}/{img_stem}.{ext}")
                    };
                    zip.add(&rel, &bytes)?;
                    out.character_images += 1;
                }
                Err(e) => out.warnings.push(format!("캐릭터 {} 이미지 {}: {e}", c.name, img.key)),
            }
            done += 1;
            if throttle.emit(StProgress::counted("export", "images", done, total)) {
                tokio::task::yield_now().await;
            }
        }

        let mut chat_names = HashSet::new();
        for conv in char_convs {
            let messages = db::conversation::get_messages(db, &conv.id, i64::MAX, None).await?;
            if messages.is_empty() {
                done += 1;
                if throttle.emit(StProgress::counted("export", "chats", done, total)) {
                    tokio::task::yield_now().await;
                }
                continue;
            }
            // 페르소나가 빈 대화는 캐릭터 기본 → 전역 (ADR-028)
            let persona_id = db::conversation::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await;
            let user_name = personas
                .iter()
                .find(|p| p.id == persona_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "User".into());
            let locked_persona_file = (!conv.persona_id.trim().is_empty())
                .then(|| persona_file_by_id.get(&conv.persona_id).map(String::as_str))
                .flatten();
            let text = to_jsonl(
                &JsonlChat {
                    user_name: &user_name,
                    char_name: &c.name,
                    created_at: conv.created_at,
                    conv_meta: conv.meta.as_ref(),
                    messages: &messages,
                    persona_file: locked_persona_file,
                },
                &JsonlOptions { cg_as_img: false },
            );
            let name = unique_name(&conv.title, &mut chat_names);
            zip.add(&format!("chats/{stem}/{name}.jsonl"), text.as_bytes())?;
            chat_stem_by_id.insert(conv.id.clone(), name);
            out.chats += 1;
            done += 1;
            if throttle.emit(StProgress::counted("export", "chats", done, total)) {
                tokio::task::yield_now().await;
            }
        }
    }

    // 로어북
    let mut book_names = HashSet::new();
    let mut book_name_by_id: HashMap<String, String> = HashMap::new();
    for b in books {
        let entries = db::conversation::get_all_worldinfo_entries(db, &b.id).await?;
        let json = crate::commands::conversation::sillytavern_book_json(&entries);
        let name = unique_name(&b.name, &mut book_names);
        zip.add(&format!("worlds/{name}.json"), json.to_string().as_bytes())?;
        book_name_by_id.insert(b.id, name);
        out.books += 1;
        done += 1;
        if throttle.emit(StProgress::counted("export", "books", done, total)) {
            tokio::task::yield_now().await;
        }
    }

    // 프리셋 (Chat Completion, 프리셋에 묶인 정규식·빠른 답장 포함)
    let mut preset_names = HashSet::new();
    let mut exported_preset_ids: HashSet<String> = HashSet::new();
    for p in presets {
        match super::preset::preset_st_json(db, &p.id).await {
            Ok((name, json)) => {
                let file = unique_name(&name, &mut preset_names);
                zip.add(
                    &format!("OpenAI Settings/{file}.json"),
                    serde_json::to_string_pretty(&json).unwrap_or_default().as_bytes(),
                )?;
                exported_preset_ids.insert(p.id);
                out.presets += 1;
            }
            Err(e) => out.warnings.push(format!("프리셋 {}: {e}", p.name)),
        }
        done += 1;
        if throttle.emit(StProgress::counted("export", "presets", done, total)) {
            tokio::task::yield_now().await;
        }
    }

    // 페르소나: 그림 + SillyTavern 페르소나 백업 모양 (별칭 title, 로어북 lorebook, 봇/채팅 connections, default_persona 포함)
    let (mut names, mut descriptions) = (Map::new(), Map::new());
    let mut default_persona_val = Value::Null;
    for p in &personas {
        let file = persona_file_by_id.get(&p.id).cloned().unwrap_or_else(|| format!("{}.png", p.name));
        match crate::service::data::card::avatar_png(p.avatar.as_deref()) {
            Ok(png) => zip.add(&format!("User Avatars/{file}"), &png)?,
            Err(e) => out.warnings.push(format!("페르소나 {} 그림: {e}", p.name)),
        }
        let mut connections: Vec<Value> = vec![];
        for c in &characters {
            if c.default_persona_id.as_deref() == Some(p.id.as_str()) {
                if let Some(stem) = char_stem_by_id.get(&c.id) {
                    connections.push(json!({ "type": "character", "id": format!("{stem}.png") }));
                }
            }
        }
        for conv in &convs {
            if conv.persona_id == p.id {
                if let Some(chat_stem) = chat_stem_by_id.get(&conv.id) {
                    connections.push(json!({ "type": "chat", "id": chat_stem }));
                }
            }
        }
        let lorebook = p.world_info_ids.iter().find_map(|id| book_name_by_id.get(id)).cloned().unwrap_or_default();
        if p.is_system_default || system_default_persona.as_deref() == Some(p.id.as_str()) {
            default_persona_val = json!(file);
        }
        names.insert(file.clone(), json!(p.name));
        descriptions.insert(
            file,
            json!({
                "description": p.description,
                "position": 0,
                "depth": 2,
                "role": 0,
                "lorebook": lorebook,
                "title": p.alias.clone().unwrap_or_default(),
                "connections": connections,
            }),
        );
        out.personas += 1;
        done += 1;
        if throttle.emit(StProgress::counted("export", "personas", done, total)) {
            tokio::task::yield_now().await;
        }
    }
    if out.personas > 0 {
        let backup = json!({
            "personas": names,
            "persona_descriptions": descriptions,
            "default_persona": default_persona_val,
        });
        zip.add("personas.json", serde_json::to_string_pretty(&backup).unwrap_or_default().as_bytes())?;
    }

    // 전역 정규식 (캐릭터 것은 카드 안에, 프리셋 것은 프리셋 파일 안에 들어감)
    if !scripts.is_empty() {
        out.regex = scripts.len();
        zip.add(
            "regex/sandcastle-regex.json",
            serde_json::to_string_pretty(&scripts).unwrap_or_default().as_bytes(),
        )?;
        done += 1;
        if throttle.emit(StProgress::counted("export", "regex", done, total)) {
            tokio::task::yield_now().await;
        }
    }

    // 배경 이미지: backgrounds/
    let mut bg_names = HashSet::new();
    for src in bg_files {
        match std::fs::read(&src) {
            Ok(bytes) => {
                let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "bg".into());
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
                let name = unique_name(&stem, &mut bg_names);
                zip.add(&format!("backgrounds/{name}.{ext}"), &bytes)?;
                out.backgrounds += 1;
            }
            Err(e) => out.warnings.push(format!("배경 {}: {e}", src.display())),
        }
        done += 1;
        if throttle.emit(StProgress::counted("export", "backgrounds", done, total)) {
            tokio::task::yield_now().await;
        }
    }

    // 빠른 답장 세트: QuickReplies/ (캐릭터·프리셋 안에 이미 포함된 세트는 sandcastleScope 표시를 남겨 재가져오기 중복 방지)
    let mut qr_names = HashSet::new();
    for set in qr_sets {
        let file = unique_name(&set.name, &mut qr_names);
        let embedded_elsewhere = (set.scope == "character" && set.scope_id.as_deref().is_some_and(|cid| char_stem_by_id.contains_key(cid)))
            || (set.scope == "preset" && set.scope_id.as_deref().is_some_and(|pid| exported_preset_ids.contains(pid)));
        let val = super::quick_reply::qr_set_to_st_with_scope(&set, embedded_elsewhere);
        zip.add(
            &format!("QuickReplies/{file}.json"),
            serde_json::to_string_pretty(&val).unwrap_or_default().as_bytes(),
        )?;
        out.quick_replies += 1;
        done += 1;
        if throttle.emit(StProgress::counted("export", "quickReplies", done, total)) {
            tokio::task::yield_now().await;
        }
    }

    throttle.emit(StProgress::counted("export", "finishing", done, total));
    tokio::task::yield_now().await;
    zip.add(
        "README.txt",
        "샌드캐슬에서 SillyTavern 모양으로 내보낸 파일\n\n\
         1. SillyTavern을 끄고, 이 default-user 폴더 안의 characters·chats·worlds·OpenAI Settings·User Avatars·backgrounds·QuickReplies를 SillyTavern의 data/default-user에 같은 이름 폴더로 복사합니다 (같은 이름 파일은 덮어씁니다).\n\
         2. SillyTavern을 켜고 페르소나 관리 > 복원(Restore)에서 personas.json을 고릅니다.\n\
         3. 확장 > 정규식 > 가져오기(Import)에서 regex/sandcastle-regex.json을 고릅니다.\n"
            .as_bytes(),
    )?;
    zip.w.finish().map_err(|e| AppError::io(format!("zip을 마무리할 수 없습니다: {e}")))?;
    throttle.emit(StProgress::counted("export", "finishing", total, total));
    Ok(out)
}
