//! 백업/팩 zip 공용 도우미 (감사 S-02: 항목 수·JSON/파일/총 확장 크기·압축률·중복 경로 상한 적용)
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};

use serde::{de::DeserializeOwned, Serialize};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::error::{AppError, ErrorCode, Result};

/// ZIP 내 단일 JSON(manifest/data.json) 최대 허용 크기 (64 MiB)
pub const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;
/// ZIP 아카이브 최대 항목 수 (50,000개)
pub const MAX_ARCHIVE_ENTRIES: usize = 50_000;
/// ZIP 내 단일 파일 최대 압축 해제 크기 (2 GiB)
pub const MAX_SINGLE_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// `extract_prefix` 1회 호출당 누적 압축 해제 최대 크기 (4 GiB)
pub const MAX_TOTAL_EXTRACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// ZIP bomb 압축률 검사를 시작하는 최소 해제 크기 (1 MiB 미만 소형 텍스트는 압축률이 높아도 허용)
const COMPRESSION_RATIO_CHECK_MIN_BYTES: u64 = 1024 * 1024;
/// 허용 최대 압축률 (해제 크기 / 압축 크기)
const MAX_COMPRESSION_RATIO: u64 = 200;

fn check_compression_ratio(name: &str, uncompressed: u64, compressed: u64) -> Result<()> {
    if uncompressed < COMPRESSION_RATIO_CHECK_MIN_BYTES {
        return Ok(());
    }
    if compressed == 0 || uncompressed / compressed > MAX_COMPRESSION_RATIO {
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("아카이브 항목 압축률이 안전 상한({MAX_COMPRESSION_RATIO}배)을 초과했습니다: {name}"),
        ));
    }
    Ok(())
}

fn copy_entry_limited<R: Read>(entry: R, out: &Path, name: &str, max_bytes: u64) -> Result<u64> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = File::create(out)?;
    let mut limited = entry.take(max_bytes.saturating_add(1));
    let written = match std::io::copy(&mut limited, &mut f) {
        Ok(n) => n,
        Err(e) => {
            drop(f);
            let _ = std::fs::remove_file(out);
            return Err(e.into());
        }
    };
    if written > max_bytes {
        drop(f);
        let _ = std::fs::remove_file(out);
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("아카이브 항목 크기가 상한({max_bytes}바이트)을 초과했습니다: {name}"),
        ));
    }
    Ok(written)
}

/// 시스템 임시 폴더의 임시 파일. Windows에서는 백신이 방금 지운 임시 파일을 잡고 있으면 만들기가 잠깐
/// "액세스가 거부되었습니다"(os error 5)로 실패할 수 있어 몇 번 다시 해 본다 (동기화 중 가끔 실패하던 원인)
pub fn temp_file() -> std::io::Result<tempfile::NamedTempFile> {
    let mut wait = 10;
    loop {
        match tempfile::NamedTempFile::new() {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && wait <= 160 => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2;
            }
            r => return r,
        }
    }
}

pub fn zip_err(e: impl std::fmt::Display) -> AppError {
    AppError::archive(ErrorCode::ArchiveInvalid, e.to_string())
}

pub fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true)
}

pub fn write_json<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str, value: &impl Serialize) -> Result<()> {
    zip.start_file(name, options()).map_err(zip_err)?;
    let bytes = serde_json::to_vec_pretty(value)?;
    zip.write_all(&bytes)?;
    Ok(())
}

pub fn write_file<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str, source: &Path) -> Result<()> {
    zip.start_file(name, options()).map_err(zip_err)?;
    let mut f = File::open(source)?;
    std::io::copy(&mut f, zip)?;
    Ok(())
}

/// dir 아래 파일을 `prefix/상대경로`로 담는다. 담은 파일 수와 바이트를 돌려준다. 없는 폴더는 건너뜀.
pub fn write_dir<W: Write + Seek>(zip: &mut ZipWriter<W>, dir: &Path, prefix: &str) -> Result<(u64, u64)> {
    let mut stats = (0, 0);
    if !dir.is_dir() {
        return Ok(stats);
    }
    for path in walk_files(dir)? {
        let rel = path
            .strip_prefix(dir)
            .map_err(|e| AppError::internal(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        write_file(zip, &format!("{prefix}/{rel}"), &path)?;
        stats.0 += 1;
        stats.1 += std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    }
    Ok(stats)
}

/// 폴더 아래 모든 파일 (심볼릭 링크는 따라가지 않음)
pub fn walk_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                out.push(entry.path());
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn dir_size(dir: &Path) -> u64 {
    walk_files(dir)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

pub fn open_archive(path: &Path) -> Result<ZipArchive<File>> {
    let f = File::open(path).map_err(|e| AppError::io(format!("파일을 열 수 없습니다: {e}")))?;
    ZipArchive::new(f).map_err(zip_err)
}

pub fn read_json<R: Read + Seek, T: DeserializeOwned>(archive: &mut ZipArchive<R>, name: &str) -> Result<T> {
    read_json_with_limit(archive, name, MAX_JSON_BYTES)
}

pub fn read_json_with_limit<R: Read + Seek, T: DeserializeOwned>(archive: &mut ZipArchive<R>, name: &str, max_bytes: u64) -> Result<T> {
    let entry = archive
        .by_name(name)
        .map_err(|_| AppError::validation(format!("{name}이(가) 없습니다"), None))?;
    let declared_size = entry.size();
    let compressed_size = entry.compressed_size();
    if declared_size > max_bytes {
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("{name} 크기가 상한({max_bytes}바이트)을 초과했습니다"),
        ));
    }
    check_compression_ratio(name, declared_size, compressed_size)?;
    let mut buf = Vec::new();
    entry.take(max_bytes.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("{name} 크기가 상한({max_bytes}바이트)을 초과했습니다"),
        ));
    }
    check_compression_ratio(name, buf.len() as u64, compressed_size)?;
    serde_json::from_slice(&buf).map_err(|e| AppError::validation(format!("{name}을(를) 읽을 수 없습니다: {e}"), None))
}

/// zip 안의 상대 경로가 안전한지 (절대 경로, `..`, 드라이브 문자 거부)
pub fn safe_relative(name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    // ':'는 Windows 드라이브(C:)·대체 데이터 스트림(a.txt:x) 방지 — 다른 OS에서도 같은 판정이 되게 문자로 막는다
    let ok = !name.is_empty() && !name.contains(':') && p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if !ok {
        return Err(AppError::archive(ErrorCode::ArchiveUnsafePath, format!("잘못된 경로: {name}")));
    }
    Ok(p.to_path_buf())
}

/// `prefix/`로 시작하는 항목을 dest 아래에 푼다 (prefix는 떼고). 경로 탈출·중복 경로·크기/항목 수/압축률 초과를 거부한다.
pub fn extract_prefix<R: Read + Seek>(archive: &mut ZipArchive<R>, prefix: &str, dest: &Path) -> Result<u64> {
    extract_prefix_with_limits(archive, prefix, dest, MAX_ARCHIVE_ENTRIES, MAX_SINGLE_FILE_BYTES, MAX_TOTAL_EXTRACT_BYTES)
}

pub fn extract_prefix_with_limits<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    prefix: &str,
    dest: &Path,
    max_entries: usize,
    max_single_bytes: u64,
    max_total_bytes: u64,
) -> Result<u64> {
    if archive.len() > max_entries {
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("아카이브 항목 수({})가 상한({max_entries})을 초과했습니다", archive.len()),
        ));
    }
    let mut count = 0u64;
    let mut total_written = 0u64;
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let pre = format!("{}/", prefix.trim_end_matches('/'));
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_err)?;
        let name = entry.name().replace('\\', "/");
        let Some(rel) = name.strip_prefix(&pre) else { continue };
        if rel.is_empty() || entry.is_dir() {
            continue;
        }
        if entry.enclosed_name().is_none() {
            return Err(AppError::archive(ErrorCode::ArchiveUnsafePath, format!("잘못된 경로: {name}")));
        }
        let safe_rel = safe_relative(rel)?;
        if !seen_paths.insert(safe_rel.clone()) {
            return Err(AppError::archive(
                ErrorCode::ArchiveCorrupted,
                format!("아카이브에 중복된 경로가 있습니다: {name}"),
            ));
        }
        let declared_size = entry.size();
        let compressed_size = entry.compressed_size();
        if declared_size > max_single_bytes {
            return Err(AppError::archive(
                ErrorCode::ArchiveCorrupted,
                format!("아카이브 항목 크기가 상한({max_single_bytes}바이트)을 초과했습니다: {name}"),
            ));
        }
        check_compression_ratio(&name, declared_size, compressed_size)?;
        let remaining = max_total_bytes.saturating_sub(total_written);
        let entry_limit = max_single_bytes.min(remaining);
        let out = dest.join(safe_rel);
        let written = copy_entry_limited(entry, &out, &name, entry_limit)?;
        check_compression_ratio(&name, written, compressed_size).inspect_err(|_| {
            let _ = std::fs::remove_file(&out);
        })?;
        total_written = total_written.saturating_add(written);
        count += 1;
    }
    Ok(count)
}

/// 이름 하나를 파일로 푼다 (단일 파일 크기·압축률 상한 적용)
pub fn extract_file<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str, out: &Path) -> Result<()> {
    let entry = archive
        .by_name(name)
        .map_err(|_| AppError::validation(format!("{name}이(가) 없습니다"), None))?;
    let declared_size = entry.size();
    let compressed_size = entry.compressed_size();
    if declared_size > MAX_SINGLE_FILE_BYTES {
        return Err(AppError::archive(
            ErrorCode::ArchiveCorrupted,
            format!("아카이브 항목 크기가 상한({MAX_SINGLE_FILE_BYTES}바이트)을 초과했습니다: {name}"),
        ));
    }
    check_compression_ratio(name, declared_size, compressed_size)?;
    let written = copy_entry_limited(entry, out, name, MAX_SINGLE_FILE_BYTES)?;
    check_compression_ratio(name, written, compressed_size).inspect_err(|_| {
        let _ = std::fs::remove_file(out);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn make_zip(entries: &[(&str, &[u8])]) -> ZipArchive<Cursor<Vec<u8>>> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = ZipWriter::new(&mut buf);
            for (name, bytes) in entries {
                z.start_file(*name, options()).unwrap();
                z.write_all(bytes).unwrap();
            }
            z.finish().unwrap();
        }
        buf.set_position(0);
        ZipArchive::new(buf).unwrap()
    }

    #[test]
    fn rejects_unsafe_paths() {
        assert!(safe_relative("a/b.png").is_ok());
        for bad in ["../x", "/etc/passwd", "a/../../x", "C:/x", ""] {
            assert!(safe_relative(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn enforces_json_size_limit_duplicate_paths_and_total_extract_limit() {
        // 1) JSON 크기 상한 초과 거부
        let big_json = format!("{{\"k\":\"{}\"}}", "a".repeat(256));
        let mut z = make_zip(&[("data.json", big_json.as_bytes())]);
        let err = read_json_with_limit::<_, serde_json::Value>(&mut z, "data.json", 64).unwrap_err();
        assert!(matches!(
            err,
            AppError::Archive {
                code: ErrorCode::ArchiveCorrupted,
                ..
            }
        ));

        // 2) 슬래시/백슬래시 정규화 후 충돌하는 중복 경로 거부
        let tmp = tempfile::tempdir().unwrap();
        let mut z_dup = make_zip(&[("files/a.txt", b"1"), ("files\\a.txt", b"2")]);
        let err = extract_prefix(&mut z_dup, "files", tmp.path()).unwrap_err();
        assert!(matches!(
            err,
            AppError::Archive {
                code: ErrorCode::ArchiveCorrupted,
                ..
            }
        ));

        // 3) 누적 확장 크기 상한 초과 거부 및 부분 파일 정리
        let tmp2 = tempfile::tempdir().unwrap();
        let mut z_total = make_zip(&[("files/a.bin", &[1u8; 60]), ("files/b.bin", &[2u8; 60])]);
        let err = extract_prefix_with_limits(&mut z_total, "files", tmp2.path(), 100, 100, 100).unwrap_err();
        assert!(matches!(
            err,
            AppError::Archive {
                code: ErrorCode::ArchiveCorrupted,
                ..
            }
        ));
        assert!(!tmp2.path().join("b.bin").exists(), "상한 초과로 거부된 파일은 남아있지 않아야 함");
    }
}
