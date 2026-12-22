//! Pieces of other devices, kept so that only what changed is fetched. The rest can always be
//! fetched again.
use super::*;
use crate::fs_confined::Directory;

fn dir(data_dir: &Path) -> Result<Directory> {
    Directory::open(data_dir)?.child("sync-pieces")
}
pub(super) fn put(data_dir: &Path, bytes: &[u8]) -> Result<Piece> {
    let piece = Piece {
        sha256: sha(bytes),
        byte_len: bytes.len(),
    };
    if get(data_dir, &piece).is_err() {
        dir(data_dir)?.write(&piece.sha256, bytes, true)?;
    }
    Ok(piece)
}
pub(super) fn get(data_dir: &Path, piece: &Piece) -> Result<Vec<u8>> {
    let bytes = dir(data_dir)?.read(&piece.sha256, piece.byte_len)?;
    if sha(&bytes) != piece.sha256 {
        return Err(INTEGRITY);
    }
    Ok(bytes)
}
pub(super) fn keep_only(data_dir: &Path, wanted: &HashSet<String>) -> Result<()> {
    let dir = dir(data_dir)?;
    for name in dir.list(usize::MAX)? {
        if !wanted.contains(&name) {
            dir.delete(&name)?;
        }
    }
    Ok(())
}
