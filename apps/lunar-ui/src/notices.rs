//! Notification center: drops down from the top bar's bell with every
//! notification Windows keeps, grouped by app. Each group shows the app's
//! icon and name; each notification its title, text and time, leads
//! to what it is about on a click and has its own close button. Long groups fold to three
//! notifications. Windows 10 does not open its Action Center while its
//! taskbar is hidden, so this is the only list there is.
//!
//! Like the widgets panel, it keeps a pool of visuals and redraws the whole
//! content cheaply on every change.

use crate::text::{BODY, CAPTION, CARD_RADIUS, FAINT, HEADING, PANEL_RADIUS, SMALL_RADIUS, SOFT, STRONG};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::notices::{group, Group, Notice};
use shell_win::notifications::Toast;
use shell_win::windows_list;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::{Fill, Rounded};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOW,
    WM_ACTIVATEAPP, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_FOCUS: usize = 70;
/// Redraws the "5 min" times while the panel shows.
const TIMER_MINUTE: usize = 71;
/// The moon has been under the mouse for a while: says what it does.
const TIMER_TIP: usize = 72;
const TIP_DELAY_MS: u32 = 500;
const FOCUS_POLL_MS: u32 = 150;
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_BELL: char = '\u{EA8F}';
const GLYPH_CLOSE: char = '\u{E711}';
const GLYPH_QUIET: char = '\u{E708}';
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_DOWN: char = '\u{E70D}';
const GLYPH_UP: char = '\u{E70E}';

// Layout in logical pixels.
const WIDTH: f32 = 380.0;
const PAD: f32 = 14.0;
const GAP: f32 = 10.0;
const CARD_PAD: f32 = 12.0;
const ICON: f32 = 20.0;
/// Notifications shown per group until it is unfolded.
const FOLDED: usize = 3;
const BODY_LINES_H: f32 = 3.0 * 17.0;

const DESIGNED_TINT: Color = Color { A: 170, R: 20, G: 22, B: 27 };

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
struct Style(&'static str, f32, Weight, u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// A notification, by index in the list.
    Open(usize),
    Dismiss(usize),
    /// A group's clear button, by group index.
    ClearGroup(usize),
    /// A group's "+N more" or "Show less" row.
    Fold(usize),
    ClearAll,
    Quiet,
    Settings,
}

/// What the panel asks the app to do; the island owns the notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Go where this notification leads, and clear it.
    Open(Toast),
    Dismiss(u32),
    ClearAll,
    /// Lunar's own Do Not Disturb, as it should be now.
    Quiet(bool),
    /// Pair the Bluetooth device this notification text is about.
    Pair(String),
}

/// Visuals reused across renders: rectangles on one layer, text and icons
/// on another above it.
struct Pool {
    rect_layer: ContainerVisual,
    text_layer: ContainerVisual,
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

    /// Lets go of the images the sprites hold, so a hidden panel keeps no
    /// surfaces alive.
    fn release(&self) {
        for s in &self.sprites {
            let _ = s.SetBrush(None::<&windows::UI::Composition::CompositionBrush>);
        }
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
            self.text_layer.Children()?.InsertAtTop(&v)?;
            self.sprites.push(v);
        }
        let s = self.sprites[self.used_sprites].clone();
        self.used_sprites += 1;
        s.SetIsVisible(true)?;
        Ok(s)
    }
}

pub struct NoticePanel {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    lang: Lang,
    glass: Glass,
    pool: Pool,
    texts: HashMap<String, (CompositionSurfaceBrush, f32, f32)>,
    /// App icons by app, `None` when the app has none to show.
    icons: HashMap<String, Option<CompositionSurfaceBrush>>,
    /// `None` when Lunar cannot read notifications.
    list: Option<Vec<Toast>>,
    groups: Vec<Group>,
    /// Apps whose groups show every notification.
    unfolded: HashSet<String>,
    quiet: bool,
    actions: Vec<Action>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    scale: f32,
    width: f32,
    height: f32,
    window_h: f32,
    scroll: f32,
    visible: bool,
    shown_at: Instant,
    had_focus: bool,
    tip: crate::tip::Tip,
}

impl NoticePanel {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: PANEL_RADIUS, tint: DESIGNED_TINT, edge_light: 0.3 };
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
            text_layer: layer()?,
            rects: Vec::new(),
            sprites: Vec::new(),
            used_rects: 0,
            used_sprites: 0,
        };
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            lang,
            glass,
            pool,
            texts: HashMap::new(),
            icons: HashMap::new(),
            list: None,
            groups: Vec::new(),
            unfolded: HashSet::new(),
            quiet: false,
            actions: Vec::new(),
            hits: Vec::new(),
            hover: None,
            tracking: false,
            scale: 1.0,
            width: 0.0,
            height: 0.0,
            window_h: 0.0,
            scroll: 0.0,
            visible: false,
            shown_at: Instant::now(),
            had_focus: false,
            tip: crate::tip::Tip::default(),
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The language, after the settings change.
    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.texts.clear();
            if self.visible {
                self.render();
            }
        }
    }

    /// Lunar's own Do Not Disturb, for the moon in the header.
    pub fn set_quiet(&mut self, on: bool) {
        if on != self.quiet {
            self.quiet = on;
            if self.visible {
                self.render();
            }
        }
    }

    /// Opens the panel with `list` (`None` without access), or refreshes it
    /// when it already shows.
    pub fn show(&mut self, list: Option<Vec<Toast>>) {
        self.set_list(list);
        if self.visible {
            self.render();
            return;
        }
        self.scroll = 0.0;
        self.hover = None;
        self.place();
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
            SetTimer(Some(self.hwnd), TIMER_MINUTE, 60_000, None);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_FOCUS);
            let _ = KillTimer(Some(self.hwnd), TIMER_MINUTE);
        }
        self.hide_tip();
        if crate::motion::close(self.hwnd, &self._win.root) {
            self.release();
        }
    }

    /// Lets go of what only an open panel needs.
    fn release(&mut self) {
        // Icons and text images are only kept while the panel shows.
        self.texts.clear();
        self.icons.clear();
        self.pool.release();
        self.list = None;
        self.groups.clear();
    }

    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    fn set_list(&mut self, list: Option<Vec<Toast>>) {
        self.groups = match &list {
            Some(l) => group(&l.iter().map(|t| Notice { app: app_key(t), created: t.created }).collect::<Vec<_>>()),
            None => Vec::new(),
        };
        self.list = list;
    }

    /// Takes notifications out of the list at once, before Windows confirms.
    fn remove(&mut self, ids: &[u32]) {
        if let Some(list) = self.list.take() {
            let left = list.into_iter().filter(|t| !ids.contains(&t.id)).collect();
            self.set_list(Some(left));
        }
    }

    fn check_focus(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    fn place(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        self.width = (WIDTH * self.scale).round();
    }

    pub fn on_display_change(&mut self) {
        self.texts.clear();
        self.icons.clear();
        if self.visible {
            self.place();
            self.render();
        }
    }

    /// Sizes the window to the content, at the top right of the work area,
    /// under the bell.
    fn fit_window(&mut self) {
        let s = self.scale;
        let work = shell_win::monitors::chosen().work;
        let margin = (10.0 * s) as i32;
        let max_h = (work.bottom - work.top - 2 * margin).max(200);
        let h = (self.height.ceil() as i32).min(max_h);
        let w = self.width as i32;
        self.window_h = h as f32;
        self.scroll = self.scroll.clamp(0.0, (self.height - self.window_h).max(0.0));
        let x = work.right - margin - w;
        let top = work.top + (8.0 * s) as i32;
        crate::motion::shape(self.hwnd, (0, 0), (w, h), PANEL_RADIUS * s);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, top, w, h, SWP_NOACTIVATE);
        }
    }

    // -------------------------------------------------------------- render

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("notices: {e}");
        }
        self.fit_window();
        if let Err(e) = self.glass.set_bounds(0.0, 0.0, self.width, self.window_h) {
            log::warn!("notices: {e}");
        }
        // A render after a fold or a scroll may have moved what the mouse
        // is over.
    }

    fn text(&mut self, text: &str, style: Style, max_w: f32, x: f32, y: f32) -> Result<(f32, f32)> {
        self.text_box(text, style, max_w, None, x, y)
    }

    fn text_box(
        &mut self,
        text: &str,
        style: Style,
        max_w: f32,
        wrap: Option<f32>,
        x: f32,
        y: f32,
    ) -> Result<(f32, f32)> {
        let (brush, w, h) = self.text_image(text, style, max_w, wrap)?;
        let sprite = self.pool.sprite(&self.comp)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(Vector2 { x: w, y: h })?;
        sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        Ok((w, h))
    }

    /// Size of a text run without drawing it.
    fn measure(&mut self, text: &str, style: Style, max_w: f32) -> Result<(f32, f32)> {
        self.text_image(text, style, max_w, None).map(|(_, w, h)| (w, h))
    }

    fn text_image(
        &mut self,
        text: &str,
        style: Style,
        max_w: f32,
        wrap: Option<f32>,
    ) -> Result<(CompositionSurfaceBrush, f32, f32)> {
        let Style(font, size, weight, alpha) = style;
        let key = format!("{font}|{size}|{}|{:?}|{max_w}|{wrap:?}|{text}", weight as u8, crate::theme::ink(alpha));
        if !self.texts.contains_key(&key) {
            if self.texts.len() > 400 {
                self.texts.clear();
            }
            let ts = TextStyle {
                font,
                size: size * self.scale,
                weight,
                color: crate::theme::ink(alpha),
                max_width: max_w.max(1.0),
            };
            let img = match wrap {
                Some(h) => self.comp.graphics.paragraph(text, &ts, h)?,
                None => self.comp.graphics.text(text, &ts)?,
            };
            self.texts.insert(key.clone(), (img.brush, img.width, img.height));
        }
        Ok(self.texts[&key].clone())
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: impl Into<Fill>) -> Result<()> {
        self.pool.rect(&self.comp, (x, y, w, h), radius, fill.into())
    }

    /// The app's icon: the one the notification carries, else the app's own.
    fn icon(&mut self, toast: &Toast) -> Option<CompositionSurfaceBrush> {
        let key = app_key(toast);
        if let Some(b) = self.icons.get(&key) {
            return b.clone();
        }
        let px = (ICON * self.scale).round() as u32;
        let brush = match &toast.icon {
            Some(a) => self.comp.graphics.image_brush_sized(a.size, a.height, &a.bgra, px, px).ok(),
            None if !toast.app_id.is_empty() => {
                shell_win::icons::for_shell_item(&format!("shell:AppsFolder\\{}", toast.app_id), 64)
                    .or_else(|| shell_win::icons::for_path(&toast.app_id))
                    .and_then(|i| self.comp.graphics.image_brush(i.width, i.height, &i.bgra, px).ok())
            }
            None => None,
        };
        self.icons.insert(key, brush.clone());
        brush
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let w = self.width;
        let pad = PAD * s;
        let gap = GAP * s;
        let inner = w - 2.0 * pad;
        self.hits.clear();
        self.pool.begin();

        let mut y = pad - self.scroll;
        y += self.header(pad, y, inner)? + gap;

        let groups = self.groups.clone();
        match &self.list {
            None => y += self.empty(pad, y, inner, tr(self.lang, Text::NotificationsOff))? + gap,
            Some(l) if l.is_empty() => y += self.empty(pad, y, inner, tr(self.lang, Text::NoNotifications))? + gap,
            Some(_) => {
                for (gi, g) in groups.iter().enumerate() {
                    y += self.group_card(gi, g, pad, y, inner)? + gap;
                }
            }
        }
        y += self.footer(pad, y, inner)?;

        self.height = y + self.scroll + pad;
        self.glass.set_corner_radius(PANEL_RADIUS * s)?;
        self.pool.end()
    }

    /// Title, count, Do Not Disturb and "Clear all".
    fn header(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let h = 30.0 * s;
        let lang = self.lang;
        let title = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
        let (tw, th) =
            self.text(tr(lang, Text::Notifications), title, w * 0.6, x + 2.0 * s, y + (h - 0.0) / 2.0 - 11.0 * s)?;
        let count = self.list.as_ref().map_or(0, |l| l.len());
        if count > 0 {
            let small = Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG);
            let label = count.to_string();
            let (cw, ch) = self.measure(&label, small, 60.0 * s)?;
            let pw = (cw + 12.0 * s).max(20.0 * s);
            let ph = 18.0 * s;
            let px = x + 2.0 * s + tw + 8.0 * s;
            let py = y + (th.max(h) - ph) / 2.0 - 2.0 * s;
            self.rect(px, py, pw, ph, ph / 2.0, crate::theme::active(220))?;
            let _on = crate::theme::over_accent(true);
            self.text(&label, small, 60.0 * s, px + (pw - cw) / 2.0, py + (ph - ch) / 2.0)?;
        }
        // Right side: "Clear all", then the moon.
        let mut right = x + w;
        let b = 30.0 * s;
        let moon_x = right - b;
        let on = self.quiet;
        let hovered = self.hover == Some(Hit::Quiet);
        let bg = match (on, hovered) {
            (true, _) => crate::theme::active(if hovered { 255 } else { 220 }),
            (false, true) => crate::theme::ink(36).into(),
            (false, false) => crate::theme::ink(18).into(),
        };
        let over = crate::theme::over_accent(on);
        self.rect(moon_x, y, b, b, b / 2.0, bg)?;
        let glyph = Style(ICON_FONT, 13.0, Weight::Regular, 255);
        let (gw, gh) = self.measure(&GLYPH_QUIET.to_string(), glyph, b)?;
        self.text(&GLYPH_QUIET.to_string(), glyph, b, moon_x + (b - gw) / 2.0, y + (b - gh) / 2.0)?;
        drop(over);
        self.hits.push((moon_x, y, b, b, Hit::Quiet));
        right = moon_x - 8.0 * s;
        if count > 0 {
            let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            let label = tr(lang, Text::ClearAll);
            let (lw, lh) = self.measure(label, style, w * 0.4)?;
            let bw = lw + 20.0 * s;
            let bx = right - bw;
            let hovered = self.hover == Some(Hit::ClearAll);
            self.rect(bx, y, bw, b, b / 2.0, crate::theme::ink(if hovered { 36 } else { 18 }))?;
            self.text(label, style, w * 0.4, bx + 10.0 * s, y + (b - lh) / 2.0)?;
            self.hits.push((bx, y, bw, b, Hit::ClearAll));
        }
        Ok(h)
    }

    /// The bell and a line when there is nothing to list.
    fn empty(&mut self, x: f32, y: f32, w: f32, line: &str) -> Result<f32> {
        let s = self.scale;
        let h = 120.0 * s;
        self.rect(x, y, w, h, CARD_RADIUS * s, crate::theme::ink(10))?;
        let glyph = Style(ICON_FONT, 28.0, Weight::Regular, 150);
        let (gw, gh) = self.measure(&GLYPH_BELL.to_string(), glyph, w)?;
        self.text(&GLYPH_BELL.to_string(), glyph, w, x + (w - gw) / 2.0, y + 30.0 * s)?;
        let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
        let (lw, _) = self.measure(line, style, w - 24.0 * s)?;
        self.text(line, style, w - 24.0 * s, x + (w - lw) / 2.0, y + 30.0 * s + gh + 12.0 * s)?;
        Ok(h)
    }

    /// One app: icon, name, newest time and clear; then its notifications.
    fn group_card(&mut self, gi: usize, g: &Group, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let Some(list) = self.list.clone() else { return Ok(0.0) };
        let Some(first) = g.items.first().and_then(|&i| list.get(i)) else { return Ok(0.0) };
        // The card goes under everything drawn after it; its height is known
        // once the rows are laid out, so the rectangle is taken first and
        // sized at the end.
        let card_at = self.pool.used_rects;
        self.rect(x, y, w, 1.0, CARD_RADIUS * s, crate::theme::ink(14))?;

        // Header row.
        let mut cy = y + p;
        let icon = ICON * s;
        let mut tx = x + p;
        match self.icon(first) {
            Some(brush) => {
                let sprite = self.pool.sprite(&self.comp)?;
                sprite.SetBrush(&brush)?;
                sprite.SetSize(Vector2 { x: icon, y: icon })?;
                sprite.SetOffset(Vector3 { x: tx.round(), y: cy.round(), z: 0.0 })?;
            }
            None => {
                let glyph = Style(ICON_FONT, 13.0, Weight::Regular, 200);
                self.rect(tx, cy, icon, icon, 5.0 * s, crate::theme::active(200))?;
                let _on = crate::theme::over_accent(true);
                let (gw, gh) = self.measure(&GLYPH_BELL.to_string(), glyph, icon)?;
                self.text(&GLYPH_BELL.to_string(), glyph, icon, tx + (icon - gw) / 2.0, cy + (icon - gh) / 2.0)?;
            }
        }
        tx += icon + 8.0 * s;
        // Clear button at the right, time before it.
        let close = 22.0 * s;
        let close_x = x + w - p - close;
        let hovered = self.hover == Some(Hit::ClearGroup(gi));
        if hovered {
            self.rect(close_x, cy - 1.0 * s, close, close, close / 2.0, crate::theme::ink(36))?;
        }
        let glyph = Style(ICON_FONT, 9.0, Weight::Regular, if hovered { 255 } else { 170 });
        let (gw, gh) = self.measure(&GLYPH_CLOSE.to_string(), glyph, close)?;
        self.text(
            &GLYPH_CLOSE.to_string(),
            glyph,
            close,
            close_x + (close - gw) / 2.0,
            cy - 1.0 * s + (close - gh) / 2.0,
        )?;
        self.hits.push((close_x, cy - 1.0 * s, close, close, Hit::ClearGroup(gi)));
        let now = shell_win::notifications::now_ticks();
        let time = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
        let when = if g.newest > 0 { ago(lang, minutes(now, g.newest)) } else { String::new() };
        let (ww, _) = self.measure(&when, time, 80.0 * s)?;
        let when_x = close_x - 6.0 * s - ww;
        if !when.is_empty() {
            self.text(&when, time, 80.0 * s, when_x, cy + 2.0 * s)?;
        }
        let name = if first.app_name.is_empty() { first.title.clone() } else { first.app_name.clone() };
        let name_style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let count = if g.items.len() > 1 { format!("{name}  ·  {}", g.items.len()) } else { name };
        self.text(&count, name_style, (when_x - tx - 8.0 * s).max(20.0 * s), tx, cy + 1.0 * s)?;
        cy += icon + 8.0 * s;

        // The notifications.
        let unfolded = self.unfolded.contains(&g.app);
        let shown = if unfolded { g.items.len() } else { g.items.len().min(FOLDED) };
        for (n, &i) in g.items.iter().take(shown).enumerate() {
            let Some(t) = list.get(i) else { continue };
            if n > 0 {
                self.rect(x + p, cy, w - 2.0 * p, 1.0_f32.max(s.floor()), 0.0, crate::theme::ink(16))?;
                cy += 1.0 * s;
            }
            cy += self.item(i, t, x, cy, w, g.items.len() > 1)?;
        }
        if g.items.len() > FOLDED {
            let label = if unfolded {
                format!("{}  {GLYPH_UP}", tr(lang, Text::ShowLess))
            } else {
                format!("+{} {}", g.items.len() - FOLDED, tr(lang, Text::MoreNotices))
            };
            let row = 28.0 * s;
            let hovered = self.hover == Some(Hit::Fold(gi));
            if hovered {
                self.rect(x + 4.0 * s, cy, w - 8.0 * s, row, SMALL_RADIUS * s, crate::theme::ink(22))?;
            }
            let style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
            let (lw, lh) = self.measure(&label, style, w)?;
            let lx = x + (w - lw) / 2.0;
            self.text(&label, style, w, lx, cy + (row - lh) / 2.0)?;
            if !unfolded {
                let g2 = Style(ICON_FONT, 9.0, Weight::Regular, 200);
                self.text(&GLYPH_DOWN.to_string(), g2, 20.0 * s, lx + lw + 6.0 * s, cy + (row - 9.0 * s) / 2.0)?;
            }
            self.hits.push((x, cy, w, row, Hit::Fold(gi)));
            cy += row;
        }
        cy += p - 4.0 * s;
        let h = cy - y;
        if let Some(r) = self.pool.rects.get(card_at) {
            r.set_rect(x, y, w, h, 14.0 * s)?;
        }
        Ok(h)
    }

    /// One notification: title, up to three lines of text and, on hover,
    /// its close button. `grouped`: the app's name is already above.
    fn item(&mut self, i: usize, t: &Toast, x: f32, y: f32, w: f32, grouped: bool) -> Result<f32> {
        let s = self.scale;
        let p = CARD_PAD * s;
        let lang = self.lang;
        let close = 22.0 * s;
        let text_w = w - 2.0 * p - close - 4.0 * s;
        let top = y + 6.0 * s;
        let hovered = matches!(self.hover, Some(Hit::Open(h)) | Some(Hit::Dismiss(h)) if h == i);
        // The hover band is drawn first so it sits under the text.
        let band_at = self.pool.used_rects;
        if hovered {
            self.rect(x + 4.0 * s, y, w - 8.0 * s, 1.0, SMALL_RADIUS * s, crate::theme::ink(18))?;
        }
        let mut cy = top;
        let title = if t.title.is_empty() { t.app_name.clone() } else { t.title.clone() };
        let title_style = Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG);
        let (_, th) = self.text(&title, title_style, text_w, x + p, cy)?;
        cy += th + 2.0 * s;
        let body = t.body.trim();
        if !body.is_empty() {
            let style = Style(TEXT_FONT, BODY, Weight::Regular, SOFT);
            let (_, bh) = self.text_box(body, style, text_w, Some(BODY_LINES_H * s), x + p, cy)?;
            cy += bh;
        }
        // In a group each notification tells its own time under the text.
        if grouped && t.created > 0 {
            let now = shell_win::notifications::now_ticks();
            let style = Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT);
            let (_, wh) = self.text(&ago(lang, minutes(now, t.created)), style, text_w, x + p, cy + 2.0 * s)?;
            cy += wh + 2.0 * s;
        }
        cy += 8.0 * s;
        let h = cy - y;
        if hovered {
            if let Some(r) = self.pool.rects.get(band_at) {
                r.set_rect(x + 4.0 * s, y + 2.0 * s, w - 8.0 * s, h - 4.0 * s, 10.0 * s)?;
            }
            let cx = x + w - p - close + 4.0 * s;
            let over = self.hover == Some(Hit::Dismiss(i));
            self.rect(cx, top, close, close, close / 2.0, crate::theme::ink(if over { 60 } else { 30 }))?;
            let glyph = Style(ICON_FONT, 9.0, Weight::Regular, 255);
            let (gw, gh) = self.measure(&GLYPH_CLOSE.to_string(), glyph, close)?;
            self.text(&GLYPH_CLOSE.to_string(), glyph, close, cx + (close - gw) / 2.0, top + (close - gh) / 2.0)?;
            // The close button is checked before the row it sits on.
            self.hits.push((cx, top, close, close, Hit::Dismiss(i)));
        }
        self.hits.push((x, y, w, h, Hit::Open(i)));
        Ok(h)
    }

    /// The link to Windows' notification settings.
    fn footer(&mut self, x: f32, y: f32, w: f32) -> Result<f32> {
        let s = self.scale;
        let h = 32.0 * s;
        let hovered = self.hover == Some(Hit::Settings);
        if hovered {
            self.rect(x, y, w, h, SMALL_RADIUS * s, crate::theme::ink(18))?;
        }
        let glyph = Style(ICON_FONT, 12.0, Weight::Regular, 190);
        let (gw, gh) = self.measure(&GLYPH_SETTINGS.to_string(), glyph, 30.0 * s)?;
        self.text(&GLYPH_SETTINGS.to_string(), glyph, 30.0 * s, x + 10.0 * s, y + (h - gh) / 2.0)?;
        let style = Style(TEXT_FONT, BODY, Weight::Regular, STRONG);
        let label = tr(self.lang, Text::NotificationSettings);
        let (_, lh) = self.measure(label, style, w)?;
        self.text(label, style, w, x + 10.0 * s + gw + 10.0 * s, y + (h - lh) / 2.0)?;
        self.hits.push((x, y, w, h, Hit::Settings));
        Ok(h)
    }

    // -------------------------------------------------------------- input

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if y < 0.0 || y > self.window_h {
            return None;
        }
        // Later entries are drawn on top except a row's close button, which
        // is pushed before its row: take the first match that is not a row
        // when one exists.
        let mut found = None;
        for &(hx, hy, hw, hh, hit) in &self.hits {
            if x >= hx && x < hx + hw && y >= hy && y < hy + hh {
                if !matches!(hit, Hit::Open(_)) {
                    return Some(hit);
                }
                found = found.or(Some(hit));
            }
        }
        found
    }

    fn on_move(&mut self, x: f32, y: f32) {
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
        let hit = self.hit(x, y);
        if hit != self.hover {
            self.hide_tip();
            if hit == Some(Hit::Quiet) {
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_TIP, TIP_DELAY_MS, None);
                }
            }
            self.hover = hit;
            self.render();
        }
    }

    fn hide_tip(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_TIP);
        }
        self.tip.hide();
    }

    /// The moon has no words on it: names it under the mouse.
    fn show_tip(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_TIP);
        }
        let moon = self.hits.iter().find(|h| h.4 == Hit::Quiet).map(|&(x, y, w, h, _)| (x + w / 2.0, y + h));
        let Some((x, y)) = moon.filter(|_| self.visible && self.hover == Some(Hit::Quiet)) else { return };
        let mut at = POINT { x: x as i32, y: y as i32 };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut at);
        }
        let name = tr(self.lang, Text::DoNotDisturb);
        let text = match (self.quiet, self.lang) {
            (false, _) => name.to_string(),
            (true, Lang::En) => format!("{name}: on"),
            (true, Lang::PtBr) => format!("{name}: ligado"),
        };
        self.tip.show(&self.comp, &text, at.x, at.y, shell_win::monitors::chosen().rect);
    }

    fn on_click(&mut self, x: f32, y: f32) {
        self.hide_tip();
        let Some(hit) = self.hit(x, y) else { return };
        match hit {
            Hit::Open(i) => {
                let Some(t) = self.list.as_ref().and_then(|l| l.get(i)).cloned() else { return };
                if let Some(path) = &t.reveal {
                    shell_win::launch::show_in_folder(path);
                } else if crate::island::offers_pairing(&t) {
                    self.actions.push(Action::Pair(format!("{}\n{}", t.title, t.body)));
                } else {
                    self.actions.push(Action::Open(t));
                    self.hide();
                    return;
                }
                self.actions.push(Action::Dismiss(t.id));
                self.hide();
                return;
            }
            Hit::Dismiss(i) => {
                if let Some(id) = self.list.as_ref().and_then(|l| l.get(i)).map(|t| t.id) {
                    self.actions.push(Action::Dismiss(id));
                    self.remove(&[id]);
                }
            }
            Hit::ClearGroup(gi) => {
                let ids: Vec<u32> = match (self.groups.get(gi), &self.list) {
                    (Some(g), Some(l)) => g.items.iter().filter_map(|&i| l.get(i)).map(|t| t.id).collect(),
                    _ => Vec::new(),
                };
                self.actions.extend(ids.iter().map(|&id| Action::Dismiss(id)));
                self.remove(&ids);
            }
            Hit::Fold(gi) => {
                if let Some(app) = self.groups.get(gi).map(|g| g.app.clone()) {
                    if !self.unfolded.remove(&app) {
                        self.unfolded.insert(app);
                    }
                }
            }
            Hit::ClearAll => {
                self.actions.push(Action::ClearAll);
                self.set_list(Some(Vec::new()));
            }
            Hit::Quiet => {
                self.quiet = !self.quiet;
                self.actions.push(Action::Quiet(self.quiet));
            }
            Hit::Settings => {
                shell_win::launch::open("ms-settings:notifications", None);
                self.hide();
                return;
            }
        }
        self.hover = None;
        self.render();
        // The pointer may now be over another row.
        self.hover = self.hit(x, y);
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
                let (x, y) = point();
                self.on_move(x, y);
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.hide_tip();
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
                    self.scroll = (self.scroll - f32::from(delta) / 120.0 * 48.0 * self.scale).clamp(0.0, room);
                    self.hover = None;
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == TIMER_TIP => self.show_tip(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                if crate::motion::finish(self.hwnd) {
                    self.release();
                }
            }
            WM_TIMER if wparam.0 == TIMER_MINUTE => {
                if self.visible {
                    self.render();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// What groups a notification: its app, else its app's name.
fn app_key(t: &Toast) -> String {
    if t.app_id.is_empty() {
        t.app_name.clone()
    } else {
        t.app_id.clone()
    }
}

/// Whole minutes between two Windows tick counts.
fn minutes(now: i64, then: i64) -> u64 {
    ((now - then).max(0) / 600_000_000) as u64
}

/// "now", "5 min", "2 h", "3 d": how long ago, from minutes.
pub fn ago(lang: Lang, minutes: u64) -> String {
    match minutes {
        0 => match lang {
            Lang::PtBr => "agora".to_string(),
            _ => "now".to_string(),
        },
        m if m < 60 => format!("{m} min"),
        m if m < 60 * 24 => format!("{} h", m / 60),
        m => format!("{} d", m / (60 * 24)),
    }
}
