//! Toast notifications from every app, read with `UserNotificationListener`.
//!
//! Current Windows 11 builds grant access to unpackaged desktop apps after
//! the user's consent. Where they do not, Lunar can get package identity from
//! a sparse package (see `packaging/`); without either, the service reports
//! [`Access::Unavailable`] once and stops.
//!
//! The listener's change event is not delivered to every desktop process,
//! so the service polls the notification list while access is granted; a
//! poll is a cheap in-process call.

use crate::activation::{self, Origin};
use crate::media::{decode, Artwork};
use lunar_core::badges::AppCount;
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::{h, Interface};
use windows::Foundation::Size;
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{NotificationKinds, UserNotification};

const POLL: Duration = Duration::from_millis(1500);
const ICON_PX: u32 = 64;
const ORIGINS_KEPT: usize = 32;
const REMOVE_AFTER_CLICK: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    /// The user turned notification access off for Lunar.
    Denied,
    /// Lunar runs without package identity.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: u32,
    pub app_name: String,
    /// AppUserModelID of the sender, to open it.
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub icon: Option<Artwork>,
    /// Lunar's own notices only: a file to show in Explorer when clicked.
    pub reveal: Option<String>,
    /// When it arrived (Windows `DateTime` ticks; 0 when unknown).
    pub created: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Access(Access),
    Arrived(Toast),
    /// Ids of notifications that are no longer in the action center.
    Removed(Vec<u32>),
    /// Notifications in the action center per app, sent when they change.
    Counts(Vec<AppCount>),
    /// Every notification in the action center, newest first, after a
    /// [`Command::List`] (no icons, to answer at once).
    All(Vec<Toast>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Dismiss(u32),
    /// Do what a click on Windows' own banner does, then remove it.
    Open {
        id: u32,
        app_id: String,
        title: String,
    },
    List,
    ClearAll,
    Quit,
}

pub struct NotificationService {
    tx: Sender<Command>,
}

impl NotificationService {
    /// Starts listening. Each [`Event`] is posted to `hwnd` as `msg` with a
    /// `Box<Event>` in `lparam`.
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = channel();
        let target = hwnd.0 as isize;
        let started = now_ticks();
        let spawned =
            std::thread::Builder::new().name("lunar-notifications".into()).spawn(move || run(rx, target, msg, started));
        if let Err(e) = spawned {
            log::warn!("notification service not started: {e}");
        }
        Self { tx }
    }

    /// Removes a notification from the action center.
    pub fn dismiss(&self, id: u32) {
        let _ = self.tx.send(Command::Dismiss(id));
    }

    /// Goes where the notification leads (the tab, the conversation, the
    /// page), as a click on Windows' own banner does, and removes it.
    pub fn open(&self, toast: &Toast) {
        let _ = self.tx.send(Command::Open { id: toast.id, app_id: toast.app_id.clone(), title: toast.title.clone() });
    }

    /// Asks for every notification in the action center ([`Event::All`]).
    pub fn list(&self) {
        let _ = self.tx.send(Command::List);
    }

    /// Removes every notification from the action center.
    pub fn clear_all(&self) {
        let _ = self.tx.send(Command::ClearAll);
    }
}

impl Drop for NotificationService {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
    }
}

fn run(rx: Receiver<Command>, hwnd: isize, msg: u32, started: i64) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => {
            log::info!("notifications unavailable (no package identity?): {e}");
            post(hwnd, msg, Event::Access(Access::Unavailable));
            return;
        }
    };
    let status = listener.RequestAccessAsync().and_then(|op| op.join());
    let access = match status {
        Ok(UserNotificationListenerAccessStatus::Allowed) => Access::Allowed,
        Ok(_) => Access::Denied,
        Err(e) => {
            log::info!("notification access failed: {e}");
            Access::Unavailable
        }
    };
    post(hwnd, msg, Event::Access(access));
    if access != Access::Allowed {
        return;
    }

    // Notifications created before Lunar started are not announced. The
    // cut-off is the start time, not the first listing: asking for access
    // can take seconds, and a toast arriving meanwhile must still show.
    let mut known: HashSet<u32> = list(&listener)
        .iter()
        .filter(|n| n.CreationTime().is_ok_and(|t| t.universal_time < started))
        .filter_map(|n| n.Id().ok())
        .collect();
    let mut counts: Vec<AppCount> = Vec::new();
    // Where the latest arrivals lead: Windows can take a notification back
    // while the island still shows it.
    let mut origins: VecDeque<(u32, Origin)> = VecDeque::new();
    loop {
        let current = list(&listener);
        let now = count(&current);
        if now != counts {
            post(hwnd, msg, Event::Counts(now.clone()));
            counts = now;
        }
        match rx.recv_timeout(POLL) {
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Command::Dismiss(id)) => {
                let _ = listener.RemoveNotification(id);
            }
            Ok(Command::Open { id, app_id, title }) => {
                let origin = activation::origin_of(id, &app_id, &title)
                    .or_else(|| origins.iter().find(|(known, _)| *known == id).map(|(_, o)| o.clone()));
                open(id, app_id, origin);
            }
            Ok(Command::List) => {
                let mut all: Vec<Toast> =
                    list(&listener).iter().filter_map(|n| n.Id().ok().and_then(|id| read(n, id, false))).collect();
                all.sort_by_key(|t| std::cmp::Reverse(t.created));
                post(hwnd, msg, Event::All(all));
            }
            Ok(Command::ClearAll) => {
                // ClearNotifications can succeed and leave everything in
                // place, so "Clear all" came back with every notification:
                // each one is removed on its own, as the × does.
                if let Err(e) = listener.ClearNotifications() {
                    log::info!("notifications: clear all refused ({:#010x}); removing one by one", e.code().0);
                }
                let left = list(&listener);
                let mut failed = 0;
                for n in &left {
                    if let Ok(id) = n.Id() {
                        if listener.RemoveNotification(id).is_err() {
                            failed += 1;
                        }
                    }
                }
                log::info!(
                    "notifications: cleared ({} left after clear all, {failed} could not be removed)",
                    left.len()
                );
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let current = list(&listener);
        let ids: HashSet<u32> = current.iter().filter_map(|n| n.Id().ok()).collect();
        for n in &current {
            let Ok(id) = n.Id() else { continue };
            if !known.contains(&id) {
                if let Some(toast) = read(n, id, true) {
                    if let Some(origin) = activation::origin_of(id, &toast.app_id, &toast.title) {
                        origins.push_back((id, origin));
                        if origins.len() > ORIGINS_KEPT {
                            origins.pop_front();
                        }
                    }
                    post(hwnd, msg, Event::Arrived(toast));
                }
            }
        }
        let removed: Vec<u32> = known.difference(&ids).copied().collect();
        if !removed.is_empty() {
            post(hwnd, msg, Event::Removed(removed));
        }
        known = ids;
    }
}

/// Answers a click on a thread of its own, since the app may take a while to
/// reply, and then removes the notification.
fn open(id: u32, app_id: String, origin: Option<Origin>) {
    let spawned = std::thread::Builder::new().name("lunar-notification-click".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        activation::open(&app_id, origin.as_ref());
        // Browsers take a notification that is gone for one that was closed
        // and forget its click, so it goes only once the app had time.
        std::thread::sleep(REMOVE_AFTER_CLICK);
        if let Ok(listener) = UserNotificationListener::Current() {
            let _ = listener.RemoveNotification(id);
        }
    });
    if let Err(e) = spawned {
        log::warn!("notification click not answered: {e}");
    }
}

/// Notifications per app, in a stable order.
fn count(list: &[UserNotification]) -> Vec<AppCount> {
    let mut out: Vec<AppCount> = Vec::new();
    for n in list {
        let Ok(info) = n.AppInfo() else { continue };
        let app_id = info.AppUserModelId().map(|s| s.to_string_lossy()).unwrap_or_default();
        match out.iter_mut().find(|c| c.app_id == app_id) {
            Some(c) => c.count += 1,
            None => {
                let name =
                    info.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string_lossy()).unwrap_or_default();
                out.push(AppCount { name, app_id, count: 1 });
            }
        }
    }
    out.sort_by(|a, b| a.app_id.cmp(&b.app_id));
    out
}

/// Current time as a Windows `DateTime` (100 ns ticks since 1601).
pub fn now_ticks() -> i64 {
    const UNIX_TO_1601: i64 = 116_444_736_000_000_000;
    let since_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    UNIX_TO_1601 + (since_unix.as_nanos() / 100) as i64
}

fn list(listener: &UserNotificationListener) -> Vec<UserNotification> {
    listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .and_then(|op| op.join())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn read(n: &UserNotification, id: u32, icons: bool) -> Option<Toast> {
    let info = n.AppInfo().ok()?;
    let display = info.DisplayInfo().ok();
    let app_name = display.as_ref().and_then(|d| d.DisplayName().ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
    let app_id = info.AppUserModelId().map(|s| s.to_string_lossy()).unwrap_or_default();
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(h!("ToastGeneric")).ok()?;
    let texts: Vec<String> = binding
        .GetTextElements()
        .ok()?
        .into_iter()
        .filter_map(|t| t.Text().ok().map(|s| s.to_string_lossy()))
        .filter(|s| !s.trim().is_empty())
        .collect();
    let title = texts.first().cloned().unwrap_or_else(|| app_name.clone());
    let body = texts.iter().skip(1).cloned().collect::<Vec<_>>().join("\n");
    let created = n.CreationTime().map(|t| t.universal_time).unwrap_or(0);
    let icon = display
        .filter(|_| icons)
        .and_then(|d| d.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok())
        .and_then(|r| r.cast::<IRandomAccessStreamReference>().ok())
        .and_then(|r| decode(&r, ICON_PX, u64::from(id)));
    Some(Toast { id, app_name, app_id, title, body, icon, reveal: None, created })
}

fn post(hwnd: isize, msg: u32, event: Event) {
    let raw = Box::into_raw(Box::new(event));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: not queued, so still owned here.
        drop(unsafe { Box::from_raw(raw) });
    }
}
