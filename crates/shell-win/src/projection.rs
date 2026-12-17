//! How Windows uses more than one monitor (the Win+P choice): only the
//! PC's screen, duplicate, extend or only the second screen.

use windows::Win32::Devices::Display::{
    GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TOPOLOGY_CLONE, DISPLAYCONFIG_TOPOLOGY_EXTEND,
    DISPLAYCONFIG_TOPOLOGY_EXTERNAL, DISPLAYCONFIG_TOPOLOGY_ID, DISPLAYCONFIG_TOPOLOGY_INTERNAL, QDC_DATABASE_CURRENT,
    SDC_APPLY, SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL, SDC_TOPOLOGY_INTERNAL,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only the PC's own screen.
    PcOnly,
    Duplicate,
    Extend,
    /// Only the second screen.
    SecondOnly,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::PcOnly, Mode::Duplicate, Mode::Extend, Mode::SecondOnly];
}

/// The mode in use, when Windows reports it.
pub fn current() -> Option<Mode> {
    let (mut paths, mut modes) = (0u32, 0u32);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut paths, &mut modes).is_err() {
            return None;
        }
        let mut path_info = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode_info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let mut topology = DISPLAYCONFIG_TOPOLOGY_ID::default();
        if QueryDisplayConfig(
            QDC_DATABASE_CURRENT,
            &mut paths,
            path_info.as_mut_ptr(),
            &mut modes,
            mode_info.as_mut_ptr(),
            Some(&mut topology),
        )
        .is_err()
        {
            return None;
        }
        match topology {
            DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Mode::PcOnly),
            DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Mode::Duplicate),
            DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Mode::Extend),
            DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Mode::SecondOnly),
            _ => None,
        }
    }
}

/// Switches to `mode`, as Win+P does. False when Windows refused it (for
/// example with a single monitor).
pub fn set(mode: Mode) -> bool {
    let topology = match mode {
        Mode::PcOnly => SDC_TOPOLOGY_INTERNAL,
        Mode::Duplicate => SDC_TOPOLOGY_CLONE,
        Mode::Extend => SDC_TOPOLOGY_EXTEND,
        Mode::SecondOnly => SDC_TOPOLOGY_EXTERNAL,
    };
    let result = unsafe { SetDisplayConfig(None, None, SDC_APPLY | topology) };
    if result != 0 {
        log::warn!("display mode {mode:?} refused ({result})");
    }
    result == 0
}
