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

/// How far a connection reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reach {
    /// Not connected.
    #[default]
    None,
    /// Connected, but the internet does not answer.
    Local,
    /// A network that wants a sign-in page first (hotel, airport).
    SignIn,
    Internet,
}

/// The kind of connection in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkKind {
    #[default]
    None,
    Ethernet,
    WiFi,
    Cellular,
}

/// The network picture the bar and the control center show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    /// The connection the internet goes through (or the best one there is).
    pub kind: LinkKind,
    pub reach: Reach,
    /// Profile name: the Wi-Fi network, or Windows' name for the cable.
    pub name: String,
    /// Wi-Fi signal, 0 to 4 (0 when not on Wi-Fi).
    pub bars: u8,
    /// An Ethernet cable is connected (even when Wi-Fi carries the internet).
    pub wired: bool,
    /// The Wi-Fi network joined, if any.
    pub ssid: Option<String>,
    /// A VPN is connected.
    pub vpn: bool,
}

/// IANA interface types (RFC 1213 / ifType).
const IF_ETHERNET: u32 = 6;
const IF_PPP: u32 = 23;
const IF_PROP_VIRTUAL: u32 = 53;
const IF_WIFI: u32 = 71;
const IF_TUNNEL: u32 = 131;
const IF_WWAN: [u32; 2] = [243, 244];

fn reach_of(profile: &windows::Networking::Connectivity::ConnectionProfile) -> Reach {
    use windows::Networking::Connectivity::NetworkConnectivityLevel as L;
    match profile.GetNetworkConnectivityLevel() {
        Ok(L::InternetAccess) => Reach::Internet,
        Ok(L::ConstrainedInternetAccess) => Reach::SignIn,
        Ok(L::LocalAccess) => Reach::Local,
        _ => Reach::None,
    }
}

fn kind_of(profile: &windows::Networking::Connectivity::ConnectionProfile) -> (LinkKind, u32) {
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        return (LinkKind::WiFi, IF_WIFI);
    }
    if profile.IsWwanConnectionProfile().unwrap_or(false) {
        return (LinkKind::Cellular, IF_WWAN[0]);
    }
    let iana = profile.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).unwrap_or(0);
    match iana {
        IF_ETHERNET => (LinkKind::Ethernet, iana),
        IF_WIFI => (LinkKind::WiFi, iana),
        t if IF_WWAN.contains(&t) => (LinkKind::Cellular, iana),
        _ => (LinkKind::None, iana),
    }
}

fn ssid_of(profile: &windows::Networking::Connectivity::ConnectionProfile) -> Option<String> {
    let ssid = profile.WlanConnectionProfileDetails().ok()?.GetConnectedSsid().ok()?.to_string_lossy();
    (!ssid.is_empty()).then_some(ssid)
}

/// Looks at every connection: which one carries the internet, whether a
/// cable is in, the Wi-Fi network joined and any VPN.
pub fn link() -> Link {
    let mut link = Link::default();
    if let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() {
        let (kind, _) = kind_of(&profile);
        link.kind = if kind == LinkKind::None { LinkKind::Ethernet } else { kind };
        link.reach = reach_of(&profile);
        link.name = profile.ProfileName().map(|n| n.to_string_lossy()).unwrap_or_default();
        if link.kind == LinkKind::WiFi {
            link.bars = profile.GetSignalBars().ok().and_then(|b| b.Value().ok()).unwrap_or(0).min(4);
            link.ssid = ssid_of(&profile).or_else(|| Some(link.name.clone()));
        }
        link.wired = link.kind == LinkKind::Ethernet;
    }
    if let Ok(all) = NetworkInformation::GetConnectionProfiles() {
        for profile in all {
            let reach = reach_of(&profile);
            if reach == Reach::None {
                continue;
            }
            let (kind, iana) = kind_of(&profile);
            match kind {
                LinkKind::Ethernet => link.wired = true,
                LinkKind::WiFi if link.ssid.is_none() => {
                    // The hotspot's own adapter is Wi-Fi too, but has no SSID.
                    if let Some(ssid) = ssid_of(&profile) {
                        link.ssid = Some(ssid);
                        link.bars = profile.GetSignalBars().ok().and_then(|b| b.Value().ok()).unwrap_or(0).min(4);
                    }
                }
                _ => {}
            }
            if matches!(iana, IF_PPP | IF_PROP_VIRTUAL | IF_TUNNEL) {
                link.vpn = true;
            }
            // Offline for the internet, but still on a network: show that one.
            if link.kind == LinkKind::None && (kind == LinkKind::Ethernet || link.ssid.is_some()) {
                link.kind = kind;
                link.reach = reach;
                link.name = profile.ProfileName().map(|n| n.to_string_lossy()).unwrap_or_default();
            }
        }
    }
    link
}

/// Calls `on_change` (on a Windows thread) whenever a connection comes,
/// goes or changes. Keep the returned token to stop it.
pub fn watch(on_change: impl Fn() + Send + Sync + 'static) -> Option<i64> {
    use windows::Networking::Connectivity::NetworkStatusChangedEventHandler;
    NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
        on_change();
        Ok(())
    }))
    .ok()
}

/// Stops a [`watch`].
pub fn unwatch(token: i64) {
    let _ = NetworkInformation::RemoveNetworkStatusChanged(token);
}
