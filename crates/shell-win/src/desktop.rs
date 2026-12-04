//! The desktop behind the icons: where a live wallpaper window lives, and
//! whether anything currently hides the desktop.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed, SendMessageTimeoutW, SystemParametersInfoW, SMTO_NORMAL, SPIF_SENDCHANGE,
    SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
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

/// True when a visible window of another process is maximized on `monitor`
/// or covers it, so a wallpaper there cannot be seen.
pub fn covered(monitor: RECT) -> bool {
    struct Search {
        monitor: RECT,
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
            let center = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let on_monitor = center.0 >= m.left && center.0 < m.right && center.1 >= m.top && center.1 < m.bottom;
            if !on_monitor {
                return BOOL(1);
            }
            let fills = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
            if !(IsZoomed(hwnd).as_bool() || fills) {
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
    let mut s = Search { monitor, me: std::process::id(), found: false };
    unsafe {
        let _ = EnumWindows(Some(check), LPARAM(&mut s as *mut _ as isize));
    }
    s.found
}

/// True while Windows' battery saver is on.
pub fn battery_saver() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st) }.is_ok() && st.SystemStatusFlag & 1 != 0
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
