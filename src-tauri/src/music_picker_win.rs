//! Shell dialogs own their apartment for the lifetime of one request.
use crate::music::Result;
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, RPC_E_CHANGED_MODE},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, ShellExecuteW, FOS_ALLOWMULTISELECT,
                FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

const FAILED: &str = "MUSIC_PICKER_FAILED";
struct CoUninitGuard;
impl Drop for CoUninitGuard {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful initialization on this thread.
        unsafe { CoUninitialize() }
    }
}
fn path(item: IShellItem) -> windows::core::Result<String> {
    // SAFETY: Shell allocates a NUL-terminated string with the COM task allocator.
    unsafe {
        let ptr = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let value = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        Ok(value?)
    }
}
fn show(folder: bool) -> windows::core::Result<Vec<String>> {
    // SAFETY: all interface pointers stay on this dedicated STA and drop before the guard.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        if init == RPC_E_CHANGED_MODE {
            return Err(init.into());
        }
        init.ok()?;
        let _guard = CoUninitGuard;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        if folder {
            dialog.SetOptions(FOS_PICKFOLDERS | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        } else {
            dialog.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("Audio"),
                pszSpec: w!("*.mp3;*.ogg;*.oga;*.opus;*.wav;*.flac;*.m4a;*.aac;*.webm"),
            }])?;
        }
        if let Err(e) = dialog.Show(None) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(vec![]);
            }
            return Err(e);
        }
        let items = dialog.GetResults()?;
        (0..items.GetCount()?).map(|i| path(items.GetItemAt(i)?)).collect()
    }
}
pub async fn pick(folder: bool) -> Result<Vec<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(show(folder).map_err(|_| FAILED));
    });
    rx.await.map_err(|_| FAILED)?
}
fn save_dialog(name: &str) -> windows::core::Result<Option<String>> {
    // SAFETY: the dialog, shell item and guard all stay on this dedicated STA.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let _guard = CoUninitGuard;
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT)?;
        if name.ends_with(".epub") {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("EPUB"),
                pszSpec: w!("*.epub"),
            }])?;
            dialog.SetDefaultExtension(w!("epub"))?;
        }
        dialog.SetFileName(&HSTRING::from(name))?;
        if let Err(e) = dialog.Show(None) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(e);
        }
        path(dialog.GetResult()?).map(Some)
    }
}

pub async fn save_as(name: String) -> Result<Option<String>> {
    const FAILED: &str = "FILE_SAVE_ERROR";
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(save_dialog(&name).map_err(|_| FAILED));
        })
        .map_err(|_| FAILED)?;
    rx.await.map_err(|_| FAILED)?
}

pub fn open_external(video_id: &str, start: Option<u32>) -> Result<()> {
    let url = HSTRING::from(crate::music::external_url(video_id, start)?);
    // SAFETY: the only argument is a canonical, validated HTTPS URL.
    let result = unsafe { ShellExecuteW(None, w!("open"), &url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if result.0 as isize <= 32 {
        return Err("MUSIC_OPEN_FAILED");
    }
    Ok(())
}
