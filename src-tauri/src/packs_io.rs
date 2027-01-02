//! Imports sticker packs and fonts as library items, so they sync, back up, and go to the trash
//! like every other item. Their files are blobs.

use std::{collections::HashSet, fs::File, io::BufReader, path::Path};

use story_core::{self as s, StoryCoreError::Domain};
use sync_core::blobs::Blob;
use tavern as t;

use crate::{ipc::*, story_store::StoryStore};

const MAX_FILES: usize = 200;
const MAX_GOOGLE_CSS_BYTES: usize = 512 * 1024;
const MAX_GOOGLE_FACES: usize = 24;

fn read(path: &Path) -> s::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = vec![];
    File::open(path)?.take(t::MAX_ARCHIVE_ENTRY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > t::MAX_ARCHIVE_ENTRY_BYTES {
        return Err(Domain("BLOB_TOO_LARGE"));
    }
    Ok(bytes)
}
fn stem(path: &Path) -> &str {
    path.file_stem().and_then(|n| n.to_str()).unwrap_or_default()
}
fn store_item(tx: &s::StoryTransaction<'_>, blobs: Vec<Blob>, item: s::LibraryInput) -> s::Result<s::LibraryItem> {
    for blob in blobs {
        blob.register(tx)?;
    }
    s::library_upsert(tx, item)
}
fn json(value: &impl serde::Serialize) -> s::Result<String> {
    serde_json::to_string(value).map_err(|_| s::INVALID)
}

pub fn import_stickers(store: &StoryStore, input: StickerPackImportInputV1) -> s::Result<(s::LibraryItem, Vec<String>)> {
    let mut found: Vec<(String, Vec<u8>)> = vec![];
    let mut skipped = vec![];
    for path in input.source_paths.iter().take(MAX_FILES).map(Path::new) {
        if t::image_type(&read_head(path)?).is_some() {
            found.push((stem(path).to_owned(), read(path)?));
            continue;
        }
        let bad = |_| Domain("TAVERN_PARSE_ERROR");
        let mut archive = t::Archive::open(BufReader::new(File::open(path)?)).map_err(bad)?;
        skipped.append(&mut archive.skipped);
        for (label, entry) in archive.labelled_images().map_err(bad)? {
            found.push((label, archive.read(&entry).map_err(bad)?));
        }
    }
    let mut stickers = vec![];
    let mut blobs = vec![];
    for (label, bytes) in found {
        let Some((mime, _)) = t::image_type(&bytes) else {
            skipped.push(label);
            continue;
        };
        let blob = Blob::stage(&store.data_dir, mime, &bytes)?;
        stickers.push((label, blob.sha256.clone()));
        blobs.push(blob);
    }
    if stickers.is_empty() {
        return Err(Domain("TAVERN_PARSE_ERROR"));
    }
    let item = tokio::runtime::Handle::current().block_on(store.db.execute_write(move |tx| {
        let current = match &input.pack_id {
            Some(id) => Some(
                s::library_list(tx, Some("sticker_pack"), false)?
                    .into_iter()
                    .find(|x| x.id == *id)
                    .ok_or(Domain("LIBRARY_ITEM_NOT_FOUND"))?,
            ),
            None => None,
        };
        let mut pack = match &current {
            Some(item) => t::parse_sticker_pack(item.data_json.as_bytes()).map_err(|_| s::INVALID)?,
            None => Default::default(),
        };
        let mut taken: HashSet<String> = pack.stickers.iter().map(|x| x.label.to_lowercase()).collect();
        for (label, blob_sha256) in stickers {
            pack.stickers.push(t::Sticker {
                label: t::unique(&t::sticker_label(&label), &mut taken),
                description: String::new(),
                blob_sha256,
            });
        }
        let data_json = json(&pack)?;
        t::parse_sticker_pack(data_json.as_bytes()).map_err(|_| Domain("STICKER_PACK_TOO_LARGE"))?;
        let item = match current {
            Some(old) => s::LibraryInput {
                id: Some(old.id),
                kind: old.kind,
                name: old.name,
                scope: old.scope,
                scope_id: old.scope_id,
                enabled: old.enabled,
                sort_order: old.sort_order,
                raw_json: Some(data_json.clone()),
                data_json,
            },
            None => s::LibraryInput {
                id: None,
                kind: "sticker_pack".into(),
                name: Some(t::sticker_label(&input.name)).filter(|n| !n.is_empty()).ok_or(s::INVALID)?,
                scope: if input.character_id.is_some() { "character" } else { "global" }.into(),
                scope_id: input.character_id,
                enabled: true,
                sort_order: 0,
                data_json,
                raw_json: None,
            },
        };
        store_item(tx, blobs, item)
    }))?;
    Ok((item, skipped))
}

fn read_head(path: &Path) -> s::Result<Vec<u8>> {
    use std::io::Read;
    let mut head = vec![];
    File::open(path)?.take(16).read_to_end(&mut head)?;
    Ok(head)
}

/// Files of one family become one item. A face with the same style replaces the old one.
pub fn import_fonts(store: &StoryStore, paths: Vec<String>) -> s::Result<Vec<s::LibraryItem>> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(s::INVALID);
    }
    // Every file is checked before anything is stored.
    let mut files = vec![];
    for path in paths.iter().map(Path::new) {
        let bytes = read(path)?;
        let format = t::FontFormat::detect(&bytes).ok_or(Domain("FONT_UNSUPPORTED"))?;
        let info = t::font_info(&bytes, stem(path));
        files.push((bytes, format, info));
    }
    store_font_files(store, files)
}

fn store_font_files(store: &StoryStore, files: Vec<(Vec<u8>, t::FontFormat, t::FontInfo)>) -> s::Result<Vec<s::LibraryItem>> {
    let mut families: Vec<(String, Vec<t::FontFace>)> = vec![];
    let mut blobs = vec![];
    for (bytes, format, info) in files {
        let blob = Blob::stage(&store.data_dir, format.mime(), &bytes)?;
        let face = t::FontFace {
            blob_sha256: blob.sha256.clone(),
            format,
            weight: info.weight,
            italic: info.italic,
        };
        blobs.push(blob);
        let family = info.family.ok_or(Domain("FONT_UNSUPPORTED"))?;
        match families.iter_mut().find(|(name, _)| *name == family) {
            Some((_, faces)) => faces.push(face),
            None => families.push((family, vec![face])),
        }
    }
    tokio::runtime::Handle::current().block_on(store.db.execute_write(move |tx| {
        let existing = s::library_list(tx, Some("font"), false)?;
        let mut blobs = Some(blobs);
        let mut items = vec![];
        for (name, faces) in families {
            let old = existing.iter().find(|x| x.name == name);
            let mut font = old.and_then(|x| t::parse_font(x.data_json.as_bytes()).ok()).unwrap_or_default();
            for face in faces {
                font.faces.retain(|f| (f.weight, f.italic) != (face.weight, face.italic));
                font.faces.push(face);
            }
            font.faces.sort_by_key(|f| (f.weight, f.italic));
            let data_json = json(&font)?;
            let item = s::LibraryInput {
                id: old.map(|x| x.id.clone()),
                kind: "font".into(),
                name,
                scope: "global".into(),
                scope_id: None,
                enabled: true,
                sort_order: 0,
                raw_json: Some(data_json.clone()),
                data_json,
            };
            items.push(store_item(tx, blobs.take().unwrap_or_default(), item)?);
        }
        Ok(items)
    }))
}

#[derive(Debug, PartialEq, Eq)]
struct GoogleFaceSpec {
    family: String,
    weight: u16,
    italic: bool,
    url: String,
}

fn extract_google_url(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(pos) = trimmed.find("https://fonts.googleapis.com/") {
        let rest = &trimmed[pos..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .unwrap_or(rest.len());
        return &rest[..end];
    }
    if let Some(pos) = trimmed.find("https://fonts.google.com/") {
        let rest = &trimmed[pos..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .unwrap_or(rest.len());
        return &rest[..end];
    }
    trimmed
}

fn normalize_google_fonts_urls(raw: &str) -> s::Result<Vec<String>> {
    let candidate = extract_google_url(raw).replace("&amp;", "&");
    let parsed = reqwest::Url::parse(&candidate).map_err(|_| Domain("FONT_UNSUPPORTED"))?;
    if parsed.scheme() != "https" || parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(Domain("FONT_UNSUPPORTED"));
    }
    match parsed.host_str() {
        Some("fonts.googleapis.com") => {
            if !matches!(parsed.path(), "/css2" | "/css") {
                return Err(Domain("FONT_UNSUPPORTED"));
            }
            if !parsed.query_pairs().any(|(k, v)| k == "family" && !v.trim().is_empty()) {
                return Err(Domain("FONT_UNSUPPORTED"));
            }
            Ok(vec![parsed.to_string()])
        }
        Some("fonts.google.com") => {
            let mut segments = parsed.path_segments().ok_or(Domain("FONT_UNSUPPORTED"))?;
            let first = segments.next().unwrap_or_default();
            let raw_name = match first {
                "specimen" => segments.next(),
                "noto" if segments.next() == Some("specimen") => segments.next(),
                _ => None,
            }
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Domain("FONT_UNSUPPORTED"))?;
            let mut with_weights = reqwest::Url::parse("https://fonts.googleapis.com/css2").map_err(|_| s::INVALID)?;
            with_weights
                .query_pairs_mut()
                .append_pair("family", &format!("{}:wght@400;500;700", raw_name.replace('+', " ")))
                .append_pair("display", "swap");
            let mut plain = reqwest::Url::parse("https://fonts.googleapis.com/css2").map_err(|_| s::INVALID)?;
            plain
                .query_pairs_mut()
                .append_pair("family", &raw_name.replace('+', " "))
                .append_pair("display", "swap");
            Ok(vec![with_weights.to_string(), plain.to_string()])
        }
        _ => Err(Domain("FONT_UNSUPPORTED")),
    }
}

fn parse_google_font_css(css: &str) -> Vec<GoogleFaceSpec> {
    let mut specs: Vec<GoogleFaceSpec> = vec![];
    let mut rest = css;
    while let Some(at) = rest.find("@font-face") {
        rest = &rest[at + "@font-face".len()..];
        let Some(open) = rest.find('{') else { break };
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else { break };
        let body = &rest[..close];
        rest = &rest[close + 1..];

        let mut family = String::new();
        let mut weight: u16 = 400;
        let mut italic = false;
        let mut url = String::new();

        for decl in body.split(';') {
            let Some((prop, val)) = decl.split_once(':') else { continue };
            let key = prop.trim().to_ascii_lowercase();
            let val = val.trim();
            match key.as_str() {
                "font-family" => {
                    family = val.trim_matches(|c| matches!(c, '\'' | '"')).trim().to_owned();
                }
                "font-style" => {
                    italic = val.eq_ignore_ascii_case("italic");
                }
                "font-weight" => {
                    if let Some(w) = val.split_whitespace().next().and_then(|s| s.parse::<u16>().ok()) {
                        weight = w.clamp(100, 1000);
                    }
                }
                "src" => {
                    if let Some(u_start) = val.find("url(") {
                        let after = &val[u_start + 4..];
                        if let Some(u_end) = after.find(')') {
                            let raw_u = after[..u_end].trim().trim_matches(|c| matches!(c, '\'' | '"'));
                            if let Ok(parsed) = reqwest::Url::parse(raw_u) {
                                if parsed.scheme() == "https" && parsed.host_str() == Some("fonts.gstatic.com") && parsed.port().is_none() {
                                    url = parsed.to_string();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if family.is_empty() || url.is_empty() {
            continue;
        }
        if specs.iter().any(|s| s.family == family && s.weight == weight && s.italic == italic) {
            continue;
        }
        specs.push(GoogleFaceSpec { family, weight, italic, url });
        if specs.len() >= MAX_GOOGLE_FACES {
            break;
        }
    }
    specs
}

async fn read_bounded(mut resp: reqwest::Response, limit: usize) -> s::Result<Vec<u8>> {
    if let Some(len) = resp.content_length() {
        if len > limit as u64 {
            return Err(Domain("BLOB_TOO_LARGE"));
        }
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| Domain("FONT_DOWNLOAD_FAILED"))? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(Domain("BLOB_TOO_LARGE"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Downloads Google Fonts font files referenced by a Google Fonts CSS or specimen URL and saves them as local font items.
pub async fn import_google_fonts(store: &StoryStore, raw_url: &str) -> s::Result<Vec<s::LibraryItem>> {
    let candidates = normalize_google_fonts_urls(raw_url)?;
    let client = reqwest::Client::builder()
        // Non-WOFF2-subsetting UA makes Google Fonts serve one full TTF per weight/style (full CJK/Korean coverage).
        .user_agent("Sandcastle/3.0")
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Domain("FONT_DOWNLOAD_FAILED"))?;

    let mut css = None;
    for candidate in candidates {
        let resp = client.get(&candidate).send().await.map_err(|_| Domain("FONT_DOWNLOAD_FAILED"))?;
        if resp.status().is_success() {
            let bytes = read_bounded(resp, MAX_GOOGLE_CSS_BYTES).await?;
            css = Some(String::from_utf8(bytes).map_err(|_| Domain("FONT_UNSUPPORTED"))?);
            break;
        }
    }
    let css = css.ok_or(Domain("FONT_DOWNLOAD_FAILED"))?;
    let specs = parse_google_font_css(&css);
    if specs.is_empty() {
        return Err(Domain("FONT_UNSUPPORTED"));
    }

    let mut downloaded = Vec::with_capacity(specs.len());
    for spec in specs {
        let resp = client.get(&spec.url).send().await.map_err(|_| Domain("FONT_DOWNLOAD_FAILED"))?;
        if !resp.status().is_success() {
            return Err(Domain("FONT_DOWNLOAD_FAILED"));
        }
        let bytes = read_bounded(resp, t::MAX_ARCHIVE_ENTRY_BYTES as usize).await?;
        let format = t::FontFormat::detect(&bytes).ok_or(Domain("FONT_UNSUPPORTED"))?;
        let mut info = t::font_info(&bytes, &spec.family);
        info.family = Some(spec.family);
        info.weight = spec.weight;
        info.italic = spec.italic;
        downloaded.push((bytes, format, info));
    }

    let store = store.clone();
    tokio::task::spawn_blocking(move || store_font_files(&store, downloaded))
        .await
        .map_err(|_| Domain("FONT_DOWNLOAD_FAILED"))?
}

/// `Pack/label — meaning` for every sticker the model may send.
pub fn sticker_lines(packs: &[(String, t::StickerPack)]) -> Vec<String> {
    packs
        .iter()
        .flat_map(|(name, pack)| {
            pack.stickers.iter().map(move |x| match x.description.trim() {
                "" => format!("{name}/{}", x.label),
                meaning => format!("{name}/{} — {meaning}", x.label),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    async fn blocking<T: Send + 'static>(store: &StoryStore, work: impl FnOnce(&StoryStore) -> T + Send + 'static) -> T {
        let store = store.clone();
        tokio::task::spawn_blocking(move || work(&store)).await.unwrap()
    }
    fn file(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let path: PathBuf = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }
    fn input(pack_id: Option<String>, source_paths: Vec<String>) -> StickerPackImportInputV1 {
        StickerPackImportInputV1 {
            pack_id,
            name: " 바다/친구 ".into(),
            character_id: None,
            source_paths,
        }
    }

    #[test]
    fn google_fonts_url_normalization_and_css_parsing_allow_only_google_hosts() {
        let css2 = normalize_google_fonts_urls("https://fonts.googleapis.com/css2?family=Gowun+Batang&display=swap").unwrap();
        assert_eq!(css2, vec!["https://fonts.googleapis.com/css2?family=Gowun+Batang&display=swap"]);

        let tag =
            normalize_google_fonts_urls(r#"<link href="https://fonts.googleapis.com/css2?family=Noto+Serif+KR&amp;display=swap" rel="stylesheet">"#).unwrap();
        assert_eq!(tag, vec!["https://fonts.googleapis.com/css2?family=Noto+Serif+KR&display=swap"]);

        let specimen = normalize_google_fonts_urls("https://fonts.google.com/specimen/Noto+Serif+KR").unwrap();
        assert_eq!(specimen.len(), 2);
        assert!(specimen[0].starts_with("https://fonts.googleapis.com/css2?family=Noto+Serif+KR"));

        assert!(normalize_google_fonts_urls("http://fonts.googleapis.com/css2?family=Inter").is_err());
        assert!(normalize_google_fonts_urls("https://example.com/css2?family=Inter").is_err());
        assert!(normalize_google_fonts_urls("https://127.0.0.1/css2?family=Inter").is_err());

        let parsed = parse_google_font_css(
            r#"
            @font-face {
              font-family: 'Gowun Batang';
              font-style: normal;
              font-weight: 400;
              src: url(https://fonts.gstatic.com/s/gowunbatang/v7/regular.ttf) format('truetype');
            }
            @font-face {
              font-family: 'Evil';
              font-style: normal;
              font-weight: 400;
              src: url(https://evil.example/font.ttf) format('truetype');
            }
            @font-face {
              font-family: 'Gowun Batang';
              font-style: italic;
              font-weight: 700;
              src: url(https://fonts.gstatic.com/s/gowunbatang/v7/bold-italic.ttf) format('truetype');
            }
            "#,
        );
        assert_eq!(
            parsed,
            vec![
                GoogleFaceSpec {
                    family: "Gowun Batang".into(),
                    weight: 400,
                    italic: false,
                    url: "https://fonts.gstatic.com/s/gowunbatang/v7/regular.ttf".into(),
                },
                GoogleFaceSpec {
                    family: "Gowun Batang".into(),
                    weight: 700,
                    italic: true,
                    url: "https://fonts.gstatic.com/s/gowunbatang/v7/bold-italic.ttf".into(),
                },
            ]
        );
    }

    #[tokio::test]
    async fn packs_grow_from_images_and_zips_and_go_through_the_trash() {
        let (data, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = StoryStore::open_file(data.path()).unwrap();
        let first = input(None, vec![file(files.path(), "웃음.png", &[PNG, b"1"].concat())]);
        let (pack, _) = blocking(&store, move |st| import_stickers(st, first)).await.unwrap();
        assert_eq!((pack.kind.as_str(), pack.name.as_str()), ("sticker_pack", "바다 친구"));

        let zip = files.path().join("more.zip");
        let mut writer = t::ArchiveWriter::new(File::create(&zip).unwrap());
        for (name, bytes) in [
            ("p/웃음.png", [PNG, b"2"].concat()),
            ("p/v2/cry.png", [PNG, b"3"].concat()),
            ("p/bad.png", b"text".to_vec()),
        ] {
            writer.add(name, &bytes).unwrap();
        }
        writer.finish().unwrap();
        let more = input(Some(pack.id.clone()), vec![zip.to_string_lossy().into_owned()]);
        let (pack, skipped) = blocking(&store, move |st| import_stickers(st, more)).await.unwrap();
        assert_eq!(skipped, ["bad"]);
        let stickers = t::parse_sticker_pack(pack.data_json.as_bytes()).unwrap();
        assert_eq!(
            sticker_lines(&[(pack.name.clone(), stickers.clone())]),
            ["바다 친구/웃음", "바다 친구/웃음 (2)", "바다 친구/v2 cry"]
        );
        assert_eq!(
            sync_core::blobs::read(data.path(), &stickers.stickers[2].blob_sha256).unwrap(),
            [PNG, b"3"].concat()
        );

        let id = pack.id.clone();
        store
            .db
            .execute_write(move |tx| {
                s::library_soft_delete(tx, &id)?;
                assert!(s::library_list(tx, Some("sticker_pack"), false)?.is_empty());
                s::restore_trash(tx, "library_item", &id)?;
                assert_eq!(s::library_list(tx, Some("sticker_pack"), false)?.len(), 1);
                Ok(())
            })
            .await
            .unwrap();
        let text = input(None, vec![file(files.path(), "a.txt", b"hello hello hello")]);
        assert!(blocking(&store, move |st| import_stickers(st, text)).await.is_err());
    }

    #[tokio::test]
    async fn font_files_gather_into_families() {
        let (data, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = StoryStore::open_file(data.path()).unwrap();
        let paths = vec![
            file(files.path(), "Sand-Regular.woff2", b"wOF2-regular"),
            file(files.path(), "Sand-Bold.woff2", b"wOF2-bold"),
            file(files.path(), "Castle.woff", b"wOFF"),
        ];
        let items = blocking(&store, move |st| import_fonts(st, paths)).await.unwrap();
        assert_eq!(items.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Sand", "Castle"]);

        // The same style again replaces the face and keeps the family's id.
        let again = vec![file(files.path(), "Sand-Bold.woff2", b"wOF2-newer")];
        let sand = blocking(&store, move |st| import_fonts(st, again)).await.unwrap().remove(0);
        assert_eq!(sand.id, items[0].id);
        let faces = t::parse_font(sand.data_json.as_bytes()).unwrap().faces;
        assert_eq!(faces.iter().map(|f| f.weight).collect::<Vec<_>>(), [400, 700]);
        assert_eq!(sync_core::blobs::read(data.path(), &faces[1].blob_sha256).unwrap(), b"wOF2-newer");

        let mixed = vec![file(files.path(), "Ok-Regular.woff2", b"wOF2"), file(files.path(), "pack.ttc", b"ttcf----")];
        assert_eq!(
            blocking(&store, move |st| import_fonts(st, mixed)).await.unwrap_err().code(),
            "FONT_UNSUPPORTED"
        );
        let fonts = store.db.execute_read(|tx| s::library_list(tx, Some("font"), true)).await.unwrap();
        assert_eq!(fonts.len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn installed_fonts_name_themselves() {
        let bytes = std::fs::read(r"C:\Windows\Fonts\arialbi.ttf").unwrap();
        let info = t::font_info(&bytes, "whatever");
        assert_eq!((info.family.as_deref(), info.weight, info.italic), (Some("Arial"), 700, true));
    }
}
