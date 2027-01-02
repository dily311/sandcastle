//! Bounded preparation shared by thumbnails and the book writer. Acquire the
//! entire budget before opening the blob, then move it into the blocking job.
use image::{
    codecs::{jpeg::JpegDecoder, png::PngDecoder},
    metadata::Orientation,
    DynamicImage, ImageDecoder, Limits, RgbaImage,
};
use std::{
    io::{self, Cursor, Write},
    sync::LazyLock,
};
use tokio::sync::{Semaphore, SemaphorePermit};

const MIB: usize = 1 << 20;
const MAX_ENCODED_PNG_BYTES: usize = 16 * MIB;
const MAX_JPEG_MARKERS: usize = 512;
const MAX_JPEG_META_BYTES: usize = 16 * MIB;
static HEAP: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(if cfg!(target_os = "android") { 96 } else { 256 }));
pub(crate) struct ImageBudget {
    _permit: SemaphorePermit<'static>,
    bytes: usize,
}
#[derive(Debug, PartialEq)]
pub(crate) enum ImageError {
    MemoryLimit,
    UnsupportedFormat,
    DecodeFailed,
}
use ImageError::*;
type Result<T> = std::result::Result<T, ImageError>;

pub(crate) async fn acquire(byte_len: u64, thumbnail: bool) -> Result<ImageBudget> {
    let mib = if thumbnail && byte_len <= 4 * MIB as u64 { 48 } else { 96 };
    Ok(ImageBudget {
        _permit: HEAP.acquire_many(mib).await.map_err(|_| MemoryLimit)?,
        bytes: mib as usize * MIB,
    })
}

struct Header {
    width: usize,
    height: usize,
    jpeg: bool,
    row: usize,
    coeff: usize,
    orientation: Orientation,
}
impl Header {
    fn new(w: usize, h: usize, bpp: usize, jpeg: bool) -> Result<Self> {
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 16_777_216 || w * bpp > 65_536 {
            return Err(MemoryLimit);
        }
        Ok(Self {
            width: w,
            height: h,
            jpeg,
            row: w * bpp,
            coeff: 0,
            orientation: Orientation::NoTransforms,
        })
    }
    fn check(&self, decoder: &impl ImageDecoder, len: usize, thumb: bool, limit: usize) -> Result<()> {
        let (w, h) = (self.width, self.height);
        if decoder.dimensions() != (w as u32, h as u32) {
            return Err(DecodeFailed);
        }
        // All products below are bounded by the dimension/row caps and the 16 MiB input limit.
        let d = usize::try_from(decoder.total_bytes()).map_err(|_| MemoryLimit)?;
        if d > limit {
            return Err(MemoryLimit);
        }
        let t = w * h * if self.jpeg { 3 } else { 4 };
        let scratch = if self.jpeg { len + self.coeff } else { self.row * 4 + 2 * MIB };
        let rotate = matches!(
            self.orientation,
            Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
        );
        let decode = len + d + scratch + 8 * MIB;
        let convert = len + d + t;
        let orient = if rotate { 2 * t } else { t } + if thumb { MIB } else { 0 };
        let encode = t + if self.jpeg && !thumb && !rotate {
            16 * MIB
        } else {
            18 * MIB + 12 * if rotate { h } else { w }
        };
        if decode.max(convert).max(orient).max(encode) > limit {
            return Err(MemoryLimit);
        }
        Ok(())
    }
}
fn u16_at(data: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_be_bytes(data.get(at..at + 2).ok_or(DecodeFailed)?.try_into().map_err(|_| DecodeFailed)?) as usize)
}
fn u32_at(data: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_be_bytes(data.get(at..at + 4).ok_or(DecodeFailed)?.try_into().map_err(|_| DecodeFailed)?) as usize)
}
fn png_chunks(data: &[u8], mut keep: impl FnMut(&[u8])) -> Result<Header> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(UnsupportedFormat);
    }
    keep(&data[..8]);
    let mut rest = &data[8..];
    let mut header = None;
    let mut pixels = false;
    let mut exif = false;
    loop {
        let len = u32_at(rest, 0)?;
        let chunk = rest.get(..len.checked_add(12).ok_or(DecodeFailed)?).ok_or(DecodeFailed)?;
        let kind = &chunk[4..8];
        let body = &chunk[8..8 + len];
        rest = &rest[chunk.len()..];
        if header.is_none() && kind != b"IHDR" {
            return Err(DecodeFailed);
        }
        match kind {
            b"IHDR" if header.is_none() && len == 13 => {
                let bpp = if body[8] == 16 { 8 } else { 4 };
                header = Some(Header::new(u32_at(body, 0)?, u32_at(body, 4)?, bpp, false)?);
            }
            b"PLTE" if len <= 768 => {}
            b"tRNS" if len <= 256 => {}
            b"IDAT" => pixels = true,
            b"eXIf" if len <= 65536 && !exif => {
                exif = true;
                if let Some(o) = Orientation::from_exif_chunk(body) {
                    header.as_mut().ok_or(DecodeFailed)?.orientation = o;
                }
            }
            b"IEND" if len == 0 && pixels => {
                keep(chunk);
                return header.ok_or(DecodeFailed);
            }
            b"tRNS" => return Err(DecodeFailed),
            _ if kind[0].is_ascii_lowercase() => continue,
            _ => return Err(UnsupportedFormat),
        }
        keep(chunk);
    }
}

/// Return the next non-stuffed, non-restart marker without inspecting coded pixels.
fn entropy_end(data: &[u8], mut pos: usize) -> Result<usize> {
    loop {
        pos += data[pos..].iter().position(|&b| b == 0xff).ok_or(DecodeFailed)?;
        let start = pos;
        while data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        match data.get(pos).ok_or(DecodeFailed)? {
            0 | 0xd0..=0xd7 => pos += 1,
            _ => return Ok(start),
        }
    }
}

fn jpeg_segments(data: &[u8], mut keep: impl FnMut(&[u8])) -> Result<Header> {
    if !data.starts_with(&[0xff, 0xd8]) {
        return Err(UnsupportedFormat);
    }
    keep(&data[..2]);
    let mut pos = 2;
    let mut frame = None;
    let mut orientation = None;
    let mut metadata = 0;
    let mut scans = 0;
    for _ in 1..MAX_JPEG_MARKERS {
        if data.get(pos) != Some(&0xff) {
            return Err(DecodeFailed);
        }
        while data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let start = pos - 1;
        let marker = *data.get(pos).ok_or(DecodeFailed)?;
        pos += 1;
        if marker == 0xd9 && scans > 0 {
            keep(&data[start..pos]);
            let (mut header, _, _, _): (Header, _, _, _) = frame.ok_or(DecodeFailed)?;
            header.orientation = orientation.unwrap_or(Orientation::NoTransforms);
            return Ok(header);
        }
        let length = u16_at(data, pos)?;
        let body = data.get(pos + 2..pos + length).ok_or(DecodeFailed)?;
        pos += length;
        match marker {
            0xe0..=0xef | 0xfe => {
                metadata += body.len();
                if metadata > MAX_JPEG_META_BYTES {
                    return Err(UnsupportedFormat);
                }
                if marker == 0xe1 && orientation.is_none() {
                    orientation = body.strip_prefix(b"Exif\0\0").and_then(Orientation::from_exif_chunk);
                }
                continue;
            }
            0xc0..=0xc2 if frame.is_none() && body.len() >= 6 => {
                let c = body[5] as usize;
                if !matches!(c, 1 | 3 | 4) || body[0] != 8 || body.len() != 6 + 3 * c {
                    return Err(UnsupportedFormat);
                }
                let header = Header::new(u16_at(body, 3)?, u16_at(body, 1)?, c, true)?;
                let (mut mx, mut my) = (1, 1);
                for component in body[6..].as_chunks::<3>().0 {
                    let (x, y) = ((component[1] >> 4) as usize, (component[1] & 15) as usize);
                    if !(1..=4).contains(&x) || !(1..=4).contains(&y) {
                        return Err(UnsupportedFormat);
                    }
                    mx = mx.max(x * 8);
                    my = my.max(y * 8);
                }
                let padded = header.width.next_multiple_of(mx) * header.height.next_multiple_of(my);
                frame = Some((header, c, padded, marker == 0xc2));
            }
            0xda => {
                let (header, c, padded, progressive) = frame.as_mut().ok_or(DecodeFailed)?;
                let ns = *body.first().ok_or(DecodeFailed)? as usize;
                if ns == 0 || ns > *c || body.len() != 4 + ns * 2 {
                    return Err(DecodeFailed);
                }
                if scans == 0 {
                    header.coeff = *padded
                        * *c
                        * if *progressive {
                            2
                        } else if ns < *c {
                            4
                        } else {
                            0
                        };
                } else if !*progressive && header.coeff == 0 {
                    return Err(UnsupportedFormat);
                }
                scans += 1;
                pos = entropy_end(data, pos)?;
            }
            0xc4 | 0xdb | 0xdd => {}
            0xdc if body.len() == 2 && frame.as_ref().is_some_and(|(h, _, _, _)| u16_at(body, 0) == Ok(h.height)) => {}
            _ => return Err(UnsupportedFormat),
        }
        keep(&data[start..pos]);
    }
    Err(UnsupportedFormat)
}

fn strip(raw: Vec<u8>, limit: usize) -> Result<(Header, Vec<u8>)> {
    if raw.len() > sync_core::blobs::MAX_BLOB_BYTES {
        return Err(MemoryLimit);
    }
    let scan = |keep: &mut dyn FnMut(&[u8])| {
        if raw.starts_with(&[0xff, 0xd8]) {
            jpeg_segments(&raw, keep)
        } else {
            png_chunks(&raw, keep)
        }
    };
    let mut size = 0;
    let header = scan(&mut |part| size += part.len())?;
    if raw.capacity().checked_add(size).is_none_or(|peak| peak > limit) {
        return Err(MemoryLimit);
    }
    let mut out = Vec::with_capacity(size);
    scan(&mut |part| out.extend_from_slice(part))?;
    drop(raw);
    Ok((header, out))
}

fn decode(header: &Header, data: &[u8], limit: usize, thumb: bool) -> Result<DynamicImage> {
    // Reject scan coefficient buffers before allocating even the decoder input.
    if header.jpeg && header.coeff + data.len() * 2 + header.row.min(3 * header.width) * header.height + 8 * MIB > limit {
        return Err(MemoryLimit);
    }
    let reader = Cursor::new(data);
    if header.jpeg {
        #[cfg(test)]
        let reader = heap_tests::CapacityProbe(reader);
        let decoder = JpegDecoder::new(reader).map_err(|_| DecodeFailed)?;
        header.check(&decoder, data.len(), thumb, limit)?;
        let image = DynamicImage::from_decoder(decoder).map_err(|_| DecodeFailed)?;
        Ok(DynamicImage::ImageRgb8(image.into_rgb8()))
    } else {
        let mut limits = Limits::default();
        limits.max_alloc = Some(48 * MIB as u64);
        let decoder = PngDecoder::with_limits(reader, limits).map_err(|_| DecodeFailed)?;
        header.check(&decoder, data.len(), thumb, limit)?;
        let image = DynamicImage::from_decoder(decoder).map_err(|_| DecodeFailed)?;
        Ok(DynamicImage::ImageRgba8(image.into_rgba8()))
    }
}

/// The decoder owns no unstripped metadata. Convert depth before orientation
/// so a 16-bit input never needs a second full-size 16-bit buffer.
pub(crate) fn verify_and_prepare_image(raw: Vec<u8>, budget: &ImageBudget, thumb: bool) -> Result<DynamicImage> {
    let (header, data) = strip(raw, budget.bytes)?;
    let mut oriented = decode(&header, &data, budget.bytes, thumb)?;
    drop(data);
    oriented.apply_orientation(header.orientation);
    Ok(oriented)
}

/// What a book carries: the stripped original when it needs no turning,
/// otherwise a PNG drawn upright. Nothing of the source metadata survives.
pub(crate) struct BookImage {
    pub(crate) mime: &'static str,
    pub(crate) bytes: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

pub(crate) fn prepare_for_book(raw: Vec<u8>, budget: &ImageBudget) -> Result<BookImage> {
    let (header, data) = strip(raw, budget.bytes)?;
    let mut image = decode(&header, &data, budget.bytes, false)?;
    if header.orientation == Orientation::NoTransforms {
        let (width, height) = (image.width(), image.height());
        drop(image);
        let (mime, bytes) = if header.jpeg {
            ("image/jpeg", data)
        } else {
            ("image/png", png_without_exif(&data)?)
        };
        return Ok(BookImage { mime, bytes, width, height });
    }
    drop(data);
    image.apply_orientation(header.orientation);
    let (width, height) = (image.width(), image.height());
    let bytes = match &image {
        DynamicImage::ImageRgba8(rgba) => encode_png(rgba)?,
        DynamicImage::ImageRgb8(rgb) => {
            let rows = rgb.as_raw().chunks_exact(width as usize * 3).map(|row| {
                let mut out = Vec::with_capacity(row.len() / 3 * 4);
                for px in row.as_chunks::<3>().0 {
                    out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
                std::borrow::Cow::Owned(out)
            });
            encode_png_rows(width, height, rows)?
        }
        _ => return Err(UnsupportedFormat),
    };
    Ok(BookImage {
        mime: "image/png",
        bytes,
        width,
        height,
    })
}

fn png_without_exif(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(data.get(..8).ok_or(DecodeFailed)?);
    let mut rest = &data[8..];
    while !rest.is_empty() {
        let len = u32_at(rest, 0)?;
        let chunk = rest.get(..len.checked_add(12).ok_or(DecodeFailed)?).ok_or(DecodeFailed)?;
        if &chunk[4..8] != b"eXIf" {
            out.extend_from_slice(chunk);
        }
        rest = &rest[chunk.len()..];
    }
    Ok(out)
}

// 384² RGBA pixels fit the 1 MiB scratch allowance, including rounding.
fn downscale(src: &DynamicImage) -> RgbaImage {
    use image::GenericImageView;
    let (width, height) = src.dimensions();
    let longest = width.max(height);
    let scale = |n: u32| if longest <= 384 { n } else { (n * 384 / longest).max(1) };
    let (w, h) = (scale(width), scale(height));
    RgbaImage::from_fn(w, h, |x, y| {
        let mut sum = [0u64; 4];
        let mut count = 0;
        for sy in y * height / h..(y + 1) * height / h {
            for sx in x * width / w..(x + 1) * width / w {
                for (s, c) in sum.iter_mut().zip(src.get_pixel(sx, sy).0) {
                    *s += u64::from(c);
                }
                count += 1;
            }
        }
        image::Rgba(sum.map(|v| ((v + count / 2) / count) as u8))
    })
}
struct BoundedVecWriter(Vec<u8>);
impl Write for BoundedVecWriter {
    fn write(&mut self, part: &[u8]) -> io::Result<usize> {
        if part.len() > MAX_ENCODED_PNG_BYTES - self.0.len() {
            return Err(io::Error::other("PNG size limit"));
        }
        self.0.extend_from_slice(part);
        Ok(part.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(crate) fn encode_png(image: &RgbaImage) -> Result<Vec<u8>> {
    let rows = image.as_raw().chunks_exact(image.width() as usize * 4).map(std::borrow::Cow::Borrowed);
    encode_png_rows(image.width(), image.height(), rows)
}
fn encode_png_rows<'a>(width: u32, height: u32, rows: impl Iterator<Item = std::borrow::Cow<'a, [u8]>>) -> Result<Vec<u8>> {
    let mut output = BoundedVecWriter(Vec::with_capacity(MAX_ENCODED_PNG_BYTES));
    let mut encoder = png::Encoder::new(&mut output, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_filter(png::Filter::Adaptive);
    let mut writer = encoder.write_header().map_err(|_| DecodeFailed)?;
    let mut stream = writer.stream_writer_with_size(128 * 1024).map_err(|_| DecodeFailed)?;
    for row in rows {
        stream.write_all(&row).map_err(|_| MemoryLimit)?;
    }
    stream.finish().map_err(|_| MemoryLimit)?;
    writer.finish().map_err(|_| MemoryLimit)?;
    Ok(output.0)
}
pub(crate) fn thumbnail(raw: Vec<u8>, budget: &ImageBudget, #[cfg(test)] on_decoded: impl FnOnce()) -> Result<Vec<u8>> {
    let source = verify_and_prepare_image(raw, budget, true)?;
    #[cfg(test)]
    on_decoded();
    let small = downscale(&source);
    drop(source);
    encode_png(&small)
}

#[cfg(test)]
#[path = "image_heap_tests.rs"]
mod heap_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn jpeg() -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(8, 5)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
            .unwrap();
        bytes
    }
    fn app(id: u8, body: &[u8]) -> Vec<u8> {
        let mut segment = vec![255, id];
        segment.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        segment.extend_from_slice(body);
        segment
    }
    #[tokio::test]
    async fn strips_icc_and_applies_prefixed_exif_before_integer_thumbnail() {
        let mut data = jpeg();
        let exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        data.splice(2..2, app(0xe1, exif));
        let mut icc = vec![0; 14 * MIB];
        icc[..12].copy_from_slice(b"ICC_PROFILE\0");
        data.splice(2..2, icc.chunks(65519).flat_map(|body| app(0xe2, body)));
        let budget = acquire(data.len() as u64, true).await.unwrap();
        assert_eq!(budget.bytes, 96 * MIB);
        let image = verify_and_prepare_image(data, &budget, true).unwrap();
        assert_eq!((image.width(), image.height()), (5, 8));
        let src = RgbaImage::from_fn(768, 2, |x, _| image::Rgba([(x % 2 * 200) as u8, 0, 0, 255]));
        let scaled = downscale(&DynamicImage::ImageRgba8(src));
        assert_eq!(scaled.dimensions(), (384, 1));
        assert_eq!(scaled.get_pixel(0, 0).0, [100, 0, 0, 255]);
    }
    #[test]
    fn jpeg_walks_inter_scan_markers_and_rejects_marker_flood() {
        let mut data = jpeg();
        let sof = data.windows(2).position(|p| p == [255, 192]).unwrap();
        data[sof + 1] = 194;
        let sos = data.windows(2).position(|p| p == [255, 218]).unwrap();
        let scan = data[sos..data.len() - 2].to_owned();
        let end = data.len() - 2;
        data.splice(end..end, [vec![255, 0, 255, 208], app(226, b"ICC_PROFILE\0private"), scan].concat());
        let (head, clean) = strip(data, 96 * MIB).unwrap();
        assert!(head.coeff > 0);
        assert!(!clean.windows(7).any(|w| w == b"private"));
        assert_eq!(clean.windows(2).filter(|w| *w == [255, 218]).count(), 2);
        let mut flood = jpeg();
        flood.splice(2..2, app(254, b"").repeat(MAX_JPEG_MARKERS));
        assert!(matches!(strip(flood, 96 * MIB), Err(UnsupportedFormat)));
    }
    #[tokio::test]
    async fn png_removes_compressed_profiles_and_rejects_excessive_dimensions() {
        let mut data = encode_png(&RgbaImage::new(9, 3)).unwrap();
        let mut profile = vec![];
        profile.extend_from_slice(&8u32.to_be_bytes());
        profile.extend_from_slice(b"iCCP12345678xxxx");
        data.splice(33..33, profile);
        let budget = acquire(data.len() as u64, true).await.unwrap();
        assert_eq!(budget.bytes, 48 * MIB);
        let thumb = thumbnail(data.clone(), &budget, || {}).unwrap();
        assert_eq!(image::load_from_memory(&thumb).unwrap().width(), 9);
        for width in [8126464u32, 5242880, 6291455] {
            data[16..20].copy_from_slice(&width.to_be_bytes());
            assert!(matches!(strip(data.clone(), 48 * MIB), Err(MemoryLimit)));
        }
    }
    #[tokio::test]
    async fn thumb_permit_caps_peak_even_when_the_blob_is_tiny() {
        let data = encode_png(&RgbaImage::new(2560, 2560)).unwrap();
        let budget = acquire(data.len() as u64, true).await.unwrap();
        assert!(matches!(verify_and_prepare_image(data, &budget, true), Err(MemoryLimit)));
    }
}
