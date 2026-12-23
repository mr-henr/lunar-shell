//! Lunar's own pop-up menu, drawn like the rest of the shell (glass,
//! rounded rows, icons) instead of the gray Windows menu.
//!
//! [`show`] works like `TrackPopupMenu` with `TPM_RETURNCMD`: it runs its
//! own message loop and returns the chosen command, or `None` when the
//! menu was dismissed (Esc, a click elsewhere, another window in front).
//!
//! A menu has a header (an icon, a title and a line under it), sections of
//! items split by thin lines, and pages: an item can open another page in
//! the same panel ("Customize the dock ›"), which comes with a way back.
//! Window rows can carry a close button of their own.

use crate::text::{BODY, CAPTION, CARD_RADIUS, FAINT, HEADING, SOFT, STRONG};
use std::cell::RefCell;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, HWND_TOPMOST, IDC_ARROW, MSG,
    SWP_NOACTIVATE, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_NULL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::UI::Composition::{CompositionBrush, ContainerVisual, SpriteVisual};

const CLASS: PCWSTR = w!("LunarShell.Menu");
const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const WIDTH: f32 = 272.0;
const PAD: f32 = 6.0;
const ROW: f32 = 34.0;
const HEADER: f32 = 54.0;
const LINE: f32 = 9.0;
const RADIUS: f32 = CARD_RADIUS;
const TIMER_FOCUS: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Glyphs of Segoe MDL2 Assets (present on Windows 10 and 11).
pub mod glyph {
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const NEW_WINDOW: char = '\u{E8A7}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const WINDOW: char = '\u{E737}';
    pub const ADD: char = '\u{E710}';
    pub const SETTINGS: char = '\u{E713}';
    pub const EDIT: char = '\u{E70F}';
    pub const REFRESH: char = '\u{E72C}';
    pub const POWER: char = '\u{E7E8}';
    pub const PERSONALIZE: char = '\u{E771}';
    pub const REMOVE: char = '\u{E738}';
    pub const DELETE: char = '\u{E74D}';
    pub const FOLDER: char = '\u{E838}';
    pub const CHECK: char = '\u{E73E}';
    pub const BACK: char = '\u{E72B}';
    pub const MORE: char = '\u{E76C}';
}

/// One line of a menu.
#[derive(Clone)]
pub enum Entry {
    /// The menu's title: what it is about.
    Header { icon: Option<CompositionBrush>, title: String, note: Option<String> },
    /// A command. `danger` paints it red (closing, deleting).
    Item { id: usize, glyph: Option<char>, label: String, enabled: bool, danger: bool },
    /// One of a few options, with a check mark on the one in use.
    Choice { id: usize, glyph: char, label: String, active: bool },
    /// An open window: a click picks `id`, its own X picks `close`.
    Window { id: usize, close: usize, label: String, active: bool },
    /// Opens `entries` in the same panel, with a way back.
    Page { glyph: Option<char>, label: String, entries: Vec<Entry> },
    /// A thin line between sections.
    Line,
}

impl Entry {
    pub fn item(id: usize, glyph: char, label: &str) -> Self {
        Entry::Item { id, glyph: Some(glyph), label: label.to_string(), enabled: true, danger: false }
    }

    pub fn danger(id: usize, glyph: char, label: &str) -> Self {
        Entry::Item { id, glyph: Some(glyph), label: label.to_string(), enabled: true, danger: true }
    }

    pub fn disabled(self, off: bool) -> Self {
        match self {
            Entry::Item { id, glyph, label, danger, .. } => Entry::Item { id, glyph, label, enabled: !off, danger },
            other => other,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Entry::Header { .. } => HEADER,
            Entry::Line => LINE,
            _ => ROW,
        }
    }

    fn pickable(&self) -> bool {
        matches!(
            self,
            Entry::Item { enabled: true, .. } | Entry::Choice { .. } | Entry::Window { .. } | Entry::Page { .. }
        )
    }
}

/// Which side of `at` the menu opens on: away from the dock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Above,
    Right,
    Left,
    /// Under `at`, centered (the island).
    Below,
    /// Centered on `at`, for menus that belong to no button (Win+P).
    Center,
}

/// What a press on a row does.
#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Row(usize),
    CloseOf(usize),
}

struct State {
    hwnd: HWND,
    comp: Rc<Composition>,
    win: WindowRoot,
    glass: Glass,
    layer: ContainerVisual,
    scale: f32,
    /// Pages from the first one; the last is shown.
    pages: Vec<Vec<Entry>>,
    hover: Option<Hit>,
    /// Last pointer position: a move event without a real move (as when
    /// the menu redraws under it) must not take the keyboard's highlight.
    pointer: Option<(i32, i32)>,
    /// Row rectangles of the shown page: (y, height) in pixels.
    rows: Vec<(f32, f32)>,
    at: POINT,
    side: Side,
    work: RECT,
    result: Option<Option<usize>>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn register() -> Result<()> {
    if REGISTERED.with(|r| r.get()) {
        return Ok(());
    }
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    REGISTERED.with(|r| r.set(true));
    Ok(())
}

/// What a live menu does at one of its ticks.
pub enum Update {
    Keep,
    /// Shows these instead, on the menu's first page.
    Entries(Vec<Entry>),
    /// Closes the menu as if this command had been picked.
    Choose(usize),
}

/// Shows `entries` next to `at` (screen pixels) on `side`, inside `work`,
/// and returns the chosen command once the menu closes.
pub fn show(comp: &Rc<Composition>, entries: Vec<Entry>, at: POINT, side: Side, work: RECT) -> Option<usize> {
    show_live(comp, entries, at, side, work, &mut || Update::Keep)
}

/// Like [`show`], for a list that changes while it is open: `feed` is asked
/// for news a few times a second, only while the menu shows.
pub fn show_live(
    comp: &Rc<Composition>,
    entries: Vec<Entry>,
    at: POINT,
    side: Side,
    work: RECT,
    feed: &mut dyn FnMut() -> Update,
) -> Option<usize> {
    let result = run(comp, entries, at, side, work, feed);
    // The menu's window and surfaces are gone: hand their memory back.
    comp.graphics.trim();
    shell_win::sysinfo::compact_heap();
    match result {
        Ok(r) => r,
        Err(e) => {
            log::warn!("menu: {e}");
            None
        }
    }
}

fn run(
    comp: &Rc<Composition>,
    entries: Vec<Entry>,
    at: POINT,
    side: Side,
    work: RECT,
    feed: &mut dyn FnMut() -> Update,
) -> Result<Option<usize>> {
    register()?;
    let instance = unsafe { GetModuleHandleW(None)? };
    let ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0);
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            CLASS,
            w!("Lunar Menu"),
            WS_POPUP,
            at.x,
            at.y,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };
    ui_kit::backdrop::enable(hwnd);
    let win = comp.attach(hwnd)?;
    let c = &comp.compositor;
    let style = GlassStyle { corner_radius: RADIUS, tint: argb(200, 24, 26, 32), edge_light: 0.3 };
    let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
    win.root.Children()?.InsertAtTop(&glass.visual)?;
    let layer = c.CreateContainerVisual()?;
    win.root.Children()?.InsertAtTop(&layer)?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let state = State {
        hwnd,
        comp: comp.clone(),
        win,
        glass,
        layer,
        scale,
        pages: vec![entries],
        hover: None,
        pointer: None,
        rows: Vec::new(),
        at,
        side,
        work,
        result: None,
    };
    STATE.with(|s| *s.borrow_mut() = Some(state));
    with(|s| s.render());
    with(|s| crate::motion::open(s.hwnd, &s.win.root));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    shell_win::windows_list::force_foreground(hwnd);
    unsafe {
        SetTimer(Some(hwnd), TIMER_FOCUS, 60, None);
    }
    // The menu's own loop, like TrackPopupMenu's.
    let mut msg = MSG::default();
    loop {
        if let Some(result) = with(|s| s.result).flatten() {
            finish(hwnd);
            return Ok(result);
        }
        if !unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            // WM_QUIT: hand it back to the main loop.
            finish(hwnd);
            unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(msg.wParam.0 as i32) };
            return Ok(None);
        }
        if msg.message == WM_KEYDOWN {
            with(|s| s.on_key(msg.wParam.0 as u16));
            continue;
        }
        if msg.message == WM_TIMER && msg.hwnd == hwnd {
            match feed() {
                Update::Keep => {}
                Update::Entries(entries) => {
                    with(|s| s.replace(entries));
                }
                Update::Choose(id) => {
                    with(|s| s.done(Some(id)));
                }
            }
        }
        // A press on another of Lunar's windows (the dock) closes the menu
        // and is not passed on, like a Windows menu.
        let press = matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN);
        if press && msg.hwnd != hwnd {
            with(|s| s.done(None));
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn finish(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_FOCUS);
    }
    // It fades out by itself while its command already runs.
    if let Some(state) = STATE.with(|s| s.borrow_mut().take()) {
        let root = state.win.root.clone();
        crate::motion::retire(hwnd, &root, Box::new(state));
    }
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

impl State {
    fn page(&self) -> &Vec<Entry> {
        self.pages.last().expect("a menu always has a page")
    }

    /// New entries for the first page; the highlight follows the pointer,
    /// since rows may have moved under it.
    fn replace(&mut self, entries: Vec<Entry>) {
        self.pages[0] = entries;
        if self.pages.len() > 1 {
            return;
        }
        let by_pointer = self.pointer.is_some_and(|(x, y)| self.hit_at(x, y) == self.hover);
        let pickable = |i: usize| self.page().get(i).is_some_and(Entry::pickable);
        if by_pointer || self.hover.is_some_and(|(Hit::Row(i) | Hit::CloseOf(i))| !pickable(i)) {
            self.hover = None;
        }
        self.render();
        if let (true, Some((x, y))) = (by_pointer, self.pointer) {
            let hit = self.hit_at(x, y);
            self.set_hover(hit);
        }
    }

    fn done(&mut self, choice: Option<usize>) {
        self.result = Some(choice);
        // Wake the loop.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }

    fn text(
        &self,
        text: &str,
        font: &str,
        size: f32,
        weight: Weight,
        color: windows::UI::Color,
        max: f32,
    ) -> Result<ui_kit::surface::TextImage> {
        let style = TextStyle { font, size: size * self.scale, weight, color, max_width: max.max(1.0) };
        self.comp.graphics.text(text, &style)
    }

    fn put(&self, img: &ui_kit::surface::TextImage, x: f32, y: f32) -> Result<SpriteVisual> {
        let v = self.comp.compositor.CreateSpriteVisual()?;
        v.SetBrush(&img.brush)?;
        v.SetSize(Vector2 { x: img.width, y: img.height })?;
        v.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        self.layer.Children()?.InsertAtTop(&v)?;
        Ok(v)
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("menu: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let c = self.comp.compositor.clone();
        self.layer.Children()?.RemoveAll()?;
        let w = (WIDTH * s).round();
        let pad = PAD * s;
        let entries = self.page().clone();
        let mut y = pad;
        self.rows.clear();
        let ink = crate::theme::ink;
        let (ar, ag, ab) = crate::theme::accent_rgb();
        let red = argb(255, 0xF2, 0x6B, 0x6B);
        for (i, e) in entries.iter().enumerate() {
            let h = e.height() * s;
            self.rows.push((y, h));
            let hovered = self.hover == Some(Hit::Row(i)) && e.pickable();
            if hovered {
                let fill = match e {
                    Entry::Item { danger: true, .. } => argb(46, 0xF2, 0x6B, 0x6B),
                    _ => ink(22),
                };
                Rounded::filled(&c, &self.layer, fill)?.set_rect(pad, y, w - 2.0 * pad, h, 9.0 * s)?;
            }
            match e {
                Entry::Header { icon, title, note } => {
                    let side = 32.0 * s;
                    let mut tx = pad + 10.0 * s;
                    if let Some(brush) = icon {
                        let v = c.CreateSpriteVisual()?;
                        v.SetBrush(brush)?;
                        v.SetSize(Vector2 { x: side, y: side })?;
                        v.SetOffset(Vector3 { x: tx, y: y + (h - side) / 2.0, z: 0.0 })?;
                        self.layer.Children()?.InsertAtTop(&v)?;
                        tx += side + 12.0 * s;
                    }
                    let max = w - tx - pad - 8.0 * s;
                    let t = self.text(title, TEXT_FONT, HEADING, Weight::SemiBold, ink(STRONG), max)?;
                    match note {
                        Some(n) => {
                            let b = self.text(n, TEXT_FONT, CAPTION, Weight::Regular, ink(FAINT), max)?;
                            let top = y + (h - t.height - b.height) / 2.0;
                            self.put(&t, tx, top)?;
                            self.put(&b, tx, top + t.height)?;
                        }
                        None => {
                            self.put(&t, tx, y + (h - t.height) / 2.0)?;
                        }
                    }
                }
                Entry::Line => {
                    Rounded::filled(&c, &self.layer, ink(28))?.set_rect(
                        pad + 10.0 * s,
                        y + h / 2.0,
                        w - 2.0 * pad - 20.0 * s,
                        1.0_f32.max(s.floor()),
                        0.0,
                    )?;
                }
                Entry::Item { glyph, label, enabled, danger, .. } => {
                    let alpha = if *enabled { 235 } else { 90 };
                    let color = if *danger && *enabled { red } else { ink(alpha) };
                    self.row(glyph.unwrap_or(' '), label, color, y, h, w, false)?;
                }
                Entry::Choice { glyph, label, active, .. } => {
                    let end = if *active { 30.0 * s } else { 0.0 };
                    self.row(*glyph, label, ink(if *active { STRONG } else { SOFT }), y, h, w - end, false)?;
                    if *active {
                        let (font, color) = (ICON_FONT, argb(255, ar, ag, ab));
                        let mark = self.text(&glyph::CHECK.to_string(), font, 12.0, Weight::Regular, color, end)?;
                        self.put(&mark, w - pad - 12.0 * s - mark.width, y + (h - mark.height) / 2.0)?;
                    }
                }
                Entry::Page { glyph, label, .. } => {
                    self.row(glyph.unwrap_or(' '), label, ink(235), y, h, w, true)?;
                }
                Entry::Window { label, active, .. } => {
                    // The window in front is marked with a small accent bar,
                    // not a color that reads like a warning.
                    if *active {
                        Rounded::filled(&c, &self.layer, argb(255, ar, ag, ab))?.set_rect(
                            pad + 3.0 * s,
                            y + h * 0.3,
                            3.0 * s,
                            h * 0.4,
                            1.5 * s,
                        )?;
                    }
                    self.row(
                        glyph::WINDOW,
                        label,
                        ink(if *active { STRONG } else { SOFT }),
                        y,
                        h,
                        w - 34.0 * s,
                        false,
                    )?;
                    // Its own close button, on the right.
                    let side = 26.0 * s;
                    let bx = w - pad - side - 4.0 * s;
                    let by = y + (h - side) / 2.0;
                    if self.hover == Some(Hit::CloseOf(i)) {
                        Rounded::filled(&c, &self.layer, argb(220, 0xD9, 0x3F, 0x3F))?.set_rect(
                            bx,
                            by,
                            side,
                            side,
                            7.0 * s,
                        )?;
                    }
                    let x = self.text(&glyph::CLOSE.to_string(), ICON_FONT, 9.0, Weight::Regular, ink(200), side)?;
                    self.put(&x, bx + (side - x.width) / 2.0, by + (side - x.height) / 2.0)?;
                }
            }
            y += h;
        }
        let height = (y + pad).round();
        self.glass.set_bounds(0.0, 0.0, w, height)?;
        self.glass.set_corner_radius(RADIUS * s)?;
        self.place(w as i32, height as i32);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        glyph: char,
        label: &str,
        color: windows::UI::Color,
        y: f32,
        h: f32,
        w: f32,
        more: bool,
    ) -> Result<()> {
        let s = self.scale;
        let pad = PAD * s;
        let gx = pad + 12.0 * s;
        let g = self.text(&glyph.to_string(), ICON_FONT, 12.5, Weight::Regular, color, 24.0 * s)?;
        self.put(&g, gx + (16.0 * s - g.width) / 2.0, y + (h - g.height) / 2.0)?;
        let tx = gx + 16.0 * s + 12.0 * s;
        let max = w - tx - pad - if more { 28.0 * s } else { 10.0 * s };
        let t = self.text(label, TEXT_FONT, BODY, Weight::Regular, color, max)?;
        self.put(&t, tx, y + (h - t.height) / 2.0)?;
        if more {
            let m = self.text(
                &glyph::MORE.to_string(),
                ICON_FONT,
                10.0,
                Weight::Regular,
                crate::theme::ink(150),
                20.0 * s,
            )?;
            self.put(&m, w - pad - 14.0 * s - m.width / 2.0, y + (h - m.height) / 2.0)?;
        }
        Ok(())
    }

    /// Places the window next to `at`, away from the dock, inside the
    /// work area, and gives it its rounded shape.
    fn place(&self, w: i32, h: i32) {
        let gap = (8.0 * self.scale) as i32;
        let (ax, ay) = (self.at.x, self.at.y);
        let (mut x, mut y) = match self.side {
            Side::Above => (ax - w / 2, ay - h - gap),
            Side::Right => (ax + gap, ay - h / 2),
            Side::Left => (ax - w - gap, ay - h / 2),
            Side::Below => (ax - w / 2, ay + gap),
            Side::Center => (ax - w / 2, ay - h / 2),
        };
        let wk = self.work;
        x = x.clamp(wk.left + gap, (wk.right - w - gap).max(wk.left));
        y = y.clamp(wk.top + gap, (wk.bottom - h - gap).max(wk.top));
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        crate::motion::shape(self.hwnd, (0, 0), (w, h), RADIUS * self.scale);
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        let (x, y) = (x as f32, y as f32);
        let s = self.scale;
        let w = (WIDTH * s).round();
        let i = self.rows.iter().position(|&(top, h)| y >= top && y < top + h)?;
        let e = self.page().get(i)?;
        if !e.pickable() {
            return None;
        }
        if matches!(e, Entry::Window { .. }) && x >= w - PAD * s - 34.0 * s {
            return Some(Hit::CloseOf(i));
        }
        Some(Hit::Row(i))
    }

    fn set_hover(&mut self, hit: Option<Hit>) {
        if hit != self.hover {
            self.hover = hit;
            self.render();
        }
    }

    fn pick(&mut self, hit: Hit) {
        let entry = match hit {
            Hit::Row(i) | Hit::CloseOf(i) => self.page().get(i).cloned(),
        };
        match (hit, entry) {
            (Hit::CloseOf(_), Some(Entry::Window { close, .. })) => self.done(Some(close)),
            (_, Some(Entry::Choice { id, .. } | Entry::Window { id, .. })) => self.done(Some(id)),
            (_, Some(Entry::Item { id, enabled: true, .. })) => self.done(Some(id)),
            (_, Some(Entry::Page { label, entries, .. })) => {
                let mut page =
                    vec![Entry::Item { id: usize::MAX, glyph: Some(glyph::BACK), label, enabled: true, danger: false }];
                page.push(Entry::Line);
                page.extend(entries);
                self.pages.push(page);
                self.hover = None;
                self.render();
            }
            _ => {}
        }
    }

    fn back(&mut self) -> bool {
        if self.pages.len() > 1 {
            self.pages.pop();
            self.hover = None;
            self.render();
            return true;
        }
        false
    }

    fn on_key(&mut self, vk: u16) {
        let count = self.page().len();
        let step = |from: Option<usize>, down: bool| -> Option<usize> {
            let mut i = from.unwrap_or(if down { count - 1 } else { 0 });
            for _ in 0..count {
                i = if down { (i + 1) % count } else { (i + count - 1) % count };
                if self.page()[i].pickable() {
                    return Some(i);
                }
            }
            None
        };
        let current = match self.hover {
            Some(Hit::Row(i)) | Some(Hit::CloseOf(i)) => Some(i),
            None => None,
        };
        match vk {
            v if v == VK_DOWN.0 => {
                let next = step(current, true).map(Hit::Row);
                self.set_hover(next);
            }
            v if v == VK_UP.0 => {
                let next = step(current, false).map(Hit::Row);
                self.set_hover(next);
            }
            v if v == VK_RETURN.0 || v == VK_SPACE.0 || v == VK_RIGHT.0 => {
                if let Some(hit) = self.hover {
                    if vk != VK_RIGHT.0 || matches!(self.page().get(current.unwrap_or(0)), Some(Entry::Page { .. })) {
                        self.pick_or_back(hit);
                    }
                }
            }
            v if v == VK_LEFT.0 => {
                self.back();
            }
            // Esc goes back a page, or closes the menu on the first one.
            v if v == VK_ESCAPE.0 && !self.back() => self.done(None),
            _ => {}
        }
    }

    /// The first row of a page is its way back.
    fn pick_or_back(&mut self, hit: Hit) {
        if let Hit::Row(i) = hit {
            if matches!(self.page().get(i), Some(Entry::Item { id: usize::MAX, .. })) {
                self.back();
                return;
            }
        }
        self.pick(hit);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Its answers would reach a menu opened after it.
    if crate::motion::closing(hwnd) {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32);
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = point();
            with(|s| {
                if s.pointer != Some((x, y)) {
                    s.pointer = Some((x, y));
                    let hit = s.hit_at(x, y);
                    s.set_hover(hit);
                }
            });
            unsafe {
                let mut track = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                    cbSize: size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                    dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut track);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with(|s| s.set_hover(None));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = point();
            with(|s| {
                if let Some(hit) = s.hit_at(x, y) {
                    s.pick_or_back(hit);
                }
            });
            return LRESULT(0);
        }
        // A right click on the desktop, which Windows never sees.
        WM_CLOSE => {
            with(|s| s.done(None));
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER_FOCUS => {
            // Another window in front (a click elsewhere): close.
            let front = unsafe { GetForegroundWindow() };
            if front != hwnd {
                with(|s| s.done(None));
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
