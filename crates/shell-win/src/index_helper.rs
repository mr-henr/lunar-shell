//! Fast file index helper: reading the NTFS master file table needs
//! administrator rights, but the shell itself must not run elevated (that
//! would block drag and drop from normal apps). So an elevated copy of the
//! UI runs briefly, on request, as a scheduled task, and hands the index to
//! the shell over a named pipe.
//!
//! - **Install** (once, after a UAC prompt): the UI binary is copied to
//!   `%ProgramFiles%\Lunar Shell\lunar-index.exe` (writable by
//!   administrators only, so nothing can swap it) and a task
//!   `\LunarShell\FileIndex` is registered to run it with the highest
//!   privileges, on demand only.
//! - **Query**: the shell creates the pipe (first instance, local clients
//!   only), runs the task, and sends the roots and exclusions. The helper
//!   reads the volumes, filters with [`lunar_core::ntfs::entries`] and
//!   writes one line per entry. It never writes files.

use lunar_core::launcher::{Entry, Kind};
use lunar_core::ntfs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::FromRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, SetPriorityClass, WaitForSingleObject,
    NORMAL_PRIORITY_CLASS,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const TASK: &str = r"\LunarShell\FileIndex";
/// Command-line switch that makes `lunar-ui.exe` act as the helper.
pub const HELPER_ARG: &str = "--index-helper";
/// Switch for the elevated install step.
pub const INSTALL_ARG: &str = "--install-index-helper";
/// Switch for the elevated uninstall step.
pub const UNINSTALL_ARG: &str = "--uninstall-index-helper";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REQUEST: u64 = 64 * 1024;

/// String SID of the current user, to give each user their own pipe.
fn user_sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let got = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut _), len, &mut len);
        let _ = CloseHandle(token);
        got.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut _)));
        sid
    }
}

fn pipe_name() -> Option<String> {
    user_sid().map(|sid| format!(r"\\.\pipe\LunarShell.FileIndex.{sid}"))
}

/// Where the elevated helper lives.
pub fn helper_path() -> PathBuf {
    let base = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    base.join("Lunar Shell").join("lunar-index.exe")
}

/// True once the helper was installed.
pub fn installed() -> bool {
    helper_path().is_file()
}

/// True when the installed helper is a copy of this very build (a new
/// Lunar build reinstalls it, after another UAC prompt).
pub fn current() -> bool {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    match std::env::current_exe() {
        Ok(exe) => size(&helper_path()).is_some() && size(&helper_path()) == size(&exe),
        Err(_) => installed(),
    }
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Task definition: on demand only, highest privileges, in the user's
/// session, allowed on battery, stopped after 10 minutes.
fn task_xml(exe: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Lunar Shell fast file index (reads the NTFS master file table on request).</Description></RegistrationInfo>
  <Triggers />
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT10M</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{HELPER_ARG}</Arguments></Exec></Actions>
</Task>"#,
        xml_escape(&exe.to_string_lossy())
    )
}

/// Installs the helper. Runs elevated (see [`request_install`]).
pub fn install() -> Result<(), String> {
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    let dest = helper_path();
    let dir = dest.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::copy(&source, &dest).map_err(|e| format!("copy: {e}"))?;
    // The task file goes in the same administrators-only folder.
    let xml_path = dir.join("FileIndex.xml");
    let units: Vec<u8> =
        std::iter::once(0xFEFFu16).chain(task_xml(&dest).encode_utf16()).flat_map(|u| u.to_le_bytes()).collect();
    std::fs::write(&xml_path, units).map_err(|e| e.to_string())?;
    let result = schtasks(&["/create", "/tn", TASK, "/xml", &xml_path.to_string_lossy(), "/f"]);
    let _ = std::fs::remove_file(&xml_path);
    result
}

/// Removes the task and the helper. Runs elevated.
pub fn uninstall() -> Result<(), String> {
    let task = schtasks(&["/delete", "/tn", TASK, "/f"]);
    let dest = helper_path();
    let _ = std::fs::remove_file(&dest);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    task
}

/// Whether this process runs with an elevated (administrator) token.
pub fn elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut info as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && info.TokenIsElevated != 0
    }
}

/// Whether the helper serves `root` for this user: only the user's own
/// profile on the system drive (see [`ntfs::helper_may_index`]).
pub fn may_index(root: &Path) -> bool {
    let var = |name| std::env::var(name).unwrap_or_default();
    ntfs::helper_may_index(&root.to_string_lossy(), &var("SystemDrive"), &var("USERPROFILE"))
}

/// Runs this program elevated with `arg` (UAC prompt) and waits for it.
/// Returns true when it ran and succeeded.
pub fn run_elevated(arg: &str) -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => HSTRING::from(p.as_os_str()),
        Err(_) => return false,
    };
    let params = HSTRING::from(arg);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_err() || info.hProcess.is_invalid() {
            return false;
        }
        let _ = WaitForSingleObject(info.hProcess, 120_000);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        code == 0
    }
}

/// What the shell asks for.
#[derive(Debug, Default, PartialEq)]
struct Request {
    roots: Vec<PathBuf>,
    dirs: Vec<String>,
    exts: Vec<String>,
    max: usize,
}

fn write_request(out: &mut impl Write, r: &Request) -> std::io::Result<()> {
    writeln!(out, "max\t{}", r.max)?;
    for root in &r.roots {
        writeln!(out, "root\t{}", root.display())?;
    }
    for d in &r.dirs {
        writeln!(out, "dir\t{d}")?;
    }
    for e in &r.exts {
        writeln!(out, "ext\t{e}")?;
    }
    writeln!(out, "end")?;
    out.flush()
}

/// Parses a request; anything unexpected is dropped.
fn read_request(input: impl Read) -> Request {
    let mut r = Request { max: 200_000, ..Default::default() };
    for line in BufReader::new(input.take(MAX_REQUEST)).lines() {
        let Ok(line) = line else { break };
        if line == "end" {
            break;
        }
        let Some((key, value)) = line.split_once('\t') else { continue };
        match key {
            "max" => r.max = value.parse().unwrap_or(r.max).min(2_000_000),
            "root" if r.roots.len() < 64 => r.roots.push(PathBuf::from(value)),
            "dir" if r.dirs.len() < 256 => r.dirs.push(value.to_string()),
            "ext" if r.exts.len() < 256 => r.exts.push(value.to_string()),
            _ => {}
        }
    }
    r
}

/// The helper's side: connect, read the request, answer, exit. Returns
/// the process exit code.
pub fn serve() -> i32 {
    let Some(name) = pipe_name() else { return 2 };
    // A scheduled task may start at a lowered priority; the user is waiting.
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
    }
    // Identification only: whoever holds the pipe cannot act as this
    // elevated process.
    const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    let pipe = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(&name)
    {
        Ok(p) => p,
        Err(e) => {
            log::error!("index helper: cannot reach the shell: {e}");
            return 3;
        }
    };
    let request = match pipe.try_clone() {
        Ok(reader) => read_request(reader),
        Err(_) => return 3,
    };
    let mut out = std::io::BufWriter::with_capacity(1 << 16, pipe);
    let mut request = request;
    request.roots.retain(|root| {
        let ok = may_index(root);
        if !ok {
            let _ = writeln!(out, "E\trefused {}", root.display());
        }
        ok
    });
    if request.roots.is_empty() {
        let _ = writeln!(out, "E\tno roots");
        return 4;
    }
    let mut sent = 0usize;
    for drive in ntfs::drives_of(&request.roots) {
        let on_drive: Vec<PathBuf> = request
            .roots
            .iter()
            .filter(|r| ntfs::drives_of(std::slice::from_ref(r)) == [drive.clone()])
            .cloned()
            .collect();
        let started = Instant::now();
        match crate::ntfs::scan(&drive) {
            Ok(records) => {
                let scanned = started.elapsed();
                let entries =
                    ntfs::entries(&records, &drive, &on_drive, &request.dirs, &request.exts, request.max - sent);
                let _ = writeln!(
                    out,
                    "T\t{drive}\t{}\t{}\t{}",
                    records.len(),
                    scanned.as_millis(),
                    (started.elapsed() - scanned).as_millis()
                );
                sent += entries.len();
                for e in entries {
                    let tag = if e.kind == Kind::Folders { 'D' } else { 'F' };
                    if writeln!(out, "{tag}\t{}", e.target).is_err() {
                        return 5;
                    }
                }
            }
            Err(e) => {
                let _ = writeln!(out, "E\t{drive} {}", e.message());
            }
        }
    }
    let _ = out.flush();
    0
}

fn entry_from(kind: Kind, path: &str) -> Entry {
    let (parent, name) = path.rsplit_once('\\').unwrap_or(("", path));
    Entry {
        kind,
        name: name.to_string(),
        target: path.to_string(),
        subtitle: parent.to_string(),
        keywords: String::new(),
    }
}

/// The shell's side: runs the helper and collects its answer. Blocks for
/// up to a few seconds; call from a worker thread.
pub fn query(roots: &[PathBuf], dirs: &[String], exts: &[String], max: usize) -> Result<Vec<Entry>, String> {
    let name = pipe_name().ok_or("no user SID")?;
    let wide = HSTRING::from(name.as_str());
    let handle = unsafe {
        CreateNamedPipeW(
            &wide,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1 << 16,
            1 << 16,
            0,
            None,
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
        return Err(format!("pipe: {}", windows::core::Error::from_thread().message()));
    }
    // SAFETY: we own the new pipe handle; the File closes it.
    let pipe = unsafe { std::fs::File::from_raw_handle(handle.0) };
    let started = Instant::now();
    schtasks(&["/run", "/tn", TASK]).map_err(|e| format!("task: {e}"))?;
    // ConnectNamedPipe has no timeout: a watchdog connects to the pipe
    // itself to unblock it if the helper never comes.
    let timed_out = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (timed_out, done, name) = (timed_out.clone(), done.clone(), name.clone());
        std::thread::spawn(move || {
            let step = Duration::from_millis(100);
            let mut waited = Duration::ZERO;
            while waited < CONNECT_TIMEOUT {
                if done.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(step);
                waited += step;
            }
            timed_out.store(true, Ordering::Relaxed);
            let _ = std::fs::OpenOptions::new().read(true).write(true).open(&name);
        });
    }
    let connected = unsafe { ConnectNamedPipe(HANDLE(handle.0), None) };
    done.store(true, Ordering::Relaxed);
    if timed_out.load(Ordering::Relaxed) {
        return Err("the helper did not start".into());
    }
    // ERROR_PIPE_CONNECTED (the client was faster) also means connected.
    if let Err(e) = connected {
        if e.code() != windows::Win32::Foundation::ERROR_PIPE_CONNECTED.to_hresult() {
            return Err(format!("connect: {}", e.message()));
        }
    }
    log::info!("index helper: connected after {} ms", started.elapsed().as_millis());
    let request = Request { roots: roots.to_vec(), dirs: dirs.to_vec(), exts: exts.to_vec(), max };
    let mut writer = pipe.try_clone().map_err(|e| e.to_string())?;
    write_request(&mut writer, &request).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for line in BufReader::with_capacity(1 << 16, pipe).lines() {
        let Ok(line) = line else { break };
        match line.split_once('\t') {
            Some(("F", path)) => out.push(entry_from(Kind::Files, path)),
            Some(("D", path)) => out.push(entry_from(Kind::Folders, path)),
            Some(("E", msg)) => log::warn!("index helper: {msg}"),
            Some(("T", t)) => {
                let f: Vec<&str> = t.split('\t').collect();
                if let [drive, records, scan, filter] = f[..] {
                    log::info!("index helper: {drive} {records} records, read in {scan} ms, filtered in {filter} ms");
                }
            }
            _ => {}
        }
        if out.len() >= max {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        let r = Request {
            roots: vec![PathBuf::from(r"C:\Users\ana\Documents")],
            dirs: vec!["node_modules".into()],
            exts: vec!["tmp".into()],
            max: 1234,
        };
        let mut buf = Vec::new();
        write_request(&mut buf, &r).unwrap();
        assert_eq!(read_request(&buf[..]), r);
    }

    #[test]
    fn hostile_requests_are_bounded() {
        let mut text = String::from("max\t999999999999\n");
        for _ in 0..1000 {
            text.push_str("root\tC:\\x\n");
        }
        text.push_str("bogus line\nend\nroot\tD:\\after-end\n");
        let r = read_request(text.as_bytes());
        assert_eq!(r.max, 2_000_000);
        assert_eq!(r.roots.len(), 64);
    }

    #[test]
    fn entries_from_lines() {
        let e = entry_from(Kind::Files, r"C:\Users\ana\notes.md");
        assert_eq!(e.name, "notes.md");
        assert_eq!(e.subtitle, r"C:\Users\ana");
    }

    #[test]
    fn task_xml_escapes_the_path() {
        let xml = task_xml(Path::new(r"C:\Program Files\A&B\lunar-index.exe"));
        assert!(xml.contains("A&amp;B"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    }
}
