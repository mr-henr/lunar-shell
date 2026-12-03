//! Master volume of the default playback device, with change notifications.

use windows::core::{implement, Result, GUID};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// The default output device's master volume.
pub struct Volume {
    endpoint: IAudioEndpointVolume,
    callback: Option<IAudioEndpointVolumeCallback>,
}

/// Posts `msg` to a window on every volume or mute change, from any app.
/// `wparam` is the level in thousandths (0 to 1000), `lparam` is 1 if muted.
#[implement(IAudioEndpointVolumeCallback)]
struct Notifier {
    hwnd: isize,
    msg: u32,
}

impl IAudioEndpointVolumeCallback_Impl for Notifier_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: the audio service passes a valid pointer for the call's duration.
        let Some(d) = (unsafe { data.as_ref() }) else { return Ok(()) };
        let level = (d.fMasterVolume.clamp(0.0, 1.0) * 1000.0).round() as usize;
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                self.msg,
                WPARAM(level),
                LPARAM(d.bMuted.as_bool() as isize),
            );
        }
        Ok(())
    }
}

impl Volume {
    /// Opens the default playback device. Call on a thread with COM initialized.
    pub fn open() -> Result<Self> {
        let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
        let endpoint: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        Ok(Self { endpoint, callback: None })
    }

    /// Volume from 0.0 to 1.0, as shown by Windows.
    pub fn level(&self) -> f32 {
        unsafe { self.endpoint.GetMasterVolumeLevelScalar() }.unwrap_or(0.0)
    }

    pub fn muted(&self) -> bool {
        unsafe { self.endpoint.GetMute() }.map(|m| m.as_bool()).unwrap_or(false)
    }

    pub fn set_level(&self, level: f32) {
        unsafe {
            let _ = self.endpoint.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &GUID::zeroed());
            if level > 0.0 && self.muted() {
                let _ = self.endpoint.SetMute(false, &GUID::zeroed());
            }
        }
    }

    pub fn set_muted(&self, muted: bool) {
        unsafe {
            let _ = self.endpoint.SetMute(muted, &GUID::zeroed());
        }
    }

    /// Sends `msg` to `hwnd` on every change (see [`Notifier`]).
    pub fn watch(&mut self, hwnd: HWND, msg: u32) {
        let callback: IAudioEndpointVolumeCallback = Notifier { hwnd: hwnd.0 as isize, msg }.into();
        match unsafe { self.endpoint.RegisterControlChangeNotify(&callback) } {
            Ok(()) => self.callback = Some(callback),
            Err(e) => log::warn!("volume notifications unavailable: {e}"),
        }
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        if let Some(cb) = self.callback.take() {
            unsafe {
                let _ = self.endpoint.UnregisterControlChangeNotify(&cb);
            }
        }
    }
}
