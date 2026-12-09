//! Starting Lunar at sign-in: the `LunarShell` value of the current user's
//! `Run` key, which the installer's "Start with Windows" task writes too.
//! It points at the supervisor (`lunar.exe`) next to this program.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("LunarShell");

/// Lunar starts at sign-in.
pub fn enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

/// Starts Lunar at sign-in, or stops doing so. Returns whether it worked.
pub fn set(on: bool) -> bool {
    let mut key = HKEY::default();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, RUN_KEY, &mut key) }.is_err() {
        return false;
    }
    let ok = if on {
        let exe = std::env::current_exe().unwrap_or_default().with_file_name("lunar.exe");
        let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
        let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2) };
        unsafe { RegSetValueExW(key, VALUE, None, REG_SZ, Some(bytes)) }.is_ok()
    } else {
        unsafe { RegDeleteValueW(key, VALUE) }.is_ok()
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    log::info!("start with Windows {}: {}", if on { "on" } else { "off" }, if ok { "done" } else { "failed" });
    ok
}
