//! Hides and restores the native taskbar ("headless Explorer" mode).
//!
//! The taskbar is switched to auto-hide (to free the work area) and then
//! hidden. Its original state is saved to disk so the supervisor can restore
//! it even after a crash.

use std::path::PathBuf;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOWNA,
};

fn state_file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Lunar")
        .join("taskbar_state")
}

fn primary() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok().filter(|h| !h.is_invalid())
}

fn secondaries() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "Shell_SecondaryTrayWnd" {
            let out = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
            out.push(hwnd);
        }
        BOOL(1)
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn all() -> Vec<HWND> {
    let mut v: Vec<HWND> = primary().into_iter().collect();
    v.extend(secondaries());
    v
}

fn appbar_state(tray: HWND) -> u32 {
    let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: tray, ..Default::default() };
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32 }
}

fn set_appbar_state(tray: HWND, state: u32) {
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: tray,
        lParam: LPARAM(state as isize),
        ..Default::default()
    };
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Hides the native taskbar on every monitor.
pub fn hide() {
    let Some(tray) = primary() else {
        log::warn!("Shell_TrayWnd not found; is Explorer running?");
        return;
    };
    let file = state_file();
    if !file.exists() {
        let state = appbar_state(tray);
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&file, state.to_string());
        log::info!("saved original taskbar state: {state}");
    }
    set_appbar_state(tray, ABS_AUTOHIDE);
    for h in all() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

/// Puts the native taskbar back the way it was before Lunar.
pub fn restore() {
    let file = state_file();
    let state =
        std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(ABS_ALWAYSONTOP);
    if let Some(tray) = primary() {
        set_appbar_state(tray, state);
    }
    for h in all() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
    let _ = std::fs::remove_file(&file);
    log::info!("native taskbar restored (state {state})");
}

/// True if any part of the native taskbar is visible again.
pub fn any_visible() -> bool {
    all().into_iter().any(|h| unsafe { IsWindowVisible(h) }.as_bool())
}
