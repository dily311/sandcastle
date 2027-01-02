//! Library items of this app that have no SillyTavern counterpart.

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_PACK_STICKERS: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sticker {
    /// Unique in the pack. Messages write `<sticker>Pack/label</sticker>`.
    pub label: String,
    /// What it means, for the model.
    #[serde(default)]
    pub description: String,
    pub blob_sha256: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StickerPack {
    pub stickers: Vec<Sticker>,
}

/// Labels sit inside a tag and after the pack name.
pub fn sticker_label(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || "<>/\"".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sha(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn parse_sticker_pack(bytes: &[u8]) -> Result<StickerPack> {
    let pack: StickerPack = serde_json::from_slice(bytes)?;
    let mut labels = HashSet::new();
    let valid = pack.stickers.len() <= MAX_PACK_STICKERS
        && pack.stickers.iter().all(|s| {
            !s.label.is_empty()
                && s.label == sticker_label(&s.label)
                && sha(&s.blob_sha256)
                && labels.insert(s.label.to_lowercase())
        });
    valid.then_some(pack).ok_or(TavernError::Invalid)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontFormat {
    Ttf,
    Otf,
    Woff,
    Woff2,
}
impl FontFormat {
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        Some(match bytes.get(..4)? {
            [0, 1, 0, 0] | b"true" => Self::Ttf,
            b"OTTO" => Self::Otf,
            b"wOFF" => Self::Woff,
            b"wOF2" => Self::Woff2,
            _ => return None,
        })
    }
    pub fn mime(self) -> &'static str {
        match self {
            Self::Ttf => "font/ttf",
            Self::Otf => "font/otf",
            Self::Woff => "font/woff",
            Self::Woff2 => "font/woff2",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontFace {
    pub blob_sha256: String,
    pub format: FontFormat,
    /// CSS weight, 1 to 1000.
    pub weight: u16,
    pub italic: bool,
}
/// One family. The item name is the family name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Font {
    pub faces: Vec<FontFace>,
}
pub fn parse_font(bytes: &[u8]) -> Result<Font> {
    let font: Font = serde_json::from_slice(bytes)?;
    let mut styles = HashSet::new();
    let valid = !font.faces.is_empty()
        && font.faces.iter().all(|f| {
            sha(&f.blob_sha256)
                && (1..=1000).contains(&f.weight)
                && styles.insert((f.weight, f.italic))
        });
    valid.then_some(font).ok_or(TavernError::Invalid)
}

#[derive(Debug, PartialEq, Eq)]
pub struct FontInfo {
    pub family: Option<String>,
    pub weight: u16,
    pub italic: bool,
}
/// Reads the font's own tables. Compressed web fonts only offer their file name.
pub fn font_info(bytes: &[u8], file_stem: &str) -> FontInfo {
    if let Ok(face) = ttf_parser::Face::parse(bytes, 0) {
        let name = |id| {
            face.names()
                .into_iter()
                .filter(|n| n.name_id == id && n.is_unicode())
                .find_map(|n| n.to_string())
                .filter(|n| !n.trim().is_empty())
        };
        return FontInfo {
            family: name(ttf_parser::name_id::TYPOGRAPHIC_FAMILY)
                .or_else(|| name(ttf_parser::name_id::FAMILY)),
            weight: face.weight().to_number().clamp(1, 1000),
            italic: face.is_italic(),
        };
    }
    const WEIGHTS: [(&str, u16); 10] = [
        ("extralight", 200),
        ("semibold", 600),
        ("extrabold", 800),
        ("thin", 100),
        ("light", 300),
        ("regular", 400),
        ("medium", 500),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
    ];
    let (family, style) = file_stem.rsplit_once(['-', '_']).unwrap_or((file_stem, ""));
    let style = style.to_ascii_lowercase();
    let italic = style.contains("italic");
    let weight = WEIGHTS
        .iter()
        .find(|(name, _)| style.contains(name))
        .map(|(_, w)| *w);
    let known = weight.is_some() || italic;
    FontInfo {
        family: Some(if known { family } else { file_stem }.trim().to_owned())
            .filter(|n| !n.is_empty()),
        weight: weight.unwrap_or(400),
        italic,
    }
}

/// Colors a person chose, by token name, for light and for dark.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Theme {
    pub light: BTreeMap<String, String>,
    pub dark: BTreeMap<String, String>,
    /// Talks look like a messenger.
    #[serde(default)]
    pub bubbles: bool,
}
/// Only `#rrggbb` under plain names, because the page writes them into a style sheet.
pub fn parse_theme(bytes: &[u8]) -> Result<Theme> {
    let theme: Theme = serde_json::from_slice(bytes)?;
    let name = |n: &str| {
        !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_lowercase() || c == '-')
    };
    let color = |v: &str| {
        v.strip_prefix('#')
            .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let valid = theme
        .light
        .iter()
        .chain(&theme.dark)
        .all(|(n, v)| name(n) && color(v))
        && theme.light.len().max(theme.dark.len()) <= 60;
    valid.then_some(theme).ok_or(TavernError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_reject_labels_that_would_break_the_tag() {
        let pack = |labels: &[&str]| {
            let stickers = labels
                .iter()
                .map(|l| Sticker {
                    label: l.to_string(),
                    description: String::new(),
                    blob_sha256: "a".repeat(64),
                })
                .collect();
            serde_json::to_vec(&StickerPack { stickers }).unwrap()
        };
        assert!(parse_sticker_pack(&pack(&["웃음", "cry 2"])).is_ok());
        for bad in [
            vec!["a/b"],
            vec!["<x>"],
            vec![""],
            vec![" a"],
            vec!["A", "a"],
        ] {
            assert!(parse_sticker_pack(&pack(&bad)).is_err(), "{bad:?}");
        }
        assert_eq!(sticker_label(" v1/<웃음>\n"), "v1 웃음");
    }

    #[test]
    fn web_fonts_are_described_by_their_file_name() {
        let info = |name| font_info(b"wOF2", name);
        assert_eq!(
            info("Pretendard-SemiBoldItalic"),
            FontInfo {
                family: Some("Pretendard".into()),
                weight: 600,
                italic: true
            }
        );
        assert_eq!(
            info("Nanum-Gothic"),
            FontInfo {
                family: Some("Nanum-Gothic".into()),
                weight: 400,
                italic: false
            }
        );
        assert_eq!(FontFormat::detect(b"ttcf...."), None);
    }

    #[test]
    fn themes_hold_nothing_but_colors() {
        assert!(parse_theme(br##"{"light":{"bg-main":"#FFFFFF"},"dark":{}}"##).is_ok());
        assert!(
            parse_theme(br##"{"light":{},"dark":{},"bubbles":true}"##)
                .unwrap()
                .bubbles
        );
        for bad in [
            r##"{"light":{"bg-main":"red;} body{display:none"},"dark":{}}"##,
            r##"{"light":{"bg}main":"#FFFFFF"},"dark":{}}"##,
            r##"{"light":{}}"##,
        ] {
            assert!(parse_theme(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
