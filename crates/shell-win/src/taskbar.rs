//! Hides and restores the native taskbar ("headless Explorer" mode).
//!
//! The taskbar is switched to auto-hide (to free the work area) and then
//! hidden. Its original state is saved to disk so the supervisor can restore
//! it even after a crash.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, ShowWindow, EVENT_OBJECT_SHOW,
    OBJID_WINDOW, SW_HIDE, SW_SHOWNA, WINEVENT_OUTOFCONTEXT,
};

fn state_file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Lunar")
        .join("taskbar_state")
}

/// Explorer's taskbar. Lunar's own tray host uses the same class, so the
/// window must belong to another process.
fn primary() -> Option<HWND> {
    crate::tray::explorer_tray()
        .or_else(|| unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok().filter(|h| !h.is_invalid()))
        .filter(|&h| {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            pid != std::process::id()
        })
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
    stop_guard();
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

static GUARD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// The guard watches every process: Explorer had no taskbar yet when
/// Lunar started (Lunar starts at sign-in before Explorer).
static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn is_tray_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

unsafe extern "system" fn on_show(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object == OBJID_WINDOW.0 && !hwnd.is_invalid() && is_tray_class(hwnd) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        if WAITING.swap(false, Ordering::Relaxed) && primary().is_some() {
            // Explorer's taskbar just appeared: hide it for good and watch
            // only Explorer from now on.
            log::info!("Explorer's taskbar appeared; hiding it");
            hide();
            stop_guard();
            start_guard();
        }
    }
}

/// Re-hides the native taskbar the moment Explorer shows it again (for
/// example when the mouse touches the screen edge). Event driven: costs
/// nothing while nothing happens. The calling thread must pump messages.
pub fn start_guard() {
    if GUARD.load(Ordering::Relaxed) != 0 {
        return;
    }
    // Without Explorer's taskbar yet, watch every process until it shows.
    let mut pid = 0u32;
    match primary() {
        Some(tray) => unsafe {
            GetWindowThreadProcessId(tray, Some(&mut pid));
        },
        None => {
            log::info!("waiting for Explorer's taskbar, to hide it as soon as it shows");
            WAITING.store(true, Ordering::Relaxed);
        }
    }
    let hook = unsafe {
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, 0, WINEVENT_OUTOFCONTEXT)
    };
    if hook.is_invalid() {
        log::warn!("could not watch the native taskbar");
        return;
    }
    GUARD.store(hook.0 as isize, Ordering::Relaxed);
}

/// Stops re-hiding the native taskbar.
pub fn stop_guard() {
    WAITING.store(false, Ordering::Relaxed);
    let h = GUARD.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(h as *mut _));
        }
    }
}
