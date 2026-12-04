//! Connected monitors and the one chosen in the settings.

use lunar_core::display::{self, Bounds};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};

/// `MONITORINFOF_PRIMARY`.
const PRIMARY: u32 = 1;

#[derive(Debug, Clone, Copy)]
pub struct Monitor {
    pub handle: HMONITOR,
    /// Full bounds.
    pub rect: RECT,
    /// Bounds without the space AppBars reserve.
    pub work: RECT,
    pub primary: bool,
}

/// Every connected monitor, in system order.
pub fn list() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the address of the Vec below, alive for the call.
        unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut handles as *mut _ as isize));
    }
    handles.into_iter().filter_map(info).collect()
}

fn info(handle: HMONITOR) -> Option<Monitor> {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(handle, &mut mi) }.as_bool().then_some(Monitor {
        handle,
        rect: mi.rcMonitor,
        work: mi.rcWork,
        primary: mi.dwFlags & PRIMARY != 0,
    })
}

static CHOSEN: AtomicU32 = AtomicU32::new(0);

/// Sets the `[shell] display` choice used by [`chosen`].
pub fn set_choice(display: u32) {
    CHOSEN.store(display, Ordering::Relaxed);
}

/// The monitor that holds the dock, the top bar and the island: the
/// configured one, or the primary one when it is not connected.
pub fn chosen() -> Monitor {
    let all = list();
    let bounds: Vec<Bounds> = all
        .iter()
        .map(|m| Bounds { left: m.rect.left, top: m.rect.top, right: m.rect.right, bottom: m.rect.bottom })
        .collect();
    let primary = all.iter().position(|m| m.primary).unwrap_or(0);
    let i = display::pick(&bounds, primary, CHOSEN.load(Ordering::Relaxed));
    all.get(i).copied().unwrap_or(Monitor {
        handle: HMONITOR::default(),
        rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        work: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        primary: true,
    })
}

/// The monitor that holds most of `hwnd`.
pub fn of_window(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

// ------------------------------------------------------------ move watch

use std::sync::atomic::AtomicIsize;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, EVENT_SYSTEM_MOVESIZEEND, WINEVENT_OUTOFCONTEXT};

static MOVE_HOOK: AtomicIsize = AtomicIsize::new(0);
static MOVE_TARGET: AtomicIsize = AtomicIsize::new(0);
static MOVE_MSG: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn on_move_end(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let target = MOVE_TARGET.load(Ordering::Relaxed);
    if target != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(target as *mut _)),
                MOVE_MSG.load(Ordering::Relaxed),
                Default::default(),
                Default::default(),
            );
        }
    }
}

/// Posts `msg` to `hwnd` each time the user finishes moving or resizing a
/// window, so a window dragged to another monitor is noticed. Event
/// driven: costs nothing while nothing moves. The calling thread must pump
/// messages.
pub fn watch_moves(hwnd: HWND, msg: u32) {
    MOVE_TARGET.store(hwnd.0 as isize, Ordering::Relaxed);
    MOVE_MSG.store(msg, Ordering::Relaxed);
    if MOVE_HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(on_move_end),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if hook.is_invalid() {
        log::warn!("could not watch window moves");
        return;
    }
    MOVE_HOOK.store(hook.0 as isize, Ordering::Relaxed);
}

/// Stops [`watch_moves`].
pub fn stop_watching_moves() {
    let h = MOVE_HOOK.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(h as *mut _));
        }
    }
}
