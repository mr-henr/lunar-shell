//! The Lunar Start menu: a search box that hands off to the launcher,
//! pinned apps the user arranges, "All apps" by letter, recently opened
//! files, folder shortcuts and the power options.
//!
//! Opened by the Windows key (`shell.win_key = "menu"`) and by the dock's
//! Windows button. Like the launcher it takes the focus and closes as soon
//! as another window has it. Changes to the pins are handed to the app,
//! which saves them; the menu never writes the settings file itself.

use lunar_core::config::{StartConfig, START_COLUMNS};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::start::{group_by_letter, is_pinned, move_pin, place, ListLine, PinMove};
use shell_win::{apps, icons, launch, recent, windows_list};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, KillTimer, PostMessageW,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TrackPopupMenu, HWND_TOPMOST, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTBUTTON, TPM_RETURNCMD, WM_ACTIVATE,
    WM_ACTIVATEAPP, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

/// A worker thread listed the installed apps (`lparam`: `Box<Vec<(String, String)>>`).
pub const WM_START_APPS: u32 = WM_APP + 80;
/// A worker thread read the recent files (`lparam`: `Box<Vec<recent::RecentItem>>`).
pub const WM_START_RECENT: u32 = WM_APP + 81;

const TIMER_FOCUS: usize = 80;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);
/// A toggle this soon after closing is the click that closed it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
const APPS_TTL: Duration = Duration::from_secs(120);
const RECENT_SHOWN: usize = 6;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_SEARCH: char = '\u{E721}';
const GLYPH_POWER: char = '\u{E7E8}';
const GLYPH_CHEVRON_RIGHT: char = '\u{E76C}';
const GLYPH_CHEVRON_LEFT: char = '\u{E76B}';
const GLYPH_FILE: char = '\u{E8A5}';
const GLYPH_DOWNLOAD: char = '\u{E896}';
const GLYPH_PICTURE: char = '\u{EB9F}';
const GLYPH_SETTINGS: char = '\u{E713}';

// Layout in device-independent pixels; multiplied by the DPI scale.
const PAD: f32 = 28.0;
const SEARCH_H: f32 = 40.0;
const HEADER_H: f32 = 30.0;
const CELL_W: f32 = 100.0;
const CELL_H: f32 = 90.0;
const PIN_ICON: f32 = 36.0;
const REC_H: f32 = 54.0;
const FOOTER_H: f32 = 68.0;
const LINE_APP: f32 = 42.0;
const LINE_HEADER: f32 = 34.0;
const LIST_ICON: f32 = 26.0;
const BUTTON: f32 = 38.0;
/// The "All apps" list scrolls this many lines per wheel notch.
const WHEEL_LINES: usize = 3;

// Context menu commands.
const CMD_OPEN: usize = 1;
const CMD_FIRST: usize = 2;
const CMD_LEFT: usize = 3;
const CMD_RIGHT: usize = 4;
const CMD_UNPIN: usize = 5;
const CMD_PIN_START: usize = 6;
const CMD_PIN_DOCK: usize = 7;
const CMD_LOCATION: usize = 8;
const CMD_LUNAR_SETTINGS: usize = 9;
const CMD_POWER: usize = 100;

/// What the menu asks the app to do; see [`StartMenu::take_requests`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Open the launcher with this text typed.
    Search(String),
    /// Save this list as `[start] pinned`.
    SavePins(Vec<String>),
    /// Pin this app to the dock.
    PinToDock { path: String, name: String },
    /// Open Lunar's settings.
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Search,
    AllApps,
    Back,
    /// Index into the shown pins.
    Pin(usize),
    /// Index into `apps`.
    App(usize),
    Recent(usize),
    Folder(usize),
    Power,
}

/// One pin as shown: its place in `cfg.pinned`, name and target.
#[derive(Clone)]
struct Shown {
    target: String,
    name: String,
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
            self.sprite_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let s = self.sprites[self.used_sprites].clone();
        self.used_sprites += 1;
        s.SetIsVisible(true)?;
        Ok(s)
    }
}

type Image = (CompositionSurfaceBrush, f32, f32);

pub struct StartMenu {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    glass: Glass,
    pool: Pool,
    cfg: StartConfig,
    lang: Lang,
    scale: f32,
    width: f32,
    height: f32,
    visible: bool,
    shown_at: Instant,
    /// When the menu last closed: a click on the Windows button that
    /// closed it must not open it again.
    hidden_at: Instant,
    had_focus: bool,
    /// Showing "All apps" instead of the pins.
    all: bool,
    /// First pinned row shown, when there are more rows than fit.
    pin_row: usize,
    /// First line of "All apps" shown.
    list_first: usize,
    /// Installed apps: name and target, as the "All apps" folder lists them.
    apps: Vec<(String, String)>,
    apps_at: Option<Instant>,
    apps_loading: bool,
    lines: Vec<ListLine>,
    recent: Vec<recent::RecentItem>,
    recent_loading: bool,
    shown: Vec<Shown>,
    texts: HashMap<String, Image>,
    icons: HashMap<String, Option<CompositionSurfaceBrush>>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    hover: Option<Hit>,
    user: String,
    requests: Vec<Request>,
    /// The dock plate and Windows button the menu opened next to.
    anchor: (Option<RECT>, Option<i32>),
}

impl StartMenu {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: StartConfig, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: 16.0, tint: argb(170, 20, 22, 27), edge_light: 0.3 };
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
            _win: win,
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
            pin_row: 0,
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
            hits: Vec::new(),
            hover: None,
            user,
            requests: Vec::new(),
            anchor: (None, None),
        };
        // Ready before the first press, so the pins show at once.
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

    // ------------------------------------------------------------ show/hide

    /// Opens the menu next to `dock` (the dock's plate, in screen pixels),
    /// centered on `anchor`, the Windows button's center along the dock.
    pub fn toggle(&mut self, dock: Option<RECT>, anchor: Option<i32>) {
        if self.visible {
            self.hide();
        } else if self.hidden_at.elapsed() > REOPEN_GUARD {
            self.show(dock, anchor);
        }
    }

    pub fn show(&mut self, dock: Option<RECT>, anchor: Option<i32>) {
        self.all = false;
        self.pin_row = 0;
        self.list_first = 0;
        self.hover = None;
        self.load_apps();
        self.load_recent();
        self.resolve_pins();
        self.anchor = (dock, anchor);
        self.place_window();
        self.visible = true;
        self.render();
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

    /// Sizes the window to its content, next to the dock.
    fn place_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        self.width = (2.0 * PAD + self.columns() as f32 * CELL_W) * self.scale;
        self.height = self.content_height();
        let work = shell_win::monitors::chosen().work;
        let r = |r: RECT| (r.left, r.top, r.right, r.bottom);
        let (w, h) = (self.width.ceil() as i32, self.height.ceil() as i32);
        let (dock, anchor) = self.anchor;
        let (x, y) = place(r(work), dock.map(r), anchor, (w, h), (12.0 * self.scale) as i32);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.hidden_at = Instant::now();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        // A closed menu keeps only the pins' icons.
        if let Err(e) = self.pool.clear() {
            log::warn!("start menu: {e}");
        }
        self.texts = HashMap::new();
        let shown = &self.shown;
        self.icons.retain(|k, _| shown.iter().any(|s| &s.target == k));
        self.icons.shrink_to_fit();
        self.lines = Vec::new();
        self.recent = Vec::new();
        self.hits = Vec::new();
        self.comp.graphics.trim();
        shell_win::sysinfo::compact_heap();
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

    fn columns(&self) -> usize {
        self.cfg.columns.clamp(START_COLUMNS.0, START_COLUMNS.1) as usize
    }

    fn pin_rows(&self) -> usize {
        let total = self.shown.len().div_ceil(self.columns()).max(1);
        total.min(self.cfg.rows.max(1) as usize)
    }

    /// Height of the part between the search box and the footer.
    /// The grid is only as tall as its pins (two rows at least, so "All
    /// apps" has room), up to `rows`.
    fn body_height(&self) -> f32 {
        let rows = self.pin_rows().max(2.min(self.cfg.rows.max(1) as usize));
        let mut h = HEADER_H + 8.0 + rows as f32 * CELL_H;
        if self.cfg.recommended {
            h += 18.0 + HEADER_H + 6.0 + 3.0 * REC_H;
        }
        h
    }

    fn content_height(&self) -> f32 {
        (PAD + SEARCH_H + 20.0 + self.body_height() + 16.0 + FOOTER_H) * self.scale
    }

    // ---------------------------------------------------------------- data

    fn load_apps(&mut self) {
        if self.apps_loading || self.apps_at.is_some_and(|t| t.elapsed() < APPS_TTL) {
            return;
        }
        self.apps_loading = true;
        let target = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let list: Vec<(String, String)> = apps::enumerate().into_iter().map(|a| (a.name, a.target)).collect();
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

    /// The pins this PC has, with their names. App pins wait for the app
    /// list; a pin whose app is gone is not shown (and stays in the file).
    fn resolve_pins(&mut self) {
        let mut shown = Vec::new();
        for target in &self.cfg.pinned {
            if target.get(..17).is_some_and(|p| p.eq_ignore_ascii_case("shell:AppsFolder\\")) {
                if let Some((name, _)) = self.apps.iter().find(|(_, t)| t.eq_ignore_ascii_case(target)) {
                    shown.push(Shown { target: target.clone(), name: name.clone() });
                }
            } else if Path::new(target).exists() {
                let name = Path::new(target).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                shown.push(Shown { target: target.clone(), name });
            }
        }
        self.shown = shown;
        let rows = self.shown.len().div_ceil(self.columns());
        self.pin_row = self.pin_row.min(rows.saturating_sub(self.cfg.rows.max(1) as usize));
    }

    fn rebuild_lines(&mut self) {
        let names: Vec<&str> = self.apps.iter().map(|(n, _)| n.as_str()).collect();
        self.lines = group_by_letter(&names);
    }

    // -------------------------------------------------------------- render

    fn image(
        &mut self,
        text: &str,
        font: &'static str,
        size: f32,
        weight: Weight,
        alpha: u8,
        max_w: f32,
    ) -> Result<Image> {
        let key = format!("{font}|{size}|{}|{alpha}|{max_w}|{text}", weight as u8);
        if let Some(img) = self.texts.get(&key) {
            return Ok(img.clone());
        }
        if self.texts.len() > 400 {
            self.texts.clear();
        }
        let style = TextStyle {
            font,
            size: size * self.scale,
            weight,
            color: crate::theme::ink(alpha),
            max_width: max_w.max(1.0),
        };
        let img = self.comp.graphics.text(text, &style)?;
        let out = (img.brush, img.width, img.height);
        self.texts.insert(key, out.clone());
        Ok(out)
    }

    fn put(&mut self, (brush, w, h): &Image, x: f32, y: f32) -> Result<()> {
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(brush)?;
        sprite.SetSize(Vector2 { x: *w, y: *h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })
    }

    /// A glyph centered in the box at `x, y` of side `side`.
    fn glyph(&mut self, ch: char, size: f32, alpha: u8, x: f32, y: f32, side: f32) -> Result<()> {
        let img = self.image(&ch.to_string(), ICON_FONT, size, Weight::Regular, alpha, side * 2.0)?;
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
            None => self.pool.rect(&self.comp, (x, y, side, side), side * 0.22, crate::theme::ink(30)),
        }
    }

    fn hit_box(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit) {
        self.hits.push((x, y, x + w, y + h, hit));
    }

    /// The hover fill behind a clickable box.
    fn hover_fill(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit, radius: f32) -> Result<()> {
        if self.hover == Some(hit) {
            self.pool.rect(&self.comp, (x, y, w, h), radius, crate::theme::ink(22))?;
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
        let s = self.scale;
        let (w, h) = (self.width, self.height);
        let pad = PAD * s;
        let inner = w - 2.0 * pad;
        self.hits.clear();
        self.pool.begin();

        // Search box: typing anywhere goes to the launcher.
        let sh = SEARCH_H * s;
        self.pool.rect(&self.comp, (pad, pad, inner, sh), sh / 2.0, crate::theme::ink(16))?;
        self.pool.rect(&self.comp, (pad, pad + sh - 2.0 * s, inner, 2.0 * s), s, crate::theme::accent(200))?;
        self.hit_box(pad, pad, inner, sh, Hit::Search);
        self.glyph(GLYPH_SEARCH, 15.0, 170, pad + 10.0 * s, pad, sh - 4.0 * s)?;
        let img =
            self.image(tr(self.lang, Text::StartSearch), TEXT_FONT, 14.0, Weight::Regular, 130, inner - 60.0 * s)?;
        self.put(&img, pad + 48.0 * s, pad + (sh - img.2) / 2.0)?;

        let top = pad + sh + 20.0 * s;
        let body_h = self.body_height() * s;
        if self.all {
            self.render_all(pad, top, inner, body_h)?;
        } else {
            self.render_home(pad, top, inner)?;
        }

        // Footer: who is signed in, folders and power.
        let fy = top + body_h + 16.0 * s;
        self.pool.rect(&self.comp, (0.0, fy, w, h - fy), 0.0, crate::theme::ink(8))?;
        self.pool.rect(&self.comp, (0.0, fy, w, 1.0), 0.0, crate::theme::ink(24))?;
        let fh = FOOTER_H * s;
        let avatar = 34.0 * s;
        let ay = fy + (fh - avatar) / 2.0;
        self.pool.rect(&self.comp, (pad, ay, avatar, avatar), avatar / 2.0, crate::theme::accent(255))?;
        let initial: String = self.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let img = self.image(&initial, TEXT_FONT, 15.0, Weight::SemiBold, 255, avatar)?;
        self.put(&img, pad + (avatar - img.1) / 2.0, ay + (avatar - img.2) / 2.0)?;
        let user = self.user.clone();
        let img = self.image(&user, TEXT_FONT, 13.0, Weight::SemiBold, 230, inner / 2.0)?;
        self.put(&img, pad + avatar + 12.0 * s, fy + (fh - img.2) / 2.0)?;

        let b = BUTTON * s;
        let by = fy + (fh - b) / 2.0;
        let mut x = w - pad - b;
        self.hover_fill(x, by, b, b, Hit::Power, 8.0 * s)?;
        self.glyph(GLYPH_POWER, 16.0, 230, x, by, b)?;
        if self.cfg.folders {
            let glyphs = [GLYPH_SETTINGS, GLYPH_PICTURE, GLYPH_DOWNLOAD, GLYPH_FILE];
            for (n, g) in glyphs.iter().enumerate() {
                x -= b + 4.0 * s;
                let hit = Hit::Folder(3 - n);
                self.hover_fill(x, by, b, b, hit, 8.0 * s)?;
                self.glyph(*g, 16.0, 210, x, by, b)?;
            }
        }

        self.pool.end()?;
        self.glass.set_bounds(0.0, 0.0, w, h)?;
        let r = (16.0 * s * 2.0) as i32;
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, w as i32 + 1, h.ceil() as i32 + 1, r, r);
            SetWindowRgn(self.hwnd, Some(rgn), true);
        }
        Ok(())
    }

    /// A section title on the left and a pill button on the right.
    fn header(&mut self, x: f32, y: f32, w: f32, title: Text, hit: Hit) -> Result<()> {
        let (button, glyph) =
            if hit == Hit::Back { (Text::Back, GLYPH_CHEVRON_LEFT) } else { (Text::AllApps, GLYPH_CHEVRON_RIGHT) };
        let s = self.scale;
        let hh = HEADER_H * s;
        let img = self.image(tr(self.lang, title), TEXT_FONT, 14.5, Weight::SemiBold, 240, w / 2.0)?;
        self.put(&img, x + 4.0 * s, y + (hh - img.2) / 2.0)?;
        let label = self.image(tr(self.lang, button), TEXT_FONT, 12.0, Weight::Regular, 225, w / 2.0)?;
        let arrow = self.image(&glyph.to_string(), ICON_FONT, 9.0, Weight::Regular, 200, 40.0 * s)?;
        let bw = label.1 + arrow.1 + 30.0 * s;
        let bh = 26.0 * s;
        let bx = x + w - bw;
        let by = y + (hh - bh) / 2.0;
        let fill = if self.hover == Some(hit) { 34 } else { 18 };
        self.pool.rect(&self.comp, (bx, by, bw, bh), 6.0 * s, crate::theme::ink(fill))?;
        self.hit_box(bx, by, bw, bh, hit);
        if glyph == GLYPH_CHEVRON_LEFT {
            self.put(&arrow, bx + 10.0 * s, by + (bh - arrow.2) / 2.0)?;
            self.put(&label, bx + 20.0 * s + arrow.1, by + (bh - label.2) / 2.0)?;
        } else {
            self.put(&label, bx + 12.0 * s, by + (bh - label.2) / 2.0)?;
            self.put(&arrow, bx + 18.0 * s + label.1, by + (bh - arrow.2) / 2.0)?;
        }
        Ok(())
    }

    fn render_home(&mut self, x: f32, top: f32, w: f32) -> Result<()> {
        let s = self.scale;
        self.header(x, top, w, Text::PinnedApps, Hit::AllApps)?;
        let grid_y = top + (HEADER_H + 8.0) * s;
        let cols = self.columns();
        let (cw, ch) = (CELL_W * s, CELL_H * s);
        let first = self.pin_row * cols;
        let count = self.pin_rows() * cols;
        let shown: Vec<(usize, Shown)> = self.shown.iter().cloned().enumerate().skip(first).take(count).collect();
        for (n, (i, pin)) in shown.into_iter().enumerate() {
            let cx = x + (n % cols) as f32 * cw;
            let cy = grid_y + (n / cols) as f32 * ch;
            self.hover_fill(cx + 2.0 * s, cy, cw - 4.0 * s, ch - 4.0 * s, Hit::Pin(i), 8.0 * s)?;
            let icon = PIN_ICON * s;
            self.put_icon(&pin.target, cx + (cw - icon) / 2.0, cy + 12.0 * s, icon)?;
            let img = self.image(&pin.name, TEXT_FONT, 11.5, Weight::Regular, 225, cw - 12.0 * s)?;
            self.put(&img, cx + (cw - img.1) / 2.0, cy + 12.0 * s + icon + 8.0 * s)?;
        }
        // Dots when the pins take more rows than fit.
        let rows_total = self.shown.len().div_ceil(cols);
        let rows_fit = self.cfg.rows.max(1) as usize;
        if rows_total > rows_fit {
            let pages = rows_total - rows_fit + 1;
            let dot = 5.0 * s;
            let dx = x + w + 10.0 * s;
            let span = rows_fit as f32 * ch;
            let dy0 = grid_y + (span - pages as f32 * dot * 2.0) / 2.0;
            for p in 0..pages {
                let alpha = if p == self.pin_row { 200 } else { 60 };
                self.pool.rect(
                    &self.comp,
                    (dx, dy0 + p as f32 * dot * 2.0, dot, dot),
                    dot / 2.0,
                    crate::theme::ink(alpha),
                )?;
            }
        }
        if !self.cfg.recommended {
            return Ok(());
        }
        let rows = self.pin_rows().max(2.min(self.cfg.rows.max(1) as usize));
        let ry = grid_y + rows as f32 * ch + 18.0 * s;
        let img = self.image(tr(self.lang, Text::Recommended), TEXT_FONT, 14.5, Weight::SemiBold, 240, w)?;
        self.put(&img, x + 4.0 * s, ry + (HEADER_H * s - img.2) / 2.0)?;
        let list_y = ry + (HEADER_H + 6.0) * s;
        if self.recent.is_empty() {
            let hint = tr(self.lang, Text::NoRecommended);
            let img = self.image(hint, TEXT_FONT, 12.0, Weight::Regular, 130, w)?;
            self.put(&img, x + 4.0 * s, list_y + 8.0 * s)?;
            return Ok(());
        }
        let half = w / 2.0;
        let rh = REC_H * s;
        let items = self.recent.clone();
        for (i, item) in items.iter().enumerate().take(RECENT_SHOWN) {
            let ix = x + (i % 2) as f32 * half;
            let iy = list_y + (i / 2) as f32 * rh;
            self.hover_fill(ix, iy, half - 6.0 * s, rh - 4.0 * s, Hit::Recent(i), 8.0 * s)?;
            let icon = 30.0 * s;
            self.put_icon(&item.path, ix + 10.0 * s, iy + (rh - 4.0 * s - icon) / 2.0, icon)?;
            let p = Path::new(&item.path);
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| item.path.clone());
            let folder =
                p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let tx = ix + 52.0 * s;
            let max = half - 64.0 * s;
            let a = self.image(&name, TEXT_FONT, 12.5, Weight::Regular, 235, max)?;
            let b = self.image(&folder, TEXT_FONT, 11.0, Weight::Regular, 140, max)?;
            let ty = iy + (rh - 4.0 * s - a.2 - b.2) / 2.0;
            self.put(&a, tx, ty)?;
            self.put(&b, tx, ty + a.2)?;
        }
        Ok(())
    }

    /// How many "All apps" lines fit from `first` in `height` pixels.
    fn lines_fitting(&self, first: usize, height: f32) -> usize {
        let s = self.scale;
        let mut used = 0.0;
        let mut n = 0;
        for line in self.lines.iter().skip(first) {
            let h = match line {
                ListLine::Header(_) => LINE_HEADER,
                ListLine::App(_) => LINE_APP,
            } * s;
            if used + h > height {
                break;
            }
            used += h;
            n += 1;
        }
        n
    }

    fn list_height(&self) -> f32 {
        (self.body_height() - HEADER_H - 8.0) * self.scale
    }

    fn render_all(&mut self, x: f32, top: f32, w: f32, body_h: f32) -> Result<()> {
        let s = self.scale;
        self.header(x, top, w, Text::AllApps, Hit::Back)?;
        let mut y = top + (HEADER_H + 8.0) * s;
        let end = top + body_h;
        let fit = self.lines_fitting(self.list_first, end - y);
        let lines: Vec<ListLine> = self.lines.iter().copied().skip(self.list_first).take(fit).collect();
        for line in lines {
            match line {
                ListLine::Header(letter) => {
                    let lh = LINE_HEADER * s;
                    let img = self.image(&letter.to_string(), TEXT_FONT, 13.0, Weight::SemiBold, 255, 40.0 * s)?;
                    let side = 24.0 * s;
                    let (bx, by) = (x + 8.0 * s, y + (lh - side) / 2.0);
                    self.pool.rect(&self.comp, (bx, by, side, side), 6.0 * s, crate::theme::accent(150))?;
                    self.put(&img, bx + (side - img.1) / 2.0, by + (side - img.2) / 2.0)?;
                    y += lh;
                }
                ListLine::App(i) => {
                    let lh = LINE_APP * s;
                    self.hover_fill(x, y, w, lh - 2.0 * s, Hit::App(i), 6.0 * s)?;
                    let icon = LIST_ICON * s;
                    let (name, target) = self.apps[i].clone();
                    self.put_icon(&target, x + 10.0 * s, y + (lh - 2.0 * s - icon) / 2.0, icon)?;
                    let img = self.image(&name, TEXT_FONT, 13.0, Weight::Regular, 235, w - 60.0 * s)?;
                    self.put(&img, x + 50.0 * s, y + (lh - 2.0 * s - img.2) / 2.0)?;
                    y += lh;
                }
            }
        }
        // A thin scroll bar.
        let total = self.lines.len().max(1) as f32;
        if fit < self.lines.len() {
            let track = end - (top + (HEADER_H + 8.0) * s);
            let bar_h = (track * fit as f32 / total).max(24.0 * s);
            let bar_y =
                top + (HEADER_H + 8.0) * s + (track - bar_h) * self.list_first as f32 / (total - fit as f32).max(1.0);
            self.pool.rect(&self.comp, (x + w + 12.0 * s, bar_y, 3.0 * s, bar_h), 1.5 * s, crate::theme::ink(70))?;
        }
        Ok(())
    }

    // --------------------------------------------------------------- input

    fn hit_at(&self, (px, py): (i32, i32)) -> Option<Hit> {
        let (x, y) = (px as f32, py as f32);
        self.hits.iter().rev().find(|(l, t, r, b, _)| x >= *l && x < *r && y >= *t && y < *b).map(|h| h.4)
    }

    fn on_mouse_move(&mut self, pt: (i32, i32)) {
        let hit = self.hit_at(pt);
        if hit != self.hover {
            self.hover = hit;
            self.render();
        }
    }

    /// Switches to the "All apps" list.
    pub fn show_all_apps(&mut self) {
        self.all = true;
        self.list_first = 0;
        self.hover = None;
        if self.lines.is_empty() {
            self.rebuild_lines();
        }
        self.render();
    }

    fn on_click(&mut self, pt: (i32, i32)) {
        let Some(hit) = self.hit_at(pt) else { return };
        match hit {
            Hit::Search => {
                self.hide();
                self.requests.push(Request::Search(String::new()));
            }
            Hit::AllApps => self.show_all_apps(),
            Hit::Back => {
                self.all = false;
                self.hover = None;
                self.render();
            }
            Hit::Pin(i) => {
                if let Some(pin) = self.shown.get(i).cloned() {
                    self.hide();
                    open(&pin.target);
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
            Hit::Folder(n) => {
                self.hide();
                let ok = match n {
                    0 => launch::open("explorer.exe", Some("shell:Personal")),
                    1 => launch::open("explorer.exe", Some("shell:Downloads")),
                    2 => launch::open("explorer.exe", Some("shell:My Pictures")),
                    _ => launch::open("ms-settings:", None),
                };
                if !ok {
                    log::warn!("start menu: could not open shortcut {n}");
                }
            }
            Hit::Power => self.power(),
        }
    }

    fn on_right_click(&mut self, pt: (i32, i32)) {
        let Some(hit) = self.hit_at(pt) else { return };
        let lang = self.lang;
        match hit {
            Hit::Pin(i) => {
                let Some(pin) = self.shown.get(i).cloned() else { return };
                let last = i + 1 == self.shown.len();
                let cmd = menu(
                    self.hwnd,
                    &[
                        (CMD_OPEN, tr(lang, Text::Open), true),
                        (0, "", true),
                        (CMD_FIRST, tr(lang, Text::MoveToFront), i > 0),
                        (CMD_LEFT, tr(lang, Text::MoveLeft), i > 0),
                        (CMD_RIGHT, tr(lang, Text::MoveRight), !last),
                        (0, "", true),
                        (CMD_PIN_DOCK, tr(lang, Text::PinToDock), true),
                        (CMD_UNPIN, tr(lang, Text::UnpinFromStart), true),
                    ],
                );
                let edit = match cmd {
                    CMD_OPEN => {
                        self.hide();
                        open(&pin.target);
                        return;
                    }
                    CMD_PIN_DOCK => {
                        self.requests.push(Request::PinToDock { path: pin.target, name: pin.name });
                        return;
                    }
                    CMD_FIRST => PinMove::First,
                    CMD_LEFT => PinMove::Left,
                    CMD_RIGHT => PinMove::Right,
                    CMD_UNPIN => PinMove::Unpin,
                    _ => return,
                };
                // Arranged on what is shown: pins of missing apps are dropped.
                let mut pins: Vec<String> = self.shown.iter().map(|p| p.target.clone()).collect();
                if move_pin(&mut pins, i, edit) {
                    self.set_pins(pins);
                }
            }
            Hit::App(i) => {
                let Some((name, target)) = self.apps.get(i).cloned() else { return };
                let pinned = is_pinned(&self.cfg.pinned, &target);
                let cmd = menu(
                    self.hwnd,
                    &[
                        (CMD_OPEN, tr(lang, Text::Open), true),
                        (0, "", true),
                        if pinned {
                            (CMD_UNPIN, tr(lang, Text::UnpinFromStart), true)
                        } else {
                            (CMD_PIN_START, tr(lang, Text::PinToStart), true)
                        },
                        (CMD_PIN_DOCK, tr(lang, Text::PinToDock), true),
                    ],
                );
                match cmd {
                    CMD_OPEN => {
                        self.hide();
                        open(&target);
                    }
                    CMD_PIN_START => {
                        let mut pins = self.cfg.pinned.clone();
                        if lunar_core::start::pin(&mut pins, &target) {
                            self.set_pins(pins);
                        }
                    }
                    CMD_UNPIN => {
                        let pins =
                            self.cfg.pinned.iter().filter(|p| !p.eq_ignore_ascii_case(&target)).cloned().collect();
                        self.set_pins(pins);
                    }
                    CMD_PIN_DOCK => self.requests.push(Request::PinToDock { path: target, name }),
                    _ => {}
                }
            }
            Hit::Recent(i) => {
                let Some(item) = self.recent.get(i).cloned() else { return };
                let cmd = menu(
                    self.hwnd,
                    &[(CMD_OPEN, tr(lang, Text::Open), true), (CMD_LOCATION, tr(lang, Text::OpenFileLocation), true)],
                );
                match cmd {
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
            _ => {}
        }
    }

    /// Shows the new pins at once; the app saves them.
    fn set_pins(&mut self, pins: Vec<String>) {
        self.cfg.pinned = pins.clone();
        self.requests.push(Request::SavePins(pins));
        self.resolve_pins();
        self.place_window();
        self.render();
    }

    fn power(&mut self) {
        if power_menu(self.hwnd, self.lang, true) {
            self.hide();
            self.requests.push(Request::Settings);
        }
    }

    fn on_wheel(&mut self, delta: i16) {
        let up = delta > 0;
        if self.all {
            let fit = self.lines_fitting(self.list_first, self.list_height());
            let max = self.lines.len().saturating_sub(fit.max(1));
            let next =
                if up { self.list_first.saturating_sub(WHEEL_LINES) } else { (self.list_first + WHEEL_LINES).min(max) };
            if next != self.list_first {
                self.list_first = next;
                self.render();
            }
        } else {
            let rows = self.shown.len().div_ceil(self.columns());
            let max = rows.saturating_sub(self.cfg.rows.max(1) as usize);
            let next = if up { self.pin_row.saturating_sub(1) } else { (self.pin_row + 1).min(max) };
            if next != self.pin_row {
                self.pin_row = next;
                self.render();
            }
        }
    }

    fn on_char(&mut self, unit: u16) {
        // Typing starts a search in the launcher, with the first letter.
        if unit < 0x20 || unit == 0x7F || (0xD800..=0xDFFF).contains(&unit) {
            return;
        }
        let text = String::from_utf16_lossy(&[unit]);
        self.hide();
        self.requests.push(Request::Search(text));
    }

    // ------------------------------------------------------------- plumbing

    pub fn apply_config(&mut self, cfg: StartConfig, lang: Lang) {
        let changed = cfg != self.cfg || lang != self.lang;
        self.cfg = cfg;
        self.lang = lang;
        if changed {
            self.texts.clear();
            self.resolve_pins();
            if self.visible {
                self.hide();
            }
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
                if wparam.0 as u16 != VK_ESCAPE.0 {
                    return None;
                }
                if self.all {
                    self.all = false;
                    self.render();
                } else {
                    self.hide();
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
            WM_MOUSEMOVE => self.on_mouse_move(point(lparam)),
            WM_LBUTTONDOWN => {}
            WM_LBUTTONUP => self.on_click(point(lparam)),
            WM_RBUTTONUP => self.on_right_click(point(lparam)),
            WM_MOUSEWHEEL => self.on_wheel(((wparam.0 >> 16) & 0xFFFF) as u16 as i16),
            WM_START_APPS => {
                // SAFETY: posted by `post_box` with a leaked `Box<Vec<(String, String)>>`.
                let mut list = *unsafe { Box::from_raw(lparam.0 as *mut Vec<(String, String)>) };
                list.retain(|(name, _)| !name.trim().is_empty() && !crate::launcher::is_noise(name));
                self.apps = list;
                self.apps_at = Some(Instant::now());
                self.apps_loading = false;
                self.resolve_pins();
                if self.visible {
                    self.rebuild_lines();
                    self.place_window();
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

fn open(target: &str) {
    if !launch::open(target, None) {
        log::warn!("start menu: could not open {target}");
    }
}

/// A context menu at the mouse. `(0, "", _)` is a line; a false flag grays
/// the entry. Returns the chosen command, or 0.
fn menu(hwnd: HWND, entries: &[(usize, &str, bool)]) -> usize {
    let Ok(m) = (unsafe { CreatePopupMenu() }) else { return 0 };
    let texts: Vec<Vec<u16>> = entries.iter().map(|(_, t, _)| shell_win::wide(t)).collect();
    for ((cmd, _, enabled), text) in entries.iter().zip(&texts) {
        unsafe {
            if *cmd == 0 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            } else {
                let flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                let _ = AppendMenuW(m, flags, *cmd, PCWSTR(text.as_ptr()));
            }
        }
    }
    track(hwnd, m)
}

fn track(hwnd: HWND, m: windows::Win32::UI::WindowsAndMessaging::HMENU) -> usize {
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
