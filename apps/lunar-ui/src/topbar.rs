//! Top bar: the dynamic island in the center (its own window) and two lists of items, left and
//! right, that the user arranges with `[topbar] left` and `right` (by default the widgets button,
//! the pomodoro and system stats on the left; tray, date and time, quick settings and
//! notifications on the right).

use crate::dock::Dock;
use lunar_core::config::{self, BarItem, TopBarConfig};
use lunar_core::tray::{self, Tray};
use shell_win::appbar::{AppBar, Edge};
use shell_win::sysinfo::{self, CpuMeter};
use shell_win::tray as tray_host;
use shell_win::{icons, launch};
use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetWindowThreadProcessId, IsWindowVisible, KillTimer, PostMessageW,
    SetTimer, SetWindowPos, ShowWindow, HICON, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP,
    WM_LBUTTONUP, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{CompositionSurfaceBrush, SpriteVisual};

/// AppBar notifications for the top bar.
pub const WM_TOPBAR_APPBAR: u32 = WM_APP + 3;

const TIMER_CLOCK: usize = 10;
const TIMER_STATS: usize = 11;
/// Reads the tray again shortly after apps changed it.
const TIMER_TRAY: usize = 12;
/// Checks that maximized windows still start below the bar.
const TIMER_RESERVE: usize = 13;
const RESERVE_CHECK_MS: u32 = 3000;
const TRAY_SETTLE_MS: u32 = 250;
const STATS_INTERVAL_MS: u32 = 2000;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_WIFI: char = '\u{E701}';
const GLYPH_ETHERNET: char = '\u{E839}';
const GLYPH_GLOBE: char = '\u{E774}';
const GLYPH_WARNING: char = '\u{E7BA}';
/// Wi-Fi signal, by bars (none and one bar share the faintest glyph).
const GLYPH_SIGNAL: [char; 5] = ['\u{E872}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
const GLYPH_VOLUME: char = '\u{E767}';
const GLYPH_BELL: char = '\u{EA8F}';
const GLYPH_QUIET: char = '\u{E708}';
const GLYPH_WIDGETS: char = '\u{F0E2}';
const GLYPH_TIMER: char = '\u{E916}';
const GLYPH_BRIGHTNESS: char = '\u{E706}';
/// The brightness is read again this often (in stats ticks) while the bar
/// shows it: WMI and DDC/CI are slow, so not every tick.
const BRIGHTNESS_EVERY: u32 = 15;

/// Tray icon changes, posted by `shell_win::tray`.
pub const WM_TOPBAR_TRAY: u32 = WM_APP + 13;
/// Tray icons are drawn at this size (logical pixels).
const TRAY_ICON: f32 = 16.0;
/// Space between the center items and the island beside them (logical pixels).
const ISLAND_GAP: f32 = 12.0;
/// Space between tray icons (logical pixels).
const TRAY_GAP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Tray(usize),
    Widgets,
    Pomodoro,
    Stats,
    Disk,
    Brightness,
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
    disk: SpriteVisual,
    brightness_icon: SpriteVisual,
    brightness_text: SpriteVisual,
    brightness: Option<u32>,
    /// The connection in use, for the network icon.
    link: shell_win::controls::Link,
    /// Scroll steps over the brightness, for the host to apply.
    brightness_steps: i32,
    /// Ticks until the brightness is read again; 0 asks now.
    brightness_due: u32,
    clock: SpriteVisual,
    quick: SpriteVisual,
    bell: SpriteVisual,
    /// Unread notifications, beside the bell.
    bell_count: SpriteVisual,
    unread: u32,
    /// Do Not Disturb is on: the bell becomes a moon.
    quiet: bool,
    widgets: SpriteVisual,
    pomodoro: SpriteVisual,
    pomodoro_icon: SpriteVisual,
    pomodoro_label: Option<String>,
    show_widgets: bool,
    appbar: Option<AppBar>,
    /// Checks in a row that found the bar's space lost.
    reserve_lost: u32,
    /// The first check that found the space reserved was logged.
    reserve_told: bool,
    width: f32,
    height: f32,
    scale: f32,
    cpu: CpuMeter,
    cpu_pct: u32,
    zones: Vec<(f32, f32, Zone)>,
    hidden: bool,
    controls_requested: bool,
    notifications_requested: bool,
    widgets_requested: bool,
    tray: Tray,
    /// Width in pixels of the island while it shows what is playing.
    island_width: Option<f32>,
    tray_sprites: Vec<SpriteVisual>,
    /// Icon images by 32-bit icon handle; `None` when it could not be read.
    tray_images: HashMap<u32, Option<CompositionSurfaceBrush>>,
    /// Lunar's copy of each Explorer icon handle in use.
    tray_copies: HashMap<u32, u32>,
    /// `NOTIFYICON_VERSION` each icon asked for, by window and id.
    tray_versions: HashMap<(u32, u32), u32>,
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
        let bell_count = sprite()?;
        let (widgets, pomodoro, pomodoro_icon, disk) = (sprite()?, sprite()?, sprite()?, sprite()?);
        let (brightness_icon, brightness_text) = (sprite()?, sprite()?);
        let mut bar = Self {
            hwnd,
            comp: comp.clone(),
            _win: win,
            cfg,
            glass,
            stats,
            disk,
            brightness_icon,
            brightness_text,
            brightness: None,
            link: Default::default(),
            brightness_steps: 0,
            brightness_due: 0,
            clock,
            quick,
            bell,
            bell_count,
            unread: 0,
            quiet: false,
            widgets,
            pomodoro,
            pomodoro_icon,
            pomodoro_label: None,
            show_widgets: false,
            appbar: None,
            reserve_lost: 0,
            reserve_told: false,
            width: 0.0,
            height: 0.0,
            scale: 1.0,
            cpu: CpuMeter::default(),
            cpu_pct: 0,
            zones: Vec::new(),
            hidden: false,
            controls_requested: false,
            notifications_requested: false,
            widgets_requested: false,
            tray: Tray::default(),
            island_width: None,
            tray_sprites: Vec::new(),
            tray_images: HashMap::new(),
            tray_copies: HashMap::new(),
            tray_versions: HashMap::new(),
        };
        bar.sync_tray_host();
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
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_RESERVE, RESERVE_CHECK_MS, None);
            }
        } else {
            if let Some(mut bar) = self.appbar.take() {
                bar.remove();
            }
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_RESERVE);
            }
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
            &TextStyle { font, size: size * s, weight, color: crate::theme::ink(alpha), max_width: self.width / 3.0 },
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
        let gap = 18.0 * s;
        self.zones.clear();
        self.glass.set_bounds(0.0, 0.0, self.width, self.height)?;
        for sprite in [&self.widgets, &self.pomodoro, &self.pomodoro_icon, &self.stats, &self.disk].into_iter().chain([
            &self.clock,
            &self.quick,
            &self.bell,
            &self.bell_count,
        ]) {
            sprite.SetOpacity(0.0)?;
        }
        for sprite in &self.tray_sprites {
            sprite.SetIsVisible(false)?;
        }

        // The left list runs from the left edge inwards; the right list ends
        // at the right edge. The center is left free for the dynamic island.
        let mut x = pad;
        for item in self.cfg.left.clone() {
            if let Some(w) = self.prepare(item)? {
                let edge = x == pad;
                self.put_item(item, x, w, edge.then_some(0.0), None)?;
                x += w + gap;
            }
        }
        // The center group sits in the middle, or right beside the island
        // while it shows what is playing, so the two read as one.
        let mut sizes = Vec::new();
        for item in self.cfg.center.clone() {
            if let Some(w) = self.prepare(item)? {
                sizes.push((item, w));
            }
        }
        if !sizes.is_empty() {
            let total = sizes.iter().map(|(_, w)| w).sum::<f32>() + gap * (sizes.len() - 1) as f32;
            let mut cx = match self.island_width {
                Some(iw) => (self.width - iw) / 2.0 - ISLAND_GAP * s - total,
                None => (self.width - total) / 2.0,
            };
            for (item, w) in sizes {
                self.put_item(item, cx, w, None, None)?;
                cx += w + gap;
            }
        }
        let mut right = self.width - pad;
        for item in self.cfg.right.clone().into_iter().rev() {
            if let Some(w) = self.prepare(item)? {
                let edge = right == self.width - pad;
                self.put_item(item, right - w, w, None, edge.then_some(self.width))?;
                right -= w + gap;
            }
        }
        Ok(())
    }

    /// Draws `item`'s content and returns its width, or `None` when it has
    /// nothing to show right now.
    fn prepare(&mut self, item: BarItem) -> Result<Option<f32>> {
        let s = self.scale;
        Ok(match item {
            BarItem::Widgets if self.show_widgets => {
                let glyph = GLYPH_WIDGETS.to_string();
                Some(self.put_text(&self.widgets, &glyph, ICON_FONT, 13.0, Weight::Regular, 230)?.0)
            }
            BarItem::Pomodoro => match self.pomodoro_label.clone() {
                Some(label) => {
                    let icon = GLYPH_TIMER.to_string();
                    let (iw, _) = self.put_text(&self.pomodoro_icon, &icon, ICON_FONT, 12.0, Weight::Regular, 235)?;
                    let (pw, _) = self.put_text(&self.pomodoro, &label, TEXT_FONT, 12.0, Weight::SemiBold, 235)?;
                    Some(iw + 6.0 * s + pw)
                }
                None => None,
            },
            BarItem::Stats => {
                let mut parts = Vec::new();
                if self.cfg.show_cpu {
                    parts.push(format!("CPU {}%", self.cpu_pct));
                }
                if self.cfg.show_ram {
                    parts.push(format!("RAM {}%", sysinfo::memory_load()));
                }
                if parts.is_empty() {
                    None
                } else {
                    Some(self.put_text(&self.stats, &parts.join("    "), TEXT_FONT, 12.0, Weight::Regular, 215)?.0)
                }
            }
            BarItem::Disk => {
                let text = format!("{} {}%", sysinfo::system_drive(), sysinfo::disk_load());
                Some(self.put_text(&self.disk, &text, TEXT_FONT, 12.0, Weight::Regular, 215)?.0)
            }
            BarItem::Brightness => match self.brightness {
                Some(pct) => {
                    let icon = GLYPH_BRIGHTNESS.to_string();
                    let (iw, _) = self.put_text(&self.brightness_icon, &icon, ICON_FONT, 12.5, Weight::Regular, 225)?;
                    let text = format!("{pct}%");
                    let (tw, _) = self.put_text(&self.brightness_text, &text, TEXT_FONT, 12.0, Weight::Regular, 215)?;
                    Some(iw + 5.0 * s + tw)
                }
                None => None,
            },
            BarItem::Tray => {
                let count = self.tray_icons().len();
                let (size, gap) = ((TRAY_ICON * s).round(), TRAY_GAP * s);
                (count > 0).then_some(count as f32 * (size + gap) - gap)
            }
            BarItem::Clock => {
                let time = sysinfo::time_picture(self.cfg.time_picture());
                let clock = match self.cfg.date_picture() {
                    Some(date) => format!("{}   {time}", sysinfo::date_picture(&date)),
                    None => time,
                };
                Some(self.put_text(&self.clock, &clock, TEXT_FONT, 12.5, Weight::SemiBold, 240)?.0)
            }
            BarItem::Quick => {
                let quick = format!("{}   {GLYPH_VOLUME}", network_glyphs(&self.link));
                Some(self.put_text(&self.quick, &quick, ICON_FONT, 13.0, Weight::Regular, 230)?.0)
            }
            BarItem::Notifications => {
                let glyph = if self.quiet { GLYPH_QUIET } else { GLYPH_BELL };
                let (bw, _) = self.put_text(&self.bell, &glyph.to_string(), ICON_FONT, 13.0, Weight::Regular, 230)?;
                if self.unread == 0 {
                    Some(bw)
                } else {
                    let count = if self.unread > 9 { "9+".to_string() } else { self.unread.to_string() };
                    let (cw, _) = self.put_text(&self.bell_count, &count, TEXT_FONT, 11.5, Weight::SemiBold, 235)?;
                    Some(bw + 4.0 * s + cw)
                }
            }
            BarItem::Widgets => None,
        })
    }

    /// Places a prepared item at `x` and adds its click zone, stretched to
    /// the screen edge (`from` or `to`) when it is the outermost item.
    fn put_item(&mut self, item: BarItem, x: f32, w: f32, from: Option<f32>, to: Option<f32>) -> Result<()> {
        let s = self.scale;
        let show = |bar: &Self, sprite: &SpriteVisual, x: f32| -> Result<()> {
            bar.place(sprite, x, sprite.Size()?.y)?;
            sprite.SetOpacity(1.0)
        };
        let zone = match item {
            BarItem::Widgets => {
                show(self, &self.widgets, x)?;
                Zone::Widgets
            }
            BarItem::Pomodoro => {
                show(self, &self.pomodoro_icon, x)?;
                let iw = self.pomodoro_icon.Size()?.x;
                show(self, &self.pomodoro, x + iw + 6.0 * s)?;
                Zone::Pomodoro
            }
            BarItem::Stats => {
                show(self, &self.stats, x)?;
                Zone::Stats
            }
            BarItem::Disk => {
                show(self, &self.disk, x)?;
                Zone::Disk
            }
            BarItem::Brightness => {
                show(self, &self.brightness_icon, x)?;
                let iw = self.brightness_icon.Size()?.x;
                show(self, &self.brightness_text, x + iw + 5.0 * s)?;
                Zone::Brightness
            }
            BarItem::Clock => {
                show(self, &self.clock, x)?;
                Zone::Clock
            }
            BarItem::Quick => {
                show(self, &self.quick, x)?;
                Zone::QuickSettings
            }
            BarItem::Notifications => {
                show(self, &self.bell, x)?;
                if self.unread > 0 {
                    let bw = self.bell.Size()?.x;
                    show(self, &self.bell_count, x + bw + 4.0 * s)?;
                }
                Zone::Notifications
            }
            // The tray adds one zone per icon.
            BarItem::Tray => return self.render_tray(x),
        };
        let half = 9.0 * s;
        self.zones.push((from.unwrap_or(x - half), to.unwrap_or(x + w + half), zone));
        Ok(())
    }

    /// Tray icons to show, with their images: `(index, image)`.
    fn tray_icons(&mut self) -> Vec<(usize, CompositionSurfaceBrush)> {
        if !self.cfg.tray_icons {
            return Vec::new();
        }
        // Explorer's own icons (volume, network) repeat Lunar's controls.
        let visible: Vec<(usize, u32)> = self
            .tray
            .visible()
            .filter(|(_, icon)| !tray_host::owned_by_explorer(icon.hwnd))
            .map(|(i, icon)| (i, icon.icon))
            .collect();
        visible.into_iter().filter_map(|(i, handle)| self.tray_image(handle).map(|b| (i, b))).collect()
    }

    /// Draws the tray icons from `left` to the right.
    fn render_tray(&mut self, left: f32) -> Result<()> {
        let s = self.scale;
        let size = (TRAY_ICON * s).round();
        let gap = TRAY_GAP * s;
        let mut x = left;
        let icons = self.tray_icons();
        for (used, (index, brush)) in icons.into_iter().enumerate() {
            if used == self.tray_sprites.len() {
                let v = self.comp.compositor.CreateSpriteVisual()?;
                self._win.root.Children()?.InsertAtTop(&v)?;
                self.tray_sprites.push(v);
            }
            let sprite = &self.tray_sprites[used];
            sprite.SetBrush(&brush)?;
            sprite.SetSize(Vector2 { x: size, y: size })?;
            sprite.SetOffset(Vector3 { x: x.round(), y: ((self.height - size) / 2.0).round(), z: 0.0 })?;
            sprite.SetIsVisible(true)?;
            self.zones.push((x - gap / 2.0, x + size + gap / 2.0, Zone::Tray(index)));
            x += size + gap;
        }
        Ok(())
    }

    /// The image of an icon handle, read once and cached.
    fn tray_image(&mut self, handle: u32) -> Option<CompositionSurfaceBrush> {
        if !self.tray_images.contains_key(&handle) {
            let px = (TRAY_ICON * self.scale).round() as u32;
            let image = icons::hicon_to_pixels(HICON(handle as usize as *mut _))
                .and_then(|p| self.comp.graphics.image_brush(p.width, p.height, &p.bgra, px).ok());
            if image.is_none() {
                log::info!("tray icon {handle:#x}: image could not be read");
            }
            self.tray_images.insert(handle, image);
        }
        self.tray_images.get(&handle).cloned().flatten()
    }

    /// Starts or stops the tray host to match the settings.
    fn sync_tray_host(&mut self) {
        if self.cfg.tray_icons {
            tray_host::start(self.hwnd, WM_TOPBAR_TRAY);
        } else if tray_host::is_running() {
            tray_host::stop();
            self.clear_tray();
        }
    }

    /// Apps changed their icons: note the versions they ask for, and read
    /// the icons from Explorer's tray once the calls settle.
    fn on_tray_commands(&mut self) {
        for cmd in tray_host::take_commands() {
            if cmd.message == tray::NIM_SETVERSION {
                self.tray_versions.insert((cmd.hwnd, cmd.uid), cmd.version);
            }
        }
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_TRAY, TRAY_SETTLE_MS, None);
        }
    }

    /// Takes the icon list from Explorer's tray, which gets every call
    /// first and so always has the full list, with what a click must send.
    fn sync_tray(&mut self) {
        if !self.cfg.tray_icons || !tray_host::is_running() {
            return;
        }
        let mut copies = HashMap::new();
        let mut icons = Vec::new();
        for c in tray_host::explorer_icons() {
            let copy = match self.tray_copies.get(&c.icon).or_else(|| copies.get(&c.icon)) {
                Some(&copy) => copy,
                None => tray_host::copy_icon(c.icon),
            };
            copies.insert(c.icon, copy);
            icons.push(tray::Icon {
                hwnd: c.hwnd,
                uid: c.uid,
                guid: None,
                callback: c.callback,
                icon: copy,
                tip: c.tip,
                hidden: c.state & 1 != 0,
                version: self.tray_versions.get(&(c.hwnd, c.uid)).copied().unwrap_or(0),
            });
        }
        for (source, copy) in &self.tray_copies {
            if !copies.contains_key(source) {
                tray_host::release_icon(*copy);
            }
        }
        self.tray_copies = copies;
        let used: Vec<u32> = icons.iter().map(|i| i.icon).collect();
        self.tray_images.retain(|h, _| used.contains(h));
        if icons != self.tray.icons {
            log::info!(
                "tray: {} icons from Explorer's tray: {}",
                icons.len(),
                icons.iter().map(|i| format!("{:#x}/{}", i.hwnd, i.uid)).collect::<Vec<_>>().join(", ")
            );
            self.tray.icons = icons;
            if !self.hidden {
                self.render();
            }
        }
    }

    /// Drops the icons and Lunar's copies of them.
    fn clear_tray(&mut self) {
        for copy in std::mem::take(&mut self.tray_copies).into_values() {
            tray_host::release_icon(copy);
        }
        self.tray = Tray::default();
        self.tray_images.clear();
    }

    /// Sends a click on tray icon `index` to its app, the way the native
    /// tray does.
    fn click_tray(&mut self, index: usize, right: bool) {
        let Some(icon) = self.tray.icons.get(index).cloned() else { return };
        let hwnd = HWND(icon.hwnd as usize as *mut _);
        log::info!(
            "tray click ({}): window {:#x}, id {}, callback {:#x}, version {}",
            if right { "right" } else { "left" },
            icon.hwnd,
            icon.uid,
            icon.callback,
            icon.version
        );
        if icon.callback == 0 {
            log::warn!("tray: this icon gave no callback message; the click cannot reach its app");
            return;
        }
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            // Lets the app bring its menu or window to the front.
            let _ = AllowSetForegroundWindow(pid);
        }
        for (wparam, lparam) in tray::click_messages(&icon, right, pt.x, pt.y) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), icon.callback, WPARAM(wparam), LPARAM(lparam));
            }
        }
    }

    fn schedule_clock(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_CLOCK, sysinfo::ms_until_next(self.cfg.show_seconds) + 15, None);
        }
    }

    fn schedule_stats(&self) {
        unsafe {
            if self.cfg.show_cpu || self.cfg.show_ram || self.shows_brightness() {
                SetTimer(Some(self.hwnd), TIMER_STATS, STATS_INTERVAL_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
            }
        }
    }

    fn on_click(&mut self, x: f32, right: bool) {
        let Some(&(_, _, zone)) = self.zones.iter().find(|(a, b, _)| x >= *a && x <= *b) else { return };
        if let Zone::Tray(i) = zone {
            self.click_tray(i, right);
            return;
        }
        if right {
            return;
        }
        match zone {
            Zone::Tray(_) => {}
            Zone::Stats => {
                launch::open("taskmgr.exe", None);
            }
            Zone::Disk => {
                launch::open("explorer.exe", Some("shell:MyComputerFolder"));
            }
            // Lunar's own notification list: Windows 10 does not open its
            // Action Center while its taskbar is hidden. The clock opens the
            // widgets, which hold the calendar.
            Zone::Notifications => self.notifications_requested = true,
            Zone::Clock => self.widgets_requested = true,
            Zone::QuickSettings | Zone::Brightness => self.controls_requested = true,
            Zone::Widgets | Zone::Pomodoro => self.widgets_requested = true,
        }
    }

    /// True once after the Wi-Fi and volume icons were clicked: the host
    /// then opens or closes the control center.
    pub fn take_controls_request(&mut self) -> bool {
        std::mem::take(&mut self.controls_requested)
    }

    /// True once after the bell was clicked: the host shows the list.
    pub fn take_notifications_request(&mut self) -> bool {
        std::mem::take(&mut self.notifications_requested)
    }

    /// True once after the widgets button (or the pomodoro) was clicked.
    /// The island's width while it shows what is playing (`None` when it
    /// is hidden), so the center items can sit beside it.
    pub fn set_island_width(&mut self, width: Option<f32>) {
        let width = width.map(f32::round);
        if width != self.island_width {
            self.island_width = width;
            if !self.cfg.center.is_empty() && !self.hidden {
                self.render();
            }
        }
    }

    pub fn take_widgets_request(&mut self) -> bool {
        std::mem::take(&mut self.widgets_requested)
    }

    /// Whether the bar shows the brightness item.
    fn shows_brightness(&self) -> bool {
        self.cfg.left.contains(&BarItem::Brightness) || self.cfg.right.contains(&BarItem::Brightness)
    }

    /// Unread notifications and Do Not Disturb, for the bell.
    pub fn set_notifications(&mut self, unread: u32, quiet: bool) {
        if (unread, quiet) != (self.unread, self.quiet) {
            (self.unread, self.quiet) = (unread, quiet);
            if !self.hidden {
                self.render();
            }
        }
    }

    /// The connection in use; the network icon follows it.
    pub fn set_link(&mut self, link: &shell_win::controls::Link) {
        if *link != self.link {
            self.link = link.clone();
            if !self.hidden {
                self.render();
            }
        }
    }

    /// The screen brightness to show; `None` hides the item.
    pub fn set_brightness(&mut self, pct: Option<u32>) {
        if pct != self.brightness {
            self.brightness = pct;
            if !self.hidden && self.shows_brightness() {
                self.render();
            }
        }
    }

    /// True once when the brightness should be read again.
    pub fn take_brightness_refresh(&mut self) -> bool {
        if !self.shows_brightness() || self.brightness_due > 0 {
            return false;
        }
        self.brightness_due = BRIGHTNESS_EVERY;
        true
    }

    /// Scroll steps over the brightness since the last call (up is positive).
    pub fn take_brightness_steps(&mut self) -> i32 {
        std::mem::take(&mut self.brightness_steps)
    }

    fn on_wheel(&mut self, screen_x: i32, delta: i16) {
        let mut pt = POINT { x: screen_x, y: 0 };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut pt);
        }
        let x = pt.x as f32;
        let over = self.zones.iter().any(|(a, b, z)| *z == Zone::Brightness && x >= *a && x <= *b);
        if over && delta != 0 {
            // One step per notch; a fine-grained wheel still gives one.
            self.brightness_steps += delta.signum() as i32 * (delta.unsigned_abs() as i32 / 120).max(1);
        }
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
        // Shown again if anything else hid the window meanwhile.
        let lost = !hidden && !unsafe { IsWindowVisible(self.hwnd) }.as_bool();
        if hidden == self.hidden && !lost {
            return;
        }
        if lost && hidden == self.hidden {
            log::info!("top bar was hidden by something else: showing it again");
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
        self.sync_tray_host();
        self.layout_window();
        self.render();
        self.schedule_clock();
        self.schedule_stats();
    }

    pub fn on_display_change(&mut self) {
        self.layout_window();
        self.render();
    }

    /// Explorer started (Lunar can start before it at sign-in) or
    /// restarted: the space reserved for the bar went with the old one,
    /// so it is reserved again and maximized windows move below the bar.
    pub fn on_explorer_restart(&mut self) {
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
        self.layout_window();
        self.render();
    }

    /// Whether maximized windows start below the bar now.
    fn space_reserved(&self) -> bool {
        let m = shell_win::monitors::chosen();
        let b = |r: RECT| lunar_core::display::Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        lunar_core::display::top_reserved(b(m.rect), b(m.work), self.height as i32)
    }

    /// The space for the bar can be lost without any notice: Explorer
    /// restarting, another shell tool, or Lunar replaced while running.
    /// Then maximized windows go under the bar, so it is checked every few
    /// seconds (one monitor query) and reserved again when lost.
    fn check_reserved(&mut self) {
        if !self.cfg.reserve_space || self.hidden {
            return;
        }
        if self.space_reserved() {
            if !self.reserve_told {
                self.reserve_told = true;
                log::info!(
                    "top bar: space reserved (work area top {}, bar {} px)",
                    shell_win::monitors::chosen().work.top,
                    self.height
                );
            }
            if self.reserve_lost > 0 {
                log::info!("top bar: space reserved again after {} checks", self.reserve_lost);
                self.reserve_lost = 0;
            }
            return;
        }
        self.reserve_lost += 1;
        let m = shell_win::monitors::chosen();
        // Every check at first, then every fifth, so a refusal does not
        // make Explorer lay everything out every 3 s.
        if self.reserve_lost <= 3 || self.reserve_lost % 5 == 0 {
            log::warn!(
                "top bar: maximized windows would cover the bar (work area top {}, monitor top {}, bar {} px): reserving again (try {})",
                m.work.top,
                m.rect.top,
                self.height,
                self.reserve_lost
            );
            if let Some(mut bar) = self.appbar.take() {
                bar.remove();
            }
            self.layout_window();
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER if wparam.0 == TIMER_RESERVE => self.check_reserved(),
            WM_TIMER if wparam.0 == TIMER_CLOCK => {
                self.schedule_clock();
                if !self.hidden {
                    self.render();
                }
            }
            WM_TIMER if wparam.0 == TIMER_TRAY => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_TRAY);
                }
                self.sync_tray();
            }
            WM_TIMER if wparam.0 == TIMER_STATS => {
                self.brightness_due = self.brightness_due.saturating_sub(1);
                self.sync_tray();
                self.cpu_pct = self.cpu.sample();
                if !self.hidden {
                    self.render();
                }
            }
            WM_LBUTTONUP => self.on_click((lparam.0 & 0xFFFF) as u16 as i16 as f32, false),
            WM_MOUSEWHEEL => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
                self.on_wheel(x, ((wparam.0 >> 16) & 0xFFFF) as u16 as i16);
            }
            WM_RBUTTONUP => self.on_click((lparam.0 & 0xFFFF) as u16 as i16 as f32, true),
            WM_TOPBAR_TRAY => self.on_tray_commands(),
            WM_TOPBAR_APPBAR if wparam.0 as u32 == 1 => self.on_display_change(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        tray_host::stop();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLOCK);
            let _ = KillTimer(Some(self.hwnd), TIMER_STATS);
            let _ = KillTimer(Some(self.hwnd), TIMER_RESERVE);
        }
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
    }
}

/// The network icon: a cable, Wi-Fi with its real signal, or a globe for a
/// mobile network, with a warning when the internet does not answer.
fn network_glyphs(link: &shell_win::controls::Link) -> String {
    use shell_win::controls::{LinkKind, Reach};
    let base = match link.kind {
        LinkKind::Ethernet => GLYPH_ETHERNET,
        LinkKind::WiFi => GLYPH_SIGNAL[usize::from(link.bars.min(4))],
        LinkKind::Cellular => GLYPH_GLOBE,
        LinkKind::None => GLYPH_WIFI,
    };
    match link.reach {
        Reach::Internet => base.to_string(),
        _ => format!("{base}{GLYPH_WARNING}"),
    }
}
