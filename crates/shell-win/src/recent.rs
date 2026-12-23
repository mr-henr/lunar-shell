//! Recently opened files, as Windows records them: the shortcuts in the
//! user's Recent items folder (`%APPDATA%\Microsoft\Windows\Recent`).

use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// One recent item: what the shortcut points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    pub path: String,
    pub is_dir: bool,
}

fn recent_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| Path::new(&a).join(r"Microsoft\Windows\Recent"))
}

/// Up to `max` recent files and folders, newest first. Items that no longer
/// exist and network paths (which could stall) are left out. Blocks; call
/// from a worker thread.
pub fn list(max: usize) -> Vec<RecentItem> {
    let Some(dir) = recent_dir() else { return Vec::new() };
    let Ok(read) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut links: Vec<(std::time::SystemTime, PathBuf)> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.0));

    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mut out: Vec<RecentItem> = Vec::new();
    if let Ok(link) = unsafe { CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) } {
        if let Ok(file) = link.cast::<IPersistFile>() {
            for (_, lnk) in links {
                if out.len() >= max {
                    break;
                }
                let Some(target) = resolve(&link, &file, &lnk) else { continue };
                if target.starts_with(r"\\") || out.iter().any(|i| i.path.eq_ignore_ascii_case(&target)) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&target) else { continue };
                out.push(RecentItem { path: target, is_dir: meta.is_dir() });
            }
        }
    }
    if com {
        unsafe { CoUninitialize() };
    }
    out
}

/// The target path of shortcut `lnk`, without resolving moved targets
/// (which could search the disk).
fn resolve(link: &IShellLinkW, file: &IPersistFile, lnk: &Path) -> Option<String> {
    unsafe { file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ) }.ok()?;
    let mut buf = [0u16; 1024];
    unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), 0) }.ok()?;
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
}

/// Where shortcut `lnk` points and its arguments, or None when it has no
/// file target (for example a Store app shortcut). Works on any COM
/// apartment.
pub fn link_target(lnk: &Path) -> Option<(String, String)> {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let target =
        unsafe { CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok().and_then(|link| {
            let file = link.cast::<IPersistFile>().ok()?;
            let target = resolve(&link, &file, lnk)?;
            let mut buf = [0u16; 1024];
            let _ = unsafe { link.GetArguments(&mut buf) };
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some((target, String::from_utf16_lossy(&buf[..n])))
        });
    if com {
        unsafe { CoUninitialize() };
    }
    target
}
