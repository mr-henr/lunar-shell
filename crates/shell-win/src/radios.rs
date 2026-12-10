//! Wi-Fi and Bluetooth radios, and the current network connection.
//! Every call blocks on the Windows Runtime: use a worker thread.

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    WiFi,
    Bluetooth,
}

impl Kind {
    fn matches(self, k: RadioKind) -> bool {
        matches!((self, k), (Kind::WiFi, RadioKind::WiFi) | (Kind::Bluetooth, RadioKind::Bluetooth))
    }
}

static DENIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The last look at the radios was refused by Windows' privacy settings
/// (Settings > Privacy > Radios).
pub fn denied() -> bool {
    DENIED.load(std::sync::atomic::Ordering::Relaxed)
}

fn radios() -> Option<Vec<Radio>> {
    let allowed = Radio::RequestAccessAsync().ok()?.join().ok()? == RadioAccessStatus::Allowed;
    DENIED.store(!allowed, std::sync::atomic::Ordering::Relaxed);
    if !allowed {
        log::warn!("radio access denied");
        return None;
    }
    let list = Radio::GetRadiosAsync().ok()?.join().ok()?;
    Some(list.into_iter().collect())
}

/// Whether the radio of `kind` is on; `None` when the device has none.
pub fn state(kind: Kind) -> Option<bool> {
    radios()?.into_iter().find(|r| r.Kind().is_ok_and(|k| kind.matches(k))).map(|r| r.State() == Ok(RadioState::On))
}

/// Turns every radio of `kind` on or off. Returns false if none changed.
pub fn set(kind: Kind, on: bool) -> bool {
    let Some(list) = radios() else { return false };
    let target = if on { RadioState::On } else { RadioState::Off };
    let mut changed = false;
    for r in list.into_iter().filter(|r| r.Kind().is_ok_and(|k| kind.matches(k))) {
        match r.SetStateAsync(target).and_then(|op| op.join()) {
            Ok(RadioAccessStatus::Allowed) => changed = true,
            Ok(status) => log::warn!("radio {kind:?}: {status:?}"),
            Err(e) => log::warn!("radio {kind:?}: {e}"),
        }
    }
    changed
}

/// The connection used for the internet: (name, is Wi-Fi). `None` offline.
pub fn connection() -> Option<(String, bool)> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let name = profile.ProfileName().ok()?.to_string_lossy();
    let wlan = profile.IsWlanConnectionProfile().unwrap_or(false);
    Some((name, wlan))
}
