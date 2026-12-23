//! The window switcher that takes the place of Windows' Alt+Tab: a glass
//! panel with a live thumbnail of each window (drawn by DWM), its icon and
//! its title, by last use.
//!
//! The panel never takes the focus: the keys come from the keyboard hook,
//! decided in [`lunar_core::switcher`]. A quick Alt+Tab goes to the previous
//! window without showing anything.

use lunar_core::switcher::{self, Action, Grid, HEADER, HEADER_GAP, PAD};
use shell_win::thumbnail::Thumbnail;
use shell_win::windows_list::{self, AppWindow};
use shell_win::{icons, keyboard};
use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON: f32 = 18.0;
const RADIUS: f32 = 18.0;
/// Share of the monitor the panel may take.
const AREA: f32 = 0.86;
/// A shorter Alt+Tab switches without showing the panel.
const TIMER_SHOW: usize = 90;
const SHOW_DELAY_MS: u32 = 90;
/// Notices Alt going up where the hook cannot see it.
const TIMER_ALT: usize = 91;
const ALT_MS: u32 = 120;
/// Icons kept between uses.
const ICON_MEMORY: usize = 48;

struct Card {
    /// Held so DWM keeps drawing it; unregistered on drop.
    _thumb: Option<Thumbnail>,
    visuals: Vec<SpriteVisual>,
}

pub struct Switcher {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    glass: Glass,
    layer: ContainerVisual,
    highlight: Rounded,
    icons: HashMap<(String, u32), CompositionSurfaceBrush>,
    /// Windows by last use, the newest first.
    recent: Vec<isize>,
    windows: Vec<AppWindow>,
    cards: Vec<Card>,
    grid: Grid,
    chosen: usize,
    scale: f32,
    open: bool,
    visible: bool,
    /// The self-test holds no Alt.
    held_by_test: bool,
    /// Where the pointer was when the panel opened: only a real move
    /// chooses a card.
    pointer: Option<(i32, i32)>,
}

impl Switcher {
    pub fn new(hwnd: HWND, comp: Rc<Composition>) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: RADIUS, tint: argb(170, 20, 22, 27), edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let layer = c.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&layer)?;
        let highlight = Rounded::new(c, &layer)?;
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            glass,
            layer,
            highlight,
            icons: HashMap::new(),
            recent: Vec::new(),
            windows: Vec::new(),
            cards: Vec::new(),
            grid: Grid::new(0, (0.0, 0.0)),
            chosen: 0,
            scale: 1.0,
            open: false,
            visible: false,
            held_by_test: false,
            pointer: None,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Follows which window is in front, for the order of the cards.
    pub fn note_front(&mut self) {
        if !self.open {
            switcher::note(&mut self.recent, windows_list::foreground());
        }
    }

    pub fn on_action(&mut self, action: Action) {
        match action {
            Action::Next | Action::Previous if !self.open => self.open(action == Action::Previous),
            _ if !self.open => {}
            Action::Commit => self.commit(),
            Action::Cancel => self.close(),
            Action::Close => self.close_chosen(),
            step => self.choose(self.grid.step(self.chosen, step)),
        }
    }

    /// Opens the panel at once and leaves it open (self-test).
    pub fn show_for_test(&mut self) {
        self.open(false);
        self.held_by_test = true;
        self.show();
    }

    fn open(&mut self, backward: bool) {
        self.note_front();
        let mut found = windows_list::enumerate_all();
        let handles: Vec<isize> = found.iter().map(|w| w.hwnd).collect();
        let order = switcher::order(&handles, &self.recent);
        found.sort_by_key(|w| order.iter().position(|h| *h == w.hwnd));
        self.windows = found;
        self.open = true;
        self.held_by_test = false;
        self.pointer = None;
        self.measure();
        let shown = &order[..self.windows.len()];
        self.chosen = switcher::first_choice(shown, windows_list::foreground(), backward);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SHOW, SHOW_DELAY_MS, None);
            SetTimer(Some(self.hwnd), TIMER_ALT, ALT_MS, None);
        }
    }

    /// The monitor of the window in front, and its scale.
    fn monitor(&self) -> (RECT, f32) {
        let front = HWND(windows_list::foreground() as *mut _);
        let monitor = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dx, mut dy) = (96, 96);
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        (info.rcMonitor, dx as f32 / 96.0)
    }

    /// Picks the size of the cards; windows that do not fit are left out.
    fn measure(&mut self) {
        let (mon, s) = self.monitor();
        self.scale = s;
        let area = ((mon.right - mon.left) as f32 / s * AREA, (mon.bottom - mon.top) as f32 / s * AREA);
        self.grid = Grid::new(self.windows.len(), area);
        self.windows.truncate(self.grid.count);
    }

    fn show(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SHOW);
        }
        if !self.open || self.windows.is_empty() {
            return;
        }
        if let Err(e) = self.try_show() {
            log::warn!("switcher: {e}");
        }
    }

    fn try_show(&mut self) -> Result<()> {
        self.clear();
        let s = self.scale;
        let (mon, _) = self.monitor();
        let (w, h) = self.grid.size();
        let (w, h) = ((w * s).ceil(), (h * s).ceil());
        self.glass.set_bounds(0.0, 0.0, w, h)?;
        self.glass.set_corner_radius(RADIUS * s)?;
        self.highlight.set_fill(&self.comp.compositor, crate::theme::row(46))?;
        for i in 0..self.windows.len() {
            let card = self.card(i)?;
            self.cards.push(card);
        }
        self.place_highlight()?;
        let x = mon.left + (mon.right - mon.left - w as i32) / 2;
        let y = mon.top + (mon.bottom - mon.top - h as i32) / 2;
        unsafe {
            SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w as i32, h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
        }
        self.visible = true;
        Ok(())
    }

    fn card(&mut self, i: usize) -> Result<Card> {
        let s = self.scale;
        let window = self.windows[i].clone();
        let (x, y) = self.grid.at(i);
        let (x, y) = ((x + PAD) * s, (y + PAD) * s);
        let (tw, th) = (self.grid.thumb.0 * s, self.grid.thumb.1 * s);
        let mut visuals = Vec::new();

        let size = (ICON * s).round();
        let icon = self.icon(&window, size as u32);
        if let Some(brush) = &icon {
            let v = self.sprite()?;
            v.SetBrush(brush)?;
            v.SetSize(Vector2 { x: size, y: size })?;
            v.SetOffset(Vector3 { x: x.round(), y: (y + (HEADER * s - size) / 2.0).round(), z: 0.0 })?;
            visuals.push(v);
        }
        let indent = if icon.is_some() { size + 8.0 * s } else { 0.0 };
        let text = self.comp.graphics.text(
            if window.title.is_empty() { "…" } else { &window.title },
            &TextStyle {
                font: TEXT_FONT,
                size: 12.5 * s,
                weight: Weight::Regular,
                color: crate::theme::ink(if window.minimized { 165 } else { 235 }),
                max_width: tw - indent,
            },
        )?;
        let v = self.sprite()?;
        v.SetBrush(&text.brush)?;
        v.SetSize(Vector2 { x: text.width, y: text.height })?;
        v.SetOffset(Vector3 { x: (x + indent).round(), y: (y + (HEADER * s - text.height) / 2.0).round(), z: 0.0 })?;
        visuals.push(v);

        let top = y + (HEADER + HEADER_GAP) * s;
        let thumb = Thumbnail::new(self.hwnd, window.handle()).ok();
        let picture = thumb.as_ref().and_then(|t| t.source_size()).filter(|_| !window.minimized);
        if let (Some(t), Some((sw, sh))) = (&thumb, picture) {
            let fit = (tw / sw).min(th / sh).min(1.0);
            let (dw, dh) = (sw * fit, sh * fit);
            let (dx, dy) = (x + (tw - dw) / 2.0, top + (th - dh) / 2.0);
            let rect = RECT { left: dx as i32, top: dy as i32, right: (dx + dw) as i32, bottom: (dy + dh) as i32 };
            t.place(rect, 255)?;
        } else {
            // Windows keeps no picture of a minimized window: its icon.
            let size = (56.0 * s).min(th * 0.6).round();
            if let Some(brush) = self.icon(&window, size as u32) {
                let v = self.sprite()?;
                v.SetBrush(&brush)?;
                v.SetSize(Vector2 { x: size, y: size })?;
                v.SetOffset(Vector3 {
                    x: (x + (tw - size) / 2.0).round(),
                    y: (top + (th - size) / 2.0).round(),
                    z: 0.0,
                })?;
                v.SetOpacity(0.8)?;
                visuals.push(v);
            }
        }
        Ok(Card { _thumb: thumb, visuals })
    }

    fn sprite(&self) -> Result<SpriteVisual> {
        let v = self.comp.compositor.CreateSpriteVisual()?;
        self.layer.Children()?.InsertAtTop(&v)?;
        Ok(v)
    }

    fn icon(&mut self, window: &AppWindow, size: u32) -> Option<CompositionSurfaceBrush> {
        let key = (window.app_key.clone(), size);
        if let Some(brush) = self.icons.get(&key) {
            return Some(brush.clone());
        }
        let px = crate::dock::app_pixels(&window.exe_path).or_else(|| icons::for_window(window.handle()))?;
        let brush = self.comp.graphics.image_brush(px.width, px.height, &px.bgra, size).ok()?;
        if self.icons.len() >= ICON_MEMORY {
            self.icons.clear();
        }
        self.icons.insert(key, brush.clone());
        Some(brush)
    }

    fn place_highlight(&self) -> Result<()> {
        let s = self.scale;
        let (x, y) = self.grid.at(self.chosen);
        let (w, h) = self.grid.card();
        self.highlight.set_rect(x * s, y * s, w * s, h * s, 12.0 * s)
    }

    fn choose(&mut self, i: usize) {
        self.chosen = i;
        if self.visible {
            if let Err(e) = self.place_highlight() {
                log::warn!("switcher: {e}");
            }
        }
    }

    fn commit(&mut self) {
        let target = self.windows.get(self.chosen).map(|w| w.handle());
        self.close();
        if let Some(window) = target {
            if window.0 as isize != windows_list::foreground() {
                windows_list::allow_foreground();
                windows_list::activate(window);
            }
        }
    }

    fn close_chosen(&mut self) {
        if self.chosen >= self.windows.len() {
            return;
        }
        let window = self.windows.remove(self.chosen);
        log::info!("switcher: closing a window");
        windows_list::close(window.handle());
        if self.windows.is_empty() {
            self.close();
            return;
        }
        self.measure();
        self.chosen = self.chosen.min(self.windows.len().saturating_sub(1));
        if self.visible {
            self.show();
        }
    }

    fn clear(&mut self) {
        if let Ok(children) = self.layer.Children() {
            for v in self.cards.iter().flat_map(|c| &c.visuals) {
                let _ = children.Remove(v);
            }
        }
        // Dropping the cards unregisters their thumbnails.
        self.cards.clear();
    }

    /// Puts the panel away without switching.
    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.visible = false;
        keyboard::switcher_closed();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SHOW);
            let _ = KillTimer(Some(self.hwnd), TIMER_ALT);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.clear();
        self.windows.clear();
    }

    fn card_at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        let (w, h) = self.grid.card();
        (0..self.windows.len()).find(|&i| {
            let (cx, cy) = self.grid.at(i);
            x >= cx && x < cx + w && y >= cy && y < cy + h
        })
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let (x, y) = ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32);
        match msg {
            WM_TIMER if wparam.0 == TIMER_SHOW => self.show(),
            WM_TIMER if wparam.0 == TIMER_ALT => {
                let alt = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
                if self.open && !alt && !self.held_by_test {
                    self.commit();
                }
            }
            WM_MOUSEMOVE => {
                // Windows sends one when the panel opens under the pointer.
                let moved = self.pointer.replace((x, y)).is_some_and(|p| p != (x, y));
                if let Some(i) = self.card_at(x, y).filter(|_| moved) {
                    self.choose(i);
                }
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                if let Some(i) = self.card_at(x, y) {
                    self.choose(i);
                    if msg == WM_LBUTTONUP {
                        self.commit();
                    } else {
                        self.close_chosen();
                    }
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
