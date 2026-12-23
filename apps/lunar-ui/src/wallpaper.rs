//! Live wallpaper: a window behind the desktop icons showing a looping,
//! muted video decoded by the GPU (`MediaPlayer` rendering into a
//! composition surface) or an animated style. It runs in its own process
//! (`lunar-ui --wallpaper`), so turning it off gives all its memory back,
//! and it pauses while nothing of the desktop can be seen, so at rest it
//! costs nothing.

use lunar_core::config::{WallpaperConfig, WallpaperFit, WallpaperStyle};
use lunar_core::theme::rotate_hue;
use shell_win::{desktop, monitors};
use std::time::Instant;
use ui_kit::{argb, LiteComposition, Vector2, Vector3, WindowRoot};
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
use windows::UI::Composition::{
    CompositionLinearGradientBrush, CompositionStretch, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};

/// The still pictures of the lunar looks.
const MOON: &[u8] = include_bytes!("../res/wallpaper-moon.jpg");
const ECLIPSE: &[u8] = include_bytes!("../res/wallpaper-eclipse.jpg");

const TIMER_CHECK: usize = 1;
/// Moves the animated styles along.
const TIMER_FRAME: usize = 2;
/// The animated styles drift so slowly that 12 frames per second look
/// as smooth as 60, for a fifth of the composition work.
const FRAME_MS: u32 = 83;
/// Shows the video again once its first frames are drawn.
const TIMER_REVEAL: usize = 3;
const REVEAL_MS: u32 = 450;
/// A video hidden this long gives its decoder and frames back.
const RELEASE_AFTER: std::time::Duration = std::time::Duration::from_secs(10);
/// Posted by the encoder thread with a `Box<(String, PathBuf)>`: the
/// source it worked on and the light copy to play.
pub const WM_WALLPAPER_LIGHT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 70;
/// How often to look for windows hiding the desktop and for a lost parent
/// (Explorer restarted).
const CHECK_MS: u32 = 1000;

/// Monitor size, style, speed (percent) and accent an animation was built for.
type BuildKey = (i32, i32, WallpaperStyle, u32, (u8, u8, u8));

pub struct Wallpaper {
    hwnd: HWND,
    comp: LiteComposition,
    _win: WindowRoot,
    visual: SpriteVisual,
    /// Only exists for the video style: Media Foundation is not loaded
    /// for the animated ones.
    player: Option<MediaPlayer>,
    surface: Option<MediaPlayerSurface>,
    brush: Option<CompositionSurfaceBrush>,
    cfg: WallpaperConfig,
    parent: Option<HWND>,
    playing: bool,
    /// Holds the animated styles' visuals.
    layer: ContainerVisual,
    /// What the animated style moves on every frame.
    movers: Vec<Mover>,
    /// Seconds the animated style has run (it stops while paused).
    clock: f64,
    /// When the clock last moved, while playing.
    last_tick: Option<Instant>,
    /// The light copy playing instead of the original, if any.
    light: Option<std::path::PathBuf>,
    /// Since when nothing of the desktop has been seen.
    unseen_since: Option<Instant>,
    /// The video player was let go while unseen; it comes back on play.
    released: bool,
    /// Where the video was when it was let go, to go on from there.
    resume_at: Option<windows::Foundation::TimeSpan>,
    /// The (width, height, style, speed, accent) the animation was built for.
    built: Option<BuildKey>,
    /// The video size the surface was last fitted to.
    fitted: Option<(u32, u32)>,
}

impl Wallpaper {
    pub fn new(hwnd: HWND, cfg: WallpaperConfig) -> Result<Self> {
        let comp = LiteComposition::new()?;
        let win = comp.attach(hwnd)?;
        let visual = comp.compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&visual)?;
        let layer = comp.compositor.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&layer)?;
        let mut w = Self {
            hwnd,
            comp,
            _win: win,
            visual,
            player: None,
            surface: None,
            brush: None,
            cfg,
            parent: None,
            playing: false,
            layer,
            movers: Vec::new(),
            clock: 0.0,
            last_tick: None,
            light: None,
            unseen_since: None,
            released: false,
            resume_at: None,
            built: None,
            fitted: None,
        };
        w.load()?;
        w.attach();
        unsafe {
            SetTimer(Some(hwnd), TIMER_CHECK, CHECK_MS, None);
        }
        w.check();
        Ok(w)
    }

    /// The video player, created on first use.
    fn player(&mut self) -> Result<MediaPlayer> {
        if let Some(p) = &self.player {
            return Ok(p.clone());
        }
        let player = MediaPlayer::new()?;
        player.SetIsMuted(true)?;
        player.SetIsLoopingEnabled(true)?;
        player.SetAutoPlay(false)?;
        // Fewer frames queued ahead: less memory, same picture.
        player.SetRealTimePlayback(true)?;
        self.player = Some(player.clone());
        Ok(player)
    }

    /// Closes the video player and lets go of its surface.
    fn drop_player(&mut self) {
        if let Some(p) = self.player.take() {
            let _ = p.Pause();
            let _ = p.Close();
        }
        self.brush = None;
        self.surface = None;
        let _ = self.visual.SetBrush(None::<&windows::UI::Composition::CompositionBrush>);
    }

    fn load(&mut self) -> Result<()> {
        self.light = None;
        self.resume_at = None;
        self.released = false;
        let path = self.cfg.video.trim().to_string();
        if self.cfg.style != WallpaperStyle::Video || path.is_empty() || !std::path::Path::new(&path).is_file() {
            if self.cfg.style == WallpaperStyle::Video {
                log::warn!("wallpaper: video not found: {path:?}");
            }
            self.drop_player();
            return Ok(());
        }
        let uri = Uri::CreateUri(&HSTRING::from(format!("file:///{}", path.replace('\\', "/"))))?;
        self.player()?.SetSource(&MediaSource::CreateFromUri(&uri)?)?;
        log::info!("wallpaper: playing {path}");
        if self.cfg.optimize {
            let mon = monitors::chosen().rect;
            spawn_light(self.hwnd, path.clone(), (mon.right - mon.left) as u32, (mon.bottom - mon.top) as u32);
        }
        Ok(())
    }

    /// Switches to the light copy, if it is still for the current video.
    fn use_light(&mut self, source: &str, light: &std::path::Path) {
        if source != self.cfg.video.trim() {
            return;
        }
        let Some(player) = self.player.clone() else { return };
        let uri = format!("file:///{}", light.to_string_lossy().replace('\\', "/"));
        let result = Uri::CreateUri(&HSTRING::from(uri))
            .and_then(|u| MediaSource::CreateFromUri(&u))
            .and_then(|m| player.SetSource(&m));
        match result {
            Ok(()) => {
                self.light = Some(light.to_path_buf());
                log::info!("wallpaper: playing the light copy {}", light.display());
                if self.playing {
                    let _ = player.Play();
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
        let video = self.cfg.style == WallpaperStyle::Video;
        let _ = self.visual.SetIsVisible(video);
        let _ = self.layer.SetIsVisible(!video);
        let result = if video { self.bind_surface(w, h) } else { self.build_animated(w, h) };
        if let Err(e) = result {
            log::error!("wallpaper: {e}");
        }
        log::info!("wallpaper: attached behind the desktop icons ({}x{})", w, h);
    }

    /// Sizes the video's surface to the video's own proportions once the
    /// player knows them (see `lunar_core::wallpaper::video_surface`).
    fn fit_surface(&mut self) {
        let Some(player) = self.player.clone() else { return };
        let Ok(session) = player.PlaybackSession() else { return };
        let video = (session.NaturalVideoWidth().unwrap_or(0), session.NaturalVideoHeight().unwrap_or(0));
        if video.0 == 0 || video.1 == 0 || self.fitted == Some(video) {
            return;
        }
        let mon = monitors::chosen().rect;
        let monitor = ((mon.right - mon.left) as u32, (mon.bottom - mon.top) as u32);
        let (w, h) = lunar_core::wallpaper::video_surface(self.cfg.fit, monitor, video);
        if player.SetSurfaceSize(Size { Width: w, Height: h }).is_ok() {
            self.fitted = Some(video);
            log::info!("wallpaper: video {}x{} drawn at {w}x{h}", video.0, video.1);
            if !self.playing {
                // A paused player draws at the new size only when it seeks.
                let _ = session.Position().and_then(|at| session.SetPosition(at));
            }
        }
    }

    fn bind_surface(&mut self, w: i32, h: i32) -> Result<()> {
        self.fitted = None;
        let Some(player) = self.player.clone() else { return Ok(()) };
        player.SetSurfaceSize(Size { Width: w as f32, Height: h as f32 })?;
        if self.surface.is_none() {
            let surface = player.GetSurface(&self.comp.compositor)?;
            let brush = self.comp.compositor.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?;
            brush.SetStretch(self.stretch())?;
            self.visual.SetBrush(&brush)?;
            self.surface = Some(surface);
            self.brush = Some(brush);
        }
        Ok(())
    }

    /// Builds the animated style for a `w`×`h` monitor; colors come from
    /// the accent. It moves 12 times a second from a timer: the system
    /// compositor then redraws the screen 12 times a second instead of 60,
    /// and moving a few visuals costs this process next to nothing.
    fn build_animated(&mut self, w: i32, h: i32) -> Result<()> {
        let accent = crate::theme::accent_rgb();
        let key = (w, h, self.cfg.style, (self.cfg.speed * 100.0) as u32, accent);
        if self.built == Some(key) {
            return Ok(());
        }
        self.layer.Children()?.RemoveAll()?;
        self.movers.clear();
        self.stop_frames();
        self.playing = false;
        let c = &self.comp.compositor;
        let (w, h) = (w as f32, h as f32);
        let speed = self.cfg.speed.max(0.05);
        let color = |(r, g, b): (u8, u8, u8), a: u8| argb(a, r, g, b);
        let dim = |(r, g, b): (u8, u8, u8), k: f32| ((r as f32 * k) as u8, (g as f32 * k) as u8, (b as f32 * k) as u8);
        let base = c.CreateSpriteVisual()?;
        base.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        base.SetBrush(&c.CreateColorBrushWithColor(argb(255, 10, 12, 18))?)?;
        self.layer.Children()?.InsertAtTop(&base)?;
        match self.cfg.style {
            WallpaperStyle::Aurora => {
                // Three soft clouds drifting on slow, different loops.
                let clouds = [
                    (accent, 46.0, [(-0.15, -0.20), (0.25, -0.05), (0.05, 0.25), (-0.20, 0.05)]),
                    (rotate_hue(accent, 55.0), 61.0, [(0.45, 0.30), (0.20, 0.05), (0.55, -0.10), (0.30, 0.35)]),
                    (rotate_hue(accent, -65.0), 53.0, [(0.10, 0.50), (0.45, 0.45), (0.25, 0.20), (-0.05, 0.40)]),
                ];
                for (rgb, period, path) in clouds {
                    let brush = c.CreateRadialGradientBrush()?;
                    let stops = brush.ColorStops()?;
                    stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, color(rgb, 150))?)?;
                    stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.55, color(rgb, 55))?)?;
                    stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, color(rgb, 0))?)?;
                    let cloud = c.CreateSpriteVisual()?;
                    cloud.SetSize(Vector2 { x: w * 0.9, y: h * 1.1 })?;
                    cloud.SetBrush(&brush)?;
                    self.layer.Children()?.InsertAtTop(&cloud)?;
                    let path = path.iter().map(|(px, py)| (px * w, py * h)).collect();
                    self.movers.push(Mover::Cloud { visual: cloud, path, period: period / speed });
                }
            }
            WallpaperStyle::Moon | WallpaperStyle::Eclipse => {
                let file = if self.cfg.style == WallpaperStyle::Moon { MOON } else { ECLIPSE };
                match shell_win::picture::cover(file, w as u32, h as u32) {
                    Some(px) => {
                        // The drawing device lives for this one picture; the
                        // surface keeps what it needs of it.
                        let graphics = ui_kit::surface::Graphics::new(c, false)?;
                        let brush = graphics.image_brush_sized(w as u32, h as u32, &px, w as u32, h as u32)?;
                        let plate = c.CreateSpriteVisual()?;
                        plate.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
                        plate.SetBrush(&brush)?;
                        self.layer.Children()?.InsertAtTop(&plate)?;
                        log::info!("wallpaper: still picture {:?}", self.cfg.style);
                    }
                    None => log::warn!("wallpaper: the picture could not be decoded"),
                }
            }
            WallpaperStyle::Gradient | WallpaperStyle::Video => {
                // Two colors from the accent, slowly turning.
                let brush = c.CreateLinearGradientBrush()?;
                brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
                brush.SetEndPoint(Vector2 { x: 1.0, y: 1.0 })?;
                let stops = brush.ColorStops()?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, color(dim(accent, 0.55), 255))?)?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(
                    1.0,
                    color(dim(rotate_hue(accent, 70.0), 0.35), 255),
                )?)?;
                // Scaled up around the center so the corners stay covered
                // while it turns.
                brush.SetCenterPoint(Vector2 { x: 0.5, y: 0.5 })?;
                brush.SetScale(Vector2 { x: 1.6, y: 1.6 })?;
                let plate = c.CreateSpriteVisual()?;
                plate.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
                plate.SetBrush(&brush)?;
                self.layer.Children()?.InsertAtTop(&plate)?;
                self.movers.push(Mover::Turn { brush, period: 90.0 / speed });
            }
        }
        // Drawn where the clock stands; `check` starts the frames when the
        // desktop can be seen.
        self.step();
        self.built = Some(key);
        Ok(())
    }

    /// Plays or pauses for what can be seen, and re-attaches after an
    /// Explorer restart.
    fn check(&mut self) {
        // Also while paused: a still frame is fitted all the same.
        self.fit_surface();
        let lost = match self.parent {
            Some(p) => unsafe { !IsWindow(Some(p)).as_bool() || GetParent(self.hwnd).ok() != Some(p) },
            None => true,
        };
        if lost {
            self.attach();
        }
        let hidden = self.parent.is_none()
            // Locked, or a UAC prompt in front: nobody sees the desktop.
            || desktop::locked()
            || (self.cfg.pause_when_covered && desktop::covered(monitors::chosen().rect))
            || (self.cfg.pause_on_battery && desktop::on_battery())
            || (self.cfg.pause_on_battery_saver && desktop::battery_saver())
            // Windows' animation effects off: a still frame, no motion.
            || !crate::theme::animations();
        self.set_playing(!hidden);
        // Locked or covered for a while: let the decoder and its frames go.
        // Still frames on battery or with animations off stay, as they can
        // be seen.
        let unseen = self.parent.is_none()
            || desktop::locked()
            || (self.cfg.pause_when_covered && desktop::covered(monitors::chosen().rect));
        if self.playing || !unseen {
            self.unseen_since = None;
        } else if self.unseen_since.get_or_insert_with(Instant::now).elapsed() >= RELEASE_AFTER && self.player.is_some()
        {
            self.release();
        }
    }

    /// Lets the video player go while nobody can see the wallpaper: the
    /// decoder, its frames and their surfaces are freed.
    fn release(&mut self) {
        log::info!("wallpaper: unseen for a while; releasing the video");
        self.resume_at = self.player.as_ref().and_then(|p| p.PlaybackSession().and_then(|s| s.Position()).ok());
        self.drop_player();
        self.released = true;
        shell_win::sysinfo::compact_heap();
        shell_win::sysinfo::trim_working_set();
    }

    /// Brings the video back after [`Self::release`], where it was
    /// playing (the light copy when there is one). The picture shows once
    /// the first frames are drawn, so no black frame flashes.
    fn revive(&mut self) -> Result<()> {
        self.released = false;
        let path = match &self.light {
            Some(l) if l.is_file() => l.to_string_lossy().into_owned(),
            _ => self.cfg.video.trim().to_string(),
        };
        let uri = Uri::CreateUri(&HSTRING::from(format!("file:///{}", path.replace('\\', "/"))))?;
        self.player()?.SetSource(&MediaSource::CreateFromUri(&uri)?)?;
        let mon = monitors::chosen().rect;
        self.visual.SetIsVisible(false)?;
        self.bind_surface(mon.right - mon.left, mon.bottom - mon.top)?;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_REVEAL, REVEAL_MS, None);
        }
        log::info!("wallpaper: video back");
        Ok(())
    }

    fn set_playing(&mut self, play: bool) {
        if play == self.playing {
            return;
        }
        if self.cfg.style != WallpaperStyle::Video {
            if play && !self.movers.is_empty() {
                self.last_tick = Some(Instant::now());
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_FRAME, FRAME_MS, None);
                }
            } else {
                self.stop_frames();
            }
            self.playing = play;
            log::info!("wallpaper: {}", if play { "playing" } else { "paused" });
            return;
        }
        if play && self.released {
            if let Err(e) = self.revive() {
                log::warn!("wallpaper: {e}");
            }
        }
        let Some(player) = self.player.clone() else {
            self.playing = play;
            return;
        };
        let result = if play { player.Play() } else { player.Pause() };
        match result {
            Ok(()) => {
                self.playing = play;
                log::info!("wallpaper: {}", if play { "playing" } else { "paused" });
            }
            Err(e) => log::warn!("wallpaper: {e}"),
        }
    }

    pub fn apply_config(&mut self, cfg: WallpaperConfig) {
        let reload = cfg.video != self.cfg.video || cfg.style != self.cfg.style;
        self.cfg = cfg;
        if reload {
            self.playing = false;
            // A style change starts from a clean slate.
            let _ = self.layer.Children().and_then(|c| c.RemoveAll());
            self.movers.clear();
            self.stop_frames();
            self.built = None;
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
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_TIMER && wparam.0 == TIMER_REVEAL {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
            }
            // Opened by now: go on from where it was let go, then show it
            // once that frame is drawn.
            if let Some(at) = self.resume_at.take() {
                if let Some(session) = self.player.as_ref().and_then(|p| p.PlaybackSession().ok()) {
                    let _ = session.SetPosition(at);
                }
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_REVEAL, 150, None);
                }
                return true;
            }
            self.fit_surface();
            let _ = self.visual.SetIsVisible(self.cfg.style == WallpaperStyle::Video);
            return true;
        }
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_TIMER && wparam.0 == TIMER_FRAME {
            let now = Instant::now();
            if let Some(last) = self.last_tick.replace(now) {
                self.clock += now.duration_since(last).as_secs_f64();
            }
            self.step();
            return true;
        }
        if msg == windows::Win32::UI::WindowsAndMessaging::WM_TIMER && wparam.0 == TIMER_CHECK {
            self.check();
            return true;
        }
        false
    }

    /// Stops moving the animated style.
    fn stop_frames(&mut self) {
        self.last_tick = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FRAME);
        }
    }

    /// Puts every moving part where the clock says.
    fn step(&self) {
        for m in &self.movers {
            let _ = m.place(self.clock);
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_frames();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CHECK);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.drop_player();
        desktop::repaint_wallpaper();
    }
}

/// A moving part of an animated style.
enum Mover {
    /// A cloud gliding through `path` (pixels) once every `period` seconds.
    Cloud { visual: SpriteVisual, path: Vec<(f32, f32)>, period: f32 },
    /// A gradient turning once every `period` seconds.
    Turn { brush: CompositionLinearGradientBrush, period: f32 },
}

impl Mover {
    fn place(&self, clock: f64) -> Result<()> {
        match self {
            Mover::Cloud { visual, path, period } => {
                let (x, y) = lunar_core::wallpaper::glide(path, (clock / f64::from(*period)) as f32);
                visual.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
            }
            Mover::Turn { brush, period } => {
                let turn = (clock / f64::from(*period)).fract() as f32;
                brush.SetRotationAngleInDegrees(turn * 360.0)
            }
        }
    }
}

fn cache_dir() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("Lunar")
        .join("wallpapers")
}

/// Has the light copy of `source` for a `mon_w`×`mon_h` monitor made in
/// a separate, short-lived Lunar process at idle priority (the encoder
/// and Media Foundation load tens of MB that all go away with it), and
/// posts [`WM_WALLPAPER_LIGHT`] when there is one.
fn spawn_light(hwnd: HWND, source: String, mon_w: u32, mon_h: u32) {
    let raw = hwnd.0 as isize;
    let job = move || {
        use std::os::windows::process::CommandExt;
        const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                log::warn!("wallpaper: {e}");
                return;
            }
        };
        let out = std::process::Command::new(exe)
            .args([LIGHT_ARG, &source, &mon_w.to_string(), &mon_h.to_string()])
            .creation_flags(IDLE_PRIORITY_CLASS | CREATE_NO_WINDOW)
            .output();
        let light = match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Ok(o) => {
                log::warn!("wallpaper: the light copy process failed ({}); playing the original", o.status);
                return;
            }
            Err(e) => {
                log::warn!("wallpaper: cannot start the light copy process: {e}");
                return;
            }
        };
        let light = std::path::PathBuf::from(light);
        if !light.is_file() {
            return;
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

/// Command-line switch of the light copy process.
pub const LIGHT_ARG: &str = "--light-wallpaper";

/// Entry of the light copy process: `--light-wallpaper <video> <width>
/// <height>`. Prints the light copy's path (nothing when the video is
/// already light) and exits.
pub fn light_main(args: &[String]) -> i32 {
    let (Some(source), Some(mon_w), Some(mon_h)) =
        (args.first(), args.get(1).and_then(|v| v.parse().ok()), args.get(2).and_then(|v| v.parse().ok()))
    else {
        log::error!("light copy: bad arguments {args:?}");
        return 2;
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    // The process runs at idle priority, so the one-time encode never
    // competes with what the user is doing.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    match make_light(source.clone(), mon_w, mon_h) {
        Some(light) => {
            println!("{}", light.display());
            0
        }
        None => 0,
    }
}

/// Finds or makes the light copy of `source`; `None` when the source is
/// already light or the copy failed (the original then plays).
fn make_light(source: String, mon_w: u32, mon_h: u32) -> Option<std::path::PathBuf> {
    use lunar_core::wallpaper::{cache_name, plan};
    let path = std::path::Path::new(&source);
    let Some((w, h, fps, codec, audio)) = shell_win::convert::video_info(path) else {
        log::warn!("wallpaper: could not read the video format; playing the original");
        return None;
    };
    let Some(enc) = plan(w, h, fps, &codec, audio, mon_w, mon_h) else {
        log::info!("wallpaper: {codec} {w}x{h} at {fps:.0} fps is already light");
        return None;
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
            return None;
        }
        let part = light.with_extension("part.mp4");
        let _ = std::fs::remove_file(&part);
        let started = std::time::Instant::now();
        log::info!(
            "wallpaper: making a light copy ({codec} {w}x{h} {fps:.0} fps -> H.264 {}x{} {} fps, {} kbps)",
            enc.width,
            enc.height,
            enc.fps,
            enc.bitrate / 1000
        );
        if let Err(e) = shell_win::convert::light_wallpaper(path, &part, enc.width, enc.height, enc.fps, enc.bitrate) {
            log::warn!("wallpaper: light copy failed ({e}); playing the original");
            let _ = std::fs::remove_file(&part);
            return None;
        }
        if let Err(e) = std::fs::rename(&part, &light) {
            log::warn!("wallpaper cache: {e}");
            return None;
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
    Some(light)
}
