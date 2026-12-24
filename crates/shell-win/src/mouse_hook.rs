//! The one low-level mouse hook, shared by what needs it ([`crate::drag`]
//! and [`crate::desktop_click`]): each hook makes every mouse move wait for
//! one more thread.
//!
//! It runs on its own thread, so a busy UI thread never delays the mouse.

use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, MSG,
    MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_QUIT,
};

/// Who listens, as bits.
pub(crate) const DRAG: u32 = 1;
pub(crate) const DESKTOP: u32 = 2;

static USERS: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // On the lock screen every click is Windows'.
    if code >= 0 && !crate::session::locked() {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let users = USERS.load(Ordering::Relaxed);
        if users & DRAG != 0 {
            crate::drag::on_mouse(wparam.0 as u32, info.pt.x, info.pt.y);
        }
        if users & DESKTOP != 0 && crate::desktop_click::on_mouse(wparam.0 as u32, info) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Starts calling `user`, installing the hook for the first one.
pub(crate) fn listen(user: u32) {
    if USERS.fetch_or(user, Ordering::Relaxed) != 0 {
        return;
    }
    let spawned = std::thread::Builder::new().name("lunar-mouse-hook".into()).spawn(|| {
        THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let hook = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), None, 0) } {
            Ok(h) => h,
            Err(e) => {
                log::error!("mouse hook: {e}");
                THREAD.store(0, Ordering::Relaxed);
                USERS.store(0, Ordering::Relaxed);
                return;
            }
        };
        log::info!("mouse hook installed");
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            unsafe {
                DispatchMessageW(&msg);
            }
        }
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
        log::info!("mouse hook removed");
    });
    if let Err(e) = spawned {
        log::error!("mouse hook thread: {e}");
        USERS.store(0, Ordering::Relaxed);
    }
}

/// Stops calling `user`; the last one removes the hook and ends its thread.
pub(crate) fn leave(user: u32) {
    if USERS.fetch_and(!user, Ordering::Relaxed) & !user != 0 {
        return;
    }
    let thread = THREAD.swap(0, Ordering::Relaxed);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
