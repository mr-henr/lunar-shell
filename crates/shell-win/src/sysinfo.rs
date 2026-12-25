//! CPU, memory and disk usage, and locale-aware date and time text.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, GetUserDefaultLocaleName, TIME_FORMAT_FLAGS};
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// Total CPU usage between two calls to [`CpuMeter::sample`].
#[derive(Default)]
pub struct CpuMeter {
    last: Option<(u64, u64)>,
}

impl CpuMeter {
    /// Percent busy since the previous call (0 on the first call).
    pub fn sample(&mut self) -> u32 {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0;
        }
        // Kernel time includes idle time.
        let total = ft(kernel) + ft(user);
        let idle = ft(idle);
        let pct = match self.last {
            Some((t0, i0)) if total > t0 => {
                let dt = total - t0;
                let di = idle.saturating_sub(i0).min(dt);
                ((dt - di) * 100 / dt) as u32
            }
            _ => 0,
        };
        self.last = Some((total, idle));
        pct
    }
}

/// Percent of physical memory in use.
pub fn memory_load() -> u32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
        m.dwMemoryLoad
    } else {
        0
    }
}

/// Percent of the system drive (the one Windows is on) in use.
pub fn disk_load() -> u32 {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let drive = system_drive();
    let root = crate::wide(&format!("{drive}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)) }.is_err()
        || total == 0
    {
        return 0;
    }
    (((total - free.min(total)) * 100) / total) as u32
}

/// Letter of the system drive, such as "C:".
pub fn system_drive() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}

/// Current local date as the user's locale writes `ddd d MMM` (for example
/// "qua 3 dez" or "Wed 3 Dec").
pub fn date_text() -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), Default::default(), None, w!("ddd d MMM"), Some(&mut buf), None) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Current local date in a `GetDateFormatEx` picture such as
/// `"dddd, d 'de' MMMM"`, spelled in `locale` (such as `pt-BR`).
pub fn date_with(picture: &str, locale: &str) -> String {
    let mut buf = [0u16; 96];
    let pic = crate::wide(picture);
    let loc = crate::wide(locale);
    let n = unsafe {
        GetDateFormatEx(PCWSTR(loc.as_ptr()), Default::default(), None, PCWSTR(pic.as_ptr()), Some(&mut buf), None)
    };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Current local date in a `GetDateFormatEx` picture, in the user's locale.
pub fn date_picture(picture: &str) -> String {
    let mut buf = [0u16; 128];
    let pic = crate::wide(picture);
    let n = unsafe {
        GetDateFormatEx(PCWSTR::null(), Default::default(), None, PCWSTR(pic.as_ptr()), Some(&mut buf), None)
    };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Current local time in a `GetTimeFormatEx` picture such as `h:mm tt`.
pub fn time_picture(picture: &str) -> String {
    let mut buf = [0u16; 64];
    let pic = crate::wide(picture);
    let n =
        unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, PCWSTR(pic.as_ptr()), Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Current local time as `HH:mm` or `HH:mm:ss`.
pub fn time_text(seconds: bool) -> String {
    let mut buf = [0u16; 32];
    let fmt = if seconds { w!("HH:mm:ss") } else { w!("HH:mm") };
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, fmt, Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Today's local date as `YYYY-MM-DD`.
pub fn today() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// Milliseconds until the next whole second or minute, for clock timers.
pub fn ms_until_next(seconds: bool) -> u32 {
    let t = unsafe { GetLocalTime() };
    if seconds {
        1000 - t.wMilliseconds as u32
    } else {
        (60 - t.wSecond as u32) * 1000 - t.wMilliseconds as u32
    }
}

/// The user's locale name, e.g. `pt-BR`.
pub fn locale_name() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

fn reg_string(name: PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// "Windows 11 24H2 (build 26100.2605)", for the log: test reports then
/// say which Windows they came from. Builds from 22000 on are Windows 11
/// (the registry product name still says Windows 10 there).
/// The build of Windows, 0 when it cannot be read.
pub fn windows_build() -> u32 {
    reg_string(w!("CurrentBuildNumber")).and_then(|b| b.parse().ok()).unwrap_or(0)
}

/// Windows 11 (build 22000 or later).
pub fn is_windows11() -> bool {
    windows_build() >= 22000
}

/// What this PC's Windows can do, for the options that depend on it. Read
/// once: none of it changes while Lunar runs.
pub fn host() -> lunar_core::host::Host {
    use lunar_core::host::{Edition, Host};
    use std::sync::OnceLock;
    static HOST: OnceLock<Host> = OnceLock::new();
    HOST.get_or_init(|| {
        let build = reg_string(w!("CurrentBuildNumber")).and_then(|b| b.parse().ok()).unwrap_or(0);
        let edition = reg_string(w!("EditionID")).map_or(Edition::Unknown, |id| Edition::from_id(&id));
        let mut st = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        let read = unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut st) }.is_ok();
        // 128: no system battery; 255: unknown, which refuses nothing.
        let battery = !read || st.BatteryFlag == 255 || st.BatteryFlag & 128 == 0;
        let host = Host { build, edition, battery, refused: Vec::new() };
        log::info!("host: build {build}, {edition:?} edition, battery {battery}");
        host
    })
    .clone()
}

pub fn os_description() -> String {
    let build: u32 = reg_string(w!("CurrentBuildNumber")).and_then(|b| b.parse().ok()).unwrap_or(0);
    let ubr = {
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
        let mut v = 0u32;
        let mut size = 4u32;
        let _ = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
                w!("UBR"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        v
    };
    let release = reg_string(w!("DisplayVersion")).or_else(|| reg_string(w!("ReleaseId"))).unwrap_or_default();
    let name = if build >= 22000 { "Windows 11" } else { "Windows 10" };
    format!("{name} {release} (build {build}.{ubr})")
}

/// Local date and time as (year, month, day, hour, minute).
pub fn local_now() -> (u16, u16, u16, u16, u16) {
    let t = unsafe { GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// Minutes since midnight in UTC, and the local offset from UTC in
/// seconds (summer time included).
pub fn utc_minutes_and_offset() -> (i32, i32) {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    let (utc, local) = unsafe { (GetSystemTime(), GetLocalTime()) };
    let minutes = |h: u16, m: u16| i32::from(h) * 60 + i32::from(m);
    let u = minutes(utc.wHour, utc.wMinute);
    let mut diff = minutes(local.wHour, local.wMinute) - u;
    // Across midnight the days differ: bring the offset into -12h..+14h.
    if diff > 14 * 60 {
        diff -= 24 * 60;
    } else if diff < -12 * 60 {
        diff += 24 * 60;
    }
    (u, diff * 60)
}

/// This process's own usage: memory now and CPU time so far.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessUsage {
    /// Private bytes (commit charge), in bytes.
    pub private: u64,
    /// Working set, in bytes.
    pub working_set: u64,
    /// Kernel plus user CPU time, in 100 ns units.
    pub cpu_time: u64,
}

/// Reads [`ProcessUsage`] for the current process.
pub fn process_usage() -> ProcessUsage {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut usage = ProcessUsage::default();
    unsafe {
        let process = GetCurrentProcess();
        let mut m =
            PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        if GetProcessMemoryInfo(process, &mut m as *mut _ as *mut _, m.cb).is_ok() {
            usage.private = m.PrivateUsage as u64;
            usage.working_set = m.WorkingSetSize as u64;
        }
        let (mut created, mut exited, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
            usage.cpu_time = ft(kernel) + ft(user);
        }
    }
    usage
}

/// Number of logical processors, for CPU percentages of the whole machine.
pub fn processor_count() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1)
}

/// Hands this process's unused pages back to Windows (they come back from
/// memory or the page file if touched again). For a process that just
/// freed a lot, such as a wallpaper that stopped its video.
pub fn trim_working_set() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Hands free blocks of the process heap back to Windows, so memory freed
/// by a closed panel shows up as freed. Cheap; call after a panel closes.
pub fn compact_heap() {
    use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
    if let Ok(heap) = unsafe { GetProcessHeap() } {
        unsafe { HeapCompact(heap, HEAP_FLAGS(0)) };
    }
}
