//! What is playing: title, artist, artwork and playback state of the app that
//! Windows considers the current media session (Spotify, browsers, players).
//!
//! Everything runs on one background thread. The UI asks for actions with
//! [`MediaService::send`] and receives a `Box<Option<MediaInfo>>` in the
//! `lparam` of a posted message whenever something it shows changed.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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

/// Artwork, premultiplied BGRA: square for music, 16:9 for a video
/// thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    /// Width in pixels.
    pub size: u32,
    pub height: u32,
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
    /// Playback position when read, in milliseconds (0 when unknown).
    pub position_ms: u64,
    /// Track length in milliseconds, 0 when the player does not say.
    pub duration_ms: u64,
    /// When `position_ms` was read.
    pub read_at: Option<Instant>,
}

impl MediaInfo {
    /// The position now, moving on from the last reading while playing.
    pub fn position_now(&self) -> u64 {
        let moved = match (self.playing, self.read_at) {
            (true, Some(at)) => at.elapsed().as_millis() as u64,
            _ => 0,
        };
        let pos = self.position_ms + moved;
        if self.duration_ms > 0 {
            pos.min(self.duration_ms)
        } else {
            pos
        }
    }

    /// The artwork is a wide video thumbnail.
    pub fn is_video(&self) -> bool {
        self.artwork.as_ref().is_some_and(|a| a.size > a.height)
    }

    /// Readable name of the playing app.
    pub fn app_name(&self) -> String {
        if !self.app_display.is_empty() {
            return self.app_display.clone();
        }
        self.short_id()
    }

    /// The app's id without its path, package and extension.
    fn short_id(&self) -> String {
        let id = self.app_id.rsplit(['\\', '!']).next().unwrap_or(&self.app_id);
        let id = id.split('_').next().unwrap_or(id);
        let id = id.strip_suffix(".exe").unwrap_or(id);
        id.rsplit('.').next().unwrap_or(id).to_string()
    }
}

/// The app's name: as the Start menu shows it, else as its program
/// describes itself (a browser opened with a profile of its own gives only
/// "msedge"). Needs COM.
fn name_of(app_id: &str, short: &str) -> Option<String> {
    let named = crate::apps::display_name(app_id).filter(|n| !n.eq_ignore_ascii_case(short));
    named.or_else(|| {
        let exe = crate::apps::registered_path(&format!("{short}.exe")).or_else(|| {
            crate::windows_list::enumerate().into_iter().map(|w| w.exe_path).find(|path| {
                std::path::Path::new(path).file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case(short))
            })
        })?;
        crate::apps::exe_description(&exe)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Refresh,
    PlayPause,
    Next,
    Previous,
    /// Jump to a position, in milliseconds.
    Seek(u64),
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
    timeline_token: i64,
}

impl Watched {
    fn stop(self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.props_token);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback_token);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.timeline_token);
    }
}

/// Windows' media service, once it is up. Right after sign-in it may not
/// be registered yet ("Class not registered"): try again for a few
/// minutes, at growing intervals. `None` when Lunar quits meanwhile.
fn manager_when_ready(rx: &Receiver<Command>) -> windows::core::Result<Option<Manager>> {
    let mut wait = Duration::from_secs(2);
    let give_up = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        match Manager::RequestAsync().and_then(|op| op.join()) {
            Ok(manager) => return Ok(Some(manager)),
            Err(e) if std::time::Instant::now() < give_up => {
                log::info!("media service not ready ({e}); trying again in {} s", wait.as_secs());
                match rx.recv_timeout(wait) {
                    Ok(Command::Quit) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                    _ => {}
                }
                wait = (wait * 2).min(Duration::from_secs(30));
            }
            Err(e) => return Err(e),
        }
    }
}

fn run(rx: Receiver<Command>, tx: Sender<Command>, hwnd: isize, msg: u32) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Some(manager) = manager_when_ready(&rx)? else { return Ok(()) };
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
                    // Only a name that was found is kept: the program may
                    // not have a window yet.
                    if !names.contains_key(&i.app_id) {
                        if let Some(name) = name_of(&i.app_id, &i.short_id()) {
                            names.insert(i.app_id.clone(), name);
                        }
                    }
                    i.app_display = names.get(&i.app_id).cloned().unwrap_or_default();
                }
                if info != last {
                    last = info.clone();
                    post(hwnd, msg, info);
                }
            }
            Command::Seek(ms) => {
                let Some(w) = watched.as_ref() else { continue };
                if let Err(e) = w.session.TryChangePlaybackPositionAsync(ms as i64 * 10_000).and_then(|o| o.join()) {
                    log::debug!("media seek failed: {e}");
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
    let c = tx.clone();
    let timeline_token = session
        .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = c.send(Command::Refresh);
            Ok(())
        }))
        .ok()?;
    Some(Watched { session, app_id, props_token, playback_token, timeline_token })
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
        position_ms: 0,
        duration_ms: 0,
        read_at: None,
    };
    if info.title.is_empty() && info.artist.is_empty() {
        return None;
    }
    if let Ok(t) = session.GetTimelineProperties() {
        let ms = |span: windows::Foundation::TimeSpan| (span.duration.max(0) / 10_000) as u64;
        let start = t.StartTime().map(ms).unwrap_or(0);
        let end = t.EndTime().map(ms).unwrap_or(0);
        let mut position = t.Position().map(ms).unwrap_or(0).saturating_sub(start);
        // Players report the position at their last update; move it on
        // to now while playing (LastUpdatedTime: 100 ns ticks since 1601).
        if info.playing {
            if let Ok(updated) = t.LastUpdatedTime() {
                const EPOCH_1601_TO_1970_MS: i64 = 11_644_473_600_000;
                let updated_ms = updated.universal_time / 10_000 - EPOCH_1601_TO_1970_MS;
                let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                let behind = now_ms - updated_ms;
                if updated.universal_time > 0 && (0..6 * 3600 * 1000).contains(&behind) {
                    position += behind as u64;
                }
            }
        }
        info.duration_ms = end.saturating_sub(start);
        info.position_ms = if info.duration_ms > 0 { position.min(info.duration_ms) } else { position };
        info.read_at = Some(Instant::now());
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&info.title, &info.artist, &info.album, &info.app_id).hash(&mut hasher);
    let key = hasher.finish();
    info.artwork = match previous.and_then(|p| p.artwork.as_ref()) {
        Some(art) if art.key == key => Some(art.clone()),
        _ => props.Thumbnail().ok().and_then(|t| decode_art(&t, key)),
    };
    Some(info)
}

/// Decodes media artwork: wide pictures (video thumbnails) stay 16:9,
/// everything else becomes a square.
fn decode_art(reference: &IRandomAccessStreamReference, key: u64) -> Option<Artwork> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (decoder.OrientedPixelWidth().ok()?, decoder.OrientedPixelHeight().ok()?);
    if h > 0 && w as f32 / h as f32 >= 1.5 {
        crop(&decoder, ARTWORK_PX * 16 / 9, ARTWORK_PX, key)
    } else {
        crop(&decoder, ARTWORK_PX, ARTWORK_PX, key)
    }
}

/// Decodes the picture and crops it to a centered square of `size` pixels.
pub(crate) fn decode(reference: &IRandomAccessStreamReference, size: u32, key: u64) -> Option<Artwork> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    crop(&decoder, size, size, key)
}

/// Scales the picture to cover `out_w` × `out_h` and crops the center.
fn crop(decoder: &BitmapDecoder, out_w: u32, out_h: u32, key: u64) -> Option<Artwork> {
    let (w, h) = (decoder.OrientedPixelWidth().ok()?, decoder.OrientedPixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (out_w as f32 / w as f32).max(out_h as f32 / h as f32);
    let (sw, sh) = (((w as f32 * scale).round() as u32).max(out_w), ((h as f32 * scale).round() as u32).max(out_h));
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    transform.SetBounds(BitmapBounds { X: (sw - out_w) / 2, Y: (sh - out_h) / 2, Width: out_w, Height: out_h }).ok()?;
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
    (bgra.len() == (out_w * out_h * 4) as usize).then_some(Artwork { size: out_w, height: out_h, bgra, key })
}

fn post(hwnd: isize, msg: u32, info: Option<MediaInfo>) {
    let raw = Box::into_raw(Box::new(info));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: not queued, so still owned here.
        drop(unsafe { Box::from_raw(raw) });
    }
}
