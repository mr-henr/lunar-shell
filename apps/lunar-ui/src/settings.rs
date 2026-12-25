//! The settings app: a window with the options of `lunar_core::settings`,
//! drawn on glass. Sections at the left with a search box; at the right the
//! section's options in cards, choices as small pictures or color samples
//! where that says more than words. Every change is saved to `config.toml`
//! at once and the shell applies it live; options that take free text stay
//! in the file, which the window opens.

use crate::canvas::{Canvas, Style};
use crate::settings_art as art;
use crate::text;
use lunar_core::config::{self, BarItem, BarPart, Config, ThemeLook};
use lunar_core::i18n::Lang;
use lunar_core::settings::Value;
use lunar_core::settings::{self, Control, Row, Show, SECTIONS};
use shell_win::access::{self, Node, Role};
use shell_win::{launch, windows_list};
use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::Weight;
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_END, VK_ESCAPE,
    VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetWindowRect, IsIconic, KillTimer, SetTimer,
    SetWindowPos, ShowWindow, TrackPopupMenu, HTCAPTION, HWND_NOTOPMOST, MF_GRAYED, MF_STRING, SWP_NOACTIVATE,
    SW_RESTORE, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD, WM_CAPTURECHANGED, WM_CHAR, WM_GETOBJECT, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual};

const FONT: &str = "Segoe UI Variable Text";
const ICONS: &str = "Segoe MDL2 Assets";
const WIDTH: f32 = 940.0;
const HEIGHT: f32 = 720.0;
const SIDE: f32 = 216.0;
const HEADER_H: f32 = 80.0;
/// Space around the page's cards, and inside them.
const MARGIN: f32 = 24.0;
const INSET: f32 = 16.0;
const SECTION_TOP: f32 = 102.0;
const SECTION_H: f32 = 38.0;
/// A row with a small control: alone, and with a line of explanation.
const ROW_H: f32 = 50.0;
const HINT_H: f32 = 17.0;
/// The label line of a row whose options go under it.
const LABEL_H: f32 = 34.0;
const HEADING_H: f32 = 40.0;
const PREVIEW_H: f32 = 78.0;
/// A small drawing and its name.
const TILE_W: f32 = 92.0;
const TILE_GAP: f32 = 8.0;
const TILE_NAME_H: f32 = 24.0;
const SWATCH: f32 = 30.0;
const SWATCH_H: f32 = 62.0;
const TRACK_W: f32 = 180.0;
/// A number's buttons, track and value together.
const NUMBER_W: f32 = TRACK_W + 62.0 + 2.0 * 26.0 + 2.0 * 14.0;
const CHIP_H: f32 = 28.0;
/// Height of one line of chips, with the space under it.
const CHIP_LINE: f32 = 34.0;
const CHIP_TEXT: f32 = text::BODY;
/// Pixels scrolled by one notch of the wheel.
const WHEEL: f32 = 96.0;

const GLYPH_SEARCH: &str = "\u{E721}";
const GLYPH_CLOSE: &str = "\u{E8BB}";
const GLYPH_UNDO: &str = "\u{E777}";
const GLYPH_FILE: &str = "\u{E8A5}";
const GLYPH_REPORT: &str = "\u{E9D9}";

/// A row: its section, then its place there.
type At = (usize, usize);
type Area = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Section(usize),
    Close,
    ClearSearch,
    Toggle(At),
    Choice(At, usize),
    Step(At, bool),
    /// The track of a number: click or drag.
    Slide(At),
    /// Back to the default.
    Reset(At),
    /// Item `k` of the top bar part in a row.
    Chip(At, usize),
    /// The add button of the top bar part in a row.
    Add(At),
    /// The button of a row that does something at once.
    Action(At),
    OpenFile,
    Diagnostics,
}

/// What the page shows, from top to bottom.
enum Item {
    Title(&'static str),
    Row(At),
}

/// A number being dragged: its row, its track on the page and the value
/// under the mouse, saved when the button is let go.
struct Drag {
    at: At,
    track: (f32, f32),
    value: Value,
}

/// The window stays cloaked this long after opening, while its first
/// frame is drawn.
const TIMER_REVEAL: usize = 90;
const REVEAL_MS: u32 = 80;
/// Clears the "saved" note and the changed row's highlight.
const TIMER_SAVED: usize = 91;
const SAVED_MS: u32 = 2500;
/// The mouse left the window (TrackMouseEvent).
const WM_MOUSELEAVE: u32 = 0x02A3;

fn row_of((section, row): At) -> &'static Row {
    &SECTIONS[section].rows[row]
}

fn inside((x, y, w, h): Area, px: f32, py: f32) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

pub struct SettingsWindow {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    glass: Glass,
    /// Sidebar and header.
    chrome: Canvas,
    /// The options: `page` moves up and down inside `view`, which cuts it.
    view: ContainerVisual,
    page: ContainerVisual,
    body: Canvas,
    /// What the mouse points at, moved without drawing anything again:
    /// a row and a control of the page, and a control outside it.
    hover_row: Rounded,
    hover_tile: Rounded,
    hover_side: Rounded,
    hovered: Option<Hit>,
    /// What the Tab key is on, and the line around it: on the page and
    /// outside it.
    focus: Option<Hit>,
    page_ring: Rounded,
    side_ring: Rounded,
    chrome_hits: Vec<(Area, Hit)>,
    /// In page coordinates.
    page_hits: Vec<(Area, Hit)>,
    rows: Vec<Area>,
    pictures: HashMap<(&'static str, u32, u32), CompositionSurfaceBrush>,
    cfg: Config,
    lang: Lang,
    /// What this PC's Windows can do.
    host: lunar_core::host::Host,
    section: usize,
    /// What was typed to search; empty shows the section.
    query: String,
    scale: f32,
    visible: bool,
    /// Where the window was placed, in screen coordinates.
    placed: RECT,
    /// The tallest the window may be (physical pixels; 0 before shown).
    avail_h: i32,
    scroll: f32,
    page_h: f32,
    drag: Option<Drag>,
    changed: bool,
    /// The key just saved, shown with a note and a highlight for a moment.
    saved: Option<String>,
    tracking: bool,
}

impl SettingsWindow {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: Config, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: text::PANEL_RADIUS, tint: argb(190, 20, 22, 27), edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let hover_side = Rounded::filled_ink(c, &win.root, 14)?;
        let chrome = Canvas::new(comp.clone(), &win)?;
        let view = c.CreateContainerVisual()?;
        view.SetClip(&c.CreateInsetClip()?)?;
        win.root.Children()?.InsertAtTop(&view)?;
        let page = c.CreateContainerVisual()?;
        view.Children()?.InsertAtTop(&page)?;
        let hover_row = Rounded::filled_ink(c, &page, 9)?;
        let hover_tile = Rounded::filled_ink(c, &page, 24)?;
        let body = Canvas::over(comp.clone(), &page)?;
        let page_ring = Rounded::filled_ink(c, &page, 0)?;
        let side_ring = Rounded::filled_ink(c, &win.root, 0)?;
        Ok(Self {
            host: shell_win::sysinfo::host(),
            hwnd,
            comp,
            _win: win,
            glass,
            chrome,
            view,
            page,
            body,
            hover_row,
            hover_tile,
            hover_side,
            hovered: None,
            focus: None,
            page_ring,
            side_ring,
            chrome_hits: Vec::new(),
            page_hits: Vec::new(),
            rows: Vec::new(),
            pictures: HashMap::new(),
            cfg,
            lang,
            section: 0,
            query: String::new(),
            scale: 1.0,
            visible: false,
            placed: RECT::default(),
            avail_h: 0,
            scroll: 0.0,
            page_h: 0.0,
            drag: None,
            changed: false,
            saved: None,
            tracking: false,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Keeps the window in step with settings changed elsewhere.
    pub fn set_config(&mut self, cfg: Config, lang: Lang) {
        if lang != self.lang {
            self.chrome.clear_cache();
            self.body.clear_cache();
        }
        self.cfg = cfg;
        self.lang = lang;
        if self.visible {
            self.render();
        }
    }

    /// True once after the window saved a change.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Opens the window centred on the chosen monitor, clear of `dock` (the
    /// dock's rectangle on screen) when there is room; on a screen too short
    /// for that it stays centred and goes above the dock instead.
    pub fn show(&mut self, dock: Option<RECT>) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        self.chrome.scale = self.scale;
        self.body.scale = self.scale;
        let work = shell_win::monitors::chosen().work;
        let margin = (12.0 * self.scale) as i32;
        self.avail_h = (work.bottom - work.top - 2 * margin).max(240);
        self.scroll = 0.0;
        self.query.clear();
        self.focus = None;
        let free = dock.map_or(work, |d| beside(work, d, margin));
        // Beside the dock when most of the window fits there: the page
        // scrolls anyway.
        let room = free.bottom - free.top;
        if room >= (560.0 * self.scale) as i32 {
            self.avail_h = self.avail_h.min(room);
        }
        let (w, h) = self.size();
        let fits = free.right - free.left >= w && room >= h;
        let area = if fits { free } else { work };
        let x = area.left + ((area.right - area.left) - w) / 2;
        let y = area.top + ((area.bottom - area.top) - h).max(0) / 2;
        // An ordinary window, under the dock when the screen is small, so
        // Show desktop (Win + D) minimizes it like any other.
        let z = HWND_NOTOPMOST;
        crate::motion::shape(self.hwnd, (0, 0), (w, h), text::PANEL_RADIUS * self.scale);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(z), x, y, w, h, SWP_NOACTIVATE);
        }
        self.placed = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let _ = self.glass.set_bounds(0.0, 0.0, w as f32, h as f32);
        // Glass and window shape share the radius at this display's scale.
        let _ = self.glass.set_corner_radius(text::PANEL_RADIUS * self.scale);
        self.render();
        self.point_at(None);
        let opening = !self.visible;
        crate::motion::cancel_close(self.hwnd);
        self.visible = true;
        if opening {
            // Shown cloaked until the first frame is drawn, so it never
            // flashes black.
            windows_list::set_cloaked(self.hwnd, true);
        }
        unsafe {
            let shown = if IsIconic(self.hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
            let _ = ShowWindow(self.hwnd, shown);
        }
        windows_list::force_foreground(self.hwnd);
        if opening {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_REVEAL, REVEAL_MS, None);
            }
        }
    }

    /// The window's rectangle on screen while it is open.
    pub fn open_rect(&self) -> Option<RECT> {
        self.visible.then_some(self.placed)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Closes the window and frees its images.
    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.drag = None;
        if crate::motion::close(self.hwnd, &self._win.root) {
            self.release();
        }
    }

    /// Lets go of what only an open window needs.
    fn release(&mut self) {
        self.chrome.release();
        self.body.release();
        self.pictures = HashMap::new();
    }

    /// The window's size, never taller than the screen's free area; the
    /// page scrolls.
    fn size(&self) -> (i32, i32) {
        let s = self.scale;
        let full = (HEIGHT * s).round() as i32;
        let h = if self.avail_h > 0 { full.min(self.avail_h) } else { full };
        ((WIDTH * s).round() as i32, h)
    }

    /// Height of the part of the page that shows (physical pixels).
    fn view_h(&self) -> f32 {
        self.size().1 as f32 - (HEADER_H + 10.0) * self.scale
    }

    /// Moves the page to `scroll`; `smooth` for the wheel and the keys.
    fn scroll_to(&mut self, scroll: f32, smooth: bool) {
        self.scroll = scroll.clamp(0.0, (self.page_h - self.view_h()).max(0.0)).round();
        let moves = anim::implicit(&self.comp.compositor, if smooth { anim::OPEN_MS } else { 0 }, &["Offset"], &[]);
        if let Ok(moves) = moves {
            let _ = self.page.SetImplicitAnimations(&moves);
        }
        let _ = self.page.SetOffset(Vector3 { x: 0.0, y: -self.scroll, z: 0.0 });
        if let Err(e) = self.render_chrome() {
            log::warn!("settings render: {e}");
        }
        if crate::smoke::checking() {
            self.write_map();
        }
    }

    /// For the settings check: the page's position, then every control as
    /// `key, action, option, x, y, w, h` on screen.
    fn write_map(&self) {
        let s = self.scale;
        let (ox, oy) = (self.placed.left as f32 + SIDE * s, self.placed.top as f32 + HEADER_H * s);
        let mut out = format!("view\t{}\t{}\t{oy}\t{}\t{}\n", self.section, self.query, self.view_h(), self.scroll);
        for ((x, y, w, h), hit) in &self.page_hits {
            let (at, action, option) = match *hit {
                Hit::Toggle(at) => (at, "toggle", String::new()),
                Hit::Choice(at, k) => match row_of(at).control {
                    Control::Choice(options) => (at, "choice", options[k].0.to_string()),
                    _ => continue,
                },
                Hit::Step(at, up) => (at, "step", if up { "+" } else { "-" }.to_string()),
                Hit::Slide(at) => (at, "slide", String::new()),
                Hit::Reset(at) => (at, "reset", String::new()),
                Hit::Chip(at, k) => (at, "chip", k.to_string()),
                Hit::Add(at) => (at, "add", String::new()),
                Hit::Action(at) => (at, "action", String::new()),
                _ => continue,
            };
            let (x, y) = (ox + x, oy + y - self.scroll);
            out.push_str(&format!("{}\t{action}\t{option}\t{x}\t{y}\t{w}\t{h}\n", row_of(at).key));
        }
        crate::smoke::write_map(&out);
    }

    // ------------------------------------------------------------ drawing

    fn render(&mut self) {
        if let Err(e) = self.render_page() {
            log::warn!("settings render: {e}");
        }
        self.scroll_to(self.scroll, false);
        self.place_focus();
        self.announce();
    }

    fn style(size: f32, bold: bool, alpha: u8) -> Style {
        Style(FONT, size, if bold { Weight::SemiBold } else { Weight::Regular }, alpha)
    }

    // The page's drawing calls, in physical pixels.

    fn rect(&mut self, (x, y, w, h): Area, radius: f32, fill: impl Into<Fill>) -> Result<()> {
        self.body.rect(x, y, w, h, radius, fill)
    }

    fn measure(&mut self, text: &str, size: f32, bold: bool, alpha: u8) -> Result<(f32, f32)> {
        self.measure_in(FONT, text, size, bold, alpha)
    }

    fn measure_in(&mut self, font: &'static str, text: &str, size: f32, bold: bool, alpha: u8) -> Result<(f32, f32)> {
        let Style(_, size, weight, alpha) = Self::style(size, bold, alpha);
        self.body.measure(text, Style(font, size, weight, alpha), 640.0 * self.scale)
    }

    fn text(&mut self, text: &str, size: f32, bold: bool, alpha: u8, x: f32, y: f32) -> Result<(f32, f32)> {
        self.text_in(FONT, text, size, bold, alpha, x, y)
    }

    #[allow(clippy::too_many_arguments)]
    fn text_in(
        &mut self,
        font: &'static str,
        text: &str,
        size: f32,
        bold: bool,
        alpha: u8,
        x: f32,
        y: f32,
    ) -> Result<(f32, f32)> {
        let Style(_, size, weight, alpha) = Self::style(size, bold, alpha);
        self.body.text(text, Style(font, size, weight, alpha), 640.0 * self.scale, x, y)
    }

    /// Text in the middle of an area.
    fn text_mid(&mut self, text: &str, size: f32, bold: bool, alpha: u8, (x, y, w, h): Area) -> Result<()> {
        let (tw, th) = self.measure(text, size, bold, alpha)?;
        self.text(text, size, bold, alpha, x + (w - tw) / 2.0, y + (h - th) / 2.0)?;
        Ok(())
    }

    /// Sidebar, header and scrollbar.
    fn render_chrome(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, h) = self.size();
        let (w, h) = (w as f32, h as f32);
        let lang = self.lang;
        let ink = crate::theme::ink;
        let wide = 640.0 * s;
        self.chrome_hits.clear();
        let c = &mut self.chrome;
        c.begin();

        // Name and search box.
        c.text("Lunar", Self::style(text::TITLE, true, text::STRONG), wide, 20.0 * s, 16.0 * s)?;
        let find = (12.0 * s, 54.0 * s, (SIDE - 24.0) * s, 34.0 * s);
        c.rect(
            find.0,
            find.1,
            find.2,
            find.3,
            crate::text::SMALL_RADIUS * s,
            ink(if self.query.is_empty() { 14 } else { 26 }),
        )?;
        let icon = |size: f32, alpha: u8| Style(ICONS, size, Weight::Regular, alpha);
        let (_, gh) = c.measure(GLYPH_SEARCH, icon(12.0, 170), wide)?;
        c.text(GLYPH_SEARCH, icon(12.0, 170), wide, find.0 + 10.0 * s, find.1 + (find.3 - gh) / 2.0)?;
        let (shown, alpha) = match (self.query.is_empty(), lang) {
            (false, _) => (format!("{}|", self.query), text::STRONG),
            (true, Lang::En) => ("Type to search".to_string(), text::FAINT),
            (true, Lang::PtBr) => ("Digite para buscar".to_string(), text::FAINT),
        };
        let st = Self::style(text::BODY, false, alpha);
        let room = find.2 - 60.0 * s;
        let (_, th) = c.measure(&shown, st, room)?;
        c.text(&shown, st, room, find.0 + 32.0 * s, find.1 + (find.3 - th) / 2.0)?;
        if !self.query.is_empty() {
            let clear = (find.0 + find.2 - 28.0 * s, find.1 + 4.0 * s, 26.0 * s, 26.0 * s);
            let (gw, gh) = c.measure(GLYPH_CLOSE, icon(8.5, 200), wide)?;
            c.text(GLYPH_CLOSE, icon(8.5, 200), wide, clear.0 + (clear.2 - gw) / 2.0, clear.1 + (clear.3 - gh) / 2.0)?;
            self.chrome_hits.push((clear, Hit::ClearSearch));
        }

        // Sections. The longest name must fit the sidebar in any font:
        // Windows 10 has no Segoe UI Variable, and plain Segoe UI is wider.
        let room = (SIDE - 24.0 - 44.0 - 8.0) * s;
        let mut widest = 0.0f32;
        for section in SECTIONS {
            widest =
                widest.max(c.measure(section.title.get(lang), Self::style(text::HEADING, true, text::STRONG), wide)?.0);
        }
        let size = if widest > room { (text::HEADING * room / widest).max(text::CAPTION) } else { text::HEADING };
        for (i, section) in SECTIONS.iter().enumerate() {
            let on = i == self.section && self.query.is_empty();
            let r = (12.0 * s, (SECTION_TOP + i as f32 * SECTION_H) * s, (SIDE - 24.0) * s, (SECTION_H - 4.0) * s);
            if on {
                let fill = match crate::theme::style() {
                    ThemeLook::Classic => crate::theme::accent(80).into(),
                    _ => crate::theme::row(34),
                };
                c.rect(r.0, r.1, r.2, r.3, crate::text::SMALL_RADIUS * s, fill)?;
            }
            let glyph = section.icon.to_string();
            let gs = icon(15.0, if on { 250 } else { 185 });
            let (gw, gh) = c.measure(&glyph, gs, wide)?;
            c.text(&glyph, gs, wide, r.0 + 20.0 * s - gw / 2.0, r.1 + (r.3 - gh) / 2.0)?;
            let st = Self::style(size, on, text::STRONG);
            let (_, th) = c.measure(section.title.get(lang), st, wide)?;
            c.text(section.title.get(lang), st, wide, r.0 + 40.0 * s, r.1 + (r.3 - th) / 2.0)?;
            self.chrome_hits.push((r, Hit::Section(i)));
        }

        // Everything else lives in the file.
        let links = match lang {
            Lang::En => [(GLYPH_FILE, "More, in config.toml"), (GLYPH_REPORT, "Diagnostics report")],
            Lang::PtBr => [(GLYPH_FILE, "Mais, no config.toml"), (GLYPH_REPORT, "Relatório de diagnóstico")],
        };
        let base = h - 12.0 * s - 2.0 * 30.0 * s;
        if base > (SECTION_TOP + SECTIONS.len() as f32 * SECTION_H) * s {
            for (n, ((glyph, text), hit)) in links.into_iter().zip([Hit::OpenFile, Hit::Diagnostics]).enumerate() {
                let r = (12.0 * s, base + n as f32 * 30.0 * s, (SIDE - 24.0) * s, 28.0 * s);
                let (gw, gh) = c.measure(glyph, icon(12.0, 160), wide)?;
                c.text(glyph, icon(12.0, 160), wide, r.0 + 20.0 * s - gw / 2.0, r.1 + (r.3 - gh) / 2.0)?;
                let st = Self::style(text::BODY, false, text::SOFT);
                let (_, th) = c.measure(text, st, r.2 - 44.0 * s)?;
                c.text(text, st, r.2 - 44.0 * s, r.0 + 40.0 * s, r.1 + (r.3 - th) / 2.0)?;
                self.chrome_hits.push((r, hit));
            }
        }
        c.rect(SIDE * s, 0.0, 1.0_f32.max(s.floor()), h, 0.0, ink(18))?;

        // Header.
        let x0 = (SIDE + MARGIN) * s;
        let (title, intro) = if self.query.is_empty() {
            let section = &SECTIONS[self.section];
            (section.title.get(lang).to_string(), section.intro.get(lang).to_string())
        } else {
            let n = self.rows.len();
            match lang {
                Lang::En => (format!("Search: {}", self.query), format!("{n} options found in every section.")),
                Lang::PtBr => (format!("Busca: {}", self.query), format!("{n} opções encontradas em todas as seções.")),
            }
        };
        c.text(&title, Self::style(text::TITLE, true, text::STRONG), 420.0 * s, x0, 14.0 * s)?;
        c.text(&intro, Self::style(text::BODY, false, text::FAINT), w - x0 - 60.0 * s, x0, 47.0 * s)?;
        let close = (w - 44.0 * s, 14.0 * s, 30.0 * s, 30.0 * s);
        let (gw, gh) = c.measure(GLYPH_CLOSE, icon(11.0, 225), wide)?;
        c.text(GLYPH_CLOSE, icon(11.0, 225), wide, close.0 + (close.2 - gw) / 2.0, close.1 + (close.3 - gh) / 2.0)?;
        self.chrome_hits.push((close, Hit::Close));
        if self.saved.is_some() {
            let note = match lang {
                Lang::En => "✓ Saved and applied",
                Lang::PtBr => "✓ Salvo e já aplicado",
            };
            let st = Self::style(text::BODY, true, text::STRONG);
            let (nw, nh) = c.measure(note, st, wide)?;
            let (pw, ph) = (nw + 22.0 * s, nh + 10.0 * s);
            let px = close.0 - 12.0 * s - pw;
            c.rect(px, 16.0 * s, pw, ph, ph / 2.0, crate::theme::active(210))?;
            let _on = crate::theme::over_accent(true);
            c.text(note, st, wide, px + 11.0 * s, 16.0 * s + 5.0 * s)?;
        }

        // A thin scrollbar on the right edge.
        let (top, area) = (HEADER_H * s, self.view_h());
        if self.page_h > area + 1.0 {
            let c = &mut self.chrome;
            let thumb = (area * area / self.page_h).max(28.0 * s);
            let at = top + (area - thumb) * self.scroll / (self.page_h - area);
            c.rect(w - 9.0 * s, at, 3.0 * s, thumb, 1.5 * s, ink(90))?;
        }
        self.chrome.end()
    }

    /// The rows to show: the section's, or what the search found.
    fn items(&self) -> Vec<Item> {
        let title = |at: At| Item::Title(row_of(at).label.get(self.lang));
        if self.query.trim().is_empty() {
            let i = self.section;
            return (0..SECTIONS[i].rows.len())
                .map(
                    |k| {
                        if matches!(row_of((i, k)).control, Control::Heading) {
                            title((i, k))
                        } else {
                            Item::Row((i, k))
                        }
                    },
                )
                .collect();
        }
        let mut out = Vec::new();
        let mut last = None;
        for at in settings::search(&self.query) {
            if last != Some(at.0) {
                last = Some(at.0);
                out.push(Item::Title(SECTIONS[at.0].title.get(self.lang)));
            }
            out.push(Item::Row(at));
        }
        out
    }

    fn render_page(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, _) = self.size();
        let view_w = w as f32 - SIDE * s;
        let view_h = self.view_h();
        self.view.SetOffset(Vector3 { x: SIDE * s, y: HEADER_H * s, z: 0.0 })?;
        self.view.SetSize(Vector2 { x: view_w, y: view_h })?;
        self.page.SetSize(Vector2 { x: view_w, y: view_h })?;
        self.page_hits.clear();
        self.rows.clear();
        self.body.begin();
        let snapshot = settings::snapshot(&self.cfg);
        let defaults = settings::snapshot(&Config::default());
        let (left, right) = (MARGIN * s, view_w - MARGIN * s);
        let (x0, x1) = (left + INSET * s, right - INSET * s);

        // Each run of rows sits on a card, under its title.
        let items = self.items();
        let mut y = 4.0 * s;
        let mut i = 0;
        while i < items.len() {
            if let Item::Title(title) = items[i] {
                y += if i > 0 { 8.0 * s } else { 0.0 };
                let (_, th) = self.measure(title, text::BODY, true, text::STRONG)?;
                self.text(title, text::BODY, true, text::STRONG, left + 2.0 * s, y + HEADING_H * s - th - 9.0 * s)?;
                y += HEADING_H * s;
                i += 1;
                continue;
            }
            let end = items[i..].iter().position(|t| matches!(t, Item::Title(_))).map_or(items.len(), |n| i + n);
            let mut heights = Vec::with_capacity(end - i);
            for item in &items[i..end] {
                let Item::Row(at) = item else { continue };
                heights.push((*at, self.row_height(*at, x1 - x0, snapshot.as_ref())?));
            }
            let total: f32 = heights.iter().map(|(_, h)| h).sum();
            self.rect((left, y, right - left, total), crate::text::CARD_RADIUS * s, crate::theme::ink(11))?;
            for (n, (at, h)) in heights.iter().enumerate() {
                if n > 0 {
                    self.rect((x0, y, x1 - x0, 1.0_f32.max(s.floor())), 0.0, crate::theme::ink(14))?;
                }
                self.row(*at, (x0, y, x1 - x0, *h), snapshot.as_ref(), defaults.as_ref())?;
                y += h;
            }
            i = end;
        }
        if items.is_empty() {
            let text = match self.lang {
                Lang::En => "Nothing found. Try another word.",
                Lang::PtBr => "Nada encontrado. Tente outra palavra.",
            };
            self.text(text, text::HEADING, false, text::SOFT, left + 2.0 * s, y + 12.0 * s)?;
        }
        self.page_h = y + 14.0 * s;
        self.body.end()
    }

    /// The line under a row's label: why the option cannot work on this PC,
    /// or what to change first when it has no effect, else its explanation.
    fn hint_of(&self, row: &Row, snapshot: Option<&Value>) -> Option<(String, bool)> {
        let missing = settings::unavailable(row, &self.host, self.lang)
            .or_else(|| snapshot.and_then(|root| settings::missing(row, root, self.lang)));
        missing
            .or_else(|| self.unavailable(row.key))
            .map(|m| (m, true))
            .or_else(|| self.display_off_first(row.key).map(|t| (t, false)))
            .or_else(|| row.hint.map(|h| (h.get(self.lang).to_string(), false)))
    }

    /// Why an option does not work on this PC, as found out here.
    fn unavailable(&self, key: &str) -> Option<String> {
        if key != settings::STRAIGHT_TO_PIN || !shell_win::curtain::ignored_by_windows() {
            return None;
        }
        let text = match self.lang {
            Lang::PtBr => "Indisponível: este Windows mostra a imagem mesmo assim.",
            Lang::En => "Unavailable: this Windows shows the picture anyway.",
        };
        Some(text.into())
    }

    /// Under the screen saver's options: Windows turns the display off
    /// before it can show.
    fn display_off_first(&self, key: &str) -> Option<String> {
        let plugged = match key {
            "screensaver.minutes" => true,
            "screensaver.on_battery" if self.cfg.screensaver.on_battery => false,
            _ => return None,
        };
        let off = shell_win::power_mode::display_off_after(plugged)?;
        let min = lunar_core::screensaver::display_off_first(self.cfg.screensaver.minutes, off)?;
        Some(match (self.lang, plugged) {
            (Lang::PtBr, true) => format!("Não aparece: o Windows desliga a tela em {min} min."),
            (Lang::PtBr, false) => format!("Não aparece na bateria: o Windows desliga a tela em {min} min."),
            (Lang::En, true) => format!("Never shows: Windows turns the display off in {min} min."),
            (Lang::En, false) => format!("Never shows on battery: Windows turns the display off in {min} min."),
        })
    }

    /// Small drawings that fit at the right of the label.
    fn beside_label(options: usize) -> bool {
        options <= 3
    }

    /// How many pictures of `n` options go on a line: large ones that would
    /// get too small take more lines.
    fn per_line(show: Show, n: usize) -> usize {
        if show == Show::Gallery && n > 5 {
            4
        } else {
            n
        }
    }

    /// The size of each option's picture when `n` share a line `w` wide.
    fn tile_size(&self, show: Show, n: usize, w: f32) -> (f32, f32) {
        let s = self.scale;
        let gap = TILE_GAP * s;
        let each = (w - gap * (n as f32 - 1.0)) / n as f32;
        let each = if show == Show::Gallery { each } else { each.min(TILE_W * s) };
        (each.floor(), (each * 0.6).round())
    }

    /// Height of a row whose content is `w` wide (physical pixels).
    fn row_height(&mut self, at: At, w: f32, snapshot: Option<&Value>) -> Result<f32> {
        let s = self.scale;
        let row = row_of(at);
        let hint = if self.hint_of(row, snapshot).is_some() { HINT_H * s } else { 0.0 };
        let label = LABEL_H * s + hint;
        Ok(match (row.control, row.show) {
            (Control::Heading, _) => HEADING_H * s,
            (Control::BarPreview, _) => PREVIEW_H * s,
            (Control::Order, _) => {
                let names = self.item_names(row.key);
                let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
                let (_, plus) = self.chip_layout(&names, w)?;
                label + 6.0 * s + (plus.1 + 1) as f32 * CHIP_LINE * s + 6.0 * s
            }
            (Control::Choice(options), show @ (Show::Pictures | Show::Gallery)) => {
                let line = Self::per_line(show, options.len());
                let (_, th) = self.tile_size(show, line, w);
                let lines = options.len().div_ceil(line) as f32;
                let tiles = lines * (th + TILE_NAME_H * s) + (lines - 1.0) * TILE_GAP * s;
                if show == Show::Pictures && Self::beside_label(options.len()) {
                    tiles + 24.0 * s
                } else {
                    label + 6.0 * s + tiles + 14.0 * s
                }
            }
            (Control::Choice(_), Show::Swatches) => label + 6.0 * s + SWATCH_H * s + 8.0 * s,
            _ => ROW_H * s + if hint > 0.0 { hint - 3.0 * s } else { 0.0 },
        })
    }

    /// Draws a row in `area` (without the card's inset).
    fn row(&mut self, at: At, area: Area, snapshot: Option<&Value>, defaults: Option<&Value>) -> Result<()> {
        let s = self.scale;
        let (x0, y, w, h) = area;
        let x1 = x0 + w;
        let row = row_of(at);
        let label = row.label.get(self.lang);
        if matches!(row.control, Control::BarPreview) {
            return self.bar_preview(x0, x1, y, label);
        }
        let band = (x0 - (INSET - 5.0) * s, y + 3.0 * s, w + 2.0 * (INSET - 5.0) * s, h - 6.0 * s);
        self.rows.push(band);
        // The row just changed glows for a moment.
        if self.saved.as_deref() == Some(row.key) {
            self.rect(band, crate::text::SMALL_RADIUS * s, crate::theme::accent(40))?;
        }
        let hint = self.hint_of(row, snapshot);
        let moot = hint.as_ref().is_some_and(|(_, m)| *m);
        let fade = if moot { 0.42 } else { 1.0 };

        // The label: in the middle of a short row, at the top of one whose
        // options go under it.
        let below = match (row.control, row.show) {
            (Control::Order, _) => true,
            (Control::Choice(o), Show::Pictures) => !Self::beside_label(o.len()),
            (Control::Choice(_), Show::Gallery | Show::Swatches) => true,
            _ => false,
        };
        let (lw, lh) = self.measure(label, text::HEADING, false, text::STRONG)?;
        let block = lh + if hint.is_some() { HINT_H * s } else { 0.0 };
        let ly = if below { y + 12.0 * s } else { y + (h - block) / 2.0 };
        self.body.fade = fade;
        self.text(label, text::HEADING, false, text::STRONG, x0, ly)?;
        if let Some((text, _)) = &hint {
            // What to change stays easy to read.
            self.body.fade = if moot { 0.85 } else { 1.0 };
            let mut size = text::BODY;
            if matches!(row.control, Control::Number { .. }) {
                // Never under the buttons at the right.
                let room = w - NUMBER_W * s - 10.0 * s;
                while size > 9.5 && self.measure(text, size, false, text::FAINT)?.0 > room {
                    size -= 0.5;
                }
            }
            self.text(text, size, false, text::FAINT, x0, ly + lh + 1.0 * s)?;
            self.body.fade = fade;
        }
        let value = match &self.drag {
            Some(d) if d.at == at => Some(d.value.clone()),
            _ => snapshot.and_then(|v| settings::lookup(v, row.key)).cloned(),
        };
        // Changed from the default: an arrow puts it back.
        let mut undo = None;
        if row.control.has_value() && value.as_ref() != defaults.and_then(|v| settings::lookup(v, row.key)) {
            let b = 22.0 * s;
            let r = (x0 + lw + 6.0 * s, ly + (lh - b) / 2.0, b, b);
            let (gw, gh) = self.measure_in(ICONS, GLYPH_UNDO, 10.5, false, 130)?;
            self.text_in(ICONS, GLYPH_UNDO, 10.5, false, 130, r.0 + (b - gw) / 2.0, r.1 + (b - gh) / 2.0)?;
            undo = Some((r, Hit::Reset(at)));
        }
        let under = (x0, ly + block + 10.0 * s, w, y + h - (ly + block + 10.0 * s));
        // Where this PC cannot do it, the option takes no clicks, except
        // to turn it off if it was on.
        let refused = settings::unavailable(row, &self.host, self.lang).is_some();
        let switched_on = value.as_ref().and_then(|v| v.as_bool()).unwrap_or(false);
        let hits_from = self.page_hits.len();
        match row.control {
            Control::Heading | Control::BarPreview => {}
            Control::Toggle => {
                let on = value.and_then(|v| v.as_bool()).unwrap_or(false);
                let (tw, th) = (42.0 * s, 22.0 * s);
                let r = (x1 - tw, y + (h - th) / 2.0, tw, th);
                self.rect(r, th / 2.0, if on { crate::theme::active(235) } else { crate::theme::ink(44).into() })?;
                let k = 16.0 * s;
                let kx = if on { r.0 + tw - k - 3.0 * s } else { r.0 + 3.0 * s };
                let dot = if on { crate::theme::knob() } else { argb(245, 255, 255, 255) };
                self.rect((kx, r.1 + (th - k) / 2.0, k, k), k / 2.0, dot)?;
                // The whole row turns it on or off.
                self.page_hits.push((band, Hit::Toggle(at)));
            }
            Control::Choice(options) => {
                let current = value.as_ref().and_then(|v| v.as_str()).unwrap_or_default().to_string();
                match row.show {
                    Show::Pictures | Show::Gallery => self.tiles(at, row, options, &current, area, below, under.1)?,
                    Show::Swatches => self.swatches(at, row, options, &current, under)?,
                    _ => self.segments(at, options, &current, (x0 + lw + 34.0 * s, y, x1, h))?,
                }
            }
            Control::Order => self.order(at, row.key, under)?,
            Control::Action(name) => {
                let name = name.get(self.lang);
                let (tw, _) = self.measure(name, 13.0, true, 235)?;
                let bh = 30.0 * s;
                let bw = tw + 32.0 * s;
                let button = (x1 - bw, y + (h - bh) / 2.0, bw, bh);
                self.rect(button, 9.0 * s, crate::theme::ink(28))?;
                self.text_mid(name, 13.0, true, 235, button)?;
                self.page_hits.push((button, Hit::Action(at)));
            }
            Control::Number { .. } => {
                let Some(value) = value else { return Ok(()) };
                self.number(at, row, &value, (x1, y, h))?;
            }
        }
        if refused {
            if !(matches!(row.control, Control::Toggle) && switched_on) {
                self.page_hits.truncate(hits_from);
            }
        } else {
            // Over the row's own area.
            self.page_hits.extend(undo);
        }
        self.body.fade = 1.0;
        Ok(())
    }

    /// A choice's options as pictures with their names under them.
    #[allow(clippy::too_many_arguments)]
    fn tiles(
        &mut self,
        at: At,
        row: &'static Row,
        options: &'static [(&'static str, settings::Words)],
        current: &str,
        (x0, y, w, h): Area,
        below: bool,
        under: f32,
    ) -> Result<()> {
        let s = self.scale;
        let line = Self::per_line(row.show, options.len());
        let (tw, th) = self.tile_size(row.show, line, w);
        let gap = TILE_GAP * s;
        let total = line as f32 * (tw + gap) - gap;
        let (left, first) = if below { (x0, under) } else { (x0 + w - total, y + (h - th - TILE_NAME_H * s) / 2.0) };
        let radius = if row.show == Show::Gallery { 9.0 } else { 7.0 } * s;
        for (k, (value, words)) in options.iter().enumerate() {
            let picked = value.eq_ignore_ascii_case(current);
            let x = left + (k % line) as f32 * (tw + gap);
            let top = first + (k / line) as f32 * (th + TILE_NAME_H * s + gap);
            let pic = (x, top, tw, th);
            let edge = 3.0 * s;
            if picked {
                let frame = (x - edge, top - edge, tw + 2.0 * edge, th + 2.0 * edge);
                self.rect(frame, radius + edge, crate::theme::active(255))?;
            }
            match art::picture(row.key, value) {
                Some(file) => self.picture(value, file, pic, radius)?,
                None => art::draw(&mut self.body, row.key, value, pic, s)?,
            }
            let name = words.get(self.lang);
            let mut size = text::BODY;
            while size > 9.5 && self.measure(name, size, picked, text::STRONG)?.0 > tw + gap * 0.5 {
                size -= 0.5;
            }
            let line = (x, top + th + 4.0 * s, tw, (TILE_NAME_H - 4.0) * s);
            self.text_mid(name, size, picked, if picked { text::STRONG } else { text::SOFT }, line)?;
            let hit = (x - edge, top - edge, tw + 2.0 * edge, th + TILE_NAME_H * s + edge);
            self.page_hits.push((hit, Hit::Choice(at, k)));
        }
        Ok(())
    }

    /// A JPEG shown in `area` with round corners, decoded once while the
    /// window is open.
    fn picture(&mut self, name: &'static str, file: &'static [u8], (x, y, w, h): Area, radius: f32) -> Result<()> {
        let (pw, ph) = (w.round() as u32, h.round() as u32);
        // Names repeat between settings ("eclipse"); the files do not.
        let key = (name, file.len() as u32, pw << 16 | ph);
        if !self.pictures.contains_key(&key) {
            let Some(mut px) = shell_win::picture::cover(file, pw, ph) else { return Ok(()) };
            lunar_core::plate::round_corners(&mut px, pw, ph, radius);
            let brush = self.comp.graphics.image_brush_sized(pw, ph, &px, pw, ph)?;
            self.pictures.insert(key, brush);
        }
        let brush = self.pictures[&key].clone();
        self.body.image(&brush, x, y, w, h)
    }

    /// A choice's options as round color samples.
    fn swatches(
        &mut self,
        at: At,
        row: &'static Row,
        options: &'static [(&'static str, settings::Words)],
        current: &str,
        (x0, y, w, _): Area,
    ) -> Result<()> {
        let s = self.scale;
        let mut list: Vec<(&str, &str, Option<usize>)> =
            options.iter().enumerate().map(|(k, (v, words))| (*v, words.get(self.lang), Some(k))).collect();
        // A color typed in the file is not one of the samples.
        if !options.iter().any(|(v, _)| v.eq_ignore_ascii_case(current)) {
            list.push((current, if self.lang == Lang::En { "Yours" } else { "Sua cor" }, None));
        }
        let each = (w / list.len() as f32).min(92.0 * s);
        let side = SWATCH * s;
        for (n, (value, name, k)) in list.into_iter().enumerate() {
            let picked = value.eq_ignore_ascii_case(current);
            let x = x0 + n as f32 * each;
            let dot = (x + (each - side) / 2.0, y + 2.0 * s, side, side);
            if picked {
                let ring = |c: &mut Canvas, by: f32, fill: Fill| {
                    c.rect(dot.0 - by, dot.1 - by, side + 2.0 * by, side + 2.0 * by, side / 2.0 + by, fill)
                };
                ring(&mut self.body, 4.5 * s, crate::theme::ink(240).into())?;
                let gap = if crate::theme::ink(255).R > 128 { argb(255, 22, 24, 29) } else { argb(255, 240, 242, 245) };
                ring(&mut self.body, 2.5 * s, gap.into())?;
            }
            art::swatch(&mut self.body, row.key, value, dot)?;
            let mut size = text::CAPTION;
            while size > 9.0 && self.measure(name, size, picked, text::STRONG)?.0 > each - 2.0 * s {
                size -= 0.5;
            }
            let line = (x, dot.1 + side + 6.0 * s, each, 18.0 * s);
            self.text_mid(name, size, picked, if picked { text::STRONG } else { text::SOFT }, line)?;
            if let Some(k) = k {
                self.page_hits.push(((x, y - 4.0 * s, each, SWATCH_H * s), Hit::Choice(at, k)));
            }
        }
        Ok(())
    }

    /// A choice's options as words side by side, between `x0` and `x1`.
    fn segments(
        &mut self,
        at: At,
        options: &'static [(&'static str, settings::Words)],
        current: &str,
        (x0, y, x1, h): Area,
    ) -> Result<()> {
        let s = self.scale;
        let lang = self.lang;
        // Shrunk until they fit beside the label.
        let (mut size, mut inner) = (text::BODY, 24.0 * s);
        let widths = loop {
            let mut widths = Vec::with_capacity(options.len());
            for (_, words) in options {
                widths.push(self.measure(words.get(lang), size, true, text::STRONG)?.0 + inner);
            }
            if widths.iter().sum::<f32>() <= x1 - x0 || size <= 10.0 {
                break widths;
            }
            size -= 0.5;
            inner = (inner - 2.0 * s).max(10.0 * s);
        };
        let total: f32 = widths.iter().sum();
        let sh = 30.0 * s;
        let top = y + (h - sh) / 2.0;
        let mut x = x1 - total - 2.0 * s;
        self.rect((x - 2.0 * s, top, total + 4.0 * s, sh), crate::text::SMALL_RADIUS * s, crate::theme::ink(18))?;
        for (k, ((value, words), sw)) in options.iter().zip(widths).enumerate() {
            let picked = value.eq_ignore_ascii_case(current);
            let seg = (x, top + 2.0 * s, sw, sh - 4.0 * s);
            if picked {
                self.rect(seg, crate::text::SMALL_RADIUS * s, crate::theme::active(210))?;
            }
            let _on = crate::theme::over_accent(picked);
            self.text_mid(words.get(lang), size, picked, text::STRONG, seg)?;
            self.page_hits.push((seg, Hit::Choice(at, k)));
            x += sw;
        }
        Ok(())
    }

    /// A number: − and + around a track, and the value at the right.
    fn number(&mut self, at: At, row: &'static Row, value: &Value, (x1, y, h): (f32, f32, f32)) -> Result<()> {
        let s = self.scale;
        let mid = y + h / 2.0;
        let text = settings::show_number(row.show, value, self.lang);
        let value_w = 62.0 * s;
        let (vw, vh) = self.measure(&text, text::HEADING, true, text::STRONG)?;
        self.text(&text, text::HEADING, true, text::STRONG, x1 - vw, mid - vh / 2.0)?;
        let b = 26.0 * s;
        let plus = (x1 - value_w - b, mid - b / 2.0, b, b);
        let track = (plus.0 - 14.0 * s - TRACK_W * s, plus.0 - 14.0 * s);
        let minus = (track.0 - 14.0 * s - b, mid - b / 2.0, b, b);
        for (r, glyph, up) in [(minus, "−", false), (plus, "+", true)] {
            self.rect(r, crate::text::SMALL_RADIUS * s, crate::theme::ink(22))?;
            self.text_mid(glyph, text::HEADING, true, text::STRONG, r)?;
            self.page_hits.push((r, Hit::Step(at, up)));
        }
        let line = 5.0 * s;
        let x = track.0 + (track.1 - track.0) * settings::fraction(&row.control, value) as f32;
        self.rect((track.0, mid - line / 2.0, track.1 - track.0, line), line / 2.0, crate::theme::ink(40))?;
        self.rect((track.0, mid - line / 2.0, (x - track.0).max(line), line), line / 2.0, crate::theme::accent(245))?;
        let k = 16.0 * s;
        self.rect((x - k / 2.0, mid - k / 2.0, k, k), k / 2.0, argb(255, 250, 250, 250))?;
        let zone = (track.0 - k / 2.0, mid - 14.0 * s, track.1 - track.0 + k, 28.0 * s);
        self.page_hits.push((zone, Hit::Slide(at)));
        Ok(())
    }

    /// The names of the items in the top bar part `key`.
    fn item_names(&self, key: &str) -> Vec<String> {
        self.bar_part(key).iter().map(|i| settings::bar_item_label(*i).get(self.lang).to_string()).collect()
    }

    /// A part of the top bar: its items on lines of their own, the whole
    /// width of the row, then the button that adds one.
    fn order(&mut self, at: At, key: &str, (x0, y, w, _): Area) -> Result<()> {
        let s = self.scale;
        let names = self.item_names(key);
        let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
        let (chips, plus) = self.chip_layout(&names, w)?;
        let ch = CHIP_H * s;
        for (k, (name, (cx, line, cw))) in names.iter().zip(chips).enumerate() {
            let chip = (x0 + cx, y + line as f32 * CHIP_LINE * s, cw, ch);
            self.rect(chip, crate::text::SMALL_RADIUS * s, crate::theme::ink(26))?;
            self.text_mid(name, CHIP_TEXT, false, text::STRONG, chip)?;
            self.page_hits.push((chip, Hit::Chip(at, k)));
        }
        let add = (x0 + plus.0, y + plus.1 as f32 * CHIP_LINE * s, ch, ch);
        self.rect(add, crate::text::SMALL_RADIUS * s, crate::theme::active(190))?;
        {
            let _on = crate::theme::over_accent(true);
            self.text_mid("+", text::HEADING, true, text::STRONG, add)?;
        }
        self.page_hits.push((add, Hit::Add(at)));
        if names.is_empty() {
            let empty = match self.lang {
                Lang::En => "Empty. Use + to add an item.",
                Lang::PtBr => "Vazio. Use + para adicionar um item.",
            };
            let (_, eh) = self.measure(empty, text::BODY, false, text::FAINT)?;
            self.text(empty, text::BODY, false, text::FAINT, add.0 + add.2 + 10.0 * s, add.1 + (ch - eh) / 2.0)?;
        }
        Ok(())
    }

    /// Draws the top bar as its parts place the items: the left part,
    /// the center beside the island, the right part, and the items joined
    /// to the clock in one group with it. Items show sample content, as on
    /// the real bar, so the whole bar fits the row.
    fn bar_preview(&mut self, x0: f32, x1: f32, y: f32, title: &str) -> Result<()> {
        let s = self.scale;
        let ink = crate::theme::ink;
        self.text(title, text::BODY, false, text::FAINT, x0, y + 6.0 * s)?;
        let bar = (x0, y + 28.0 * s, x1 - x0, 34.0 * s);
        // The bar's own glass is dark or light with the theme.
        let plate = if ink(255).R > 128 { argb(255, 10, 11, 14) } else { argb(255, 236, 238, 242) };
        self.rect(bar, 9.0 * s, plate)?;
        self.rect((bar.0 + 9.0 * s, bar.1, bar.2 - 18.0 * s, 1.0 * s), 0.0, ink(28))?;
        let island_w = 56.0 * s;
        let island = (bar.0 + (bar.2 - island_w) / 2.0, bar.1 + 7.0 * s, island_w, bar.3 - 14.0 * s);
        self.rect(island, island.3 / 2.0, argb(255, 0, 0, 0))?;
        let t = self.cfg.topbar.clone();
        let (pad, gap) = (10.0 * s, 9.0 * s);
        let mid = bar.1 + bar.3 / 2.0;
        // The largest text size at which every part fits its side.
        let mut size = 10.0;
        let widths = loop {
            let mut part_w = Vec::new();
            for list in [&t.left, &t.center, &t.right] {
                let mut w = 0.0;
                for &item in list {
                    w += self.preview_group(item, &t.clock_with, size, 0.0, mid, false)? + gap;
                }
                part_w.push((w - gap).max(0.0));
            }
            let side = (bar.2 - island_w) / 2.0 - pad - 6.0 * s;
            if part_w[0] + part_w[1] + gap <= side && part_w[2] <= side || size <= 7.0 {
                break part_w;
            }
            size -= 0.5;
        };
        let place = |list: &[BarItem], mut x: f32, this: &mut Self| -> Result<()> {
            for &item in list {
                x += this.preview_group(item, &t.clock_with, size, x, mid, true)? + gap;
            }
            Ok(())
        };
        place(&t.left, bar.0 + pad, self)?;
        place(&t.center, island.0 - 6.0 * s - widths[1], self)?;
        place(&t.right, bar.0 + bar.2 - pad - widths[2], self)?;
        Ok(())
    }

    /// One item of the preview, with the items joined to it when it is the
    /// clock (on a tinted backing). Draws it at `x` when `draw`; returns its
    /// width.
    fn preview_group(
        &mut self,
        item: BarItem,
        joined: &[BarItem],
        size: f32,
        x: f32,
        mid: f32,
        draw: bool,
    ) -> Result<f32> {
        let s = self.scale;
        if item != BarItem::Clock || joined.is_empty() {
            return self.preview_item(item, size, x, mid, draw);
        }
        let inner = 6.0 * s;
        let mut w = inner;
        let mut pieces = vec![item];
        pieces.extend_from_slice(joined);
        let total = {
            let mut tw = 0.0;
            for (n, &p) in pieces.iter().enumerate() {
                tw += self.preview_item(p, size, 0.0, mid, false)? + if n > 0 { 8.0 * s } else { 0.0 };
            }
            tw + 2.0 * inner
        };
        if draw {
            let h = 20.0 * s;
            self.rect((x, mid - h / 2.0, total, h), crate::text::SMALL_RADIUS * s, crate::theme::accent(80))?;
        }
        for (n, &p) in pieces.iter().enumerate() {
            if n > 0 {
                w += 8.0 * s;
            }
            w += self.preview_item(p, size, x + w, mid, draw)?;
        }
        Ok(w + inner)
    }

    /// Sample content of a bar item (an icon and/or a short text).
    fn preview_item(&mut self, item: BarItem, size: f32, x: f32, mid: f32, draw: bool) -> Result<f32> {
        let s = self.scale;
        let pt = self.lang == Lang::PtBr;
        let (glyph, text): (Option<&str>, Option<&str>) = match item {
            BarItem::Widgets => (Some("\u{F0E2}"), None),
            BarItem::Focused => (None, Some("Chrome")),
            BarItem::Pomodoro => (Some("\u{E916}"), Some("25:00")),
            BarItem::Stats => (None, Some("CPU 12%  RAM 48%")),
            BarItem::Disk => (None, Some("C: 61%")),
            BarItem::Tray => (Some("\u{E76B}  \u{E7F4}  \u{E8BD}"), None),
            BarItem::Clock => (None, Some(if pt { "ter 15 dez  17:54" } else { "Tue 15 Dec  17:54" })),
            BarItem::Quick => (Some("\u{E701}  \u{E767}"), None),
            BarItem::Notifications => (Some("\u{EA8F}"), None),
            BarItem::Brightness => (Some("\u{E706}"), Some("80%")),
            BarItem::Weather => (Some("\u{E753}"), Some("28°")),
            BarItem::Agenda => (Some("\u{E787}"), Some(if pt { "18:00 Reunião" } else { "18:00 Meeting" })),
            BarItem::Clipboard => (Some("\u{E77F}"), None),
            BarItem::Eject => (Some("\u{E88E}"), None),
            BarItem::Battery => (Some("\u{E708}"), Some("68%")),
            BarItem::Clocks => (Some("\u{E774}"), Some(if pt { "Lisboa 20:54" } else { "London 20:54" })),
        };
        let alpha = text::STRONG;
        let mut w = 0.0;
        if let Some(g) = glyph {
            let (gw, gh) = self.measure_in(ICONS, g, size, false, alpha)?;
            if draw {
                self.text_in(ICONS, g, size, false, alpha, x, mid - gh / 2.0)?;
            }
            w += gw;
        }
        if let Some(t) = text {
            if glyph.is_some() {
                w += 4.0 * s;
            }
            let bold = item == BarItem::Clock;
            let (tw, th) = self.measure_in(FONT, t, size, bold, alpha)?;
            if draw {
                self.text_in(FONT, t, size, bold, alpha, x + w, mid - th / 2.0)?;
            }
            w += tw;
        }
        Ok(w)
    }

    /// Where the chips of a bar part go in a row `room` wide (physical
    /// pixels): `(x, line, width)` per chip, then `(x, line)` of the add
    /// button. Chips wrap onto more lines rather than shrink.
    #[allow(clippy::type_complexity)]
    fn chip_layout(&mut self, names: &[&str], room: f32) -> Result<(Vec<(f32, usize, f32)>, (f32, usize))> {
        let s = self.scale;
        let (gap, inner, add) = (6.0 * s, 20.0 * s, CHIP_H * s);
        let mut out = Vec::with_capacity(names.len());
        let (mut x, mut line) = (0.0, 0);
        for name in names {
            let w = self.measure(name, CHIP_TEXT, false, text::STRONG)?.0 + inner;
            if x > 0.0 && x + w > room {
                (x, line) = (0.0, line + 1);
            }
            out.push((x, line, w));
            x += w + gap;
        }
        if x > 0.0 && x + add > room {
            (x, line) = (0.0, line + 1);
        }
        Ok((out, (x, line)))
    }

    // ---------------------------------------------------- keyboard and reader

    /// What Tab stops at, in reading order, with its area on the window as
    /// if nothing were scrolled, and whether it is on the page.
    fn stops(&self) -> Vec<(Area, Hit, bool)> {
        let s = self.scale;
        let side = self.chrome_hits.iter().map(|(a, h)| (*a, *h, false));
        let page =
            self.page_hits.iter().map(|((x, y, w, h), hit)| ((x + SIDE * s, y + HEADER_H * s, *w, *h), *hit, true));
        side.chain(page).filter(|(_, h, _)| !matches!(h, Hit::Slide(_))).collect()
    }

    /// Tab or Shift+Tab: the next thing that can be pressed.
    fn move_focus(&mut self, back: bool) {
        let stops = self.stops();
        let n = stops.len();
        if n == 0 {
            return;
        }
        let next = match self.focus.and_then(|f| stops.iter().position(|(_, h, _)| *h == f)) {
            // The page first: the sections have the up and down arrows.
            None => stops.iter().position(|(_, _, page)| *page).unwrap_or(0),
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
        };
        let ((_, y, _, h), hit, page) = stops[next];
        self.focus = Some(hit);
        if page {
            let s = self.scale;
            let (top, bottom) = (y - HEADER_H * s, y - HEADER_H * s + h);
            let room = 24.0 * s;
            if top - room < self.scroll {
                self.scroll_to(top - room, true);
            } else if bottom + room > self.scroll + self.view_h() {
                self.scroll_to(bottom + room - self.view_h(), true);
            }
        }
        self.place_focus();
        self.announce();
    }

    /// Rings what the Tab key is on.
    fn place_focus(&self) {
        let s = self.scale;
        let find = |hits: &[(Area, Hit)]| hits.iter().find(|(_, h)| Some(*h) == self.focus).map(|(a, _)| *a);
        let c = &self.comp.compositor;
        for (ring, area) in [(&self.page_ring, find(&self.page_hits)), (&self.side_ring, find(&self.chrome_hits))] {
            let _ = ring.visual.SetIsVisible(area.is_some());
            if let Some((x, y, w, h)) = area {
                let _ = ring.set_fill(c, crate::theme::focus_ring());
                let _ = ring.set_rect(x, y, w, h, text::SMALL_RADIUS * s);
            }
        }
    }

    /// What a screen reader finds here.
    fn access_nodes(&self) -> Vec<Node> {
        let pt = self.lang == Lang::PtBr;
        let w = |en: &str, p: &str| if pt { p } else { en }.to_string();
        let snapshot = settings::snapshot(&self.cfg);
        let value = |at: At| snapshot.as_ref().and_then(|v| settings::lookup(v, row_of(at).key)).cloned();
        let label = |at: At| row_of(at).label.get(self.lang).to_string();
        let view = (HEADER_H * self.scale, HEADER_H * self.scale + self.view_h());
        self.stops()
            .into_iter()
            .map(|((x, y, width, height), hit, page)| {
                let y = if page { y - self.scroll } else { y };
                let (mut role, mut state, mut help) = (Role::Button, false, String::new());
                let name = match hit {
                    Hit::Section(i) => {
                        role = Role::Option;
                        state = i == self.section && self.query.is_empty();
                        SECTIONS[i].title.get(self.lang).to_string()
                    }
                    Hit::Close => w("Close", "Fechar"),
                    Hit::ClearSearch => w("Clear search", "Limpar busca"),
                    Hit::OpenFile => w("Open the settings file", "Abrir o arquivo de configurações"),
                    Hit::Diagnostics => w("Write a diagnostics report", "Gerar relatório de diagnóstico"),
                    Hit::Toggle(at) => {
                        role = Role::Toggle;
                        state = value(at).and_then(|v| v.as_bool()).unwrap_or(false);
                        help = self.hint_of(row_of(at), snapshot.as_ref()).map(|(h, _)| h).unwrap_or_default();
                        label(at)
                    }
                    Hit::Choice(at, k) => {
                        role = Role::Option;
                        match row_of(at).control {
                            Control::Choice(options) => {
                                state = value(at).is_some_and(|v| v.as_str() == Some(options[k].0));
                                format!("{}: {}", label(at), options[k].1.get(self.lang))
                            }
                            _ => label(at),
                        }
                    }
                    Hit::Step(at, up) => {
                        let now = value(at)
                            .map(|v| settings::show_number(row_of(at).show, &v, self.lang))
                            .unwrap_or_default();
                        let what = if up { w("more", "aumentar") } else { w("less", "diminuir") };
                        format!("{}, {now}: {what}", label(at))
                    }
                    Hit::Slide(at) => label(at),
                    Hit::Reset(at) => format!("{}: {}", label(at), w("back to the default", "voltar ao padrão")),
                    Hit::Chip(at, k) => {
                        let item = self.item_names(row_of(at).key).get(k).cloned().unwrap_or_default();
                        format!("{}: {item}", label(at))
                    }
                    Hit::Add(at) => format!("{}: {}", label(at), w("add", "adicionar")),
                    Hit::Action(at) => {
                        help = self.hint_of(row_of(at), snapshot.as_ref()).map(|(h, _)| h).unwrap_or_default();
                        match row_of(at).control {
                            Control::Action(name) => format!("{}: {}", label(at), name.get(self.lang)),
                            _ => label(at).to_string(),
                        }
                    }
                };
                Node {
                    id: access::id_of(&format!("{hit:?}")),
                    role,
                    name,
                    help,
                    area: (x, y, x + width, y + height),
                    state,
                    focused: self.focus == Some(hit),
                    hidden: page && (y + height < view.0 || y > view.1),
                }
            })
            .collect()
    }

    /// Tells a screen reader, if there is one, what changed.
    fn announce(&self) {
        if self.visible {
            access::update(self.hwnd, || self.access_nodes());
        }
    }

    /// Presses what the keyboard or a screen reader chose.
    fn press(&mut self, hit: Hit) {
        self.activate(hit);
        if self.visible {
            self.render();
        }
    }

    // ------------------------------------------------------------- input

    fn apply(&mut self, key: &str, value: Value) {
        match settings::set(&self.cfg, key, value) {
            Ok(cfg) => self.save(key, cfg),
            Err(e) => log::warn!("settings: {key}: {e}"),
        }
    }

    fn save(&mut self, what: &str, mut cfg: Config) {
        cfg.sanitize();
        if let Err(e) = cfg.save(&config::config_path()) {
            log::error!("settings: could not save: {e}");
            return;
        }
        log::info!("settings: {what} changed");
        self.cfg = cfg;
        self.changed = true;
        self.saved = Some(what.to_string());
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SAVED, SAVED_MS, None);
        }
    }

    /// The top bar part a row's `key` names (`topbar.left`, `.center`, `.right`).
    fn part_of_key(key: &str) -> BarPart {
        if key.ends_with("clock_with") {
            BarPart::Clock
        } else if key.ends_with("tray_items") {
            BarPart::Tray
        } else if key.ends_with("right") {
            BarPart::Right
        } else if key.ends_with("center") {
            BarPart::Center
        } else {
            BarPart::Left
        }
    }

    /// The items of the top bar part `key`.
    fn bar_part(&self, key: &str) -> Vec<BarItem> {
        match Self::part_of_key(key) {
            BarPart::Left => self.cfg.topbar.left.clone(),
            BarPart::Center => self.cfg.topbar.center.clone(),
            BarPart::Right => self.cfg.topbar.right.clone(),
            BarPart::Clock => self.cfg.topbar.clock_with.clone(),
            BarPart::Tray => self.cfg.topbar.tray_items.clone(),
        }
    }

    /// Shows a menu of `(command, text)` entries at the cursor; 0 is a
    /// disabled line. Returns the picked command, or 0.
    fn popup(&self, entries: &[(usize, &str)]) -> usize {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else { return 0 };
        for (cmd, text) in entries {
            let text = shell_win::wide(text);
            let flags = if *cmd == 0 { MF_STRING | MF_GRAYED } else { MF_STRING };
            unsafe {
                let _ = AppendMenuW(menu, flags, *cmd, PCWSTR(text.as_ptr()));
            }
        }
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
            // From the keyboard, under what it is on.
            let on = self.stops().into_iter().find(|(_, h, _)| Some(*h) == self.focus);
            if let Some(((x, y, _, h), _, page)) = on {
                let y = if page { y - self.scroll } else { y };
                cursor = POINT { x: x as i32, y: (y + h) as i32 };
                let _ = ClientToScreen(self.hwnd, &mut cursor);
            }
            let r = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_LEFTALIGN, cursor.x, cursor.y, None, self.hwnd, None);
            let _ = DestroyMenu(menu);
            r.0 as usize
        }
    }

    /// The menu of top bar item `k` in the part of row `i`: move or remove it.
    fn edit_chip(&mut self, key: &str, k: usize) {
        let Some(&item) = self.bar_part(key).get(k) else { return };
        let lang = self.lang;
        let in_clock = Self::part_of_key(key) == BarPart::Clock;
        let in_tray = Self::part_of_key(key) == BarPart::Tray;
        // In the clock group and in the drawer "the other side" means
        // leaving it.
        let entries: Vec<(usize, &str)> = settings::BAR_EDITS
            .iter()
            .enumerate()
            .filter_map(|(n, (edit, words))| match edit {
                config::BarEdit::Center if in_clock || in_tray => None,
                config::BarEdit::IntoClock if in_clock || !item.joins_clock() => None,
                config::BarEdit::OtherSide if in_clock => Some((n + 1, settings::BAR_LEAVE_CLOCK.get(lang))),
                config::BarEdit::IntoTray if in_tray || !item.joins_tray() => None,
                config::BarEdit::OtherSide if in_tray => Some((n + 1, settings::BAR_LEAVE_TRAY.get(lang))),
                _ => Some((n + 1, words.get(lang))),
            })
            .collect();
        let picked = self.popup(&entries);
        if let Some((edit, _)) = picked.checked_sub(1).and_then(|n| settings::BAR_EDITS.get(n)) {
            let mut cfg = self.cfg.clone();
            cfg.topbar.edit(item, *edit);
            self.save(key, cfg);
        }
    }

    /// The menu of items not on the bar; the picked one joins this part.
    fn add_chip(&mut self, key: &str) {
        let lang = self.lang;
        let mut unused = self.cfg.topbar.unused();
        if Self::part_of_key(key) == BarPart::Clock {
            unused.retain(|item| item.joins_clock());
        }
        if Self::part_of_key(key) == BarPart::Tray {
            unused.retain(|item| item.joins_tray());
        }
        let mut entries: Vec<(usize, &str)> = vec![(0, settings::BAR_ADD.get(lang))];
        if unused.is_empty() {
            entries.push((0, settings::BAR_ALL_USED.get(lang)));
        }
        for (n, item) in unused.iter().enumerate() {
            entries.push((n + 1, settings::bar_item_label(*item).get(lang)));
        }
        let picked = self.popup(&entries);
        if let Some(item) = picked.checked_sub(1).and_then(|n| unused.get(n)) {
            let mut cfg = self.cfg.clone();
            cfg.topbar.add(*item, Self::part_of_key(key));
            self.save(key, cfg);
        }
    }

    /// What is at a point of the window, and its area there. Later hits are
    /// drawn over earlier ones.
    fn hit_at(&self, x: f32, y: f32) -> Option<(Area, Hit)> {
        let s = self.scale;
        let (px, py) = (x - SIDE * s, y - HEADER_H * s);
        if px > 0.0 && py > 0.0 && py < self.view_h() {
            return self.page_hits.iter().rev().find(|(a, _)| inside(*a, px, py + self.scroll)).copied();
        }
        self.chrome_hits.iter().rev().find(|(a, _)| inside(*a, x, y)).copied()
    }

    /// Lights what is under the mouse, moving the plates that show it.
    fn point_at(&mut self, point: Option<(f32, f32)>) {
        let s = self.scale;
        let hit = point.and_then(|(x, y)| self.hit_at(x, y));
        let place = |r: &Rounded, area: Option<Area>, radius: f32| {
            let _ = r.visual.SetIsVisible(area.is_some());
            if let Some((x, y, w, h)) = area {
                let _ = r.set_rect(x, y, w, h, radius);
            }
        };
        let row = point.and_then(|(x, y)| {
            let (px, py) = (x - SIDE * s, y - HEADER_H * s);
            let within = px > 0.0 && py > 0.0 && py < self.view_h();
            self.rows.iter().find(|a| within && inside(**a, px, py + self.scroll)).copied()
        });
        place(&self.hover_row, row, 9.0 * s);
        let (mut tile, mut side) = (None, None);
        match hit {
            Some((a, Hit::Section(_) | Hit::Close | Hit::OpenFile | Hit::Diagnostics | Hit::ClearSearch)) => {
                side = Some(a)
            }
            // The row itself is lit already.
            Some((_, Hit::Toggle(_) | Hit::Slide(_))) | None => {}
            Some((a, _)) => tile = Some(a),
        }
        place(&self.hover_tile, tile, 9.0 * s);
        place(&self.hover_side, side, 9.0 * s);
        self.hovered = hit.map(|(_, h)| h);
    }

    /// Follows the mouse along the track of the number being dragged.
    fn slide(&mut self, x: f32) {
        let px = x - SIDE * self.scale;
        let Some(d) = self.drag.as_mut() else { return };
        let fraction = (px - d.track.0) / (d.track.1 - d.track.0).max(1.0);
        if let Some(v) = settings::at_fraction(&row_of(d.at).control, fraction as f64) {
            if v != d.value {
                d.value = v;
                self.render();
            }
        }
    }

    fn on_press(&mut self, x: f32, y: f32) {
        let Some(((ax, _, aw, _), Hit::Slide(at))) = self.hit_at(x, y) else { return };
        let Some(value) = settings::get(&self.cfg, row_of(at).key) else { return };
        let k = 8.0 * self.scale;
        self.drag = Some(Drag { at, track: (ax + k, ax + aw - k), value });
        unsafe {
            SetCapture(self.hwnd);
        }
        self.slide(x);
    }

    /// Shows the section of the setting `key`.
    pub fn open_at(&mut self, key: &str) {
        if let Some(i) = SECTIONS.iter().position(|s| s.rows.iter().any(|r| r.key == key)) {
            self.open_section(i);
        }
    }

    /// Shows section `i` from its top.
    fn open_section(&mut self, i: usize) {
        self.section = i;
        self.scroll = 0.0;
        self.focus = self.focus.filter(|f| *f == Hit::Section(i));
        self.query.clear();
        self.render();
    }

    fn on_click(&mut self, x: f32, y: f32) {
        self.focus = None;
        let Some((_, hit)) = self.hit_at(x, y) else { return };
        self.activate(hit);
        self.render();
        self.point_at(Some((x, y)));
    }

    fn activate(&mut self, hit: Hit) {
        match hit {
            Hit::Section(i) => self.open_section(i),
            Hit::Close => self.hide(),
            Hit::ClearSearch => {
                self.query.clear();
                self.scroll = 0.0;
            }
            Hit::OpenFile => {
                launch::open(&config::config_path().to_string_lossy(), None);
            }
            Hit::Diagnostics => {
                crate::diagnostics::write_report();
            }
            Hit::Toggle(at) => {
                let row = row_of(at);
                let on = settings::get(&self.cfg, row.key).and_then(|v| v.as_bool()).unwrap_or(false);
                // It can still be turned off.
                if !on && self.unavailable(row.key).is_some() {
                    return;
                }
                self.apply(row.key, Value::Boolean(!on));
            }
            Hit::Choice(at, k) => {
                let row = row_of(at);
                if let Control::Choice(options) = row.control {
                    self.apply(row.key, Value::String(options[k].0.to_string()));
                }
            }
            Hit::Chip(at, k) => self.edit_chip(row_of(at).key, k),
            Hit::Add(at) => self.add_chip(row_of(at).key),
            Hit::Action(at) => {
                if row_of(at).key == settings::TRY_SCREENSAVER {
                    crate::screens::show_saver();
                }
            }
            // Dragged, not clicked: see `on_press`.
            Hit::Slide(_) => {}
            Hit::Reset(at) => {
                let row = row_of(at);
                if let Some(v) = settings::get(&Config::default(), row.key) {
                    self.apply(row.key, v);
                }
            }
            Hit::Step(at, up) => {
                let row = row_of(at);
                if let Some(next) = settings::get(&self.cfg, row.key).and_then(|v| settings::step(&row.control, &v, up))
                {
                    self.apply(row.key, next);
                }
            }
        }
    }

    /// Typing searches every section.
    fn on_char(&mut self, c: u16) {
        // The space that pressed what Tab is on.
        if c == u16::from(b' ') && self.focus.is_some() {
            return;
        }
        match char::from_u32(c as u32) {
            // Nothing typed yet: the page stays where it is.
            Some(' ' | '\u{8}') if self.query.is_empty() => return,
            Some('\u{8}') => {
                self.query.pop();
            }
            Some(c) if !c.is_control() && self.query.chars().count() < 40 => {
                self.query.push(c);
            }
            _ => return,
        }
        self.focus = None;
        self.scroll = 0.0;
        self.render();
        self.point_at(None);
    }

    fn on_key(&mut self, key: u16) -> bool {
        let page = self.view_h() * 0.85;
        let n = SECTIONS.len();
        match key {
            k if k == VK_ESCAPE.0 && !self.query.is_empty() => {
                self.query.clear();
                self.scroll = 0.0;
                self.render();
            }
            k if k == VK_ESCAPE.0 => self.hide(),
            k if k == VK_TAB.0 => self.move_focus(unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            k if (k == VK_RETURN.0 || k == VK_SPACE.0) && self.focus.is_some() => {
                if let Some(hit) = self.focus {
                    self.press(hit);
                }
            }
            k if k == VK_DOWN.0 => self.open_section((self.section + 1) % n),
            k if k == VK_UP.0 => self.open_section((self.section + n - 1) % n),
            k if k == VK_NEXT.0 => self.scroll_to(self.scroll + page, true),
            k if k == VK_PRIOR.0 => self.scroll_to(self.scroll - page, true),
            k if k == VK_HOME.0 => self.scroll_to(0.0, true),
            k if k == VK_END.0 => self.scroll_to(f32::MAX, true),
            _ => return false,
        }
        true
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_NCHITTEST => {
                // The header and the name (outside the buttons) move the
                // window.
                let (sx, sy) = point();
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut r);
                }
                let (x, y) = (sx - r.left as f32, sy - r.top as f32);
                let s = self.scale;
                let top = if x > SIDE * s { HEADER_H } else { 50.0 };
                if y < top * s * 0.9 && self.hit_at(x, y).is_none() {
                    return Some(LRESULT(HTCAPTION as isize));
                }
                return None;
            }
            WM_TIMER if wparam.0 == TIMER_REVEAL => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
                }
                crate::motion::open(self.hwnd, &self._win.root);
                windows_list::set_cloaked(self.hwnd, false);
            }
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                if crate::motion::finish(self.hwnd) {
                    self.release();
                }
            }
            WM_TIMER if wparam.0 == TIMER_SAVED => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_SAVED);
                }
                self.saved = None;
                if self.visible {
                    self.render();
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                if self.drag.is_some() {
                    self.slide(x);
                    return Some(LRESULT(0));
                }
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.tracking = true;
                }
                self.point_at(Some((x, y)));
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.point_at(None);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                self.on_press(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                match self.drag.take() {
                    Some(d) => {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        self.apply(row_of(d.at).key, d.value);
                        self.render();
                    }
                    None => self.on_click(x, y),
                }
            }
            WM_CAPTURECHANGED => {
                // Something else took the mouse: the value stays as it was.
                if self.drag.take().is_some() {
                    self.render();
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                self.scroll_to(self.scroll - delta as f32 / 120.0 * WHEEL * self.scale, true);
                self.point_at(None);
            }
            WM_GETOBJECT => {
                let name = if self.lang == Lang::PtBr { "Configurações do Lunar" } else { "Lunar settings" };
                return access::answer(self.hwnd, wparam, lparam, name, || self.access_nodes());
            }
            access::WM_ACCESS_INVOKE => {
                let wanted = wparam.0 as i32;
                let found = self.stops().into_iter().find(|(_, h, _)| access::id_of(&format!("{h:?}")) == wanted);
                if let Some((_, hit, _)) = found.filter(|_| self.visible) {
                    self.focus = Some(hit);
                    self.press(hit);
                }
            }
            WM_CHAR => self.on_char(wparam.0 as u16),
            WM_KEYDOWN => {
                if !self.on_key(wparam.0 as u16) {
                    return None;
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// The part of `work` left over beside `dock`, on the side away from the
/// screen edge the dock sits on, minus `margin`.
fn beside(work: RECT, dock: RECT, margin: i32) -> RECT {
    let mut r = work;
    let (cx, cy) = ((dock.left + dock.right) / 2, (dock.top + dock.bottom) / 2);
    let (wx, wy) = ((work.left + work.right) / 2, (work.top + work.bottom) / 2);
    let wide = dock.right - dock.left >= dock.bottom - dock.top;
    if wide && cy > wy {
        r.bottom = r.bottom.min(dock.top - margin);
    } else if wide {
        r.top = r.top.max(dock.bottom + margin);
    } else if cx < wx {
        r.left = r.left.max(dock.right + margin);
    } else {
        r.right = r.right.min(dock.left - margin);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn beside_a_bottom_dock_ends_above_it() {
        let r = beside(rect(0, 32, 1024, 768), rect(420, 690, 600, 760), 12);
        assert_eq!(r, rect(0, 32, 1024, 678));
    }

    #[test]
    fn beside_a_left_dock_starts_right_of_it() {
        let r = beside(rect(0, 32, 1920, 1080), rect(8, 300, 80, 700), 12);
        assert_eq!(r, rect(92, 32, 1920, 1080));
    }

    #[test]
    fn beside_a_right_dock_ends_left_of_it() {
        let r = beside(rect(0, 32, 1920, 1080), rect(1840, 300, 1912, 700), 12);
        assert_eq!(r, rect(0, 32, 1828, 1080));
    }
}
