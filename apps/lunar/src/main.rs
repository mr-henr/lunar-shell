//! Lunar supervisor.
//!
//! A deliberately tiny process that starts the shell modules and restarts
//! them if they crash. If a module crashes [`MAX_CRASHES`] times within
//! [`CRASH_WINDOW`], the supervisor gives up and gives the native Windows
//! taskbar back, so the user is never left without a way to open apps.
//!
//! Usage:
//!   lunar                       start the shell
//!   lunar --install-autostart   start Lunar at sign-in (current user)
//!   lunar --remove-autostart    stop starting Lunar at sign-in
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::process::Command;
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

/// Runs a module until it exits cleanly or crashes too often.
fn supervise(name: &str) {
    let path = sibling(name);
    let mut tracker = CrashTracker::default();
    loop {
        log::info!("starting {}", path.display());
        let status = match Command::new(&path).status() {
            Ok(s) => s,
            Err(e) => {
                log::error!("cannot start {name}: {e}");
                return;
            }
        };
        if status.success() {
            log::info!("{name} exited normally");
            return;
        }
        if status.code() == Some(lunar_core::RESTART_EXIT_CODE) {
            log::info!("{name} was closed by an installer; starting it again in {RESTART_DELAY:?}");
            std::thread::sleep(RESTART_DELAY);
            continue;
        }
        log::warn!("{name} crashed ({status})");
        if !tracker.record(Instant::now()) {
            log::error!("{name} crashed {MAX_CRASHES} times in {CRASH_WINDOW:?}; restoring the native taskbar");
            let _ = Command::new(&path).arg("--restore-taskbar").status();
            return;
        }
        std::thread::sleep(tracker.backoff());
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
    restart_after_updates();
    supervise("lunar-ui");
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
    fn backoff_grows() {
        let mut t = CrashTracker::default();
        let now = Instant::now();
        t.record(now);
        let first = t.backoff();
        t.record(now);
        assert!(t.backoff() > first);
    }
}
