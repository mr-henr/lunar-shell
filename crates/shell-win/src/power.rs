//! The Start menu's power options: lock, sign out, sleep, hibernate,
//! restart and shut down; and the battery's state.

use lunar_core::battery::Battery;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Mutex, Once, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, IsPwrHibernateAllowed, IsPwrSuspendAllowed,
    PowerSettingRegisterNotification, SetSuspendState, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING,
    SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::WindowsAndMessaging::{
    SendNotifyMessageW, DEVICE_NOTIFY_CALLBACK, HWND_BROADCAST, SC_MONITORPOWER, WM_SYSCOMMAND,
};

/// The laptop's battery now; `None` on a PC without one.
pub fn battery() -> Option<Battery> {
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st) }.ok()?;
    Battery::from_windows(st.ACLineStatus, st.BatteryFlag, st.BatteryLifePercent, st.BatteryLifeTime)
}

/// The screen's state (0 off, 1 on, 2 dimmed) and when it became so.
static DISPLAY: Mutex<Option<(u8, Instant)>> = Mutex::new(None);
/// Waking or dimming the screen moves its brightness for about this long.
const DISPLAY_SETTLE: Duration = Duration::from_millis(1500);

unsafe extern "system" fn on_display_state(
    _context: *const core::ffi::c_void,
    _kind: u32,
    setting: *const core::ffi::c_void,
) -> u32 {
    // SAFETY: Windows passes a POWERBROADCAST_SETTING for this subscription.
    if let Some(s) = unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() } {
        if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
            let mut display = DISPLAY.lock().unwrap_or_else(PoisonError::into_inner);
            // The first call only says how the screen is.
            let since = match *display {
                Some(_) => Instant::now(),
                None => Instant::now().checked_sub(DISPLAY_SETTLE).unwrap_or_else(Instant::now),
            };
            *display = Some((s.Data[0], since));
        }
    }
    0
}

/// Follows Windows dimming the screen, turning it off and on, for
/// [`display_steady`]. Stays for the life of the process.
pub fn follow_display() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let params =
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_display_state), Context: std::ptr::null_mut() };
        let mut handle = std::ptr::null_mut();
        // SAFETY: Windows copies the parameters during the call.
        let r = unsafe {
            PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&params as *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS) as *mut _),
                &mut handle,
            )
        };
        if r.is_err() {
            log::warn!("power: cannot follow the screen's state ({r:?})");
        }
    });
}

/// The screen is on, and Windows is not dimming or waking it.
pub fn display_steady() -> bool {
    DISPLAY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_none_or(|(state, since)| state == 1 && since.elapsed() >= DISPLAY_SETTLE)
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

/// Locks the PC, as Win+L does.
pub(crate) fn lock_now() {
    if let Err(e) = unsafe { LockWorkStation() } {
        log::warn!("lock: {e}");
    }
}

/// Does it now, as the Start menu would.
pub fn run(action: Action) {
    log::info!("power: {action:?}");
    match action {
        Action::Lock => {
            if !crate::screensaver::lock() {
                lock_now();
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
