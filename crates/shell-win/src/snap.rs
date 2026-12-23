//! Window snapping: which window is being dragged, moving windows to a part
//! of the screen, and turning Windows' own snapping off and on.

use lunar_core::snap::Area;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsHungAppWindow, IsIconic, IsZoomed,
    PostMessageW, SetWindowPos, ShowWindow, SystemParametersInfoW, WindowFromPoint, EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MOVESIZESTART, GA_ROOT, GWL_STYLE, OBJID_WINDOW, SPI_GETDOCKMOVING, SPI_GETDRAGFULLWINDOWS,
    SPI_SETDOCKMOVING, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_RESTORE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WS_MAXIMIZEBOX, WS_THICKFRAME,
};

static HOOK: AtomicIsize = AtomicIsize::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let started = usize::from(event == EVENT_SYSTEM_MOVESIZESTART);
    let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(target), MESSAGE.load(Ordering::Relaxed), WPARAM(started), LPARAM(hwnd.0 as isize));
    }
}

/// Posts `message` to `target` when a window starts (`wparam` 1) or stops
/// (0) being moved or resized; `lparam` is the window. The calling thread
/// must pump messages.
pub fn watch(target: HWND, message: u32) {
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    MESSAGE.store(message, Ordering::Relaxed);
    if HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if hook.is_invalid() {
        log::warn!("could not watch windows being moved");
    }
    HOOK.store(hook.0 as isize, Ordering::Relaxed);
}

pub fn stop_watching() {
    let hook = HOOK.swap(0, Ordering::Relaxed);
    if hook != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
        }
    }
}

/// A "1" or "0" of `Control Panel\Desktop`; on when missing.
fn desktop_flag(name: PCWSTR) -> bool {
    let mut text = [0u16; 8];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\Desktop"),
            name,
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    read.is_err() || text[0] != u16::from(b'0')
}

/// Whether the user keeps snapping on in Windows' settings. Read from the
/// registry, which [`set_windows_own`] leaves alone.
pub fn wanted() -> bool {
    desktop_flag(w!("WindowArrangementActive")) && desktop_flag(w!("DockMoving"))
}

/// Whether Windows' settings ask to be shown what can go beside a snapped
/// window.
pub fn assist_wanted() -> bool {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("SnapAssist"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    read.is_err() || value != 0
}

/// Turns Windows' own snapping of dragged windows on or off, for this
/// session only: nothing is saved, so signing in again always has it back.
pub fn set_windows_own(on: bool) {
    let (mut now, value) = (BOOL(0), BOOL::from(on));
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETDOCKMOVING,
            0,
            Some(&mut now as *mut BOOL as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if now.as_bool() == on {
            return;
        }
        // Documented to take the value itself in the pointer, Windows reads it
        // from the number: with only the pointer it turns off and never on.
        if let Err(e) = SystemParametersInfoW(
            SPI_SETDOCKMOVING,
            value.0 as u32,
            Some(value.0 as usize as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        ) {
            log::warn!("Windows' own snapping: {e}");
        }
    }
}

/// Gives Windows' own snapping back, as the user has it.
pub fn restore() {
    set_windows_own(desktop_flag(w!("DockMoving")));
}

/// Whether Windows moves a dragged window along with the pointer. Off, it
/// draws an outline and moves the window only when dropped.
pub fn moves_while_dragged() -> bool {
    let mut on = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETDRAGFULLWINDOWS,
            0,
            Some(&mut on as *mut BOOL as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || on.as_bool()
}

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// The window's rectangle, with the invisible borders it is resized by.
pub fn bounds(hwnd: HWND) -> Area {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    area(r)
}

/// The part of the window that shows.
pub fn visible_bounds(hwnd: HWND) -> Area {
    let mut r = RECT::default();
    let read = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32)
    };
    if read.is_ok() {
        area(r)
    } else {
        bounds(hwnd)
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd) }.as_bool()
}

/// Whether the window answers and can take a part of the screen: it has
/// borders to resize it by, or can be maximized.
pub fn can_snap(hwnd: HWND, full: bool) -> bool {
    if hwnd.is_invalid() || crate::windows_list::is_desktop(hwnd) || unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    style & if full { WS_MAXIMIZEBOX.0 } else { WS_THICKFRAME.0 } != 0
}

/// Where the window goes when it is neither maximized nor minimized.
pub fn normal_bounds(hwnd: HWND) -> Area {
    let zoomed = unsafe { IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() };
    if !zoomed {
        return bounds(hwnd);
    }
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    match unsafe { GetWindowPlacement(hwnd, &mut p) } {
        // Placements count from the work area; the difference is the height
        // of the top bar at most.
        Ok(()) => area(p.rcNormalPosition),
        Err(_) => bounds(hwnd),
    }
}

/// Takes the window out of being maximized or minimized.
pub fn unmaximize(hwnd: HWND) {
    unsafe {
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }
}

pub fn maximize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
    }
}

/// Moves the window to exactly `to`, invisible borders included.
pub fn set_bounds(hwnd: HWND, to: Area) -> bool {
    let moved =
        unsafe { SetWindowPos(hwnd, None, to.left, to.top, to.width(), to.height(), SWP_NOACTIVATE | SWP_NOZORDER) };
    if let Err(e) = &moved {
        log::info!("snap: Windows did not move the window: {e}");
    }
    moved.is_ok()
}

/// Moves the window so that what shows of it fills `to`.
pub fn fit(hwnd: HWND, to: Area) -> bool {
    let (all, shown) = (bounds(hwnd), visible_bounds(hwnd));
    // While a window is animated the two can disagree wildly.
    let border = |n: i32| if (0..=32).contains(&n) { n } else { 0 };
    set_bounds(
        hwnd,
        Area {
            left: to.left - border(shown.left - all.left),
            top: to.top - border(shown.top - all.top),
            right: to.right + border(all.right - shown.right),
            bottom: to.bottom + border(all.bottom - shown.bottom),
        },
    )
}

/// Whether the window is what shows at a point of the screen.
pub fn shows_at(hwnd: HWND, point: (i32, i32)) -> bool {
    let at = unsafe { WindowFromPoint(POINT { x: point.0, y: point.1 }) };
    let root = unsafe { GetAncestor(at, GA_ROOT) };
    root == hwnd
}
