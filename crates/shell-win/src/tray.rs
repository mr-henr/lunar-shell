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
    HWND_BOTTOM, HWND_BROADCAST, HWND_TOPMOST, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_COPYDATA,
    WM_TIMER, WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const CLASS: PCWSTR = w!("Shell_TrayWnd");
const TIMER_TOP: usize = 1;
/// How often to stay above Explorer's tray window.
const TOP_MS: u32 = 5000;
/// `WM_COPYDATA` kind used by `Shell_NotifyIcon`.
const COPY_TRAY: usize = 1;
/// `WM_COPYDATA` kind used by `Shell_NotifyIconGetRect`.
const COPY_ICON_RECT: usize = 3;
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

/// The icons Explorer's tray holds now, in the shown row and the overflow,
/// as `NIM_ADD` calls with Explorer's own icon handles (copy one with
/// [`copy_icon`] to keep it). Every call apps make reaches Explorer, which
/// keeps the complete list, click messages included, so the bar shows this
/// list instead of rebuilding it from the calls it sees.
///
/// Reads the toolbar buttons of Windows 10's notification area from
/// Explorer's memory, as accessibility tools do; on a Windows whose tray has
/// no such toolbar the list is empty.
pub fn explorer_icons() -> Vec<Command> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Memory::{VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, PAGE_READWRITE};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, SendMessageW};

    const TB_GETBUTTON: u32 = WM_USER + 23;
    const TB_BUTTONCOUNT: u32 = WM_USER + 24;
    const TB_GETBUTTONTEXTW: u32 = WM_USER + 75;
    const TBSTATE_HIDDEN: u8 = 0x08;
    /// `TBBUTTON` on 64-bit Windows.
    const BUTTON: usize = 32;
    /// The start of `TRAYDATA`: window, id, callback message, two reserved
    /// values, icon.
    const DATA: usize = 32;
    const TEXT_CHARS: usize = 256;

    let child = |parent: Option<HWND>, class: PCWSTR| {
        unsafe { FindWindowExW(parent, None, class, PCWSTR::null()) }.ok().filter(|h| !h.is_invalid())
    };
    let Some(tray) = explorer_tray() else { return Vec::new() };
    let shown = child(Some(tray), w!("TrayNotifyWnd"))
        .and_then(|n| child(Some(n), w!("SysPager")))
        .and_then(|p| child(Some(p), w!("ToolbarWindow32")));
    let overflow = child(None, w!("NotifyIconOverflowWindow")).and_then(|o| child(Some(o), w!("ToolbarWindow32")));
    let toolbars: Vec<HWND> = [shown, overflow].into_iter().flatten().collect();
    let Some(first) = toolbars.first() else { return Vec::new() };

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(*first, Some(&mut pid)) };
    let access = PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION;
    let Ok(process) = (unsafe { OpenProcess(access, false, pid) }) else { return Vec::new() };
    let size = BUTTON + TEXT_CHARS * 2;
    let remote = unsafe { VirtualAllocEx(process, None, size, MEM_COMMIT, PAGE_READWRITE) };
    let mut out = Vec::new();
    if !remote.is_null() {
        let read = |at: usize, buf: &mut [u8]| unsafe {
            ReadProcessMemory(process, at as *const _, buf.as_mut_ptr() as *mut _, buf.len(), None).is_ok()
        };
        for toolbar in toolbars {
            let count = unsafe { SendMessageW(toolbar, TB_BUTTONCOUNT, None, None) }.0.max(0) as usize;
            for index in 0..count {
                let got =
                    unsafe { SendMessageW(toolbar, TB_GETBUTTON, Some(WPARAM(index)), Some(LPARAM(remote as isize))) };
                let mut button = [0u8; BUTTON];
                if got.0 == 0 || !read(remote as usize, &mut button) {
                    continue;
                }
                let id = i32::from_le_bytes([button[4], button[5], button[6], button[7]]);
                let state = button[8];
                let data_at = usize::from_le_bytes(button[16..24].try_into().unwrap_or_default());
                let mut data = [0u8; DATA];
                if data_at == 0 || !read(data_at, &mut data) {
                    continue;
                }
                let u32_at = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
                let text_at = remote as usize + BUTTON;
                let chars = unsafe {
                    SendMessageW(
                        toolbar,
                        TB_GETBUTTONTEXTW,
                        Some(WPARAM(id as u32 as usize)),
                        Some(LPARAM(text_at as isize)),
                    )
                }
                .0;
                let mut tip = String::new();
                if chars > 0 {
                    let mut text = vec![0u8; (chars as usize).min(TEXT_CHARS - 1) * 2];
                    if read(text_at, &mut text) {
                        let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                        tip = String::from_utf16_lossy(&units);
                    }
                }
                let (hwnd, icon) = (u32_at(0), u32_at(24));
                if hwnd == 0 || icon == 0 {
                    continue;
                }
                let flags = tray::NIF_MESSAGE | tray::NIF_ICON | tray::NIF_TIP | tray::NIF_STATE;
                out.push(Command {
                    message: tray::NIM_ADD,
                    hwnd,
                    uid: u32_at(8),
                    flags,
                    callback: u32_at(12),
                    icon,
                    tip,
                    state: u32::from(state & TBSTATE_HIDDEN != 0),
                    state_mask: 1,
                    version: 0,
                    guid: None,
                });
            }
        }
        unsafe {
            let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        }
    }
    unsafe {
        let _ = CloseHandle(process);
    }
    out
}

/// A copy, owned by Lunar, of an icon handle from Explorer's tray, so it
/// stays drawable whatever Explorer or the app does with theirs; free it
/// with [`release_icon`]. Zero when it cannot be copied.
pub fn copy_icon(icon: u32) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{CopyIcon, HICON};
    if icon == 0 {
        return 0;
    }
    match unsafe { CopyIcon(HICON(icon as usize as *mut _)) } {
        Ok(copy) => copy.0 as usize as u32,
        Err(_) => 0,
    }
}

/// Frees a copy made by [`copy_icon`].
pub fn release_icon(icon: u32) {
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
    if icon != 0 {
        unsafe {
            let _ = DestroyIcon(HICON(icon as usize as *mut _));
        }
    }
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
            // Shell_NotifyIconGetRect asks where an icon is, to place a menu
            // or flyout: logged to learn its layout before answering it.
            if copy.dwData == COPY_ICON_RECT && !copy.lpData.is_null() && seen < LOGGED {
                // SAFETY: `lpData` points at `cbData` bytes for this call.
                let data = unsafe { std::slice::from_raw_parts(copy.lpData as *const u8, copy.cbData as usize) };
                log::info!(
                    "tray host: icon rect asked ({} bytes: {:02x?}), Explorer answered {:#x}",
                    data.len(),
                    &data[..data.len().min(48)],
                    forwarded.map_or(0, |r| r.0)
                );
            }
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

/// Runs `f` with the host moved below Explorer's tray window, so a shell
/// call made in it (`SHAppBarMessage` finds the tray with
/// `FindWindow("Shell_TrayWnd")`) reaches Explorer itself. Lunar's own
/// AppBars go through this: passed on by the host, Explorer did not reserve
/// their space, and maximized windows covered the top bar.
pub fn aside<R>(f: impl FnOnce() -> R) -> R {
    let h = HOST.load(Ordering::Relaxed);
    if h == 0 {
        return f();
    }
    let hwnd = HWND(h as *mut _);
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    let result = f();
    keep_on_top(hwnd);
    result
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
    // The icons themselves are read from Explorer's tray, which gets every
    // call first: tell the bar to read them now.
    unsafe {
        let _ = PostMessageW(Some(notify), msg, WPARAM(0), LPARAM(0));
    }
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
