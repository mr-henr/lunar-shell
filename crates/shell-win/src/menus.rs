//! Light or dark native menus (the dock's right-click menu, tray menus).
//!
//! Windows has no documented switch for this in desktop apps. The one File
//! Explorer uses is `SetPreferredAppMode` in uxtheme.dll (ordinal 135,
//! Windows 10 1903 and later), followed by `FlushMenuThemes` (ordinal 136).
//! Both are looked up at run time; on builds without them nothing changes
//! and menus stay light.

use windows::core::{s, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

/// `PreferredAppMode` values.
const FORCE_DARK: i32 = 2;
const FORCE_LIGHT: i32 = 3;

/// Makes this process's native menus dark or light.
pub fn set_dark(dark: bool) {
    unsafe {
        let Ok(module) = LoadLibraryA(s!("uxtheme.dll")) else { return };
        let ordinal = |n: usize| GetProcAddress(module, PCSTR(n as *const u8));
        let Some(set_mode) = ordinal(135) else { return };
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
        set_mode(if dark { FORCE_DARK } else { FORCE_LIGHT });
        if let Some(flush) = ordinal(136) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}
