//! The picture Windows shows before the PIN, which a key or a click lifts,
//! and Windows' own policy to leave it out: "Do not display the lock
//! screen", `NoLockScreen` under `HKLM\SOFTWARE\Policies`.
//!
//! Microsoft documents the policy for the Pro, Enterprise and Education
//! editions only, though Windows 10 Home (build 19045) follows it too. Whether it works here is therefore seen, not assumed:
//! [`watch`] looks at the lock screen after the PC is locked, and what it
//! finds is kept in `%APPDATA%\Lunar\curtain.txt`, for this build of Windows.
//!
//! The PIN, and everything that protects it, stays Windows'.

use lunar_core::curtain::Record;
use std::path::PathBuf;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};

const POLICY: PCWSTR = w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization");
const NO_LOCK_SCREEN: PCWSTR = w!("NoLockScreen");
/// Windows' own tool gets a minute, most of it for the question.
const PATIENCE_MS: u32 = 60_000;

fn record_path() -> PathBuf {
    lunar_core::config::config_dir().join("curtain.txt")
}

fn record() -> Record {
    std::fs::read_to_string(record_path()).map(|t| Record::from_text(&t)).unwrap_or_default()
}

fn save(record: &Record) {
    let path = record_path();
    let done = if *record == Record::default() {
        std::fs::remove_file(&path).or_else(|e| if path.exists() { Err(e) } else { Ok(()) })
    } else {
        std::fs::write(&path, record.to_text())
    };
    if let Err(e) = done {
        log::warn!("curtain: could not save {}: {e}", path.display());
    }
}

/// The policy is on.
pub fn removed() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let to = Some((&mut value as *mut u32).cast());
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, POLICY, NO_LOCK_SCREEN, RRF_RT_REG_DWORD, None, to, Some(&mut size))
    };
    r.is_ok() && value != 0
}

/// This Windows was seen to show the curtain although the policy is on.
pub fn ignored_by_windows() -> bool {
    record().ignored_by == Some(crate::sysinfo::windows_build())
}

/// Turns the policy on or off with Windows' own `reg.exe`, after Windows
/// asks for the administrator. False when it was refused. Waits for the
/// answer, so not for the UI thread.
pub fn remove(on: bool) -> bool {
    if removed() == on {
        return true;
    }
    let mut record = record();
    if !on && !record.ours {
        // Set by the owner or a company, not by Lunar: theirs to undo.
        log::info!("curtain: the policy was not set by Lunar; left as it is");
        return true;
    }
    let key = "\"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization\" /v NoLockScreen";
    let args = if on { format!("add {key} /t REG_DWORD /d 1 /f") } else { format!("delete {key} /f") };
    let done = run_as_admin(&args) && removed() == on;
    if done {
        record.ours = on;
        save(&record);
    }
    log::info!("curtain: {} {}", if on { "leave it out:" } else { "back:" }, if done { "done" } else { "refused" });
    done
}

fn run_as_admin(args: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let file = crate::wide(&format!("{root}\\System32\\reg.exe"));
    let args = crate::wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) }.is_err() || info.hProcess.is_invalid() {
        return false;
    }
    let mut code = 1u32;
    unsafe {
        let ended = WaitForSingleObject(info.hProcess, PATIENCE_MS) == WAIT_OBJECT_0;
        let ok = ended && GetExitCodeProcess(info.hProcess, &mut code).is_ok() && code == 0;
        let _ = CloseHandle(info.hProcess);
        ok
    }
}

/// The curtain is on the screen: a window of `LockApp.exe` in front, on the
/// user's own desktop.
fn showing() -> bool {
    let front = unsafe { GetForegroundWindow() };
    !front.is_invalid()
        && crate::windows_list::exe_path_of(front).is_some_and(|p| p.to_lowercase().ends_with("\\lockapp.exe"))
}

/// Call it when the PC is locked: looks for a moment whether the curtain
/// shows although the policy is on, and remembers it.
pub fn watch() {
    if !removed() {
        return;
    }
    let spawned = std::thread::Builder::new().name("curtain".into()).spawn(|| {
        let mut seen = 0;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(100));
            if !crate::session::locked() {
                break;
            }
            // Three looks in a row, not a window on its way out.
            seen = if showing() { seen + 1 } else { 0 };
            if seen == 3 {
                break;
            }
        }
        let ignored_by = (seen == 3).then(crate::sysinfo::windows_build);
        let mut record = record();
        if record.ignored_by != ignored_by {
            record.ignored_by = ignored_by;
            save(&record);
        }
        if ignored_by.is_some() {
            log::warn!("curtain: this Windows shows it although the policy is on");
        } else {
            log::info!("curtain: not seen; the PIN comes first");
        }
    });
    if let Err(e) = spawned {
        log::warn!("curtain: {e}");
    }
}
