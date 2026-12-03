//! Enables the "host backdrop" on a window: DWM then provides the content
//! behind it already blurred, and `HostBackdropBrush` can draw it.

use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut core::ffi::c_void,
    size: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;

/// Windows 10: undocumented API, used only when the documented one fails.
fn legacy_host_backdrop(hwnd: HWND) -> bool {
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        let Some(proc) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let f: SetWca = std::mem::transmute(proc);
        let mut accent = AccentPolicy { state: ACCENT_ENABLE_HOSTBACKDROP, flags: 0, color: 0, animation: 0 };
        let mut data = CompositionData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut accent as *mut _ as *mut _,
            size: size_of::<AccentPolicy>(),
        };
        f(hwnd, &mut data).as_bool()
    }
}

/// Turns on the backdrop blur and turns off system rounded corners
/// (ours are drawn by the Visual Layer).
pub fn enable(hwnd: HWND) {
    let on = BOOL(1);
    let modern = unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as *const _, size_of::<BOOL>() as u32)
    };
    if modern.is_err() && !legacy_host_backdrop(hwnd) {
        log::warn!("backdrop blur unavailable; the dock will use a solid tint");
    }
    let corner = DWMWCP_DONOTROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size_of_val(&corner) as u32,
        );
    }
}
