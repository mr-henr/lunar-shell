//! Stacks: the panel a dock folder or app group opens. A grid of big icons
//! with names over glass, next to the dock icon, like the stacks of the
//! macOS dock. A folder shows its newest files (or by name) and opens them
//! in a click; a group shows its apps, a small dock of its own. A right
//! click on an icon offers the rest (show in folder, take out of the group).

use crate::canvas::{Canvas, Style};
use crate::text::{BODY, CAPTION, FAINT, HEADING, PANEL_RADIUS, SOFT, STRONG};
use lunar_core::config::DockPosition;
use lunar_core::i18n::Lang;
use shell_win::windows_list;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::surface::Weight;
use ui_kit::{Color, Composition, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE,
    SW_SHOW, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::CompositionSurfaceBrush;

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_FOCUS: usize = 81;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";

const COLS: usize = 5;
const CELL_W: f32 = 96.0;
const CELL_H: f32 = 100.0;
const ICON: f32 = 48.0;
const PAD: f32 = 16.0;
const HEADER_H: f32 = 58.0;
/// Rows shown before the grid scrolls.
const MAX_ROWS: usize = 4;
/// Icon size asked of the shell, in pixels.
const ICON_PX: i32 = 96;

const DESIGNED_TINT: Color = Color { A: 170, R: 20, G: 22, B: 27 };

/// What the panel shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A folder pinned on the dock, by its path.
    Folder(String),
    /// A group of apps, by its pin id (`lunar:group:N`).
    Group(String),
    /// The island's file shelf.
    Shelf,
}

/// Where the panel opens from its anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
    Right,
    Left,
}

impl From<DockPosition> for Side {
    fn from(p: DockPosition) -> Self {
        match p {
            DockPosition::Bottom => Side::Above,
            DockPosition::Left => Side::Right,
            DockPosition::Right => Side::Left,
        }
    }
}

/// One icon of the grid.
#[derive(Debug, Clone)]
pub struct Cell {
    pub name: String,
    pub path: String,
    pub args: Option<String>,
}

/// What the user did, for the dock to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Open the cell's file or app.
    Open(usize),
    /// Show the cell's file in Explorer.
    Reveal(usize),
    /// Open the folder itself in Explorer.
    OpenFolder,
    /// Sort the folder by name (true) or by date (false).
    SortByName(bool),
    /// Take app `n` out of the group, back onto the dock.
    TakeOut(usize),
    /// Undo the group: its apps go back onto the dock.
    Ungroup,
    /// Put the cell's file on the clipboard, to paste in a folder.
    Copy(usize),
    /// Every shelf file on the clipboard.
    CopyAll,
    /// Take file `n` off the shelf.
    Remove(usize),
    /// Empty the shelf.
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Cell(usize),
    Explorer,
    Sort,
    Ungroup,
    CopyAll,
    Clear,
}

fn words(lang: Lang, en: &'static str, pt: &'static str) -> &'static str {
    match lang {
        Lang::PtBr => pt,
        _ => en,
    }
}

pub struct StackPanel {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    lang: Lang,
    glass: Glass,
    canvas: Canvas,
    title: String,
    source: Source,
    cells: Vec<Cell>,
    images: Vec<Option<CompositionSurfaceBrush>>,
    by_name: bool,
    /// Items of the folder not in the stack.
    more: usize,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    /// Screen point the panel points at (the dock icon's far side) and the
    /// dock's edge.
    anchor: (i32, i32),
    side: Side,
    width: f32,
    height: f32,
    window_h: f32,
    /// First row of the grid shown.
    scroll: usize,
    /// Rows the grid has, for scrolling.
    rows: usize,
    visible: bool,
    shown_at: Instant,
    had_focus: bool,
    /// A context menu of the panel is open: focus moving to it is fine.
    in_menu: bool,
    /// A cell pressed and where, until released or dragged out.
    press: Option<(usize, f32, f32)>,
    actions: Vec<(Source, Action, Option<Cell>)>,
}

impl StackPanel {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: PANEL_RADIUS, tint: DESIGNED_TINT, edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let canvas = Canvas::new(comp.clone(), &win)?;
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            lang,
            glass,
            canvas,
            title: String::new(),
            source: Source::Folder(String::new()),
            cells: Vec::new(),
            images: Vec::new(),
            by_name: false,
            more: 0,
            hits: Vec::new(),
            hover: None,
            tracking: false,
            anchor: (0, 0),
            side: Side::Above,
            press: None,
            width: 0.0,
            height: 0.0,
            window_h: 0.0,
            scroll: 0,
            rows: 0,
            visible: false,
            shown_at: Instant::now(),
            had_focus: false,
            in_menu: false,
            actions: Vec::new(),
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// What is open now, so a second click on the same dock icon closes it.
    pub fn source(&self) -> Option<&Source> {
        self.visible.then_some(&self.source)
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.canvas.clear_cache();
        }
    }

    /// Opens the panel for `source` with `cells`, pointing at `anchor` on
    /// the screen from the dock on `side`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        title: String,
        source: Source,
        cells: Vec<Cell>,
        by_name: bool,
        more: usize,
        anchor: (i32, i32),
        side: Side,
    ) {
        self.more = more;
        let same = self.visible && self.source == source;
        // A new order starts from the top.
        let resorted = same && by_name != self.by_name;
        self.title = title;
        self.source = source;
        self.by_name = by_name;
        self.anchor = anchor;
        self.side = side;
        if !same || resorted {
            self.scroll = 0;
        }
        self.hover = None;
        // Icons from the shell: thumbnails for pictures, the app's icon for
        // programs and shortcuts.
        self.images = cells.iter().map(|c| self.icon(&c.path)).collect();
        self.cells = cells;
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.canvas.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let cols = COLS.min(self.cells.len().max(3)) as f32;
        self.width = ((cols * CELL_W + 2.0 * PAD) * self.canvas.scale).round();
        self.render();
        if !same {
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
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
        }
        if crate::motion::close(self.hwnd, &self._win.root) {
            self.release();
        }
    }

    /// Lets go of what only an open panel needs.
    fn release(&mut self) {
        self.cells.clear();
        self.images.clear();
        self.canvas.release();
    }

    /// The actions taken since the last call, with the cell they are about.
    pub fn take_actions(&mut self) -> Vec<(Source, Action, Option<Cell>)> {
        std::mem::take(&mut self.actions)
    }

    fn icon(&self, path: &str) -> Option<CompositionSurfaceBrush> {
        let px = shell_win::icons::for_shell_item(path, ICON_PX).or_else(|| shell_win::icons::for_path(path))?;
        self.comp.graphics.image_brush(px.width, px.height, &px.bgra, ICON_PX as u32).ok()
    }

    fn check_focus(&mut self) {
        if self.in_menu {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    fn fit_window(&mut self) {
        let s = self.canvas.scale;
        let work = shell_win::monitors::chosen().work;
        let margin = (10.0 * s) as i32;
        let max_h = (work.bottom - work.top - 2 * margin).max(200);
        let h = (self.height.ceil() as i32).min(max_h);
        let w = self.width as i32;
        self.window_h = h as f32;
        let (ax, ay) = self.anchor;
        let gap = (8.0 * s) as i32;
        let (x, y) = match self.side {
            Side::Above => (ax - w / 2, ay - gap - h),
            Side::Below => (ax - w / 2, ay + gap),
            Side::Right => (ax + gap, ay - h / 2),
            Side::Left => (ax - gap - w, ay - h / 2),
        };
        let x = x.clamp(work.left + margin, (work.right - margin - w).max(work.left + margin));
        let y = y.clamp(work.top + margin, (work.bottom - margin - h).max(work.top + margin));
        crate::motion::shape(self.hwnd, (0, 0), (w, h), PANEL_RADIUS * s);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("stack panel: {e}");
        }
        self.fit_window();
        if let Err(e) = self.glass.set_bounds(0.0, 0.0, self.width, self.window_h) {
            log::warn!("stack panel: {e}");
        }
    }

    /// A pill button at the header's right, before `right`; returns its left.
    fn button(&mut self, text: &str, glyph: char, right: f32, y: f32, hit: Hit) -> Result<f32> {
        let s = self.canvas.scale;
        let t = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
        let g = Style(ICON_FONT, 11.0, Weight::Regular, 235);
        let (tw, th) = self.canvas.measure(text, t, 300.0 * s)?;
        let (gw, gh) = self.canvas.measure(&glyph.to_string(), g, 40.0 * s)?;
        let (bw, bh) = (gw + 6.0 * s + tw + 22.0 * s, 28.0 * s);
        let x = right - bw;
        let lit = self.hover == Some(hit);
        self.canvas.rect(x, y, bw, bh, bh / 2.0, crate::theme::ink(if lit { 42 } else { 24 }))?;
        self.canvas.text(&glyph.to_string(), g, 40.0 * s, x + 11.0 * s, y + (bh - gh) / 2.0)?;
        self.canvas.text(text, t, 300.0 * s, x + 11.0 * s + gw + 6.0 * s, y + (bh - th) / 2.0)?;
        self.hits.push((x, y, bw, bh, hit));
        Ok(x)
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.canvas.scale;
        let lang = self.lang;
        let w = self.width;
        let pad = PAD * s;
        self.hits.clear();
        self.canvas.begin();

        // Header: name and count, and the buttons on the right.
        let n = self.cells.len();
        let count = match (lang, n + self.more) {
            (Lang::PtBr, 1) => "1 item".to_string(),
            (Lang::PtBr, n) => format!("{n} itens"),
            (_, 1) => "1 item".to_string(),
            (_, n) => format!("{n} items"),
        };
        let by = pad;
        let mut right = w - pad;
        match self.source {
            Source::Folder(_) => {
                right = self.button(
                    words(lang, "Open in Explorer", "Abrir no Explorer"),
                    '\u{E838}',
                    right,
                    by,
                    Hit::Explorer,
                )? - 6.0 * s;
                let sort =
                    if self.by_name { words(lang, "By name", "Por nome") } else { words(lang, "Newest", "Recentes") };
                right = self.button(sort, '\u{E8CB}', right, by, Hit::Sort)? - 6.0 * s;
            }
            Source::Group(_) => {
                right = self.button(words(lang, "Ungroup", "Desfazer grupo"), '\u{E8C6}', right, by, Hit::Ungroup)?
                    - 6.0 * s;
            }
            Source::Shelf if n > 0 => {
                right = self.button(words(lang, "Clear", "Limpar"), '\u{E74D}', right, by, Hit::Clear)? - 6.0 * s;
                right =
                    self.button(words(lang, "Copy all", "Copiar tudo"), '\u{E8C8}', right, by, Hit::CopyAll)? - 6.0 * s;
            }
            Source::Shelf => {}
        }
        let title_w = (right - pad - 8.0 * s).max(60.0 * s);
        let (_, th) = self.canvas.text(
            &self.title,
            Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG),
            title_w,
            pad,
            by - 2.0 * s,
        )?;
        self.canvas.text(&count, Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT), title_w, pad, by + th - 2.0 * s)?;

        // The grid.
        let top = HEADER_H * s;
        let (cw, ch) = (CELL_W * s, CELL_H * s);
        if n == 0 {
            let empty = match self.source {
                Source::Folder(_) => words(lang, "This folder is empty.", "Esta pasta está vazia."),
                Source::Group(_) => words(
                    lang,
                    "Empty group. Right-click an app on the dock and choose \"Add to group\".",
                    "Grupo vazio. Clique com o botão direito num app da dock e escolha \"Adicionar ao grupo\".",
                ),
                Source::Shelf => words(
                    lang,
                    "The shelf is empty. Drag files onto the top bar to keep them here, then drag them out wherever you need them.",
                    "A prateleira está vazia. Arraste arquivos para a barra superior para guardá-los aqui e depois arraste-os para onde precisar.",
                ),
            };
            let (_, eh) = self.canvas.text_box(
                empty,
                Style(TEXT_FONT, BODY, Weight::Regular, SOFT),
                w - 2.0 * pad,
                Some(60.0 * s),
                pad,
                top + 8.0 * s,
            )?;
            self.height = top + eh + 8.0 * s + pad;
        }
        let cols = ((w - 2.0 * pad) / cw).floor().max(1.0) as usize;
        let grid_x = (w - cols as f32 * cw) / 2.0;
        let rows = n.div_ceil(cols);
        self.rows = rows;
        let visible_rows = rows.min(MAX_ROWS);
        self.scroll = self.scroll.min(rows - visible_rows);
        let view_h = visible_rows as f32 * ch;
        let cells = self.cells.clone();
        for (i, cell) in cells.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            if r < self.scroll || r >= self.scroll + visible_rows {
                continue;
            }
            let x = grid_x + c as f32 * cw;
            let y = top + (r - self.scroll) as f32 * ch;
            if self.hover == Some(Hit::Cell(i)) {
                self.canvas.rect(
                    x + 4.0 * s,
                    y + 2.0 * s,
                    cw - 8.0 * s,
                    ch - 4.0 * s,
                    12.0 * s,
                    crate::theme::ink(26),
                )?;
            }
            let icon = ICON * s;
            let ix = x + (cw - icon) / 2.0;
            let iy = y + 10.0 * s;
            match self.images.get(i).cloned().flatten() {
                Some(b) => self.canvas.image(&b, ix, iy, icon, icon)?,
                None => {
                    let g = Style(ICON_FONT, 30.0, Weight::Regular, 200);
                    let (gw, gh) = self.canvas.measure("\u{E7C3}", g, icon * 2.0)?;
                    self.canvas.text("\u{E7C3}", g, icon * 2.0, x + (cw - gw) / 2.0, iy + (icon - gh) / 2.0)?;
                }
            }
            let name_style = Style(TEXT_FONT, CAPTION, Weight::Regular, STRONG);
            // A long name keeps its start and its end ("lunar-diagn…0321.txt").
            let name = short_name(&cell.name);
            let cell = Cell { name, ..cell.clone() };
            let max_w = cw - 10.0 * s;
            let (nw, _) = self.canvas.measure(&cell.name, name_style, max_w)?;
            self.canvas.text_box(
                &cell.name,
                name_style,
                max_w,
                Some(30.0 * s),
                x + (cw - nw.min(max_w)) / 2.0,
                iy + icon + 6.0 * s,
            )?;
            self.hits.push((x, y, cw, ch, Hit::Cell(i)));
        }
        if n > 0 {
            self.height = top + view_h + pad * 0.6;
            // A thin scrollbar when the grid has more rows than shown.
            if rows > visible_rows {
                let track = view_h - 8.0 * s;
                let thumb = (track * visible_rows as f32 / rows as f32).max(20.0 * s);
                let at = top + 4.0 * s + (track - thumb) * self.scroll as f32 / (rows - visible_rows) as f32;
                self.canvas.rect(w - 7.0 * s, top + 4.0 * s, 3.0 * s, track, 1.5 * s, crate::theme::ink(18))?;
                self.canvas.rect(w - 7.0 * s, at, 3.0 * s, thumb, 1.5 * s, crate::theme::ink(110))?;
            }
            // The folder has more than the stack shows: say so.
            if self.more > 0 {
                let text = match lang {
                    Lang::PtBr => format!("+{} itens na pasta. Use \"Abrir no Explorer\" para ver todos.", self.more),
                    _ => format!("+{} more in the folder. Use \"Open in Explorer\" to see them all.", self.more),
                };
                let st = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
                let (_, mh) = self.canvas.text(&text, st, w - 2.0 * pad, pad, self.height)?;
                self.height += mh + pad * 0.6;
            }
        }
        self.glass.set_corner_radius(PANEL_RADIUS * s)?;
        self.canvas.end()
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().find(|(hx, hy, hw, hh, _)| x >= *hx && x < hx + hw && y >= *hy && y < hy + hh).map(|h| h.4)
    }

    fn act(&mut self, action: Action, cell: Option<usize>) {
        let c = cell.and_then(|i| self.cells.get(i).cloned());
        self.actions.push((self.source.clone(), action, c));
    }

    fn on_click(&mut self, x: f32, y: f32) {
        match self.hit(x, y) {
            Some(Hit::Cell(i)) => {
                self.act(Action::Open(i), Some(i));
                self.hide();
            }
            Some(Hit::Explorer) => {
                self.act(Action::OpenFolder, None);
                self.hide();
            }
            Some(Hit::Sort) => self.act(Action::SortByName(!self.by_name), None),
            Some(Hit::Ungroup) => {
                self.act(Action::Ungroup, None);
                self.hide();
            }
            Some(Hit::CopyAll) => self.act(Action::CopyAll, None),
            Some(Hit::Clear) => {
                self.act(Action::Clear, None);
                self.hide();
            }
            None => {}
        }
    }

    /// The menu of one icon: open it, and show it in its folder or take
    /// it out of the group.
    fn cell_menu(&mut self, i: usize) {
        use crate::menu::{glyph, Entry, Side};
        let lang = self.lang;
        let Some(cell) = self.cells.get(i).cloned() else { return };
        let mut entries = vec![
            Entry::Header {
                icon: self.images.get(i).cloned().flatten().and_then(|b| windows::core::Interface::cast(&b).ok()),
                title: cell.name,
                note: None,
            },
            Entry::Line,
            Entry::item(1, glyph::NEW_WINDOW, words(lang, "Open", "Abrir")),
        ];
        match self.source {
            Source::Folder(_) => {
                entries.push(Entry::item(2, glyph::FOLDER, words(lang, "Show in folder", "Mostrar na pasta")))
            }
            Source::Group(_) => {
                entries.push(Entry::item(3, glyph::UNPIN, words(lang, "Take out of the group", "Tirar do grupo")))
            }
            Source::Shelf => {
                entries.push(Entry::item(2, glyph::FOLDER, words(lang, "Show in folder", "Mostrar na pasta")));
                entries.push(Entry::item(4, '\u{E8C8}', words(lang, "Copy", "Copiar")));
                entries.push(Entry::item(5, glyph::DELETE, words(lang, "Take off the shelf", "Tirar da prateleira")));
            }
        }
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let work = shell_win::monitors::chosen().work;
        self.in_menu = true;
        let picked = crate::menu::show(&self.comp, entries, at, Side::Above, work);
        self.in_menu = false;
        self.had_focus = false;
        self.shown_at = Instant::now();
        windows_list::force_foreground(self.hwnd);
        match picked {
            Some(1) => {
                self.act(Action::Open(i), Some(i));
                self.hide();
            }
            Some(2) => {
                self.act(Action::Reveal(i), Some(i));
                self.hide();
            }
            Some(3) => self.act(Action::TakeOut(i), Some(i)),
            Some(4) => self.act(Action::Copy(i), Some(i)),
            Some(5) => self.act(Action::Remove(i), Some(i)),
            _ => {}
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => self.hide(),
            WM_MOUSEMOVE => {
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
                let (x, y) = point();
                // Pulled out of the panel: drag the file like from Explorer.
                if let Some((i, px, py)) = self.press {
                    let far = (x - px).abs().max((y - py).abs()) > 6.0 * self.canvas.scale;
                    let down = wparam.0 & 0x0001 != 0;
                    if !down {
                        self.press = None;
                    } else if far && !matches!(self.source, Source::Group(_)) {
                        self.press = None;
                        if let Some(c) = self.cells.get(i).cloned() {
                            self.in_menu = true;
                            shell_win::dragdrop::drag_files(self.hwnd, &[c.path]);
                            self.in_menu = false;
                            self.had_focus = false;
                            self.shown_at = Instant::now();
                        }
                        return Some(LRESULT(0));
                    }
                }
                let hit = self.hit(x, y);
                if hit != self.hover {
                    self.hover = hit;
                    self.render();
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.hover.take().is_some() && self.visible {
                    self.render();
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                if let Some(Hit::Cell(i)) = self.hit(x, y) {
                    self.press = Some((i, x, y));
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                // A drag ends elsewhere: only a press here and now clicks.
                if self.press.take().is_some() || !matches!(self.hit(x, y), Some(Hit::Cell(_))) {
                    self.on_click(x, y);
                }
            }
            WM_RBUTTONUP => {
                let (x, y) = point();
                if let Some(Hit::Cell(i)) = self.hit(x, y) {
                    self.cell_menu(i);
                }
            }
            WM_MOUSEWHEEL => {
                // A row a notch.
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                let max = self.rows.saturating_sub(MAX_ROWS);
                let steps = (i32::from(delta).unsigned_abs() as usize).div_ceil(120).max(1);
                let next = if delta < 0 { (self.scroll + steps).min(max) } else { self.scroll.saturating_sub(steps) };
                if next != self.scroll {
                    self.scroll = next;
                    self.hover = None;
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                if crate::motion::finish(self.hwnd) {
                    self.release();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// A long file name with its middle cut out, so both its start and its
/// extension show under the icon.
fn short_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 24 {
        return name.to_string();
    }
    let head: String = chars[..13].iter().collect();
    let tail: String = chars[chars.len() - 9..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_keep_start_and_end() {
        assert_eq!(short_name("notes.txt"), "notes.txt");
        assert_eq!(short_name("lunar-diagnostico-2026-12-09-0321.txt"), "lunar-diagnos…-0321.txt");
    }
}
