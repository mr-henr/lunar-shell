//! The Lunar Start menu, in two looks over the same collections of apps:
//!
//! - **Orbit** (default): a wide panel. On the left the moon in today's
//!   phase, the clock, a greeting, recently opened files ("Continue") and
//!   the lock and power buttons; on the right a search box that hands the
//!   typing to the launcher, the user's collections as cards, and a letter
//!   rail that jumps into "All apps".
//! - **Phases**: a compact panel. A rail with one moon phase per
//!   collection (plus "All" and "Continue") and the chosen one's apps as a
//!   list.
//!
//! Collections are made, renamed, colored, ordered and filled from the
//! right-click menus. Changes go to the app as requests, which saves them;
//! the menu never writes the settings file itself. Like the launcher it
//! takes the focus and closes as soon as another window has it.

use crate::text::{
    BODY, CAPTION, CARD_RADIUS, DISPLAY, FAINT, HEADING, PANEL_RADIUS, SMALL_RADIUS, SOFT, STRONG, TITLE,
};
use lunar_core::config::{StartCollection, StartConfig, StartStyle, ThemeLook, COLLECTION_COLORS};
use lunar_core::focus::Direction;
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::start::{
    add_to, greeting, group_by_letter, letter_of, moon_phase, moon_pixels, move_app, move_collection, move_to,
    new_collection, place, place_at, slide_from, ListLine, PinMove,
};
use shell_win::{apps, icons, launch, recent, sysinfo, windows_list};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{h, Result, PCWSTR};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::SetWindowRgn;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, KillTimer, PostMessageW,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TrackPopupMenu, HMENU, HWND_TOPMOST, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTBUTTON, TPM_RETURNCMD, WM_ACTIVATE,
    WM_ACTIVATEAPP, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

/// A worker thread listed the installed apps (`lparam`: `Box<Vec<(String, String)>>`).
pub const WM_START_APPS: u32 = WM_APP + 80;
/// A worker thread read the recent files (`lparam`: `Box<Vec<recent::RecentItem>>`).
pub const WM_START_RECENT: u32 = WM_APP + 81;

const TIMER_FOCUS: usize = 80;
/// Redraws the clock while the menu is open.
const TIMER_CLOCK: usize = 81;
/// Puts the rounded window shape back once the slide-in is over.
const TIMER_SETTLE: usize = 82;
/// How long the slide-in runs, in ms.
const SLIDE_MS: u32 = ui_kit::anim::MORPH_MS;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);
/// A toggle this soon after closing is the click that closed it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const APPS_TTL: Duration = Duration::from_secs(120);
const RECENT_SHOWN: usize = 6;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const DISPLAY_FONT: &str = "Segoe UI Variable Display";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_SEARCH: char = '\u{E721}';
const GLYPH_POWER: char = '\u{E7E8}';
const GLYPH_LOCK: char = '\u{E72E}';

// Layout in device-independent pixels; multiplied by the DPI scale.
const ORBIT_W: f32 = 900.0;
const ORBIT_H: f32 = 600.0;
const ORBIT_SIDE: f32 = 290.0;
const PHASES_W: f32 = 460.0;
const PHASES_H: f32 = 620.0;
const PHASES_RAIL: f32 = 76.0;
const BISMUTH_W: f32 = 820.0;
const BISMUTH_H: f32 = 640.0;
const BISMUTH_SIDE: f32 = 270.0;
const BISMUTH_COLS: usize = 4;
const BISMUTH_CELL_H: f32 = 116.0;
const BISMUTH_ICON: f32 = 46.0;
const BISMUTH_BAR: f32 = 40.0;
/// Bismuth's places: target, and the words for it.
const PLACES: [(&str, Text); 7] = [
    ("shell:Personal", Text::PlaceDocuments),
    ("shell:Downloads", Text::PlaceDownloads),
    ("shell:My Pictures", Text::PlacePictures),
    ("shell:My Music", Text::PlaceMusic),
    ("shell:My Video", Text::PlaceVideos),
    ("shell:MyComputerFolder", Text::PlaceThisPc),
    ("shell:RecycleBinFolder", Text::PlaceRecycleBin),
];
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_APPS: char = '\u{E8A9}';
const GLYPH_PLACES: char = '\u{E8B7}';
const GLYPH_SLEEP: char = '\u{E708}';
const GLYPH_RESTART: char = '\u{E777}';
const GLYPH_SESSION: char = '\u{E77B}';
const GLYPH_RECENT: char = '\u{E81C}';
const GLYPH_CHEVRON: char = '\u{E70D}';
const PAD: f32 = 26.0;
const RADIUS: f32 = PANEL_RADIUS;
const SEARCH_H: f32 = 46.0;
const CARD_GAP: f32 = 14.0;
const TILE: f32 = 44.0;
const TILE_ROW: f32 = 64.0;
const TILE_GAP: f32 = 10.0;
/// Icon size in a compact collection.
const COMPACT_ICON: f32 = 28.0;
const ROW_H: f32 = 52.0;
const LINE_APP: f32 = 44.0;
/// Width of the column the letters of "All apps" sit in.
const LETTER_GUTTER: f32 = 34.0;
const RAIL_H: f32 = 44.0;
const BUTTON: f32 = 34.0;
const WHEEL_LINES: usize = 3;

// Context menu commands.
const CMD_OPEN: usize = 1;
const CMD_FIRST: usize = 2;
const CMD_LEFT: usize = 3;
const CMD_RIGHT: usize = 4;
const CMD_REMOVE: usize = 5;
const CMD_PIN_DOCK: usize = 7;
const CMD_LOCATION: usize = 8;
const CMD_LUNAR_SETTINGS: usize = 9;
const CMD_RENAME: usize = 10;
const CMD_EARLIER: usize = 11;
const CMD_LATER: usize = 12;
const CMD_DELETE: usize = 13;
const CMD_NEW: usize = 14;
const CMD_COMPACT: usize = 15;
const CMD_PICTURE: usize = 16;
const CMD_ACCOUNT_PICTURE: usize = 17;
const CMD_POWER: usize = 100;
/// "Move to" / "Add to" collection n: this plus n.
const CMD_COLLECTION: usize = 200;
/// Color n: this plus n.
const CMD_COLOR: usize = 300;

/// What the menu asks the app to do; see [`StartMenu::take_requests`].
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Open the launcher with this text typed.
    Search(String),
    /// Save these as `[start] collections`.
    SaveCollections(Vec<StartCollection>),
    /// Pin this app to the dock.
    PinToDock { path: String, name: String },
    /// Open Lunar's settings.
    Settings,
    /// Save this as `[start] avatar` (empty: the Windows account picture).
    SetAvatar(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Search,
    NewCollection,
    AllApps,
    Back,
    /// App `.1` of collection `.0` (indexes into the shown lists).
    Tile(usize, usize),
    /// A collection's title.
    Title(usize),
    /// A letter of the rail.
    Letter(char),
    /// Index into `apps`.
    App(usize),
    Recent(usize),
    /// A tab of the Phases rail.
    Tab(Tab),
    Lock,
    Power,
    /// A compact collection: a click opens it.
    Expand(usize),
    /// The profile picture: a click offers to change it.
    Avatar,
    /// Bismuth: Lunar's settings.
    Gear,
    /// Bismuth: apps (`false`) or places (`true`).
    Mode(bool),
    /// Bismuth: one of [`PLACES`].
    Place(usize),
    /// Bismuth: sleep, restart or shut down (index into the actions shown).
    Act(usize),
    /// Bismuth: lock, sign out and the other session actions.
    Session,
}

impl Hit {
    /// The part of the menu it belongs to, for the Tab key.
    fn area(self) -> u8 {
        match self {
            Hit::Search => 0,
            Hit::Tab(_) => 1,
            Hit::Tile(..) | Hit::Title(_) | Hit::Expand(_) => 2,
            Hit::Letter(_) => 3,
            Hit::App(_) | Hit::Place(_) => 4,
            Hit::Recent(_) => 5,
            Hit::NewCollection | Hit::AllApps | Hit::Back => 6,
            _ => 7,
        }
    }

    /// Part of something that scrolls with the wheel.
    fn scrolls(self) -> bool {
        matches!(self, Hit::Tile(..) | Hit::Title(_) | Hit::Expand(_) | Hit::App(_) | Hit::Recent(_))
    }
}

/// Where a dragged app lands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drop {
    /// Into collection `c`, before its app `before` (an index into the
    /// settings' list), or at the end.
    Into { c: usize, before: Option<usize> },
    /// Onto the dock: pinned there.
    Dock,
}

/// An app being dragged.
struct Drag {
    target: String,
    name: String,
    /// The collection and settings index it is dragged out of; `None` from
    /// "All apps".
    from: Option<(usize, usize)>,
    /// Pointer, in panel pixels.
    at: (i32, i32),
    over: Option<Drop>,
}

/// A place to drop on, in panel pixels, with the bar that shows it.
struct DropZone {
    area: (f32, f32, f32, f32),
    bar: (f32, f32, f32, f32),
    drop: Drop,
}

/// How far the pointer must move with the button down to start a drag.
const DRAG_START: i32 = 6;

/// What the Phases look shows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tab {
    All,
    Recent,
    Collection(usize),
}

/// An app as shown: its target and name.
#[derive(Clone)]
struct Shown {
    target: String,
    name: String,
    /// Its place in the collection's `apps` in the settings.
    at: usize,
}

/// A collection as shown: only the apps this PC has, with names.
#[derive(Clone)]
struct ShownCollection {
    name: String,
    color: (u8, u8, u8),
    compact: bool,
    apps: Vec<Shown>,
}

/// Visuals reused across renders, like the widgets panel's: rectangles on
/// one layer, text and icons on another above it.
struct Pool {
    rect_layer: ContainerVisual,
    sprite_layer: ContainerVisual,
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

    /// Drops every visual, so a closed menu holds no surfaces.
    fn clear(&mut self) -> Result<()> {
        self.rect_layer.Children()?.RemoveAll()?;
        self.sprite_layer.Children()?.RemoveAll()?;
        self.rects = Vec::new();
        self.sprites = Vec::new();
        self.begin();
        Ok(())
    }

    fn rect(&mut self, comp: &Composition, (x, y, w, h): (f32, f32, f32, f32), radius: f32, fill: Fill) -> Result<()> {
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
            self.sprite_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let s = self.sprites[self.used_sprites].clone();
        self.used_sprites += 1;
        s.SetIsVisible(true)?;
        Ok(s)
    }
}

/// Pixels, picture, look and accent of a drawn moon.
type MoonKey = (u32, Moon, ThemeLook, (u8, u8, u8));

/// The moon pictures of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Moon {
    /// At a phase, in percent.
    Phase(u32),
    /// In the Earth's shadow, moved by percent of a radius.
    Partial(i32),
    /// Fully eclipsed, with its corona.
    Total,
}

type Image = (CompositionSurfaceBrush, f32, f32);

pub struct StartMenu {
    hwnd: HWND,
    comp: Rc<Composition>,
    win: WindowRoot,
    glass: Glass,
    pool: Pool,
    cfg: StartConfig,
    lang: Lang,
    scale: f32,
    width: f32,
    height: f32,
    visible: bool,
    shown_at: Instant,
    hidden_at: Instant,
    had_focus: bool,
    /// Orbit: showing "All apps" instead of the collections.
    all: bool,
    /// Phases: the chosen tab.
    tab: Tab,
    /// Orbit: first row of cards shown.
    card_row: usize,
    /// First line shown of a list ("All apps", a Phases list).
    list_first: usize,
    /// Installed apps: name and target, as the "All apps" folder lists them.
    apps: Vec<(String, String)>,
    apps_at: Option<Instant>,
    apps_loading: bool,
    lines: Vec<ListLine>,
    recent: Vec<recent::RecentItem>,
    recent_loading: bool,
    shown: Vec<ShownCollection>,
    texts: HashMap<String, Image>,
    icons: HashMap<String, Option<CompositionSurfaceBrush>>,
    moons: HashMap<MoonKey, CompositionSurfaceBrush>,
    /// The profile picture, round, for the source it was made from and
    /// its size in pixels; `None` when there is no picture.
    avatar: Option<(String, u32, Option<CompositionSurfaceBrush>)>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    hover: Option<Hit>,
    /// The arrow keys chose `hover`, not the mouse; and where the mouse
    /// rests meanwhile.
    keyed: bool,
    mouse: (i32, i32),
    /// A collection being renamed, and the name typed so far.
    editing: Option<(usize, String)>,
    user: String,
    requests: Vec<Request>,
    /// The dock plate and Windows button the menu opened next to.
    anchor: (Option<RECT>, Option<i32>),
    /// The dock is centered on the screen (Lunar's own layout): the menu is
    /// centered on the dock and only grows from the Windows button.
    centered: bool,
    /// Where the menu comes from: a unit step toward the dock, and the
    /// point it grows from, in window pixels.
    slide: ((i32, i32), (f32, f32)),
    /// Where the panel sits in its window. The window is longer than the
    /// panel on the dock's side by the slide distance, so the panel can
    /// travel in from the dock without being cut at the window's edge.
    base: (f32, f32),
    /// The slide-in is running; the window has no rounded shape until it ends.
    sliding: bool,
    /// Height of the list area at the last render, for scrolling limits.
    list_area: f32,
    /// Where the left button went down, and on what.
    press: Option<(Hit, (i32, i32))>,
    drag: Option<Drag>,
    drops: Vec<DropZone>,
    /// The collection shown whole after a click on its "+N" (or on a
    /// compact one); the others show one row.
    opened: Option<usize>,
    /// Bismuth: showing places instead of apps.
    places: bool,
    /// Bismuth: rows of the app grid that fit, at the last render.
    grid_fit: usize,
}

/// The menu's glass as designed, when `[start] tint` leaves it to the theme.
const DESIGNED_TINT: Color = Color { A: 176, R: 18, G: 21, B: 29 };

fn rgb(hex: &str) -> (u8, u8, u8) {
    let (_, r, g, b) = lunar_core::config::parse_color(hex);
    (r, g, b)
}

fn solid((r, g, b): (u8, u8, u8), a: u8) -> Color {
    argb(a, r, g, b)
}

impl StartMenu {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: StartConfig, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: RADIUS, tint: DESIGNED_TINT, edge_light: 0.3 };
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
            sprite_layer: layer()?,
            rects: Vec::new(),
            sprites: Vec::new(),
            used_rects: 0,
            used_sprites: 0,
        };
        let user = std::env::var("USERNAME").unwrap_or_default();
        let mut menu = Self {
            hwnd,
            comp,
            win,
            glass,
            pool,
            cfg,
            lang,
            scale: 1.0,
            width: 0.0,
            height: 0.0,
            visible: false,
            shown_at: Instant::now(),
            hidden_at: Instant::now(),
            had_focus: false,
            all: false,
            tab: Tab::Collection(0),
            card_row: 0,
            list_first: 0,
            apps: Vec::new(),
            apps_at: None,
            apps_loading: false,
            lines: Vec::new(),
            recent: Vec::new(),
            recent_loading: false,
            shown: Vec::new(),
            texts: HashMap::new(),
            icons: HashMap::new(),
            moons: HashMap::new(),
            avatar: None,
            hits: Vec::new(),
            hover: None,
            keyed: false,
            mouse: (i32::MIN, i32::MIN),
            editing: None,
            user,
            requests: Vec::new(),
            anchor: (None, None),
            centered: true,
            slide: ((0, 1), (0.0, 0.0)),
            base: (0.0, 0.0),
            sliding: false,
            list_area: 0.0,
            press: None,
            drag: None,
            drops: Vec::new(),
            opened: None,
            places: false,
            grid_fit: 1,
        };
        menu.apply_tint();
        // Ready before the first press, so the collections show at once.
        menu.load_apps();
        Ok(menu)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// A look with tabs (Phases, Bismuth) rather than Orbit's cards.
    fn tabbed(&self) -> bool {
        self.cfg.style != StartStyle::Orbit
    }

    fn bismuth(&self) -> bool {
        self.cfg.style == StartStyle::Bismuth
    }

    /// The menu's own glass color, if `[start] tint` sets one.
    fn apply_tint(&self) {
        let own = lunar_core::theme::resolve_tint(&self.cfg.tint)
            .map(|(r, g, b)| argb((self.cfg.tint_opacity * 255.0).round() as u8, r, g, b));
        self.glass.set_tint(own, DESIGNED_TINT);
    }

    // ------------------------------------------------------------ show/hide

    /// Opens the menu next to `dock` (the dock's plate, in screen pixels),
    /// centered on `anchor`, the Windows button's center along the dock.
    /// Whether the dock is centered on the screen, as in Lunar's own layout.
    pub fn set_centered(&mut self, centered: bool) {
        self.centered = centered;
    }

    pub fn toggle(&mut self, dock: Option<RECT>, anchor: Option<i32>) {
        if self.visible {
            self.hide();
        } else if self.hidden_at.elapsed() > REOPEN_GUARD {
            self.show(dock, anchor);
        }
    }

    pub fn show(&mut self, dock: Option<RECT>, anchor: Option<i32>) {
        self.all = false;
        self.opened = None;
        self.places = false;
        self.press = None;
        self.drag = None;
        self.card_row = 0;
        self.list_first = 0;
        self.hover = None;
        self.keyed = false;
        self.editing = None;
        self.load_apps();
        self.load_recent();
        self.resolve();
        self.tab = if self.shown.is_empty() { Tab::All } else { Tab::Collection(0) };
        if self.tabbed() && matches!(self.tab, Tab::All) {
            self.rebuild_lines();
        }
        self.anchor = (dock, anchor);
        self.place_window();
        self.visible = true;
        self.render();
        self.animate_in();
        self.shown_at = Instant::now();
        self.had_focus = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        windows_list::force_foreground(self.hwnd);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_FOCUS, FOCUS_POLL_MS, None);
            SetTimer(Some(self.hwnd), TIMER_CLOCK, sysinfo::ms_until_next(false) + 15, None);
        }
    }

    /// Sizes the window for the look, next to the dock.
    fn place_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let s = self.scale;
        let work = shell_win::monitors::chosen().work;
        let room = (work.bottom - work.top) as f32 - 24.0 * s;
        let (w, h) = match self.cfg.style {
            StartStyle::Orbit => (ORBIT_W, ORBIT_H),
            StartStyle::Phases => (PHASES_W, PHASES_H),
            StartStyle::Bismuth => (BISMUTH_W, BISMUTH_H),
        };
        self.width = (w * s).round();
        self.height = (h * s).min(room).round();
        let r = |r: RECT| (r.left, r.top, r.right, r.bottom);
        let size = (self.width as i32, self.height as i32);
        let (dock, anchor) = self.anchor;
        let at = if self.centered { None } else { anchor };
        let (x, y) = place(r(work), dock.map(r), at, size, (12.0 * s) as i32);
        // It grows out of the Windows button (or the dock's middle) on a
        // bottom or top dock, and slides in from a side dock.
        let step = slide_from(r(work), dock.map(r));
        let (w, h) = (size.0 as f32, size.1 as f32);
        let along = anchor.or(dock.map(|d| if step.0 == 0 { (d.left + d.right) / 2 } else { (d.top + d.bottom) / 2 }));
        let origin = match step {
            (0, dy) => (along.map_or(w / 2.0, |a| (a - x) as f32).clamp(0.0, w), if dy > 0 { h } else { 0.0 }),
            (dx, _) => (if dx > 0 { w } else { 0.0 }, h / 2.0),
        };
        self.slide = (step, origin);
        // Room on the dock's side for the panel to travel in from.
        let reach = if crate::theme::animations() { self.reach() } else { 0.0 } as i32;
        let (dx, dy) = step;
        let (wx, wy) = (x - if dx < 0 { reach } else { 0 }, y - if dy < 0 { reach } else { 0 });
        let (ww, wh) = (size.0 + if dx != 0 { reach } else { 0 }, size.1 + if dy != 0 { reach } else { 0 });
        self.base = ((x - wx) as f32, (y - wy) as f32);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), wx, wy, ww, wh, SWP_NOACTIVATE);
        }
    }

    /// How far the panel travels in: a long dash from a side dock, a short
    /// rise from a bottom one.
    fn reach(&self) -> f32 {
        (if self.slide.0 .0 != 0 { 120.0 } else { 40.0 } * self.scale).round()
    }

    /// Clips the window to the panel's rounded shape (clicks outside it go
    /// to the windows below), or to nothing while the panel slides in.
    fn shape(&self) {
        let (bx, by) = (self.base.0 as i32, self.base.1 as i32);
        if self.sliding {
            unsafe { SetWindowRgn(self.hwnd, None, true) };
        } else {
            let size = (self.width as i32, self.height.ceil() as i32);
            crate::motion::shape(self.hwnd, (bx, by), size, RADIUS * self.scale);
        }
    }

    /// Brings the content in from the dock: a short slide (longer from a
    /// side dock, like a dash), growing from the Windows button and
    /// fading in. Off when Windows' animations are off.
    fn animate_in(&mut self) {
        crate::motion::cancel_close(self.hwnd);
        self.sliding = crate::theme::animations();
        self.shape();
        if self.sliding {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_SETTLE, SLIDE_MS + 20, None);
            }
        }
        let root = &self.win.root;
        let (bx, by) = self.base;
        let reach = self.reach();
        let c = &self.comp.compositor;
        let ((dx, dy), (ox, oy)) = self.slide;
        let run = || -> Result<()> {
            root.SetCenterPoint(Vector3 { x: ox, y: oy, z: 0.0 })?;
            for p in [h!("Offset"), h!("Scale"), h!("Opacity")] {
                root.StopAnimation(p)?;
            }
            root.SetOffset(Vector3 { x: bx, y: by, z: 0.0 })?;
            root.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
            root.SetOpacity(1.0)?;
            if !crate::theme::animations() {
                return Ok(());
            }
            let ease = ui_kit::anim::ease(c)?;
            let span = TimeSpan { duration: i64::from(SLIDE_MS) * 10_000 };
            let offset = c.CreateVector3KeyFrameAnimation()?;
            offset.InsertKeyFrame(0.0, Vector3 { x: bx + dx as f32 * reach, y: by + dy as f32 * reach, z: 0.0 })?;
            offset.InsertKeyFrameWithEasingFunction(1.0, Vector3 { x: bx, y: by, z: 0.0 }, &ease)?;
            offset.SetDuration(span)?;
            let scale = c.CreateVector3KeyFrameAnimation()?;
            let from = if dx != 0 { 0.97 } else { 0.9 };
            scale.InsertKeyFrame(0.0, Vector3 { x: from, y: from, z: 1.0 })?;
            scale.InsertKeyFrameWithEasingFunction(1.0, Vector3 { x: 1.0, y: 1.0, z: 1.0 }, &ease)?;
            scale.SetDuration(span)?;
            let fade = c.CreateScalarKeyFrameAnimation()?;
            fade.InsertKeyFrame(0.0, 0.0)?;
            fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
            fade.SetDuration(TimeSpan { duration: 1_800_000 })?;
            root.StartAnimation(h!("Offset"), &offset)?;
            root.StartAnimation(h!("Scale"), &scale)?;
            root.StartAnimation(h!("Opacity"), &fade)
        };
        if let Err(e) = run() {
            log::warn!("start menu animation: {e}");
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.commit_rename();
        self.visible = false;
        self.sliding = false;
        self.hidden_at = Instant::now();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
            let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            let _ = KillTimer(Some(self.hwnd), TIMER_SETTLE);
        }
        if crate::motion::close(self.hwnd, &self.win.root) {
            self.release();
        }
    }

    /// Lets go of what only an open menu needs.
    fn release(&mut self) {
        // A closed menu keeps only the collections' icons.
        if let Err(e) = self.pool.clear() {
            log::warn!("start menu: {e}");
        }
        self.texts = HashMap::new();
        self.moons = HashMap::new();
        let shown = &self.shown;
        self.icons.retain(|k, _| shown.iter().any(|c| c.apps.iter().any(|a| &a.target == k)));
        self.icons.shrink_to_fit();
        self.lines = Vec::new();
        self.recent = Vec::new();
        self.hits = Vec::new();
        self.comp.graphics.trim();
        sysinfo::compact_heap();
    }

    /// Closes the menu once another window has the focus (see the launcher).
    fn check_focus(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    // ---------------------------------------------------------------- data

    fn load_apps(&mut self) {
        if self.apps_loading || self.apps_at.is_some_and(|t| t.elapsed() < APPS_TTL) {
            return;
        }
        self.apps_loading = true;
        let (target, lang) = (self.hwnd.0 as isize, self.lang);
        std::thread::spawn(move || {
            let installed = apps::enumerate();
            let tools = apps::windows_tools(lang, &installed);
            let mut list: Vec<(String, String)> = installed.into_iter().map(|a| (a.name, a.target)).collect();
            list.extend(tools.into_iter().map(|t| (t.name, t.target)));
            post_box(target, WM_START_APPS, list);
        });
    }

    fn load_recent(&mut self) {
        if !self.cfg.recommended || self.recent_loading {
            return;
        }
        self.recent_loading = true;
        let target = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let items: Vec<recent::RecentItem> = recent::list(RECENT_SHOWN);
            post_box(target, WM_START_RECENT, items);
        });
    }

    /// The collections with the apps this PC has, and their names. App
    /// targets wait for the app list; an app that is gone is not shown
    /// (and stays in the settings).
    fn resolve(&mut self) {
        let mut out = Vec::new();
        for col in &self.cfg.collections {
            let mut list = Vec::new();
            for (at, target) in col.apps.iter().enumerate() {
                if let Some((name, _)) = self.apps.iter().find(|(_, t)| t.eq_ignore_ascii_case(target)) {
                    list.push(Shown { target: target.clone(), name: name.clone(), at });
                } else if target.get(..17).is_some_and(|p| p.eq_ignore_ascii_case("shell:AppsFolder\\")) {
                    // Gone, or the app list is still on its way.
                } else if Path::new(target).exists() {
                    let name =
                        Path::new(target).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    list.push(Shown { target: target.clone(), name, at });
                }
            }
            out.push(ShownCollection {
                name: col.name.clone(),
                color: rgb(&col.color),
                compact: col.compact,
                apps: list,
            });
        }
        self.shown = out;
        if let Tab::Collection(c) = self.tab {
            if c >= self.shown.len() {
                self.tab = Tab::All;
            }
        }
    }

    fn rebuild_lines(&mut self) {
        let names: Vec<&str> = self.apps.iter().map(|(n, _)| n.as_str()).collect();
        self.lines = group_by_letter(&names);
    }

    /// Saves the collections and shows them at once.
    fn save(&mut self, cols: Vec<StartCollection>) {
        self.cfg.collections = cols.clone();
        self.requests.push(Request::SaveCollections(cols));
        self.resolve();
        self.render();
    }

    // -------------------------------------------------------------- render

    fn image(
        &mut self,
        text: &str,
        font: &'static str,
        size: f32,
        weight: Weight,
        color: Color,
        max_w: f32,
    ) -> Result<Image> {
        let key = format!("{font}|{size}|{}|{:?}|{max_w}|{text}", weight as u8, (color.A, color.R, color.G, color.B));
        if let Some(img) = self.texts.get(&key) {
            return Ok(img.clone());
        }
        if self.texts.len() > 500 {
            self.texts.clear();
        }
        let style = TextStyle { font, size: size * self.scale, weight, color, max_width: max_w.max(1.0) };
        let img = self.comp.graphics.text(text, &style)?;
        let out = (img.brush, img.width, img.height);
        self.texts.insert(key, out.clone());
        Ok(out)
    }

    /// Text in the ink color at `alpha`.
    fn ink(&mut self, text: &str, size: f32, weight: Weight, alpha: u8, max_w: f32) -> Result<Image> {
        self.image(text, TEXT_FONT, size, weight, crate::theme::ink(alpha), max_w)
    }

    fn put(&mut self, (brush, w, h): &Image, x: f32, y: f32) -> Result<()> {
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(Vector2 { x: *w, y: *h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: impl Into<Fill>) -> Result<()> {
        self.pool.rect(&self.comp, (x, y, w, h), radius, fill.into())
    }

    /// A glyph centered in the box at `x, y` of side `side`.
    fn glyph(&mut self, ch: char, size: f32, alpha: u8, x: f32, y: f32, side: f32) -> Result<()> {
        let img =
            self.image(&ch.to_string(), ICON_FONT, size, Weight::Regular, crate::theme::ink(alpha), side * 2.0)?;
        self.put(&img, x + (side - img.1) / 2.0, y + (side - img.2) / 2.0)
    }

    fn icon(&mut self, target: &str, px: f32) -> Option<CompositionSurfaceBrush> {
        if let Some(b) = self.icons.get(target) {
            return b.clone();
        }
        let size = px.ceil() as u32;
        let pixels = if target.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:")) {
            icons::for_shell_item(target, 64).or_else(|| icons::for_path(target))
        } else {
            icons::for_path(target)
        };
        let brush = pixels.and_then(|p| self.comp.graphics.image_brush(p.width, p.height, &p.bgra, size).ok());
        self.icons.insert(target.to_string(), brush.clone());
        brush
    }

    fn put_icon(&mut self, target: &str, x: f32, y: f32, side: f32) -> Result<()> {
        match self.icon(target, side) {
            Some(brush) => self.put(&(brush, side, side), x, y),
            None => self.rect(x, y, side, side, side * 0.28, crate::theme::ink(30)),
        }
    }

    /// The moon at `phase` (0 to 1), `side` pixels wide.
    fn moon(&mut self, phase: f64, x: f32, y: f32, side: f32) -> Result<()> {
        self.moon_picture(Moon::Phase((phase * 100.0).round() as u32), x, y, side)
    }

    fn moon_picture(&mut self, moon: Moon, x: f32, y: f32, side: f32) -> Result<()> {
        let px = side.ceil() as u32;
        let (style, accent) = (crate::theme::style(), crate::theme::accent_rgb());
        let key = (px, moon, style, accent);
        if !self.moons.contains_key(&key) {
            let dark = if crate::theme::ink(255).R > 128 { (70, 76, 92) } else { (150, 156, 170) };
            let pixels = match moon {
                Moon::Phase(p) if style == ThemeLook::Classic => {
                    moon_pixels(px, f64::from(p) / 100.0, (232, 230, 223), dark)
                }
                Moon::Phase(p) => lunar_core::moon::textured(px, f64::from(p) / 100.0),
                Moon::Partial(shift) => lunar_core::moon::partial(px, f64::from(shift) / 100.0, (243, 221, 208)),
                Moon::Total => lunar_core::moon::corona(px, accent, lunar_core::theme::CORONA),
            };
            let brush = self.comp.graphics.image_brush(px, px, &pixels, px)?;
            self.moons.insert(key, brush);
        }
        let brush = self.moons[&key].clone();
        self.put(&(brush, side, side), x, y)
    }

    /// The profile picture, `side` pixels wide: the chosen photo, the
    /// Windows account picture, or the user's initial on the accent color.
    fn put_avatar(&mut self, x: f32, y: f32, side: f32) -> Result<()> {
        self.hit_box(x, y, side, side, Hit::Avatar);
        if let Some(brush) = self.avatar_brush(side.ceil() as u32) {
            self.put(&(brush, side, side), x, y)?;
        } else {
            self.rect(x, y, side, side, side / 2.0, crate::theme::active(255))?;
            let color = crate::theme::on_active();
            let initial: String = self.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let img = self.image(&initial, TEXT_FONT, HEADING, Weight::SemiBold, color, side)?;
            self.put(&img, x + (side - img.1) / 2.0, y + (side - img.2) / 2.0)?;
        }
        if self.hover == Some(Hit::Avatar) {
            self.rect(x, y, side, side, side / 2.0, crate::theme::ink(40))?;
        }
        Ok(())
    }

    /// The round picture brush, made once per source and size.
    fn avatar_brush(&mut self, px: u32) -> Option<CompositionSurfaceBrush> {
        let source = self.cfg.avatar.clone();
        if let Some((src, size, brush)) = &self.avatar {
            if *src == source && *size == px {
                return brush.clone();
            }
        }
        let load = |path: String| icons::thumbnail(&path, (px * 2) as i32);
        // A chosen photo that is gone or unreadable leaves the account picture.
        let chosen = if source.is_empty() { None } else { load(source.clone()) };
        let brush = chosen.or_else(|| shell_win::dialogs::account_picture().and_then(load)).and_then(|pic| {
            let (round, side) = lunar_core::plate::circle(&pic.bgra, pic.width, pic.height);
            (side > 0).then(|| self.comp.graphics.image_brush(side, side, &round, px).ok()).flatten()
        });
        self.avatar = Some((source, px, brush.clone()));
        brush
    }

    /// Offers to choose a photo or go back to the account picture.
    fn avatar_menu(&mut self) {
        let lang = self.lang;
        let m = build(&[
            (CMD_PICTURE, tr(lang, Text::ChoosePicture), true),
            (CMD_ACCOUNT_PICTURE, tr(lang, Text::AccountPicture), !self.cfg.avatar.is_empty()),
        ]);
        match track(self.hwnd, m) {
            CMD_PICTURE => {
                // The menu closes first: the file dialog takes the focus.
                self.hide();
                if let Some(path) = shell_win::dialogs::pick_picture(HWND::default(), tr(lang, Text::ChoosePicture)) {
                    self.requests.push(Request::SetAvatar(path));
                }
            }
            CMD_ACCOUNT_PICTURE => self.requests.push(Request::SetAvatar(String::new())),
            _ => {}
        }
    }

    fn hit_box(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit) {
        self.hits.push((x, y, x + w, y + h, hit));
    }

    /// The hover fill behind a clickable box, and its hit zone.
    fn hover_fill(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit, radius: f32) -> Result<()> {
        if self.hover == Some(hit) {
            // The keyboard's choice stands out more: no pointer marks it.
            let fill = if self.keyed { crate::theme::row(44) } else { crate::theme::hover(22) };
            self.rect(x, y, w, h, radius, fill)?;
        }
        self.hit_box(x, y, w, h, hit);
        Ok(())
    }

    fn render(&mut self) {
        if !self.visible {
            return;
        }
        if let Err(e) = self.try_render() {
            log::warn!("start menu render: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let (w, h) = (self.width, self.height);
        self.hits.clear();
        self.drops.clear();
        self.pool.begin();
        match self.cfg.style {
            StartStyle::Orbit => self.render_orbit()?,
            StartStyle::Phases => self.render_phases()?,
            StartStyle::Bismuth => self.render_bismuth()?,
        }
        self.render_drag()?;
        self.pool.end()?;
        self.glass.set_bounds(0.0, 0.0, w, h)?;
        // The same radius as the window's shape, at this display's scale.
        self.glass.set_corner_radius(RADIUS * self.scale)?;
        self.shape();
        Ok(())
    }

    /// The search box: a click or any typing opens the launcher.
    fn search_box(&mut self, x: f32, y: f32, w: f32) -> Result<()> {
        let s = self.scale;
        let sh = SEARCH_H * s;
        let (r, g, b) = crate::theme::accent_rgb();
        self.rect(x, y, w, sh, CARD_RADIUS * s, crate::theme::ink(14))?;
        // A thin accent outline.
        let line = (1.0 * s).max(1.0);
        self.rect(x, y + sh - line * 2.0, w, line * 2.0, line, argb(150, r, g, b))?;
        self.hit_box(x, y, w, sh, Hit::Search);
        self.glyph(GLYPH_SEARCH, 15.0, 170, x + 8.0 * s, y, sh - 2.0 * s)?;
        let label = tr(self.lang, Text::StartSearch).to_string();
        let hints = tr(self.lang, Text::CommandHints);
        let right = if w > 420.0 * s {
            let img = self.ink(hints, CAPTION, Weight::Regular, FAINT, w / 2.0)?;
            self.put(&img, x + w - img.1 - 16.0 * s, y + (sh - img.2) / 2.0)?;
            img.1 + 24.0 * s
        } else {
            0.0
        };
        let img = self.ink(&label, HEADING, Weight::Regular, FAINT, w - 60.0 * s - right)?;
        self.put(&img, x + 44.0 * s, y + (sh - img.2) / 2.0)
    }

    /// A small text link with a hover fill; returns its width.
    fn link(&mut self, text: &str, right: f32, y: f32, hit: Hit) -> Result<f32> {
        let s = self.scale;
        let color = crate::theme::link();
        let img = self.image(text, TEXT_FONT, BODY, Weight::SemiBold, color, 300.0 * s)?;
        let (bw, bh) = (img.1 + 16.0 * s, 26.0 * s);
        let bx = right - bw;
        self.hover_fill(bx, y, bw, bh, hit, SMALL_RADIUS * s)?;
        self.put(&img, bx + 8.0 * s, y + (bh - img.2) / 2.0)?;
        Ok(bw)
    }

    // ---------------------------------------------------------------- Orbit

    fn render_orbit(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, h) = (self.width, self.height);
        let side = ORBIT_SIDE * s;
        self.rect(0.0, 0.0, side, h, 0.0, crate::theme::ink(7))?;
        self.rect(side, 0.0, 1.0, h, 0.0, crate::theme::ink(18))?;
        self.render_side(side)?;

        let x = side + 28.0 * s;
        let inner = w - x - 28.0 * s;
        let mut y = PAD * s;
        self.search_box(x, y, inner)?;
        y += (SEARCH_H + 18.0) * s;
        let title = if self.all { Text::AllApps } else { Text::YourCollections };
        let img =
            self.image(tr(self.lang, title), DISPLAY_FONT, TITLE, Weight::SemiBold, crate::theme::ink(STRONG), inner)?;
        self.put(&img, x, y + (26.0 * s - img.2) / 2.0)?;
        if self.all {
            self.link(tr(self.lang, Text::Collections), x + inner, y, Hit::Back)?;
        } else {
            let bw = self.link(tr(self.lang, Text::AllApps), x + inner, y, Hit::AllApps)?;
            let label = format!("+ {}", tr(self.lang, Text::NewCollection));
            self.link(&label, x + inner - bw - 6.0 * s, y, Hit::NewCollection)?;
        }
        y += (26.0 + 16.0) * s;
        let rail_top = h - (PAD + RAIL_H) * s;
        if self.all {
            self.render_list(x, y, inner, rail_top - 8.0 * s, ListKind::All)?;
        } else {
            self.render_cards(x, y, inner, rail_top - 10.0 * s)?;
        }
        self.render_letters(x, rail_top, inner)
    }

    /// Orbit's left side: moon, clock, greeting, Continue, lock and power.
    fn render_side(&mut self, side: f32) -> Result<()> {
        let s = self.scale;
        let h = self.height;
        let x = PAD * s;
        let mut y = 30.0 * s;
        let moon = 64.0 * s;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.moon(moon_phase(now as i64), x, y, moon)?;
        let clock = self.image(
            &sysinfo::time_text(false),
            DISPLAY_FONT,
            DISPLAY,
            Weight::SemiBold,
            crate::theme::ink(STRONG),
            side,
        )?;
        let tx = x + moon + 16.0 * s;
        // The longest date that fits beside the moon, never one cut short.
        let (pictures, locale) = if self.lang == Lang::PtBr {
            (["dddd, d 'de' MMMM", "ddd, d 'de' MMMM", "ddd, d 'de' MMM", "d 'de' MMM"], "pt-BR")
        } else {
            (["dddd, MMMM d", "ddd, MMMM d", "ddd, MMM d", "MMM d"], "en-US")
        };
        let room = side - tx - 16.0 * s;
        let mut date = self.ink(&sysinfo::date_with(pictures[0], locale), BODY, Weight::Regular, FAINT, 1000.0 * s)?;
        for picture in &pictures[1..] {
            if date.1 <= room {
                break;
            }
            date = self.ink(&sysinfo::date_with(picture, locale), BODY, Weight::Regular, FAINT, 1000.0 * s)?;
        }
        let block = clock.2 + date.2;
        self.put(&clock, tx, y + (moon - block) / 2.0)?;
        self.put(&date, tx, y + (moon - block) / 2.0 + clock.2)?;
        y += moon + 22.0 * s;
        let (_, _, _, hour, _) = sysinfo::local_now();
        let hello = format!("{}, {}", tr(self.lang, greeting(u32::from(hour))), self.user);
        let img =
            self.image(&hello, DISPLAY_FONT, TITLE, Weight::SemiBold, crate::theme::ink(STRONG), side - 2.0 * x)?;
        self.put(&img, x, y)?;
        y += img.2 + 22.0 * s;

        let footer = h - (30.0 + BUTTON) * s;
        if self.cfg.recommended {
            let label = tr(self.lang, Text::Continue).to_uppercase();
            let img = self.ink(&label, CAPTION, Weight::SemiBold, FAINT, side)?;
            self.put(&img, x, y)?;
            y += img.2 + 10.0 * s;
            if self.recent.is_empty() {
                let hint =
                    self.ink(tr(self.lang, Text::NoRecommended), BODY, Weight::Regular, FAINT, side - 2.0 * x)?;
                self.put(&hint, x, y)?;
            }
            let rh = 48.0 * s;
            let items = self.recent.clone();
            for (i, item) in items.iter().enumerate() {
                if y + rh > footer - 12.0 * s {
                    break;
                }
                self.recent_row(&item.path, x - 8.0 * s, y, side - 2.0 * x + 16.0 * s, rh - 4.0 * s, Hit::Recent(i))?;
                y += rh;
            }
        }

        // Who is signed in, lock and power.
        let b = BUTTON * s;
        let avatar = b;
        self.put_avatar(x, footer, avatar)?;
        let px = side - x - b;
        self.hover_fill(px, footer, b, b, Hit::Power, 10.0 * s)?;
        if self.hover != Some(Hit::Power) {
            self.rect(px, footer, b, b, SMALL_RADIUS * s, crate::theme::ink(12))?;
        }
        self.glyph(GLYPH_POWER, 15.0, 230, px, footer, b)?;
        let lx = px - b - 8.0 * s;
        self.hover_fill(lx, footer, b, b, Hit::Lock, 10.0 * s)?;
        if self.hover != Some(Hit::Lock) {
            self.rect(lx, footer, b, b, SMALL_RADIUS * s, crate::theme::ink(12))?;
        }
        self.glyph(GLYPH_LOCK, 15.0, 230, lx, footer, b)?;
        let user = self.user.clone();
        let img = self.ink(&user, BODY, Weight::SemiBold, STRONG, lx - x - avatar - 20.0 * s)?;
        self.put(&img, x + avatar + 10.0 * s, footer + (avatar - img.2) / 2.0)
    }

    /// A recent file: icon, name and folder.
    fn recent_row(&mut self, path: &str, x: f32, y: f32, w: f32, h: f32, hit: Hit) -> Result<()> {
        let s = self.scale;
        self.hover_fill(x, y, w, h, hit, SMALL_RADIUS * s)?;
        let icon = 28.0 * s;
        self.put_icon(path, x + 8.0 * s, y + (h - icon) / 2.0, icon)?;
        let p = Path::new(path);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
        let folder =
            p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tx = x + 8.0 * s + icon + 10.0 * s;
        let max = x + w - tx - 8.0 * s;
        let a = self.ink(&name, BODY, Weight::Regular, STRONG, max)?;
        let b = self.ink(&folder, CAPTION, Weight::Regular, FAINT, max)?;
        let ty = y + (h - a.2 - b.2) / 2.0;
        self.put(&a, tx, ty)?;
        self.put(&b, tx, ty + a.2)
    }

    /// Height of collection `c`'s card at width `w`.
    fn card_height(&self, c: usize, w: f32) -> f32 {
        let s = self.scale;
        if self.is_compact(c) {
            return 14.0 * s + 18.0 * s + 10.0 * s + COMPACT_ICON * s + 14.0 * s;
        }
        let cols = Self::tile_columns(w, s);
        let n = self.shown_tiles(c, cols);
        let rows = n.div_ceil(cols).max(1) as f32;
        let body = if n == 0 { 34.0 * s } else { rows * TILE_ROW * s + (rows - 1.0) * TILE_GAP * s };
        14.0 * s + 18.0 * s + 12.0 * s + body + 14.0 * s
    }

    /// How many tiles collection `c` shows with `cols` columns: one row
    /// (the last cell becomes "+N" when more apps wait), or all of them
    /// while it is opened.
    fn shown_tiles(&self, c: usize, cols: usize) -> usize {
        let n = self.shown.get(c).map_or(0, |col| col.apps.len());
        if self.opened == Some(c) {
            n
        } else {
            n.min(cols)
        }
    }

    /// Collection `c` is shown small right now.
    fn is_compact(&self, c: usize) -> bool {
        self.shown.get(c).is_some_and(|col| col.compact) && self.opened != Some(c)
    }

    /// A card's row holds three apps: wide cells keep names whole.
    fn tile_columns(_w: f32, _s: f32) -> usize {
        3
    }

    fn render_cards(&mut self, x: f32, top: f32, w: f32, bottom: f32) -> Result<()> {
        let s = self.scale;
        let gap = CARD_GAP * s;
        let cw = (w - gap) / 2.0;
        let pairs = self.shown.len().div_ceil(2);
        self.card_row = self.card_row.min(pairs.saturating_sub(1));
        let mut y = top;
        let mut shown_rows = 0;
        for row in self.card_row..pairs {
            let a = row * 2;
            let rh = (a..(a + 2).min(self.shown.len())).map(|c| self.card_height(c, cw)).fold(0.0, f32::max);
            if y + rh > bottom && shown_rows > 0 {
                break;
            }
            for c in a..(a + 2).min(self.shown.len()) {
                let cx = x + (c - a) as f32 * (cw + gap);
                self.card(c, cx, y, cw, rh)?;
            }
            y += rh + gap;
            shown_rows += 1;
        }
        // Dots when the cards take more rows than fit.
        if shown_rows < pairs {
            let dot = 5.0 * s;
            let dx = x + w + 10.0 * s;
            for p in 0..pairs {
                let alpha = if (self.card_row..self.card_row + shown_rows).contains(&p) { 200 } else { 60 };
                self.rect(dx, top + p as f32 * dot * 2.4, dot, dot, dot / 2.0, crate::theme::ink(alpha))?;
            }
        }
        Ok(())
    }

    fn card(&mut self, c: usize, x: f32, y: f32, w: f32, h: f32) -> Result<()> {
        let s = self.scale;
        self.rect(x, y, w, h, CARD_RADIUS * s, crate::theme::ink(10))?;
        let col = self.shown[c].clone();
        // Title: a dot in the collection's color, the name, the count.
        let ty = y + 14.0 * s;
        let th = 18.0 * s;
        self.hover_fill(x + 8.0 * s, ty - 4.0 * s, w - 16.0 * s, th + 8.0 * s, Hit::Title(c), 8.0 * s)?;
        let dot = 8.0 * s;
        self.rect(x + 16.0 * s, ty + (th - dot) / 2.0, dot, dot, dot / 2.0, solid(col.color, 255))?;
        let name = match &self.editing {
            Some((e, text)) if *e == c => format!("{text}|"),
            _ => col.name.clone(),
        };
        let img = self.ink(&name, BODY, Weight::SemiBold, STRONG, w - 90.0 * s)?;
        self.put(&img, x + 32.0 * s, ty + (th - img.2) / 2.0)?;
        let count = self.ink(&col.apps.len().to_string(), CAPTION, Weight::Regular, FAINT, 60.0 * s)?;
        self.put(&count, x + w - 16.0 * s - count.1, ty + (th - count.2) / 2.0)?;
        let body = ty + th + 12.0 * s;
        // Dropping anywhere on the card puts the app at its end.
        self.drops.push(DropZone {
            area: (x, y, w, h),
            bar: (x + 2.0 * s, y + 10.0 * s, 3.0 * s, h - 20.0 * s),
            drop: Drop::Into { c, before: None },
        });
        if self.is_compact(c) {
            // Its first icons in a row, like a folder; a click opens it.
            // The whole card below the title opens it, even where the
            // row's taller neighbor leaves it empty.
            self.hover_fill(
                x + 8.0 * s,
                body - 6.0 * s,
                w - 16.0 * s,
                y + h - body - 2.0 * s,
                Hit::Expand(c),
                10.0 * s,
            )?;
            let icon = COMPACT_ICON * s;
            let fit = (((w - 32.0 * s) / (icon + 8.0 * s)).floor() as usize).max(1);
            let more = col.apps.len().saturating_sub(fit);
            let shown = if more > 0 { fit - 1 } else { fit };
            let mut ix = x + 16.0 * s;
            for app in col.apps.iter().take(shown) {
                self.put_icon(&app.target, ix, body, icon)?;
                ix += icon + 8.0 * s;
            }
            if more > 0 {
                let rest = col.apps.len() - shown;
                self.rect(ix, body, icon, icon, icon * 0.3, crate::theme::ink(22))?;
                let n = self.ink(&format!("+{rest}"), CAPTION, Weight::SemiBold, STRONG, icon)?;
                self.put(&n, ix + (icon - n.1) / 2.0, body + (icon - n.2) / 2.0)?;
            }
            return Ok(());
        }
        if col.apps.is_empty() {
            let hint = self.ink(tr(self.lang, Text::EmptyCollection), CAPTION, Weight::Regular, FAINT, w - 32.0 * s)?;
            self.put(&hint, x + 16.0 * s, body + 4.0 * s)?;
            return Ok(());
        }
        let cols = Self::tile_columns(w, s);
        let cell = (w - 24.0 * s) / cols as f32;
        let tile = TILE * s;
        let fits = self.shown_tiles(c, cols);
        // One row: when more apps wait, the last cell opens the rest.
        let more = col.apps.len() > fits;
        let take = if more { fits - 1 } else { fits };
        if more {
            let cx = x + 12.0 * s + take as f32 * cell;
            self.hover_fill(
                cx + 2.0 * s,
                body - 4.0 * s,
                cell - 4.0 * s,
                TILE_ROW * s + 6.0 * s,
                Hit::Expand(c),
                10.0 * s,
            )?;
            self.rect(cx + (cell - tile) / 2.0, body, tile, tile, tile * 0.3, crate::theme::ink(22))?;
            let n = self.ink(&format!("+{}", col.apps.len() - take), BODY, Weight::SemiBold, STRONG, tile)?;
            self.put(&n, cx + (cell - n.1) / 2.0, body + (tile - n.2) / 2.0)?;
            let label = self.ink(tr(self.lang, Text::ShowAll), CAPTION, Weight::Regular, SOFT, cell - 6.0 * s)?;
            self.put(&label, cx + (cell - label.1) / 2.0, body + tile + 5.0 * s)?;
        }
        for (i, app) in col.apps.iter().enumerate().take(take) {
            let cx = x + 12.0 * s + (i % cols) as f32 * cell;
            let cy = body + (i / cols) as f32 * (TILE_ROW + TILE_GAP) * s;
            self.hover_fill(
                cx + 2.0 * s,
                cy - 4.0 * s,
                cell - 4.0 * s,
                TILE_ROW * s + 6.0 * s,
                Hit::Tile(c, i),
                10.0 * s,
            )?;
            // The dragged app leaves a gap where it was.
            let dragged = self.drag.as_ref().is_some_and(|d| d.from == Some((c, app.at)));
            if !dragged {
                self.put_icon(&app.target, cx + (cell - tile) / 2.0, cy, tile)?;
                let img = self.ink(&app.name, CAPTION, Weight::Regular, STRONG, cell - 6.0 * s)?;
                self.put(&img, cx + (cell - img.1) / 2.0, cy + tile + 5.0 * s)?;
            }
            // Left half: before this app; right half: after it.
            let next = col.apps.get(i + 1).map(|a| a.at);
            let ch = TILE_ROW * s + 6.0 * s;
            self.drops.push(DropZone {
                area: (cx, cy - 4.0 * s, cell / 2.0, ch),
                bar: (cx, cy - 2.0 * s, 3.0 * s, ch - 4.0 * s),
                drop: Drop::Into { c, before: Some(app.at) },
            });
            self.drops.push(DropZone {
                area: (cx + cell / 2.0, cy - 4.0 * s, cell / 2.0, ch),
                bar: (cx + cell - 3.0 * s, cy - 2.0 * s, 3.0 * s, ch - 4.0 * s),
                drop: Drop::Into { c, before: next },
            });
        }
        Ok(())
    }

    /// The letters that jump into "All apps".
    fn render_letters(&mut self, x: f32, y: f32, w: f32) -> Result<()> {
        let s = self.scale;
        let label = tr(self.lang, Text::JumpToLetter).to_uppercase();
        let img = self.ink(&label, CAPTION, Weight::SemiBold, FAINT, w)?;
        self.put(&img, x, y)?;
        let names: Vec<&str> = self.apps.iter().map(|(n, _)| n.as_str()).collect();
        let present: Vec<char> = group_by_letter(&names)
            .into_iter()
            .filter_map(|l| if let ListLine::Header(h) = l { Some(h) } else { None })
            .collect();
        let letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
        let gap = 3.0 * s;
        let bw = ((w - gap * (letters.len() - 1) as f32) / letters.len() as f32).min(24.0 * s);
        let bh = 22.0 * s;
        let by = y + img.2 + 6.0 * s;
        for (i, ch) in letters.into_iter().enumerate() {
            let bx = x + i as f32 * (bw + gap);
            let fill = if self.hover == Some(Hit::Letter(ch)) { 44 } else { 10 };
            self.rect(bx, by, bw, bh, SMALL_RADIUS * s, crate::theme::ink(fill))?;
            // A letter no app starts with is dim and does nothing.
            let any = present.contains(&ch);
            if any {
                self.hit_box(bx, by, bw, bh, Hit::Letter(ch));
            }
            let t = self.ink(&ch.to_string(), CAPTION, Weight::Regular, if any { STRONG } else { 70 }, bw)?;
            self.put(&t, bx + (bw - t.1) / 2.0, by + (bh - t.2) / 2.0)?;
        }
        Ok(())
    }

    // --------------------------------------------------------------- lists

    /// Lines of the list `kind`, from `first`, that fit in `height`.
    fn lines_fitting(&self, kind: ListKind, first: usize, height: f32) -> usize {
        let s = self.scale;
        let mut used = 0.0;
        let mut n = 0;
        for i in first..self.list_len(kind) {
            let h = match (kind, self.lines.get(i)) {
                (ListKind::All, Some(ListLine::Header(_))) => 0.0,
                (ListKind::All, _) => LINE_APP,
                _ => ROW_H,
            } * s;
            if used + h > height {
                break;
            }
            used += h;
            n += 1;
        }
        n
    }

    /// The first line shown when the list is scrolled to its end: the
    /// last lines then fill the list's area exactly.
    fn last_first(&self, kind: ListKind) -> usize {
        let len = self.list_len(kind);
        let mut first = len;
        while first > 0 && self.lines_fitting(kind, first - 1, self.list_area) >= len - (first - 1) {
            first -= 1;
        }
        first
    }

    fn list_len(&self, kind: ListKind) -> usize {
        match kind {
            ListKind::All => self.lines.len(),
            ListKind::Collection(c) => self.shown.get(c).map_or(0, |c| c.apps.len()),
            ListKind::Recent => self.recent.len(),
        }
    }

    fn render_list(&mut self, x: f32, top: f32, w: f32, bottom: f32, kind: ListKind) -> Result<()> {
        let s = self.scale;
        self.list_area = bottom - top;
        self.list_first = self.list_first.min(self.last_first(kind));
        let fit = self.lines_fitting(kind, self.list_first, bottom - top);
        let mut y = top;
        for i in self.list_first..self.list_first + fit {
            match kind {
                ListKind::All => match self.lines[i] {
                    // The letter sits in a gutter beside its first app
                    // instead of taking a line of its own.
                    // A letter whose app is below the fold waits for it.
                    ListLine::Header(letter) if i + 1 < self.list_first + fit => self.letter_badge(letter, x, y)?,
                    ListLine::Header(_) => {}
                    ListLine::App(a) => {
                        let lh = LINE_APP * s;
                        let (name, target) = self.apps[a].clone();
                        if i == self.list_first {
                            // Scrolled into a group: keep its letter in sight.
                            self.letter_badge(letter_of(&name).to_ascii_uppercase(), x, y)?;
                        }
                        let g = LETTER_GUTTER * s;
                        self.app_row(&target, &name, None, x + g, y, w - g, lh - 2.0 * s, 26.0 * s, Hit::App(a))?;
                        y += lh;
                    }
                },
                ListKind::Collection(c) => {
                    let app = self.shown[c].apps[i].clone();
                    let rh = ROW_H * s;
                    let next = self.shown[c].apps.get(i + 1).map(|a| a.at);
                    self.drops.push(DropZone {
                        area: (x, y, w, rh / 2.0),
                        bar: (x, y - 1.5 * s, w, 3.0 * s),
                        drop: Drop::Into { c, before: Some(app.at) },
                    });
                    self.drops.push(DropZone {
                        area: (x, y + rh / 2.0, w, rh / 2.0),
                        bar: (x, y + rh - 1.5 * s, w, 3.0 * s),
                        drop: Drop::Into { c, before: next },
                    });
                    if self.drag.as_ref().is_some_and(|d| d.from == Some((c, app.at))) {
                        y += rh;
                        continue;
                    }
                    self.app_row(
                        &app.target,
                        &app.name,
                        None,
                        x,
                        y,
                        w,
                        ROW_H * s - 4.0 * s,
                        34.0 * s,
                        Hit::Tile(c, i),
                    )?;
                    y += ROW_H * s;
                }
                ListKind::Recent => {
                    let path = self.recent[i].path.clone();
                    self.recent_row(&path, x, y, w, ROW_H * s - 4.0 * s, Hit::Recent(i))?;
                    y += ROW_H * s;
                }
            }
        }
        // A thin scroll bar.
        let total = self.list_len(kind);
        if fit < total {
            let track = bottom - top;
            let bar_h = (track * fit as f32 / total as f32).max(24.0 * s);
            let bar_y = top + (track - bar_h) * self.list_first as f32 / (total - fit).max(1) as f32;
            self.rect(x + w + 8.0 * s, bar_y, 3.0 * s, bar_h, 1.5 * s, crate::theme::ink(70))?;
        }
        Ok(())
    }

    /// The accent badge of a letter of "All apps", beside the row at `y`.
    fn letter_badge(&mut self, letter: char, x: f32, y: f32) -> Result<()> {
        let s = self.scale;
        let side = 24.0 * s;
        let (bx, by) = (x + 4.0 * s, y + (LINE_APP * s - 2.0 * s - side) / 2.0);
        self.rect(bx, by, side, side, SMALL_RADIUS * s, crate::theme::active(150))?;
        let color = crate::theme::on_active();
        let img = self.image(&letter.to_string(), TEXT_FONT, BODY, Weight::SemiBold, color, side)?;
        self.put(&img, bx + (side - img.1) / 2.0, by + (side - img.2) / 2.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn app_row(
        &mut self,
        target: &str,
        name: &str,
        note: Option<&str>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        icon: f32,
        hit: Hit,
    ) -> Result<()> {
        let s = self.scale;
        self.hover_fill(x, y, w, h, hit, SMALL_RADIUS * s)?;
        self.put_icon(target, x + 10.0 * s, y + (h - icon) / 2.0, icon)?;
        let tx = x + 10.0 * s + icon + 12.0 * s;
        let img = self.ink(name, BODY, Weight::Regular, STRONG, w - (tx - x) - 10.0 * s)?;
        match note {
            Some(n) => {
                let b = self.ink(n, CAPTION, Weight::Regular, FAINT, w - (tx - x) - 10.0 * s)?;
                let ty = y + (h - img.2 - b.2) / 2.0;
                self.put(&img, tx, ty)?;
                self.put(&b, tx, ty + img.2)
            }
            None => self.put(&img, tx, y + (h - img.2) / 2.0),
        }
    }

    // --------------------------------------------------------------- Phases

    /// The phase drawn for tab `i` of the rail: from crescent to gibbous.
    fn tab_phase(tab: Tab) -> f64 {
        match tab {
            Tab::All => 0.5,
            Tab::Recent => 0.82,
            Tab::Collection(c) => 0.12 + (c % 5) as f64 * 0.075,
        }
    }

    fn tabs(&self) -> Vec<(Tab, String)> {
        let mut tabs = vec![(Tab::All, tr(self.lang, Text::Everything).to_string())];
        tabs.extend(self.shown.iter().enumerate().map(|(i, c)| (Tab::Collection(i), c.name.clone())));
        if self.cfg.recommended {
            tabs.push((Tab::Recent, tr(self.lang, Text::Continue).to_string()));
        }
        tabs
    }

    /// The same in Eclipse: how far the shadow is from the moon.
    fn tab_shadow(tab: Tab) -> i32 {
        match tab {
            Tab::All => 60,
            Tab::Recent => -90,
            Tab::Collection(c) => 130 - (c % 5) as i32 * 16,
        }
    }

    fn render_phases(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, h) = (self.width, self.height);
        let rail = PHASES_RAIL * s;
        self.rect(0.0, 0.0, rail, h, 0.0, crate::theme::ink(7))?;
        self.rect(rail, 0.0, 1.0, h, 0.0, crate::theme::ink(18))?;

        // The rail: one moon phase per tab, the user at the bottom.
        let b = BUTTON * s;
        let avatar_y = h - 22.0 * s - b;
        let mut y = 20.0 * s;
        let tab_h = 58.0 * s;
        for (tab, name) in self.tabs() {
            if y + tab_h > avatar_y - 8.0 * s {
                break;
            }
            let hit = Hit::Tab(tab);
            if let Tab::Collection(c) = tab {
                self.drops.push(DropZone {
                    area: (0.0, y, rail, tab_h),
                    bar: (6.0 * s, y + 4.0 * s, 3.0 * s, tab_h - 12.0 * s),
                    drop: Drop::Into { c, before: None },
                });
            }
            let on = self.tab == tab;
            if on {
                let fill = match crate::theme::style() {
                    ThemeLook::Classic => crate::theme::accent(60),
                    ThemeLook::Luar => crate::theme::accent(235),
                    // The corona around the tab's moon says it.
                    ThemeLook::Eclipse => crate::theme::ink(12),
                };
                self.rect(6.0 * s, y, rail - 12.0 * s, tab_h - 4.0 * s, CARD_RADIUS * s, fill)?;
                self.hit_box(6.0 * s, y, rail - 12.0 * s, tab_h - 4.0 * s, hit);
            } else {
                self.hover_fill(6.0 * s, y, rail - 12.0 * s, tab_h - 4.0 * s, hit, CARD_RADIUS * s)?;
            }
            let moon = 26.0 * s;
            let picture = match crate::theme::style() {
                ThemeLook::Eclipse if on => Moon::Total,
                ThemeLook::Eclipse => Moon::Partial(Self::tab_shadow(tab)),
                _ => Moon::Phase((Self::tab_phase(tab) * 100.0).round() as u32),
            };
            self.moon_picture(picture, (rail - moon) / 2.0, y + 6.0 * s, moon)?;
            let over = crate::theme::over_accent(on);
            let img = self.ink(&name, CAPTION, Weight::Regular, if on { STRONG } else { SOFT }, rail - 10.0 * s)?;
            drop(over);
            self.put(&img, (rail - img.1) / 2.0, y + 6.0 * s + moon + 4.0 * s)?;
            y += tab_h;
        }
        self.put_avatar((rail - b) / 2.0, avatar_y, b)?;

        // The chosen tab.
        let x = rail + 22.0 * s;
        let inner = w - x - 22.0 * s;
        let mut y = 22.0 * s;
        let title = match self.tab {
            Tab::All => tr(self.lang, Text::AllApps).to_string(),
            Tab::Recent => tr(self.lang, Text::Continue).to_string(),
            Tab::Collection(c) => self.shown[c].name.clone(),
        };
        self.search_box(x, y, inner)?;
        y += (SEARCH_H + 16.0) * s;
        let title = match (&self.editing, self.tab) {
            (Some((e, text)), Tab::Collection(c)) if *e == c => format!("{text}|"),
            _ => title,
        };
        let img =
            self.image(&title, DISPLAY_FONT, TITLE, Weight::SemiBold, crate::theme::ink(STRONG), inner - 40.0 * s)?;
        if let Tab::Collection(c) = self.tab {
            let dot = 9.0 * s;
            self.rect(x + 2.0 * s, y + (img.2 - dot) / 2.0, dot, dot, dot / 2.0, solid(self.shown[c].color, 255))?;
            self.hover_fill(x - 6.0 * s, y - 4.0 * s, img.1 + 34.0 * s, img.2 + 8.0 * s, Hit::Title(c), 8.0 * s)?;
            self.put(&img, x + 20.0 * s, y)?;
        } else {
            self.put(&img, x, y)?;
        }
        if !matches!(self.tab, Tab::Recent) {
            let label = format!("+ {}", tr(self.lang, Text::NewCollection));
            self.link(&label, x + inner, y, Hit::NewCollection)?;
        }
        y += img.2 + 14.0 * s;
        let footer = h - 22.0 * s - b;
        let kind = match self.tab {
            Tab::All => ListKind::All,
            Tab::Recent => ListKind::Recent,
            Tab::Collection(c) => ListKind::Collection(c),
        };
        if self.list_len(kind) == 0 {
            let text = match kind {
                ListKind::Recent => tr(self.lang, Text::NoRecommended),
                _ => tr(self.lang, Text::EmptyCollection),
            };
            let img = self.ink(text, BODY, Weight::Regular, FAINT, inner)?;
            self.put(&img, x, y + 6.0 * s)?;
        }
        self.render_list(x - 6.0 * s, y, inner + 6.0 * s, footer - 10.0 * s, kind)?;

        // Lock and power.
        let px = w - 22.0 * s - b;
        for (bx, hit, glyph) in [(px, Hit::Power, GLYPH_POWER), (px - b - 8.0 * s, Hit::Lock, GLYPH_LOCK)] {
            self.hover_fill(bx, footer, b, b, hit, SMALL_RADIUS * s)?;
            if self.hover != Some(hit) {
                self.rect(bx, footer, b, b, SMALL_RADIUS * s, crate::theme::ink(12))?;
            }
            self.glyph(glyph, 15.0, 230, bx, footer, b)?;
        }
        let user = self.user.clone();
        let img = self.ink(&user, BODY, Weight::SemiBold, STRONG, inner / 2.0)?;
        self.put(&img, x, footer + (b - img.2) / 2.0)
    }

    // -------------------------------------------------------------- Bismuth

    fn render_bismuth(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, h) = (self.width, self.height);
        let pad = 16.0 * s;
        let bar = BISMUTH_BAR * s;
        let (ar, ag, ab) = crate::theme::accent_rgb();

        // Top: settings, search, the user.
        let top = 12.0 * s;
        self.hover_fill(pad, top, bar, bar, Hit::Gear, 10.0 * s)?;
        self.glyph(GLYPH_SETTINGS, 15.0, 215, pad, top, bar)?;
        let avatar = 32.0 * s;
        let ax = w - pad - avatar;
        self.put_avatar(ax, top + (bar - avatar) / 2.0, avatar)?;
        let user = self.user.clone();
        let name = self.ink(&user, HEADING, Weight::Regular, STRONG, 220.0 * s)?;
        let nx = ax - 12.0 * s - name.1;
        self.put(&name, nx, top + (bar - name.2) / 2.0)?;
        let sx = pad + bar + 8.0 * s;
        let sw = (nx - 24.0 * s - sx).max(120.0 * s);
        self.hover_fill(sx, top, sw, bar, Hit::Search, 10.0 * s)?;
        self.glyph(GLYPH_SEARCH, 13.0, 190, sx + 4.0 * s, top, bar - 4.0 * s)?;
        let hint = self.ink(tr(self.lang, Text::SearchShort), BODY, Weight::Regular, SOFT, sw - bar)?;
        self.put(&hint, sx + bar, top + (bar - hint.2) / 2.0)?;

        // Bottom: apps or places, then the power actions.
        let foot = h - 10.0 * s - bar;
        let mut x = pad - 4.0 * s;
        for (places, glyph, text) in [(false, GLYPH_APPS, Text::Applications), (true, GLYPH_PLACES, Text::Places)] {
            let label = self.ink(tr(self.lang, text), BODY, Weight::Regular, STRONG, 200.0 * s)?;
            let bw = label.1 + bar + 10.0 * s;
            if self.places == places {
                self.rect(x, foot, bw, bar, SMALL_RADIUS * s, crate::theme::ink(16))?;
                self.hit_box(x, foot, bw, bar, Hit::Mode(places));
            } else {
                self.hover_fill(x, foot, bw, bar, Hit::Mode(places), 9.0 * s)?;
            }
            self.glyph(glyph, 14.0, 220, x + 4.0 * s, foot, bar - 4.0 * s)?;
            self.put(&label, x + bar, foot + (bar - label.2) / 2.0)?;
            x += bw + 6.0 * s;
        }
        let mut right = w - pad + 4.0 * s;
        let session = self.ink(tr(self.lang, Text::Session), BODY, Weight::Regular, STRONG, 200.0 * s)?;
        let chevron = 18.0 * s;
        let bw = session.1 + bar + chevron + 6.0 * s;
        right -= bw;
        self.hover_fill(right, foot, bw, bar, Hit::Session, 9.0 * s)?;
        self.glyph(GLYPH_SESSION, 14.0, 220, right + 4.0 * s, foot, bar - 4.0 * s)?;
        self.put(&session, right + bar, foot + (bar - session.2) / 2.0)?;
        self.glyph(GLYPH_CHEVRON, 9.0, 200, right + bar + session.1 + 2.0 * s, foot, chevron)?;
        for (i, action) in bismuth_actions().iter().enumerate().rev() {
            use shell_win::power::Action;
            let (glyph, text) = match action {
                Action::Sleep => (GLYPH_SLEEP, Text::Sleep),
                Action::Restart => (GLYPH_RESTART, Text::Restart),
                _ => (GLYPH_POWER, Text::ShutDown),
            };
            let label = self.ink(tr(self.lang, text), BODY, Weight::Regular, STRONG, 200.0 * s)?;
            let bw = label.1 + bar + 6.0 * s;
            right -= bw + 4.0 * s;
            if right < x + 8.0 * s {
                break;
            }
            self.hover_fill(right, foot, bw, bar, Hit::Act(i), 9.0 * s)?;
            self.glyph(glyph, 14.0, 220, right + 4.0 * s, foot, bar - 4.0 * s)?;
            self.put(&label, right + bar, foot + (bar - label.2) / 2.0)?;
        }

        // The list of collections on the right, an accent line before it.
        let body = top + bar + 14.0 * s;
        let bottom = foot - 12.0 * s;
        let side = BISMUTH_SIDE * s;
        let lx = w - pad - side;
        self.rect(lx - 12.0 * s, body, (1.5 * s).max(1.0), bottom - body, 0.0, argb(200, ar, ag, ab))?;
        let row = 38.0 * s;
        let mut y = body;
        let mut tabs: Vec<(Tab, String)> = Vec::new();
        if let Some(first) = self.shown.first() {
            tabs.push((Tab::Collection(0), first.name.clone()));
        }
        tabs.push((Tab::All, tr(self.lang, Text::AllApps).to_string()));
        let line_after = tabs.len();
        tabs.extend(self.shown.iter().enumerate().skip(1).map(|(i, c)| (Tab::Collection(i), c.name.clone())));
        if self.cfg.recommended {
            tabs.push((Tab::Recent, tr(self.lang, Text::Continue).to_string()));
        }
        for (n, (tab, name)) in tabs.into_iter().enumerate() {
            if n == line_after {
                y += 6.0 * s;
                self.rect(lx, y, side, (1.5 * s).max(1.0), 0.0, argb(200, ar, ag, ab))?;
                y += 10.0 * s;
            }
            if y + row > bottom {
                break;
            }
            let hit = Hit::Tab(tab);
            if self.tab == tab && !self.places {
                self.rect(lx, y, side, row - 4.0 * s, SMALL_RADIUS * s, crate::theme::ink(18))?;
                self.hit_box(lx, y, side, row - 4.0 * s, hit);
            } else {
                self.hover_fill(lx, y, side, row - 4.0 * s, hit, SMALL_RADIUS * s)?;
            }
            let mark = 22.0 * s;
            match tab {
                Tab::All => self.glyph(GLYPH_APPS, 13.0, 210, lx + 6.0 * s, y, row - 4.0 * s)?,
                Tab::Recent => self.glyph(GLYPH_RECENT, 13.0, 210, lx + 6.0 * s, y, row - 4.0 * s)?,
                Tab::Collection(c) => {
                    let dot = 9.0 * s;
                    let color = solid(self.shown[c].color, 255);
                    self.rect(
                        lx + 6.0 * s + (mark - dot) / 2.0,
                        y + (row - 4.0 * s - dot) / 2.0,
                        dot,
                        dot,
                        dot / 2.0,
                        color,
                    )?;
                    self.drops.push(DropZone {
                        area: (lx, y, side, row),
                        bar: (lx - 4.0 * s, y + 4.0 * s, 3.0 * s, row - 12.0 * s),
                        drop: Drop::Into { c, before: None },
                    });
                }
            }
            let name = match (&self.editing, tab) {
                (Some((e, text)), Tab::Collection(c)) if *e == c => format!("{text}|"),
                _ => name,
            };
            let img = self.ink(&name, HEADING, Weight::Regular, STRONG, side - mark - 24.0 * s)?;
            self.put(&img, lx + 14.0 * s + mark, y + (row - 4.0 * s - img.2) / 2.0)?;
            y += row;
        }
        if y + row <= bottom {
            let label = format!("+ {}", tr(self.lang, Text::NewCollection));
            self.link(&label, lx + side, y + 4.0 * s, Hit::NewCollection)?;
        }

        // The content: the chosen collection as a grid, a list, or places.
        let cx = pad;
        let cw = lx - 24.0 * s - cx;
        if self.places {
            return self.bismuth_places(cx, body, cw, bottom);
        }
        match self.tab {
            Tab::Collection(c) if c < self.shown.len() => self.bismuth_grid(c, cx, body, cw, bottom),
            Tab::Recent => {
                if self.recent.is_empty() {
                    let img = self.ink(tr(self.lang, Text::NoRecommended), BODY, Weight::Regular, FAINT, cw)?;
                    self.put(&img, cx + 8.0 * s, body + 8.0 * s)?;
                }
                self.render_list(cx, body, cw - 12.0 * s, bottom, ListKind::Recent)
            }
            _ => self.render_list(cx, body, cw - 12.0 * s, bottom, ListKind::All),
        }
    }

    /// A collection's apps as tiles: icon above, name below.
    fn bismuth_grid(&mut self, c: usize, x: f32, top: f32, w: f32, bottom: f32) -> Result<()> {
        let s = self.scale;
        let col = self.shown[c].clone();
        if col.apps.is_empty() {
            let img = self.ink(tr(self.lang, Text::EmptyCollection), BODY, Weight::Regular, FAINT, w)?;
            self.put(&img, x + 8.0 * s, top + 8.0 * s)?;
            self.drops.push(DropZone {
                area: (x, top, w, bottom - top),
                bar: (x, top, 3.0 * s, 60.0 * s),
                drop: Drop::Into { c, before: None },
            });
            return Ok(());
        }
        let cell_w = w / BISMUTH_COLS as f32;
        let cell_h = BISMUTH_CELL_H * s;
        self.grid_fit = (((bottom - top) / cell_h).floor() as usize).max(1);
        let rows = col.apps.len().div_ceil(BISMUTH_COLS);
        self.list_first = self.list_first.min(rows.saturating_sub(self.grid_fit));
        let icon = BISMUTH_ICON * s;
        let first = self.list_first * BISMUTH_COLS;
        let last = (first + self.grid_fit * BISMUTH_COLS).min(col.apps.len());
        for i in first..last {
            let app = &col.apps[i];
            let k = i - first;
            let tx = x + (k % BISMUTH_COLS) as f32 * cell_w;
            let ty = top + (k / BISMUTH_COLS) as f32 * cell_h;
            self.hover_fill(tx + 2.0 * s, ty, cell_w - 4.0 * s, cell_h - 6.0 * s, Hit::Tile(c, i), 8.0 * s)?;
            let next = col.apps.get(i + 1).map(|a| a.at);
            self.drops.push(DropZone {
                area: (tx, ty, cell_w / 2.0, cell_h),
                bar: (tx, ty + 6.0 * s, 3.0 * s, cell_h - 18.0 * s),
                drop: Drop::Into { c, before: Some(app.at) },
            });
            self.drops.push(DropZone {
                area: (tx + cell_w / 2.0, ty, cell_w / 2.0, cell_h),
                bar: (tx + cell_w - 3.0 * s, ty + 6.0 * s, 3.0 * s, cell_h - 18.0 * s),
                drop: Drop::Into { c, before: next },
            });
            if self.drag.as_ref().is_some_and(|d| d.from == Some((c, app.at))) {
                continue;
            }
            let (target, name) = (app.target.clone(), app.name.clone());
            self.put_icon(&target, tx + (cell_w - icon) / 2.0, ty + 14.0 * s, icon)?;
            let img = self.ink(&name, BODY, Weight::Regular, STRONG, cell_w - 12.0 * s)?;
            self.put(&img, tx + (cell_w - img.1) / 2.0, ty + 14.0 * s + icon + 8.0 * s)?;
        }
        // Past the last tile: appended at the end.
        self.drops.push(DropZone {
            area: (x, top, w, bottom - top),
            bar: (x, bottom - 3.0 * s, w, 3.0 * s),
            drop: Drop::Into { c, before: None },
        });
        // Move the catch-all zone first, so tiles win over it.
        let all = self.drops.pop();
        if let Some(z) = all {
            let at = self.drops.len() - (last - first) * 2;
            self.drops.insert(at, z);
        }
        if rows > self.grid_fit {
            let track = bottom - top;
            let bar_h = (track * self.grid_fit as f32 / rows as f32).max(24.0 * s);
            let span = (rows - self.grid_fit).max(1) as f32;
            let bar_y = top + (track - bar_h) * self.list_first as f32 / span;
            self.rect(x + w + 4.0 * s, bar_y, 3.0 * s, bar_h, 1.5 * s, crate::theme::ink(70))?;
        }
        Ok(())
    }

    /// Folders as tiles, then the files opened last.
    fn bismuth_places(&mut self, x: f32, top: f32, w: f32, bottom: f32) -> Result<()> {
        let s = self.scale;
        let cell_w = w / BISMUTH_COLS as f32;
        let cell_h = 100.0 * s;
        let icon = 40.0 * s;
        for (i, (target, text)) in PLACES.iter().enumerate() {
            let tx = x + (i % BISMUTH_COLS) as f32 * cell_w;
            let ty = top + (i / BISMUTH_COLS) as f32 * cell_h;
            self.hover_fill(tx + 2.0 * s, ty, cell_w - 4.0 * s, cell_h - 6.0 * s, Hit::Place(i), 8.0 * s)?;
            self.put_icon(target, tx + (cell_w - icon) / 2.0, ty + 12.0 * s, icon)?;
            let img = self.ink(tr(self.lang, *text), BODY, Weight::Regular, STRONG, cell_w - 12.0 * s)?;
            self.put(&img, tx + (cell_w - img.1) / 2.0, ty + 12.0 * s + icon + 8.0 * s)?;
        }
        let mut y = top + PLACES.len().div_ceil(BISMUTH_COLS) as f32 * cell_h + 8.0 * s;
        let title = self.ink(&tr(self.lang, Text::Continue).to_uppercase(), CAPTION, Weight::SemiBold, FAINT, w)?;
        self.put(&title, x + 8.0 * s, y)?;
        y += title.2 + 6.0 * s;
        if self.recent.is_empty() {
            let img = self.ink(tr(self.lang, Text::NoRecommended), BODY, Weight::Regular, FAINT, w)?;
            return self.put(&img, x + 8.0 * s, y + 4.0 * s);
        }
        let rh = 44.0 * s;
        for i in 0..self.recent.len() {
            if y + rh > bottom {
                break;
            }
            let path = self.recent[i].path.clone();
            self.recent_row(&path, x, y, w - 8.0 * s, rh - 4.0 * s, Hit::Recent(i))?;
            y += rh;
        }
        Ok(())
    }

    /// Lock, sign out and the rest of the session's actions.
    fn session_menu(&mut self) {
        use shell_win::power::Action;
        let lang = self.lang;
        let actions: Vec<Action> = shell_win::power::available()
            .into_iter()
            .filter(|a| matches!(a, Action::Lock | Action::SignOut | Action::Hibernate))
            .collect();
        let entries: Vec<(usize, &str, bool)> = actions
            .iter()
            .enumerate()
            .map(|(n, a)| {
                let text = match a {
                    Action::Lock => Text::Lock,
                    Action::SignOut => Text::SignOut,
                    _ => Text::Hibernate,
                };
                (CMD_POWER + n, tr(lang, text), true)
            })
            .collect();
        let m = build(&entries);
        let cmd = track(self.hwnd, m);
        if let Some(action) = cmd.checked_sub(CMD_POWER).and_then(|n| actions.get(n)).copied() {
            self.hide();
            shell_win::power::run(action);
        }
    }

    // --------------------------------------------------------------- input

    fn hit_at(&self, (px, py): (i32, i32)) -> Option<Hit> {
        let (x, y) = (px as f32, py as f32);
        self.hits.iter().rev().find(|(l, t, r, b, _)| x >= *l && x < *r && y >= *t && y < *b).map(|h| h.4)
    }

    /// The dragged app under the pointer and the bar where it would land.
    fn render_drag(&mut self) -> Result<()> {
        let Some(drag) = &self.drag else { return Ok(()) };
        let (target, at, over) = (drag.target.clone(), drag.at, drag.over);
        let s = self.scale;
        if let Some(zone) = self.drops.iter().rev().find(|z| Some(z.drop) == over) {
            let (bx, by, bw, bh) = zone.bar;
            let (r, g, b) = crate::theme::accent_rgb();
            self.rect(bx, by, bw, bh, 1.5 * s, argb(255, r, g, b))?;
        }
        let side = 40.0 * s;
        self.rect(
            at.0 as f32 - side / 2.0 - 6.0 * s,
            at.1 as f32 - side / 2.0 - 6.0 * s,
            side + 12.0 * s,
            side + 12.0 * s,
            12.0 * s,
            crate::theme::ink(30),
        )?;
        self.put_icon(&target, at.0 as f32 - side / 2.0, at.1 as f32 - side / 2.0, side)
    }

    /// Starts dragging the app under a press once the pointer has moved.
    fn begin_drag(&mut self, hit: Hit, at: (i32, i32)) -> bool {
        let (target, name, from) = match hit {
            Hit::Tile(c, i) => match self.shown.get(c).and_then(|col| col.apps.get(i)) {
                Some(app) => (app.target.clone(), app.name.clone(), Some((c, app.at))),
                None => return false,
            },
            Hit::App(i) => match self.apps.get(i) {
                Some((name, target)) => (target.clone(), name.clone(), None),
                None => return false,
            },
            _ => return false,
        };
        // From "All apps" in Orbit, the collections come back to drop on.
        if from.is_none() && !self.tabbed() {
            self.all = false;
        }
        self.drag = Some(Drag { target, name, from, at, over: None });
        self.hover = None;
        unsafe {
            windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd);
        }
        true
    }

    /// Where a drag over `at` (panel pixels) would land.
    fn drop_at(&self, at: (i32, i32)) -> Option<Drop> {
        let (x, y) = (at.0 as f32, at.1 as f32);
        if let Some(z) = self.drops.iter().rev().find(|z| {
            let (l, t, w, h) = z.area;
            x >= l && x < l + w && y >= t && y < t + h
        }) {
            return Some(z.drop);
        }
        // Outside the panel, over the dock.
        let dock = self.anchor.0?;
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x >= dock.left && p.x < dock.right && p.y >= dock.top && p.y < dock.bottom).then_some(Drop::Dock)
    }

    fn end_drag(&mut self, cancel: bool) {
        let Some(drag) = self.drag.take() else { return };
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
        let drop = if cancel { None } else { self.drop_at(drag.at) };
        match drop {
            Some(Drop::Into { c, before }) => {
                let mut cols = self.cfg.collections.clone();
                if place_at(&mut cols, drag.from, &drag.target, c, before) {
                    self.save(cols);
                    return;
                }
            }
            Some(Drop::Dock) => {
                self.requests.push(Request::PinToDock { path: drag.target, name: drag.name });
            }
            None => {}
        }
        self.render();
    }

    fn on_mouse_move(&mut self, pt: (i32, i32)) {
        if let Some(drag) = self.drag.as_mut() {
            drag.at = pt;
            let over = self.drop_at(pt);
            if let Some(d) = self.drag.as_mut() {
                d.over = over;
            }
            self.render();
            return;
        }
        if let Some((hit, from)) = self.press {
            if (pt.0 - from.0).abs().max((pt.1 - from.1).abs()) >= DRAG_START && self.begin_drag(hit, pt) {
                self.press = None;
                self.render();
                return;
            }
        }
        // Drawing under a still mouse sends a move too: the keyboard's
        // choice stays until the mouse really moves.
        if std::mem::replace(&mut self.mouse, pt) == pt {
            return;
        }
        let hit = self.hit_at(pt);
        if hit != self.hover || std::mem::take(&mut self.keyed) {
            self.hover = hit;
            self.render();
        }
    }

    /// Switches Orbit to the "All apps" list (Phases: its "All" tab).
    pub fn show_all_apps(&mut self) {
        self.places = false;
        if self.tabbed() {
            self.tab = Tab::All;
        } else {
            self.all = true;
        }
        self.list_first = 0;
        self.hover = None;
        if self.lines.is_empty() {
            self.rebuild_lines();
        }
        self.render();
    }

    /// Opens "All apps" at the first app under `letter`.
    fn jump_to(&mut self, letter: char) {
        self.show_all_apps();
        let at = self
            .lines
            .iter()
            .position(|l| matches!(l, ListLine::Header(h) if *h >= letter && (letter == '#' || *h != '#')))
            .unwrap_or(0);
        self.list_first = at;
        self.render();
    }

    /// Moves the keyboard's choice to box `i` of the last render.
    fn choose(&mut self, i: usize) {
        self.hover = self.hits.get(i).map(|h| h.4);
        self.keyed = true;
        self.render();
    }

    fn areas(&self) -> Vec<lunar_core::focus::Area> {
        self.hits.iter().map(|h| (h.0, h.1, h.2, h.3)).collect()
    }

    /// The box of the keyboard's choice, once there is one.
    fn chosen(&self) -> Option<usize> {
        let hover = self.hover.filter(|_| self.keyed)?;
        self.hits.iter().position(|h| h.4 == hover)
    }

    /// The first thing worth opening: an app, else whatever comes first.
    fn first_choice(&self) -> Option<usize> {
        let find = |wanted: &dyn Fn(Hit) -> bool| self.hits.iter().position(|h| wanted(h.4));
        find(&|h| matches!(h, Hit::Tile(..)))
            .or_else(|| find(&|h| matches!(h, Hit::App(_) | Hit::Recent(_) | Hit::Place(_))))
            .or_else(|| find(&|_| true))
    }

    /// An arrow key: the nearest box that way, scrolling what scrolls.
    fn step(&mut self, direction: Direction) {
        let Some(from) = self.chosen() else {
            if let Some(i) = self.first_choice() {
                self.choose(i);
            }
            return;
        };
        let hit = self.hits[from].4;
        let mut next = lunar_core::focus::towards(&self.areas(), from, direction);
        let leaves = next.is_none_or(|i| self.hits[i].4.area() != hit.area());
        let vertical = matches!(direction, Direction::Up | Direction::Down);
        if vertical && leaves && hit.scrolls() {
            let before = (self.list_first, self.card_row);
            self.on_wheel(if direction == Direction::Up { 120 } else { -120 });
            if before != (self.list_first, self.card_row) {
                // The boxes moved: go on from the same one, or from the
                // edge it left through.
                next = match self.chosen() {
                    Some(i) => lunar_core::focus::towards(&self.areas(), i, direction),
                    None => {
                        let same = |h: &(f32, f32, f32, f32, Hit)| h.4.area() == hit.area();
                        match direction {
                            Direction::Up => self.hits.iter().rposition(same),
                            _ => self.hits.iter().position(same),
                        }
                    }
                };
            }
        }
        if let Some(i) = next {
            self.choose(i);
        }
    }

    /// Tab: the first box of the next part of the menu.
    fn next_area(&mut self, back: bool) {
        let groups: Vec<u8> = self.hits.iter().map(|h| h.4.area()).collect();
        if let Some(i) = lunar_core::focus::next_group(&groups, self.chosen(), back) {
            self.choose(i);
        }
    }

    fn on_click(&mut self, pt: (i32, i32)) {
        let hit = self.hit_at(pt);
        self.act(hit);
    }

    /// What a click on `hit`, or Enter on it, does.
    fn act(&mut self, hit: Option<Hit>) {
        if self.editing.is_some() && !matches!(hit, Some(Hit::Title(_))) {
            self.commit_rename();
        }
        // A click anywhere but the opened collection closes it.
        if let Some(open) = self.opened {
            let inside = matches!(hit, Some(Hit::Tile(c, _)) | Some(Hit::Title(c)) if c == open);
            if !inside {
                self.opened = None;
                if !matches!(hit, Some(Hit::Expand(_))) {
                    self.render();
                }
            }
        }
        let Some(hit) = hit else { return };
        match hit {
            Hit::Expand(c) => {
                self.opened = Some(c);
                self.render();
            }
            Hit::Search => {
                self.hide();
                self.requests.push(Request::Search(String::new()));
            }
            Hit::NewCollection => self.add_collection(None),
            Hit::AllApps => self.show_all_apps(),
            Hit::Back => {
                self.all = false;
                self.hover = None;
                self.render();
            }
            Hit::Letter(ch) => self.jump_to(ch),
            Hit::Tab(tab) => {
                self.tab = tab;
                self.places = false;
                self.list_first = 0;
                if tab == Tab::All && self.lines.is_empty() {
                    self.rebuild_lines();
                }
                self.render();
            }
            Hit::Title(c) => self.start_rename(c),
            Hit::Tile(c, i) => {
                if let Some(app) = self.shown.get(c).and_then(|col| col.apps.get(i)).cloned() {
                    self.hide();
                    open(&app.target);
                }
            }
            Hit::App(i) => {
                if let Some((_, target)) = self.apps.get(i).cloned() {
                    self.hide();
                    open(&target);
                }
            }
            Hit::Recent(i) => {
                if let Some(item) = self.recent.get(i).cloned() {
                    self.hide();
                    open(&item.path);
                }
            }
            Hit::Lock => {
                self.hide();
                shell_win::power::run(shell_win::power::Action::Lock);
            }
            Hit::Avatar => self.avatar_menu(),
            Hit::Gear => {
                self.hide();
                self.requests.push(Request::Settings);
            }
            Hit::Mode(places) => {
                self.places = places;
                self.list_first = 0;
                if places {
                    self.load_recent();
                }
                self.render();
            }
            Hit::Place(i) => {
                self.hide();
                open(PLACES[i].0);
            }
            Hit::Act(i) => {
                if let Some(action) = bismuth_actions().get(i).copied() {
                    self.hide();
                    shell_win::power::run(action);
                }
            }
            Hit::Session => self.session_menu(),
            Hit::Power => {
                if power_menu(self.hwnd, self.lang, true) {
                    self.hide();
                    self.requests.push(Request::Settings);
                }
            }
        }
    }

    /// The collections as a submenu, each entry `CMD_COLLECTION + n`,
    /// `skip` grayed, and "New collection" last.
    fn collections_submenu(&self, skip: Option<usize>) -> HMENU {
        let Ok(sub) = (unsafe { CreatePopupMenu() }) else { return HMENU::default() };
        for (n, col) in self.cfg.collections.iter().enumerate() {
            let t = shell_win::wide(&col.name);
            let flags = if skip == Some(n) { MF_STRING | MF_GRAYED } else { MF_STRING };
            unsafe {
                let _ = AppendMenuW(sub, flags, CMD_COLLECTION + n, PCWSTR(t.as_ptr()));
            }
        }
        let t = shell_win::wide(&format!("+ {}", tr(self.lang, Text::NewCollection)));
        unsafe {
            let _ = AppendMenuW(sub, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(sub, MF_STRING, CMD_NEW, PCWSTR(t.as_ptr()));
        }
        sub
    }

    fn on_right_click(&mut self, pt: (i32, i32)) {
        self.commit_rename();
        let lang = self.lang;
        // In Bismuth a collection's row in the list stands for its title.
        let hit = self.hit_at(pt).map(|h| match h {
            Hit::Tab(Tab::Collection(c)) if self.bismuth() => Hit::Title(c),
            h => h,
        });
        match hit {
            Some(Hit::Tile(c, i)) => {
                let Some(app) = self.shown.get(c).and_then(|col| col.apps.get(i)).cloned() else { return };
                let last = i + 1 == self.shown[c].apps.len();
                let m = build(&[
                    (CMD_OPEN, tr(lang, Text::Open), true),
                    (0, "", true),
                    (CMD_FIRST, tr(lang, Text::MoveToFront), i > 0),
                    (CMD_LEFT, tr(lang, Text::MoveLeft), i > 0),
                    (CMD_RIGHT, tr(lang, Text::MoveRight), !last),
                ]);
                let sub = self.collections_submenu(Some(c));
                let label = shell_win::wide(tr(lang, Text::MoveTo));
                unsafe {
                    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, PCWSTR(label.as_ptr()));
                }
                build_into(
                    m,
                    &[
                        (CMD_REMOVE, tr(lang, Text::RemoveFromCollection), true),
                        (0, "", true),
                        (CMD_PIN_DOCK, tr(lang, Text::PinToDock), true),
                    ],
                );
                let cmd = track(self.hwnd, m);
                let mut cols = self.cfg.collections.clone();
                let at = app.at;
                // The shown neighbor's place, for moves past hidden apps.
                let neighbor = |d: isize| i.checked_add_signed(d).and_then(|j| self.shown[c].apps.get(j)).map(|a| a.at);
                let changed = match cmd {
                    CMD_OPEN => {
                        self.hide();
                        open(&app.target);
                        return;
                    }
                    CMD_PIN_DOCK => {
                        self.requests.push(Request::PinToDock { path: app.target, name: app.name });
                        return;
                    }
                    CMD_FIRST => move_app(&mut cols, c, at, PinMove::First),
                    CMD_LEFT | CMD_RIGHT => {
                        let d = if cmd == CMD_LEFT { -1 } else { 1 };
                        match neighbor(d) {
                            Some(other) => {
                                cols[c].apps.swap(at, other);
                                true
                            }
                            None => false,
                        }
                    }
                    CMD_REMOVE => move_app(&mut cols, c, at, PinMove::Unpin),
                    CMD_NEW => {
                        let n = new_collection(&mut cols, tr(lang, Text::NewCollection));
                        move_to(&mut cols, c, at, n);
                        self.save(cols);
                        self.start_rename(n);
                        return;
                    }
                    n if (CMD_COLLECTION..CMD_COLOR).contains(&n) => move_to(&mut cols, c, at, n - CMD_COLLECTION),
                    _ => false,
                };
                if changed {
                    self.save(cols);
                }
            }
            Some(Hit::Title(c)) => {
                let count = self.cfg.collections.len();
                let compact = self.cfg.collections.get(c).is_some_and(|col| col.compact);
                let m = build(&[
                    (CMD_RENAME, tr(lang, Text::Rename), true),
                    (CMD_COMPACT, tr(lang, if compact { Text::Expand } else { Text::Compact }), !self.tabbed()),
                ]);
                let Ok(colors) = (unsafe { CreatePopupMenu() }) else { return };
                let names = ["Azul", "Âmbar", "Menta", "Rosa", "Lavanda", "Pêssego"];
                let names_en = ["Blue", "Amber", "Mint", "Pink", "Lavender", "Peach"];
                for (n, name) in names.iter().enumerate() {
                    let t = shell_win::wide(if lang == Lang::PtBr { name } else { names_en[n] });
                    unsafe {
                        let _ = AppendMenuW(colors, MF_STRING, CMD_COLOR + n, PCWSTR(t.as_ptr()));
                    }
                }
                let label = shell_win::wide(tr(lang, Text::Color));
                unsafe {
                    let _ = AppendMenuW(m, MF_POPUP, colors.0 as usize, PCWSTR(label.as_ptr()));
                }
                build_into(
                    m,
                    &[
                        (CMD_EARLIER, tr(lang, Text::MoveUp), c > 0),
                        (CMD_LATER, tr(lang, Text::MoveDown), c + 1 < count),
                        (0, "", true),
                        (CMD_DELETE, tr(lang, Text::DeleteCollection), true),
                    ],
                );
                let cmd = track(self.hwnd, m);
                let mut cols = self.cfg.collections.clone();
                let changed = match cmd {
                    CMD_RENAME => {
                        self.start_rename(c);
                        return;
                    }
                    CMD_COMPACT => {
                        cols[c].compact = !cols[c].compact;
                        self.opened = None;
                        true
                    }
                    CMD_EARLIER => move_collection(&mut cols, c, -1),
                    CMD_LATER => move_collection(&mut cols, c, 1),
                    CMD_DELETE => {
                        cols.remove(c);
                        true
                    }
                    n if (CMD_COLOR..CMD_COLOR + COLLECTION_COLORS.len()).contains(&n) => {
                        cols[c].color = COLLECTION_COLORS[n - CMD_COLOR].to_string();
                        true
                    }
                    _ => false,
                };
                if changed {
                    if let Tab::Collection(t) = self.tab {
                        self.tab = match cmd {
                            CMD_EARLIER if t == c => Tab::Collection(c - 1),
                            CMD_LATER if t == c => Tab::Collection(c + 1),
                            CMD_DELETE => Tab::Collection(t.min(cols.len().saturating_sub(1))),
                            _ => self.tab,
                        };
                        if cols.is_empty() {
                            self.tab = Tab::All;
                        }
                    }
                    self.save(cols);
                }
            }
            Some(Hit::App(i)) => {
                let Some((name, target)) = self.apps.get(i).cloned() else { return };
                let m = build(&[(CMD_OPEN, tr(lang, Text::Open), true), (0, "", true)]);
                let sub = self.collections_submenu(None);
                let label = shell_win::wide(tr(lang, Text::AddTo));
                unsafe {
                    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, PCWSTR(label.as_ptr()));
                }
                build_into(m, &[(CMD_PIN_DOCK, tr(lang, Text::PinToDock), true)]);
                let cmd = track(self.hwnd, m);
                let mut cols = self.cfg.collections.clone();
                match cmd {
                    CMD_OPEN => {
                        self.hide();
                        open(&target);
                    }
                    CMD_PIN_DOCK => self.requests.push(Request::PinToDock { path: target, name }),
                    CMD_NEW => {
                        let n = new_collection(&mut cols, tr(lang, Text::NewCollection));
                        add_to(&mut cols, n, &target);
                        self.save(cols);
                        self.start_rename(n);
                    }
                    n if (CMD_COLLECTION..CMD_COLOR).contains(&n) && add_to(&mut cols, n - CMD_COLLECTION, &target) => {
                        self.save(cols);
                    }
                    _ => {}
                }
            }
            Some(Hit::Recent(i)) => {
                let Some(item) = self.recent.get(i).cloned() else { return };
                let m = build(&[
                    (CMD_OPEN, tr(lang, Text::Open), true),
                    (CMD_LOCATION, tr(lang, Text::OpenFileLocation), true),
                ]);
                match track(self.hwnd, m) {
                    CMD_OPEN => {
                        self.hide();
                        open(&item.path);
                    }
                    CMD_LOCATION => {
                        self.hide();
                        launch::show_in_folder(&item.path);
                    }
                    _ => {}
                }
            }
            _ => {
                let m = build(&[(CMD_NEW, &format!("+ {}", tr(lang, Text::NewCollection)), true)]);
                if track(self.hwnd, m) == CMD_NEW {
                    self.add_collection(None);
                }
            }
        }
    }

    /// A new, empty collection, named at once.
    fn add_collection(&mut self, app: Option<&str>) {
        let mut cols = self.cfg.collections.clone();
        let n = new_collection(&mut cols, tr(self.lang, Text::NewCollection));
        if let Some(target) = app {
            add_to(&mut cols, n, target);
        }
        self.save(cols);
        if self.tabbed() {
            self.places = false;
            self.tab = Tab::Collection(n);
        } else {
            self.all = false;
            // Show the row holding the new card.
            self.card_row = n / 2;
        }
        self.start_rename(n);
    }

    fn start_rename(&mut self, c: usize) {
        if let Some(col) = self.cfg.collections.get(c) {
            self.editing = Some((c, col.name.clone()));
            if self.tabbed() {
                self.tab = Tab::Collection(c);
            }
            self.render();
        }
    }

    fn commit_rename(&mut self) {
        let Some((c, text)) = self.editing.take() else { return };
        let name = text.trim().to_string();
        if name.is_empty() || self.cfg.collections.get(c).is_none_or(|col| col.name == name) {
            self.render();
            return;
        }
        let mut cols = self.cfg.collections.clone();
        cols[c].name = name;
        self.save(cols);
    }

    fn on_wheel(&mut self, delta: i16) {
        let up = delta > 0;
        if self.bismuth() && !self.places {
            if let Tab::Collection(c) = self.tab {
                // The grid scrolls a row at a time.
                let rows = self.shown.get(c).map_or(0, |col| col.apps.len()).div_ceil(BISMUTH_COLS);
                let max = rows.saturating_sub(self.grid_fit);
                let next = if up { self.list_first.saturating_sub(1) } else { (self.list_first + 1).min(max) };
                if next != self.list_first {
                    self.list_first = next;
                    self.render();
                }
                return;
            }
        }
        if self.bismuth() && self.places {
            return;
        }
        let list = if self.tabbed() {
            Some(match self.tab {
                Tab::All => ListKind::All,
                Tab::Recent => ListKind::Recent,
                Tab::Collection(c) => ListKind::Collection(c),
            })
        } else if self.all {
            Some(ListKind::All)
        } else {
            None
        };
        match list {
            Some(kind) => {
                let max = self.last_first(kind);
                let next = if up {
                    self.list_first.saturating_sub(WHEEL_LINES)
                } else {
                    (self.list_first + WHEEL_LINES).min(max)
                };
                if next != self.list_first {
                    self.list_first = next;
                    self.render();
                }
            }
            None => {
                let pairs = self.shown.len().div_ceil(2);
                let next =
                    if up { self.card_row.saturating_sub(1) } else { (self.card_row + 1).min(pairs.saturating_sub(1)) };
                if next != self.card_row {
                    self.card_row = next;
                    self.render();
                }
            }
        }
    }

    fn on_char(&mut self, unit: u16) {
        if let Some((_, text)) = self.editing.as_mut() {
            match unit {
                0x08 => {
                    text.pop();
                }
                u if u < 0x20 || (0xD800..=0xDFFF).contains(&u) => return,
                u => {
                    if text.chars().count() < 40 {
                        text.push_str(&String::from_utf16_lossy(&[u]));
                    }
                }
            }
            self.render();
            return;
        }
        // Typing starts a search in the launcher, with the first letter.
        if unit < 0x20 || unit == 0x7F || (0xD800..=0xDFFF).contains(&unit) {
            return;
        }
        let text = String::from_utf16_lossy(&[unit]);
        self.hide();
        self.requests.push(Request::Search(text));
    }

    fn on_key(&mut self, vk: u16) -> bool {
        if vk == VK_RETURN.0 && self.editing.is_some() {
            self.commit_rename();
            return true;
        }
        if self.editing.is_none() && self.drag.is_none() {
            let direction = match vk {
                k if k == VK_LEFT.0 => Some(Direction::Left),
                k if k == VK_RIGHT.0 => Some(Direction::Right),
                k if k == VK_UP.0 => Some(Direction::Up),
                k if k == VK_DOWN.0 => Some(Direction::Down),
                _ => None,
            };
            if let Some(direction) = direction {
                self.step(direction);
                return true;
            }
            if vk == VK_TAB.0 {
                self.next_area(unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                return true;
            }
            if vk == VK_RETURN.0 && self.chosen().is_some() {
                self.act(self.hover);
                return true;
            }
        }
        if vk != VK_ESCAPE.0 {
            return false;
        }
        if self.drag.is_some() {
            self.end_drag(true);
            return true;
        }
        if self.editing.take().is_some() {
            self.render();
        } else if self.all {
            self.all = false;
            self.render();
        } else {
            self.hide();
        }
        true
    }

    // ------------------------------------------------------------- plumbing

    pub fn apply_config(&mut self, cfg: StartConfig, lang: Lang) {
        let look = cfg.style != self.cfg.style || cfg.recommended != self.cfg.recommended || lang != self.lang;
        let changed = cfg != self.cfg || lang != self.lang;
        if lang != self.lang {
            // Windows' tools are named in Lunar's language: list them again.
            self.apps_at = None;
        }
        self.cfg = cfg;
        self.lang = lang;
        if !changed {
            return;
        }
        self.apply_tint();
        if self.cfg.style != StartStyle::Bismuth {
            self.places = false;
        }
        self.texts.clear();
        self.resolve();
        if look && self.visible {
            self.hide();
        } else {
            self.render();
        }
    }

    pub fn on_display_change(&mut self) {
        self.icons.clear();
        self.hide();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_CHAR => self.on_char(wparam.0 as u16),
            WM_KEYDOWN => {
                if !self.on_key(wparam.0 as u16) {
                    return None;
                }
            }
            WM_ACTIVATE | WM_ACTIVATEAPP => {
                let lost = if msg == WM_ACTIVATE { wparam.0 & 0xFFFF == 0 } else { wparam.0 == 0 };
                if lost && self.visible {
                    self.hide();
                }
                return None;
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                if crate::motion::finish(self.hwnd) {
                    self.release();
                }
            }
            WM_TIMER if wparam.0 == TIMER_SETTLE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_SETTLE);
                }
                self.sliding = false;
                self.shape();
            }
            WM_TIMER if wparam.0 == TIMER_CLOCK => {
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_CLOCK, sysinfo::ms_until_next(false) + 15, None);
                }
                self.render();
            }
            WM_MOUSEMOVE => self.on_mouse_move(self.panel_point(lparam)),
            WM_LBUTTONDOWN => {
                let pt = self.panel_point(lparam);
                self.press = self.hit_at(pt).filter(|h| matches!(h, Hit::Tile(..) | Hit::App(_))).map(|h| (h, pt));
            }
            WM_LBUTTONUP => {
                self.press = None;
                if self.drag.is_some() {
                    self.end_drag(false);
                } else {
                    self.on_click(self.panel_point(lparam));
                }
            }
            windows::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED if self.drag.is_some() => self.end_drag(true),
            WM_RBUTTONUP => self.on_right_click(self.panel_point(lparam)),
            WM_MOUSEWHEEL => self.on_wheel(((wparam.0 >> 16) & 0xFFFF) as u16 as i16),
            WM_START_APPS => {
                // SAFETY: posted by `post_box` with a leaked `Box<Vec<(String, String)>>`.
                let mut list = *unsafe { Box::from_raw(lparam.0 as *mut Vec<(String, String)>) };
                list.retain(|(name, _)| !name.trim().is_empty() && !crate::launcher::is_noise(name));
                self.apps = list;
                self.apps_at = Some(Instant::now());
                self.apps_loading = false;
                self.resolve();
                if self.visible {
                    self.rebuild_lines();
                    self.render();
                } else {
                    self.lines = Vec::new();
                }
            }
            WM_START_RECENT => {
                // SAFETY: posted by `post_box` with a leaked `Box<Vec<RecentItem>>`.
                let items = *unsafe { Box::from_raw(lparam.0 as *mut Vec<recent::RecentItem>) };
                self.recent_loading = false;
                if self.visible {
                    self.recent = items;
                    self.render();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// Which list a scrolling list shows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ListKind {
    All,
    Recent,
    Collection(usize),
}

fn open(target: &str) {
    if !launch::open(target, None) {
        log::warn!("start menu: could not open {target}");
    }
}

/// A new popup menu with `entries` (see [`build_into`]).
/// Bismuth's power buttons: sleep (where the PC has it), restart, shut down.
fn bismuth_actions() -> &'static [shell_win::power::Action] {
    use shell_win::power::Action;
    static ACTIONS: std::sync::OnceLock<Vec<Action>> = std::sync::OnceLock::new();
    ACTIONS.get_or_init(|| {
        shell_win::power::available()
            .into_iter()
            .filter(|a| matches!(a, Action::Sleep | Action::Restart | Action::ShutDown))
            .collect()
    })
}

fn build(entries: &[(usize, &str, bool)]) -> HMENU {
    let m = unsafe { CreatePopupMenu() }.unwrap_or_default();
    build_into(m, entries)
}

/// Appends `entries` to `m`: `(0, "", _)` is a line; a false flag grays
/// the entry.
fn build_into(m: HMENU, entries: &[(usize, &str, bool)]) -> HMENU {
    for (cmd, text, enabled) in entries {
        let t = shell_win::wide(text);
        unsafe {
            if *cmd == 0 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            } else {
                let flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                let _ = AppendMenuW(m, flags, *cmd, PCWSTR(t.as_ptr()));
            }
        }
    }
    m
}

/// Shows `m` at the mouse, destroys it (submenus too) and returns the
/// chosen command, or 0.
fn track(hwnd: HWND, m: HMENU) -> usize {
    if m.is_invalid() {
        return 0;
    }
    let mut cursor = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(hwnd);
        let r =
            TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTBUTTON | TPM_BOTTOMALIGN, cursor.x, cursor.y, None, hwnd, None);
        let _ = DestroyMenu(m);
        r.0 as usize
    }
}

/// The power options, like the Start menu's, at the mouse. With
/// `settings`, a last entry opens Lunar's settings; returns true if it was
/// chosen. Shared with the dock's Windows button.
pub fn power_menu(hwnd: HWND, lang: Lang, settings: bool) -> bool {
    use shell_win::power::Action;
    let Ok(m) = (unsafe { CreatePopupMenu() }) else { return false };
    let actions = shell_win::power::available();
    let mut separated = false;
    for (n, action) in actions.iter().enumerate() {
        let text = match action {
            Action::Lock => Text::Lock,
            Action::SignOut => Text::SignOut,
            Action::Sleep => Text::Sleep,
            Action::Hibernate => Text::Hibernate,
            Action::Restart => Text::Restart,
            Action::ShutDown => Text::ShutDown,
        };
        let t = shell_win::wide(tr(lang, text));
        unsafe {
            // A line between the session actions and the power ones.
            if !separated && !matches!(action, Action::Lock | Action::SignOut) {
                separated = true;
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(m, MF_STRING, CMD_POWER + n, PCWSTR(t.as_ptr()));
        }
    }
    let label = shell_win::wide(tr(lang, Text::LunarSettings));
    if settings {
        unsafe {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(m, MF_STRING, CMD_LUNAR_SETTINGS, PCWSTR(label.as_ptr()));
        }
    }
    let cmd = track(hwnd, m);
    if cmd == CMD_LUNAR_SETTINGS {
        return true;
    }
    if let Some(action) = cmd.checked_sub(CMD_POWER).and_then(|i| actions.get(i)) {
        shell_win::power::run(*action);
    }
    false
}

impl StartMenu {
    /// A mouse position in the panel's own pixels.
    fn panel_point(&self, lparam: LPARAM) -> (i32, i32) {
        let (x, y) = point(lparam);
        (x - self.base.0 as i32, y - self.base.1 as i32)
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32)
}

/// Hands `value` to the UI thread; dropped here if the window is gone.
fn post_box<T>(hwnd: isize, msg: u32, value: T) {
    let raw = Box::into_raw(Box::new(value));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: the message was not queued, so nobody else owns `raw`.
        drop(unsafe { Box::from_raw(raw) });
    }
}
