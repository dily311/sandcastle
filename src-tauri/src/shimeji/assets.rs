use super::{fail, Result};
use crate::{
    ipc::{self, ShimejiAssetInfoV1 as Info, ShimejiAssetRefV1 as Asset, ShimejiSettingsV1 as Settings},
    AppState,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{AnimationDecoder, ImageDecoder, ImageFormat};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};
use sync_core::fs_confined::Directory;

pub const INVALID: &str = "SHIMEJI_INVALID_ASSET";
const BUDGET: &str = "SHIMEJI_DECODE_BUDGET_EXCEEDED";
const MAX: u32 = 32 * 1024 * 1024;
const MAX_FILE: usize = 12 * 1024 * 1024;

fn check(bytes: &[u8], ext: &str) -> Result<(u32, u32)> {
    let invalid = || fail(INVALID);
    let budget = || fail(BUDGET);
    let format = match ext {
        "png" => ImageFormat::Png,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::WebP,
        _ => return Err(invalid()),
    };
    if bytes.len() > MAX_FILE || image::guess_format(bytes).ok() != Some(format) {
        return Err(invalid());
    }
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| invalid())?;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return Err(budget());
    }
    let size = w * h * 4;
    let mut count = 1;
    // Parse the container before decoding. Never collect a vector of decoded frames.
    if ext == "gif" {
        let mut p = 13;
        let table = |flags: u8| if flags & 128 != 0 { 6usize << (flags & 7) } else { 0 };
        p += table(*bytes.get(10).ok_or_else(invalid)?);
        count = 0;
        loop {
            match bytes.get(p) {
                Some(0x3b) => break,
                Some(0x21) => p += 2,
                Some(0x2c) => {
                    let rect = bytes.get(p + 1..p + 10).ok_or_else(invalid)?;
                    for (i, limit) in [(0, w), (2, h)] {
                        let pair = |k: usize| u16::from_le_bytes([rect[k], rect[k + 1]]) as u32;
                        if pair(i) + pair(i + 4) > limit {
                            return Err(invalid());
                        }
                    }
                    p += 11 + table(rect[8]);
                    count += 1;
                    if count > 120 || size * count > MAX {
                        return Err(budget());
                    }
                }
                _ => return Err(invalid()),
            }
            loop {
                let n = *bytes.get(p).ok_or_else(invalid)? as usize;
                p += n + 1;
                if n == 0 {
                    break;
                }
            }
        }
    } else if ext == "webp" {
        let mut p = 12;
        count = 0;
        while p < bytes.len() {
            let chunk = bytes.get(p..p + 8).ok_or_else(invalid)?;
            let n = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
            if &chunk[..4] == b"ANMF" {
                count += 1
            }
            if n > bytes.len() - p - 8 {
                return Err(invalid());
            }
            p += 8 + n + (n & 1);
        }
        if p != bytes.len() {
            return Err(invalid());
        }
        count = count.max(1);
    }
    if count == 0 {
        return Err(invalid());
    }
    if count > 120 || count * size > MAX {
        return Err(budget());
    }
    let verify = |frames: image::Frames<'_>| -> Result<()> {
        let mut seen = 0;
        for frame in frames {
            frame.map_err(|_| invalid())?;
            seen += 1;
            if seen > count {
                return Err(invalid());
            }
        }
        if seen != count {
            return Err(invalid());
        }
        Ok(())
    };
    let raw = Cursor::new(bytes);
    match format {
        ImageFormat::Gif => verify(image::codecs::gif::GifDecoder::new(raw).map_err(|_| invalid())?.into_frames())?,
        ImageFormat::WebP => {
            let decoder = image::codecs::webp::WebPDecoder::new(raw).map_err(|_| invalid())?;
            if decoder.has_animation() {
                verify(decoder.into_frames())?
            } else {
                let len = decoder.total_bytes() as usize;
                decoder.read_image(&mut vec![0; len]).map_err(|_| invalid())?;
            }
        }
        _ => {
            let decoder = image::codecs::png::PngDecoder::new(raw).map_err(|_| invalid())?;
            if decoder.is_apng().map_err(|_| invalid())? {
                return Err(invalid());
            }
            let len = decoder.total_bytes() as usize;
            decoder.read_image(&mut vec![0; len]).map_err(|_| invalid())?;
        }
    }
    Ok((count, count * size))
}

fn managed(dir: &Path, sha: &str, ext: &str) -> Result<PathBuf> {
    if !sync_core::blobs::valid_hash(sha) || !matches!(ext, "png" | "gif" | "webp") {
        return Err(fail(INVALID));
    }
    let root = dir.join("shimeji_assets");
    let file = root.join(format!("{sha}.{ext}"));
    for path in [&root, &file] {
        if let Ok(meta) = fs::symlink_metadata(path) {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(fail(INVALID));
            }
        }
    }
    Ok(file)
}

fn info(asset: Asset, ext: &str, bytes: &[u8]) -> Result<Info> {
    let (frames, decoded_bytes) = check(bytes, ext)?;
    Ok(Info {
        asset,
        frames,
        decoded_bytes,
        mime_type: format!("image/{ext}"),
        data_b64: STANDARD.encode(bytes),
    })
}

pub fn import(dir: &Path, input: ipc::ShimejiImportAssetInputV1) -> Result<Info> {
    let ext = input.ext.to_ascii_lowercase();
    if input.data_b64.len() > MAX_FILE * 4 / 3 {
        return Err(fail(INVALID));
    }
    let bytes = STANDARD.decode(input.data_b64).map_err(|_| fail(INVALID))?;
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let file = managed(dir, &sha, &ext)?;
    let item = info(Asset::ManagedFile { sha256: sha, ext: ext.clone() }, &ext, &bytes)?;
    let name = file.file_name().and_then(|s| s.to_str()).ok_or_else(|| fail(INVALID))?;
    Directory::write_child_file(dir, "shimeji_assets", name, &bytes).map_err(|_| fail("SHIMEJI_IO"))?;
    Ok(item)
}

pub async fn read(state: &AppState, asset: Asset) -> Result<Info> {
    let (ext, bytes) = match &asset {
        Asset::ManagedFile { sha256, ext } => {
            let file = managed(&state.app_data_dir, sha256, ext)?;
            let len = fs::metadata(&file).map_err(|_| fail("SHIMEJI_MISSING"))?.len();
            let name = file.file_name().and_then(|s| s.to_str()).ok_or_else(|| fail(INVALID))?;
            let bytes = Directory::open_readonly_with_cause(&state.app_data_dir)
                .and_then(|root| root.child_readonly_with_cause("shimeji_assets"))
                .and_then(|dir| dir.read_exact_with_cause(name, len, MAX_FILE as u64))
                .map_err(|_| fail("SHIMEJI_MISSING"))?;
            if format!("{:x}", Sha256::digest(&bytes)) != *sha256 {
                return Err(fail(INVALID));
            }
            (ext.clone(), bytes)
        }
        Asset::BlobRef { sha256 } => {
            let blob = ipc::phase6_commands::read_blob(
                ipc::phase1_commands::ready(state)?,
                ipc::BlobGetInputV1 {
                    sha256: sha256.clone(),
                    story_id: None,
                    channel: None,
                },
                false,
            )
            .await
            .map_err(|_| fail("SHIMEJI_MISSING"))?;
            (
                blob.mime_type.trim_start_matches("image/").to_string(),
                STANDARD.decode(blob.data_b64).map_err(|_| fail(INVALID))?,
            )
        }
    };
    info(asset, &ext, &bytes)
}

fn slots(s: &Settings) -> impl Iterator<Item = &ipc::ShimejiSlotV1> {
    let art = &s.sprites;
    [&art.walk, &art.walk_left, &art.sit, &art.sleep, &art.fall]
        .into_iter()
        .chain(art.custom_actions.iter().map(|action| &action.slot))
}

fn references(s: &Settings) -> impl Iterator<Item = &Asset> {
    s.sprites.still.iter().chain(slots(s).flat_map(|slot| slot.frames.iter().map(|f| &f.asset)))
}

pub fn configured(s: &Settings, asset: &Asset) -> bool {
    references(s).any(|a| a == asset)
}

/// Watch for deleted or restored files without decoding them on each refresh.
pub fn present(dir: &Path, s: &Settings) -> Vec<bool> {
    references(s)
        .map(|a| match a {
            Asset::ManagedFile { sha256, ext } => managed(dir, sha256, ext).is_ok_and(|file| file.is_file()),
            Asset::BlobRef { sha256 } => sync_core::blobs::stored_len(dir, sha256).is_some(),
        })
        .collect()
}

fn add(total: &mut u32, bytes: u32) -> Result<()> {
    *total = total.checked_add(bytes).filter(|n| *n <= MAX).ok_or_else(|| fail(BUDGET))?;
    Ok(())
}

#[derive(Default)]
struct Budget {
    total: u32,
    png: std::collections::HashMap<Asset, bool>,
}
impl Budget {
    fn record(&mut self, item: Info) -> Result<bool> {
        let png = item.mime_type == "image/png";
        if let std::collections::hash_map::Entry::Vacant(entry) = self.png.entry(item.asset) {
            add(&mut self.total, item.decoded_bytes)?;
            entry.insert(png);
        }
        Ok(png)
    }
}

pub async fn validate_character(state: &AppState, id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 512 {
        return Err(fail("SHIMEJI_CHARACTER"));
    }
    let id = id.to_owned();
    let exists = ipc::phase1_commands::ready(state)?
        .db
        .execute_read(move |tx| {
            Ok(tx
                .prepare("SELECT 1 FROM person WHERE id=? AND kind='character' AND deleted_at IS NULL")?
                .exists([id])?)
        })
        .await
        .unwrap_or(false);
    if !exists {
        return Err(fail("SHIMEJI_CHARACTER"));
    }
    Ok(())
}

pub async fn validate(state: &AppState, s: &Settings) -> Result<()> {
    if ![0.75, 1., 1.25, 1.5].contains(&s.scale) || s.placement.monitor_key.len() > 512 || s.character_id.len() > 512 {
        return Err(fail(INVALID));
    }
    let mut budget = Budget::default();
    if let Some(asset) = s.sprites.still.clone() {
        if let Ok(item) = read(state, asset).await {
            budget.record(item)?;
        }
    }
    let custom = &s.sprites.custom_actions;
    if custom.len() > 12
        || custom
            .iter()
            .any(|a| a.name.trim().is_empty() || a.name.chars().count() > 40 || a.weight > 100 || !(500..=60000).contains(&a.duration_ms))
    {
        return Err(fail(INVALID));
    }
    for slot in slots(s) {
        if slot.frames.len() > 120 || !(1..=24).contains(&slot.fps) || ![slot.foot_anchor_x, slot.foot_anchor_y].iter().all(|x| (0.0..=1.0).contains(x)) {
            return Err(fail(INVALID));
        }
        for frame in &slot.frames {
            if frame.duration_ms.is_some_and(|ms| !(42..=60000).contains(&ms)) {
                return Err(fail(INVALID));
            }
            let png = match budget.png.get(&frame.asset) {
                Some(&png) => png,
                None => match read(state, frame.asset.clone()).await {
                    Ok(item) => budget.record(item)?,
                    Err(e) if e.code == "SHIMEJI_MISSING" || e.code == INVALID => continue,
                    Err(e) => return Err(e),
                },
            };
            if slot.frames.len() > 1 && !png {
                return Err(fail(INVALID));
            }
        }
    }
    if s.enabled {
        if budget.total == 0 {
            return Err(fail("SHIMEJI_NO_VALID_ASSET"));
        }
        if !s.character_id.is_empty() {
            validate_character(state, &s.character_id).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_reference_costs_once_and_retains_format() {
        let mut budget = Budget::default();
        let item = Info {
            asset: Asset::BlobRef { sha256: "a".repeat(64) },
            mime_type: "image/gif".into(),
            decoded_bytes: MAX,
            frames: 12,
            data_b64: String::new(),
        };
        assert!(!budget.record(item.clone()).unwrap());
        assert!(!budget.record(item).unwrap());
        assert_eq!(budget.total, MAX);
    }
    #[test]
    fn formats_and_limits() {
        let img = image::RgbaImage::new(4, 8);
        for (format, ext) in [(ImageFormat::Png, "png"), (ImageFormat::Gif, "gif"), (ImageFormat::WebP, "webp")] {
            let mut out = Cursor::new(vec![]);
            img.write_to(&mut out, format).unwrap();
            let b = out.into_inner();
            assert_eq!(check(&b, ext).unwrap(), (1, 128));
            assert!(check(&b[..b.len() / 2], ext).is_err());
            assert!(check(&b, if ext == "png" { "gif" } else { "png" }).is_err());
        }
        let mut total = 0;
        add(&mut total, MAX).unwrap();
        assert_eq!(add(&mut total, 1).unwrap_err().code, BUDGET);
    }
    #[test]
    fn animated_containers_count_full_canvases() {
        let img = image::RgbaImage::new(4, 8);
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for _ in 0..2 {
                encoder.encode_frame(image::Frame::new(img.clone())).unwrap()
            }
        }
        assert_eq!(check(&gif, "gif").unwrap(), (2, 256));
        let mut out = Cursor::new(vec![]);
        img.write_to(&mut out, ImageFormat::WebP).unwrap();
        let encoded = out.into_inner();
        let mut body = b"WEBP".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            body.extend_from_slice(kind);
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            if data.len() % 2 == 1 {
                body.push(0)
            }
        };
        chunk(b"VP8X", &[2, 0, 0, 0, 3, 0, 0, 7, 0, 0]);
        chunk(b"ANIM", &[0; 6]);
        let mut frame = vec![0, 0, 0, 0, 0, 0, 3, 0, 0, 7, 0, 0, 80, 0, 0, 2];
        frame.extend_from_slice(&encoded[12..]);
        chunk(b"ANMF", &frame);
        chunk(b"ANMF", &frame);
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend(body);
        assert_eq!(check(&webp, "webp").unwrap(), (2, 256));
    }

    #[test]
    fn default_off_and_unconfigured_files_unavailable() {
        let s = Settings::default();
        assert!(!s.enabled);
        assert!(!configured(&s, &Asset::BlobRef { sha256: "0".repeat(64) }));
        assert!(managed(Path::new("."), "../secret", "png").is_err());
        assert!(managed(Path::new("."), &"0".repeat(64), "png/../../secret").is_err());
    }
}
