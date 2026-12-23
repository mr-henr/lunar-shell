//! Windows' power plans and the power mode slider (see
//! [`lunar_core::power_mode`]). The functions behind the slider are not in
//! the Windows SDK, so they are looked up at run time and Lunar works
//! without them.

use lunar_core::power_mode::{Mode, Plan, Power, Route};
use std::ffi::c_void;
use windows::core::{s, w, GUID, PCSTR};
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL, WIN32_ERROR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme, ACCESS_SCHEME,
};

type GetSlider = unsafe extern "system" fn(*mut GUID) -> u32;
type SetSlider = unsafe extern "system" fn(GUID) -> u32;

/// A function of powrprof.dll, which stays loaded.
fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(LoadLibraryW(w!("powrprof.dll")).ok()?, name) }
}

fn slider() -> Option<u128> {
    powrprof(s!("PowerSetActiveOverlayScheme"))?;
    let get = powrprof(s!("PowerGetEffectiveOverlayScheme"))?;
    let get: GetSlider = unsafe { std::mem::transmute(get) };
    let mut id = GUID::zeroed();
    (unsafe { get(&mut id) } == ERROR_SUCCESS.0).then(|| id.to_u128())
}

fn set_slider(position: u128) -> Result<(), WIN32_ERROR> {
    use windows::Win32::Foundation::ERROR_PROC_NOT_FOUND;
    let set = powrprof(s!("PowerSetActiveOverlayScheme")).ok_or(ERROR_PROC_NOT_FOUND)?;
    let set: SetSlider = unsafe { std::mem::transmute(set) };
    check(WIN32_ERROR(unsafe { set(GUID::from_u128(position)) }))
}

fn check(code: WIN32_ERROR) -> Result<(), WIN32_ERROR> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(code)
    }
}

fn active() -> u128 {
    let mut id: *mut GUID = std::ptr::null_mut();
    unsafe {
        if PowerGetActiveScheme(None, &mut id) != ERROR_SUCCESS || id.is_null() {
            return 0;
        }
        let value = (*id).to_u128();
        LocalFree(Some(HLOCAL(id as *mut c_void)));
        value
    }
}

/// The plan's name in Windows' language.
fn name(id: &GUID) -> Option<String> {
    let mut size = 0u32;
    unsafe {
        let _ = PowerReadFriendlyName(None, Some(id), None, None, None, &mut size);
        let mut text = vec![0u16; (size as usize).div_ceil(2)];
        if text.is_empty()
            || PowerReadFriendlyName(None, Some(id), None, None, Some(text.as_mut_ptr().cast()), &mut size)
                != ERROR_SUCCESS
        {
            return None;
        }
        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..end])).filter(|t| !t.trim().is_empty())
    }
}

fn plans() -> Vec<Plan> {
    let mut list = Vec::new();
    for index in 0.. {
        let mut id = GUID::zeroed();
        let mut size = size_of::<GUID>() as u32;
        let buffer = Some((&raw mut id).cast::<u8>());
        if unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, index, buffer, &mut size) } != ERROR_SUCCESS {
            break;
        }
        list.push(Plan { id: id.to_u128(), name: name(&id).unwrap_or_else(|| format!("{id:?}")) });
    }
    list
}

/// The plans, the one in use and the slider's position.
pub fn read() -> Power {
    Power { plans: plans(), active: active(), slider: slider() }
}

/// Switches Windows to `route`; false when Windows refuses it (a policy of
/// the PC's administrator, for example).
fn apply(route: Route) -> bool {
    let done = check(unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(route.plan))) })
        .and_then(|()| route.slider.map_or(Ok(()), set_slider));
    if let Err(e) = done {
        log::warn!("power mode: Windows refused {route:x?}: error {}", e.0);
    }
    done.is_ok()
}

/// Switches to `mode` and checks that Windows took it.
pub fn set_mode(mode: Mode) -> bool {
    let Some(route) = read().route(mode) else { return false };
    if !apply(route) {
        return false;
    }
    let now = read().mode();
    log::info!("power mode: {mode:?} asked, {now:?} in use");
    now == Some(mode)
}

/// Switches to a plan that is none of the four modes.
pub fn set_plan(plan: u128) -> bool {
    apply(Route { plan, slider: None }) && active() == plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_its_plans() {
        let now = read();
        assert!(now.plans.iter().any(|p| p.id == now.active), "{now:x?}");
        assert!(now.plans.iter().all(|p| !p.name.is_empty()), "{now:x?}");
    }

    /// Changes the PC's power settings for a moment, so it runs only when
    /// asked for (CI does): `cargo test -p shell-win -- --ignored power`.
    #[test]
    #[ignore = "changes the power plan"]
    fn every_offered_power_mode_can_be_set() {
        let before = read();
        println!("{before:x?}");
        let results: Vec<_> = before.modes().into_iter().map(|m| (m, set_mode(m), read())).collect();
        let _ = apply(Route { plan: before.active, slider: before.slider });
        for (mode, done, now) in &results {
            println!("{mode:?}: {done}, plan {:x}, slider {:x?}", now.active, now.slider);
        }
        assert_eq!(read(), before);
        assert!(!results.is_empty() && results.iter().all(|(_, done, _)| *done));
    }
}
