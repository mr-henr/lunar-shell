//! Control center: drops down from the top bar's Wi-Fi and volume icons with
//! Wi-Fi and Bluetooth toggles, volume and brightness sliders, and a link to
//! the native Quick Settings for everything else (cast, ...). The arrow of
//! each radio tile opens a list beside the panel: the Wi-Fi networks in
//! range (join, disconnect, mobile hotspot) or the paired Bluetooth devices
//! (connect, pair, remove).

use crate::menu::Side;
use crate::pairing::{self, Outcome, Place};
use crate::text::{BODY, CAPTION, CARD_RADIUS, PANEL_RADIUS, SMALL_RADIUS, SOFT, STRONG};
use lunar_core::bluetooth::Kind;
use lunar_core::config::QuickTile;
use lunar_core::i18n::{tr, Lang, Text};
use shell_win::audio::Volume;
use shell_win::controls::{ControlsService, ControlsState, LinkKind, RadioKind, Reach, Request};
use shell_win::pairing::{Pairing, Step};
use shell_win::{keyboard, launch, windows_list};
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOW,
    WM_ACTIVATEAPP, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{ContainerVisual, SpriteVisual};

/// New radio, network and brightness state (`lparam`: `Box<ControlsState>`).
pub const WM_CONTROLS_STATE: u32 = WM_APP + 30;
/// Volume changed (`wparam`: thousandths, `lparam`: 1 if muted).
pub const WM_CONTROLS_VOLUME: u32 = WM_APP + 31;
/// A Bluetooth pairing took a step.
pub const WM_CONTROLS_PAIRING: u32 = WM_APP + 32;

const TIMER_FOCUS: usize = 40;
/// Moves the eclipse of the brightness icon to a new level.
const TIMER_ECLIPSE: usize = 41;
const ECLIPSE_FRAME_MS: u32 = 15;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_WIFI: char = '\u{E701}';
const GLYPH_ETHERNET: char = '\u{E839}';
const GLYPH_CELLULAR: char = '\u{E774}';
const GLYPH_VPN: char = '\u{E72E}';
const GLYPH_WARNING: char = '\u{E7BA}';
const GLYPH_SPEAKER: char = '\u{E7F5}';
const GLYPH_CHECK: char = '\u{E73E}';
const GLYPH_AIRPLANE: char = '\u{E709}';
const GLYPH_QUIET: char = '\u{E708}';
const GLYPH_COPY: char = '\u{E8C8}';
const GLYPH_BLUETOOTH: char = '\u{E702}';
/// The speaker for a level: crossed out at zero or muted, with more waves
/// as it gets louder.
pub fn volume_glyph(level: f32, muted: bool) -> char {
    if muted || level <= 0.0 {
        GLYPH_MUTE
    } else {
        GLYPH_VOLUME[((level * 3.0).ceil() as usize).min(3)]
    }
}

const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_CHEVRON: char = '\u{E76C}';
/// Wi-Fi signal, by bars (none and one bar share the faintest glyph).
const GLYPH_SIGNAL: [char; 5] = ['\u{E872}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
const GLYPH_HOTSPOT: char = '\u{E88A}';
const GLYPH_DISCONNECT: char = '\u{E8CD}';
const GLYPH_ADD: char = '\u{E710}';
const GLYPH_DARK: char = '\u{E771}';
const GLYPH_AWAKE: char = '\u{E823}';
const GLYPH_SNIP: char = '\u{E722}';
const GLYPH_LEFT: char = '\u{E76B}';
const GLYPH_RIGHT: char = '\u{E76C}';
/// Commands of the buttons' menu: show or hide button `n`, move left or right.
const CMD_TILE: usize = 500;
const CMD_TILE_LEFT: usize = 520;
const CMD_TILE_RIGHT: usize = 521;
const CMD_NETWORK: usize = 100;
const CMD_DEVICE: usize = 200;
const CMD_REMOVE: usize = 250;
const CMD_DISCONNECT: usize = 1;
const CMD_HOTSPOT: usize = 2;
const CMD_MORE_NETWORKS: usize = 3;
const CMD_BT_SETTINGS: usize = 4;
const CMD_WIFI_TOGGLE: usize = 5;
const CMD_ETHERNET: usize = 6;
const CMD_VPN: usize = 7;
const CMD_SIGN_IN: usize = 8;
const CMD_DIAGNOSE: usize = 9;
const CMD_SOUND_SETTINGS: usize = 10;
const CMD_HOTSPOT_TOGGLE: usize = 11;
const CMD_COPY_SSID: usize = 12;
const CMD_COPY_PASS: usize = 13;
const CMD_HOTSPOT_SETTINGS: usize = 14;
const CMD_BT_PAIR: usize = 15;
const CMD_BT_ON: usize = 16;
const CMD_OUTPUT: usize = 300;
const CMD_APP: usize = 400;
/// The volumes an app can be set to from the list (0 mutes it).
const APP_LEVELS: [u32; 6] = [100, 75, 50, 25, 10, 0];

// Layout in logical pixels.
const WIDTH: f32 = 372.0;
const PAD: f32 = 16.0;
const TILE_H: f32 = 64.0;
const SMALL_H: f32 = 58.0;
const SLIDER_H: f32 = 36.0;
const FOOTER_H: f32 = 30.0;
/// The brightness icon: a sun with its rays.
const SUN: f32 = 26.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    WiFi,
    Bluetooth,
    /// The arrow of a tile: its list (networks, devices).
    WiFiList,
    BluetoothList,
    Mute,
    VolumeBar,
    /// The arrow beside the volume.
    Sound,
    Hotspot,
    HotspotList,
    Airplane,
    Quiet,
    DarkMode,
    KeepAwake,
    Screenshot,
    BrightnessBar,
    More,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drag {
    Volume,
    Brightness,
}

struct Tile {
    bg: Rounded,
    icon: SpriteVisual,
    label: SpriteVisual,
    sub: SpriteVisual,
    /// The arrow that opens the tile's list.
    more: SpriteVisual,
}

struct Slider {
    icon: SpriteVisual,
    track: Rounded,
    fill: Rounded,
    value: SpriteVisual,
}

/// A Wi-Fi password being typed in the panel.
struct PasswordPrompt {
    ssid: String,
    typed: String,
    /// The last password for this network did not work.
    wrong: bool,
}

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
struct Style(&'static str, f32, Weight, u8);

pub struct ControlCenter {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    lang: Lang,
    glass: Glass,
    wifi: Tile,
    bluetooth: Tile,
    /// The small buttons, one for each kind (`QuickTile::ALL`); those not
    /// chosen are hidden.
    small: Vec<(QuickTile, Tile)>,
    /// The small buttons shown, in order (`[controls] tiles`).
    tiles: Vec<QuickTile>,
    /// A change of the buttons for the host to save.
    tiles_change: Option<Vec<QuickTile>>,
    /// The PC is kept awake by the Stay awake button.
    keep_awake: bool,
    /// Lunar's own Do Not Disturb, as last set; a click asks the host.
    quiet: bool,
    quiet_request: Option<bool>,
    /// The password field, in place of the second row while it is open.
    password: Option<PasswordPrompt>,
    prompt_label: SpriteVisual,
    prompt_text: SpriteVisual,
    prompt_box: Rounded,
    volume_row: Slider,
    brightness_row: Slider,
    /// The side, level and color the brightness icon was last drawn for: a sun that
    /// the moon covers as the screen dims.
    eclipse_drawn: Option<(u32, u32, (u8, u8, u8))>,
    /// The level the icon shows, in percent, on its way to the brightness.
    eclipse_level: Option<f32>,
    more: SpriteVisual,
    /// The arrow beside the volume: outputs and app volumes.
    sound_more: SpriteVisual,
    settings: SpriteVisual,
    service: ControlsService,
    volume: Option<Volume>,
    level: f32,
    muted: bool,
    state: ControlsState,
    /// Brightness shown while dragging, before the service confirms it.
    brightness: Option<u32>,
    /// The brightness a smoke run pretends the screen has.
    pretend: Option<u32>,
    scale: f32,
    width: f32,
    visible: bool,
    shown_at: Instant,
    had_focus: bool,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    /// A line around what the keyboard is on.
    focus_ring: Rounded,
    /// The light over what the mouse is on.
    hover_plate: Rounded,
    hover: Option<Hit>,
    /// The arrow keys chose `hover`, not the mouse; and where the mouse
    /// rests meanwhile.
    keyed: bool,
    mouse: (f32, f32),
    /// Windows was asked to say when the mouse leaves.
    tracking: bool,
    bars: [(f32, f32); 2],
    drag: Option<Drag>,
    /// A list (networks, devices) is open beside the panel.
    in_menu: bool,
    /// A pairing still under way after its menu was dismissed.
    pairing: Option<Pairing>,
    /// Where the pairing menus last opened.
    pair_place: Option<Place>,
    notices: Vec<(String, String)>,
}

impl ControlCenter {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: PANEL_RADIUS, tint: argb(170, 20, 22, 27), edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let layer: ContainerVisual = c.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&layer)?;
        let sprite = || -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            layer.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let tile = || -> Result<Tile> {
            let bg = Rounded::filled_ink(c, &layer, 22)?;
            bg.visual.SetImplicitAnimations(&anim::implicit_scalar(c, anim::FAST_MS, &["Opacity"])?)?;
            Ok(Tile { bg, icon: sprite()?, label: sprite()?, sub: sprite()?, more: sprite()? })
        };
        let slider = || -> Result<Slider> {
            let icon = sprite()?;
            let track = Rounded::filled_ink(c, &layer, 50)?;
            let fill = Rounded::filled_ink(c, &layer, 245)?;
            Ok(Slider { icon, track, fill, value: sprite()? })
        };
        let (wifi, bluetooth) = (tile()?, tile()?);
        let small = QuickTile::ALL.iter().map(|k| Ok((*k, tile()?))).collect::<Result<Vec<_>>>()?;
        let prompt_box = Rounded::filled_ink(c, &layer, 30)?;
        let (prompt_label, prompt_text) = (sprite()?, sprite()?);
        let (volume_row, brightness_row) = (slider()?, slider()?);
        let (more, settings, sound_more) = (sprite()?, sprite()?, sprite()?);
        let hover_plate = Rounded::filled_ink(c, &layer, 24)?;
        hover_plate.visual.SetImplicitAnimations(&anim::implicit_scalar(c, anim::FAST_MS, &["Opacity"])?)?;
        hover_plate.visual.SetOpacity(0.0)?;
        let focus_ring = Rounded::filled(c, &layer, argb(0, 0, 0, 0))?;
        focus_ring.visual.SetOpacity(0.0)?;

        let mut volume = Volume::open().ok();
        let (level, muted) = volume.as_ref().map_or((0.0, false), |v| (v.level(), v.muted()));
        if let Some(v) = volume.as_mut() {
            v.watch(hwnd, WM_CONTROLS_VOLUME);
        }
        Ok(Self {
            hwnd,
            comp: comp.clone(),
            _win: win,
            lang,
            glass,
            wifi,
            bluetooth,
            small,
            tiles: lunar_core::config::ControlsConfig::default().tiles,
            tiles_change: None,
            keep_awake: false,
            quiet: false,
            quiet_request: None,
            password: None,
            prompt_label,
            prompt_text,
            prompt_box,
            volume_row,
            brightness_row,
            eclipse_drawn: None,
            eclipse_level: None,
            more,
            sound_more,
            settings,
            service: ControlsService::start(hwnd, WM_CONTROLS_STATE),
            volume,
            level,
            muted,
            state: ControlsState::default(),
            brightness: None,
            pretend: None,
            scale: 1.0,
            width: 0.0,
            visible: false,
            shown_at: Instant::now(),
            had_focus: false,
            hits: Vec::new(),
            focus_ring,
            hover_plate,
            hover: None,
            keyed: false,
            mouse: (f32::MIN, f32::MIN),
            tracking: false,
            bars: [(0.0, 0.0); 2],
            drag: None,
            in_menu: false,
            pairing: None,
            pair_place: None,
            notices: Vec::new(),
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        if self.visible {
            self.render();
        }
    }

    // ------------------------------------------------------------ show/hide

    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    /// Screen brightness as last read or set; `None` when no screen can
    /// be controlled (or it was not read yet).
    /// The connections, as last read (kept current while hidden too).
    /// The network in use and its state, such as "Casa · Internet".
    pub fn network_text(&self) -> String {
        let (_, name, state) = self.network_tile();
        format!("{name} · {state}")
    }

    pub fn link(&self) -> &shell_win::controls::Link {
        &self.state.link
    }

    pub fn brightness(&self) -> Option<u32> {
        self.brightness.or(self.state.brightness)
    }

    /// Asks the worker to read the radios and the brightness again.
    pub fn refresh(&self) {
        self.service.send(Request::Refresh);
    }

    /// A brightness for the smoke run, whose screen has none.
    pub fn pretend_brightness(&mut self, pct: u32) {
        self.pretend = Some(pct);
        self.state.brightness = Some(pct);
    }

    /// Changes the brightness by `delta` percent (from the top bar).
    pub fn adjust_brightness(&mut self, delta: i32) {
        let Some(now) = self.brightness() else { return };
        let pct = (now as i32 + delta).clamp(0, 100) as u32;
        self.brightness = Some(pct);
        self.state.brightness = Some(pct);
        self.service.send(Request::SetBrightness(pct));
        if self.visible {
            self.render();
        }
    }

    pub fn show(&mut self) {
        self.service.send(Request::Refresh);
        self.service.send(Request::Scan);
        if let Some(v) = &self.volume {
            self.level = v.level();
            self.muted = v.muted();
        }
        self.eclipse_level = None;
        (self.hover, self.keyed) = (None, false);
        self.place();
        self.render();
        self.visible = true;
        self.shown_at = Instant::now();
        self.had_focus = false;
        crate::motion::open(self.hwnd, &self._win.root);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        windows_list::force_foreground(self.hwnd);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_FOCUS, FOCUS_POLL_MS, None);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.password = None;
        self.end_drag();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
            let _ = KillTimer(Some(self.hwnd), TIMER_ECLIPSE);
        }
        let _ = crate::motion::close(self.hwnd, &self._win.root);
    }

    fn check_focus(&mut self) {
        if self.drag.is_some() || self.in_menu {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    fn height(&self) -> f32 {
        let sliders = if self.shows_brightness() { 2.0 } else { 1.0 };
        self.full_height(sliders)
    }

    fn full_height(&self, sliders: f32) -> f32 {
        PAD + TILE_H + 10.0 + self.small_block() + sliders * SLIDER_H + 10.0 + FOOTER_H + 10.0
    }

    /// Rows of small buttons, three a row (one for the password field).
    fn small_rows(&self) -> usize {
        let rows = self.tiles.len().div_ceil(3);
        if self.password.is_some() {
            rows.max(1)
        } else {
            rows
        }
    }

    /// Height of the small buttons with the gap under them, in logical
    /// pixels.
    fn small_block(&self) -> f32 {
        match self.small_rows() {
            0 => 0.0,
            r => r as f32 * SMALL_H + (r - 1) as f32 * 8.0 + 14.0,
        }
    }

    /// The small buttons to show, from `[controls] tiles`.
    pub fn set_tiles(&mut self, tiles: Vec<QuickTile>) {
        if tiles != self.tiles {
            self.tiles = tiles;
            if self.visible {
                self.place();
                self.render();
            }
        }
    }

    /// The buttons were changed from the panel's menu: the host saves them.
    pub fn take_tiles_change(&mut self) -> Option<Vec<QuickTile>> {
        self.tiles_change.take()
    }

    fn shows_brightness(&self) -> bool {
        self.brightness.or(self.state.brightness).is_some()
    }

    fn place(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let s = self.scale;
        // Under the top bar, at the right edge of the work area.
        let work = shell_win::monitors::chosen().work;
        let w = (WIDTH * s).round() as i32;
        let h = (self.full_height(2.0) * s).ceil() as i32;
        let margin = (10.0 * s) as i32;
        self.width = w as f32;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                work.right - w - margin,
                work.top + (8.0 * s) as i32,
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
    }

    // -------------------------------------------------------------- render

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("control center: {e}");
        }
    }

    fn text(&self, sprite: &SpriteVisual, text: &str, style: Style, max: f32) -> Result<(f32, f32)> {
        let Style(font, size, weight, alpha) = style;
        let img = self.comp.graphics.text(
            text,
            &TextStyle {
                font,
                size: size * self.scale,
                weight,
                color: crate::theme::ink(alpha),
                max_width: max.max(1.0),
            },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn at(sprite: &SpriteVisual, x: f32, y: f32) -> Result<()> {
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let w = self.width;
        let pad = PAD * s;
        let h = self.height() * s;
        self.hits.clear();
        self.glass.set_bounds(0.0, 0.0, w, h)?;
        // Glass and window shape share the radius at this display's scale.
        self.glass.set_corner_radius(PANEL_RADIUS * s)?;
        crate::motion::shape(self.hwnd, (0, 0), (w as i32, h as i32), PANEL_RADIUS * s);

        // Toggle tiles.
        let tile_w = (w - 2.0 * pad - 10.0 * s) / 2.0;
        let tile_h = TILE_H * s;
        let no_radio = if self.state.radios_denied { Text::RadiosDenied } else { Text::NoRadio };
        let (net_glyph, net_label, net_sub) = self.network_tile();
        let bt_sub = match self.state.bluetooth {
            None => tr(self.lang, no_radio),
            Some(true) => tr(self.lang, Text::On),
            Some(false) => tr(self.lang, Text::Off),
        };
        // The network tile shows the connection in use (cable or Wi-Fi) and
        // is lit while there is one; it opens the network list, where Wi-Fi
        // is turned on or off.
        let net_on = Some(self.state.link.reach != Reach::None);
        let net_hit = if self.state.radios_denied && net_on == Some(false) { Hit::WiFi } else { Hit::WiFiList };
        let tiles = [
            (0, net_glyph, net_label, net_sub, net_on, net_hit),
            (
                1,
                GLYPH_BLUETOOTH,
                tr(self.lang, Text::Bluetooth).to_string(),
                bt_sub.to_string(),
                self.state.bluetooth,
                Hit::Bluetooth,
            ),
        ];
        for (i, glyph, label, sub, on, hit) in tiles {
            let tile = if i == 0 { &self.wifi } else { &self.bluetooth };
            let x = pad + i as f32 * (tile_w + 10.0 * s);
            let fill = match on {
                Some(true) => crate::theme::active(235),
                Some(false) => crate::theme::ink(26).into(),
                None => crate::theme::ink(12).into(),
            };
            tile.bg.set_fill(&self.comp.compositor, fill)?;
            let _on = crate::theme::over_accent(on == Some(true));
            tile.bg.set_rect(x, pad, tile_w, tile_h, CARD_RADIUS * s)?;
            let alpha = if on.is_some() { STRONG } else { 110 };
            let (_, ih) =
                self.text(&tile.icon, &glyph.to_string(), Style(ICON_FONT, 16.0, Weight::Regular, alpha), 30.0 * s)?;
            Self::at(&tile.icon, x + 14.0 * s, pad + (tile_h - ih) / 2.0)?;
            let tx = x + 42.0 * s;
            let arrow = 26.0 * s;
            // The arrow opens the list: networks while Wi-Fi is on; the
            // Bluetooth list also offers "add a device" while it is off.
            let listed = i == 0 || on.is_some();
            let max = tile_w - 42.0 * s - 10.0 * s - if listed { arrow } else { 0.0 };
            if listed {
                let (aw, ah) = self.text(
                    &tile.more,
                    &GLYPH_CHEVRON.to_string(),
                    Style(ICON_FONT, 11.0, Weight::Regular, 220),
                    arrow,
                )?;
                Self::at(&tile.more, x + tile_w - arrow + (arrow - aw) / 2.0 - 6.0 * s, pad + (tile_h - ah) / 2.0)?;
                let list = if i == 0 { Hit::WiFiList } else { Hit::BluetoothList };
                self.hits.push((x + tile_w - arrow - 12.0 * s, pad, x + tile_w, pad + tile_h, list));
            } else {
                tile.more.SetSize(Vector2 { x: 0.0, y: 0.0 })?;
            }
            let (_, lh) = self.text(&tile.label, &label, Style(TEXT_FONT, BODY, Weight::SemiBold, alpha), max)?;
            let (_, sh) =
                self.text(&tile.sub, &sub, Style(TEXT_FONT, CAPTION, Weight::Regular, alpha.min(SOFT)), max)?;
            let top = pad + (tile_h - lh - sh) / 2.0;
            Self::at(&tile.label, tx, top)?;
            Self::at(&tile.sub, tx, top + lh)?;
            if on.is_some() || self.state.radios_denied {
                self.hits.push((x, pad, x + tile_w, pad + tile_h, hit));
            }
        }

        // Sliders.
        let row_y = pad + tile_h + 10.0 * s;
        self.render_small_row(row_y)?;
        let mut y = row_y + self.small_block() * s;
        let vol_glyph = volume_glyph(self.level, self.muted);
        let vol = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
        self.bars[0] = self.slider(0, y, Some(vol_glyph), vol)?;
        self.hits.push((pad, y, pad + 30.0 * s, y + SLIDER_H * s, Hit::Mute));
        let (x0, x1) = self.bars[0];
        self.hits.push((x0 - 8.0 * s, y, x1 + 8.0 * s, y + SLIDER_H * s, Hit::VolumeBar));
        self.hits.push((x1 + 8.0 * s, y, self.width, y + SLIDER_H * s, Hit::Sound));
        y += SLIDER_H * s;

        let brightness = self.brightness.or(self.state.brightness);
        let row = &self.brightness_row;
        for v in [&row.icon, &row.value, &row.track.visual, &row.fill.visual] {
            v.SetIsVisible(brightness.is_some())?;
        }
        if let Some(b) = brightness {
            self.bars[1] = self.slider(1, y, None, b)?;
            self.render_eclipse(b)?;
            let (x0, x1) = self.bars[1];
            self.hits.push((x0 - 8.0 * s, y, x1 + 8.0 * s, y + SLIDER_H * s, Hit::BrightnessBar));
            y += SLIDER_H * s;
        }

        // Footer.
        y += 10.0 * s;
        let fh = FOOTER_H * s;
        let (mw, mh) = self.text(
            &self.more,
            tr(self.lang, Text::MoreSettings),
            Style(TEXT_FONT, BODY, Weight::Regular, SOFT),
            w / 2.0,
        )?;
        Self::at(&self.more, pad, y + (fh - mh) / 2.0)?;
        self.hits.push((pad - 4.0 * s, y, pad + mw + 4.0 * s, y + fh, Hit::More));
        let (gw, gh) = self.text(
            &self.settings,
            &GLYPH_SETTINGS.to_string(),
            Style(ICON_FONT, 14.0, Weight::Regular, 200),
            30.0 * s,
        )?;
        let gx = w - pad - gw;
        Self::at(&self.settings, gx, y + (fh - gh) / 2.0)?;
        self.hits.push((gx - 8.0 * s, y, w - pad + 4.0 * s, y + fh, Hit::Settings));
        self.place_hover()
    }

    /// Lights what the mouse is on, or rings what the keyboard is on.
    fn place_hover(&self) -> Result<()> {
        let s = self.scale;
        let found = self.hover.and_then(|hover| self.hits.iter().find(|h| h.4 == hover));
        let Some(&(x0, y0, x1, y1, hit)) = found else {
            self.focus_ring.visual.SetOpacity(0.0)?;
            return self.hover_plate.visual.SetOpacity(0.0);
        };
        let c = &self.comp.compositor;
        let tile = matches!(
            hit,
            Hit::WiFi
                | Hit::Bluetooth
                | Hit::Hotspot
                | Hit::Airplane
                | Hit::Quiet
                | Hit::DarkMode
                | Hit::KeepAwake
                | Hit::Screenshot
        );
        // The network tile is a list button whole: its hit is the arrow's.
        let (x0, tile) = if hit == Hit::WiFiList { (PAD * s, true) } else { (x0, tile) };
        let (x1, tile) = if hit == Hit::WiFiList {
            (PAD * s + (self.width - 2.0 * PAD * s - 10.0 * s) / 2.0, tile)
        } else {
            (x1.min(self.width - 6.0 * s), tile)
        };
        let radius = if tile { CARD_RADIUS } else { SMALL_RADIUS } * s;
        if self.keyed {
            self.hover_plate.visual.SetOpacity(0.0)?;
            let clear = argb(0, 0, 0, 0);
            let ring = Fill::Ring { fill: clear, glow: crate::theme::ink(70), core: crate::theme::ink(255) };
            self.focus_ring.set_fill(c, ring)?;
            self.focus_ring.set_rect(x0, y0, x1 - x0, y1 - y0, radius)?;
            return self.focus_ring.visual.SetOpacity(1.0);
        }
        self.focus_ring.visual.SetOpacity(0.0)?;
        // The sliders answer to a drag, not a click: no plate over them.
        if matches!(hit, Hit::VolumeBar | Hit::BrightnessBar) {
            return self.hover_plate.visual.SetOpacity(0.0);
        }
        self.hover_plate.set_rect(x0, y0, x1 - x0, y1 - y0, radius)?;
        self.hover_plate.visual.SetOpacity(1.0)
    }

    fn set_hover(&mut self, hover: Option<Hit>, keyed: bool) {
        if hover == self.hover && keyed == self.keyed {
            return;
        }
        (self.hover, self.keyed) = (hover, keyed);
        if let Err(e) = self.place_hover() {
            log::warn!("control center: {e}");
        }
    }

    fn on_move(&mut self, x: f32, y: f32) {
        if std::mem::replace(&mut self.mouse, (x, y)) == (x, y) {
            return;
        }
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            self.tracking = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
        }
        self.set_hover(self.hit(x, y), false);
    }

    /// Arrows move, and turn a slider they are on; Tab goes in order; Enter
    /// or Space presses.
    fn on_key(&mut self, vk: u16) -> bool {
        use lunar_core::focus::{towards, Direction};
        let direction = match vk {
            k if k == VK_LEFT.0 => Some(Direction::Left),
            k if k == VK_RIGHT.0 => Some(Direction::Right),
            k if k == VK_UP.0 => Some(Direction::Up),
            k if k == VK_DOWN.0 => Some(Direction::Down),
            _ => None,
        };
        let n = self.hits.len();
        let now = self.hover.filter(|_| self.keyed).and_then(|h| self.hits.iter().position(|x| x.4 == h));
        let next = match (direction, vk) {
            (Some(side @ (Direction::Left | Direction::Right)), _)
                if self.keyed && matches!(self.hover, Some(Hit::VolumeBar | Hit::BrightnessBar)) =>
            {
                self.nudge(self.hover, if side == Direction::Left { -0.05 } else { 0.05 });
                return true;
            }
            (Some(direction), _) => match now {
                Some(i) => {
                    let areas: Vec<_> = self.hits.iter().map(|h| (h.0, h.1, h.2, h.3)).collect();
                    towards(&areas, i, direction)
                }
                None => Some(0),
            },
            (None, k) if k == VK_TAB.0 && n > 0 => {
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                Some(match (now, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                })
            }
            (None, k) if (k == VK_RETURN.0 || k == VK_SPACE.0) && now.is_some() => {
                self.press(self.hover);
                return true;
            }
            _ => return false,
        };
        if let Some(h) = next.and_then(|i| self.hits.get(i)).map(|h| h.4) {
            self.set_hover(Some(h), true);
        }
        true
    }

    /// Draws the brightness icon for `value`: the whole sun at 100%, a total
    /// eclipse at 0. The moon glides to a new level.
    fn render_eclipse(&mut self, value: u32) -> Result<()> {
        let target = value as f32;
        let level = match self.eclipse_level {
            Some(from) if crate::theme::animations() && (target - from).abs() > 0.5 => {
                // Again until it gets there: the same timer, restarted.
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_ECLIPSE, ECLIPSE_FRAME_MS, None);
                }
                from + (target - from) * 0.25
            }
            _ => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_ECLIPSE);
                }
                target
            }
        };
        self.eclipse_level = Some(level);
        let side = self.eclipse_side();
        let ink = crate::theme::ink(255);
        let look = (side, level.round() as u32, (ink.R, ink.G, ink.B));
        if self.eclipse_drawn != Some(look) {
            let px = lunar_core::moon::sun_eclipse(side, f64::from(level) / 100.0, look.2);
            let icon = &self.brightness_row.icon;
            icon.SetBrush(&self.comp.graphics.image_brush(side, side, &px, side)?)?;
            icon.SetSize(Vector2 { x: side as f32, y: side as f32 })?;
            self.eclipse_drawn = Some(look);
        }
        Ok(())
    }

    /// Side of the brightness picture, with the room the moon comes in from.
    fn eclipse_side(&self) -> u32 {
        (SUN * self.scale * lunar_core::moon::ECLIPSE_REACH as f32 / 50.0).round().max(8.0) as u32
    }

    /// Lays out slider `index` at `y`; returns the bar's horizontal extent.
    fn slider(&self, index: usize, y: f32, glyph: Option<char>, value: u32) -> Result<(f32, f32)> {
        let s = self.scale;
        let row = if index == 0 { &self.volume_row } else { &self.brightness_row };
        let (w, pad, h) = (self.width, PAD * s, SLIDER_H * s);
        let cy = y + h / 2.0;
        match glyph {
            Some(glyph) => {
                let style = Style(ICON_FONT, 15.0, Weight::Regular, 235);
                let (_, ih) = self.text(&row.icon, &glyph.to_string(), style, 30.0 * s)?;
                Self::at(&row.icon, pad + 2.0 * s, cy - ih / 2.0)?;
            }
            // Drawn by `render_eclipse`; centered under the volume's icon.
            None => {
                let half = self.eclipse_side() as f32 / 2.0;
                Self::at(&row.icon, pad + 9.5 * s - half, cy - half)?;
            }
        }
        // The volume row ends with an arrow to the outputs and app volumes.
        let arrow = if index == 0 { 22.0 * s } else { 0.0 };
        if index == 0 {
            let (aw, ah) = self.text(
                &self.sound_more,
                &GLYPH_CHEVRON.to_string(),
                Style(ICON_FONT, 11.0, Weight::Regular, 220),
                arrow,
            )?;
            Self::at(&self.sound_more, w - pad - aw, cy - ah / 2.0)?;
        }
        let (vw, vh) =
            self.text(&row.value, &value.to_string(), Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG), 40.0 * s)?;
        Self::at(&row.value, w - pad - arrow - vw, cy - vh / 2.0)?;
        let x0 = pad + 36.0 * s;
        let x1 = w - pad - arrow - 36.0 * s;
        let th = 6.0 * s;
        row.track.set_rect(x0, (cy - th / 2.0).round(), x1 - x0, th, th / 2.0)?;
        row.fill.set_rect(x0, (cy - th / 2.0).round(), ((x1 - x0) * value as f32 / 100.0).max(th), th, th / 2.0)?;
        Ok((x0, x1))
    }

    // --------------------------------------------------------------- input

    /// Screen point on the panel's left edge, `y` pixels down.
    fn beside(&self, y: f32) -> POINT {
        let mut rc = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut rc);
        }
        POINT { x: rc.left, y: rc.top + y as i32 }
    }

    /// Opens one of the lists beside the panel and returns the choice.
    fn list(&mut self, entries: Vec<crate::menu::Entry>, tile_y: f32) -> Option<usize> {
        let at = self.beside(tile_y);
        let work = shell_win::monitors::chosen().work;
        self.in_menu = true;
        let chosen = crate::menu::show(&self.comp, entries, at, crate::menu::Side::Left, work);
        self.in_menu = false;
        chosen
    }

    /// Glyph, title and subtitle of the network tile.
    fn network_tile(&self) -> (char, String, String) {
        let lang = self.lang;
        let link = &self.state.link;
        let glyph = match link.kind {
            LinkKind::Ethernet => GLYPH_ETHERNET,
            LinkKind::WiFi => GLYPH_SIGNAL[usize::from(link.bars.min(4))],
            LinkKind::Cellular => GLYPH_CELLULAR,
            LinkKind::None => GLYPH_WIFI,
        };
        let title = match link.kind {
            LinkKind::Ethernet => "Ethernet".to_string(),
            LinkKind::WiFi => link.ssid.clone().unwrap_or_else(|| link.name.clone()),
            LinkKind::Cellular => link.name.clone(),
            LinkKind::None if self.state.wifi.is_some() => "Wi-Fi".to_string(),
            LinkKind::None => tr(lang, Text::Network).to_string(),
        };
        let sub = match link.reach {
            Reach::Internet => tr(lang, Text::Internet),
            Reach::Local => tr(lang, Text::NoInternet),
            Reach::SignIn => tr(lang, Text::SignIn),
            Reach::None => match self.state.wifi {
                None if self.state.radios_denied => tr(lang, Text::RadiosDenied),
                Some(false) => tr(lang, Text::Off),
                _ => tr(lang, Text::NotConnected),
            },
        };
        (glyph, title, sub.to_string())
    }

    fn wifi_menu(&mut self) {
        use crate::menu::Entry;
        let lang = self.lang;
        let link = self.state.link.clone();
        let wifi = self.state.wifi;
        let reach_text = |reach: Reach| match reach {
            Reach::Internet => tr(lang, Text::Internet),
            Reach::Local => tr(lang, Text::NoInternet),
            Reach::SignIn => tr(lang, Text::SignIn),
            Reach::None => tr(lang, Text::NotConnected),
        };
        let (_, title, note) = self.network_tile();
        let mut entries = vec![Entry::Header {
            icon: None,
            title: tr(lang, Text::Network).into(),
            note: Some(format!("{title} · {note}")),
        }];
        // Every connection, so a cable and Wi-Fi are never mixed up.
        if link.wired {
            let reach =
                if link.kind == LinkKind::Ethernet { reach_text(link.reach) } else { tr(lang, Text::Connected) };
            entries.push(Entry::item(CMD_ETHERNET, GLYPH_ETHERNET, &format!("Ethernet · {reach}")));
        }
        let wifi_label = match (wifi, &link.ssid) {
            (Some(true), Some(ssid)) => format!("Wi-Fi · {ssid}"),
            (Some(true), None) => format!("Wi-Fi · {}", tr(lang, Text::WifiNoNetwork)),
            (Some(false), _) => {
                format!("Wi-Fi · {} ({})", tr(lang, Text::Off).to_lowercase(), tr(lang, Text::TurnOn).to_lowercase())
            }
            (None, _) => format!(
                "Wi-Fi · {}",
                tr(lang, if self.state.radios_denied { Text::RadiosDenied } else { Text::NoRadio })
            ),
        };
        let wifi_glyph = if link.ssid.is_some() { GLYPH_SIGNAL[usize::from(link.bars.min(4))] } else { GLYPH_WIFI };
        entries.push(Entry::item(CMD_WIFI_TOGGLE, wifi_glyph, &wifi_label));
        if link.vpn {
            entries.push(Entry::item(CMD_VPN, GLYPH_VPN, tr(lang, Text::VpnOn)));
        }
        // Something stands between the PC and the internet: say what.
        match link.reach {
            Reach::SignIn => entries.push(Entry::item(CMD_SIGN_IN, GLYPH_WARNING, tr(lang, Text::SignIn))),
            Reach::Local => entries.push(Entry::item(CMD_DIAGNOSE, GLYPH_WARNING, tr(lang, Text::NoInternet))),
            _ => {}
        }
        if wifi == Some(true) {
            entries.push(Entry::Line);
            if self.state.networks.is_empty() {
                entries.push(Entry::item(0, GLYPH_WIFI, tr(lang, Text::Searching)).disabled(true));
            }
        }
        // The joined network first.
        let mut networks = if wifi == Some(true) { self.state.networks.clone() } else { Vec::new() };
        networks.sort_by_key(|n| !n.connected);
        for (i, n) in networks.iter().take(12).enumerate() {
            let mut label = n.ssid.clone();
            if n.connected {
                label = format!("{label} · {}", tr(lang, Text::Connected));
            } else if !n.secured {
                label = format!("{label} · {}", tr(lang, Text::OpenNetwork));
            }
            entries.push(Entry::item(CMD_NETWORK + i, GLYPH_SIGNAL[usize::from(n.bars.min(4))], &label));
        }
        entries.push(Entry::Line);
        if networks.iter().any(|n| n.connected) {
            entries.push(Entry::item(CMD_DISCONNECT, GLYPH_DISCONNECT, tr(lang, Text::Disconnect)));
        }
        if let Some(on) = self.state.hotspot {
            let state = tr(lang, if on { Text::On } else { Text::Off });
            entries.push(Entry::item(CMD_HOTSPOT, GLYPH_HOTSPOT, &format!("{}: {state}", tr(lang, Text::Hotspot))));
        }
        entries.push(Entry::item(CMD_MORE_NETWORKS, GLYPH_SETTINGS, tr(lang, Text::MoreNetworks)));
        let open = |this: &mut Self, uri: &str| {
            this.hide();
            launch::open(uri, None);
        };
        match self.list(entries, PAD * self.scale + TILE_H * self.scale / 2.0) {
            Some(CMD_DISCONNECT) => self.service.send(Request::Disconnect),
            Some(CMD_HOTSPOT) => {
                let on = self.state.hotspot == Some(true);
                self.service.send(Request::SetHotspot(!on));
            }
            Some(CMD_WIFI_TOGGLE) => match wifi {
                Some(on) => {
                    self.state.wifi = Some(!on);
                    self.service.send(Request::SetRadio(RadioKind::WiFi, !on));
                    self.render();
                }
                None if self.state.radios_denied => open(self, "ms-settings:privacy-radios"),
                None => {}
            },
            Some(CMD_ETHERNET) => open(self, "ms-settings:network-ethernet"),
            Some(CMD_VPN) => open(self, "ms-settings:network-vpn"),
            // Windows' own probe page: a network that wants a sign-in
            // redirects it to its login page.
            Some(CMD_SIGN_IN) => open(self, "http://www.msftconnecttest.com/redirect"),
            Some(CMD_DIAGNOSE) => open(self, "ms-settings:network-status"),
            Some(CMD_MORE_NETWORKS) => open(self, "ms-availablenetworks:"),
            Some(n) if n >= CMD_NETWORK => {
                if let Some(net) = networks.get(n - CMD_NETWORK).filter(|net| !net.connected) {
                    self.service.send(Request::Connect(net.ssid.clone()));
                }
            }
            _ => {}
        }
    }

    /// Airplane mode, as Windows shows it: every radio off.
    fn airplane(&self) -> bool {
        self.state.wifi == Some(false) && self.state.bluetooth != Some(true)
    }

    /// Lunar's own Do Not Disturb was switched here (once).
    pub fn take_quiet_request(&mut self) -> Option<bool> {
        self.quiet_request.take()
    }

    /// Lunar's own Do Not Disturb, for its tile.
    pub fn set_quiet(&mut self, on: bool) {
        if on != self.quiet {
            self.quiet = on;
            if self.visible {
                self.render();
            }
        }
    }

    /// Hotspot, airplane mode and Do Not Disturb, as smaller tiles.
    fn render_small_row(&mut self, y: f32) -> Result<()> {
        let s = self.scale;
        let zero = Vector2 { x: 0.0, y: 0.0 };
        let prompting = self.password.is_some();
        // Hidden buttons, and all of them while the password is typed.
        for (kind, tile) in &self.small {
            if prompting || !self.tiles.contains(kind) {
                for v in [&tile.bg.visual, &tile.icon, &tile.label, &tile.sub, &tile.more] {
                    v.SetSize(zero)?;
                }
            }
        }
        if prompting {
            return self.render_prompt(y);
        }
        for v in [&self.prompt_box.visual, &self.prompt_label, &self.prompt_text] {
            v.SetSize(zero)?;
        }
        let lang = self.lang;
        let (pad, gap) = (PAD * s, 8.0 * s);
        let tw = (self.width - 2.0 * pad - 2.0 * gap) / 3.0;
        let th = SMALL_H * s;
        let airplane = self.state.wifi.map(|_| self.airplane());
        let dark = !shell_win::prefs::read().light;
        let mut hits = Vec::new();
        for (n, kind) in self.tiles.iter().enumerate() {
            let Some((_, tile)) = self.small.iter().find(|(k, _)| k == kind) else { continue };
            let (glyph, label, on, hit): (char, &str, Option<bool>, Hit) = match kind {
                QuickTile::Hotspot => (GLYPH_HOTSPOT, tr(lang, Text::HotspotShort), self.state.hotspot, Hit::Hotspot),
                QuickTile::Airplane => (GLYPH_AIRPLANE, tr(lang, Text::Airplane), airplane, Hit::Airplane),
                QuickTile::Quiet => (GLYPH_QUIET, tr(lang, Text::DoNotDisturb), Some(self.quiet), Hit::Quiet),
                QuickTile::DarkMode => (GLYPH_DARK, tile_name(lang, *kind), Some(dark), Hit::DarkMode),
                QuickTile::KeepAwake => (GLYPH_AWAKE, tile_name(lang, *kind), Some(self.keep_awake), Hit::KeepAwake),
                QuickTile::Screenshot => (GLYPH_SNIP, tile_name(lang, *kind), Some(false), Hit::Screenshot),
            };
            let x = pad + (n % 3) as f32 * (tw + gap);
            let ty = y + (n / 3) as f32 * (th + gap);
            let fill = match on {
                Some(true) => crate::theme::active(235),
                Some(false) => crate::theme::ink(26).into(),
                None => crate::theme::ink(12).into(),
            };
            tile.bg.set_fill(&self.comp.compositor, fill)?;
            let _on = crate::theme::over_accent(on == Some(true));
            tile.bg.set_rect(x, ty, tw, th, CARD_RADIUS * s)?;
            let alpha = if on.is_some() { STRONG } else { 110 };
            let (iw, _) =
                self.text(&tile.icon, &glyph.to_string(), Style(ICON_FONT, 15.0, Weight::Regular, alpha), 30.0 * s)?;
            Self::at(&tile.icon, x + (tw - iw) / 2.0, ty + 11.0 * s)?;
            let (lw, lh) =
                self.text(&tile.label, label, Style(TEXT_FONT, CAPTION, Weight::SemiBold, alpha), tw - 12.0 * s)?;
            Self::at(&tile.label, x + (tw - lw) / 2.0, ty + th - lh - 9.0 * s)?;
            tile.sub.SetSize(zero)?;
            // The hotspot's arrow shows its network, password and devices.
            if *kind == QuickTile::Hotspot && on.is_some() {
                let (aw, _) = self.text(
                    &tile.more,
                    &GLYPH_CHEVRON.to_string(),
                    Style(ICON_FONT, 9.0, Weight::Regular, 220),
                    20.0 * s,
                )?;
                Self::at(&tile.more, x + tw - aw - 9.0 * s, ty + 9.0 * s)?;
                hits.push((x + tw - 30.0 * s, ty, x + tw, ty + th * 0.55, Hit::HotspotList));
            } else {
                tile.more.SetSize(zero)?;
            }
            if on.is_some() {
                hits.push((x, ty, x + tw, ty + th, hit));
            }
        }
        self.hits.extend(hits);
        Ok(())
    }

    /// The small button under (x, y), for the buttons' menu.
    fn tile_at(&self, x: f32, y: f32) -> Option<QuickTile> {
        let s = self.scale;
        let (pad, gap) = (PAD * s, 8.0 * s);
        let tw = (self.width - 2.0 * pad - 2.0 * gap) / 3.0;
        let th = SMALL_H * s;
        let top = (PAD + TILE_H + 10.0) * s;
        if self.password.is_some() || x < pad || y < top {
            return None;
        }
        let (col, row) = (((x - pad) / (tw + gap)) as usize, ((y - top) / (th + gap)) as usize);
        (col < 3).then(|| self.tiles.get(row * 3 + col).copied()).flatten()
    }

    /// Right click: choose the small buttons and their order.
    fn tiles_menu(&mut self, x: f32, y: f32) {
        use crate::menu::Entry;
        let lang = self.lang;
        let w = |en: &'static str, pt: &'static str| if lang == Lang::PtBr { pt } else { en };
        let under = self.tile_at(x, y);
        let mut entries = vec![
            Entry::Header {
                icon: None,
                title: w("Quick buttons", "Botões rápidos").to_string(),
                note: Some(w("Choose what shows here", "Escolha o que aparece aqui").to_string()),
            },
            Entry::Line,
        ];
        if let Some(t) = under {
            let i = self.tiles.iter().position(|k| *k == t).unwrap_or(0);
            if i > 0 {
                entries.push(Entry::item(CMD_TILE_LEFT, GLYPH_LEFT, w("Move left", "Mover para a esquerda")));
            }
            if i + 1 < self.tiles.len() {
                entries.push(Entry::item(CMD_TILE_RIGHT, GLYPH_RIGHT, w("Move right", "Mover para a direita")));
            }
            entries.push(Entry::Line);
        }
        for (n, kind) in QuickTile::ALL.iter().enumerate() {
            let shown = self.tiles.contains(kind);
            entries.push(Entry::item(
                CMD_TILE + n,
                if shown { GLYPH_CHECK } else { GLYPH_ADD },
                tile_name(lang, *kind),
            ));
        }
        let mut cfg = lunar_core::config::ControlsConfig { tiles: self.tiles.clone() };
        let mut again = false;
        match self.list(entries, y) {
            Some(CMD_TILE_LEFT) => under.into_iter().for_each(|t| cfg.shift(t, -1)),
            Some(CMD_TILE_RIGHT) => under.into_iter().for_each(|t| cfg.shift(t, 1)),
            Some(n) if (CMD_TILE..CMD_TILE + QuickTile::ALL.len()).contains(&n) => {
                cfg.toggle(QuickTile::ALL[n - CMD_TILE]);
                // The list opens again, to pick several in a row.
                again = true;
            }
            _ => return,
        }
        log::info!("control center: buttons {:?}", cfg.tiles);
        self.tiles = cfg.tiles.clone();
        self.tiles_change = Some(cfg.tiles);
        self.place();
        self.render();
        if again {
            // Away from the buttons: only the list of buttons, no moves.
            self.tiles_menu(-1.0, y);
        }
    }

    /// The password field for a Wi-Fi network: typed dots, Enter joins.
    fn render_prompt(&mut self, y: f32) -> Result<()> {
        let s = self.scale;
        let lang = self.lang;
        let Some(p) = &self.password else { return Ok(()) };
        let pad = PAD * s;
        let w = self.width - 2.0 * pad;
        let title = if p.wrong { Text::WrongPassword } else { Text::PasswordFor };
        let label = format!("{} {}", tr(lang, title), p.ssid);
        let (_, lh) = self.text(&self.prompt_label, &label, Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG), w)?;
        Self::at(&self.prompt_label, pad + 2.0 * s, y + 2.0 * s)?;
        let bh = 32.0 * s;
        let by = y + lh + 8.0 * s;
        self.prompt_box.set_rect(pad, by, w, bh, 9.0 * s)?;
        let (shown, alpha) = if p.typed.is_empty() {
            (tr(lang, Text::PasswordHint).to_string(), 120)
        } else {
            ("•".repeat(p.typed.chars().count()), 235)
        };
        let (_, th) =
            self.text(&self.prompt_text, &shown, Style(TEXT_FONT, BODY, Weight::Regular, alpha), w - 20.0 * s)?;
        Self::at(&self.prompt_text, pad + 10.0 * s, by + (bh - th) / 2.0)?;
        Ok(())
    }

    /// Opens the password field for `ssid`.
    fn ask_password(&mut self, ssid: String, wrong: bool) {
        self.password = Some(PasswordPrompt { ssid, typed: String::new(), wrong });
        windows_list::force_foreground(self.hwnd);
        self.render();
    }

    /// Typing in the password field. Returns false when it is closed.
    fn on_char(&mut self, ch: u16) -> bool {
        let Some(p) = self.password.as_mut() else { return false };
        match ch {
            0x08 => {
                p.typed.pop();
            }
            0x0D => {
                if let Some(mut p) = self.password.take() {
                    if !p.typed.is_empty() {
                        self.service.send(Request::ConnectWith(p.ssid.clone(), std::mem::take(&mut p.typed)));
                    }
                }
            }
            0x1B => self.password = None,
            c if c >= 0x20 => {
                if let Some(c) = char::from_u32(u32::from(c)) {
                    p.typed.push(c);
                }
            }
            _ => {}
        }
        self.render();
        true
    }

    /// The hotspot's network name and password (to copy), and devices on it.
    fn hotspot_menu(&mut self) {
        use crate::menu::Entry;
        let lang = self.lang;
        let on = self.state.hotspot == Some(true);
        let info = self.state.hotspot_info.clone().unwrap_or_default();
        let note = if on {
            format!("{} {}", info.clients, tr(lang, Text::ConnectedCount))
        } else {
            tr(lang, Text::Off).to_string()
        };
        let mut entries = vec![Entry::Header { icon: None, title: tr(lang, Text::Hotspot).into(), note: Some(note) }];
        let toggle = tr(lang, if on { Text::TurnOff } else { Text::TurnOn });
        entries.push(Entry::item(CMD_HOTSPOT_TOGGLE, GLYPH_HOTSPOT, toggle));
        if !info.ssid.is_empty() {
            entries.push(Entry::Line);
            let name = format!("{}: {} · {}", tr(lang, Text::Network), info.ssid, tr(lang, Text::Copy));
            entries.push(Entry::item(CMD_COPY_SSID, GLYPH_COPY, &name));
            if !info.passphrase.is_empty() {
                let pass = format!("{}: •••••••• · {}", tr(lang, Text::Password), tr(lang, Text::Copy));
                entries.push(Entry::item(CMD_COPY_PASS, GLYPH_COPY, &pass));
            }
        }
        entries.push(Entry::Line);
        entries.push(Entry::item(CMD_HOTSPOT_SETTINGS, GLYPH_SETTINGS, tr(lang, Text::HotspotSettings)));
        let y = (PAD + TILE_H + 10.0 + SMALL_H / 2.0) * self.scale;
        match self.list(entries, y) {
            Some(CMD_HOTSPOT_TOGGLE) => {
                self.state.hotspot = Some(!on);
                self.service.send(Request::SetHotspot(!on));
                self.render();
            }
            Some(CMD_COPY_SSID) => {
                shell_win::clipboard::set_text(self.hwnd, &info.ssid);
            }
            Some(CMD_COPY_PASS) => {
                shell_win::clipboard::set_text(self.hwnd, &info.passphrase);
            }
            Some(CMD_HOTSPOT_SETTINGS) => {
                self.hide();
                launch::open("ms-settings:network-mobilehotspot", None);
            }
            _ => {}
        }
    }

    /// Outputs to switch between, and the volume of each app with sound.
    fn sound_menu(&mut self) {
        use crate::menu::Entry;
        let lang = self.lang;
        let outputs = shell_win::sound::outputs();
        let apps = shell_win::sound::apps();
        let note = outputs.iter().find(|o| o.default).map(|o| o.name.clone());
        let mut entries = vec![Entry::Header { icon: None, title: tr(lang, Text::SoundOutput).into(), note }];
        for (i, o) in outputs.iter().take(10).enumerate() {
            let label = if o.default { format!("{} · {}", o.name, tr(lang, Text::InUse)) } else { o.name.clone() };
            // The output in use carries a check mark, the others a speaker.
            entries.push(Entry::item(CMD_OUTPUT + i, if o.default { GLYPH_CHECK } else { GLYPH_SPEAKER }, &label));
        }
        if !apps.is_empty() {
            entries.push(Entry::Line);
            entries.push(Entry::Header { icon: None, title: tr(lang, Text::AppVolume).into(), note: None });
            for (i, a) in apps.iter().take(10).enumerate() {
                let pct = if a.muted { 0 } else { (a.level * 100.0).round() as u32 };
                let levels = APP_LEVELS
                    .iter()
                    .enumerate()
                    .map(|(k, &l)| {
                        let label = if l == 0 { tr(lang, Text::Muted).to_string() } else { format!("{l}%") };
                        let glyph =
                            if l == pct { GLYPH_CHECK } else { GLYPH_VOLUME[(l as usize * 3).div_ceil(100).min(3)] };
                        Entry::item(CMD_APP + i * 10 + k, glyph, &label)
                    })
                    .collect();
                let glyph = if pct == 0 { GLYPH_MUTE } else { GLYPH_VOLUME[(pct as usize * 3).div_ceil(100).min(3)] };
                entries.push(Entry::Page {
                    glyph: Some(glyph),
                    label: format!("{} · {pct}%", a.name),
                    entries: levels,
                });
            }
        }
        entries.push(Entry::Line);
        entries.push(Entry::item(CMD_SOUND_SETTINGS, GLYPH_SETTINGS, tr(lang, Text::SoundSettings)));
        let y = (PAD + TILE_H + 10.0 + self.small_block()) * self.scale;
        match self.list(entries, y) {
            Some(n) if (CMD_OUTPUT..CMD_OUTPUT + 10).contains(&n) => {
                if let Some(o) = outputs.get(n - CMD_OUTPUT).filter(|o| !o.default) {
                    if shell_win::sound::set_default(&o.id) {
                        self.reopen_volume();
                    }
                }
            }
            Some(n) if n >= CMD_APP => {
                let (app, k) = ((n - CMD_APP) / 10, (n - CMD_APP) % 10);
                if let (Some(a), Some(&l)) = (apps.get(app), APP_LEVELS.get(k)) {
                    shell_win::sound::set_app(a.pid, l as f32 / 100.0);
                }
            }
            Some(CMD_SOUND_SETTINGS) => {
                self.hide();
                launch::open("ms-settings:apps-volume", None);
            }
            _ => {}
        }
    }

    /// The default output changed: follow the new one.
    fn reopen_volume(&mut self) {
        self.volume = None;
        self.volume = Volume::open().ok();
        if let Some(v) = self.volume.as_mut() {
            v.watch(self.hwnd, WM_CONTROLS_VOLUME);
            (self.level, self.muted) = (v.level(), v.muted());
        }
        if self.visible {
            self.render();
        }
    }

    fn bluetooth_menu(&mut self) {
        use crate::menu::Entry;
        let lang = self.lang;
        let connected = self.state.devices.iter().filter(|d| d.connected).count();
        let note = format!("{connected} {}", tr(lang, Text::ConnectedCount));
        let mut entries =
            vec![Entry::Header { icon: None, title: tr(lang, Text::Bluetooth).to_string(), note: Some(note) }];
        for (i, d) in self.state.devices.iter().take(12).enumerate() {
            let mut label =
                if d.connected { format!("{} · {}", d.name, tr(lang, Text::Connected)) } else { d.name.clone() };
            if let Some(pct) = d.battery {
                label = format!("{label} · {pct}%");
            }
            entries.push(Entry::item(CMD_DEVICE + i, kind_glyph(d.kind), &label));
        }
        if !self.state.devices.is_empty() {
            entries.push(Entry::Line);
        }
        let w = |en, pt| pairing::words(lang, en, pt);
        if self.state.bluetooth == Some(true) {
            entries.push(Entry::item(CMD_BT_PAIR, GLYPH_ADD, w("Pair a device", "Emparelhar um dispositivo")));
        } else {
            entries.push(Entry::item(CMD_BT_ON, GLYPH_BLUETOOTH, w("Turn on Bluetooth", "Ligar o Bluetooth")));
        }
        if !self.state.devices.is_empty() {
            let remove = |(i, d): (usize, &shell_win::networks::Device)| {
                Entry::danger(CMD_REMOVE + i, crate::menu::glyph::DELETE, &d.name)
            };
            entries.push(Entry::Page {
                glyph: Some(crate::menu::glyph::DELETE),
                label: w("Remove a device", "Remover um dispositivo").to_string(),
                entries: self.state.devices.iter().take(12).enumerate().map(remove).collect(),
            });
        }
        entries.push(Entry::item(CMD_BT_SETTINGS, GLYPH_SETTINGS, tr(lang, Text::AddDevice)));
        let devices = self.state.devices.clone();
        let y = PAD * self.scale + TILE_H * self.scale / 2.0;
        match self.list(entries, y) {
            Some(CMD_BT_PAIR) => {
                let place = Place { at: self.beside(y), side: Side::Left, work: shell_win::monitors::chosen().work };
                self.pair(place, None);
            }
            Some(CMD_BT_ON) => {
                self.state.bluetooth = Some(true);
                self.service.send(Request::SetRadio(RadioKind::Bluetooth, true));
                self.render();
            }
            Some(n) if n >= CMD_REMOVE => {
                if let Some(d) = devices.get(n - CMD_REMOVE) {
                    log::info!("bluetooth: removing {}", d.name);
                    self.service.send(Request::Unpair(d.name.clone(), d.ids.clone()));
                }
            }
            // Headsets and speakers connect from here; for other devices
            // Windows has no such call, and its settings do it.
            Some(n) if n >= CMD_DEVICE => {
                let Some(d) = devices.get(n - CMD_DEVICE) else { return };
                if shell_win::sound::bluetooth_audio(&d.name, !d.connected) {
                    log::info!("bluetooth: {} {}", if d.connected { "disconnecting" } else { "connecting" }, d.name);
                    self.service.send(Request::Scan);
                } else {
                    self.bluetooth_settings();
                }
            }
            Some(_) => self.bluetooth_settings(),
            None => {}
        }
    }

    fn bluetooth_settings(&mut self) {
        self.hide();
        launch::open("ms-settings:bluetooth", None);
    }

    /// Looks for Bluetooth devices and pairs the one picked. `notice` is the
    /// text of the notification that offered one: the device it names is
    /// picked by itself.
    pub fn pair(&mut self, place: Place, notice: Option<String>) {
        self.pair_place = Some(place);
        // One left under way goes on in Windows; its notice is not needed.
        self.pairing = None;
        self.in_menu = true;
        let outcome = pairing::search(&self.comp, self.lang, place, notice, self.hwnd, WM_CONTROLS_PAIRING);
        self.in_menu = false;
        self.paired(outcome);
    }

    fn paired(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Closed => {}
            Outcome::Paired => self.service.send(Request::Scan),
            Outcome::Background(pairing) => self.pairing = Some(pairing),
            Outcome::Settings => self.bluetooth_settings(),
        }
    }

    /// A pairing whose menu was dismissed moved on: a code comes back on
    /// screen, and the end is told by a notice.
    fn pairing_moved(&mut self) {
        let Some(pairing) = self.pairing.take() else { return };
        let step = pairing.step();
        if let Some((title, body)) = pairing::ended(self.lang, &pairing.name, &step) {
            self.notices.push((title, body));
            self.service.send(Request::Scan);
            return;
        }
        let (Some(place), true) = (self.pair_place, step != Step::Working) else {
            self.pairing = Some(pairing);
            return;
        };
        self.in_menu = true;
        let outcome = pairing::follow(&self.comp, self.lang, place, pairing);
        self.in_menu = false;
        match outcome {
            Some(outcome) => self.paired(outcome),
            None => self.pair(place, None),
        }
    }

    /// Titles and texts for the island (a pairing that ended out of sight).
    pub fn take_notices(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.notices)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().find(|(x0, y0, x1, y1, _)| x >= *x0 && x <= *x1 && y >= *y0 && y <= *y1).map(|h| h.4)
    }

    fn fraction(&self, bar: usize, x: f32) -> f32 {
        let (x0, x1) = self.bars[bar];
        ((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0)
    }

    fn set_from_x(&mut self, drag: Drag, x: f32) {
        match drag {
            Drag::Volume => {
                let level = self.fraction(0, x);
                if let Some(v) = &self.volume {
                    v.set_level(level);
                }
                self.level = level;
                self.muted = false;
            }
            Drag::Brightness => {
                let pct = (self.fraction(1, x) * 100.0).round() as u32;
                self.brightness = Some(pct);
                self.service.send(Request::SetBrightness(pct));
            }
        }
        self.render();
    }

    fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn on_down(&mut self, x: f32, y: f32) {
        let drag = match self.hit(x, y) {
            Some(Hit::VolumeBar) => Drag::Volume,
            Some(Hit::BrightnessBar) => Drag::Brightness,
            _ => return,
        };
        self.drag = Some(drag);
        unsafe {
            SetCapture(self.hwnd);
        }
        self.set_from_x(drag, x);
    }

    fn on_up(&mut self, x: f32, y: f32) {
        if self.drag.is_some() {
            self.end_drag();
            return;
        }
        self.press(self.hit(x, y));
    }

    /// What a click on `hit`, or Enter on it, does.
    fn press(&mut self, hit: Option<Hit>) {
        match hit {
            // Windows' privacy settings keep Lunar from the radios: a
            // click opens the page that allows it.
            Some(Hit::WiFi | Hit::Bluetooth) if self.state.radios_denied => {
                self.hide();
                shell_win::launch::open("ms-settings:privacy-radios", None);
            }
            Some(Hit::WiFiList) => self.wifi_menu(),
            Some(Hit::Sound) => self.sound_menu(),
            Some(Hit::HotspotList) => self.hotspot_menu(),
            Some(Hit::Hotspot) => {
                if let Some(on) = self.state.hotspot {
                    self.state.hotspot = Some(!on);
                    self.service.send(Request::SetHotspot(!on));
                    self.render();
                }
            }
            Some(Hit::Airplane) => {
                let on = self.airplane();
                self.state.wifi = self.state.wifi.map(|_| on);
                if !on {
                    self.state.bluetooth = self.state.bluetooth.map(|_| false);
                }
                self.service.send(Request::SetAirplane(!on));
                self.render();
            }
            Some(Hit::Quiet) => {
                self.quiet = !self.quiet;
                self.quiet_request = Some(self.quiet);
                self.render();
            }
            Some(Hit::DarkMode) => {
                let dark = !shell_win::prefs::read().light;
                if shell_win::prefs::set_dark_mode(!dark) {
                    log::info!("control center: dark mode {}", if dark { "off" } else { "on" });
                }
                self.render();
            }
            Some(Hit::KeepAwake) => {
                self.keep_awake = !self.keep_awake;
                shell_win::prefs::keep_awake(self.keep_awake);
                log::info!("control center: stay awake {}", if self.keep_awake { "on" } else { "off" });
                self.render();
            }
            Some(Hit::Screenshot) => {
                self.hide();
                launch::open("ms-screenclip:", None);
            }
            Some(Hit::BluetoothList) => self.bluetooth_menu(),
            Some(Hit::WiFi) => {
                if let Some(on) = self.state.wifi {
                    self.state.wifi = Some(!on);
                    self.service.send(Request::SetRadio(RadioKind::WiFi, !on));
                    self.render();
                }
            }
            Some(Hit::Bluetooth) => {
                if let Some(on) = self.state.bluetooth {
                    self.state.bluetooth = Some(!on);
                    self.service.send(Request::SetRadio(RadioKind::Bluetooth, !on));
                    self.render();
                }
            }
            Some(Hit::Mute) => {
                if let Some(v) = &self.volume {
                    v.set_muted(!self.muted);
                }
            }
            Some(Hit::More) => {
                self.hide();
                if !launch::open("ms-actioncenter:", None) {
                    keyboard::send_win_combo(b'A' as u16);
                }
            }
            Some(Hit::Settings) => {
                self.hide();
                launch::open("ms-settings:", None);
            }
            _ => {}
        }
    }

    fn on_wheel(&mut self, x: f32, y: f32, delta: i16) {
        self.nudge(self.hit(x, y), f32::from(delta) / 120.0 * 0.02);
    }

    /// Turns the brightness, when `hit` is its slider, or the volume by
    /// `step`.
    fn nudge(&mut self, hit: Option<Hit>, step: f32) {
        match hit {
            Some(Hit::BrightnessBar) => {
                let current = self.brightness.or(self.state.brightness).unwrap_or(50) as f32 / 100.0;
                let pct = ((current + step).clamp(0.0, 1.0) * 100.0).round() as u32;
                self.brightness = Some(pct);
                self.service.send(Request::SetBrightness(pct));
                self.render();
            }
            _ => {
                if let Some(v) = &self.volume {
                    v.set_level(v.level() + step);
                }
            }
        }
    }

    pub fn on_display_change(&mut self) {
        if self.visible {
            self.place();
            self.render();
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_CONTROLS_STATE => {
                // SAFETY: posted by the controls thread with a leaked box.
                let mut state = *unsafe { Box::from_raw(lparam.0 as *mut ControlsState) };
                state.brightness = self.pretend.or(state.brightness);
                if self.drag != Some(Drag::Brightness) {
                    self.brightness = None;
                }
                if let Some(ssid) = state.failed.clone().filter(|_| self.visible) {
                    // A secured network asks for its password here; anything
                    // else goes to Windows' own list.
                    let secured =
                        state.networks.iter().chain(&self.state.networks).any(|n| n.ssid == ssid && n.secured);
                    if secured {
                        self.state = state;
                        self.ask_password(ssid, self.state.failed_password);
                        return Some(LRESULT(0));
                    }
                    self.hide();
                    launch::open("ms-availablenetworks:", None);
                }
                if let Some(name) = &state.not_removed {
                    let text = pairing::words(self.lang, "Could not remove the device", "Não foi possível remover");
                    self.notices.push((name.clone(), text.to_string()));
                }
                let resize = state.brightness.is_some() != self.state.brightness.is_some();
                self.state = state;
                if self.visible {
                    if resize {
                        self.place();
                    }
                    self.render();
                }
            }
            WM_CONTROLS_PAIRING => self.pairing_moved(),
            WM_CONTROLS_VOLUME => {
                self.level = wparam.0 as f32 / 1000.0;
                self.muted = lparam.0 != 0;
                if self.visible && self.drag != Some(Drag::Volume) {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_ECLIPSE => {
                // Only the icon moves: the rest of the panel stays drawn.
                if let Err(e) = self.brightness().map_or(Ok(()), |b| self.render_eclipse(b)) {
                    log::warn!("control center: {e}");
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                self.on_down(x, y);
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                match self.drag {
                    Some(drag) => self.set_from_x(drag, x),
                    None => self.on_move(x, y),
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if !self.keyed {
                    self.set_hover(None, false);
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_up(x, y);
            }
            WM_RBUTTONUP => {
                let (x, y) = point();
                self.tiles_menu(x, y);
            }
            WM_MOUSEWHEEL => {
                // Wheel coordinates are on the screen; the panel is the only
                // target, so the slider under the cursor is found by row.
                let mut pt = POINT { x: point().0 as i32, y: point().1 as i32 };
                let mut rc = windows::Win32::Foundation::RECT::default();
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut rc);
                }
                pt.x -= rc.left;
                pt.y -= rc.top;
                self.on_wheel(pt.x as f32, pt.y as f32, ((wparam.0 >> 16) & 0xFFFF) as u16 as i16);
            }
            WM_CHAR if self.password.is_some() => {
                self.on_char(wparam.0 as u16);
            }
            WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
                if self.password.take().is_some() {
                    self.render();
                } else {
                    self.hide();
                }
            }
            WM_KEYDOWN if self.password.is_none() => {
                if !self.on_key(wparam.0 as u16) {
                    return None;
                }
            }
            WM_ACTIVATEAPP if wparam.0 == 0 => {
                if self.drag.is_none() {
                    self.hide();
                }
                return None;
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                crate::motion::finish(self.hwnd);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        self.hide();
        self.volume = None;
    }
}

fn kind_glyph(kind: Kind) -> char {
    match kind {
        Kind::Computer => '\u{E7F8}',
        Kind::Phone => '\u{E8EA}',
        Kind::Audio => '\u{E7F6}',
        Kind::Keyboard => '\u{E765}',
        Kind::Mouse => '\u{E962}',
        Kind::Gamepad => '\u{E7FC}',
        Kind::Watch | Kind::Other => GLYPH_BLUETOOTH,
    }
}

/// The name of a small button that has no text of its own elsewhere.
fn tile_name(lang: Lang, tile: QuickTile) -> &'static str {
    let pt = lang == Lang::PtBr;
    match tile {
        QuickTile::Hotspot => tr(lang, Text::HotspotShort),
        QuickTile::Airplane => tr(lang, Text::Airplane),
        QuickTile::Quiet => tr(lang, Text::DoNotDisturb),
        QuickTile::DarkMode => {
            if pt {
                "Modo escuro"
            } else {
                "Dark mode"
            }
        }
        QuickTile::KeepAwake => {
            if pt {
                "Manter ativo"
            } else {
                "Stay awake"
            }
        }
        QuickTile::Screenshot => {
            if pt {
                "Capturar tela"
            } else {
                "Screenshot"
            }
        }
    }
}
