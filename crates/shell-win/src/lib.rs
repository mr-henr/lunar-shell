//! Lunar shell library.
//!
//! A Rust take on what ManagedShell does for C#: hide and restore the native
//! taskbar, register AppBars, list app windows, capture the Windows key and
//! extract high-resolution icons, follow system media and control the volume, detect file drags and convert
//! files.
#![cfg(windows)]

pub mod accent;
pub mod access;
pub mod activation;
pub mod appbar;
pub mod apps;
pub mod audio;
pub mod banners;
pub mod bluetooth;
pub mod brightness;
pub mod clipboard;
pub mod controls;
pub mod convert;
pub mod curtain;
pub mod desktop;
pub mod desktop_click;
pub mod desktop_view;
pub mod desktops;
pub mod dialogs;
pub mod drag;
pub mod dragdrop;
pub mod eject;
pub mod flyout;
pub mod focus;
pub mod frames;
pub mod icons;
pub mod keyboard;
pub mod launch;
pub mod lock_screen;
pub mod lyrics;
pub mod media;
pub mod menus;
pub mod monitors;
mod mouse_hook;
pub mod networks;
pub mod notifications;
pub mod pairing;
pub mod picture;
pub mod power;
pub mod power_mode;
pub mod prefs;
pub mod projection;
pub mod radios;
pub mod recent;
pub mod recycle;
pub mod screensaver;
pub mod session;
pub mod snap;
pub mod sound;
pub mod startup;
pub mod sysinfo;
pub mod sysmon;
pub mod taskbar;
pub mod thumbnail;
pub mod tray;
pub mod weather;
pub mod windows_list;

/// Converts a Rust string to null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
