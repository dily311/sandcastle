//! IPC handlers for archives read from and written to disk paths.

use std::path::{Component, Path, PathBuf};

use base64::Engine;
use story_core as s;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use super::phase1_commands::{error, invalid, normalize_optional_id, ready, required, track};
use super::*;
use crate::{packs_io, story_store::StoryStore, tavern_io};

const STAGING: &str = "staging";
const OUTPUT: &str = "out";

async fn run<T: Send + 'static>(
    app: AppHandle,
    state: &AppState,
    path: String,
    work: impl FnOnce(&StoryStore, &Path, tavern_io::Progress<'_>) -> s::Result<T> + Send + 'static,
) -> Result<T, IpcErrorV1> {
    let store = ready(state)?.operation().await;
    let remote = crate::device_link::rpc::ARCHIVE.try_with(Clone::clone).ok();
    tokio::task::spawn_blocking(move || {
        let progress = |done, total| {
            if let Some(target) = &remote {
                let _ = target.progress.send(ArchiveProgressV1 {
                    path: target.id.clone(),
                    done,
                    total,
                });
                return;
            }
            let path = path.clone();
            let _ = ArchiveProgressV1 { path, done, total }.emit(&app);
        };
        work(&store, Path::new(&path), &progress)
    })
    .await
    .map_err(|_| error("TAVERN_PARSE_ERROR"))?
    .map_err(|err| track(state, err))
}

/// Scans the staged archive without creating people, stories, library rows or blobs.
#[tauri::command]
#[specta::specta]
pub async fn tavern_preview_archive_v1(app: AppHandle, state: State<'_, AppState>, source_path: String) -> Result<TavernArchivePreviewV1, IpcErrorV1> {
    let path = required(source_path)?;
    run(app, &state, path, |store, path, _| tavern_io::preview_archive(store, path)).await
}

/// Imports only after all collision choices have been validated again.
#[tauri::command]
#[specta::specta]
pub async fn tavern_import_archive_checked_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TavernArchiveCheckedInputV1,
) -> Result<TavernArchiveImportResultV1, IpcErrorV1> {
    let path = required(input.source_path)?;
    run(app, &state, path, move |store, path, progress| {
        tavern_io::import_archive_checked(store, path, &input.fingerprint, input.decisions, progress)
    })
    .await
}

/// Imports a `.charx` character or a ZIP of SillyTavern's `data/default-user`.
#[tauri::command]
#[specta::specta]
pub async fn tavern_import_archive_v1(app: AppHandle, state: State<'_, AppState>, source_path: String) -> Result<TavernArchiveImportResultV1, IpcErrorV1> {
    let path = required(source_path)?;
    run(app, &state, path, tavern_io::import_archive).await
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_archive_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TavernArchiveExportInputV1,
) -> Result<TavernArchiveCountsV1, IpcErrorV1> {
    let input = TavernArchiveExportInputV1 {
        dest_path: required(input.dest_path)?,
        person_id: normalize_optional_id(input.person_id),
    };
    let path = input.dest_path.clone();
    let grow = crate::device_link::rpc::ARCHIVE.try_with(|a| a.grow.clone()).ok().flatten();
    run(app, &state, path, move |store, _, progress| {
        tavern_io::export_archive(store, input, progress, grow)
    })
    .await
}

/// Adds every image of a ZIP as an expression. Folders become versions: `v1/smile`.
#[tauri::command]
#[specta::specta]
pub async fn assets_import_zip_v1(app: AppHandle, state: State<'_, AppState>, input: AssetImportZipInputV1) -> Result<AssetImportZipResultV1, IpcErrorV1> {
    let input = AssetImportZipInputV1 {
        target_id: required(input.target_id)?,
        source_path: required(input.source_path)?,
        ..input
    };
    let path = input.source_path.clone();
    run(app, &state, path, move |store, _, progress| tavern_io::import_images(store, input, progress)).await
}

#[tauri::command]
#[specta::specta]
pub async fn sticker_pack_import_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    input: StickerPackImportInputV1,
) -> Result<StickerPackImportResultV1, IpcErrorV1> {
    let input = StickerPackImportInputV1 {
        pack_id: normalize_optional_id(input.pack_id),
        character_id: normalize_optional_id(input.character_id),
        ..input
    };
    let (pack, skipped) = run(app, &state, String::new(), move |store, _, _| packs_io::import_stickers(store, input)).await?;
    Ok(StickerPackImportResultV1 {
        pack: super::phase3_commands::item(pack)?,
        skipped,
    })
}

/// Accepts ttf, otf, woff, and woff2. Returns one item per family.
#[tauri::command]
#[specta::specta]
pub async fn font_import_v1(app: AppHandle, state: State<'_, AppState>, source_paths: Vec<String>) -> Result<Vec<LibraryItemV1>, IpcErrorV1> {
    run(app, &state, String::new(), move |store, _, _| packs_io::import_fonts(store, source_paths))
        .await?
        .into_iter()
        .map(super::phase3_commands::item)
        .collect()
}

/// Downloads font files referenced by a Google Fonts CSS or specimen URL and installs them locally.
#[tauri::command]
#[specta::specta]
pub async fn font_import_google_v1(app: AppHandle, state: State<'_, AppState>, url: String) -> Result<Vec<LibraryItemV1>, IpcErrorV1> {
    let _ = app;
    let url = required(url)?;
    let store = ready(&state)?.operation().await;
    packs_io::import_google_fonts(&store, &url)
        .await
        .map_err(|err| track(&state, err))?
        .into_iter()
        .map(super::phase3_commands::item)
        .collect()
}

fn staging_root(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_cache_dir().ok()?.join(STAGING))
}

/// Staged files are only needed until their import ends.
pub fn clear_staging(app: &AppHandle) {
    if let Some(root) = staging_root(app) {
        let _ = std::fs::remove_dir_all(root);
    }
}

fn staged(root: &Path, path: &Path) -> bool {
    path.starts_with(root) && !path.components().any(|c| c == Component::ParentDir) && path.is_file()
}

pub(crate) fn stage(root: &Path, input: FileStageInputV1) -> Result<PathBuf, IpcErrorV1> {
    use std::io::Write;
    let failed = |_| error("FILE_STAGE_ERROR");
    let bytes = base64::engine::general_purpose::STANDARD.decode(input.data_base64).map_err(|_| invalid())?;
    let path = match input.append_to.map(PathBuf::from) {
        Some(path) => {
            if !staged(root, &path) {
                return Err(invalid());
            }
            path
        }
        None => {
            let name = tavern::file_stem(&input.file_name);
            let dir = root.join(s::new_id());
            std::fs::create_dir_all(&dir).map_err(failed)?;
            dir.join(if name.is_empty() { "file" } else { &name })
        }
    };
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(failed)?;
    file.write_all(&bytes).map_err(failed)?;
    Ok(path)
}

/// Turns dropped or picked content into a path, for platforms whose pickers give no real path.
#[tauri::command]
#[specta::specta]
pub async fn file_stage_v1(app: AppHandle, input: FileStageInputV1) -> Result<String, IpcErrorV1> {
    let root = staging_root(&app).ok_or_else(|| error("FILE_STAGE_ERROR"))?;
    tokio::task::spawn_blocking(move || stage(&root, input))
        .await
        .map_err(|_| error("FILE_STAGE_ERROR"))?
        .map(|path| path.to_string_lossy().into_owned())
}

/// A place to write an export to. The page then hands the file to the person.
#[tauri::command]
#[specta::specta]
pub async fn file_out_v1(app: AppHandle, file_name: String) -> Result<String, IpcErrorV1> {
    let root = staging_root(&app).ok_or_else(|| error("FILE_STAGE_ERROR"))?;
    let dir = root.join(OUTPUT).join(s::new_id());
    std::fs::create_dir_all(&dir).map_err(|_| error("FILE_STAGE_ERROR"))?;
    Ok(dir.join(export_name(&file_name)).to_string_lossy().into_owned())
}

fn export_name(raw: &str) -> String {
    let name = tavern::file_stem(raw);
    if name.is_empty() {
        "file".into()
    } else {
        name
    }
}

#[cfg(any(target_os = "windows", test))]
fn open_output(root: &Path, path: &Path) -> Result<sync_core::fs_confined::StagedOutput, IpcErrorV1> {
    let out = root.join(OUTPUT);
    if !staged(&out, path) {
        return Err(invalid());
    }
    let mut parts = path.strip_prefix(&out).map_err(|_| invalid())?.components();
    let (Some(Component::Normal(id)), Some(Component::Normal(name)), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(invalid());
    };
    let id = id.to_str().ok_or_else(invalid)?;
    uuid::Uuid::parse_str(id).map_err(|_| invalid())?;
    sync_core::fs_confined::StagedOutput::open(&out, id, name.to_str().ok_or_else(invalid)?).map_err(|_| invalid())
}

/// Save a local staged export without passing its contents through the WebView.
#[tauri::command]
#[specta::specta]
pub async fn file_save_written_v1(app: AppHandle, source_path: String, suggested_name: String) -> Result<bool, IpcErrorV1> {
    #[cfg(target_os = "windows")]
    {
        if cfg!(test) {
            return Err(error("FILE_SAVE_UNSUPPORTED"));
        }
        let root = staging_root(&app).ok_or_else(|| error("FILE_STAGE_ERROR"))?;
        let source = open_output(&root, Path::new(&source_path))?;
        let Some(destination) = crate::music_picker_win::save_as(export_name(&suggested_name)).await.map_err(error)? else {
            return Ok(false);
        };
        tokio::task::spawn_blocking(move || source.save(&root, Path::new(&destination)))
            .await
            .map_err(|_| error("FILE_SAVE_ERROR"))?
            .map_err(|_| error("FILE_SAVE_ERROR"))?;
        Ok(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, source_path, suggested_name);
        Err(error("FILE_SAVE_UNSUPPORTED"))
    }
}

const PIECE: usize = 3 * 256 * 1024;
pub(crate) fn piece(root: &Path, path: &Path, offset: u64) -> Result<FilePieceV1, IpcErrorV1> {
    use std::io::{Read, Seek, SeekFrom};
    if !staged(root, path) {
        return Err(invalid());
    }
    let failed = |_| error("FILE_STAGE_ERROR");
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let size = file.metadata().map_err(failed)?.len();
    file.seek(SeekFrom::Start(offset)).map_err(failed)?;
    let mut bytes = vec![];
    file.take(PIECE as u64).read_to_end(&mut bytes).map_err(failed)?;
    let next = offset + bytes.len() as u64;
    Ok(FilePieceV1 {
        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        next_offset: (next < size).then(|| next.to_string()),
    })
}

/// Reads an exported file in pieces. Only files made with `file_out_v1` or `file_stage_v1` can be read.
#[tauri::command]
#[specta::specta]
pub async fn file_read_v1(app: AppHandle, path: String, offset: String) -> Result<FilePieceV1, IpcErrorV1> {
    let root = staging_root(&app).ok_or_else(|| error("FILE_STAGE_ERROR"))?;
    let offset = offset.parse().map_err(|_| invalid())?;
    tokio::task::spawn_blocking(move || piece(&root, Path::new(&path), offset))
        .await
        .map_err(|_| error("FILE_STAGE_ERROR"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_rejects_non_outputs_traversal_and_links() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(STAGING);
        let dir = root.join(OUTPUT).join(s::new_id());
        std::fs::create_dir_all(&dir).unwrap();
        let outside = home.path().join("private");
        let upload = root.join("upload");
        std::fs::write(&outside, "private").unwrap();
        std::fs::write(&upload, "upload").unwrap();
        for path in [&outside, &upload, &dir.join("../../upload"), &dir.join("../../../private"), &dir] {
            assert!(open_output(&root, path).is_err());
        }
        let link = dir.join("linked");
        std::fs::hard_link(&outside, &link).unwrap();
        assert!(open_output(&root, &link).is_err());
    }

    #[test]
    fn save_streams_multiple_chunks_and_removes_source_only_after_publish() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(STAGING);
        let dir = root.join(OUTPUT).join(s::new_id());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("backup.scbk");
        let dest = home.path().join("saved.scbk");
        let bytes: Vec<u8> = (0..(3 * 1024 * 1024 + 17)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        assert!(open_output(&root, &path).unwrap().save(&root, &path).is_err());
        assert!(path.exists());
        std::fs::write(&dest, "old").unwrap();
        open_output(&root, &path).unwrap().save(&root, &dest).unwrap();
        assert_eq!(std::fs::read(dest).unwrap(), bytes);
        assert!(!path.exists());
    }

    #[test]
    fn staged_files_grow_in_pieces_and_never_leave_the_staging_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(STAGING);
        let outside = dir.path().join("outside");
        std::fs::write(&outside, "x").unwrap();
        let input = |name: &str, append_to: Option<&Path>| FileStageInputV1 {
            file_name: name.into(),
            data_base64: "aGk=".into(),
            append_to: append_to.map(|p| p.to_string_lossy().into_owned()),
        };
        let path = stage(&root, input("../../웃음.zip", None)).unwrap();
        assert!(path.starts_with(&root));
        assert!(path.to_string_lossy().ends_with("웃음.zip"));
        assert_eq!(stage(&root, input("", Some(&path))).unwrap(), path);
        assert_eq!(std::fs::read(&path).unwrap(), b"hihi");
        assert!(stage(&root, input("", Some(&outside))).is_err());
        let all = piece(&root, &path, 0).unwrap();
        assert_eq!((all.data_base64.as_str(), all.next_offset), ("aGloaQ==", None));
        std::fs::write(&path, vec![7; PIECE + 1]).unwrap();
        assert_eq!(piece(&root, &path, 0).unwrap().next_offset, Some(PIECE.to_string()));
        assert_eq!(piece(&root, &path, PIECE as u64).unwrap().next_offset, None);
        assert!(piece(&root, &outside, 0).is_err());
        assert!(stage(&root, input("", Some(&root.join("../outside")))).is_err());
        assert_eq!(std::fs::read(&outside).unwrap(), b"x");
    }
}
