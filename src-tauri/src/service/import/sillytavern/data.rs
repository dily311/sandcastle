//! SillyTavern 전체 데이터 가져오기 (5-E-20-4-1).
//! SillyTavern의 사용자 폴더(`data/default-user`)를 압축한 zip — 또는 그 폴더 — 에서 한 번에 가져온다.
//!
//! 순서: 로어북(worlds) → 캐릭터(characters, 카드의 `extensions.world`로 로어북 연결) → 캐릭터 이미지 에셋(characters/<이름>/, 하위 폴더=버전)
//! → 채팅(chats/<캐릭터 파일 이름>) → 프리셋(OpenAI Settings) → 전역 정규식(settings.json의 extension_settings.regex)
//! → 페르소나(settings.json의 power_user 또는 personas.json + User Avatars, 별칭·로어북·봇/채팅 연결 포함)
//! → 배경(backgrounds) → 빠른 답장(QuickReplies).
//! 하나가 실패해도 나머지는 계속하고, 실패·건너뛴 것은 warnings로 돌려준다. 새로 만들기만 하고 지금 데이터는 고치지 않는다
//! (다시 가져오면 같은 것이 한 벌 더 생긴다). 단체 채팅·테마·확장 프로그램은 가져오지 않는다.
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{import_file_with, import_regex, ImportOptions, SillyTavernImport, StProgress, StProgressThrottle};
use crate::{
    db::{self, conn::DbPool},
    error::{AppError, Result},
};

/// zip 상한. zip 전체는 100GB까지 받되, 실제로 푸는 것은 가져올 파일뿐이다
/// (배경·사용자 그림·확장 프로그램처럼 큰 것은 풀지 않음)
#[derive(Debug, Clone, Copy)]
pub struct ZipLimits {
    /// zip 파일 크기
    pub zip_bytes: u64,
    /// zip 안 항목 수
    pub entries: usize,
    /// 푼 파일 하나 (가져오기 한 파일 상한과 같음 — 넘는 것은 풀어도 못 가져옴)
    pub file_bytes: u64,
    /// 푼 파일 전체
    pub total_bytes: u64,
    /// 압축 비율 (이보다 크게 부풀면 압축 폭탄으로 보고 건너뜀)
    pub ratio: u64,
}

const GB: u64 = 1024 * 1024 * 1024;
pub const ZIP_LIMITS: ZipLimits = ZipLimits {
    zip_bytes: 100 * GB,
    entries: 500_000,
    file_bytes: super::MAX_FILE_BYTES,
    total_bytes: 100 * GB,
    ratio: 200,
};

const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "avif"];

fn is_image_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// 가져올 파일만: 바로 위 폴더가 아래 중 하나이거나, `chats/<캐릭터>/` 안이거나,
/// `characters/<캐릭터>/...` 이미지 에셋, `backgrounds/...` 이미지, `settings.json` / `personas.json`.
fn wanted(rel: &Path) -> bool {
    const DIRS: [&str; 11] = [
        "characters",
        "worlds",
        "OpenAI Settings",
        "TextGen Settings",
        "KoboldAI Settings",
        "NovelAI Settings",
        "instruct",
        "context",
        "User Avatars",
        "groups",
        "QuickReplies",
    ];
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    let n = parts.len();
    if n == 0 || parts.iter().any(|p| p == "__MACOSX" || p.starts_with('.')) {
        return false;
    }
    let last = parts[n - 1].as_str();
    if last == "settings.json" || last == "personas.json" {
        return true;
    }
    if n >= 2 && DIRS.contains(&parts[n - 2].as_str()) {
        return true;
    }
    if n >= 3 && parts[n - 3] == "chats" {
        return true;
    }
    if is_image_name(last) {
        // characters/<캐릭터 이름>/[버전 폴더/...]/<이미지>
        if parts.iter().position(|p| p == "characters").is_some_and(|i| i + 2 < n) {
            return true;
        }
        // backgrounds/[하위 폴더/...]/<이미지>
        if parts.iter().position(|p| p == "backgrounds").is_some_and(|i| i + 1 < n) {
            return true;
        }
    }
    false
}

/// 같은 이름을 가진 페르소나 묶음 (실리태번 데이터 가져오기 후 모호성 해소용)
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePersonaGroup {
    pub name: String,
    pub persona_ids: Vec<String>,
}

/// 동명 페르소나가 사용된 (캐릭터, 페르소나 이름) 항목
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AmbiguousCharacterPersona {
    pub character_id: String,
    pub character_name: String,
    pub persona_name: String,
    pub conversation_ids: Vec<String>,
    pub message_count: usize,
    pub suggested_persona_id: Option<String>,
}

/// 사용자가 선택한 캐릭터별 페르소나 매핑 적용 요청
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterPersonaMapping {
    pub character_id: String,
    pub persona_name: String,
    pub persona_id: String,
    pub conversation_ids: Vec<String>,
    /// 이 캐릭터의 기본 페르소나도 함께 맞출지 여부
    pub bind_character: bool,
}

#[derive(Debug, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SillyTavernDataImport {
    pub characters: usize,
    pub character_images: usize,
    pub chats: usize,
    pub books: usize,
    pub presets: usize,
    pub regex: usize,
    pub personas: usize,
    pub backgrounds: usize,
    pub quick_replies: usize,
    /// 가져오지 못했거나 건너뛴 것 (파일 이름: 이유)
    pub warnings: Vec<String>,
    /// 같은 이름의 페르소나가 여럿이고 대화에서 이름이 쓰인 그룹 목록
    pub duplicate_persona_groups: Vec<DuplicatePersonaGroup>,
    /// 캐릭터별 페르소나 선택이 필요한 항목 목록
    pub ambiguous_personas: Vec<AmbiguousCharacterPersona>,
    /// 새로 복사된 배경 이미지 절대 경로 (커맨드에서 ThemeSetting.backgrounds에 등록)
    #[serde(skip)]
    pub imported_backgrounds: Vec<String>,
}

/// zip을 임시 폴더에 풀어 가져온다 (끝나면 지움)
pub async fn import_data_zip(db: &DbPool, app_data_dir: &Path, zip_path: &Path) -> Result<SillyTavernDataImport> {
    import_data_zip_with_progress(db, app_data_dir, zip_path, std::sync::Arc::new(|_| {})).await
}

pub async fn import_data_zip_with_progress(
    db: &DbPool,
    app_data_dir: &Path,
    zip_path: &Path,
    progress: std::sync::Arc<dyn Fn(StProgress) + Send + Sync>,
) -> Result<SillyTavernDataImport> {
    // 앱 폴더 안 임시 폴더에 푼다: 가져온 이미지가 옮겨 갈 앱 폴더와 같은 디스크라 공간 계산이 한 번으로 끝나고,
    // Android에서 OS가 캐시 폴더를 비우는 일에도 휘말리지 않는다
    let tmp = app_data_dir.join("tmp").join(format!("st-import-{}", uuid::Uuid::new_v4()));
    let (zip, out, extract_cb) = (zip_path.to_path_buf(), tmp.clone(), progress.clone());
    let unzipped =
        tokio::task::spawn_blocking(move || extract_zip_checked(&zip, &out, ZIP_LIMITS, extract_cb.as_ref(), &|dir: &Path| fs4::available_space(dir)))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
    let result = match unzipped {
        Ok(skipped) => import_data_dir_with_progress(db, app_data_dir, &tmp, progress.as_ref()).await.map(|mut r| {
            r.warnings.splice(0..0, skipped);
            r
        }),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// 가져올 파일만 푼다 (조금씩 옮겨 써서 메모리를 거의 쓰지 않음). 폴더 밖으로 나가는 경로(`../`, 절대 경로)는 풀지 않는다.
/// 건너뛴 큰 파일·압축 폭탄은 경고로 돌려준다
pub fn extract_zip(zip_path: &Path, out: &Path, limits: ZipLimits) -> Result<Vec<String>> {
    extract_zip_with_progress(zip_path, out, limits, &|_| {})
}

pub fn extract_zip_with_progress(zip_path: &Path, out: &Path, limits: ZipLimits, progress: &(dyn Fn(StProgress) + Send + Sync)) -> Result<Vec<String>> {
    extract_zip_checked(zip_path, out, limits, progress, &|_: &Path| Ok(u64::MAX))
}

/// 공간 여유분: 가져오는 중 DB·썸네일도 조금 늘어나므로 딱 맞게 잡지 않는다
const SPACE_MARGIN: u64 = 256 * 1024 * 1024;

/// 가져오기에 필요한 디스크 공간: 임시 폴더에 한 벌 + 앱 폴더로 옮겨 갈 한 벌 + 여유분
pub fn required_space(planned: u64) -> u64 {
    planned.saturating_mul(2).saturating_add(SPACE_MARGIN)
}

/// 남은 공간이 모자라면 풀기 전에 멈춘다 (중간에 디스크가 꽉 차 다른 앱까지 망가지지 않게)
pub fn check_free_space(planned: u64, free: u64) -> Result<()> {
    let need = required_space(planned);
    if free < need {
        let gb = |b: u64| format!("{:.1}", b as f64 / GB as f64);
        return Err(AppError::validation(
            format!("디스크 공간이 모자랍니다 (필요 {}GB, 남은 공간 {}GB)", gb(need), gb(free)),
            None,
        ));
    }
    Ok(())
}

/// 이 항목을 풀지 정한다. 풀지 않으면 `Err(경고 또는 None)`
fn plan_entry(f: &zip::read::ZipFile<'_, impl Read>, limits: &ZipLimits) -> std::result::Result<(PathBuf, String), Option<String>> {
    let Some(rel) = f.enclosed_name() else { return Err(None) };
    if f.is_dir() || !wanted(&rel) {
        return Err(None);
    }
    let name = rel.to_string_lossy().replace('\\', "/");
    if f.size() > limits.file_bytes {
        return Err(Some(format!("{name}: {}MB가 넘어 건너뜀", limits.file_bytes / 1024 / 1024)));
    }
    if f.size() > 1024 * 1024 && f.size() / f.compressed_size().max(1) > limits.ratio {
        return Err(Some(format!("{name}: 압축 비율이 비정상이라 건너뜀")));
    }
    Ok((rel, name))
}

/// 풀기 전에 목록만 훑어 실제로 풀 파일 크기의 합을 구한다 (압축은 풀지 않음)
fn planned_bytes<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, limits: &ZipLimits) -> Result<u64> {
    let mut sum = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| AppError::io(e.to_string()))?;
        if plan_entry(&f, limits).is_ok() {
            sum = sum.saturating_add(f.size());
        }
    }
    Ok(sum)
}

/// 공간 확인은 아직 없는 `out` 대신 가장 가까운 있는 상위 폴더에서 한다
fn existing_ancestor(p: &Path) -> &Path {
    p.ancestors().find(|a| a.exists()).unwrap_or(p)
}

pub fn extract_zip_checked(
    zip_path: &Path,
    out: &Path,
    limits: ZipLimits,
    progress: &(dyn Fn(StProgress) + Send + Sync),
    // 남은 디스크 공간을 알려 주는 함수 (시험에서는 가짜 값을 넣는다)
    free_space: &dyn Fn(&Path) -> std::io::Result<u64>,
) -> Result<Vec<String>> {
    let throttle = StProgressThrottle::new(progress);
    throttle.emit(StProgress::step("import", "preparing"));
    let size = std::fs::metadata(zip_path)
        .map_err(|e| AppError::io(format!("ZIP을 열 수 없습니다: {e}")))?
        .len();
    if size > limits.zip_bytes {
        return Err(AppError::validation(
            format!("ZIP이 {}GB보다 커서 가져올 수 없습니다", limits.zip_bytes / GB),
            None,
        ));
    }
    let file = std::fs::File::open(zip_path).map_err(|e| AppError::io(format!("ZIP을 열 수 없습니다: {e}")))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| AppError::validation(format!("ZIP 파일이 아닙니다: {e}"), None))?;
    let entry_total = zip.len();
    if entry_total > limits.entries {
        return Err(AppError::validation(format!("ZIP에 항목이 너무 많습니다 ({}개까지)", limits.entries), None));
    }
    let planned = planned_bytes(&mut zip, &limits)?;
    if planned > limits.total_bytes {
        return Err(AppError::validation(
            format!("가져올 파일만 풀어도 {}GB가 넘습니다", limits.total_bytes / GB),
            None,
        ));
    }
    // 공간을 못 읽으면(드문 파일 시스템) 막지 않고 진행한다 — 쓰다가 모자라면 disk_error로 멈춘다
    if let Ok(free) = free_space(existing_ancestor(out)) {
        check_free_space(planned, free)?;
    }
    if entry_total > 0 {
        throttle.emit(StProgress::counted("import", "extracting", 0, entry_total as u32));
    }
    let mut skipped = vec![];
    let mut total = 0u64;
    for i in 0..entry_total {
        let f = zip.by_index(i).map_err(|e| AppError::io(e.to_string()))?;
        let cur = (i + 1) as u32;
        let tot = entry_total as u32;
        let (rel, name) = match plan_entry(&f, &limits) {
            Ok(v) => v,
            Err(warning) => {
                skipped.extend(warning);
                throttle.emit(StProgress::counted("import", "extracting", cur, tot));
                continue;
            }
        };
        if total + f.size() > limits.total_bytes {
            return Err(AppError::validation(
                format!("가져올 파일만 풀어도 {}GB가 넘습니다", limits.total_bytes / GB),
                None,
            ));
        }
        let dest = out.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(disk_error)?;
        }
        // 적힌 크기를 믿지 않고 상한 + 1바이트까지만 읽는다
        let mut w = std::io::BufWriter::new(std::fs::File::create(&dest).map_err(disk_error)?);
        let written = std::io::copy(&mut f.take(limits.file_bytes + 1), &mut w).map_err(disk_error)?;
        drop(w);
        if written > limits.file_bytes {
            let _ = std::fs::remove_file(&dest);
            skipped.push(format!("{name}: {}MB가 넘어 건너뜀", limits.file_bytes / 1024 / 1024));
            throttle.emit(StProgress::counted("import", "extracting", cur, tot));
            continue;
        }
        total += written;
        throttle.emit(StProgress::counted("import", "extracting", cur, tot));
    }
    Ok(skipped)
}

/// 풀다가 쓰기 실패 → 대개 디스크 공간 부족
fn disk_error(e: std::io::Error) -> AppError {
    AppError::io(format!("임시 폴더에 풀지 못했습니다 (디스크 공간이 모자랄 수 있음): {e}"))
}

/// SillyTavern 사용자 폴더 찾기: `characters`·`worlds`·`chats` 폴더나 `settings.json`이 있는 가장 얕은 폴더
pub fn find_user_root(dir: &Path) -> Option<PathBuf> {
    let is_root = |d: &Path| ["characters", "worlds", "chats"].iter().any(|s| d.join(s).is_dir()) || d.join("settings.json").is_file();
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..6 {
        if let Some(found) = level.iter().find(|d| is_root(d)) {
            return Some(found.clone());
        }
        level = level
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        level.sort();
    }
    None
}

/// 폴더의 파일들 (확장자가 맞는 것, 이름순)
fn files_in(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    out.retain(|p| p.is_file() && p.extension().is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x))));
    out.sort();
    out
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn label(p: &Path, root: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

pub async fn import_data_dir(db: &DbPool, app_data_dir: &Path, dir: &Path) -> Result<SillyTavernDataImport> {
    import_data_dir_with_progress(db, app_data_dir, dir, &|_| {}).await
}

pub async fn import_data_dir_with_progress(
    db: &DbPool,
    app_data_dir: &Path,
    dir: &Path,
    progress: &(dyn Fn(StProgress) + Send + Sync),
) -> Result<SillyTavernDataImport> {
    let root = find_user_root(dir)
        .ok_or_else(|| AppError::validation("SillyTavern 데이터 폴더가 아닙니다 (characters·worlds·chats 폴더나 settings.json이 없음)", None))?;
    let mut out = SillyTavernDataImport::default();
    let settings: Value = std::fs::read(root.join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let personas_backup: Value = std::fs::read(root.join("personas.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);

    let world_files = files_in(&root.join("worlds"), &["json"]);
    let char_files = files_in(&root.join("characters"), &["png", "json"]);
    let char_asset_dirs = collect_character_asset_dirs(&root.join("characters"));
    let char_asset_count: usize = char_asset_dirs.values().map(Vec::len).sum();
    let mut chat_dirs: Vec<PathBuf> = std::fs::read_dir(root.join("chats"))
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    chat_dirs.sort();
    let chat_dir_files: Vec<(PathBuf, Vec<PathBuf>)> = chat_dirs
        .into_iter()
        .map(|d| {
            let files = files_in(&d, &["jsonl"]);
            (d, files)
        })
        .collect();
    let chat_file_count: usize = chat_dir_files.iter().map(|(_, f)| f.len()).sum();
    let preset_files = files_in(&root.join("OpenAI Settings"), &["json"]);
    let bg_files = collect_images_recursive(&root.join("backgrounds"));
    let qr_files = files_in(&root.join("QuickReplies"), &["json"]);
    let regex_scripts_opt = settings
        .pointer("/extension_settings/regex")
        .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    let persona_root_from_settings = settings.pointer("/power_user/personas").and_then(Value::as_object).is_some();
    let personas_obj = if persona_root_from_settings {
        settings.pointer("/power_user/personas")
    } else {
        personas_backup.get("personas")
    };
    let persona_descriptions = if persona_root_from_settings {
        settings.pointer("/power_user/persona_descriptions")
    } else {
        personas_backup.get("persona_descriptions")
    };
    let default_persona_file: Option<&str> = if persona_root_from_settings {
        settings.pointer("/power_user/default_persona")
    } else {
        personas_backup.get("default_persona")
    }
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty());
    let mut persona_items: Vec<(&String, &str)> = personas_obj
        .and_then(Value::as_object)
        .map(|personas| {
            let mut list: Vec<(&String, &str)> = personas
                .iter()
                .filter_map(|(file, name)| name.as_str().map(str::trim).filter(|n| !n.is_empty()).map(|n| (file, n)))
                .collect();
            list.sort_by(|a, b| a.0.cmp(b.0));
            list
        })
        .unwrap_or_default();
    let total_items = (world_files.len()
        + char_files.len()
        + char_asset_count
        + chat_file_count
        + preset_files.len()
        + usize::from(regex_scripts_opt.is_some())
        + persona_items.len()
        + bg_files.len()
        + qr_files.len()) as u32;
    let mut done_items = 0u32;
    let throttle = StProgressThrottle::new(progress);
    if total_items > 0 {
        throttle.emit(StProgress::counted("import", "preparing", 0, total_items));
        tokio::task::yield_now().await;
    }

    // 1. 로어북: 파일 이름(= SillyTavern의 로어북 이름) → 새 로어북 id
    let mut books: HashMap<String, String> = HashMap::new();
    for p in world_files {
        match import_file_with(db, app_data_dir, &p, ImportOptions::default()).await {
            Ok(SillyTavernImport::WorldInfo { book, .. }) => {
                books.insert(stem(&p), book.id);
                out.books += 1;
            }
            Ok(_) => out.warnings.push(format!("{}: 로어북이 아님", label(&p, &root))),
            Err(e) => out.warnings.push(format!("{}: {}", label(&p, &root), e)),
        }
        done_items += 1;
        if throttle.emit(StProgress::counted("import", "books", done_items, total_items)) {
            tokio::task::yield_now().await;
        }
    }

    // 2. 캐릭터: 파일 이름(채팅 폴더 이름과 같음) → 새 캐릭터 id
    let mut chars: HashMap<String, String> = HashMap::new();
    let mut char_names_by_id: HashMap<String, String> = HashMap::new();
    let mut card_qr_refs: Vec<(String, String, bool)> = vec![];
    for p in char_files {
        // SillyTavern은 카드에 character_book이 있어도 worlds/<extensions.world>.json으로 꺼내 두고 그쪽을 쓴다.
        // worlds에서 이미 가져온 로어북이 있으면 카드 안의 character_book을 중복 생성하지 않고 worlds 것만 연결한다.
        let linked = linked_world(&p).and_then(|w| books.get(&w).cloned());
        let linked_qrs = linked_card_qr_names(&p);
        let opts = ImportOptions {
            skip_character_book: linked.is_some(),
            ..Default::default()
        };
        match import_file_with(db, app_data_dir, &p, opts).await {
            Ok(SillyTavernImport::Character {
                character, quick_reply_count, ..
            }) => {
                out.characters += 1;
                out.quick_replies += quick_reply_count;
                if let Some(book) = linked {
                    if let Err(e) = link_book(db, &character.id, &book).await {
                        out.warnings.push(format!("{}: 로어북 연결 못 함 ({})", label(&p, &root), e));
                    }
                }
                for (qr_name, enabled) in linked_qrs {
                    card_qr_refs.push((qr_name, character.id.clone(), enabled));
                }
                char_names_by_id.insert(character.id.clone(), character.name);
                chars.insert(stem(&p), character.id);
            }
            Ok(_) => out.warnings.push(format!("{}: 캐릭터 카드가 아님", label(&p, &root))),
            Err(e) => out.warnings.push(format!("{}: {}", label(&p, &root), e)),
        }
        done_items += 1;
        if throttle.emit(StProgress::counted("import", "characters", done_items, total_items)) {
            tokio::task::yield_now().await;
        }
    }

    // 3. 채팅: chats/<캐릭터 파일 이름>/*.jsonl. 카드가 없는 폴더는 이름만 있는 캐릭터를 만들어 붙인다.
    //    분기(헤더 chat_metadata.main_chat = 부모 채팅 파일 이름)는 다 가져온 뒤 부모 대화에 잇는다
    let mut chats_by_stem: HashMap<String, Vec<String>> = HashMap::new();
    let mut chat_meta_personas: Vec<(String, String)> = vec![];
    let mut imported_convs: Vec<(String, String)> = vec![];
    for (d, chat_files) in chat_dir_files {
        let folder = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut character_id = chars.get(&folder).cloned();
        // 파일 이름 → (대화 id, 부모 채팅 파일 이름)
        let mut imported: Vec<(String, String, Option<String>)> = vec![];
        for p in chat_files {
            let mut result = import_file_with(
                db,
                app_data_dir,
                &p,
                ImportOptions {
                    character_id: character_id.clone(),
                    ..Default::default()
                },
            )
            .await;
            // "어떤 캐릭터의 채팅인지 못 찾음"(details.speakers)일 때만 — 빈 채팅 같은 다른 실패에는 만들지 않음
            let no_character = matches!(&result, Err(e) if e.to_response().details.as_ref().is_some_and(|d| d.get("speakers").is_some()));
            if no_character && character_id.is_none() {
                // 카드가 없고 이름으로도 못 찾음 → 채팅의 캐릭터 이름(없으면 폴더 이름)으로 캐릭터를 만든다
                let name = chat_character_name(&p).unwrap_or_else(|| folder.clone());
                match placeholder_character(db, &name).await {
                    Ok(id) => {
                        out.characters += 1;
                        out.warnings
                            .push(format!("chats/{folder}: 카드가 없어 이름만 있는 캐릭터 '{name}'를 만들어 붙임"));
                        char_names_by_id.insert(id.clone(), name);
                        chars.insert(folder.clone(), id.clone());
                        character_id = Some(id);
                        result = import_file_with(
                            db,
                            app_data_dir,
                            &p,
                            ImportOptions {
                                character_id: character_id.clone(),
                                ..Default::default()
                            },
                        )
                        .await;
                    }
                    Err(e) => out.warnings.push(format!("chats/{folder}: 캐릭터를 만들지 못함 ({e})")),
                }
            }
            match result {
                Ok(SillyTavernImport::Chat { conversation, .. }) => {
                    out.chats += 1;
                    imported_convs.push((conversation.id.clone(), conversation.character_id.clone()));
                    let chat_stem = stem(&p);
                    chats_by_stem.entry(chat_stem.clone()).or_default().push(conversation.id.clone());
                    if let Some(pf) = conversation
                        .meta
                        .as_ref()
                        .and_then(|m| m.pointer("/sillytavern/chatMetadata/persona"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        chat_meta_personas.push((conversation.id.clone(), pf.to_string()));
                    }
                    let parent = conversation
                        .meta
                        .as_ref()
                        .and_then(|m| m.pointer("/sillytavern/chatMetadata/main_chat"))
                        .and_then(Value::as_str)
                        .map(|s| s.trim().trim_end_matches(".jsonl").to_string())
                        .filter(|s| !s.is_empty());
                    imported.push((chat_stem, conversation.id, parent));
                }
                Ok(_) => out.chats += 1,
                Err(e) => out.warnings.push(format!("{}: {}", label(&p, &root), e)),
            }
            done_items += 1;
            if throttle.emit(StProgress::counted("import", "chats", done_items, total_items)) {
                tokio::task::yield_now().await;
            }
        }
        for (name, id, parent) in &imported {
            let Some(parent) = parent else { continue };
            match imported.iter().find(|(n, _, _)| n == parent) {
                Some((_, parent_id, _)) if parent_id != id => {
                    if let Err(e) = link_branch(db, id, parent_id).await {
                        out.warnings.push(format!("chats/{folder}/{name}: 분기 연결 못 함 ({e})"));
                    }
                }
                _ => out
                    .warnings
                    .push(format!("chats/{folder}/{name}: 부모 채팅 '{parent}'이 없어 분기로 잇지 못함")),
            }
        }
    }

    // 3-2. 캐릭터 이미지 에셋: characters/<캐릭터 이름>/[버전 폴더/]*.{png,jpg,webp,gif,avif}
    if !char_asset_dirs.is_empty() {
        let mut by_char_name: HashMap<String, Option<String>> = HashMap::new();
        for (cid, cname) in &char_names_by_id {
            by_char_name
                .entry(cname.clone())
                .and_modify(|slot| *slot = None)
                .or_insert_with(|| Some(cid.clone()));
        }
        let mut asset_dir_keys: Vec<&String> = char_asset_dirs.keys().collect();
        asset_dir_keys.sort();
        for dir_name in asset_dir_keys {
            let items = &char_asset_dirs[dir_name];
            let target_char = chars.get(dir_name).cloned().or_else(|| by_char_name.get(dir_name).and_then(Clone::clone));
            let Some(cid) = target_char else {
                done_items += items.len() as u32;
                if throttle.emit(StProgress::counted("import", "images", done_items, total_items)) {
                    tokio::task::yield_now().await;
                }
                continue;
            };
            for (img_path, folder) in items {
                match crate::service::chat::chat_images::add_images_in(db, app_data_dir, &cid, &[(img_path.clone(), folder.clone())]).await {
                    Ok(added) => out.character_images += added.len(),
                    Err(e) => out.warnings.push(format!("{}: {}", label(img_path, &root), e)),
                }
                done_items += 1;
                if throttle.emit(StProgress::counted("import", "images", done_items, total_items)) {
                    tokio::task::yield_now().await;
                }
            }
        }
    }

    // 4. 프리셋 (Chat Completion). 다른 API 폴더(TextGen·Kobold·NovelAI Settings)는 샘플러 값뿐이라 건너뜀
    let mut preset_qr_refs: Vec<(String, String, bool)> = vec![];
    for p in preset_files {
        let linked_qrs = linked_preset_qr_names(&p);
        match import_file_with(db, app_data_dir, &p, ImportOptions::default()).await {
            Ok(SillyTavernImport::Preset {
                preset_id, quick_reply_count, ..
            }) => {
                out.presets += 1;
                out.quick_replies += quick_reply_count;
                for (qr_name, enabled) in linked_qrs {
                    preset_qr_refs.push((qr_name, preset_id.clone(), enabled));
                }
            }
            Ok(_) => out.warnings.push(format!("{}: 프리셋이 아님", label(&p, &root))),
            Err(e) => out.warnings.push(format!("{}: {}", label(&p, &root), e)),
        }
        done_items += 1;
        if throttle.emit(StProgress::counted("import", "presets", done_items, total_items)) {
            tokio::task::yield_now().await;
        }
    }
    for other in ["TextGen Settings", "KoboldAI Settings", "NovelAI Settings", "instruct", "context"] {
        let n = files_in(&root.join(other), &["json"]).len();
        if n > 0 {
            out.warnings.push(format!("{other}: {n}개 건너뜀 (Chat Completion 프리셋만 가져옴)"));
        }
    }

    // 5. 전역 정규식
    if let Some(scripts) = regex_scripts_opt {
        match import_regex(db, scripts, None, super::ImportConflictMode::KeepBoth).await {
            Ok(SillyTavernImport::Regex { scripts, warnings }) => {
                out.regex += scripts.len();
                out.warnings.extend(warnings.into_iter().map(|w| format!("정규식: {w}")));
            }
            Ok(_) => {}
            Err(e) => out.warnings.push(format!("settings.json 정규식: {}", e)),
        }
        done_items += 1;
        if throttle.emit(StProgress::counted("import", "regex", done_items, total_items)) {
            tokio::task::yield_now().await;
        }
    }

    // 6. 페르소나: power_user.personas {그림 파일: 이름}, persona_descriptions {그림 파일: {description, title, lorebook, connections}}
    let mut personas_by_file: HashMap<String, String> = HashMap::new();
    let mut bound_convs: HashSet<String> = HashSet::new();
    let mut char_bound_persona: HashMap<String, String> = HashMap::new();
    if !persona_items.is_empty() {
        let avatar_dir = app_data_dir.join("characters").join("avatars");
        for (file, name) in persona_items.drain(..) {
            let desc_obj = persona_descriptions.and_then(|d| d.get(file));
            let description = desc_obj
                .and_then(|d| d.get("description"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let alias = desc_obj
                .and_then(|d| d.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let lorebook_id = desc_obj
                .and_then(|d| d.get("lorebook"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|lb| books.get(lb).cloned());
            let is_default = default_persona_file.is_some_and(|d| d == file.as_str());
            let src = root.join("User Avatars").join(file);
            let avatar = (src.is_file() && !file.contains(['/', '\\']))
                .then(|| crate::commands::conversation::copy_avatar(&avatar_dir, &src.to_string_lossy(), "persona").ok())
                .flatten();
            let world_info_ids = lorebook_id.iter().cloned().collect::<Vec<_>>();
            let input = crate::models::conversation::PersonaInput {
                name: name.to_string(),
                alias,
                avatar,
                description,
                world_info_ids: world_info_ids.clone(),
                tags: vec![],
                color: String::new(),
                is_system_default: false,
            };
            match db::conversation::create_persona(db, input).await {
                Ok(persona) => {
                    out.personas += 1;
                    personas_by_file.insert(file.clone(), persona.id.clone());
                    if !world_info_ids.is_empty() {
                        if let Ok(mut tx) = db.begin().await {
                            let _ = db::conversation::replace_persona_worldinfo(&mut tx, &persona.id, &world_info_ids).await;
                            let _ = tx.commit().await;
                        }
                    }
                    if is_default {
                        let _ = set_default_persona_flags(db, &persona.id).await;
                    }
                    if let Some(conns) = desc_obj.and_then(|d| d.get("connections")).and_then(Value::as_array) {
                        for conn in conns {
                            let kind = conn.get("type").and_then(Value::as_str).unwrap_or_default();
                            let Some(raw_id) = conn.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                                continue;
                            };
                            match kind {
                                "character" => {
                                    let stem_key = Path::new(raw_id)
                                        .file_stem()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_else(|| raw_id.to_string());
                                    if let Some(cid) = chars.get(raw_id).or_else(|| chars.get(&stem_key)) {
                                        if let Err(e) = bind_character_persona(db, cid, &persona.id).await {
                                            out.warnings.push(format!("페르소나 {name} 봇 연결 못 함 ({e})"));
                                        } else {
                                            char_bound_persona.insert(cid.clone(), persona.id.clone());
                                        }
                                    }
                                }
                                "chat" => {
                                    let chat_key = raw_id.trim_end_matches(".jsonl");
                                    if let Some(conv_ids) = chats_by_stem.get(chat_key) {
                                        for conv_id in conv_ids {
                                            if let Err(e) = bind_conversation_persona(db, conv_id, &persona.id).await {
                                                out.warnings.push(format!("페르소나 {name} 채팅 연결 못 함 ({e})"));
                                            } else {
                                                bound_convs.insert(conv_id.clone());
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Err(e) => out.warnings.push(format!("페르소나 {name}: {e}")),
            }
            done_items += 1;
            if throttle.emit(StProgress::counted("import", "personas", done_items, total_items)) {
                tokio::task::yield_now().await;
            }
        }
    }
    // 채팅 헤더의 chat_metadata.persona로 잠긴 페르소나도 연결 (connections에 없던 경우 보완)
    for (conv_id, persona_file) in chat_meta_personas {
        if bound_convs.contains(&conv_id) {
            continue;
        }
        if let Some(pid) = personas_by_file.get(&persona_file) {
            if bind_conversation_persona(db, &conv_id, pid).await.is_ok() {
                bound_convs.insert(conv_id);
            }
        }
    }

    // 6-2. 채팅이 페르소나보다 먼저 들어왔으므로, 잠기지 않은 대화의 사용자 메시지를 방금 가져온 페르소나와 맞춘다.
    //      이름이 유일하면 바로 연결하고, 같은 이름의 페르소나가 여럿이면 캐릭터별로 고를 수 있게 목록을 돌려준다.
    if !imported_convs.is_empty() {
        match reconcile_imported_user_personas(db, &imported_convs, &bound_convs, &char_names_by_id, &char_bound_persona).await {
            Ok((groups, ambiguous)) => {
                out.duplicate_persona_groups = groups;
                out.ambiguous_personas = ambiguous;
            }
            Err(e) => out.warnings.push(format!("페르소나 화자 정리 중 오류 ({e})")),
        }
    }

    // 7. 배경 이미지: backgrounds/* → app_data_dir/backgrounds/
    if !bg_files.is_empty() {
        let bg_dir = app_data_dir.join("backgrounds");
        if let Err(e) = std::fs::create_dir_all(&bg_dir) {
            out.warnings.push(format!("배경 폴더를 만들지 못함 ({e})"));
            done_items += bg_files.len() as u32;
            if throttle.emit(StProgress::counted("import", "backgrounds", done_items, total_items)) {
                tokio::task::yield_now().await;
            }
        } else {
            for src in bg_files {
                match copy_background_image(&src, &bg_dir) {
                    Ok(dest_path) => {
                        out.backgrounds += 1;
                        out.imported_backgrounds.push(dest_path);
                    }
                    Err(e) => out.warnings.push(format!("{}: {}", label(&src, &root), e)),
                }
                done_items += 1;
                if throttle.emit(StProgress::counted("import", "backgrounds", done_items, total_items)) {
                    tokio::task::yield_now().await;
                }
            }
        }
    }

    // 8. 빠른 답장: QuickReplies/*.json (전역 / 프리셋 전용 / 캐릭터 전용 연결 반영)
    let (global_qr_map, settings_char_qr) = parse_st_qr_settings(&settings);
    let mut unique_char_by_name: HashMap<String, Option<String>> = HashMap::new();
    for (cid, cname) in &char_names_by_id {
        unique_char_by_name
            .entry(cname.clone())
            .and_modify(|slot| *slot = None)
            .or_insert_with(|| Some(cid.clone()));
    }
    for p in qr_files {
        let raw_json = std::fs::read(&p)
            .map_err(|e| AppError::io(e.to_string()))
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| AppError::validation(e.to_string(), None)));
        let file_stem = stem(&p);
        match raw_json {
            Ok(json) => {
                // 샌드캐슬에서 내보낸 zip의 캐릭터·프리셋 전용 사본은 2·4단계에서 이미 해당 범위로 들어갔으므로 건너뛴다
                if matches!(json.get("sandcastleScope").and_then(Value::as_str), Some("character" | "preset")) {
                    done_items += 1;
                    if throttle.emit(StProgress::counted("import", "quickReplies", done_items, total_items)) {
                        tokio::task::yield_now().await;
                    }
                    continue;
                }
                let mut w = vec![];
                match super::quick_reply::map_qr_set(&json, &file_stem, &mut w) {
                    Ok(base_set) => {
                        let matches_key = |candidate: &str| candidate == base_set.name || candidate == file_stem;
                        let mut char_targets: Vec<(String, bool)> = vec![];
                        for (set_name, raw_char, enabled) in &settings_char_qr {
                            if !matches_key(set_name) {
                                continue;
                            }
                            let c_stem = Path::new(raw_char)
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| raw_char.clone());
                            if let Some(cid) = chars
                                .get(raw_char)
                                .or_else(|| chars.get(&c_stem))
                                .cloned()
                                .or_else(|| unique_char_by_name.get(raw_char).and_then(Clone::clone))
                            {
                                if !char_targets.iter().any(|(id, _)| id == &cid) {
                                    char_targets.push((cid, *enabled));
                                }
                            }
                        }
                        for (set_name, cid, enabled) in &card_qr_refs {
                            if matches_key(set_name) && !char_targets.iter().any(|(id, _)| id == cid) {
                                char_targets.push((cid.clone(), *enabled));
                            }
                        }
                        let mut preset_targets: Vec<(String, bool)> = vec![];
                        for (set_name, pid, enabled) in &preset_qr_refs {
                            if matches_key(set_name) && !preset_targets.iter().any(|(id, _)| id == pid) {
                                preset_targets.push((pid.clone(), *enabled));
                            }
                        }
                        let global_entry = global_qr_map.get(&base_set.name).or_else(|| global_qr_map.get(&file_stem)).copied();
                        let mut targets: Vec<(&str, Option<String>, bool)> = vec![];
                        for (pid, en) in preset_targets {
                            targets.push(("preset", Some(pid), en));
                        }
                        for (cid, en) in char_targets {
                            targets.push(("character", Some(cid), en));
                        }
                        if let Some(en) = global_entry {
                            targets.insert(0, ("global", None, en));
                        } else if targets.is_empty() {
                            targets.push(("global", None, base_set.enabled));
                        }
                        out.warnings.extend(w.into_iter().map(|m| format!("{}: {m}", label(&p, &root))));
                        for (scope, scope_id, enabled) in targets {
                            let mut set = base_set.clone();
                            set.scope = scope.to_string();
                            set.scope_id = scope_id;
                            set.enabled = enabled;
                            match db::quick_reply::upsert_quick_reply_set(db, &set).await {
                                Ok(_) => out.quick_replies += 1,
                                Err(e) => out.warnings.push(format!("{}: {e}", label(&p, &root))),
                            }
                        }
                    }
                    Err(e) => out.warnings.push(format!("{}: {e}", label(&p, &root))),
                }
            }
            Err(e) => out.warnings.push(format!("{}: {e}", label(&p, &root))),
        }
        done_items += 1;
        if throttle.emit(StProgress::counted("import", "quickReplies", done_items, total_items)) {
            tokio::task::yield_now().await;
        }
    }

    let groups = files_in(&root.join("groups"), &["json"]).len();
    if groups > 0 {
        out.warnings.push(format!("단체 채팅 {groups}개 건너뜀 (지원하지 않음)"));
    }
    Ok(out)
}

/// 카드가 이름으로 가리키는 로어북 (`data.extensions.world`, V1이면 `extensions.world`)
fn linked_world(card: &Path) -> Option<String> {
    let bytes = std::fs::read(card).ok()?;
    let json = super::detect(&bytes).ok()?.1;
    json.pointer("/data/extensions/world")
        .or_else(|| json.pointer("/extensions/world"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
}

fn extract_qr_set_refs(v: &Value, out: &mut Vec<(String, bool)>) {
    match v {
        Value::String(s) if !s.trim().is_empty() => out.push((s.trim().to_string(), true)),
        Value::Array(arr) => {
            for item in arr {
                if item.get("qrList").is_some() {
                    continue;
                }
                extract_qr_set_refs(item, out);
            }
        }
        Value::Object(obj) => {
            if obj.get("qrList").is_some() {
                return;
            }
            if let Some(name) = obj
                .get("set")
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let enabled = obj.get("isVisible").or_else(|| obj.get("enabled")).and_then(Value::as_bool).unwrap_or(true);
                out.push((name.to_string(), enabled));
            }
            if let Some(list) = obj.get("setList").or_else(|| obj.get("sets")) {
                extract_qr_set_refs(list, out);
            }
        }
        _ => {}
    }
}

/// 캐릭터 카드가 이름으로 가리키는 빠른 답장 세트 목록 (`extensions.quick_reply` / `quickReply`)
fn linked_card_qr_names(card: &Path) -> Vec<(String, bool)> {
    let Some(bytes) = std::fs::read(card).ok() else { return vec![] };
    let Some(json) = super::detect(&bytes).ok().map(|x| x.1) else {
        return vec![];
    };
    let ext = if json["data"].is_object() {
        &json["data"]["extensions"]
    } else {
        &json["extensions"]
    };
    let mut out = vec![];
    for key in ["quick_reply", "quickReply", "quick_replies"] {
        extract_qr_set_refs(&ext[key], &mut out);
    }
    out
}

/// 프리셋 파일이 이름으로 가리키는 빠른 답장 세트 목록 (`extensions.quickReply`, `extensions.SPreset.QuickReplyBinding` 등)
fn linked_preset_qr_names(preset_path: &Path) -> Vec<(String, bool)> {
    let Some(bytes) = std::fs::read(preset_path).ok() else {
        return vec![];
    };
    let Some(json) = serde_json::from_slice::<Value>(&bytes).ok() else {
        return vec![];
    };
    let mut out = vec![];
    let ext = &json["extensions"];
    for key in ["quick_reply", "quickReply", "quick_replies"] {
        extract_qr_set_refs(&ext[key], &mut out);
    }
    extract_qr_set_refs(&ext["SPreset"]["QuickReplyBinding"], &mut out);
    extract_qr_set_refs(&ext["SPreset"]["quickReply"], &mut out);
    out
}

/// `settings.json`의 `extension_settings.quickReplyV2` (및 구형 `quickReply`)에서 전역·캐릭터별 빠른 답장 세트 연결을 읽는다
fn parse_st_qr_settings(settings: &Value) -> (HashMap<String, bool>, Vec<(String, String, bool)>) {
    let mut global_map: HashMap<String, bool> = HashMap::new();
    let mut char_refs: Vec<(String, String, bool)> = vec![];
    for ptr in ["/extension_settings/quickReplyV2", "/extension_settings/quickReply"] {
        let Some(qr) = settings.pointer(ptr) else { continue };
        let mut globals = vec![];
        extract_qr_set_refs(&qr["config"]["setList"], &mut globals);
        extract_qr_set_refs(&qr["setList"], &mut globals);
        extract_qr_set_refs(&qr["presets"], &mut globals);
        for (name, en) in globals {
            global_map.entry(name).or_insert(en);
        }

        for key in ["charConfig", "characterConfigs"] {
            if let Some(char_cfg) = qr.get(key).and_then(Value::as_object) {
                for (char_key, cfg_val) in char_cfg {
                    let mut list = vec![];
                    extract_qr_set_refs(cfg_val, &mut list);
                    for (set_name, en) in list {
                        char_refs.push((set_name, char_key.clone(), en));
                    }
                }
            }
        }
    }
    (global_map, char_refs)
}

async fn link_book(db: &DbPool, character_id: &str, book_id: &str) -> Result<()> {
    let c = db::conversation::get_character(db, character_id).await?;
    if c.world_info_ids.iter().any(|b| b == book_id) {
        return Ok(());
    }
    let mut ids = c.world_info_ids;
    ids.push(book_id.to_string());
    let mut tx = db.begin().await?;
    db::conversation::replace_character_worldinfo(&mut tx, character_id, &ids).await?;
    tx.commit().await?;
    Ok(())
}

/// 채팅 헤더(첫 줄)의 캐릭터 이름
fn chat_character_name(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut first = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(file), &mut first).ok()?;
    let v: Value = serde_json::from_str(&first).ok()?;
    v.get("character_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

/// 카드 없이 이름만 있는 캐릭터
async fn placeholder_character(db: &DbPool, name: &str) -> Result<String> {
    let input = crate::models::conversation::CharacterInput {
        name: name.to_string(),
        avatar: None,
        description: String::new(),
        alternate_descriptions: vec![],
        first_message: None,
        alternate_first_message: vec![],
        example_dialogue: None,
        system_prompt_override: None,
        creator_notes: Some("SillyTavern 채팅만 있고 캐릭터 카드가 없어 이름만 만든 캐릭터".into()),
        world_info_ids: vec![],
        tags: vec![],
        color: None,
        category: None,
        default_persona_id: None,
        default_prompt_preset_id: None,
        favorite: false,
    };
    Ok(db::conversation::create_character(db, input).await?.id)
}

/// SillyTavern 분기를 우리 분기로: 부모와 앞에서부터 같은 메시지가 끝나는 곳이 갈라진 자리
/// (메시지 하나도 같지 않으면 잇지 않음). meta.branch = { parentId, messageId, seq } (branch_conversation과 같은 모양)
async fn link_branch(db: &DbPool, id: &str, parent_id: &str) -> Result<()> {
    let mine = db::conversation::get_messages(db, id, i64::MAX, None).await?;
    let theirs = db::conversation::get_messages(db, parent_id, i64::MAX, None).await?;
    let same = mine
        .iter()
        .zip(theirs.iter())
        .take_while(|(a, b)| a.role == b.role && a.content == b.content)
        .count();
    let Some(at) = theirs.get(same.checked_sub(1).ok_or_else(|| AppError::validation("부모와 같은 메시지가 없음", None))?) else {
        return Ok(());
    };
    let branch = serde_json::json!({ "branch": { "parentId": parent_id, "messageId": at.id, "seq": at.seq } });
    db::chat_ui::patch_conversation_meta(db, id, &branch).await?;
    Ok(())
}

/// `characters/<캐릭터 이름>/` 하위 폴더 안의 이미지 에셋을 수집한다.
/// 캐릭터 폴더 바로 아래 파일은 `folder = ""`, 하위 폴더(`v1/smile.png`, `v2/summer/smile.png`)는 그 상대 폴더 경로(40자 제한)를 판 이름으로 쓴다.
fn collect_character_asset_dirs(characters_dir: &Path) -> HashMap<String, Vec<(PathBuf, String)>> {
    let mut map: HashMap<String, Vec<(PathBuf, String)>> = HashMap::new();
    let Ok(entries) = std::fs::read_dir(characters_dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') || dir_name == "__MACOSX" {
            continue;
        }
        let mut items = vec![];
        walk_character_assets(&dir, &dir, &mut items);
        if !items.is_empty() {
            items.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            map.insert(dir_name, items);
        }
    }
    map
}

fn walk_character_assets(root: &Path, cur: &Path, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = std::fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        if p.is_dir() {
            walk_character_assets(root, &p, out);
        } else if p.is_file() && is_image_name(&name) {
            let folder = p
                .parent()
                .and_then(|parent| parent.strip_prefix(root).ok())
                .map(|rel| {
                    rel.components()
                        .filter_map(|c| match c {
                            Component::Normal(s) => Some(s.to_string_lossy().trim().to_string()),
                            _ => None,
                        })
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("/")
                        .chars()
                        .take(40)
                        .collect::<String>()
                })
                .unwrap_or_default();
            out.push((p, folder));
        }
    }
}

/// 폴더 아래의 모든 이미지 파일(재귀, 이름순)
fn collect_images_recursive(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() && is_image_name(&name) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn copy_background_image(src: &Path, bg_dir: &Path) -> Result<String> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| IMAGE_EXTS.contains(&e.as_str()))
        .ok_or_else(|| AppError::validation("지원하지 않는 배경 이미지 형식입니다", None))?;
    let bytes = std::fs::read(src)?;
    if !infer::is_image(&bytes) {
        return Err(AppError::validation("유효한 이미지 파일이 아닙니다", None));
    }
    let dest = bg_dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    std::fs::write(&dest, bytes)?;
    Ok(dest.to_string_lossy().into_owned())
}

async fn bind_character_persona(db: &DbPool, character_id: &str, persona_id: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query("UPDATE characters SET default_persona_id = ?, updated_at = ? WHERE id = ?")
        .bind(persona_id)
        .bind(now)
        .bind(character_id)
        .execute(db)
        .await?;
    Ok(())
}

async fn bind_conversation_persona(db: &DbPool, conversation_id: &str, persona_id: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE conversations SET persona_id = ?, updated_at = ? WHERE id = ?")
        .bind(persona_id)
        .bind(now)
        .bind(conversation_id)
        .execute(&mut *tx)
        .await?;
    // The chat is initially imported with the current/default persona. When a full
    // SillyTavern import restores the chat's persona connection, keep user message
    // sender metadata in sync so the UI resolves the correct persona avatar/name.
    sqlx::query(
        "UPDATE messages
         SET meta = json_set(meta, '$.sender.id', ?), updated_at = ?
         WHERE conversation_id = ? AND role = 'user'
           AND json_valid(meta) AND json_type(meta, '$.sender') = 'object'",
    )
    .bind(persona_id)
    .bind(now)
    .bind(conversation_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn set_default_persona_flags(db: &DbPool, persona_id: &str) -> Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query("UPDATE personas SET is_system_default = CASE WHEN id = ? THEN 1 ELSE 0 END, updated_at = ?")
        .bind(persona_id)
        .bind(now)
        .execute(db)
        .await?;
    let _ = db::conversation::set_system_default_persona(db, persona_id).await;
    Ok(())
}

async fn reconcile_imported_user_personas(
    db: &DbPool,
    imported_convs: &[(String, String)],
    bound_convs: &HashSet<String>,
    char_names_by_id: &HashMap<String, String>,
    char_bound_persona: &HashMap<String, String>,
) -> Result<(Vec<DuplicatePersonaGroup>, Vec<AmbiguousCharacterPersona>)> {
    let all_personas: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM personas ORDER BY created_at ASC, id ASC")
        .fetch_all(db)
        .await?;
    let mut by_lower: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (id, name) in all_personas {
        let key = name.trim().to_lowercase();
        if !key.is_empty() {
            by_lower.entry(key).or_default().push((id, name));
        }
    }
    let sys_default = db::conversation::get_system_default_persona(db).await.ok();
    let now = chrono::Utc::now().timestamp_millis();

    let mut used_dup_keys: HashMap<String, String> = HashMap::new();
    // (char_id, lower_persona_name) -> AmbiguousCharacterPersona
    let mut amb_map: HashMap<(String, String), AmbiguousCharacterPersona> = HashMap::new();

    let mut tx = db.begin().await?;
    for (conv_id, char_id) in imported_convs {
        if bound_convs.contains(conv_id) {
            continue;
        }
        let rows: Vec<(String, Option<String>)> = sqlx::query_as("SELECT id, name FROM messages WHERE conversation_id = ? AND role = 'user'")
            .bind(conv_id)
            .fetch_all(&mut *tx)
            .await?;
        let mut by_msg_name: HashMap<String, (String, Vec<String>)> = HashMap::new();
        for (mid, raw_name) in rows {
            let trimmed = raw_name.as_deref().map(str::trim).unwrap_or_default();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            by_msg_name.entry(key).or_insert_with(|| (trimmed.to_string(), vec![])).1.push(mid);
        }

        for (lower_name, (display_name, msg_ids)) in by_msg_name {
            let Some(candidates) = by_lower.get(&lower_name) else {
                continue;
            };
            if candidates.len() == 1 {
                let target_id = &candidates[0].0;
                for mid in &msg_ids {
                    sqlx::query(
                        "UPDATE messages
                         SET meta = json_set(CASE WHEN json_valid(meta) THEN meta ELSE '{}' END, '$.sender.id', ?), updated_at = ?
                         WHERE id = ? AND json_type(CASE WHEN json_valid(meta) THEN meta ELSE '{}' END, '$.sender') = 'object'",
                    )
                    .bind(target_id)
                    .bind(now)
                    .bind(mid)
                    .execute(&mut *tx)
                    .await?;
                }
            } else if candidates.len() >= 2 {
                let suggested = char_bound_persona
                    .get(char_id)
                    .filter(|pid| candidates.iter().any(|(id, _)| id == *pid))
                    .cloned()
                    .or_else(|| sys_default.as_ref().filter(|pid| candidates.iter().any(|(id, _)| id == *pid)).cloned())
                    .unwrap_or_else(|| candidates[0].0.clone());

                for mid in &msg_ids {
                    sqlx::query(
                        "UPDATE messages
                         SET meta = json_set(CASE WHEN json_valid(meta) THEN meta ELSE '{}' END, '$.sender.id', ?), updated_at = ?
                         WHERE id = ? AND json_type(CASE WHEN json_valid(meta) THEN meta ELSE '{}' END, '$.sender') = 'object'",
                    )
                    .bind(&suggested)
                    .bind(now)
                    .bind(mid)
                    .execute(&mut *tx)
                    .await?;
                }

                used_dup_keys.entry(lower_name.clone()).or_insert_with(|| candidates[0].1.clone());
                let entry = amb_map.entry((char_id.clone(), lower_name.clone())).or_insert_with(|| {
                    let char_name = char_names_by_id.get(char_id).cloned().unwrap_or_default();
                    AmbiguousCharacterPersona {
                        character_id: char_id.clone(),
                        character_name: char_name,
                        persona_name: display_name.clone(),
                        conversation_ids: vec![],
                        message_count: 0,
                        suggested_persona_id: Some(suggested.clone()),
                    }
                });
                if !entry.conversation_ids.iter().any(|c| c == conv_id) {
                    entry.conversation_ids.push(conv_id.clone());
                }
                entry.message_count += msg_ids.len();
            }
        }
    }
    tx.commit().await?;

    let mut groups: Vec<DuplicatePersonaGroup> = used_dup_keys
        .into_iter()
        .filter_map(|(k, name)| {
            by_lower.get(&k).map(|cands| DuplicatePersonaGroup {
                name,
                persona_ids: cands.iter().map(|(id, _)| id.clone()).collect(),
            })
        })
        .collect();
    groups.sort_by(|a, b| a.name.cmp(&b.name));

    let mut ambiguous: Vec<AmbiguousCharacterPersona> = amb_map.into_values().collect();
    ambiguous.sort_by(|a, b| a.persona_name.cmp(&b.persona_name).then_with(|| a.character_name.cmp(&b.character_name)));
    Ok((groups, ambiguous))
}

/// 사용자가 고른 캐릭터별 페르소나 매핑을 대화의 사용자 메시지(및 캐릭터 기본 페르소나)에 일괄 반영한다.
pub async fn apply_character_persona_mappings(db: &DbPool, mappings: Vec<CharacterPersonaMapping>) -> Result<usize> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut tx = db.begin().await?;
    let mut updated_messages = 0usize;
    for m in mappings {
        let persona = db::conversation::get_persona(&mut *tx, &m.persona_id)
            .await
            .map_err(|_| AppError::not_found(format!("페르소나를 찾을 수 없습니다: {}", m.persona_id)))?;
        let target_name = m.persona_name.trim();
        for conv_id in &m.conversation_ids {
            let res = sqlx::query(
                "UPDATE messages
                 SET name = ?,
                     meta = json_set(
                         CASE WHEN json_valid(meta) THEN meta ELSE '{}' END,
                         '$.sender',
                         json_object('type', 'user', 'name', ?, 'id', ?, 'kind', 'persona')
                     ),
                     updated_at = ?
                 WHERE conversation_id = ? AND role = 'user'
                   AND (
                       TRIM(COALESCE(name, '')) = ? COLLATE NOCASE
                       OR (
                           TRIM(COALESCE(name, '')) = ''
                           AND json_valid(meta)
                           AND TRIM(COALESCE(json_extract(meta, '$.sender.name'), '')) = ? COLLATE NOCASE
                       )
                   )",
            )
            .bind(&persona.name)
            .bind(&persona.name)
            .bind(&persona.id)
            .bind(now)
            .bind(conv_id)
            .bind(target_name)
            .bind(target_name)
            .execute(&mut *tx)
            .await?;
            updated_messages += res.rows_affected() as usize;
        }
        if m.bind_character {
            sqlx::query("UPDATE characters SET default_persona_id = ?, updated_at = ? WHERE id = ?")
                .bind(&persona.id)
                .bind(now)
                .bind(&m.character_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(updated_messages)
}
