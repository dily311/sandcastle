use super::*;
use std::{
    fs::OpenOptions,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    sync::Arc,
};
use windows_sys::{
    Wdk::{Foundation::OBJECT_ATTRIBUTES, Storage::FileSystem as nt},
    Win32::{
        Foundation::{
            RtlNtStatusToDosError, OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE,
            STATUS_FILE_IS_A_DIRECTORY, STATUS_IO_REPARSE_TAG_NOT_HANDLED, STATUS_NOT_A_DIRECTORY,
            STATUS_REPARSE_POINT_ENCOUNTERED, STATUS_REPARSE_POINT_NOT_RESOLVED,
            STATUS_STOPPED_ON_SYMLINK, UNICODE_STRING,
        },
        Storage::FileSystem::*,
        System::IO::IO_STATUS_BLOCK,
    },
};

#[derive(Clone)]
pub(super) struct Dir {
    handles: Vec<Arc<File>>,
}

// Open relative to a pinned handle. OBJ_DONT_REPARSE covers every intermediate
// component, including traversable ancestors we cannot open for enumeration.
fn relative(
    parent: &File,
    name: &Path,
    access: u32,
    share: u32,
    disposition: u32,
    kind: u32,
) -> Result<File> {
    let mut buf: Vec<u16> = name.as_os_str().encode_wide().collect();
    let len = u16::try_from(buf.len() * 2).map_err(|_| UNSAFE)?;
    let text = UNICODE_STRING {
        Length: len,
        MaximumLength: len,
        Buffer: buf.as_mut_ptr(),
    };
    let attr = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &text,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        ..Default::default()
    };
    let mut handle = std::ptr::null_mut();
    let mut ios = IO_STATUS_BLOCK::default();
    // SAFETY: text, attributes, parent and output storage live through synchronous open.
    let status = unsafe {
        nt::NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &attr,
            &mut ios,
            std::ptr::null(),
            0,
            share,
            disposition,
            kind | nt::FILE_OPEN_REPARSE_POINT | nt::FILE_SYNCHRONOUS_IO_NONALERT,
            std::ptr::null(),
            0,
        )
    };
    if status < 0 {
        if matches!(
            status,
            STATUS_REPARSE_POINT_ENCOUNTERED
                | STATUS_REPARSE_POINT_NOT_RESOLVED
                | STATUS_STOPPED_ON_SYMLINK
                | STATUS_IO_REPARSE_TAG_NOT_HANDLED
                | STATUS_FILE_IS_A_DIRECTORY
                | STATUS_NOT_A_DIRECTORY
        ) {
            return Err(UNSAFE);
        }
        // SAFETY: pure NTSTATUS conversion.
        let err = io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(status) } as i32);
        return Err(err.into());
    }
    // SAFETY: successful NtCreateFile transferred one new handle to us.
    Ok(unsafe { File::from_raw_handle(handle) })
}
const SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
impl Dir {
    fn parent(&self) -> Result<&File> {
        self.handles.last().map(Arc::as_ref).ok_or(UNSAFE)
    }
    pub(super) fn root(path: &Path) -> Result<Self> {
        Self::root_readonly(path).map_err(directory_error)
    }
    pub(super) fn root_readonly(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(UNSAFE);
        }
        let (mut volume, mut relative) = (PathBuf::new(), PathBuf::new());
        for c in path.components() {
            match c {
                Component::Prefix(_) | Component::RootDir => volume.push(c),
                Component::Normal(s) => {
                    leaf(s.to_str().ok_or(UNSAFE)?)?;
                    relative.push(s);
                }
                _ => return Err(UNSAFE),
            }
        }
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(SHARE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(volume)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(UNSAFE);
        }
        let root = Self {
            handles: vec![Arc::new(file)],
        };
        if relative.as_os_str().is_empty() {
            return Ok(root);
        }
        root.subdir(&relative, false)
    }
    fn subdir(&self, name: &Path, create: bool) -> Result<Self> {
        let file = relative(
            self.parent()?,
            name,
            FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY,
            SHARE,
            if create {
                nt::FILE_OPEN_IF
            } else {
                nt::FILE_OPEN
            },
            nt::FILE_DIRECTORY_FILE,
        )?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(UNSAFE);
        }
        let mut child = self.clone();
        child.handles.push(Arc::new(file));
        Ok(child)
    }
    pub(super) fn child(&self, name: &str, create: bool) -> Result<Self> {
        self.subdir(Path::new(name), create)
            .map_err(directory_error)
    }
    pub(super) fn child_readonly(&self, name: &str) -> Result<Self> {
        self.subdir(Path::new(name), false)
    }
    pub(super) fn canonical(&self) -> Result<PathBuf> {
        let mut buf = vec![0u16; 32768];
        // SAFETY: buffer length is supplied in UTF-16 code units.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                self.parent()?.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                0,
            )
        } as usize;
        if n == 0 || n >= buf.len() {
            return Err(UNSAFE);
        }
        Ok(PathBuf::from(
            String::from_utf16(&buf[..n]).map_err(|_| UNSAFE)?,
        ))
    }
    pub(super) fn list(&self, max: usize) -> Result<Vec<String>> {
        let mut out = vec![];
        let mut buf = [0u64; 8192];
        let mut class = FileIdBothDirectoryRestartInfo;
        loop {
            // SAFETY: aligned storage is writable for the entire advertised length.
            if unsafe {
                GetFileInformationByHandleEx(
                    self.parent()?.as_raw_handle(),
                    class,
                    buf.as_mut_ptr().cast(),
                    size_of_val(&buf) as u32,
                )
            } == 0
            {
                let e = io::Error::last_os_error();
                if e.raw_os_error() == Some(18) {
                    return Ok(out);
                }
                return Err(e.into());
            }
            class = FileIdBothDirectoryInfo;
            let mut offset = 0;
            loop {
                if offset + size_of::<FILE_ID_BOTH_DIR_INFO>() > size_of_val(&buf)
                    || offset % 8 != 0
                {
                    return Err(UNSAFE);
                }
                // SAFETY: the record header is aligned and within the returned page.
                let row = unsafe { &*buf.as_ptr().add(offset / 8).cast::<FILE_ID_BOTH_DIR_INFO>() };
                let start = offset + std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
                let len = row.FileNameLength as usize;
                if len > size_of_val(&buf) - start || !len.is_multiple_of(2) {
                    return Err(UNSAFE);
                }
                // SAFETY: the variable-length UTF-16 tail is bounded by the page.
                let text = unsafe {
                    std::slice::from_raw_parts(buf.as_ptr().cast::<u16>().add(start / 2), len / 2)
                };
                let name = String::from_utf16(text).map_err(|_| UNSAFE)?;
                if name != "." && name != ".." {
                    if out.len() >= max {
                        return Err(crate::invalid());
                    }
                    out.push(name);
                }
                if row.NextEntryOffset == 0 {
                    break;
                }
                offset += row.NextEntryOffset as usize;
            }
        }
    }
    fn open_file(&self, name: &str, delete: bool) -> Result<File> {
        let file = relative(
            self.parent()?,
            Path::new(name),
            FILE_GENERIC_READ | if delete { DELETE } else { 0 },
            FILE_SHARE_READ,
            nt::FILE_OPEN,
            nt::FILE_NON_DIRECTORY_FILE,
        )?;
        let meta = file.metadata()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(UNSAFE);
        }
        // SAFETY: the file owns the handle and info points to a full writable struct.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if info.nNumberOfLinks != 1 {
            return Err(UNSAFE);
        }
        Ok(file)
    }
    pub(super) fn file(&self, name: &str) -> Result<File> {
        self.open_file(name, false)
    }
    pub(super) fn create(&self, temp: &str) -> Result<File> {
        relative(
            self.parent()?,
            Path::new(temp),
            FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE,
            0,
            nt::FILE_CREATE,
            nt::FILE_NON_DIRECTORY_FILE,
        )
    }
    pub(super) fn publish(
        &self,
        file: &File,
        _temp: &str,
        name: &str,
        replace: bool,
    ) -> PublishOutcome {
        let Some(last) = self.handles.last() else {
            return PublishOutcome::FailedBeforePublish(UNSAFE);
        };
        let parent = last.as_raw_handle();
        let encoded: Vec<u16> = name.encode_utf16().collect();
        if encoded.len() > 255 {
            return PublishOutcome::FailedBeforePublish(UNSAFE);
        }
        let length = size_of::<FILE_RENAME_INFO>() + encoded.len() * 2;
        // Use word-aligned storage for FILE_RENAME_INFO and its trailing UTF-16 buffer.
        let mut storage = vec![0usize; length.div_ceil(size_of::<usize>())];
        let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: storage spans the struct plus the encoded name. Both handles
        // and storage remain valid for the entire synchronous operation.
        let status = unsafe {
            (*info).Anonymous.ReplaceIfExists = replace;
            (*info).RootDirectory = parent;
            (*info).FileNameLength = (encoded.len() * 2) as u32;
            std::ptr::copy_nonoverlapping(
                encoded.as_ptr(),
                std::ptr::addr_of_mut!((*info).FileName).cast(),
                encoded.len(),
            );
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileRenameInfo,
                info.cast(),
                length as u32,
            )
        };
        if status == 0 {
            let mut err = io::Error::last_os_error();
            if err.raw_os_error() == Some(87) {
                // Some Win32 builds reject a non-null RootDirectory. Use the
                // native equivalent with the same pinned parent and leaf.
                let mut ios = IO_STATUS_BLOCK::default();
                // SAFETY: FILE_RENAME_INFO has the native header layout. Both
                // handles and the variable-length buffer remain live.
                let code = unsafe {
                    nt::NtSetInformationFile(
                        file.as_raw_handle(),
                        &mut ios,
                        info.cast(),
                        length as u32,
                        nt::FileRenameInformation,
                    )
                };
                if code >= 0 {
                    return match self.flush(file) {
                        Ok(()) => PublishOutcome::Published,
                        Err(e) => PublishOutcome::FailedAfterPublish(e),
                    };
                }
                // SAFETY: pure NTSTATUS conversion.
                err = io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(code) } as i32);
            }
            if !replace && err.kind() == io::ErrorKind::AlreadyExists {
                return PublishOutcome::AlreadyExists;
            }
            return PublishOutcome::FailedBeforePublish(err.into());
        }
        match self.flush(file) {
            Ok(()) => PublishOutcome::Published,
            Err(e) => PublishOutcome::FailedAfterPublish(e),
        }
    }
    fn flush(&self, file: &File) -> Result<()> {
        let parent = self.parent()?.as_raw_handle();
        file.sync_all()?;
        #[cfg(test)]
        super::check_test_flush_fault()?;
        // SAFETY: parent is borrowed from the retained directory handle.
        if unsafe { FlushFileBuffers(parent) } == 0 {
            let err = io::Error::last_os_error();
            if !matches!(err.raw_os_error(), Some(1 | 5 | 6 | 50 | 87)) {
                return Err(err.into());
            }
        }
        Ok(())
    }
    fn remove(file: &File) -> Result<()> {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: pointer and length describe a live FILE_DISPOSITION_INFO.
        if unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&info as *const FILE_DISPOSITION_INFO).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
    pub(super) fn delete(&self, name: &str) -> Result<()> {
        Self::remove(&self.open_file(name, true)?)
    }
    pub(super) fn cleanup(&self, file: &File, _temp: &str) {
        let _ = Self::remove(file);
    }
}
