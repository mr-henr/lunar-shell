//! The Recycle Bin: whether it holds anything, sending files to it and
//! emptying it.

use crate::wide;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING,
    FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};

/// Shell parsing name of the Recycle Bin, for its icon.
pub const PARSING_NAME: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// True when no drive's Recycle Bin holds anything.
pub fn is_empty() -> bool {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) } {
        Ok(()) => info.i64NumItems == 0,
        Err(_) => true,
    }
}

/// The list SHFileOperation takes: each path ends with a NUL, the list
/// with a second one.
fn double_nul_list(paths: &[PathBuf]) -> Vec<u16> {
    let mut list = Vec::new();
    for p in paths {
        let w = wide(&p.to_string_lossy());
        list.extend_from_slice(&w[..w.len() - 1]);
        list.push(0);
    }
    list.push(0);
    list
}

/// Moves `paths` to the Recycle Bin. Windows warns before deleting for
/// good what cannot be recycled (a network drive, a file too large).
pub fn move_to_bin(owner: HWND, paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let from = double_nul_list(paths);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: owner,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.fAnyOperationsAborted.as_bool() {
        log::warn!("recycle: {} item(s) not moved (code {rc})", paths.len());
        return false;
    }
    log::info!("recycle: moved {} item(s) to the Recycle Bin", paths.len());
    true
}

/// Empties the Recycle Bin, after Windows' own confirmation.
pub fn empty(owner: HWND) {
    if let Err(e) = unsafe { SHEmptyRecycleBinW(Some(owner), PCWSTR::null(), 0) } {
        log::info!("recycle: not emptied ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_list_ends_with_two_nuls() {
        let list = double_nul_list(&[PathBuf::from("a"), PathBuf::from("bc")]);
        assert_eq!(list, vec![b'a' as u16, 0, b'b' as u16, b'c' as u16, 0, 0]);
    }
}
