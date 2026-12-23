//! Ctrl + drag detection with the low-level mouse hook
//! ([`crate::mouse_hook`]), for the radial converter.
//!
//! It only watches: every event is passed on unchanged. When the
//! left button is held, the pointer has moved past the system drag distance
//! and Ctrl is down, it posts [`DRAG_START`] once per press; releasing the
//! button posts [`DRAG_END`]. Points are in `lparam` as two 16-bit screen
//! coordinates.

use crate::mouse_hook;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, PostMessageW, SM_CXDRAG, SM_CYDRAG, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

/// `wparam`: a Ctrl + drag started at the point in `lparam`.
pub const DRAG_START: usize = 0;
/// `wparam`: the left button was released at the point in `lparam`.
pub const DRAG_END: usize = 1;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);
static DOWN: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);
static SLOP_X: AtomicI32 = AtomicI32::new(4);
static SLOP_Y: AtomicI32 = AtomicI32::new(4);

fn pack(x: i32, y: i32) -> LPARAM {
    LPARAM(((y as u16 as isize) << 16) | (x as u16 as isize))
}

fn notify(kind: usize, x: i32, y: i32) {
    let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(target), MESSAGE.load(Ordering::Relaxed), WPARAM(kind), pack(x, y));
    }
}

/// Called by the hook for every mouse event.
pub(crate) fn on_mouse(message: u32, x: i32, y: i32) {
    match message {
        WM_LBUTTONDOWN => {
            DOWN.store(true, Ordering::Relaxed);
            STARTED.store(false, Ordering::Relaxed);
            DOWN_X.store(x, Ordering::Relaxed);
            DOWN_Y.store(y, Ordering::Relaxed);
        }
        WM_MOUSEMOVE if DOWN.load(Ordering::Relaxed) && !STARTED.load(Ordering::Relaxed) => {
            let moved = (x - DOWN_X.load(Ordering::Relaxed)).abs() > SLOP_X.load(Ordering::Relaxed)
                || (y - DOWN_Y.load(Ordering::Relaxed)).abs() > SLOP_Y.load(Ordering::Relaxed);
            // Ctrl may be pressed before or during the drag.
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } as u16 & 0x8000 != 0;
            if moved && ctrl {
                STARTED.store(true, Ordering::Relaxed);
                notify(DRAG_START, x, y);
            }
        }
        WM_LBUTTONUP => {
            DOWN.store(false, Ordering::Relaxed);
            if STARTED.swap(false, Ordering::Relaxed) {
                notify(DRAG_END, x, y);
            }
        }
        _ => {}
    }
}

/// Starts watching for Ctrl + drag; events are posted as `message` to
/// `target`. Calling it again only changes the target.
pub fn start(target: HWND, message: u32) {
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    MESSAGE.store(message, Ordering::Relaxed);
    unsafe {
        // Twice the system distance: a little stricter than a plain drag, so
        // a careless Ctrl+click never opens the menu.
        SLOP_X.store(GetSystemMetrics(SM_CXDRAG).max(2) * 2, Ordering::Relaxed);
        SLOP_Y.store(GetSystemMetrics(SM_CYDRAG).max(2) * 2, Ordering::Relaxed);
    }
    mouse_hook::listen(mouse_hook::DRAG);
}

pub fn stop() {
    mouse_hook::leave(mouse_hook::DRAG);
}
