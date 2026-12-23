//! Right clicks on the desktop, taken before Explorer opens its menu.
//!
//! The hook takes every right click there and hands it to the UI thread,
//! which asks what is under the pointer (too slow for a hook): on an icon
//! the click is given back with [`replay`]. A right-button drag is given
//! back as soon as it starts.

use crate::keyboard::LUNAR_INPUT_TAG;
use crate::mouse_hook;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromPoint, IAccessible};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetAncestor, GetClassNameW, GetSystemMetrics, PostMessageW, WindowFromPoint, GA_ROOT, MSLLHOOKSTRUCT,
    SM_CXDRAG, SM_SWAPBUTTON, WM_CLOSE, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

static TARGET: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);
/// A right press was taken and its release has not come yet.
static HELD: AtomicBool = AtomicBool::new(false);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Whether the desktop is what shows at `pt`.
fn on_desktop(pt: POINT) -> bool {
    let at = unsafe { WindowFromPoint(pt) };
    matches!(class_of(at).as_str(), "SysListView32" | "SHELLDLL_DefView" | "Progman" | "WorkerW")
        && matches!(class_of(unsafe { GetAncestor(at, GA_ROOT) }).as_str(), "Progman" | "WorkerW")
}

/// Called by the hook; true takes the event from Windows.
pub(crate) fn on_mouse(message: u32, info: &MSLLHOOKSTRUCT) -> bool {
    if info.dwExtraInfo == LUNAR_INPUT_TAG {
        return false;
    }
    match message {
        WM_RBUTTONDOWN if on_desktop(info.pt) => {
            HELD.store(true, Ordering::Relaxed);
            DOWN_X.store(info.pt.x, Ordering::Relaxed);
            DOWN_Y.store(info.pt.y, Ordering::Relaxed);
            // The desktop does not see the press: a menu of Lunar's that is
            // open would stay.
            unsafe {
                if let Ok(menu) = FindWindowW(w!("LunarShell.Menu"), None) {
                    let _ = PostMessageW(Some(menu), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            true
        }
        WM_MOUSEMOVE if HELD.load(Ordering::Relaxed) => {
            let far = |now: i32, then: &AtomicI32| {
                (now - then.load(Ordering::Relaxed)).abs() > unsafe { GetSystemMetrics(SM_CXDRAG) }.max(2)
            };
            if far(info.pt.x, &DOWN_X) || far(info.pt.y, &DOWN_Y) {
                HELD.store(false, Ordering::Relaxed);
                send(&[true]);
            }
            false
        }
        WM_RBUTTONUP if HELD.swap(false, Ordering::Relaxed) => {
            let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
            let point = ((info.pt.y as u16 as isize) << 16) | (info.pt.x as u16 as isize);
            unsafe {
                let _ = PostMessageW(Some(target), MESSAGE.load(Ordering::Relaxed), WPARAM(0), LPARAM(point));
            }
            true
        }
        _ => false,
    }
}

/// Posts `message` to `target` for each right click on the desktop, with the
/// point in `lparam` as two 16-bit screen coordinates.
pub fn start(target: HWND, message: u32) {
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    MESSAGE.store(message, Ordering::Relaxed);
    mouse_hook::listen(mouse_hook::DESKTOP);
}

pub fn stop() {
    mouse_hook::leave(mouse_hook::DESKTOP);
    HELD.store(false, Ordering::Relaxed);
}

/// Whether an icon (or anything but the empty desktop) is at the point.
/// Needs COM.
pub fn on_icon(x: i32, y: i32) -> bool {
    let mut object: Option<IAccessible> = None;
    let mut child = VARIANT::default();
    let found = unsafe { AccessibleObjectFromPoint(POINT { x, y }, &mut object, &mut child) };
    // The list itself is child 0. When in doubt, Explorer decides.
    found.is_err() || i32::try_from(&child) != Ok(0)
}

/// Presses (true) and releases (false) the right button where the pointer is.
fn send(steps: &[bool]) {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let flag = |down: bool| -> MOUSE_EVENT_FLAGS {
        // Input is sent before the buttons are swapped.
        match (down, swapped) {
            (true, false) => MOUSEEVENTF_RIGHTDOWN,
            (false, false) => MOUSEEVENTF_RIGHTUP,
            (true, true) => MOUSEEVENTF_LEFTDOWN,
            (false, true) => MOUSEEVENTF_LEFTUP,
        }
    };
    let inputs: Vec<INPUT> = steps
        .iter()
        .map(|&down| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dwFlags: flag(down), dwExtraInfo: LUNAR_INPUT_TAG, ..Default::default() },
            },
        })
        .collect();
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Gives a right click to Explorer, whose own menu opens.
pub fn replay() {
    send(&[true, false]);
}
