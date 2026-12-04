//! Top bar: the widgets button and system stats on the left, the dynamic island in the center (its
//! own window), date and time, quick settings and notifications on the right.

use crate::dock::Dock;
use lunar_core::config::{self, TopBarConfig};
use shell_win::appbar::{AppBar, Edge};
use shell_win::sysinfo::{self, CpuMeter};
use shell_win::{keyboard, launch};
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP,
    WM_LBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::SpriteVisual;

/// AppBar notifications for the top bar.
pub const WM_TOPBAR_APPBAR: u32 = WM_APP + 3;

const TIMER_CLOCK: usize = 10;
const TIMER_STATS: usize = 11;
const STATS_INTERVAL_MS: u32 = 2000;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_WIFI: char = '\u{E701}';
const GLYPH_VOLUME: char = '\u{E767}';
const GLYPH_BELL: char = '\u{EA8F}';
const GLYPH_WIDGETS: char = '\u{F0E2}';
const GLYPH_TIMER: char = '\u{E916}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Widgets,
    Pomodoro,
    Stats,
    Clock,
    QuickSettings,
    Notifications,
}

pub struct TopBar {
    hwnd: HWND,
    comp: Rc<Composition>,
    _win: WindowRoot,
    cfg: TopBarConfig,
    glass: Glass,
    stats: SpriteVisual,
    clock: SpriteVisual,
    quick: SpriteVisual,
    bell: SpriteVisual,
    widgets: SpriteVisual,
    pomodoro: SpriteVisual,
    pomodoro_icon: SpriteVisual,
    pomodoro_label: Option<String>,
    show_widgets: bool,
    appbar: Option<AppBar>,
    width: f32,
    height: f32,
    scale: f32,
    cpu: CpuMeter,
    cpu_pct: u32,
    zones: Vec<(f32, f32, Zone)>,
    hidden: bool,
    controls_requested: bool,
    widgets_requested: bool,
}

impl TopBar {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: TopBarConfig) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let glass = Glass::new(c, &Self::style(&cfg), &c.CreateImplicitAnimationCollection()?)?;
        let children = win.root.Children()?;
        children.InsertAtTop(&glass.visual)?;
        let sprite = || -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            children.InsertAtTop(&v)?;
            Ok(v)
        };
        let (stats, clock, quick, bell) = (sprite()?, sprite()?, sprite()?, sprite()?);
        let (widgets, pomodoro, pomodoro_icon) = (sprite()?, sprite()?, sprite()?);
        let mut bar = Self {
            hwnd,
            comp: comp.clone(),
            _win: win,
            cfg,
            glass,
            stats,
            clock,
            quick,
            bell,
            widgets,
            pomodoro,
            pomodoro_icon,
            pomodoro_label: None,
            show_widgets: false,
            appbar: None,
            width: 0.0,
            height: 0.0,
            scale: 1.0,
            cpu: CpuMeter::default(),
            cpu_pct: 0,
            zones: Vec::new(),
            hidden: false,
            controls_requested: false,
            widgets_requested: false,
        };
        bar.cpu.sample();
        bar.layout_window();
        bar.render();
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        bar.schedule_clock();
        bar.schedule_stats();
        Ok(bar)
    }

    fn style(cfg: &TopBarConfig) -> GlassStyle {
        let (_, r, g, b) = config::parse_color(&cfg.tint);
        GlassStyle {
            corner_radius: 0.0,
            tint: argb((cfg.tint_opacity * 255.0) as u8, r, g, b),
            edge_light: cfg.edge_light,
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn layout_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let mon = Dock::monitor_rect();
        let h = (self.cfg.height * self.scale).round() as i32;
        let w = mon.right - mon.left;
        if self.cfg.reserve_space {
            let bar = self.appbar.get_or_insert_with(|| AppBar::register(self.hwnd, WM_TOPBAR_APPBAR));
            bar.reserve(Edge::Top, mon, h);
        } else if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
        self.width = w as f32;
        self.height = h as f32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), mon.left, mon.top, w, h, SWP_NOACTIVATE);
        }
    }

    fn put_text(
        &self,
        sprite: &SpriteVisual,
        text: &str,
        font: &str,
        size: f32,
        weight: Weight,
        alpha: u8,
    ) -> Result<(f32, f32)> {
        let s = self.scale;
        let img = self.comp.graphics.text(
            text,
            &TextStyle { font, size: size * s, weight, color: argb(alpha, 255, 255, 255), max_width: self.width / 3.0 },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn place(&self, sprite: &SpriteVisual, x: f32, h: f32) -> Result<()> {
        sprite.SetOffset(Vector3 { x: x.round(), y: ((self.height - h) / 2.0).round(), z: 0.0 })
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("top bar render: {e}");
        }
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let pad = 14.0 * s;
        self.zones.clear();
        self.glass.set_bounds(0.0, 0.0, self.width, self.height)?;

        // Left: widgets button, the running pomodoro, then CPU and memory.
        let mut x = pad;
        self.widgets.SetOpacity(if self.show_widgets { 1.0 } else { 0.0 })?;
        if self.show_widgets {
            let (ww, wh) =
                self.put_text(&self.widgets, &GLYPH_WIDGETS.to_string(), ICON_FONT, 13.0, Weight::Regular, 230)?;
            self.place(&self.widgets, x, wh)?;
            self.zones.push((0.0, x + ww + 8.0 * s, Zone::Widgets));
            x += ww + 18.0 * s;
        }
        match self.pomodoro_label.clone() {
            Some(label) => {
                let start = x;
                let icon = GLYPH_TIMER.to_string();
                let (iw, ih) = self.put_text(&self.pomodoro_icon, &icon, ICON_FONT, 12.0, Weight::Regular, 235)?;
                self.place(&self.pomodoro_icon, x, ih)?;
                x += iw + 6.0 * s;
                let (pw, ph) = self.put_text(&self.pomodoro, &label, TEXT_FONT, 12.0, Weight::SemiBold, 235)?;
                self.place(&self.pomodoro, x, ph)?;
                self.pomodoro.SetOpacity(1.0)?;
                self.pomodoro_icon.SetOpacity(1.0)?;
                self.zones.push((start - 6.0 * s, x + pw + 8.0 * s, Zone::Pomodoro));
                x += pw + 22.0 * s;
            }
            None => {
                self.pomodoro.SetOpacity(0.0)?;
                self.pomodoro_icon.SetOpacity(0.0)?;
            }
        }
        let mut parts = Vec::new();
        if self.cfg.show_cpu {
            parts.push(format!("CPU {}%", self.cpu_pct));
        }
        if self.cfg.show_ram {
            parts.push(format!("RAM {}%", sysinfo::memory_load()));
        }
        if parts.is_empty() {
            self.stats.SetOpacity(0.0)?;
        } else {
            let (w, h) = self.put_text(&self.stats, &parts.join("    "), TEXT_FONT, 12.0, Weight::Regular, 215)?;
            self.place(&self.stats, x, h)?;
            self.stats.SetOpacity(1.0)?;
            self.zones.push((x, x + w, Zone::Stats));
        }

        // Right, from the edge inwards: notifications bell, Quick Settings
        // (Wi-Fi and volume), then date and time. The center is left free for
        // the dynamic island.
        let (bw, bh) = self.put_text(&self.bell, &GLYPH_BELL.to_string(), ICON_FONT, 13.0, Weight::Regular, 230)?;
        let bx = self.width - pad - bw;
        self.place(&self.bell, bx, bh)?;
        self.zones.push((bx - 6.0 * s, self.width, Zone::Notifications));

        let quick = format!("{GLYPH_WIFI}   {GLYPH_VOLUME}");
        let (qw, qh) = self.put_text(&self.quick, &quick, ICON_FONT, 13.0, Weight::Regular, 230)?;
        let qx = bx - 18.0 * s - qw;
        self.place(&self.quick, qx, qh)?;
        self.zones.push((qx - 6.0 * s, bx - 6.0 * s, Zone::QuickSettings));

        let clock = format!("{}   {}", sysinfo::date_text(), sysinfo::time_text(self.cfg.show_seconds));
        let (cw, ch) = self.put_text(&self.clock, &clock, TEXT_FONT, 12.5, Weight::SemiBold, 240)?;
        let cx = qx - 20.0 * s - cw;
        self.place(&self.clock, cx, ch)?;
        self.zones.push((cx - 6.0 * s, qx - 6.0 * s, Zone::Clock));
        Ok(())
    }

    fn schedule_clock(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_CLOCK, sysinfo::ms_until_next(self.cfg.show_seconds) + 15, None);
        }
    }

    fn schedule_stats(&self) {
        unsafe {
            if self.cfg.show_cpu || self.cfg.show_ram {
                SetTimer(Some(self.hwnd), TIMER_STATS, STATS_INTERVAL_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
            }
        }
    }

    fn on_click(&mut self, x: f32) {
        let Some(&(_, _, zone)) = self.zones.iter().find(|(a, b, _)| x >= *a && x <= *b) else { return };
        match zone {
            Zone::Stats => {
                launch::open("taskmgr.exe", None);
            }
            Zone::Clock | Zone::Notifications => keyboard::send_win_combo(b'N' as u16),
            Zone::QuickSettings => self.controls_requested = true,
            Zone::Widgets | Zone::Pomodoro => self.widgets_requested = true,
        }
    }

    /// True once after the Wi-Fi and volume icons were clicked: the host
    /// then opens or closes the control center.
    pub fn take_controls_request(&mut self) -> bool {
        std::mem::take(&mut self.controls_requested)
    }

    /// True once after the widgets button (or the pomodoro) was clicked.
    pub fn take_widgets_request(&mut self) -> bool {
        std::mem::take(&mut self.widgets_requested)
    }

    /// Shows or hides the widgets button.
    pub fn set_widgets_button(&mut self, show: bool) {
        if show != self.show_widgets {
            self.show_widgets = show;
            self.render();
        }
    }

    /// Text of the running pomodoro, or `None` to hide it.
    pub fn set_pomodoro(&mut self, label: Option<String>) {
        if label != self.pomodoro_label {
            self.pomodoro_label = label;
            if !self.hidden {
                self.render();
            }
        }
    }

    /// Hides the bar while a full-screen app is in front.
    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        unsafe {
            let _ = ShowWindow(self.hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        if !hidden {
            self.render();
        }
    }

    pub fn apply_config(&mut self, cfg: TopBarConfig) {
        self.cfg = cfg;
        match Glass::new(
            &self.comp.compositor,
            &Self::style(&self.cfg),
            &match self.comp.compositor.CreateImplicitAnimationCollection() {
                Ok(c) => c,
                Err(e) => return log::error!("top bar: {e}"),
            },
        ) {
            Ok(glass) => {
                if let Ok(children) = self._win.root.Children() {
                    let _ = children.Remove(&self.glass.visual);
                    let _ = children.InsertAtBottom(&glass.visual);
                }
                self.glass = glass;
            }
            Err(e) => log::error!("top bar glass: {e}"),
        }
        self.layout_window();
        self.render();
        self.schedule_clock();
        self.schedule_stats();
    }

    pub fn on_display_change(&mut self) {
        self.layout_window();
        self.render();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER if wparam.0 == TIMER_CLOCK => {
                self.schedule_clock();
                if !self.hidden {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_STATS => {
                self.cpu_pct = self.cpu.sample();
                if !self.hidden {
                    self.render();
                }
            }
            WM_LBUTTONUP => self.on_click((lparam.0 & 0xFFFF) as u16 as i16 as f32),
            WM_TOPBAR_APPBAR if wparam.0 as u32 == 1 => self.on_display_change(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
        }
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
    }
}
