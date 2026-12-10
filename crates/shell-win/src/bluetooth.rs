//! Battery levels of Bluetooth devices (headsets, mice, keyboards), as
//! Windows reports them under Settings > Bluetooth & devices. Enumerating
//! devices takes tens of milliseconds: call it off the UI thread.

use windows::core::GUID;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_FriendlyName, DEVPROPTYPE, DEVPROP_TYPE_BYTE};
use windows::Win32::Foundation::DEVPROPKEY;

/// `DEVPKEY_Bluetooth_Battery`: percent, as a byte.
const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

/// A device and its battery percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceBattery {
    pub name: String,
    pub percent: u8,
}

/// Present devices that report a battery level, one entry per name.
pub fn batteries() -> Vec<DeviceBattery> {
    let mut out: Vec<DeviceBattery> = Vec::new();
    let Ok(set) = (unsafe { SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) }) else {
        return out;
    };
    let mut index = 0;
    loop {
        let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        if unsafe { SetupDiEnumDeviceInfo(set, index, &mut info) }.is_err() {
            break;
        }
        index += 1;
        let mut kind = DEVPROPTYPE::default();
        let mut level = [0u8; 1];
        let got = unsafe { SetupDiGetDevicePropertyW(set, &info, &BATTERY, &mut kind, Some(&mut level), None, 0) };
        if got.is_err() || kind != DEVPROP_TYPE_BYTE || level[0] > 100 {
            continue;
        }
        let mut name = [0u8; 512];
        let mut size = 0u32;
        let named = unsafe {
            SetupDiGetDevicePropertyW(
                set,
                &info,
                &DEVPKEY_Device_FriendlyName,
                &mut kind,
                Some(&mut name),
                Some(&mut size),
                0,
            )
        };
        if named.is_err() {
            continue;
        }
        let units: Vec<u16> = name[..(size as usize).min(name.len())]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        let name = lunar_core::widgets::device_name(&String::from_utf16_lossy(&units));
        if !name.is_empty() && !out.iter().any(|d| d.name == name) {
            out.push(DeviceBattery { name, percent: level[0] });
        }
    }
    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}
