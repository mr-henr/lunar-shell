//! Screen brightness. Laptop panels are driven through WMI
//! (`WmiMonitorBrightness`); external monitors through DDC/CI. Calls are
//! slow (tens of milliseconds): use a worker thread with COM initialized.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, IUnknown, Param, BSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I2, VT_I4, VT_INT, VT_UI1, VT_UI4, VT_UINT};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::BOOL;

/// Current brightness in percent, from the laptop panel or the first
/// external monitor that supports DDC/CI.
pub fn get() -> Option<u32> {
    wmi_get().or_else(ddc_get)
}

/// Sets every controllable screen to `percent`. Returns false if none.
pub fn set(percent: u32) -> bool {
    let percent = percent.min(100);
    // Before and after: the change is told while the call is still running.
    note_own_change();
    let laptop = wmi_set(percent);
    note_own_change();
    let external = ddc_set(percent);
    laptop || external
}

/// When Lunar last changed the brightness itself.
static OWN_CHANGE: Mutex<Option<Instant>> = Mutex::new(None);
/// How long after that a change still counts as Lunar's own.
const OWN_CHANGE_ECHO: Duration = Duration::from_secs(1);

fn note_own_change() {
    *OWN_CHANGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

fn is_own_change() -> bool {
    OWN_CHANGE.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < OWN_CHANGE_ECHO)
}

// ---------------------------------------------------------------- WMI

fn wmi() -> Option<IWbemServices> {
    let locator: IWbemLocator = unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let svc = unsafe {
        locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
    }
    .ok()?;
    secure(&svc)?;
    Some(svc)
}

/// Lets WMI act for the caller. Without this the proxy only identifies it,
/// and WMI refuses to read the panel's brightness for a process that never
/// called CoInitializeSecurity (as Lunar does not).
///
/// The setting belongs to this very interface pointer: a cast to `IUnknown`
/// would secure another one and leave this as it was.
fn secure<T>(proxy: &T) -> Option<()>
where
    for<'a> &'a T: Param<IUnknown>,
{
    unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
    .ok()
}

fn first(svc: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
    let rows: IEnumWbemClassObject =
        unsafe { svc.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), flags, None) }.ok()?;
    let mut out = [None];
    let mut n = 0;
    let _ = unsafe { rows.Next(WBEM_INFINITE, &mut out, &mut n) };
    out[0].take()
}

fn wmi_get() -> Option<u32> {
    let svc = wmi()?;
    let row = first(&svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
    let mut value = VARIANT::default();
    unsafe { row.Get(w!("CurrentBrightness"), 0, &mut value, None, None) }.ok()?;
    variant_u32(&value)
}

fn wmi_set(percent: u32) -> bool {
    (|| -> Option<()> {
        let svc = wmi()?;
        let instance = first(&svc, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")?;
        let mut path = VARIANT::default();
        unsafe { instance.Get(w!("__PATH"), 0, &mut path, None, None) }.ok()?;
        let path = variant_bstr(&path)?;

        let mut class = None;
        unsafe {
            svc.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class),
                None,
            )
        }
        .ok()?;
        let class = class?;
        let mut signature = None;
        unsafe { class.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()) }.ok()?;
        let args = unsafe { signature?.SpawnInstance(0) }.ok()?;
        unsafe {
            args.Put(w!("Timeout"), 0, &variant_number(VT_I4.0, 0), 0).ok()?;
            args.Put(w!("Brightness"), 0, &variant_number(VT_UI1.0, percent as i32), 0).ok()?;
            svc.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &args, None, None)
                .ok()?;
        }
        Some(())
    })()
    .is_some()
}

/// The window [`watch`] posts to; 0 for none.
static WATCHER: AtomicIsize = AtomicIsize::new(0);
static WATCHING: AtomicBool = AtomicBool::new(false);

/// Posts `msg` to `hwnd` whenever the laptop panel's brightness changes, by
/// its keys or by another app: `wparam` is the new level in percent. PCs without
/// such a panel post nothing.
///
/// WMI pushes the changes to a thread that sleeps in between. It stays for
/// the life of the process; [`stop_watching`] only silences it.
pub fn watch(hwnd: HWND, msg: u32) {
    WATCHER.store(hwnd.0 as isize, Ordering::Relaxed);
    if WATCHING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // The WMI service can restart, or not be ready yet: try again, a
        // few times.
        for _ in 0..WATCH_ATTEMPTS {
            match panel_check() {
                Ok(()) => {
                    if follow(msg).is_none() {
                        log::warn!("brightness: could not follow its changes");
                    }
                }
                Err(why) => log::info!("brightness: no laptop panel to follow ({why})"),
            }
            std::thread::sleep(WATCH_RETRY);
        }
    });
}

/// Whether WMI reports a laptop panel's brightness, saying why not.
fn panel_check() -> Result<(), String> {
    let locator: IWbemLocator =
        unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("locator: {e}"))?;
    let svc = unsafe {
        locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
    }
    .map_err(|e| format!("connect: {e}"))?;
    secure(&svc).ok_or("security")?;
    let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
    let query = BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE");
    let rows = unsafe { svc.ExecQuery(&BSTR::from("WQL"), &query, flags, None) }.map_err(|e| format!("query: {e}"))?;
    let mut out = [None];
    let mut n = 0;
    let r = unsafe { rows.Next(WBEM_INFINITE, &mut out, &mut n) };
    out[0].take().map(|_| ()).ok_or_else(|| format!("no panel: {r:?}"))
}

/// Stops the messages of [`watch`].
pub fn stop_watching() {
    WATCHER.store(0, Ordering::Relaxed);
}

const WATCH_ATTEMPTS: u32 = 5;
const WATCH_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// Passes changes on until the subscription ends; `None` if it never began.
fn follow(msg: u32) -> Option<()> {
    let svc = wmi()?;
    let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
    let query = BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent");
    let events = unsafe { svc.ExecNotificationQuery(&BSTR::from("WQL"), &query, flags, None) }.ok()?;
    secure(&events)?;
    log::info!("brightness: following its changes");
    loop {
        let mut out = [None];
        let mut n = 0;
        let _ = unsafe { events.Next(WBEM_INFINITE, &mut out, &mut n) };
        let Some(event) = out[0].take() else { return Some(()) };
        let mut value = VARIANT::default();
        if unsafe { event.Get(w!("Brightness"), 0, &mut value, None, None) }.is_err() {
            continue;
        }
        // The slider that Lunar moved already shows the level.
        if is_own_change() {
            continue;
        }
        let hwnd = WATCHER.load(Ordering::Relaxed);
        if let Some(percent) = variant_u32(&value).filter(|_| hwnd != 0) {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(percent as usize), LPARAM(0));
            }
        }
    }
}

fn variant_u32(v: &VARIANT) -> Option<u32> {
    // SAFETY: the union member read matches the type tag.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        match inner.vt {
            VT_UI1 => Some(u32::from(inner.Anonymous.bVal)),
            VT_I2 => Some(inner.Anonymous.iVal as u32),
            VT_I4 | VT_UI4 | VT_INT | VT_UINT => Some(inner.Anonymous.lVal as u32),
            _ => None,
        }
    }
}

fn variant_bstr(v: &VARIANT) -> Option<BSTR> {
    // SAFETY: the union member read matches the type tag.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        (inner.vt == VT_BSTR).then(|| (*inner.Anonymous.bstrVal).clone())
    }
}

/// An integer VARIANT of type `vt` (`VT_UI1` or `VT_I4`).
fn variant_number(vt: u16, n: i32) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: plain integer members; no ownership involved.
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = windows::Win32::System::Variant::VARENUM(vt);
        if vt == VT_UI1.0 {
            inner.Anonymous.bVal = n as u8;
        } else {
            inner.Anonymous.lVal = n;
        }
    }
    v
}

// ------------------------------------------------------------- DDC/CI

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the address of the Vec below, alive for the call.
        unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Calls `f` on every physical monitor that answers DDC/CI brightness.
fn each_physical(mut f: impl FnMut(&PHYSICAL_MONITOR, u32, u32, u32)) {
    for m in monitors() {
        let mut count = 0;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut count) }.is_err() || count == 0 {
            continue;
        }
        let mut list = vec![PHYSICAL_MONITOR::default(); count as usize];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(m, &mut list) }.is_err() {
            continue;
        }
        for p in &list {
            let (mut min, mut cur, mut max) = (0, 0, 0);
            if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 && max > min {
                f(p, min, cur, max);
            }
        }
        unsafe {
            let _ = DestroyPhysicalMonitors(&list);
        }
    }
}

fn ddc_get() -> Option<u32> {
    let mut result = None;
    each_physical(|_, min, cur, max| {
        if result.is_none() {
            result = Some(((cur - min) * 100 + (max - min) / 2) / (max - min));
        }
    });
    result
}

fn ddc_set(percent: u32) -> bool {
    let mut any = false;
    each_physical(|p, min, _, max| {
        let value = min + (max - min) * percent / 100;
        any |= unsafe { SetMonitorBrightness(p.hPhysicalMonitor, value) } != 0;
    });
    any
}
