//! Device-only metadata and short-lived playback capabilities.
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use sync_core::fs_confined::ExternalDir;
use MusicSourceV1::*;

mod owned;
pub(crate) use owned::{open_owned_bgm, BGM_DIRECTORY};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicLibraryV1 {
    pub version: u32,
    pub folders: Vec<MusicFolderV1>,
    pub tracks: Vec<MusicTrackV1>,
    pub playlists: Vec<MusicPlaylistV1>,

    #[serde(default)]
    pub local_default_overrides: BTreeMap<String, String>,

    #[serde(default)]
    pub local_cue_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicFolderV1 {
    pub id: String,
    pub name: String,
    pub kind: MusicFolderKindV1,
    pub path_or_uri: String,
    pub recursive: bool,
    pub added_at_ms: String,
    pub last_scanned_at_ms: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicFolderKindV1 {
    DesktopPath,
    AndroidSafTree,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum MusicSourceV1 {
    /// Device-owned audio bytes. Only a confined content-addressed leaf is stored.
    OwnedBgm {
        file_name: String,
        stored_name: String,
    },
    LocalFile {
        parent_dir: String,
        file_name: String,
    },
    LocalFolderFile {
        folder_id: String,
        rel_segments: Vec<String>,
        file_name: String,
    },
    AndroidSafFile {
        document_uri: String,
        file_name: String,
    },
    AndroidSafFolderFile {
        folder_id: String,
        tree_uri: String,
        document_id: String,
        document_uri: String,
        file_name: String,
    },
    Youtube {
        video_id: String,
        start_seconds: Option<u32>,
        original_url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicArtV1 {
    /// A picture that stands in place of the one in the file.
    pub blob_sha256: Option<String>,
    /// What of it is seen: the place in percent, and the size in percent of the one that just fills the frame.
    pub x: u8,
    pub y: u8,
    pub zoom: u16,
}
impl MusicArtV1 {
    fn valid(&self) -> bool {
        let hash = |s: &String| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        self.blob_sha256.as_ref().is_none_or(hash) && self.x <= 100 && self.y <= 100 && (100..=300).contains(&self.zoom)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicPurposeV1 {
    #[default]
    Music,
    Bgm,
    Both,
}
impl MusicPurposeV1 {
    fn adopt_bgm(&mut self) {
        if *self == Self::Music {
            *self = Self::Both;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicTrackV1 {
    pub id: String,
    #[serde(default)]
    pub purpose: MusicPurposeV1,
    pub title: String,
    pub artist: String,
    /// None until the file was asked for it.
    #[serde(default)]
    pub album: Option<String>,
    /// How the person wants its picture. The file itself is never changed.
    #[serde(default)]
    pub art: Option<MusicArtV1>,
    pub tags: Vec<String>,
    pub source: MusicSourceV1,
    pub available: bool,
    pub added_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicPlaylistV1 {
    pub id: String,
    #[serde(default)]
    pub purpose: MusicPurposeV1,
    pub name: String,
    pub track_ids: Vec<String>,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MusicStreamFailureV1 {
    MissingFile,
    IoError,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MusicStreamTokenStatusV1 {
    Valid,
    Expired,
    MissingFile,
    IoError,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicYtBoundsV1 {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicYtOpenInputV1 {
    pub video_id: String,
    pub start_seconds: Option<u32>,
    pub autoplay: bool,
    pub volume: u8,
    pub muted: bool,
    pub loop_track: bool,
    pub play_gen: u32,
    pub bounds: MusicYtBoundsV1,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value", deny_unknown_fields)]
pub enum MusicYtActionV1 {
    Play,
    Pause,
    Stop,
    Seek(f64),
    Volume(u8),
    Mute(bool),
    Bounds(MusicYtBoundsV1),
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicYtControlInputV1 {
    pub action: MusicYtActionV1,
    pub play_gen: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "music://yt-state")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicYtStateEventV1 {
    pub play_gen: u32,
    pub ready: bool,
    pub state: i32,
    pub current_time: f64,
    pub duration: f64,
    pub error_code: Option<i32>,
    pub autoplay_blocked: bool,
}

impl MusicYtBoundsV1 {
    fn valid(&self) -> bool {
        (200..=16384).contains(&self.width) && (200..=16384).contains(&self.height) && (-16384..=16384).contains(&self.x) && (-16384..=16384).contains(&self.y)
    }
}
impl MusicYtOpenInputV1 {
    pub fn valid(&self) -> bool {
        valid_video(&self.video_id, self.start_seconds) && self.volume <= 100 && self.bounds.valid()
    }
}
impl MusicYtControlInputV1 {
    pub fn valid(&self) -> bool {
        match &self.action {
            MusicYtActionV1::Seek(s) => (0.0..=86400.0).contains(s),
            MusicYtActionV1::Volume(v) => *v <= 100,
            MusicYtActionV1::Bounds(b) => b.valid(),
            _ => true,
        }
    }
}

pub type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "VALIDATION_ERROR";
const IO: &str = "MUSIC_IO_ERROR";
const MISSING: &str = "MUSIC_NOT_FOUND";
const LIMIT: &str = "MUSIC_LIMIT";
const MAX_JSON: usize = 10 * 1024 * 1024;
const MAX_TRACKS: usize = 10_000;
const TTL: Duration = Duration::from_secs(1800);
pub const FILE_NAME: &str = "music_library.json";

fn now() -> String {
    chrono::Utc::now().timestamp_millis().to_string()
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
pub fn token() -> String {
    link_core::pairing::sha256_token_hex(&link_core::pairing::generate_random_token())
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn mime(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || name.contains(['/', '\\', ':', '\0']) {
        return None;
    }
    Some(match ext.to_ascii_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "webm" => "audio/webm",
        _ => return None,
    })
}
pub(crate) fn valid_video(id: &str, start: Option<u32>) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) && start.unwrap_or(0) <= 86400
}
pub fn external_url(id: &str, start: Option<u32>) -> Result<String> {
    if !valid_video(id, start) {
        return Err(INVALID);
    }
    Ok(format!(
        "https://www.youtube.com/watch?v={id}{}",
        start.map(|s| format!("&t={s}s")).unwrap_or_default()
    ))
}

fn seconds(s: &str) -> Option<u32> {
    let mut rest = s;
    let mut total = 0u32;
    for (unit, mul) in [('h', 3600), ('m', 60), ('s', 1)] {
        if let Some((n, tail)) = rest.split_once(unit) {
            if !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            total = total.checked_add(n.parse::<u32>().ok()?.checked_mul(mul)?)?;
            rest = tail;
        }
    }
    if rest.is_empty() && !s.is_empty() {
        Some(total)
    } else if rest == s && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

fn youtube(raw: &str) -> Result<MusicSourceV1> {
    if raw.len() > 4096 || raw.contains(['\\', '\0']) || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(INVALID);
    }
    let authority = raw.split_once("://").ok_or(INVALID)?.1.split(['/', '?', '#']).next().ok_or(INVALID)?;
    let url = tauri::Url::parse(raw).map_err(|_| INVALID)?;
    if authority.is_empty()
        || authority.contains(['@', '%'])
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(INVALID);
    }
    let host = url.host_str().ok_or(INVALID)?;
    if !matches!(
        host,
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" | "www.youtube-nocookie.com"
    ) {
        return Err(INVALID);
    }
    let parts: Vec<_> = url.path().trim_end_matches('/').split('/').collect();
    let mut video = match (host, parts.as_slice()) {
        ("youtu.be", ["", id]) => Some(id.to_string()),
        ("youtu.be", _) => return Err(INVALID),
        (_, ["", "embed" | "shorts" | "live", id]) => Some(id.to_string()),
        (_, ["", "watch"]) => None,
        _ => return Err(INVALID),
    };
    let mut start = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "v" => {
                if video.replace(value.to_string()).is_some_and(|v| v != value) {
                    return Err(INVALID);
                }
            }
            "t" | "start" => {
                let n = seconds(&value).ok_or(INVALID)?;
                if start.replace(n).is_some_and(|s| s != n) {
                    return Err(INVALID);
                }
            }
            _ => {}
        }
    }
    let video_id = video.ok_or(INVALID)?;
    if !valid_video(&video_id, start) {
        return Err(INVALID);
    }
    Ok(Youtube {
        video_id,
        start_seconds: start,
        original_url: raw.into(),
    })
}

impl MusicSourceV1 {
    fn folder(&self) -> Option<&str> {
        match self {
            LocalFolderFile { folder_id, .. } | AndroidSafFolderFile { folder_id, .. } => Some(folder_id),
            _ => None,
        }
    }
    pub fn name(&self) -> Option<&str> {
        match self {
            OwnedBgm { file_name, .. }
            | LocalFolderFile { file_name, .. }
            | AndroidSafFolderFile { file_name, .. }
            | LocalFile { file_name, .. }
            | AndroidSafFile { file_name, .. } => Some(file_name),
            _ => None,
        }
    }
    // Matched inside one folder only. SAF names and URIs may change on rename.
    fn identity(&self) -> (Vec<String>, String) {
        match self {
            LocalFolderFile { rel_segments, file_name, .. } if cfg!(windows) => {
                (rel_segments.iter().map(|s| s.to_lowercase()).collect(), file_name.to_lowercase())
            }
            LocalFolderFile { rel_segments, file_name, .. } => (rel_segments.clone(), file_name.clone()),
            AndroidSafFolderFile { document_id, .. } => (vec![], document_id.clone()),
            _ => unreachable!("only scanned tracks have a folder identity"),
        }
    }
}

fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}
fn title(s: &str) -> String {
    let name: String = s.trim().chars().filter(|c| !c.is_control()).take(120).collect();
    if name.is_empty() {
        "Audio".into()
    } else {
        name
    }
}
fn new_track(source: MusicSourceV1) -> MusicTrackV1 {
    let name = source.name().unwrap_or("Audio");
    MusicTrackV1 {
        id: id(),
        purpose: MusicPurposeV1::Music,
        title: title(name.rsplit_once('.').map_or(name, |p| p.0)),
        artist: String::new(),
        album: None,
        art: None,
        tags: vec![],
        source,
        available: true,
        added_at_ms: now(),
    }
}

impl MusicLibraryV1 {
    fn empty() -> Self {
        Self {
            version: 1,
            folders: vec![],
            tracks: vec![],
            playlists: vec![],
            local_default_overrides: BTreeMap::new(),
            local_cue_overrides: BTreeMap::new(),
        }
    }
    fn validate(&self) -> Result<()> {
        if self.tracks.len() > MAX_TRACKS {
            return Err(LIMIT);
        }
        let ids: HashSet<_> = self.tracks.iter().map(|t| &t.id).collect();
        let folders: HashMap<_, _> = self.folders.iter().map(|f| (f.id.as_str(), f)).collect();
        let valid_id = |s: &str| uuid::Uuid::parse_str(s).is_ok_and(|id| id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122);
        if self.folders.iter().any(|f| !valid_id(&f.id) || !text(&f.name, 120) || f.path_or_uri.is_empty())
            || self.playlists.iter().map(|p| &p.id).collect::<HashSet<_>>().len() != self.playlists.len()
        {
            return Err(INVALID);
        }
        if self.version != 1 || ids.len() != self.tracks.len() || folders.len() != self.folders.len() {
            return Err(INVALID);
        }
        for t in &self.tracks {
            if !valid_id(&t.id)
                || !text(&t.title, 120)
                || t.artist.chars().count() > 120
                || t.artist.chars().any(char::is_control)
                || t.album.as_ref().is_some_and(|a| a.chars().count() > 120 || a.chars().any(char::is_control))
                || t.art.as_ref().is_some_and(|a| !a.valid())
                || t.tags.len() > 16
                || t.tags.iter().any(|s| !text(s, 32))
            {
                return Err(INVALID);
            }
            if let OwnedBgm { file_name, stored_name } = &t.source {
                if !owned::valid_stored_name(file_name, stored_name) || t.purpose == MusicPurposeV1::Music {
                    return Err(INVALID);
                }
            }
            if let Youtube { original_url, .. } = &t.source {
                if youtube(original_url)? != t.source {
                    return Err(INVALID);
                }
            } else if t.source.name().and_then(mime).is_none() {
                return Err(INVALID);
            }
            if let Some(key) = t.source.folder() {
                let folder = folders.get(key).ok_or(INVALID)?;
                match &t.source {
                    LocalFolderFile { rel_segments, .. } if folder.kind == MusicFolderKindV1::DesktopPath && rel_segments.len() <= 4 => {}
                    AndroidSafFolderFile { tree_uri, .. } if folder.kind == MusicFolderKindV1::AndroidSafTree && tree_uri == &folder.path_or_uri => {}
                    _ => return Err(INVALID),
                }
            }
        }
        for p in &self.playlists {
            if !valid_id(&p.id) || !text(&p.name, 120) || p.track_ids.len() > 500 || !p.track_ids.iter().all(|id| ids.contains(id)) {
                return Err(INVALID);
            }
        }
        if self
            .local_default_overrides
            .values()
            .chain(self.local_cue_overrides.values())
            .any(|v| !ids.contains(v))
        {
            return Err(INVALID);
        }
        Ok(())
    }
    fn retain(&mut self, keep: impl Fn(&MusicTrackV1) -> bool) {
        self.tracks.retain(keep);
        let ids: HashSet<_> = self.tracks.iter().map(|t| &t.id).collect();
        for p in &mut self.playlists {
            p.track_ids.retain(|v| ids.contains(v));
        }
        self.local_default_overrides.retain(|_, v| ids.contains(v));
        self.local_cue_overrides.retain(|_, v| ids.contains(v));
    }
    #[cfg(target_os = "android")]
    fn reconcile(&self) {
        let keep: HashSet<_> = self
            .folders
            .iter()
            .filter(|f| f.kind == MusicFolderKindV1::AndroidSafTree)
            .map(|f| &f.path_or_uri)
            .chain(self.tracks.iter().filter_map(|t| match &t.source {
                AndroidSafFile { document_uri, .. } => Some(document_uri),
                AndroidSafFolderFile { tree_uri, .. } => Some(tree_uri),
                _ => None,
            }))
            .collect();
        crate::android_bridge::reconcile(&keep);
    }
}

#[derive(Clone)]
pub struct StreamSource {
    pub source: MusicSourceV1,
    pub root: Option<String>,
}
struct Capability {
    key: String,
    track: String,
    used: Instant,
    last_failure: Option<MusicStreamFailureV1>,
}
pub struct MusicService {
    pub data_dir: PathBuf,
    library: Mutex<Option<MusicLibraryV1>>,
    tokens: Mutex<VecDeque<Capability>>,
    scan_lock: Mutex<()>,
    scans: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl MusicLibraryV1 {
    pub(crate) fn protected_blobs(&self) -> std::collections::BTreeSet<String> {
        self.tracks.iter().filter_map(|track| track.art.as_ref()?.blob_sha256.clone()).collect()
    }
}

// Never assume an unreadable library has no covers.
pub(crate) fn protected_music_blobs(dir: &Path) -> io::Result<std::collections::BTreeSet<String>> {
    match File::open(dir.join(FILE_NAME)) {
        Ok(file) => Ok(serde_json::from_reader::<_, MusicLibraryV1>(file.take(MAX_JSON as u64 + 1))?.protected_blobs()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e),
    }
}

impl MusicService {
    pub fn new_unloaded(dir: &Path) -> Self {
        Self {
            data_dir: dir.to_owned(),
            library: Mutex::default(),
            tokens: Mutex::default(),
            scan_lock: Mutex::default(),
            scans: Mutex::default(),
        }
    }
    pub fn activate_after_lock(&self) -> io::Result<()> {
        let mut state = lock(&self.library);
        if state.is_some() {
            return Ok(());
        }
        let path = self.data_dir.join(FILE_NAME);
        let library = match File::open(&path) {
            Ok(file) => {
                let mut buf = Vec::new();
                file.take(MAX_JSON as u64 + 1).read_to_end(&mut buf)?;
                let parsed = (buf.len() <= MAX_JSON).then(|| serde_json::from_slice::<MusicLibraryV1>(&buf).ok()).flatten();
                match parsed.filter(|v| v.validate().is_ok()) {
                    Some(v) => v,
                    None => {
                        fs::rename(&path, self.data_dir.join("music_library.json.corrupt"))?;
                        MusicLibraryV1::empty()
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => MusicLibraryV1::empty(),
            Err(e) => return Err(e),
        };
        #[cfg(target_os = "android")]
        library.reconcile();
        *state = Some(library);
        Ok(())
    }
    pub fn reset(&self) {
        for flag in lock(&self.scans).values() {
            flag.store(true, Ordering::Release);
        }
        *lock(&self.library) = None;
        lock(&self.tokens).clear();
    }
    pub fn get(&self) -> Result<MusicLibraryV1> {
        lock(&self.library).clone().ok_or(IO)
    }
    fn persist(&self, next: &MusicLibraryV1) -> Result<()> {
        next.validate()?;
        let bytes = serde_json::to_vec(next).map_err(|_| IO)?;
        if bytes.len() > MAX_JSON {
            return Err(LIMIT);
        }
        let tmp = self.data_dir.join("music_library.json.tmp");
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(IO),
            _ => {}
        }
        let mut file = File::create_new(&tmp).map_err(|_| IO)?;
        file.write_all(&bytes).and_then(|_| file.sync_all()).map_err(|_| IO)?;
        drop(file);
        fs::rename(tmp, self.data_dir.join(FILE_NAME)).map_err(|_| IO)
    }
    fn change<T>(&self, edit: impl FnOnce(&mut MusicLibraryV1) -> Result<T>) -> Result<T> {
        let mut guard = lock(&self.library);
        let current = guard.as_mut().ok_or(IO)?;
        let mut next = current.clone();
        let result = edit(&mut next).and_then(|output| {
            self.persist(&next)?;
            let ids: HashSet<_> = next.tracks.iter().map(|t| &t.id).collect();
            lock(&self.tokens).retain(|c| ids.contains(&c.track));
            *current = next;
            Ok(output)
        });
        #[cfg(target_os = "android")]
        current.reconcile();
        result
    }
    pub fn issue(&self, track: String) -> Result<String> {
        let state = lock(&self.library);
        let t = state.as_ref().ok_or(IO)?.tracks.iter().find(|t| t.id == track).ok_or(MISSING)?;
        if t.source.name().and_then(mime).is_none() {
            return Err(INVALID);
        }
        let key = token();
        let mut tokens = lock(&self.tokens);
        if tokens.len() >= 256 {
            tokens.pop_front();
        }
        tokens.push_back(Capability {
            key: key.clone(),
            track,
            used: Instant::now(),
            last_failure: None,
        });
        Ok(key)
    }
    pub fn revoke(&self, key: &str) {
        lock(&self.tokens).retain(|t| t.key != key);
    }
    pub fn check_token(&self, key: &str) -> MusicStreamTokenStatusV1 {
        use MusicStreamTokenStatusV1::*;
        let tokens = lock(&self.tokens);
        match tokens.iter().find(|t| t.key == key && t.used.elapsed() < TTL).map(|t| t.last_failure) {
            None => Expired,
            Some(None) => Valid,
            Some(Some(MusicStreamFailureV1::MissingFile)) => MissingFile,
            Some(Some(MusicStreamFailureV1::IoError)) => IoError,
        }
    }
    fn source_of(lib: &MusicLibraryV1, track: &MusicTrackV1) -> StreamSource {
        let root = track
            .source
            .folder()
            .and_then(|folder| lib.folders.iter().find(|f| f.id == folder).map(|f| f.path_or_uri.clone()));
        StreamSource {
            source: track.source.clone(),
            root,
        }
    }
    /// Fills in what the files say of themselves, for some of the tracks that were not asked yet.
    /// A name the person gave stays.
    pub fn read_tags(&self) -> Result<MusicLibraryV1> {
        const AT_ONCE: usize = 100;
        let lib = self.get()?;
        let waiting = |t: &&MusicTrackV1| t.album.is_none() && t.available && t.source.name().is_some();
        let found: HashMap<String, crate::music_tags::Tags> = lib
            .tracks
            .iter()
            .filter(waiting)
            .take(AT_ONCE)
            .map(|t| {
                let read = crate::music_tags::tags(&self.data_dir, &Self::source_of(&lib, t));
                (t.id.clone(), read.unwrap_or_default())
            })
            .collect();
        if found.is_empty() {
            return Ok(lib);
        }
        self.change(|lib| {
            for t in &mut lib.tracks {
                let Some(said) = found.get(&t.id) else { continue };
                if !said.title.is_empty() && t.title == new_track(t.source.clone()).title {
                    t.title = said.title.clone();
                }
                if t.artist.is_empty() {
                    t.artist = said.artist.clone();
                }
                t.album.get_or_insert_with(|| said.album.clone());
            }
            Ok(lib.clone())
        })
    }
    /// The picture of the album, as large as it is shown.
    pub fn art(&self, track: &str, large: bool) -> Result<Option<Vec<u8>>> {
        let lib = self.get()?;
        let t = lib.tracks.iter().find(|t| t.id == track).ok_or(MISSING)?;
        Ok(t.source
            .name()
            .and_then(|_| crate::music_tags::art(&self.data_dir, &Self::source_of(&lib, t), large)))
    }
    pub fn stream(&self, key: &str) -> Option<StreamSource> {
        let state = lock(&self.library);
        let lib = state.as_ref()?;
        let mut tokens = lock(&self.tokens);
        let index = tokens.iter().position(|c| c.key == key)?;
        let mut entry = tokens.remove(index)?;
        if entry.used.elapsed() >= TTL {
            return None;
        }
        let track = lib.tracks.iter().find(|t| t.id == entry.track)?;
        let source = Self::source_of(lib, track);
        entry.used = Instant::now();
        tokens.push_back(entry);
        Some(source)
    }
    pub fn record(&self, key: &str, failure: Option<MusicStreamFailureV1>) {
        if let Some(entry) = lock(&self.tokens).iter_mut().find(|c| c.key == key) {
            entry.last_failure = failure;
        }
    }

    pub fn add_youtube(&self, url: String, name: Option<String>) -> Result<MusicTrackV1> {
        let source = youtube(&url)?;
        let mut track = new_track(source);
        if let Youtube { video_id, .. } = &track.source {
            track.title = name.unwrap_or_else(|| video_id.clone());
        }
        self.change(|lib| {
            lib.tracks.push(track.clone());
            Ok(track)
        })
    }
    pub fn add_local(&self, paths: Vec<String>) -> Result<Vec<MusicTrackV1>> {
        if cfg!(target_os = "android") || paths.len() > 2000 {
            return Err(INVALID);
        }
        let mut tracks = vec![];
        for raw in paths {
            let path = Path::new(&raw);
            let name = path.file_name().and_then(|s| s.to_str()).ok_or(INVALID)?;
            mime(name).ok_or(INVALID)?;
            let (dir, canonical) = ExternalDir::open_existing_dir(&self.data_dir, path.parent().ok_or(INVALID)?, false).map_err(|e| e.code())?;
            if canonical.join(name).starts_with(self.data_dir.canonicalize().map_err(|_| IO)?) {
                return Err("SYNC_UNSAFE_PATH");
            }
            dir.open_file_read(name).map_err(|e| e.code())?;
            tracks.push(new_track(LocalFile {
                parent_dir: canonical.to_str().ok_or(INVALID)?.into(),
                file_name: name.into(),
            }));
        }
        self.change(|lib| {
            lib.tracks.extend(tracks.iter().cloned());
            Ok(tracks)
        })
    }
    #[cfg(target_os = "android")]
    pub fn add_saf(&self, files: Vec<(String, String)>) -> Result<Vec<MusicTrackV1>> {
        self.change(|lib| {
            let mut tracks = vec![];
            for (document_uri, file_name) in files {
                mime(&file_name).ok_or(INVALID)?;
                crate::android_bridge::persist(&document_uri)?;
                tracks.push(new_track(AndroidSafFile { document_uri, file_name }));
            }
            lib.tracks.extend(tracks.iter().cloned());
            Ok(tracks)
        })
    }
    pub fn update_track(&self, track: &str, name: String, artist: String, album: String, tags: Vec<String>) -> Result<MusicTrackV1> {
        self.change(|lib| {
            let t = lib.tracks.iter_mut().find(|t| t.id == track).ok_or(MISSING)?;
            t.title = name;
            t.artist = artist;
            t.album = Some(album);
            t.tags = tags;
            Ok(t.clone())
        })
    }
    pub fn set_art(&self, track: &str, art: Option<MusicArtV1>) -> Result<MusicTrackV1> {
        self.change(|lib| {
            let t = lib.tracks.iter_mut().find(|t| t.id == track).ok_or(MISSING)?;
            t.art = art;
            Ok(t.clone())
        })
    }
    #[cfg(not(target_os = "android"))]
    fn reveal_path(&self, track: &str) -> Result<PathBuf> {
        let source = {
            let state = lock(&self.library);
            let lib = state.as_ref().ok_or(MISSING)?;
            let song = lib.tracks.iter().find(|t| t.id == track).ok_or(MISSING)?;
            Self::source_of(lib, song)
        };
        // Use the same confined directory traversal and leaf checks as playback.
        let (dir, name, parent) = crate::music_protocol::local_place(&self.data_dir, &source).map_err(|status| match status {
            403 => INVALID,
            404 => MISSING,
            _ => IO,
        })?;
        mime(name).ok_or(INVALID)?;
        dir.open_file_read(name).map_err(|_| MISSING)?;
        Ok(parent.join(name))
    }

    #[cfg(target_os = "android")]
    pub fn reveal_track(&self, _track: &str) -> Result<()> {
        Err("MUSIC_UNSUPPORTED")
    }

    #[cfg(not(target_os = "android"))]
    pub fn reveal_track(&self, track: &str) -> Result<()> {
        use std::process::Command;
        let path = self.reveal_path(track)?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let path = path.to_str().ok_or(INVALID)?;
            let path = path.strip_prefix(r"\\?\").unwrap_or(path);
            if !Path::new(path).is_absolute() || path.contains('"') || path.chars().any(char::is_control) {
                return Err(INVALID);
            }
            Command::new("explorer.exe").raw_arg(format!(r#"/select,"{path}""#)).spawn().map_err(|_| IO)?;
        }
        #[cfg(target_os = "macos")]
        Command::new("open").arg("-R").arg(path).spawn().map_err(|_| IO)?;
        #[cfg(not(any(windows, target_os = "macos")))]
        Command::new("xdg-open").arg(path.parent().ok_or(INVALID)?).spawn().map_err(|_| IO)?;
        Ok(())
    }

    pub fn remove_track(&self, track: &str) -> Result<()> {
        self.change(|lib| {
            lib.retain(|t| t.id != track);
            Ok(())
        })
    }
    pub fn prune(&self) -> Result<()> {
        self.change(|lib| {
            lib.retain(|t| t.available);
            Ok(())
        })
    }
    pub fn playlist(&self, key: Option<String>, name: String, track_ids: Vec<String>) -> Result<MusicPlaylistV1> {
        self.playlist_for(key, name, track_ids, MusicPurposeV1::Music)
    }
    pub fn bgm_playlist(&self, key: Option<String>, name: String, track_ids: Vec<String>) -> Result<MusicPlaylistV1> {
        self.playlist_for(key, name, track_ids, MusicPurposeV1::Bgm)
    }
    fn playlist_for(&self, key: Option<String>, name: String, track_ids: Vec<String>, purpose: MusicPurposeV1) -> Result<MusicPlaylistV1> {
        self.change(|lib| {
            if track_ids.iter().any(|id| {
                !lib.tracks.iter().any(|t| {
                    t.id == *id
                        && match purpose {
                            MusicPurposeV1::Bgm => t.purpose != MusicPurposeV1::Music,
                            _ => t.purpose != MusicPurposeV1::Bgm,
                        }
                })
            }) {
                return Err(INVALID);
            }
            let mut p = MusicPlaylistV1 {
                id: id(),
                purpose,
                name,
                track_ids,
                created_at_ms: now(),
                updated_at_ms: now(),
            };
            if let Some(key) = key {
                let old = lib.playlists.iter_mut().find(|p| p.id == key).ok_or(MISSING)?;
                if (old.purpose == MusicPurposeV1::Bgm) != (purpose == MusicPurposeV1::Bgm) {
                    return Err(INVALID);
                }
                p.id = key;
                p.purpose = old.purpose;
                p.created_at_ms = old.created_at_ms.clone();
                *old = p.clone();
            } else {
                lib.playlists.push(p.clone());
            }
            Ok(p)
        })
    }
    /// Existing references retain their IDs and files. New story references adopt legacy entries without copying.
    pub fn adopt_bgm(&self, track_ids: Vec<String>, playlist_ids: Vec<String>) -> Result<MusicLibraryV1> {
        if track_ids.len() > MAX_TRACKS || playlist_ids.len() > MAX_TRACKS {
            return Err(LIMIT);
        }
        self.change(|lib| {
            let mut ids: HashSet<String> = track_ids.into_iter().collect();
            for p in &mut lib.playlists {
                if playlist_ids.contains(&p.id) {
                    p.purpose.adopt_bgm();
                    ids.extend(p.track_ids.iter().cloned());
                }
            }
            for t in &mut lib.tracks {
                if ids.contains(&t.id) {
                    t.purpose.adopt_bgm();
                }
            }
            Ok(lib.clone())
        })
    }
    pub fn remove_playlist(&self, key: &str) -> Result<()> {
        self.change(|lib| {
            lib.playlists.retain(|p| p.id != key);
            Ok(())
        })
    }
    pub fn set_override(&self, db: &str, story: &str, label: Option<&str>, track: Option<String>) -> Result<()> {
        if !text(db, 256) || !text(story, 256) {
            return Err(INVALID);
        }
        self.change(|lib| {
            let mut key = format!("{db}\u{1f}{story}");
            let map = if let Some(raw) = label {
                if raw.chars().any(char::is_control) || raw.contains(['<', '>', '/', '\\', ':']) {
                    return Err(INVALID);
                }
                let label = raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
                if !text(&label, 48) || matches!(label.as_str(), "." | ".." | "off" | "none" | "stop") {
                    return Err(INVALID);
                }
                key.push('\u{1f}');
                key.push_str(&label);
                &mut lib.local_cue_overrides
            } else {
                &mut lib.local_default_overrides
            };
            if let Some(t) = track {
                let track = lib.tracks.iter_mut().find(|track| track.id == t).ok_or(MISSING)?;
                track.purpose.adopt_bgm();
                map.insert(key, t);
            } else {
                map.remove(&key);
            }
            Ok(())
        })
    }
    #[cfg(any(not(target_os = "android"), test))]
    pub fn add_folder(&self, path: String, recursive: bool) -> Result<MusicFolderV1> {
        if cfg!(target_os = "android") {
            return Err(INVALID);
        }
        let (_, canonical) = ExternalDir::open_existing_dir(&self.data_dir, Path::new(&path), true).map_err(|e| e.code())?;
        let name = canonical.file_name().and_then(|s| s.to_str()).unwrap_or("Music");
        self.register_folder(MusicFolderKindV1::DesktopPath, canonical.to_str().ok_or(INVALID)?.into(), name, recursive)
    }
    pub fn register_folder(&self, kind: MusicFolderKindV1, path_or_uri: String, name: &str, recursive: bool) -> Result<MusicFolderV1> {
        let folder = MusicFolderV1 {
            id: id(),
            kind,
            name: title(name),
            path_or_uri,
            recursive,
            added_at_ms: now(),
            last_scanned_at_ms: None,
        };
        self.change(|lib| {
            #[cfg(target_os = "android")]
            crate::android_bridge::persist(&folder.path_or_uri)?;
            lib.folders.push(folder.clone());
            Ok(folder)
        })
    }
    pub fn remove_folder(&self, key: &str) -> Result<()> {
        self.cancel(key);
        self.change(|lib| {
            lib.folders.retain(|f| f.id != key);
            lib.retain(|t| t.source.folder() != Some(key));
            Ok(())
        })
    }
    pub fn cancel(&self, key: &str) {
        if let Some(flag) = lock(&self.scans).get(key) {
            flag.store(true, Ordering::Release);
        }
    }
    pub fn rescan(&self, key: &str) -> Result<MusicLibraryV1> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut scans = lock(&self.scans);
            if scans.contains_key(key) {
                return Err("MUSIC_SCAN_BUSY");
            }
            scans.insert(key.into(), cancel.clone());
        }
        let result = self.scan(key, &cancel);
        lock(&self.scans).remove(key);
        result
    }
    fn scan(&self, key: &str, cancel: &AtomicBool) -> Result<MusicLibraryV1> {
        let _serial = lock(&self.scan_lock);
        check_cancel(cancel)?;
        let folder = self.get()?.folders.into_iter().find(|f| f.id == key).ok_or(MISSING)?;
        let sources = match folder.kind {
            MusicFolderKindV1::DesktopPath => {
                if cfg!(target_os = "android") {
                    return Err(INVALID);
                }
                let (dir, _) = ExternalDir::open_existing_dir(&self.data_dir, Path::new(&folder.path_or_uri), true).map_err(|e| e.code())?;
                let mut scan = Scanner {
                    folder: &folder,
                    cancel,
                    dirs: 0,
                    files: 0,
                    sources: vec![],
                };
                scan.visit(dir, &mut vec![])?;
                scan.sources
            }
            #[cfg(target_os = "android")]
            MusicFolderKindV1::AndroidSafTree => crate::android_bridge::scan(&folder, cancel)?,
            #[cfg(not(target_os = "android"))]
            MusicFolderKindV1::AndroidSafTree => return Err(INVALID),
        };
        self.change(|lib| {
            check_cancel(cancel)?;
            lib.folders.iter_mut().find(|f| f.id == key).ok_or(MISSING)?.last_scanned_at_ms = Some(now());
            let mut existing = HashMap::new();
            for (index, t) in lib.tracks.iter_mut().enumerate().filter(|(_, t)| t.source.folder() == Some(key)) {
                existing.insert(t.source.identity(), index);
                t.available = false;
            }
            for source in sources {
                check_cancel(cancel)?;
                let identity = source.identity();
                if let Some(index) = existing.get(&identity) {
                    let track = &mut lib.tracks[*index];
                    track.source = source;
                    track.available = true;
                } else {
                    existing.insert(identity, lib.tracks.len());
                    lib.tracks.push(new_track(source));
                }
            }
            Ok(lib.clone())
        })
    }
}
pub fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err("MUSIC_SCAN_CANCELLED")
    } else {
        Ok(())
    }
}
struct Scanner<'a> {
    folder: &'a MusicFolderV1,
    cancel: &'a AtomicBool,
    dirs: usize,
    files: usize,
    sources: Vec<MusicSourceV1>,
}
impl Scanner<'_> {
    fn visit(&mut self, dir: ExternalDir, segments: &mut Vec<String>) -> Result<()> {
        check_cancel(self.cancel)?;
        self.dirs += 1;
        if self.dirs > 500 {
            return Err(LIMIT);
        }
        for entry in dir.list_entries(2500).map_err(|_| LIMIT)? {
            check_cancel(self.cancel)?;
            if entry.is_dir {
                if self.folder.recursive && segments.len() < 4 {
                    let child = dir.child_existing(&entry.name).map_err(|e| e.code())?;
                    segments.push(entry.name);
                    self.visit(child, segments)?;
                    segments.pop();
                }
            } else {
                self.files += 1;
                if self.files > 2000 {
                    return Err(LIMIT);
                }
                if mime(&entry.name).is_some() {
                    self.sources.push(LocalFolderFile {
                        folder_id: self.folder.id.clone(),
                        rel_segments: segments.clone(),
                        file_name: entry.name,
                    });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::instance_lock::InstanceLock;

    #[test]
    fn youtube_viewport_accepts_signed_offsets_within_limits() {
        let mut input: MusicYtOpenInputV1 = serde_json::from_value(serde_json::json!({
            "videoId": "dQw4w9WgXcQ", "autoplay": false, "volume": 60, "muted": false, "loopTrack": false,
            "playGen": 1, "bounds": {"x": -30, "y": -20, "width": 256, "height": 200}
        }))
        .unwrap();
        for (x, y, width, height, valid) in [
            (-30, -20, 256, 200, true),
            (-16384, 16384, 200, 200, true),
            (-16385, 0, 256, 200, false),
            (0, i32::MIN, 256, 200, false),
            (16385, 0, 256, 200, false),
            (0, 0, 199, 200, false),
            (0, 0, 200, 199, false),
        ] {
            input.bounds = MusicYtBoundsV1 { x, y, width, height };
            assert_eq!(input.valid(), valid);
            let control = MusicYtControlInputV1 {
                action: MusicYtActionV1::Bounds(input.bounds.clone()),
                play_gen: 1,
            };
            assert_eq!(control.valid(), valid);
        }
    }

    fn fixture() -> (tempfile::TempDir, InstanceLock, MusicService, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let guard = InstanceLock::acquire(&data).unwrap();
        let songs = tmp.path().join("songs");
        fs::create_dir(&songs).unwrap();
        let m = MusicService::new_unloaded(&data);
        m.activate_after_lock().unwrap();
        (tmp, guard, m, songs)
    }
    #[test]
    fn legacy_music_catalog_defaults_to_personal_without_changing_ids() {
        let (_tmp, _guard, m, songs) = fixture();
        fs::write(songs.join("song.mp3"), b"music").unwrap();
        let t = m.add_local(vec![songs.join("song.mp3").display().to_string()]).unwrap().remove(0);
        let p = m.playlist(None, "personal".into(), vec![t.id.clone()]).unwrap();
        let mut legacy = serde_json::to_value(m.get().unwrap()).unwrap();
        legacy["tracks"][0].as_object_mut().unwrap().remove("purpose");
        legacy["playlists"][0].as_object_mut().unwrap().remove("purpose");
        let restored: MusicLibraryV1 = serde_json::from_value(legacy).unwrap();
        let value = serde_json::to_value(restored).unwrap();
        assert_eq!(value["tracks"][0]["id"], t.id);
        assert_eq!(value["playlists"][0]["id"], p.id);
        assert_eq!(value["tracks"][0]["purpose"], "music");
        assert_eq!(value["playlists"][0]["purpose"], "music");
    }

    #[test]
    fn bgm_copy_is_owned_deduplicated_and_keeps_legacy_tracks() {
        let (_tmp, _guard, m, songs) = fixture();
        // Synthetic PCM silence, not a song.
        let bytes = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x02\0\0\0\x80\x80".to_vec();
        let path = songs.join("quiet.wav");
        fs::write(&path, &bytes).unwrap();
        let original = m.add_local(vec![path.display().to_string()]).unwrap().remove(0);
        let existing = m.playlist(None, "personal".into(), vec![original.id.clone()]).unwrap();
        let first = m.import_bgm_files(vec![path.display().to_string()]).unwrap().remove(0);
        let second = m.import_bgm_files(vec![path.display().to_string()]).unwrap().remove(0);
        assert_eq!(first.id, second.id);
        assert_ne!(first.id, original.id);
        assert_eq!(first.purpose, MusicPurposeV1::Bgm);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let OwnedBgm { stored_name, .. } = &first.source else { panic!("not copied") };
        assert_eq!(fs::read(m.data_dir.join(owned::BGM_DIRECTORY).join(stored_name)).unwrap(), bytes);
        // User may move/delete the source without making the owned copy disappear.
        fs::remove_file(&path).unwrap();
        let mut read = vec![];
        open_owned_bgm(&m.data_dir, stored_name).unwrap().read_to_end(&mut read).unwrap();
        assert_eq!(read, bytes);
        assert!(m.stream(&m.issue(first.id.clone()).unwrap()).is_some());
        assert!(m.import_bgm_files(vec![]).unwrap().is_empty());
        let lib = m.adopt_bgm(vec!["missing".into()], vec![existing.id.clone()]).unwrap();
        assert_eq!(lib.tracks.iter().find(|t| t.id == original.id).unwrap().purpose, MusicPurposeV1::Both);
        assert_eq!(lib.playlists[0].purpose, MusicPurposeV1::Both);
        assert_eq!(lib.playlists[0].track_ids, vec![original.id]);
        assert!(m.bgm_playlist(None, "bgm".into(), vec![first.id.clone()]).is_ok());
        assert!(m.playlist(None, "not personal".into(), vec![first.id]).is_err());
        let bad = songs.join("not-audio.wav");
        fs::write(&bad, b"not audio").unwrap();
        let count = m.get().unwrap().tracks.len();
        assert!(m.import_bgm_files(vec![bad.display().to_string()]).is_err());
        assert_eq!(m.get().unwrap().tracks.len(), count);
    }

    #[test]
    fn exact_video_origins_ids_and_times() {
        for url in [
            "https://www.youtube.com/watch?v=aB0_123-456&t=1m30s",
            "https://youtu.be/aB0_123-456?t=90",
            "https://music.youtube.com/watch?v=aB0_123-456&start=90",
            "https://www.youtube-nocookie.com/embed/aB0_123-456?start=90",
            "https://m.youtube.com/shorts/aB0_123-456?t=90s",
        ] {
            assert!(matches!(youtube(url), Ok(Youtube { start_seconds: Some(90), .. })));
        }
        for url in [
            "http://youtu.be/aB0_123-456",
            "https://youtube.com.evil/watch?v=aB0_123-456",
            "https://@youtu.be/aB0_123-456",
            "https://user:pass@youtu.be/aB0_123-456",
            "https://youtu.be:1234/aB0_123-456",
            "https://youtu.be/aB0_123-456?v=12345678901",
            "https://youtube.com/watch?v=aB0_123-456&v=12345678901",
            "https://youtu.be/aB0_123-456?t=86401",
            "https://youtu.be/aB0_123-456?t=1.5",
            "https://youtu.be/short",
            "https://youtu.be/1234567890!",
            "https://youtu.be/12345678901?t=4294967295h",
        ] {
            assert!(youtube(url).is_err(), "{url}");
        }
        assert_eq!(
            external_url("aB0_123-456", Some(86400)).unwrap(),
            "https://www.youtube.com/watch?v=aB0_123-456&t=86400s"
        );
        assert!(external_url("aB0_123-456&", None).is_err());
    }
    #[test]
    fn allowlist_only() {
        for ext in ["mp3", "OGG", "oga", "opus", "wav", "flac", "m4a", "aac", "webm"] {
            assert!(mime(&format!("x.{ext}")).unwrap().starts_with("audio/"));
        }
        for name in ["x.mp4", "x.mp3.exe", "x:ads.wav", "../x.wav", "x.wav."] {
            assert!(mime(name).is_none());
        }
    }
    #[test]
    fn activation_recovery_and_rollback() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let path = data.join(FILE_NAME);
        fs::write(&path, b"{bad").unwrap();
        let m = MusicService::new_unloaded(data);
        assert!(m.get().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{bad");
        let _guard = InstanceLock::acquire(data).unwrap();
        m.activate_after_lock().unwrap();
        assert_eq!(fs::read(data.join("music_library.json.corrupt")).unwrap(), b"{bad");
        let t = m.add_youtube("https://youtu.be/12345678901".into(), None).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(
            m.change(|l| {
                l.local_default_overrides.insert("x".repeat(MAX_JSON), t.id.clone());
                Ok(())
            }),
            Err(LIMIT)
        );
        assert!(m.get().unwrap().local_default_overrides.is_empty());
        let temp = data.join("music_library.json.tmp");
        assert!(!temp.exists());
        fs::create_dir(temp).unwrap();
        assert!(m.remove_track(&t.id).is_err());
        assert_eq!(before, fs::read(path).unwrap());
        let next = MusicService::new_unloaded(data);
        next.activate_after_lock().unwrap();
        assert_eq!(next.get().unwrap().tracks[0].id, t.id);
    }
    #[test]
    #[cfg(not(target_os = "android"))]
    fn reveal_resolves_only_existing_local_tracks() {
        let (_tmp, _guard, m, songs) = fixture();
        fs::create_dir(songs.join("앨범")).unwrap();
        let path = songs.join("앨범/one, two.mp3");
        fs::write(&path, b"music").unwrap();
        let raw = path.display().to_string();
        let direct = m.add_local(vec![raw.clone()]).unwrap().remove(0);
        let folder = m.add_folder(songs.display().to_string(), true).unwrap();
        let scanned = m
            .rescan(&folder.id)
            .unwrap()
            .tracks
            .into_iter()
            .find(|t| matches!(t.source, LocalFolderFile { .. }))
            .unwrap();
        for track in [&direct, &scanned] {
            assert_eq!(m.reveal_path(&track.id).unwrap(), path.canonicalize().unwrap());
        }
        assert_eq!(m.reveal_path(&raw).unwrap_err(), MISSING);
        let youtube = m.add_youtube("https://youtu.be/abcdefghijk".into(), None).unwrap();
        assert_eq!(m.reveal_path(&youtube.id).unwrap_err(), INVALID);
        fs::remove_file(&path).unwrap();
        assert_eq!(m.reveal_path(&direct.id).unwrap_err(), MISSING);
    }
    #[test]
    fn recursive_identity_cancellation_missing_and_revocation() {
        let (_tmp, _guard, m, songs) = fixture();
        fs::create_dir_all(songs.join("a/b/c/d/e")).unwrap();
        for name in ["song.mp3", "a/song.mp3", "a/b/c/d/song.mp3", "a/b/c/d/e/skip.mp3", "skip.txt"] {
            fs::write(songs.join(name), b"music").unwrap();
        }
        let f = m.add_folder(songs.display().to_string(), true).unwrap();
        let first = m.rescan(&f.id).unwrap();
        assert_eq!(first.tracks.len(), 3);
        let t = first
            .tracks
            .iter()
            .find(|t| matches!(&t.source,LocalFolderFile{rel_segments,..} if rel_segments.is_empty()))
            .unwrap();
        m.update_track(&t.id, "custom".into(), "artist".into(), "album".into(), vec!["tag".into()])
            .unwrap();
        let key = m.issue(t.id.clone()).unwrap();
        fs::remove_file(songs.join("song.mp3")).unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        lock(&m.scans).insert(f.id.clone(), flag.clone());
        m.cancel(&f.id);
        assert_eq!(m.scan(&f.id, &flag).unwrap_err(), "MUSIC_SCAN_CANCELLED");
        lock(&m.scans).clear();
        assert!(m.get().unwrap().tracks.iter().all(|t| t.available));
        assert!(m.rescan(&f.id).unwrap().tracks.iter().any(|v| v.id == t.id && !v.available));
        fs::write(songs.join(if cfg!(windows) { "SONG.mp3" } else { "song.mp3" }), b"new").unwrap();
        let again = m.rescan(&f.id).unwrap();
        let found = again.tracks.iter().find(|v| v.id == t.id).unwrap();
        assert!(found.available && found.title == "custom" && found.artist == "artist" && found.album.as_deref() == Some("album") && found.tags == ["tag"]);
        m.remove_folder(&f.id).unwrap();
        assert!(m.stream(&key).is_none());
        assert!(songs.join("a/song.mp3").exists());
    }
    #[test]
    fn names_and_albums_come_from_the_files_and_what_the_person_wrote_stays() {
        let (_tmp, _guard, m, songs) = fixture();
        for name in ["one.mp3", "two.mp3"] {
            fs::write(songs.join(name), crate::music_tags::tests::song(None)).unwrap();
        }
        fs::write(songs.join("three.mp3"), b"no tags").unwrap();
        image::RgbImage::new(4, 4).save(songs.join("cover.png")).unwrap();
        let folder = m.add_folder(songs.display().to_string(), true).unwrap();
        let track = |name: &str| m.get().unwrap().tracks.into_iter().find(|t| t.source.name() == Some(name)).unwrap();
        m.rescan(&folder.id).unwrap();
        assert!(track("one.mp3").album.is_none());
        m.update_track(&track("two.mp3").id, "mine".into(), "".into(), "".into(), vec![]).unwrap();
        m.read_tags().unwrap();
        let (one, two, three) = (track("one.mp3"), track("two.mp3"), track("three.mp3"));
        assert_eq!(
            (one.title.as_str(), one.artist.as_str(), one.album.as_deref()),
            ("젖은 봉투", "연안 악단", Some("비 오는 밤"))
        );
        assert_eq!((two.title.as_str(), two.album.as_deref()), ("mine", Some("")));
        assert_eq!((three.title.as_str(), three.album.as_deref()), ("three", Some("")));
        // A picture that only lies in the same folder may be of another album.
        assert!(m.art(&one.id, false).unwrap().is_none());
        assert_eq!(m.art("missing", true).unwrap_err(), "MUSIC_NOT_FOUND");
        let look = |x, zoom| MusicArtV1 {
            blob_sha256: Some("a".repeat(64)),
            x,
            y: 50,
            zoom,
        };
        assert_eq!(m.set_art(&one.id, Some(look(20, 150))).unwrap().art, Some(look(20, 150)));
        assert!(m.set_art(&one.id, Some(look(101, 150))).is_err() && m.set_art(&one.id, Some(look(0, 99))).is_err());
        // It outlives a new look into the folder.
        m.rescan(&folder.id).unwrap();
        assert_eq!(track("one.mp3").art, Some(look(20, 150)));
        assert!(m.set_art(&one.id, None).unwrap().art.is_none());
    }
    #[test]
    fn limits_are_transactional() {
        let (_tmp, _guard, m, songs) = fixture();
        fs::write(songs.join("song.wav"), b"x").unwrap();
        let f = m.add_folder(songs.display().to_string(), true).unwrap();
        let cancel = AtomicBool::new(false);
        let mut scan = Scanner {
            folder: &f,
            cancel: &cancel,
            dirs: 500,
            files: 0,
            sources: vec![],
        };
        let dir = || ExternalDir::open_existing_dir(&m.data_dir, &songs, true).unwrap().0;
        assert_eq!(scan.visit(dir(), &mut vec![]), Err(LIMIT));
        scan.dirs = 0;
        scan.files = 2000;
        assert_eq!(scan.visit(dir(), &mut vec![]), Err(LIMIT));
        let track = m.rescan(&f.id).unwrap().tracks.remove(0);
        assert_eq!(
            m.change(|l| {
                l.tracks.resize(10001, track);
                Ok(())
            }),
            Err(LIMIT)
        );
        assert_eq!(m.get().unwrap().tracks.len(), 1);
    }
    #[test]
    fn sliding_lru_and_scoped_relinks() {
        use MusicStreamTokenStatusV1::*;
        let (_tmp, _guard, m, songs) = fixture();
        let path = songs.join("x.flac");
        fs::write(&path, b"x").unwrap();
        let track = m.add_local(vec![path.display().to_string()]).unwrap().remove(0).id;
        let issue = || m.issue(track.clone()).unwrap();
        let first = issue();
        let second = issue();
        for _ in 2..256 {
            issue();
        }
        lock(&m.tokens).front_mut().unwrap().used -= TTL - Duration::from_secs(5);
        assert!(m.stream(&first).is_some());
        assert!(lock(&m.tokens).back().unwrap().used.elapsed() < Duration::from_secs(5));
        let last = issue();
        assert_eq!(m.check_token(&second), Expired);
        assert_eq!(m.check_token(&first), Valid);
        lock(&m.tokens).back_mut().unwrap().used -= TTL;
        assert!(m.stream(&last).is_none());
        m.revoke(&first);
        assert_eq!(m.check_token(&first), Expired);
        for db in ["db1", "db2"] {
            m.set_override(db, "story", Some(" Rain  Storm "), Some(track.clone())).unwrap();
        }
        let lib = m.get().unwrap();
        assert_eq!(lib.local_cue_overrides.len(), 2);
        assert_eq!(lib.local_cue_overrides["db1\u{1f}story\u{1f}rain storm"], track);
        let key = issue();
        m.remove_track(&track).unwrap();
        assert_eq!(m.check_token(&key), Expired);
        assert!(m.get().unwrap().local_cue_overrides.is_empty());
        let another = m.add_local(vec![path.display().to_string()]).unwrap().remove(0);
        let key = m.issue(another.id).unwrap();
        m.reset();
        assert_eq!(m.check_token(&key), Expired);
    }
}
