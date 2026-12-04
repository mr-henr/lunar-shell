//! CPU and memory usage, and locale-aware date and time text.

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

/// Current local date as the user's locale writes `ddd d MMM` (for example
/// "qua 3 dez" or "Wed 3 Dec").
pub fn date_text() -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), Default::default(), None, w!("ddd d MMM"), Some(&mut buf), None) };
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
