//! The settings app: a window with the options of `lunar_core::settings`,
//! drawn on glass. Every change is saved to `config.toml` at once and the
//! shell applies it live; options that take free text stay in the file,
//! which the window opens.

use lunar_core::config::{self, BarItem, BarPart, Config};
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
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetWindowRect, IsIconic, KillTimer, SetTimer,
    SetWindowPos, ShowWindow, TrackPopupMenu, HTCAPTION, HWND_NOTOPMOST, MF_GRAYED, MF_STRING, SWP_NOACTIVATE, SW_HIDE,
    SW_RESTORE, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const FONT: &str = "Segoe UI Variable Text";
const ICONS: &str = "Segoe MDL2 Assets";
const WIDTH: f32 = 860.0;
const SIDE: f32 = 220.0;
const PAD: f32 = 20.0;
const HEADER_H: f32 = 60.0;
/// Space under the title for the section's intro line.
const INTRO_H: f32 = 30.0;
const ROW_H: f32 = 44.0;
/// Extra height of a row with an explanation line.
const HINT_H: f32 = 18.0;
const HEADING_H: f32 = 38.0;
const PREVIEW_H: f32 = 74.0;
/// A top bar part: its label, then its items on lines of their own.
const ORDER_H: f32 = 78.0;
const CHIP_H: f32 = 28.0;
/// Height of one line of chips, with the space under it.
const CHIP_LINE: f32 = 34.0;
const CHIP_TEXT: f32 = 12.5;
const FOOTER_H: f32 = 52.0;
const SECTION_H: f32 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Section(usize),
    Close,
    Toggle(usize),
    Choice(usize, usize),
    Step(usize, bool),
    /// Item `k` of the top bar part in row `i`.
    Chip(usize, usize),
    /// The add button of the top bar part in row `i`.
    Add(usize),
    OpenFile,
    Diagnostics,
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

/// Height of `row` in logical pixels.
fn row_h(row: &settings::Row) -> f32 {
    let base = match row.control {
        Control::Heading => return HEADING_H,
        Control::BarPreview => return PREVIEW_H,
        Control::Order => ORDER_H,
        _ => ROW_H,
    };
    base + if row.hint.is_some() { HINT_H } else { 0.0 }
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
    /// The tallest the window may be (physical pixels; 0 before shown).
    avail_h: i32,
    /// The first row shown of the section, when its rows scroll.
    first_row: usize,
    changed: bool,
    /// The row under the mouse, highlighted.
    hover: Option<usize>,
    /// Rows on screen, for the hover highlight.
    row_rects: Vec<((f32, f32, f32, f32), usize)>,
    /// The key just saved, shown with a note and a highlight for a moment.
    saved: Option<String>,
    tracking: bool,
    /// Wheel movement not yet turned into rows.
    wheel: i32,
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
            avail_h: 0,
            first_row: 0,
            changed: false,
            hover: None,
            row_rects: Vec::new(),
            saved: None,
            tracking: false,
            wheel: 0,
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
        let work = shell_win::monitors::chosen().work;
        let margin = (12.0 * self.scale) as i32;
        self.avail_h = (work.bottom - work.top - 2 * margin).max(240);
        self.first_row = 0;
        let (w, h) = self.size();
        let free = dock.map_or(work, |d| beside(work, d, margin));
        let fits = free.right - free.left >= w && free.bottom - free.top >= h;
        let area = if fits { free } else { work };
        let x = area.left + ((area.right - area.left) - w) / 2;
        let y = area.top + ((area.bottom - area.top) - h).max(0) / 2;
        // An ordinary window, under the dock when the screen is small, so
        // Show desktop (Win + D) minimizes it like any other.
        let z = HWND_NOTOPMOST;
        unsafe {
            let r = (32.0 * self.scale) as i32;
            SetWindowRgn(self.hwnd, Some(CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r)), true);
            let _ = SetWindowPos(self.hwnd, Some(z), x, y, w, h, SWP_NOACTIVATE);
        }
        self.placed = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let _ = self.glass.set_bounds(0.0, 0.0, w as f32, h as f32);
        // Glass and window shape share the radius at this display's scale.
        let _ = self.glass.set_corner_radius(16.0 * self.scale);
        self.render();
        let opening = !self.visible;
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

    /// Closes the window and frees its text images.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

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

    /// The window's size: tall enough for the longest section, but never
    /// taller than the screen's free area; the rows scroll then.
    fn size(&self) -> (i32, i32) {
        let rows = SECTIONS.iter().map(|s| s.rows.iter().map(row_h).sum::<f32>()).fold(0.0, f32::max);
        let h = HEADER_H + INTRO_H + rows + FOOTER_H + PAD;
        let s = self.scale;
        let full = (h * s).round() as i32;
        let h = if self.avail_h > 0 { full.min(self.avail_h) } else { full };
        ((WIDTH * s).round() as i32, h)
    }

    /// Height (logical pixels) left for rows between the header and the
    /// footer.
    fn rows_area(&self) -> f32 {
        let (_, h) = self.size();
        h as f32 / self.scale - (HEADER_H + INTRO_H + FOOTER_H + PAD)
    }

    /// The first row the section can scroll to: from there on, every row
    /// fits.
    fn last_first_row(&mut self) -> usize {
        let heights = self.heights();
        let area = self.rows_area();
        let mut sum = 0.0;
        for (i, h) in heights.iter().enumerate().rev() {
            sum += h;
            if sum > area {
                return i + 1;
            }
        }
        0
    }

    /// Scrolls the rows by `rows` (down is positive).
    fn scroll_by(&mut self, rows: i32) {
        let max = self.last_first_row();
        let first = (self.first_row as i32 + rows).clamp(0, max as i32) as usize;
        if first != self.first_row {
            self.first_row = first;
            self.render();
        }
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
        self.measure_in(FONT, text, size, bold, color)
    }

    fn measure_in(
        &mut self,
        font: &'static str,
        text: &str,
        size: f32,
        bold: bool,
        color: Color,
    ) -> Result<(f32, f32)> {
        let key = format!("{font}|{size}|{bold}|{}{}{}{}|{text}", color.A, color.R, color.G, color.B);
        if !self.texts.contains_key(&key) {
            let style = TextStyle {
                font,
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
        self.text_in(FONT, text, size, bold, color, x, y)
    }

    #[allow(clippy::too_many_arguments)]
    fn text_in(
        &mut self,
        font: &'static str,
        text: &str,
        size: f32,
        bold: bool,
        color: Color,
        x: f32,
        y: f32,
    ) -> Result<(f32, f32)> {
        let (w, h) = self.measure_in(font, text, size, bold, color)?;
        let key = format!("{font}|{size}|{bold}|{}{}{}{}|{text}", color.A, color.R, color.G, color.B);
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
        self.text(label(&section.intro), 12.5, false, white(150), x0, 50.0 * s)?;
        let close = (w - 44.0 * s, 14.0 * s, 28.0 * s, 28.0 * s);
        self.rect(close, 8.0 * s, white(18))?;
        let (cw, ch) = self.measure("✕", 13.0, false, white(220))?;
        self.text("✕", 13.0, false, white(220), close.0 + (close.2 - cw) / 2.0, close.1 + (close.3 - ch) / 2.0)?;
        self.hits.push((close, Hit::Close));

        // Rows.
        let snapshot = settings::snapshot(&self.cfg);
        let first = self.first_row.min(self.last_first_row());
        let area = self.rows_area() * s;
        let top = (HEADER_H + INTRO_H) * s;
        let heights = self.heights();
        let total: f32 = heights.iter().sum::<f32>() * s;
        if total > area {
            // A thin scrollbar on the right edge.
            let before: f32 = heights[..first].iter().sum::<f32>() * s;
            let thumb = (area * area / total).max(24.0 * s);
            let at = top + (area - thumb) * before / (total - area).max(1.0);
            self.rect((w - 8.0 * s, top, 3.0 * s, area), 1.5 * s, white(14))?;
            self.rect((w - 8.0 * s, at.min(top + area - thumb), 3.0 * s, thumb), 1.5 * s, white(90))?;
        }
        self.row_rects.clear();
        let mut y = top;
        for (i, row) in section.rows.iter().enumerate().skip(first) {
            let rh = heights[i] * s;
            if y + rh > top + area + 0.5 {
                break;
            }
            let row_y = y;
            y += rh;
            let band = (x0 - 10.0 * s, row_y + 2.0 * s, x1 - x0 + 20.0 * s, rh - 4.0 * s);
            match row.control {
                Control::Heading => {
                    // A short accent bar before a light title reads well on
                    // any glass.
                    let (_, th) = self.measure(label(&row.label), 12.5, true, white(205))?;
                    let ty = row_y + rh - th - 8.0 * s;
                    self.rect((x0, ty + th * 0.2, 3.0 * s, th * 0.6), 1.5 * s, accent(255))?;
                    self.text(label(&row.label), 12.5, true, white(205), x0 + 10.0 * s, ty)?;
                    continue;
                }
                Control::BarPreview => {
                    self.bar_preview(x0, x1, row_y, label(&row.label))?;
                    continue;
                }
                _ => {}
            }
            // The row just changed glows for a moment; the one under the
            // mouse is lit.
            if self.saved.as_deref() == Some(row.key) {
                self.rect(band, 8.0 * s, accent(40))?;
            } else if self.hover == Some(i) {
                self.rect(band, 8.0 * s, white(10))?;
            }
            self.row_rects.push((band, i));
            let next_is_row = section.rows.get(i + 1).is_some_and(|r| r.control.has_value());
            if next_is_row {
                self.rect((x0, row_y + rh - 1.0, x1 - x0, 1.0), 0.0, white(12))?;
            }
            // The label (and its explanation) sits in the middle of the row,
            // or at its top for a bar part, whose items take a line below.
            let (_, lh) = self.measure(label(&row.label), 14.0, false, white(230))?;
            let block = lh + if row.hint.is_some() { HINT_H * s } else { 0.0 };
            let ly = if matches!(row.control, Control::Order) { row_y + 8.0 * s } else { row_y + (rh - block) / 2.0 };
            self.text(label(&row.label), 14.0, false, white(230), x0, ly)?;
            if let Some(hint) = row.hint {
                self.text(label(&hint), 12.0, false, white(140), x0, ly + lh + 1.0 * s)?;
            }
            let value = snapshot.as_ref().and_then(|v| settings::lookup(v, row.key)).cloned();
            let y = row_y;
            match row.control {
                Control::Heading | Control::BarPreview => {}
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
                    // Shrink the segments until they fit beside the label.
                    let (lw, _) = self.measure(label(&row.label), 14.0, false, white(230))?;
                    let room = x1 - (x0 + lw + 16.0 * s);
                    let (mut size, mut inner) = (12.5, 20.0 * s);
                    let widths = loop {
                        let mut widths = Vec::with_capacity(options.len());
                        for (_, words) in options {
                            widths.push(self.measure(label(words), size, false, white(230))?.0 + inner);
                        }
                        if widths.iter().sum::<f32>() <= room || size <= 10.0 {
                            break widths;
                        }
                        size -= 0.5;
                        inner = (inner - 2.0 * s).max(10.0 * s);
                    };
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
                        let (tw, th) = self.measure(label(words), size, picked, white(235))?;
                        self.text(
                            label(words),
                            size,
                            picked,
                            white(235),
                            x + (sw - tw) / 2.0,
                            seg.1 + (seg.3 - th) / 2.0,
                        )?;
                        self.hits.push((seg, Hit::Choice(i, k)));
                        x += sw;
                    }
                }
                Control::Order => {
                    // The items take lines of their own under the label,
                    // the whole width of the row, so they never cover it.
                    let items = self.bar_part(row.key);
                    let names: Vec<&str> = items.iter().map(|i| label(&settings::bar_item_label(*i))).collect();
                    let (chips, plus) = self.chip_layout(&names, x1 - x0)?;
                    let lines = plus.1 + 1;
                    let ch = CHIP_H * s;
                    let top = y + rh - lines as f32 * CHIP_LINE * s - 4.0 * s;
                    for (k, (name, (cx, line, cw))) in names.iter().zip(chips).enumerate() {
                        let chip = (x0 + cx, top + line as f32 * CHIP_LINE * s, cw, ch);
                        self.rect(chip, 7.0 * s, white(26))?;
                        let (tw, th) = self.measure(name, CHIP_TEXT, false, white(235))?;
                        self.text(
                            name,
                            CHIP_TEXT,
                            false,
                            white(235),
                            chip.0 + (cw - tw) / 2.0,
                            chip.1 + (ch - th) / 2.0,
                        )?;
                        self.hits.push((chip, Hit::Chip(i, k)));
                    }
                    let add = (x0 + plus.0, top + plus.1 as f32 * CHIP_LINE * s, CHIP_H * s, ch);
                    self.rect(add, 7.0 * s, accent(150))?;
                    let (pw, ph) = self.measure("+", 15.0, true, white(245))?;
                    self.text("+", 15.0, true, white(245), add.0 + (add.2 - pw) / 2.0, add.1 + (ch - ph) / 2.0)?;
                    self.hits.push((add, Hit::Add(i)));
                    if names.is_empty() {
                        let empty = match lang {
                            Lang::En => "Empty. Use + to add an item.",
                            Lang::PtBr => "Vazio. Use + para adicionar um item.",
                        };
                        let (_, eh) = self.measure(empty, 12.5, false, white(130))?;
                        self.text(empty, 12.5, false, white(130), add.0 + add.2 + 10.0 * s, add.1 + (ch - eh) / 2.0)?;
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
        let (mw, mh) = self.measure(more, 13.0, true, white(215))?;
        let fy = h - (FOOTER_H - 10.0) * s;
        self.text(more, 13.0, true, white(215), x0, fy)?;
        self.hits.push(((x0, fy, mw, mh), Hit::OpenFile));
        let report = match lang {
            Lang::En => "Diagnostics report…",
            Lang::PtBr => "Relatório de diagnóstico…",
        };
        let (rw, rh) = self.measure(report, 13.0, false, white(190))?;
        let rx = x0 + mw + 28.0 * s;
        self.text(report, 13.0, false, white(190), rx, fy)?;
        self.hits.push(((rx, fy, rw, rh), Hit::Diagnostics));
        if self.saved.is_some() {
            let note = match lang {
                Lang::En => "✓ Saved and applied",
                Lang::PtBr => "✓ Salvo e já aplicado",
            };
            let (nw, nh) = self.measure(note, 12.5, true, white(245))?;
            let pill = (x1 - nw - 20.0 * s, fy - 5.0 * s, nw + 20.0 * s, nh + 10.0 * s);
            self.rect(pill, pill.3 / 2.0, accent(200))?;
            self.text(note, 12.5, true, white(245), pill.0 + 10.0 * s, fy)?;
        }
        self.end()
    }

    /// Draws the top bar as its parts place the items: the left part,
    /// the center beside the island, the right part, and the items joined
    /// to the clock in one group with it. Items show sample content, as on
    /// the real bar, so the whole bar fits the row.
    fn bar_preview(&mut self, x0: f32, x1: f32, y: f32, title: &str) -> Result<()> {
        let s = self.scale;
        let white = crate::theme::ink;
        self.text(title, 12.0, false, white(150), x0, y + 6.0 * s)?;
        let bar = (x0, y + 28.0 * s, x1 - x0, 34.0 * s);
        self.rect(bar, 9.0 * s, argb(255, 10, 11, 14))?;
        self.rect((bar.0 + 9.0 * s, bar.1, bar.2 - 18.0 * s, 1.0 * s), 0.0, white(28))?;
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
            self.rect((x, mid - h / 2.0, total, h), 6.0 * s, crate::theme::accent(80))?;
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
            BarItem::Clocks => (Some("\u{E774}"), Some(if pt { "Lisboa 20:54" } else { "London 20:54" })),
        };
        let color = crate::theme::ink(225);
        let mut w = 0.0;
        if let Some(g) = glyph {
            let (gw, gh) = self.measure_in(ICONS, g, size, false, color)?;
            if draw {
                self.text_in(ICONS, g, size, false, color, x, mid - gh / 2.0)?;
            }
            w += gw;
        }
        if let Some(t) = text {
            if glyph.is_some() {
                w += 4.0 * s;
            }
            let bold = item == BarItem::Clock;
            let (tw, th) = self.measure_in(FONT, t, size, bold, color)?;
            if draw {
                self.text_in(FONT, t, size, bold, color, x + w, mid - th / 2.0)?;
            }
            w += tw;
        }
        Ok(w)
    }

    fn set_hover(&mut self, row: Option<usize>) {
        if row != self.hover {
            self.hover = row;
            if self.visible {
                self.render();
            }
        }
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
            let w = self.measure(name, CHIP_TEXT, false, crate::theme::ink(235))?.0 + inner;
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

    /// Heights (logical pixels) of the current section's rows; a bar part
    /// grows by a line for each extra line of items.
    fn heights(&mut self) -> Vec<f32> {
        let s = self.scale;
        let room = (WIDTH - SIDE - 48.0) * s;
        let rows = SECTIONS[self.section].rows;
        rows.iter()
            .map(|row| {
                let mut h = row_h(row);
                if matches!(row.control, Control::Order) {
                    let items = self.bar_part(row.key);
                    let lang = self.lang;
                    let names: Vec<&str> = items.iter().map(|i| settings::bar_item_label(*i).get(lang)).collect();
                    if let Ok((_, plus)) = self.chip_layout(&names, room) {
                        h += plus.1 as f32 * CHIP_LINE;
                    }
                }
                h
            })
            .collect()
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
            Hit::Section(i) => {
                self.section = i;
                self.first_row = 0;
            }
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
            Hit::Chip(i, k) => self.edit_chip(rows[i].key, k),
            Hit::Add(i) => self.add_chip(rows[i].key),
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
            WM_TIMER if wparam.0 == TIMER_REVEAL => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
                }
                windows_list::set_cloaked(self.hwnd, false);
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
                let over = self
                    .row_rects
                    .iter()
                    .find(|((rx, ry, rw, rh), _)| x >= *rx && x <= rx + rw && y >= *ry && y <= ry + rh)
                    .map(|(_, i)| *i);
                self.set_hover(over);
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.set_hover(None);
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.on_click(x, y);
            }
            WM_MOUSEWHEEL => {
                // Three rows a notch; smaller steps (touchpads) add up.
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                self.wheel -= delta as i32;
                let rows = self.wheel * 3 / 120;
                if rows != 0 {
                    self.wheel -= rows * 120 / 3;
                    self.scroll_by(rows);
                }
            }
            WM_KEYDOWN => match wparam.0 as u16 {
                k if k == VK_ESCAPE.0 => self.hide(),
                k if k == VK_DOWN.0 => {
                    self.first_row = 0;
                    self.section = (self.section + 1) % SECTIONS.len();
                    self.render();
                }
                k if k == VK_UP.0 => {
                    self.first_row = 0;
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
