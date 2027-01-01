//! Reading archives made by other people: ZIP, `.charx`, and SillyTavern's user folder.
//! Entry sizes and names are untrusted, so every read is capped and nothing is unpacked to disk.

use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek, Write},
};
use zip::{read::ZipFile, write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub const MAX_ARCHIVE_ENTRIES: usize = 500_000;
pub const MAX_ARCHIVE_IMAGES: usize = 1_000;
pub const MAX_ARCHIVE_ENTRY_BYTES: u64 = MAX_IMPORT_BYTES as u64;
const MAX_LABEL_CHARS: usize = 80;
/// Images barely compress and JSON stays well below this, so more means a decompression bomb.
const MAX_RATIO: u64 = 200;

/// MIME type and extension by content. File names lie.
pub fn image_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(png::PNG) {
        Some(("image/png", "png"))
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(("image/webp", "webp"))
    } else if bytes
        .get(4..12)
        .is_some_and(|b| b == b"ftypavif" || b == b"ftypavis")
    {
        Some(("image/avif", "avif"))
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    index: usize,
    /// Never empty. Free of `..`, roots, and hidden folders.
    pub path: Vec<String>,
}
impl ArchiveEntry {
    pub fn name(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }
    pub fn stem(&self) -> &str {
        self.name()
            .rsplit_once('.')
            .map_or(self.name(), |(stem, _)| stem)
    }
    pub fn extension(&self) -> String {
        self.name()
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default()
    }
    pub fn is_image(&self) -> bool {
        matches!(
            self.extension().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif"
        )
    }
    fn joined(&self) -> String {
        self.path.join("/")
    }
}

pub struct Archive<R: Read + Seek> {
    zip: ZipArchive<R>,
    pub entries: Vec<ArchiveEntry>,
    /// Entries left out because of their size, compression ratio, or type.
    pub skipped: Vec<String>,
}

/// Archives made on Korean or Japanese Windows often store names in the system code page.
fn entry_name(raw: &[u8]) -> String {
    if let Ok(name) = std::str::from_utf8(raw) {
        return name.to_owned();
    }
    for encoding in [encoding_rs::EUC_KR, encoding_rs::SHIFT_JIS] {
        if let Some(name) = encoding.decode_without_bom_handling_and_without_replacement(raw) {
            return name.into_owned();
        }
    }
    String::from_utf8_lossy(raw).into_owned()
}

fn safe_path(name: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = name
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(|part| part.trim().to_owned())
        .collect();
    let bad = |part: &String| {
        part.is_empty() || part.starts_with('.') || part == "__MACOSX" || part.contains([':', '\0'])
    };
    (!parts.is_empty() && !name.starts_with(['/', '\\']) && !parts.iter().any(bad)).then_some(parts)
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(reader: R) -> Result<Self> {
        let mut zip = ZipArchive::new(reader).map_err(|_| TavernError::Invalid)?;
        if zip.len() > MAX_ARCHIVE_ENTRIES {
            return Err(TavernError::Limit);
        }
        let mut entries = vec![];
        let mut skipped = vec![];
        for index in 0..zip.len() {
            let file: ZipFile<'_, R> = zip.by_index_raw(index).map_err(|_| TavernError::Invalid)?;
            let Some(path) = safe_path(&entry_name(file.name_raw())) else {
                continue;
            };
            if file.is_dir() {
                continue;
            }
            let entry = ArchiveEntry { index, path };
            let bomb = file.size() > 1024 * 1024
                && file.size() / file.compressed_size().max(1) > MAX_RATIO;
            if file.is_symlink()
                || file.encrypted()
                || bomb
                || file.size() > MAX_ARCHIVE_ENTRY_BYTES
            {
                skipped.push(entry.joined());
            } else {
                entries.push(entry);
            }
        }
        Ok(Self {
            zip,
            entries,
            skipped,
        })
    }
    pub fn read(&mut self, entry: &ArchiveEntry) -> Result<Vec<u8>> {
        let file = self
            .zip
            .by_index(entry.index)
            .map_err(|_| TavernError::Invalid)?;
        let mut bytes = vec![];
        // The declared size is not trusted.
        file.take(MAX_ARCHIVE_ENTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| TavernError::Invalid)?;
        if bytes.len() as u64 > MAX_ARCHIVE_ENTRY_BYTES {
            return Err(TavernError::Limit);
        }
        Ok(bytes)
    }
    /// Images with the label each one gets: `smile`, or `v1/smile` when versions are folders.
    /// A single folder around everything is only packaging.
    pub fn labelled_images(&self) -> Result<Vec<(String, ArchiveEntry)>> {
        let images: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.is_image())
            .cloned()
            .collect();
        if images.len() > MAX_ARCHIVE_IMAGES {
            return Err(TavernError::Limit);
        }
        Ok(label_images(images))
    }
}

fn label_images(images: Vec<ArchiveEntry>) -> Vec<(String, ArchiveEntry)> {
    let folders = |e: &ArchiveEntry| e.path[..e.path.len() - 1].to_vec();
    let mut wrapper = images.first().map(folders).unwrap_or_default();
    for image in &images {
        let common = folders(image)
            .iter()
            .zip(&wrapper)
            .take_while(|(a, b)| a == b)
            .count();
        wrapper.truncate(common);
    }
    let mut taken = HashSet::new();
    images
        .into_iter()
        .map(|image| {
            let version = folders(&image).into_iter().nth(wrapper.len());
            let label = match version {
                Some(version) => format!("{version}/{}", image.stem()),
                None => image.stem().to_owned(),
            };
            (unique(&label, &mut taken), image)
        })
        .collect()
}

/// Shortens `raw` and appends ` (2)`, ` (3)`… until it is new, ignoring case.
pub fn unique(raw: &str, taken: &mut HashSet<String>) -> String {
    let clean: String = raw.trim().chars().take(MAX_LABEL_CHARS).collect();
    let base = if clean.trim().is_empty() {
        "unnamed"
    } else {
        clean.trim()
    };
    let mut name = base.to_owned();
    let mut n = 2;
    while !taken.insert(name.to_lowercase()) {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}

/// A name every file system accepts.
pub fn file_stem(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    clean.trim().trim_matches('.').trim().to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSlot {
    Avatar,
    Background,
    Expression(String),
}
#[derive(Debug)]
pub enum CharxImage {
    Entry(ArchiveEntry),
    Inline(Vec<u8>),
}
#[derive(Debug)]
pub struct Charx {
    pub card: Vec<u8>,
    pub images: Vec<(ImageSlot, CharxImage)>,
    /// Remote, non-image, or missing assets.
    pub skipped: u32,
}

impl<R: Read + Seek> Archive<R> {
    pub fn is_charx(&self) -> bool {
        self.entries.iter().any(|e| e.path == ["card.json"])
    }
    pub fn charx(&mut self) -> Result<Charx> {
        let root = self
            .entries
            .iter()
            .find(|e| e.path == ["card.json"])
            .cloned()
            .ok_or(TavernError::Invalid)?;
        let card = self.read(&root)?;
        if card.len() > MAX_CARD_JSON_BYTES {
            return Err(TavernError::Limit);
        }
        let json: Value = serde_json::from_slice(&card)?;
        let mut files: HashMap<String, ArchiveEntry> = self
            .entries
            .iter()
            .filter(|e| e.is_image())
            .map(|e| (e.joined(), e.clone()))
            .collect();
        let (mut images, mut skipped) = (vec![], 0);
        let mut found = vec![];
        for asset in json["data"]["assets"].as_array().into_iter().flatten() {
            let text = |key: &str| asset[key].as_str().unwrap_or_default().trim();
            let uri = text("uri");
            if uri.is_empty() || uri.starts_with("ccdefault") {
                continue;
            }
            // The specification itself spells it "embeded".
            let path = uri
                .strip_prefix("embeded://")
                .or(uri.strip_prefix("embedded://"));
            let image = if let Some(path) = path {
                files
                    .remove(path.trim_start_matches('/'))
                    .map(CharxImage::Entry)
            } else {
                uri.strip_prefix("data:image/")
                    .and_then(|data| data.split_once(";base64,"))
                    .and_then(|(_, data)| STANDARD.decode(data).ok())
                    .map(CharxImage::Inline)
            };
            match image {
                Some(image) => found.push((
                    text("type").to_ascii_lowercase(),
                    text("name").to_owned(),
                    image,
                )),
                None => skipped += 1,
            }
        }
        let mut rest: Vec<_> = files.into_values().collect();
        rest.sort_by_key(|e| e.index);
        for entry in rest {
            let kind = entry
                .path
                .iter()
                .rev()
                .nth(1)
                .filter(|dir| *dir != "images");
            let kind = kind
                .or(entry.path.iter().rev().nth(2))
                .cloned()
                .unwrap_or_default();
            found.push((
                kind.to_ascii_lowercase(),
                entry.stem().to_owned(),
                CharxImage::Entry(entry),
            ));
        }
        if found.len() > MAX_ARCHIVE_IMAGES {
            return Err(TavernError::Limit);
        }
        let main = |kind: &str| {
            let of_kind = |(k, _, _): &&(String, String, CharxImage)| k == kind;
            let named = found
                .iter()
                .position(|a| of_kind(&a) && a.1.eq_ignore_ascii_case("main"));
            named.or(found.iter().position(|a| of_kind(&a)))
        };
        let (avatar, background) = (main("icon"), main("background"));
        let mut taken = HashSet::new();
        for (i, (kind, name, image)) in found.into_iter().enumerate() {
            let slot = if Some(i) == avatar {
                ImageSlot::Avatar
            } else if Some(i) == background {
                ImageSlot::Background
            } else {
                // Emotions keep their name because the model picks them by it.
                let label = match kind.as_str() {
                    "emotion" | "expression" => name,
                    "icon" | "background" | "user_icon" => format!("{kind}/{name}"),
                    _ => format!("asset/{name}"),
                };
                ImageSlot::Expression(unique(&label, &mut taken))
            };
            images.push((slot, image));
        }
        Ok(Charx {
            card,
            images,
            skipped,
        })
    }
}

/// `chars/` image labels back to CCv3 asset types.
fn asset_type(label: &str) -> (&str, &str) {
    match label.split_once('/') {
        Some(("asset", name)) => ("x-risu-asset", name),
        Some((kind @ ("icon" | "background" | "user_icon"), name)) => (kind, name),
        _ => ("emotion", label),
    }
}

pub struct ArchiveWriter<W: Write + Seek>(ZipWriter<W>);
impl<W: Write + Seek> ArchiveWriter<W> {
    pub fn new(writer: W) -> Self {
        Self(ZipWriter::new(writer))
    }
    pub fn add(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        // Images are already compressed.
        let method = if image_type(bytes).is_some() {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        self.0
            .start_file(path, options)
            .map_err(|_| TavernError::Write)?;
        self.0.write_all(bytes).map_err(|_| TavernError::Write)
    }
    pub fn finish(self) -> Result<W> {
        self.0.finish().map_err(|_| TavernError::Write)
    }
    /// Writes one CCv3 card with its images. `load` is called once per image.
    pub fn add_charx<T>(
        &mut self,
        card: &Card,
        images: &[(ImageSlot, T)],
        mut load: impl FnMut(&T) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let mut assets = vec![];
        for (i, (slot, source)) in images.iter().enumerate() {
            let bytes = load(source)?;
            let (_, ext) = image_type(&bytes).ok_or(TavernError::Invalid)?;
            let (kind, name) = match slot {
                ImageSlot::Avatar => ("icon", "main"),
                ImageSlot::Background => ("background", "main"),
                ImageSlot::Expression(label) => asset_type(label),
            };
            let path = format!("assets/{kind}/images/{i}.{ext}");
            self.add(&path, &bytes)?;
            assets.push(serde_json::json!({"type":kind,"uri":format!("embeded://{path}"),"name":name,"ext":ext}));
        }
        let mut value = export_card_value(card, true)?;
        value["data"]["assets"] = Value::Array(assets);
        self.add("card.json", &serde_json::to_vec_pretty(&value)?)
    }
}

/// What a file in SillyTavern's `data/default-user` folder is.
#[derive(Debug, PartialEq, Eq)]
pub enum UserFile {
    Character,
    /// Folder name of the character, then the label.
    CharacterImage(String, String),
    /// Folder name of the character.
    Chat(String),
    Lorebook,
    Preset,
    QuickReply,
    Regex,
    Settings,
    Personas,
    PersonaAvatar,
    Background,
}
impl ArchiveEntry {
    /// The user folder may be wrapped in any number of folders.
    pub fn user_file(&self) -> Option<UserFile> {
        let n = self.path.len();
        let parent = |up: usize| n.checked_sub(up + 1).map(|i| self.path[i].as_str());
        let json = self.extension() == "json";
        match (parent(1), self.name()) {
            (_, "settings.json") => return Some(UserFile::Settings),
            (_, "personas.json") => return Some(UserFile::Personas),
            (Some("characters"), _) if json || self.extension() == "png" => {
                return Some(UserFile::Character)
            }
            (Some("worlds"), _) if json => return Some(UserFile::Lorebook),
            (Some("OpenAI Settings"), _) if json => return Some(UserFile::Preset),
            (Some("QuickReplies"), _) if json => return Some(UserFile::QuickReply),
            (Some("regex"), _) if json => return Some(UserFile::Regex),
            (Some("User Avatars"), _) if self.is_image() => return Some(UserFile::PersonaAvatar),
            _ => {}
        }
        if parent(2) == Some("chats") && self.extension() == "jsonl" {
            return Some(UserFile::Chat(parent(1)?.to_owned()));
        }
        if !self.is_image() {
            return None;
        }
        if let Some(at) = self
            .path
            .iter()
            .position(|p| p == "characters")
            .filter(|at| at + 2 < n)
        {
            let inner = &self.path[at + 2..n - 1];
            let label = inner
                .iter()
                .map(String::as_str)
                .chain([self.stem()])
                .collect::<Vec<_>>()
                .join("/");
            return Some(UserFile::CharacterImage(self.path[at + 1].clone(), label));
        }
        self.path[..n - 1]
            .iter()
            .any(|p| p == "backgrounds")
            .then_some(UserFile::Background)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Persona {
    /// File name inside `User Avatars`.
    pub avatar: String,
    pub name: String,
    pub description: String,
}
/// Reads `personas.json`, or `settings.json`, which keeps the same object under `power_user`.
pub fn parse_personas(bytes: &[u8]) -> Result<Vec<Persona>> {
    let root: Value = serde_json::from_slice(bytes)?;
    let root = root.get("power_user").unwrap_or(&root);
    let mut personas: Vec<_> = root["personas"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(avatar, name)| {
            Some(Persona {
                avatar: avatar.clone(),
                name: name
                    .as_str()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())?
                    .to_owned(),
                description: root["persona_descriptions"][avatar]["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect();
    personas.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.avatar.cmp(&b.avatar)));
    Ok(personas)
}
pub fn export_personas(personas: &[Persona]) -> Value {
    let names: serde_json::Map<_, _> = personas
        .iter()
        .map(|p| (p.avatar.clone(), p.name.clone().into()))
        .collect();
    let descriptions: serde_json::Map<_, _> = personas
        .iter()
        .map(|p| {
            (
                p.avatar.clone(),
                serde_json::json!({"description":p.description,"position":0}),
            )
        })
        .collect();
    serde_json::json!({"personas":names,"persona_descriptions":descriptions})
}
/// Global scripts of a `settings.json`.
/// The source array, without interpreting individual rules. Settings-folder import validates each rule
/// separately and retains this array as inert original metadata.
pub fn settings_regex_source(bytes: &[u8]) -> Result<Option<Value>> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(TavernError::Limit);
    }
    let root: Value = serde_json::from_slice(bytes)?;
    let scripts = &root["extension_settings"]["regex"];
    Ok(scripts
        .as_array()
        .filter(|a| !a.is_empty())
        .map(|_| scripts.clone()))
}

pub fn settings_regex(bytes: &[u8]) -> Result<Vec<RegexScript>> {
    let mut root: Value = serde_json::from_slice(bytes)?;
    let scripts = root["extension_settings"]["regex"].take();
    if scripts.as_array().is_none_or(Vec::is_empty) {
        return Ok(vec![]);
    }
    parse_regex_scripts(&serde_json::to_vec(&scripts)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    pub(crate) const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\n-pixel";

    fn zip_of(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        let mut out = zip.finish().unwrap();
        out.set_position(0);
        out
    }
    fn labels(files: &[&str]) -> Vec<String> {
        let files: Vec<_> = files.iter().map(|f| (*f, PIXEL)).collect();
        let archive = Archive::open(zip_of(&files)).unwrap();
        archive
            .labelled_images()
            .unwrap()
            .into_iter()
            .map(|(label, _)| label)
            .collect()
    }

    #[test]
    fn hostile_entries_never_surface() {
        let bomb = vec![0; 4 * 1024 * 1024];
        let archive = Archive::open(zip_of(&[
            ("../escape.png", PIXEL),
            ("a/../../escape.png", PIXEL),
            ("/abs.png", PIXEL),
            ("C:/drive.png", PIXEL),
            ("__MACOSX/._x.png", PIXEL),
            (".hidden/x.png", PIXEL),
            ("bomb.png", &bomb),
            ("ok/fine.png", PIXEL),
        ]))
        .unwrap();
        let paths: Vec<_> = archive.entries.iter().map(ArchiveEntry::joined).collect();
        assert_eq!(paths, ["ok/fine.png"]);
        assert_eq!(archive.skipped, ["bomb.png"]);
        assert!(Archive::open(Cursor::new(b"not a zip".to_vec())).is_err());
    }

    #[test]
    fn image_labels_follow_version_folders_without_the_wrapper() {
        assert_eq!(
            labels(&["pack/smile.png", "pack/cry.PNG", "pack/readme.txt"]),
            ["smile", "cry"]
        );
        assert_eq!(
            labels(&["pack/v1/smile.png", "pack/v2/smile.png", "pack/cry.png"]),
            ["v1/smile", "v2/smile", "cry"]
        );
        assert_eq!(
            labels(&["v1/a/smile.png", "v1/b/smile.png", "v2/smile.png"]),
            ["v1/smile", "v1/smile (2)", "v2/smile"]
        );
        assert_eq!(labels(&["smile.png", "smile.webp"]), ["smile", "smile (2)"]);
    }

    #[test]
    fn korean_windows_names_are_readable() {
        assert_eq!(
            entry_name(&[0xBF, 0xF4, 0xC0, 0xBD, b'.', b'p', b'n', b'g']),
            "웃음.png"
        );
        assert_eq!(entry_name("웃음.png".as_bytes()), "웃음.png");
    }

    #[test]
    fn charx_round_trips_card_and_every_image_slot() {
        let card = Card {
            name: "Yuna".into(),
            first_mes: "안녕".into(),
            ..Default::default()
        };
        let images = [
            (ImageSlot::Avatar, 1u8),
            (ImageSlot::Background, 2),
            (ImageSlot::Expression("smile".into()), 3),
            (ImageSlot::Expression("v1/cry".into()), 4),
            (ImageSlot::Expression("asset/map".into()), 5),
            (ImageSlot::Expression("icon/alt".into()), 6),
        ];
        let mut writer = ArchiveWriter::new(Cursor::new(vec![]));
        writer
            .add_charx(&card, &images, |n| Ok([PIXEL, &[*n]].concat()))
            .unwrap();
        let mut archive = Archive::open(writer.finish().unwrap()).unwrap();
        assert!(archive.is_charx());
        let charx = archive.charx().unwrap();
        assert_eq!(parse_card(&charx.card).unwrap().first_mes, "안녕");
        assert_eq!(charx.skipped, 0);
        let mut read = vec![];
        for (slot, image) in charx.images {
            let CharxImage::Entry(entry) = image else {
                panic!("inline")
            };
            read.push((slot, *archive.read(&entry).unwrap().last().unwrap()));
        }
        assert_eq!(read, images);
    }

    #[test]
    fn charx_reads_foreign_layouts() {
        let card = serde_json::json!({"spec":"chara_card_v3","data":{"name":"A","assets":[
            {"type":"icon","uri":"ccdefault:","name":"main"},
            {"type":"emotion","uri":"embedded://assets/emotion/images/joy.png","name":"joy"},
            {"type":"emotion","uri":"https://remote.test/x.png","name":"remote"},
            {"type":"background","uri":format!("data:image/png;base64,{}", STANDARD.encode(PIXEL)),"name":"night"},
        ]}});
        let mut archive = Archive::open(zip_of(&[
            ("card.json", card.to_string().as_bytes()),
            ("assets/emotion/images/joy.png", PIXEL),
            ("assets/icon/images/face.png", PIXEL),
            ("assets/other/images/undeclared.png", PIXEL),
            ("module.risum", b"x"),
        ]))
        .unwrap();
        let charx = archive.charx().unwrap();
        let slots: Vec<_> = charx.images.iter().map(|(slot, _)| slot.clone()).collect();
        assert_eq!(
            slots,
            [
                ImageSlot::Expression("joy".into()),
                ImageSlot::Background,
                ImageSlot::Avatar,
                ImageSlot::Expression("asset/undeclared".into()),
            ]
        );
        assert_eq!(charx.skipped, 1);
    }

    #[test]
    fn user_folder_files_are_recognized_below_any_wrapper() {
        let kind = |path: &str| {
            ArchiveEntry {
                index: 0,
                path: safe_path(path).unwrap(),
            }
            .user_file()
        };
        assert_eq!(
            kind("data/default-user/characters/Yuna.png"),
            Some(UserFile::Character)
        );
        assert_eq!(
            kind("characters/Yuna/v1/smile.webp"),
            Some(UserFile::CharacterImage("Yuna".into(), "v1/smile".into()))
        );
        assert_eq!(
            kind("default-user/chats/Yuna/2024.jsonl"),
            Some(UserFile::Chat("Yuna".into()))
        );
        assert_eq!(
            kind("default-user/worlds/Harbor.json"),
            Some(UserFile::Lorebook)
        );
        assert_eq!(kind("OpenAI Settings/My.json"), Some(UserFile::Preset));
        assert_eq!(kind("User Avatars/me.png"), Some(UserFile::PersonaAvatar));
        assert_eq!(kind("backgrounds/night/a.jpg"), Some(UserFile::Background));
        assert_eq!(kind("extensions/x/index.js"), None);
    }

    #[test]
    fn personas_come_from_either_file() {
        let personas = [Persona {
            avatar: "me.png".into(),
            name: "나".into(),
            description: "여행자".into(),
        }];
        let file = export_personas(&personas);
        assert_eq!(
            parse_personas(file.to_string().as_bytes()).unwrap(),
            personas
        );
        let settings =
            serde_json::json!({"power_user":file,"extension_settings":{"regex":[]}}).to_string();
        assert_eq!(parse_personas(settings.as_bytes()).unwrap(), personas);
        assert!(settings_regex(settings.as_bytes()).unwrap().is_empty());
    }
}
