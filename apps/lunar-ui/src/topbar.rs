//! Top bar: the dynamic island in the center (its own window) and two lists of items, left and
//! right, that the user arranges with `[topbar] left` and `right` (by default the widgets button,
//! the pomodoro and system stats on the left; tray, date and time, quick settings and
//! notifications on the right).

use crate::clock_pill::{Spot, WingEvent};
use crate::dock::Dock;
use crate::satellite::Satellite;
use crate::text::{BODY, STRONG};
use lunar_core::battery::{self, Battery, Picture};
use lunar_core::clock_pill;
use lunar_core::config::{self, BarEdit, BarItem, TopBarConfig};
use lunar_core::eject::Device;
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::power_mode::{Mode, Pick};
use lunar_core::settings;
use lunar_core::tray::{self, Tray};
use lunar_core::tray_drawer::{self, Place, Slide};
use shell_win::appbar::{AppBar, Edge};
use shell_win::audio::{DefaultDevice, Volume};
use shell_win::notifications::Toast;
use shell_win::power_mode;
use shell_win::sysinfo::{self, CpuMeter};
use shell_win::tray as tray_host;
use shell_win::{eject, icons, launch};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    KillTimer, PostMessageW, SetTimer, SetWindowPos, ShowWindow, HICON, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

/// AppBar notifications for the top bar.
pub const WM_TOPBAR_APPBAR: u32 = WM_APP + 3;

/// The mouse left the window (TrackMouseEvent).
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Room kept right of the bell for its unread count.
const BADGE_ROOM: f32 = 9.0;

/// Space between the clock and the items joined to it.
const CLOCK_GROUP_GAP: f32 = 12.0;

const TIMER_CLOCK: usize = 10;
const TIMER_STATS: usize = 11;
/// Reads the tray again shortly after apps changed it.
const TIMER_TRAY: usize = 12;
/// Checks that maximized windows still start below the bar.
const TIMER_RESERVE: usize = 13;
const RESERVE_CHECK_MS: u32 = 3000;
/// Moves the tray drawer while it opens or closes.
const TIMER_SLIDE: usize = 14;
const SLIDE_MS: u32 = 15;
/// Closes the drawer after a while without use.
const TIMER_DRAWER_IDLE: usize = 15;
const DRAWER_IDLE_MS: u32 = 8000;
/// Puts back revealed drawer icons.
const TIMER_REVEAL: usize = 16;
/// How long a changed drawer icon shows in the bar.
const REVEAL_FOR: Duration = Duration::from_secs(6);
/// Shows the name of the tray icon under the mouse after a short rest.
const TIMER_TIP: usize = 17;
const TIP_DELAY_MS: u32 = 500;
/// Looks whether the mouse is still on the bar, only while it is: Windows'
/// own notice (`WM_MOUSELEAVE`) is lost while a menu is open.
const TIMER_LEFT: usize = 20;
const LEFT_POLL_MS: u32 = 250;
/// Reads the removable devices once a change settles: a drive's letter
/// comes a moment after the drive.
const TIMER_DEVICES: usize = 18;
const DEVICES_SETTLE_MS: u32 = 700;
/// Closes a message shown under the bar.
const TIMER_MESSAGE: usize = 19;
const MESSAGE_MS: u32 = 6000;
const GLYPH_DRAWER_CLOSED: char = '\u{E76B}';
const GLYPH_DRAWER_OPEN: char = '\u{E76C}';
const TRAY_SETTLE_MS: u32 = 250;
const STATS_INTERVAL_MS: u32 = 2000;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const EMOJI_FONT: &str = "Segoe UI Emoji";
const GLYPH_CLIPBOARD: char = '\u{E77F}';
const GLYPH_CALENDAR: char = '\u{E787}';
/// Samples kept for the CPU and memory graphs (one per stats tick, 2 s).
const GRAPH_SAMPLES: usize = 12;
/// Width of one graph bar and the space after it (logical pixels).
const GRAPH_BAR: f32 = 2.0;
const GRAPH_STEP: f32 = 3.0;
/// Height of the graphs (logical pixels).
const GRAPH_H: f32 = 13.0;
const CMD_CLIP: usize = 100;
const CMD_DEVICE: usize = 200;
const CMD_POWER_MODE: usize = 300;
const CMD_POWER_PLAN: usize = 400;
const CMD_POWER_SETTINGS: usize = 6;
/// Windows switches its own power settings right after the charger moves.
const SOURCE_SETTLE: Duration = Duration::from_secs(1);
const CMD_TO_TRAY: usize = 3;
const CMD_TO_BAR: usize = 4;
const CMD_MINIMIZE: usize = 1;
const CMD_CLOSE: usize = 2;
const CMD_REMOVE: usize = 5;
const ICON_FONT: &str = "Segoe MDL2 Assets";
/// One size for every icon of the bar (the tray arrow is smaller).
const ICON_SIZE: f32 = 13.0;
/// Space between the network and volume icons, which are one item.
const QUICK_GAP: f32 = 10.0;
/// Height of the capitals and digits of [`TEXT_FONT`], per font size.
pub const CAP_HEIGHT: f32 = 0.7;
const GLYPH_WIFI: char = '\u{E701}';
const GLYPH_ETHERNET: char = '\u{E839}';
const GLYPH_GLOBE: char = '\u{E774}';
const GLYPH_WARNING: char = '\u{E7BA}';
/// Wi-Fi signal, by bars (none and one bar share the faintest glyph).
const GLYPH_SIGNAL: [char; 5] = ['\u{E872}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
const GLYPH_BELL: char = '\u{EA8F}';
const GLYPH_QUIET: char = '\u{E708}';
const GLYPH_WIDGETS: char = '\u{F0E2}';
const GLYPH_TIMER: char = '\u{E916}';
const GLYPH_USB: char = '\u{E88E}';
const GLYPH_BRIGHTNESS: char = '\u{E706}';
/// The brightness is read again this often (in stats ticks) while the bar
/// shows it: WMI and DDC/CI are slow, so not every tick.
const BRIGHTNESS_EVERY: u32 = 15;

/// Tray icon changes, posted by `shell_win::tray`.
pub const WM_TOPBAR_TRAY: u32 = WM_APP + 13;
/// Files dragged over the bar (see `shell_win::dragdrop`).
const WM_TOPBAR_DROP: u32 = WM_APP + 14;
/// The removable devices were read, or a removal ended (see
/// `shell_win::eject`).
const WM_TOPBAR_DEVICES: u32 = WM_APP + 15;

/// The volume changed (`wparam`: level in thousandths, `lparam`: 1 if muted).
const WM_TOPBAR_VOLUME: u32 = WM_APP + 16;
/// Another playback device is the default one now.
const WM_TOPBAR_OUTPUT: u32 = WM_APP + 17;

/// What the bar's own menu (a right click on its empty part) asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarCommand {
    StartStopwatch,
    StopStopwatch,
    OpenShelf,
    NewReminder,
}
/// Tray icons are drawn at this size (logical pixels).
const TRAY_ICON: f32 = 16.0;
/// Space between the center items and the island beside them (logical pixels).
const ISLAND_GAP: f32 = 12.0;
/// Side of the battery's moon with its orbit (logical pixels).
const BATTERY_ICON: f32 = 24.0;
/// Space between tray icons (logical pixels).
const TRAY_GAP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Weather,
    Clocks,
    Agenda,
    Clipboard,
    Focused,
    Tray(usize),
    /// The arrow that opens the tray drawer.
    TrayArrow,
    Widgets,
    Pomodoro,
    Stats,
    Disk,
    Brightness,
    Battery,
    Clock,
    QuickSettings,
    Notifications,
    Eject,
}

impl Zone {
    /// The item a zone belongs to, for its right-click menu. Tray icons
    /// have their apps' menus and the arrow has the "Tray icons" panel.
    fn item(self) -> Option<BarItem> {
        Some(match self {
            Zone::Weather => BarItem::Weather,
            Zone::Clocks => BarItem::Clocks,
            Zone::Agenda => BarItem::Agenda,
            Zone::Clipboard => BarItem::Clipboard,
            Zone::Focused => BarItem::Focused,
            Zone::Widgets => BarItem::Widgets,
            Zone::Pomodoro => BarItem::Pomodoro,
            Zone::Stats => BarItem::Stats,
            Zone::Disk => BarItem::Disk,
            Zone::Brightness => BarItem::Brightness,
            Zone::Battery => BarItem::Battery,
            Zone::Clock => BarItem::Clock,
            Zone::QuickSettings => BarItem::Quick,
            Zone::Notifications => BarItem::Notifications,
            Zone::Eject => BarItem::Eject,
            Zone::Tray(_) | Zone::TrayArrow => return None,
        })
    }
}

/// Where the picked power mode is kept, beside the settings.
fn power_pick_path() -> std::path::PathBuf {
    config::config_path().with_file_name("power-mode.txt")
}

pub struct TopBar {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    cfg: TopBarConfig,
    glass: Glass,
    stats: SpriteVisual,
    disk: SpriteVisual,
    brightness_icon: SpriteVisual,
    brightness_text: SpriteVisual,
    brightness: Option<u32>,
    battery_icon: SpriteVisual,
    satellite: Satellite,
    battery_text: SpriteVisual,
    /// The laptop's battery; `None` on a PC without one.
    battery: Option<Battery>,
    /// The power mode picked in the menu, set again when the charger goes in
    /// or out.
    power_pick: Option<Pick>,
    /// Since when the PC runs from another source than the pick's.
    source_changed: Option<Instant>,
    /// The power mode or plan just picked, for the island to show.
    power_picked: Option<String>,
    /// The connection in use, for the network icon.
    link: shell_win::controls::Link,
    /// Scroll steps over the brightness, for the host to apply.
    brightness_steps: i32,
    /// Ticks until the brightness is read again; 0 asks now.
    brightness_due: u32,
    clock: SpriteVisual,
    /// Behind the clock while the panel it opens shows.
    clock_plate: Rounded,
    panel_open: bool,
    quick: SpriteVisual,
    volume: SpriteVisual,
    bell: SpriteVisual,
    /// Unread notifications, beside the bell.
    bell_count: SpriteVisual,
    unread: u32,
    /// Do Not Disturb is on: the bell becomes a moon.
    quiet: bool,
    widgets: SpriteVisual,
    pomodoro: SpriteVisual,
    pomodoro_icon: SpriteVisual,
    pomodoro_label: Option<String>,
    show_widgets: bool,
    appbar: Option<AppBar>,
    /// Checks in a row that found the bar's space lost.
    reserve_lost: u32,
    /// The first check that found the space reserved was logged.
    reserve_told: bool,
    /// Where the window was last put, in screen pixels.
    placed: RECT,
    /// The window was placed (and raised) again: the island goes back
    /// above it.
    raised: bool,
    width: f32,
    height: f32,
    scale: f32,
    cpu: CpuMeter,
    cpu_pct: u32,
    zones: Vec<(f32, f32, Zone)>,
    hidden: bool,
    controls_requested: bool,
    notifications_requested: bool,
    widgets_requested: bool,
    tray: Tray,
    /// Width in pixels of the island while it shows what is playing.
    island_width: Option<f32>,
    /// The clock in the middle, when it is there, for the island.
    clock_spot: Option<Spot>,
    /// The island's pill, shown under the clock, and where it is.
    pill: Option<ContainerVisual>,
    pill_span: Option<(f32, f32)>,
    wing_events: Vec<WingEvent>,
    tray_sprites: Vec<SpriteVisual>,
    /// Icon images by 32-bit icon handle; `None` when it could not be read.
    tray_images: HashMap<u32, Option<CompositionSurfaceBrush>>,
    /// Lunar's copy of each Explorer icon handle in use.
    tray_copies: HashMap<u32, u32>,
    /// `NOTIFYICON_VERSION` each icon asked for, by window and id.
    tray_versions: HashMap<(u32, u32), u32>,
    lang: Lang,
    /// The arrow of the tray drawer.
    tray_arrow: SpriteVisual,
    drawer: Slide,
    slide_at: Instant,
    /// Program path of each tray icon's window, by window.
    tray_exes: HashMap<u32, String>,
    /// Each tray icon's key and picture signature, to notice changes.
    tray_sigs: Vec<(String, u64)>,
    /// Drawer icons shown in the bar until the given time.
    revealed: HashMap<String, Instant>,
    /// Settings changed from the bar (a tray icon moved), for the host.
    config_change: Option<TopBarConfig>,
    tray_panel_request: Option<(Vec<crate::tray_panel::Entry>, i32)>,
    /// The memory figure, beside its graph (the CPU one uses `stats`).
    stats_ram: SpriteVisual,
    cpu_hist: std::collections::VecDeque<u32>,
    ram_hist: std::collections::VecDeque<u32>,
    graph_bars: Vec<SpriteVisual>,
    weather_icon: SpriteVisual,
    weather_text: SpriteVisual,
    weather: Option<(&'static str, String)>,
    agenda_icon: SpriteVisual,
    agenda: SpriteVisual,
    event: Option<String>,
    clip_icon: SpriteVisual,
    clips: Vec<String>,
    focused: SpriteVisual,
    /// The window in front and its app's name.
    focused_hwnd: isize,
    focused_name: Option<String>,
    graph_used: usize,
    clocks_icon: SpriteVisual,
    clocks: SpriteVisual,
    /// The world clocks, such as "Lisboa 20:54".
    world: Vec<String>,
    /// The mouse is over the clock group (`clock_with_hover`).
    clock_hover: bool,
    /// Items joined to the clock that have something to show, with their
    /// width, from the last [`TopBar::prepare`] of the clock.
    clock_parts: Vec<(BarItem, f32)>,
    /// Screen span (bar pixels) of the clock with its group.
    clock_span: (f32, f32),
    /// [`TIMER_LEFT`] runs: the mouse is on the bar.
    watching: bool,
    /// The light behind the item under the mouse.
    hover_plate: Rounded,
    /// Name of the item under the mouse.
    tip: crate::tip::Tip,
    /// The item under the mouse, which the tip is for.
    hover: Option<Zone>,
    /// The speaker's level, for its icon.
    volume_watch: Option<Volume>,
    output_watch: Option<DefaultDevice>,
    level: f32,
    muted: bool,
    /// The network in use and its state, for the tip.
    network_text: String,
    /// Files dropped on the bar, for the shelf.
    dropped: Vec<String>,
    /// Files being dragged over the bar (filled when the drag enters).
    dragging: Vec<String>,
    drop_hint: SpriteVisual,
    /// Covers the bar's items while files are held over it.
    drop_back: SpriteVisual,
    command: Option<BarCommand>,
    /// The island's stopwatch runs (the menu offers to stop it).
    stopwatch_on: bool,
    eject_icon: SpriteVisual,
    /// Connected devices that need a safe removal.
    devices: Vec<Device>,
    /// Devices being removed now, by id.
    removing: Vec<u32>,
    /// Lunar's items in the open drawer with their width, from the last
    /// [`TopBar::prepare`] of the tray.
    drawer_parts: Vec<(BarItem, f32)>,
    /// Bar pixels the open drawer covers.
    drawer_span: (f32, f32),
    /// How a removal ended, for the island.
    notices: Vec<Toast>,
    next_notice: u32,
    /// The same message under the bar, when there is no island.
    message: crate::tip::Tip,
    /// A panel is open right under the bar, where the tips would show.
    covered: bool,
}

impl TopBar {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: TopBarConfig) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let glass = Glass::new(c, &Self::style(&cfg), &c.CreateImplicitAnimationCollection()?)?;
        let children = win.root.Children()?;
        children.InsertAtTop(&glass.visual)?;
        let hover_plate = Rounded::filled_ink(c, &win.root, 0)?;
        hover_plate.visual.SetImplicitAnimations(&anim::implicit_scalar(c, anim::FAST_MS, &["Opacity"])?)?;
        hover_plate.visual.SetOpacity(0.0)?;
        let clock_plate = Rounded::new(c, &win.root)?;
        clock_plate.visual.SetIsVisible(false)?;
        let sprite = || -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            children.InsertAtTop(&v)?;
            Ok(v)
        };
        let (stats, clock, quick, bell) = (sprite()?, sprite()?, sprite()?, sprite()?);
        let volume = sprite()?;
        let bell_count = sprite()?;
        let (widgets, pomodoro, pomodoro_icon, disk) = (sprite()?, sprite()?, sprite()?, sprite()?);
        let (brightness_icon, brightness_text) = (sprite()?, sprite()?);
        let (battery_icon, battery_text) = (sprite()?, sprite()?);
        let satellite = Satellite::new(&comp, &battery_icon)?;
        let tray_arrow = sprite()?;
        let (stats_ram, weather_icon, weather_text) = (sprite()?, sprite()?, sprite()?);
        let (agenda_icon, agenda, clip_icon, focused) = (sprite()?, sprite()?, sprite()?, sprite()?);
        let (clocks_icon, clocks, eject_icon) = (sprite()?, sprite()?, sprite()?);
        let drop_back = sprite()?;
        drop_back.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 245, R: 18, G: 18, B: 22 })?)?;
        drop_back.SetOpacity(0.0)?;
        let drop_hint = sprite()?;
        let mut bar = Self {
            hwnd,
            comp: comp.clone(),
            _win: win,
            cfg,
            glass,
            stats,
            disk,
            brightness_icon,
            brightness_text,
            brightness: None,
            battery_icon,
            satellite,
            battery_text,
            battery: None,
            power_pick: std::fs::read_to_string(power_pick_path()).ok().and_then(|t| Pick::parse(&t)),
            source_changed: None,
            power_picked: None,
            link: Default::default(),
            brightness_steps: 0,
            brightness_due: 0,
            clock,
            clock_plate,
            panel_open: false,
            quick,
            volume,
            bell,
            bell_count,
            unread: 0,
            quiet: false,
            widgets,
            pomodoro,
            pomodoro_icon,
            pomodoro_label: None,
            show_widgets: false,
            appbar: None,
            reserve_lost: 0,
            reserve_told: false,
            placed: RECT::default(),
            raised: false,
            width: 0.0,
            height: 0.0,
            scale: 1.0,
            cpu: CpuMeter::default(),
            cpu_pct: 0,
            zones: Vec::new(),
            hidden: false,
            controls_requested: false,
            notifications_requested: false,
            widgets_requested: false,
            tray: Tray::default(),
            island_width: None,
            clock_spot: None,
            pill: None,
            pill_span: None,
            wing_events: Vec::new(),
            tray_sprites: Vec::new(),
            tray_images: HashMap::new(),
            tray_copies: HashMap::new(),
            tray_versions: HashMap::new(),
            lang: Lang::En,
            tray_arrow,
            drawer: Slide::new(180),
            slide_at: Instant::now(),
            tray_exes: HashMap::new(),
            tray_sigs: Vec::new(),
            revealed: HashMap::new(),
            config_change: None,
            tray_panel_request: None,
            stats_ram,
            cpu_hist: Default::default(),
            ram_hist: Default::default(),
            graph_bars: Vec::new(),
            weather_icon,
            weather_text,
            weather: None,
            agenda_icon,
            agenda,
            event: None,
            clip_icon,
            clips: Vec::new(),
            focused,
            focused_hwnd: 0,
            focused_name: None,
            graph_used: 0,
            clocks_icon,
            clocks,
            world: Vec::new(),
            clock_hover: false,
            clock_parts: Vec::new(),
            clock_span: (0.0, 0.0),
            watching: false,
            tip: crate::tip::Tip::default(),
            hover_plate,
            hover: None,
            volume_watch: None,
            output_watch: None,
            level: 1.0,
            muted: false,
            network_text: String::new(),
            dropped: Vec::new(),
            dragging: Vec::new(),
            drop_hint,
            drop_back,
            command: None,
            stopwatch_on: false,
            eject_icon,
            devices: Vec::new(),
            removing: Vec::new(),
            drawer_parts: Vec::new(),
            drawer_span: (0.0, 0.0),
            notices: Vec::new(),
            next_notice: u32::MAX - 0x2000,
            message: crate::tip::Tip::default(),
            covered: false,
        };
        if let Err(e) = shell_win::dragdrop::register(hwnd, WM_TOPBAR_DROP) {
            log::warn!("top bar: no file drops: {e}");
        }
        bar.sync_tray_host();
        bar.sync_volume();
        bar.cpu.sample();
        bar.layout_window();
        bar.render();
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        bar.schedule_clock();
        bar.schedule_stats();
        bar.refresh_devices();
        Ok(bar)
    }

    fn style(cfg: &TopBarConfig) -> GlassStyle {
        let (_, r, g, b) = config::parse_color(&cfg.tint);
        GlassStyle {
            corner_radius: 0.0,
            tint: argb((cfg.tint_opacity * 255.0) as u8, r, g, b),
            edge_light: cfg.edge_light,
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn layout_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let mon = Dock::monitor_rect();
        let h = (self.cfg.height * self.scale).round() as i32;
        let w = mon.right - mon.left;
        if self.cfg.reserve_space {
            let bar = self.appbar.get_or_insert_with(|| AppBar::register(self.hwnd, WM_TOPBAR_APPBAR));
            bar.reserve(Edge::Top, mon, h);
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_RESERVE, RESERVE_CHECK_MS, None);
            }
        } else {
            if let Some(mut bar) = self.appbar.take() {
                bar.remove();
            }
            // Still checks every few seconds that the bar is in place.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_RESERVE, RESERVE_CHECK_MS, None);
            }
        }
        self.width = w as f32;
        self.height = h as f32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), mon.left, mon.top, w, h, SWP_NOACTIVATE);
        }
        self.placed = RECT { left: mon.left, top: mon.top, right: mon.left + w, bottom: mon.top + h };
        self.raised = true;
    }

    /// Whether the window is no longer where [`TopBar::layout_window`] put
    /// it: restored from minimized, Windows can leave it in the corner.
    fn moved_away(&self) -> bool {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() && self.placed != RECT::default() && r != self.placed
    }

    fn put_text(
        &self,
        sprite: &SpriteVisual,
        text: &str,
        font: &str,
        size: f32,
        weight: Weight,
        alpha: u8,
    ) -> Result<(f32, f32)> {
        let s = self.scale;
        let img = self.comp.graphics.text(
            text,
            &TextStyle { font, size: size * s, weight, color: crate::theme::ink(alpha), max_width: self.width / 3.0 },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        // Text is centered by its capitals and digits, so letters that hang
        // below the line do not lift it; icons by what they really draw.
        let middle =
            if font == TEXT_FONT { img.baseline - CAP_HEIGHT * size * s / 2.0 } else { (img.ink.0 + img.ink.1) / 2.0 };
        sprite.SetCenterPoint(Vector3 { x: img.width / 2.0, y: middle, z: 0.0 })?;
        Ok((img.width, img.height))
    }

    /// Puts a text or icon at `x`, its center point on the bar's middle line.
    fn place(&self, sprite: &SpriteVisual, x: f32) -> Result<()> {
        let middle = sprite.CenterPoint()?.y;
        sprite.SetOffset(Vector3 { x: x.round(), y: (self.height / 2.0 - middle).round(), z: 0.0 })
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("top bar render: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let pad = 14.0 * s;
        let gap = 18.0 * s;
        self.zones.clear();
        self.glass.set_bounds(0.0, 0.0, self.width, self.height)?;
        self.clock_plate.visual.SetIsVisible(false)?;
        for sprite in [&self.widgets, &self.pomodoro, &self.pomodoro_icon, &self.stats, &self.disk].into_iter().chain([
            &self.clock,
            &self.battery_icon,
            &self.battery_text,
            &self.quick,
            &self.volume,
            &self.bell,
            &self.bell_count,
            &self.tray_arrow,
            &self.stats_ram,
            &self.weather_icon,
            &self.weather_text,
            &self.agenda_icon,
            &self.agenda,
            &self.clip_icon,
            &self.focused,
            &self.clocks_icon,
            &self.clocks,
            &self.eject_icon,
            &self.brightness_icon,
            &self.brightness_text,
        ]) {
            sprite.SetOpacity(0.0)?;
        }
        for bar in &self.graph_bars {
            bar.SetIsVisible(false)?;
            bar.SetOpacity(1.0)?;
        }
        self.graph_used = 0;
        self.drawer_span = (0.0, 0.0);
        self.glass.visual.SetOpacity(if self.cfg.background { 1.0 } else { 0.0 })?;
        for sprite in &self.tray_sprites {
            sprite.SetIsVisible(false)?;
        }

        // The left list runs from the left edge inwards; the right list ends
        // at the right edge. The center is left free for the dynamic island.
        let mut x = pad;
        for item in self.cfg.left.clone() {
            if let Some(w) = self.prepare(item)? {
                let edge = x == pad;
                self.put_item(item, x, w, edge.then_some(0.0), None)?;
                x += w + gap;
            }
        }
        // The center group sits in the middle, or right beside the island
        // while it shows what is playing, so the two read as one.
        let mut sizes = Vec::new();
        for item in self.cfg.center.clone() {
            if let Some(w) = self.prepare(item)? {
                sizes.push((item, w));
            }
        }
        let mut middle = None;
        if !sizes.is_empty() {
            let has_clock = sizes.iter().any(|(item, _)| *item == BarItem::Clock);
            let total = sizes.iter().map(|(_, w)| w).sum::<f32>() + gap * (sizes.len() - 1) as f32;
            let mut cx = match self.island_width {
                Some(iw) => (self.width - iw) / 2.0 - ISLAND_GAP * s - total,
                None => (self.width - total) / 2.0,
            };
            middle = has_clock.then_some(total);
            for (item, w) in sizes {
                self.put_item(item, cx, w, None, None)?;
                cx += w + gap;
            }
        }
        let mut right = self.width - pad;
        for item in self.cfg.right.clone().into_iter().rev() {
            if let Some(w) = self.prepare(item)? {
                let edge = right == self.width - pad;
                self.put_item(item, right - w, w, None, edge.then_some(self.width))?;
                right -= w + gap;
            }
        }
        // In steps, so that the island does not move with every digit.
        let step = 8.0 * s;
        self.clock_spot = middle.map(|total| {
            let width = clock_pill::steady(self.clock_spot.map_or(0.0, |c| c.width), total, step);
            let from = ((self.width - width) / 2.0).round();
            let room = clock_pill::room(from, from + width, x, right).min(self.width / 4.0);
            Spot { x: from, width, room: (room / step).floor() * step }
        });
        self.place_hover()
    }

    /// Draws `item`'s content and returns its width, or `None` when it has
    /// nothing to show right now.
    fn prepare(&mut self, item: BarItem) -> Result<Option<f32>> {
        let s = self.scale;
        Ok(match item {
            BarItem::Widgets if self.show_widgets => {
                let glyph = GLYPH_WIDGETS.to_string();
                Some(self.put_text(&self.widgets, &glyph, ICON_FONT, ICON_SIZE, Weight::Regular, 230)?.0)
            }
            BarItem::Pomodoro => match self.pomodoro_label.clone() {
                Some(label) => {
                    let icon = GLYPH_TIMER.to_string();
                    let (iw, _) =
                        self.put_text(&self.pomodoro_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 235)?;
                    let (pw, _) = self.put_text(&self.pomodoro, &label, TEXT_FONT, BODY, Weight::SemiBold, STRONG)?;
                    Some(iw + 6.0 * s + pw)
                }
                None => None,
            },
            BarItem::Stats if self.cfg.stats_graph && (self.cfg.show_cpu || self.cfg.show_ram) => {
                let graph = GRAPH_SAMPLES as f32 * GRAPH_STEP * s;
                let mut w = 0.0;
                if self.cfg.show_cpu {
                    let text = percent_text("CPU", self.cpu_pct);
                    w += graph
                        + 5.0 * s
                        + self.put_text(&self.stats, &text, TEXT_FONT, BODY, Weight::Regular, STRONG)?.0;
                }
                if self.cfg.show_ram {
                    if w > 0.0 {
                        w += 14.0 * s;
                    }
                    let text = percent_text("RAM", sysinfo::memory_load());
                    w += graph
                        + 5.0 * s
                        + self.put_text(&self.stats_ram, &text, TEXT_FONT, BODY, Weight::Regular, STRONG)?.0;
                }
                Some(w)
            }
            BarItem::Stats => {
                let mut parts = Vec::new();
                if self.cfg.show_cpu {
                    parts.push(percent_text("CPU", self.cpu_pct));
                }
                if self.cfg.show_ram {
                    parts.push(percent_text("RAM", sysinfo::memory_load()));
                }
                if parts.is_empty() {
                    None
                } else {
                    Some(self.put_text(&self.stats, &parts.join("    "), TEXT_FONT, BODY, Weight::Regular, STRONG)?.0)
                }
            }
            BarItem::Disk => {
                let text = format!("{} {}%", sysinfo::system_drive(), sysinfo::disk_load());
                Some(self.put_text(&self.disk, &text, TEXT_FONT, BODY, Weight::Regular, STRONG)?.0)
            }
            // Hidden while no screen lets Lunar read its brightness (a
            // monitor without DDC/CI); it comes back with one that does.
            BarItem::Brightness => match self.brightness {
                Some(pct) => {
                    let icon = GLYPH_BRIGHTNESS.to_string();
                    let (iw, _) =
                        self.put_text(&self.brightness_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 225)?;
                    let text = format!("{pct}%");
                    let (tw, _) =
                        self.put_text(&self.brightness_text, &text, TEXT_FONT, BODY, Weight::Regular, STRONG)?;
                    Some(iw + 5.0 * s + tw)
                }
                None => None,
            },
            BarItem::Battery => match self.battery {
                Some(b) => {
                    // The moon keeps its place in the picture with and
                    // without its orbit, so plugging in moves nothing.
                    let side = (BATTERY_ICON * s).round();
                    let colors = crate::theme::battery_palette(b.is_low());
                    let picture = if b.plugged { Picture::Orbit } else { Picture::Moon };
                    self.battery_icon.SetBrush(&self.battery_picture(&b, BATTERY_ICON, picture)?)?;
                    self.satellite.draw(&self.comp, side as u32, &colors, b.plugged)?;
                    self.satellite.turn(b.charging && !self.hidden)?;
                    self.battery_icon.SetSize(Vector2 { x: side, y: side })?;
                    // Centered on the bar's middle line, like the other icons.
                    self.battery_icon.SetCenterPoint(Vector3 { x: side / 2.0, y: side / 2.0, z: 0.0 })?;
                    let text = format!("{}%", b.percent);
                    let (r, g, blue, a) = colors.lit;
                    let style = TextStyle {
                        font: TEXT_FONT,
                        size: BODY * s,
                        weight: Weight::SemiBold,
                        color: argb(a, r, g, blue),
                        max_width: self.width / 3.0,
                    };
                    let img = self.comp.graphics.text(&text, &style)?;
                    self.battery_text.SetBrush(&img.brush)?;
                    self.battery_text.SetSize(Vector2 { x: img.width, y: img.height })?;
                    // Text is centered by its digits, as `put_text` does.
                    let middle = img.baseline - CAP_HEIGHT * 12.0 * s / 2.0;
                    self.battery_text.SetCenterPoint(Vector3 { x: img.width / 2.0, y: middle, z: 0.0 })?;
                    let tw = img.width;
                    Some(side + 2.0 * s + tw)
                }
                None => None,
            },
            BarItem::Tray => {
                let (bar, drawer) = self.tray_sets();
                let (size, gap) = ((TRAY_ICON * s).round(), TRAY_GAP * s);
                let mut w = bar.len() as f32 * (size + gap);
                self.drawer_parts.clear();
                for part in self.cfg.tray_items.clone() {
                    if let Some(pw) = self.prepare(part)? {
                        self.drawer_parts.push((part, pw));
                    }
                }
                if !drawer.is_empty() || !self.drawer_parts.is_empty() {
                    w += self.arrow_width()? + gap + self.drawer_width(drawer.len()) * self.drawer.amount();
                }
                (w > 0.0).then_some(w - gap)
            }
            BarItem::Clock => {
                let time = sysinfo::time_picture(self.cfg.time_picture());
                let clock = match self.cfg.date_picture() {
                    Some(date) => format!("{}   {time}", crate::window::local_date(&date, self.lang)),
                    None => time,
                };
                let mut w = self.put_text(&self.clock, &clock, TEXT_FONT, BODY, Weight::SemiBold, STRONG)?.0;
                self.clock_parts.clear();
                if self.clock_group_open() {
                    for part in self.cfg.clock_with.clone() {
                        if let Some(pw) = self.prepare(part)? {
                            self.clock_parts.push((part, pw));
                            w += CLOCK_GROUP_GAP * s + pw;
                        }
                    }
                }
                Some(w)
            }
            BarItem::Clocks if self.world.is_empty() => None,
            BarItem::Clocks => {
                let icon = GLYPH_GLOBE.to_string();
                let (iw, _) = self.put_text(&self.clocks_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 215)?;
                let text = self.world.join("   ");
                let (tw, _) = self.put_text(&self.clocks, &text, TEXT_FONT, BODY, Weight::Regular, STRONG)?;
                Some(iw + 6.0 * s + tw)
            }
            BarItem::Quick => {
                // Two sprites, so each icon is centered on its own.
                let network = network_glyphs(&self.link);
                let volume = crate::control::volume_glyph(self.level, self.muted).to_string();
                let (nw, _) = self.put_text(&self.quick, &network, ICON_FONT, ICON_SIZE, Weight::Regular, 230)?;
                let (vw, _) = self.put_text(&self.volume, &volume, ICON_FONT, ICON_SIZE, Weight::Regular, 230)?;
                Some(nw + QUICK_GAP * s + vw)
            }
            BarItem::Notifications => {
                let glyph = if self.quiet { GLYPH_QUIET } else { GLYPH_BELL };
                let (bw, _) =
                    self.put_text(&self.bell, &glyph.to_string(), ICON_FONT, ICON_SIZE, Weight::Regular, 230)?;
                if self.unread > 0 {
                    let count = if self.unread > 9 { "9+".to_string() } else { self.unread.to_string() };
                    self.put_text(&self.bell_count, &count, TEXT_FONT, 9.5, Weight::SemiBold, 245)?;
                }
                // The count sits on the bell's corner like a badge, in room
                // kept for it, so the items beside never move when it goes.
                Some(bw + BADGE_ROOM * s)
            }
            BarItem::Weather => match self.weather.clone() {
                Some((emoji, temp)) => {
                    let (iw, _) = self.put_text(&self.weather_icon, emoji, EMOJI_FONT, 12.0, Weight::Regular, 255)?;
                    let (tw, _) =
                        self.put_text(&self.weather_text, &temp, TEXT_FONT, BODY, Weight::SemiBold, STRONG)?;
                    Some(iw + 4.0 * s + tw)
                }
                None => None,
            },
            BarItem::Agenda => match self.event.clone() {
                Some(label) => {
                    let icon = GLYPH_CALENDAR.to_string();
                    let (iw, _) =
                        self.put_text(&self.agenda_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 215)?;
                    let (tw, _) = self.put_text(&self.agenda, &label, TEXT_FONT, BODY, Weight::Regular, STRONG)?;
                    Some(iw + 6.0 * s + tw)
                }
                None => None,
            },
            BarItem::Clipboard => {
                let icon = GLYPH_CLIPBOARD.to_string();
                Some(self.put_text(&self.clip_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 225)?.0)
            }
            BarItem::Eject if self.devices.is_empty() => None,
            BarItem::Eject => {
                let icon = GLYPH_USB.to_string();
                Some(self.put_text(&self.eject_icon, &icon, ICON_FONT, ICON_SIZE, Weight::Regular, 230)?.0)
            }
            BarItem::Focused => match self.focused_name.clone() {
                Some(name) => Some(self.put_text(&self.focused, &name, TEXT_FONT, BODY, Weight::SemiBold, STRONG)?.0),
                None => None,
            },
            BarItem::Widgets => None,
        })
    }

    /// Places a prepared item at `x` and adds its click zone, stretched to
    /// the screen edge (`from` or `to`) when it is the outermost item.
    fn put_item(&mut self, item: BarItem, x: f32, w: f32, from: Option<f32>, to: Option<f32>) -> Result<()> {
        let s = self.scale;
        match item {
            // The tray adds one zone per icon.
            BarItem::Tray => return self.render_tray(x),
            BarItem::Clock => {
                self.clock.SetOpacity(1.0)?;
                self.place(&self.clock, x)?;
                let cw = self.clock.Size()?.x;
                let half = 9.0 * s;
                let gap = CLOCK_GROUP_GAP * s;
                let parts = self.clock_parts.clone();
                self.clock_span = (x, x + w);
                if self.panel_open {
                    let (px, py) = (10.0 * s, 3.0 * s);
                    let h = self.height - 2.0 * py;
                    self.clock_plate.set_fill(&self.comp.compositor, crate::theme::row(48))?;
                    self.clock_plate.set_rect(x - px, py, cw + 2.0 * px, h, h / 2.0)?;
                    self.clock_plate.visual.SetIsVisible(true)?;
                }
                // The joined items keep their own clicks; the clock's zone
                // covers the time only.
                let mut px = x + cw + gap;
                for (n, (part, pw)) in parts.iter().enumerate() {
                    let last = n + 1 == parts.len();
                    let zone = self.place_item(*part, px)?;
                    let end = if last { to.unwrap_or(px + pw + half) } else { px + pw + gap / 2.0 };
                    self.zones.push((px - gap / 2.0, end, zone));
                    px += pw + gap;
                }
                let end = if parts.is_empty() { to.unwrap_or(x + cw + half) } else { x + cw + gap / 2.0 };
                self.zones.push((from.unwrap_or(x - half), end, Zone::Clock));
                return Ok(());
            }
            _ => {}
        }
        let zone = self.place_item(item, x)?;
        let half = 9.0 * s;
        self.zones.push((from.unwrap_or(x - half), to.unwrap_or(x + w + half), zone));
        Ok(())
    }

    /// Shows a prepared item (not the tray or the clock) at `x` and returns
    /// its click zone.
    fn place_item(&mut self, item: BarItem, x: f32) -> Result<Zone> {
        let s = self.scale;
        let show = |bar: &Self, sprite: &SpriteVisual, x: f32| -> Result<()> {
            bar.place(sprite, x)?;
            sprite.SetOpacity(1.0)
        };
        Ok(match item {
            BarItem::Widgets => {
                show(self, &self.widgets, x)?;
                Zone::Widgets
            }
            BarItem::Pomodoro => {
                show(self, &self.pomodoro_icon, x)?;
                let iw = self.pomodoro_icon.Size()?.x;
                show(self, &self.pomodoro, x + iw + 6.0 * s)?;
                Zone::Pomodoro
            }
            BarItem::Stats if self.cfg.stats_graph && (self.cfg.show_cpu || self.cfg.show_ram) => {
                let graph = GRAPH_SAMPLES as f32 * GRAPH_STEP * s;
                let mut cx = x;
                if self.cfg.show_cpu {
                    let hist: Vec<u32> = self.cpu_hist.iter().copied().collect();
                    self.render_graph(cx, &hist)?;
                    cx += graph + 5.0 * s;
                    show(self, &self.stats, cx)?;
                    cx += self.stats.Size()?.x + 14.0 * s;
                }
                if self.cfg.show_ram {
                    let hist: Vec<u32> = self.ram_hist.iter().copied().collect();
                    self.render_graph(cx, &hist)?;
                    cx += graph + 5.0 * s;
                    show(self, &self.stats_ram, cx)?;
                }
                Zone::Stats
            }
            BarItem::Stats => {
                show(self, &self.stats, x)?;
                Zone::Stats
            }
            BarItem::Weather => {
                show(self, &self.weather_icon, x)?;
                let iw = self.weather_icon.Size()?.x;
                show(self, &self.weather_text, x + iw + 4.0 * s)?;
                Zone::Weather
            }
            BarItem::Agenda => {
                show(self, &self.agenda_icon, x)?;
                let iw = self.agenda_icon.Size()?.x;
                show(self, &self.agenda, x + iw + 6.0 * s)?;
                Zone::Agenda
            }
            BarItem::Clipboard => {
                show(self, &self.clip_icon, x)?;
                Zone::Clipboard
            }
            BarItem::Eject => {
                show(self, &self.eject_icon, x)?;
                Zone::Eject
            }
            BarItem::Focused => {
                show(self, &self.focused, x)?;
                Zone::Focused
            }
            BarItem::Disk => {
                show(self, &self.disk, x)?;
                Zone::Disk
            }
            BarItem::Brightness => {
                show(self, &self.brightness_icon, x)?;
                let iw = self.brightness_icon.Size()?.x;
                show(self, &self.brightness_text, x + iw + 5.0 * s)?;
                Zone::Brightness
            }
            BarItem::Battery => {
                show(self, &self.battery_icon, x)?;
                let iw = self.battery_icon.Size()?.x;
                show(self, &self.battery_text, x + iw + 2.0 * s)?;
                Zone::Battery
            }
            BarItem::Quick => {
                show(self, &self.quick, x)?;
                let nw = self.quick.Size()?.x;
                show(self, &self.volume, x + nw + QUICK_GAP * s)?;
                Zone::QuickSettings
            }
            BarItem::Notifications => {
                show(self, &self.bell, x)?;
                if self.unread > 0 {
                    let bw = self.bell.Size()?.x;
                    let top = self.bell.Offset()?.y - 4.0 * s;
                    self.bell_count.SetOffset(Vector3 { x: (x + bw - 3.0 * s).round(), y: top.round(), z: 0.0 })?;
                    self.bell_count.SetOpacity(1.0)?;
                }
                Zone::Notifications
            }
            BarItem::Clocks => {
                show(self, &self.clocks_icon, x)?;
                let iw = self.clocks_icon.Size()?.x;
                show(self, &self.clocks, x + iw + 6.0 * s)?;
                Zone::Clocks
            }
            BarItem::Clock | BarItem::Tray => Zone::Clock,
        })
    }

    /// The key that places a tray icon (see [`tray_drawer::icon_key`]).
    fn tray_key(&mut self, icon: &tray::Icon) -> String {
        let exe = self
            .tray_exes
            .entry(icon.hwnd)
            .or_insert_with(|| {
                shell_win::windows_list::exe_path_of(HWND(icon.hwnd as usize as *mut _)).unwrap_or_default()
            })
            .clone();
        tray_drawer::icon_key(&exe, icon.uid, icon.guid)
    }

    fn place_of(&self, key: &str) -> Place {
        let c = &self.cfg;
        match tray_drawer::place_of(key, &c.tray_bar, &c.tray_hidden, c.tray_drawer) {
            Place::Drawer if self.revealed.contains_key(key) => Place::Bar,
            place => place,
        }
    }

    /// Tray icons with their images, `(index, image)`: those in the bar,
    /// then those in the drawer.
    #[allow(clippy::type_complexity)]
    fn tray_sets(&mut self) -> (Vec<(usize, CompositionSurfaceBrush)>, Vec<(usize, CompositionSurfaceBrush)>) {
        if !self.cfg.tray_icons {
            return (Vec::new(), Vec::new());
        }
        // Explorer's own icons (volume, network) repeat Lunar's controls.
        let visible: Vec<(usize, tray::Icon)> = self
            .tray
            .visible()
            .filter(|(_, icon)| !tray_host::owned_by_explorer(icon.hwnd))
            .map(|(i, icon)| (i, icon.clone()))
            .collect();
        let (mut bar, mut drawer) = (Vec::new(), Vec::new());
        for (i, icon) in visible {
            let key = self.tray_key(&icon);
            let place = self.place_of(&key);
            if place == Place::Hidden {
                continue;
            }
            if let Some(b) = self.tray_image(icon.icon) {
                if place == Place::Bar {
                    bar.push((i, b));
                } else {
                    drawer.push((i, b));
                }
            }
        }
        (bar, drawer)
    }

    fn arrow_width(&self) -> Result<f32> {
        let glyph = if self.drawer.is_open() { GLYPH_DRAWER_OPEN } else { GLYPH_DRAWER_CLOSED };
        Ok(self.put_text(&self.tray_arrow, &glyph.to_string(), ICON_FONT, 10.0, Weight::Regular, 200)?.0)
    }

    /// Width of the open drawer: `icons` app icons, then Lunar's items,
    /// each with the space after it.
    fn drawer_width(&self, icons: usize) -> f32 {
        let gap = TRAY_GAP * self.scale;
        let size = (TRAY_ICON * self.scale).round();
        icons as f32 * (size + gap) + self.drawer_parts.iter().map(|(_, w)| w + gap).sum::<f32>()
    }

    /// What draws `item`, to fade it with the drawer (graph bars aside).
    fn sprites_of(&self, item: BarItem) -> Vec<&SpriteVisual> {
        match item {
            BarItem::Widgets => vec![&self.widgets],
            BarItem::Pomodoro => vec![&self.pomodoro_icon, &self.pomodoro],
            BarItem::Stats if self.cfg.stats_graph => {
                let mut v = Vec::new();
                if self.cfg.show_cpu {
                    v.push(&self.stats);
                }
                if self.cfg.show_ram {
                    v.push(&self.stats_ram);
                }
                v
            }
            BarItem::Stats => vec![&self.stats],
            BarItem::Disk => vec![&self.disk],
            BarItem::Quick => vec![&self.quick, &self.volume],
            BarItem::Notifications if self.unread > 0 => vec![&self.bell, &self.bell_count],
            BarItem::Notifications => vec![&self.bell],
            BarItem::Brightness => vec![&self.brightness_icon, &self.brightness_text],
            BarItem::Weather => vec![&self.weather_icon, &self.weather_text],
            BarItem::Agenda => vec![&self.agenda_icon, &self.agenda],
            BarItem::Clipboard => vec![&self.clip_icon],
            BarItem::Focused => vec![&self.focused],
            BarItem::Clocks => vec![&self.clocks_icon, &self.clocks],
            BarItem::Eject => vec![&self.eject_icon],
            BarItem::Battery => vec![&self.battery_icon, &self.battery_text],
            BarItem::Clock | BarItem::Tray => Vec::new(),
        }
    }

    /// Draws the tray from `left` to the right: the drawer (as far as it is
    /// open), its arrow, then the icons always in the bar.
    fn render_tray(&mut self, left: f32) -> Result<()> {
        let s = self.scale;
        let size = (TRAY_ICON * s).round();
        let gap = TRAY_GAP * s;
        let (bar, drawer) = self.tray_sets();
        let amount = self.drawer.amount();
        let mut x = left;
        let mut used = 0;
        let mut put = |bar: &mut Self, brush: &CompositionSurfaceBrush, x: f32, opacity: f32| -> Result<()> {
            if used == bar.tray_sprites.len() {
                let v = bar.comp.compositor.CreateSpriteVisual()?;
                bar._win.root.Children()?.InsertAtTop(&v)?;
                bar.tray_sprites.push(v);
            }
            let sprite = &bar.tray_sprites[used];
            used += 1;
            sprite.SetBrush(brush)?;
            sprite.SetSize(Vector2 { x: size, y: size })?;
            sprite.SetOffset(Vector3 { x: x.round(), y: ((bar.height - size) / 2.0).round(), z: 0.0 })?;
            sprite.SetOpacity(opacity)?;
            sprite.SetIsVisible(opacity > 0.0)
        };
        let parts = self.drawer_parts.clone();
        if !drawer.is_empty() || !parts.is_empty() {
            // The drawer slides out from under the arrow: icons whose place
            // is still left of the opened part fade in as they come.
            let full = self.drawer_width(drawer.len());
            let shown = full * amount;
            let start = x + shown - full;
            for (n, (index, brush)) in drawer.iter().enumerate() {
                let ix = start + n as f32 * (size + gap);
                let opacity = ((ix + size - x) / size).clamp(0.0, 1.0) * amount;
                if opacity > 0.0 {
                    put(self, brush, ix, opacity)?;
                    if self.drawer.is_open() {
                        self.zones.push((ix - gap / 2.0, ix + size + gap / 2.0, Zone::Tray(*index)));
                    }
                }
            }
            // Lunar's own items come after the icons, beside the arrow.
            let mut ix = start + drawer.len() as f32 * (size + gap);
            for (item, w) in parts {
                let opacity = ((ix + w - x) / w.max(1.0)).clamp(0.0, 1.0) * amount;
                if opacity > 0.0 {
                    let graphs = self.graph_used;
                    let zone = self.place_item(item, ix)?;
                    for sprite in self.sprites_of(item).into_iter().chain(&self.graph_bars[graphs..self.graph_used]) {
                        sprite.SetOpacity(opacity)?;
                    }
                    if self.drawer.is_open() {
                        self.zones.push((ix - gap / 2.0, ix + w + gap / 2.0, zone));
                    }
                }
                ix += w + gap;
            }
            if self.drawer.is_open() {
                self.drawer_span = (x - gap / 2.0, x + shown);
            }
            x += shown;
            let aw = self.arrow_width()?;
            self.place(&self.tray_arrow, x)?;
            self.tray_arrow.SetOpacity(1.0)?;
            self.zones.push((x - gap / 2.0, x + aw + gap / 2.0, Zone::TrayArrow));
            x += aw + gap;
        }
        for (index, brush) in &bar {
            put(self, brush, x, 1.0)?;
            self.zones.push((x - gap / 2.0, x + size + gap / 2.0, Zone::Tray(*index)));
            x += size + gap;
        }
        Ok(())
    }

    /// Opens or closes the tray drawer, animated when animations are on.
    fn toggle_drawer(&mut self) {
        self.drawer.toggle(crate::theme::animations());
        self.slide_at = Instant::now();
        unsafe {
            if self.drawer.moving() {
                SetTimer(Some(self.hwnd), TIMER_SLIDE, SLIDE_MS, None);
            }
            if self.drawer.is_open() {
                SetTimer(Some(self.hwnd), TIMER_DRAWER_IDLE, DRAWER_IDLE_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_DRAWER_IDLE);
            }
        }
        self.render();
    }

    fn on_slide_tick(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.slide_at).as_secs_f32() * 1000.0;
        self.slide_at = now;
        if !self.drawer.step(elapsed) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_SLIDE);
            }
        }
        self.render();
    }

    /// The arrow's right click: asks the host to open the "Tray icons"
    /// panel, where each icon is placed.
    fn ask_tray_panel(&mut self) {
        let icons: Vec<tray::Icon> = self
            .tray
            .visible()
            .filter(|(_, icon)| !tray_host::owned_by_explorer(icon.hwnd))
            .map(|(_, icon)| icon.clone())
            .collect();
        let mut entries = Vec::new();
        for icon in &icons {
            let key = self.tray_key(icon);
            if entries.iter().any(|e: &crate::tray_panel::Entry| e.key == key) {
                continue;
            }
            let place = tray_drawer::place_of(&key, &self.cfg.tray_bar, &self.cfg.tray_hidden, self.cfg.tray_drawer);
            let exe = self.tray_exes.get(&icon.hwnd).cloned().unwrap_or_default();
            let name =
                icon.tip.lines().next().map(str::trim).filter(|t| !t.is_empty()).map(String::from).unwrap_or_else(
                    || exe.rsplit(['\\', '/']).next().unwrap_or("?").trim_end_matches(".exe").to_string(),
                );
            let image = self.tray_image(icon.icon);
            entries.push(crate::tray_panel::Entry { key, name, image, place });
        }
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        self.tray_panel_request = Some((entries, pt.x + (60.0 * self.scale) as i32));
    }

    /// The "Tray icons" panel to open: its rows and the screen x its right
    /// edge goes to.
    pub fn take_tray_panel_request(&mut self) -> Option<(Vec<crate::tray_panel::Entry>, i32)> {
        self.tray_panel_request.take()
    }

    /// Places tray icons as chosen in the panel; the host saves the
    /// settings from [`TopBar::take_config_change`].
    pub fn place_tray_icons(&mut self, choices: &[(String, Place)], drawer: Option<bool>) {
        if let Some(on) = drawer {
            self.cfg.tray_drawer = on;
        }
        for (key, place) in choices {
            tray_drawer::set_place(&mut self.cfg.tray_bar, &mut self.cfg.tray_hidden, key, *place);
            self.revealed.remove(key);
            log::info!("tray: {key} moved to {place:?}");
        }
        if !self.cfg.tray_drawer && self.drawer.is_open() {
            self.drawer.set_open(false, false);
        }
        self.config_change = Some(self.cfg.clone());
        self.render();
    }

    /// Settings changed from the bar, once, for the host to save.
    pub fn take_config_change(&mut self) -> Option<TopBarConfig> {
        self.config_change.take()
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        if !self.hidden {
            self.render();
        }
    }

    /// Shows drawer icons that changed in the bar for a moment.
    fn reveal_changes(&mut self) {
        let icons: Vec<tray::Icon> = self.tray.icons.clone();
        let mut sigs = Vec::new();
        for icon in &icons {
            let key = self.tray_key(icon);
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&(icon.icon, &icon.tip), &mut h);
            sigs.push((key, std::hash::Hasher::finish(&h)));
        }
        if self.cfg.tray_drawer && self.cfg.tray_reveal && !self.drawer.is_open() {
            let until = Instant::now() + REVEAL_FOR;
            for key in tray_drawer::changed(&self.tray_sigs, &sigs) {
                let c = &self.cfg;
                if tray_drawer::place_of(key, &c.tray_bar, &c.tray_hidden, true) == Place::Drawer {
                    self.revealed.insert(key.to_string(), until);
                }
            }
            if !self.revealed.is_empty() {
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_REVEAL, 1000, None);
                }
            }
        }
        self.tray_sigs = sigs;
    }

    fn on_reveal_tick(&mut self) {
        let now = Instant::now();
        let before = self.revealed.len();
        self.revealed.retain(|_, until| *until > now);
        if self.revealed.is_empty() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
            }
        }
        if self.revealed.len() != before && !self.hidden {
            self.render();
        }
    }

    /// The image of an icon handle, read once and cached.
    fn tray_image(&mut self, handle: u32) -> Option<CompositionSurfaceBrush> {
        if !self.tray_images.contains_key(&handle) {
            let px = (TRAY_ICON * self.scale).round() as u32;
            let image = icons::hicon_to_pixels(HICON(handle as usize as *mut _))
                .and_then(|p| self.comp.graphics.image_brush(p.width, p.height, &p.bgra, px).ok());
            if image.is_none() {
                log::info!("tray icon {handle:#x}: image could not be read");
            }
            self.tray_images.insert(handle, image);
        }
        self.tray_images.get(&handle).cloned().flatten()
    }

    /// Starts or stops the tray host to match the settings.
    fn sync_tray_host(&mut self) {
        if self.cfg.tray_icons {
            tray_host::start(self.hwnd, WM_TOPBAR_TRAY);
        } else if tray_host::is_running() {
            tray_host::stop();
            self.clear_tray();
        }
    }

    /// Apps changed their icons: note the versions they ask for, and read
    /// the icons from Explorer's tray once the calls settle.
    fn on_tray_commands(&mut self) {
        for cmd in tray_host::take_commands() {
            if cmd.message == tray::NIM_SETVERSION {
                self.tray_versions.insert((cmd.hwnd, cmd.uid), cmd.version);
            }
        }
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_TRAY, TRAY_SETTLE_MS, None);
        }
    }

    /// Takes the icon list from Explorer's tray, which gets every call
    /// first and so always has the full list, with what a click must send.
    fn sync_tray(&mut self) {
        if !self.cfg.tray_icons || !tray_host::is_running() {
            return;
        }
        let mut copies = HashMap::new();
        let mut icons = Vec::new();
        for c in tray_host::explorer_icons() {
            let copy = match self.tray_copies.get(&c.icon).or_else(|| copies.get(&c.icon)) {
                Some(&copy) => copy,
                None => tray_host::copy_icon(c.icon),
            };
            copies.insert(c.icon, copy);
            icons.push(tray::Icon {
                hwnd: c.hwnd,
                uid: c.uid,
                guid: None,
                callback: c.callback,
                icon: copy,
                tip: c.tip,
                hidden: c.state & 1 != 0,
                version: self.tray_versions.get(&(c.hwnd, c.uid)).copied().unwrap_or(0),
            });
        }
        for (source, copy) in &self.tray_copies {
            if !copies.contains_key(source) {
                tray_host::release_icon(*copy);
            }
        }
        self.tray_copies = copies;
        let used: Vec<u32> = icons.iter().map(|i| i.icon).collect();
        self.tray_images.retain(|h, _| used.contains(h));
        if icons != self.tray.icons {
            log::info!(
                "tray: {} icons from Explorer's tray: {}",
                icons.len(),
                icons.iter().map(|i| format!("{:#x}/{}", i.hwnd, i.uid)).collect::<Vec<_>>().join(", ")
            );
            self.tray.icons = icons;
            self.tray_exes.retain(|h, _| self.tray.icons.iter().any(|i| i.hwnd == *h));
            self.reveal_changes();
            if !self.hidden {
                self.render();
            }
        }
    }

    /// Drops the icons and Lunar's copies of them.
    fn clear_tray(&mut self) {
        for copy in std::mem::take(&mut self.tray_copies).into_values() {
            tray_host::release_icon(copy);
        }
        self.tray = Tray::default();
        self.tray_images.clear();
    }

    /// Sends a click on tray icon `index` to its app, the way the native
    /// tray does.
    fn click_tray(&mut self, index: usize, right: bool) {
        let Some(icon) = self.tray.icons.get(index).cloned() else { return };
        let hwnd = HWND(icon.hwnd as usize as *mut _);
        log::info!(
            "tray click ({}): window {:#x}, id {}, callback {:#x}, version {}",
            if right { "right" } else { "left" },
            icon.hwnd,
            icon.uid,
            icon.callback,
            icon.version
        );
        if icon.callback == 0 {
            log::warn!("tray: this icon gave no callback message; the click cannot reach its app");
            return;
        }
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            // Lets the app bring its menu or window to the front.
            let _ = AllowSetForegroundWindow(pid);
        }
        for (wparam, lparam) in tray::click_messages(&icon, right, pt.x, pt.y) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), icon.callback, WPARAM(wparam), LPARAM(lparam));
            }
        }
    }

    fn schedule_clock(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_CLOCK, sysinfo::ms_until_next(self.cfg.show_seconds) + 15, None);
        }
    }

    fn schedule_stats(&self) {
        unsafe {
            // The tray is read here too: apps' calls do not reach Lunar while
            // Explorer's tray is in a higher window band.
            if self.shows_figures() || self.cfg.tray_icons {
                SetTimer(Some(self.hwnd), TIMER_STATS, STATS_INTERVAL_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
            }
        }
    }

    fn on_click(&mut self, x: f32, right: bool) {
        let Some(&(_, _, zone)) = self.zones.iter().find(|(a, b, _)| x >= *a && x <= *b) else {
            if self.on_pill(x) {
                self.wing_events.push(WingEvent::Click(x, right));
            } else if right {
                self.bar_menu();
            }
            return;
        };
        if let Zone::Tray(i) = zone {
            self.click_tray(i, right);
            if self.drawer.is_open() {
                // Still in use: the drawer stays a while longer.
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_DRAWER_IDLE, DRAWER_IDLE_MS, None);
                }
            }
            return;
        }
        if zone == Zone::TrayArrow {
            if right {
                self.ask_tray_panel();
            } else {
                self.toggle_drawer();
            }
            return;
        }
        if self.in_drawer(x) {
            // In use: the drawer stays a while longer.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_DRAWER_IDLE, DRAWER_IDLE_MS, None);
            }
        }
        if right {
            if let Some(item) = zone.item() {
                self.item_menu(item);
            }
            return;
        }
        match zone {
            Zone::Tray(_) | Zone::TrayArrow => {}
            Zone::Stats => {
                launch::open("taskmgr.exe", None);
            }
            Zone::Disk => {
                launch::open("explorer.exe", Some("shell:MyComputerFolder"));
            }
            // Lunar's own notification list: Windows 10 does not open its
            // Action Center while its taskbar is hidden. The clock opens the
            // widgets, which hold the calendar.
            Zone::Notifications => self.notifications_requested = true,
            Zone::Clock => self.widgets_requested = true,
            Zone::QuickSettings | Zone::Brightness => self.controls_requested = true,
            Zone::Widgets | Zone::Pomodoro | Zone::Weather | Zone::Agenda | Zone::Clocks => {
                self.widgets_requested = true
            }
            Zone::Battery => self.power_menu(),
            Zone::Clipboard => self.clip_menu(),
            Zone::Focused => self.focused_menu(),
            Zone::Eject => self.eject_menu(),
        }
    }

    /// Whether bar pixel `x` is in the open drawer.
    fn in_drawer(&self, x: f32) -> bool {
        self.drawer.is_open() && x >= self.drawer_span.0 && x < self.drawer_span.1
    }

    /// An item's right-click menu: into the tray drawer or back on the bar,
    /// or off the bar until it is added again in Settings.
    fn item_menu(&mut self, item: BarItem) {
        use crate::menu::{glyph, Entry};
        if !item.joins_tray() {
            return;
        }
        let kept = self.cfg.tray_items.contains(&item);
        let entry = if kept {
            Entry::item(CMD_TO_BAR, glyph::PIN, settings::BAR_LEAVE_TRAY.get(self.lang))
        } else {
            Entry::item(CMD_TO_TRAY, GLYPH_DRAWER_CLOSED, settings::BAR_TO_TRAY.get(self.lang))
        };
        let title = settings::bar_item_label(item).get(self.lang).to_string();
        let remove = Entry::item(CMD_REMOVE, glyph::REMOVE, settings::BAR_REMOVE.get(self.lang));
        let edit = match self.menu_at_cursor(vec![Entry::Header { icon: None, title, note: None }, entry, remove]) {
            Some(CMD_TO_TRAY) => BarEdit::IntoTray,
            Some(CMD_TO_BAR) => BarEdit::OtherSide,
            Some(CMD_REMOVE) => BarEdit::Remove,
            _ => return,
        };
        self.cfg.edit(item, edit);
        log::info!("top bar: {} edited ({edit:?})", item.key());
        self.config_change = Some(self.cfg.clone());
        self.render();
    }

    /// The battery's menu, under its moon: the charge, the time left and the
    /// power modes, each a click away.
    pub fn power_menu(&mut self) {
        use crate::menu::{glyph, Entry, Side, Update};
        // The charger may have moved since the last look, and no change of
        // source is followed while the menu is open.
        if !crate::smoke::running() {
            self.set_battery(shell_win::power::battery());
        }
        let Some(battery) = self.battery else { return };
        let Some(&(from, to, _)) = self.zones.iter().find(|z| z.2 == Zone::Battery) else { return };
        let power = power_mode::read();
        self.check_power_pick(power.mode(), battery.plugged);
        let (title, detail) = battery.lines(self.lang);
        let mut entries = vec![
            Entry::Header {
                icon: self
                    .battery_picture(&battery, 32.0, if battery.plugged { Picture::Whole } else { Picture::Moon })
                    .ok()
                    .and_then(|b| b.cast().ok()),
                title: title.into(),
                note: Some(detail),
            },
            Entry::Line,
        ];
        let modes = power.modes();
        for (i, &mode) in modes.iter().enumerate() {
            entries.push(Entry::Choice {
                id: CMD_POWER_MODE + i,
                glyph: match mode {
                    Mode::High => '\u{E945}',
                    Mode::Performance => '\u{EC4A}',
                    Mode::Balanced => '\u{EC49}',
                    Mode::Saver => '\u{E863}',
                },
                label: mode.label(self.lang).into(),
                active: power.mode() == Some(mode),
            });
        }
        // The PC maker's plans, by the name Windows gives them.
        let others = power.others();
        for (i, plan) in others.iter().enumerate() {
            entries.push(Entry::Choice {
                id: CMD_POWER_PLAN + i,
                glyph: glyph::POWER,
                label: plan.name.clone(),
                active: power.active == plan.id,
            });
        }
        let pt = self.lang == Lang::PtBr;
        entries.push(Entry::Line);
        let label = if pt { "Configurações de energia" } else { "Power settings" };
        entries.push(Entry::item(CMD_POWER_SETTINGS, glyph::SETTINGS, label));

        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let work = shell_win::monitors::chosen().work;
        let at = POINT { x: rc.left + ((from + to) / 2.0) as i32, y: work.top };
        let opened = std::time::Instant::now();
        // Nobody closes it during a smoke run.
        let mut feed = || match crate::smoke::running() && opened.elapsed().as_millis() > 3000 {
            true => Update::Choose(usize::MAX),
            false => Update::Keep,
        };
        let picked = crate::menu::show_live(&self.comp, entries, at, Side::Below, work, &mut feed);
        let (name, done) = match picked {
            Some(CMD_POWER_SETTINGS) => {
                launch::open("ms-settings:powersleep", None);
                return;
            }
            Some(id) if (CMD_POWER_MODE..CMD_POWER_MODE + modes.len()).contains(&id) => {
                let mode = modes[id - CMD_POWER_MODE];
                let done = power_mode::set_mode(mode);
                if done {
                    // The charger may have moved while the menu was open.
                    let plugged = self.battery.map_or(battery.plugged, |b| b.plugged);
                    self.set_power_pick(Some(Pick { mode, plugged }));
                }
                (mode.label(self.lang).to_string(), done)
            }
            Some(id) if (CMD_POWER_PLAN..CMD_POWER_PLAN + others.len()).contains(&id) => {
                let plan = others[id - CMD_POWER_PLAN];
                let done = power_mode::set_plan(plan.id);
                if done {
                    self.set_power_pick(None);
                }
                (plan.name.clone(), done)
            }
            _ => return,
        };
        if done {
            self.power_picked = Some(name);
        } else {
            let text = if pt { "O Windows não aceitou" } else { "Windows did not accept" };
            self.show_message(&format!("{text}: {name}"));
        }
    }

    fn set_power_pick(&mut self, pick: Option<Pick>) {
        self.power_pick = pick;
        self.source_changed = None;
        let path = power_pick_path();
        let saved = match pick {
            Some(pick) => std::fs::write(&path, pick.to_text()),
            None if path.exists() => std::fs::remove_file(&path),
            None => Ok(()),
        };
        if let Err(e) = saved {
            log::warn!("{}: {e}", path.display());
        }
    }

    /// Lets go of the pick when the mode was changed outside Lunar.
    fn check_power_pick(&mut self, now: Option<Mode>, plugged: bool) {
        // Battery saver holds Windows back for a while: not a change.
        if self.power_pick.is_some_and(|p| p.is_outdated(now, plugged)) && !shell_win::desktop::battery_saver() {
            log::info!("power mode: changed to {now:?} outside Lunar");
            self.set_power_pick(None);
        }
    }

    /// Sets the picked mode for the source the PC now runs from: at once,
    /// and again if Windows changed it while settling on that source.
    fn follow_charger(&mut self, plugged: bool) {
        let Some(pick) = self.power_pick else { return };
        if crate::smoke::running() || !pick.is_due(plugged) {
            self.source_changed = None;
            return;
        }
        let since = self.source_changed.map(|at| at.elapsed());
        if since.is_some_and(|t| t < SOURCE_SETTLE) {
            return;
        }
        if power_mode::read().mode() != Some(pick.mode) {
            log::info!("power mode: the charger went {}", if plugged { "in" } else { "out" });
            power_mode::set_mode(pick.mode);
        }
        if since.is_some() {
            self.set_power_pick(Some(Pick { plugged, ..pick }));
        } else {
            self.source_changed = Some(Instant::now());
        }
    }

    /// The battery's moon as a picture `side` logical pixels wide.
    fn battery_picture(&self, b: &Battery, side: f32, picture: Picture) -> Result<CompositionSurfaceBrush> {
        let side = (side * self.scale).round() as u32;
        let pixels = battery::pixels(side, b.phase(), picture, &crate::theme::battery_palette(b.is_low()));
        self.comp.graphics.image_brush(side, side, &pixels, side)
    }

    /// The devices that need a safe removal; a pick removes one.
    fn eject_menu(&mut self) {
        use crate::menu::Entry;
        let title = settings::bar_item_label(BarItem::Eject).get(self.lang).to_string();
        let mut entries = vec![Entry::Header { icon: None, title, note: None }];
        for (i, device) in self.devices.iter().enumerate() {
            let busy = self.removing.contains(&device.id);
            entries.push(Entry::item(CMD_DEVICE + i, GLYPH_USB, &device.label()).disabled(busy));
        }
        let picked = self.menu_at_cursor(entries).and_then(|id| id.checked_sub(CMD_DEVICE));
        if let Some(device) = picked.and_then(|i| self.devices.get(i)).cloned() {
            self.removing.push(device.id);
            eject::remove(self.hwnd, WM_TOPBAR_DEVICES, device);
        }
    }

    /// Reads the removable devices, when the bar shows them.
    fn refresh_devices(&mut self) {
        if self.has(BarItem::Eject) {
            eject::refresh(self.hwnd, WM_TOPBAR_DEVICES);
        }
    }

    /// Follows devices coming and going, and tells how removals ended.
    /// Costs next to nothing when nothing changed. `island` says whether
    /// the island can show the message.
    pub fn check_devices(&mut self, island: bool) {
        if eject::take_change() {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_DEVICES, DEVICES_SETTLE_MS, None);
            }
        }
        for outcome in eject::take_outcomes() {
            self.removing.retain(|id| *id != outcome.device.id);
            let (title, body) = removal_words(self.lang, outcome.removed);
            if island {
                self.next_notice = self.next_notice.wrapping_sub(1);
                self.notices.push(Toast {
                    id: self.next_notice,
                    app_name: settings::bar_item_label(BarItem::Eject).get(self.lang).to_string(),
                    app_id: String::new(),
                    title: title.to_string(),
                    body: format!("{}. {body}", outcome.device.label()),
                    icon: None,
                    reveal: None,
                    created: 0,
                });
            } else {
                self.show_message(&format!("{title}\n{}. {body}", outcome.device.label()));
            }
        }
        if let Some(devices) = eject::take_devices() {
            // A device gone without an answer is no longer being removed.
            self.removing.retain(|id| devices.iter().any(|d| d.id == *id));
            if devices != self.devices {
                log::info!("top bar: {} device(s) to remove safely", devices.len());
                self.devices = devices;
                if !self.hidden {
                    self.render();
                }
            }
        }
    }

    /// Notices for the island since the last call.
    pub fn take_notices(&mut self) -> Vec<Toast> {
        std::mem::take(&mut self.notices)
    }

    /// Shows `text` under the right end of the bar for a few seconds.
    fn show_message(&mut self, text: &str) {
        let screen = shell_win::monitors::chosen().rect;
        self.message.show(&self.comp, text, screen.right, screen.top + self.height as i32, screen);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_MESSAGE, MESSAGE_MS, None);
        }
    }

    /// True once after the Wi-Fi and volume icons were clicked: the host
    /// then opens or closes the control center.
    pub fn take_controls_request(&mut self) -> bool {
        std::mem::take(&mut self.controls_requested)
    }

    /// True once after the bell was clicked: the host shows the list.
    pub fn take_notifications_request(&mut self) -> bool {
        std::mem::take(&mut self.notifications_requested)
    }

    /// Keeps the tips away while a panel is open right under the bar.
    pub fn set_covered(&mut self, covered: bool) {
        if covered && !self.covered {
            self.hide_tip();
        }
        self.covered = covered;
    }

    /// Marks the clock while the widgets panel is open.
    pub fn set_panel_open(&mut self, open: bool) {
        if open != self.panel_open {
            self.panel_open = open;
            self.render();
        }
    }

    /// The island's width while it shows what is playing (`None` when it
    /// is hidden), so the center items can sit beside it.
    pub fn set_island_width(&mut self, width: Option<f32>) {
        let width = width.map(f32::round);
        if width != self.island_width {
            self.island_width = width;
            if !self.cfg.center.is_empty() && !self.hidden {
                self.render();
            }
        }
    }

    /// Where the clock is when it sits in the middle of the bar.
    pub fn clock_spot(&self) -> Option<Spot> {
        self.clock_spot
    }

    /// Shows the island's `pill` under the clock, or takes it out; `span`
    /// is where it is now.
    pub fn set_pill(&mut self, pill: Option<&ContainerVisual>, span: Option<(f32, f32)>) {
        self.pill_span = span;
        if pill == self.pill.as_ref() {
            return;
        }
        let changed = self._win.root.Children().and_then(|children| {
            if let Some(old) = self.pill.take() {
                children.Remove(&old)?;
            }
            match pill {
                Some(new) => children.InsertAbove(new, &self.glass.visual),
                None => Ok(()),
            }
        });
        match changed {
            Ok(()) => self.pill = pill.cloned(),
            Err(e) => log::warn!("top bar: the island around the clock: {e}"),
        }
    }

    /// `x` is on the island's pill (the clock's own zones come first).
    fn on_pill(&self, x: f32) -> bool {
        self.pill_span.is_some_and(|(from, to)| x >= from && x <= to)
    }

    /// `x` is on a wing of the pill: on it, and on no item of the bar.
    fn on_wing(&self, x: f32) -> bool {
        self.on_pill(x) && !self.zones.iter().any(|(a, b, _)| x >= *a && x <= *b)
    }

    /// The mouse over the island's wings since the last call.
    pub fn take_wing_events(&mut self) -> Vec<WingEvent> {
        std::mem::take(&mut self.wing_events)
    }

    /// True once after the clock, the widgets button or the pomodoro was
    /// clicked.
    pub fn take_widgets_request(&mut self) -> bool {
        std::mem::take(&mut self.widgets_requested)
    }

    /// Something on the bar is measured every few seconds.
    fn shows_figures(&self) -> bool {
        self.cfg.show_cpu || self.cfg.show_ram || self.shows_brightness()
    }

    /// Whether the bar shows the brightness item.
    fn shows_brightness(&self) -> bool {
        self.has(BarItem::Brightness)
    }

    /// Unread notifications and Do Not Disturb, for the bell.
    pub fn set_notifications(&mut self, unread: u32, quiet: bool) {
        if (unread, quiet) != (self.unread, self.quiet) {
            (self.unread, self.quiet) = (unread, quiet);
            if !self.hidden {
                self.render();
            }
        }
    }

    /// The connection in use; the network icon follows it.
    pub fn set_link(&mut self, link: &shell_win::controls::Link) {
        if *link != self.link {
            self.link = link.clone();
            if !self.hidden {
                self.render();
            }
        }
    }

    /// The laptop's battery to show; `None` hides the item.
    pub fn set_battery(&mut self, battery: Option<Battery>) {
        let look = |b: Option<Battery>| b.map(|b| (b.percent, b.plugged, b.charging));
        let changed = look(battery) != look(self.battery);
        let first = self.battery.is_none();
        self.battery = battery;
        if let Some(b) = battery {
            if first && self.power_pick.is_some() && !crate::smoke::running() {
                self.check_power_pick(power_mode::read().mode(), b.plugged);
            }
            self.follow_charger(b.plugged);
        }
        if changed && !self.hidden && self.has(BarItem::Battery) {
            self.render();
        }
    }

    /// The name of the power mode just picked in the battery's menu, once.
    pub fn take_power_picked(&mut self) -> Option<String> {
        self.power_picked.take()
    }

    /// The screen brightness to show; `None` hides the item.
    pub fn set_brightness(&mut self, pct: Option<u32>) {
        if pct != self.brightness {
            self.brightness = pct;
            if !self.hidden && self.shows_brightness() {
                self.render();
            }
        }
    }

    /// True once when the brightness should be read again.
    pub fn take_brightness_refresh(&mut self) -> bool {
        if !self.shows_brightness() || self.brightness_due > 0 {
            return false;
        }
        self.brightness_due = BRIGHTNESS_EVERY;
        true
    }

    /// Scroll steps over the brightness since the last call (up is positive).
    pub fn take_brightness_steps(&mut self) -> i32 {
        std::mem::take(&mut self.brightness_steps)
    }

    fn on_wheel(&mut self, screen_x: i32, delta: i16) {
        let mut pt = POINT { x: screen_x, y: 0 };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut pt);
        }
        let x = pt.x as f32;
        if self.on_pill(x) && delta != 0 {
            self.wing_events.push(WingEvent::Wheel(delta));
            return;
        }
        let over = self.zones.iter().any(|(a, b, z)| *z == Zone::Brightness && x >= *a && x <= *b);
        if over && delta != 0 {
            // One step per notch; a fine-grained wheel still gives one.
            self.brightness_steps += delta.signum() as i32 * (delta.unsigned_abs() as i32 / 120).max(1);
        }
    }

    /// Shows or hides the widgets button.
    pub fn set_widgets_button(&mut self, show: bool) {
        if show != self.show_widgets {
            self.show_widgets = show;
            self.render();
        }
    }

    /// Text of the running pomodoro, or `None` to hide it.
    pub fn set_pomodoro(&mut self, label: Option<String>) {
        if label != self.pomodoro_label {
            self.pomodoro_label = label;
            if !self.hidden {
                self.render();
            }
        }
    }

    /// Hides the bar while a full-screen app is in front.
    pub fn set_hidden(&mut self, hidden: bool) {
        // Shown again if anything else hid the window meanwhile.
        // Minimized ("minimize all", Win + M) counts as lost too: the bar
        // is parked in a corner while its space stays reserved.
        let lost =
            !hidden && (!unsafe { IsWindowVisible(self.hwnd) }.as_bool() || unsafe { IsIconic(self.hwnd) }.as_bool());
        if hidden == self.hidden && !lost {
            return;
        }
        if lost && hidden == self.hidden {
            log::info!("top bar was hidden or minimized by something else: showing it again");
        }
        self.hidden = hidden;
        if hidden {
            self.on_mouse_leave();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        if !hidden {
            if lost {
                self.layout_window();
            }
            self.render();
        } else if let Err(e) = self.satellite.turn(false) {
            log::warn!("top bar battery: {e}");
        }
    }

    /// Draws a small bar graph of `samples` (percent, oldest first) from `x`.
    fn render_graph(&mut self, x: f32, samples: &[u32]) -> Result<()> {
        let s = self.scale;
        let h = GRAPH_H * s;
        let top = ((self.height - h) / 2.0).round();
        let skip = GRAPH_SAMPLES.saturating_sub(samples.len());
        for (i, &v) in samples.iter().rev().take(GRAPH_SAMPLES).rev().enumerate() {
            let bh = (h * v.min(100) as f32 / 100.0).max(1.0 * s).round();
            if self.graph_used == self.graph_bars.len() {
                let bar = self.comp.compositor.CreateSpriteVisual()?;
                bar.SetBrush(&self.comp.compositor.CreateColorBrushWithColor(crate::theme::ink(150))?)?;
                self._win.root.Children()?.InsertAtTop(&bar)?;
                self.graph_bars.push(bar);
            }
            let bar = &self.graph_bars[self.graph_used];
            self.graph_used += 1;
            let bx = x + (skip + i) as f32 * GRAPH_STEP * s;
            bar.SetSize(Vector2 { x: (GRAPH_BAR * s).round().max(1.0), y: bh })?;
            bar.SetOffset(Vector3 { x: bx.round(), y: top + h - bh, z: 0.0 })?;
            bar.SetIsVisible(true)?;
        }
        Ok(())
    }

    /// The weather for the bar's weather item (`None` until it is known).
    pub fn set_weather(&mut self, weather: Option<(&'static str, String)>) {
        if weather != self.weather {
            self.weather = weather;
            if !self.hidden && self.has(BarItem::Weather) {
                self.render();
            }
        }
    }

    /// The calendar event for the bar's agenda item.
    pub fn set_event(&mut self, event: Option<String>) {
        if event != self.event {
            self.event = event;
            if !self.hidden && self.has(BarItem::Agenda) {
                self.render();
            }
        }
    }

    /// The newest copied texts, for the clipboard item's menu.
    pub fn set_clips(&mut self, clips: Vec<String>) {
        self.clips = clips;
    }

    fn has(&self, item: BarItem) -> bool {
        [&self.cfg.left, &self.cfg.center, &self.cfg.right].iter().any(|part| part.contains(&item))
            || (self.cfg.clock_with.contains(&item) && self.has(BarItem::Clock))
            || (self.cfg.tray_items.contains(&item) && self.has(BarItem::Tray))
    }

    /// Whether the items joined to the clock show now: always, or while
    /// the mouse is over the clock with `clock_with_hover`.
    fn clock_group_open(&self) -> bool {
        !self.cfg.clock_with_hover || self.clock_hover
    }

    /// The world clocks for the bar's world clocks item.
    pub fn set_clocks(&mut self, clocks: Vec<String>) {
        if clocks != self.world {
            self.world = clocks;
            if !self.hidden && self.has(BarItem::Clocks) {
                self.render();
            }
        }
    }

    /// Opens or closes the clock group as the mouse comes and goes, keeps
    /// the tray drawer open while the mouse is on it, and names the tray
    /// icon under the mouse.
    fn on_mouse_move(&mut self, x: f32) {
        self.track_leave();
        self.on_hover(x);
        if self.on_wing(x) {
            self.wing_events.push(WingEvent::Hover);
        }
        if !self.cfg.clock_with_hover || self.cfg.clock_with.is_empty() {
            return;
        }
        let half = 9.0 * self.scale;
        let over = x >= self.clock_span.0 - half && x <= self.clock_span.1 + half;
        self.set_clock_hover(over);
    }

    /// Asks Windows for `WM_MOUSELEAVE` when the mouse leaves the bar. Asked
    /// again on every move, which costs nothing: Windows drops the request
    /// when it sends the notice, even if the notice was then lost.
    fn track_leave(&mut self) {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tme);
        }
        if !self.watching {
            self.watching = unsafe { SetTimer(Some(self.hwnd), TIMER_LEFT, LEFT_POLL_MS, None) } != 0;
        }
    }

    /// The mouse left the bar: nothing on it stays lit, named or open.
    fn on_mouse_leave(&mut self) {
        if std::mem::take(&mut self.watching) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_LEFT);
            }
        }
        self.set_clock_hover(false);
        self.hide_tip();
        self.set_hover(None);
    }

    /// Puts the light behind the item under the mouse, or takes it away.
    fn place_hover(&self) -> Result<()> {
        let s = self.scale;
        // The panel the clock opens lights it already.
        let zone = self.hover.filter(|z| !(self.panel_open && *z == Zone::Clock));
        let Some(&(a, b, _)) = self.zones.iter().find(|(_, _, z)| Some(*z) == zone) else {
            return self.hover_plate.visual.SetOpacity(0.0);
        };
        // The outermost items answer up to the screen's edge, but the light
        // keeps to the item.
        let inset = 5.0 * s;
        let (a, b) = (if a <= 0.0 { inset } else { a }, if b >= self.width { self.width - inset } else { b });
        let y = 3.0 * s;
        let h = self.height - 2.0 * y;
        self.hover_plate.set_fill(&self.comp.compositor, crate::theme::hover(26))?;
        self.hover_plate.set_rect(a.round(), y, (b - a).round(), h, h / 2.0)?;
        self.hover_plate.visual.SetOpacity(1.0)
    }

    fn set_hover(&mut self, zone: Option<Zone>) {
        if zone != self.hover {
            self.hover = zone;
            if let Err(e) = self.place_hover() {
                log::warn!("top bar: {e}");
            }
        }
    }

    fn on_hover(&mut self, x: f32) {
        let zone = self.zones.iter().find(|(a, b, _)| x >= *a && x <= *b).map(|&(_, _, z)| z);
        if self.drawer.is_open() && (matches!(zone, Some(Zone::Tray(_) | Zone::TrayArrow)) || self.in_drawer(x)) {
            // In use: the drawer waits until the mouse has left.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_DRAWER_IDLE, DRAWER_IDLE_MS, None);
            }
        }
        if zone == self.hover {
            return;
        }
        self.tip.hide();
        self.set_hover(zone);
        unsafe {
            if zone.is_some() {
                SetTimer(Some(self.hwnd), TIMER_TIP, TIP_DELAY_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_TIP);
            }
        }
    }

    /// Where the mouse is along the bar, or `None` when it is not on it.
    fn mouse_at(&self) -> Option<f32> {
        let (mut pt, mut r) = (POINT::default(), RECT::default());
        unsafe {
            if GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut r).is_err() {
                return None;
            }
        }
        let on = pt.y >= r.top && pt.y < r.bottom && pt.x >= r.left && pt.x < r.right;
        on.then_some((pt.x - r.left) as f32)
    }

    /// True while the mouse is on a tray icon, the open drawer or its arrow.
    fn mouse_on_tray(&self) -> bool {
        let Some(x) = self.mouse_at() else { return false };
        self.in_drawer(x)
            || self.zones.iter().any(|&(a, b, z)| x >= a && x <= b && matches!(z, Zone::Tray(_) | Zone::TrayArrow))
    }

    fn hide_tip(&mut self) {
        self.tip.hide();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_TIP);
        }
    }

    /// Shows the tip of the item under the mouse, under the bar.
    fn show_tip(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_TIP);
        }
        if self.mouse_at().is_none() {
            return self.on_mouse_leave();
        }
        let Some(zone) = self.hover.filter(|_| !self.covered) else { return };
        let Some(&(a, b, _)) = self.zones.iter().find(|(_, _, z)| *z == zone) else { return };
        let text = self.name_of(zone);
        if text.is_empty() {
            return;
        }
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        let x = r.left + ((a + b) / 2.0).round() as i32;
        let work = shell_win::monitors::chosen().rect;
        self.tip.show(&self.comp, &text, x, r.bottom, work);
    }

    /// What the tip says about an item: its name, or its state in words
    /// when the bar shows only an icon.
    fn name_of(&self, zone: Zone) -> String {
        let pt = self.lang == Lang::PtBr;
        let w = |en: &str, p: &str| if pt { p } else { en }.to_string();
        match zone {
            Zone::Tray(i) => self.tray_name(i),
            Zone::TrayArrow if self.drawer.is_open() => w("Hide icons", "Ocultar ícones"),
            Zone::TrayArrow => w("Show more icons", "Mostrar mais ícones"),
            Zone::Widgets => "Widgets".to_string(),
            Zone::Pomodoro => w("Focus timer", "Tempo de foco"),
            Zone::Stats => w("Processor and memory in use", "Uso do processador e da memória"),
            Zone::Disk => w("Disk space in use", "Espaço usado no disco"),
            Zone::Brightness => w("Screen brightness", "Brilho da tela"),
            Zone::Battery => match self.battery {
                Some(b) => {
                    let (state, detail) = b.lines(self.lang);
                    format!("{state}\n{detail}")
                }
                None => String::new(),
            },
            Zone::Clock => {
                let picture = if pt { "dddd, d 'de' MMMM 'de' yyyy" } else { "dddd, MMMM d, yyyy" };
                crate::window::local_date(picture, self.lang)
            }
            Zone::QuickSettings => {
                let level = if self.muted {
                    w("Sound off", "Sem som")
                } else {
                    format!("Volume: {}%", (self.level * 100.0).round() as u32)
                };
                format!("{}\n{level}", self.network_text)
            }
            Zone::Notifications => {
                let count = match (self.unread, pt) {
                    (0, true) => "Nenhuma notificação".to_string(),
                    (0, false) => "No notifications".to_string(),
                    (1, true) => "1 notificação".to_string(),
                    (1, false) => "1 notification".to_string(),
                    (n, true) => format!("{n} notificações"),
                    (n, false) => format!("{n} notifications"),
                };
                if self.quiet {
                    format!("{}\n{count}", tr(self.lang, Text::DoNotDisturb))
                } else {
                    count
                }
            }
            Zone::Weather => w("Weather", "Clima"),
            Zone::Clocks => w("World clocks", "Relógios do mundo"),
            Zone::Agenda => w("Next event", "Próximo evento"),
            Zone::Clipboard => w("Clipboard", "Área de transferência"),
            Zone::Focused => w("App in front", "App em uso"),
            Zone::Eject => w("Safely remove a device", "Remover um dispositivo com segurança"),
        }
    }

    /// A tray icon's own words, or its program's name.
    fn tray_name(&self, i: usize) -> String {
        let Some(icon) = self.tray.icons.get(i) else { return String::new() };
        let text: String = icon.tip.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if text.is_empty() {
            let exe = self.tray_exes.get(&icon.hwnd).cloned().unwrap_or_default();
            exe.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches(".exe").to_string()
        } else {
            text
        }
    }

    /// Follows the speaker's volume while the bar shows its icon. Windows
    /// calls on a change; nothing runs in between.
    fn sync_volume(&mut self) {
        if !self.has(BarItem::Quick) {
            self.volume_watch = None;
            self.output_watch = None;
            return;
        }
        if self.output_watch.is_none() {
            self.output_watch = DefaultDevice::watch(self.hwnd, WM_TOPBAR_OUTPUT)
                .map_err(|e| log::warn!("top bar: changes of the playback device unavailable: {e}"))
                .ok();
        }
        if self.volume_watch.is_none() {
            match Volume::open() {
                Ok(mut v) => {
                    v.watch(self.hwnd, WM_TOPBAR_VOLUME);
                    (self.level, self.muted) = (v.level(), v.muted());
                    self.volume_watch = Some(v);
                }
                Err(e) => log::info!("top bar: no playback device to follow: {e}"),
            }
        }
    }

    fn on_volume(&mut self, level: f32, muted: bool) {
        let icon = |level: f32, muted: bool| crate::control::volume_glyph(level, muted);
        let redraw = icon(level, muted) != icon(self.level, self.muted);
        (self.level, self.muted) = (level, muted);
        if redraw && !self.hidden {
            self.render();
        }
    }

    pub fn set_network_text(&mut self, text: String) {
        self.network_text = text;
    }

    fn set_clock_hover(&mut self, over: bool) {
        if over != self.clock_hover {
            self.clock_hover = over;
            if !self.hidden {
                self.render();
            }
        }
    }

    /// Follows the window in front, for the focused-app item. Cheap: one
    /// call, and the name is looked up only when the window changes.
    pub fn check_focused(&mut self) {
        if !self.has(BarItem::Focused) {
            return;
        }
        let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if fg.0 as isize == self.focused_hwnd {
            return;
        }
        self.focused_hwnd = fg.0 as isize;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        // Lunar's own surfaces, Windows' shell hosts (the hidden touch
        // keyboard, Start, Search) and the desktop keep the last app's name.
        if pid == std::process::id() || fg.0.is_null() || shell_win::windows_list::is_shell_surface(fg) {
            return;
        }
        let name = shell_win::windows_list::app_name_of(fg);
        if name != self.focused_name {
            self.focused_name = name;
            if !self.hidden {
                self.render();
            }
        }
    }

    /// The clipboard item: the newest copied texts; a pick copies it again.
    fn clip_menu(&mut self) {
        use crate::menu::Entry;
        let pt = self.lang == Lang::PtBr;
        let title = if pt { "Área de transferência" } else { "Clipboard" }.to_string();
        let mut entries = vec![Entry::Header { icon: None, title, note: None }];
        if self.clips.is_empty() {
            entries.push(Entry::item(0, GLYPH_CLIPBOARD, "—").disabled(true));
        }
        for (i, clip) in self.clips.iter().enumerate() {
            let line: String = clip.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut label: String = line.chars().take(48).collect();
            if line.chars().count() > 48 {
                label.push('…');
            }
            entries.push(Entry::item(CMD_CLIP + i, GLYPH_CLIPBOARD, &label));
        }
        if let Some(id) = self.menu_at_cursor(entries) {
            if let Some(text) = id.checked_sub(CMD_CLIP).and_then(|i| self.clips.get(i)) {
                shell_win::clipboard::set_text(self.hwnd, text);
            }
        }
    }

    /// The focused-app item: minimize or close the window in front.
    fn focused_menu(&mut self) {
        use crate::menu::Entry;
        let hwnd = HWND(self.focused_hwnd as *mut _);
        let Some(name) = self.focused_name.clone() else { return };
        let pt = self.lang == Lang::PtBr;
        let entries = vec![
            Entry::Header { icon: None, title: name, note: None },
            Entry::item(CMD_MINIMIZE, '\u{E921}', if pt { "Minimizar" } else { "Minimize" }),
            Entry::danger(CMD_CLOSE, '\u{E8BB}', if pt { "Fechar janela" } else { "Close window" }),
        ];
        match self.menu_at_cursor(entries) {
            Some(CMD_MINIMIZE) => shell_win::windows_list::minimize(hwnd),
            Some(CMD_CLOSE) => shell_win::windows_list::close(hwnd),
            _ => {}
        }
    }

    /// The bar's own menu: the stopwatch, the shelf and a new reminder.
    fn bar_menu(&mut self) {
        use crate::menu::Entry;
        let pt = self.lang == Lang::PtBr;
        let w = |en: &'static str, p: &'static str| if pt { p } else { en };
        let watch = if self.stopwatch_on {
            Entry::item(2, '\u{E71A}', w("Stop the stopwatch", "Parar o cronômetro"))
        } else {
            Entry::item(1, '\u{E916}', w("Start a stopwatch", "Iniciar cronômetro"))
        };
        let entries = vec![
            Entry::Header {
                icon: None,
                title: w("Top bar", "Barra superior").to_string(),
                note: Some(w("Drop files here for the shelf", "Solte arquivos aqui: prateleira").to_string()),
            },
            Entry::Line,
            watch,
            Entry::item(3, '\u{E8B7}', w("Open the shelf", "Abrir a prateleira")),
            Entry::item(4, '\u{EA8F}', w("New reminder", "Novo lembrete")),
        ];
        self.command = match self.menu_at_cursor(entries) {
            Some(1) => Some(BarCommand::StartStopwatch),
            Some(2) => Some(BarCommand::StopStopwatch),
            Some(3) => Some(BarCommand::OpenShelf),
            Some(4) => Some(BarCommand::NewReminder),
            _ => None,
        };
    }

    /// The bar came to the front of the topmost windows since the last call.
    pub fn take_raised(&mut self) -> bool {
        std::mem::take(&mut self.raised)
    }

    pub fn take_command(&mut self) -> Option<BarCommand> {
        self.command.take()
    }

    pub fn set_stopwatch_on(&mut self, on: bool) {
        self.stopwatch_on = on;
    }

    /// Files dropped on the bar since the last call.
    pub fn take_dropped(&mut self) -> Vec<String> {
        std::mem::take(&mut self.dropped)
    }

    /// A drag over the bar: files are accepted for the shelf, and a line in
    /// the middle says so while they hover.
    fn on_drop_event(&mut self, kind: shell_win::dragdrop::DropKind, event: &shell_win::dragdrop::DropEvent) -> isize {
        use shell_win::dragdrop::{DropKind, ACCEPT, REFUSE};
        match kind {
            DropKind::Enter => {
                self.dragging = event.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                self.show_drop_hint(!self.dragging.is_empty());
            }
            DropKind::Over => {}
            DropKind::Leave => {
                self.dragging.clear();
                self.show_drop_hint(false);
            }
            DropKind::Drop => {
                self.dropped = std::mem::take(&mut self.dragging);
                self.show_drop_hint(false);
                log::info!("top bar: {} file(s) dropped for the shelf", self.dropped.len());
            }
        }
        if self.dragging.is_empty() && kind != DropKind::Drop {
            REFUSE
        } else {
            ACCEPT
        }
    }

    fn show_drop_hint(&mut self, on: bool) {
        let shown = (|| -> Result<()> {
            if on {
                let text = if self.lang == Lang::PtBr {
                    "Solte para guardar na prateleira"
                } else {
                    "Drop to keep on the shelf"
                };
                // Above every item (tray icons are added later), on a plate
                // that hides them, in the left half: the island covers the
                // middle.
                let children = self._win.root.Children()?;
                for v in [&self.drop_back, &self.drop_hint] {
                    let _ = children.Remove(v);
                    children.InsertAtTop(v)?;
                }
                self.drop_back.SetSize(Vector2 { x: self.width, y: self.height })?;
                let (w, h) = self.put_text(&self.drop_hint, text, TEXT_FONT, BODY, Weight::SemiBold, STRONG)?;
                self.drop_hint.SetOffset(Vector3 {
                    x: (self.width / 4.0 - w / 2.0).max(12.0 * self.scale).round(),
                    y: ((self.height - h) / 2.0).round(),
                    z: 0.0,
                })?;
                self.glass.visual.SetOpacity(1.0)?;
            } else {
                self.glass.visual.SetOpacity(if self.cfg.background { 1.0 } else { 0.0 })?;
            }
            self.drop_back.SetOpacity(if on { 1.0 } else { 0.0 })?;
            self.drop_hint.SetOpacity(if on { 1.0 } else { 0.0 })
        })();
        if let Err(e) = shown {
            log::warn!("top bar drop hint: {e}");
        }
    }

    fn menu_at_cursor(&self, entries: Vec<crate::menu::Entry>) -> Option<usize> {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let work = shell_win::monitors::chosen().work;
        let at = POINT { x: pt.x + 150, y: work.top };
        let picked = crate::menu::show(&self.comp, entries, at, crate::menu::Side::Left, work);
        if self.drawer.is_open() {
            // The wait ran on while the menu was open: it starts again, so
            // the drawer does not close right under the mouse.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_DRAWER_IDLE, DRAWER_IDLE_MS, None);
            }
        }
        picked
    }

    pub fn apply_config(&mut self, cfg: TopBarConfig) {
        self.cfg = cfg;
        match Glass::new(
            &self.comp.compositor,
            &Self::style(&self.cfg),
            &match self.comp.compositor.CreateImplicitAnimationCollection() {
                Ok(c) => c,
                Err(e) => return log::error!("top bar: {e}"),
            },
        ) {
            Ok(glass) => {
                if let Ok(children) = self._win.root.Children() {
                    let _ = children.Remove(&self.glass.visual);
                    let _ = children.InsertAtBottom(&glass.visual);
                }
                self.glass = glass;
            }
            Err(e) => log::error!("top bar glass: {e}"),
        }
        self.sync_tray_host();
        self.sync_volume();
        self.layout_window();
        self.render();
        self.schedule_clock();
        self.schedule_stats();
        self.refresh_devices();
    }

    pub fn on_display_change(&mut self) {
        // Another screen may or may not have a brightness to set.
        self.brightness_due = 0;
        self.layout_window();
        self.render();
    }

    /// Explorer started (Lunar can start before it at sign-in) or
    /// restarted: the space reserved for the bar went with the old one,
    /// so it is reserved again and maximized windows move below the bar.
    pub fn on_explorer_restart(&mut self) {
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
        self.layout_window();
        self.render();
    }

    /// Whether maximized windows start below the bar now.
    fn space_reserved(&self) -> bool {
        let m = shell_win::monitors::chosen();
        let b = |r: RECT| lunar_core::display::Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        lunar_core::display::top_reserved(b(m.rect), b(m.work), self.height as i32)
    }

    /// The space for the bar can be lost without any notice: Explorer
    /// restarting, another shell tool, or Lunar replaced while running.
    /// Then maximized windows go under the bar, so it is checked every few
    /// seconds (one monitor query) and reserved again when lost.
    fn check_reserved(&mut self) {
        if self.hidden {
            return;
        }
        if self.moved_away() {
            log::info!("top bar was moved by something else: putting it back");
            self.layout_window();
            self.render();
        }
        if !self.cfg.reserve_space {
            return;
        }
        if self.space_reserved() {
            if !self.reserve_told {
                self.reserve_told = true;
                log::info!(
                    "top bar: space reserved (work area top {}, bar {} px)",
                    shell_win::monitors::chosen().work.top,
                    self.height
                );
            }
            if self.reserve_lost > 0 {
                log::info!("top bar: space reserved again after {} checks", self.reserve_lost);
                self.reserve_lost = 0;
            }
            return;
        }
        self.reserve_lost += 1;
        let m = shell_win::monitors::chosen();
        // Every check at first, then every fifth, so a refusal does not
        // make Explorer lay everything out every 3 s.
        if self.reserve_lost <= 3 || self.reserve_lost % 5 == 0 {
            log::warn!(
                "top bar: maximized windows would cover the bar (work area top {}, monitor top {}, bar {} px): reserving again (try {})",
                m.work.top,
                m.rect.top,
                self.height,
                self.reserve_lost
            );
            if let Some(mut bar) = self.appbar.take() {
                bar.remove();
            }
            self.layout_window();
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER if wparam.0 == TIMER_RESERVE => self.check_reserved(),
            WM_TIMER if wparam.0 == TIMER_SLIDE => self.on_slide_tick(),
            WM_TIMER if wparam.0 == TIMER_REVEAL => self.on_reveal_tick(),
            WM_TIMER if wparam.0 == TIMER_DRAWER_IDLE && self.mouse_on_tray() => {
                // The mouse rests on the drawer: wait for it to leave.
            }
            WM_TIMER if wparam.0 == TIMER_DRAWER_IDLE => {
                if self.drawer.is_open() {
                    self.toggle_drawer();
                }
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_DRAWER_IDLE);
                }
            }
            WM_TIMER if wparam.0 == TIMER_CLOCK => {
                self.schedule_clock();
                if !self.hidden {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_TRAY => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_TRAY);
                }
                self.sync_tray();
            }
            WM_TIMER if wparam.0 == TIMER_STATS => {
                self.sync_tray();
                if !self.shows_figures() {
                    return Some(LRESULT(0));
                }
                self.brightness_due = self.brightness_due.saturating_sub(1);
                self.cpu_pct = self.cpu.sample();
                push_sample(&mut self.cpu_hist, self.cpu_pct);
                push_sample(&mut self.ram_hist, sysinfo::memory_load());
                if !self.hidden {
                    self.render();
                }
            }
            WM_MOUSEMOVE => self.on_mouse_move((lparam.0 & 0xFFFF) as u16 as i16 as f32),
            WM_MOUSELEAVE => self.on_mouse_leave(),
            WM_TIMER if wparam.0 == TIMER_LEFT => {
                if self.mouse_at().is_none() {
                    self.on_mouse_leave();
                }
            }
            WM_TOPBAR_VOLUME => self.on_volume(wparam.0 as f32 / 1000.0, lparam.0 != 0),
            WM_TOPBAR_OUTPUT => {
                self.volume_watch = None;
                self.sync_volume();
                if !self.hidden {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_TIP => self.show_tip(),
            WM_TIMER if wparam.0 == TIMER_DEVICES => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_DEVICES);
                }
                self.refresh_devices();
            }
            WM_TIMER if wparam.0 == TIMER_MESSAGE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_MESSAGE);
                }
                self.message.hide();
            }
            // Only wakes the host, which then calls `check_devices`.
            WM_TOPBAR_DEVICES => {}
            WM_LBUTTONUP => {
                self.hide_tip();
                self.on_click((lparam.0 & 0xFFFF) as u16 as i16 as f32, false);
            }
            WM_MOUSEWHEEL => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
                self.on_wheel(x, ((wparam.0 >> 16) & 0xFFFF) as u16 as i16);
            }
            WM_RBUTTONUP => {
                self.hide_tip();
                self.on_click((lparam.0 & 0xFFFF) as u16 as i16 as f32, true);
            }
            WM_TOPBAR_TRAY => self.on_tray_commands(),
            WM_TOPBAR_DROP => {
                let Some(kind) = shell_win::dragdrop::DropKind::from_wparam(wparam) else { return Some(LRESULT(0)) };
                // SAFETY: sent synchronously by the drop target with a
                // pointer to a live event.
                let event = unsafe { &*(lparam.0 as *const shell_win::dragdrop::DropEvent) };
                return Some(LRESULT(self.on_drop_event(kind, event)));
            }
            WM_TOPBAR_APPBAR if wparam.0 as u32 == 1 => self.on_display_change(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        self.set_pill(None, None);
        shell_win::dragdrop::revoke(self.hwnd);
        tray_host::stop();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
            let _ = KillTimer(Some(self.hwnd), TIMER_RESERVE);
        }
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
    }
}

/// What to tell when a removal ended: a title and what it means.
fn removal_words(lang: Lang, removed: bool) -> (&'static str, &'static str) {
    match (lang == Lang::PtBr, removed) {
        (true, true) => ("Pode desconectar", "Já é seguro retirar o dispositivo."),
        (true, false) => ("Dispositivo em uso", "Feche os arquivos e programas que o usam e tente de novo."),
        (false, true) => ("Safe to unplug", "The device can be removed now."),
        (false, false) => ("Device in use", "Close the files and programs using it, then try again."),
    }
}

/// The network icon: a cable, Wi-Fi with its real signal, or a globe for a
/// mobile network, with a warning when the internet does not answer.
fn network_glyphs(link: &shell_win::controls::Link) -> String {
    use shell_win::controls::{LinkKind, Reach};
    let base = match link.kind {
        LinkKind::Ethernet => GLYPH_ETHERNET,
        LinkKind::WiFi => GLYPH_SIGNAL[usize::from(link.bars.min(4))],
        LinkKind::Cellular => GLYPH_GLOBE,
        LinkKind::None => GLYPH_WIFI,
    };
    match link.reach {
        Reach::Internet => base.to_string(),
        _ => format!("{base}{GLYPH_WARNING}"),
    }
}

/// "CPU 7%" with room for the second digit, so the items beside it stay put
/// as the figure changes. Every digit, and the figure space, is as wide.
fn percent_text(name: &str, value: u32) -> String {
    format!("{name} {value:\u{2007}>2}%")
}

/// Keeps the last [`GRAPH_SAMPLES`] percentages.
fn push_sample(hist: &mut std::collections::VecDeque<u32>, value: u32) {
    hist.push_back(value.min(100));
    while hist.len() > GRAPH_SAMPLES {
        hist.pop_front();
    }
}
