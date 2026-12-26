//! Whether the PC is locked.
//!
//! Windows shows the lock screen's picture on the user's own desktop, where
//! keyboard and mouse hooks still run and windows can still ask for the
//! front. Anything of the kind can leave the lock screen without the key or
//! the click that opens the PIN, so while [`locked`] says so the hooks let
//! everything through and nothing of Lunar's is brought to the front.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::PWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION, WTSINFOEXW, WTS_CURRENT_SESSION,
};
use windows::Win32::UI::WindowsAndMessaging::{WTS_SESSION_LOCK, WTS_SESSION_UNLOCK};

static LOCKED: AtomicBool = AtomicBool::new(false);

/// `WTS_SESSIONSTATE_LOCK` and `WTS_SESSIONSTATE_UNLOCK`; other values mean
/// Windows does not know.
const STATE_LOCKED: i32 = 0;
const STATE_UNLOCKED: i32 = 1;

/// Sends `WM_WTSSESSION_CHANGE` to `hwnd`; pass its `wparam` to [`note`].
pub fn watch(hwnd: HWND) {
    if let Err(e) = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
        log::warn!("session: Windows will not say when the PC is locked: {e}");
    }
    LOCKED.store(ask() == Some(true), Ordering::Relaxed);
}

pub fn stop_watching(hwnd: HWND) {
    unsafe {
        let _ = WTSUnRegisterSessionNotification(hwnd);
    }
}

/// The PC is locked, as far as is known. Cheap: the hooks ask it.
pub fn locked() -> bool {
    LOCKED.load(Ordering::Relaxed)
}

/// Takes the `wparam` of a `WM_WTSSESSION_CHANGE`.
pub fn note(event: usize) {
    match event as u32 {
        WTS_SESSION_LOCK => set(true),
        WTS_SESSION_UNLOCK => set(false),
        _ => {}
    }
}

/// Asks Windows again while locked, so a message that never came cannot
/// leave Lunar without its shortcuts. Call it now and then.
pub fn check() {
    if locked() && ask() == Some(false) {
        set(false);
    }
}

fn set(locked: bool) {
    if LOCKED.swap(locked, Ordering::Relaxed) != locked {
        log::info!("session: {}", if locked { "locked" } else { "unlocked" });
    }
}

/// What Windows says now; `None` when it does not know.
pub(crate) fn ask() -> Option<bool> {
    let mut data = PWSTR::null();
    let mut size = 0u32;
    unsafe { WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut size) }.ok()?;
    if data.is_null() {
        return None;
    }
    let flags = (size as usize >= size_of::<WTSINFOEXW>()).then(|| {
        // SAFETY: Windows filled a WTSINFOEXW, whose only level is 1.
        unsafe { (*data.0.cast::<WTSINFOEXW>()).Data.WTSInfoExLevel1.SessionFlags }
    });
    unsafe { WTSFreeMemory(data.0.cast()) };
    match flags {
        Some(STATE_LOCKED) => Some(true),
        Some(STATE_UNLOCKED) => Some(false),
        _ => None,
    }
}

/// When this session signed in, as a `FILETIME` count (100 ns since 1601),
/// and how long ago in milliseconds. `None` when Windows does not say.
/// Unlike the time since the PC started, this is short after every sign-in,
/// also after signing out and in again or after a shutdown with Fast
/// Startup, where Windows keeps running underneath.
pub fn signed_in() -> Option<(i64, u64)> {
    let mut data = PWSTR::null();
    let mut size = 0u32;
    unsafe { WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut size) }.ok()?;
    if data.is_null() {
        return None;
    }
    let times = (size as usize >= size_of::<WTSINFOEXW>()).then(|| {
        // SAFETY: Windows filled a WTSINFOEXW, whose only level is 1.
        let info = unsafe { &(*data.0.cast::<WTSINFOEXW>()).Data.WTSInfoExLevel1 };
        (info.LogonTime, info.CurrentTime)
    });
    unsafe { WTSFreeMemory(data.0.cast()) };
    let (logon, now) = times?;
    (logon > 0 && now >= logon).then(|| (logon, ((now - logon) / 10_000) as u64))
}
