//! A notification-area host: a `Shell_TrayWnd` window that receives the
//! icons apps add with `Shell_NotifyIcon`, so the top bar can show them.
//!
//! It works next to Explorer instead of replacing it. Apps find the tray
//! with `FindWindow("Shell_TrayWnd")`, which returns the top-most window of
//! that class, so this window is kept above Explorer's. Every message it
//! gets is also passed on to Explorer's own tray, so Explorer stays in
//! sync: AppBars keep working, and when Lunar quits the icons are still in
//! the native tray. Started, it broadcasts `TaskbarCreated` so running apps
//! add their icons again.

use lunar_core::tray::{self, Command};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId,
    KillTimer, PostMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SetTimer, SetWindowPos,
    HWND_BROADCAST, HWND_TOPMOST, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_COPYDATA, WM_TIMER,
    WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const CLASS: PCWSTR = w!("Shell_TrayWnd");
const TIMER_TOP: usize = 1;
/// How often to stay above Explorer's tray window.
const TOP_MS: u32 = 5000;
/// `WM_COPYDATA` kind used by `Shell_NotifyIcon`.
const COPY_TRAY: usize = 1;
/// Messages from apps so far, for the log.
static RECEIVED: AtomicU32 = AtomicU32::new(0);
/// The one-time check of which window apps find has been logged.
static CHECKED: AtomicBool = AtomicBool::new(false);
/// The first messages are logged, for diagnosing apps whose icons are missing.
const LOGGED: u32 = 30;

static HOST: AtomicIsize = AtomicIsize::new(0);
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static NOTIFY_MSG: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static PENDING: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static BROADCAST_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Explorer's tray window: the `Shell_TrayWnd` that is not ours.
pub(crate) fn explorer_tray() -> Option<HWND> {
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        let mut buf = [0u16; 32];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "Shell_TrayWnd" {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid != std::process::id() {
                // SAFETY: `data` is the address of the Option below.
                unsafe { *(data.0 as *mut Option<HWND>) = Some(hwnd) };
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Passes a message on to Explorer's tray and returns its answer.
fn forward(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let target = explorer_tray()?;
    let mut result = 0usize;
    let sent = unsafe { SendMessageTimeoutW(target, msg, wparam, lparam, SMTO_ABORTIFHUNG, 1000, Some(&mut result)) };
    (sent.0 != 0).then_some(LRESULT(result as isize))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            // SAFETY: Windows passes a valid COPYDATASTRUCT for WM_COPYDATA.
            let copy = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            let seen = RECEIVED.fetch_add(1, Ordering::Relaxed);
            if seen < LOGGED {
                log::info!("tray host: message {} from an app (kind {}, {} bytes)", seen + 1, copy.dwData, copy.cbData);
            }
            let forwarded = forward(msg, wparam, lparam);
            if copy.dwData == COPY_TRAY && !copy.lpData.is_null() {
                // SAFETY: `lpData` points at `cbData` bytes for this call.
                let data = unsafe { std::slice::from_raw_parts(copy.lpData as *const u8, copy.cbData as usize) };
                let parsed = tray::parse(data);
                if seen < LOGGED {
                    match &parsed {
                        Some(c) => log::info!(
                            "tray host: message {} is call {} flags {:#x} icon {:#x} state {:#x}/{:#x}",
                            seen + 1,
                            c.message,
                            c.flags,
                            c.icon,
                            c.state,
                            c.state_mask
                        ),
                        None => log::info!(
                            "tray host: message {} not understood, starts {:02x?}",
                            seen + 1,
                            &data[..data.len().min(16)]
                        ),
                    }
                }
                if let Some(cmd) = parsed {
                    PENDING.with(|p| p.borrow_mut().push(cmd));
                    let notify = NOTIFY.load(Ordering::Relaxed);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(notify as *mut _)),
                            NOTIFY_MSG.load(Ordering::Relaxed),
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    return LRESULT(1);
                }
            }
            forwarded.unwrap_or_default()
        }
        WM_TIMER if wparam.0 == TIMER_TOP => {
            keep_on_top(hwnd);
            if !CHECKED.swap(true, Ordering::Relaxed) {
                // Apps reach the tray through FindWindow("Shell_TrayWnd"):
                // say whether that finds this host or Explorer's.
                let found = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap_or_default();
                log::info!(
                    "tray host: apps find {} (after 5 s, {} messages so far)",
                    if found == hwnd { "this host" } else { "Explorer's tray, not this host" },
                    RECEIVED.load(Ordering::Relaxed)
                );
                if found == hwnd {
                    // The first broadcast can reach apps before this host is
                    // the window they find, and their icons then go to
                    // Explorer only: ask once more now that it is.
                    BROADCAST_AT.with(|b| b.set(Some(std::time::Instant::now())));
                    unsafe {
                        let _ = PostMessageW(Some(HWND_BROADCAST), taskbar_created(), WPARAM(0), LPARAM(0));
                    }
                    log::info!("tray host: asked apps again to add their icons");
                }
            }
            LRESULT(0)
        }
        m if m >= WM_USER => forward(msg, wparam, lparam).unwrap_or_default(),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn keep_on_top(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// The `TaskbarCreated` message, which makes apps add their icons again.
fn taskbar_created() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// Starts the host. `notify` gets `msg` whenever icons changed; read them
/// with [`take_commands`] on the same thread. Must run on a thread that
/// pumps messages.
pub fn start(notify: HWND, msg: u32) -> bool {
    NOTIFY.store(notify.0 as isize, Ordering::Relaxed);
    NOTIFY_MSG.store(msg, Ordering::Relaxed);
    if HOST.load(Ordering::Relaxed) != 0 {
        return true;
    }
    let Ok(instance) = (unsafe { GetModuleHandleW(None) }) else { return false };
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    let hwnd = match unsafe {
        CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None)
    } {
        Ok(h) => h,
        Err(e) => {
            log::warn!("tray host: {e}");
            return false;
        }
    };
    HOST.store(hwnd.0 as isize, Ordering::Relaxed);
    keep_on_top(hwnd);
    unsafe {
        SetTimer(Some(hwnd), TIMER_TOP, TOP_MS, None);
        BROADCAST_AT.with(|b| b.set(Some(std::time::Instant::now())));
        let _ = PostMessageW(Some(HWND_BROADCAST), taskbar_created(), WPARAM(0), LPARAM(0));
    }
    log::info!("tray host started; asked apps to add their icons");
    true
}

/// Stops the host; apps keep talking to Explorer's tray, which has every
/// icon already.
pub fn stop() {
    let h = HOST.swap(0, Ordering::Relaxed);
    if h != 0 {
        let hwnd = HWND(h as *mut _);
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TOP);
            let _ = DestroyWindow(hwnd);
        }
        PENDING.with(|p| p.borrow_mut().clear());
        log::info!("tray host stopped");
    }
}

/// Whether `hwnd` (a 32-bit window handle) belongs to Explorer, whose own
/// icons (volume, network) Lunar already shows its way.
pub fn owned_by_explorer(hwnd: u32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
    let (mut shell, mut owner) = (0u32, 0u32);
    unsafe {
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        GetWindowThreadProcessId(HWND(hwnd as usize as *mut _), Some(&mut owner));
    }
    shell != 0 && owner == shell
}

/// True while the host runs.
pub fn is_running() -> bool {
    HOST.load(Ordering::Relaxed) != 0
}

/// True shortly after the host broadcast `TaskbarCreated`, so that
/// broadcast is not taken for an Explorer restart.
pub fn broadcast_recently() -> bool {
    BROADCAST_AT.with(|b| b.get().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3)))
}

/// Icon commands received since the last call.
pub fn take_commands() -> Vec<Command> {
    PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()))
}
