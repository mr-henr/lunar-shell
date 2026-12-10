//! Windows' common dialogs.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

/// Asks for a folder. `None` when cancelled.
pub fn pick_folder(owner: HWND) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

/// Asks for any file or program. `None` when cancelled.
pub fn pick_file(owner: HWND) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

/// Asks for a picture file (JPEG, PNG, BMP, GIF, WebP, HEIC). `None` when
/// cancelled.
pub fn pick_picture(owner: HWND, title: &str) -> Option<String> {
    let title = crate::wide(title);
    let filters = [
        COMDLG_FILTERSPEC { pszName: w!("Images"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.heic") },
        COMDLG_FILTERSPEC { pszName: w!("*.*"), pszSpec: w!("*.*") },
    ];
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        dialog.SetFileTypes(&filters).ok()?;
        dialog.SetTitle(PCWSTR(title.as_ptr())).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

/// The Windows account picture of the signed-in user, as a file path
/// (Windows keeps a copy in the temporary folder). `None` without one.
pub fn account_picture() -> Option<String> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    // SHGetUserPicturePath, exported by ordinal only.
    type GetPicture = unsafe extern "system" fn(PCWSTR, u32, *mut u16, u32) -> windows::core::HRESULT;
    const SGUPP_CREATEPICTURESDIR: u32 = 0x8000_0000;
    unsafe {
        let shell = GetModuleHandleW(w!("shell32.dll")).or_else(|_| LoadLibraryW(w!("shell32.dll"))).ok()?;
        let proc = GetProcAddress(shell, windows::core::PCSTR(261 as *const u8))?;
        let get: GetPicture = std::mem::transmute(proc);
        let mut buf = [0u16; 260];
        get(PCWSTR::null(), SGUPP_CREATEPICTURESDIR, buf.as_mut_ptr(), buf.len() as u32).ok().ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buf[..len]);
        std::path::Path::new(&path).is_file().then_some(path)
    }
}
