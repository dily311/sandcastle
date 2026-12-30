//! What a music file says of itself: its name, who plays it, the album and the picture of it.
use crate::music::StreamSource;
use lofty::{config::ParseOptions, file::TaggedFileExt, picture::PictureType, probe::Probe, tag::Accessor};
use std::{
    io::{BufReader, Read, Seek},
    path::Path,
};

#[cfg(not(target_os = "android"))]
const MAX_PICTURE: u64 = 16 * 1024 * 1024;
const SIDE: u32 = 320;
/// What people call the picture of an album that lies beside its files.
#[cfg(not(target_os = "android"))]
const BESIDE: [&str; 9] = [
    "cover.jpg",
    "folder.jpg",
    "front.jpg",
    "cover.png",
    "folder.png",
    "front.png",
    "cover.jpeg",
    "cover.webp",
    "folder.webp",
];

#[derive(Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
}

fn plain(text: Option<impl AsRef<str>>) -> String {
    let Some(text) = text else { return String::new() };
    text.as_ref().trim().chars().filter(|c| !c.is_control()).take(120).collect()
}

fn tags_in(file: impl Read + Seek) -> Option<Tags> {
    let options = ParseOptions::new().read_properties(false).read_cover_art(false);
    let read = Probe::new(BufReader::new(file)).options(options).guess_file_type().ok()?.read().ok()?;
    let tag = read.primary_tag().or_else(|| read.first_tag())?;
    Some(Tags {
        title: plain(tag.title()),
        artist: plain(tag.artist()),
        album: plain(tag.album()),
    })
}

fn picture_in(file: impl Read + Seek) -> Option<Vec<u8>> {
    let options = ParseOptions::new().read_properties(false);
    let read = Probe::new(BufReader::new(file)).options(options).guess_file_type().ok()?.read().ok()?;
    let all: Vec<_> = read.tags().iter().flat_map(|t| t.pictures()).collect();
    let front = all.iter().find(|p| p.pic_type() == PictureType::CoverFront).or(all.first())?;
    small(front.data())
}

/// Pictures come from anywhere, so their size is checked before they are unpacked.
fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8_000);
    limits.max_image_height = Some(8_000);
    reader.limits(limits);
    let picture = reader.decode().ok()?.thumbnail(SIDE, SIDE).into_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

#[cfg(not(target_os = "android"))]
pub fn tags(data: &Path, source: &StreamSource) -> Option<Tags> {
    let (dir, name) = crate::music_protocol::place(data, source).ok()?;
    tags_in(dir.open_file_read(name).ok()?)
}
#[cfg(not(target_os = "android"))]
pub fn art(data: &Path, source: &StreamSource) -> Option<Vec<u8>> {
    let (dir, name) = crate::music_protocol::place(data, source).ok()?;
    picture_in(dir.open_file_read(name).ok()?).or_else(|| {
        BESIDE.iter().find_map(|name| {
            let mut bytes = Vec::new();
            dir.open_file_read(name).ok()?.take(MAX_PICTURE).read_to_end(&mut bytes).ok()?;
            small(&bytes)
        })
    })
}

#[cfg(target_os = "android")]
pub fn tags(_: &Path, source: &StreamSource) -> Option<Tags> {
    tags_in(Saf::open(source)?)
}
#[cfg(target_os = "android")]
pub fn art(_: &Path, source: &StreamSource) -> Option<Vec<u8>> {
    picture_in(Saf::open(source)?)
}
/// A shared file of Android, read like any other.
#[cfg(target_os = "android")]
struct Saf {
    file: crate::android_bridge::SafFile,
    len: u64,
    at: u64,
}
#[cfg(target_os = "android")]
impl Saf {
    fn open(source: &StreamSource) -> Option<Self> {
        let file = crate::music_protocol::open(source).ok()?;
        let len = file.length.filter(|_| file.seekable)?;
        Some(Self { file, len, at: 0 })
    }
}
#[cfg(target_os = "android")]
impl Read for Saf {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let want = buf.len().min(self.len.saturating_sub(self.at) as usize);
        if want == 0 {
            return Ok(0);
        }
        let bytes = self.file.read(self.at, want).map_err(|_| std::io::Error::other("the file cannot be read"))?;
        let got = bytes.len().min(want);
        buf[..got].copy_from_slice(&bytes[..got]);
        self.at += got as u64;
        Ok(got)
    }
}
#[cfg(target_os = "android")]
impl Seek for Saf {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom::*;
        let at = match to {
            Start(n) => Some(n),
            End(n) => self.len.checked_add_signed(n),
            Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&id[..], &(body.len() as u32).to_be_bytes(), &[0, 0], body].concat()
    }
    /// An MP3 with ID3v2.3 tags before one silent frame.
    pub(crate) fn song(picture: Option<&[u8]>) -> Vec<u8> {
        let text = |id, s: &str| frame(id, &[&[3], s.as_bytes()].concat());
        let mut body = [text(b"TIT2", "젖은 봉투"), text(b"TPE1", "연안 악단"), text(b"TALB", "비 오는\u{7} 밤")].concat();
        if let Some(bytes) = picture {
            body.extend(frame(b"APIC", &[&b"\0image/png\0\x03\0"[..], bytes].concat()));
        }
        let n = body.len() as u32;
        let size = [(n >> 21) as u8 & 127, (n >> 14) as u8 & 127, (n >> 7) as u8 & 127, n as u8 & 127];
        let sound = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]].concat();
        [&b"ID3\x03\0\0"[..], &size, &body, &sound.repeat(4)].concat()
    }
    fn png(side: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::new(side, side).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_file_tells_its_name_and_album_and_shows_a_small_picture() {
        let file = song(Some(&png(900)));
        let tags = tags_in(Cursor::new(&file)).unwrap();
        assert_eq!(
            (tags.title.as_str(), tags.artist.as_str(), tags.album.as_str()),
            ("젖은 봉투", "연안 악단", "비 오는 밤")
        );
        let jpeg = picture_in(Cursor::new(&file)).unwrap();
        let shown = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((shown.width(), shown.height()), (SIDE, SIDE));
        assert!(picture_in(Cursor::new(song(None))).is_none());
        assert!(picture_in(Cursor::new(song(Some(b"no picture")))).is_none());
        assert!(tags_in(Cursor::new(b"not music at all")).is_none());
    }
}
