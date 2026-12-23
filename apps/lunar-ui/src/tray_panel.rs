//! "Tray icons": the panel the drawer arrow's right click opens. One row
//! per app, with its icon and name and a three-way switch for where the
//! icon goes: always in the bar, in the drawer, or hidden. A line on top
//! says what the drawer is. Changes apply at once; the panel stays open.

use crate::canvas::{Canvas, Style};
use crate::text::{BODY, HEADING, PANEL_RADIUS, SOFT, STRONG};
use lunar_core::i18n::Lang;
use lunar_core::tray_drawer::Place;
use shell_win::windows_list;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::surface::Weight;
use ui_kit::{Color, Composition, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOW,
    WM_ACTIVATEAPP, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_TIMER,
};
use windows::UI::Composition::CompositionSurfaceBrush;

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_FOCUS: usize = 80;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_PIN: char = '\u{E718}';
const GLYPH_DRAWER: char = '\u{E76B}';
const GLYPH_HIDE: char = '\u{ED1A}';
const GLYPH_APP: char = '\u{E71D}';

const WIDTH: f32 = 440.0;
const PAD: f32 = 16.0;
const ROW_H: f32 = 44.0;
const ICON: f32 = 18.0;
const SEG_W: f32 = 74.0;
const SEG_H: f32 = 28.0;

const DESIGNED_TINT: Color = Color { A: 170, R: 20, G: 22, B: 27 };

/// One tray icon as the panel lists it.
#[derive(Clone)]
pub struct Entry {
    pub key: String,
    pub name: String,
    pub image: Option<CompositionSurfaceBrush>,
    pub place: Place,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Choose(usize, Place),
    DrawerSwitch,
}

fn words(lang: Lang, en: &'static str, pt: &'static str) -> &'static str {
    match lang {
        Lang::PtBr => pt,
        _ => en,
    }
}

pub struct TrayPanel {
    hwnd: HWND,
    _win: WindowRoot,
    lang: Lang,
    glass: Glass,
    canvas: Canvas,
    entries: Vec<Entry>,
    /// The drawer is on (off: icons are in the bar or hidden).
    drawer: bool,
    choices: Vec<(String, Place)>,
    drawer_change: Option<bool>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    /// Screen x the panel's right edge lines up with.
    anchor: i32,
    width: f32,
    height: f32,
    window_h: f32,
    scroll: f32,
    visible: bool,
    shown_at: Instant,
    had_focus: bool,
}

impl TrayPanel {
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
            _win: win,
            lang,
            glass,
            canvas,
            entries: Vec::new(),
            drawer: true,
            choices: Vec::new(),
            drawer_change: None,
            hits: Vec::new(),
            hover: None,
            tracking: false,
            anchor: 0,
            width: 0.0,
            height: 0.0,
            window_h: 0.0,
            scroll: 0.0,
            visible: false,
            shown_at: Instant::now(),
            had_focus: false,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.canvas.clear_cache();
        }
    }

    /// Opens the panel with the tray's icons, its right edge near screen x
    /// `anchor`.
    pub fn show(&mut self, entries: Vec<Entry>, drawer: bool, anchor: i32) {
        self.entries = entries;
        self.drawer = drawer;
        self.anchor = anchor;
        self.scroll = 0.0;
        self.hover = None;
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.canvas.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        self.width = (WIDTH * self.canvas.scale).round();
        self.render();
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
        self.entries.clear();
        self.canvas.release();
    }

    /// Icons moved since the last call, for the host to save.
    pub fn take_choices(&mut self) -> Vec<(String, Place)> {
        std::mem::take(&mut self.choices)
    }

    /// The drawer switched on or off, once.
    pub fn take_drawer_change(&mut self) -> Option<bool> {
        self.drawer_change.take()
    }

    fn check_focus(&mut self) {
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
        self.scroll = self.scroll.clamp(0.0, (self.height - self.window_h).max(0.0));
        let x = (self.anchor - w).clamp(work.left + margin, work.right - margin - w);
        let top = work.top + (8.0 * s) as i32;
        crate::motion::shape(self.hwnd, (0, 0), (w, h), PANEL_RADIUS * s);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, top, w, h, SWP_NOACTIVATE);
        }
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("tray panel: {e}");
        }
        self.fit_window();
        if let Err(e) = self.glass.set_bounds(0.0, 0.0, self.width, self.window_h) {
            log::warn!("tray panel: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.canvas.scale;
        let lang = self.lang;
        let w = self.width;
        let pad = PAD * s;
        let inner = w - 2.0 * pad;
        self.hits.clear();
        self.canvas.begin();
        let mut y = pad - self.scroll;

        // Title and what it is about.
        let (_, th) = self.canvas.text(
            words(lang, "Tray icons", "Ícones da bandeja"),
            Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG),
            inner,
            pad,
            y,
        )?;
        y += th + 4.0 * s;
        let explain = if self.drawer {
            words(
                lang,
                "Choose where each app's icon goes: always in the bar, in the drawer (opened by the ‹ arrow beside the clock) or hidden.",
                "Escolha onde fica o ícone de cada app: sempre na barra, guardado na gaveta (que abre pela seta ‹ ao lado do relógio) ou escondido.",
            )
        } else {
            words(lang, "Choose which apps show their icon in the bar.", "Escolha quais apps mostram o ícone na barra.")
        };
        let (_, eh) = self.canvas.text_box(
            explain,
            Style(TEXT_FONT, BODY, Weight::Regular, SOFT),
            inner,
            Some(60.0 * s),
            pad,
            y,
        )?;
        y += eh + 12.0 * s;

        // Column labels over the switches.
        let places = self.places();
        let seg_w = SEG_W * s;
        let seg_x = w - pad - seg_w * places.len() as f32;

        // One row per app.
        let entries = self.entries.clone();
        if entries.is_empty() {
            let (_, h) = self.canvas.text(
                words(lang, "No app has a tray icon right now.", "Nenhum app tem ícone na bandeja agora."),
                Style(TEXT_FONT, BODY, Weight::Regular, SOFT),
                inner,
                pad,
                y,
            )?;
            y += h + 8.0 * s;
        }
        for (i, e) in entries.iter().enumerate() {
            let row = ROW_H * s;
            if i > 0 {
                self.canvas.rect(pad, y, inner, 1.0_f32.max(s.floor()), 0.0, crate::theme::ink(16))?;
            }
            let icon = ICON * s;
            let iy = y + (row - icon) / 2.0;
            match &e.image {
                Some(b) => self.canvas.image(b, pad + 4.0 * s, iy, icon, icon)?,
                None => {
                    let g = Style(ICON_FONT, 14.0, Weight::Regular, 190);
                    self.canvas.text(&GLYPH_APP.to_string(), g, icon * 2.0, pad + 4.0 * s, iy)?;
                }
            }
            let name_x = pad + 4.0 * s + icon + 12.0 * s;
            let name_style = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
            let (_, nh) = self.canvas.measure(&e.name, name_style, seg_x - name_x - 10.0 * s)?;
            self.canvas.text(&e.name, name_style, seg_x - name_x - 10.0 * s, name_x, y + (row - nh) / 2.0)?;
            // The switch: a track with the chosen part lit.
            let sy = y + (row - SEG_H * s) / 2.0;
            let sh = SEG_H * s;
            self.canvas.rect(seg_x, sy, seg_w * places.len() as f32, sh, sh / 2.0, crate::theme::ink(16))?;
            for (n, (place, glyph, label)) in places.iter().enumerate() {
                let x = seg_x + n as f32 * seg_w;
                let chosen = e.place == *place;
                let hovered = self.hover == Some(Hit::Choose(i, *place));
                if chosen {
                    self.canvas.rect(
                        x + 2.0 * s,
                        sy + 2.0 * s,
                        seg_w - 4.0 * s,
                        sh - 4.0 * s,
                        sh / 2.0 - 2.0 * s,
                        crate::theme::active(235),
                    )?;
                } else if hovered {
                    self.canvas.rect(
                        x + 2.0 * s,
                        sy + 2.0 * s,
                        seg_w - 4.0 * s,
                        sh - 4.0 * s,
                        sh / 2.0 - 2.0 * s,
                        crate::theme::ink(30),
                    )?;
                }
                let _on = crate::theme::over_accent(chosen);
                let alpha = if chosen { STRONG } else { SOFT };
                let g = Style(ICON_FONT, 10.0, Weight::Regular, alpha);
                let t = Style(TEXT_FONT, 11.5, if chosen { Weight::SemiBold } else { Weight::Regular }, alpha);
                let (gw, gh) = self.canvas.measure(&glyph.to_string(), g, seg_w)?;
                let (tw, tth) = self.canvas.measure(label, t, seg_w)?;
                let total = gw + 5.0 * s + tw;
                let gx = x + (seg_w - total) / 2.0;
                self.canvas.text(&glyph.to_string(), g, seg_w, gx, sy + (sh - gh) / 2.0)?;
                self.canvas.text(label, t, seg_w, gx + gw + 5.0 * s, sy + (sh - tth) / 2.0)?;
                self.hits.push((x, sy, seg_w, sh, Hit::Choose(i, *place)));
            }
            y += row;
        }

        // The drawer itself, on or off.
        y += 8.0 * s;
        self.canvas.rect(pad, y, inner, 1.0_f32.max(s.floor()), 0.0, crate::theme::ink(16))?;
        y += 8.0 * s;
        let row = 36.0 * s;
        let label = words(lang, "Use the drawer", "Usar a gaveta");
        let t = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
        let (_, lh) = self.canvas.measure(label, t, inner)?;
        self.canvas.text(label, t, inner, pad + 4.0 * s, y + (row - lh) / 2.0)?;
        let (tw, th2) = (40.0 * s, 20.0 * s);
        let tx = w - pad - tw - 4.0 * s;
        let ty = y + (row - th2) / 2.0;
        let on = self.drawer;
        let track = if on { crate::theme::active(235) } else { crate::theme::ink(40).into() };
        self.canvas.rect(tx, ty, tw, th2, th2 / 2.0, track)?;
        let knob = th2 - 6.0 * s;
        let dot = if on { crate::theme::knob() } else { crate::theme::ink(255) };
        let kx = if on { tx + tw - knob - 3.0 * s } else { tx + 3.0 * s };
        self.canvas.rect(kx, ty + 3.0 * s, knob, knob, knob / 2.0, dot)?;
        self.hits.push((pad, y, inner, row, Hit::DrawerSwitch));
        y += row;

        self.height = y + self.scroll + pad - 4.0 * s;
        self.glass.set_corner_radius(PANEL_RADIUS * s)?;
        self.canvas.end()
    }

    /// The switch's parts: with the drawer off, only bar and hidden.
    fn places(&self) -> Vec<(Place, char, &'static str)> {
        let lang = self.lang;
        let mut p = vec![(Place::Bar, GLYPH_PIN, words(lang, "Bar", "Barra"))];
        if self.drawer {
            p.push((Place::Drawer, GLYPH_DRAWER, words(lang, "Drawer", "Gaveta")));
        }
        p.push((Place::Hidden, GLYPH_HIDE, words(lang, "Hidden", "Oculto")));
        p
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().find(|(hx, hy, hw, hh, _)| x >= *hx && x < hx + hw && y >= *hy && y < hy + hh).map(|h| h.4)
    }

    fn on_click(&mut self, x: f32, y: f32) {
        match self.hit(x, y) {
            Some(Hit::Choose(i, place)) => {
                if let Some(e) = self.entries.get_mut(i) {
                    if e.place != place {
                        e.place = place;
                        self.choices.push((e.key.clone(), place));
                    }
                }
            }
            Some(Hit::DrawerSwitch) => {
                self.drawer = !self.drawer;
                self.drawer_change = Some(self.drawer);
                // Without a drawer, its icons show in the bar.
                for e in &mut self.entries {
                    if e.place == Place::Drawer {
                        e.place = Place::Bar;
                    }
                }
            }
            None => return,
        }
        self.render();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => self.hide(),
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 && self.visible {
                    self.hide();
                }
                return None;
            }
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
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                let room = (self.height - self.window_h).max(0.0);
                if room > 0.0 {
                    self.scroll = (self.scroll - f32::from(delta) / 120.0 * 48.0 * self.canvas.scale).clamp(0.0, room);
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
