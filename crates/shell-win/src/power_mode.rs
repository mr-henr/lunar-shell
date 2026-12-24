//! Windows' power plans and the power mode slider (see
//! [`lunar_core::power_mode`]). The functions behind the slider are not in
//! the Windows SDK, so they are looked up at run time and Lunar works
//! without them.

use lunar_core::power_mode::{preference, Mode, Plan, Power, Route, PLAN_LUNAR, PLAN_LUNAR_NAME, SLIDER_BEST};
use std::ffi::c_void;
use windows::core::{s, w, GUID, PCSTR};
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL, WIN32_ERROR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{
    PowerDeleteScheme, PowerDuplicateScheme, PowerEnumerate, PowerGetActiveScheme, PowerReadACValueIndex,
    PowerReadDCValueIndex, PowerReadFriendlyName, PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex,
    PowerWriteFriendlyName, ACCESS_SCHEME,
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

/// Seconds without use after which Windows turns the display off, plugged in
/// or on battery, in the plan in use; 0 for never.
pub fn display_off_after(plugged: bool) -> Option<u32> {
    const DISPLAY: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
    const OFF_AFTER: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
    let plan = GUID::from_u128(active());
    let mut seconds = 0;
    let done = unsafe {
        if plugged {
            PowerReadACValueIndex(None, Some(&plan), Some(&DISPLAY), Some(&OFF_AFTER), &mut seconds).0
        } else {
            PowerReadDCValueIndex(None, Some(&plan), Some(&DISPLAY), Some(&OFF_AFTER), &mut seconds)
        }
    };
    (done == ERROR_SUCCESS.0).then_some(seconds)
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

/// The processor's group of settings and, in it, how much it prefers saving
/// energy; the second one is for PCs with two kinds of core.
const PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const PREFERENCE: [GUID; 2] =
    [GUID::from_u128(0x36687f9e_e3a5_4dbf_b1dc_15eb381c6863), GUID::from_u128(0x36687f9e_e3a5_4dbf_b1dc_15eb381c6864)];

/// A setting of a plan, plugged in or on battery.
fn value(plan: &GUID, setting: &GUID, plugged: bool) -> Option<u32> {
    let mut value = 0u32;
    let done = unsafe {
        if plugged {
            PowerReadACValueIndex(None, Some(plan), Some(&PROCESSOR), Some(setting), &mut value).0
        } else {
            PowerReadDCValueIndex(None, Some(plan), Some(&PROCESSOR), Some(setting), &mut value)
        }
    };
    (done == ERROR_SUCCESS.0).then_some(value)
}

fn set_value(plan: &GUID, setting: &GUID, plugged: bool, value: u32) -> Result<(), WIN32_ERROR> {
    check(unsafe {
        if plugged {
            PowerWriteACValueIndex(None, plan, Some(&PROCESSOR), Some(setting), value)
        } else {
            WIN32_ERROR(PowerWriteDCValueIndex(None, plan, Some(&PROCESSOR), Some(setting), value))
        }
    })
}

/// Makes Lunar's Performance plan, a copy of the plan `base` with a faster
/// processor. A copy left half made is taken away again.
fn create_plan(base: u128) -> Result<(), WIN32_ERROR> {
    let (base, mut own) = (GUID::from_u128(base), GUID::from_u128(PLAN_LUNAR));
    let best = GUID::from_u128(SLIDER_BEST);
    let mut target: *mut GUID = &mut own;
    check(unsafe { PowerDuplicateScheme(None, &base, &mut target) })?;
    let fill = || {
        let name: Vec<u8> = crate::wide(PLAN_LUNAR_NAME).iter().flat_map(|c| c.to_le_bytes()).collect();
        check(unsafe { PowerWriteFriendlyName(None, &own, None, None, &name) })?;
        for plugged in [true, false] {
            for setting in &PREFERENCE {
                if let Some(now) = value(&base, setting, plugged) {
                    set_value(&own, setting, plugged, preference(now, value(&best, setting, plugged)))?;
                }
            }
        }
        Ok(())
    };
    let done = fill();
    if done.is_err() {
        let _ = unsafe { PowerDeleteScheme(None, &own) };
    } else {
        log::info!("power mode: created the plan {PLAN_LUNAR_NAME:?}");
    }
    done
}

/// Switches to `mode` and checks that Windows took it.
pub fn set_mode(mode: Mode) -> bool {
    let power = read();
    let Some(route) = power.route(mode) else { return false };
    if route.plan == PLAN_LUNAR && !power.plans.iter().any(|p| p.id == PLAN_LUNAR) {
        let Some(base) = power.base() else { return false };
        if let Err(e) = create_plan(base) {
            log::warn!("power mode: the Performance plan was not created: error {}", e.0);
            return false;
        }
    }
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
    use lunar_core::power_mode::{PLAN_BALANCED, PLAN_HIGH};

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
        let after = read();
        assert_eq!((after.active, after.slider), (before.active, before.slider));
        // Lunar's plan is there only where Windows has no High performance.
        let own = after.plans.iter().find(|p| p.id == PLAN_LUNAR);
        assert_eq!(own.is_some(), !before.plans.iter().any(|p| p.id == PLAN_HIGH));
        if let Some(own) = own {
            assert_eq!(own.name, PLAN_LUNAR_NAME);
            for plugged in [true, false] {
                let read = |plan| value(&GUID::from_u128(plan), &PREFERENCE[0], plugged);
                let (balanced, own, best) = (read(PLAN_BALANCED), read(PLAN_LUNAR), read(SLIDER_BEST));
                println!("plugged {plugged}: Balanced {balanced:?}, Performance {own:?}, Best {best:?}");
                assert_eq!(own.unwrap(), preference(balanced.unwrap(), best));
                assert!(own < balanced);
            }
            let _ = unsafe { PowerDeleteScheme(None, &GUID::from_u128(PLAN_LUNAR)) };
        }
        assert!(!results.is_empty() && results.iter().all(|(_, done, _)| *done));
    }
}
