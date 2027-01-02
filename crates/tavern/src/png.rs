use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
pub const MAX_IMPORT_BASE64_BYTES: usize = 22 * 1024 * 1024;
pub const MAX_IMPORT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CARD_JSON_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PNG_CHUNKS: usize = 4096;
pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn decode(b: &[u8], limit: usize) -> Result<Vec<u8>> {
    let size = (b.len() / 4)
        .checked_mul(3)
        .and_then(|n| n.checked_sub(b.iter().rev().take(2).filter(|&&x| x == b'=').count()))
        .ok_or(TavernError::InvalidChunk)?;
    if size > limit {
        return Err(TavernError::Limit);
    }
    let mut out = vec![0; size];
    STANDARD
        .decode_slice(b, &mut out)
        .map_err(|_| TavernError::InvalidChunk)?;
    Ok(out)
}
pub fn decode_import(b: &str) -> Result<Vec<u8>> {
    if b.len() > MAX_IMPORT_BASE64_BYTES {
        return Err(TavernError::Limit);
    }
    decode(b.as_bytes(), MAX_IMPORT_BYTES)
}
fn take<'a>(b: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    let (head, tail) = b.split_at_checked(size).ok_or(TavernError::InvalidChunk)?;
    *b = tail;
    Ok(head)
}
fn number(b: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(
        take(b, 4)?
            .try_into()
            .map_err(|_| TavernError::InvalidChunk)?,
    ))
}
fn field<'a>(b: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = b
        .iter()
        .position(|x| *x == 0)
        .ok_or(TavernError::InvalidChunk)?;
    let v = take(b, n)?;
    take(b, 1)?;
    Ok(v)
}
pub fn card_json(b: &[u8]) -> Result<Vec<u8>> {
    use TavernError::*;
    if b.len() > MAX_IMPORT_BYTES {
        return Err(Limit);
    }
    let Some(mut rest) = b.strip_prefix(PNG) else {
        return if b.len() <= MAX_CARD_JSON_BYTES {
            Ok(b.to_vec())
        } else {
            Err(Limit)
        };
    };
    let mut best = None;
    let mut has_v3 = false;
    let mut left = MAX_CARD_JSON_BYTES;
    for idx in 0..MAX_PNG_CHUNKS {
        let n = number(&mut rest)?;
        if n > 0x7fff_ffff {
            return Err(InvalidChunk);
        }
        let frame = take(&mut rest, (n as usize).checked_add(4).ok_or(InvalidChunk)?)?;
        if crc32fast::hash(frame) != number(&mut rest)? {
            return Err(InvalidChunk);
        }
        let (kind, mut data) = frame.split_at(4);
        if (idx == 0) != (kind == b"IHDR") {
            return Err(InvalidChunk);
        }
        match kind {
            b"IHDR" if n != 13 => return Err(InvalidChunk),
            b"IEND" => {
                return if rest.is_empty() && n == 0 {
                    best.ok_or(InvalidChunk)
                } else {
                    Err(InvalidChunk)
                }
            }
            b"zTXt" => return Err(UnsupportedCompressedChunk),
            b"iTXt" | b"tEXt" => {
                let key = field(&mut data)?;
                if kind == b"iTXt" {
                    if take(&mut data, 1)? != [0] {
                        return Err(UnsupportedCompressedChunk);
                    }
                    if take(&mut data, 1)? != [0] {
                        return Err(InvalidChunk);
                    }
                    field(&mut data)?;
                    field(&mut data)?;
                }
                let v3 = key.eq_ignore_ascii_case(b"ccv3");
                if v3 || key.eq_ignore_ascii_case(b"chara") {
                    // V1 accepted case-insensitive keywords and wrapped base64.
                    // Bound the raw chunk before removing whitespace, and keep the
                    // cumulative decoded-size budget and all CRC/structure checks.
                    if data.len() > MAX_IMPORT_BASE64_BYTES {
                        return Err(Limit);
                    }
                    let clean;
                    if data.iter().any(u8::is_ascii_whitespace) {
                        clean = data
                            .iter()
                            .copied()
                            .filter(|b| !b.is_ascii_whitespace())
                            .collect::<Vec<_>>();
                        data = &clean;
                    }
                    if data.len() > (MAX_CARD_JSON_BYTES / 3 + 2) * 4 {
                        return Err(Limit);
                    }
                    let bytes = decode(data, left)?;
                    left = left.checked_sub(bytes.len()).ok_or(Limit)?;
                    if !has_v3 || v3 {
                        best = Some(bytes);
                        has_v3 = v3;
                    }
                }
            }
            _ => {}
        }
    }
    Err(Limit)
}
