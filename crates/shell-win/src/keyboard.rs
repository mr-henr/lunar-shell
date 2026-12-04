//! Windows key capture with a low-level keyboard hook.
//!
//! When the Windows key is pressed and released on its own, the hook injects
//! an unassigned "mask" key before the release. Explorer then treats it as a
//! shortcut (like Win+E) and does not open Start. Win+<key> shortcuts keep
//! working as usual, except Win+V and Win+W when Lunar's clipboard history
//! and widgets take them.
//!
//! The hook posts its message with `wparam` [`WIN_TAP`], [`WIN_V`] or
//! [`WIN_W`].

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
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
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
static TAKE_TAP: AtomicBool = AtomicBool::new(false);
static TAKE_V: AtomicBool = AtomicBool::new(false);
static TAKE_W: AtomicBool = AtomicBool::new(false);
/// Set while a taken Win+<key> press is being swallowed.
static SWALLOWED: AtomicBool = AtomicBool::new(false);
/// The key being swallowed.
static SWALLOWED_VK: AtomicU32 = AtomicU32::new(0);
/// Set when a Win+<key> was taken during the current Windows key press.
static V_TAKEN: AtomicBool = AtomicBool::new(false);

/// `wparam` of the hook message: the Windows key was tapped alone.
pub const WIN_TAP: usize = 0;
/// `wparam` of the hook message: Win+V was pressed.
pub const WIN_V: usize = 1;
/// `wparam` of the hook message: Win+W was pressed.
pub const WIN_W: usize = 2;

/// What the hook takes over from Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capture {
    /// A lone Windows key tap (instead of Start).
    pub win_tap: bool,
    /// Win+V (instead of Windows' clipboard history).
    pub win_v: bool,
    /// Win+W (instead of Windows' widgets).
    pub win_w: bool,
}

fn notify(kind: usize) {
    let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(target), MESSAGE.load(Ordering::Relaxed), WPARAM(kind), LPARAM(0));
    }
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
    if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let ours = info.flags.0 & LLKHF_INJECTED.0 != 0 && info.dwExtraInfo == LUNAR_INPUT_TAG;
        let vk = info.vkCode as u16;
        let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if !ours {
            if SWALLOWED.load(Ordering::Relaxed) && u32::from(vk) == SWALLOWED_VK.load(Ordering::Relaxed) {
                // Repeat and release of a swallowed Win+<key>.
                if up {
                    SWALLOWED.store(false, Ordering::Relaxed);
                }
                return LRESULT(1);
            }
            if is_win && down {
                if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                    COMBO.store(false, Ordering::Relaxed);
                }
            } else if !is_win && down && WIN_DOWN.load(Ordering::Relaxed) {
                let taken = match vk {
                    k if k == b'V' as u16 && TAKE_V.load(Ordering::Relaxed) => Some(WIN_V),
                    k if k == b'W' as u16 && TAKE_W.load(Ordering::Relaxed) => Some(WIN_W),
                    _ => None,
                };
                if let Some(kind) = taken {
                    SWALLOWED.store(true, Ordering::Relaxed);
                    SWALLOWED_VK.store(u32::from(vk), Ordering::Relaxed);
                    notify(kind);
                    return LRESULT(1);
                }
                // A real shortcut that Explorer sees (Win+E, Win+D, ...).
                COMBO.store(true, Ordering::Relaxed);
            } else if is_win && up {
                WIN_DOWN.store(false, Ordering::Relaxed);
                if !COMBO.load(Ordering::Relaxed) {
                    // Explorer saw the Windows key alone (a tap, or Win+V or Win+W
                    // with the V swallowed): mask it, or Start would open.
                    let took_v = SWALLOWED.load(Ordering::Relaxed) || V_TAKEN.swap(false, Ordering::Relaxed);
                    if took_v || TAKE_TAP.load(Ordering::Relaxed) {
                        send_mask();
                    }
                    if !took_v && TAKE_TAP.load(Ordering::Relaxed) {
                        notify(WIN_TAP);
                    }
                }
                V_TAKEN.store(false, Ordering::Relaxed);
            }
            if SWALLOWED.load(Ordering::Relaxed) {
                V_TAKEN.store(true, Ordering::Relaxed);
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
    if HOOK.load(Ordering::Relaxed) != 0 {
        return Ok(());
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0)? };
    HOOK.store(hook.0 as isize, Ordering::Relaxed);
    log::info!("Windows key hook installed");
    Ok(())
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
/// notification center). The keys are tagged as Lunar's, so the hook does
/// not take them.
pub fn send_win_combo(key: u16) {
    let k = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                dwExtraInfo: LUNAR_INPUT_TAG,
                ..Default::default()
            },
        },
    };
    let inputs = [k(VK_LWIN.0, false), k(key, false), k(key, true), k(VK_LWIN.0, true)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}
