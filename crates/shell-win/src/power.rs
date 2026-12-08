//! The Start menu's power options: lock, sign out, sleep, hibernate,
//! restart and shut down.

use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::System::Power::{IsPwrHibernateAllowed, IsPwrSuspendAllowed, SetSuspendState};
use windows::Win32::System::Shutdown::LockWorkStation;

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
pub fn available() -> Vec<Action> {
    let mut list = vec![Action::Lock, Action::SignOut];
    if unsafe { IsPwrSuspendAllowed() } != 0 {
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
