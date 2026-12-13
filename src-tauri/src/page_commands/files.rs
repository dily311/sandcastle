use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

use tauri::State;

use super::{internal, validation, CharacterImage, Result};
use crate::{commands::AppState, service::import};

const MAX_ZIP_IMAGES: usize = 1000;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

fn drop_root() -> PathBuf {
    std::env::temp_dir().join("sandcastle-drop")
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
pub fn store_dropped_file(state: State<'_, AppState>, name: String, data_base64: String, keep: bool, append_to: Option<String>) -> Result<String> {
    store_dropped(&state.app_data, &name, &data_base64, keep, append_to.as_deref())
}

#[tauri::command]
#[specta::specta]
pub fn add_character_images_zip(state: State<'_, AppState>, character_id: String, zip_path: String) -> Result<Vec<CharacterImage>> {
    let tmp = std::env::temp_dir().join(format!("sandcastle-zip-{}", uuid::Uuid::new_v4()));
    let result = extract_zip_images(Path::new(&zip_path), &tmp).and_then(|items| super::add_character_images_in(&state, &character_id, items));
    let _ = fs::remove_dir_all(&tmp);
    result
}

#[tauri::command]
#[specta::specta]
pub fn import_file_path(state: State<'_, AppState>, path: String) -> Result<import::Imported> {
    let bytes = fs::read(&path).map_err(|e| validation(format!("Cannot read the file: {e}")))?;
    let name = Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned();
    let mut db = state.db.lock().map_err(internal)?;
    import::import_file(&mut db, &state.app_data, &name, &bytes).map_err(|e| validation(e.to_string()))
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
}
