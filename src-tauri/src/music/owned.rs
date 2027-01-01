//! Device-only copies of explicitly selected story BGM files.
//! Source paths never become catalog data; streamed files are opened by confined handles.
use super::*;
use sha2::{Digest, Sha256};
use sync_core::fs_confined::Directory;

pub(crate) const BGM_DIRECTORY: &str = "bgm_audio";
const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_BATCH: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 8;

pub(crate) fn open_owned_bgm(data: &Path, stored_name: &str) -> story_core::Result<File> {
    Directory::open_child_file_read(data, BGM_DIRECTORY, stored_name)
}

fn extension(name: &str) -> Result<String> {
    if name.chars().count() > 255 || !text(name, 255) || mime(name).is_none() {
        return Err(INVALID);
    }
    Ok(name.rsplit_once('.').ok_or(INVALID)?.1.to_ascii_lowercase())
}

pub(super) fn valid_stored_name(name: &str, stored: &str) -> bool {
    let Ok(ext) = extension(name) else { return false };
    let Some((hash, suffix)) = stored.rsplit_once('.') else { return false };
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && suffix == ext
}

fn supported_audio(ext: &str, bytes: &[u8]) -> bool {
    let starts = |prefix: &[u8]| bytes.starts_with(prefix);
    let sync = bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0;
    match ext {
        "wav" => bytes.len() >= 12 && (starts(b"RIFF") || starts(b"RF64")) && &bytes[8..12] == b"WAVE",
        "flac" => starts(b"fLaC"),
        "ogg" | "oga" | "opus" => starts(b"OggS"),
        "mp3" => starts(b"ID3") || sync,
        "aac" => sync,
        "m4a" => bytes.len() >= 12 && &bytes[4..8] == b"ftyp",
        "webm" => starts(&[0x1a, 0x45, 0xdf, 0xa3]),
        _ => false,
    }
}

fn prepare(name: &str, bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return Err(LIMIT);
    }
    let ext = extension(name)?;
    if !supported_audio(&ext, bytes) {
        return Err(INVALID);
    }
    Ok(format!("{:x}.{ext}", Sha256::digest(bytes)))
}

impl MusicService {
    /// Windows: read the exact handle opened by the existing confined local picker boundary.
    #[cfg(not(target_os = "android"))]
    pub fn import_bgm_files(&self, paths: Vec<String>) -> Result<Vec<MusicTrackV1>> {
        if paths.len() > MAX_FILES {
            return Err(LIMIT);
        }
        let mut input = vec![];
        let mut total = 0usize;
        for raw in paths {
            let path = Path::new(&raw);
            let name = path.file_name().and_then(|s| s.to_str()).ok_or(INVALID)?;
            extension(name)?;
            let (dir, _) = ExternalDir::open_existing_dir(&self.data_dir, path.parent().ok_or(INVALID)?, false).map_err(|e| e.code())?;
            let file = dir.open_file_read(name).map_err(|e| e.code())?;
            let len = file.metadata().map_err(|_| IO)?.len();
            if len == 0 || len > MAX_FILE as u64 || total.saturating_add(len as usize) > MAX_BATCH {
                return Err(LIMIT);
            }
            let mut bytes = Vec::new();
            file.take(len + 1).read_to_end(&mut bytes).map_err(|_| IO)?;
            if bytes.len() as u64 != len {
                return Err(IO);
            }
            total += bytes.len();
            input.push((name.to_owned(), bytes));
        }
        self.import_bgm_bytes(input)
    }

    /// Android: consume selected content-provider files with a known bounded size.
    /// No persistable grant is needed for the resulting app-owned copy.
    #[cfg(target_os = "android")]
    pub fn import_bgm_saf(&self, files: Vec<(String, String)>) -> Result<Vec<MusicTrackV1>> {
        if files.len() > MAX_FILES {
            return Err(LIMIT);
        }
        let mut input = vec![];
        let mut total = 0usize;
        for (uri, name) in files {
            extension(&name)?;
            let file = crate::android_bridge::SafFile::open(&uri).map_err(|_| IO)?;
            let len = file.length.ok_or(IO)?;
            if len == 0 || len > MAX_FILE as u64 || total.saturating_add(len as usize) > MAX_BATCH {
                return Err(LIMIT);
            }
            let bytes = file.read(0, len as usize).map_err(|_| IO)?;
            if bytes.len() != len as usize {
                return Err(IO);
            }
            total += bytes.len();
            input.push((name, bytes));
        }
        self.import_bgm_bytes(input)
    }

    fn import_bgm_bytes(&self, input: Vec<(String, Vec<u8>)>) -> Result<Vec<MusicTrackV1>> {
        if input.is_empty() {
            return Ok(vec![]);
        }
        let prepared = input
            .into_iter()
            .map(|(name, bytes)| {
                let stored = prepare(&name, &bytes)?;
                Ok((name, stored, bytes))
            })
            .collect::<Result<Vec<_>>>()?;
        self.change(|lib| {
            let mut added = vec![];
            for (name, stored_name, bytes) in prepared {
                // The content-addressed file may already exist from an earlier import or a
                // catalog-save failure. Never overwrite an unrelated or corrupted file.
                match open_owned_bgm(&self.data_dir, &stored_name) {
                    Ok(file) => {
                        let mut found = vec![];
                        file.take(MAX_FILE as u64 + 1).read_to_end(&mut found).map_err(|_| IO)?;
                        if found != bytes {
                            return Err(IO);
                        }
                    }
                    Err(story_core::StoryCoreError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                        Directory::write_child_file(&self.data_dir, BGM_DIRECTORY, &stored_name, &bytes).map_err(|e| e.code())?;
                    }
                    Err(story_core::StoryCoreError::Domain("SYNC_TARGET_NOT_FOUND")) => {
                        Directory::write_child_file(&self.data_dir, BGM_DIRECTORY, &stored_name, &bytes).map_err(|e| e.code())?;
                    }
                    Err(e) => return Err(e.code()),
                }
                if let Some(existing) = lib
                    .tracks
                    .iter_mut()
                    .find(|t| matches!(&t.source, OwnedBgm { stored_name: saved, .. } if saved == &stored_name))
                {
                    existing.available = true;
                    if !added.iter().any(|t: &MusicTrackV1| t.id == existing.id) {
                        added.push(existing.clone());
                    }
                } else {
                    let mut new = new_track(OwnedBgm { file_name: name, stored_name });
                    new.purpose = MusicPurposeV1::Bgm;
                    added.push(new.clone());
                    lib.tracks.push(new);
                }
            }
            Ok(added)
        })
    }
}
