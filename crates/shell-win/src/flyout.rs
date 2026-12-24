//! Windows' own volume and brightness indicator, hidden while the island
//! shows both.
//!
//! On Windows 10 (and the first Windows 11) one window of Explorer draws it:
//! class `NativeHWNDHost` with a `DirectUIHWND` child. Explorer creates it on
//! the first use of a volume or brightness key and then only shows and hides
//! it, so minimizing it once keeps it out of sight: showing a minimized
//! window leaves it minimized. No setting of Windows changes, and nothing
//! has to be recorded: a minimized indicator is one Lunar minimized.
//!
//! From Windows 11 22H2 on the indicator lives in a XAML window that shares
//! its class with Alt+Tab and Snap, so it is left alone.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetShellWindow, GetWindowThreadProcessId, IsIconic, IsWindow, ShowWindow,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, OBJID_WINDOW, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT,
};

/// The indicator, once found.
static HOST: AtomicIsize = AtomicIsize::new(0);
/// The hook that waits for Explorer to create it.
static WAIT: AtomicIsize = AtomicIsize::new(0);
/// The Explorer process [`WAIT`] listens to.
static WAIT_PID: AtomicIsize = AtomicIsize::new(0);

/// The z-order band of the indicator, above the lock screen
/// (`ZBID_ABOVELOCK_UX`).
const BAND_ABOVE_LOCK: u32 = 18;

fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The process of Explorer's desktop, 0 while it is not running.
fn explorer() -> u32 {
    let shell = unsafe { GetShellWindow() };
    if shell.is_invalid() {
        0
    } else {
        owner(shell)
    }
}

/// The band `hwnd` is in; `None` where Windows does not say.
fn band(hwnd: HWND) -> Option<u32> {
    type GetWindowBand = unsafe extern "system" fn(HWND, *mut u32) -> BOOL;
    let user32 = unsafe { GetModuleHandleW(w!("user32.dll")) }.ok()?;
    let f = unsafe { GetProcAddress(user32, windows::core::s!("GetWindowBand")) }?;
    // SAFETY: the signature of this undocumented but long-lived export.
    let f: GetWindowBand = unsafe { std::mem::transmute(f) };
    let mut band = 0;
    unsafe { f(hwnd, &mut band) }.as_bool().then_some(band)
}

/// Explorer's indicator. `EnumWindows` leaves windows of its band out;
/// `FindWindowExW` does not.
fn find() -> Option<HWND> {
    let explorer = explorer();
    if explorer == 0 {
        return None;
    }
    let mut last = None;
    // Bounded: windows may come and go during the walk.
    for _ in 0..64 {
        let host = unsafe { FindWindowExW(None, last, w!("NativeHWNDHost"), None) }.ok().filter(|h| !h.is_invalid())?;
        let drawn = unsafe { FindWindowExW(Some(host), None, w!("DirectUIHWND"), None) }.is_ok_and(|h| !h.is_invalid());
        if drawn && owner(host) == explorer && band(host).is_none_or(|b| b == BAND_ABOVE_LOCK) {
            return Some(host);
        }
        last = Some(host);
    }
    None
}

/// The indicator already found, while it still exists.
fn known() -> Option<HWND> {
    let host = HWND(HOST.load(Ordering::Relaxed) as *mut _);
    (!host.is_invalid() && unsafe { IsWindow(Some(host)) }.as_bool()).then_some(host)
}

/// Keeps Windows' indicator hidden. Call it again now and then (it costs a
/// couple of window queries): Explorer may restart, or may not have created
/// the indicator yet. The calling thread must pump messages.
pub fn hide() {
    // It shows over the lock screen: not touched there.
    if crate::session::locked() {
        return;
    }
    let Some(host) = known().or_else(find) else {
        HOST.store(0, Ordering::Relaxed);
        wait();
        return;
    };
    stop_waiting();
    if HOST.swap(host.0 as isize, Ordering::Relaxed) != host.0 as isize {
        log::info!("flyout: Windows' volume and brightness indicator is hidden (the island shows them)");
    }
    if !unsafe { IsIconic(host) }.as_bool() {
        unsafe {
            let _ = ShowWindow(host, SW_SHOWMINNOACTIVE);
        }
    }
}

/// Gives Windows its indicator back. Works from another process too (after
/// a crash), since it looks for the window again.
pub fn restore() {
    stop_waiting();
    let host = known().or_else(find);
    HOST.store(0, Ordering::Relaxed);
    let Some(host) = host.filter(|&h| unsafe { IsIconic(h) }.as_bool()) else { return };
    unsafe {
        // Back to its size first, then out of sight until the next key.
        let _ = ShowWindow(host, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(host, SW_HIDE);
    }
    log::info!("flyout: Windows' volume and brightness indicator is back");
}

unsafe extern "system" fn on_window(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.is_invalid() {
        return;
    }
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    // The child comes right after the host, before either shows.
    if matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "NativeHWNDHost" | "DirectUIHWND") && find().is_some() {
        hide();
    }
}

/// Listens for Explorer creating the indicator, and only until it does.
fn wait() {
    let pid = explorer();
    if pid == 0 || (WAIT.load(Ordering::Relaxed) != 0 && WAIT_PID.load(Ordering::Relaxed) == pid as isize) {
        return;
    }
    stop_waiting();
    let hook = unsafe {
        SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(on_window), pid, 0, WINEVENT_OUTOFCONTEXT)
    };
    if hook.is_invalid() {
        log::warn!("flyout: could not watch Explorer");
        return;
    }
    WAIT.store(hook.0 as isize, Ordering::Relaxed);
    WAIT_PID.store(pid as isize, Ordering::Relaxed);
}

fn stop_waiting() {
    let hook = WAIT.swap(0, Ordering::Relaxed);
    if hook != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
        }
    }
}
