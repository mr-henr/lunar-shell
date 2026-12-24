//! Radial file converter: drag files with Ctrl held and a glass ring opens
//! under the pointer with the formats they can become. Dropping on a format
//! converts the files next to the originals; dropping in the middle or
//! leaving the ring cancels, and the drag goes on as usual.
//!
//! A mouse hook (on its own thread) reports Ctrl + drags. The window then
//! appears, still invisible, under the pointer: if what is dragged is files
//! that can be converted, OLE reports them and the ring fades in; anything
//! else (text, a window being moved) hides it again right away.

use lunar_core::config::ConverterConfig;
use lunar_core::convert::{category_of, targets_for, Category, Radial as Ring, Target};
use lunar_core::i18n::{tr, Lang, Text};
use shell_win::convert::{self, Outcome};
use shell_win::dragdrop::{self, DropEvent, DropKind, ACCEPT, REFUSE};
use shell_win::media::Artwork;
use shell_win::notifications::Toast;
use shell_win::{drag, icons};
use std::path::PathBuf;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateEllipticRgn, GetMonitorInfoW, MonitorFromPoint, SetWindowRgn, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP,
    WM_TIMER,
};
use windows::UI::Composition::{ContainerVisual, SpriteVisual};

/// From the drag hook (`wparam`: `drag::DRAG_START` or `drag::DRAG_END`).
pub const WM_RADIAL_DRAG: u32 = WM_APP + 50;
/// From the OLE drop target (`wparam`: [`DropKind`], `lparam`: `*const DropEvent`).
pub const WM_RADIAL_DROP: u32 = WM_APP + 51;
/// A conversion finished (`lparam`: `Box<Outcome>`).
pub const WM_RADIAL_DONE: u32 = WM_APP + 52;

/// How long the invisible ring waits for OLE to report dragged files.
const TIMER_ARM: usize = 50;
const ARM_MS: u32 = 450;
/// After the button is released, how long to wait for OLE's drop call,
/// which can arrive after the hook's release notice.
const TIMER_END: usize = 51;
const END_MS: u32 = 500;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const MAX_SLOTS: usize = 6;
/// Hub radius as a share of the ring's outer radius.
const HUB: f32 = 0.34;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Hidden,
    /// Shown but invisible, waiting to learn what is dragged.
    Armed,
    Open,
}

struct Slot {
    label: SpriteVisual,
}

pub struct Radial {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    cfg: ConverterConfig,
    lang: Lang,
    fade: ContainerVisual,
    content: ContainerVisual,
    glass: Glass,
    hub: Rounded,
    /// The slices, drawn as one picture; redrawn when the targets, the
    /// hovered slice or the size change.
    ring_sprite: SpriteVisual,
    ring_key: (usize, Option<usize>, u32),
    hub_icon: SpriteVisual,
    hub_text: SpriteVisual,
    slots: Vec<Slot>,
    state: State,
    paths: Vec<PathBuf>,
    targets: Vec<Target>,
    hover: Option<usize>,
    /// Window side and ring radius in physical pixels.
    side: f32,
    radius: f32,
    scale: f32,
    /// Top-left of the window on screen.
    origin: (i32, i32),
    notices: Vec<Toast>,
    /// Notices to take back from the island (a finished "Converting").
    retracted: Vec<u32>,
    /// The "Converting" notice of each running job, oldest first.
    pending: std::collections::VecDeque<Option<u32>>,
    next_notice: u32,
}

impl Radial {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: ConverterConfig, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let fade = c.CreateContainerVisual()?;
        fade.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        fade.SetOpacity(0.0)?;
        fade.SetImplicitAnimations(&anim::implicit_scalar(c, anim::OPEN_MS, &["Opacity"])?)?;
        win.root.Children()?.InsertAtTop(&fade)?;
        let content = c.CreateContainerVisual()?;
        content.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        content.SetImplicitAnimations(&anim::implicit(c, anim::OPEN_MS, &["Scale"], &[])?)?;
        fade.Children()?.InsertAtTop(&content)?;

        let style = GlassStyle { corner_radius: 100.0, tint: argb(175, 18, 20, 25), edge_light: 0.35 };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        content.Children()?.InsertAtTop(&glass.visual)?;
        let layer = c.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        content.Children()?.InsertAtTop(&layer)?;
        let sprite = || -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            layer.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        // Below the labels and the hub.
        let ring_sprite = sprite()?;
        let mut slots = Vec::new();
        for _ in 0..MAX_SLOTS {
            slots.push(Slot { label: sprite()? });
        }
        let hub = Rounded::filled_ink(c, &layer, 26)?;
        let (hub_icon, hub_text) = (sprite()?, sprite()?);

        dragdrop::register(hwnd, WM_RADIAL_DROP)?;
        if cfg.enabled {
            drag::start(hwnd, WM_RADIAL_DRAG);
        }
        Ok(Self {
            hwnd,
            comp,
            _win: win,
            cfg,
            lang,
            fade,
            content,
            glass,
            hub,
            ring_sprite,
            ring_key: (0, None, 0),
            hub_icon,
            hub_text,
            slots,
            state: State::Hidden,
            paths: Vec::new(),
            targets: Vec::new(),
            hover: None,
            side: 0.0,
            radius: 0.0,
            scale: 1.0,
            origin: (0, 0),
            notices: Vec::new(),
            retracted: Vec::new(),
            pending: std::collections::VecDeque::new(),
            next_notice: u32::MAX,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn apply_config(&mut self, cfg: ConverterConfig, lang: Lang) {
        if cfg.enabled && !self.cfg.enabled {
            drag::start(self.hwnd, WM_RADIAL_DRAG);
        } else if !cfg.enabled && self.cfg.enabled {
            drag::stop();
            self.hide();
        }
        self.cfg = cfg;
        self.lang = lang;
    }

    pub fn shutdown(&mut self) {
        self.hide();
        drag::stop();
        dragdrop::revoke(self.hwnd);
    }

    /// Notices for the island (conversion started, finished, failed).
    pub fn take_notices(&mut self) -> Vec<Toast> {
        std::mem::take(&mut self.notices)
    }

    /// Notices to remove from the island because they are out of date.
    pub fn take_retracted(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.retracted)
    }

    fn files(&self, n: usize) -> String {
        format!("{n} {}", tr(self.lang, if n == 1 { Text::File } else { Text::Files }))
    }

    // ------------------------------------------------------------ show/hide

    /// Places the invisible ring under the pointer and waits for OLE to say
    /// what is being dragged.
    fn arm(&mut self, x: i32, y: i32) {
        if self.state != State::Hidden || !self.cfg.enabled {
            return;
        }
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        self.scale = dx as f32 / 96.0;
        self.radius = (self.cfg.radius * self.scale).round();
        self.side = 2.0 * self.radius + 2.0;
        let side = self.side as i32;
        // Keep the whole ring on the monitor.
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
        }
        let m = info.rcMonitor;
        let left = (x - side / 2).clamp(m.left, (m.right - side).max(m.left));
        let top = (y - side / 2).clamp(m.top, (m.bottom - side).max(m.top));
        self.origin = (left, top);
        let _ = self.fade.SetOpacity(0.0);
        let _ = self.content.SetScale(Vector3 { x: 0.85, y: 0.85, z: 1.0 });
        unsafe {
            let rgn = CreateEllipticRgn(0, 0, side + 1, side + 1);
            SetWindowRgn(self.hwnd, Some(rgn), false);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), left, top, side, side, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(Some(self.hwnd), TIMER_ARM, ARM_MS, None);
        }
        self.state = State::Armed;
    }

    fn open(&mut self) {
        // Drawn again each time, so a new accent color shows.
        self.ring_key = (0, None, 0);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ARM);
        }
        self.state = State::Open;
        self.hover = None;
        if let Err(e) = self.render() {
            log::warn!("radial: {e}");
        }
        let half = self.side / 2.0;
        let _ = self.content.SetCenterPoint(Vector3 { x: half, y: half, z: 0.0 });
        let _ = self.content.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 });
        let _ = self.fade.SetOpacity(1.0);
    }

    pub fn hide(&mut self) {
        if self.state == State::Hidden {
            return;
        }
        self.state = State::Hidden;
        self.hover = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ARM);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        let _ = self.fade.SetOpacity(0.0);
    }

    // ---------------------------------------------------------------- input

    fn ring(&self) -> Ring {
        Ring { count: self.targets.len(), inner: self.radius * HUB, outer: self.radius }
    }

    fn sector_at(&self, x: i32, y: i32) -> Option<usize> {
        let half = self.side / 2.0;
        let dx = (x - self.origin.0) as f32 - half;
        let dy = (y - self.origin.1) as f32 - half;
        self.ring().sector_at(dx, dy)
    }

    fn on_drop_event(&mut self, kind: DropKind, event: &DropEvent) -> isize {
        match kind {
            DropKind::Enter => {
                if self.state == State::Hidden {
                    return REFUSE;
                }
                self.targets = targets_for(&event.paths);
                self.targets.truncate(MAX_SLOTS);
                if self.targets.is_empty() {
                    // Not convertible: get out of the way of the drag.
                    self.hide();
                    return REFUSE;
                }
                self.paths = event.paths.clone();
                self.open();
                self.track(event.x, event.y)
            }
            DropKind::Over if self.state == State::Open => self.track(event.x, event.y),
            DropKind::Over => REFUSE,
            DropKind::Leave => {
                // Left the ring: the drag continues to other windows.
                self.hide();
                REFUSE
            }
            DropKind::Drop => {
                let chosen = (self.state == State::Open).then(|| self.sector_at(event.x, event.y)).flatten();
                self.hide();
                match chosen.and_then(|i| self.targets.get(i).copied()) {
                    Some(target) => {
                        self.start(target);
                        ACCEPT
                    }
                    None => REFUSE,
                }
            }
        }
    }

    fn track(&mut self, x: i32, y: i32) -> isize {
        let hover = self.sector_at(x, y);
        if hover != self.hover {
            self.hover = hover;
            if let Err(e) = self.render() {
                log::warn!("radial: {e}");
            }
        }
        if hover.is_some() {
            ACCEPT
        } else {
            REFUSE
        }
    }

    fn start(&mut self, target: Target) {
        let paths = std::mem::take(&mut self.paths);
        log::info!("converting {} file(s) to {}", paths.len(), target.label());
        // Audio and video can take a while: say that it started.
        let mut pending = None;
        if target.category() != Category::Image || paths.len() > 3 {
            let body = format!("{} → {}", self.files(paths.len()), target.label());
            let icon = paths.first().map(|p| p.to_string_lossy().into_owned());
            pending = Some(self.notice(format!("{}…", tr(self.lang, Text::Converting)), body, icon.as_deref(), None));
        }
        self.pending.push_back(pending);
        convert::spawn(self.hwnd, WM_RADIAL_DONE, paths, target, self.cfg.jpeg_quality);
    }

    fn on_done(&mut self, outcome: Outcome) {
        // Jobs finish in the order they started more often than not; close
        // the oldest "Converting" notice.
        if let Some(Some(id)) = self.pending.pop_front() {
            self.retracted.push(id);
        }
        let label = outcome.target.map(|t| t.label()).unwrap_or_default();
        if let Some(first) = outcome.outputs.first() {
            let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let body = if outcome.outputs.len() == 1 {
                name
            } else {
                format!("{} · {name}", self.files(outcome.outputs.len()))
            };
            let title = format!("{} → {label}", tr(self.lang, Text::Converted));
            let path = first.to_string_lossy().into_owned();
            self.notice(title, body, Some(&path), Some(path.clone()));
        }
        if let Some((path, reason)) = outcome.failed.first() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let extra = outcome.failed.len().saturating_sub(1);
            let body = if extra > 0 { format!("{name} (+{extra}) · {reason}") } else { format!("{name} · {reason}") };
            let icon = path.to_string_lossy().into_owned();
            self.notice(format!("{} → {label}", tr(self.lang, Text::ConvertFailed)), body, Some(&icon), None);
        }
    }

    /// Queues a notice with the icon of `icon_of`; returns its id.
    fn notice(&mut self, title: String, body: String, icon_of: Option<&str>, reveal: Option<String>) -> u32 {
        let icon = icon_of.and_then(icons::for_path).filter(|p| p.width == p.height).map(|p| Artwork {
            size: p.width,
            height: p.height,
            bgra: p.bgra,
            key: 0,
        });
        self.next_notice = self.next_notice.wrapping_sub(1);
        self.notices.push(Toast {
            id: self.next_notice,
            app_name: tr(self.lang, Text::Converter).to_string(),
            app_id: String::new(),
            title,
            body,
            icon,
            reveal,
            created: 0,
        });
        self.next_notice
    }

    // -------------------------------------------------------------- render

    fn text(&self, sprite: &SpriteVisual, text: &str, font: &'static str, size: f32, alpha: u8) -> Result<(f32, f32)> {
        let img = self.comp.graphics.text(
            text,
            &TextStyle {
                font,
                size: size * self.scale,
                weight: if font == TEXT_FONT { Weight::SemiBold } else { Weight::Regular },
                color: crate::theme::ink(alpha),
                max_width: self.radius,
            },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn render(&mut self) -> Result<()> {
        let s = self.scale;
        let half = self.side / 2.0;
        let r = self.radius;
        self.glass.set_bounds(half - r, half - r, 2.0 * r, 2.0 * r)?;
        self.glass.set_corner_radius(r)?;

        let ring = self.ring();
        let n = self.targets.len();
        let band = ring.outer - ring.inner;
        // The slices: rounded arcs with a gap between them; the hovered one
        // lights up whole.
        let key = (n, self.hover, self.side as u32);
        if key != self.ring_key {
            self.ring_key = key;
            let fills: Vec<_> = (0..n)
                .map(|i| if self.hover == Some(i) { crate::theme::accent(235) } else { crate::theme::ink(24) })
                .collect();
            let side = self.side.ceil() as u32;
            let radii = (ring.inner + 2.0 * s, ring.outer - 5.0 * s);
            let brush = self.comp.graphics.ring(side, radii, 5.0 * s, (band / 6.0).min(10.0 * s), &fills)?;
            self.ring_sprite.SetBrush(&brush)?;
            self.ring_sprite.SetSize(Vector2 { x: side as f32, y: side as f32 })?;
            self.ring_sprite.SetOffset(Vector3 { x: 0.0, y: 0.0, z: 0.0 })?;
        }
        for (i, slot) in self.slots.iter().enumerate() {
            let visible = i < n;
            slot.label.SetIsVisible(visible)?;
            if !visible {
                continue;
            }
            let (cx, cy) = ring.center_of(i);
            let (x, y) = (half + cx, half + cy);
            let _on = crate::theme::over_accent(self.hover == Some(i));
            let (lw, lh) = self.text(&slot.label, self.targets[i].label(), TEXT_FONT, 13.0, 245)?;
            slot.label.SetOffset(Vector3 { x: (x - lw / 2.0).round(), y: (y - lh / 2.0).round(), z: 0.0 })?;
        }

        // Hub: what is being converted.
        let hub = ring.inner - 6.0 * s;
        self.hub.set_rect(half - hub, half - hub, 2.0 * hub, 2.0 * hub, hub)?;
        let glyph = match self.paths.first().and_then(|p| category_of(p)) {
            Some(Category::Audio) => '\u{E8D6}',
            Some(Category::Video) => '\u{E714}',
            _ => '\u{E91B}',
        };
        let (gw, gh) = self.text(&self.hub_icon, &glyph.to_string(), ICON_FONT, 20.0, 235)?;
        let count = if self.paths.len() == 1 {
            self.paths[0].extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default()
        } else {
            self.files(self.paths.len())
        };
        let (tw, th) = self.text(&self.hub_text, &count, TEXT_FONT, 10.5, 170)?;
        let top = half - (gh + th + 2.0 * s) / 2.0;
        self.hub_icon.SetOffset(Vector3 { x: (half - gw / 2.0).round(), y: top.round(), z: 0.0 })?;
        self.hub_text.SetOffset(Vector3 { x: (half - tw / 2.0).round(), y: (top + gh + 2.0 * s).round(), z: 0.0 })?;
        Ok(())
    }

    // ------------------------------------------------------------- plumbing

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_RADIAL_DRAG => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                if wparam.0 == drag::DRAG_START {
                    self.arm(x, y);
                } else if self.state == State::Open {
                    // The drop call may still be on its way.
                    unsafe {
                        SetTimer(Some(self.hwnd), TIMER_END, END_MS, None);
                    }
                } else {
                    self.hide();
                }
            }
            WM_RADIAL_DROP => {
                let Some(kind) = DropKind::from_wparam(wparam) else { return Some(LRESULT(REFUSE)) };
                // SAFETY: sent synchronously by the drop target with a
                // pointer to a live event.
                let event = unsafe { &*(lparam.0 as *const DropEvent) };
                return Some(LRESULT(self.on_drop_event(kind, event)));
            }
            WM_RADIAL_DONE => {
                // SAFETY: posted by `convert::spawn` with a leaked box.
                let outcome = *unsafe { Box::from_raw(lparam.0 as *mut Outcome) };
                self.on_done(outcome);
            }
            WM_TIMER if wparam.0 == TIMER_END => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_END);
                }
                self.hide();
            }
            WM_TIMER if wparam.0 == TIMER_ARM => {
                // Nothing convertible showed up: not a file drag.
                if self.state == State::Armed {
                    self.hide();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
