//! Whether the user wants quiet: Do Not Disturb, a presentation, or a
//! full-screen game; and a background mode that makes Lunar yield the CPU
//! to a game.

use windows::core::w;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{
    GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, BELOW_NORMAL_PRIORITY_CLASS,
    NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, IsZoomed};

/// A snapshot of what Windows says about the user's attention.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quiet {
    /// Do Not Disturb is on (Windows 11 notification settings).
    pub do_not_disturb: bool,
    /// Presentation settings are on, or an app asked for quiet.
    pub presentation: bool,
    /// A Direct3D game runs in exclusive full screen, or a full-screen
    /// app (often a borderless game or a video) is in front.
    pub game: bool,
}

impl Quiet {
    /// Notifications should wait.
    pub fn hold_notifications(&self) -> bool {
        self.do_not_disturb || self.presentation || self.game
    }
}

/// Windows 11 turns this off while Do Not Disturb is on.
fn toasts_disabled() -> bool {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings"),
            w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    found.is_ok() && value == 0
}

/// Reads the current state. Cheap: one shell query and one registry value.
pub fn read() -> Quiet {
    let state = unsafe { SHQueryUserNotificationState() }.ok();
    Quiet {
        do_not_disturb: toasts_disabled(),
        presentation: state == Some(QUNS_PRESENTATION_MODE),
        game: state == Some(QUNS_RUNNING_D3D_FULL_SCREEN) || (state == Some(QUNS_BUSY) && foreground_fills_monitor()),
    }
}

/// Windows also reports "busy" for a maximized window once the native
/// taskbar is hidden (as it is under Lunar), and game mode then slowed
/// Lunar down for no game. Busy counts only when the window in front
/// really covers its whole monitor and is not merely maximized.
fn foreground_fills_monitor() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || IsZoomed(fg).as_bool() {
            return false;
        }
        let mut rc = RECT::default();
        if GetWindowRect(fg, &mut rc).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        rc.left <= m.left && rc.top <= m.top && rc.right >= m.right && rc.bottom >= m.bottom
    }
}

/// Lowers (or restores) this process's CPU priority and asks Windows to
/// run it on efficient cores at lower clocks (EcoQoS), so a game in front
/// gets the machine. Lunar's UI is hidden behind the game meanwhile.
pub fn set_background_mode(on: bool) {
    unsafe {
        let process = GetCurrentProcess();
        let _ = SetPriorityClass(process, if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        let _ = SetProcessInformation(
            process,
            ProcessPowerThrottling,
            &state as *const _ as *const _,
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}
