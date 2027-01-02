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
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering::SeqCst},
};

const FILE_BYTES: u64 = 64 << 20;
const PEER_BYTES: u64 = 128 << 20;
const ALL_BYTES: u64 = 256 << 20;
static STAGED: AtomicU64 = AtomicU64::new(0);

pub(super) struct Files {
    root: PathBuf,
    entries: Mutex<HashMap<String, Entry>>,
    all: &'static AtomicU64,
}
struct Entry {
    path: PathBuf,
    reserved: bool,
    bytes: u64,
}

fn failed(_: io::Error) -> IpcErrorV1 {
    error("FILE_STAGE_ERROR")
}

impl Files {
    pub(super) fn new(staging: &Path, peer: &str) -> Self {
        Self::sharing(staging, peer, &STAGED)
    }
    fn sharing(staging: &Path, peer: &str, all: &'static AtomicU64) -> Self {
        Self {
            root: staging.join(peer).join(Uuid::new_v4().to_string()),
            entries: Mutex::default(),
            all,
        }
    }

    /// Room is taken for a file, this peer and all peers together before a byte is written.
    fn reserve(&self, entries: &HashMap<String, Entry>, file: u64, n: u64) -> Reply<()> {
        let peer: u64 = entries.values().map(|e| e.bytes).sum();
        let fits = |used: u64, cap: u64| used.checked_add(n).is_some_and(|t| t <= cap);
        if !fits(file, FILE_BYTES) || !fits(peer, PEER_BYTES) || self.all.try_update(SeqCst, SeqCst, |v| v.checked_add(n).filter(|t| *t <= ALL_BYTES)).is_err()
        {
            return Err(error("LINK_FILE_QUOTA"));
        }
        Ok(())
    }
    /// Takes `n` more bytes for an output file while it is written, so writers running at once share the caps.
    pub(super) fn grow(&self, id: &str, n: u64) -> bool {
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        let Some(file) = entries.get(id).map(|e| e.bytes) else {
            return false;
        };
        if self.reserve(&entries, file, n).is_err() {
            return false;
        }
        if let Some(entry) = entries.get_mut(id) {
            entry.bytes += n;
        }
        true
    }
    fn release(&self, n: u64) {
        let _ = self.all.try_update(SeqCst, SeqCst, |v| Some(v.saturating_sub(n)));
    }
    /// After a write of `reserved` bytes, keeps what actually landed on disk and gives back the rest.
    fn landed(&self, entry: &mut Entry, reserved: u64) {
        let on_disk = fs::symlink_metadata(&entry.path).map_or(entry.bytes, |m| m.len());
        let landed = on_disk.saturating_sub(entry.bytes).min(reserved);
        self.release(reserved - landed);
        entry.bytes += landed;
    }

    /// Counts what a command wrote into an output file. One that does not fit is removed.
    pub(super) fn settle_output(&self, id: &str) -> Reply<()> {
        let mut entries = self.entries.lock().map_err(|_| denied())?;
        let Some((held, path)) = entries.get(id).map(|e| (e.bytes, e.path.clone())) else {
            return Ok(());
        };
        let size = fs::symlink_metadata(&path).ok().filter(|m| m.is_file()).map_or(0, |m| m.len());
        if size > held {
            if let Err(e) = self.reserve(&entries, held, size - held) {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        } else {
            self.release(held - size);
        }
        if let Some(entry) = entries.get_mut(id) {
            entry.bytes = size;
        }
        Ok(())
    }

    fn create(&self, name: String, data: Option<Vec<u8>>) -> Reply {
        let mut entries = self.entries.lock().map_err(|_| denied())?;
        if entries.len() >= 1024 {
            return Err(error("LINK_FILE_LIMIT"));
        }
        if name.contains(['/', '\\', ':']) || name.trim_matches(['.', ' ']).is_empty() {
            return Err(invalid());
        }
        let bytes = data.as_ref().map_or(0, |d| d.len() as u64);
        self.reserve(&entries, 0, bytes)?;
        let made = self.make(name, data);
        let (id, path) = match made {
            Ok(made) => made,
            Err(e) => {
                self.release(bytes);
                return Err(e);
            }
        };
        entries.insert(
            id.clone(),
            Entry {
                reserved: bytes == 0 && path.1,
                path: path.0,
                bytes,
            },
        );
        Ok(Value::String(id))
    }

    fn make(&self, name: String, data: Option<Vec<u8>>) -> Reply<(String, (PathBuf, bool))> {
        let id = Uuid::new_v4().simple().to_string();
        let dir = self.root.join(&id);
        std::fs::create_dir_all(&dir).map_err(failed)?;
        // The UUID directory is unique even for equally named uploads.
        let name = tavern::file_stem(&name);
        let path = dir.join(format!("sc-{name}"));
        if let Some(bytes) = &data {
            let written = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .and_then(|mut f| f.write_all(bytes));
            if let Err(e) = written {
                let _ = fs::remove_dir_all(&dir);
                return Err(failed(e));
            }
        }
        Ok((id, (path, data.is_none())))
    }

    fn resolve(&self, id: &str, output: bool) -> Reply<PathBuf> {
        let mut entries = self.entries.lock().map_err(|_| denied())?;
        self.resolve_in(&mut entries, id, output)
    }

    fn resolve_in(&self, entries: &mut HashMap<String, Entry>, id: &str, output: bool) -> Reply<PathBuf> {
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
                    let mut entries = self.entries.lock().map_err(|_| denied())?;
                    let path = self.resolve_in(&mut entries, &id, false)?;
                    let n = bytes.len() as u64;
                    let file = entries.get(&id).map_or(0, |e| e.bytes);
                    self.reserve(&entries, file, n)?;
                    let written = fs::OpenOptions::new().append(true).open(path).and_then(|mut f| f.write_all(&bytes));
                    let entry = entries.get_mut(&id).ok_or_else(denied)?;
                    self.landed(entry, n);
                    written.map_err(failed)?;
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
            "tavern_preview_archive_v1" | "tavern_import_archive_v1" => ("/sourcePath", false, false),
            "tavern_import_archive_checked_v1" => ("/input/sourcePath", false, false),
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
        let held = self.entries.lock().map(|e| e.values().map(|f| f.bytes).sum()).unwrap_or(0);
        self.release(held);
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
#[test]
fn staging_stops_at_file_peer_and_shared_byte_caps() {
    let dir = tempfile::tempdir().unwrap();
    let all: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(0)));
    let chunk = base64::engine::general_purpose::STANDARD.encode(vec![7u8; 16 << 20]);
    let stage = |files: &Files, to: Option<&str>| {
        files.call(
            "file_stage_v1",
            serde_json::json!({"input":{"fileName":"a.zip","appendTo":to,"dataBase64":chunk}}),
        )
    };
    let quota = |r: Reply| r.unwrap_err().code == "LINK_FILE_QUOTA";
    let a = Files::sharing(dir.path(), "a", all);
    let one = stage(&a, None).unwrap();
    let one = one.as_str().unwrap();
    for _ in 0..3 {
        stage(&a, Some(one)).unwrap();
    }
    assert!(quota(stage(&a, Some(one))));
    assert_eq!(fs::metadata(a.resolve(one, false).unwrap()).unwrap().len(), 64 << 20);
    for _ in 0..4 {
        stage(&a, None).unwrap();
    }
    assert!(quota(stage(&a, None)));
    let b = Files::sharing(dir.path(), "b", all);
    for _ in 0..8 {
        stage(&b, None).unwrap();
    }
    let c = Files::sharing(dir.path(), "c", all);
    assert!(quota(stage(&c, None)));
    assert_eq!(all.load(SeqCst), 256 << 20);
    drop(a);
    assert_eq!(all.load(SeqCst), 128 << 20);
    stage(&c, None).unwrap();
}

#[cfg(test)]
#[test]
fn output_files_and_partial_writes_count_what_is_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let all: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(0)));
    let files = Files::sharing(dir.path(), "a", all);
    let out = files.call("file_out_v1", serde_json::json!({"fileName":"export.zip"})).unwrap();
    let out = out.as_str().unwrap().to_owned();
    let path = files.resolve(&out, true).unwrap();
    fs::write(&path, vec![1u8; 4096]).unwrap();
    files.settle_output(&out).unwrap();
    assert_eq!(all.load(SeqCst), 4096);
    assert_eq!(files.resolve(&out, false).unwrap(), path);

    let big = files.call("file_out_v1", serde_json::json!({"fileName":"huge.zip"})).unwrap();
    let big = big.as_str().unwrap().to_owned();
    let huge = files.resolve(&big, true).unwrap();
    fs::File::create(&huge).unwrap().set_len(FILE_BYTES + 1).unwrap();
    assert_eq!(files.settle_output(&big).unwrap_err().code, "LINK_FILE_QUOTA");
    assert!(!huge.exists());
    assert_eq!(all.load(SeqCst), 4096);

    let staged = files
        .call("file_stage_v1", serde_json::json!({"input":{"fileName":"a.bin","dataBase64":"AAAA"}}))
        .unwrap();
    let staged = staged.as_str().unwrap().to_owned();
    assert_eq!(all.load(SeqCst), 4096 + 3);
    let mut entries = files.entries.lock().unwrap();
    files.reserve(&entries, 3, 100).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&entries[&staged].path)
        .unwrap()
        .write_all(&[9u8; 40])
        .unwrap();
    files.landed(entries.get_mut(&staged).unwrap(), 100);
    assert_eq!(entries[&staged].bytes, 43);
    drop(entries);
    assert_eq!(all.load(SeqCst), 4096 + 43);
    drop(files);
    assert_eq!(all.load(SeqCst), 0);
}

#[cfg(test)]
#[test]
fn outputs_written_at_once_never_take_more_than_the_shared_caps() {
    let dir = tempfile::tempdir().unwrap();
    let all: &'static AtomicU64 = Box::leak(Box::new(AtomicU64::new(0)));
    let peers: Vec<_> = ["a", "b", "c"].map(|p| std::sync::Arc::new(Files::sharing(dir.path(), p, all))).into();
    let mut writers = vec![];
    for files in &peers {
        for _ in 0..3 {
            let out = files.call("file_out_v1", serde_json::json!({"fileName":"export.zip"})).unwrap();
            let (files, out) = (files.clone(), out.as_str().unwrap().to_owned());
            writers.push(std::thread::spawn(move || {
                let mut took = 0u64;
                while files.grow(&out, 1 << 20) {
                    took += 1 << 20;
                }
                took
            }));
        }
    }
    let took: Vec<u64> = writers.into_iter().map(|w| w.join().unwrap()).collect();
    assert!(took.iter().all(|t| *t <= FILE_BYTES));
    assert!(took.chunks(3).all(|peer| peer.iter().sum::<u64>() <= PEER_BYTES));
    assert_eq!(took.iter().sum::<u64>(), ALL_BYTES);
    assert_eq!(all.load(SeqCst), ALL_BYTES);

    let ids: Vec<String> = peers[0].entries.lock().unwrap().keys().cloned().collect();
    for id in &ids {
        peers[0].settle_output(id).unwrap();
    }
    assert_eq!(
        all.load(SeqCst),
        ALL_BYTES - took[..3].iter().sum::<u64>(),
        "unwritten reservations are given back"
    );
    drop(peers);
    assert_eq!(all.load(SeqCst), 0);
}
