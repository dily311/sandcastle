use super::{
    rpc::{arg, denied, encode, Reply},
    *,
};
use crate::ipc::{
    archive_commands::piece,
    phase1_commands::{error, invalid},
    FileStageInputV1,
};
use base64::Engine;
use serde_json::Value;
use std::io::Write;

pub(super) struct Files {
    root: PathBuf,
    entries: Mutex<HashMap<String, Entry>>,
}
struct Entry {
    path: PathBuf,
    reserved: bool,
}

fn failed(_: io::Error) -> IpcErrorV1 {
    error("FILE_STAGE_ERROR")
}

impl Files {
    pub(super) fn new(staging: &Path, peer: &str) -> Self {
        Self {
            root: staging.join(peer).join(Uuid::new_v4().to_string()),
            entries: Mutex::default(),
        }
    }

    fn create(&self, name: String, data: Option<Vec<u8>>) -> Reply {
        let mut entries = self.entries.lock().map_err(|_| denied())?;
        if entries.len() >= 1024 {
            return Err(error("LINK_FILE_LIMIT"));
        }
        if name.contains(['/', '\\', ':']) || name.trim_matches(['.', ' ']).is_empty() {
            return Err(invalid());
        }
        let id = Uuid::new_v4().simple().to_string();
        let dir = self.root.join(&id);
        std::fs::create_dir_all(&dir).map_err(failed)?;
        // The UUID directory is unique even for equally named uploads.
        let name = tavern::file_stem(&name);
        let path = dir.join(format!("sc-{name}"));
        if let Some(bytes) = &data {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(failed)?
                .write_all(bytes)
                .map_err(failed)?;
        }
        entries.insert(
            id.clone(),
            Entry {
                path,
                reserved: data.is_none(),
            },
        );
        Ok(Value::String(id))
    }

    fn resolve(&self, id: &str, output: bool) -> Reply<PathBuf> {
        let mut entries = self.entries.lock().map_err(|_| denied())?;
        let file = entries.get_mut(id).ok_or_else(denied)?;
        let parent = file.path.parent().ok_or_else(denied)?;
        if file.reserved != output || !parent.canonicalize().map_err(failed)?.starts_with(self.root.canonicalize().map_err(failed)?) {
            return Err(denied());
        }
        if output {
            // One writer may consume an unused reservation. There is no file yet.
            if !matches!(fs::symlink_metadata(&file.path),Err(e) if e.kind()==io::ErrorKind::NotFound) {
                return Err(denied());
            }
            file.reserved = false;
        } else if !fs::symlink_metadata(&file.path).map_err(failed)?.is_file() {
            return Err(denied());
        }
        Ok(file.path.clone())
    }

    pub(super) fn call(&self, cmd: &str, mut args: Value) -> Reply {
        match cmd {
            "file_stage_v1" => {
                let input: FileStageInputV1 = arg(&mut args, "input")?;
                let bytes = base64::engine::general_purpose::STANDARD.decode(input.data_base64).map_err(|_| invalid())?;
                if let Some(id) = input.append_to {
                    let path = self.resolve(&id, false)?;
                    fs::OpenOptions::new()
                        .append(true)
                        .open(path)
                        .map_err(failed)?
                        .write_all(&bytes)
                        .map_err(failed)?;
                    Ok(Value::String(id))
                } else {
                    self.create(input.file_name, Some(bytes))
                }
            }
            "file_out_v1" => self.create(arg(&mut args, "fileName")?, None),
            "file_read_v1" => {
                let path = self.resolve(&arg::<String>(&mut args, "path")?, false)?;
                let offset = arg::<String>(&mut args, "offset")?.parse().map_err(|_| invalid())?;
                encode(piece(&self.root, &path, offset)?)
            }
            _ => Err(denied()),
        }
    }

    pub(super) fn resolve_archive(&self, cmd: &str, args: &mut Value) -> Reply<Option<String>> {
        let (pointer, output, many) = match cmd {
            "tavern_export_archive_v1" => ("/input/destPath", true, false),
            "tavern_import_archive_v1" => ("/sourcePath", false, false),
            "assets_import_zip_v1" => ("/input/sourcePath", false, false),
            "sticker_pack_import_v1" => ("/input/sourcePaths", false, true),
            "font_import_v1" => ("/sourcePaths", false, true),
            _ => return Ok(None),
        };
        let value = args.pointer_mut(pointer).ok_or_else(invalid)?;
        let paths = if many {
            value.as_array_mut().ok_or_else(invalid)?.as_mut_slice()
        } else {
            std::slice::from_mut(value)
        };
        let mut first = None;
        for path in paths {
            let id = path.as_str().ok_or_else(invalid)?;
            first.get_or_insert_with(|| id.to_string());
            *path = Value::String(self.resolve(id, output)?.to_str().ok_or_else(invalid)?.to_owned());
        }
        first.map(Some).ok_or_else(invalid)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
