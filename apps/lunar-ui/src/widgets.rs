//! Widgets panel: opens below the top bar (from the clock, the widgets
//! button or Win+W) with the weather, a pomodoro timer, a task list, notes,
//! a small kanban board and more. Everything typed is saved to
//! `widgets.toml`.
//!
//! It comes in two shapes that share the cards drawn here: the wide panel
//! with tabs (`central`), and the narrow one, at a side of the screen or on
//! the desktop.
//!
//! The panel keeps a pool of visuals and reuses them on every render, so it
//! can redraw the whole content cheaply (the pomodoro clock ticks once per
//! second while the panel is open).

mod central;

use crate::text::{
    BODY, CAPTION, CARD_RADIUS, DISPLAY, FAINT, HEADING, PANEL_RADIUS, SMALL_RADIUS, SOFT, STRONG, TITLE,
};
use lunar_core::config::{self, WidgetsConfig};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::widget_layout::{rows, Layout, PageKind, Profile, Row, WidgetKind, WidgetSize};
use lunar_core::widgets::{
    calendar_names, clock, describe, month_grid, Column, Phase, Pomodoro, PomodoroTimes, Weather, WidgetData,
    MAX_CLOCKS,
};
use shell_win::media::Artwork;
use shell_win::notifications::Toast;
use shell_win::weather::{self, Failure, Reply};
use shell_win::{clipboard, sysinfo, windows_list};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, KillTimer, PostMessageW, SetTimer, SetWindowPos, ShowWindow, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, SW_SHOWNOACTIVATE, WM_ACTIVATEAPP,
    WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING, WM_RBUTTONUP,
    WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

/// A weather request finished (`lparam`: `Box<weather::Reply>`).
pub const WM_WIDGETS_WEATHER: u32 = WM_APP + 60;
/// Device batteries were read (`lparam`: `Box<Vec<DeviceBattery>>`).
pub const WM_WIDGETS_DEVICES: u32 = WM_APP + 61;

const TIMER_FOCUS: usize = 60;
const TIMER_POMODORO: usize = 61;
const TIMER_WEATHER: usize = 62;
const TIMER_PHOTO: usize = 63;
/// Minutes the clocks are redrawn on while the widgets show.
const TIMER_MINUTE: usize = 64;
const TIMER_DEVICES: usize = 65;
/// Reminders and overdue tasks are checked this often, open or not.
const TIMER_REMIND: usize = 66;
const REMIND_MS: u32 = 30_000;
/// The System widget reads the meters this often while it shows.
const TIMER_SYSTEM: usize = 67;
const SYSTEM_MS: u32 = 2_000;
const SYSTEM_SAMPLES: usize = 40;
/// Moves the Music widget's timeline while something plays.
const TIMER_MEDIA: usize = 68;
/// How near an edge (logical pixels) the widgets snap to it.
const SNAP: f32 = 18.0;
/// Device batteries are read again this often while the widgets show.
const DEVICES_MS: u32 = 5 * 60_000;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const EMOJI_FONT: &str = "Segoe UI Emoji";
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_RESET: char = '\u{E72C}';
const GLYPH_SKIP: char = '\u{E893}';
const GLYPH_BOX: char = '\u{E739}';
const GLYPH_CHECKED: char = '\u{E73A}';
const CARET: &str = "▏";

// Layout in logical pixels.
const WIDTH: f32 = 400.0;
const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const CARD_PAD: f32 = 14.0;
const TOP_H: f32 = 150.0;
const FIELD_H: f32 = 32.0;
const ROW_H: f32 = 28.0;
const MAX_TASKS: usize = 8;
const MAX_CARDS: usize = 5;

/// The panel's glass as designed, when `[widgets] tint` leaves it to the theme.
const DESIGNED_TINT: Color = Color { A: 170, R: 20, G: 22, B: 27 };

/// Widgets that can be drawn compact (without their title).
fn compactable(kind: WidgetKind) -> bool {
    !matches!(kind, WidgetKind::Weather | WidgetKind::Focus | WidgetKind::Calendar)
}

fn accent() -> Color {
    crate::theme::accent(235)
}

fn card_color() -> Color {
    crate::theme::ink(16)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    None,
    Task,
    Note,
    Card,
    City,
    Clock,
    /// The name of a page, while renaming it.
    PageName,
    Reminder,
    /// A site for the Shortcuts widget.
    Site,
    /// The calendar's secret address, for the Agenda widget.
    CalendarUrl,
    /// What to look for in the gallery.
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// Edit mode on or off.
    Edit,
    /// Edit mode: panel color and position.
    Appearance,
    PageTab(usize),
    AddPage,
    /// Opens the gallery of widgets to add.
    AddWidget,
    CloseGallery,
    /// The gallery's search, and one of its groups.
    SearchField,
    Group(usize),
    /// The button of an empty widget.
    Setup(WidgetKind),
    /// First run: something to see on the panel, on or off, and the two
    /// ways out of the question.
    Interest(usize),
    BuildPanel,
    KeepPanel,
    Pick(WidgetKind),
    /// Edit mode: removes the shown widget of a slot.
    Remove(usize),
    /// Edit mode: the next size of a slot.
    Resize(usize),
    /// Edit mode: a slot's body (drag to move, right click for stacks).
    Slot(usize),
    /// A ready-made profile on the first run.
    Profile(usize),
    KeepLayout,
    NotePrev,
    NoteNext,
    NoteAdd,
    ReminderField,
    Reminder(u64),
    Shortcut(usize),
    AddShortcut,
    Clip(usize),
    AgendaField,
    MediaPrevious,
    MediaPlay,
    MediaNext,
    MediaSeek,
    MediaSource,
    City,
    PomodoroToggle,
    PomodoroReset,
    PomodoroSkip,
    TaskField,
    Task(u64),
    ClearDone,
    Note,
    CardField,
    Card(u64),
    /// Calendar month back (-1) or forward (1).
    Month(i32),
    /// The world clocks card (left click adds, right click on a row removes).
    AddClock,
    Clock(usize),
    Photo,
}

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
struct Style(&'static str, f32, Weight, u8);

/// Visuals reused across renders. Rectangles sit on one layer and text on
/// another above it, so text is never covered; within a layer, later
/// allocations draw on top, matching the drawing order.
struct Pool {
    rect_layer: ContainerVisual,
    text_layer: ContainerVisual,
    rects: Vec<Rounded>,
    sprites: Vec<SpriteVisual>,
    used_rects: usize,
    used_sprites: usize,
    /// Cards only work out their size: nothing is drawn.
    quiet: bool,
}

impl Pool {
    fn begin(&mut self) {
        self.used_rects = 0;
        self.used_sprites = 0;
    }

    fn end(&mut self) -> Result<()> {
        for r in &self.rects[self.used_rects..] {
            r.visual.SetIsVisible(false)?;
        }
        for s in &self.sprites[self.used_sprites..] {
            s.SetIsVisible(false)?;
        }
        Ok(())
    }

    fn rect(&mut self, comp: &Composition, (x, y, w, h): (f32, f32, f32, f32), radius: f32, fill: Fill) -> Result<()> {
        if self.quiet {
            return Ok(());
        }
        if self.used_rects == self.rects.len() {
            self.rects.push(Rounded::new(&comp.compositor, &self.rect_layer)?);
        }
        let r = &self.rects[self.used_rects];
        self.used_rects += 1;
        r.set_fill(&comp.compositor, fill)?;
        r.set_rect(x, y, w, h, radius)?;
        r.visual.SetIsVisible(true)
    }

    fn sprite(&mut self, comp: &Composition) -> Result<SpriteVisual> {
        if self.used_sprites == self.sprites.len() {
            let v = comp.compositor.CreateSpriteVisual()?;
            self.text_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let s = self.sprites[self.used_sprites].clone();
        self.used_sprites += 1;
        s.SetIsVisible(true)?;
        Ok(s)
    }
}

pub struct Widgets {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    lang: Lang,
    cfg: WidgetsConfig,
    glass: Glass,
    pool: Pool,
    texts: HashMap<String, (CompositionSurfaceBrush, f32, f32)>,
    data: WidgetData,
    pomodoro: Pomodoro,
    epoch: Instant,
    weather: Option<Weather>,
    /// Windows' location was asked for this run (no city typed).
    located: bool,
    weather_error: Option<Text>,
    weather_at: Option<Instant>,
    weather_busy: bool,
    /// Months away from the current one shown in the calendar.
    month_offset: i32,
    /// On the desktop and brought to the front to type in.
    desktop_front: bool,
    /// Content scrolled out at the top, in pixels, when it is taller than
    /// the screen.
    scroll: f32,
    /// Height of the window (the content, or the screen when taller).
    window_h: f32,
    clock_error: Option<Text>,
    /// The picture shown, by index in the folder, and its brush and size.
    photo_index: usize,
    photo: Option<(String, CompositionSurfaceBrush, f32, f32)>,
    devices: Vec<shell_win::bluetooth::DeviceBattery>,
    was_on_desktop: bool,
    field: Field,
    input: String,
    high_surrogate: Option<u16>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    scale: f32,
    width: f32,
    height: f32,
    visible: bool,
    shown_at: Instant,
    had_focus: bool,
    notices: Vec<Toast>,
    next_notice: u32,
    /// Edit mode: widgets can be moved, resized, stacked and removed.
    editing: bool,
    /// The gallery of widgets to add shows instead of the page, with the
    /// widgets of one group or all of them.
    gallery: bool,
    group: Option<PageKind>,
    /// The first question shows instead of the page, with what is marked.
    welcome: bool,
    interests: [bool; 4],
    /// Edit mode: the slot being dragged, and where it would drop.
    drag: Option<usize>,
    drop_at: Option<usize>,
    /// Where each slot of the page was drawn, for drags and the wheel.
    slot_rects: Vec<(f32, f32, f32, f32, usize)>,
    config_change: Option<WidgetsConfig>,
    /// System widget: the monitor, and the last readings (oldest first).
    monitor: Option<shell_win::sysmon::Monitor>,
    samples: std::collections::VecDeque<shell_win::sysmon::Sample>,
    /// Shortcut icons, by target.
    shortcut_icons: HashMap<String, Option<CompositionSurfaceBrush>>,
    /// Recent copied texts, from the launcher's clipboard history.
    clips: Vec<String>,
    clip_copied: Option<usize>,
    /// The day overdue tasks were last announced (days since 1970).
    overdue_told: i64,
    /// The reminder typed names no time: show how to write one.
    reminder_hint: bool,
    /// The widget being drawn is compact: no title.
    compact: bool,
    /// The icon beside its title, and the least height it may take, so the
    /// cards of a row end together.
    title_icon: Option<char>,
    min_h: f32,
    /// Agenda: the next events, when they were read, and a problem.
    events: Vec<lunar_core::ical::Event>,
    agenda_at: Option<Instant>,
    agenda_busy: bool,
    agenda_error: Option<Text>,
    /// Music widget: what plays (from the island's media reader), its
    /// artwork and app icon, the timeline drawn last, and clicks for the
    /// host to pass on.
    media: Option<shell_win::media::MediaInfo>,
    /// Whether the Music widget shows here (the settings can keep what is
    /// playing on the top bar only).
    media_here: bool,
    media_art: Option<(u64, CompositionSurfaceBrush)>,
    media_icon: Option<(String, Option<CompositionSurfaceBrush>, String)>,
    media_bar: (f32, f32),
    media_actions: Vec<MediaAction>,
    media_ticking: bool,
    /// The dock's place on screen, so the panel opens beside a side dock
    /// instead of over it.
    dock: Option<windows::Win32::Foundation::RECT>,
}

/// A press in the Music widget, carried out by the island's media reader.
pub enum MediaAction {
    Command(shell_win::media::Command),
    /// Bring the playing app to the front.
    Source,
}

fn phase_text(phase: Phase) -> Text {
    match phase {
        Phase::Focus => Text::Focus,
        Phase::ShortBreak => Text::ShortBreak,
        Phase::LongBreak => Text::LongBreak,
    }
}

/// A small tomato for the pomodoro notices: red body, green leaves.
fn tomato() -> Artwork {
    const N: u32 = 64;
    let mut bgra = vec![0u8; (N * N * 4) as usize];
    // Coverage of a disc with soft (1 px) edges.
    let disc = |x: f32, y: f32, cx: f32, cy: f32, rx: f32, ry: f32| {
        let d = (((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2)).sqrt();
        ((1.0 - d) * rx.min(ry)).clamp(0.0, 1.0)
    };
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let body = disc(fx, fy, 32.0, 36.0, 25.0, 23.0);
            let leaf = disc(fx, fy, 25.0, 15.0, 8.0, 3.5)
                .max(disc(fx, fy, 39.0, 15.0, 8.0, 3.5))
                .max(disc(fx, fy, 32.0, 11.0, 2.2, 6.0));
            // Straight BGRA: leaves over the body.
            let (r, g, b, a) = if leaf > 0.0 {
                let a = leaf.max(body);
                let mix = leaf / a.max(0.001);
                (
                    (82.0 * mix + 232.0 * (1.0 - mix)) as u8,
                    (170.0 * mix + 72.0 * (1.0 - mix)) as u8,
                    (70.0 * mix + 60.0 * (1.0 - mix)) as u8,
                    a,
                )
            } else {
                // A soft highlight on the upper left.
                let shine = disc(fx, fy, 22.0, 28.0, 7.0, 5.0) * 0.35;
                let r = 232.0 + (255.0 - 232.0) * shine;
                let g = 72.0 + (255.0 - 72.0) * shine;
                let b = 60.0 + (255.0 - 60.0) * shine;
                (r as u8, g as u8, b as u8, body)
            };
            let i = ((y * N + x) * 4) as usize;
            // Premultiplied, as Direct2D expects.
            bgra[i] = (f32::from(b) * a) as u8;
            bgra[i + 1] = (f32::from(g) * a) as u8;
            bgra[i + 2] = (f32::from(r) * a) as u8;
            bgra[i + 3] = (a * 255.0) as u8;
        }
    }
    Artwork { size: N, height: N, bgra, key: 0x70_6d_64_72 }
}

fn times(cfg: &WidgetsConfig) -> PomodoroTimes {
    PomodoroTimes {
        focus_ms: u64::from(cfg.focus_minutes) * 60_000,
        short_ms: u64::from(cfg.short_break_minutes) * 60_000,
        long_ms: u64::from(cfg.long_break_minutes) * 60_000,
        long_every: cfg.long_break_every,
    }
}

impl Widgets {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: WidgetsConfig, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: PANEL_RADIUS, tint: DESIGNED_TINT, edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let layer = || -> Result<ContainerVisual> {
            let l = c.CreateContainerVisual()?;
            l.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            win.root.Children()?.InsertAtTop(&l)?;
            Ok(l)
        };
        let pool = Pool {
            rect_layer: layer()?,
            text_layer: layer()?,
            rects: Vec::new(),
            sprites: Vec::new(),
            used_rects: 0,
            used_sprites: 0,
            quiet: false,
        };
        let data = WidgetData::load(&config::widgets_path());
        let mut widgets = Self {
            hwnd,
            comp,
            _win: win,
            lang,
            pomodoro: Pomodoro::new(times(&cfg)),
            cfg,
            glass,
            pool,
            texts: HashMap::new(),
            data,
            epoch: Instant::now(),
            weather: None,
            located: false,
            weather_error: None,
            weather_at: None,
            weather_busy: false,
            month_offset: 0,
            desktop_front: false,
            scroll: 0.0,
            window_h: 0.0,
            clock_error: None,
            photo_index: 0,
            photo: None,
            devices: Vec::new(),
            was_on_desktop: false,
            field: Field::None,
            input: String::new(),
            high_surrogate: None,
            hits: Vec::new(),
            scale: 1.0,
            width: 0.0,
            height: 0.0,
            visible: false,
            shown_at: Instant::now(),
            had_focus: false,
            notices: Vec::new(),
            next_notice: u32::MAX - 0x1000,
            editing: false,
            gallery: false,
            group: None,
            welcome: false,
            interests: [true; 4],
            drag: None,
            drop_at: None,
            slot_rects: Vec::new(),
            config_change: None,
            monitor: None,
            samples: std::collections::VecDeque::new(),
            shortcut_icons: HashMap::new(),
            clips: Vec::new(),
            clip_copied: None,
            overdue_told: 0,
            reminder_hint: false,
            compact: false,
            title_icon: None,
            min_h: 0.0,
            events: Vec::new(),
            agenda_at: None,
            agenda_busy: false,
            agenda_error: None,
            media: None,
            media_here: true,
            media_art: None,
            media_icon: None,
            media_bar: (0.0, 0.0),
            media_actions: Vec::new(),
            media_ticking: false,
            dock: None,
        };
        widgets.apply_tint();
        unsafe {
            SetTimer(Some(widgets.hwnd), TIMER_REMIND, REMIND_MS, None);
        }
        if !widgets.data.layout.chosen {
            // Until a profile is picked or the layout edited, it follows the
            // widgets that were switched on before pages existed. The
            // central panel starts with its tabs.
            widgets.data.layout = widgets.starting_layout();
        }
        widgets.data.layout.sanitize();
        widgets.refresh_weather();
        widgets.refresh_agenda();
        widgets.schedule_weather();
        widgets.check_clocks();
        widgets.schedule_photo();
        widgets.sync_desktop();
        Ok(widgets)
    }

    /// Widgets kept on the desktop instead of a panel.
    fn on_desktop(&self) -> bool {
        self.cfg.on_desktop && self.cfg.enabled
    }

    /// Shows the widgets on the desktop, or takes them away, to match the
    /// settings.
    fn sync_desktop(&mut self) {
        if self.on_desktop() {
            self.field = Field::None;
            self.desktop_front = false;
            self.place();
            self.visible = true;
            self.load_photo();
            self.render();
            self.minute_timer();
            self.refresh_devices();
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_DEVICES, DEVICES_MS, None);
                let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            crate::motion::open(self.hwnd, &self._win.root);
        } else if self.visible && !self.desktop_front && self.cfg.on_desktop != self.was_on_desktop {
            self.hide_now();
        }
        self.was_on_desktop = self.cfg.on_desktop;
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// The panel's own glass color, if `[widgets] tint` sets one.
    fn apply_tint(&self) {
        let own = lunar_core::theme::resolve_tint(&self.cfg.tint).map(|(r, g, b)| argb(200, r, g, b));
        self.glass.set_tint(own, DESIGNED_TINT);
    }

    pub fn apply_config(&mut self, cfg: WidgetsConfig, lang: Lang) {
        let units = cfg.fahrenheit != self.cfg.fahrenheit;
        let was_central = self.central();
        if times(&cfg) != self.pomodoro.times && !self.pomodoro.running() {
            self.pomodoro = Pomodoro::new(times(&cfg));
        }
        self.cfg = cfg;
        self.lang = lang;
        if self.central() != was_central {
            self.scroll = 0.0;
            self.welcome = self.central() && !self.data.layout.welcomed;
            if !self.data.layout.chosen {
                self.data.layout = self.starting_layout();
            }
        }
        self.texts.clear();
        self.apply_tint();
        if units {
            self.weather = None;
            self.refresh_weather();
        }
        self.schedule_weather();
        self.schedule_photo();
        if self.visible {
            self.place();
            self.load_photo();
            self.render();
        }
        self.sync_desktop();
    }

    pub fn shutdown(&mut self) {
        self.hide_now();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_POMODORO);
            let _ = KillTimer(Some(self.hwnd), TIMER_WEATHER);
        }
        self.save();
    }

    /// Notices for the island (pomodoro phases).
    pub fn take_notices(&mut self) -> Vec<Toast> {
        std::mem::take(&mut self.notices)
    }

    /// The weather for the top bar: its emoji and the temperature, once
    /// the Weather widget's place has been read.
    pub fn bar_weather(&self) -> Option<(&'static str, String)> {
        let wx = self.weather.as_ref()?;
        let (emoji, _) = lunar_core::widgets::describe(wx.code, wx.is_day, self.lang);
        Some((emoji, format!("{:.0}°", wx.temperature)))
    }

    /// The calendar event under way or coming in the next 12 hours, for the
    /// top bar ("15:30 Reunião", "Agora: Almoço").
    pub fn bar_event(&self) -> Option<String> {
        let now = lunar_core::reminders::minutes(Self::now_civil());
        let e = lunar_core::ical::next_up(&self.events, now, 12 * 60)?;
        let word = match self.lang {
            Lang::PtBr => "Agora",
            _ => "Now",
        };
        Some(lunar_core::ical::bar_label(e, now, word, 28))
    }

    /// A timed reminder due in the next 15 minutes, for the island
    /// ("Dentista · 5 min").
    pub fn island_reminder(&self) -> Option<String> {
        let now = lunar_core::reminders::minutes(Self::now_civil());
        let (text, left) = lunar_core::reminders::upcoming(&self.data.reminders, now, 15)?;
        let word = match self.lang {
            Lang::PtBr => "agora",
            _ => "now",
        };
        Some(lunar_core::reminders::island_label(text, left, word, 22))
    }

    /// The world clocks for the top bar, such as "Lisboa 20:54".
    pub fn bar_clocks(&self) -> Vec<String> {
        let (utc, _) = sysinfo::utc_minutes_and_offset();
        self.data
            .clocks
            .iter()
            .map(|c| {
                let city = c.place.name.split(',').next().unwrap_or(&c.place.name).trim();
                let (h, m) = c.time(utc);
                format!("{city} {h:02}:{m:02}")
            })
            .collect()
    }

    /// The pomodoro countdown for the top bar, while one is under way, for
    /// example "Foco 24:58" or "Pausa curta 04:10 · pausado".
    pub fn topbar_label(&self) -> Option<String> {
        if !self.cfg.pomodoro_in_topbar || self.pomodoro.untouched() {
            return None;
        }
        let phase = tr(self.lang, phase_text(self.pomodoro.phase));
        let time = clock(self.pomodoro.remaining(self.now()));
        Some(if self.pomodoro.running() {
            format!("{phase} {time}")
        } else {
            format!("{phase} {time} · {}", tr(self.lang, Text::Paused))
        })
    }

    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn save(&self) {
        self.data.save(&config::widgets_path());
    }

    // ------------------------------------------------------------ show/hide

    pub fn toggle(&mut self) {
        if self.on_desktop() {
            // On the desktop the shortcut brings them forward to type in.
            self.desktop_front = true;
            self.shown_at = Instant::now();
            self.had_focus = false;
            self.render();
            windows_list::force_foreground(self.hwnd);
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_FOCUS, FOCUS_POLL_MS, None);
            }
            return;
        }
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Opens the panel at the Reminders widget with its field ready to
    /// type in, adding the widget at the top of the page when there is none.
    pub fn open_reminders(&mut self) {
        if self.on_desktop() || !self.visible {
            self.toggle();
        }
        self.editing = false;
        self.gallery = false;
        self.welcome = false;
        let (slot, added) = self.data.layout.bring_forward(WidgetKind::Reminders);
        if added {
            log::info!("widgets: Reminders widget added for a new reminder");
            self.after_layout_change();
        }
        self.focus(Field::Reminder);
        self.scroll = 0.0;
        self.render();
        // Scrolled so the widget shows whole, as far as the panel allows.
        if let Some(r) = self.slot_rects.iter().find(|r| r.4 == slot).copied() {
            let top = r.1 - PAD * self.scale;
            if top > 0.0 {
                self.scroll = top;
                self.render();
            }
        }
        windows_list::force_foreground(self.hwnd);
    }

    pub fn show(&mut self) {
        let stale = self.weather_at.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if stale {
            self.refresh_weather();
        }
        if self.agenda_at.is_none_or(|t| t.elapsed() > Duration::from_secs(900)) {
            self.refresh_agenda();
        }
        self.field = Field::None;
        self.input.clear();
        self.month_offset = 0;
        self.scroll = 0.0;
        self.gallery = false;
        self.welcome = self.central() && !self.data.layout.welcomed;
        self.interests = [true; 4];
        self.place();
        self.load_photo();
        self.render();
        self.visible = true;
        self.minute_timer();
        self.refresh_devices();
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_DEVICES, DEVICES_MS, None);
        }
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

    /// Closes the panel. Widgets on the desktop stay, and only go back
    /// behind the windows.
    pub fn hide(&mut self) {
        if self.on_desktop() {
            self.send_back();
            return;
        }
        self.hide_now();
    }

    /// Puts desktop widgets back behind every window.
    fn send_back(&mut self) {
        if !self.desktop_front {
            return;
        }
        if self.field == Field::Note {
            self.save();
        }
        self.field = Field::None;
        self.desktop_front = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
        }
        self.render();
    }

    fn hide_now(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.gallery = false;
        if self.field == Field::Note {
            self.save();
        }
        self.field = Field::None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
        }
        let _ = crate::motion::close(self.hwnd, &self._win.root);
        self.system_timer();
        self.media_timer();
    }

    fn check_focus(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    fn work_area() -> windows::Win32::Foundation::RECT {
        shell_win::monitors::chosen().work
    }

    fn place(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let mut width = WIDTH;
        if self.central() {
            let work = Self::work_area();
            width = central::WIDTH.min((work.right - work.left) as f32 / self.scale - 20.0).max(WIDTH);
        }
        self.width = (width * self.scale).round();
    }

    /// Sizes and positions the window to the content height from the last
    /// render: in the middle, below the top bar, or for the narrow panel at
    /// a side.
    fn fit_window(&mut self) {
        let s = self.scale;
        let work = Self::work_area();
        let margin = (10.0 * s) as i32;
        let max_h = (work.bottom - work.top - 2 * margin).max(200);
        let h = (self.height.ceil() as i32).min(max_h);
        let w = self.width as i32;
        self.window_h = h as f32;
        self.scroll = self.scroll.clamp(0.0, (self.height - self.window_h).max(0.0));
        // On the desktop: at the right, behind every window unless brought
        // forward to type in. As a panel: at the left, above everything.
        let desktop = self.on_desktop();
        let mut top = work.top + (8.0 * s) as i32;
        let x = if desktop {
            match (self.cfg.desktop_x, self.cfg.desktop_y) {
                (Some(dx), Some(dy)) => {
                    // Where they were dragged to, kept on the screen.
                    top = (work.top + dy).clamp(work.top, (work.bottom - 80).max(work.top));
                    (work.left + dx).clamp(work.left, (work.right - w).max(work.left))
                }
                _ => work.right - margin - w,
            }
        } else if self.central() {
            work.left + (work.right - work.left - w) / 2
        } else if self.cfg.side == lunar_core::config::PanelSide::Right {
            work.right - margin - w
        } else {
            work.left + margin
        };
        let x = match (self.dock, desktop && self.cfg.desktop_x.is_some()) {
            (Some(dock), false) => beside_dock(x, w, dock, margin),
            _ => x,
        };
        let (after, flags) = match (desktop, self.desktop_front) {
            (false, _) => (Some(HWND_TOPMOST), SWP_NOACTIVATE),
            (true, false) => (Some(HWND_BOTTOM), SWP_NOACTIVATE),
            (true, true) => (Some(HWND_NOTOPMOST), SWP_NOACTIVATE | SWP_NOZORDER),
        };
        crate::motion::shape(self.hwnd, (0, 0), (w, h), self.radius() * s);
        unsafe {
            if desktop && !self.desktop_front {
                // Leave the topmost band first; HWND_BOTTOM alone keeps it.
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
            let _ = SetWindowPos(self.hwnd, after, x, top, w, h, flags);
        }
    }

    /// The panel's corner radius, in logical pixels.
    fn radius(&self) -> f32 {
        if self.central() {
            central::RADIUS
        } else {
            PANEL_RADIUS
        }
    }

    // --------------------------------------------------------------- timers

    fn schedule_weather(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_WEATHER, self.cfg.weather_minutes.max(10) * 60_000, None);
        }
    }

    /// Redraws at the next minute while world clocks are shown.
    fn minute_timer(&self) {
        unsafe {
            if self.data.layout.page().contains(WidgetKind::Clocks) && !self.data.clocks.is_empty() && self.visible {
                SetTimer(Some(self.hwnd), TIMER_MINUTE, sysinfo::ms_until_next(false) + 20, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_MINUTE);
            }
        }
    }

    fn refresh_weather(&mut self) {
        if let Some(place) = self.data.place.clone() {
            if !self.weather_busy {
                self.weather_busy = true;
                weather::fetch(self.hwnd, WM_WIDGETS_WEATHER, place, self.cfg.fahrenheit);
            }
        } else if !self.located && !self.weather_busy {
            // No city typed yet: ask Windows where the PC is, once a run.
            self.located = true;
            self.weather_busy = true;
            let name = match self.lang {
                Lang::PtBr => "Local atual",
                _ => "Current location",
            };
            weather::locate(self.hwnd, WM_WIDGETS_WEATHER, name.to_string());
        }
    }

    fn on_weather(&mut self, reply: Reply) {
        match reply {
            Reply::Forecast(result) => {
                self.weather_busy = false;
                self.weather_at = Some(Instant::now());
                match result {
                    Ok(w) => {
                        self.weather = Some(w);
                        self.weather_error = None;
                    }
                    Err(_) => self.weather_error = Some(Text::Offline),
                }
            }
            Reply::Place(Ok(place)) => {
                self.weather_busy = false;
                log::info!("weather place: {}", place.name);
                self.data.place = Some(place);
                self.save();
                self.weather = None;
                self.weather_error = None;
                if self.field == Field::City {
                    self.field = Field::None;
                    self.input.clear();
                }
                self.refresh_weather();
            }
            // Windows' location gave nothing: the widget simply asks for a city.
            Reply::Place(Err(Failure::NotFound)) if self.field != Field::City => self.weather_busy = false,
            Reply::Place(Err(Failure::NotFound)) => self.weather_error = Some(Text::CityNotFound),
            Reply::Place(Err(Failure::Network(_))) => self.weather_error = Some(Text::Offline),
            Reply::Clock(Ok(clock)) => {
                let count = self.data.clocks.len();
                match self.data.clocks.iter_mut().find(|c| c.place == clock.place) {
                    Some(c) => *c = clock,
                    None if count < MAX_CLOCKS => {
                        log::info!("widgets: world clock added");
                        self.data.clocks.push(clock);
                    }
                    None => {}
                }
                self.save();
                self.clock_error = None;
                if self.field == Field::Clock {
                    self.field = Field::None;
                    self.input.clear();
                }
                self.minute_timer();
            }
            Reply::Clock(Err(Failure::NotFound)) => self.clock_error = Some(Text::CityNotFound),
            Reply::Clock(Err(Failure::Network(_))) => self.clock_error = Some(Text::Offline),
            Reply::Calendar(result) => {
                self.agenda_busy = false;
                self.agenda_at = Some(Instant::now());
                match result {
                    Ok(ics) => {
                        let (_, offset) = sysinfo::utc_minutes_and_offset();
                        let now = Self::now_civil();
                        let today = lunar_core::reminders::days_from_civil(now.0, now.1, now.2) * 1440;
                        let from = lunar_core::reminders::minutes(now).min(today + 1439);
                        self.events = lunar_core::ical::parse(&ics, offset / 60, from, today + 14 * 1440);
                        self.agenda_error = None;
                        log::info!("agenda: {} events in the next 14 days", self.events.len());
                    }
                    Err(_) => self.agenda_error = Some(Text::Offline),
                }
            }
        }
        if self.visible {
            self.render();
        }
    }

    fn pomodoro_timer(&self) {
        unsafe {
            if self.pomodoro.running() {
                SetTimer(Some(self.hwnd), TIMER_POMODORO, 1000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_POMODORO);
            }
        }
    }

    fn on_pomodoro_tick(&mut self) {
        let now = self.now();
        if let Some(finished) = self.pomodoro.tick(now, self.cfg.auto_start) {
            if finished == Phase::Focus {
                self.data.count_pomodoro(&sysinfo::today());
                self.save();
            }
            let (title, body) = match finished {
                Phase::Focus => (tr(self.lang, Text::Focus), tr(self.lang, Text::FocusDone)),
                _ => (tr(self.lang, Text::ShortBreak), tr(self.lang, Text::BreakDone)),
            };
            self.notice(title.to_string(), body.to_string());
            self.pomodoro_timer();
        }
        if self.visible {
            self.render();
        }
    }

    fn notice(&mut self, title: String, body: String) {
        self.notice_from("Pomodoro", title, body, Some(tomato()));
    }

    /// A notice for the island, from one of the widgets.
    fn notice_from(&mut self, app: &str, title: String, body: String, icon: Option<Artwork>) {
        self.next_notice = self.next_notice.wrapping_sub(1);
        self.notices.push(Toast {
            id: self.next_notice,
            app_name: app.into(),
            app_id: String::new(),
            title,
            body,
            icon,
            reveal: None,
            created: 0,
        });
    }

    // ---------------------------------------------------------------- input

    fn focus(&mut self, field: Field) {
        if self.field == Field::Note && field != Field::Note {
            self.save();
        }
        if field != self.field {
            self.input.clear();
            self.reminder_hint = false;
            if field != Field::City {
                self.weather_error = self.weather_error.filter(|e| *e != Text::CityNotFound);
            }
        }
        self.field = field;
    }

    fn push_text(&mut self, text: &str) {
        match self.field {
            Field::Note => {
                let mut note = self.data.current_note().to_string();
                note.push_str(text);
                self.data.set_note(&note);
            }
            Field::None => {}
            Field::CalendarUrl => self.input.extend(text.chars().filter(|c| !c.is_control()).take(2000)),
            _ => self.input.extend(text.chars().filter(|c| !c.is_control()).take(200)),
        }
    }

    fn on_char(&mut self, unit: u16) {
        if (0xD800..0xDC00).contains(&unit) {
            self.high_surrogate = Some(unit);
            return;
        }
        let text = match self.high_surrogate.take() {
            Some(high) if (0xDC00..0xE000).contains(&unit) => String::from_utf16_lossy(&[high, unit]),
            _ => String::from_utf16_lossy(&[unit]),
        };
        match unit {
            8 => match self.field {
                Field::Note => {
                    let mut note = self.data.current_note().to_string();
                    note.pop();
                    self.data.set_note(&note);
                }
                _ => {
                    self.input.pop();
                }
            },
            13 if self.welcome && !self.gallery && !self.editing => self.build_panel(),
            13 => self.commit(),
            // Ctrl+Enter arrives as a line feed: leave the note.
            10 if self.field == Field::Note => self.focus(Field::None),
            9 => {
                let next = match self.field {
                    Field::Search => Field::Search,
                    _ if self.gallery => Field::Search,
                    Field::None
                    | Field::City
                    | Field::Clock
                    | Field::PageName
                    | Field::Reminder
                    | Field::Site
                    | Field::CalendarUrl => Field::Task,
                    Field::Task => Field::Note,
                    Field::Note => Field::Card,
                    Field::Card => Field::Task,
                };
                self.focus(next);
            }
            22 => {
                if let Some(t) = clipboard::get_text(self.hwnd) {
                    if self.field == Field::None {
                        self.focus(if self.gallery { Field::Search } else { Field::Task });
                    }
                    let t =
                        if self.field == Field::Note { t.replace("\r\n", "\n") } else { t.replace(['\r', '\n'], " ") };
                    self.push_text(&t);
                }
            }
            u if u < 32 || u == 127 => return,
            _ => {
                if self.field == Field::None && self.gallery {
                    self.focus(Field::Search);
                } else if self.field == Field::None {
                    if self.welcome || self.editing || !self.data.layout.page().contains(WidgetKind::Tasks) {
                        return;
                    }
                    // Typing with nothing selected adds a task.
                    self.focus(Field::Task);
                }
                self.push_text(&text);
            }
        }
        self.render();
    }

    /// Enter: adds the task or card, looks up the city, or starts a new line
    /// in the note.
    fn commit(&mut self) {
        match self.field {
            Field::Task => {
                let (y, m, d, _, _) = sysinfo::local_now();
                let today = (i32::from(y), u32::from(m), u32::from(d));
                if self.data.add_task_on(&self.input, Some(today)).is_some() {
                    self.save();
                }
                self.input.clear();
            }
            Field::Card => {
                if self.data.add_card(&self.input, Column::Todo).is_some() {
                    self.save();
                }
                self.input.clear();
            }
            Field::City => {
                let name = self.input.trim().to_string();
                if !name.is_empty() {
                    weather::find_place(self.hwnd, WM_WIDGETS_WEATHER, name, self.lang);
                }
            }
            Field::Clock => {
                let name = self.input.trim().to_string();
                if !name.is_empty() {
                    weather::find_clock(self.hwnd, WM_WIDGETS_WEATHER, name, self.lang, sysinfo::today());
                }
            }
            // Enter adds the first widget found.
            Field::Search => {
                let first = self.found_widgets().into_iter().find(|k| !self.data.layout.page().contains(*k));
                if let Some(kind) = first.filter(|_| !self.input.trim().is_empty()) {
                    self.data.layout.add(kind);
                    self.input.clear();
                    self.after_layout_change();
                }
            }
            Field::Note => self.push_text("\n"),
            Field::Reminder => {
                let (y, mo, d, h, mi) = sysinfo::local_now();
                let now = (i32::from(y), u32::from(mo), u32::from(d), u32::from(h), u32::from(mi));
                if self.data.add_reminder(&self.input, now) {
                    self.save();
                    self.input.clear();
                    self.reminder_hint = false;
                } else {
                    self.reminder_hint = true;
                }
            }
            Field::Site => {
                let mut site = self.input.trim().to_string();
                if !site.is_empty() {
                    if !site.contains("://") {
                        site = format!("https://{site}");
                    }
                    self.data.add_shortcut(&site);
                    self.save();
                }
                self.focus(Field::None);
            }
            Field::CalendarUrl => match lunar_core::ical::normalize_url(&self.input) {
                Some(url) => {
                    self.data.calendar_url = url;
                    self.save();
                    self.agenda_error = None;
                    self.events.clear();
                    self.focus(Field::None);
                    self.refresh_agenda();
                }
                None => self.agenda_error = Some(Text::AgendaBadLink),
            },
            Field::PageName => {
                let name: String = self.input.trim().chars().take(24).collect();
                if !name.is_empty() {
                    self.data.layout.page_mut().name = name;
                    self.data.layout.chosen = true;
                    self.save();
                }
                self.focus(Field::None);
            }
            Field::None => {}
        }
    }

    fn on_key(&mut self, vk: u16) -> bool {
        if vk == VK_ESCAPE.0 {
            if self.gallery {
                // First the search, then the gallery.
                if self.input.is_empty() {
                    self.close_gallery();
                } else {
                    self.input.clear();
                }
                self.render();
            } else if self.field == Field::None && self.editing {
                self.editing = false;
                self.render();
            } else if self.field == Field::None {
                self.hide();
            } else {
                self.focus(Field::None);
                self.render();
            }
            return true;
        }
        let ctrl = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) } < 0;
        if ctrl && self.shortcut_key(vk) {
            self.render();
            return true;
        }
        // Everything else arrives as WM_CHAR.
        false
    }

    /// Ctrl + 1 to 9 opens a page; Ctrl + T adds a task, Ctrl + F starts
    /// or pauses the focus timer, Ctrl + E turns edit mode on or off.
    fn shortcut_key(&mut self, vk: u16) -> bool {
        if self.welcome {
            return false;
        }
        match vk {
            0x31..=0x39 => {
                let i = usize::from(vk - 0x31);
                if i < self.data.layout.pages.len() {
                    self.close_gallery();
                    self.data.layout.current = i;
                    self.save();
                }
            }
            0x54 => {
                // The page with the tasks, then their field.
                if let Some(i) = self.data.layout.pages.iter().position(|p| p.contains(WidgetKind::Tasks)) {
                    if !self.data.layout.page().contains(WidgetKind::Tasks) {
                        self.data.layout.current = i;
                    }
                    self.editing = false;
                    self.gallery = false;
                    self.focus(Field::Task);
                }
            }
            0x46 => {
                self.pomodoro.toggle(self.now());
                self.pomodoro_timer();
            }
            0x45 => {
                self.focus(Field::None);
                self.editing = !self.editing;
                self.gallery = false;
            }
            _ => return false,
        }
        true
    }

    /// A stacked slot under the mouse of a wheel message, if any.
    fn stack_under(&self, lparam: LPARAM) -> Option<usize> {
        if self.editing {
            return None;
        }
        let mut pt = windows::Win32::Foundation::POINT {
            x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
            y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
        };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt);
        }
        let i = self.slot_at(pt.x as f32, pt.y as f32)?;
        (self.data.layout.page().slots.get(i)?.widgets.len() > 1).then_some(i)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(x0, y0, x1, y1, _)| x >= *x0 && x <= *x1 && y >= *y0 && y <= *y1).map(|h| h.4)
    }

    fn on_click(&mut self, x: f32, y: f32, right: bool) {
        let now = self.now();
        let hit = self.hit(x, y);
        if self.layout_click(hit, right) {
            self.render();
            return;
        }
        let own_right = matches!(
            hit,
            Some(Hit::Task(_) | Hit::Clock(_) | Hit::Reminder(_) | Hit::Shortcut(_) | Hit::Card(_) | Hit::Photo)
        );
        if right && !self.editing && !own_right {
            // Right click on a widget: its own settings.
            if let Some(i) = self.slot_at(x, y) {
                self.widget_menu(i);
                self.render();
                return;
            }
        }
        match (hit, right) {
            (Some(Hit::Setup(kind)), false) => self.set_up(kind),
            (Some(Hit::SearchField), _) => self.focus(Field::Search),
            (Some(Hit::City), false) => self.focus(Field::City),
            (Some(Hit::PomodoroToggle), false) => {
                self.pomodoro.toggle(now);
                self.pomodoro_timer();
            }
            (Some(Hit::PomodoroReset), false) => {
                self.pomodoro.reset();
                self.pomodoro_timer();
            }
            (Some(Hit::PomodoroSkip), false) => {
                self.pomodoro.skip();
                self.pomodoro_timer();
            }
            (Some(Hit::Month(step)), false) => self.month_offset += step,
            (Some(Hit::AddClock), false) if self.data.clocks.len() < MAX_CLOCKS => {
                self.clock_error = None;
                self.focus(Field::Clock);
            }
            (Some(Hit::Clock(i)), true) => {
                if i < self.data.clocks.len() {
                    self.data.clocks.remove(i);
                    self.save();
                }
            }
            (Some(Hit::Photo), false) if self.data.photo_folder.is_empty() || self.photo.is_none() => {
                self.pick_photo_folder();
            }
            (Some(Hit::Photo), false) => {
                self.photo_index += 1;
                self.load_photo();
            }
            (Some(Hit::Photo), true) => self.pick_photo_folder(),
            (Some(Hit::TaskField), _) => self.focus(Field::Task),
            (Some(Hit::Task(id)), false) => {
                self.data.toggle_task(id);
                self.save();
            }
            (Some(Hit::Task(id)), true) => self.task_menu(id),
            (Some(Hit::NotePrev), _) => {
                self.data.turn_note(-1);
                self.save();
            }
            (Some(Hit::NoteNext), _) => {
                self.data.turn_note(1);
                self.save();
            }
            (Some(Hit::NoteAdd), _) => {
                self.data.add_note();
                self.save();
                self.focus(Field::Note);
            }
            (Some(Hit::ReminderField), _) => self.focus(Field::Reminder),
            (Some(Hit::AgendaField), _) => self.focus(Field::CalendarUrl),
            (Some(Hit::MediaPrevious), false) => {
                self.media_actions.push(MediaAction::Command(shell_win::media::Command::Previous));
            }
            (Some(Hit::MediaPlay), false) => {
                if let Some(m) = self.media.as_mut() {
                    // Show the change at once; the player confirms it.
                    m.position_ms = m.position_now();
                    m.read_at = Some(Instant::now());
                    m.playing = !m.playing;
                }
                self.media_actions.push(MediaAction::Command(shell_win::media::Command::PlayPause));
            }
            (Some(Hit::MediaNext), false) => {
                self.media_actions.push(MediaAction::Command(shell_win::media::Command::Next));
            }
            (Some(Hit::MediaSeek), false) => {
                let (bx, bw) = self.media_bar;
                if let Some(m) = self.media.as_mut().filter(|m| m.duration_ms > 0) {
                    let at = ((x - bx) / bw.max(1.0)).clamp(0.0, 1.0);
                    let ms = (f64::from(at) * m.duration_ms as f64) as u64;
                    m.position_ms = ms;
                    m.read_at = Some(Instant::now());
                    self.media_actions.push(MediaAction::Command(shell_win::media::Command::Seek(ms)));
                }
            }
            (Some(Hit::MediaSource), false) => {
                self.media_actions.push(MediaAction::Source);
                if !self.on_desktop() {
                    self.hide();
                }
            }
            (Some(Hit::Reminder(id)), true) => {
                self.data.reminders.retain(|r| r.id != id);
                self.save();
            }
            (Some(Hit::Shortcut(i)), false) => {
                if let Some(target) = self.data.shortcuts.get(i).cloned() {
                    shell_win::launch::open(&target, None);
                    if !self.on_desktop() {
                        self.hide();
                    }
                }
            }
            (Some(Hit::Shortcut(i)), true) => {
                if i < self.data.shortcuts.len() {
                    self.data.shortcuts.remove(i);
                    self.save();
                }
            }
            (Some(Hit::AddShortcut), _) => self.shortcut_menu(),
            (Some(Hit::Clip(i)), false) => {
                if let Some(text) = self.clips.get(i).cloned() {
                    clipboard::set_text(self.hwnd, &text);
                    self.clip_copied = Some(i);
                }
            }
            (Some(Hit::ClearDone), false) => {
                self.data.clear_done();
                self.save();
            }
            (Some(Hit::Note), _) => self.focus(Field::Note),
            (Some(Hit::CardField), _) => self.focus(Field::Card),
            (Some(Hit::Card(id)), right) => {
                let done = self.data.cards.iter().any(|c| c.id == id && c.column == Column::Done);
                if right {
                    self.data.move_card(id, false);
                } else if done {
                    self.data.remove_card(id);
                } else {
                    self.data.move_card(id, true);
                }
                self.save();
            }
            (None, _) => self.focus(Field::None),
            _ => {}
        }
        self.render();
    }

    /// Pages, edit mode, the gallery and profiles. True when `hit` was one.
    fn layout_click(&mut self, hit: Option<Hit>, right: bool) -> bool {
        let (central, cols) = (self.central(), self.columns());
        let layout = &mut self.data.layout;
        match (hit, right) {
            (Some(Hit::Appearance), _) => {
                self.appearance_menu();
                return true;
            }
            (Some(Hit::Edit), _) => {
                self.editing = !self.editing;
                self.gallery = false;
                self.focus(Field::None);
            }
            (Some(Hit::PageTab(i)), false) => {
                if layout.current == i && self.editing {
                    self.rename_page();
                } else {
                    layout.current = i;
                    self.scroll = 0.0;
                    self.focus(Field::None);
                    self.load_photo();
                }
            }
            (Some(Hit::PageTab(i)), true) => {
                layout.current = i;
                self.page_menu();
            }
            (Some(Hit::AddPage), _) => {
                let n = layout.pages.len() + 1;
                layout.add_page(&format!("{} {n}", tr(self.lang, Text::NewPage)));
                self.rename_page();
            }
            (Some(Hit::AddWidget), _) => self.open_gallery(),
            (Some(Hit::CloseGallery), _) => self.close_gallery(),
            (Some(Hit::Group(k)), _) => {
                self.group = k.checked_sub(1).and_then(|k| PageKind::ALL.get(k + 1)).copied();
                self.input.clear();
                self.scroll = 0.0;
            }
            // The gallery stays open, to add more than one.
            (Some(Hit::Pick(kind)), _) => {
                layout.add(kind);
                self.after_layout_change();
            }
            (Some(Hit::Interest(k)), _) => self.interests[k.min(3)] ^= true,
            (Some(Hit::BuildPanel), _) => self.build_panel(),
            (Some(Hit::KeepPanel), _) => self.keep_panel(),
            (Some(Hit::Remove(i)), _) => {
                layout.remove(i);
                self.after_layout_change();
            }
            (Some(Hit::Resize(i)), _) => {
                if central {
                    layout.widen(i, cols);
                } else {
                    layout.resize(i);
                }
                self.save();
            }
            (Some(Hit::Slot(i)), true) => self.stack_menu(i),
            (Some(Hit::Slot(_)), false) => {}
            (Some(Hit::Profile(k)), _) => {
                let name = tr(self.lang, Text::PageToday);
                *layout = Layout::profile(Profile::ALL[k.min(2)], name);
                layout.chosen = true;
                self.after_layout_change();
            }
            (Some(Hit::KeepLayout), _) => {
                layout.chosen = true;
                self.save();
            }
            _ => return false,
        }
        true
    }

    /// Photos, devices and timers follow the widgets on the pages.
    fn after_layout_change(&mut self) {
        self.save();
        self.load_photo();
        self.refresh_devices();
    }

    /// The slot drawn under (x, y).
    fn slot_at(&self, x: f32, y: f32) -> Option<usize> {
        self.slot_rects.iter().find(|r| x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3).map(|r| r.4)
    }

    /// Starts typing a new name for the current page.
    fn rename_page(&mut self) {
        self.focus(Field::PageName);
        self.input = self.data.layout.page().title(self.lang).to_string();
    }

    /// A menu at the mouse; returns the chosen id.
    fn menu_at_cursor(&mut self, entries: Vec<crate::menu::Entry>) -> Option<usize> {
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        }
        let work = shell_win::monitors::chosen().work;
        let had_focus = self.had_focus;
        // The menu takes the focus for a moment: do not close for it.
        self.shown_at = Instant::now();
        let chosen = crate::menu::show(&self.comp, entries, pt, crate::menu::Side::Right, work);
        self.shown_at = Instant::now();
        self.had_focus = had_focus;
        windows_list::force_foreground(self.hwnd);
        chosen
    }

    /// Edit mode: the panel's color, its side and the desktop.
    fn appearance_menu(&mut self) {
        use crate::menu::Entry;
        const TINTS: [(&str, Text); 6] = [
            ("default", Text::TintDefault),
            ("graphite", Text::TintGraphite),
            ("midnight", Text::TintMidnight),
            ("plum", Text::TintPlum),
            ("forest", Text::TintForest),
            ("espresso", Text::TintEspresso),
        ];
        let lang = self.lang;
        let check = |on: bool| if on { '\u{E73E}' } else { '\u{E740}' };
        let mut entries = vec![Entry::Header { icon: None, title: tr(lang, Text::PanelColor).to_string(), note: None }];
        for (k, (value, label)) in TINTS.iter().enumerate() {
            entries.push(Entry::item(1 + k, check(self.cfg.tint.eq_ignore_ascii_case(value)), tr(lang, *label)));
        }
        entries.push(Entry::Line);
        let desktop = self.cfg.on_desktop;
        if !desktop {
            let central = self.cfg.central;
            let right = self.cfg.side == lunar_core::config::PanelSide::Right;
            entries.push(Entry::item(14, check(central), tr(lang, Text::PanelCenter)));
            entries.push(Entry::item(10, check(!central && !right), tr(lang, Text::PanelLeft)));
            entries.push(Entry::item(11, check(!central && right), tr(lang, Text::PanelRight)));
        }
        entries.push(Entry::item(12, check(desktop), tr(lang, Text::KeepOnDesktop)));
        if desktop && self.cfg.desktop_x.is_some() {
            entries.push(Entry::item(13, '\u{E72C}', tr(lang, Text::ResetPosition)));
        }
        let mut cfg = self.cfg.clone();
        match self.menu_at_cursor(entries) {
            Some(n) if (1..=TINTS.len()).contains(&n) => cfg.tint = TINTS[n - 1].0.to_string(),
            Some(10) => (cfg.central, cfg.side) = (false, lunar_core::config::PanelSide::Left),
            Some(11) => (cfg.central, cfg.side) = (false, lunar_core::config::PanelSide::Right),
            Some(14) => cfg.central = true,
            Some(12) => cfg.on_desktop = !cfg.on_desktop,
            Some(13) => {
                cfg.desktop_x = None;
                cfg.desktop_y = None;
            }
            _ => {}
        }
        if cfg != self.cfg {
            self.config_change = Some(cfg);
        }
    }

    /// On the desktop: drags the widgets to a new place, which is kept.
    fn move_window(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SendMessageW, HTCAPTION, WM_NCLBUTTONDOWN};
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            // Windows runs the move itself and returns when it ends.
            SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            if GetWindowRect(self.hwnd, &mut r).is_err() {
                return;
            }
        }
        let work = Self::work_area();
        let mut cfg = self.cfg.clone();
        cfg.desktop_x = Some(r.left - work.left);
        cfg.desktop_y = Some(r.top - work.top);
        if cfg != self.cfg {
            self.config_change = Some(cfg);
        }
    }

    fn page_menu(&mut self) {
        use crate::menu::Entry;
        let lang = self.lang;
        let mut entries = vec![Entry::item(1, '\u{E8AC}', tr(lang, Text::RenamePage))];
        if self.data.layout.pages.len() > 1 {
            entries.push(Entry::danger(2, '\u{E74D}', tr(lang, Text::DeletePage)));
        }
        match self.menu_at_cursor(entries) {
            Some(1) => self.rename_page(),
            Some(2) => {
                self.data.layout.remove_page();
                self.after_layout_change();
            }
            _ => {}
        }
    }

    /// Edit mode, right click on a slot: stacks.
    fn stack_menu(&mut self, i: usize) {
        use crate::menu::Entry;
        let lang = self.lang;
        let slots = self.data.layout.page().slots.len();
        let stacked = self.data.layout.page().slots.get(i).is_some_and(|sl| sl.widgets.len() > 1);
        let mut entries = Vec::new();
        if i + 1 < slots {
            entries.push(Entry::item(1, '\u{E8A9}', tr(lang, Text::StackWithNext)));
        }
        if stacked {
            entries.push(Entry::item(2, '\u{E8A9}', tr(lang, Text::Unstack)));
        }
        entries.push(Entry::danger(3, '\u{E74D}', tr(lang, Text::RemoveWidget)));
        match self.menu_at_cursor(entries) {
            Some(1) => self.data.layout.stack_with_next(i),
            Some(2) => self.data.layout.unstack(i),
            Some(3) => self.data.layout.remove(i),
            _ => return,
        }
        self.after_layout_change();
    }

    /// Right click on a widget: what it shows and how, plus size and edit.
    fn widget_menu(&mut self, i: usize) {
        use crate::menu::Entry;
        const SIZE: usize = 900;
        const REMOVE: usize = 910;
        const EDIT: usize = 911;
        const COMPACT: usize = 912;
        let lang = self.lang;
        let Some(slot) = self.data.layout.page().slots.get(i).cloned() else { return };
        let kind = slot.current();
        let mut entries = vec![Entry::Header { icon: None, title: kind.name(lang).to_string(), note: None }];
        entries.extend(self.widget_entries(kind));
        let cols = self.columns();
        if self.central() {
            entries.push(Entry::Line);
            for n in 1..=cols {
                let glyph = if n == slot.drawn_span(cols) { '\u{E73E}' } else { '\u{E740}' };
                let label = format!("{}: {}", tr(lang, Text::WidgetWidth), self.columns_text(n));
                entries.push(Entry::item(SIZE + n - 1, glyph, &label));
            }
        } else if kind.sizes().len() > 1 {
            entries.push(Entry::Line);
            for (k, size) in kind.sizes().iter().enumerate() {
                let glyph = if *size == slot.drawn_size() { '\u{E73E}' } else { '\u{E740}' };
                let label = format!("{}: {}", tr(lang, Text::WidgetSize), tr(lang, size_text(*size)));
                entries.push(Entry::item(SIZE + k, glyph, &label));
            }
        }
        entries.push(Entry::Line);
        if compactable(kind) {
            let glyph = if slot.compact { '\u{E73E}' } else { '\u{E740}' };
            entries.push(Entry::item(COMPACT, glyph, tr(lang, Text::CompactWidget)));
        }
        entries.push(Entry::item(EDIT, '\u{E70F}', tr(lang, Text::EditWidgets)));
        entries.push(Entry::danger(REMOVE, '\u{E74D}', tr(lang, Text::RemoveWidget)));
        match self.menu_at_cursor(entries) {
            Some(n) if (SIZE..SIZE + 3).contains(&n) => {
                let central = self.central();
                if let Some(sl) = self.data.layout.page_mut().slots.get_mut(i) {
                    if central {
                        sl.span = n - SIZE + 1;
                    } else {
                        sl.size = kind.sizes()[n - SIZE];
                    }
                    self.data.layout.chosen = true;
                }
                self.save();
            }
            Some(EDIT) => self.editing = true,
            Some(COMPACT) => {
                if let Some(sl) = self.data.layout.page_mut().slots.get_mut(i) {
                    sl.compact = !sl.compact;
                    self.data.layout.chosen = true;
                }
                self.save();
            }
            Some(REMOVE) => {
                self.data.layout.remove(i);
                self.after_layout_change();
            }
            Some(n) => self.widget_command(kind, n),
            None => {}
        }
    }

    /// "2 columns".
    fn columns_text(&self, n: usize) -> String {
        match n {
            1 => tr(self.lang, Text::OneColumn).to_string(),
            _ => tr(self.lang, Text::Columns).replace("{}", &n.to_string()),
        }
    }

    /// Each widget's own settings, as menu rows (ids below 900).
    fn widget_entries(&self, kind: WidgetKind) -> Vec<crate::menu::Entry> {
        use crate::menu::Entry;
        let lang = self.lang;
        let check = |on: bool| if on { '\u{E73E}' } else { '\u{E740}' };
        match kind {
            WidgetKind::Weather => vec![
                Entry::item(1, '\u{E707}', tr(lang, Text::ChangeCity)),
                Entry::item(2, check(!self.cfg.fahrenheit), tr(lang, Text::UseCelsius)),
                Entry::item(3, check(self.cfg.fahrenheit), tr(lang, Text::UseFahrenheit)),
            ],
            WidgetKind::Focus => {
                let mut v = Vec::new();
                for (k, m) in [25u32, 50].into_iter().enumerate() {
                    let label = tr(lang, Text::FocusMinutes).replace("{}", &m.to_string());
                    v.push(Entry::item(10 + k, check(self.cfg.focus_minutes == m), &label));
                }
                for (k, m) in [5u32, 10].into_iter().enumerate() {
                    let label = tr(lang, Text::BreakMinutes).replace("{}", &m.to_string());
                    v.push(Entry::item(12 + k, check(self.cfg.short_break_minutes == m), &label));
                }
                v.push(Entry::item(14, check(self.cfg.auto_start), tr(lang, Text::AutoStart)));
                v
            }
            WidgetKind::Clocks => {
                let mut v = Vec::new();
                if self.data.clocks.len() < MAX_CLOCKS {
                    v.push(Entry::item(20, '\u{E710}', tr(lang, Text::AddCity)));
                }
                for (k, c) in self.data.clocks.iter().enumerate() {
                    let city = c.place.name.split(',').next().unwrap_or(&c.place.name).trim().to_string();
                    let label = tr(lang, Text::RemoveCity).replace("{}", &city);
                    v.push(Entry::item(21 + k, '\u{E711}', &label));
                }
                v
            }
            WidgetKind::Photos => {
                let mut v = vec![
                    Entry::item(30, '\u{E8B7}', tr(lang, Text::ChooseFolder)),
                    Entry::item(31, '\u{E893}', tr(lang, Text::NextPhoto)),
                ];
                for (k, m) in [1u32, 5, 15, 60].into_iter().enumerate() {
                    let label = tr(lang, Text::EveryMinutes).replace("{}", &m.to_string());
                    v.push(Entry::item(32 + k, check(self.cfg.photo_minutes == m), &label));
                }
                v
            }
            WidgetKind::Tasks => vec![Entry::item(40, '\u{E74D}', tr(lang, Text::ClearDone))],
            WidgetKind::Agenda if !self.data.calendar_url.is_empty() => vec![
                Entry::item(71, '\u{E72C}', tr(lang, Text::RefreshCalendar)),
                Entry::item(70, '\u{E8AC}', tr(lang, Text::ChangeCalendarLink)),
                Entry::danger(72, '\u{E74D}', tr(lang, Text::RemoveCalendarLink)),
            ],
            WidgetKind::Note => {
                let mut v = Vec::new();
                if self.data.notes.len() < lunar_core::widgets::MAX_NOTES {
                    v.push(Entry::item(50, '\u{E710}', tr(lang, Text::NewNote)));
                }
                if !self.data.current_note().is_empty() || self.data.notes.len() > 1 {
                    v.push(Entry::danger(51, '\u{E74D}', tr(lang, Text::DeleteNote)));
                }
                v
            }
            WidgetKind::Shortcuts if self.data.shortcuts.len() < lunar_core::widgets::MAX_SHORTCUTS => vec![
                Entry::item(60, '\u{E7AC}', tr(lang, Text::AddAppOrFile)),
                Entry::item(61, '\u{E8B7}', tr(lang, Text::AddFolder)),
                Entry::item(62, '\u{E774}', tr(lang, Text::AddSite)),
            ],
            _ => Vec::new(),
        }
    }

    /// Runs a row of [`Widgets::widget_entries`]. Settings kept in the
    /// config are handed to the host to save.
    fn widget_command(&mut self, kind: WidgetKind, id: usize) {
        let mut cfg = self.cfg.clone();
        match (kind, id) {
            (WidgetKind::Weather, 1) => self.focus(Field::City),
            (WidgetKind::Weather, 2) => cfg.fahrenheit = false,
            (WidgetKind::Weather, 3) => cfg.fahrenheit = true,
            (WidgetKind::Focus, 10) => cfg.focus_minutes = 25,
            (WidgetKind::Focus, 11) => cfg.focus_minutes = 50,
            (WidgetKind::Focus, 12) => cfg.short_break_minutes = 5,
            (WidgetKind::Focus, 13) => cfg.short_break_minutes = 10,
            (WidgetKind::Focus, 14) => cfg.auto_start = !cfg.auto_start,
            (WidgetKind::Clocks, 20) => {
                self.clock_error = None;
                self.focus(Field::Clock);
            }
            (WidgetKind::Clocks, n) if n > 20 => {
                if n - 21 < self.data.clocks.len() {
                    self.data.clocks.remove(n - 21);
                    self.save();
                }
            }
            (WidgetKind::Photos, 30) => self.pick_photo_folder(),
            (WidgetKind::Photos, 31) => {
                self.photo_index += 1;
                self.load_photo();
            }
            (WidgetKind::Photos, n) if (32..36).contains(&n) => cfg.photo_minutes = [1, 5, 15, 60][n - 32],
            (WidgetKind::Tasks, 40) => {
                self.data.clear_done();
                self.save();
            }
            (WidgetKind::Note, 50) => {
                self.data.add_note();
                self.save();
                self.focus(Field::Note);
            }
            (WidgetKind::Note, 51) => {
                self.data.remove_note();
                self.save();
            }
            (WidgetKind::Shortcuts, 60 | 61) => {
                let picked = if id == 60 {
                    shell_win::dialogs::pick_file(self.hwnd)
                } else {
                    shell_win::dialogs::pick_folder(self.hwnd)
                };
                if let Some(path) = picked {
                    self.data.add_shortcut(&path);
                    self.save();
                }
                windows_list::force_foreground(self.hwnd);
            }
            (WidgetKind::Shortcuts, 62) => self.focus(Field::Site),
            (WidgetKind::Agenda, 70) => self.focus(Field::CalendarUrl),
            (WidgetKind::Agenda, 71) => {
                self.agenda_busy = false;
                self.refresh_agenda();
            }
            (WidgetKind::Agenda, 72) => {
                self.data.calendar_url.clear();
                self.events.clear();
                self.agenda_at = None;
                self.save();
            }
            _ => {}
        }
        if cfg != self.cfg {
            self.config_change = Some(cfg);
        }
    }

    /// Widget settings changed from a widget's menu, once: the host saves
    /// them to the config, which comes back through `apply_config`.
    pub fn take_config_change(&mut self) -> Option<WidgetsConfig> {
        self.config_change.take()
    }

    // -------------------------------------------------------------- render

    fn render(&mut self) {
        self.system_timer();
        self.media_timer();
        self.minute_timer();
        if let Err(e) = self.try_render() {
            log::warn!("widgets: {e}");
        }
        if self.visible || self.height > 0.0 {
            self.fit_window();
            // The glass follows the window's new height: sized from the
            // previous one, a taller page (the gallery, say) showed its
            // widgets below the glass, straight on the wallpaper.
            if let Err(e) = self.glass.set_bounds(0.0, 0.0, self.width, self.window_h) {
                log::warn!("widgets: {e}");
            }
        }
    }

    /// Draws a text run at (x, y) and returns its size.
    fn text(&mut self, text: &str, style: Style, max_w: f32, x: f32, y: f32) -> Result<(f32, f32)> {
        self.text_box(text, style, max_w, None, x, y)
    }

    fn text_box(
        &mut self,
        text: &str,
        style: Style,
        max_w: f32,
        wrap: Option<f32>,
        x: f32,
        y: f32,
    ) -> Result<(f32, f32)> {
        let Style(font, size, weight, alpha) = style;
        let key = format!("{font}|{size}|{}|{:?}|{max_w}|{wrap:?}|{text}", weight as u8, crate::theme::ink(alpha));
        if !self.texts.contains_key(&key) {
            if self.texts.len() > 300 {
                self.texts.clear();
            }
            let ts = TextStyle {
                font,
                size: size * self.scale,
                weight,
                color: crate::theme::ink(alpha),
                max_width: max_w.max(1.0),
            };
            let img = match wrap {
                Some(h) => self.comp.graphics.paragraph(text, &ts, h)?,
                None => self.comp.graphics.text(text, &ts)?,
            };
            self.texts.insert(key.clone(), (img.brush, img.width, img.height));
        }
        let (brush, w, h) = self.texts[&key].clone();
        if self.pool.quiet {
            return Ok((w, h));
        }
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        Ok((w, h))
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: impl Into<Fill>) -> Result<()> {
        self.pool.rect(&self.comp, (x, y, w, h), radius, fill.into())
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let w = self.width;
        let pad = PAD * s;
        let gap = GAP * s;
        self.hits.clear();
        self.slot_rects.clear();
        self.pool.begin();

        self.height = if self.central() {
            self.render_central()?
        } else {
            let mut y = pad - self.scroll;
            let inner = w - 2.0 * pad;
            if self.gallery {
                y = self.render_gallery(pad, y, inner)?;
            } else {
                y += self.page_bar(pad, y, inner)? + gap;
                if !self.data.layout.chosen && !self.editing {
                    y += self.profile_card(pad, y, inner)? + gap;
                }
                y = self.render_page(pad, y, inner)?;
                if self.editing {
                    y += self.add_card(pad, y, inner)? + gap;
                    let style = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
                    let (_, kh) =
                        self.text_box(tr(self.lang, Text::WidgetKeys), style, inner, Some(60.0 * s), pad, y)?;
                    y += kh + gap;
                }
            }
            y + self.scroll - gap + pad
        };
        let window_h = if self.window_h > 0.0 { self.window_h.min(self.height) } else { self.height };
        self.glass.set_bounds(0.0, 0.0, w, window_h)?;
        // Glass and window shape share the radius at this display's scale.
        self.glass.set_corner_radius(self.radius() * self.scale)?;
        self.pool.end()
    }

    /// The page's slots on the two-column grid; returns the y below them.
    fn render_page(&mut self, x: f32, mut y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let gap = GAP * s;
        let half = (inner - gap) / 2.0;
        let slots = self.data.layout.page().slots.clone();
        // Slots drawn, by their index in the page.
        let (shown, empty) = self.split_empty();
        let sizes: Vec<WidgetSize> = shown.iter().map(|&i| slots[i].drawn_size()).collect();
        for row in rows(&sizes) {
            match row {
                Row::Pair(a, b) => {
                    let ha = self.slot(shown[a], x, y, half, sizes[a])?;
                    let hb = match b {
                        Some(b) => self.slot(shown[b], x + half + gap, y, half, sizes[b])?,
                        None => 0.0,
                    };
                    y += ha.max(hb) + gap;
                }
                Row::Wide(i) => y += self.slot(shown[i], x, y, inner, sizes[i])? + gap,
            }
        }
        if !empty.is_empty() {
            y += self.empty_lines(&empty, x, y, inner)? + gap;
        }
        Ok(y)
    }

    /// One slot: its shown widget, the dots of a stack and, while editing,
    /// the buttons to remove and resize it. Returns its height.
    fn slot(&mut self, i: usize, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let Some(slot) = self.data.layout.page().slots.get(i).cloned() else { return Ok(0.0) };
        self.compact = slot.compact && compactable(slot.current());
        let drawn = self.draw_widget(slot.current(), x, y, w, size);
        self.compact = false;
        let h = drawn?;
        self.slot_rects.push((x, y, x + w, y + h, i));
        if slot.widgets.len() > 1 {
            // Dots under a stack: which one shows, the wheel turns them.
            let d = 5.0 * s;
            let n = slot.widgets.len() as f32;
            let dx = x + (w - n * d - (n - 1.0) * 4.0 * s) / 2.0;
            for k in 0..slot.widgets.len() {
                let alpha = if k == slot.shown.min(slot.widgets.len() - 1) { 230 } else { 70 };
                self.rect(dx + k as f32 * (d + 4.0 * s), y + h - 9.0 * s, d, d, d / 2.0, crate::theme::ink(alpha))?;
            }
        }
        if self.editing {
            let target = self.drop_at == Some(i) && self.drag.is_some_and(|d| d != i);
            let tint = if target { crate::theme::accent(90) } else { crate::theme::ink(18) };
            self.rect(x, y, w, h, CARD_RADIUS * s, tint)?;
            self.hits.push((x, y, x + w, y + h, Hit::Slot(i)));
            let d = 24.0 * s;
            // Remove, at the top left.
            self.rect(x + 6.0 * s, y + 6.0 * s, d, d, d / 2.0, argb(235, 220, 60, 60))?;
            let minus = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
            let (mw, mh) = self.measure("−", minus, d)?;
            self.text("−", minus, d, x + 6.0 * s + (d - mw) / 2.0, y + 6.0 * s + (d - mh) / 2.0)?;
            self.hits.push((x, y, x + d + 12.0 * s, y + d + 12.0 * s, Hit::Remove(i)));
            // Size, at the top right, when the widget has more than one.
            let central = self.central();
            if central || slot.current().sizes().len() > 1 {
                let label = if central {
                    self.columns_text(slot.drawn_span(self.columns()))
                } else {
                    tr(self.lang, size_text(size)).to_string()
                };
                let label = label.as_str();
                let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
                let (lw, lh) = self.measure(label, style, w)?;
                let bw = lw + 16.0 * s;
                let bx = x + w - bw - 6.0 * s;
                self.rect(bx, y + 6.0 * s, bw, d, d / 2.0, crate::theme::ink(60))?;
                self.text(label, style, bw, bx + 8.0 * s, y + 6.0 * s + (d - lh) / 2.0)?;
                self.hits.push((bx - 6.0 * s, y, x + w, y + d + 12.0 * s, Hit::Resize(i)));
            }
        }
        Ok(h)
    }

    /// Draws a widget at a size; returns its height.
    fn draw_widget(&mut self, kind: WidgetKind, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let small_h = TOP_H * s;
        self.title_icon = Some(kind.glyph());
        let roomy = w >= central::ROOMY * s;
        match kind {
            WidgetKind::Weather if roomy => self.weather_wide(x, y, w),
            WidgetKind::Weather => {
                self.weather_card(x, y, w, small_h)?;
                Ok(small_h)
            }
            WidgetKind::Focus if roomy => self.focus_wide(x, y, w),
            WidgetKind::Clocks if w >= 560.0 * s => self.clocks_wide(x, y, w),
            WidgetKind::Focus => {
                self.pomodoro_card(x, y, w, small_h)?;
                Ok(small_h)
            }
            WidgetKind::Calendar => self.calendar_card(x, y, w),
            WidgetKind::Clocks => self.clocks_card(x, y, w),
            WidgetKind::Devices => self.devices_card(x, y, w),
            WidgetKind::Photos => self.photo_card(x, y, w, size),
            WidgetKind::Tasks => self.tasks_card(x, y, w, size),
            WidgetKind::Note => self.note_card(x, y, w, size),
            WidgetKind::Board => self.board_card(x, y, w),
            WidgetKind::System => self.system_card(x, y, w, size),
            WidgetKind::Shortcuts => self.shortcuts_card(x, y, w),
            WidgetKind::Reminders => self.reminders_card(x, y, w, size),
            WidgetKind::Clipboard => self.clipboard_card(x, y, w, size),
            WidgetKind::Agenda => self.agenda_card(x, y, w, size),
            WidgetKind::Media => self.media_card(x, y, w, size),
        }
    }

    /// Page tabs at the left, the edit button at the right; returns its height.
    fn page_bar(&mut self, x: f32, y: f32, inner: f32) -> Result<f32> {
        let s = self.scale;
        let lang = self.lang;
        let h = 28.0 * s;
        // The edit button.
        let label = tr(lang, if self.editing { Text::Done } else { Text::Edit });
        let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let (lw, lh) = self.measure(label, style, inner)?;
        let bw = lw + 22.0 * s;
        let bx = x + inner - bw;
        let fill = if self.editing { crate::theme::active(235) } else { crate::theme::ink(26).into() };
        self.rect(bx, y, bw, h, h / 2.0, fill)?;
        let over = crate::theme::over_accent(self.editing);
        self.text(label, style, bw, bx + 11.0 * s, y + (h - lh) / 2.0)?;
        drop(over);
        self.hits.push((bx, y, bx + bw, y + h, Hit::Edit));
        let mut bx = bx;
        if self.editing {
            // Color and position, left of "Done".
            bx -= h + 6.0 * s;
            self.rect(bx, y, h, h, h / 2.0, crate::theme::ink(26))?;
            let gs = Style(ICON_FONT, 13.0, Weight::Regular, 235);
            let (gw, gh) = self.measure("\u{E790}", gs, h)?;
            self.text("\u{E790}", gs, h, bx + (h - gw) / 2.0, y + (h - gh) / 2.0)?;
            self.hits.push((bx, y, bx + h, y + h, Hit::Appearance));
        }
        // Tabs, when there is more than one page or while editing.
        let pages: Vec<(String, char)> =
            self.data.layout.pages.iter().map(|p| (p.title(lang).to_string(), p.glyph())).collect();
        if pages.len() < 2 && !self.editing {
            return Ok(h);
        }
        let mut tx = x;
        let room = bx - 8.0 * s;
        // When the names do not fit, only the open tab keeps its own.
        let mut total = if self.editing { h } else { 0.0 };
        for (name, _) in &pages {
            let bold = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            total += self.measure(name, bold, 140.0 * s)?.0 + 26.0 * s;
        }
        let names = total <= room - x;
        for (i, (name, glyph)) in pages.iter().enumerate() {
            let current = i == self.data.layout.current;
            let renaming = current && self.field == Field::PageName;
            let shown = match (renaming, names || current) {
                (true, _) => format!("{}{CARET}", self.input),
                (_, true) => name.clone(),
                _ => glyph.to_string(),
            };
            let style = match (current, names) {
                (true, _) => Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG),
                (_, true) => Style(TEXT_FONT, BODY, Weight::Regular, STRONG),
                _ => Style(ICON_FONT, 13.0, Weight::Regular, 215),
            };
            let (tw, th) = self.measure(&shown, style, 140.0 * s)?;
            let pw = tw + 20.0 * s;
            if tx + pw > room {
                break;
            }
            let color = if current { crate::theme::ink(46) } else { crate::theme::ink(16) };
            self.rect(tx, y, pw, h, h / 2.0, color)?;
            self.text(&shown, style, 140.0 * s, tx + 10.0 * s, y + (h - th) / 2.0)?;
            self.hits.push((tx, y, tx + pw, y + h, Hit::PageTab(i)));
            tx += pw + 6.0 * s;
        }
        if self.editing && tx + h <= room {
            self.rect(tx, y, h, h, h / 2.0, crate::theme::ink(26))?;
            let plus = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
            let (pw, ph) = self.measure("+", plus, h)?;
            self.text("+", plus, h, tx + (h - pw) / 2.0, y + (h - ph) / 2.0)?;
            self.hits.push((tx, y, tx + h, y + h, Hit::AddPage));
        }
        Ok(h)
    }

    /// First run: the ready-made profiles, or keeping the widgets as they are.
    fn profile_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let h = p + 20.0 * s + 8.0 * s + 28.0 * s + p;
        self.rect(x, y, w, h, CARD_RADIUS * s, crate::theme::accent(40))?;
        self.header(tr(lang, Text::PickProfile), x + p, y + p, w - 2.0 * p)?;
        let mut bx = x + p;
        let by = y + p + 28.0 * s;
        let bh = 26.0 * s;
        let labels = [Text::ProfileProductivity, Text::ProfileMinimal, Text::ProfileMedia, Text::KeepLayout];
        for (k, text) in labels.into_iter().enumerate() {
            let label = tr(lang, text);
            let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
            let (lw, lh) = self.measure(label, style, w)?;
            let bw = lw + 18.0 * s;
            if bx + bw > x + w - p {
                break;
            }
            let color = if k < 3 { crate::theme::ink(40) } else { crate::theme::ink(16) };
            self.rect(bx, by, bw, bh, bh / 2.0, color)?;
            self.text(label, style, bw, bx + 9.0 * s, by + (bh - lh) / 2.0)?;
            let hit = if k < 3 { Hit::Profile(k) } else { Hit::KeepLayout };
            self.hits.push((bx, by, bx + bw, by + bh, hit));
            bx += bw + 6.0 * s;
        }
        Ok(h)
    }

    /// Edit mode: the card that opens the gallery.
    fn add_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let h = 44.0 * s;
        self.rect(x, y, w, h, CARD_RADIUS * s, crate::theme::ink(22))?;
        let label = format!("+  {}", tr(self.lang, Text::AddWidget));
        let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let (lw, lh) = self.measure(&label, style, w)?;
        self.text(&label, style, w, x + (w - lw) / 2.0, y + (h - lh) / 2.0)?;
        self.hits.push((x, y, x + w, y + h, Hit::AddWidget));
        Ok(h)
    }

    fn header(&mut self, label: &str, x: f32, y: f32, max: f32) -> Result<f32> {
        if self.compact {
            return Ok(0.0);
        }
        let s = self.scale;
        let icon = if self.title_icon.is_some() { 22.0 * s } else { 0.0 };
        // While editing, the button that removes the widget takes its place.
        if let Some(glyph) = self.title_icon.filter(|_| !self.editing) {
            self.text(&glyph.to_string(), Style(ICON_FONT, 13.0, Weight::Regular, 215), icon, x, y + 3.0 * s)?;
        }
        let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let (_, h) = self.text(label, style, (max - icon).max(1.0), x + icon, y)?;
        Ok(h)
    }

    /// A short detail in a card's title line, ending at `right`; returns its
    /// width.
    fn hint(&mut self, text: &str, right: f32, y: f32, max: f32) -> Result<f32> {
        // While editing, the button that sizes the widget sits here.
        if text.is_empty() || self.compact || self.editing {
            return Ok(0.0);
        }
        let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
        let (w, _) = self.measure(text, style, max)?;
        self.text(text, style, max, right - w, y + 1.5 * self.scale)?;
        Ok(w)
    }

    /// A card's height: its own, or that of its row when taller.
    fn tall(&self, own: f32) -> f32 {
        own.max(self.min_h)
    }

    /// Space for a card's title: `full` logical pixels, or none when compact.
    fn head(&self, full: f32) -> f32 {
        if self.compact {
            0.0
        } else {
            full * self.scale
        }
    }

    /// A one-line input box; returns its height.
    fn field(&mut self, which: Field, placeholder: &str, x: f32, y: f32, w: f32, hit: Hit) -> Result<f32> {
        let s = self.scale;
        let h = FIELD_H * s;
        let focused = self.field == which;
        let bg = if focused { crate::theme::ink(40) } else { crate::theme::ink(20) };
        self.rect(x, y, w, h, SMALL_RADIUS * s, bg)?;
        if focused {
            // Accent underline marks the field being typed in.
            self.rect(x + 8.0 * s, y + h - 2.0 * s, w - 16.0 * s, 2.0 * s, 1.0 * s, accent())?;
        }
        let (text, alpha) = if self.input.is_empty() || !focused {
            (if focused { format!("{CARET}{placeholder}") } else { placeholder.to_string() }, 120)
        } else {
            (format!("{}{CARET}", self.input), 240)
        };
        let max = w - 20.0 * s;
        let style = Style(TEXT_FONT, BODY, Weight::Regular, alpha);
        let th = 17.0 * s;
        self.text(&text, style, max, x + 10.0 * s, y + (h - th) / 2.0 - 1.0 * s)?;
        self.hits.push((x, y, x + w, y + h, hit));
        Ok(h)
    }

    fn weather_card(&mut self, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let s = self.scale;
        let p = CARD_PAD * s;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        let lang = self.lang;
        if self.field == Field::City {
            self.header(WidgetKind::Weather.name(lang), x + p, y + p, max)?;
            let placeholder = tr(lang, Text::TypeCity);
            self.field(Field::City, placeholder, x + p - 4.0 * s, y + p + 26.0 * s, max + 8.0 * s, Hit::City)?;
            if let Some(err) = self.weather_error {
                self.text(
                    tr(lang, err),
                    Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT),
                    max,
                    x + p,
                    y + h - p - 16.0 * s,
                )?;
            }
            return Ok(());
        }
        self.hits.push((x, y, x + w, y + h, Hit::City));
        self.header(WidgetKind::Weather.name(lang), x + p, y + p, max)?;
        let top = y + p + 24.0 * s;
        let Some(place) = self.data.place.clone() else {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            self.text_box(tr(lang, Text::ChooseCity), style, max, Some(60.0 * s), x + p, top)?;
            return Ok(());
        };
        match self.weather.clone() {
            Some(wx) => {
                let (emoji, desc) = describe(wx.code, wx.is_day, lang);
                let (ew, _) =
                    self.text(emoji, Style(EMOJI_FONT, 20.0, Weight::Regular, 255), max, x + p, top + 3.0 * s)?;
                let big = Style(TEXT_FONT, DISPLAY, Weight::SemiBold, STRONG);
                let temp = format!("{:.0}°", wx.temperature);
                let (_, th) = self.text(&temp, big, max - ew, x + p + ew + 8.0 * s, top - 3.0 * s)?;
                let ty = top + th - 2.0 * s;
                let (_, dh) = self.text(desc, Style(TEXT_FONT, BODY, Weight::Regular, STRONG), max, x + p, ty)?;
                let range = format!("↑{:.0}°  ↓{:.0}°", wx.high, wx.low);
                self.text(&range, Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT), max, x + p, ty + dh)?;
            }
            None => {
                let msg = self.weather_error.map_or("…", |e| tr(lang, e));
                self.text(msg, Style(TEXT_FONT, BODY, Weight::Regular, SOFT), max, x + p, top)?;
            }
        }
        let city = place.name.split(',').next().unwrap_or(&place.name).trim().to_string();
        self.text(&city, Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT), max, x + p, y + h - p - 13.0 * s)?;
        Ok(())
    }

    /// This month (or the one picked with the arrows) with today marked;
    /// returns its height.
    fn calendar_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let (ty, tm, td, _, _) = sysinfo::local_now();
        let index = ty as i32 * 12 + (tm as i32 - 1) + self.month_offset;
        let (year, month) = (index.div_euclid(12), index.rem_euclid(12) as u32 + 1);
        let weeks = month_grid(year, month);
        let head = 26.0 * s;
        let lines = weeks.len() as f32 + 1.0;
        let fixed = p + head + p - 4.0 * s;
        // On a taller card the weeks spread out.
        let row = ((self.min_h - fixed) / lines).clamp(22.0 * s, 40.0 * s);
        let h = self.tall(fixed + row * lines);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let (name, initials) = calendar_names(month, self.lang);
        let mut letters = name.chars();
        let first: String = letters.next().into_iter().flat_map(char::to_uppercase).collect();
        let title = format!("{first}{} {year}", letters.as_str());
        self.header(&title, x + p, y + p, w - 2.0 * p - 52.0 * s)?;
        // Arrows to change month.
        let d = 22.0 * s;
        let arrows = if self.editing { &[][..] } else { &[('\u{E76B}', -1), ('\u{E76C}', 1)] };
        for (k, &(glyph, step)) in arrows.iter().enumerate() {
            let bx = x + w - p - d * (2 - k) as f32 - 4.0 * s * (1 - k) as f32;
            self.rect(bx, y + p - 2.0 * s, d, d, d / 2.0, crate::theme::ink(22))?;
            let style = Style(ICON_FONT, 9.5, Weight::Regular, 215);
            let (gw, gh) = self.measure(&glyph.to_string(), style, d)?;
            self.text(&glyph.to_string(), style, d, bx + (d - gw) / 2.0, y + p - 2.0 * s + (d - gh) / 2.0)?;
            self.hits.push((bx, y + p - 2.0 * s, bx + d, y + p - 2.0 * s + d, Hit::Month(step)));
        }
        let col = (w - 2.0 * p) / 7.0;
        let top = y + p + head;
        for (i, letter) in initials.iter().enumerate() {
            let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, FAINT);
            let (lw, _) = self.measure(letter, style, col)?;
            self.text(letter, style, col, x + p + col * (i as f32 + 0.5) - lw / 2.0, top)?;
        }
        let this_month = self.month_offset == 0;
        for (r, week) in weeks.iter().enumerate() {
            for (c, &day) in week.iter().enumerate() {
                if day == 0 {
                    continue;
                }
                let cx = x + p + col * (c as f32 + 0.5);
                let cy = top + row * (r as f32 + 1.0);
                let today = this_month && day == u32::from(td);
                if today {
                    let dd = 20.0 * s;
                    self.rect(cx - dd / 2.0, cy - 2.0 * s, dd, dd, dd / 2.0, crate::theme::active(235))?;
                }
                let _on = crate::theme::over_accent(today);
                let alpha = if c == 0 || c == 6 { SOFT } else { STRONG };
                let weight = if today { Weight::SemiBold } else { Weight::Regular };
                let style = Style(TEXT_FONT, 11.5, weight, if today { 255 } else { alpha });
                let label = day.to_string();
                let (dw, _) = self.measure(&label, style, col)?;
                self.text(&label, style, col, cx - dw / 2.0, cy)?;
            }
        }
        Ok(h)
    }

    /// Other cities' times; returns the height.
    fn clocks_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let clocks = self.data.clocks.clone();
        let typing = self.field == Field::Clock;
        let row = 24.0 * s;
        let error = if typing && self.clock_error.is_some() { 16.0 * s } else { 0.0 };
        let extra = if typing { FIELD_H * s + 8.0 * s + error } else { 0.0 };
        let rows = clocks.len().max(usize::from(!typing)) as f32;
        let h = self.tall(p + self.head(22.0) + rows * row + extra + p - 4.0 * s);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(WidgetKind::Clocks.name(self.lang), x + p, y + p, max - 30.0 * s)?;
        if clocks.len() < MAX_CLOCKS && !self.editing {
            let d = 22.0 * s;
            let bx = x + w - p - d;
            self.rect(bx, y + p - 2.0 * s, d, d, d / 2.0, crate::theme::ink(22))?;
            let style = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
            let (gw, gh) = self.measure("+", style, d)?;
            self.text("+", style, d, bx + (d - gw) / 2.0, y + p - 2.0 * s + (d - gh) / 2.0)?;
            self.hits.push((bx, y + p - 2.0 * s, bx + d, y + p - 2.0 * s + d, Hit::AddClock));
        }
        let mut ty = y + p + self.head(26.0);
        if typing {
            let placeholder = tr(lang, Text::AddClock);
            self.field(Field::Clock, placeholder, x + p - 4.0 * s, ty, max + 8.0 * s, Hit::AddClock)?;
            ty += FIELD_H * s + 8.0 * s;
            if let Some(err) = self.clock_error {
                let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
                let (_, eh) = self.text(tr(lang, err), style, max, x + p, ty - 6.0 * s)?;
                ty += eh;
            }
        } else if clocks.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            self.text(tr(lang, Text::AddClock), style, max, x + p, ty)?;
            self.hits.push((x, y, x + w, y + h, Hit::AddClock));
            return Ok(h);
        }
        let (utc, local) = sysinfo::utc_minutes_and_offset();
        for (i, c) in clocks.iter().enumerate() {
            let city = c.place.name.split(',').next().unwrap_or(&c.place.name).trim().to_string();
            let (hh, mm) = c.time(utc);
            let time = format!("{hh:02}:{mm:02}");
            let diff = c.difference(local);
            self.text(&city, Style(TEXT_FONT, BODY, Weight::Regular, STRONG), max * 0.55, x + p, ty)?;
            let big = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            let (tw, _) = self.measure(&time, big, max)?;
            let small = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
            let (dw, _) = self.measure(&diff, small, max)?;
            let right = x + w - p;
            self.text(&time, big, max, right - tw, ty - 1.0 * s)?;
            if !diff.is_empty() {
                self.text(&diff, small, max, right - tw - 10.0 * s - dw, ty + 1.0 * s)?;
            }
            self.hits.push((x, ty - 3.0 * s, x + w, ty + row - 3.0 * s, Hit::Clock(i)));
            ty += row;
        }
        Ok(h)
    }

    /// Bluetooth devices and their battery; returns the height.
    fn devices_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let devices = self.devices.clone();
        let row = 24.0 * s;
        let rows = devices.len().max(1) as f32;
        let h = self.tall(p + self.head(22.0) + rows * row + p - 4.0 * s);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(WidgetKind::Devices.name(self.lang), x + p, y + p, max)?;
        let mut ty = y + p + self.head(26.0);
        if devices.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            self.text(tr(self.lang, Text::NoDevices), style, max, x + p, ty)?;
            return Ok(h);
        }
        // Narrow (small) cards keep the bar short so names still fit.
        let bar_w = if w < 260.0 * s { 34.0 * s } else { 70.0 * s };
        for d in devices {
            let pct = format!("{}%", d.percent);
            let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            let (pw, _) = self.measure(&pct, style, max)?;
            let right = x + w - p;
            self.text(&pct, style, max, right - pw, ty)?;
            let bx = right - pw - 10.0 * s - bar_w;
            let by = ty + 6.0 * s;
            self.rect(bx, by, bar_w, 5.0 * s, 2.5 * s, crate::theme::ink(40))?;
            let fill = (bar_w * f32::from(d.percent) / 100.0).max(5.0 * s);
            let color = if d.percent <= 20 { argb(255, 232, 64, 64) } else { crate::theme::ink(230) };
            self.rect(bx, by, fill, 5.0 * s, 2.5 * s, color)?;
            let name_max = bx - (x + p) - 10.0 * s;
            self.text(&d.name, Style(TEXT_FONT, BODY, Weight::Regular, STRONG), name_max, x + p, ty)?;
            ty += row;
        }
        Ok(h)
    }

    /// Reads the device batteries on a short-lived thread.
    fn refresh_devices(&self) {
        if !self.data.layout.pages.iter().any(|p| p.contains(WidgetKind::Devices)) {
            return;
        }
        let target = self.hwnd.0 as isize;
        let spawned = std::thread::Builder::new().name("lunar-devices".into()).spawn(move || {
            let list = Box::into_raw(Box::new(shell_win::bluetooth::batteries()));
            let posted = unsafe {
                PostMessageW(Some(HWND(target as *mut _)), WM_WIDGETS_DEVICES, WPARAM(0), LPARAM(list as isize))
            };
            if posted.is_err() {
                // SAFETY: not queued, so still owned here.
                drop(unsafe { Box::from_raw(list) });
            }
        });
        if let Err(e) = spawned {
            log::warn!("devices thread: {e}");
        }
    }

    /// One picture from the chosen folder; returns the height.
    fn photo_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let head = self.head(26.0);
        let Some((_, brush, iw, ih)) = self.photo.clone().filter(|_| !self.data.photo_folder.is_empty()) else {
            let h = self.tall(p + head + 18.0 * s + p);
            self.rect(x, y, w, h, 14.0 * s, card_color())?;
            self.header(WidgetKind::Photos.name(lang), x + p, y + p, w - 2.0 * p)?;
            let msg = if self.data.photo_folder.is_empty() { Text::ChoosePhotoFolder } else { Text::NoPhotos };
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            self.text(tr(lang, msg), style, w - 2.0 * p, x + p, y + p + head)?;
            self.hits.push((x, y, x + w, y + h, Hit::Photo));
            return Ok(h);
        };
        // Small is about square; otherwise the picture's shape, up to 3:4
        // tall (medium) or as tall as wide (large).
        let max = w - 2.0 * p;
        let shape = max * ih / iw.max(1.0);
        let picture = match size {
            WidgetSize::Small => TOP_H * s - 2.0 * p - head,
            WidgetSize::Medium => shape.clamp(120.0 * s, max * 0.75),
            WidgetSize::Large => shape.clamp(160.0 * s, max),
        };
        // The wide panel should not need to scroll for a picture.
        let picture = if self.central() { picture.min(300.0 * s) } else { picture };
        let h = self.tall(p + head + picture + p);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let roomy = w >= central::ROOMY * s;
        self.header(WidgetKind::Photos.name(lang), x + p, y + p, if roomy { max / 2.0 } else { max })?;
        if roomy {
            let every = tr(lang, Text::EveryMinutes).replace("{}", &self.cfg.photo_minutes.to_string());
            self.hint(&every, x + w - p, y + p, max / 2.0)?;
        }
        self.hits.push((x, y, x + w, y + h, Hit::Photo));
        if self.pool.quiet {
            return Ok(h);
        }
        let sprite = self.pool.sprite(&self.comp)?;
        brush.SetStretch(windows::UI::Composition::CompositionStretch::UniformToFill)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: max, y: h - 2.0 * p - head })?;
        sprite.SetOffset(Vector3 { x: (x + p).round(), y: (y + p + head).round(), z: 0.0 })?;
        Ok(h)
    }

    /// Pictures in the photo folder, sorted by name.
    fn photo_files(&self) -> Vec<String> {
        const EXT: [&str; 7] = ["jpg", "jpeg", "png", "bmp", "gif", "webp", "heic"];
        let Ok(dir) = std::fs::read_dir(&self.data.photo_folder) else { return Vec::new() };
        let mut files: Vec<String> = dir
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXT.contains(&e.to_lowercase().as_str()))
            })
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        files.sort();
        files
    }

    /// Loads the picture at `photo_index` (wrapping around).
    fn load_photo(&mut self) {
        if !self.data.layout.pages.iter().any(|p| p.contains(WidgetKind::Photos)) || self.data.photo_folder.is_empty() {
            self.photo = None;
            return;
        }
        let files = self.photo_files();
        if files.is_empty() {
            self.photo = None;
            return;
        }
        self.photo_index %= files.len();
        let path = files[self.photo_index].clone();
        if self.photo.as_ref().is_some_and(|(p, ..)| *p == path) {
            return;
        }
        let px = (if self.central() { 620.0 } else { WIDTH } * self.scale).round() as i32;
        let loaded = shell_win::icons::thumbnail(&path, px).and_then(|img| {
            self.comp
                .graphics
                .image_brush(img.width, img.height, &img.bgra, img.width.max(img.height))
                .ok()
                .map(|b| (b, img.width as f32, img.height as f32))
        });
        self.photo = loaded.map(|(b, w, h)| (path, b, w, h));
    }

    fn schedule_photo(&self) {
        unsafe {
            if self.data.layout.pages.iter().any(|p| p.contains(WidgetKind::Photos))
                && !self.data.photo_folder.is_empty()
            {
                SetTimer(Some(self.hwnd), TIMER_PHOTO, self.cfg.photo_minutes.max(1) * 60_000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_PHOTO);
            }
        }
    }

    fn pick_photo_folder(&mut self) {
        if let Some(folder) = shell_win::dialogs::pick_folder(self.hwnd) {
            log::info!("widgets: photo folder chosen");
            self.data.photo_folder = folder;
            self.photo_index = 0;
            self.photo = None;
            self.save();
            self.load_photo();
            self.schedule_photo();
        }
    }

    /// Checks each world clock's offset again once a day.
    fn check_clocks(&mut self) {
        let today = sysinfo::today();
        for c in &self.data.clocks {
            if c.checked != today {
                weather::check_clock(self.hwnd, WM_WIDGETS_WEATHER, c.place.clone(), today.clone());
            }
        }
    }

    fn pomodoro_card(&mut self, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let now = self.now();
        let lang = self.lang;
        let focus = self.pomodoro.phase == Phase::Focus;
        let tint = if self.pomodoro.running() && focus {
            argb(46, 235, 87, 87)
        } else if self.pomodoro.running() {
            argb(40, 87, 200, 140)
        } else {
            card_color()
        };
        self.rect(x, y, w, h, CARD_RADIUS * s, tint)?;
        let max = w - 2.0 * p;
        let phase = phase_text(self.pomodoro.phase);
        self.header(tr(lang, phase), x + p, y + p, max * 0.7)?;
        let count = format!("{} {}", self.data.pomodoros_on(&sysinfo::today()), tr(lang, Text::Today));
        let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
        let (cw, _) = self.measure(&count, style, max)?;
        self.text(&count, style, max, x + w - p - cw, y + p)?;
        let time = clock(self.pomodoro.remaining(now));
        let (_, th) =
            self.text(&time, Style(TEXT_FONT, DISPLAY, Weight::SemiBold, STRONG), max, x + p, y + p + 18.0 * s)?;
        // Progress.
        let by = y + p + 22.0 * s + th;
        let bw = max;
        self.rect(x + p, by, bw, 4.0 * s, 2.0 * s, crate::theme::ink(40))?;
        let done = (self.pomodoro.progress(now).clamp(0.0, 1.0) * bw).max(4.0 * s);
        self.rect(x + p, by, done, 4.0 * s, 2.0 * s, crate::theme::ink(235))?;
        // Buttons.
        let d = 30.0 * s;
        let bt = y + h - p - d;
        let play = if self.pomodoro.running() { GLYPH_PAUSE } else { GLYPH_PLAY };
        let buttons = [
            (play, Hit::PomodoroToggle, true),
            (GLYPH_RESET, Hit::PomodoroReset, false),
            (GLYPH_SKIP, Hit::PomodoroSkip, false),
        ];
        for (i, (glyph, hit, primary)) in buttons.into_iter().enumerate() {
            let bx = x + p + i as f32 * (d + 8.0 * s);
            let color = if primary { crate::theme::ink(230) } else { crate::theme::ink(30) };
            self.rect(bx, bt, d, d, d / 2.0, color)?;
            let alpha = STRONG;
            let style = if primary {
                Style(ICON_FONT, 12.0, Weight::Regular, alpha)
            } else {
                Style(ICON_FONT, 12.0, Weight::Regular, 220)
            };
            let (gw, gh) = self.measure(&glyph.to_string(), style, d)?;
            if primary {
                // Dark glyph on the white button.
                self.text_dark(&glyph.to_string(), 12.0, bx + (d - gw) / 2.0, bt + (d - gh) / 2.0)?;
            } else {
                self.text(&glyph.to_string(), style, d, bx + (d - gw) / 2.0, bt + (d - gh) / 2.0)?;
            }
            self.hits.push((bx, bt, bx + d, bt + d, hit));
        }
        Ok(())
    }

    /// Size of a text run without drawing it.
    fn measure(&mut self, text: &str, style: Style, max_w: f32) -> Result<(f32, f32)> {
        let (w, h) = self.text(text, style, max_w, -10_000.0, -10_000.0)?;
        Ok((w, h))
    }

    fn text_dark(&mut self, text: &str, size: f32, x: f32, y: f32) -> Result<()> {
        let key = format!("dark|{size}|{text}");
        if !self.texts.contains_key(&key) {
            let ts = TextStyle {
                font: ICON_FONT,
                size: size * self.scale,
                weight: Weight::Regular,
                color: argb(230, 20, 22, 27),
                max_width: 64.0 * self.scale,
            };
            let img = self.comp.graphics.text(text, &ts)?;
            self.texts.insert(key.clone(), (img.brush, img.width, img.height));
        }
        let (brush, w, h) = self.texts[&key].clone();
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
    }

    fn tasks_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let limit = if size == WidgetSize::Large { MAX_TASKS * 2 } else { MAX_TASKS };
        let today = {
            let now = Self::now_civil();
            lunar_core::reminders::days_from_civil(now.0, now.1, now.2)
        };
        let rows = self.data.tasks.len().min(limit);
        let more = self.data.tasks.len().saturating_sub(limit);
        let own =
            p + self.head(28.0) + FIELD_H * s + rows as f32 * ROW_H * s + if more > 0 { 20.0 * s } else { 0.0 } + p;
        let h = self.tall(own);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(WidgetKind::Tasks.name(self.lang), x + p, y + p, max / 2.0)?;
        if self.data.tasks.iter().any(|t| t.done) && !self.compact && !self.editing {
            let style = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
            let label = tr(lang, Text::ClearDone);
            let (lw, lh) = self.measure(label, style, max / 2.0)?;
            let lx = x + w - p - lw;
            self.text(label, style, max / 2.0, lx, y + p + 2.0 * s)?;
            self.hits.push((lx - 4.0 * s, y + p, lx + lw + 4.0 * s, y + p + lh + 4.0 * s, Hit::ClearDone));
        } else if !self.data.tasks.is_empty() {
            let label = match self.data.tasks.len() {
                1 => tr(lang, Text::OneOpen).to_string(),
                n => tr(lang, Text::ManyOpen).replace("{}", &n.to_string()),
            };
            self.hint(&label, x + w - p, y + p, max / 2.0)?;
        }
        let mut ry = y + p + self.head(28.0);
        ry += self.field(Field::Task, tr(lang, Text::AddTask), x + p - 4.0 * s, ry, max + 8.0 * s, Hit::TaskField)?;
        let tasks: Vec<_> = self.data.tasks.iter().take(limit).cloned().collect();
        for t in tasks {
            let row = ROW_H * s;
            let glyph = if t.done { GLYPH_CHECKED } else { GLYPH_BOX };
            let alpha = if t.done { FAINT } else { STRONG };
            let gs = Style(ICON_FONT, 14.0, Weight::Regular, alpha);
            let (_, gh) =
                self.text(&glyph.to_string(), gs, 20.0 * s, x + p, ry + (row - 14.0 * s * 1.25) / 2.0 + 2.0 * s)?;
            let _ = gh;
            let mut text_x = x + p + 26.0 * s;
            let mut text_max = max - 28.0 * s;
            if t.starred && !t.done {
                let star = Style(ICON_FONT, 11.0, Weight::Regular, 255);
                self.text("\u{E735}", star, 16.0 * s, text_x, ry + (row - 14.0 * s) / 2.0 + 1.0 * s)?;
                text_x += 18.0 * s;
                text_max -= 18.0 * s;
            }
            if let (Some(due), false) = (t.due, t.done) {
                let late = due < today;
                let label = if late {
                    tr(lang, Text::Overdue).to_string()
                } else if due == today {
                    tr(lang, Text::Today).to_string()
                } else if due == today + 1 {
                    tr(lang, Text::Tomorrow).to_string()
                } else {
                    let (_, m, d) = lunar_core::reminders::civil_from_days(due);
                    format!("{d:02}/{m:02}")
                };
                let ds = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
                let (dw, dh) = self.measure(&label, ds, max / 3.0)?;
                let dx = x + w - p - dw - 12.0 * s;
                let dy = ry + (row - dh - 4.0 * s) / 2.0;
                let bg = if late { argb(200, 200, 50, 50) } else { crate::theme::ink(30) };
                self.rect(dx, dy, dw + 12.0 * s, dh + 4.0 * s, (dh + 4.0 * s) / 2.0, bg)?;
                self.text(&label, ds, max / 3.0, dx + 6.0 * s, dy + 2.0 * s)?;
                text_max -= dw + 18.0 * s;
            }
            let ts = Style(TEXT_FONT, BODY, Weight::Regular, alpha);
            self.text(&t.text, ts, text_max, text_x, ry + (row - 17.0 * s) / 2.0)?;
            self.hits.push((x, ry, x + w, ry + row, Hit::Task(t.id)));
            ry += row;
        }
        if more > 0 {
            self.text(
                &format!("+{more}"),
                Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT),
                max,
                x + p + 26.0 * s,
                ry + 2.0 * s,
            )?;
        }
        Ok(h)
    }

    fn note_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let max = w - 2.0 * p;
        let lang = self.lang;
        let focused = self.field == Field::Note;
        let body_max = match size {
            WidgetSize::Small => TOP_H * s - (p + self.head(28.0) + p),
            WidgetSize::Medium => 150.0 * s,
            WidgetSize::Large => 320.0 * s,
        };
        let body_min = if size == WidgetSize::Small { body_max } else { 36.0 * s };
        let note = bullets(self.data.current_note());
        let (text, alpha) = if note.is_empty() && !focused {
            (tr(lang, Text::NotePlaceholder).to_string(), 120)
        } else if focused {
            (format!("{note}{CARET}"), 235)
        } else {
            (note, 225)
        };
        let style = Style(TEXT_FONT, BODY, Weight::Regular, alpha);
        // Measure first (off-screen) to size the card.
        let (_, bh) = self.text_box(&text, style, max, Some(body_max), -10_000.0, -10_000.0)?;
        let body_h = bh.max(body_min);
        let h = self.tall(p + self.head(28.0) + body_h + p);
        let color = if focused { crate::theme::ink(26) } else { card_color() };
        self.rect(x, y, w, h, CARD_RADIUS * s, color)?;
        if focused {
            self.rect(x + p, y + h - 3.0 * s, w - 2.0 * p, 2.0 * s, 1.0 * s, accent())?;
        }
        self.header(WidgetKind::Note.name(self.lang), x + p, y + p, max)?;
        let by = y + p + self.head(28.0);
        self.text_box(&text, style, max, Some(body_max), x + p, by)?;
        self.hits.push((x, y, x + w, y + h, Hit::Note));
        // At the top right: "‹ 2/3 ›" between notes, and "+" for a new one.
        let count = if self.compact || self.editing { 0 } else { self.data.notes.len().max(1) };
        let gs = Style(ICON_FONT, 10.0, Weight::Regular, 200);
        let bw = 22.0 * s;
        let mut bx = x + w - p - bw;
        let top = y + p - 3.0 * s;
        if count > 0 && count < lunar_core::widgets::MAX_NOTES {
            self.text("\u{E710}", gs, bw, bx + 6.0 * s, top + 5.0 * s)?;
            self.hits.push((bx, top, bx + bw, top + bw, Hit::NoteAdd));
            bx -= bw;
        }
        if count > 1 {
            self.text("\u{E76C}", gs, bw, bx + 6.0 * s, top + 5.0 * s)?;
            self.hits.push((bx, top, bx + bw, top + bw, Hit::NoteNext));
            let label = format!("{}/{count}", self.data.note_index.min(count - 1) + 1);
            let ls = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            let (lw, _) = self.measure(&label, ls, 60.0 * s)?;
            bx -= lw + 4.0 * s;
            self.text(&label, ls, 60.0 * s, bx, top + 3.0 * s)?;
            bx -= bw;
            self.text("\u{E76B}", gs, bw, bx + 6.0 * s, top + 5.0 * s)?;
            self.hits.push((bx, top, bx + bw, top + bw, Hit::NotePrev));
        }
        Ok(h)
    }

    fn board_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let max = w - 2.0 * p;
        let lang = self.lang;
        let col_gap = 6.0 * s;
        let col_w = (max - 2.0 * col_gap) / 3.0;
        let card_h = 30.0 * s;
        let rows = Column::ALL.iter().map(|c| self.data.cards_in(*c).count().min(MAX_CARDS)).max().unwrap_or(0);
        let overflow = Column::ALL.iter().any(|c| self.data.cards_in(*c).count() > MAX_CARDS);
        let cols_h = 20.0 * s + rows as f32 * (card_h + 4.0 * s) + if overflow { 18.0 * s } else { 0.0 };
        let h = self.tall(p + self.head(28.0) + FIELD_H * s + 10.0 * s + cols_h + 18.0 * s + p);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Board.name(self.lang), x + p, y + p, max)?;
        let mut cy = y + p + self.head(28.0);
        cy += self.field(Field::Card, tr(lang, Text::AddCard), x + p - 4.0 * s, cy, max + 8.0 * s, Hit::CardField)?;
        cy += 10.0 * s;
        for (i, col) in Column::ALL.into_iter().enumerate() {
            let cx = x + p + i as f32 * (col_w + col_gap);
            let label = match col {
                Column::Todo => Text::ColTodo,
                Column::Doing => Text::ColDoing,
                Column::Done => Text::ColDone,
            };
            let total = self.data.cards_in(col).count();
            let head = format!("{} · {total}", tr(lang, label));
            self.text(&head, Style(TEXT_FONT, CAPTION, Weight::SemiBold, SOFT), col_w, cx, cy)?;
            let cards: Vec<_> = self.data.cards_in(col).take(MAX_CARDS).cloned().collect();
            let mut ry = cy + 20.0 * s;
            for c in cards {
                let color = match col {
                    Column::Todo => crate::theme::ink(26),
                    Column::Doing => crate::theme::accent(70),
                    Column::Done => argb(50, 87, 200, 140),
                };
                self.rect(cx, ry, col_w, card_h, SMALL_RADIUS * s, color)?;
                let alpha = if col == Column::Done { FAINT } else { STRONG };
                self.text(
                    &c.text,
                    Style(TEXT_FONT, CAPTION, Weight::Regular, alpha),
                    col_w - 14.0 * s,
                    cx + 7.0 * s,
                    ry + (card_h - 16.0 * s) / 2.0,
                )?;
                self.hits.push((cx, ry, cx + col_w, ry + card_h, Hit::Card(c.id)));
                ry += card_h + 4.0 * s;
            }
            if total > MAX_CARDS {
                self.text(
                    &format!("+{}", total - MAX_CARDS),
                    Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT),
                    col_w,
                    cx + 4.0 * s,
                    ry,
                )?;
            }
        }
        let hint_y = y + h - p - 14.0 * s;
        self.text(tr(lang, Text::BoardHint), Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT), max, x + p, hint_y)?;
        Ok(h)
    }

    // ------------------------------------------------------- new widgets

    /// Local date and time, as the reminders model reads it.
    fn now_civil() -> lunar_core::reminders::Now {
        let (y, mo, d, h, mi) = sysinfo::local_now();
        (i32::from(y), u32::from(mo), u32::from(d), u32::from(h), u32::from(mi))
    }

    /// Samples the system only while the System widget is on screen; the
    /// counters are released when it is not.
    fn system_timer(&mut self) {
        let want = self.visible && self.data.layout.page().contains(WidgetKind::System);
        if want == self.monitor.is_some() {
            return;
        }
        unsafe {
            if want {
                SetTimer(Some(self.hwnd), TIMER_SYSTEM, SYSTEM_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_SYSTEM);
            }
        }
        if want {
            let mut monitor = shell_win::sysmon::Monitor::new();
            // The first reading sets the baseline for rates.
            let _ = monitor.sample();
            self.monitor = Some(monitor);
        } else {
            self.monitor = None;
        }
    }

    fn sample_system(&mut self) {
        let Some(monitor) = self.monitor.as_mut() else { return };
        let sample = monitor.sample();
        if self.samples.len() >= SYSTEM_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        if self.visible {
            self.render();
        }
    }

    /// CPU, memory, GPU and disk with bars; the medium size adds the CPU
    /// history and network speed.
    fn system_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let last = self.samples.back().copied().unwrap_or_default();
        let row = 22.0 * s;
        let medium = size != WidgetSize::Small;
        let rows: Vec<(&str, Option<u32>)> = vec![
            ("CPU", Some(last.cpu)),
            ("RAM", Some(last.ram)),
            ("GPU", last.gpu),
            (tr(lang, Text::DiskLabel), Some(last.disk)),
        ];
        let spark_h = if medium { 40.0 * s + 8.0 * s } else { 0.0 };
        let net_h = if medium { 20.0 * s } else { 0.0 };
        let h =
            self.tall((p + self.head(26.0) + rows.len() as f32 * row + spark_h + net_h + p - 4.0 * s).max(TOP_H * s));
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::System.name(self.lang), x + p, y + p, max)?;
        let mut ry = y + p + self.head(26.0);
        let label_w = if w < 260.0 * s { 38.0 * s } else { 52.0 * s };
        let label = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
        let value = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
        for (name, pct) in rows {
            self.text(name, label, label_w, x + p, ry)?;
            let text = pct.map_or("—".to_string(), |v| format!("{v}%"));
            let (vw, _) = self.measure(&text, value, max)?;
            let right = x + w - p;
            self.text(&text, value, max, right - vw, ry)?;
            let bx = x + p + label_w;
            let bw = (right - 40.0 * s - bx).max(10.0 * s);
            let by = ry + 6.0 * s;
            self.rect(bx, by, bw, 5.0 * s, 2.5 * s, crate::theme::ink(40))?;
            if let Some(v) = pct {
                let fill = (bw * v.min(100) as f32 / 100.0).max(5.0 * s);
                let color = if v >= 90 { argb(255, 232, 64, 64) } else { accent() };
                self.rect(bx, by, fill, 5.0 * s, 2.5 * s, color)?;
            }
            ry += row;
        }
        if medium {
            // CPU over the last samples, as thin bars, oldest at the left.
            ry += 4.0 * s;
            let sh = 40.0 * s;
            self.rect(x + p, ry, max, sh, SMALL_RADIUS * s, crate::theme::ink(14))?;
            let n = SYSTEM_SAMPLES as f32;
            let bar = max / n;
            let start = SYSTEM_SAMPLES - self.samples.len();
            let cpus: Vec<u32> = self.samples.iter().map(|m| m.cpu).collect();
            for (k, cpu) in cpus.into_iter().enumerate() {
                let bh = (sh - 4.0 * s) * cpu.min(100) as f32 / 100.0;
                if bh >= 1.0 {
                    let bx = x + p + (start + k) as f32 * bar;
                    self.rect(bx + 0.5 * s, ry + sh - 2.0 * s - bh, (bar - 1.0 * s).max(1.0), bh, 0.0, accent())?;
                }
            }
            ry += sh + 8.0 * s;
            let net = format!("↓ {}   ↑ {}", rate(last.down), rate(last.up));
            self.text(&net, Style(TEXT_FONT, CAPTION, Weight::Regular, STRONG), max, x + p, ry)?;
        }
        Ok(h)
    }

    /// The icon of a shortcut, read once.
    fn shortcut_icon(&mut self, target: &str, px: u32) -> Option<CompositionSurfaceBrush> {
        if let Some(cached) = self.shortcut_icons.get(target) {
            return cached.clone();
        }
        let brush = if is_site(target) {
            None
        } else {
            shell_win::icons::for_path(target)
                .and_then(|icon| self.comp.graphics.image_brush(icon.width, icon.height, &icon.bgra, px).ok())
        };
        self.shortcut_icons.insert(target.to_string(), brush.clone());
        brush
    }

    /// Apps, folders and sites as a grid of icons.
    fn shortcuts_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let cell_w = 64.0 * s;
        let cell_h = 62.0 * s;
        let cols = ((max / cell_w).floor() as usize).max(1);
        let targets = self.data.shortcuts.clone();
        let with_add = targets.len() < lunar_core::widgets::MAX_SHORTCUTS;
        let cells = targets.len() + usize::from(with_add);
        let lines = cells.div_ceil(cols).max(1);
        let empty_h = if targets.is_empty() { 20.0 * s } else { 0.0 };
        let typing = self.field == Field::Site;
        let site_h = if typing { FIELD_H * s + 8.0 * s } else { 0.0 };
        let h =
            self.tall((p + self.head(26.0) + site_h + empty_h + lines as f32 * cell_h + p - 6.0 * s).max(TOP_H * s));
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Shortcuts.name(self.lang), x + p, y + p, max)?;
        let mut top = y + p + self.head(26.0);
        if typing {
            let placeholder = tr(lang, Text::SitePlaceholder);
            top += self.field(Field::Site, placeholder, x + p - 4.0 * s, top, max + 8.0 * s, Hit::AddShortcut)?;
            top += 8.0 * s;
        }
        if targets.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            self.text(tr(lang, Text::NoShortcuts), style, max, x + p, top)?;
            top += empty_h;
        }
        let cell_x = |k: usize| x + p + (k % cols) as f32 * (max / cols as f32);
        let cell_y = |k: usize| top + (k / cols) as f32 * cell_h;
        let icon = (32.0 * s).round();
        let slot_w = max / cols as f32;
        for (k, target) in targets.iter().enumerate() {
            let (cx, cy) = (cell_x(k), cell_y(k));
            let ix = cx + (slot_w - icon) / 2.0;
            match self.shortcut_icon(target, icon as u32) {
                Some(brush) => {
                    let sprite = self.pool.sprite(&self.comp)?;
                    sprite.SetBrush(&brush)?;
                    sprite.SetSize(Vector2 { x: icon, y: icon })?;
                    sprite.SetOffset(Vector3 { x: ix.round(), y: cy.round(), z: 0.0 })?;
                }
                None => {
                    self.rect(ix, cy, icon, icon, SMALL_RADIUS * s, crate::theme::ink(30))?;
                    let glyph = if is_site(target) { '\u{E774}' } else { '\u{E8B7}' };
                    let gs = Style(ICON_FONT, 16.0, Weight::Regular, 230);
                    let g = glyph.to_string();
                    let (gw, gh) = self.measure(&g, gs, icon)?;
                    self.text(&g, gs, icon, ix + (icon - gw) / 2.0, cy + (icon - gh) / 2.0)?;
                }
            }
            let name = shortcut_name(target);
            let ns = Style(TEXT_FONT, CAPTION, Weight::Regular, STRONG);
            let (nw, _) = self.measure(&name, ns, slot_w - 4.0 * s)?;
            self.text(&name, ns, slot_w - 4.0 * s, cx + (slot_w - nw) / 2.0, cy + icon + 4.0 * s)?;
            self.hits.push((cx, cy - 2.0 * s, cx + slot_w, cy + cell_h - 4.0 * s, Hit::Shortcut(k)));
        }
        if with_add {
            let k = targets.len();
            let (cx, cy) = (cell_x(k), cell_y(k));
            let ix = cx + (slot_w - icon) / 2.0;
            self.rect(ix, cy, icon, icon, icon / 2.0, crate::theme::ink(24))?;
            let plus = Style(TEXT_FONT, TITLE, Weight::Regular, STRONG);
            let (pw, ph) = self.measure("+", plus, icon)?;
            self.text("+", plus, icon, ix + (icon - pw) / 2.0, cy + (icon - ph) / 2.0 - 1.0 * s)?;
            self.hits.push((cx, cy - 2.0 * s, cx + slot_w, cy + cell_h - 4.0 * s, Hit::AddShortcut));
        }
        Ok(h)
    }

    fn shortcut_menu(&mut self) {
        let entries = self.widget_entries(WidgetKind::Shortcuts);
        if let Some(n) = self.menu_at_cursor(entries) {
            self.widget_command(WidgetKind::Shortcuts, n);
        }
    }

    /// Reminders typed in one line, and countdowns to a date.
    fn reminders_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let now = Self::now_civil();
        let limit = if size == WidgetSize::Large { 10 } else { 4 };
        let list: Vec<_> = self.data.reminders.iter().take(limit).cloned().collect();
        let hint = self.reminder_hint && self.field == Field::Reminder;
        let row = ROW_H * s;
        let body = if list.is_empty() { 22.0 * s } else { list.len() as f32 * row };
        let own = p + self.head(28.0) + FIELD_H * s + if hint { 20.0 * s } else { 0.0 } + 6.0 * s + body + p - 4.0 * s;
        let h = self.tall(own);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Reminders.name(self.lang), x + p, y + p, max)?;
        let mut ry = y + p + self.head(28.0);
        let placeholder = tr(lang, Text::ReminderPlaceholder);
        ry += self.field(Field::Reminder, placeholder, x + p - 4.0 * s, ry, max + 8.0 * s, Hit::ReminderField)?;
        if hint {
            let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            self.text(tr(lang, Text::ReminderHint), style, max, x + p, ry + 4.0 * s)?;
            ry += 20.0 * s;
        }
        ry += 6.0 * s;
        if list.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, FAINT);
            self.text(tr(lang, Text::NoReminders), style, max, x + p, ry)?;
            return Ok(h);
        }
        for r in list {
            let when = if r.all_day {
                match lunar_core::reminders::days_left(r.at, now) {
                    d if d <= 0 => tr(lang, Text::Today).to_string(),
                    1 => tr(lang, Text::OneDayLeft).to_string(),
                    d => tr(lang, Text::DaysLeft).replace("{}", &d.to_string()),
                }
            } else {
                lunar_core::reminders::when_text(r.at, false, now, tr(lang, Text::Tomorrow))
            };
            let alpha = if r.fired { FAINT } else { STRONG };
            let ws = Style(TEXT_FONT, CAPTION, Weight::SemiBold, if r.fired { FAINT } else { STRONG });
            let (ww, _) = self.measure(&when, ws, max / 2.0)?;
            self.text(&when, ws, max / 2.0, x + w - p - ww, ry + (row - 16.0 * s) / 2.0)?;
            let gs = Style(ICON_FONT, 12.0, Weight::Regular, alpha);
            let glyph = if r.all_day { '\u{E787}' } else { '\u{EA8F}' };
            self.text(&glyph.to_string(), gs, 18.0 * s, x + p, ry + (row - 15.0 * s) / 2.0 + 1.0 * s)?;
            let ts = Style(TEXT_FONT, BODY, Weight::Regular, alpha);
            self.text(&r.text, ts, max - ww - 34.0 * s, x + p + 22.0 * s, ry + (row - 17.0 * s) / 2.0)?;
            self.hits.push((x, ry, x + w, ry + row, Hit::Reminder(r.id)));
            ry += row;
        }
        Ok(h)
    }

    /// The newest copied texts; a click copies one again.
    fn clipboard_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        // Very wide cards show two columns.
        let cols = if w >= 560.0 * s { 2 } else { 1 };
        let limit = if size == WidgetSize::Small { 3 } else { 6 };
        let clips: Vec<String> = self.clips.iter().take(limit).cloned().collect();
        let row = 26.0 * s;
        let body = if clips.is_empty() { 22.0 * s } else { clips.len().div_ceil(cols) as f32 * row };
        let own = p + self.head(26.0) + body + p - 4.0 * s;
        let h = self.tall(if cols == 1 { own.max(TOP_H * s) } else { own });
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let title = if w >= central::ROOMY * s { max * 0.6 } else { max };
        self.header(WidgetKind::Clipboard.name(lang), x + p, y + p, title)?;
        let ry = y + p + self.head(26.0);
        if clips.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, FAINT);
            self.text(tr(lang, Text::NoClips), style, max, x + p, ry)?;
            return Ok(h);
        }
        if title < max {
            self.hint(tr(lang, Text::ClickToCopy), x + w - p, y + p, max * 0.4)?;
        }
        let gap = 16.0 * s;
        let col_w = (max - gap * (cols - 1) as f32) / cols as f32;
        for (i, clip) in clips.iter().enumerate() {
            let (cx, cy) = (x + p + (col_w + gap) * (i % cols) as f32, ry + row * (i / cols) as f32);
            let line: String =
                clip.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(120).collect();
            self.rect(
                cx - 4.0 * s,
                cy + 1.0 * s,
                col_w + 8.0 * s,
                row - 4.0 * s,
                SMALL_RADIUS * s,
                crate::theme::ink(14),
            )?;
            let mut text_max = col_w - 8.0 * s;
            if self.clip_copied == Some(i) {
                let cs = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
                let label = tr(lang, Text::Copied);
                let (cw, _) = self.measure(label, cs, col_w / 2.0)?;
                let at = cx + col_w - cw;
                self.text(label, cs, col_w / 2.0, at, cy + (row - 18.0 * s) / 2.0 + 1.0 * s)?;
                text_max -= cw + 8.0 * s;
            }
            let ts = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
            self.text(&line, ts, text_max, cx + 2.0 * s, cy + (row - 18.0 * s) / 2.0)?;
            self.hits.push((cx - 4.0 * s, cy, cx + col_w + 4.0 * s, cy + row, Hit::Clip(i)));
        }
        Ok(h)
    }

    /// What the dock's small widgets show: the weather now and the focus
    /// countdown while a session is under way.
    pub fn dock_live(&self) -> crate::dock::LiveTiles {
        let weather = self.weather.as_ref().map(|wx| {
            let (emoji, _) = lunar_core::widgets::describe(wx.code, wx.is_day, self.lang);
            (emoji.to_string(), format!("{:.0}°", wx.temperature))
        });
        let focus = (!self.pomodoro.untouched()).then(|| clock(self.pomodoro.remaining(self.now())));
        crate::dock::LiveTiles { weather, focus, clock: None }
    }

    /// Where the dock is now (screen coordinates).
    pub fn set_dock(&mut self, dock: windows::Win32::Foundation::RECT) {
        self.dock = (dock.right > dock.left && dock.bottom > dock.top).then_some(dock);
    }

    /// New media state from the island's reader.
    /// Whether Music widgets show in the panel; while editing they always
    /// do, so they can be moved or removed.
    pub fn set_media_here(&mut self, here: bool) {
        if here != self.media_here {
            self.media_here = here;
            if self.visible || self.on_desktop() {
                self.render();
            }
        }
    }

    pub fn set_media(&mut self, media: Option<shell_win::media::MediaInfo>) {
        self.media = media;
        if self.visible && self.data.layout.page().contains(WidgetKind::Media) {
            self.render();
        }
    }

    /// Presses in the Music widget, once.
    pub fn take_media_actions(&mut self) -> Vec<MediaAction> {
        std::mem::take(&mut self.media_actions)
    }

    /// Ticks the timeline once a second while it shows and plays.
    fn media_timer(&mut self) {
        let want = self.visible
            && self.media.as_ref().is_some_and(|m| m.playing && m.duration_ms > 0)
            && self.data.layout.page().contains(WidgetKind::Media);
        if want == self.media_ticking {
            return;
        }
        self.media_ticking = want;
        unsafe {
            if want {
                SetTimer(Some(self.hwnd), TIMER_MEDIA, 1000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_MEDIA);
            }
        }
    }

    /// The icon of the playing app and its name. For a browser, the site
    /// in its window title (YouTube, YouTube Music) names the source.
    fn media_source(
        &mut self,
        media: &shell_win::media::MediaInfo,
        px: u32,
    ) -> (Option<CompositionSurfaceBrush>, String) {
        if let Some((id, brush, name)) = &self.media_icon {
            if *id == media.app_id {
                return (brush.clone(), name.clone());
            }
        }
        let id = media.app_id.to_lowercase();
        let stem = id.strip_suffix(".exe").unwrap_or(&id).to_string();
        let window = windows_list::enumerate().into_iter().find(|w| {
            let exe = std::path::Path::new(&w.exe_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            !exe.is_empty() && exe != "applicationframehost" && (exe == stem || id.contains(&exe))
        });
        let pixels = window
            .as_ref()
            .and_then(|w| shell_win::icons::for_path(&w.exe_path))
            .or_else(|| shell_win::icons::for_shell_item(&format!("shell:AppsFolder\\{}", media.app_id), 64));
        let brush = pixels.and_then(|i| self.comp.graphics.image_brush(i.width, i.height, &i.bgra, px).ok());
        let mut name = media.app_name();
        if let Some(w) = &window {
            let title = w.title.to_lowercase();
            if title.contains("youtube music") {
                name = "YouTube Music".into();
            } else if title.contains("youtube") {
                name = "YouTube".into();
            }
        }
        self.media_icon = Some((media.app_id.clone(), brush.clone(), name.clone()));
        (brush, name)
    }

    /// What is playing: artwork, title, the app it comes from, a timeline
    /// to click and the controls.
    fn media_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let wide = size == WidgetSize::Medium;
        let head = self.head(26.0);
        let h = self.tall(head + if wide { 132.0 * s } else { TOP_H * s });
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Media.name(lang), x + p, y + p, max)?;
        let Some(media) = self.media.clone() else {
            let top = y + p + head;
            self.text(
                tr(lang, Text::NothingPlaying),
                Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG),
                max,
                x + p,
                top,
            )?;
            let hint = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
            self.text_box(tr(lang, Text::NothingPlayingHint), hint, max, Some(40.0 * s), x + p, top + 20.0 * s)?;
            return Ok(h);
        };
        // Artwork, square, cropped from wide video thumbnails.
        let art = if wide { (h - 2.0 * p - head).min(180.0 * s) } else { 52.0 * s };
        let key = media.artwork.as_ref().map_or(0, |a| a.key);
        if self.media_art.as_ref().is_none_or(|(k, _)| *k != key) {
            self.media_art = media.artwork.as_ref().and_then(|a| {
                let out_h = (180.0 * s) as u32;
                let out_w = out_h * a.size / a.height.max(1);
                let brush = self.comp.graphics.image_brush_sized(a.size, a.height, &a.bgra, out_w, out_h).ok()?;
                let _ = brush.SetStretch(windows::UI::Composition::CompositionStretch::UniformToFill);
                Some((key, brush))
            });
        }
        let (ax, ay) = (x + p, y + p + head);
        self.rect(ax, ay, art, art, SMALL_RADIUS * s, crate::theme::ink(30))?;
        match self.media_art.clone() {
            Some((_, brush)) => {
                let sprite = self.pool.sprite(&self.comp)?;
                sprite.SetBrush(&brush)?;
                sprite.SetSize(Vector2 { x: art, y: art })?;
                sprite.SetOffset(Vector3 { x: ax.round(), y: ay.round(), z: 0.0 })?;
            }
            None => {
                let gs = Style(ICON_FONT, 20.0, Weight::Regular, 200);
                let (gw, gh) = self.measure("\u{E8D6}", gs, art)?;
                self.text("\u{E8D6}", gs, art, ax + (art - gw) / 2.0, ay + (art - gh) / 2.0)?;
            }
        }
        // Title, artist and the source app beside the artwork.
        let tx = ax + art + 12.0 * s;
        let text_w = x + w - p - tx;
        let mut ty = ay;
        let (_, th) = self.text(&media.title, Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG), text_w, tx, ty)?;
        ty += th;
        if !media.artist.is_empty() {
            let (_, ah) = self.text(&media.artist, Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT), text_w, tx, ty)?;
            ty += ah;
        }
        let icon = (16.0 * s).round();
        let (brush, name) = self.media_source(&media, icon as u32);
        ty += 4.0 * s;
        let mut nx = tx;
        if let Some(b) = brush {
            let sprite = self.pool.sprite(&self.comp)?;
            sprite.SetBrush(&b)?;
            sprite.SetSize(Vector2 { x: icon, y: icon })?;
            sprite.SetOffset(Vector3 { x: tx.round(), y: ty.round(), z: 0.0 })?;
            nx += icon + 6.0 * s;
        }
        let ns = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
        let (nw, nh) = self.text(&name, ns, (x + w - p - nx).max(1.0), nx, ty + 1.0 * s)?;
        self.hits.push((tx, ty - 2.0 * s, nx + nw + 4.0 * s, ty + icon.max(nh) + 2.0 * s, Hit::MediaSource));

        // Timeline and controls: under the text (medium) or across the card
        // under the artwork (small).
        let (lx, lw) = if wide { (tx, text_w) } else { (x + p, max) };
        let btn = 28.0 * s;
        let controls_y = y + h - p - btn;
        let bar_y = controls_y - 12.0 * s;
        if media.duration_ms > 0 {
            let at = media.position_now() as f32 / media.duration_ms as f32;
            self.rect(lx, bar_y, lw, 4.0 * s, 2.0 * s, crate::theme::ink(40))?;
            self.rect(lx, bar_y, (lw * at).max(4.0 * s), 4.0 * s, 2.0 * s, crate::theme::ink(230))?;
            self.media_bar = (lx, lw);
            self.hits.push((lx, bar_y - 8.0 * s, lx + lw, bar_y + 12.0 * s, Hit::MediaSeek));
            if wide {
                let ts = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
                let left = clock(media.position_now());
                let right = clock(media.duration_ms);
                let (rw, _) = self.measure(&right, ts, lw)?;
                self.text(&left, ts, lw, lx, controls_y + 8.0 * s)?;
                self.text(&right, ts, lw, lx + lw - rw, controls_y + 8.0 * s)?;
            }
        }
        let play = if media.playing { GLYPH_PAUSE } else { GLYPH_PLAY };
        let buttons = [
            ('\u{E892}', Hit::MediaPrevious, media.can_previous),
            (play, Hit::MediaPlay, media.can_play_pause),
            ('\u{E893}', Hit::MediaNext, media.can_next),
        ];
        let total = 3.0 * btn + 16.0 * s;
        let mut bx = lx + (lw - total) / 2.0;
        for (glyph, hit, enabled) in buttons {
            let g = glyph.to_string();
            if hit == Hit::MediaPlay {
                self.rect(bx, controls_y, btn, btn, btn / 2.0, crate::theme::ink(230))?;
                self.text_dark(&g, 12.0, bx + 8.0 * s, controls_y + 7.0 * s)?;
            } else {
                let gs = Style(ICON_FONT, 12.0, Weight::Regular, if enabled { 230 } else { 90 });
                let (gw, gh) = self.measure(&g, gs, btn)?;
                self.text(&g, gs, btn, bx + (btn - gw) / 2.0, controls_y + (btn - gh) / 2.0)?;
            }
            if enabled {
                self.hits.push((bx, controls_y, bx + btn, controls_y + btn, hit));
            }
            bx += btn + 8.0 * s;
        }
        Ok(h)
    }

    /// The launcher's clipboard history changed.
    pub fn set_clips(&mut self, clips: Vec<String>) {
        if clips != self.clips {
            self.clips = clips;
            self.clip_copied = None;
            if self.visible && self.data.layout.page().contains(WidgetKind::Clipboard) {
                self.render();
            }
        }
    }

    /// Every 30 seconds: reminders that came due, and once a day the
    /// tasks past their day.
    fn check_reminders(&mut self) {
        let now = Self::now_civil();
        let due = self.data.due_reminders(lunar_core::reminders::minutes(now));
        let lang = self.lang;
        if !due.is_empty() {
            self.save();
        }
        for r in &due {
            let when = lunar_core::reminders::when_text(r.at, r.all_day, now, tr(lang, Text::Tomorrow));
            let body = if r.all_day { tr(lang, Text::Today).to_string() } else { when };
            self.notice_from(tr(lang, Text::RemindersWidget), r.text.clone(), body, None);
        }
        let today = lunar_core::reminders::days_from_civil(now.0, now.1, now.2);
        if self.overdue_told != today && now.3 >= 9 {
            self.overdue_told = today;
            let n = self.data.overdue(today).count();
            if n > 0 {
                let body = tr(lang, Text::OverdueBody).replace("{}", &n.to_string());
                self.notice_from(tr(lang, Text::Tasks), tr(lang, Text::OverdueTitle).to_string(), body, None);
            }
        }
        if !due.is_empty() && self.visible {
            self.render();
        }
    }

    /// Downloads the calendar when the Agenda widget is on a page.
    fn refresh_agenda(&mut self) {
        let wanted = self.data.layout.pages.iter().any(|p| p.contains(WidgetKind::Agenda));
        if wanted && !self.agenda_busy && !self.data.calendar_url.is_empty() {
            self.agenda_busy = true;
            weather::fetch_calendar(self.hwnd, WM_WIDGETS_WEATHER, self.data.calendar_url.clone());
        }
    }

    /// The next events of the calendar linked by its secret address.
    fn agenda_card(&mut self, x: f32, y: f32, w: f32, size: WidgetSize) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let max = w - 2.0 * p;
        let typing = self.field == Field::CalendarUrl || self.data.calendar_url.is_empty();
        if typing {
            let hint = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            let (_, hh) = self.text_box(tr(lang, Text::AgendaHint), hint, max, Some(80.0 * s), -10_000.0, -10_000.0)?;
            let err_h = if self.agenda_error.is_some() { 18.0 * s } else { 0.0 };
            let h = self.tall(p + self.head(26.0) + FIELD_H * s + 8.0 * s + hh + err_h + p);
            self.rect(x, y, w, h, 14.0 * s, card_color())?;
            self.header(WidgetKind::Agenda.name(self.lang), x + p, y + p, max)?;
            let mut ty = y + p + self.head(26.0);
            let placeholder = tr(lang, Text::AgendaPlaceholder);
            ty += self.field(Field::CalendarUrl, placeholder, x + p - 4.0 * s, ty, max + 8.0 * s, Hit::AgendaField)?;
            ty += 8.0 * s;
            if let Some(err) = self.agenda_error {
                let style = Style(TEXT_FONT, CAPTION, Weight::Regular, STRONG);
                self.text(tr(lang, err), style, max, x + p, ty)?;
                ty += err_h;
            }
            self.text_box(tr(lang, Text::AgendaHint), hint, max, Some(80.0 * s), x + p, ty)?;
            return Ok(h);
        }
        let limit = if size == WidgetSize::Large { 12 } else { 5 };
        let events: Vec<_> = self.events.iter().take(limit).cloned().collect();
        let row = ROW_H * s;
        let body = if events.is_empty() { 22.0 * s } else { events.len() as f32 * row };
        let err_h = if self.agenda_error.is_some() { 18.0 * s } else { 0.0 };
        let h = self.tall((p + self.head(26.0) + err_h + body + p - 4.0 * s).max(TOP_H * s));
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(WidgetKind::Agenda.name(self.lang), x + p, y + p, max)?;
        let mut ry = y + p + self.head(26.0);
        if let Some(err) = self.agenda_error {
            let style = Style(TEXT_FONT, CAPTION, Weight::Regular, SOFT);
            self.text(tr(lang, err), style, max, x + p, ry)?;
            ry += err_h;
        }
        if events.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, FAINT);
            let text = if self.agenda_at.is_some() { Text::AgendaEmpty } else { Text::Loading };
            self.text(tr(lang, text), style, max, x + p, ry)?;
            return Ok(h);
        }
        let now = Self::now_civil();
        let today = lunar_core::reminders::days_from_civil(now.0, now.1, now.2);
        let when_w = if w < 260.0 * s { 64.0 * s } else { 104.0 * s };
        for e in events {
            let day = e.start.div_euclid(1440);
            let date = if day <= today {
                if day < today || w < 260.0 * s {
                    String::new()
                } else {
                    format!("{} ", tr(lang, Text::Today))
                }
            } else if day == today + 1 {
                format!("{} ", tr(lang, Text::Tomorrow))
            } else {
                let (_, m, d) = lunar_core::reminders::civil_from_days(day);
                format!("{d:02}/{m:02} ")
            };
            let time = if e.all_day {
                tr(lang, Text::AllDay).to_string()
            } else {
                let at = e.start.rem_euclid(1440);
                format!("{:02}:{:02}", at / 60, at % 60)
            };
            let when = format!("{date}{time}");
            let running = e.start <= lunar_core::reminders::minutes(now) && e.end > lunar_core::reminders::minutes(now);
            let ws = Style(TEXT_FONT, CAPTION, Weight::SemiBold, if running { STRONG } else { SOFT });
            self.text(&when, ws, when_w - 6.0 * s, x + p, ry + (row - 16.0 * s) / 2.0)?;
            if running {
                self.rect(x + p - 8.0 * s, ry + 6.0 * s, 3.0 * s, row - 12.0 * s, 1.5 * s, accent())?;
            }
            let ts = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
            self.text(&e.title, ts, max - when_w, x + p + when_w, ry + (row - 17.0 * s) / 2.0)?;
            ry += row;
        }
        Ok(h)
    }

    /// Right click on a task: importance and delete.
    fn task_menu(&mut self, id: u64) {
        use crate::menu::Entry;
        let lang = self.lang;
        let Some(task) = self.data.tasks.iter().find(|t| t.id == id).cloned() else { return };
        let (glyph, label) = if task.starred { ('\u{E8D9}', Text::UnstarTask) } else { ('\u{E734}', Text::StarTask) };
        let entries =
            vec![Entry::item(1, glyph, tr(lang, label)), Entry::danger(2, '\u{E74D}', tr(lang, Text::DeleteTask))];
        match self.menu_at_cursor(entries) {
            Some(1) => self.data.star_task(id),
            Some(2) => self.data.remove_task(id),
            _ => return,
        }
        self.save();
    }

    // ------------------------------------------------------------- plumbing

    pub fn on_display_change(&mut self) {
        self.texts.clear();
        if self.visible {
            self.place();
            self.render();
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_CHAR => self.on_char(wparam.0 as u16),
            WM_KEYDOWN => {
                if !self.on_key(wparam.0 as u16) {
                    return None;
                }
            }
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 && self.visible && (!self.on_desktop() || self.desktop_front) {
                    self.hide();
                }
                return None;
            }
            WM_LBUTTONDOWN if self.on_desktop() && !self.desktop_front => {
                // A click on the desktop widgets brings them forward, so
                // typing in a field works.
                self.desktop_front = true;
                self.shown_at = Instant::now();
                self.had_focus = false;
                windows_list::force_foreground(self.hwnd);
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_FOCUS, FOCUS_POLL_MS, None);
                }
                return None;
            }
            WM_LBUTTONDOWN
                if self.on_desktop() && !self.editing && {
                    let (x, y) = point();
                    self.hit(x, y).is_none() && self.slot_at(x, y).is_none()
                } =>
            {
                self.move_window();
                return Some(LRESULT(0));
            }
            WM_LBUTTONDOWN if self.editing => {
                let (x, y) = point();
                if let Some(Hit::Slot(i)) = self.hit(x, y) {
                    self.drag = Some(i);
                    self.drop_at = Some(i);
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd);
                    }
                }
            }
            WM_MOUSEMOVE if self.drag.is_some() => {
                let (x, y) = point();
                let at = self.slot_at(x, y);
                if at != self.drop_at {
                    self.drop_at = at;
                    self.render();
                }
            }
            WM_LBUTTONUP if self.drag.is_some() => {
                unsafe {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                }
                let (x, y) = point();
                let from = self.drag.take().unwrap_or(0);
                self.drop_at = None;
                match self.slot_at(x, y) {
                    // Dropped on another slot: it takes that place.
                    Some(to) if to != from => {
                        let to = if to > from { to + 1 } else { to };
                        self.data.layout.move_slot(from, to);
                        self.save();
                        self.render();
                    }
                    _ => self.on_click(x, y, false),
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y, false);
            }
            WM_RBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y, true);
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                crate::motion::finish(self.hwnd);
            }
            WM_TIMER if wparam.0 == TIMER_REMIND => self.check_reminders(),
            WM_TIMER if wparam.0 == TIMER_SYSTEM => self.sample_system(),
            WM_TIMER if wparam.0 == TIMER_MEDIA => self.render(),
            // Dragged on the desktop: the edges of the work area (the screen
            // less the top bar and the dock) pull the widgets in.
            WM_MOVING if self.on_desktop() => {
                // SAFETY: WM_MOVING carries the proposed window RECT.
                let r = unsafe { &mut *(lparam.0 as *mut windows::Win32::Foundation::RECT) };
                let (x, y) = snap(
                    (r.left, r.top, r.right - r.left, r.bottom - r.top),
                    Self::work_area(),
                    (SNAP * self.scale) as i32,
                    (8.0 * self.scale) as i32,
                );
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                *r = windows::Win32::Foundation::RECT { left: x, top: y, right: x + w, bottom: y + h };
                return Some(LRESULT(1));
            }
            WM_TIMER if wparam.0 == TIMER_POMODORO => self.on_pomodoro_tick(),
            WM_TIMER if wparam.0 == TIMER_WEATHER => {
                self.refresh_weather();
                self.refresh_agenda();
                self.check_clocks();
            }
            WM_TIMER if wparam.0 == TIMER_DEVICES => {
                if self.visible {
                    self.refresh_devices();
                } else {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_DEVICES);
                    }
                }
            }
            WM_WIDGETS_DEVICES => {
                // SAFETY: posted by the devices thread with a leaked box.
                let list = *unsafe { Box::from_raw(lparam.0 as *mut Vec<shell_win::bluetooth::DeviceBattery>) };
                if list != self.devices {
                    self.devices = list;
                    if self.visible {
                        self.render();
                    }
                }
            }
            WM_TIMER if wparam.0 == TIMER_PHOTO => {
                self.photo_index += 1;
                self.load_photo();
                if self.visible {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_MINUTE => {
                self.minute_timer();
                if self.visible {
                    self.render();
                }
            }
            WM_MOUSEWHEEL if self.stack_under(lparam).is_some() => {
                // Over a stack, the wheel turns its widgets.
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                if let Some(i) = self.stack_under(lparam) {
                    if let Some(slot) = self.data.layout.page_mut().slots.get_mut(i) {
                        slot.cycle(if delta < 0 { 1 } else { -1 });
                    }
                    self.save();
                    self.render();
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                let room = (self.height - self.window_h).max(0.0);
                if room > 0.0 {
                    self.scroll = (self.scroll - f32::from(delta) / 120.0 * 48.0 * self.scale).clamp(0.0, room);
                    self.render();
                }
            }
            WM_WIDGETS_WEATHER => {
                // SAFETY: posted by the weather thread with a leaked box.
                let reply = *unsafe { Box::from_raw(lparam.0 as *mut Reply) };
                self.on_weather(reply);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// Before pages existed, switches in the settings chose the widgets: the
/// first layout keeps the same ones, in the same order.
fn layout_from(cfg: &WidgetsConfig) -> Layout {
    use lunar_core::widget_layout::{Page, Slot};
    let mut slots = vec![Slot::new(WidgetKind::Weather), Slot::new(WidgetKind::Focus)];
    let mut add = |on: bool, kind: WidgetKind| {
        if on {
            slots.push(Slot::new(kind));
        }
    };
    add(cfg.calendar, WidgetKind::Calendar);
    add(cfg.world_clocks, WidgetKind::Clocks);
    add(cfg.device_batteries, WidgetKind::Devices);
    add(cfg.photos, WidgetKind::Photos);
    add(true, WidgetKind::Tasks);
    add(true, WidgetKind::Note);
    add(true, WidgetKind::Board);
    Layout {
        pages: vec![Page { name: String::new(), kind: Some(PageKind::Today), slots }],
        current: 0,
        chosen: false,
        welcomed: false,
    }
}

fn size_text(size: WidgetSize) -> Text {
    match size {
        WidgetSize::Small => Text::SizeSmall,
        WidgetSize::Medium => Text::SizeMedium,
        WidgetSize::Large => Text::SizeLarge,
    }
}

/// A shortcut that opens a web address.
fn is_site(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

/// The label under a shortcut: a site's host, or a file's name without
/// its extension.
fn shortcut_name(target: &str) -> String {
    if is_site(target) {
        let host = target.split("://").nth(1).unwrap_or(target).split('/').next().unwrap_or(target);
        return host.trim_start_matches("www.").to_string();
    }
    let name = target.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(target);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() <= 4 => stem.to_string(),
        _ if name.is_empty() => target.to_string(),
        _ => name.to_string(),
    }
}

/// Bytes per second as "820 KB/s" or "1,2 MB/s".
fn rate(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    if kb < 1000.0 {
        format!("{kb:.0} KB/s")
    } else {
        format!("{:.1} MB/s", kb / 1024.0)
    }
}

/// A note as shown: lines starting with "- " or "* " become bullets.
fn bullets(note: &str) -> String {
    note.split('\n')
        .map(|line| match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(rest) => format!("• {rest}"),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `x` moved so a `w` wide panel does not cover a dock standing on a side
/// of the screen (taller than wide): it opens just past the dock.
fn beside_dock(x: i32, w: i32, dock: windows::Win32::Foundation::RECT, margin: i32) -> i32 {
    let side_dock = dock.bottom - dock.top > dock.right - dock.left;
    let overlaps = x < dock.right && x + w > dock.left;
    if !side_dock || !overlaps {
        return x;
    }
    // Left half of the panel over the dock: to its right; else to its left.
    if dock.left + (dock.right - dock.left) / 2 <= x + w / 2 {
        dock.right + margin
    } else {
        dock.left - margin - w
    }
}

/// Where a window at `(x, y, w, h)` lands when an edge of `work` is within
/// `reach` pixels: it keeps `gap` pixels from that edge.
fn snap(
    (x, y, w, h): (i32, i32, i32, i32),
    work: windows::Win32::Foundation::RECT,
    reach: i32,
    gap: i32,
) -> (i32, i32) {
    let pull = |pos: i32, size: i32, low: i32, high: i32| {
        if (pos - (low + gap)).abs() <= reach {
            low + gap
        } else if (pos + size - (high - gap)).abs() <= reach {
            high - gap - size
        } else {
            pos
        }
    };
    (pull(x, w, work.left, work.right), pull(y, h, work.top, work.bottom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn panel_opens_beside_a_side_dock() {
        let left_dock = RECT { left: 8, top: 240, right: 72, bottom: 520 };
        assert_eq!(beside_dock(10, 400, left_dock, 10), 82);
        let right_dock = RECT { left: 1294, top: 240, right: 1358, bottom: 520 };
        assert_eq!(beside_dock(956, 400, right_dock, 10), 884);
        // A bottom dock is wide: the panel stays.
        let bottom = RECT { left: 380, top: 700, right: 980, bottom: 760 };
        assert_eq!(beside_dock(10, 400, bottom, 10), 10);
    }

    #[test]
    fn widgets_snap_to_near_edges_only() {
        let work = RECT { left: 0, top: 38, right: 1366, bottom: 700 };
        // Near the right and top edges: pulled in, 8 px from each.
        assert_eq!(snap((950, 50, 400, 300), work, 18, 8), (958, 46));
        // Near the left and bottom edges.
        assert_eq!(snap((-5, 390, 400, 300), work, 18, 8), (8, 392));
        // In the middle: left where it is.
        assert_eq!(snap((500, 200, 400, 300), work, 18, 8), (500, 200));
    }
}
