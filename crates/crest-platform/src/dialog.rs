//! Native "open file" dialog (Windows Common Item Dialog).

use crate::Result;
use std::path::PathBuf;

/// Image types WIC can decode out of the box.
pub const IMAGE_PATTERNS: &str = "*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff;*.ico;*.jxr";

/// Shows the dialog modal to `owner` (a window handle, 0 = none).
/// `Ok(None)` when the user cancels.
#[cfg(windows)]
pub fn open_file(
    owner: isize,
    title: &str,
    filter_name: &str,
    patterns: &str,
) -> Result<Option<PathBuf>> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, SIGDN_FILESYSPATH,
    };

    unsafe {
        // The UI thread is normally already an STA (winit sets up OLE).
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let name = HSTRING::from(filter_name);
        let spec = HSTRING::from(patterns);
        let all_name = HSTRING::from("Alle Dateien");
        let all_spec = HSTRING::from("*.*");
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name.as_ptr()),
                pszSpec: PCWSTR(spec.as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(all_name.as_ptr()),
                pszSpec: PCWSTR(all_spec.as_ptr()),
            },
        ])?;
        dialog.SetTitle(&HSTRING::from(title))?;
        let opts = dialog.GetOptions()?;
        dialog.SetOptions(opts | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        match dialog.Show(HWND(owner as *mut _)) {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let item = dialog.GetResult()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = p
            .to_string()
            .map_err(|e| crate::PlatformError::Os(e.to_string()));
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(Some(PathBuf::from(path?)))
    }
}

#[cfg(not(windows))]
pub fn open_file(
    _owner: isize,
    _title: &str,
    _filter_name: &str,
    _patterns: &str,
) -> Result<Option<PathBuf>> {
    Err(crate::PlatformError::Unsupported)
}
