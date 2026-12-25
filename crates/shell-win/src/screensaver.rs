//! Lunar's screen saver in Windows' settings.
//!
//! Windows itself watches for idle time, opens the screen saver and asks for
//! the PIN afterwards, so Lunar does nothing until then. The choice lives
//! under `HKCU\Control Panel\Desktop`; what was there before is recorded and
//! put back when the option is turned off or Lunar is uninstalled.

use lunar_core::config::ScreensaverConfig;
use lunar_core::screensaver::{self, Before};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetShellWindow, PostMessageW, SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETSCREENSAVEACTIVE,
    SPI_SETSCREENSAVESECURE, SPI_SETSCREENSAVETIMEOUT, SYSTEM_PARAMETERS_INFO_ACTION, WM_SYSCOMMAND,
};

/// Held by the screen saver's process while it shows.
pub const RUNNING: PCWSTR = w!("Local\\LunarShell.Saver");
/// `SC_SCREENSAVE`: opens the screen saver chosen in Windows.
const SCREENSAVE: usize = 0xF140;
/// How long the screen saver has to show before the PC is locked without it.
const TO_SHOW: Duration = Duration::from_secs(3);
/// How long the PC may take to be locked once the screen saver is gone.
const TO_LOCK: Duration = Duration::from_secs(5);

const DESKTOP: PCWSTR = w!("Control Panel\\Desktop");
/// Where a company sets the screen saver for its PCs; it wins over ours.
const POLICY: PCWSTR = w!("Software\\Policies\\Microsoft\\Windows\\Control Panel\\Desktop");
const PROGRAM: PCWSTR = w!("SCRNSAVE.EXE");
const ACTIVE: PCWSTR = w!("ScreenSaveActive");
const SECURE: PCWSTR = w!("ScreenSaverIsSecure");
const TIMEOUT: PCWSTR = w!("ScreenSaveTimeOut");

fn record_path() -> std::path::PathBuf {
    lunar_core::config::config_dir().join("screensaver.txt")
}

fn read(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..len]))
}

fn write(name: PCWSTR, value: Option<&str>) -> bool {
    let mut key = HKEY::default();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, DESKTOP, &mut key) } != ERROR_SUCCESS {
        return false;
    }
    let ok = match value {
        Some(v) => {
            let bytes: Vec<u8> = crate::wide(v).iter().flat_map(|c| c.to_le_bytes()).collect();
            (unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(&bytes)) }) == ERROR_SUCCESS
        }
        None => matches!(unsafe { RegDeleteValueW(key, name) }, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND),
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok
}

fn current() -> Before {
    Before {
        program: read(DESKTOP, PROGRAM).filter(|p| !p.is_empty()),
        active: read(DESKTOP, ACTIVE),
        secure: read(DESKTOP, SECURE),
        timeout: read(DESKTOP, TIMEOUT),
    }
}

/// This program's path. Windows starts screen savers by a plain command
/// line, so the short form is used when the drive has one: it has no spaces.
fn program() -> String {
    let long = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    if !long.contains(' ') {
        return long;
    }
    let wide = crate::wide(&long);
    let mut buf = [0u16; 1024];
    let n = unsafe { GetShortPathNameW(PCWSTR(wide.as_ptr()), Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return long;
    }
    String::from_utf16_lossy(&buf[..n])
}

/// Tells the running Windows about a value, which it also saves.
fn tell(action: SYSTEM_PARAMETERS_INFO_ACTION, value: u32) {
    if let Err(e) = unsafe { SystemParametersInfoW(action, value, None, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } {
        log::warn!("screen saver: Windows did not take setting {}: {e}", action.0);
    }
}

/// Puts `to` in Windows' settings, telling it only what changed.
fn put(to: &Before) -> bool {
    let now = current();
    let mut ok = true;
    if now.program != to.program {
        ok &= write(PROGRAM, to.program.as_deref());
    }
    let number = |v: &Option<String>| v.as_deref().and_then(|v| v.trim().parse::<u32>().ok());
    for (action, name, now, to) in [
        (SPI_SETSCREENSAVETIMEOUT, TIMEOUT, &now.timeout, &to.timeout),
        (SPI_SETSCREENSAVESECURE, SECURE, &now.secure, &to.secure),
        (SPI_SETSCREENSAVEACTIVE, ACTIVE, &now.active, &to.active),
    ] {
        if now == to {
            continue;
        }
        tell(action, number(to).unwrap_or(0));
        // What Windows did not write itself, and values that were not there.
        ok &= read(DESKTOP, name) == *to || write(name, to.as_deref());
    }
    ok
}

/// Follows the settings: Lunar's screen saver in Windows, or what was there
/// before. Waits for other programs to hear of the change, so not for the
/// UI thread.
pub fn apply(cfg: &ScreensaverConfig) {
    if !cfg.enabled {
        restore();
        return;
    }
    let path = record_path();
    if !path.exists() {
        let mut before = current();
        if before.is_lunar() {
            // The record was lost; Windows' default is no screen saver.
            before.program = None;
        }
        if let Err(e) = std::fs::write(&path, before.to_text()) {
            log::error!("screen saver: could not save {}: {e}", path.display());
            return;
        }
    }
    let wanted = screensaver::wanted(cfg, program());
    if current() == wanted {
        return;
    }
    let ok = put(&wanted);
    log::info!("screen saver: {} {:?}", if ok { "set in Windows" } else { "not set" }, wanted);
    if read(POLICY, PROGRAM).or_else(|| read(POLICY, ACTIVE)).is_some() {
        log::warn!("screen saver: this PC's administrator chose the screen saver");
    }
}

/// Puts back the screen saver Windows had before Lunar's.
pub fn restore() {
    let path = record_path();
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    // One chosen in Windows meanwhile stays.
    if current().is_lunar() {
        let before = Before::from_text(&text);
        let ok = put(&before);
        log::info!("screen saver: {} {before:?}", if ok { "put back" } else { "could not put back" });
        if !ok {
            return;
        }
    }
    let _ = std::fs::remove_file(path);
}

fn running() -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, RUNNING) } {
        Ok(mutex) => {
            unsafe {
                let _ = CloseHandle(mutex);
            }
            true
        }
        Err(_) => false,
    }
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    true
}

/// Locks the PC with Lunar's screen saver in front, when it is the one in
/// Windows and asks for the PIN. False when it is not: nothing was done.
///
/// Windows does not ask for the PIN when a screen saver closes in its first
/// seconds, which suits one that came by itself but not someone who asked to
/// lock. So the PC is locked here as soon as the screen saver is gone, and
/// also when it does not show.
pub fn lock() -> bool {
    let on = |v: Option<String>| v.is_some_and(|v| v.trim() == "1");
    let now = current();
    if !now.is_lunar() || !on(now.active) || !on(now.secure) {
        return false;
    }
    let spawned = std::thread::Builder::new().name("lock".into()).spawn(|| {
        let asked =
            unsafe { PostMessageW(Some(GetShellWindow()), WM_SYSCOMMAND, WPARAM(SCREENSAVE), LPARAM(0)) }.is_ok();
        if asked && wait_until(TO_SHOW, running) {
            while running() {
                std::thread::sleep(Duration::from_millis(40));
            }
        } else {
            log::warn!("lock: the screen saver did not show; locking without it");
        }
        let locked = wait_until(TO_LOCK, || {
            let locked = crate::session::ask() == Some(true);
            if !locked {
                // Windows may still be leaving the screen saver's desktop.
                crate::power::lock_now();
            }
            locked
        });
        if !locked {
            log::error!("lock: Windows did not lock the PC");
        }
    });
    spawned.is_ok()
}
