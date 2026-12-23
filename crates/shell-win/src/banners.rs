//! Windows' notification banners (the pop-ups in the screen corner), per
//! app. While the island shows notifications, Lunar can turn the banners
//! off so each notification shows once; the notifications still reach the
//! notification center, where Lunar reads them. Each change is recorded and
//! put back when the option is turned off or Lunar quits.
//!
//! The setting is the `ShowBanner` value under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\<app>`,
//! the same one Settings > System > Notifications changes.

use lunar_core::notices::{self, Changed};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, REG_DWORD, RRF_RT_REG_DWORD,
};

const SETTINGS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings");
const SHOW_BANNER: PCWSTR = w!("ShowBanner");

fn record_path() -> std::path::PathBuf {
    lunar_core::config::config_dir().join("banners.txt")
}

fn key_path(app: &str) -> Vec<u16> {
    crate::wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings\\{app}"))
}

/// Apps Windows keeps notification settings for.
fn apps() -> Vec<String> {
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, SETTINGS, None, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        let r = unsafe {
            RegEnumKeyExW(key, index, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None)
        };
        if r != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..len as usize]));
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
    out
}

fn show_banner(app: &str) -> Option<u32> {
    let path = key_path(app);
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            SHOW_BANNER,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then_some(value)
}

fn set_show_banner(app: &str, value: Option<u32>) -> bool {
    let path = key_path(app);
    let mut key = HKEY::default();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), &mut key) } != ERROR_SUCCESS {
        return false;
    }
    let ok = match value {
        Some(v) => {
            (unsafe { RegSetValueExW(key, SHOW_BANNER, None, REG_DWORD, Some(&v.to_le_bytes())) }) == ERROR_SUCCESS
        }
        // A value that is already gone is put back too.
        None => matches!(unsafe { RegDeleteValueW(key, SHOW_BANNER) }, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND),
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok
}

fn load() -> Vec<Changed> {
    std::fs::read_to_string(record_path()).map(|t| notices::read_record(&t)).unwrap_or_default()
}

fn save(changed: &[Changed]) {
    let path = record_path();
    if changed.is_empty() {
        let _ = std::fs::remove_file(path);
    } else if let Err(e) = std::fs::write(&path, notices::write_record(changed)) {
        log::warn!("banners: could not save {}: {e}", path.display());
    }
}

/// Turns off the banners of every app that shows them, plus `extra` (an
/// app seen sending a notification that has no settings yet). Returns how
/// many were turned off now.
pub fn silence(extra: Option<&str>) -> usize {
    let mut changed = load();
    let mut names = apps();
    if let Some(app) = extra.filter(|a| !a.is_empty()) {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(app)) {
            names.push(app.to_string());
        }
    }
    let current: Vec<(String, Option<u32>)> = names.into_iter().map(|n| (n.clone(), show_banner(&n))).collect();
    let mut count = 0;
    for (app, before) in notices::to_silence(&current) {
        if set_show_banner(app, Some(0)) {
            // An app already recorded keeps the value it had before Lunar
            // first changed it.
            if !notices::recorded(&changed, app) {
                changed.push(Changed { app: app.clone(), before: *before });
            }
            count += 1;
        }
    }
    if count > 0 {
        save(&changed);
        log::info!("banners: turned off for {count} apps (the island shows their notifications)");
    }
    count
}

/// Puts back every banner setting Lunar changed.
pub fn restore() {
    let changed = load();
    if changed.is_empty() {
        return;
    }
    let mut left = Vec::new();
    for c in changed {
        if !set_show_banner(&c.app, c.before) {
            left.push(c);
        }
    }
    log::info!("banners: put back ({} could not be)", left.len());
    save(&left);
}
