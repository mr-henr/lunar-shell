//! The Start menu's power options: lock, sign out, sleep, hibernate,
//! restart and shut down; and the battery's state.

use lunar_core::battery::Battery;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, IsPwrHibernateAllowed, IsPwrSuspendAllowed, SetSuspendState,
    SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::WindowsAndMessaging::{SendNotifyMessageW, HWND_BROADCAST, SC_MONITORPOWER, WM_SYSCOMMAND};

/// The laptop's battery now; `None` on a PC without one.
pub fn battery() -> Option<Battery> {
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st) }.ok()?;
    Battery::from_windows(st.ACLineStatus, st.BatteryFlag, st.BatteryLifePercent, st.BatteryLifeTime)
}

/// One entry of the power menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    SignOut,
    Sleep,
    Hibernate,
    Restart,
    ShutDown,
}

/// The actions this PC offers, in menu order. Sleep and hibernate are left
/// out where Windows has them turned off.
/// Modern Standby (S0 low power idle): such PCs have no classic sleep
/// state, and "sleep" means turning the screen off.
fn modern_standby() -> bool {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    let ok = unsafe { GetPwrCapabilities(&mut caps) };
    ok != 0 && caps.AoAc != 0
}

pub fn available() -> Vec<Action> {
    let mut list = vec![Action::Lock, Action::SignOut];
    if unsafe { IsPwrSuspendAllowed() } != 0 || modern_standby() {
        list.push(Action::Sleep);
    }
    if unsafe { IsPwrHibernateAllowed() } != 0 {
        list.push(Action::Hibernate);
    }
    list.extend([Action::Restart, Action::ShutDown]);
    list
}

/// Runs `shutdown.exe` without a console window.
fn shutdown_exe(args: &[&str]) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if let Err(e) = Command::new("shutdown.exe").args(args).creation_flags(CREATE_NO_WINDOW).spawn() {
        log::warn!("shutdown.exe {args:?}: {e}");
    }
}

/// Does it now, as the Start menu would.
pub fn run(action: Action) {
    log::info!("power: {action:?}");
    match action {
        Action::Lock => {
            if let Err(e) = unsafe { LockWorkStation() } {
                log::warn!("lock: {e}");
            }
        }
        Action::SignOut => shutdown_exe(&["/l"]),
        Action::Sleep if modern_standby() => unsafe {
            // Turning the display off is how Modern Standby PCs go to sleep.
            let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
        },
        Action::Sleep => unsafe {
            SetSuspendState(0, 0, 0);
        },
        Action::Hibernate => unsafe {
            SetSuspendState(1, 0, 0);
        },
        Action::Restart => shutdown_exe(&["/r", "/t", "0"]),
        // /hybrid keeps Fast Startup, like Shut down in the Start menu.
        Action::ShutDown => shutdown_exe(&["/s", "/hybrid", "/t", "0"]),
    }
}
