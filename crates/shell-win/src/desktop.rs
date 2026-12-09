//! The desktop behind the icons: where a live wallpaper window lives, and
//! whether anything currently hides the desktop.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, IsZoomed, SendMessageTimeoutW, SystemParametersInfoW, GWL_EXSTYLE, SMTO_NORMAL,
    SPIF_SENDCHANGE, SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// Undocumented Progman message that makes Explorer create the WorkerW
/// layer drawn between the wallpaper and the icons.
const SPAWN_WORKERW: u32 = 0x052C;

/// Where a wallpaper window goes.
#[derive(Debug, Clone, Copy)]
pub struct Host {
    /// The new parent.
    pub parent: HWND,
    /// Sibling to sit just below (the icons), when the parent has one.
    pub below: Option<HWND>,
}

fn find_child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, after, class, None) }.ok().filter(|h| !h.is_invalid())
}

/// Finds the layer behind the desktop icons. Windows 11 24H2 and later
/// keep it inside Progman (next to the icons view); earlier versions use a
/// top-level WorkerW right after the window that holds the icons.
pub fn host() -> Option<Host> {
    let progman = unsafe { FindWindowW(w!("Progman"), None) }.ok().filter(|h| !h.is_invalid())?;
    unsafe {
        let _ = SendMessageTimeoutW(progman, SPAWN_WORKERW, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
    }
    if find_child(Some(progman), None, w!("WorkerW")).is_some() {
        let icons = find_child(Some(progman), None, w!("SHELLDLL_DefView"));
        return Some(Host { parent: progman, below: icons });
    }
    unsafe extern "system" fn holds_icons(top: HWND, data: LPARAM) -> BOOL {
        if find_child(Some(top), None, w!("SHELLDLL_DefView")).is_some() {
            // SAFETY: `data` is the address of the Option below, alive for the call.
            unsafe { *(data.0 as *mut Option<HWND>) = find_child(None, Some(top), w!("WorkerW")) };
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut worker: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(holds_icons), LPARAM(&mut worker as *mut _ as isize));
    }
    worker.map(|parent| Host { parent, below: None })
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Share of `monitor` that must be hidden for the wallpaper to pause.
const HIDDEN_ENOUGH: f32 = 0.95;

/// True when windows of other processes hide (almost) all of `monitor`, so
/// a wallpaper there can hardly be seen: a maximized or full-screen
/// window, or several windows that together leave less than 5% of it.
pub fn covered(monitor: RECT) -> bool {
    struct Search {
        monitor: RECT,
        me: u32,
        rects: Vec<(i32, i32, i32, i32)>,
    }
    unsafe extern "system" fn check(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the address of the Search below, alive for the call.
        let s = unsafe { &mut *(data.0 as *mut Search) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == s.me {
                return BOOL(1);
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_err() {
                return BOOL(1);
            }
            let m = s.monitor;
            if r.right <= m.left || r.left >= m.right || r.bottom <= m.top || r.top >= m.bottom {
                return BOOL(1);
            }
            // Overlays that let the clicks through hide nothing.
            let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            if ex.contains(WS_EX_TRANSPARENT)
                || matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
                || crate::windows_list::is_cloaked(hwnd)
            {
                return BOOL(1);
            }
            let center = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let on_monitor = center.0 >= m.left && center.0 < m.right && center.1 >= m.top && center.1 < m.bottom;
            if on_monitor && IsZoomed(hwnd).as_bool() {
                // Maximized: what is left around it is only the dock.
                r = m;
            }
            s.rects.push((r.left, r.top, r.right, r.bottom));
        }
        BOOL(1)
    }
    let mut s = Search { monitor, me: std::process::id(), rects: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(check), LPARAM(&mut s as *mut _ as isize));
    }
    let m = (monitor.left, monitor.top, monitor.right, monitor.bottom);
    lunar_core::wallpaper::coverage(m, &s.rects) >= HIDDEN_ENOUGH
}

/// True while the PC runs on battery.
pub fn on_battery() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st) }.is_ok() && st.ACLineStatus == 0
}

/// True while the user cannot see the desktop: the PC is locked, or the
/// secure desktop (a UAC prompt, Ctrl+Alt+Del) is in front.
pub fn locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS,
        UOI_NAME,
    };
    let Ok(desk) = (unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_ACCESS_FLAGS(0)) }) else {
        // Not allowed to open the input desktop: it is not the user's.
        return true;
    };
    let mut name = [0u16; 64];
    let mut needed = 0u32;
    let ok = unsafe {
        GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(desk.0),
            UOI_NAME,
            Some(name.as_mut_ptr() as *mut _),
            (name.len() * 2) as u32,
            Some(&mut needed),
        )
    };
    unsafe {
        let _ = CloseDesktop(desk);
    }
    if ok.is_err() {
        return false;
    }
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    !String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
}

/// True when a normal window of another app overlaps `area` (screen
/// coordinates): a maximized or full-screen window, or a small one moved
/// onto it. Minimized, hidden and cloaked windows (other virtual desktops),
/// tool windows, overlays that take no input and the desktop itself do not
/// count, so a window far from `area` never does.
pub fn overlaps(area: RECT) -> bool {
    struct Search {
        area: RECT,
        me: u32,
        found: bool,
    }
    unsafe extern "system" fn check(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the address of the Search below, alive for the call.
        let s = unsafe { &mut *(data.0 as *mut Search) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || ex.contains(WS_EX_TRANSPARENT) {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == s.me {
                return BOOL(1);
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_err() {
                return BOOL(1);
            }
            let a = s.area;
            // Windows 10/11 frames carry an invisible resize border of a few
            // pixels; ignore touches thinner than that.
            const SLACK: i32 = 8;
            let touches = r.left < a.right - SLACK
                && r.right > a.left + SLACK
                && r.top < a.bottom - SLACK
                && r.bottom > a.top + SLACK;
            if !touches {
                return BOOL(1);
            }
            if matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
                || crate::windows_list::is_cloaked(hwnd)
            {
                return BOOL(1);
            }
        }
        s.found = true;
        BOOL(0)
    }
    let mut s = Search { area, me: std::process::id(), found: false };
    unsafe {
        let _ = EnumWindows(Some(check), LPARAM(&mut s as *mut _ as isize));
    }
    s.found
}

/// True while Windows' battery saver is on, or the PC runs on a battery
/// at 20% or less.
pub fn battery_saver() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut st) }.is_err() {
        return false;
    }
    let saver = st.SystemStatusFlag & 1 != 0;
    // ACLineStatus 0 = on battery; BatteryLifePercent 255 = unknown.
    let low = st.ACLineStatus == 0 && st.BatteryLifePercent <= 20;
    saver || low
}

/// Makes Explorer repaint the static wallpaper, so nothing of a closed
/// live wallpaper stays on screen.
pub fn repaint_wallpaper() {
    let mut path = [0u16; 260];
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(path.as_mut_ptr() as *mut _), SPIF_SENDCHANGE);
        }
    }
}

// ------------------------------------------------------------ layout watch

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, PostMessageW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    GA_ROOT, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

static LAYOUT_HOOK: AtomicIsize = AtomicIsize::new(0);
static LAYOUT_TARGET: AtomicIsize = AtomicIsize::new(0);
static LAYOUT_MSG: AtomicU32 = AtomicU32::new(0);
/// A message is on its way and not handled yet: one is enough.
static LAYOUT_PENDING: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn on_layout(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32) {
    let relevant =
        matches!(event, EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY);
    if !relevant || object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    // Only top-level windows; destroyed ones can no longer be asked.
    if event != EVENT_OBJECT_DESTROY && unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return;
    }
    let target = LAYOUT_TARGET.load(Ordering::Relaxed);
    if target != 0 && !LAYOUT_PENDING.swap(true, Ordering::AcqRel) {
        unsafe {
            let _ =
                PostMessageW(Some(HWND(target as *mut _)), LAYOUT_MSG.load(Ordering::Relaxed), WPARAM(0), LPARAM(0));
        }
    }
}

/// Posts `msg` to `hwnd` when a top-level window of another app moves,
/// resizes, is maximized, minimized, shown, hidden or closed. At most one
/// message waits at a time: call [`layout_handled`] when it arrives. Event
/// driven, so it costs nothing while nothing changes. The calling thread
/// must pump messages.
pub fn watch_layout(hwnd: HWND, msg: u32) {
    LAYOUT_TARGET.store(hwnd.0 as isize, Ordering::Relaxed);
    LAYOUT_MSG.store(msg, Ordering::Relaxed);
    if LAYOUT_HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    let hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_layout),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if hook.is_invalid() {
        log::warn!("could not watch window layout");
        return;
    }
    LAYOUT_HOOK.store(hook.0 as isize, Ordering::Relaxed);
}

/// The message posted by [`watch_layout`] was handled; the next change
/// posts another.
pub fn layout_handled() {
    LAYOUT_PENDING.store(false, Ordering::Release);
}

/// Stops [`watch_layout`].
pub fn stop_watching_layout() {
    let h = LAYOUT_HOOK.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(h as *mut _));
        }
    }
    LAYOUT_PENDING.store(false, Ordering::Release);
}

/// The user's Desktop folder (follows OneDrive or a moved Desktop).
pub fn desktop_folder() -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(std::path::PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}
