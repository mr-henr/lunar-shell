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
        Ok(())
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

    pub fn handle(&mut self, msg: u32, wparam: windows::Win32::Foundation::WPARAM) -> bool {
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
