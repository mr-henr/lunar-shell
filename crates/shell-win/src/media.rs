//! What is playing: title, artist, artwork and playback state of the app that
//! Windows considers the current media session (Spotify, browsers, players).
//!
//! Everything runs on one background thread. The UI asks for actions with
//! [`MediaService::send`] and receives a `Box<Option<MediaInfo>>` in the
//! `lparam` of a posted message whenever something it shows changed.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapBounds, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Square artwork, premultiplied BGRA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    pub size: u32,
    pub bgra: Vec<u8>,
    /// Changes when the picture changes; lets the UI skip re-uploading it.
    pub key: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// App that plays, e.g. `Spotify.exe`, `Chrome` or a Store app id.
    pub app_id: String,
    /// Localized name of that app when Windows knows it ("Spotify",
    /// "Reprodutor Multimídia"); empty otherwise.
    pub app_display: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub artwork: Option<Artwork>,
}

impl MediaInfo {
    /// Readable name of the playing app.
    pub fn app_name(&self) -> String {
        if !self.app_display.is_empty() {
            return self.app_display.clone();
        }
        let id = self.app_id.rsplit(['\\', '!']).next().unwrap_or(&self.app_id);
        let id = id.split('_').next().unwrap_or(id);
        let id = id.strip_suffix(".exe").unwrap_or(id);
        id.rsplit('.').next().unwrap_or(id).to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Refresh,
    PlayPause,
    Next,
    Previous,
    Quit,
}

/// Artwork side in pixels, enough for a 96 px tile at 200% scaling.
const ARTWORK_PX: u32 = 192;

pub struct MediaService {
    tx: Sender<Command>,
}

impl MediaService {
    /// Starts watching. Results are posted to `hwnd` as `msg`.
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = channel();
        let events = tx.clone();
        let target = hwnd.0 as isize;
        let spawned = std::thread::Builder::new().name("lunar-media".into()).spawn(move || {
            if let Err(e) = run(rx, events, target, msg) {
                log::warn!("media watcher stopped: {e}");
            }
        });
        if let Err(e) = spawned {
            log::warn!("media watcher not started: {e}");
        }
        Self { tx }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

impl Drop for MediaService {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
    }
}

struct Watched {
    session: Session,
    app_id: String,
    props_token: i64,
    playback_token: i64,
}

impl Watched {
    fn stop(self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.props_token);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback_token);
    }
}

fn run(rx: Receiver<Command>, tx: Sender<Command>, hwnd: isize, msg: u32) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let manager = Manager::RequestAsync()?.join()?;
    let refresh = tx.clone();
    let session_token = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = refresh.send(Command::Refresh);
        Ok(())
    }))?;

    let mut names: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut watched: Option<Watched> = None;
    let mut last: Option<MediaInfo> = None;
    let mut queue: VecDeque<Command> = VecDeque::from([Command::Refresh]);
    loop {
        let command = match queue.pop_front() {
            Some(c) => c,
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            },
        };
        match command {
            Command::Quit => break,
            Command::Refresh => {
                // Players fire several events per track change: settle, then
                // read once.
                std::thread::sleep(Duration::from_millis(40));
                while let Ok(c) = rx.try_recv() {
                    if c != Command::Refresh {
                        queue.push_back(c);
                    }
                }
                let current = manager.GetCurrentSession().ok();
                let current_id =
                    current.as_ref().and_then(|s| s.SourceAppUserModelId().ok()).map(|h| h.to_string_lossy());
                if watched.as_ref().map(|w| &w.app_id) != current_id.as_ref() {
                    if let Some(old) = watched.take() {
                        old.stop();
                    }
                    if let (Some(session), Some(app_id)) = (current.clone(), current_id) {
                        watched = watch(session, app_id, &tx);
                    }
                }
                let mut info = current.as_ref().and_then(|s| read(s, last.as_ref()));
                if let Some(i) = info.as_mut() {
                    i.app_display = names
                        .entry(i.app_id.clone())
                        .or_insert_with(|| crate::apps::display_name(&i.app_id).unwrap_or_default())
                        .clone();
                }
                if info != last {
                    last = info.clone();
                    post(hwnd, msg, info);
                }
            }
            Command::PlayPause | Command::Next | Command::Previous => {
                let Some(w) = watched.as_ref() else { continue };
                let op = match command {
                    Command::PlayPause => w.session.TryTogglePlayPauseAsync(),
                    Command::Next => w.session.TrySkipNextAsync(),
                    _ => w.session.TrySkipPreviousAsync(),
                };
                if let Err(e) = op.and_then(|o| o.join()) {
                    log::debug!("media command {command:?} failed: {e}");
                }
            }
        }
    }
    if let Some(w) = watched.take() {
        w.stop();
    }
    let _ = manager.RemoveCurrentSessionChanged(session_token);
    Ok(())
}

fn watch(session: Session, app_id: String, tx: &Sender<Command>) -> Option<Watched> {
    let a = tx.clone();
    let props_token = session
        .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = a.send(Command::Refresh);
            Ok(())
        }))
        .ok()?;
    let b = tx.clone();
    let playback_token = session
        .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = b.send(Command::Refresh);
            Ok(())
        }))
        .ok()?;
    Some(Watched { session, app_id, props_token, playback_token })
}

fn read(session: &Session, previous: Option<&MediaInfo>) -> Option<MediaInfo> {
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let playback = session.GetPlaybackInfo().ok()?;
    let controls = playback.Controls().ok()?;
    let mut info = MediaInfo {
        title: props.Title().map(|s| s.to_string_lossy()).unwrap_or_default(),
        artist: props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default(),
        album: props.AlbumTitle().map(|s| s.to_string_lossy()).unwrap_or_default(),
        app_id: session.SourceAppUserModelId().map(|s| s.to_string_lossy()).unwrap_or_default(),
        app_display: String::new(),
        playing: playback.PlaybackStatus().ok() == Some(Status::Playing),
        can_play_pause: controls.IsPlayPauseToggleEnabled().unwrap_or(false),
        can_previous: controls.IsPreviousEnabled().unwrap_or(false),
        can_next: controls.IsNextEnabled().unwrap_or(false),
        artwork: None,
    };
    if info.title.is_empty() && info.artist.is_empty() {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&info.title, &info.artist, &info.album, &info.app_id).hash(&mut hasher);
    let key = hasher.finish();
    info.artwork = match previous.and_then(|p| p.artwork.as_ref()) {
        Some(art) if art.key == key => Some(art.clone()),
        _ => props.Thumbnail().ok().and_then(|t| decode(&t, ARTWORK_PX, key)),
    };
    Some(info)
}

/// Decodes the thumbnail and crops it to a centered square of `size` pixels.
pub(crate) fn decode(reference: &IRandomAccessStreamReference, size: u32, key: u64) -> Option<Artwork> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (decoder.OrientedPixelWidth().ok()?, decoder.OrientedPixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let scale = size as f32 / w.min(h) as f32;
    let (sw, sh) = (((w as f32 * scale).round() as u32).max(size), ((h as f32 * scale).round() as u32).max(size));
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    transform.SetBounds(BitmapBounds { X: (sw - size) / 2, Y: (sh - size) / 2, Width: size, Height: size }).ok()?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?;
    let bgra = data.DetachPixelData().ok()?.to_vec();
    (bgra.len() == (size * size * 4) as usize).then_some(Artwork { size, bgra, key })
}

fn post(hwnd: isize, msg: u32, info: Option<MediaInfo>) {
    let raw = Box::into_raw(Box::new(info));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: not queued, so still owned here.
        drop(unsafe { Box::from_raw(raw) });
    }
}
