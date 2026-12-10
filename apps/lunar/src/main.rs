//! Lunar supervisor.
//!
//! A deliberately tiny process that starts the shell modules and restarts
//! them if they crash. If a module crashes [`MAX_CRASHES`] times within
//! [`CRASH_WINDOW`], the supervisor gives up and gives the native Windows
//! taskbar back, so the user is never left without a way to open apps.
//!
//! Win+Esc turns Lunar off (the Windows taskbar comes back) and on again;
//! the supervisor stays running, tiny, to listen for it.
//!
//! Usage:
//!   lunar                       start the shell (or turn it back on)
//!   lunar --install-autostart   start Lunar at sign-in (current user)
//!   lunar --remove-autostart    stop starting Lunar at sign-in
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_CRASHES: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(60);
/// Pause before starting the UI again after an installer closed it.
const RESTART_DELAY: Duration = Duration::from_secs(5);

/// Restart bookkeeping, kept separate from process handling so it can be tested.
#[derive(Default)]
struct CrashTracker {
    crashes: Vec<Instant>,
}

impl CrashTracker {
    /// Records a crash at `now`. Returns `false` once the module should stop being restarted.
    fn record(&mut self, now: Instant) -> bool {
        self.crashes.retain(|t| now.duration_since(*t) < CRASH_WINDOW);
        self.crashes.push(now);
        self.crashes.len() < MAX_CRASHES
    }

    /// Delay before the next restart grows with recent crashes.
    fn backoff(&self) -> Duration {
        Duration::from_millis(300 * self.crashes.len() as u64)
    }
}

fn sibling(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// How one run of the UI ended, and what the supervisor does next.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Start it again after this pause.
    Restart(Duration),
    /// Leave it off until Win+Esc (or another `lunar`) asks for it.
    Wait,
    /// It crashed too often: give the native taskbar back, then wait.
    GiveUp,
}

/// Decides what follows an exit with `code` (`None`: killed or crashed
/// without a code). Kept apart from process handling so it can be tested.
fn after_exit(code: Option<i32>, tracker: &mut CrashTracker, now: Instant) -> Next {
    match code {
        Some(0) => Next::Wait,
        Some(c) if c == lunar_core::RESTART_EXIT_CODE => Next::Restart(RESTART_DELAY),
        _ if tracker.record(now) => Next::Restart(tracker.backoff()),
        _ => Next::GiveUp,
    }
}

/// Runs the UI and keeps it alive. Win+Esc turns it off (the Windows
/// taskbar comes back) and on again; so does starting `lunar` a second
/// time while it is off. The supervisor itself stays, tiny, waiting.
#[cfg(windows)]
mod run {
    use super::{after_exit, sibling, CrashTracker, Next};
    use std::os::windows::io::AsRawHandle;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use std::time::Instant;
    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_NOREPEAT, MOD_WIN, VK_ESCAPE};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, FindWindowW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW,
        RegisterClassW, MSG, PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_ENDSESSION,
        WM_HOTKEY, WM_QUERYENDSESSION, WNDCLASSW,
    };

    /// Windows is signing out or shutting down: Explorer is meant to end.
    static ENDING: AtomicBool = AtomicBool::new(false);
    /// How often the supervisor looks for Explorer.
    const EXPLORER_CHECK: Duration = Duration::from_secs(5);
    /// Explorer gone this long (after it was up) is started again.
    const EXPLORER_GONE: Duration = Duration::from_secs(8);
    /// Explorer never seen this long after the supervisor started.
    const EXPLORER_NEVER: Duration = Duration::from_secs(60);

    const CLASS: windows::core::PCWSTR = w!("LunarShell.Supervisor");
    /// Posted by a second `lunar` to the first one: start the UI if it is off.
    const WM_START: u32 = WM_APP + 1;
    const HOTKEY_TOGGLE: i32 = 1;

    unsafe extern "system" fn window_proc(
        hwnd: windows::Win32::Foundation::HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        match msg {
            WM_QUERYENDSESSION => {
                ENDING.store(true, Ordering::Relaxed);
                windows::Win32::Foundation::LRESULT(1)
            }
            // A sign-out that was cancelled.
            WM_ENDSESSION if wparam.0 == 0 => {
                ENDING.store(false, Ordering::Relaxed);
                windows::Win32::Foundation::LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    /// Explorer's desktop window exists: Explorer runs as the shell.
    fn explorer_running() -> bool {
        unsafe { FindWindowW(w!("Progman"), None) }.is_ok_and(|h| !h.is_invalid())
    }

    /// Starts Explorer again when it ended (it can crash at sign-in) and
    /// Windows did not bring it back, so the desktop never stays black.
    struct ExplorerWatch {
        started: Instant,
        seen: bool,
        gone_since: Option<Instant>,
        last_start: Option<Instant>,
    }

    impl ExplorerWatch {
        fn new() -> Self {
            Self { started: Instant::now(), seen: false, gone_since: None, last_start: None }
        }

        fn check(&mut self) {
            let now = Instant::now();
            if explorer_running() {
                self.seen = true;
                self.gone_since = None;
                return;
            }
            let since = *self.gone_since.get_or_insert(now);
            let late = if self.seen {
                now.duration_since(since) >= EXPLORER_GONE
            } else {
                now.duration_since(self.started) >= EXPLORER_NEVER
            };
            let recently = self.last_start.is_some_and(|t| now.duration_since(t) < EXPLORER_NEVER);
            if late && !recently && !ENDING.load(Ordering::Relaxed) {
                log::warn!("Explorer is not running; starting it again");
                let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
                let exe = std::path::Path::new(&windir).join("explorer.exe");
                if let Err(e) = Command::new(exe).spawn() {
                    log::error!("cannot start Explorer: {e}");
                }
                self.last_start = Some(now);
            }
        }
    }

    /// Hands over to a supervisor that is already running, if any.
    pub fn hand_over() -> bool {
        let Ok(other) = (unsafe { FindWindowW(CLASS, None) }) else { return false };
        log::info!("a supervisor is already running: asking it to start Lunar");
        unsafe { PostMessageW(Some(other), WM_START, WPARAM(0), LPARAM(0)) }.is_ok()
    }

    fn spawn(name: &str) -> Option<Child> {
        let path = sibling(name);
        log::info!("starting {}", path.display());
        Command::new(&path).spawn().map_err(|e| log::error!("cannot start {name}: {e}")).ok()
    }

    /// Asks the running UI to close cleanly, as its dock menu's "Quit" does.
    fn turn_off(child: &mut Child) {
        match unsafe { FindWindowW(w!("LunarShell.Dock"), None) } {
            Ok(dock) => unsafe {
                let _ = PostMessageW(Some(dock), WM_CLOSE, WPARAM(lunar_core::TOGGLE_CLOSE_TAG), LPARAM(0));
            },
            Err(_) => {
                log::warn!("no dock window to close; stopping the UI");
                let _ = child.kill();
            }
        }
    }

    pub fn supervise(name: &str) {
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                // A hidden top-level window: it hears sign-out, which a
                // message-only one does not.
                None,
                None,
                Some(instance.into()),
                None,
            )
            .unwrap_or_default()
        };
        let hotkey =
            unsafe { RegisterHotKey(Some(hwnd), HOTKEY_TOGGLE, MOD_WIN | MOD_NOREPEAT, u32::from(VK_ESCAPE.0)) };
        if let Err(e) = &hotkey {
            log::warn!("Win+Esc is taken by another program: {e}");
        }
        let mut tracker = CrashTracker::default();
        let mut child = spawn(name);
        let mut restart_at: Option<Instant> = None;
        let mut explorer = ExplorerWatch::new();
        let mut next_check = Instant::now();
        loop {
            let handles: Vec<HANDLE> = child.iter().map(|c| HANDLE(c.as_raw_handle())).collect();
            let until = restart_at.map_or(next_check, |t| t.min(next_check));
            let wait = until.saturating_duration_since(Instant::now()).as_millis() as u32;
            unsafe {
                MsgWaitForMultipleObjects(Some(&handles), false, wait, QS_ALLINPUT);
            }
            if let Some(status) = child.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
                child = None;
                match after_exit(status.code(), &mut tracker, Instant::now()) {
                    Next::Restart(pause) => {
                        log::warn!("{name} ended ({status}); starting it again in {pause:?}");
                        restart_at = Some(Instant::now() + pause);
                    }
                    Next::Wait => log::info!("{name} is off; Win+Esc starts it again"),
                    Next::GiveUp => {
                        log::error!("{name} crashed too often; restoring the native taskbar (Win+Esc tries again)");
                        let _ = Command::new(sibling(name)).arg("--restore-taskbar").status();
                    }
                }
            }
            if Instant::now() >= next_check {
                explorer.check();
                next_check = Instant::now() + EXPLORER_CHECK;
            }
            if restart_at.is_some_and(|t| Instant::now() >= t) {
                restart_at = None;
                child = spawn(name);
            }
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                let toggle = msg.message == WM_HOTKEY && msg.wParam.0 == HOTKEY_TOGGLE as usize;
                let start = msg.message == WM_START;
                match child.as_mut() {
                    Some(c) if toggle => turn_off(c),
                    None if (toggle || start) && restart_at.is_none() => {
                        log::info!("{}: starting Lunar", if toggle { "Win+Esc" } else { "lunar started again" });
                        tracker = CrashTracker::default();
                        child = spawn(name);
                    }
                    _ => {}
                }
            }
            if child.is_none() && restart_at.is_none() && hotkey.is_err() {
                // Nothing could bring it back: leave like before.
                return;
            }
        }
    }
}

#[cfg(windows)]
mod autostart {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    };

    const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

    fn with_run_key(f: impl FnOnce(HKEY) -> bool) -> bool {
        let mut key = HKEY::default();
        if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, RUN_KEY, &mut key) }.is_err() {
            return false;
        }
        let ok = f(key);
        unsafe {
            let _ = RegCloseKey(key);
        }
        ok
    }

    pub fn install() -> bool {
        let exe = std::env::current_exe().unwrap_or_default();
        let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
        let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2) };
        with_run_key(|k| unsafe { RegSetValueExW(k, w!("LunarShell"), None, REG_SZ, Some(bytes)) }.is_ok())
    }

    pub fn remove() -> bool {
        with_run_key(|k| unsafe { RegDeleteValueW(k, w!("LunarShell")) }.is_ok())
    }
}

/// Asks Windows to start the supervisor again when an installer closes it
/// (Restart Manager), but not after a crash, a hang or a reboot.
#[cfg(windows)]
fn restart_after_updates() {
    use windows::core::PCWSTR;
    use windows::Win32::System::Recovery::{
        RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT,
    };
    let flags = RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT;
    if let Err(e) = unsafe { RegisterApplicationRestart(PCWSTR::null(), flags) } {
        log::warn!("cannot register for restart after updates: {e}");
    }
}

fn main() {
    lunar_core::logging::init(&lunar_core::config::log_dir(), "supervisor");
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    {
        if args.iter().any(|a| a == "--install-autostart") {
            let ok = autostart::install();
            log::info!("install autostart: {ok}");
            std::process::exit(if ok { 0 } else { 1 });
        }
        if args.iter().any(|a| a == "--remove-autostart") {
            let ok = autostart::remove();
            log::info!("remove autostart: {ok}");
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    let _ = args;
    #[cfg(windows)]
    {
        if run::hand_over() {
            return;
        }
        restart_after_updates();
        run::supervise("lunar-ui");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_after_three_quick_crashes() {
        let mut t = CrashTracker::default();
        let now = Instant::now();
        assert!(t.record(now));
        assert!(t.record(now + Duration::from_secs(1)));
        assert!(!t.record(now + Duration::from_secs(2)));
    }

    #[test]
    fn old_crashes_are_forgotten() {
        let mut t = CrashTracker::default();
        let now = Instant::now();
        assert!(t.record(now));
        assert!(t.record(now + Duration::from_secs(1)));
        assert!(t.record(now + CRASH_WINDOW + Duration::from_secs(5)));
    }

    #[test]
    fn exits_decide_what_follows() {
        let mut t = CrashTracker::default();
        let now = Instant::now();
        assert_eq!(after_exit(Some(0), &mut t, now), Next::Wait);
        assert_eq!(after_exit(Some(lunar_core::RESTART_EXIT_CODE), &mut t, now), Next::Restart(RESTART_DELAY));
        assert!(matches!(after_exit(Some(1), &mut t, now), Next::Restart(_)));
        assert!(matches!(after_exit(None, &mut t, now), Next::Restart(_)));
        assert_eq!(after_exit(Some(1), &mut t, now), Next::GiveUp);
    }

    #[test]
    fn backoff_grows() {
        let mut t = CrashTracker::default();
        let now = Instant::now();
        t.record(now);
        let first = t.backoff();
        t.record(now);
        assert!(t.backoff() > first);
    }
}
