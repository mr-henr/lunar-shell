//! Starting Lunar at sign-in.
//!
//! Preferred: a Task Scheduler task with a logon trigger for the current
//! user, which starts right at sign-in. Programs in the `Run` key wait for
//! Windows' startup delay (several seconds on Windows 10), so the native
//! taskbar would show first. When the task cannot be made (a locked-down
//! PC), the `LunarShell` value of the current user's `Run` key is used, the
//! same one the installer's "Start with Windows" option writes. Both point
//! at the supervisor (`lunar.exe`) next to this program.

use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("LunarShell");
const TASK: &str = "Lunar Shell";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> bool {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn supervisor() -> std::path::PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("lunar.exe")
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The task: at this user's sign-in, no delay, no time limit, also on
/// battery, normal priority (tasks default to below normal).
fn task_xml(exe: &str, user: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Lunar Shell when you sign in.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
    <StartWhenAvailable>false</StartWhenAvailable>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command></Exec></Actions>
</Task>
"#,
        exe = xml_escape(exe),
        user = xml_escape(user),
    )
}

fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", TASK])
}

fn make_task() -> bool {
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(d), Ok(u)) => format!("{d}\\{u}"),
        (_, Ok(u)) => u,
        _ => return false,
    };
    let xml = task_xml(&supervisor().to_string_lossy(), &user);
    let file = std::env::temp_dir().join("lunar-shell-task.xml");
    // schtasks reads the file as UTF-16 when it starts with a BOM.
    let bytes: Vec<u8> = std::iter::once(0xFEFFu16).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    if std::fs::write(&file, bytes).is_err() {
        return false;
    }
    let ok = schtasks(&["/Create", "/F", "/TN", TASK, "/XML", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(&file);
    ok
}

fn with_run_key(f: impl FnOnce(HKEY) -> bool) -> bool {
    let mut key = HKEY::default();
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, RUN_KEY, &mut key) }.is_err() {
        return false;
    }
    let ok = f(key);
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok
}

fn run_value_exists() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

fn set_run_value(on: bool) -> bool {
    with_run_key(|key| {
        if on {
            let value: Vec<u16> = format!("\"{}\"", supervisor().display()).encode_utf16().chain([0]).collect();
            let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2) };
            unsafe { RegSetValueExW(key, VALUE, None, REG_SZ, Some(bytes)) }.is_ok()
        } else {
            unsafe { RegDeleteValueW(key, VALUE) }.is_ok()
        }
    })
}

/// The way Lunar starts at sign-in runs this copy of Lunar, not one in
/// another folder (an older version, a moved install).
pub fn points_here() -> bool {
    let exe = supervisor().to_string_lossy().to_lowercase();
    let task = Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK, "/XML"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            // The XML comes as UTF-16 or the console code page.
            let b = &o.stdout;
            if b.len() >= 2 && b[1] == 0 {
                String::from_utf16_lossy(
                    &b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
                )
            } else {
                String::from_utf8_lossy(b).into_owned()
            }
        });
    if let Some(xml) = task {
        return xml.to_lowercase().contains(&exe);
    }
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .is_ok();
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    ok && String::from_utf16_lossy(&buf[..len]).to_lowercase().contains(&exe)
}

/// Lunar starts at sign-in, by either way.
pub fn enabled() -> bool {
    run_value_exists() || task_exists()
}

/// Starts Lunar at sign-in, or stops doing so. Returns whether it worked.
pub fn set(on: bool) -> bool {
    let ok = if on {
        if make_task() {
            // One way is enough; the task is the quicker one.
            if run_value_exists() {
                set_run_value(false);
            }
            log::info!("start with Windows: logon task");
            true
        } else {
            log::warn!("start with Windows: no logon task allowed; using the Run key");
            set_run_value(true)
        }
    } else {
        let task = !task_exists() || schtasks(&["/Delete", "/F", "/TN", TASK]);
        let run = !run_value_exists() || set_run_value(false);
        task && run
    };
    log::info!("start with Windows {}: {}", if on { "on" } else { "off" }, if ok { "done" } else { "failed" });
    ok
}

/// Stops starting Lunar at sign-in only when that start runs this copy
/// (the uninstaller of one install leaves another install's start alone).
/// True when nothing is left that starts this copy.
pub fn remove_if_here() -> bool {
    if !enabled() || !points_here() {
        return true;
    }
    set(false)
}
