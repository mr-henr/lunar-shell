//! The window switcher that takes the place of Windows' Alt+Tab: a glass
//! panel with a live thumbnail of each window (drawn by DWM), its icon and
//! its title, by last use.
//!
//! The panel never takes the focus: the keys come from the keyboard hook,
//! decided in [`lunar_core::switcher`]. A quick Alt+Tab goes to the previous
//! window without showing anything.
//!
//! Win+Tab opens the same panel as a task view: it takes the focus, stays
//! until something is chosen and has a button for each virtual desktop.
//! Beside a snapped window it offers the others for the empty part of the
//! screen.

use crate::text::{BODY, PANEL_RADIUS, SOFT, STRONG};
use lunar_core::desktops::{walk, Desktops, Spot};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::snap::{Area, Zone};
use lunar_core::switcher::{self, Action, Grid, HEADER, HEADER_GAP, MARGIN, PAD};
use shell_win::thumbnail::Thumbnail;
use shell_win::windows_list::{self, AppWindow};
use shell_win::{desktops, icons, keyboard};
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
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_ACTIVATE,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON: f32 = 18.0;
const RADIUS: f32 = PANEL_RADIUS;
/// Share of the monitor the panel may take.
const AREA: f32 = 0.86;
/// A shorter Alt+Tab switches without showing the panel.
const TIMER_SHOW: usize = 90;
const SHOW_DELAY_MS: u32 = 90;
/// Notices Alt going up where the hook cannot see it.
const TIMER_ALT: usize = 91;
const ALT_MS: u32 = 120;
/// The task view's row of desktops: its height and its buttons', in logical
/// pixels.
const STRIP: f32 = 48.0;
const TAB_H: f32 = 32.0;
const TAB_PAD: f32 = 16.0;
const TAB_GAP: f32 = 8.0;
const TAB_MAX: f32 = 180.0;
/// The room for the cross that closes a desktop, at the end of its button.
const TAB_CLOSE: f32 = 28.0;
const ICON_FONT: &str = "Segoe MDL2 Assets";
const CROSS: &str = "\u{E8BB}";
/// Icons kept between uses.
const ICON_MEMORY: usize = 48;

struct Card {
    /// Held so DWM keeps drawing it; unregistered on drop.
    _thumb: Option<Thumbnail>,
    visuals: Vec<SpriteVisual>,
}

/// A button of the desktops' row: where it is, in logical pixels.
struct Tab {
    pill: Rounded,
    text: SpriteVisual,
    /// The cross that closes it, unless it is the only desktop.
    cross: Option<SpriteVisual>,
    x: f32,
    width: f32,
}

/// What only the task view has.
struct View {
    lang: Lang,
    desktops: Desktops,
    names: Vec<Option<String>>,
    /// The window in front before, which gets the focus back.
    previous: isize,
    tabs: Vec<Tab>,
    /// The chosen button; the choice is a card otherwise.
    tab: Option<usize>,
    empty: Option<SpriteVisual>,
    /// Windows are offered for this zone of this work area: no desktops.
    fill: Option<(Zone, Area)>,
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
    /// Open with Win+Tab.
    view: Option<View>,
    /// The window chosen for a zone.
    choice: Option<(isize, Zone, Area)>,
    /// Where the cards start, in logical pixels.
    origin: (f32, f32),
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
            view: None,
            choice: None,
            origin: (0.0, 0.0),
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
            Action::Cancel => self.cancel(),
            Action::Close => self.close_chosen(),
            step => self.step(step),
        }
    }

    fn step(&mut self, action: Action) {
        let Some(view) = &self.view else {
            self.choose(self.grid.step(self.chosen, action));
            return;
        };
        let from = view.tab.map_or(Spot::Card(self.chosen), Spot::Tab);
        self.pick(walk(&self.grid, view.tabs.len(), view.desktops.current, from, action));
    }

    fn pick(&mut self, spot: Spot) {
        let (tab, card) = match spot {
            Spot::Tab(i) => (Some(i), self.chosen),
            Spot::Card(i) => (None, i),
        };
        if let Some(view) = &mut self.view {
            view.tab = tab;
        }
        self.choose(card);
    }

    /// Opens the task view (Win+Tab), or closes it if it is open.
    pub fn toggle_view(&mut self, lang: Lang) {
        if self.open {
            self.cancel();
            return;
        }
        let (desktops, names) = desktops::read();
        let previous = windows_list::foreground();
        self.view =
            Some(View { lang, desktops, names, previous, tabs: Vec::new(), tab: None, empty: None, fill: None });
        self.open(false);
        self.chosen = 0;
        if self.windows.is_empty() {
            let home = self.view.as_ref().map(|v| v.desktops.current);
            self.view.as_mut().into_iter().for_each(|v| v.tab = home);
        }
        self.show_focused();
    }

    /// Offers the windows not yet in place for the empty zone beside them.
    pub fn offer(&mut self, fill: crate::snap::Fill, lang: Lang) {
        self.close();
        let previous = windows_list::foreground();
        self.view = Some(View {
            lang,
            desktops: Desktops::parse(&[], &[]),
            names: Vec::new(),
            previous,
            tabs: Vec::new(),
            tab: None,
            empty: None,
            fill: Some((fill.zone, fill.work)),
        });
        self.open(false);
        self.windows.retain(|w| !fill.placed.contains(&w.hwnd));
        if self.windows.is_empty() {
            self.close();
            return;
        }
        self.measure();
        self.chosen = 0;
        self.show_focused();
    }

    /// The window chosen in [`Self::offer`], once.
    pub fn take_choice(&mut self) -> Option<(isize, Zone, Area)> {
        self.choice.take()
    }

    fn show_focused(&mut self) {
        self.show();
        if self.visible {
            windows_list::force_foreground(self.hwnd);
        } else {
            self.close();
        }
    }

    /// Esc: closes, and the window that was in front gets the focus back.
    pub fn cancel(&mut self) {
        let previous = self.view.as_ref().map_or(0, |v| v.previous);
        self.close();
        if previous != 0 {
            windows_list::force_foreground(HWND(previous as *mut _));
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
        if self.view.is_some() {
            return;
        }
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

    /// The zone the windows are offered for.
    fn zone_rect(&self) -> Option<RECT> {
        let (zone, work) = self.view.as_ref()?.fill?;
        let a = zone.area(work);
        Some(RECT { left: a.left, top: a.top, right: a.right, bottom: a.bottom })
    }

    /// Picks the size of the cards; windows that do not fit are left out.
    fn measure(&mut self) {
        let (mon, s) = self.monitor();
        self.scale = s;
        let mon = self.zone_rect().unwrap_or(mon);
        let area = ((mon.right - mon.left) as f32 / s * AREA, (mon.bottom - mon.top) as f32 / s * AREA);
        let strip = if self.view.as_ref().is_some_and(|v| v.fill.is_none()) { STRIP } else { 0.0 };
        self.grid = Grid::new(self.windows.len(), (area.0, area.1 - strip));
        self.windows.truncate(self.grid.count);
    }

    fn show(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SHOW);
        }
        if !self.open || (self.windows.is_empty() && self.view.is_none()) {
            return;
        }
        if let Err(e) = self.try_show() {
            log::warn!("switcher: {e}");
        }
    }

    fn try_show(&mut self) -> Result<()> {
        self.clear();
        let s = self.scale;
        let mon = self.zone_rect().unwrap_or_else(|| self.monitor().0);
        let (w, h) = self.lay_out_view(self.grid.size())?;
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

    /// Makes the desktops' row and the room for it; returns the panel's size.
    fn lay_out_view(&mut self, cards: (f32, f32)) -> Result<(f32, f32)> {
        self.origin = (0.0, 0.0);
        let Some(mut view) = self.view.take_if(|v| v.fill.is_none()) else { return Ok(cards) };
        let made = self.make_tabs(&mut view, cards);
        self.view = Some(view);
        made
    }

    fn make_tabs(&mut self, view: &mut View, cards: (f32, f32)) -> Result<(f32, f32)> {
        let s = self.scale;
        let style = |size: f32, alpha: u8, max: f32| TextStyle {
            font: TEXT_FONT,
            size: size * s,
            weight: Weight::Regular,
            color: crate::theme::ink(alpha),
            max_width: max * s,
        };
        let count = view.desktops.ids.len();
        let mut x = 0.0;
        for i in 0..=count {
            let name = match view.names.get(i) {
                Some(Some(name)) => name.clone(),
                Some(None) => tr(view.lang, Text::DesktopNumber).replace("{n}", &(i + 1).to_string()),
                None => tr(view.lang, Text::NewDesktop).to_string(),
            };
            let pill = Rounded::new(&self.comp.compositor, &self.layer)?;
            let current = i == view.desktops.current;
            let image = self.comp.graphics.text(&name, &style(13.0, if current { 245 } else { 190 }, TAB_MAX))?;
            let text = self.sprite()?;
            text.SetBrush(&image.brush)?;
            text.SetSize(Vector2 { x: image.width, y: image.height })?;
            let cross = if i < count && count > 1 {
                let glyph = TextStyle { font: ICON_FONT, ..style(9.0, 170, TAB_CLOSE) };
                let image = self.comp.graphics.text(CROSS, &glyph)?;
                let v = self.sprite()?;
                v.SetBrush(&image.brush)?;
                v.SetSize(Vector2 { x: image.width, y: image.height })?;
                v.SetOffset(Vector3 { x: 0.0, y: ((MARGIN + TAB_H / 2.0) * s - image.height / 2.0).round(), z: 0.0 })?;
                Some(v)
            } else {
                None
            };
            // The cross takes the place of the padding after the name.
            let end = if cross.is_some() { TAB_CLOSE } else { TAB_PAD };
            let width = image.width / s + TAB_PAD + end;
            text.SetOffset(Vector3 { x, y: ((MARGIN + TAB_H / 2.0) * s - image.height / 2.0).round(), z: 0.0 })?;
            view.tabs.push(Tab { pill, text, cross, x, width });
            x += width + TAB_GAP;
        }
        let row = x - TAB_GAP + MARGIN * 2.0;
        let note = if self.windows.is_empty() {
            let image = self.comp.graphics.text(tr(view.lang, Text::NoWindowsHere), &style(13.0, 170, 420.0))?;
            Some(image)
        } else {
            None
        };
        let (mut w, mut h) = (row.max(cards.0), cards.1 + STRIP);
        if let Some(image) = &note {
            w = row.max(image.width / s + MARGIN * 4.0);
            h = STRIP + 96.0;
            let sprite = self.sprite()?;
            sprite.SetBrush(&image.brush)?;
            sprite.SetSize(Vector2 { x: image.width, y: image.height })?;
            sprite.SetOffset(Vector3 {
                x: ((w * s - image.width) / 2.0).round(),
                y: ((STRIP + 44.0) * s - image.height / 2.0).round(),
                z: 0.0,
            })?;
            view.empty = Some(sprite);
        }
        self.origin = ((w - cards.0) / 2.0, STRIP);
        let start = (w - row) / 2.0 + MARGIN;
        for (i, tab) in view.tabs.iter_mut().enumerate() {
            tab.x += start;
            let current = i == view.desktops.current;
            tab.pill.set_fill(&self.comp.compositor, crate::theme::row(if current { 60 } else { 16 }))?;
            tab.pill.set_rect(tab.x * s, MARGIN * s, tab.width * s, TAB_H * s, TAB_H * s / 2.0)?;
            let at = tab.text.Offset()?;
            tab.text.SetOffset(Vector3 { x: ((tab.x + TAB_PAD) * s).round(), ..at })?;
            if let Some(cross) = &tab.cross {
                let (at, size) = (cross.Offset()?, cross.Size()?);
                let middle = (tab.x + tab.width - TAB_CLOSE / 2.0 - 2.0) * s;
                cross.SetOffset(Vector3 { x: (middle - size.x / 2.0).round(), ..at })?;
            }
        }
        Ok((w, h))
    }

    /// Top left corner of card `i` in the panel.
    fn card_origin(&self, i: usize) -> (f32, f32) {
        let (x, y) = self.grid.at(i);
        (x + self.origin.0, y + self.origin.1)
    }

    fn card(&mut self, i: usize) -> Result<Card> {
        let s = self.scale;
        let window = self.windows[i].clone();
        let (x, y) = self.card_origin(i);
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
                size: BODY * s,
                weight: Weight::Regular,
                color: crate::theme::ink(if window.minimized { SOFT } else { STRONG }),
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
        if let Some(view) = &self.view {
            if let Some(tab) = view.tab.and_then(|i| view.tabs.get(i)) {
                // A frame of light around the button.
                let out = 3.0;
                let (w, h) = (tab.width + out * 2.0, TAB_H + out * 2.0);
                return self.highlight.set_rect((tab.x - out) * s, (MARGIN - out) * s, w * s, h * s, h * s / 2.0);
            }
        }
        let (x, y) = self.card_origin(self.chosen);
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

    /// Goes to a desktop, or to a new one.
    fn go_to_tab(&mut self, i: usize) {
        let Some(view) = &self.view else { return };
        let (count, distance) = (view.desktops.ids.len(), view.desktops.distance(i));
        // Windows picks the window in front on the desktop it goes to.
        if distance == 0 && i < count {
            self.cancel();
            return;
        }
        desktops::let_go_of_focus();
        self.close();
        log::info!("task view: desktop {} of {count}", i + 1);
        if i >= count {
            desktops::create();
        } else {
            desktops::switch(distance);
        }
    }

    /// Closes a desktop; its windows go to the one beside it.
    fn close_tab(&mut self, i: usize) {
        let Some(view) = &self.view else { return };
        let count = view.desktops.ids.len();
        if i >= count || count < 2 {
            return;
        }
        let (to, back) = view.desktops.close_moves(i);
        desktops::let_go_of_focus();
        self.close();
        log::info!("task view: closing desktop {} of {count}", i + 1);
        desktops::switch(to);
        desktops::close_current();
        desktops::switch(back);
    }

    fn commit(&mut self) {
        if let Some(i) = self.view.as_ref().and_then(|v| v.tab) {
            self.go_to_tab(i);
            return;
        }
        let target = self.windows.get(self.chosen).map(|w| w.handle());
        if let (Some(window), Some((zone, work))) = (target, self.view.as_ref().and_then(|v| v.fill)) {
            self.choice = Some((window.0 as isize, zone, work));
        }
        self.close();
        if let Some(window) = target {
            if window.0 as isize != windows_list::foreground() {
                windows_list::allow_foreground();
                windows_list::activate(window);
            }
        }
    }

    fn close_chosen(&mut self) {
        if let Some(i) = self.view.as_ref().and_then(|v| v.tab) {
            self.close_tab(i);
            return;
        }
        if self.chosen >= self.windows.len() {
            return;
        }
        let window = self.windows.remove(self.chosen);
        log::info!("switcher: closing a window");
        windows_list::close(window.handle());
        if self.windows.is_empty() {
            self.cancel();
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
            if let Some(view) = &mut self.view {
                for tab in view.tabs.drain(..) {
                    let _ = children.Remove(&tab.pill.visual);
                    let _ = children.Remove(&tab.text);
                    if let Some(cross) = &tab.cross {
                        let _ = children.Remove(cross);
                    }
                }
                if let Some(note) = view.empty.take() {
                    let _ = children.Remove(&note);
                }
            }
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
        self.view = None;
        self.windows.clear();
    }

    fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        let (lx, ly) = (x as f32 / self.scale, y as f32 / self.scale);
        let tabs = self.view.as_ref().map_or(&[][..], |v| &v.tabs);
        let tab = tabs.iter().position(|t| lx >= t.x && lx < t.x + t.width && (MARGIN..MARGIN + TAB_H).contains(&ly));
        tab.map(Spot::Tab).or_else(|| self.card_at(x, y).map(Spot::Card))
    }

    /// The desktop whose cross is at this point.
    fn cross_at(&self, x: i32, y: i32) -> Option<usize> {
        let Some(Spot::Tab(i)) = self.spot_at(x, y) else { return None };
        let tab = self.view.as_ref()?.tabs.get(i).filter(|t| t.cross.is_some())?;
        (x as f32 / self.scale >= tab.x + tab.width - TAB_CLOSE).then_some(i)
    }

    fn card_at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        let (w, h) = self.grid.card();
        (0..self.windows.len()).find(|&i| {
            let (cx, cy) = self.card_origin(i);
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
                if let Some(spot) = self.spot_at(x, y).filter(|_| moved) {
                    self.pick(spot);
                }
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                if let Some(i) = self.cross_at(x, y) {
                    self.close_tab(i);
                } else if let Some(spot) = self.spot_at(x, y) {
                    self.pick(spot);
                    if msg == WM_LBUTTONUP {
                        self.commit();
                    } else {
                        self.close_chosen();
                    }
                }
            }
            WM_KEYDOWN if self.view.is_some() => {
                let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
                self.on_action(switcher::action_of(wparam.0 as u16, shift)?);
            }
            // Another window came to the front.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 && self.visible && self.view.is_some() => {
                log::info!("switcher: closed, another window came to the front");
                self.close();
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
