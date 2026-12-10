//! Wi-Fi networks in range, the mobile hotspot and paired Bluetooth
//! devices, for the control center's lists. Every call blocks on the
//! Windows Runtime (a Wi-Fi scan takes a second or two): use a worker
//! thread.

use windows::core::HSTRING;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::WiFi::{WiFiAccessStatus, WiFiAdapter, WiFiConnectionStatus, WiFiReconnectionKind};
use windows::Networking::Connectivity::{NetworkAuthenticationType, NetworkInformation};
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringCapability, TetheringOperationStatus, TetheringOperationalState,
};

/// A Wi-Fi network in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// Signal strength, 0 to 4 bars.
    pub bars: u8,
    /// Needs a password or a sign-in.
    pub secured: bool,
    /// The PC is connected to it now.
    pub connected: bool,
}

/// A paired Bluetooth device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    /// Battery percent, for devices that report it.
    pub battery: Option<u8>,
}

fn adapter() -> Option<WiFiAdapter> {
    if WiFiAdapter::RequestAccessAsync().ok()?.join().ok()? != WiFiAccessStatus::Allowed {
        log::warn!("Wi-Fi access denied");
        return None;
    }
    WiFiAdapter::FindAllAdaptersAsync().ok()?.join().ok()?.into_iter().next()
}

/// Networks in range, the connected one first, then by signal. Scans.
pub fn scan() -> Vec<Network> {
    let Some(adapter) = adapter() else { return Vec::new() };
    if let Err(e) = adapter.ScanAsync().and_then(|op| op.join()) {
        log::warn!("Wi-Fi scan: {e}");
    }
    let current = adapter
        .NetworkAdapter()
        .and_then(|n| n.GetConnectedProfileAsync())
        .and_then(|op| op.join())
        .and_then(|p| p.ProfileName())
        .map(|n| n.to_string_lossy())
        .ok();
    let Ok(list) = adapter.NetworkReport().and_then(|r| r.AvailableNetworks()) else { return Vec::new() };
    let mut out: Vec<Network> = Vec::new();
    for n in list {
        let ssid = n.Ssid().map(|s| s.to_string_lossy()).unwrap_or_default();
        if ssid.trim().is_empty() {
            continue;
        }
        let bars = n.SignalBars().unwrap_or(0);
        let secured = n
            .SecuritySettings()
            .and_then(|s| s.NetworkAuthenticationType())
            .is_ok_and(|a| a != NetworkAuthenticationType::Open80211 && a != NetworkAuthenticationType::None);
        let connected = current.as_deref() == Some(ssid.as_str());
        match out.iter_mut().find(|o| o.ssid == ssid) {
            Some(o) => o.bars = o.bars.max(bars),
            None => out.push(Network { ssid, bars, secured, connected }),
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.bars.cmp(&a.bars)).then(a.ssid.cmp(&b.ssid)));
    out
}

/// Connects to `ssid` with the profile Windows has for it. False when
/// that did not work (a new network that needs a password, for one).
pub fn connect(ssid: &str) -> bool {
    join(ssid, None)
}

/// Joins `ssid` with a password typed in Lunar. The password goes straight
/// to Windows, which keeps it in the network's profile; Lunar stores nothing.
pub fn connect_with(ssid: &str, password: &str) -> bool {
    join(ssid, Some(password))
}

fn join(ssid: &str, password: Option<&str>) -> bool {
    let Some(adapter) = adapter() else { return false };
    let Ok(list) = adapter.NetworkReport().and_then(|r| r.AvailableNetworks()) else { return false };
    let Some(network) = list.into_iter().find(|n| n.Ssid().is_ok_and(|s| s.to_string_lossy() == ssid)) else {
        return false;
    };
    let op = match password {
        None => adapter.ConnectAsync(&network, WiFiReconnectionKind::Automatic),
        Some(p) => windows::Security::Credentials::PasswordCredential::new().and_then(|credential| {
            credential.SetPassword(&windows::core::HSTRING::from(p))?;
            adapter.ConnectWithPasswordCredentialAsync(&network, WiFiReconnectionKind::Automatic, &credential)
        }),
    };
    match op.and_then(|op| op.join()) {
        Ok(result) => {
            let status = result.ConnectionStatus();
            log::info!("Wi-Fi connect: {status:?}");
            status == Ok(WiFiConnectionStatus::Success)
        }
        Err(e) => {
            log::warn!("Wi-Fi connect: {e}");
            false
        }
    }
}

/// Disconnects from the Wi-Fi network.
pub fn disconnect() {
    if let Some(adapter) = adapter() {
        let _ = adapter.Disconnect();
    }
}

fn tethering() -> Option<NetworkOperatorTetheringManager> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let able = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile).ok()?;
    if able != TetheringCapability::Enabled {
        return None;
    }
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).ok()
}

/// Whether the mobile hotspot is on; `None` when this PC cannot share its
/// connection now (offline, no capable adapter, turned off by policy).
pub fn hotspot() -> Option<bool> {
    let manager = tethering()?;
    Some(manager.TetheringOperationalState().ok()? == TetheringOperationalState::On)
}

/// The mobile hotspot's network, password and the devices on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotspotInfo {
    pub ssid: String,
    pub passphrase: String,
    pub clients: u32,
}

/// Details of the mobile hotspot; `None` when this PC cannot share now.
pub fn hotspot_info() -> Option<HotspotInfo> {
    let manager = tethering()?;
    let config = manager.GetCurrentAccessPointConfiguration().ok()?;
    Some(HotspotInfo {
        ssid: config.Ssid().map(|s| s.to_string_lossy()).unwrap_or_default(),
        passphrase: config.Passphrase().map(|s| s.to_string_lossy()).unwrap_or_default(),
        clients: manager.ClientCount().unwrap_or(0),
    })
}

/// Turns the mobile hotspot on or off. Returns whether it worked.
pub fn set_hotspot(on: bool) -> bool {
    let Some(manager) = tethering() else { return false };
    let op = if on { manager.StartTetheringAsync() } else { manager.StopTetheringAsync() };
    match op.and_then(|op| op.join()).and_then(|r| r.Status()) {
        Ok(TetheringOperationStatus::Success) => true,
        Ok(status) => {
            log::warn!("mobile hotspot: {status:?}");
            false
        }
        Err(e) => {
            log::warn!("mobile hotspot: {e}");
            false
        }
    }
}

/// Paired Bluetooth devices (classic and Low Energy), connected first.
pub fn devices() -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    let find = |selector: windows::core::Result<HSTRING>| -> Vec<HSTRING> {
        selector
            .and_then(|s| DeviceInformation::FindAllAsyncAqsFilter(&s))
            .and_then(|op| op.join())
            .map(|list| list.into_iter().filter_map(|d| d.Id().ok()).collect())
            .unwrap_or_default()
    };
    for id in find(BluetoothDevice::GetDeviceSelectorFromPairingState(true)) {
        if let Ok(d) = BluetoothDevice::FromIdAsync(&id).and_then(|op| op.join()) {
            let name = d.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
            let connected = d.ConnectionStatus() == Ok(BluetoothConnectionStatus::Connected);
            push(&mut out, name, connected);
        }
    }
    for id in find(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)) {
        if let Ok(d) = BluetoothLEDevice::FromIdAsync(&id).and_then(|op| op.join()) {
            let name = d.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
            let connected = d.ConnectionStatus() == Ok(BluetoothConnectionStatus::Connected);
            push(&mut out, name, connected);
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    out
}

fn push(out: &mut Vec<Device>, name: String, connected: bool) {
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }
    match out.iter_mut().find(|d| d.name == name) {
        Some(d) => d.connected |= connected,
        None => out.push(Device { name, connected, battery: None }),
    }
}
