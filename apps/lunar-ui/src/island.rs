//! Dynamic island: a black pill at the top center of the screen that shows
//! what is playing, grows into a media card on hover, and briefly shows the
//! volume when it changes.
//!
//! The pill is one glass plate whose size and position are animated by the
//! compositor; each content layer lives inside it, so the rounded clip masks
//! the content while it morphs.

use lunar_core::config::{self, IslandConfig};
use shell_win::audio::Volume;
use shell_win::media::{Command, MediaInfo, MediaService};
use shell_win::notifications::{Access, Event, NotificationService, Toast};
use shell_win::{launch, windows_list};
use std::rc::Rc;
use std::time::Instant;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{h, Result};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionSurfaceBrush, Compositor, ContainerVisual, SpriteVisual,
};

/// New media state from the media thread (`lparam`: `Box<Option<MediaInfo>>`).
pub const WM_ISLAND_MEDIA: u32 = WM_APP + 20;
/// Volume changed (`wparam`: level in thousandths, `lparam`: 1 if muted).
pub const WM_ISLAND_VOLUME: u32 = WM_APP + 21;
/// Notification event (`lparam`: `Box<Event>`).
pub const WM_ISLAND_NOTIFY: u32 = WM_APP + 22;

const TIMER_POLL: usize = 30;
const TIMER_EXPAND: usize = 31;
const TIMER_SETTLE: usize = 32;
const TIMER_VOLUME: usize = 33;
const TIMER_NOTIFY: usize = 34;
const POLL_MS: u32 = 50;
const EXPAND_DELAY_MS: u32 = 140;
const MORPH_MS: u32 = 300;
const VOLUME_SHOW_MS: u32 = 1600;
const COLLAPSE_AFTER_MS: u128 = 300;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_PREV: char = '\u{E892}';
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_NEXT: char = '\u{E893}';
const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];

// Sizes in logical pixels.
const EXPANDED_H: f32 = 164.0;
const ART: f32 = 96.0;
const VOLUME_W: f32 = 236.0;
const COMPACT_TITLE_MAX: f32 = 200.0;
const NOTIFY_H: f32 = 72.0;

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
struct Style(&'static str, f32, Weight, u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Compact,
    Expanded,
    Volume,
    Notification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Previous,
    PlayPause,
    Next,
    Source,
    VolumeTrack,
}

struct NotifyLayer {
    root: ContainerVisual,
    icon: Rounded,
    app: SpriteVisual,
    title: SpriteVisual,
    body: SpriteVisual,
}

struct CompactLayer {
    root: ContainerVisual,
    art: Rounded,
    title: SpriteVisual,
    bars: Vec<SpriteVisual>,
}

struct ExpandedLayer {
    root: ContainerVisual,
    art: Rounded,
    title: SpriteVisual,
    artist: SpriteVisual,
    app: SpriteVisual,
    prev: SpriteVisual,
    play: SpriteVisual,
    next: SpriteVisual,
    vol_icon: SpriteVisual,
    vol_track: Rounded,
    vol_fill: Rounded,
    vol_pct: SpriteVisual,
}

struct VolumeLayer {
    root: ContainerVisual,
    icon: SpriteVisual,
    track: Rounded,
    fill: Rounded,
    percent: SpriteVisual,
}

pub struct Island {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    cfg: IslandConfig,
    /// Height of the top bar the island sits in, or 0 without one.
    bar_height: f32,
    glass: Glass,
    compact: CompactLayer,
    expanded: ExpandedLayer,
    volume_layer: VolumeLayer,
    notify_layer: NotifyLayer,
    notifications: Option<NotificationService>,
    /// Notifications waiting to be shown; the first one is on screen.
    toasts: std::collections::VecDeque<Toast>,
    media_service: Option<MediaService>,
    volume: Option<Volume>,
    media: Option<MediaInfo>,
    art_key: u64,
    art_brush: Option<CompositionSurfaceBrush>,
    level: f32,
    muted: bool,
    mode: Mode,
    want_expanded: bool,
    volume_flash: bool,
    hidden_for_fullscreen: bool,
    scale: f32,
    win_w: f32,
    /// Current plate rectangle in window coordinates.
    plate: (f32, f32, f32, f32),
    compact_w: f32,
    buttons: Vec<(f32, f32, f32, f32, Button)>,
    outside_since: Option<Instant>,
    polling: bool,
}

impl Island {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: IslandConfig, bar_height: f32) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let glass = Self::make_glass(c, &cfg)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;

        let layer = |parent: &ContainerVisual| -> Result<ContainerVisual> {
            let v = c.CreateContainerVisual()?;
            v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            v.SetOpacity(0.0)?;
            v.SetImplicitAnimations(&anim::implicit_scalar(c, 180, &["Opacity"])?)?;
            parent.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let sprite = |parent: &ContainerVisual| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            parent.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };

        let root = layer(&glass.visual)?;
        let art = Rounded::new(c, &root)?;
        let title = sprite(&root)?;
        let mut bars = Vec::new();
        for _ in 0..3 {
            let b = sprite(&root)?;
            b.SetBrush(&c.CreateColorBrushWithColor(argb(235, 255, 255, 255))?)?;
            bars.push(b);
        }
        let compact = CompactLayer { root, art, title, bars };

        let root = layer(&glass.visual)?;
        let expanded = ExpandedLayer {
            art: Rounded::new(c, &root)?,
            title: sprite(&root)?,
            artist: sprite(&root)?,
            app: sprite(&root)?,
            prev: sprite(&root)?,
            play: sprite(&root)?,
            next: sprite(&root)?,
            vol_icon: sprite(&root)?,
            vol_track: Rounded::new(c, &root)?,
            vol_fill: Rounded::new(c, &root)?,
            vol_pct: sprite(&root)?,
            root,
        };
        expanded.vol_track.visual.SetBrush(&c.CreateColorBrushWithColor(argb(60, 255, 255, 255))?)?;
        expanded.vol_fill.visual.SetBrush(&c.CreateColorBrushWithColor(argb(240, 255, 255, 255))?)?;
        expanded.vol_fill.visual.SetImplicitAnimations(&anim::implicit(c, 120, &[], &["Size"])?)?;

        let root = layer(&glass.visual)?;
        let icon = sprite(&root)?;
        let track = Rounded::new(c, &root)?;
        track.visual.SetBrush(&c.CreateColorBrushWithColor(argb(60, 255, 255, 255))?)?;
        let fill = Rounded::new(c, &root)?;
        fill.visual.SetBrush(&c.CreateColorBrushWithColor(argb(240, 255, 255, 255))?)?;
        fill.visual.SetImplicitAnimations(&anim::implicit(c, 120, &[], &["Size"])?)?;
        let percent = sprite(&root)?;
        let volume_layer = VolumeLayer { root, icon, track, fill, percent };

        let root = layer(&glass.visual)?;
        let notify_layer = NotifyLayer {
            icon: Rounded::new(c, &root)?,
            app: sprite(&root)?,
            title: sprite(&root)?,
            body: sprite(&root)?,
            root,
        };

        let mut island = Self {
            hwnd,
            comp: comp.clone(),
            _win: win,
            cfg,
            bar_height,
            glass,
            compact,
            expanded,
            volume_layer,
            notify_layer,
            notifications: None,
            toasts: std::collections::VecDeque::new(),
            media_service: None,
            volume: None,
            media: None,
            art_key: 0,
            art_brush: None,
            level: 0.0,
            muted: false,
            mode: Mode::Hidden,
            want_expanded: false,
            volume_flash: false,
            hidden_for_fullscreen: false,
            scale: 1.0,
            win_w: 0.0,
            plate: (0.0, 0.0, 0.0, 0.0),
            compact_w: 0.0,
            buttons: Vec::new(),
            outside_since: None,
            polling: false,
        };
        island.start_services();
        island.layout_window();
        Ok(island)
    }

    fn make_glass(c: &Compositor, cfg: &IslandConfig) -> Result<Glass> {
        let (_, r, g, b) = config::parse_color(&cfg.tint);
        let style =
            GlassStyle { corner_radius: 16.0, tint: argb((cfg.tint_opacity * 255.0) as u8, r, g, b), edge_light: 0.12 };
        Glass::new(c, &style, &anim::implicit(c, MORPH_MS, &["Offset"], &["Size"])?)
    }

    fn start_services(&mut self) {
        if self.cfg.show_media && self.media_service.is_none() {
            self.media_service = Some(MediaService::start(self.hwnd, WM_ISLAND_MEDIA));
        } else if !self.cfg.show_media {
            self.media_service = None;
            self.media = None;
        }
        if self.cfg.show_notifications && self.notifications.is_none() {
            self.notifications = Some(NotificationService::start(self.hwnd, WM_ISLAND_NOTIFY));
        } else if !self.cfg.show_notifications {
            self.notifications = None;
            self.toasts.clear();
        }
        if self.volume.is_none() {
            match Volume::open() {
                Ok(mut v) => {
                    self.level = v.level();
                    self.muted = v.muted();
                    if self.cfg.show_volume {
                        v.watch(self.hwnd, WM_ISLAND_VOLUME);
                    }
                    self.volume = Some(v);
                }
                Err(e) => log::warn!("volume control unavailable: {e}"),
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    // ------------------------------------------------------------ geometry

    fn layout_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let s = self.scale;
        let mon = crate::dock::Dock::monitor_rect();
        let w = (self.cfg.expanded_width * s).ceil() as i32 + 2;
        let h = ((self.top() + EXPANDED_H) * s).ceil() as i32 + 2;
        let x = mon.left + (mon.right - mon.left - w) / 2;
        self.win_w = w as f32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, mon.top, w, h, SWP_NOACTIVATE);
        }
        self.render_media();
        self.render_volume();
        self.apply_mode(true);
    }

    /// Gap between the screen top and the pill, in logical pixels.
    fn top(&self) -> f32 {
        if self.bar_height > 0.0 {
            3.0
        } else {
            6.0
        }
    }

    fn compact_height(&self) -> f32 {
        if self.bar_height > 0.0 {
            (self.bar_height - 6.0).max(22.0)
        } else {
            32.0
        }
    }

    fn target_mode(&self) -> Mode {
        if self.hidden_for_fullscreen || !self.cfg.enabled {
            return Mode::Hidden;
        }
        let has_media = self.media.is_some();
        if self.want_expanded && has_media {
            Mode::Expanded
        } else if !self.toasts.is_empty() {
            Mode::Notification
        } else if self.volume_flash {
            Mode::Volume
        } else if has_media {
            Mode::Compact
        } else {
            Mode::Hidden
        }
    }

    /// Size of the plate for `mode`, in pixels.
    fn plate_size(&self, mode: Mode) -> (f32, f32) {
        let s = self.scale;
        match mode {
            Mode::Hidden => (self.compact_height() * s, self.compact_height() * s),
            Mode::Compact => (self.compact_w, self.compact_height() * s),
            Mode::Volume => (VOLUME_W * s, self.compact_height() * s),
            Mode::Notification => (self.cfg.expanded_width * s, NOTIFY_H * s),
            Mode::Expanded => (self.cfg.expanded_width * s, EXPANDED_H * s),
        }
    }

    fn apply_mode(&mut self, force: bool) {
        let mode = self.target_mode();
        if mode == self.mode && !force {
            return;
        }
        let previous = self.mode;
        self.mode = mode;
        if let Err(e) = self.try_apply(previous) {
            log::warn!("island: {e}");
        }
    }

    fn try_apply(&mut self, previous: Mode) -> Result<()> {
        let s = self.scale;
        let (w, h) = self.plate_size(self.mode);
        let x = ((self.win_w - w) / 2.0).round();
        let y = (self.top() * s).round();
        self.plate = (x, y, w, h);
        let radius = match self.mode {
            Mode::Expanded => 28.0 * s,
            Mode::Notification => 22.0 * s,
            _ => h / 2.0,
        };
        self.glass.set_corner_radius(radius)?;
        self.glass.set_bounds(x, y, w, h)?;
        self.compact.root.SetOpacity(if self.mode == Mode::Compact { 1.0 } else { 0.0 })?;
        self.expanded.root.SetOpacity(if self.mode == Mode::Expanded { 1.0 } else { 0.0 })?;
        self.volume_layer.root.SetOpacity(if self.mode == Mode::Volume { 1.0 } else { 0.0 })?;
        self.notify_layer.root.SetOpacity(if self.mode == Mode::Notification { 1.0 } else { 0.0 })?;
        self.set_bars_playing(self.mode == Mode::Compact && self.media.as_ref().is_some_and(|m| m.playing))?;

        if self.mode == Mode::Hidden {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return Ok(());
        }
        if previous == Mode::Hidden {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
        // While the plate morphs, accept input over the larger of the two
        // shapes; the exact shape follows when the animation ends.
        let (pw, ph) = self.plate_size(previous);
        let (uw, uh) = (w.max(pw), h.max(ph));
        let ux = ((self.win_w - uw) / 2.0).round();
        unsafe {
            let rgn = CreateRectRgn(ux as i32, y as i32, (ux + uw) as i32 + 1, (y + uh) as i32 + 1);
            SetWindowRgn(self.hwnd, Some(rgn), true);
            SetTimer(Some(self.hwnd), TIMER_SETTLE, MORPH_MS + 20, None);
        }
        Ok(())
    }

    fn settle_region(&self) {
        let (x, y, w, h) = self.plate;
        let r = match self.mode {
            Mode::Expanded => 56.0 * self.scale,
            Mode::Notification => 44.0 * self.scale,
            _ => h,
        };
        unsafe {
            let rgn =
                CreateRoundRectRgn(x as i32, y as i32, (x + w) as i32 + 1, (y + h) as i32 + 1, r as i32, r as i32);
            SetWindowRgn(self.hwnd, Some(rgn), true);
        }
    }

    // ------------------------------------------------------------- content

    fn text(&self, sprite: &SpriteVisual, text: &str, style: Style, max: f32) -> Result<(f32, f32)> {
        let Style(font, size, weight, alpha) = style;
        let img = self.comp.graphics.text(
            text,
            &TextStyle {
                font,
                size: size * self.scale,
                weight,
                color: argb(alpha, 255, 255, 255),
                max_width: max.max(1.0),
            },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn render_media(&mut self) {
        if let Err(e) = self.try_render_media() {
            log::warn!("island media: {e}");
        }
    }

    fn try_render_media(&mut self) -> Result<()> {
        let Some(media) = self.media.clone() else { return Ok(()) };
        let s = self.scale;
        let c = self.comp.compositor.clone();

        // Artwork, shared by both layers.
        let key = media.artwork.as_ref().map_or(0, |a| a.key);
        if key != self.art_key {
            self.art_key = key;
            self.art_brush = match &media.artwork {
                Some(a) => Some(self.comp.graphics.image_brush(a.size, a.size, &a.bgra, (96.0 * s) as u32)?),
                None => None,
            };
        }
        let placeholder = c.CreateColorBrushWithColor(argb(50, 255, 255, 255))?;
        for art in [&self.compact.art.visual, &self.expanded.art.visual] {
            match &self.art_brush {
                Some(b) => art.SetBrush(b)?,
                None => art.SetBrush(&placeholder)?,
            }
        }

        // Compact: [art] title [bars]
        let h = self.compact_height() * s;
        let pad = (h - 4.0 * s) / 2.0 - 2.0 * s;
        let art = h - 8.0 * s;
        self.compact.art.set_rect(4.0 * s + pad / 2.0, 4.0 * s, art, art, 6.0 * s)?;
        let title =
            if media.artist.is_empty() { media.title.clone() } else { format!("{} · {}", media.title, media.artist) };
        let tx = 4.0 * s + pad / 2.0 + art + 9.0 * s;
        let (tw, th) = self.text(
            &self.compact.title,
            &title,
            Style(TEXT_FONT, 12.0, Weight::SemiBold, 235),
            COMPACT_TITLE_MAX * s,
        )?;
        self.compact.title.SetOffset(Vector3 { x: tx.round(), y: ((h - th) / 2.0).round(), z: 0.0 })?;
        let bars_x = tx + tw + 10.0 * s;
        let (bw, bh, gap) = (2.5 * s, 12.0 * s, 2.5 * s);
        for (i, bar) in self.compact.bars.iter().enumerate() {
            bar.SetSize(Vector2 { x: bw, y: bh })?;
            bar.SetCenterPoint(Vector3 { x: bw / 2.0, y: bh, z: 0.0 })?;
            bar.SetOffset(Vector3 {
                x: (bars_x + i as f32 * (bw + gap)).round(),
                y: ((h - bh) / 2.0).round(),
                z: 0.0,
            })?;
        }
        self.compact_w = (bars_x + 3.0 * bw + 2.0 * gap + 14.0 * s).ceil();

        // Expanded: big art left, text and controls right.
        let ew = self.cfg.expanded_width * s;
        let m = 18.0 * s;
        let big = ART * s;
        self.expanded.art.set_rect(m, m, big, big, 14.0 * s)?;
        let col = m + big + 16.0 * s;
        let col_w = ew - col - m;
        let (_, t1) =
            self.text(&self.expanded.title, &media.title, Style(TEXT_FONT, 15.0, Weight::SemiBold, 245), col_w)?;
        self.expanded.title.SetOffset(Vector3 { x: col, y: m + 2.0 * s, z: 0.0 })?;
        let artist = if media.album.is_empty() || media.album == media.title {
            media.artist.clone()
        } else {
            format!("{} — {}", media.artist, media.album)
        };
        let (_, t2) = self.text(&self.expanded.artist, &artist, Style(TEXT_FONT, 12.5, Weight::Regular, 175), col_w)?;
        self.expanded.artist.SetOffset(Vector3 { x: col, y: m + 2.0 * s + t1 + 1.0 * s, z: 0.0 })?;
        self.text(&self.expanded.app, &media.app_name(), Style(TEXT_FONT, 11.0, Weight::Regular, 120), col_w)?;
        self.expanded.app.SetOffset(Vector3 { x: col, y: m + 4.0 * s + t1 + t2, z: 0.0 })?;

        self.buttons.retain(|b| b.4 == Button::VolumeTrack);
        self.buttons.push((m, m, m + big, m + big, Button::Source));
        let glyphs = [
            (&self.expanded.prev, GLYPH_PREV, media.can_previous, Button::Previous, 16.0),
            (
                &self.expanded.play,
                if media.playing { GLYPH_PAUSE } else { GLYPH_PLAY },
                media.can_play_pause,
                Button::PlayPause,
                22.0,
            ),
            (&self.expanded.next, GLYPH_NEXT, media.can_next, Button::Next, 16.0),
        ];
        let slot = col_w / 3.0;
        let row_center = m + big - 16.0 * s;
        for (i, (sprite, glyph, enabled, button, size)) in glyphs.into_iter().enumerate() {
            let alpha = if enabled { 240 } else { 70 };
            let (gw, gh) =
                self.text(sprite, &glyph.to_string(), Style(ICON_FONT, size, Weight::Regular, alpha), 64.0 * s)?;
            let cx = col + slot * (i as f32 + 0.5);
            sprite.SetOffset(Vector3 { x: (cx - gw / 2.0).round(), y: (row_center - gh / 2.0).round(), z: 0.0 })?;
            if enabled {
                self.buttons.push((
                    cx - slot / 2.0,
                    row_center - 20.0 * s,
                    cx + slot / 2.0,
                    row_center + 20.0 * s,
                    button,
                ));
            }
        }
        Ok(())
    }

    /// Equalizer bars dance while music plays (animated by the compositor).
    fn set_bars_playing(&self, playing: bool) -> Result<()> {
        let c = &self.comp.compositor;
        for (i, bar) in self.compact.bars.iter().enumerate() {
            bar.StopAnimation(h!("Scale"))?;
            if playing {
                let a = c.CreateVector3KeyFrameAnimation()?;
                let lo = Vector3 { x: 1.0, y: 0.3, z: 1.0 };
                let hi = Vector3 { x: 1.0, y: 1.0, z: 1.0 };
                a.InsertKeyFrame(0.0, lo)?;
                a.InsertKeyFrame(0.5, hi)?;
                a.InsertKeyFrame(1.0, lo)?;
                a.SetDuration(TimeSpan { duration: [4_600_000, 6_100_000, 5_300_000][i] })?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                bar.StartAnimation(h!("Scale"), &a)?;
            } else {
                bar.SetScale(Vector3 { x: 1.0, y: 0.3, z: 1.0 })?;
            }
        }
        Ok(())
    }

    fn volume_glyph(&self) -> char {
        if self.muted || self.level <= 0.0 {
            GLYPH_MUTE
        } else {
            GLYPH_VOLUME[((self.level * 3.0).ceil() as usize).min(3)]
        }
    }

    /// Volume row at the bottom of the media card; click the bar to set it.
    fn render_card_volume(&mut self) -> Result<()> {
        let s = self.scale;
        let ew = self.cfg.expanded_width * s;
        let m = 18.0 * s;
        let row = m + ART * s + 12.0 * s;
        let row_h = (EXPANDED_H * s - m) - row;
        let cy = row + row_h / 2.0;
        let e = &self.expanded;
        let (gw, gh) = self.text(
            &e.vol_icon,
            &self.volume_glyph().to_string(),
            Style(ICON_FONT, 13.0, Weight::Regular, 220),
            40.0 * s,
        )?;
        e.vol_icon.SetOffset(Vector3 { x: m, y: (cy - gh / 2.0).round(), z: 0.0 })?;
        let pct = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
        let (pw, ph) =
            self.text(&e.vol_pct, &pct.to_string(), Style(TEXT_FONT, 11.5, Weight::SemiBold, 200), 40.0 * s)?;
        e.vol_pct.SetOffset(Vector3 { x: (ew - m - pw).round(), y: (cy - ph / 2.0).round(), z: 0.0 })?;
        let tx = m + gw.max(16.0 * s) + 10.0 * s;
        let tw = ew - m - 30.0 * s - tx;
        let th = 4.0 * s;
        e.vol_track.set_rect(tx, (cy - th / 2.0).round(), tw, th, th / 2.0)?;
        e.vol_fill.set_rect(tx, (cy - th / 2.0).round(), (tw * pct as f32 / 100.0).max(th), th, th / 2.0)?;
        self.buttons.retain(|b| b.4 != Button::VolumeTrack);
        self.buttons.push((tx - 6.0 * s, cy - 10.0 * s, tx + tw + 6.0 * s, cy + 10.0 * s, Button::VolumeTrack));
        Ok(())
    }

    fn render_volume(&mut self) {
        if let Err(e) = self.try_render_volume() {
            log::warn!("island volume: {e}");
        }
    }

    fn try_render_volume(&mut self) -> Result<()> {
        self.render_card_volume()?;
        let s = self.scale;
        let h = self.compact_height() * s;
        let glyph = self.volume_glyph();
        let (gw, gh) = self.text(
            &self.volume_layer.icon,
            &glyph.to_string(),
            Style(ICON_FONT, 14.0, Weight::Regular, 240),
            40.0 * s,
        )?;
        let x0 = 14.0 * s;
        self.volume_layer.icon.SetOffset(Vector3 { x: x0, y: ((h - gh) / 2.0).round(), z: 0.0 })?;
        let pct = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
        let (pw, ph) = self.text(
            &self.volume_layer.percent,
            &pct.to_string(),
            Style(TEXT_FONT, 12.0, Weight::SemiBold, 235),
            40.0 * s,
        )?;
        let w = VOLUME_W * s;
        self.volume_layer.percent.SetOffset(Vector3 {
            x: (w - 14.0 * s - pw).round(),
            y: ((h - ph) / 2.0).round(),
            z: 0.0,
        })?;
        let tx = x0 + gw.max(16.0 * s) + 10.0 * s;
        let tw = w - tx - 14.0 * s - 26.0 * s - 8.0 * s;
        let th = 4.0 * s;
        let ty = ((h - th) / 2.0).round();
        self.volume_layer.track.set_rect(tx, ty, tw, th, th / 2.0)?;
        self.volume_layer.fill.set_rect(tx, ty, (tw * pct as f32 / 100.0).max(th), th, th / 2.0)?;
        Ok(())
    }

    // --------------------------------------------------------------- input

    fn cursor_inside(&self) -> bool {
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let (x, y, w, h) = self.plate;
        let (px, py) = ((pt.x - rc.left) as f32, (pt.y - rc.top) as f32);
        px >= x && px <= x + w && py >= y - 2.0 && py <= y + h
    }

    fn start_polling(&mut self) {
        if !self.polling {
            self.polling = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_POLL, POLL_MS, None);
            }
        }
    }

    fn poll(&mut self) {
        if self.cursor_inside() {
            self.outside_since = None;
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_EXPAND);
        }
        if self.want_expanded {
            let since = *self.outside_since.get_or_insert_with(Instant::now);
            if since.elapsed().as_millis() < COLLAPSE_AFTER_MS {
                return;
            }
            self.want_expanded = false;
            self.apply_mode(false);
        }
        self.outside_since = None;
        self.polling = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_POLL);
        }
    }

    fn on_mouse_move(&mut self) {
        self.start_polling();
        if self.mode == Mode::Compact && !self.want_expanded {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_EXPAND, EXPAND_DELAY_MS, None);
            }
        }
    }

    fn on_click(&mut self, x: f32, y: f32) {
        if self.mode == Mode::Notification {
            // Open the sender and clear the notification.
            if let Some(t) = self.toasts.pop_front() {
                if let Some(path) = &t.reveal {
                    launch::show_in_folder(path);
                } else {
                    if !t.app_id.is_empty() {
                        launch::open(&format!("shell:AppsFolder\\{}", t.app_id), None);
                    }
                    if let Some(n) = &self.notifications {
                        n.dismiss(t.id);
                    }
                }
            }
            self.next_toast();
            return;
        }
        if self.mode != Mode::Expanded {
            if self.media.is_some() {
                self.want_expanded = true;
                self.apply_mode(false);
            }
            return;
        }
        let (px, py) = (x - self.plate.0, y - self.plate.1);
        let Some(&(x0, _, x1, _, button)) =
            self.buttons.iter().find(|(x0, y0, x1, y1, _)| px >= *x0 && px <= *x1 && py >= *y0 && py <= *y1)
        else {
            return;
        };
        let send = |c| {
            if let Some(m) = &self.media_service {
                m.send(c);
            }
        };
        match button {
            Button::Previous => send(Command::Previous),
            Button::PlayPause => send(Command::PlayPause),
            Button::Next => send(Command::Next),
            Button::Source => self.activate_source(),
            Button::VolumeTrack => {
                let track = (x1 - x0 - 12.0 * self.scale).max(1.0);
                let level = ((px - x0 - 6.0 * self.scale) / track).clamp(0.0, 1.0);
                if let Some(v) = &self.volume {
                    v.set_level(level);
                }
            }
        }
    }

    /// Brings the playing app to the front, restoring it if minimized.
    fn activate_source(&self) {
        let Some(media) = &self.media else { return };
        let id = media.app_id.to_lowercase();
        let stem = id.strip_suffix(".exe").unwrap_or(&id).to_string();
        let found = windows_list::enumerate().into_iter().find(|w| {
            let exe = std::path::Path::new(&w.exe_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            !exe.is_empty() && exe != "applicationframehost" && (exe == stem || id.contains(&exe))
        });
        match found {
            Some(w) => {
                windows_list::activate(w.handle());
                windows_list::force_foreground(w.handle());
            }
            // Store apps (and anything else Windows knows by app id): asking
            // the shell to open the app activates and restores its window.
            None => {
                launch::open(&format!("shell:AppsFolder\\{}", media.app_id), None);
            }
        }
    }

    fn on_wheel(&mut self, delta: i16) {
        let Some(v) = &self.volume else { return };
        let notches = delta as f32 / 120.0;
        v.set_level(v.level() + notches * self.cfg.volume_step);
    }

    fn on_volume(&mut self, level: f32, muted: bool) {
        if (level - self.level).abs() < 0.001 && muted == self.muted {
            return;
        }
        self.level = level;
        self.muted = muted;
        self.render_volume();
        if !self.cfg.show_volume || self.mode == Mode::Expanded {
            // The open card shows the level in its own row.
            return;
        }
        self.volume_flash = true;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_VOLUME, VOLUME_SHOW_MS, None);
        }
        self.apply_mode(false);
    }

    fn on_notification(&mut self, event: Event) {
        match event {
            Event::Access(Access::Allowed) => log::info!("island: notification access granted"),
            Event::Access(other) => {
                log::info!("island: notifications off ({other:?})");
                self.notifications = None;
            }
            Event::Arrived(toast) => {
                self.toasts.push_back(toast);
                if self.toasts.len() == 1 {
                    self.next_toast();
                }
            }
            Event::Removed(ids) => {
                let showing = self.toasts.front().map(|t| t.id);
                self.toasts.retain(|t| !ids.contains(&t.id));
                if showing != self.toasts.front().map(|t| t.id) {
                    self.next_toast();
                }
            }
        }
    }

    /// Removes notices from Lunar itself that are out of date.
    pub fn retract_local(&mut self, ids: Vec<u32>) {
        self.on_notification(Event::Removed(ids));
    }

    /// Queues a notice from Lunar itself (for example a finished conversion).
    pub fn notify_local(&mut self, toast: Toast) {
        self.on_notification(Event::Arrived(toast));
    }

    /// Shows the first queued notification, or returns to the usual mode.
    fn next_toast(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_NOTIFY);
        }
        if !self.toasts.is_empty() {
            if let Err(e) = self.render_toast() {
                log::warn!("island notification: {e}");
            }
            let ms = (self.cfg.notification_seconds * 1000.0) as u32;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_NOTIFY, ms, None);
            }
        }
        self.apply_mode(true);
    }

    fn render_toast(&mut self) -> Result<()> {
        let Some(t) = self.toasts.front().cloned() else { return Ok(()) };
        let s = self.scale;
        let w = self.cfg.expanded_width * s;
        let h = NOTIFY_H * s;
        let m = 14.0 * s;
        let icon = 40.0 * s;
        let n = &self.notify_layer;
        // The listener's logo is missing for many desktop apps: fall back to
        // the icon the shell shows for the sender's app id.
        let fallback = || {
            (!t.app_id.is_empty())
                .then(|| shell_win::icons::for_shell_item(&format!("shell:AppsFolder\\{}", t.app_id), 64))
                .flatten()
                .map(|p| (p.width, p.height, p.bgra))
        };
        let pixels = t.icon.as_ref().map(|a| (a.size, a.size, a.bgra.clone())).or_else(fallback);
        match pixels {
            Some((pw, ph, bgra)) => {
                let brush = self.comp.graphics.image_brush(pw, ph, &bgra, icon as u32)?;
                n.icon.visual.SetBrush(&brush)?;
            }
            None => {
                n.icon.visual.SetBrush(&self.comp.compositor.CreateColorBrushWithColor(argb(50, 255, 255, 255))?)?
            }
        }
        n.icon.set_rect(m, (h - icon) / 2.0, icon, icon, 10.0 * s)?;
        let x = m + icon + 12.0 * s;
        let max = w - x - m;
        let (_, ah) = self.text(&n.app, &t.app_name, Style(TEXT_FONT, 11.0, Weight::Regular, 150), max)?;
        let (_, th) = self.text(&n.title, &t.title, Style(TEXT_FONT, 13.0, Weight::SemiBold, 245), max)?;
        let body = t.body.replace('\n', "  ·  ");
        let (_, bh) = self.text(&n.body, &body, Style(TEXT_FONT, 12.0, Weight::Regular, 185), max)?;
        n.body.SetIsVisible(!body.is_empty())?;
        let total = ah + th + if body.is_empty() { 0.0 } else { bh };
        let top = ((h - total) / 2.0).round();
        n.app.SetOffset(Vector3 { x, y: top, z: 0.0 })?;
        n.title.SetOffset(Vector3 { x, y: top + ah, z: 0.0 })?;
        n.body.SetOffset(Vector3 { x, y: top + ah + th, z: 0.0 })?;
        Ok(())
    }

    fn on_media(&mut self, media: Option<MediaInfo>) {
        let had = self.media.is_some();
        self.media = media;
        if self.media.is_none() {
            self.want_expanded = false;
        }
        self.render_media();
        // The compact width depends on the title: re-apply even in the same mode.
        self.apply_mode(had != self.media.is_some() || matches!(self.mode, Mode::Compact | Mode::Expanded));
    }

    // ------------------------------------------------------------ plumbing

    /// Hides the island while a full-screen app is in front.
    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden != self.hidden_for_fullscreen {
            self.hidden_for_fullscreen = hidden;
            self.apply_mode(false);
        }
    }

    pub fn apply_config(&mut self, cfg: IslandConfig, bar_height: f32) {
        let restart_volume = cfg.show_volume != self.cfg.show_volume;
        self.cfg = cfg;
        self.bar_height = bar_height;
        match Self::make_glass(&self.comp.compositor, &self.cfg) {
            Ok(glass) => {
                if let Ok(children) = self._win.root.Children() {
                    let _ = children.Remove(&self.glass.visual);
                    let _ = children.InsertAtBottom(&glass.visual);
                }
                for layer in [&self.compact.root, &self.expanded.root, &self.volume_layer.root, &self.notify_layer.root]
                {
                    let _ = self.glass.visual.Children().and_then(|c| c.Remove(layer));
                    let _ = glass.visual.Children().and_then(|c| c.InsertAtTop(layer));
                }
                self.glass = glass;
            }
            Err(e) => log::error!("island glass: {e}"),
        }
        if restart_volume {
            self.volume = None;
        }
        self.start_services();
        self.layout_window();
    }

    pub fn on_display_change(&mut self) {
        self.art_key = 0;
        self.layout_window();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_ISLAND_MEDIA => {
                // SAFETY: posted by the media thread with a leaked box.
                let media = *unsafe { Box::from_raw(lparam.0 as *mut Option<MediaInfo>) };
                self.on_media(media);
            }
            WM_ISLAND_NOTIFY => {
                // SAFETY: posted by the notification thread with a leaked box.
                let event = *unsafe { Box::from_raw(lparam.0 as *mut Event) };
                self.on_notification(event);
            }
            WM_RBUTTONUP if self.mode == Mode::Notification => {
                // Right click: dismiss without opening.
                if let Some(t) = self.toasts.pop_front() {
                    if let Some(n) = self.notifications.as_ref().filter(|_| t.reveal.is_none()) {
                        n.dismiss(t.id);
                    }
                }
                self.next_toast();
            }
            WM_ISLAND_VOLUME => self.on_volume(wparam.0 as f32 / 1000.0, lparam.0 != 0),
            WM_MOUSEMOVE => self.on_mouse_move(),
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                self.on_click(x, y);
            }
            WM_MOUSEWHEEL => self.on_wheel(((wparam.0 >> 16) & 0xFFFF) as u16 as i16),
            WM_TIMER => match wparam.0 {
                TIMER_POLL => self.poll(),
                TIMER_EXPAND => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_EXPAND);
                    }
                    if self.cursor_inside() && self.media.is_some() {
                        self.want_expanded = true;
                        self.apply_mode(false);
                    }
                }
                TIMER_SETTLE => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_SETTLE);
                    }
                    self.settle_region();
                }
                TIMER_NOTIFY => {
                    if self.cursor_inside() {
                        // Keep it while the user reads it.
                        return Some(LRESULT(0));
                    }
                    self.toasts.pop_front();
                    self.next_toast();
                }
                TIMER_VOLUME => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_VOLUME);
                    }
                    self.volume_flash = false;
                    self.apply_mode(false);
                }
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        unsafe {
            for t in [TIMER_POLL, TIMER_EXPAND, TIMER_SETTLE, TIMER_VOLUME, TIMER_NOTIFY] {
                let _ = KillTimer(Some(self.hwnd), t);
            }
        }
        self.media_service = None;
        self.notifications = None;
        self.volume = None;
    }
}
