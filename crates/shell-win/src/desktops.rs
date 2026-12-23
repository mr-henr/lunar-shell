//! Windows' virtual desktops. There is no public way to list or switch them
//! (the COM interfaces change with each Windows build), so they are read
//! from where Explorer keeps them and driven with Windows' own shortcuts.

use crate::keyboard::send_keys;
use crate::wide;
use lunar_core::desktops::{braced, Desktops};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_F4, VK_LEFT, VK_LWIN, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, SetForegroundWindow};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

fn value(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = vec![0u8; 4096];
    let mut size = buf.len() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    read.is_ok().then(|| {
        buf.truncate(size as usize);
        buf
    })
}

/// The desktops now, with the names given to them.
pub fn read() -> (Desktops, Vec<Option<String>>) {
    let key = format!(r"{EXPLORER}\VirtualDesktops");
    let list = value(&key, "VirtualDesktopIDs", RRF_RT_REG_BINARY).unwrap_or_default();
    let mut session = 0;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    // Windows 11 keeps the current one with the list; Windows 10, by session.
    let current = value(&key, "CurrentVirtualDesktop", RRF_RT_REG_BINARY)
        .or_else(|| {
            let key = format!(r"{EXPLORER}\SessionInfo\{session}\VirtualDesktops");
            value(&key, "CurrentVirtualDesktop", RRF_RT_REG_BINARY)
        })
        .unwrap_or_default();
    let desktops = Desktops::parse(&list, &current);
    let names = desktops
        .ids
        .iter()
        .map(|id| {
            let text = value(&format!(r"{key}\Desktops\{}", braced(id)), "Name", RRF_RT_REG_SZ)?;
            let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let name = String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_string();
            (!name.is_empty()).then_some(name)
        })
        .collect();
    (desktops, names)
}

/// Puts the desktop itself in front, before the calling window hides and the
/// desktops are switched. Otherwise Windows gives the focus to the window
/// behind, and goes back to the desktop where that window is.
pub fn let_go_of_focus() {
    unsafe {
        let _ = SetForegroundWindow(GetShellWindow());
    }
}

/// Goes `distance` desktops to the right, or to the left when negative.
pub fn switch(distance: isize) {
    let key = if distance < 0 { VK_LEFT } else { VK_RIGHT };
    for _ in 0..distance.unsigned_abs() {
        send_keys(&[VK_CONTROL, VK_LWIN, key]);
    }
}

/// Makes a desktop at the end and goes to it.
pub fn create() {
    send_keys(&[VK_CONTROL, VK_LWIN, windows::Win32::UI::Input::KeyboardAndMouse::VK_D]);
}

/// Closes the desktop in use; its windows go to the one beside it.
pub fn close_current() {
    send_keys(&[VK_CONTROL, VK_LWIN, VK_F4]);
}
