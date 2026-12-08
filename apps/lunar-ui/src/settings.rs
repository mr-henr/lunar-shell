//! The settings app: a window with the options of `lunar_core::settings`,
//! drawn on glass. Every change is saved to `config.toml` at once and the
//! shell applies it live; options that take free text stay in the file,
//! which the window opens.

use lunar_core::config::{self, Config};
use lunar_core::i18n::Lang;
use lunar_core::settings::Value;
use lunar_core::settings::{self, Control, Words, SECTIONS};
use shell_win::{launch, windows_list};
use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, SetWindowPos, ShowWindow, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOW,
    WM_KEYDOWN, WM_LBUTTONUP, WM_NCHITTEST,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const FONT: &str = "Segoe UI Variable Text";
const WIDTH: f32 = 780.0;
const SIDE: f32 = 220.0;
const PAD: f32 = 20.0;
const HEADER_H: f32 = 60.0;
const ROW_H: f32 = 40.0;
const FOOTER_H: f32 = 52.0;
const SECTION_H: f32 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Section(usize),
    Close,
    Toggle(usize),
    Choice(usize, usize),
    Step(usize, bool),
    OpenFile,
    Diagnostics,
}

pub struct SettingsWindow {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    glass: Glass,
    rect_layer: ContainerVisual,
    text_layer: ContainerVisual,
    rects: Vec<Rounded>,
    sprites: Vec<SpriteVisual>,
    used: (usize, usize),
    texts: HashMap<String, (CompositionSurfaceBrush, f32, f32)>,
    hits: Vec<((f32, f32, f32, f32), Hit)>,
    cfg: Config,
    lang: Lang,
    section: usize,
    scale: f32,
    visible: bool,
    /// Where the window was placed, in screen coordinates.
    placed: RECT,
    changed: bool,
}

impl SettingsWindow {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: Config, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: 16.0, tint: argb(190, 20, 22, 27), edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let layer = || -> Result<ContainerVisual> {
            let l = c.CreateContainerVisual()?;
            l.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            win.root.Children()?.InsertAtTop(&l)?;
            Ok(l)
        };
        let (rect_layer, text_layer) = (layer()?, layer()?);
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            glass,
            rect_layer,
            text_layer,
            rects: Vec::new(),
            sprites: Vec::new(),
            used: (0, 0),
            texts: HashMap::new(),
            hits: Vec::new(),
            cfg,
            lang,
            section: 0,
            scale: 1.0,
            visible: false,
            placed: RECT::default(),
            changed: false,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Keeps the window in step with settings changed elsewhere.
    pub fn set_config(&mut self, cfg: Config, lang: Lang) {
        let relabel = lang != self.lang;
        self.cfg = cfg;
        self.lang = lang;
        if relabel {
            self.texts.clear();
        }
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
        let (w, h) = self.size();
        let work = shell_win::monitors::chosen().work;
        let margin = (12.0 * self.scale) as i32;
        let free = dock.map_or(work, |d| beside(work, d, margin));
        let fits = free.right - free.left >= w && free.bottom - free.top >= h;
        let area = if fits { free } else { work };
        let x = area.left + ((area.right - area.left) - w) / 2;
        let y = area.top + ((area.bottom - area.top) - h).max(0) / 2;
        let z = if fits { HWND_NOTOPMOST } else { HWND_TOPMOST };
        unsafe {
            let r = (32.0 * self.scale) as i32;
            SetWindowRgn(self.hwnd, Some(CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r)), true);
            let _ = SetWindowPos(self.hwnd, Some(z), x, y, w, h, SWP_NOACTIVATE);
        }
        self.placed = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let _ = self.glass.set_bounds(0.0, 0.0, w as f32, h as f32);
        self.render();
        self.visible = true;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        windows_list::force_foreground(self.hwnd);
    }

    /// The window's rectangle on screen while it is open.
    pub fn open_rect(&self) -> Option<RECT> {
        self.visible.then_some(self.placed)
    }

    /// Closes the window and frees its text images.
    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.texts = HashMap::new();
        self.used = (0, 0);
        let _ = self.end();
        for s in &self.sprites {
            let _ = s.SetBrush(None::<&windows::UI::Composition::CompositionBrush>);
        }
    }

    fn size(&self) -> (i32, i32) {
        let rows = SECTIONS.iter().map(|s| s.rows.len()).max().unwrap_or(0) as f32;
        let h = HEADER_H + rows * ROW_H + FOOTER_H + PAD;
        let s = self.scale;
        ((WIDTH * s).round() as i32, (h * s).round() as i32)
    }

    // ------------------------------------------------------------ drawing

    fn end(&mut self) -> Result<()> {
        for r in &self.rects[self.used.0..] {
            r.visual.SetIsVisible(false)?;
        }
        for s in &self.sprites[self.used.1..] {
            s.SetIsVisible(false)?;
        }
        Ok(())
    }

    fn rect(&mut self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, color: Color) -> Result<()> {
        if self.used.0 == self.rects.len() {
            self.rects.push(Rounded::new(&self.comp.compositor, &self.rect_layer)?);
        }
        let r = &self.rects[self.used.0];
        self.used.0 += 1;
        r.set_color(&self.comp.compositor, color)?;
        r.set_rect(x, y, w, h, radius)?;
        r.visual.SetIsVisible(true)
    }

    /// Measures `text` (cached) without drawing it.
    fn measure(&mut self, text: &str, size: f32, bold: bool, color: Color) -> Result<(f32, f32)> {
        let key = format!("{size}|{bold}|{}{}{}{}|{text}", color.A, color.R, color.G, color.B);
        if !self.texts.contains_key(&key) {
            let style = TextStyle {
                font: FONT,
                size: size * self.scale,
                weight: if bold { Weight::SemiBold } else { Weight::Regular },
                color,
                max_width: 600.0 * self.scale,
            };
            let img = self.comp.graphics.text(text, &style)?;
            self.texts.insert(key.clone(), (img.brush, img.width, img.height));
        }
        let (_, w, h) = &self.texts[&key];
        Ok((*w, *h))
    }

    fn text(&mut self, text: &str, size: f32, bold: bool, color: Color, x: f32, y: f32) -> Result<(f32, f32)> {
        let (w, h) = self.measure(text, size, bold, color)?;
        let key = format!("{size}|{bold}|{}{}{}{}|{text}", color.A, color.R, color.G, color.B);
        let brush = self.texts[&key].0.clone();
        if self.used.1 == self.sprites.len() {
            let v = self.comp.compositor.CreateSpriteVisual()?;
            self.text_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let sprite = self.sprites[self.used.1].clone();
        self.used.1 += 1;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        sprite.SetIsVisible(true)?;
        Ok((w, h))
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("settings render: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let (w, h) = self.size();
        let (w, h) = (w as f32, h as f32);
        let lang = self.lang;
        let white = crate::theme::ink;
        let accent = crate::theme::accent;
        self.used = (0, 0);
        self.hits.clear();

        // Sidebar.
        let pad = PAD * s;
        self.text("Lunar", 18.0, true, white(245), pad, 18.0 * s)?;
        let label = |words: &Words| words.get(lang);
        // The longest section name must fit the sidebar in any font: Windows
        // 10 has no Segoe UI Variable, and plain Segoe UI is wider.
        let room = (SIDE - 20.0 - 2.0 * 12.0) * s;
        let mut widest = 0.0f32;
        for section in SECTIONS {
            widest = widest.max(self.measure(label(&section.title), 13.5, true, white(235))?.0);
        }
        let size = if widest > room { (13.5 * room / widest).max(11.0) } else { 13.5 };
        for (i, section) in SECTIONS.iter().enumerate() {
            let y = HEADER_H * s + i as f32 * SECTION_H * s;
            let r = (10.0 * s, y, (SIDE - 20.0) * s, (SECTION_H - 4.0) * s);
            if i == self.section {
                self.rect(r, 8.0 * s, accent(70))?;
            }
            let (_, th) = self.measure(label(&section.title), size, i == self.section, white(235))?;
            self.text(label(&section.title), size, i == self.section, white(235), 22.0 * s, y + (r.3 - th) / 2.0)?;
            self.hits.push((r, Hit::Section(i)));
        }
        self.rect((SIDE * s, 16.0 * s, 1.0 * s, h - 32.0 * s), 0.0, white(22))?;

        // Header.
        let x0 = (SIDE + 24.0) * s;
        let x1 = w - 24.0 * s;
        let section = &SECTIONS[self.section];
        self.text(label(&section.title), 20.0, true, white(245), x0, 16.0 * s)?;
        let close = (w - 44.0 * s, 14.0 * s, 28.0 * s, 28.0 * s);
        self.rect(close, 8.0 * s, white(18))?;
        let (cw, ch) = self.measure("✕", 13.0, false, white(220))?;
        self.text("✕", 13.0, false, white(220), close.0 + (close.2 - cw) / 2.0, close.1 + (close.3 - ch) / 2.0)?;
        self.hits.push((close, Hit::Close));

        // Rows.
        let snapshot = settings::snapshot(&self.cfg);
        for (i, row) in section.rows.iter().enumerate() {
            let y = (HEADER_H + i as f32 * ROW_H) * s;
            let rh = ROW_H * s;
            let (_, lh) = self.measure(label(&row.label), 14.0, false, white(230))?;
            self.text(label(&row.label), 14.0, false, white(230), x0, y + (rh - lh) / 2.0)?;
            if i + 1 < section.rows.len() {
                self.rect((x0, y + rh - 1.0, x1 - x0, 1.0), 0.0, white(12))?;
            }
            let value = snapshot.as_ref().and_then(|v| settings::lookup(v, row.key)).cloned();
            match row.control {
                Control::Toggle => {
                    let on = value.and_then(|v| v.as_bool()).unwrap_or(false);
                    let (tw, th) = (40.0 * s, 22.0 * s);
                    let r = (x1 - tw, y + (rh - th) / 2.0, tw, th);
                    self.rect(r, th / 2.0, if on { accent(235) } else { white(40) })?;
                    let k = 16.0 * s;
                    let kx = if on { r.0 + tw - k - 3.0 * s } else { r.0 + 3.0 * s };
                    self.rect((kx, r.1 + (th - k) / 2.0, k, k), k / 2.0, argb(245, 255, 255, 255))?;
                    self.hits.push((r, Hit::Toggle(i)));
                }
                Control::Choice(options) => {
                    let current = value.as_ref().and_then(|v| v.as_str()).unwrap_or_default().to_string();
                    let mut widths = Vec::with_capacity(options.len());
                    for (_, words) in options {
                        widths.push(self.measure(label(words), 12.5, false, white(230))?.0 + 20.0 * s);
                    }
                    let total: f32 = widths.iter().sum();
                    let sh = 26.0 * s;
                    let top = y + (rh - sh) / 2.0;
                    let mut x = x1 - total;
                    self.rect((x - 2.0 * s, top, total + 4.0 * s, sh), 8.0 * s, white(18))?;
                    for (k, ((value, words), sw)) in options.iter().zip(widths).enumerate() {
                        let picked = value.eq_ignore_ascii_case(&current);
                        let seg = (x, top + 2.0 * s, sw, sh - 4.0 * s);
                        if picked {
                            self.rect(seg, 6.0 * s, accent(200))?;
                        }
                        let (tw, th) = self.measure(label(words), 12.5, picked, white(235))?;
                        self.text(
                            label(words),
                            12.5,
                            picked,
                            white(235),
                            x + (sw - tw) / 2.0,
                            seg.1 + (seg.3 - th) / 2.0,
                        )?;
                        self.hits.push((seg, Hit::Choice(i, k)));
                        x += sw;
                    }
                }
                Control::Number { .. } => {
                    let text = value.as_ref().map(settings::format_number).unwrap_or_default();
                    let b = 26.0 * s;
                    let top = y + (rh - b) / 2.0;
                    let minus = (x1 - b * 2.0 - 56.0 * s, top, b, b);
                    let plus = (x1 - b, top, b, b);
                    for (r, glyph, up) in [(minus, "−", false), (plus, "+", true)] {
                        self.rect(r, 6.0 * s, white(26))?;
                        let (gw, gh) = self.measure(glyph, 15.0, true, white(230))?;
                        self.text(glyph, 15.0, true, white(230), r.0 + (b - gw) / 2.0, r.1 + (b - gh) / 2.0)?;
                        self.hits.push((r, Hit::Step(i, up)));
                    }
                    let (vw, vh) = self.measure(&text, 13.5, true, white(240))?;
                    let mid = minus.0 + b + (56.0 * s - vw) / 2.0;
                    self.text(&text, 13.5, true, white(240), mid, top + (b - vh) / 2.0)?;
                }
            }
        }

        // Footer: everything else lives in the file.
        let more = match lang {
            Lang::En => "More options in config.toml…",
            Lang::PtBr => "Mais opções no config.toml…",
        };
        let (mw, mh) = self.measure(more, 13.0, false, accent(255))?;
        let fy = h - (FOOTER_H - 10.0) * s;
        self.text(more, 13.0, false, accent(255), x0, fy)?;
        self.hits.push(((x0, fy, mw, mh), Hit::OpenFile));
        let report = match lang {
            Lang::En => "Diagnostics report…",
            Lang::PtBr => "Relatório de diagnóstico…",
        };
        let (rw, rh) = self.measure(report, 13.0, false, white(190))?;
        let rx = x0 + mw + 28.0 * s;
        self.text(report, 13.0, false, white(190), rx, fy)?;
        self.hits.push(((rx, fy, rw, rh), Hit::Diagnostics));
        self.end()
    }

    // ------------------------------------------------------------- input

    fn apply(&mut self, key: &str, value: Value) {
        match settings::set(&self.cfg, key, value) {
            Ok(cfg) => {
                if let Err(e) = cfg.save(&config::config_path()) {
                    log::error!("settings: could not save: {e}");
                    return;
                }
                log::info!("settings: {key} changed");
                self.cfg = cfg;
                self.changed = true;
            }
            Err(e) => log::warn!("settings: {key}: {e}"),
        }
    }

    fn on_click(&mut self, x: f32, y: f32) {
        let Some(hit) = self
            .hits
            .iter()
            .find(|((hx, hy, hw, hh), _)| x >= *hx && x <= hx + hw && y >= *hy && y <= hy + hh)
            .map(|(_, h)| *h)
        else {
            return;
        };
        let rows = SECTIONS[self.section].rows;
        match hit {
            Hit::Section(i) => self.section = i,
            Hit::Close => {
                self.hide();
                return;
            }
            Hit::OpenFile => {
                launch::open(&config::config_path().to_string_lossy(), None);
            }
            Hit::Diagnostics => {
                crate::diagnostics::write_report();
            }
            Hit::Toggle(i) => {
                let row = &rows[i];
                let on = settings::get(&self.cfg, row.key).and_then(|v| v.as_bool()).unwrap_or(false);
                self.apply(row.key, Value::Boolean(!on));
            }
            Hit::Choice(i, k) => {
                let row = &rows[i];
                if let Control::Choice(options) = row.control {
                    self.apply(row.key, Value::String(options[k].0.to_string()));
                }
            }
            Hit::Step(i, up) => {
                let row = &rows[i];
                if let Some(next) = settings::get(&self.cfg, row.key).and_then(|v| settings::step(&row.control, &v, up))
                {
                    self.apply(row.key, next);
                }
            }
        }
        self.render();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32);
        match msg {
            WM_NCHITTEST => {
                // The header (outside the close button) moves the window.
                let (sx, sy) = point();
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut r);
                }
                let (x, y) = (sx - r.left as f32, sy - r.top as f32);
                let s = self.scale;
                let on_close = x > (r.right - r.left) as f32 - 50.0 * s;
                if y < HEADER_H * s * 0.8 && x > SIDE * s && !on_close {
                    return Some(LRESULT(HTCAPTION as isize));
                }
                return None;
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y);
            }
            WM_KEYDOWN => match wparam.0 as u16 {
                k if k == VK_ESCAPE.0 => self.hide(),
                k if k == VK_DOWN.0 => {
                    self.section = (self.section + 1) % SECTIONS.len();
                    self.render();
                }
                k if k == VK_UP.0 => {
                    self.section = (self.section + SECTIONS.len() - 1) % SECTIONS.len();
                    self.render();
                }
                _ => return None,
            },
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
