//! Opening apps and files through the Windows shell.

use crate::wide;
use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::{ShellExecuteW, SE_ERR_ACCESSDENIED};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `path` with `args`, like a double click. Returns false if Windows refuses.
pub fn open(path: &str, args: Option<&str>) -> bool {
    // Control Panel items have no "open" command of their own: control.exe
    // shows them.
    if args.is_none() && path.to_ascii_lowercase().ends_with(".cpl") {
        return open("control.exe", Some(&format!("\"{path}\"")));
    }
    let p = wide(path);
    let a = args.map(wide);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(p.as_ptr()),
            a.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let ok = result.0 as isize > 32;
    if !ok {
        log::warn!("could not open {path}");
    }
    ok
}

/// Starts `path` as administrator: Windows asks for consent (UAC) first.
pub fn run_as_admin(path: &str) -> bool {
    let p = wide(path);
    let result =
        unsafe { ShellExecuteW(None, w!("runas"), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    let ok = result.0 as isize > 32;
    if !ok {
        log::info!("run as administrator of {path} was cancelled or failed");
    }
    ok
}

/// What came of [`run`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    Yes,
    /// The administrator prompt was declined.
    Declined,
    No,
}

/// Runs `file` with `args` in `folder`, like Windows' run box.
pub fn run(file: &str, args: Option<&str>, admin: bool, folder: Option<&str>) -> Started {
    let (f, a, d) = (wide(file), args.map(wide), folder.map(wide));
    let or_null = |v: &Option<Vec<u16>>| v.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    // No verb: each kind of file has its own default one.
    let verb = if admin { w!("runas") } else { PCWSTR::null() };
    let result = unsafe { ShellExecuteW(None, verb, PCWSTR(f.as_ptr()), or_null(&a), or_null(&d), SW_SHOWNORMAL) };
    match result.0 as isize {
        n if n > 32 => Started::Yes,
        n if admin && n == SE_ERR_ACCESSDENIED as isize => Started::Declined,
        n => {
            log::warn!("run: Windows refused with {n}");
            Started::No
        }
    }
}

/// The user's folder, where the run box starts programs.
pub fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok()
}

/// Opens File Explorer with `path` selected.
pub fn show_in_folder(path: &str) -> bool {
    let args = format!("/select,\"{path}\"");
    open("explorer.exe", Some(&args))
}
