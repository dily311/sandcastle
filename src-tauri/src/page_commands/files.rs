use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use story::Store;
use tauri::State;
use tauri_specta::Event as TauriEvent;

use super::{internal, validation, CharacterImage, Result};
use crate::{commands::AppState, service::import};

const MAX_ZIP_IMAGES: usize = 1000;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub const ASSET_ZIP_CHUNK: usize = 24;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "asset-zip-progress")]
#[serde(rename_all = "camelCase")]
pub struct AssetZipProgress {
    pub job_id: String,
    pub done: u32,
    pub total: u32,
    pub failed: u32,
    pub finished: bool,
    pub cancelled: bool,
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn drop_root() -> PathBuf {
    std::env::temp_dir().join("sandcastle-drop")
}

/// Cleans up a temporary staged file created by `store_dropped_file` inside `%TEMP%/sandcastle-drop`.
/// Never touches user files outside `drop_root()`.
pub(crate) fn cleanup_dropped_path(path: &Path) {
    let root = drop_root();
    if !path.starts_with(&root) || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return;
    }
    if let Some(parent) = path.parent() {
        if parent != root && parent.starts_with(&root) {
            let _ = fs::remove_dir_all(parent);
            return;
        }
    }
    let _ = fs::remove_file(path);
}

fn safe_file_name(name: &str) -> String {
    let base = Path::new(name).file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    if cleaned.trim().is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

/// 끌어다 놓은 파일을 임시 폴더에 쓴다(1.0과 같다). 큰 파일은 화면이 조각으로 나눠 보내고 append_to로 이어 붙인다
pub fn store_dropped(app_data: &Path, name: &str, data_base64: &str, keep: bool, append_to: Option<&str>) -> Result<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_base64.split_once(',').map(|(_, b)| b).unwrap_or(data_base64))
        .map_err(|e| validation(format!("Cannot read the dropped file: {e}")))?;
    if let Some(prev) = append_to {
        let path = PathBuf::from(prev);
        let inside = path.starts_with(drop_root()) && !path.components().any(|c| matches!(c, Component::ParentDir));
        if keep || !inside || !path.is_file() {
            return Err(validation("This file cannot be appended to"));
        }
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut w| w.write_all(&bytes))
            .map_err(internal)?;
        return Ok(prev.to_owned());
    }
    let file_name = safe_file_name(name);
    let path = if keep {
        let ext = Path::new(&file_name).extension().and_then(|e| e.to_str()).unwrap_or("bin").to_ascii_lowercase();
        app_data.join("attachments").join(format!("{}.{ext}", uuid::Uuid::new_v4()))
    } else {
        drop_root().join(uuid::Uuid::new_v4().to_string()).join(file_name)
    };
    fs::create_dir_all(path.parent().expect("file path has a parent")).map_err(internal)?;
    fs::write(&path, bytes).map_err(internal)?;
    Ok(path.to_string_lossy().into_owned())
}

fn is_image_name(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    !name.starts_with('.') && IMAGE_EXTENSIONS.contains(&ext.as_str())
}

/// ZIP 안의 그림을 풀어 (경로, 판 폴더)를 돌려준다. 모두가 같은 맨 위 폴더 안에 있으면 그 폴더는 버린다(1.0과 같다)
pub fn extract_zip_images(zip_path: &Path, out_dir: &Path) -> Result<Vec<(String, String)>> {
    let file = fs::File::open(zip_path).map_err(|e| validation(format!("Cannot open the ZIP: {e}")))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| validation(format!("Not a ZIP file: {e}")))?;
    let total = (0..zip.len())
        .filter(|&i| {
            zip.name_for_index(i)
                .and_then(|n| Path::new(n).file_name())
                .is_some_and(|n| is_image_name(&n.to_string_lossy()))
        })
        .count();
    if total > MAX_ZIP_IMAGES {
        return Err(validation(format!("The ZIP has {total} images; add at most {MAX_ZIP_IMAGES} at a time")));
    }
    fs::create_dir_all(out_dir).map_err(internal)?;
    let mut items: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(internal)?;
        if entry.is_dir() || entry.size() > MAX_IMAGE_BYTES {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let Some(name) = enclosed.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if !is_image_name(&name) {
            continue;
        }
        let dirs: Vec<String> = enclosed
            .parent()
            .map(|p| p.iter().map(|c| c.to_string_lossy().trim().to_owned()).filter(|c| !c.is_empty()).collect())
            .unwrap_or_default();
        if dirs.iter().any(|d| d.starts_with('.') || d == "__MACOSX") {
            continue;
        }
        let dir = out_dir.join(format!("f-{}", items.len()));
        fs::create_dir_all(&dir).map_err(internal)?;
        let dest = dir.join(&name);
        let mut out = fs::File::create(&dest).map_err(internal)?;
        std::io::copy(&mut entry, &mut out).map_err(internal)?;
        items.push((dest, dirs));
    }
    while let Some(first) = items.first().and_then(|(_, d)| d.first().cloned()) {
        if !items.iter().all(|(_, d)| d.first() == Some(&first)) {
            break;
        }
        for (_, d) in &mut items {
            d.remove(0);
        }
    }
    Ok(items
        .into_iter()
        .map(|(p, d)| {
            (
                p.to_string_lossy().into_owned(),
                d.first().map(|f| f.chars().take(40).collect()).unwrap_or_default(),
            )
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn store_dropped_file(state: State<'_, AppState>, name: String, data_base64: String, keep: bool, append_to: Option<String>) -> Result<String> {
    let app_data = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || store_dropped(&app_data, &name, &data_base64, keep, append_to.as_deref()))
        .await
        .map_err(internal)?
}

struct ZipImageEntry {
    index: usize,
    file_name: String,
    folder: String,
}

fn scan_zip_image_entries(zip: &mut zip::ZipArchive<fs::File>) -> Result<Vec<ZipImageEntry>> {
    let mut raw: Vec<(usize, String, Vec<String>)> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(internal)?;
        if entry.is_dir() || entry.size() > MAX_IMAGE_BYTES {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let Some(name) = enclosed.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if !is_image_name(&name) {
            continue;
        }
        let dirs: Vec<String> = enclosed
            .parent()
            .map(|p| p.iter().map(|c| c.to_string_lossy().trim().to_owned()).filter(|c| !c.is_empty()).collect())
            .unwrap_or_default();
        if dirs.iter().any(|d| d.starts_with('.') || d == "__MACOSX") {
            continue;
        }
        raw.push((i, name, dirs));
    }
    if raw.len() > MAX_ZIP_IMAGES {
        return Err(validation(format!("The ZIP has {} images; add at most {MAX_ZIP_IMAGES} at a time", raw.len())));
    }
    while let Some(first) = raw.first().and_then(|(_, _, d)| d.first().cloned()) {
        if !raw.iter().all(|(_, _, d)| d.first() == Some(&first)) {
            break;
        }
        for (_, _, d) in &mut raw {
            d.remove(0);
        }
    }
    Ok(raw
        .into_iter()
        .map(|(index, file_name, dirs)| ZipImageEntry {
            index,
            file_name,
            folder: dirs.first().map(|f| f.chars().take(40).collect()).unwrap_or_default(),
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub fn run_asset_zip_worker(
    db: Arc<Mutex<Store>>,
    app_data: PathBuf,
    character_id: String,
    zip_path: PathBuf,
    job_id: String,
    cancel: Arc<AtomicBool>,
    tmp_dir: PathBuf,
    mut on_progress: impl FnMut(AssetZipProgress),
) -> Result<()> {
    let _guard = TempDirGuard(tmp_dir);
    let dir = super::character_images_dir(&app_data, &character_id)?;
    let file = fs::File::open(&zip_path).map_err(|e| validation(format!("Cannot open the ZIP: {e}")))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| validation(format!("Not a ZIP file: {e}")))?;
    let entries = scan_zip_image_entries(&mut zip)?;
    let total = entries.len() as u32;
    let mut done = 0u32;
    let mut failed = 0u32;
    let mut cancelled = false;

    if total > 0 {
        on_progress(AssetZipProgress {
            job_id: job_id.clone(),
            done: 0,
            total,
            failed: 0,
            finished: false,
            cancelled: false,
        });
    }

    for chunk in entries.chunks(ASSET_ZIP_CHUNK) {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let mut encoded = Vec::with_capacity(chunk.len());
        for item in chunk {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let read_res = (|| -> std::io::Result<Vec<u8>> {
                let mut entry = zip.by_index(item.index)?;
                let mut buf = Vec::with_capacity(entry.size().min(MAX_IMAGE_BYTES) as usize);
                std::io::Read::read_to_end(&mut entry, &mut buf)?;
                Ok(buf)
            })();
            match read_res {
                Ok(bytes) => match super::encode_character_image_bytes(&dir, &bytes, &item.file_name, item.folder.clone()) {
                    Ok(enc) => encoded.push(enc),
                    Err(_) => failed += 1,
                },
                Err(_) => failed += 1,
            }
            done += 1;
        }
        if !encoded.is_empty() {
            let mut store = db.lock().map_err(internal)?;
            super::commit_character_image_chunk(&mut store, &character_id, encoded)?;
        }
        if cancelled {
            break;
        }
        let is_last = done >= total;
        on_progress(AssetZipProgress {
            job_id: job_id.clone(),
            done,
            total,
            failed,
            finished: is_last,
            cancelled: false,
        });
    }

    if total == 0 || cancelled {
        on_progress(AssetZipProgress {
            job_id,
            done,
            total,
            failed,
            finished: true,
            cancelled,
        });
    }
    drop(zip);
    cleanup_dropped_path(&zip_path);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn start_asset_zip(state: State<'_, AppState>, character_id: String, zip_path: String) -> Result<String> {
    let _ = super::character_images_dir(&state.app_data, &character_id)?;
    let zip_buf = PathBuf::from(&zip_path);
    if !zip_buf.is_file() {
        return Err(validation("Cannot open the ZIP"));
    }
    {
        let db = state.db.lock().map_err(internal)?;
        let _ = super::current_person(&db, &character_id, "character")?;
    }
    let job_id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    state.zip_jobs.lock().map_err(internal)?.insert(job_id.clone(), cancel.clone());

    let db = state.db.clone();
    let app_data = state.app_data.clone();
    let app = state.app.clone();
    let jobs = state.zip_jobs.clone();
    let job_id_bg = job_id.clone();
    let tmp_dir = std::env::temp_dir().join(format!("sandcastle-zip-{job_id}"));

    tauri::async_runtime::spawn_blocking(move || {
        let app_emit = app.clone();
        let res = run_asset_zip_worker(db, app_data, character_id, zip_buf, job_id_bg.clone(), cancel, tmp_dir, move |p| {
            let _ = p.emit(&app_emit);
        });
        if res.is_err() {
            let _ = AssetZipProgress {
                job_id: job_id_bg.clone(),
                done: 0,
                total: 0,
                failed: 1,
                finished: true,
                cancelled: false,
            }
            .emit(&app);
        }
        if let Ok(mut map) = jobs.lock() {
            map.remove(&job_id_bg);
        }
    });

    Ok(job_id)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_asset_zip(state: State<'_, AppState>, job_id: String) -> Result<bool> {
    let jobs = state.zip_jobs.lock().map_err(internal)?;
    if let Some(flag) = jobs.get(&job_id) {
        flag.store(true, Ordering::Relaxed);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn add_character_images_zip(state: State<'_, AppState>, character_id: String, zip_path: String) -> Result<Vec<CharacterImage>> {
    let db = state.db.clone();
    let app_data = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = super::character_images_dir(&app_data, &character_id)?;
        {
            let guard = db.lock().map_err(internal)?;
            let _ = super::current_person(&guard, &character_id, "character")?;
        }
        let zip_buf = PathBuf::from(&zip_path);
        let file = fs::File::open(&zip_buf).map_err(|e| validation(format!("Cannot open the ZIP: {e}")))?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| validation(format!("Not a ZIP file: {e}")))?;
        let entries = scan_zip_image_entries(&mut zip)?;
        let mut all_added = Vec::with_capacity(entries.len());
        for chunk in entries.chunks(ASSET_ZIP_CHUNK) {
            let mut encoded = Vec::with_capacity(chunk.len());
            for item in chunk {
                let mut entry = zip.by_index(item.index).map_err(internal)?;
                let mut buf = Vec::with_capacity(entry.size().min(MAX_IMAGE_BYTES) as usize);
                std::io::Read::read_to_end(&mut entry, &mut buf).map_err(internal)?;
                encoded.push(super::encode_character_image_bytes(&dir, &buf, &item.file_name, item.folder.clone())?);
            }
            let mut guard = db.lock().map_err(internal)?;
            all_added.extend(super::commit_character_image_chunk(&mut guard, &character_id, encoded)?);
        }
        drop(zip);
        cleanup_dropped_path(&zip_buf);
        Ok(all_added)
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
#[specta::specta]
pub async fn import_file_path(state: State<'_, AppState>, path: String) -> Result<import::Imported> {
    let db = state.db.clone();
    let app_data = state.app_data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path_buf = PathBuf::from(&path);
        let bytes = fs::read(&path_buf).map_err(|e| validation(format!("Cannot read the file: {e}")))?;
        let name = path_buf.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned();
        let res = import::import_file_detached(&db, &app_data, &name, &bytes).map_err(|e| validation(e.to_string()));
        cleanup_dropped_path(&path_buf);
        res
    })
    .await
    .map_err(internal)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with(entries: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        file
    }

    #[test]
    fn zip_images_keep_version_folders_and_skip_junk_and_escapes() {
        let zip = zip_with(&[
            ("pack/happy.png", b"a"),
            ("pack/v2/sad.png", b"b"),
            ("pack/notes.txt", b"c"),
            ("pack/__MACOSX/._happy.png", b"d"),
            ("../evil.png", b"e"),
        ]);
        let out = tempfile::tempdir().unwrap();
        let mut items = extract_zip_images(zip.path(), out.path()).unwrap();
        items.sort();
        let folders = items.iter().map(|(_, f)| f.as_str()).collect::<Vec<_>>();
        assert_eq!(folders, ["", "v2"], "공통 맨 위 폴더(pack)는 버리고 하위 폴더는 판 이름");
        assert!(items.iter().all(|(p, _)| Path::new(p).starts_with(out.path())), "ZIP 밖으로 풀지 않는다");
    }

    #[test]
    fn dropped_files_are_staged_in_chunks_and_cannot_append_outside_the_drop_folder() {
        use base64::Engine;
        let app = tempfile::tempdir().unwrap();
        let enc = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let path = store_dropped(app.path(), "../card.png", &format!("data:image/png;base64,{}", enc(b"ab")), false, None).unwrap();
        assert!(Path::new(&path).starts_with(drop_root()));
        assert!(path.ends_with("card.png"));
        store_dropped(app.path(), "card.png", &enc(b"cd"), false, Some(&path)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"abcd");
        let outside = app.path().join("x.png");
        fs::write(&outside, b"").unwrap();
        assert!(store_dropped(app.path(), "x.png", &enc(b"z"), false, Some(outside.to_str().unwrap())).is_err());
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[tokio::test]
    async fn asset_zip_chunks_progress_keeps_db_lock_free_and_honors_cancel() {
        let png = tiny_png();
        let names: Vec<String> = (1..=60).map(|i| format!("img_{i:02}.png")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), png.as_slice())).collect();
        let zip_file = zip_with(&entries);

        // 1. Full 60-image run in background reports done = 24, 48, 60 and finished = true.
        let app = tempfile::tempdir().unwrap();
        let mut store = Store::in_memory().unwrap();
        store
            .upsert_person(&story::Person {
                id: "c1".into(),
                kind: "character".into(),
                name: "C1".into(),
                card: serde_json::json!({}),
                meta: serde_json::json!({}),
            })
            .unwrap();
        let db = Arc::new(Mutex::new(store));
        let tmp1 = app.path().join("tmp-full");
        let cancel1 = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(Vec::<AssetZipProgress>::new()));
        let progress_cb = progress.clone();
        let db_bg = db.clone();
        let app_data = app.path().to_path_buf();
        let zip_path = zip_file.path().to_path_buf();
        let tmp1_bg = tmp1.clone();

        let t0 = std::time::Instant::now();
        let handle = tokio::task::spawn_blocking(move || {
            run_asset_zip_worker(db_bg, app_data, "c1".into(), zip_path, "job-1".into(), cancel1, tmp1_bg, move |p| {
                progress_cb.lock().unwrap().push(p);
            })
        });
        assert!(t0.elapsed() < std::time::Duration::from_millis(100), "spawning zip job must return immediately");
        // Verify app db lock can be acquired while worker is running.
        let _ = db.lock().unwrap().person("c1").unwrap();
        handle.await.unwrap().unwrap();

        let events = progress.lock().unwrap().clone();
        let dones: Vec<u32> = events.iter().map(|p| p.done).collect();
        assert_eq!(dones, vec![0, 24, 48, 60]);
        assert!(events.last().unwrap().finished);
        assert!(!events.last().unwrap().cancelled);
        assert!(!tmp1.exists(), "temp folder must be cleaned up on finish");
        let saved_count = db.lock().unwrap().person("c1").unwrap().unwrap().meta["characterImages"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(saved_count, 60);

        // 2. Cancelling after chunk 2 saves exactly 48 images and deletes temp folder.
        let mut store2 = Store::in_memory().unwrap();
        store2
            .upsert_person(&story::Person {
                id: "c2".into(),
                kind: "character".into(),
                name: "C2".into(),
                card: serde_json::json!({}),
                meta: serde_json::json!({}),
            })
            .unwrap();
        let db2 = Arc::new(Mutex::new(store2));
        let tmp2 = app.path().join("tmp-cancel");
        let cancel2 = Arc::new(AtomicBool::new(false));
        let cancel2_cb = cancel2.clone();
        let mut seen = Vec::new();
        run_asset_zip_worker(
            db2.clone(),
            app.path().to_path_buf(),
            "c2".into(),
            zip_file.path().to_path_buf(),
            "job-2".into(),
            cancel2,
            tmp2.clone(),
            |p| {
                if p.done >= 48 {
                    cancel2_cb.store(true, Ordering::Relaxed);
                }
                seen.push(p);
            },
        )
        .unwrap();
        assert!(seen.last().unwrap().cancelled);
        assert!(seen.last().unwrap().finished);
        assert!(!tmp2.exists(), "temp folder must be cleaned up on cancel");
        let saved_count2 = db2.lock().unwrap().person("c2").unwrap().unwrap().meta["characterImages"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(saved_count2, 48);
    }
}
