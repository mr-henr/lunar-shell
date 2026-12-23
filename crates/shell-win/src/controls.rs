//! Background service for the control center: radios, network and
//! brightness. Their APIs block for tens of milliseconds, so they run on one
//! worker thread; the UI sends [`Request`]s and receives a
//! `Box<ControlsState>` in the `lparam` of a posted message.

use crate::{brightness, networks, radios};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub use crate::radios::Kind as RadioKind;
pub use crate::radios::{Link, LinkKind, Reach};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlsState {
    /// `None` when the device has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Windows' privacy settings keep Lunar from the radios.
    pub radios_denied: bool,
    /// Wi-Fi networks in range, from the last scan.
    pub networks: Vec<networks::Network>,
    /// Mobile hotspot on or off; `None` when the PC cannot share now.
    pub hotspot: Option<bool>,
    /// The hotspot's network name, password and devices on it.
    pub hotspot_info: Option<networks::HotspotInfo>,
    /// Paired Bluetooth devices.
    pub devices: Vec<networks::Device>,
    /// A Bluetooth device Windows did not remove.
    pub not_removed: Option<String>,
    /// A Wi-Fi network that could not be joined: the UI asks for its
    /// password (or hands it to Windows' own list).
    pub failed: Option<String>,
    /// That failure followed a typed password: it was likely wrong.
    pub failed_password: bool,
    /// The connections: which one carries the internet, cable, VPN.
    pub link: radios::Link,
    /// Percent; `None` when no screen can be controlled.
    pub brightness: Option<u32>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Request {
    Refresh,
    /// A connection came, went or changed: read the network only.
    Network,
    /// Look for Wi-Fi networks, the hotspot and Bluetooth devices.
    Scan,
    Connect(String),
    /// Join a network with a password typed in Lunar (never logged).
    ConnectWith(String, String),
    Disconnect,
    /// Remove (unpair) a Bluetooth device: its name and Windows' ids.
    Unpair(String, Vec<String>),
    SetHotspot(bool),
    SetRadio(RadioKind, bool),
    /// Airplane mode: every radio off (true) or Wi-Fi back on (false).
    SetAirplane(bool),
    SetBrightness(u32),
    Quit,
}

pub struct ControlsService {
    tx: Sender<Request>,
    /// Windows tells of network changes here, so the bar follows a cable
    /// pulled out without polling.
    watch: Option<i64>,
}

impl ControlsService {
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = channel();
        let target = hwnd.0 as isize;
        let spawned = std::thread::Builder::new().name("lunar-controls".into()).spawn(move || run(rx, target, msg));
        if let Err(e) = spawned {
            log::warn!("controls service not started: {e}");
        }
        let on_change = std::sync::Mutex::new(tx.clone());
        let watch = radios::watch(move || {
            if let Ok(tx) = on_change.lock() {
                let _ = tx.send(Request::Network);
            }
        });
        let _ = tx.send(Request::Network);
        Self { tx, watch }
    }

    pub fn send(&self, request: Request) {
        let _ = self.tx.send(request);
    }
}

impl std::fmt::Debug for Request {
    /// Leaves a typed password out of any log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Request::ConnectWith(ssid, _) => write!(f, "ConnectWith({ssid:?}, <password>)"),
            Request::Refresh => write!(f, "Refresh"),
            Request::Network => write!(f, "Network"),
            Request::Scan => write!(f, "Scan"),
            Request::Connect(ssid) => write!(f, "Connect({ssid:?})"),
            Request::Disconnect => write!(f, "Disconnect"),
            Request::Unpair(name, _) => write!(f, "Unpair({name:?})"),
            Request::SetHotspot(on) => write!(f, "SetHotspot({on})"),
            Request::SetRadio(kind, on) => write!(f, "SetRadio({kind:?}, {on})"),
            Request::SetAirplane(on) => write!(f, "SetAirplane({on})"),
            Request::SetBrightness(p) => write!(f, "SetBrightness({p})"),
            Request::Quit => write!(f, "Quit"),
        }
    }
}

impl Drop for ControlsService {
    fn drop(&mut self) {
        if let Some(token) = self.watch.take() {
            radios::unwatch(token);
        }
        let _ = self.tx.send(Request::Quit);
    }
}

/// Wait before asking again a screen that did not answer.
const BRIGHTNESS_RETRY: std::time::Duration = std::time::Duration::from_millis(200);

fn run(rx: Receiver<Request>, hwnd: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut state = ControlsState::default();
    // Whether a brightness was found, as last written to the log.
    let mut logged_brightness = None;
    while let Ok(first) = rx.recv() {
        // Coalesce: a slider drag sends many values; only the last matters.
        let mut refresh = false;
        let mut set_brightness = None;
        let mut set_radio: Vec<(RadioKind, bool)> = Vec::new();
        let mut scan = false;
        let mut network = false;
        state.failed = None;
        state.failed_password = false;
        state.not_removed = None;
        for request in std::iter::once(first).chain(rx.try_iter()) {
            match request {
                Request::Quit => return,
                Request::Refresh => refresh = true,
                Request::Network => network = true,
                Request::Scan => scan = true,
                Request::Connect(ssid) => {
                    if !networks::connect(&ssid) {
                        state.failed = Some(ssid);
                        state.failed_password = false;
                    }
                    refresh = true;
                    scan = true;
                }
                Request::ConnectWith(ssid, mut password) => {
                    let joined = networks::connect_with(&ssid, &password);
                    // Overwrite the typed password before it is dropped.
                    password.clear();
                    password.shrink_to_fit();
                    if !joined {
                        state.failed = Some(ssid);
                        state.failed_password = true;
                    }
                    refresh = true;
                    scan = true;
                }
                Request::Disconnect => {
                    networks::disconnect();
                    refresh = true;
                    scan = true;
                }
                Request::Unpair(name, ids) => {
                    if !crate::pairing::unpair(&ids) {
                        state.not_removed = Some(name);
                    }
                    scan = true;
                }
                Request::SetHotspot(on) => {
                    networks::set_hotspot(on);
                    scan = true;
                }
                Request::SetBrightness(p) => set_brightness = Some(p),
                Request::SetAirplane(on) => {
                    set_radio.retain(|_| false);
                    set_radio.push((RadioKind::WiFi, !on));
                    if on {
                        set_radio.push((RadioKind::Bluetooth, false));
                    }
                }
                Request::SetRadio(kind, on) => {
                    set_radio.retain(|(k, _)| *k != kind);
                    set_radio.push((kind, on));
                }
            }
        }
        for (kind, on) in &set_radio {
            radios::set(*kind, *on);
        }
        if let Some(p) = set_brightness {
            if brightness::set(p) {
                state.brightness = Some(p);
            }
        }
        if refresh || !set_radio.is_empty() {
            state.wifi = radios::state(RadioKind::WiFi);
            state.bluetooth = radios::state(RadioKind::Bluetooth);
            state.radios_denied = radios::denied();
        }
        if refresh || network || !set_radio.is_empty() {
            let link = radios::link();
            let only_network =
                !refresh && set_radio.is_empty() && set_brightness.is_none() && !scan && state.failed.is_none();
            if only_network && link == state.link {
                continue;
            }
            state.link = link;
        }
        if refresh {
            let had = state.brightness.is_some();
            state.brightness = brightness::get().or_else(|| {
                // DDC/CI misses an answer now and then: a screen that had
                // one is asked again before its brightness is given up.
                had.then(|| std::thread::sleep(BRIGHTNESS_RETRY)).and_then(|()| brightness::get())
            });
            if logged_brightness != Some(state.brightness.is_some()) {
                logged_brightness = Some(state.brightness.is_some());
                match state.brightness {
                    Some(p) => log::info!("brightness {p}%"),
                    None => log::info!("no screen reports its brightness"),
                }
            }
        }
        if scan {
            // The quick state first, so the panel does not wait for the scan.
            let failed = state.failed.take();
            let not_removed = state.not_removed.take();
            post(hwnd, msg, state.clone());
            state.failed = failed;
            state.not_removed = not_removed;
            state.networks = if state.wifi == Some(true) { networks::scan() } else { Vec::new() };
            state.hotspot = networks::hotspot();
            state.hotspot_info = if state.hotspot.is_some() { networks::hotspot_info() } else { None };
            state.devices = if state.bluetooth.is_some() { networks::devices() } else { Vec::new() };
            if !state.devices.is_empty() {
                let batteries = crate::bluetooth::batteries();
                for d in &mut state.devices {
                    // Windows names the battery after the profile ("M10 Hands-Free AG").
                    d.battery = batteries
                        .iter()
                        .find(|b| b.name == d.name || b.name.starts_with(&format!("{} ", d.name)))
                        .map(|b| b.percent);
                }
            }
        }
        post(hwnd, msg, state.clone());
    }
}

fn post(hwnd: isize, msg: u32, state: ControlsState) {
    let raw = Box::into_raw(Box::new(state));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: not queued, so still owned here.
        drop(unsafe { Box::from_raw(raw) });
    }
}
