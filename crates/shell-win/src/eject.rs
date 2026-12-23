//! Safely removing USB drives and other devices, as the "Safely Remove
//! Hardware" icon of the Windows tray does.
//!
//! Reading the device tree takes tens of milliseconds and a removal can
//! wait seconds for a drive to finish writing, so both run on a thread of
//! their own. Results wait here until the top bar collects them: a posted
//! message only wakes it, so nothing is lost while a menu is open.

use crate::wide;
use lunar_core::eject::{self, Device, Disk, DriveUse, Node, Step};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{Owned, GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_DevNode_Status, CM_Get_Parent, CM_Request_Device_EjectW,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, CM_DEVNODE_STATUS_FLAGS, CM_PROB, CR_SUCCESS, DIGCF_ALLCLASSES,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, DN_STARTED, HDEVINFO, PNP_VETO_TYPE, SETUP_DI_GET_CLASS_DEVS_FLAGS,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Capabilities, DEVPKEY_Device_DeviceDesc,
    DEVPKEY_Device_FriendlyName, DEVPKEY_Device_SafeRemovalRequired, DEVPROPTYPE,
};
use windows::Win32::Foundation::{
    DEVPROPKEY, ERROR_NOT_READY, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, HWND, LPARAM, WPARAM,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetLogicalDrives, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    FSCTL_LOCK_VOLUME, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A drive is often busy for a moment (a thumbnail, an antivirus scan):
/// it is checked this many times before the user is told.
const TRIES: u32 = 4;
const RETRY_AFTER: Duration = Duration::from_millis(500);

/// How a removal ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub device: Device,
    /// The device can be unplugged now.
    pub removed: bool,
}

static CHANGED: AtomicBool = AtomicBool::new(false);
static READING: Mutex<()> = Mutex::new(());
static DEVICES: Mutex<Option<Vec<Device>>> = Mutex::new(None);
static OUTCOMES: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());

/// Notes that Windows announced a device change (`WM_DEVICECHANGE`).
pub fn note_change() {
    CHANGED.store(true, Ordering::Relaxed);
}

/// True once after devices came or went.
pub fn take_change() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

/// The devices from the last [`refresh`], once.
pub fn take_devices() -> Option<Vec<Device>> {
    DEVICES.lock().ok()?.take()
}

/// Removals that ended since the last call.
pub fn take_outcomes() -> Vec<Outcome> {
    OUTCOMES.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default()
}

/// Reads the devices again on a thread, then posts `msg` to `hwnd`.
pub fn refresh(hwnd: HWND, msg: u32) {
    let target = hwnd.0 as isize;
    spawn(move || {
        read();
        wake(target, msg);
    });
}

/// Asks Windows to remove `device` on a thread, then posts `msg` to `hwnd`.
pub fn remove(hwnd: HWND, msg: u32, device: Device) {
    let target = hwnd.0 as isize;
    spawn(move || {
        if let Some(removed) = request(&device) {
            if let Ok(mut outcomes) = OUTCOMES.lock() {
                outcomes.push(Outcome { device, removed });
            }
        }
        read();
        wake(target, msg);
    });
}

fn spawn(work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("lunar-eject".into()).spawn(work) {
        log::warn!("eject: no thread: {e}");
    }
}

fn wake(hwnd: isize, msg: u32) {
    let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0)) };
}

/// Reads and stores the devices, one reader at a time so the newest list
/// is the one that stays.
fn read() {
    let Ok(_one) = READING.lock() else { return };
    let found = list();
    if let Ok(mut devices) = DEVICES.lock() {
        *devices = Some(found);
    }
}

/// Whether the device was removed, or `None` when it is no longer there
/// to remove. Windows is asked only after no file is open on its drives
/// (see [`eject::next_step`]).
fn request(device: &Device) -> Option<bool> {
    let mut refused = false;
    for attempt in 1..=TRIES {
        // The list may be a moment old: never act on a handle that now
        // names something else, and check the drives it has now.
        let now = list().into_iter().find(|d| d.id == device.id && d.name == device.name);
        let Some(now) = now else {
            log::info!("eject: {} is no longer connected", device.label());
            return None;
        };
        let drives: Vec<DriveUse> = now.drives.iter().map(|&letter| drive_use(letter)).collect();
        match eject::next_step(&drives, refused, attempt == TRIES) {
            Step::Ask => {
                if ask(&now) {
                    log::info!("eject: {} can be unplugged (drives were {drives:?})", now.label());
                    return Some(true);
                }
                refused = true;
            }
            Step::Wait => {}
            Step::Refuse => {
                log::info!("eject: {} is in use (drives {drives:?})", now.label());
                return Some(false);
            }
        }
        if attempt < TRIES {
            std::thread::sleep(RETRY_AFTER);
        }
    }
    Some(false)
}

/// Asks Windows once to remove the device.
fn ask(device: &Device) -> bool {
    let mut why = PNP_VETO_TYPE::default();
    // With room for the name Windows shows no message of its own.
    let mut who = [0u16; 260];
    let result = unsafe { CM_Request_Device_EjectW(device.id, Some(&mut why), Some(&mut who), 0) };
    if result == CR_SUCCESS && why == PNP_VETO_TYPE::default() {
        return true;
    }
    log::info!("eject: {} refused (code {}, reason {}, by {:?})", device.label(), result.0, why.0, text(&who));
    false
}

/// Whether a file is open on a drive. Locking a volume only works while
/// nothing on it is open, and writes out what is pending; the lock ends as
/// the handle closes here, before Windows is asked to remove the device.
fn drive_use(letter: char) -> DriveUse {
    let path = wide(&format!(r"\\.\{letter}:"));
    let access = GENERIC_READ.0 | GENERIC_WRITE.0;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let none = FILE_FLAGS_AND_ATTRIBUTES(0);
    let volume = match unsafe { CreateFileW(PCWSTR(path.as_ptr()), access, share, None, OPEN_EXISTING, none, None) } {
        // SAFETY: just opened and owned here alone.
        Ok(volume) => unsafe { Owned::new(volume) },
        Err(e) if e.code() == ERROR_SHARING_VIOLATION.to_hresult() => return DriveUse::Busy,
        Err(e) => {
            log::info!("eject: {letter}: could not be checked: {e}");
            return DriveUse::Unknown;
        }
    };
    let mut got = 0u32;
    match unsafe { DeviceIoControl(*volume, FSCTL_LOCK_VOLUME, None, 0, None, 0, Some(&mut got), None) } {
        Ok(()) => DriveUse::Free,
        // An empty card slot has nothing to lose.
        Err(e) if e.code() == ERROR_NOT_READY.to_hresult() => DriveUse::Free,
        Err(e) => {
            log::info!("eject: {letter}: is in use: {e}");
            DriveUse::Busy
        }
    }
}

/// The devices that need a safe removal now.
fn list() -> Vec<Device> {
    let system = crate::sysinfo::system_drive().chars().next().unwrap_or('C');
    eject::devices(&nodes(), &disks(), system)
}

/// A list of devices from SetupAPI, freed when dropped.
struct DeviceSet(HDEVINFO);

impl DeviceSet {
    fn open(class: Option<*const GUID>, flags: SETUP_DI_GET_CLASS_DEVS_FLAGS) -> Option<Self> {
        unsafe { SetupDiGetClassDevsW(class, None, None, flags) }.ok().map(Self)
    }
}

impl Drop for DeviceSet {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

/// A device property's raw bytes, or `None` when the device lacks it.
fn property(id: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut kind = DEVPROPTYPE::default();
    let mut buf = [0u8; 512];
    let mut size = buf.len() as u32;
    let read = unsafe { CM_Get_DevNode_PropertyW(id, key, &mut kind, Some(buf.as_mut_ptr()), &mut size, 0) };
    (read == CR_SUCCESS).then(|| buf[..(size as usize).min(buf.len())].to_vec())
}

fn property_text(id: u32, key: &DEVPROPKEY) -> Option<String> {
    let units: Vec<u16> = property(id, key)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(text(&units)).filter(|t| !t.trim().is_empty())
}

fn capabilities(id: u32) -> u32 {
    property(id, &DEVPKEY_Device_Capabilities)
        .and_then(|b| b.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        .unwrap_or(0)
}

/// Whether Windows says the device needs a safe removal, when it knows.
fn removal_required(id: u32) -> Option<bool> {
    property(id, &DEVPKEY_Device_SafeRemovalRequired)?.first().map(|b| *b != 0)
}

/// A working device as a [`Node`], or `None` when it is stopped or has no
/// name to show.
fn node(id: u32) -> Option<Node> {
    if !started(id) {
        return None;
    }
    let name = [DEVPKEY_Device_FriendlyName, DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_DeviceDesc]
        .iter()
        .find_map(|key| property_text(id, key))?;
    Some(Node { id, parent: parent(id).unwrap_or(0), name })
}

/// Text up to the first NUL.
fn text(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn parent(id: u32) -> Option<u32> {
    let mut up = 0;
    (unsafe { CM_Get_Parent(&mut up, id, 0) } == CR_SUCCESS).then_some(up)
}

/// Whether the device works now. A drive already removed safely but still
/// plugged in stays in the tree, stopped.
fn started(id: u32) -> bool {
    let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS::default(), CM_PROB::default());
    let read = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, id, 0) };
    read == CR_SUCCESS && status.0 & DN_STARTED.0 != 0
}

fn nodes() -> Vec<Node> {
    let mut out = Vec::new();
    let Some(set) = DeviceSet::open(None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return out };
    let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
    let mut index = 0;
    while unsafe { SetupDiEnumDeviceInfo(set.0, index, &mut info) }.is_ok() {
        index += 1;
        let id = info.DevInst;
        let capabilities = capabilities(id);
        // Few devices unplug: the rest cost one read each.
        if capabilities & eject::CAP_REMOVABLE != 0 && eject::needs_removal(capabilities, removal_required(id)) {
            out.extend(node(id));
        }
    }
    out
}

/// The kind and number Windows gives the storage device behind `path`,
/// shared by a disk and the volumes on it. Opened without read access: it
/// needs no rights and does not wake the disk.
fn storage_number(path: PCWSTR) -> Option<(u32, u32)> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let file = unsafe { CreateFileW(path, 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok()?;
    // SAFETY: just opened and owned here alone.
    let file = unsafe { Owned::new(file) };
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut got = 0u32;
    unsafe {
        DeviceIoControl(
            *file,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut number as *mut _ as *mut _),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut got),
            None,
        )
    }
    .ok()?;
    Some((number.DeviceType, number.DeviceNumber))
}

/// The disks with their drive letters and their parents in the tree.
fn disks() -> Vec<Disk> {
    let mask = unsafe { GetLogicalDrives() };
    let letters: Vec<(char, (u32, u32))> = ('A'..='Z')
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .filter_map(|(_, letter)| {
            let path = wide(&format!(r"\\.\{letter}:"));
            storage_number(PCWSTR(path.as_ptr())).map(|n| (letter, n))
        })
        .collect();
    let mut out = Vec::new();
    let Some(set) = DeviceSet::open(Some(&GUID_DEVINTERFACE_DISK), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
        return out;
    };
    let mut item =
        SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
    let mut index = 0;
    while unsafe { SetupDiEnumDeviceInterfaces(set.0, None, &GUID_DEVINTERFACE_DISK, index, &mut item) }.is_ok() {
        index += 1;
        let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        // The structure is a size and a path that runs past its end; u64
        // units keep it aligned.
        let mut buf = [0u64; 256];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        // SAFETY: `buf` is larger than the structure and `size_of_val`
        // bounds what is written; the path is read only after a success,
        // which leaves it NUL-terminated.
        let number = unsafe {
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let room = size_of_val(&buf) as u32;
            match SetupDiGetDeviceInterfaceDetailW(set.0, &item, Some(detail), room, None, Some(&mut info)) {
                Ok(()) => storage_number(PCWSTR(&raw const (*detail).DevicePath as *const u16)),
                Err(_) => None,
            }
        };
        if info.DevInst == 0 {
            continue;
        }
        let mut path = vec![info.DevInst];
        while let Some(up) = path.last().and_then(|&id| parent(id)) {
            path.push(up);
        }
        let caps: Vec<u32> = path.iter().map(|&id| capabilities(id)).collect();
        let required = removal_required(info.DevInst).unwrap_or(false);
        let unplugs = eject::unplug_point(&caps, required).and_then(|at| node(path[at]));
        let drives: Vec<char> = letters.iter().filter(|(_, n)| Some(*n) == number).map(|(letter, _)| *letter).collect();
        let name = property_text(info.DevInst, &DEVPKEY_Device_FriendlyName).unwrap_or_default();
        if required {
            // Tells why a drive is or is not offered on the bar.
            log::info!(
                "eject: {name} {drives:?} needs a safe removal; unplugs at {:?} (capabilities {caps:x?})",
                unplugs.as_ref().map(|n| &n.name)
            );
        }
        out.push(Disk { path, name, drives, unplugs });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_drive_belongs_to_a_disk_and_is_not_offered() {
        let system = crate::sysinfo::system_drive().chars().next().unwrap();
        assert!(disks().iter().any(|d| d.drives.contains(&system)), "{:?}", disks());
        assert!(list().iter().all(|d| !d.drives.contains(&system)));
    }

    #[test]
    fn a_drive_with_open_files_is_never_seen_as_free() {
        let system = crate::sysinfo::system_drive().chars().next().unwrap();
        assert_ne!(drive_use(system), DriveUse::Free);
    }

    #[test]
    fn a_device_that_is_gone_is_not_reported_as_removed() {
        assert_eq!(request(&Device { id: u32::MAX, name: "Gone".into(), drives: vec![] }), None);
    }
}
