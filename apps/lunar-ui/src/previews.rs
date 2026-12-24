//! Window previews: hovering a dock icon whose app has windows shows a live
//! thumbnail of each (drawn by DWM) with its title. Click one to switch to
//! it; the close button on the hovered card closes it.

use crate::text::{BODY, CARD_RADIUS, FAINT, STRONG};
use lunar_core::config::DockPosition;
use shell_win::thumbnail::Thumbnail;
use shell_win::windows_list::{self, AppWindow};
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_TIMER,
};
use windows::UI::Composition::{ContainerVisual, SpriteVisual};

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_CLOSE: char = '\u{E711}';
/// Close button size, in logical pixels; it sits at the end of the title
/// row, where DWM draws no thumbnail over it.
const CLOSE: f32 = 20.0;
/// A card must be under the pointer this long before a middle-click closes it.
const MIDDLE_ARM: Duration = Duration::from_millis(400);
/// Thumbnail box, padding, gap between cards and title height, in logical pixels.
const THUMB: (f32, f32) = (200.0, 124.0);
const PAD: f32 = 10.0;
const GAP: f32 = 6.0;
const TITLE_H: f32 = 20.0;
/// At most this many windows are shown.
const MAX_CARDS: usize = 8;
/// While visible, checks whether the pointer is still on the dock icon or
/// the previews, and hides them after a short grace.
const TIMER_POLL: usize = 70;
const POLL_MS: u32 = 80;
const GRACE: Duration = Duration::from_millis(350);

/// What the dock asks to preview.
pub struct PreviewRequest {
    /// The app's grouping key in the dock.
    pub key: String,
    pub windows: Vec<AppWindow>,
    /// Screen point next to the icon where the previews attach.
    pub anchor: (i32, i32),
    pub position: DockPosition,
    /// DPI scale of the dock.
    pub scale: f32,
}

struct Card {
    window: HWND,
    /// Held so DWM keeps drawing it; unregistered on drop.
    _thumb: Option<Thumbnail>,
    title: SpriteVisual,
    /// Card bounds in client pixels: x, y, width, height.
    rect: (f32, f32, f32, f32),
}

pub struct Previews {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    glass: Glass,
    layer: ContainerVisual,
    highlight: Rounded,
    cards: Vec<Card>,
    key: Option<String>,
    hovered: Option<usize>,
    scale: f32,
    /// Window bounds on screen.
    bounds: RECT,
    /// Last time the pointer was on the icon or the previews.
    kept: Instant,
    /// Set when a click switched or closed a window: the dock should refresh.
    acted: bool,
    close_bg: Rounded,
    close_glyph: SpriteVisual,
    /// Since when the hovered card has been under the pointer.
    hovered_since: Instant,
    middle_click_close: bool,
}

impl Previews {
    pub fn new(hwnd: HWND, comp: Rc<Composition>) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: CARD_RADIUS, tint: argb(160, 20, 22, 27), edge_light: 0.3 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let layer = c.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        win.root.Children()?.InsertAtTop(&layer)?;
        let highlight = Rounded::filled_ink(c, &layer, 34)?;
        highlight.visual.SetOpacity(0.0)?;
        let close_bg = Rounded::filled(c, &layer, argb(200, 196, 43, 28))?;
        close_bg.visual.SetOpacity(0.0)?;
        let close_glyph = c.CreateSpriteVisual()?;
        layer.Children()?.InsertAtTop(&close_glyph)?;
        close_glyph.SetOpacity(0.0)?;
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            glass,
            layer,
            highlight,
            cards: Vec::new(),
            key: None,
            hovered: None,
            scale: 1.0,
            bounds: RECT::default(),
            kept: Instant::now(),
            acted: false,
            close_bg,
            close_glyph,
            hovered_since: Instant::now(),
            middle_click_close: false,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// The app whose windows are shown, if any.
    pub fn set_middle_click_close(&mut self, on: bool) {
        self.middle_click_close = on;
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn show(&mut self, req: PreviewRequest) {
        if let Err(e) = self.try_show(req) {
            log::warn!("previews: {e}");
            self.hide();
        }
    }

    fn try_show(&mut self, req: PreviewRequest) -> Result<()> {
        let s = req.scale;
        self.scale = s;
        let windows: Vec<AppWindow> = req.windows.into_iter().take(MAX_CARDS).collect();
        if windows.is_empty() {
            self.hide();
            return Ok(());
        }
        self.clear_cards();
        let (tw, th) = (THUMB.0 * s, THUMB.1 * s);
        let (pad, gap, title_h) = (PAD * s, GAP * s, TITLE_H * s);
        let card_w = tw + pad * 2.0;
        let card_h = th + gap + title_h + pad * 2.0;
        let vertical = req.position.is_vertical();
        let n = windows.len() as f32;
        let (w, h) = if vertical {
            (card_w + pad * 2.0, card_h * n + pad * 2.0)
        } else {
            (card_w * n + pad * 2.0, card_h + pad * 2.0)
        };

        // Attach beside the icon, inside the monitor.
        let mon = monitor_of(req.anchor);
        let (ax, ay) = req.anchor;
        let (mut x, mut y) = match req.position {
            DockPosition::Bottom => (ax - (w / 2.0) as i32, ay - h as i32),
            DockPosition::Left => (ax, ay - (h / 2.0) as i32),
            DockPosition::Right => (ax - w as i32, ay - (h / 2.0) as i32),
        };
        x = x.clamp(mon.left, (mon.right - w as i32).max(mon.left));
        y = y.clamp(mon.top, (mon.bottom - h as i32).max(mon.top));
        self.bounds = RECT { left: x, top: y, right: x + w as i32, bottom: y + h as i32 };
        self.glass.set_bounds(0.0, 0.0, w, h)?;

        let c = &self.comp.compositor;
        for (k, win) in windows.iter().enumerate() {
            let (cx, cy) = if vertical { (pad, pad + card_h * k as f32) } else { (pad + card_w * k as f32, pad) };
            let thumb = Thumbnail::new(self.hwnd, win.handle()).ok();
            if let Some(t) = &thumb {
                let (sw, sh) = t.source_size().unwrap_or((tw, th));
                let fit = (tw / sw).min(th / sh).min(1.0);
                let (dw, dh) = (sw * fit, sh * fit);
                let dx = cx + pad + (tw - dw) / 2.0;
                let dy = cy + pad + (th - dh) / 2.0;
                let rect = RECT { left: dx as i32, top: dy as i32, right: (dx + dw) as i32, bottom: (dy + dh) as i32 };
                if t.source_size().is_some() {
                    // A minimized window only offers its last frame: dim it so it reads as inactive.
                    let _ = t.place(rect, if win.minimized { 105 } else { 255 });
                }
            }
            let title = c.CreateSpriteVisual()?;
            self.layer.Children()?.InsertAtTop(&title)?;
            let text = if win.title.is_empty() { "…" } else { win.title.as_str() };
            let img = self.comp.graphics.text(
                text,
                &TextStyle {
                    font: TEXT_FONT,
                    size: BODY * s,
                    weight: Weight::Regular,
                    color: if win.minimized { crate::theme::ink(FAINT) } else { crate::theme::ink(STRONG) },
                    // Starts at the left edge and stops before the close button.
                    max_width: tw - (CLOSE + GAP * 2.0) * s,
                },
            )?;
            title.SetBrush(&img.brush)?;
            title.SetSize(Vector2 { x: img.width, y: img.height })?;
            title.SetOffset(Vector3 {
                x: (cx + pad + 2.0 * s).round(),
                y: (cy + pad + th + gap + (title_h - img.height) / 2.0).round(),
                z: 0.0,
            })?;
            self.cards.push(Card { window: win.handle(), _thumb: thumb, title, rect: (cx, cy, card_w, card_h) });
        }
        self.key = Some(req.key);
        self.hovered = None;
        self.highlight.visual.SetOpacity(0.0)?;
        self.close_bg.visual.SetOpacity(0.0)?;
        self.close_glyph.SetOpacity(0.0)?;
        self.kept = Instant::now();
        unsafe {
            let _ =
                SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w as i32, h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(self.hwnd), TIMER_POLL, POLL_MS, None);
        }
        Ok(())
    }

    fn clear_cards(&mut self) {
        if let Ok(children) = self.layer.Children() {
            for card in &self.cards {
                let _ = children.Remove(&card.title);
            }
        }
        // Dropping the cards unregisters their thumbnails.
        self.cards.clear();
    }

    pub fn hide(&mut self) {
        if self.key.is_none() {
            return;
        }
        self.key = None;
        self.clear_cards();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_POLL);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Whether the pointer is over the previews.
    pub fn contains_cursor(&self) -> bool {
        if self.key.is_none() {
            return false;
        }
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        let r = self.bounds;
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }

    /// Called after every message with whether the dock still hovers the
    /// same app; hides the previews once neither holds the pointer.
    pub fn keep_alive(&mut self, dock_hovers_app: bool) {
        if self.key.is_none() {
            return;
        }
        if dock_hovers_app || self.contains_cursor() {
            self.kept = Instant::now();
        } else if self.kept.elapsed() > GRACE {
            self.hide();
        }
    }

    /// Set when a click switched to or closed a window.
    pub fn take_acted(&mut self) -> bool {
        std::mem::take(&mut self.acted)
    }

    fn card_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (x, y) = (x as f32, y as f32);
        self.cards
            .iter()
            .position(|c| x >= c.rect.0 && x < c.rect.0 + c.rect.2 && y >= c.rect.1 && y < c.rect.1 + c.rect.3)
    }

    /// The close button of card `i`, in client pixels: x, y, size.
    fn close_rect(&self, i: usize) -> Option<(f32, f32, f32)> {
        let (x, y, _, _) = self.cards.get(i)?.rect;
        let s = self.scale;
        let size = CLOSE * s;
        let (pad, gap) = (PAD * s, GAP * s);
        let (tw, th, title_h) = (THUMB.0 * s, THUMB.1 * s, TITLE_H * s);
        Some((x + pad + tw - size, y + pad + th + gap + (title_h - size) / 2.0, size))
    }

    fn on_close_button(&self, (px, py): (i32, i32)) -> Option<usize> {
        let i = self.hovered?;
        let (x, y, size) = self.close_rect(i)?;
        let (px, py) = (px as f32, py as f32);
        (px >= x && px < x + size && py >= y && py < y + size).then_some(i)
    }

    fn set_hovered(&mut self, i: Option<usize>) {
        if i == self.hovered {
            return;
        }
        self.hovered = i;
        self.hovered_since = Instant::now();
        let s = self.scale;
        match i.and_then(|i| self.cards.get(i).map(|c| (i, c.rect))) {
            Some((i, (x, y, w, h))) => {
                let inset = 2.0 * s;
                let _ = self.highlight.set_rect(x + inset, y + inset, w - inset * 2.0, h - inset * 2.0, 10.0 * s);
                let _ = self.highlight.visual.SetOpacity(1.0);
                if let Some((cx, cy, size)) = self.close_rect(i) {
                    let _ = self.close_bg.set_rect(cx, cy, size, size, 6.0 * s);
                    let _ = self.close_bg.visual.SetOpacity(1.0);
                    let style = TextStyle {
                        font: ICON_FONT,
                        size: 10.0 * s,
                        weight: Weight::Regular,
                        color: argb(255, 255, 255, 255),
                        max_width: size,
                    };
                    if let Ok(img) = self.comp.graphics.text(&GLYPH_CLOSE.to_string(), &style) {
                        let _ = self.close_glyph.SetBrush(&img.brush);
                        let _ = self.close_glyph.SetSize(Vector2 { x: img.width, y: img.height });
                        let _ = self.close_glyph.SetOffset(Vector3 {
                            x: (cx + (size - img.width) / 2.0).round(),
                            y: (cy + (size - img.height) / 2.0).round(),
                            z: 0.0,
                        });
                        let _ = self.close_glyph.SetOpacity(1.0);
                    }
                }
            }
            None => {
                let _ = self.highlight.visual.SetOpacity(0.0);
                let _ = self.close_bg.visual.SetOpacity(0.0);
                let _ = self.close_glyph.SetOpacity(0.0);
            }
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32);
        match msg {
            WM_MOUSEMOVE => {
                let i = self.card_at(point());
                self.set_hovered(i);
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let pt = point();
                let Some(i) = self.card_at(pt) else { return Some(LRESULT(0)) };
                let window = self.cards[i].window;
                let close = if msg == WM_LBUTTONUP {
                    self.on_close_button(pt).is_some()
                } else {
                    // Only on a card the pointer has rested on, so a pass
                    // over the panel cannot close a window by accident.
                    self.middle_click_close && self.hovered == Some(i) && self.hovered_since.elapsed() >= MIDDLE_ARM
                };
                if close {
                    log::info!("previews: closing a window");
                    windows_list::close(window);
                } else if msg == WM_LBUTTONUP {
                    windows_list::activate(window);
                } else {
                    return Some(LRESULT(0));
                }
                self.acted = true;
                self.hide();
            }
            // Polling only drives `keep_alive`, which runs after each message.
            WM_TIMER if wparam.0 == TIMER_POLL => {}
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn monitor_of((x, y): (i32, i32)) -> RECT {
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcWork
}
