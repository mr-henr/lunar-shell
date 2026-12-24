//! The windows that appear on the dock, grouped by application.

use windows::core::{w, BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    RegisterShellHookWindow, RegisterWindowMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER,
    SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindow {
    pub hwnd: isize,
    /// Grouping key: lowercase executable path.
    pub app_key: String,
    pub exe_path: String,
    /// AppUserModelID the window is grouped under: the one it sets, or the
    /// one of the package its program belongs to.
    pub app_id: Option<String>,
    pub title: String,
    pub minimized: bool,
}

impl AppWindow {
    pub fn handle(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
}

/// Path of the executable that owns the window.
pub fn exe_path_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
    unsafe {
        let _ = CloseHandle(process);
    }
    ok.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

fn title_of(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let hr = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, size_of::<u32>() as u32)
    };
    hr.is_ok() && cloaked != 0
}

/// The AppUserModelID Windows groups a window under, when it has one.
pub fn app_id_of(hwnd: HWND) -> Option<String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let mut value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let _ = PropVariantClear(&mut value);
        text.filter(|t| !t.is_empty())
    }
}

/// The AppUserModelID of a process that runs from a package (a Store app).
fn packaged_app_id(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    let found = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let found = GetApplicationUserModelId(process, &mut len, Some(PWSTR(buf.as_mut_ptr())));
        let _ = CloseHandle(process);
        found
    };
    // The length counts the final NUL.
    (found.0 == 0 && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
}

/// A window of Windows' own shell that takes the foreground without being an
/// app: the touch keyboard and emoji panel (TextInputHost), the Start and
/// Search hosts, and the like. The lock screen (LockApp) is not one of them:
/// it must hide the dock and the bar like any full-screen app, or they stay
/// above it. Some of them cover the whole monitor while
/// invisible or cloaked, and must not hide the dock.
pub fn is_shell_surface(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || is_cloaked(hwnd) {
        return true;
    }
    let Some(exe) = exe_path_of(hwnd) else { return false };
    let file = exe.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        file.as_str(),
        "textinputhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchapp.exe"
            | "searchhost.exe"
    )
}

/// The app's name as the Start menu shows it, for the window `hwnd`; `None`
/// for the desktop. Store apps run inside ApplicationFrameHost and File
/// Explorer inside explorer.exe, whose own file descriptions ("Application
/// Frame Host", "Windows Explorer") are not the app's name, so their app id
/// is looked up first. Needs COM.
pub fn app_name_of(hwnd: HWND) -> Option<String> {
    let exe = exe_path_of(hwnd)?;
    let file = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
    let app_id = match file.as_str() {
        "explorer.exe" if is_desktop(hwnd) => return None,
        "explorer.exe" => app_id_of(hwnd).or_else(|| Some(EXPLORER_APP_ID.to_string())),
        _ => app_id_of(hwnd),
    };
    let named = app_id.as_deref().and_then(crate::apps::display_name);
    named
        .or_else(|| match file.as_str() {
            // A frame whose app id is not known yet: its title names the app.
            "applicationframehost.exe" => Some(title_of(hwnd)),
            _ => crate::apps::exe_description(&exe),
        })
        .or_else(|| Some(file.trim_end_matches(".exe").to_string()))
        .filter(|n| !n.is_empty())
}

/// File Explorer's AppUserModelID, which the Start menu names "File Explorer".
pub(crate) const EXPLORER_APP_ID: &str = "Microsoft.Windows.Explorer";

/// Same rules the Windows taskbar uses to decide whether a window gets a button.
fn belongs_on_dock(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has_owner = GetWindow(hwnd, GW_OWNER).map(|h| !h.is_invalid()).unwrap_or(false);
        if ex & WS_EX_APPWINDOW.0 == 0 && (has_owner || ex & WS_EX_TOOLWINDOW.0 != 0) {
            return false;
        }
        // Overlays such as an app's screen-sharing frame: clicks pass
        // through them, or they never take focus.
        if ex & WS_EX_TRANSPARENT.0 != 0 || (ex & WS_EX_NOACTIVATE.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0) {
            return false;
        }
    }
    !is_cloaked(hwnd) && !title_of(hwnd).is_empty()
}

/// App windows, from the most recent (top of the z-order) to the oldest.
pub fn enumerate() -> Vec<AppWindow> {
    list(false)
}

/// Like [`enumerate`], with Lunar's own app windows (the settings) too.
pub fn enumerate_all() -> Vec<AppWindow> {
    list(true)
}

fn list(own: bool) -> Vec<AppWindow> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
        out.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut handles as *mut _ as isize));
    }
    let me = unsafe { GetCurrentProcessId() };
    handles
        .into_iter()
        .filter(|&h| belongs_on_dock(h))
        .filter_map(|h| {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            let app = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_APPWINDOW.0 != 0;
            if pid == me && !(own && app) {
                return None;
            }
            let exe = exe_path_of(h).unwrap_or_default();
            let title = title_of(h);
            let lower = exe.to_lowercase();
            // UWP apps all run inside ApplicationFrameHost: the window's
            // app id names the app (as "All apps" does), else its title.
            let app_id = app_id_of(h).or_else(|| packaged_app_id(pid));
            let (app_key, exe) = if lower.ends_with("applicationframehost.exe") {
                match app_id.clone() {
                    Some(id) => {
                        let path = format!("shell:AppsFolder\\{id}");
                        (path.to_lowercase(), path)
                    }
                    None => (format!("uwp:{title}"), exe),
                }
            } else {
                (lower, exe)
            };
            Some(AppWindow {
                hwnd: h.0 as isize,
                app_key,
                exe_path: exe,
                app_id,
                title,
                minimized: unsafe { IsIconic(h) }.as_bool(),
            })
        })
        .collect()
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Whether `hwnd` is the desktop itself (Explorer's `Progman` or a
/// `WorkerW` behind the icons), not an app window.
pub fn is_desktop(hwnd: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut buf) } as usize;
    matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
}

/// Brings a window to the front, as a taskbar button click does.
///
/// Windows of programs run as administrator, and the administrator
/// confirmation (UAC) shown on the normal desktop, can refuse a plain
/// `SetForegroundWindow` from Lunar, which runs without elevation. Then
/// the switch Alt + Tab uses is tried, and last a tap of Alt, which lets
/// the calling process set the foreground window again.
pub fn activate(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::SwitchToThisWindow;
    // Nothing takes the front from the lock screen.
    if crate::session::locked() {
        return;
    }
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        SwitchToThisWindow(hwnd, true);
        if GetForegroundWindow() == hwnd {
            log::info!("activate: {:#x} came to the front through the window switch", hwnd.0 as usize);
            return;
        }
        keybd_event(VK_MENU.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetForegroundWindow(hwnd);
        let _ = BringWindowToTop(hwnd);
        let ok = GetForegroundWindow() == hwnd;
        log::info!(
            "activate: {:#x} {} after an Alt tap ({})",
            hwnd.0 as usize,
            if ok { "came to the front" } else { "still refused" },
            exe_path_of(hwnd).unwrap_or_default().rsplit('\\').next().unwrap_or("?")
        );
    }
}

/// Lets the next [`activate`] bring a window to the front although the keys
/// went to another app: Windows allows it to the process that sent the last
/// input, here an empty mouse event that moves nothing.
pub fn allow_foreground() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    if crate::session::locked() {
        return;
    }
    let empty = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    unsafe {
        SendInput(&[empty], size_of::<INPUT>() as i32);
    }
}

pub fn minimize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// Asks a window to close, the way its title bar's X and the Windows
/// taskbar do (`SC_CLOSE`). An app may still choose to stay in the tray.
pub fn close(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, WM_SYSCOMMAND};
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            log::info!("close: the window is already gone");
            return;
        }
        if let Err(e) = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) {
            // Refused (for example a window of an app run as administrator):
            // try the plain close message.
            log::warn!("close: {e}");
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Subscribes `hwnd` to window created, destroyed and activated events.
/// Returns the id of the message that will carry them.
/// `wparam` of the shell hook message when a window flashes its taskbar
/// button (`HSHELL_FLASH`); `lparam` is the window.
pub const SHELL_FLASH: usize = 0x8006;

pub fn register_shell_hook(hwnd: HWND) -> u32 {
    unsafe {
        let _ = RegisterShellHookWindow(hwnd);
        RegisterWindowMessageW(w!("SHELLHOOK"))
    }
}

/// Message Explorer broadcasts when it recreates its taskbar (Explorer restarted).
pub fn taskbar_created_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// Brings `hwnd` to the foreground even when Windows' focus-stealing rules
/// would refuse it, by briefly sharing input state with the current
/// foreground thread. Used for the launcher, which the user just summoned.
pub fn force_foreground(hwnd: HWND) {
    if crate::session::locked() {
        return;
    }
    unsafe {
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attach = fg_thread != 0 && fg_thread != me;
        if attach {
            let _ = AttachThreadInput(me, fg_thread, true);
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = BringWindowToTop(hwnd);
        // Keyboard focus too: foreground alone can leave keys going nowhere.
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd));
        if attach {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

/// Hands the keyboard from `from` to the window behind it, as Windows does
/// when a window is hidden. Nothing happens when another window has it.
pub fn give_focus_back(from: HWND) {
    if crate::session::locked() || unsafe { GetForegroundWindow() } != from {
        return;
    }
    let next = enumerate_all().into_iter().find(|w| w.handle() != from && !w.minimized).map(|w| w.handle());
    unsafe {
        let _ = SetForegroundWindow(next.unwrap_or_else(|| windows::Win32::UI::WindowsAndMessaging::GetShellWindow()));
    }
}

/// Hides a shown window from the screen without hiding it from Windows
/// (DWM cloaking), or shows it again. A window cloaked while it draws its
/// first frame never flashes an empty (black) frame.
pub fn set_cloaked(hwnd: HWND, cloaked: bool) {
    use windows::core::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    let value = BOOL::from(cloaked);
    let size = size_of::<BOOL>() as u32;
    if let Err(e) = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &value as *const BOOL as *const _, size) } {
        log::debug!("cloak: {e}");
    }
}
