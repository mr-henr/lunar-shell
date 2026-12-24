//! Windows key capture with a low-level keyboard hook.
//!
//! When the Windows key is pressed and released on its own, the hook injects
//! an unassigned "mask" key before the release. Explorer then treats it as a
//! shortcut (like Win+E) and does not open Start. Win+<key> shortcuts keep
//! working as usual, except Win+V and Win+W when Lunar's clipboard history
//! and widgets take them. Ctrl+Esc, the other way into Start, is taken
//! with the Windows key.
//!
//! Alt+Tab goes to Lunar's window switcher, with the codes of
//! [`lunar_core::switcher::Action`].
//!
//! The hook posts its message with `wparam` [`WIN_TAP`], [`WIN_V`] or
//! [`WIN_W`]. The decisions live in [`lunar_core::winkey`], where the key
//! sequences are unit tested.

use lunar_core::switcher::{AltTab, Held};
use lunar_core::winkey::WinKey;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LEFT, VK_LWIN, VK_MENU, VK_RIGHT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN,
    LLKHF_INJECTED, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Unassigned virtual key used as the mask.
const MASK_KEY: u16 = 0xE8;

/// Marks keys that Lunar itself sends (`dwExtraInfo`), so the hook skips
/// only those. Other injected keys are handled like typed ones: over remote
/// desktop tools (RDP, AnyDesk, ...) every key arrives injected.
pub const LUNAR_INPUT_TAG: usize = 0x4C55_4E41; // "LUNA"

static HOOK: AtomicIsize = AtomicIsize::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);
static TAKE_TAP: AtomicBool = AtomicBool::new(false);
static TAKE_V: AtomicBool = AtomicBool::new(false);
static TAKE_W: AtomicBool = AtomicBool::new(false);
static TAKE_P: AtomicBool = AtomicBool::new(false);
static TAKE_R: AtomicBool = AtomicBool::new(false);
static TAKE_X: AtomicBool = AtomicBool::new(false);
static TAKE_ARROWS: AtomicBool = AtomicBool::new(false);
static TAKE_WIN_TAB: AtomicBool = AtomicBool::new(false);
static TAKE_ALT_TAB: AtomicBool = AtomicBool::new(false);
/// A Ctrl+Esc was taken: its Esc release is taken too.
static CTRL_ESC: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Only touched by the hook, which runs on the installing thread.
    static STATE: RefCell<WinKey> = RefCell::new(WinKey::default());
    static ALT_TAB: RefCell<AltTab> = RefCell::new(AltTab::default());
    static READY: Cell<fn() -> bool> = const { Cell::new(|| true) };
}

pub use lunar_core::winkey::{Capture, WIN_ARROWS, WIN_P, WIN_R, WIN_TAB, WIN_TAP, WIN_V, WIN_W, WIN_X};

fn notify(kind: usize) {
    let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(target), MESSAGE.load(Ordering::Relaxed), WPARAM(kind), LPARAM(0));
    }
}

fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

fn send_mask() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(MASK_KEY),
                dwFlags: flags,
                dwExtraInfo: LUNAR_INPUT_TAG,
                ..Default::default()
            },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && crate::session::locked() {
        // Every key is the lock screen's. The Windows key of Win+L goes up
        // out of sight: what was held is forgotten.
        STATE.with(|s| *s.borrow_mut() = WinKey::default());
        ALT_TAB.with(|s| *s.borrow_mut() = AltTab::default());
        CTRL_ESC.store(false, Ordering::Relaxed);
    } else if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let ours = info.flags.0 & LLKHF_INJECTED.0 != 0 && info.dwExtraInfo == LUNAR_INPUT_TAG;
        let vk = info.vkCode as u16;
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        // Ctrl+Esc opens Start like the Windows key: Lunar's when it takes
        // the key. Ctrl+Shift+Esc (Task Manager) is left alone.
        if !ours && vk == VK_ESCAPE.0 && TAKE_TAP.load(Ordering::Relaxed) {
            if down && held(VK_CONTROL) && !held(VK_SHIFT) && !held(VK_MENU) && !held(VK_LWIN) && !held(VK_RWIN) {
                CTRL_ESC.store(true, Ordering::Relaxed);
                notify(WIN_TAP);
                return LRESULT(1);
            }
            if up && CTRL_ESC.swap(false, Ordering::Relaxed) {
                return LRESULT(1);
            }
        }
        if !ours && (down || up) {
            let keys = Held {
                alt: info.flags.0 & LLKHF_ALTDOWN.0 != 0,
                shift: held(VK_SHIFT),
                other: held(VK_CONTROL) || held(VK_LWIN) || held(VK_RWIN),
            };
            let enabled = TAKE_ALT_TAB.load(Ordering::Relaxed) && READY.with(|r| r.get())();
            // Sending the mask key below runs this hook again: the state is
            // free by then.
            let decision = ALT_TAB.with(|s| s.borrow_mut().on_key(vk, down, keys, enabled));
            if decision.mask {
                send_mask();
            }
            if let Some(kind) = decision.notify {
                notify(kind);
            }
            if decision.swallow {
                return LRESULT(1);
            }
        }
        if !ours {
            let capture = Capture {
                win_tap: TAKE_TAP.load(Ordering::Relaxed),
                win_v: TAKE_V.load(Ordering::Relaxed),
                win_w: TAKE_W.load(Ordering::Relaxed),
                win_p: TAKE_P.load(Ordering::Relaxed),
                win_r: TAKE_R.load(Ordering::Relaxed),
                win_x: TAKE_X.load(Ordering::Relaxed),
                win_tab: TAKE_WIN_TAB.load(Ordering::Relaxed),
                win_arrows: TAKE_ARROWS.load(Ordering::Relaxed)
                    && !(held(VK_CONTROL) || held(VK_SHIFT) || held(VK_MENU)),
                alt_tab: TAKE_ALT_TAB.load(Ordering::Relaxed),
            };
            let decision = STATE.with(|s| s.borrow_mut().on_key(vk, down, up, capture));
            if decision.mask {
                send_mask();
            }
            if let Some(kind) = decision.notify {
                notify(kind);
            }
            if decision.swallow {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs the hook (or updates what it captures). Captured keys post
/// `message` to `target` instead of reaching Windows. The calling thread
/// must pump messages.
pub fn install(target: HWND, message: u32, capture: Capture) -> windows::core::Result<()> {
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    MESSAGE.store(message, Ordering::Relaxed);
    TAKE_TAP.store(capture.win_tap, Ordering::Relaxed);
    TAKE_V.store(capture.win_v, Ordering::Relaxed);
    TAKE_W.store(capture.win_w, Ordering::Relaxed);
    TAKE_P.store(capture.win_p, Ordering::Relaxed);
    TAKE_R.store(capture.win_r, Ordering::Relaxed);
    TAKE_X.store(capture.win_x, Ordering::Relaxed);
    TAKE_ARROWS.store(capture.win_arrows, Ordering::Relaxed);
    TAKE_WIN_TAB.store(capture.win_tab, Ordering::Relaxed);
    TAKE_ALT_TAB.store(capture.alt_tab, Ordering::Relaxed);
    if HOOK.load(Ordering::Relaxed) != 0 {
        return Ok(());
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0)? };
    HOOK.store(hook.0 as isize, Ordering::Relaxed);
    log::info!("Windows key hook installed");
    Ok(())
}

/// Alt+Tab is left to Windows while `ready` says Lunar cannot answer (one
/// of its menus is open). Called on the hook's thread.
pub fn set_ready(ready: fn() -> bool) {
    READY.with(|r| r.set(ready));
}

/// The switcher closed without a key (a click): Alt going up means nothing.
pub fn switcher_closed() {
    ALT_TAB.with(|s| s.borrow_mut().reset());
}

pub fn uninstall() {
    let h = HOOK.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(h as *mut _));
        }
    }
}

/// Presses `Win + key` (for example `A` for Quick Settings, `N` for the
/// notification center).
pub fn send_win_combo(key: u16) {
    send_keys(&[VK_LWIN, VIRTUAL_KEY(key)]);
}

/// Presses `keys` in order and releases them in reverse. They are tagged as
/// Lunar's, so the hook does not take them.
pub fn send_keys(keys: &[VIRTUAL_KEY]) {
    if crate::session::locked() {
        return;
    }
    let input = |vk: VIRTUAL_KEY, up: bool| {
        let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
        if matches!(vk, VK_LEFT | VK_RIGHT) {
            // The arrows, not the number pad's.
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: LUNAR_INPUT_TAG, ..Default::default() },
            },
        }
    };
    let inputs: Vec<INPUT> =
        keys.iter().map(|k| input(*k, false)).chain(keys.iter().rev().map(|k| input(*k, true))).collect();
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}
