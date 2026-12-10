//! System monitor for the widgets: CPU, memory, GPU, the system drive and
//! network traffic. Sampled only while the System widget shows.

use crate::sysinfo::{self, CpuMeter};
use std::time::Instant;
use windows::core::w;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};

/// One reading. Percents are 0 to 100; network in bytes per second.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    pub cpu: u32,
    pub ram: u32,
    /// `None` when the GPU counters are not there (old drivers, VMs).
    pub gpu: Option<u32>,
    pub disk: u32,
    pub down: u64,
    pub up: u64,
}

pub struct Monitor {
    cpu: CpuMeter,
    gpu: Option<(PDH_HQUERY, PDH_HCOUNTER)>,
    net: Option<(Instant, u64, u64)>,
}

impl Monitor {
    pub fn new() -> Self {
        Monitor { cpu: CpuMeter::default(), gpu: open_gpu(), net: None }
    }

    /// Reads everything; rates are since the previous call.
    pub fn sample(&mut self) -> Sample {
        let (down, up) = self.network();
        Sample {
            cpu: self.cpu.sample(),
            ram: sysinfo::memory_load(),
            gpu: self.gpu.and_then(|(q, c)| gpu_load(q, c)),
            disk: sysinfo::disk_load(),
            down,
            up,
        }
    }

    fn network(&mut self) -> (u64, u64) {
        let Some((rx, tx)) = octets() else { return (0, 0) };
        let now = Instant::now();
        let rates = match self.net {
            Some((at, rx0, tx0)) => {
                let secs = now.duration_since(at).as_secs_f64().max(0.001);
                ((rx.saturating_sub(rx0) as f64 / secs) as u64, (tx.saturating_sub(tx0) as f64 / secs) as u64)
            }
            None => (0, 0),
        };
        self.net = Some((now, rx, tx));
        rates
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some((q, _)) = self.gpu.take() {
            unsafe {
                PdhCloseQuery(q);
            }
        }
    }
}

/// Bytes received and sent by the physical network adapters that are up.
fn octets() -> Option<(u64, u64)> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return None;
    }
    // SAFETY: GetIfTable2 returned a table of NumEntries rows.
    let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) };
    let (mut rx, mut tx) = (0u64, 0u64);
    for row in rows {
        let hardware = row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
        if hardware && row.OperStatus == IfOperStatusUp && row.Type != 24 {
            rx += row.InOctets;
            tx += row.OutOctets;
        }
    }
    unsafe { FreeMibTable(table as *const _) };
    Some((rx, tx))
}

fn open_gpu() -> Option<(PDH_HQUERY, PDH_HCOUNTER)> {
    let mut query = PDH_HQUERY::default();
    if unsafe { PdhOpenQueryW(None, 0, &mut query) } != 0 {
        return None;
    }
    let mut counter = PDH_HCOUNTER::default();
    let path = w!(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
    if unsafe { PdhAddEnglishCounterW(query, path, 0, &mut counter) } != 0 {
        unsafe { PdhCloseQuery(query) };
        return None;
    }
    unsafe { PdhCollectQueryData(query) };
    Some((query, counter))
}

/// The 3D engines' use, summed over processes.
fn gpu_load(query: PDH_HQUERY, counter: PDH_HCOUNTER) -> Option<u32> {
    if unsafe { PdhCollectQueryData(query) } != 0 {
        return None;
    }
    let (mut size, mut count) = (0u32, 0u32);
    let first = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if first != PDH_MORE_DATA || size == 0 {
        return Some(0);
    }
    let items = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
    let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
    let got =
        unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(buf.as_mut_ptr())) };
    if got != 0 {
        return None;
    }
    let total: f64 = buf
        .iter()
        .take(count as usize)
        .filter(|i| i.FmtValue.CStatus == 0)
        .map(|i| unsafe { i.FmtValue.Anonymous.doubleValue })
        .sum();
    Some(total.clamp(0.0, 100.0).round() as u32)
}
