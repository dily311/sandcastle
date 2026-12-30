//! Count live Rust allocations on the synchronous codec thread. Input storage
//! is charged up front. Fixture construction and unrelated tests are excluded.
use super::*;
use std::{
    cell::Cell,
    io::{BufRead, Read, Seek, SeekFrom},
};

thread_local! {static COPY: Cell<usize> = const {Cell::new(0)};}
fn measure<T>(base: usize, limit: usize, work: impl FnOnce() -> T) -> T {
    let (out, peak) = script_core::measure_thread_heap(base, work);
    eprintln!("peak {peak} bytes / {limit}");
    assert!(peak <= limit, "{peak} exceeds {limit}");
    out
}
pub(super) struct CapacityProbe<'a>(pub Cursor<&'a [u8]>);
impl Read for CapacityProbe<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b)
    }
    fn read_to_end(&mut self, b: &mut Vec<u8>) -> io::Result<usize> {
        let n = self.0.read_to_end(b)?;
        COPY.set(b.capacity());
        Ok(n)
    }
}
impl Seek for CapacityProbe<'_> {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.0.seek(p)
    }
}
impl BufRead for CapacityProbe<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.0.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.0.consume(n)
    }
}
fn segment(j: &mut Vec<u8>, code: u8, body: &[u8]) {
    j.extend([255, code]);
    j.extend(u16::try_from(body.len() + 2).unwrap().to_be_bytes());
    j.extend(body);
}
fn icc(j: &mut Vec<u8>) {
    let mut left = 14 * MIB;
    for i in 1..=225u8 {
        let n = left.min(65519);
        let mut body = b"ICC_PROFILE\0".to_vec();
        body.extend([i, 225]);
        body.resize(n + 14, 0);
        segment(j, 226, &body);
        left -= n;
    }
    assert_eq!(left, 0);
}
// Constant grey, 4:4:4. Each 8x8 block uses one zero bit for the DC
// difference and one for AC EOB. Separate AC scans make a true SOF2.
fn jpeg(side: u16, progressive: bool, profile: Option<bool>) -> Vec<u8> {
    let mut j = vec![255, 216];
    let mut quant = [1; 65];
    quant[0] = 0;
    segment(&mut j, 219, &quant);
    let [a, b] = side.to_be_bytes();
    segment(&mut j, if progressive { 194 } else { 192 }, &[8, a, b, a, b, 3, 1, 17, 0, 2, 17, 0, 3, 17, 0]);
    for kind in [0, 16] {
        let mut table = [0; 18];
        table[0] = kind;
        table[1] = 1;
        segment(&mut j, 196, &table);
    }
    let n = (side as usize / 8).pow(2) / 8;
    if profile == Some(false) {
        icc(&mut j);
    }
    if progressive {
        segment(&mut j, 218, &[3, 1, 0, 2, 0, 3, 0, 0, 0, 0]);
        j.resize(j.len() + 3 * n, 0);
        if profile == Some(true) {
            icc(&mut j);
        }
    }
    for c in 1..=3 {
        segment(&mut j, 218, &[1, c, 0, u8::from(progressive), 63, 0]);
        j.resize(j.len() + if progressive { n } else { 2 * n }, 0);
    }
    j.extend([255, 217]);
    j.into_boxed_slice().into_vec()
}
#[tokio::test]
async fn progressive_icc_on_both_sides_of_sos_decodes_under_permit() {
    let budget = acquire(0, false).await.unwrap();
    let clean = jpeg(2560, true, None);
    for between in [false, true] {
        let raw = jpeg(2560, true, Some(between));
        assert!((14 * MIB..16 * MIB).contains(&raw.len()));
        COPY.set(0);
        let image = measure(raw.capacity(), 96 * MIB, || prepare_for_book(raw, &budget)).unwrap();
        assert_eq!(COPY.get(), clean.len());
        assert_eq!((image.width, image.height), (2560, 2560));
        assert_eq!(image.mime, "image/jpeg");
        assert_eq!(image.bytes, clean);
    }
    for (side, progressive) in [(3072, false), (3584, true)] {
        let raw = jpeg(side, progressive, None);
        COPY.set(0);
        assert!(matches!(
            measure(raw.capacity(), 2 * MIB - 1, || prepare_for_book(raw, &budget)),
            Err(MemoryLimit)
        ));
        assert_eq!(COPY.get(), 0);
    }
}
fn chunk(p: &mut Vec<u8>, name: &[u8; 4], body: &[u8]) {
    p.extend((body.len() as u32).to_be_bytes());
    let start = p.len();
    p.extend(name);
    p.extend(body);
    p.extend(crc32fast::hash(&p[start..]).to_be_bytes());
}
fn zeros(n: usize) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    io::copy(&mut io::repeat(0).take(n as u64), &mut z).unwrap();
    z.finish().unwrap()
}
fn png(w: u32, h: u32, depth: u8, gray: bool, rotate: u8, icc_mib: usize) -> Vec<u8> {
    let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = w.to_be_bytes().to_vec();
    header.extend(h.to_be_bytes());
    header.extend([depth, if gray { 0 } else { 6 }, 0, 0, 0]);
    chunk(&mut p, b"IHDR", &header);
    if rotate > 0 {
        let mut exif = *b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        exif[18] = rotate;
        chunk(&mut p, b"eXIf", &exif);
    }
    if icc_mib > 0 {
        let mut icc = b"test\0\0".to_vec();
        icc.extend(zeros(icc_mib * MIB));
        chunk(&mut p, b"iCCP", &icc);
    }
    let bpp = if gray { 1 } else { depth as usize / 2 };
    chunk(&mut p, b"IDAT", &zeros((w as usize * bpp + 1) * h as usize));
    chunk(&mut p, b"IEND", &[]);
    p.into_boxed_slice().into_vec()
}
#[tokio::test]
async fn png_strip_limits_and_color_before_orientation() {
    let budget = acquire(0, false).await.unwrap();
    for (width, depth) in [(8126464, 8), (5242880, 16), (6291455, 16)] {
        let raw = png(width, 1, depth, false, 0, 0);
        assert!(matches!(measure(0, 256 * 1024 - 1, || prepare_for_book(raw, &budget)), Err(MemoryLimit)));
    }
    for mib in [52, 100] {
        let raw = png(1, 1, 8, false, 0, mib);
        let prepared = measure(0, MIB - 1, || prepare_for_book(raw, &budget)).unwrap();
        assert_eq!(prepared.bytes, png(1, 1, 8, false, 0, 0));
    }
    for orientation in [5, 6, 7, 8] {
        for (w, h) in [(2560, 2560), (2048, 1920)] {
            let raw = png(w, h, 16, false, orientation, 0);
            let out = measure(raw.capacity(), budget.bytes, || verify_and_prepare_image(raw, &budget, false)).unwrap();
            assert_eq!((out.width(), out.height()), (h, w));
            assert_eq!(out.color(), image::ColorType::Rgba8);
        }
    }
    let raw = png(8192, 2048, 8, true, 0, 0);
    let out = measure(raw.capacity(), budget.bytes, || verify_and_prepare_image(raw, &budget, false)).unwrap();
    assert_eq!((out.width(), out.height()), (8192, 2048));
}
#[test]
fn streaming_encoder_does_not_buffer_a_second_frame() {
    let mut state = 0xdefacedu32;
    let pixels = RgbaImage::from_fn(2048, 1024, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        image::Rgba(state.to_le_bytes())
    });
    let data = measure(pixels.len(), 96 * MIB, || encode_png(&pixels)).unwrap();
    assert!((8 * MIB..=16 * MIB).contains(&data.len()));
    drop(data);
    let mut large = pixels.into_raw();
    large.extend_from_within(..);
    large.extend_from_within(..2 * MIB);
    let large = RgbaImage::from_raw(2048, 2304, large).unwrap();
    assert_eq!(measure(large.as_raw().capacity(), 96 * MIB, || encode_png(&large)), Err(MemoryLimit));
}
#[tokio::test]
async fn simultaneous_small_thumbnails_each_fit_48_mib() {
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let run = || {
        let barrier = barrier.clone();
        tokio::spawn(async move {
            let raw = png(1600, 1280, 8, false, 0, 0);
            let permit = acquire(raw.len() as u64, true).await.unwrap();
            assert_eq!(permit.bytes, 48 * MIB);
            tokio::task::spawn_blocking(move || {
                barrier.wait();
                let out = measure(raw.capacity(), permit.bytes, || thumbnail(raw, &permit, || {})).unwrap();
                assert_eq!(image::load_from_memory(&out).unwrap().width(), 384);
            })
            .await
            .unwrap();
        })
    };
    let (a, b) = tokio::join!(run(), run());
    a.unwrap();
    b.unwrap();
}
