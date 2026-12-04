//! Live video wallpaper: a window behind the desktop icons showing a
//! looping, muted video decoded by the GPU (`MediaPlayer` rendering into a
//! composition surface). It pauses while nothing of the desktop can be
//! seen, so at rest it costs nothing.

use lunar_core::config::{WallpaperConfig, WallpaperFit};
use shell_win::{desktop, monitors};
use std::rc::Rc;
use ui_kit::{Composition, Vector2, WindowRoot};
use windows::core::{Result, HSTRING};
use windows::Foundation::{Size, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerSurface};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    GetParent, GetWindowLongPtrW, IsWindow, KillTimer, SetParent, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_STYLE, HWND_TOP, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WS_CHILD, WS_POPUP,
};
use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush, SpriteVisual};

const TIMER_CHECK: usize = 1;
/// Posted by the encoder thread with a `Box<(String, PathBuf)>`: the
/// source it worked on and the light copy to play.
pub const WM_WALLPAPER_LIGHT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 70;
/// How often to look for windows hiding the desktop and for a lost parent
/// (Explorer restarted).
const CHECK_MS: u32 = 1000;

pub struct Wallpaper {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    visual: SpriteVisual,
    player: MediaPlayer,
    surface: Option<MediaPlayerSurface>,
    brush: Option<CompositionSurfaceBrush>,
    cfg: WallpaperConfig,
    parent: Option<HWND>,
    playing: bool,
}

impl Wallpaper {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: WallpaperConfig) -> Result<Self> {
        let win = comp.attach(hwnd)?;
        let visual = comp.compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&visual)?;
        let player = MediaPlayer::new()?;
        player.SetIsMuted(true)?;
        player.SetIsLoopingEnabled(true)?;
        player.SetAutoPlay(false)?;
        let mut w = Self {
            hwnd,
            comp,
            _win: win,
            visual,
            player,
            surface: None,
            brush: None,
            cfg,
            parent: None,
            playing: false,
        };
        w.load()?;
        w.attach();
        unsafe {
            SetTimer(Some(hwnd), TIMER_CHECK, CHECK_MS, None);
        }
        w.check();
        Ok(w)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn load(&mut self) -> Result<()> {
        let path = self.cfg.video.trim();
        if path.is_empty() || !std::path::Path::new(path).is_file() {
            log::warn!("wallpaper: video not found: {path:?}");
            self.player.SetSource(None)?;
            return Ok(());
        }
        let uri = Uri::CreateUri(&HSTRING::from(format!("file:///{}", path.replace('\\', "/"))))?;
        self.player.SetSource(&MediaSource::CreateFromUri(&uri)?)?;
        log::info!("wallpaper: playing {path}");
        if self.cfg.optimize {
            let mon = monitors::chosen().rect;
            spawn_light(self.hwnd, path.to_string(), (mon.right - mon.left) as u32, (mon.bottom - mon.top) as u32);
        }
        Ok(())
    }

    /// Switches to the light copy, if it is still for the current video.
    fn use_light(&mut self, source: &str, light: &std::path::Path) {
        if source != self.cfg.video.trim() {
            return;
        }
        let uri = format!("file:///{}", light.to_string_lossy().replace('\\', "/"));
        let result = Uri::CreateUri(&HSTRING::from(uri))
            .and_then(|u| MediaSource::CreateFromUri(&u))
            .and_then(|m| self.player.SetSource(&m));
        match result {
            Ok(()) => {
                log::info!("wallpaper: playing the light copy {}", light.display());
                if self.playing {
                    let _ = self.player.Play();
                }
            }
            Err(e) => log::warn!("wallpaper: light copy not playable: {e}"),
        }
    }

    fn stretch(&self) -> CompositionStretch {
        match self.cfg.fit {
            WallpaperFit::Fill => CompositionStretch::UniformToFill,
            WallpaperFit::Fit => CompositionStretch::Uniform,
            WallpaperFit::Stretch => CompositionStretch::Fill,
            WallpaperFit::Center => CompositionStretch::None,
        }
    }

    /// Puts the window behind the desktop icons, over the chosen monitor.
    fn attach(&mut self) {
        let Some(host) = desktop::host() else {
            log::warn!("wallpaper: the desktop layer was not found");
            self.parent = None;
            return;
        };
        let mon = monitors::chosen().rect;
        let (w, h) = (mon.right - mon.left, mon.bottom - mon.top);
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, (style & !(WS_POPUP.0 as isize)) | WS_CHILD.0 as isize);
            let _ = SetParent(self.hwnd, Some(host.parent));
            // Child coordinates are relative to the parent's client area.
            let mut origin = POINT { x: mon.left, y: mon.top };
            let _ = ScreenToClient(host.parent, &mut origin);
            let after = host.below.unwrap_or(HWND_TOP);
            let _ = SetWindowPos(self.hwnd, Some(after), origin.x, origin.y, w, h, SWP_NOACTIVATE);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.parent = Some(host.parent);
        if let Err(e) = self.bind_surface(w, h) {
            log::error!("wallpaper surface: {e}");
        }
        log::info!("wallpaper: attached behind the desktop icons ({}x{})", w, h);
    }

    fn bind_surface(&mut self, w: i32, h: i32) -> Result<()> {
        self.player.SetSurfaceSize(Size { Width: w as f32, Height: h as f32 })?;
        if self.surface.is_none() {
            let surface = self.player.GetSurface(&self.comp.compositor)?;
            let brush = self.comp.compositor.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?;
            brush.SetStretch(self.stretch())?;
            self.visual.SetBrush(&brush)?;
            self.surface = Some(surface);
            self.brush = Some(brush);
        }
        Ok(())
    }

    /// Plays or pauses for what can be seen, and re-attaches after an
    /// Explorer restart.
    fn check(&mut self) {
        let lost = match self.parent {
            Some(p) => unsafe { !IsWindow(Some(p)).as_bool() || GetParent(self.hwnd).ok() != Some(p) },
            None => true,
        };
        if lost {
            self.attach();
        }
        let hidden = self.parent.is_none()
            || (self.cfg.pause_when_covered && desktop::covered(monitors::chosen().rect))
            || (self.cfg.pause_on_battery_saver && desktop::battery_saver());
        self.set_playing(!hidden);
    }

    fn set_playing(&mut self, play: bool) {
        if play == self.playing {
            return;
        }
        let result = if play { self.player.Play() } else { self.player.Pause() };
        match result {
            Ok(()) => {
                self.playing = play;
                log::debug!("wallpaper: {}", if play { "playing" } else { "paused" });
            }
            Err(e) => log::warn!("wallpaper: {e}"),
        }
    }

    pub fn apply_config(&mut self, cfg: WallpaperConfig) {
        let reload = cfg.video != self.cfg.video;
        self.cfg = cfg;
        if reload {
            self.playing = false;
            if let Err(e) = self.load() {
                log::error!("wallpaper: {e}");
            }
        }
        if let Some(brush) = &self.brush {
            let _ = brush.SetStretch(self.stretch());
        }
        self.on_display_change();
    }

    pub fn on_display_change(&mut self) {
        self.attach();
        self.check();
    }

    pub fn handle(
        &mut self,
        msg: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> bool {
        if msg == WM_WALLPAPER_LIGHT {
            // SAFETY: posted by `spawn_light` with a leaked `Box<(String, PathBuf)>`.
            let (source, light) = *unsafe { Box::from_raw(lparam.0 as *mut (String, std::path::PathBuf)) };
            self.use_light(&source, &light);
            return true;
        }
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_TIMER && wparam.0 == TIMER_CHECK {
            self.check();
            return true;
        }
        false
    }

    pub fn shutdown(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CHECK);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        let _ = self.player.Pause();
        let _ = self.player.Close();
        desktop::repaint_wallpaper();
    }
}

fn cache_dir() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("Lunar")
        .join("wallpapers")
}

/// Finds or makes the light copy of `source` for a `mon_w`×`mon_h`
/// monitor on a background thread (low priority work: one encode per
/// video, then cached), and posts [`WM_WALLPAPER_LIGHT`] when there is one.
fn spawn_light(hwnd: HWND, source: String, mon_w: u32, mon_h: u32) {
    use lunar_core::wallpaper::{cache_name, plan};
    let raw = hwnd.0 as isize;
    let job = move || {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            // Background mode: lower CPU and disk priority, so the one-time
            // encode never competes with what the user is doing.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        }
        let path = std::path::Path::new(&source);
        let Some((w, h, fps)) = shell_win::convert::video_info(path) else {
            log::warn!("wallpaper: could not read the video format; playing the original");
            return;
        };
        let Some(enc) = plan(w, h, fps, mon_w, mon_h) else {
            log::info!("wallpaper: {w}x{h} at {fps:.0} fps is already light");
            return;
        };
        let meta = std::fs::metadata(path).ok();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dir = cache_dir();
        let light = dir.join(cache_name(&source, len, modified, &enc));
        if !light.is_file() {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                log::warn!("wallpaper cache: {e}");
                return;
            }
            let part = light.with_extension("part.mp4");
            let _ = std::fs::remove_file(&part);
            let started = std::time::Instant::now();
            log::info!(
                "wallpaper: making a light copy ({w}x{h} {fps:.0} fps -> {}x{} {} fps, {} kbps)",
                enc.width,
                enc.height,
                enc.fps,
                enc.bitrate / 1000
            );
            if let Err(e) =
                shell_win::convert::light_wallpaper(path, &part, enc.width, enc.height, enc.fps, enc.bitrate)
            {
                log::warn!("wallpaper: light copy failed ({e}); playing the original");
                let _ = std::fs::remove_file(&part);
                return;
            }
            if let Err(e) = std::fs::rename(&part, &light) {
                log::warn!("wallpaper cache: {e}");
                return;
            }
            log::info!("wallpaper: light copy ready in {:?}", started.elapsed());
            // Only the current copy is kept, so the cache never grows.
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if entry.path() != light {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
        let ptr = Box::into_raw(Box::new((source, light)));
        let posted = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(HWND(raw as *mut _)),
                WM_WALLPAPER_LIGHT,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(ptr as isize),
            )
        };
        if posted.is_err() {
            // SAFETY: the message was not queued, so nobody else owns `ptr`.
            drop(unsafe { Box::from_raw(ptr) });
        }
    };
    if let Err(e) = std::thread::Builder::new().name("lunar-wallpaper".into()).spawn(job) {
        log::error!("wallpaper thread: {e}");
    }
}
