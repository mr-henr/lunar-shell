//! Sound outputs and the volume of each app.
//!
//! Outputs come from the Core Audio endpoint list. Windows has no public
//! call to change the default output: `IPolicyConfig`, the interface the
//! Sound settings use themselves, does it (as every output switcher does).
//! App volumes are the audio sessions of the default output.

use std::ffi::c_void;
use windows::core::{Interface, Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// A playback device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// An app playing through the default output.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    pub pid: u32,
    pub name: String,
    /// 0.0 to 1.0.
    pub level: f32,
    pub muted: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn device_id(device: &IMMDevice) -> Option<String> {
    let raw: PWSTR = unsafe { device.GetId() }.ok()?;
    let id = unsafe { raw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(raw.0 as *const c_void)) };
    id
}

fn friendly_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.ok()?;
    let name = value.to_string();
    (!name.is_empty()).then_some(name)
}

/// Active playback devices, the default one marked. Call on a COM thread.
pub fn outputs() -> Vec<Output> {
    let Ok(e) = enumerator() else { return Vec::new() };
    let default = unsafe { e.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok().and_then(|d| device_id(&d));
    let Ok(list) = (unsafe { e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else { return Vec::new() };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let device = unsafe { list.Item(i) }.ok()?;
            let id = device_id(&device)?;
            let name = friendly_name(&device).unwrap_or_else(|| id.clone());
            Some(Output { default: default.as_deref() == Some(id.as_str()), id, name })
        })
        .collect()
}

/// The undocumented interface Windows' Sound settings use; only
/// `SetDefaultEndpoint` (`set_default_endpoint`) is called, the rest keep the vtable in order.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn get_mix_format(&self, id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    fn get_device_format(&self, id: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    fn reset_device_format(&self, id: PCWSTR) -> HRESULT;
    fn set_device_format(&self, id: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
    fn get_processing_period(&self, id: PCWSTR, default: i32, period: *mut i64, minimum: *mut i64) -> HRESULT;
    fn set_processing_period(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    fn get_share_mode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn set_share_mode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn get_property_value(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn set_property_value(&self, id: PCWSTR, key: *const c_void, value: *const c_void) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
    fn set_endpoint_visibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Makes `id` the default output for every role. Returns whether it worked.
pub fn set_default(id: &str) -> bool {
    let policy: Result<IPolicyConfig> = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) };
    let policy = match policy {
        Ok(p) => p,
        Err(e) => {
            log::warn!("sound output: {e}");
            return false;
        }
    };
    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    let mut ok = true;
    for role in [eConsole, eMultimedia, eCommunications] {
        let hr = unsafe { policy.set_default_endpoint(PCWSTR(wide.as_ptr()), role.0) };
        if hr.is_err() {
            log::warn!("sound output: {hr:?}");
            ok = false;
        }
    }
    ok
}

fn process_name(pid: u32) -> Option<String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; MAX_PATH as usize * 2];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
    unsafe {
        let _ = CloseHandle(process);
    }
    ok.ok()?;
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    crate::apps::exe_description(&path)
        .or_else(|| std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()))
}

fn sessions() -> Vec<(IAudioSessionControl2, ISimpleAudioVolume)> {
    let run = || -> Result<Vec<(IAudioSessionControl2, ISimpleAudioVolume)>> {
        let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let list = unsafe { manager.GetSessionEnumerator()? };
        let mut out = Vec::new();
        for i in 0..unsafe { list.GetCount()? } {
            let control = unsafe { list.GetSession(i)? };
            let control: IAudioSessionControl2 = control.cast()?;
            // System sounds answer S_OK here; they are not an app.
            if unsafe { control.IsSystemSoundsSession() } == windows::Win32::Foundation::S_OK {
                continue;
            }
            if unsafe { control.GetState() }.is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            let volume: ISimpleAudioVolume = control.cast()?;
            out.push((control, volume));
        }
        Ok(out)
    };
    run().unwrap_or_default()
}

/// Apps with sound on the default output, one entry per process.
pub fn apps() -> Vec<AppVolume> {
    let mut out: Vec<AppVolume> = Vec::new();
    for (control, volume) in sessions() {
        let Ok(pid) = (unsafe { control.GetProcessId() }) else { continue };
        if pid == 0 || out.iter().any(|a| a.pid == pid) {
            continue;
        }
        let Some(name) = process_name(pid) else { continue };
        let level = unsafe { volume.GetMasterVolume() }.unwrap_or(1.0);
        let muted = unsafe { volume.GetMute() }.is_ok_and(|m| m.as_bool());
        out.push(AppVolume { pid, name, level, muted });
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Sets the volume (0.0 to 1.0) of every session of `pid`; 0 mutes it.
pub fn set_app(pid: u32, level: f32) {
    for (control, volume) in sessions() {
        if unsafe { control.GetProcessId() }.is_ok_and(|p| p == pid) {
            unsafe {
                let _ = volume.SetMasterVolume(level.clamp(0.0, 1.0), &GUID::zeroed());
                let _ = volume.SetMute(level <= 0.0, &GUID::zeroed());
            }
        }
    }
}

/// Connects or disconnects a paired Bluetooth headset or speaker, found by
/// its name among the sound outputs (connected or not). Windows has no
/// general call to connect a paired device; for audio devices the Bluetooth
/// audio driver takes a one-shot reconnect or disconnect request on the
/// endpoint's kernel streaming filter. Returns whether the request went in.
pub fn bluetooth_audio(name: &str, connect: bool) -> bool {
    use windows::Win32::Media::Audio::{IDeviceTopology, IPart, DEVICE_STATEMASK_ALL};
    use windows::Win32::Media::KernelStreaming::{
        IKsControl, KSPROPSETID_BtAudio, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_DISCONNECT,
        KSPROPERTY_ONESHOT_RECONNECT, KSPROPERTY_TYPE_GET,
    };
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    let wanted = name.to_lowercase();
    let Ok(e) = enumerator() else { return false };
    let Ok(list) =
        (unsafe { e.EnumAudioEndpoints(eRender, windows::Win32::Media::Audio::DEVICE_STATE(DEVICE_STATEMASK_ALL)) })
    else {
        return false;
    };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    let mut sent = false;
    for i in 0..count {
        let Ok(device) = (unsafe { list.Item(i) }) else { continue };
        if !friendly_name(&device).is_some_and(|n| n.to_lowercase().contains(&wanted)) {
            continue;
        }
        let request = || -> Result<()> {
            let topology: IDeviceTopology = unsafe { device.Activate(CLSCTX_ALL, None)? };
            let connector = unsafe { topology.GetConnector(0)? };
            let part: IPart = unsafe { connector.GetConnectedTo()? }.cast()?;
            let mut raw = std::ptr::null_mut();
            unsafe { part.Activate(CLSCTX_INPROC_SERVER.0, &IKsControl::IID, Some(&mut raw))? };
            // SAFETY: Activate returned an IKsControl with one reference.
            let ks = unsafe { IKsControl::from_raw(raw) };
            let id = if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
            let property = KSIDENTIFIER {
                Anonymous: KSIDENTIFIER_0 {
                    Anonymous: KSIDENTIFIER_0_0 {
                        Set: KSPROPSETID_BtAudio,
                        Id: id.0 as u32,
                        Flags: KSPROPERTY_TYPE_GET,
                    },
                },
            };
            let mut returned = 0u32;
            unsafe {
                ks.KsProperty(&property, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned)
            }
        };
        match request() {
            Ok(()) => sent = true,
            Err(e) => log::info!("bluetooth audio {name}: {e}"),
        }
    }
    sent
}
