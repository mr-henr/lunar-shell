//! Widgets panel: drops down from the left of the top bar (or opens with
//! Win+W) with the weather, a pomodoro timer, a task list, a quick note and
//! a small kanban board. Everything typed is saved to `widgets.toml`.
//!
//! The panel keeps a pool of visuals and reuses them on every render, so it
//! can redraw the whole content cheaply (the pomodoro clock ticks once per
//! second while the panel is open).

use lunar_core::config::{self, WidgetsConfig};
use lunar_core::i18n::{tr, Lang, Text};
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
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, KillTimer, PostMessageW, SetTimer, SetWindowPos, ShowWindow, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    WM_ACTIVATEAPP, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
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

    fn rect(
        &mut self,
        comp: &Composition,
        (x, y, w, h): (f32, f32, f32, f32),
        radius: f32,
        color: Color,
    ) -> Result<()> {
        if self.used_rects == self.rects.len() {
            self.rects.push(Rounded::new(&comp.compositor, &self.rect_layer)?);
        }
        let r = &self.rects[self.used_rects];
        self.used_rects += 1;
        r.set_color(&comp.compositor, color)?;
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
        let style = GlassStyle { corner_radius: 18.0, tint: argb(170, 20, 22, 27), edge_light: 0.3 };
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
        };
        widgets.refresh_weather();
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
        } else if self.visible && !self.desktop_front && self.cfg.on_desktop != self.was_on_desktop {
            self.hide_now();
        }
        self.was_on_desktop = self.cfg.on_desktop;
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn apply_config(&mut self, cfg: WidgetsConfig, lang: Lang) {
        let units = cfg.fahrenheit != self.cfg.fahrenheit;
        if times(&cfg) != self.pomodoro.times && !self.pomodoro.running() {
            self.pomodoro = Pomodoro::new(times(&cfg));
        }
        self.cfg = cfg;
        self.lang = lang;
        self.texts.clear();
        if units {
            self.weather = None;
            self.refresh_weather();
        }
        self.schedule_weather();
        self.schedule_photo();
        if self.visible {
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

    pub fn show(&mut self) {
        let stale = self.weather_at.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if stale {
            self.refresh_weather();
        }
        self.field = Field::None;
        self.input.clear();
        self.month_offset = 0;
        self.scroll = 0.0;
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
        if self.field == Field::Note {
            self.save();
        }
        self.field = Field::None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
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
        self.width = (WIDTH * self.scale).round();
    }

    /// Sizes and positions the window to the content height from the last
    /// render, at the top left of the work area.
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
        let x = if desktop { work.right - margin - w } else { work.left + margin };
        let (after, flags) = match (desktop, self.desktop_front) {
            (false, _) => (Some(HWND_TOPMOST), SWP_NOACTIVATE),
            (true, false) => (Some(HWND_BOTTOM), SWP_NOACTIVATE),
            (true, true) => (Some(HWND_NOTOPMOST), SWP_NOACTIVATE | SWP_NOZORDER),
        };
        unsafe {
            let r = (36.0 * s) as i32;
            let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
            SetWindowRgn(self.hwnd, Some(rgn), true);
            if desktop && !self.desktop_front {
                // Leave the topmost band first; HWND_BOTTOM alone keeps it.
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
            let _ = SetWindowPos(self.hwnd, after, x, work.top + (8.0 * s) as i32, w, h, flags);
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
            if self.cfg.world_clocks && !self.data.clocks.is_empty() && self.visible {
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
        self.next_notice = self.next_notice.wrapping_sub(1);
        self.notices.push(Toast {
            id: self.next_notice,
            app_name: "Pomodoro".into(),
            app_id: String::new(),
            title,
            body,
            icon: Some(tomato()),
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
            if field != Field::City {
                self.weather_error = self.weather_error.filter(|e| *e != Text::CityNotFound);
            }
        }
        self.field = field;
    }

    fn push_text(&mut self, text: &str) {
        match self.field {
            Field::Note => {
                let mut note = self.data.note.clone();
                note.push_str(text);
                self.data.set_note(&note);
            }
            Field::None => {}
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
                    let mut note = self.data.note.clone();
                    note.pop();
                    self.data.set_note(&note);
                }
                _ => {
                    self.input.pop();
                }
            },
            13 => self.commit(),
            // Ctrl+Enter arrives as a line feed: leave the note.
            10 if self.field == Field::Note => self.focus(Field::None),
            9 => {
                let next = match self.field {
                    Field::None | Field::City | Field::Clock => Field::Task,
                    Field::Task => Field::Note,
                    Field::Note => Field::Card,
                    Field::Card => Field::Task,
                };
                self.focus(next);
            }
            22 => {
                if let Some(t) = clipboard::get_text(self.hwnd) {
                    if self.field == Field::None {
                        self.focus(Field::Task);
                    }
                    let t =
                        if self.field == Field::Note { t.replace("\r\n", "\n") } else { t.replace(['\r', '\n'], " ") };
                    self.push_text(&t);
                }
            }
            u if u < 32 || u == 127 => return,
            _ => {
                if self.field == Field::None {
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
                if self.data.add_task(&self.input).is_some() {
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
            Field::Note => self.push_text("\n"),
            Field::None => {}
        }
    }

    fn on_key(&mut self, vk: u16) -> bool {
        if vk == VK_ESCAPE.0 {
            if self.field == Field::None {
                self.hide();
            } else {
                self.focus(Field::None);
                self.render();
            }
            return true;
        }
        // Everything else arrives as WM_CHAR.
        false
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(x0, y0, x1, y1, _)| x >= *x0 && x <= *x1 && y >= *y0 && y <= *y1).map(|h| h.4)
    }

    fn on_click(&mut self, x: f32, y: f32, right: bool) {
        let now = self.now();
        let hit = self.hit(x, y);
        match (hit, right) {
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
            (Some(Hit::Task(id)), true) => {
                self.data.remove_task(id);
                self.save();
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

    // -------------------------------------------------------------- render

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("widgets: {e}");
        }
        if self.visible || self.height > 0.0 {
            self.fit_window();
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
        let key = format!("{font}|{size}|{}|{alpha}|{max_w}|{wrap:?}|{text}", weight as u8);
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
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        Ok((w, h))
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) -> Result<()> {
        self.pool.rect(&self.comp, (x, y, w, h), radius, color)
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let w = self.width;
        let pad = PAD * s;
        let gap = GAP * s;
        self.hits.clear();
        self.pool.begin();

        let mut y = pad - self.scroll;
        let inner = w - 2.0 * pad;
        let half = (inner - gap) / 2.0;
        let top_h = TOP_H * s;
        self.weather_card(pad, y, half, top_h)?;
        self.pomodoro_card(pad + half + gap, y, half, top_h)?;
        y += top_h + gap;
        y += self.hours_card(pad, y, inner)?;
        if self.cfg.calendar {
            y += self.calendar_card(pad, y, inner)? + gap;
        }
        if self.cfg.world_clocks {
            y += self.clocks_card(pad, y, inner)? + gap;
        }
        if self.cfg.device_batteries && !self.devices.is_empty() {
            y += self.devices_card(pad, y, inner)? + gap;
        }
        if self.cfg.photos {
            y += self.photo_card(pad, y, inner)? + gap;
        }
        y += self.tasks_card(pad, y, inner)? + gap;
        y += self.note_card(pad, y, inner)? + gap;
        y += self.board_card(pad, y, inner)? + gap;

        self.height = y + self.scroll - gap + pad;
        let window_h = if self.window_h > 0.0 { self.window_h.min(self.height) } else { self.height };
        self.glass.set_bounds(0.0, 0.0, w, window_h)?;
        // Glass and window shape share the radius at this display's scale.
        self.glass.set_corner_radius(18.0 * self.scale)?;
        self.pool.end()
    }

    fn header(&mut self, label: &str, x: f32, y: f32, max: f32) -> Result<f32> {
        let (_, h) = self.text(label, Style(TEXT_FONT, 13.0, Weight::SemiBold, 235), max, x, y)?;
        Ok(h)
    }

    /// A one-line input box; returns its height.
    fn field(&mut self, which: Field, placeholder: &str, x: f32, y: f32, w: f32, hit: Hit) -> Result<f32> {
        let s = self.scale;
        let h = FIELD_H * s;
        let focused = self.field == which;
        let bg = if focused { crate::theme::ink(40) } else { crate::theme::ink(20) };
        self.rect(x, y, w, h, 8.0 * s, bg)?;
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
        let style = Style(TEXT_FONT, 12.5, Weight::Regular, alpha);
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
            self.header(tr(lang, Text::Weather), x + p, y + p, max)?;
            let placeholder = tr(lang, Text::TypeCity);
            self.field(Field::City, placeholder, x + p - 4.0 * s, y + p + 26.0 * s, max + 8.0 * s, Hit::City)?;
            if let Some(err) = self.weather_error {
                self.text(
                    tr(lang, err),
                    Style(TEXT_FONT, 11.0, Weight::Regular, 190),
                    max,
                    x + p,
                    y + h - p - 16.0 * s,
                )?;
            }
            return Ok(());
        }
        self.hits.push((x, y, x + w, y + h, Hit::City));
        let Some(place) = self.data.place.clone() else {
            self.text("🌤️", Style(EMOJI_FONT, 26.0, Weight::Regular, 255), max, x + p, y + p)?;
            let style = Style(TEXT_FONT, 12.0, Weight::Regular, 200);
            self.text_box(tr(lang, Text::ChooseCity), style, max, Some(60.0 * s), x + p, y + p + 46.0 * s)?;
            return Ok(());
        };
        match self.weather.clone() {
            Some(wx) => {
                let (emoji, desc) = describe(wx.code, wx.is_day, lang);
                let (ew, eh) = self.text(emoji, Style(EMOJI_FONT, 24.0, Weight::Regular, 255), max, x + p, y + p)?;
                let temp = format!("{:.0}°", wx.temperature);
                let (_, th) = self.text(
                    &temp,
                    Style(TEXT_FONT, 28.0, Weight::SemiBold, 245),
                    max - ew,
                    x + p + ew + 8.0 * s,
                    y + p - 4.0 * s,
                )?;
                let mut ty = y + p + eh.max(th) + 2.0 * s;
                let (_, dh) = self.text(desc, Style(TEXT_FONT, 12.0, Weight::Regular, 215), max, x + p, ty)?;
                ty += dh + 1.0 * s;
                let range = format!("↑{:.0}°  ↓{:.0}°", wx.high, wx.low);
                self.text(&range, Style(TEXT_FONT, 11.5, Weight::Regular, 175), max, x + p, ty)?;
            }
            None => {
                let msg = match self.weather_error {
                    Some(e) => tr(lang, e).to_string(),
                    None => "…".to_string(),
                };
                self.text("🌡️", Style(EMOJI_FONT, 24.0, Weight::Regular, 255), max, x + p, y + p)?;
                self.text(&msg, Style(TEXT_FONT, 12.0, Weight::Regular, 190), max, x + p, y + p + 40.0 * s)?;
            }
        }
        let city = place.name.split(',').next().unwrap_or(&place.name).trim().to_string();
        self.text(&city, Style(TEXT_FONT, 11.0, Weight::Regular, 150), max, x + p, y + h - p - 15.0 * s)?;
        Ok(())
    }

    /// The next hours of the forecast in one row; returns the height used
    /// with the gap below, or 0 when there is no forecast.
    fn hours_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let hours = match (&self.weather, self.field) {
            (Some(wx), f) if f != Field::City && !wx.hours.is_empty() => wx.hours.clone(),
            _ => return Ok(0.0),
        };
        let s = self.scale;
        let p = CARD_PAD * s;
        let h = 74.0 * s;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let col = (w - 2.0 * p) / hours.len() as f32;
        for (i, hour) in hours.iter().enumerate() {
            let cx = x + p + col * (i as f32 + 0.5);
            let label = format!("{}h", hour.hour);
            let small = Style(TEXT_FONT, 11.0, Weight::Regular, 170);
            let (lw, _) = self.measure(&label, small, col)?;
            self.text(&label, small, col, cx - lw / 2.0, y + 8.0 * s)?;
            let (emoji, _) = describe(hour.code, hour.is_day, self.lang);
            let icon = Style(EMOJI_FONT, 16.0, Weight::Regular, 255);
            let (ew, _) = self.measure(emoji, icon, col)?;
            self.text(emoji, icon, col, cx - ew / 2.0, y + 25.0 * s)?;
            let temp = format!("{:.0}°", hour.temperature);
            let bold = Style(TEXT_FONT, 12.5, Weight::SemiBold, 235);
            let (tw, _) = self.measure(&temp, bold, col)?;
            self.text(&temp, bold, col, cx - tw / 2.0, y + 50.0 * s)?;
        }
        self.hits.push((x, y, x + w, y + h, Hit::City));
        Ok(h + GAP * s)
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
        let row = 22.0 * s;
        let head = 26.0 * s;
        let h = p + head + row * (weeks.len() as f32 + 1.0) + p - 4.0 * s;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let (name, initials) = calendar_names(month, self.lang);
        let title = format!("{name} {year}");
        self.header(&title, x + p, y + p, w / 2.0)?;
        // Arrows to change month.
        let d = 22.0 * s;
        for (k, (glyph, step)) in [('\u{E76B}', -1), ('\u{E76C}', 1)].into_iter().enumerate() {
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
            let style = Style(TEXT_FONT, 11.0, Weight::SemiBold, 150);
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
                    self.rect(cx - dd / 2.0, cy - 2.0 * s, dd, dd, dd / 2.0, accent())?;
                }
                let alpha = if c == 0 || c == 6 { 170 } else { 225 };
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
        let h = p + 22.0 * s + rows * row + extra + p - 4.0 * s;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(tr(lang, Text::WorldClocks), x + p, y + p, max - 30.0 * s)?;
        if clocks.len() < MAX_CLOCKS {
            let d = 22.0 * s;
            let bx = x + w - p - d;
            self.rect(bx, y + p - 2.0 * s, d, d, d / 2.0, crate::theme::ink(22))?;
            let style = Style(TEXT_FONT, 14.0, Weight::SemiBold, 220);
            let (gw, gh) = self.measure("+", style, d)?;
            self.text("+", style, d, bx + (d - gw) / 2.0, y + p - 2.0 * s + (d - gh) / 2.0)?;
            self.hits.push((bx, y + p - 2.0 * s, bx + d, y + p - 2.0 * s + d, Hit::AddClock));
        }
        let mut ty = y + p + 26.0 * s;
        if typing {
            let placeholder = tr(lang, Text::AddClock);
            self.field(Field::Clock, placeholder, x + p - 4.0 * s, ty, max + 8.0 * s, Hit::AddClock)?;
            ty += FIELD_H * s + 8.0 * s;
            if let Some(err) = self.clock_error {
                let style = Style(TEXT_FONT, 11.0, Weight::Regular, 190);
                let (_, eh) = self.text(tr(lang, err), style, max, x + p, ty - 6.0 * s)?;
                ty += eh;
            }
        } else if clocks.is_empty() {
            let style = Style(TEXT_FONT, 12.0, Weight::Regular, 170);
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
            self.text(&city, Style(TEXT_FONT, 12.5, Weight::Regular, 225), max * 0.55, x + p, ty)?;
            let big = Style(TEXT_FONT, 13.0, Weight::SemiBold, 240);
            let (tw, _) = self.measure(&time, big, max)?;
            let small = Style(TEXT_FONT, 11.0, Weight::Regular, 150);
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
        let h = p + 22.0 * s + devices.len() as f32 * row + p - 4.0 * s;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(tr(self.lang, Text::Devices), x + p, y + p, max)?;
        let mut ty = y + p + 26.0 * s;
        let bar_w = 70.0 * s;
        for d in devices {
            let pct = format!("{}%", d.percent);
            let style = Style(TEXT_FONT, 12.0, Weight::SemiBold, 235);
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
            self.text(&d.name, Style(TEXT_FONT, 12.5, Weight::Regular, 225), name_max, x + p, ty)?;
            ty += row;
        }
        Ok(h)
    }

    /// Reads the device batteries on a short-lived thread.
    fn refresh_devices(&self) {
        if !self.cfg.device_batteries {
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
    fn photo_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        self.hits.push((x, y, x + w, y + 0.0, Hit::Photo));
        if self.data.photo_folder.is_empty() || self.photo.is_none() {
            let h = 64.0 * s;
            self.rect(x, y, w, h, 14.0 * s, card_color())?;
            self.header(tr(lang, Text::Photos), x + p, y + p - 2.0 * s, w - 2.0 * p)?;
            let msg = if self.data.photo_folder.is_empty() { Text::ChoosePhotoFolder } else { Text::NoPhotos };
            let style = Style(TEXT_FONT, 12.0, Weight::Regular, 170);
            self.text(tr(lang, msg), style, w - 2.0 * p, x + p, y + p + 20.0 * s)?;
            self.hits.pop();
            self.hits.push((x, y, x + w, y + h, Hit::Photo));
            return Ok(h);
        }
        let (_, brush, iw, ih) = self.photo.clone().expect("checked above");
        // Fit the card's width, at most 3:4 tall, keeping the picture's shape.
        let h = (w * ih / iw.max(1.0)).clamp(120.0 * s, w * 0.75);
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let inset = 4.0 * s;
        let sprite = self.pool.sprite(&self.comp)?;
        brush.SetStretch(windows::UI::Composition::CompositionStretch::UniformToFill)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w - 2.0 * inset, y: h - 2.0 * inset })?;
        sprite.SetOffset(Vector3 { x: (x + inset).round(), y: (y + inset).round(), z: 0.0 })?;
        self.hits.pop();
        self.hits.push((x, y, x + w, y + h, Hit::Photo));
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
        if !self.cfg.photos || self.data.photo_folder.is_empty() {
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
        let px = (WIDTH * self.scale).round() as i32;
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
            if self.cfg.photos && !self.data.photo_folder.is_empty() {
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
        self.rect(x, y, w, h, 14.0 * s, tint)?;
        let max = w - 2.0 * p;
        let phase = phase_text(self.pomodoro.phase);
        self.text(tr(lang, phase), Style(TEXT_FONT, 12.0, Weight::SemiBold, 200), max, x + p, y + p)?;
        let count = format!("{} {}", self.data.pomodoros_on(&sysinfo::today()), tr(lang, Text::Today));
        let style = Style(TEXT_FONT, 11.0, Weight::Regular, 180);
        let (cw, _) = self.measure(&count, style, max)?;
        self.text(&count, style, max, x + w - p - cw, y + p)?;
        let time = clock(self.pomodoro.remaining(now));
        let (_, th) = self.text(&time, Style(TEXT_FONT, 30.0, Weight::SemiBold, 245), max, x + p, y + p + 18.0 * s)?;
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
            let alpha = 240;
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

    fn tasks_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let rows = self.data.tasks.len().min(MAX_TASKS);
        let more = self.data.tasks.len().saturating_sub(MAX_TASKS);
        let h =
            p + 20.0 * s + 8.0 * s + FIELD_H * s + rows as f32 * ROW_H * s + if more > 0 { 20.0 * s } else { 0.0 } + p;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        let max = w - 2.0 * p;
        self.header(tr(lang, Text::Tasks), x + p, y + p, max / 2.0)?;
        if self.data.tasks.iter().any(|t| t.done) {
            let style = Style(TEXT_FONT, 11.0, Weight::Regular, 160);
            let label = tr(lang, Text::ClearDone);
            let (lw, lh) = self.measure(label, style, max / 2.0)?;
            let lx = x + w - p - lw;
            self.text(label, style, max / 2.0, lx, y + p + 2.0 * s)?;
            self.hits.push((lx - 4.0 * s, y + p, lx + lw + 4.0 * s, y + p + lh + 4.0 * s, Hit::ClearDone));
        }
        let mut ry = y + p + 28.0 * s;
        ry += self.field(Field::Task, tr(lang, Text::AddTask), x + p - 4.0 * s, ry, max + 8.0 * s, Hit::TaskField)?;
        let tasks: Vec<_> = self.data.tasks.iter().take(MAX_TASKS).cloned().collect();
        for t in tasks {
            let row = ROW_H * s;
            let glyph = if t.done { GLYPH_CHECKED } else { GLYPH_BOX };
            let alpha = if t.done { 120 } else { 235 };
            let gs = Style(ICON_FONT, 14.0, Weight::Regular, alpha);
            let (_, gh) =
                self.text(&glyph.to_string(), gs, 20.0 * s, x + p, ry + (row - 14.0 * s * 1.25) / 2.0 + 2.0 * s)?;
            let _ = gh;
            let ts = Style(TEXT_FONT, 12.5, Weight::Regular, alpha);
            self.text(&t.text, ts, max - 28.0 * s, x + p + 26.0 * s, ry + (row - 17.0 * s) / 2.0)?;
            self.hits.push((x, ry, x + w, ry + row, Hit::Task(t.id)));
            ry += row;
        }
        if more > 0 {
            self.text(
                &format!("+{more}"),
                Style(TEXT_FONT, 11.0, Weight::Regular, 150),
                max,
                x + p + 26.0 * s,
                ry + 2.0 * s,
            )?;
        }
        Ok(h)
    }

    fn note_card(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let max = w - 2.0 * p;
        let lang = self.lang;
        let focused = self.field == Field::Note;
        let body_max = 150.0 * s;
        let (text, alpha) = if self.data.note.is_empty() && !focused {
            (tr(lang, Text::NotePlaceholder).to_string(), 120)
        } else if focused {
            (format!("{}{CARET}", self.data.note), 235)
        } else {
            (self.data.note.clone(), 225)
        };
        let style = Style(TEXT_FONT, 12.5, Weight::Regular, alpha);
        // Measure first (off-screen) to size the card.
        let (_, bh) = self.text_box(&text, style, max, Some(body_max), -10_000.0, -10_000.0)?;
        let body_h = bh.max(36.0 * s);
        let h = p + 20.0 * s + 8.0 * s + body_h + p;
        let color = if focused { crate::theme::ink(26) } else { card_color() };
        self.rect(x, y, w, h, 14.0 * s, color)?;
        if focused {
            self.rect(x + p, y + h - 3.0 * s, w - 2.0 * p, 2.0 * s, 1.0 * s, accent())?;
        }
        self.header(tr(lang, Text::Note), x + p, y + p, max)?;
        let by = y + p + 28.0 * s;
        self.text_box(&text, style, max, Some(body_max), x + p, by)?;
        self.hits.push((x, y, x + w, y + h, Hit::Note));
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
        let h = p + 20.0 * s + 8.0 * s + FIELD_H * s + 10.0 * s + cols_h + 18.0 * s + p;
        self.rect(x, y, w, h, 14.0 * s, card_color())?;
        self.header(tr(lang, Text::Board), x + p, y + p, max)?;
        let mut cy = y + p + 28.0 * s;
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
            self.text(&head, Style(TEXT_FONT, 11.0, Weight::SemiBold, 180), col_w, cx, cy)?;
            let cards: Vec<_> = self.data.cards_in(col).take(MAX_CARDS).cloned().collect();
            let mut ry = cy + 20.0 * s;
            for c in cards {
                let color = match col {
                    Column::Todo => crate::theme::ink(26),
                    Column::Doing => crate::theme::accent(70),
                    Column::Done => argb(50, 87, 200, 140),
                };
                self.rect(cx, ry, col_w, card_h, 8.0 * s, color)?;
                let alpha = if col == Column::Done { 160 } else { 235 };
                self.text(
                    &c.text,
                    Style(TEXT_FONT, 11.5, Weight::Regular, alpha),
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
                    Style(TEXT_FONT, 11.0, Weight::Regular, 150),
                    col_w,
                    cx + 4.0 * s,
                    ry,
                )?;
            }
        }
        let hint_y = y + h - p - 14.0 * s;
        self.text(tr(lang, Text::BoardHint), Style(TEXT_FONT, 10.0, Weight::Regular, 120), max, x + p, hint_y)?;
        Ok(h)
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
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y, false);
            }
            WM_RBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y, true);
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == TIMER_POMODORO => self.on_pomodoro_tick(),
            WM_TIMER if wparam.0 == TIMER_WEATHER => {
                self.refresh_weather();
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
