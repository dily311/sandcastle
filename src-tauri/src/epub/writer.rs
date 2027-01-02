//! EPUB 3.3 written as a stream: the uncompressed mimetype first, then each
//! chapter as it is made, each picture once, and the package documents last.
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, Write},
};

use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::ipc::epub_contract::EpubBlockV1;

pub(crate) const MIMETYPE: &str = "application/epub+zip";
const CSS: &str = "body { font-family: serif; line-height: 1.6; margin: 0 5%; }
h1 { font-size: 1.4em; margin: 2em 0 1em; text-align: center; }
p { margin: 0 0 0.8em; text-indent: 0; }
p.dialogue .speaker { font-weight: bold; margin-right: 0.4em; }
figure { margin: 1.2em 0; text-align: center; }
figure img { max-width: 100%; height: auto; }
";

pub(crate) struct BookMeta {
    pub identifier: String,
    pub title: String,
    pub author: String,
    pub language: String,
    /// `YYYY-MM-DDThh:mm:ssZ`
    pub modified: String,
}

pub(crate) struct Picture {
    pub href: String,
    pub alt: String,
}

pub(crate) struct EpubStreamWriter<W: Write + Seek> {
    zip: ZipWriter<W>,
    meta: BookMeta,
    chapters: Vec<(String, String)>,
    images: Vec<(String, &'static str, bool)>,
    written: HashSet<String>,
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if super::sanitize::xml_char(c) => out.push(c),
            _ => {}
        }
    }
    out
}

pub(crate) fn image_name(sha: &str, mime: &str) -> String {
    format!("img-{sha}.{}", if mime == "image/png" { "png" } else { "jpg" })
}

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}
fn deflated() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}
fn zip_error(e: zip::result::ZipError) -> io::Error {
    io::Error::other(e)
}

fn page_head(out: &mut String, language: &str, title: &str, css: &str) {
    let lang = escape(language);
    out.push_str(&format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head>\n<meta charset=\"UTF-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"{css}\"/>\n</head>\n",
        escape(title)
    ));
}

impl<W: Write + Seek> EpubStreamWriter<W> {
    pub(crate) fn new(inner: W, meta: BookMeta) -> io::Result<Self> {
        let mut zip = ZipWriter::new(inner);
        zip.start_file("mimetype", stored()).map_err(zip_error)?;
        zip.write_all(MIMETYPE.as_bytes())?;
        Ok(Self {
            zip,
            meta,
            chapters: vec![],
            images: vec![],
            written: HashSet::new(),
        })
    }

    /// One chapter page. `pictures` resolves a placement, or skips it.
    pub(crate) fn chapter<'a>(&mut self, title: &str, entries: impl Iterator<Item = (&'a [EpubBlockV1], Vec<Picture>)>) -> io::Result<()> {
        let name = format!("chapter-{:04}.xhtml", self.chapters.len() + 1);
        let mut page = String::new();
        page_head(&mut page, &self.meta.language, title, "../styles/book.css");
        page.push_str(&format!("<body>\n<section epub:type=\"chapter\">\n<h1>{}</h1>\n", escape(title)));
        self.zip.start_file(format!("OEBPS/text/{name}"), deflated()).map_err(zip_error)?;
        self.zip.write_all(page.as_bytes())?;
        for (blocks, pictures) in entries {
            page.clear();
            for block in blocks {
                match block {
                    EpubBlockV1::Narration { paragraphs } => {
                        for p in paragraphs {
                            page.push_str(&format!("<p>{}</p>\n", escape(p)));
                        }
                    }
                    EpubBlockV1::Dialogue { speaker, paragraphs } => {
                        for p in paragraphs {
                            page.push_str(&format!(
                                "<p class=\"dialogue\"><span class=\"speaker\">{}</span>{}</p>\n",
                                escape(speaker),
                                escape(p)
                            ));
                        }
                    }
                }
            }
            for picture in pictures {
                page.push_str(&format!(
                    "<figure><img src=\"../images/{}\" alt=\"{}\"/></figure>\n",
                    escape(&picture.href),
                    escape(&picture.alt)
                ));
            }
            self.zip.write_all(page.as_bytes())?;
        }
        self.zip.write_all(b"</section>\n</body>\n</html>\n")?;
        self.chapters.push((name, title.to_owned()));
        Ok(())
    }

    /// Written once per picture, however often it is placed.
    pub(crate) fn image(&mut self, sha: &str, mime: &'static str, bytes: &[u8], cover: bool) -> io::Result<()> {
        let name = image_name(sha, mime);
        if !self.written.insert(name.clone()) {
            return Ok(());
        }
        self.zip.start_file(format!("OEBPS/images/{name}"), stored()).map_err(zip_error)?;
        self.zip.write_all(bytes)?;
        self.images.push((name, mime, cover));
        Ok(())
    }

    pub(crate) fn finish(mut self) -> io::Result<W> {
        let m = &self.meta;
        let toc = if m.language == "ko" { "목차" } else { "Contents" };
        let mut nav = String::new();
        page_head(&mut nav, &m.language, toc, "styles/book.css");
        nav.push_str(&format!("<body>\n<nav epub:type=\"toc\" id=\"toc\">\n<h1>{toc}</h1>\n<ol>\n"));
        for (name, title) in &self.chapters {
            nav.push_str(&format!("<li><a href=\"text/{name}\">{}</a></li>\n", escape(title)));
        }
        nav.push_str("</ol>\n</nav>\n</body>\n</html>\n");
        self.zip.start_file("OEBPS/nav.xhtml", deflated()).map_err(zip_error)?;
        self.zip.write_all(nav.as_bytes())?;
        self.zip.start_file("OEBPS/styles/book.css", deflated()).map_err(zip_error)?;
        self.zip.write_all(CSS.as_bytes())?;

        let mut opf = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\" xml:lang=\"{lang}\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"bookid\">{id}</dc:identifier>\n<dc:title>{title}</dc:title>\n",
            lang = escape(&m.language),
            id = escape(&m.identifier),
            title = escape(&m.title),
        );
        if !m.author.is_empty() {
            opf.push_str(&format!("<dc:creator>{}</dc:creator>\n", escape(&m.author)));
        }
        opf.push_str(&format!(
            "<dc:language>{}</dc:language>\n<meta property=\"dcterms:modified\">{}</meta>\n</metadata>\n<manifest>\n",
            escape(&m.language),
            escape(&m.modified)
        ));
        opf.push_str("<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
        opf.push_str("<item id=\"css\" href=\"styles/book.css\" media-type=\"text/css\"/>\n");
        for (name, _) in &self.chapters {
            let id = name.trim_end_matches(".xhtml");
            opf.push_str(&format!("<item id=\"{id}\" href=\"text/{name}\" media-type=\"application/xhtml+xml\"/>\n"));
        }
        for (name, mime, cover) in &self.images {
            let id = name.rsplit_once('.').map_or(name.as_str(), |(id, _)| id);
            let props = if *cover { " properties=\"cover-image\"" } else { "" };
            opf.push_str(&format!("<item id=\"{id}\" href=\"images/{name}\" media-type=\"{mime}\"{props}/>\n"));
        }
        opf.push_str("</manifest>\n<spine>\n");
        for (name, _) in &self.chapters {
            opf.push_str(&format!("<itemref idref=\"{}\"/>\n", name.trim_end_matches(".xhtml")));
        }
        opf.push_str("</spine>\n</package>\n");
        self.zip.start_file("OEBPS/package.opf", deflated()).map_err(zip_error)?;
        self.zip.write_all(opf.as_bytes())?;
        self.zip.start_file("META-INF/container.xml", deflated()).map_err(zip_error)?;
        self.zip.write_all(
            b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n<rootfiles>\n<rootfile full-path=\"OEBPS/package.opf\" media-type=\"application/oebps-package+xml\"/>\n</rootfiles>\n</container>\n",
        )?;
        let mut inner = self.zip.finish().map_err(zip_error)?;
        inner.flush()?;
        Ok(inner)
    }
}

fn attributes<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let pattern = format!(" {name}=\"");
    text.match_indices(&pattern)
        .filter_map(|(at, _)| {
            let rest = &text[at + pattern.len()..];
            rest.find('"').map(|end| &rest[..end])
        })
        .collect()
}

fn resolve(base: &str, href: &str) -> Option<String> {
    if href.contains(':') || href.starts_with('/') || href.starts_with('#') {
        return None;
    }
    let href = href.split('#').next()?;
    let mut parts: Vec<&str> = base.rsplit_once('/').map_or(vec![], |(dir, _)| dir.split('/').collect());
    for part in href.split('/') {
        match part {
            ".." => {
                parts.pop()?;
            }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Reads a finished book on its own terms, sharing nothing with the writer.
pub(crate) fn verify_epub_structure<R: Read + Seek>(mut reader: R) -> Result<(), String> {
    let mut head = [0u8; 58];
    reader.rewind().map_err(|e| e.to_string())?;
    reader.read_exact(&mut head).map_err(|_| "TOO_SHORT")?;
    let u16_at = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if head[..4] != *b"PK\x03\x04"
        || u16_at(8) != 0
        || u16_at(26) != 8
        || u16_at(28) != 0
        || u32_at(18) != 20
        || u32_at(22) != 20
        || &head[30..38] != b"mimetype"
        || &head[38..58] != MIMETYPE.as_bytes()
    {
        return Err("MIMETYPE_NOT_FIRST_STORED".into());
    }
    let mut zip = ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let mut names = HashSet::new();
    let mut texts: HashMap<String, String> = HashMap::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_owned();
        if i == 0 && (name != "mimetype" || file.compression() != CompressionMethod::Stored || file.extra_data().is_some_and(|x| !x.is_empty())) {
            return Err("MIMETYPE_NOT_FIRST_STORED".into());
        }
        if name.contains(':') || name.contains("..") || name.starts_with('/') || name.contains('\\') || !names.insert(name.clone()) {
            return Err(format!("BAD_PATH {name}"));
        }
        if name.ends_with(".xhtml") || name.ends_with(".opf") || name.ends_with(".xml") || name.ends_with(".css") {
            let mut text = String::new();
            file.read_to_string(&mut text).map_err(|e| e.to_string())?;
            if !text.chars().all(super::sanitize::xml_char) {
                return Err(format!("CONTROL_CHAR {name}"));
            }
            let lower = text.to_ascii_lowercase();
            if lower.as_bytes().windows(3).any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && w[2] == b'\\')
                || [
                    "file:",
                    "content://",
                    "/storage/emulated/",
                    "/data/user/",
                    "/data/data/",
                    "/sdcard/",
                    "\\\\",
                    "<script",
                ]
                .iter()
                .any(|m| lower.contains(m))
            {
                return Err(format!("LOCAL_PATH {name}"));
            }
            texts.insert(name, text);
        }
    }
    let container = texts.get("META-INF/container.xml").ok_or("NO_CONTAINER")?;
    if !container.contains("full-path=\"OEBPS/package.opf\"") {
        return Err("BAD_CONTAINER".into());
    }
    let opf = texts.get("OEBPS/package.opf").ok_or("NO_PACKAGE")?;
    if !texts.contains_key("OEBPS/nav.xhtml") {
        return Err("NO_NAV".into());
    }
    let mut ids = HashSet::new();
    let mut pages = HashSet::new();
    let mut manifest = HashSet::new();
    for item in opf.split("<item ").skip(1) {
        let item = item.split("/>").next().unwrap_or_default();
        let item = format!(" {item}");
        let (Some(id), Some(href)) = (attributes(&item, "id").first().copied(), attributes(&item, "href").first().copied()) else {
            return Err("BAD_ITEM".into());
        };
        if !ids.insert(id.to_owned()) {
            return Err(format!("DUPLICATE_ID {id}"));
        }
        let path = resolve("OEBPS/package.opf", href).ok_or("BAD_HREF")?;
        if !names.contains(&path) {
            return Err(format!("MISSING {path}"));
        }
        if path.starts_with("OEBPS/text/") && path.ends_with(".xhtml") {
            pages.insert(id.to_owned());
        }
        if !manifest.insert(path) {
            return Err("DUPLICATE_HREF".into());
        }
    }
    let spine = attributes(opf, "idref");
    if spine.is_empty() || spine.iter().any(|id| !pages.contains(*id)) {
        return Err("BAD_SPINE".into());
    }
    for (name, text) in texts.iter().filter(|(n, _)| n.ends_with(".xhtml")) {
        if !manifest.contains(name) {
            return Err(format!("UNLISTED {name}"));
        }
        for href in attributes(text, "href").into_iter().chain(attributes(text, "src")) {
            let path = resolve(name, href).ok_or_else(|| format!("EXTERNAL_REF {href}"))?;
            if !manifest.contains(&path) {
                return Err(format!("DANGLING {href}"));
            }
        }
    }
    Ok(())
}
