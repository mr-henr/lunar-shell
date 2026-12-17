//! The user's Windows look and motion preferences: light or dark mode,
//! transparency effects, animations and high contrast.

use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
use windows::UI::ViewManagement::{UIColorType, UISettings};

/// A snapshot of the preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    /// Apps use the light theme (Settings > Personalization > Colors).
    pub light: bool,
    /// Transparency effects are on.
    pub transparency: bool,
    /// Animations are allowed: "Animation effects" in Settings and
    /// "Animate controls and elements inside windows" in the Performance
    /// Options both on.
    pub animations: bool,
    /// A high contrast theme is active.
    pub high_contrast: bool,
    pub accent: Option<(u8, u8, u8)>,
    /// Windows can blur behind Lunar's glass: off with battery saver on
    /// and in remote desktop sessions, where the backdrop shows black.
    pub blur: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { light: false, transparency: true, animations: true, high_contrast: false, accent: None, blur: true }
    }
}

fn spi_bool(action: windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_ACTION) -> Option<bool> {
    let mut value = windows::core::BOOL(1);
    unsafe {
        SystemParametersInfoW(action, 0, Some(&mut value as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    }
    .ok()
    .map(|_| value.as_bool())
}

fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Reads the current preferences.
pub fn read() -> Prefs {
    let ui = UISettings::new().ok();
    // The app background is white in light mode and black in dark mode.
    let light = ui
        .as_ref()
        .and_then(|u| u.GetColorValue(UIColorType::Background).ok())
        .map(|c| (c.R as u32 + c.G as u32 + c.B as u32) > 384)
        .unwrap_or(false);
    let transparency = ui.as_ref().and_then(|u| u.AdvancedEffectsEnabled().ok()).unwrap_or(true);
    let settings_anim = ui.as_ref().and_then(|u| u.AnimationsEnabled().ok()).unwrap_or(true);
    let client_anim = spi_bool(SPI_GETCLIENTAREAANIMATION).unwrap_or(true);
    let accent = ui.as_ref().and_then(|u| u.GetColorValue(UIColorType::Accent).ok()).map(|c| (c.R, c.G, c.B));
    Prefs {
        light,
        transparency,
        animations: settings_anim && client_anim,
        high_contrast: high_contrast(),
        accent,
        blur: blur_available(),
    }
}

/// False while battery saver is on or in a remote desktop session: Windows
/// stops blurring behind windows then, and glass over the missing backdrop
/// looks black.
fn blur_available() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    let mut st = SYSTEM_POWER_STATUS::default();
    let saver = unsafe { GetSystemPowerStatus(&mut st) }.is_ok() && st.SystemStatusFlag & 1 != 0;
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    !saver && !remote
}

/// Turns Windows' dark mode on or off for apps and the system (Settings >
/// Personalization > Colors) and tells running apps, as Settings does.
pub fn set_dark_mode(dark: bool) -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let value = u32::from(!dark).to_le_bytes();
    let mut key = HKEY::default();
    let path = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_SET_VALUE, &mut key).is_err() {
            return false;
        }
        let ok = RegSetValueExW(key, w!("AppsUseLightTheme"), None, REG_DWORD, Some(&value)).is_ok()
            & RegSetValueExW(key, w!("SystemUsesLightTheme"), None, REG_DWORD, Some(&value)).is_ok();
        let _ = RegCloseKey(key);
        let topic = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(topic.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            500,
            None,
        );
        ok
    }
}

/// Keeps the PC and the screen from sleeping while `on` (for as long as
/// the calling thread runs).
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let flags = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS };
    unsafe {
        SetThreadExecutionState(flags);
    }
}
