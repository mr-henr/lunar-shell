//! Finds Bluetooth devices ready to pair and pairs them, the way Settings >
//! Bluetooth & devices does. The search runs only while a [`Search`] lives;
//! Windows' events fill a list the UI reads when it draws. Nothing here
//! blocks the caller.

use lunar_core::bluetooth::same_device;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::core::{Result, HSTRING};
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{
    DeviceInformation, DevicePairingKinds, DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceWatcher,
};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// How long a code waits for the person's answer.
const ANSWER: Duration = Duration::from_secs(60);

/// A device in range that is not paired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nearby {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
struct Found {
    /// In the order they were found, so rows do not move as more arrive.
    devices: Vec<DeviceInformation>,
    /// Watchers still in their first pass.
    pending: usize,
}

/// A poisoned lock only means another callback panicked; the data is whole.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A search for devices in pairing mode; it ends when dropped.
pub struct Search {
    found: Arc<Mutex<Found>>,
    /// Closes with the search, which ends its thread and the watchers.
    _alive: Sender<()>,
}

impl Search {
    pub fn start() -> Self {
        let found = Arc::new(Mutex::new(Found { devices: Vec::new(), pending: 1 }));
        let (alive, ended) = channel::<()>();
        let shared = found.clone();
        let spawned = std::thread::Builder::new().name("lunar-pairing-search".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let selectors = [
                BluetoothDevice::GetDeviceSelectorFromPairingState(false),
                BluetoothLEDevice::GetDeviceSelectorFromPairingState(false),
            ];
            let mut watchers = Vec::new();
            for selector in selectors {
                match selector.and_then(|s| watch(&s, &shared)) {
                    Ok(w) => watchers.push(w),
                    Err(e) => log::warn!("bluetooth search: {e}"),
                }
            }
            lock(&shared).pending -= 1;
            // Nothing is ever sent: this returns when the search is dropped.
            let _ = ended.recv();
            for w in watchers {
                let _ = w.Stop();
            }
        });
        if let Err(e) = spawned {
            log::warn!("bluetooth search not started: {e}");
            lock(&found).pending = 0;
        }
        Self { found, _alive: alive }
    }

    /// Devices found so far that say their name; one with both radios
    /// counts once.
    pub fn nearby(&self) -> Vec<Nearby> {
        let mut out: Vec<Nearby> = Vec::new();
        for info in &lock(&self.found).devices {
            let (Ok(id), Ok(name)) = (info.Id(), info.Name()) else { continue };
            let device = Nearby { id: id.to_string_lossy(), name: name.to_string_lossy().trim().to_string() };
            let known = |o: &Nearby| same_device((&o.name, &o.id), (&device.name, &device.id));
            if !device.name.is_empty() && !out.iter().any(known) {
                out.push(device);
            }
        }
        out
    }

    /// Windows finished its first pass over the devices in range.
    pub fn done(&self) -> bool {
        lock(&self.found).pending == 0
    }

    /// Ends the search and pairs with the device `id`. `msg` is posted to
    /// `hwnd` at each new [`Step`].
    pub fn pair(self, id: &str, hwnd: HWND, msg: u32) -> Option<Pairing> {
        let info = lock(&self.found).devices.iter().find(|d| has_id(d, id)).cloned()?;
        drop(self);
        Some(Pairing::start(info, hwnd, msg))
    }
}

fn has_id(info: &DeviceInformation, id: &str) -> bool {
    info.Id().is_ok_and(|i| i.to_string_lossy() == id)
}

fn watch(selector: &HSTRING, found: &Arc<Mutex<Found>>) -> Result<DeviceWatcher> {
    let watcher = DeviceInformation::CreateWatcherAqsFilter(selector)?;
    let list = found.clone();
    watcher.Added(&TypedEventHandler::new(move |_, info: windows::core::Ref<DeviceInformation>| {
        if let Some(info) = info.as_ref() {
            lock(&list).devices.push(info.clone());
        }
        Ok(())
    }))?;
    let list = found.clone();
    watcher.Updated(&TypedEventHandler::new(
        move |_, update: windows::core::Ref<windows::Devices::Enumeration::DeviceInformationUpdate>| {
            if let Some(update) = update.as_ref() {
                let id = update.Id()?.to_string_lossy();
                if let Some(info) = lock(&list).devices.iter().find(|d| has_id(d, &id)) {
                    // A name often arrives after the device itself.
                    info.Update(update)?;
                }
            }
            Ok(())
        },
    ))?;
    let list = found.clone();
    watcher.Removed(&TypedEventHandler::new(
        move |_, update: windows::core::Ref<windows::Devices::Enumeration::DeviceInformationUpdate>| {
            if let Some(update) = update.as_ref() {
                let id = update.Id()?.to_string_lossy();
                lock(&list).devices.retain(|d| !has_id(d, &id));
            }
            Ok(())
        },
    ))?;
    let list = found.clone();
    watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
        let mut found = lock(&list);
        found.pending = found.pending.saturating_sub(1);
        Ok(())
    }))?;
    lock(found).pending += 1;
    if let Err(e) = watcher.Start() {
        lock(found).pending -= 1;
        return Err(e);
    }
    Ok(watcher)
}

/// Why a device was not paired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// It left pairing mode or went out of range.
    NotReady,
    /// The code was refused, on the PC or on the device.
    Refused,
    /// It wants a code typed on the PC (older devices): Windows does that.
    NeedsWindows,
    Other,
}

/// Where a pairing stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Working,
    /// The device shows a code too: the person says whether they match.
    Confirm(String),
    /// A code to type on the device (keyboards).
    Show(String),
    Done,
    Failed(Failure),
}

/// A device being paired. Dropping it refuses a code still unanswered.
pub struct Pairing {
    pub name: String,
    step: Arc<Mutex<Step>>,
    answer: Sender<bool>,
}

impl Pairing {
    fn start(info: DeviceInformation, hwnd: HWND, msg: u32) -> Self {
        let name = info.Name().map(|n| n.to_string_lossy().trim().to_string()).unwrap_or_default();
        let step = Arc::new(Mutex::new(Step::Working));
        let (answer, answers) = channel();
        let shared = step.clone();
        let target = hwnd.0 as isize;
        let spawned = std::thread::Builder::new().name("lunar-pairing".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let set = Arc::new(move |s: Step| {
                *lock(&shared) = s;
                unsafe {
                    let _ = PostMessageW(Some(HWND(target as *mut _)), msg, WPARAM(0), LPARAM(0));
                }
            });
            let handler = set.clone();
            let end = match pair(&info, answers, move |s| handler(s)) {
                Ok(end) => end,
                Err(e) => {
                    log::warn!("bluetooth pairing: {e}");
                    Step::Failed(Failure::Other)
                }
            };
            log::info!("bluetooth pairing: {end:?}");
            set(end);
        });
        if let Err(e) = spawned {
            log::warn!("bluetooth pairing not started: {e}");
            *lock(&step) = Step::Failed(Failure::Other);
        }
        Self { name, step, answer }
    }

    pub fn step(&self) -> Step {
        lock(&self.step).clone()
    }

    /// The person's answer to [`Step::Confirm`].
    pub fn answer(&self, same: bool) {
        *lock(&self.step) = Step::Working;
        let _ = self.answer.send(same);
    }
}

fn pair(info: &DeviceInformation, answers: Receiver<bool>, set: impl Fn(Step) + Send + Sync + 'static) -> Result<Step> {
    let custom = info.Pairing()?.Custom()?;
    let answers = Mutex::new(answers);
    let token = custom.PairingRequested(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<DevicePairingRequestedEventArgs>| {
            let Some(args) = args.as_ref() else { return Ok(()) };
            // Returning without accepting refuses the device.
            match args.PairingKind()? {
                // The person already picked this device in Lunar.
                DevicePairingKinds::ConfirmOnly => args.Accept()?,
                DevicePairingKinds::DisplayPin => {
                    set(Step::Show(args.Pin()?.to_string_lossy()));
                    args.Accept()?;
                }
                DevicePairingKinds::ConfirmPinMatch => {
                    let deferral = args.GetDeferral()?;
                    set(Step::Confirm(args.Pin()?.to_string_lossy()));
                    let same = lock(&answers).recv_timeout(ANSWER).unwrap_or(false);
                    let accepted = if same { args.Accept() } else { Ok(()) };
                    deferral.Complete()?;
                    accepted?;
                }
                other => log::info!("bluetooth pairing: kind {} is left to Windows", other.0),
            }
            Ok(())
        },
    ))?;
    let kinds = DevicePairingKinds::ConfirmOnly | DevicePairingKinds::DisplayPin | DevicePairingKinds::ConfirmPinMatch;
    let result = custom.PairAsync(kinds).and_then(|op| op.join()).and_then(|r| r.Status());
    let _ = custom.RemovePairingRequested(token);
    let status = result?;
    log::info!("bluetooth pairing: status {}", status.0);
    Ok(match status {
        DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => Step::Done,
        DevicePairingResultStatus::NotReadyToPair | DevicePairingResultStatus::ConnectionRejected => {
            Step::Failed(Failure::NotReady)
        }
        DevicePairingResultStatus::PairingCanceled
        | DevicePairingResultStatus::RejectedByHandler
        | DevicePairingResultStatus::AuthenticationTimeout
        | DevicePairingResultStatus::AuthenticationFailure => Step::Failed(Failure::Refused),
        DevicePairingResultStatus::RequiredHandlerNotRegistered => Step::Failed(Failure::NeedsWindows),
        _ => Step::Failed(Failure::Other),
    })
}

/// Removes a paired device: every id of it. Blocks; call it on a worker.
pub fn unpair(ids: &[String]) -> bool {
    use windows::Devices::Enumeration::DeviceUnpairingResultStatus as Status;
    let one = |id: &String| -> Result<bool> {
        let status =
            DeviceInformation::CreateFromIdAsync(&HSTRING::from(id))?.join()?.Pairing()?.UnpairAsync()?.join()?;
        let status = status.Status()?;
        log::info!("bluetooth unpair: status {}", status.0);
        Ok(matches!(status, Status::Unpaired | Status::AlreadyUnpaired))
    };
    // Every id is tried, even after one that fails.
    ids.iter()
        .map(|id| one(id).inspect_err(|e| log::warn!("bluetooth unpair: {e}")).unwrap_or(false))
        .fold(true, |a, b| a & b)
}
