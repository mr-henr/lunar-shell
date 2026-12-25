//! User settings, read from `%APPDATA%\Lunar\config.toml`.

use crate::i18n::LanguageSetting;
use crate::launcher::Kind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockPosition {
    #[default]
    Bottom,
    Left,
    Right,
}

impl DockPosition {
    pub fn is_vertical(self) -> bool {
        matches!(self, DockPosition::Left | DockPosition::Right)
    }
}

/// Which edge of the screen the narrow widgets panel opens from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PanelSide {
    #[default]
    Left,
    Right,
}

/// What tapping the Windows key alone does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WinKeyAction {
    /// Let Windows open the native Start menu.
    Start,
    /// Swallow the key: nothing opens.
    None,
    /// Open the Lunar launcher (default).
    #[default]
    Launcher,
    /// Open the Lunar Start menu: pinned apps, all apps, recent files and
    /// the power options.
    Menu,
}

/// One item of the top bar, placed with `[topbar] left` and `right`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarItem {
    /// Opens the widgets panel (when widgets are on).
    Widgets,
    /// The running focus timer (only while it runs).
    Pomodoro,
    /// CPU and memory use (`show_cpu`, `show_ram`).
    Stats,
    /// Use of the system drive.
    Disk,
    /// Other apps' tray icons (`tray_icons`).
    Tray,
    /// Date and time.
    Clock,
    /// Wi-Fi and volume; opens the control center.
    Quick,
    /// Opens Windows' notification center.
    Notifications,
    /// Screen brightness (laptops and DDC/CI monitors); scroll to change.
    Brightness,
    /// The weather where you are, from the Weather widget's place.
    Weather,
    /// The calendar event under way or coming next (the Agenda widget's
    /// calendar).
    Agenda,
    /// The newest copied texts, one click away.
    Clipboard,
    /// The app in front; a click offers to minimize or close it.
    Focused,
    /// The World clocks widget's cities with their time.
    Clocks,
    /// Removes USB drives and other devices safely (only while one is
    /// connected).
    Eject,
    /// The laptop's battery as a moon (only on PCs with one).
    Battery,
}

impl BarItem {
    /// Every item, in the order the settings offer them.
    pub const ALL: [BarItem; 16] = [
        BarItem::Widgets,
        BarItem::Focused,
        BarItem::Pomodoro,
        BarItem::Stats,
        BarItem::Disk,
        BarItem::Tray,
        BarItem::Clock,
        BarItem::Quick,
        BarItem::Battery,
        BarItem::Brightness,
        BarItem::Weather,
        BarItem::Agenda,
        BarItem::Clocks,
        BarItem::Clipboard,
        BarItem::Eject,
        BarItem::Notifications,
    ];

    /// The name used in `config.toml`.
    pub fn key(self) -> &'static str {
        match self {
            BarItem::Widgets => "widgets",
            BarItem::Pomodoro => "pomodoro",
            BarItem::Stats => "stats",
            BarItem::Disk => "disk",
            BarItem::Tray => "tray",
            BarItem::Clock => "clock",
            BarItem::Quick => "quick",
            BarItem::Notifications => "notifications",
            BarItem::Brightness => "brightness",
            BarItem::Weather => "weather",
            BarItem::Agenda => "agenda",
            BarItem::Clipboard => "clipboard",
            BarItem::Focused => "focused",
            BarItem::Clocks => "clocks",
            BarItem::Eject => "eject",
            BarItem::Battery => "battery",
        }
    }

    pub fn from_key(key: &str) -> Option<BarItem> {
        BarItem::ALL.into_iter().find(|i| i.key() == key)
    }

    /// Whether the item can join the clock (`[topbar] clock_with`): all
    /// but the clock itself and the tray.
    pub fn joins_clock(self) -> bool {
        !matches!(self, BarItem::Clock | BarItem::Tray)
    }

    /// Whether the item can wait in the tray drawer (`[topbar]
    /// tray_items`): all but the clock and the tray itself.
    pub fn joins_tray(self) -> bool {
        !matches!(self, BarItem::Clock | BarItem::Tray)
    }
}

/// What draws Lunar's text and icons into composition surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    /// The graphics card's Direct3D driver. Some drivers load a large
    /// shader compiler into the process (about 70 MB with Intel's).
    Gpu,
    /// Windows' software rasterizer (WARP), the default: no driver in the
    /// process. The surfaces are small and drawn rarely, so the CPU cost
    /// stays tiny (measured on Windows 10 with Intel Iris Xe: 18 MB private
    /// memory instead of 94 MB, idle CPU 0.1% of one core).
    #[default]
    Software,
}

/// How the icons are arranged along the dock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DockLayoutStyle {
    /// Lunar's own: a centered dock, or a full-width one with `stretch`.
    #[default]
    #[serde(rename = "lunar")]
    Lunar,
    /// Full width, the Windows button and the apps from the start, like
    /// the Windows 10 taskbar.
    #[serde(rename = "windows10")]
    Windows10,
    /// Full width, the Windows button at the start and the apps centered.
    #[serde(rename = "windows10-centered")]
    Windows10Centered,
    /// Full width, the Windows button and the apps centered together, like
    /// the Windows 11 taskbar.
    #[serde(rename = "windows11")]
    Windows11,
}

/// Whether the dock floats above the screen edge or sits on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    /// Away from the edge by `margin`, all corners rounded.
    #[default]
    Floating,
    /// On the screen edge; the corners on that edge are square.
    Attached,
}

/// Outline of the dock's glass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockShape {
    /// Fully round ends.
    Pill,
    /// Corners rounded by `corner_radius`.
    #[default]
    Rounded,
    /// Square corners.
    Square,
}

/// How a wallpaper fills the monitor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperFit {
    /// Cover the whole monitor, cropping the overflow.
    #[default]
    Fill,
    /// Show the whole video, with bars if the shapes differ.
    Fit,
    /// Stretch to the monitor, ignoring the aspect ratio.
    Stretch,
    /// Original size, centered.
    Center,
}

/// What the live wallpaper shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperStyle {
    /// The video in `video`.
    #[default]
    Video,
    /// Soft glowing color clouds drifting slowly, in the accent's hues.
    Aurora,
    /// A slowly turning two-color gradient from the accent.
    Gradient,
    /// A still picture of the half moon.
    Moon,
    /// A still picture of a total eclipse.
    Eclipse,
}

/// The scene of the screen saver.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreensaverStyle {
    /// The moon slowly crosses the sun, with the corona at totality.
    #[default]
    Eclipse,
    /// A clock with a small moon going around it once a minute.
    Orbit,
    /// The Earth rising over the moon's horizon.
    Horizon,
}

/// Lunar's screen saver. Windows opens it when nobody uses the PC; it runs
/// only while it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreensaverConfig {
    /// Use Lunar's screen saver instead of Windows' own.
    pub enabled: bool,
    pub style: ScreensaverStyle,
    /// Minutes without mouse or keyboard before it shows (1 to 60).
    pub minutes: u32,
    /// Ask for the PIN or password when coming back (Windows locks the PC).
    pub lock: bool,
    /// Draw the scene on battery too; otherwise the screen is only black.
    pub on_battery: bool,
}

impl Default for ScreensaverConfig {
    fn default() -> Self {
        Self { enabled: false, style: ScreensaverStyle::Eclipse, minutes: 5, lock: true, on_battery: false }
    }
}

/// The picture on Windows' lock screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockPicture {
    /// Whatever Windows shows; Lunar changes nothing.
    #[default]
    Windows,
    /// The one that goes with the visual style.
    Match,
    /// A ring of fire around the moon.
    Ring,
    /// The red moon of a lunar eclipse.
    Blood,
    /// A thin crescent, the rest lit by the Earth.
    Crescent,
    /// The Earth rising over the moon.
    Earth,
    /// Northern lights under the moon.
    Aurora,
    /// The full moon over the sea.
    Tide,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockScreenConfig {
    pub picture: LockPicture,
    /// Leave out the picture Windows shows before the PIN.
    pub straight_to_pin: bool,
}

/// Live video wallpaper behind the desktop icons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    pub enabled: bool,
    pub style: WallpaperStyle,
    /// Animation speed of the animated styles (0.25 to 4.0).
    pub speed: f32,
    /// Path to a video file (MP4, MKV, WebM, ...), decoded by the GPU.
    pub video: String,
    pub fit: WallpaperFit,
    /// Pause while a maximized or full-screen window hides the desktop.
    pub pause_when_covered: bool,
    /// Pause while the Windows battery saver is on.
    pub pause_on_battery_saver: bool,
    /// Pause whenever the PC runs on battery.
    pub pause_on_battery: bool,
    /// Re-encode a heavy video once (monitor size, at most 30 fps, no
    /// audio) and play the light copy, cached in the local app data.
    pub optimize: bool,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            style: WallpaperStyle::Video,
            speed: 1.0,
            video: String::new(),
            fit: WallpaperFit::Fill,
            pause_when_covered: true,
            pause_on_battery_saver: true,
            pause_on_battery: true,
            optimize: true,
        }
    }
}

/// How the dock shows the icon under the cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Highlight {
    /// The icon and its neighbors grow, as on macOS (see `magnification`).
    #[default]
    Magnify,
    /// The icon rises a little; the others stay put.
    Lift,
    /// A soft light glides behind the icon.
    Glow,
    /// A gentle macOS-style growth: only the icon and its nearest
    /// neighbors grow, and by a third of `magnification`.
    Subtle,
    /// Like the Windows taskbar: a rounded plate under the icon, no growth,
    /// and the icon dips while pressed.
    Windows,
    /// No effect.
    None,
}

/// A small button of the control center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickTile {
    /// Mobile hotspot on or off; its arrow shows the network and password.
    Hotspot,
    /// Airplane mode.
    Airplane,
    /// Lunar's Do Not Disturb.
    Quiet,
    /// Windows' dark mode for apps and the system.
    DarkMode,
    /// Keeps the PC and the screen awake while on.
    KeepAwake,
    /// Opens Windows' screen snip.
    Screenshot,
}

impl QuickTile {
    pub const ALL: [QuickTile; 6] = [
        QuickTile::Hotspot,
        QuickTile::Airplane,
        QuickTile::Quiet,
        QuickTile::DarkMode,
        QuickTile::KeepAwake,
        QuickTile::Screenshot,
    ];
}

/// `[controls]`: the control center.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlsConfig {
    /// The small buttons under Wi-Fi and Bluetooth, in order (three a row).
    pub tiles: Vec<QuickTile>,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        ControlsConfig { tiles: vec![QuickTile::Hotspot, QuickTile::Airplane, QuickTile::Quiet] }
    }
}

impl ControlsConfig {
    /// Shows `tile` at the end, or takes it away.
    pub fn toggle(&mut self, tile: QuickTile) {
        if let Some(i) = self.tiles.iter().position(|t| *t == tile) {
            self.tiles.remove(i);
        } else {
            self.tiles.push(tile);
        }
    }

    /// Moves `tile` one place left (`step` -1) or right (1).
    pub fn shift(&mut self, tile: QuickTile, step: i32) {
        let Some(i) = self.tiles.iter().position(|t| *t == tile) else { return };
        let j = i as i32 + step;
        if j >= 0 && (j as usize) < self.tiles.len() {
            self.tiles.swap(i, j as usize);
        }
    }

    /// Drops repeats, as a hand-edited file may have.
    pub fn sanitize(&mut self) {
        let mut seen = Vec::new();
        self.tiles.retain(|t| {
            let new = !seen.contains(t);
            seen.push(*t);
            new
        });
    }
}

/// How the dock draws app icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    /// The app's own colors.
    #[default]
    Normal,
    /// Every icon in shades of the accent color.
    Tinted,
    /// Every icon in shades of grey.
    Mono,
}

/// Mark under a running app's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Indicator {
    /// A small dot; longer for the app in front.
    #[default]
    Dot,
    /// A short line; longer and in the accent color for the app in front.
    Line,
}

impl Highlight {
    /// Largest icon scale under the cursor, given `[dock] magnification`.
    pub fn max_scale(self, magnification: f32) -> f32 {
        match self {
            Highlight::Magnify => magnification,
            Highlight::Subtle => (1.0 + (magnification - 1.0) / 3.0).min(1.25),
            _ => 1.0,
        }
    }

    /// Magnification reach in icon slots, given `[dock] magnify_range`.
    pub fn range(self, range: f32) -> f32 {
        match self {
            Highlight::Subtle => range.min(1.6),
            _ => range,
        }
    }

    pub fn magnifies(self) -> bool {
        matches!(self, Highlight::Magnify | Highlight::Subtle)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub position: DockPosition,
    /// Icon size at rest, in logical pixels (96 dpi).
    pub icon_size: f32,
    /// Gap between icons.
    pub spacing: f32,
    /// Gap between the plate edge and the icons.
    pub padding: f32,
    /// Distance between the dock and the screen edge.
    pub margin: f32,
    /// Maximum scale of the icon under the cursor (1.0 turns magnification off).
    pub magnification: f32,
    /// How many icons on each side are affected by magnification.
    pub magnify_range: f32,
    pub corner_radius: f32,
    /// Tint over the glass, as hex (#RRGGBB).
    pub tint: String,
    /// Tint opacity, 0.0 to 1.0.
    pub tint_opacity: f32,
    /// Edge light intensity, 0.0 to 1.0.
    pub edge_light: f32,
    /// Reserve screen space so maximized windows do not cover the dock.
    pub reserve_space: bool,
    /// Animation duration in milliseconds.
    pub animation_ms: u32,
    /// Show the app name above the icon under the cursor.
    pub labels: bool,
    /// Effect on the icon under the cursor.
    pub highlight: Highlight,
    /// How running apps are marked: a dot, or a line (the app in front
    /// gets a longer one in the accent color).
    pub indicator: Indicator,
    /// Show live previews of an app's windows when hovering its icon.
    pub previews: bool,
    /// Hover time before the previews appear, in milliseconds.
    pub preview_delay_ms: u32,
    /// Middle-click on a preview closes its window (the close button
    /// always does).
    pub preview_middle_click_close: bool,
    /// Overall size: multiplies icon size, spacing, padding, margin and
    /// corner radius (0.5 to 2.0).
    pub scale: f32,
    pub mode: DockMode,
    pub shape: DockShape,
    /// The glass spans the whole screen edge, like a taskbar.
    pub stretch: bool,
    /// Arrangement of the icons; the Windows ones span the whole edge.
    pub layout: DockLayoutStyle,
    /// Thin line between pinned and running-only apps.
    pub divider: bool,
    /// Slide the dock off screen when not in use; it comes back when the
    /// pointer touches the screen edge.
    pub autohide: bool,
    /// Wait after the pointer leaves before hiding, in milliseconds.
    pub autohide_delay_ms: u32,
    /// Hide only while a window overlaps the dock (maximized, full screen
    /// or moved onto it); on a clear desktop the dock stays. Has no effect
    /// when `autohide` is on, which hides it whenever the pointer leaves.
    pub hide_when_covered: bool,
    /// Show only windows on the dock's own monitor; apps whose windows are
    /// all elsewhere leave the dock (pinned ones stay, without the dot).
    pub this_display_only: bool,
    /// A Windows button at the start of the dock with the power options
    /// (lock, sign out, sleep, hibernate, restart, shut down).
    pub power_button: bool,
    /// A red count on an app's icon for its notifications in the action
    /// center (needs notification access, like the island).
    pub badges: bool,
    /// The Recycle Bin at the end of the dock: shows whether it is empty,
    /// opens it, takes dropped files and empties from its menu.
    pub trash: bool,
    /// App icons in their own colors, in the accent's shades or in grey.
    pub icon_style: IconStyle,
    /// Every icon on the same rounded base; off shows each app's own shape.
    pub icon_base: bool,
}

impl DockConfig {
    /// The glass spans the whole edge: asked for, or a Windows layout.
    pub fn full_width(&self) -> bool {
        self.stretch || self.layout != DockLayoutStyle::Lunar
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            position: DockPosition::Bottom,
            icon_size: 48.0,
            spacing: 6.0,
            padding: 8.0,
            margin: 8.0,
            magnification: 1.6,
            magnify_range: 2.5,
            corner_radius: 18.0,
            tint: "#16181D".into(),
            tint_opacity: 0.45,
            edge_light: 0.35,
            reserve_space: false,
            animation_ms: 100,
            labels: true,
            highlight: Highlight::Magnify,
            indicator: Indicator::Dot,
            previews: true,
            preview_delay_ms: 450,
            preview_middle_click_close: false,
            scale: 1.0,
            mode: DockMode::Floating,
            shape: DockShape::Rounded,
            stretch: false,
            layout: DockLayoutStyle::Lunar,
            divider: true,
            autohide: false,
            autohide_delay_ms: 700,
            hide_when_covered: true,
            this_display_only: false,
            power_button: true,
            badges: true,
            trash: true,
            icon_style: IconStyle::Normal,
            icon_base: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    /// Hide the native taskbar while Lunar runs.
    pub hide_taskbar: bool,
    pub win_key: WinKeyAction,
    /// Alt+Tab opens Lunar's window switcher instead of Windows' one.
    pub alt_tab: bool,
    /// Win+Tab opens Lunar's task view instead of Windows' one.
    pub win_tab: bool,
    /// Win+R opens Lunar's run box instead of Windows' one.
    pub win_r: bool,
    /// Win+X opens Lunar's quick menu instead of Windows' one.
    pub win_x: bool,
    /// Dragging a window to an edge and Win+arrows use Lunar's snapping
    /// instead of Windows' one.
    pub snap: bool,
    /// A right click on the desktop opens Lunar's menu instead of Windows'.
    pub desktop_menu: bool,
    /// Interface language: "auto", "en" or "pt-BR".
    pub language: LanguageSetting,
    /// Monitor for the dock, top bar and island: 0 is the primary one,
    /// 1, 2, ... count monitors from left to right.
    pub display: u32,
    /// Hold the island's notifications while Windows' Do Not Disturb, a
    /// presentation or a full-screen game is on.
    pub respect_do_not_disturb: bool,
    /// While a full-screen game runs, Lunar lowers its CPU priority and
    /// asks Windows for efficiency mode (EcoQoS).
    pub game_mode: bool,
    /// "gpu" or "software"; applies at the next start.
    pub renderer: Renderer,
    /// Start Lunar when the user signs in to Windows (the `Run` key).
    pub start_with_windows: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            hide_taskbar: true,
            win_key: WinKeyAction::Launcher,
            alt_tab: true,
            win_tab: true,
            win_r: true,
            win_x: true,
            snap: true,
            desktop_menu: true,
            language: LanguageSetting::Auto,
            display: 0,
            respect_do_not_disturb: true,
            game_mode: true,
            renderer: Renderer::Software,
            start_with_windows: false,
        }
    }
}

/// The visual style of every surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ThemeLook {
    /// Glass with a soft light on the top edge, in the accent color.
    #[default]
    Classic,
    /// Moonlight: dark plates lit from the right, moonlight as the accent.
    Luar,
    /// Eclipse: black plates, with a ring of light around what is active.
    Eclipse,
}

/// Look shared by every surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    /// The visual style: "classic", "luar" or "eclipse". The two lunar
    /// styles are dark; `accent`, `tint` and `glass` still apply over them.
    pub look: ThemeLook,
    /// Accent for highlights, toggles and sliders: "auto" follows the
    /// Windows accent color, or "#RRGGBB".
    pub accent: String,
    /// Glass tint strength for every surface: 1.0 as designed, lower is
    /// clearer, higher is more solid (0.2 to 2.0). Multiplies each
    /// surface's own `tint_opacity`.
    pub glass: f32,
    /// Glass color for every surface: "default" keeps each surface's own
    /// `tint`; a preset ("graphite", "midnight", "plum", "forest",
    /// "espresso") or "#RRGGBB" colors them all.
    pub tint: String,
    /// "Integrated with Windows": follow the system's light or dark mode,
    /// accent color and transparency effects, ignoring `accent`, `tint` and
    /// `glass`.
    pub follow_windows: bool,
    /// Solid surfaces instead of glass, for PCs where the blur behind shows
    /// black. Lunar already does this on its own with transparency effects
    /// off, battery saver on and in remote desktop sessions.
    pub solid: bool,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            look: ThemeLook::Classic,
            accent: "auto".into(),
            glass: 1.0,
            tint: "default".into(),
            follow_windows: false,
            solid: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Keep a history of what is copied.
    pub enabled: bool,
    /// Win+V opens the Lunar clipboard history instead of Windows' own.
    pub win_v: bool,
    /// Unpinned items kept (pinned ones are always kept).
    pub max_items: usize,
    /// Also keep images (in memory only, never written to disk).
    pub images: bool,
    /// Save unpinned text and files between sessions too. Off by default:
    /// copied text can be private. Pinned items are always saved.
    pub persist: bool,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self { enabled: true, win_v: true, max_items: 200, images: true, persist: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    /// The widgets panel (tasks, note, kanban, weather, pomodoro).
    pub enabled: bool,
    /// Win+W opens Lunar's widgets instead of Windows' own.
    pub win_w: bool,
    /// Weather in Fahrenheit instead of Celsius.
    pub fahrenheit: bool,
    /// Minutes between weather updates.
    pub weather_minutes: u32,
    /// Pomodoro focus, short break and long break lengths, in minutes.
    pub focus_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
    /// A long break after this many focus sessions.
    pub long_break_every: u32,
    /// Start the next pomodoro phase on its own.
    pub auto_start: bool,
    /// Show the running pomodoro's countdown in the top bar.
    pub pomodoro_in_topbar: bool,
    /// A month calendar in the panel.
    pub calendar: bool,
    /// Keep the widgets on the desktop, behind the windows, instead of a
    /// panel that opens and closes.
    pub on_desktop: bool,
    /// Clocks of other cities.
    pub world_clocks: bool,
    /// Pictures from a folder, one at a time.
    pub photos: bool,
    /// Minutes between pictures.
    pub photo_minutes: u32,
    /// Battery of Bluetooth headsets, mice and keyboards that report it.
    pub device_batteries: bool,
    /// Glass color of the panel: `"default"` follows the theme, or a preset
    /// name (`graphite`, `midnight`, `plum`, `forest`, `espresso`) or
    /// `#RRGGBB`.
    pub tint: String,
    /// A wide panel with tabs, in the middle below the top bar. Off, a
    /// narrow one opens from the edge in `side`.
    pub central: bool,
    /// The edge the narrow panel opens from.
    pub side: PanelSide,
    /// On the desktop: where the widgets were dragged to, in pixels from
    /// the top left of the work area. `None` keeps them at the right.
    pub desktop_x: Option<i32>,
    pub desktop_y: Option<i32>,
}

/// The first Start menu collection, "Favorites". Apps this PC does not have
/// are left out when the menu opens.
pub const DEFAULT_FAVORITES: [&str; 6] = [
    r"shell:AppsFolder\MSEdge",
    r"shell:AppsFolder\Microsoft.Windows.Explorer",
    r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
    r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\Microsoft.Windows.Photos_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
];

/// The second default collection, "Tools" (both Notepad and Paint ids, for
/// Windows 10 and 11).
pub const DEFAULT_TOOLS: [&str; 6] = [
    r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe",
    r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\mspaint.exe",
    r"shell:AppsFolder\Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
];

/// Colors a collection can take, in the order new ones get them.
pub const COLLECTION_COLORS: [&str; 6] = ["#7AA2FF", "#F2C14E", "#9BE3C3", "#F0B3D0", "#C3B5FF", "#F6B27A"];

/// The look of the Lunar Start menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StartStyle {
    /// A wide panel: the moon, clock and recent files on the left, the
    /// collections on the right.
    #[default]
    Orbit,
    /// A compact panel: one moon phase per collection on a rail, the
    /// chosen collection's apps as a list.
    Phases,
    /// Search and the user on top, the chosen collection's apps as a grid
    /// with the collections listed beside it, apps or places and the power
    /// actions at the bottom.
    Bismuth,
}

/// A named group of apps in the Start menu, arranged by the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartCollection {
    pub name: String,
    /// `#RRGGBB`.
    #[serde(default = "default_collection_color")]
    pub color: String,
    /// Targets as the "All apps" folder names them (`shell:AppsFolder\...`)
    /// or paths to programs and files, in order.
    #[serde(default)]
    pub apps: Vec<String>,
    /// Shown small (its first icons, like a folder) until it is clicked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compact: bool,
}

fn default_collection_color() -> String {
    COLLECTION_COLORS[0].to_string()
}

impl StartCollection {
    pub fn new(name: &str, color: &str, apps: &[&str]) -> Self {
        Self {
            name: name.to_string(),
            color: color.to_string(),
            apps: apps.iter().map(|s| s.to_string()).collect(),
            compact: false,
        }
    }
}

/// The Lunar Start menu, opened by the Windows key with
/// `shell.win_key = "menu"` and by the dock's Windows button.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartConfig {
    pub style: StartStyle,
    /// The collections, in order.
    pub collections: Vec<StartCollection>,
    /// Show recently opened files ("Continue").
    pub recommended: bool,
    /// Glass color of the menu: "default" (the theme's), a preset of
    /// `[theme] tint` or "#RRGGBB". A color here wins over the theme's.
    pub tint: String,
    /// How opaque the menu's glass is with its own `tint`, 0.15 to 1.0.
    pub tint_opacity: f32,
    /// Keep the dock on screen while the menu is open, even when it
    /// hides itself (autohide or covered by a window).
    pub show_dock: bool,
    /// The profile picture: an image file, or empty for the Windows
    /// account picture.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub avatar: String,
    /// Pins of an earlier build: moved into a "Favorites" collection.
    #[serde(skip_serializing)]
    pub pinned: Vec<String>,
}

impl Default for StartConfig {
    fn default() -> Self {
        Self {
            style: StartStyle::Orbit,
            collections: vec![
                StartCollection::new("Favoritos", COLLECTION_COLORS[0], &DEFAULT_FAVORITES),
                StartCollection::new("Ferramentas", COLLECTION_COLORS[1], &DEFAULT_TOOLS),
            ],
            recommended: true,
            tint: "default".into(),
            tint_opacity: 0.7,
            show_dock: true,
            avatar: String::new(),
            pinned: Vec::new(),
        }
    }
}

impl StartConfig {
    /// Moves pins written by an earlier build into the first collection,
    /// unless they were that build's defaults; fixes colors that are not
    /// `#RRGGBB` and empty names.
    fn sanitize(&mut self) {
        self.tint_opacity = if self.tint_opacity.is_finite() { self.tint_opacity.clamp(0.15, 1.0) } else { 0.7 };
        let pins = std::mem::take(&mut self.pinned);
        let old_defaults =
            pins.len() == 12 && DEFAULT_FAVORITES.iter().chain(&DEFAULT_TOOLS).all(|d| pins.contains(&d.to_string()));
        if !pins.is_empty() && !old_defaults {
            match self.collections.first_mut() {
                Some(first) => first.apps = pins,
                None => self.collections.push(StartCollection {
                    name: "Favoritos".into(),
                    color: COLLECTION_COLORS[0].into(),
                    apps: pins,
                    compact: false,
                }),
            }
        }
        for (i, c) in self.collections.iter_mut().enumerate() {
            let valid =
                c.color.len() == 7 && c.color.starts_with('#') && c.color[1..].chars().all(|h| h.is_ascii_hexdigit());
            if !valid {
                c.color = COLLECTION_COLORS[i % COLLECTION_COLORS.len()].into();
            }
            if c.name.trim().is_empty() {
                c.name = format!("{}", i + 1);
            }
        }
    }
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            win_w: true,
            fahrenheit: false,
            weather_minutes: 30,
            focus_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            long_break_every: 4,
            auto_start: false,
            pomodoro_in_topbar: true,
            calendar: true,
            on_desktop: false,
            world_clocks: true,
            photos: true,
            photo_minutes: 10,
            device_batteries: true,
            tint: "default".into(),
            central: true,
            side: PanelSide::Left,
            desktop_x: None,
            desktop_y: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConverterConfig {
    /// Show the radial converter when files are dragged with Ctrl held.
    pub enabled: bool,
    /// JPEG quality for JPG and PDF output, 0.1 to 1.
    pub jpeg_quality: f32,
    /// Outer radius of the radial menu, in logical pixels.
    pub radius: f32,
}

impl Default for ConverterConfig {
    fn default() -> Self {
        Self { enabled: true, jpeg_quality: 0.9, radius: 150.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    pub enabled: bool,
    /// Show what is playing (any app that reports to Windows media controls).
    pub show_media: bool,
    /// Where it shows: the island ("bar"), the Music widget ("widgets") or
    /// both.
    pub media_place: MediaPlace,
    /// With the clock in the middle of the top bar, the island wraps it
    /// instead of taking its place. Off: the clock moves to the island's
    /// side.
    pub around_clock: bool,
    /// Around the clock, keep the title and the artist in sight instead of
    /// showing them for a moment when the track changes.
    pub names_always: bool,
    /// Show the volume level when it changes.
    pub show_volume: bool,
    /// Show the battery when the charger is plugged in or out, when it is
    /// full and when it runs low.
    pub show_battery: bool,
    /// Show new notifications from other apps. Older Windows builds need
    /// Lunar registered as an app (see the development guide).
    pub show_notifications: bool,
    /// Turn off Windows' own notification banners (the pop-ups in the
    /// corner) while the island shows notifications, so each shows once.
    /// Lunar puts every banner setting back when this is off or it quits.
    pub replace_banners: bool,
    /// How long a notification stays in the island, in seconds.
    pub notification_seconds: f32,
    pub tint: String,
    pub tint_opacity: f32,
    /// Width of the expanded island in logical pixels.
    pub expanded_width: f32,
    /// Volume change per mouse-wheel notch over the island, 0 to 1.
    pub volume_step: f32,
    /// Show synced lyrics from LRCLIB in the media card. Looked up only
    /// when the card opens, and cached.
    pub lyrics: bool,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_media: true,
            media_place: MediaPlace::Both,
            around_clock: true,
            names_always: false,
            show_volume: true,
            show_battery: true,
            show_notifications: true,
            replace_banners: false,
            notification_seconds: 5.0,
            tint: "#000000".into(),
            tint_opacity: 0.86,
            expanded_width: 380.0,
            volume_step: 0.02,
            lyrics: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarConfig {
    pub enabled: bool,
    /// Bar height in logical pixels.
    pub height: f32,
    pub tint: String,
    pub tint_opacity: f32,
    pub edge_light: f32,
    pub show_cpu: bool,
    pub show_ram: bool,
    pub show_seconds: bool,
    /// Reserve screen space so maximized windows start below the bar.
    pub reserve_space: bool,
    /// Small graphs of the last minute beside the CPU and memory figures.
    pub stats_graph: bool,
    /// The bar's glass. Off: the items float on the wallpaper and windows.
    pub background: bool,
    /// Show the apps' notification-area (tray) icons in the bar.
    pub tray_icons: bool,
    /// Tray icons not placed in the bar wait in a drawer that an arrow
    /// opens. Off: every icon not hidden sits in the bar.
    pub tray_drawer: bool,
    /// Tray icons always in the bar (`program.exe:id` or a GUID, as the
    /// arrow's right-click menu writes them).
    pub tray_bar: Vec<String>,
    /// Tray icons never shown.
    pub tray_hidden: Vec<String>,
    /// Lunar's own items kept in the tray drawer instead of on the bar,
    /// shown when its arrow opens it. They need the `tray` item on the bar.
    pub tray_items: Vec<BarItem>,
    /// A drawer icon that changes (a new message, a finished download)
    /// shows in the bar for a few seconds.
    pub tray_reveal: bool,
    /// Items on the left part of the bar, from the left edge inwards.
    pub left: Vec<BarItem>,
    /// Items in the center of the bar, left to right. While the island
    /// shows what is playing, they sit right beside it, as one group.
    pub center: Vec<BarItem>,
    /// Items on the right part of the bar, in order from left to right
    /// (the last one sits at the right edge).
    pub right: Vec<BarItem>,
    /// Items joined to the clock: they show right after the time, as one
    /// group with it, wherever the clock is.
    pub clock_with: Vec<BarItem>,
    /// The items joined to the clock show only while the mouse is over
    /// the clock; the rest of the time the bar shows just the time.
    pub clock_with_hover: bool,
    /// What the clock's date shows: weekday, day, month and year.
    pub clock_weekday: bool,
    pub clock_day: bool,
    pub clock_month: bool,
    pub clock_year: bool,
    /// Weekday and month spelled out ("segunda-feira", "dezembro").
    pub clock_long_names: bool,
    /// 24-hour ("24") or 12-hour ("12") time.
    pub clock_hours: ClockHours,
    /// A date picture of your own, in Windows' tokens (`dddd`, `d`, `MMM`,
    /// `yyyy`, text in single quotes). Replaces the four options above.
    pub clock_format: String,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            height: 30.0,
            tint: "#0E1014".into(),
            tint_opacity: 0.35,
            edge_light: 0.15,
            show_cpu: true,
            show_ram: true,
            show_seconds: false,
            reserve_space: true,
            stats_graph: true,
            background: true,
            tray_icons: true,
            tray_drawer: true,
            tray_bar: Vec::new(),
            tray_hidden: Vec::new(),
            tray_items: Vec::new(),
            tray_reveal: true,
            left: vec![BarItem::Widgets, BarItem::Pomodoro, BarItem::Stats],
            center: Vec::new(),
            right: vec![
                BarItem::Eject,
                BarItem::Tray,
                BarItem::Clock,
                BarItem::Battery,
                BarItem::Quick,
                BarItem::Notifications,
            ],
            clock_with: Vec::new(),
            clock_with_hover: false,
            clock_weekday: true,
            clock_day: true,
            clock_month: true,
            clock_year: false,
            clock_long_names: false,
            clock_hours: ClockHours::H24,
            clock_format: String::new(),
        }
    }
}

/// A change to the top bar's layout, made from the settings app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarEdit {
    /// One place towards the left of the screen.
    Left,
    /// One place towards the right of the screen.
    Right,
    /// To the other side of the bar, at its inner end (next to the center).
    OtherSide,
    /// To the center of the bar, beside the island.
    Center,
    /// Joined to the clock (see [`TopBarConfig::clock_with`]).
    IntoClock,
    /// Kept in the tray drawer (see [`TopBarConfig::tray_items`]).
    IntoTray,
    Remove,
}

/// One of the parts of the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarPart {
    Left,
    Center,
    Right,
    /// Joined to the clock.
    Clock,
    /// In the tray drawer.
    Tray,
}

/// Whether the clock writes hours from 0 to 23 or from 1 to 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockHours {
    #[default]
    #[serde(rename = "24")]
    H24,
    #[serde(rename = "12")]
    H12,
}

/// Where what is playing shows: in the island on the top bar, in the
/// widgets panel's Music widget, or in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaPlace {
    Bar,
    Widgets,
    #[default]
    Both,
}

impl MediaPlace {
    pub fn in_bar(self) -> bool {
        self != MediaPlace::Widgets
    }

    pub fn in_widgets(self) -> bool {
        self != MediaPlace::Bar
    }
}

impl TopBarConfig {
    fn part(&mut self, part: BarPart) -> &mut Vec<BarItem> {
        match part {
            BarPart::Left => &mut self.left,
            BarPart::Center => &mut self.center,
            BarPart::Right => &mut self.right,
            BarPart::Clock => &mut self.clock_with,
            BarPart::Tray => &mut self.tray_items,
        }
    }

    /// The part `item` is in and its place there.
    fn find(&self, item: BarItem) -> Option<(BarPart, usize)> {
        [
            (BarPart::Left, &self.left),
            (BarPart::Center, &self.center),
            (BarPart::Right, &self.right),
            (BarPart::Clock, &self.clock_with),
            (BarPart::Tray, &self.tray_items),
        ]
        .into_iter()
        .find_map(|(part, list)| list.iter().position(|x| *x == item).map(|i| (part, i)))
    }

    /// Applies `edit` to `item`, wherever it is. The three parts read as
    /// one row, left to right: moving past the end of a part carries the
    /// item into the next one, so it can reach any place with the arrows.
    pub fn edit(&mut self, item: BarItem, edit: BarEdit) {
        let Some((part, i)) = self.find(item) else { return };
        let len = self.part(part).len();
        let take = |t: &mut Self| {
            t.part(part).remove(i);
        };
        match edit {
            // The drawer goes with the tray: its items take its place, so
            // none is lost from sight.
            BarEdit::Remove if item == BarItem::Tray => {
                let kept = std::mem::take(&mut self.tray_items);
                self.part(part).splice(i..=i, kept);
            }
            BarEdit::Remove => take(self),
            BarEdit::IntoClock if part != BarPart::Clock && item.joins_clock() => {
                take(self);
                self.clock_with.push(item);
            }
            BarEdit::IntoClock => {}
            BarEdit::IntoTray if part != BarPart::Tray && item.joins_tray() => {
                take(self);
                self.tray_items.push(item);
                self.ensure_tray();
            }
            BarEdit::IntoTray => {}
            // Out of the drawer: beside the tray, in the tray's part.
            BarEdit::OtherSide if part == BarPart::Tray => {
                take(self);
                match self.find(BarItem::Tray) {
                    Some((p, at)) => self.part(p).insert(at + 1, item),
                    None => self.right.insert(0, item),
                }
            }
            // Out of the clock: beside it, in the clock's part.
            BarEdit::OtherSide if part == BarPart::Clock => {
                take(self);
                match self.find(BarItem::Clock) {
                    Some((p, at)) => self.part(p).insert(at + 1, item),
                    None => self.right.insert(0, item),
                }
            }
            BarEdit::OtherSide => {
                take(self);
                match part {
                    BarPart::Left => self.right.insert(0, item),
                    _ => self.left.push(item),
                }
            }
            BarEdit::Center if part != BarPart::Center => {
                take(self);
                match part {
                    BarPart::Left => self.center.insert(0, item),
                    _ => self.center.push(item),
                }
            }
            BarEdit::Left if i > 0 => self.part(part).swap(i, i - 1),
            BarEdit::Left => match part {
                BarPart::Center => {
                    take(self);
                    self.left.push(item);
                }
                BarPart::Right => {
                    take(self);
                    self.center.push(item);
                }
                BarPart::Left | BarPart::Clock | BarPart::Tray => {}
            },
            BarEdit::Right if i + 1 < len => self.part(part).swap(i, i + 1),
            BarEdit::Right => match part {
                BarPart::Left => {
                    take(self);
                    self.center.insert(0, item);
                }
                BarPart::Center => {
                    take(self);
                    self.right.insert(0, item);
                }
                BarPart::Right | BarPart::Clock | BarPart::Tray => {}
            },
            BarEdit::Center => {}
        }
    }

    /// Adds `item` (if missing) to `part`: at the inner end of a side, at
    /// the end of the center.
    pub fn add(&mut self, item: BarItem, part: BarPart) {
        if self.find(item).is_some() {
            return;
        }
        match part {
            BarPart::Left => self.left.push(item),
            BarPart::Center => self.center.push(item),
            BarPart::Right => self.right.insert(0, item),
            BarPart::Clock if item.joins_clock() => self.clock_with.push(item),
            BarPart::Tray if item.joins_tray() => {
                self.tray_items.push(item);
                self.ensure_tray();
            }
            BarPart::Clock | BarPart::Tray => {}
        }
    }

    /// Puts the tray on the bar, before the clock, when it is missing: the
    /// drawer opens from its arrow.
    fn ensure_tray(&mut self) {
        if self.find(BarItem::Tray).is_some() {
            return;
        }
        match self.find(BarItem::Clock) {
            Some((part, at)) => self.part(part).insert(at, BarItem::Tray),
            None => self.right.insert(0, BarItem::Tray),
        }
    }

    /// Items in no part.
    pub fn unused(&self) -> Vec<BarItem> {
        BarItem::ALL.into_iter().filter(|i| self.find(*i).is_none()).collect()
    }

    /// The `GetDateFormat` picture of the clock's date, or `None` when the
    /// clock shows no date. `clock_format`, when set, is used as it is.
    pub fn date_picture(&self) -> Option<String> {
        let custom = self.clock_format.trim();
        if !custom.is_empty() {
            return Some(custom.to_string());
        }
        let long = self.clock_long_names;
        let parts: Vec<&str> = [
            (self.clock_weekday, if long { "dddd" } else { "ddd" }),
            (self.clock_day, "d"),
            (self.clock_month, if long { "MMMM" } else { "MMM" }),
            (self.clock_year, "yyyy"),
        ]
        .into_iter()
        .filter_map(|(on, pic)| on.then_some(pic))
        .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// The `GetTimeFormat` picture of the clock's time.
    pub fn time_picture(&self) -> &'static str {
        match (self.clock_hours, self.show_seconds) {
            (ClockHours::H24, false) => "HH:mm",
            (ClockHours::H24, true) => "HH:mm:ss",
            (ClockHours::H12, false) => "h:mm tt",
            (ClockHours::H12, true) => "h:mm:ss tt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    /// Kinds searched when the query has no prefix. Remove one to leave it
    /// out of normal searches; it stays reachable with its prefix.
    pub default_kinds: Vec<Kind>,
    /// Folders indexed for files and folders. Empty means the user folders
    /// (Desktop, Documents, Downloads, Pictures, Music, Videos).
    pub file_roots: Vec<String>,
    /// Folder names skipped anywhere in the tree.
    pub exclude_dirs: Vec<String>,
    /// File extensions skipped (without the dot).
    pub exclude_extensions: Vec<String>,
    pub max_results: usize,
    /// Upper bound on indexed files and folders, to cap memory use.
    pub max_indexed: usize,
    /// Extra shortcut that opens the launcher, like `"Alt+Space"`. Empty
    /// for none.
    pub hotkey: String,
    /// Offer a web search for the query as the last row.
    pub web_search: bool,
    /// Search address; `{query}` is replaced by the typed text.
    pub search_url: String,
    /// Show recently opened files (from Windows' Recent items) when the
    /// search box is empty, and rank them higher while typing.
    pub recent_files: bool,
    pub width: f32,
    pub tint: String,
    pub tint_opacity: f32,
    pub corner_radius: f32,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            default_kinds: Kind::SEARCH.to_vec(),
            file_roots: Vec::new(),
            exclude_dirs: [
                "node_modules",
                ".git",
                ".svn",
                ".hg",
                "target",
                "__pycache__",
                ".venv",
                "venv",
                ".cache",
                "$RECYCLE.BIN",
                "AppData",
            ]
            .map(String::from)
            .to_vec(),
            exclude_extensions: ["tmp", "temp", "lnk", "ini", "db", "log"].map(String::from).to_vec(),
            max_results: 8,
            max_indexed: 200_000,
            hotkey: String::new(),
            web_search: true,
            search_url: "https://www.google.com/search?q={query}".into(),
            recent_files: true,
            width: 640.0,
            tint: "#14161B".into(),
            tint_opacity: 0.62,
            corner_radius: 16.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinnedApp {
    /// Executable path (or any file Windows knows how to open).
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A dock entry that is not an app: kept in `pinned` with a path such as
/// `lunar:spacer:1`, so it moves and leaves the dock like a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockTile {
    /// An empty slot, like the spacers of the macOS dock.
    Spacer,
    /// A slot with a thin line, to split apps into groups.
    Separator,
    /// The weather now, from the widgets.
    Weather,
    /// The focus timer: its countdown while it runs.
    Focus,
    /// A group of apps under one icon, opened as a small dock of its own
    /// (see [`DockGroup`]).
    Group,
    /// The time and date.
    Clock,
}

impl DockTile {
    fn prefix(self) -> &'static str {
        match self {
            DockTile::Spacer => "lunar:spacer:",
            DockTile::Separator => "lunar:separator:",
            DockTile::Weather => "lunar:weather:",
            DockTile::Focus => "lunar:focus:",
            DockTile::Group => "lunar:group:",
            DockTile::Clock => "lunar:clock:",
        }
    }

    /// A small widget (weather, focus) rather than a spacer or separator.
    pub fn is_widget(self) -> bool {
        matches!(self, DockTile::Weather | DockTile::Focus | DockTile::Clock)
    }
}

impl PinnedApp {
    /// The tile this entry stands for, if it is one.
    pub fn tile(&self) -> Option<DockTile> {
        tile_of(&self.path)
    }

    /// A new tile entry, numbered after the ones already in `pinned`.
    pub fn new_tile(kind: DockTile, pinned: &[PinnedApp]) -> PinnedApp {
        let next = pinned
            .iter()
            .filter_map(|p| {
                p.path.rsplit_once(':').filter(|_| p.tile().is_some()).and_then(|(_, n)| n.parse::<u32>().ok())
            })
            .max()
            .map_or(1, |n| n + 1);
        PinnedApp { path: format!("{}{next}", kind.prefix()), args: None, name: None }
    }

    /// Whether windows grouped under `app_key` (a lowercase executable
    /// path) belong to this pin. Besides the same path, a Windows stub such
    /// as `C:\Windows\System32\notepad.exe` or an app execution alias in
    /// `...\Microsoft\WindowsApps` matches the packaged app it starts
    /// (`...\WindowsApps\Microsoft.WindowsNotepad_...\Notepad.exe`).
    pub fn matches(&self, app_key: &str) -> bool {
        let pinned = self.path.replace('/', "\\").to_lowercase();
        if pinned == app_key {
            return true;
        }
        let file = |p: &str| p.rsplit('\\').next().unwrap_or("").to_string();
        let stub = pinned.starts_with(&windows_dir()) || pinned.contains("\\microsoft\\windowsapps\\");
        stub && pinned.ends_with(".exe") && app_key.contains("\\windowsapps\\") && file(&pinned) == file(app_key)
    }

    /// Like [`matches`](Self::matches), and also for an app pinned from
    /// "All apps" (`shell:AppsFolder\<AppUserModelID>`): its windows match
    /// by their AppUserModelID, or by the package they run from, so a
    /// packaged app such as a Store app is one dock item, pinned or open.
    pub fn matches_window(&self, app_key: &str, app_id: Option<&str>) -> bool {
        if self.matches(app_key) {
            return true;
        }
        let Some(aumid) =
            self.path.get(..17).filter(|p| p.eq_ignore_ascii_case("shell:AppsFolder\\")).map(|_| &self.path[17..])
        else {
            return false;
        };
        if app_id.is_some_and(|id| id.eq_ignore_ascii_case(aumid)) {
            return true;
        }
        let pinned_family = aumid.split_once('!').map(|(f, _)| f);
        pinned_family.zip(package_family(app_key)).is_some_and(|(p, w)| p.eq_ignore_ascii_case(&w))
    }
}

/// Package family name (`Name_PublisherId`) of an executable installed by a
/// package under `...\WindowsApps\<Name>_<Version>_<Arch>_<Resource>_<PublisherId>\`.
pub fn package_family(exe: &str) -> Option<String> {
    let lower = exe.to_ascii_lowercase();
    let at = lower.find("\\windowsapps\\")? + "\\windowsapps\\".len();
    let folder = exe[at..].split(['\\', '/']).next()?;
    let parts: Vec<&str> = folder.split('_').collect();
    match parts.as_slice() {
        // Full package name; its resource id may be empty.
        [name, _version, _arch, .., publisher] if parts.len() >= 4 && !name.is_empty() && !publisher.is_empty() => {
            Some(format!("{name}_{publisher}"))
        }
        // App execution aliases sit in a folder named by the family.
        [name, publisher] if !name.is_empty() && !publisher.is_empty() && exe[at..].contains(['\\', '/']) => {
            Some(format!("{name}_{publisher}"))
        }
        _ => None,
    }
}

/// The tile a pinned path (any case) stands for, if it is one.
pub fn tile_of(path: &str) -> Option<DockTile> {
    let path = path.to_ascii_lowercase();
    [DockTile::Spacer, DockTile::Separator, DockTile::Weather, DockTile::Focus, DockTile::Group, DockTile::Clock]
        .into_iter()
        .find(|t| path.starts_with(t.prefix()))
}

/// Lowercase Windows folder with a trailing backslash.
fn windows_dir() -> String {
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    format!("{}\\", dir.trim_end_matches('\\'))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Settings format version, used to migrate files written by older
    /// builds. Missing in files older than version 2.
    #[serde(default)]
    pub version: u32,
    pub shell: ShellConfig,
    pub theme: ThemeConfig,
    pub wallpaper: WallpaperConfig,
    pub screensaver: ScreensaverConfig,
    pub lockscreen: LockScreenConfig,
    pub dock: DockConfig,
    pub topbar: TopBarConfig,
    pub island: IslandConfig,
    pub clipboard: ClipboardConfig,
    pub converter: ConverterConfig,
    pub widgets: WidgetsConfig,
    pub controls: ControlsConfig,
    pub launcher: LauncherConfig,
    pub start: StartConfig,
    pub pinned: Vec<PinnedApp>,
    /// The apps of each group tile on the dock.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<DockGroup>,
}

/// A group of apps on the dock: one icon (a `lunar:group:N` pin) that
/// opens its apps in a small dock of their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockGroup {
    /// The pin's path, such as `lunar:group:3`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub apps: Vec<PinnedApp>,
}

impl Config {
    /// The group a `lunar:group:N` pin stands for.
    pub fn group(&self, id: &str) -> Option<&DockGroup> {
        self.groups.iter().find(|g| g.id.eq_ignore_ascii_case(id))
    }

    /// Adds a new, empty group to the dock after pin `at` (or at the end)
    /// and returns its id. Groups are named "Group 1", "Group 2", ...
    /// after `word` in the interface language.
    pub fn new_group(&mut self, at: Option<usize>, word: &str) -> String {
        let pin = PinnedApp::new_tile(DockTile::Group, &self.pinned);
        let id = pin.path.clone();
        let n = (1..).find(|n| !self.groups.iter().any(|g| g.name == format!("{word} {n}"))).unwrap_or(1);
        self.groups.push(DockGroup { id: id.clone(), name: format!("{word} {n}"), apps: Vec::new() });
        let at = at.map_or(self.pinned.len(), |i| (i + 1).min(self.pinned.len()));
        self.pinned.insert(at, pin);
        id
    }

    /// Moves the pinned app at `path` into group `id` (out of the dock's
    /// own pins); an app not pinned is added to the group as it is.
    pub fn add_to_group(&mut self, id: &str, app: PinnedApp) {
        let key = app.path.to_lowercase();
        self.pinned.retain(|p| p.path.to_lowercase() != key);
        if let Some(g) = self.groups.iter_mut().find(|g| g.id.eq_ignore_ascii_case(id)) {
            if !g.apps.iter().any(|a| a.path.to_lowercase() == key) {
                g.apps.push(app);
            }
        }
    }

    /// Takes app `n` out of group `id` and pins it on the dock right after
    /// the group.
    pub fn take_from_group(&mut self, id: &str, n: usize) {
        let Some(g) = self.groups.iter_mut().find(|g| g.id.eq_ignore_ascii_case(id)) else { return };
        if n >= g.apps.len() {
            return;
        }
        let app = g.apps.remove(n);
        let at = self.pinned.iter().position(|p| p.path.eq_ignore_ascii_case(id)).map_or(self.pinned.len(), |i| i + 1);
        self.pinned.insert(at, app);
    }

    /// Removes group `id` from the dock; its apps go back on the dock in
    /// its place.
    pub fn remove_group(&mut self, id: &str) {
        let apps = self
            .groups
            .iter()
            .position(|g| g.id.eq_ignore_ascii_case(id))
            .map(|i| self.groups.remove(i).apps)
            .unwrap_or_default();
        if let Some(at) = self.pinned.iter().position(|p| p.path.eq_ignore_ascii_case(id)) {
            self.pinned.remove(at);
            for (k, app) in apps.into_iter().enumerate() {
                self.pinned.insert(at + k, app);
            }
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            shell: ShellConfig::default(),
            theme: ThemeConfig::default(),
            wallpaper: WallpaperConfig::default(),
            screensaver: ScreensaverConfig::default(),
            lockscreen: LockScreenConfig::default(),
            dock: DockConfig::default(),
            topbar: TopBarConfig::default(),
            island: IslandConfig::default(),
            clipboard: ClipboardConfig::default(),
            converter: ConverterConfig::default(),
            widgets: WidgetsConfig::default(),
            controls: ControlsConfig::default(),
            launcher: LauncherConfig::default(),
            start: StartConfig::default(),
            pinned: vec![
                PinnedApp { path: r"C:\Windows\explorer.exe".into(), args: None, name: Some("File Explorer".into()) },
                PinnedApp { path: r"C:\Windows\System32\notepad.exe".into(), args: None, name: Some("Notepad".into()) },
            ],
            groups: Vec::new(),
        }
    }
}

/// Current settings format version. See [`Config::migrate`].
pub const CONFIG_VERSION: u32 = 5;

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "could not read settings: {e}"),
            ConfigError::Parse(e) => write!(f, "invalid config.toml: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let mut cfg: Config = toml::from_str(text).map_err(ConfigError::Parse)?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config sempre serializa")
    }

    /// Reads the file; creates it with defaults if it does not exist.
    pub fn load_or_create(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut cfg = Self::from_toml(&text)?;
                if cfg.migrate() {
                    log::info!("settings migrated to version {CONFIG_VERSION}");
                    cfg.save(path)?;
                }
                Ok(cfg)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let cfg = Config::default();
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(ConfigError::Io)?;
                }
                std::fs::write(path, cfg.to_toml()).map_err(ConfigError::Io)?;
                Ok(cfg)
            }
            Err(e) => Err(ConfigError::Io(e)),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(ConfigError::Io)?;
        }
        std::fs::write(path, self.to_toml()).map_err(ConfigError::Io)
    }

    /// Updates settings written by older builds whose old defaults are now
    /// wrong. Returns true if anything changed (the file should be saved).
    pub fn migrate(&mut self) -> bool {
        if self.version >= CONFIG_VERSION {
            return false;
        }
        if self.version < 2 {
            // Version 1 defaults: the dock reserved screen space, so maximized
            // windows stopped above it, and the Windows key opened Start.
            self.dock.reserve_space = false;
            if self.shell.win_key == WinKeyAction::Start {
                self.shell.win_key = WinKeyAction::Launcher;
            }
        }
        if self.version < 3 {
            // Version 3 brought the item that removes devices safely. Files
            // that list the bar's items would never show it.
            let t = &mut self.topbar;
            if t.find(BarItem::Eject).is_none() {
                match t.find(BarItem::Tray) {
                    Some((part, at)) => t.part(part).insert(at, BarItem::Eject),
                    None => t.right.insert(0, BarItem::Eject),
                }
            }
        }
        if self.version < 4 {
            // Version 4 brought the battery. Files that list the bar's items
            // would never show it.
            let t = &mut self.topbar;
            if t.find(BarItem::Battery).is_none() {
                match t.find(BarItem::Quick) {
                    Some((part, at)) => t.part(part).insert(at, BarItem::Battery),
                    None => t.right.insert(0, BarItem::Battery),
                }
            }
        }
        if self.version < 5 {
            // Version 5 keeps the brightness in the control center: the item
            // leaves the bar once, and can be added again in Settings.
            self.topbar.edit(BarItem::Brightness, BarEdit::Remove);
        }
        self.version = CONFIG_VERSION;
        true
    }

    /// Clamps values to safe ranges so the layout never breaks.
    pub fn sanitize(&mut self) {
        self.wallpaper.speed =
            if self.wallpaper.speed.is_finite() { self.wallpaper.speed.clamp(0.25, 4.0) } else { 1.0 };
        self.screensaver.minutes = self.screensaver.minutes.clamp(1, 60);
        self.theme.glass = if self.theme.glass.is_finite() { self.theme.glass.clamp(0.2, 2.0) } else { 1.0 };
        self.start.sanitize();
        self.controls.sanitize();
        let d = &mut self.dock;
        d.icon_size = d.icon_size.clamp(16.0, 256.0);
        d.spacing = d.spacing.clamp(0.0, 64.0);
        d.padding = d.padding.clamp(0.0, 64.0);
        d.margin = d.margin.clamp(0.0, 128.0);
        d.magnification = d.magnification.clamp(1.0, 3.0);
        d.magnify_range = d.magnify_range.clamp(0.5, 8.0);
        d.corner_radius = d.corner_radius.clamp(0.0, 128.0);
        d.tint_opacity = d.tint_opacity.clamp(0.0, 1.0);
        d.edge_light = d.edge_light.clamp(0.0, 1.0);
        d.animation_ms = d.animation_ms.clamp(0, 1000);
        d.scale = if d.scale.is_finite() { d.scale.clamp(0.5, 2.0) } else { 1.0 };
        d.autohide_delay_ms = d.autohide_delay_ms.clamp(0, 5000);
        // Each bar item at most once: the left part wins, then the center.
        let t = &mut self.topbar;
        let mut seen = Vec::new();
        t.clock_with.retain(|item| item.joins_clock());
        t.tray_items.retain(|item| item.joins_tray());
        for list in [&mut t.left, &mut t.center, &mut t.right, &mut t.clock_with, &mut t.tray_items] {
            list.retain(|item| {
                let fresh = !seen.contains(item);
                seen.push(*item);
                fresh
            });
        }
        self.clipboard.max_items = self.clipboard.max_items.clamp(10, 5000);
        self.converter.jpeg_quality = self.converter.jpeg_quality.clamp(0.1, 1.0);
        self.converter.radius = self.converter.radius.clamp(100.0, 260.0);
        let w = &mut self.widgets;
        w.weather_minutes = w.weather_minutes.clamp(10, 240);
        w.focus_minutes = w.focus_minutes.clamp(1, 180);
        w.photo_minutes = w.photo_minutes.clamp(1, 1440);
        w.short_break_minutes = w.short_break_minutes.clamp(1, 60);
        w.long_break_minutes = w.long_break_minutes.clamp(1, 120);
        w.long_break_every = w.long_break_every.clamp(1, 12);
        let i = &mut self.island;
        i.tint_opacity = i.tint_opacity.clamp(0.0, 1.0);
        i.expanded_width = i.expanded_width.clamp(300.0, 640.0);
        i.volume_step = i.volume_step.clamp(0.005, 0.2);
        i.notification_seconds = i.notification_seconds.clamp(1.0, 30.0);
        let t = &mut self.topbar;
        t.height = t.height.clamp(20.0, 64.0);
        t.tint_opacity = t.tint_opacity.clamp(0.0, 1.0);
        t.edge_light = t.edge_light.clamp(0.0, 1.0);
        let l = &mut self.launcher;
        l.max_results = l.max_results.clamp(1, 20);
        l.max_indexed = l.max_indexed.clamp(1_000, 2_000_000);
        l.width = l.width.clamp(360.0, 1600.0);
        l.tint_opacity = l.tint_opacity.clamp(0.0, 1.0);
        l.corner_radius = l.corner_radius.clamp(0.0, 64.0);
    }
}

/// Parses "#RRGGBB" or "#AARRGGBB" into (a, r, g, b). Invalid colors become dark gray.
pub fn parse_color(hex: &str) -> (u8, u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2).unwrap_or("zz"), 16).ok();
    let parsed = match s.len() {
        6 => byte(0).zip(byte(2)).zip(byte(4)).map(|((r, g), b)| (255, r, g, b)),
        8 => byte(0).zip(byte(2)).zip(byte(4)).zip(byte(6)).map(|(((a, r), g), b)| (a, r, g, b)),
        _ => None,
    };
    parsed.unwrap_or((255, 0x16, 0x18, 0x1D))
}

/// `%APPDATA%\Lunar`, or `./Lunar` when the variable is missing.
pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("Lunar")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// Launcher usage history, next to the settings file.
pub fn history_path() -> PathBuf {
    config_dir().join("launcher_history.toml")
}

/// The commands run with Win+R. Local for the same reason as the clipboard.
pub fn run_history_path() -> PathBuf {
    clipboard_path().with_file_name("run_history.toml")
}

/// `%LOCALAPPDATA%\Lunar\clipboard.toml`: saved clipboard items. Kept with
/// local (not roaming) data because it can hold private text.
pub fn clipboard_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Lunar")
        .join("clipboard.toml")
}

/// `%APPDATA%\Lunar\widgets.toml`: tasks, note, kanban cards, weather place.
pub fn widgets_path() -> PathBuf {
    config_dir().join("widgets.toml")
}

/// `%LOCALAPPDATA%\Lunar\logs`.
pub fn log_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("Lunar").join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_center_buttons_are_chosen_and_ordered() {
        let mut c = ControlsConfig::default();
        c.toggle(QuickTile::DarkMode);
        c.toggle(QuickTile::Hotspot);
        assert_eq!(c.tiles, vec![QuickTile::Airplane, QuickTile::Quiet, QuickTile::DarkMode]);
        c.shift(QuickTile::DarkMode, -1);
        c.shift(QuickTile::Airplane, -1);
        assert_eq!(c.tiles, vec![QuickTile::Airplane, QuickTile::DarkMode, QuickTile::Quiet]);
        let mut d: Config = toml::from_str("[controls]\ntiles = [\"quiet\", \"keep_awake\", \"quiet\"]").unwrap();
        d.controls.sanitize();
        assert_eq!(d.controls.tiles, vec![QuickTile::Quiet, QuickTile::KeepAwake]);
    }

    #[test]
    fn default_roundtrips_through_toml() {
        let cfg = Config::default();
        let back = Config::from_toml(&cfg.to_toml()).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn apps_move_in_and_out_of_dock_groups() {
        let pin = |p: &str| PinnedApp { path: p.into(), args: None, name: None };
        let mut cfg = Config { pinned: vec![pin("a.exe"), pin("b.exe"), pin("c.exe")], ..Default::default() };
        let id = cfg.new_group(Some(0), "Group");
        assert_eq!(cfg.pinned[1].path, id);
        assert_eq!(cfg.group(&id).unwrap().name, "Group 1");
        cfg.add_to_group(&id, pin("B.exe"));
        cfg.add_to_group(&id, pin("c.exe"));
        assert_eq!(cfg.pinned.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), vec!["a.exe", id.as_str()]);
        assert_eq!(cfg.group(&id).unwrap().apps.len(), 2);
        cfg.take_from_group(&id, 0);
        assert_eq!(cfg.pinned[2].path, "B.exe");
        // A second group gets the next name; removing one puts its apps back.
        let other = cfg.new_group(None, "Group");
        assert_eq!(cfg.group(&other).unwrap().name, "Group 2");
        cfg.remove_group(&id);
        assert!(cfg.group(&id).is_none());
        assert!(cfg.pinned.iter().any(|p| p.path == "c.exe"));
        let back = Config::from_toml(&cfg.to_toml()).unwrap();
        assert_eq!(back.groups, cfg.groups);
    }

    #[test]
    fn items_join_and_leave_the_clock() {
        let mut t =
            TopBarConfig { right: vec![BarItem::Weather, BarItem::Clock, BarItem::Quick], ..Default::default() };
        t.edit(BarItem::Weather, BarEdit::IntoClock);
        assert_eq!(t.clock_with, vec![BarItem::Weather]);
        assert_eq!(t.right, vec![BarItem::Clock, BarItem::Quick]);
        assert!(!t.unused().contains(&BarItem::Weather));
        // The clock and the tray never join it.
        t.edit(BarItem::Quick, BarEdit::IntoClock);
        t.edit(BarItem::Clock, BarEdit::IntoClock);
        assert_eq!(t.clock_with, vec![BarItem::Weather, BarItem::Quick]);
        // Leaving puts it right after the clock.
        t.edit(BarItem::Weather, BarEdit::OtherSide);
        assert_eq!(t.right, vec![BarItem::Clock, BarItem::Weather]);
        assert_eq!(t.clock_with, vec![BarItem::Quick]);
        let cfg = Config::from_toml("[topbar]\nright = [\"clock\"]\nclock_with = [\"agenda\", \"tray\", \"clock\"]\n")
            .unwrap();
        assert_eq!(cfg.topbar.clock_with, vec![BarItem::Agenda]);
    }

    #[test]
    fn items_wait_in_the_tray_drawer() {
        use BarItem::*;
        let mut t = TopBarConfig { right: vec![Clipboard, Tray, Clock, Quick], ..Default::default() };
        t.edit(Clipboard, BarEdit::IntoTray);
        assert_eq!((t.right.clone(), t.tray_items.clone()), (vec![Tray, Clock, Quick], vec![Clipboard]));
        assert!(!t.unused().contains(&Clipboard));
        // The clock and the tray itself never go in.
        t.edit(Clock, BarEdit::IntoTray);
        t.edit(Tray, BarEdit::IntoTray);
        assert_eq!(t.tray_items, vec![Clipboard]);
        // Off the bar straight from the drawer, and added back.
        t.edit(Clipboard, BarEdit::Remove);
        assert_eq!((t.tray_items.len(), t.unused().contains(&Clipboard)), (0, true));
        t.add(Clipboard, BarPart::Tray);
        assert_eq!(t.tray_items, vec![Clipboard]);
        // Back on the bar: right after the tray.
        t.edit(Clipboard, BarEdit::OtherSide);
        assert_eq!((t.right.clone(), t.tray_items.len()), (vec![Tray, Clipboard, Clock, Quick], 0));
        // Without a tray on the bar, one comes with the drawer.
        t.edit(Tray, BarEdit::Remove);
        t.edit(Quick, BarEdit::IntoTray);
        assert_eq!(t.right, vec![Clipboard, Tray, Clock]);
        // Removing the tray gives its items back.
        t.edit(Clipboard, BarEdit::IntoTray);
        t.edit(Tray, BarEdit::Remove);
        assert_eq!((t.right.clone(), t.tray_items.len()), (vec![Quick, Clipboard, Clock], 0));
        let cfg = Config::from_toml("[topbar]\nright = [\"quick\"]\ntray_items = [\"quick\", \"clock\", \"disk\"]\n");
        assert_eq!(cfg.unwrap().topbar.tray_items, vec![Disk]);
    }

    #[test]
    fn version_2_files_get_the_eject_item_once() {
        let mut cfg = Config::from_toml("version = 2\n[topbar]\nright = [\"tray\", \"clock\", \"quick\"]\n").unwrap();
        assert!(cfg.migrate());
        // Version 4 adds the battery too.
        assert_eq!(
            cfg.topbar.right,
            vec![BarItem::Eject, BarItem::Tray, BarItem::Clock, BarItem::Battery, BarItem::Quick]
        );
        // Removed by the user: it stays removed.
        cfg.topbar.edit(BarItem::Eject, BarEdit::Remove);
        let mut back = Config::from_toml(&cfg.to_toml()).unwrap();
        assert!(!back.migrate());
        assert!(back.topbar.unused().contains(&BarItem::Eject));
    }

    #[test]
    fn version_3_files_get_the_battery_once() {
        let mut cfg = Config::from_toml("version = 3\n[topbar]\nright = [\"clock\", \"quick\"]\n").unwrap();
        assert!(cfg.migrate());
        assert_eq!(cfg.topbar.right, vec![BarItem::Clock, BarItem::Battery, BarItem::Quick]);
        // Removed by the user: it stays removed.
        cfg.topbar.edit(BarItem::Battery, BarEdit::Remove);
        let mut back = Config::from_toml(&cfg.to_toml()).unwrap();
        assert!(!back.migrate());
        assert!(back.topbar.unused().contains(&BarItem::Battery));
    }

    #[test]
    fn version_4_files_lose_the_brightness_item_once() {
        let text = "version = 4\n[topbar]\nright = [\"brightness\", \"battery\", \"quick\"]\n";
        let mut cfg = Config::from_toml(text).unwrap();
        assert!(cfg.migrate());
        assert_eq!(cfg.topbar.right, vec![BarItem::Battery, BarItem::Quick]);
        // Kept in the tray drawer: out of there too.
        let text = "version = 4\n[topbar]\nright = [\"tray\"]\ntray_items = [\"brightness\"]\n";
        let mut cfg = Config::from_toml(text).unwrap();
        assert!(cfg.migrate());
        assert!(cfg.topbar.tray_items.is_empty());
        // Added again by the user: it stays.
        cfg.topbar.add(BarItem::Brightness, BarPart::Right);
        let mut back = Config::from_toml(&cfg.to_toml()).unwrap();
        assert!(!back.migrate());
        assert!(back.topbar.find(BarItem::Brightness).is_some());
    }

    #[test]
    fn partial_file_fills_defaults() {
        let cfg =
            Config::from_toml("[topbar]\nleft = [\"clock\", \"stats\", \"clock\"]\nright = [\"stats\", \"disk\"]\n")
                .unwrap();
        assert_eq!(cfg.topbar.left, vec![BarItem::Clock, BarItem::Stats]);
        assert_eq!(cfg.topbar.right, vec![BarItem::Disk]);
        assert_eq!(Config::default().topbar.right.last(), Some(&BarItem::Notifications));
        let cfg = Config::from_toml("[dock]\nposition = \"left\"\n").unwrap();
        assert_eq!(cfg.dock.position, DockPosition::Left);
        assert_eq!(cfg.dock.icon_size, DockConfig::default().icon_size);
        assert_eq!(cfg.shell.win_key, WinKeyAction::Launcher);
        assert_eq!(cfg.launcher.default_kinds.len(), 5);
    }

    #[test]
    fn subtle_highlight_grows_less_and_reaches_less() {
        assert_eq!(Highlight::Magnify.max_scale(1.6), 1.6);
        assert!((Highlight::Subtle.max_scale(1.6) - 1.2).abs() < 1e-6);
        assert_eq!(Highlight::Subtle.max_scale(3.0), 1.25);
        assert_eq!(Highlight::Windows.max_scale(1.6), 1.0);
        assert_eq!(Highlight::Subtle.range(2.5), 1.6);
        assert!(Highlight::Subtle.magnifies() && !Highlight::Windows.magnifies());
    }

    #[test]
    fn dock_tiles_get_unique_paths() {
        let mut pinned = Config::default().pinned;
        assert!(pinned.iter().all(|p| p.tile().is_none()));
        let a = PinnedApp::new_tile(DockTile::Spacer, &pinned);
        assert_eq!(a.path, "lunar:spacer:1");
        pinned.push(a);
        let b = PinnedApp::new_tile(DockTile::Separator, &pinned);
        assert_eq!(b.path, "lunar:separator:2");
        assert_eq!(b.tile(), Some(DockTile::Separator));
        assert_eq!(tile_of("LUNAR:Spacer:7"), Some(DockTile::Spacer));
        assert!(!b.matches("lunar:separator:2x"));
        pinned.push(b);
        let w = PinnedApp::new_tile(DockTile::Weather, &pinned);
        assert_eq!(w.path, "lunar:weather:3");
        assert!(w.tile().is_some_and(DockTile::is_widget));
        assert_eq!(tile_of("lunar:focus:4"), Some(DockTile::Focus));
        assert!(!DockTile::Spacer.is_widget());
    }

    #[test]
    fn widgets_place_round_trips() {
        let mut cfg =
            WidgetsConfig { side: PanelSide::Right, desktop_x: Some(40), desktop_y: Some(-2), ..Default::default() };
        cfg.tint = "plum".into();
        let text = toml::to_string(&cfg).unwrap();
        let back: WidgetsConfig = toml::from_str(&text).unwrap();
        assert_eq!(back, cfg);
        let old: WidgetsConfig = toml::from_str("enabled = true").unwrap();
        assert_eq!((old.side, old.desktop_x, old.tint.as_str()), (PanelSide::Left, None, "default"));
    }

    #[test]
    fn top_bar_items_move_across_the_three_parts() {
        use BarItem::*;
        let mut t =
            TopBarConfig { left: vec![Widgets, Stats], right: vec![Clock, Notifications], ..Default::default() };
        t.edit(Widgets, BarEdit::Right);
        assert_eq!(t.left, vec![Stats, Widgets]);
        // Past the inner end of the left part: into the center, then right.
        t.edit(Widgets, BarEdit::Right);
        assert_eq!((t.left.clone(), t.center.clone()), (vec![Stats], vec![Widgets]));
        t.edit(Widgets, BarEdit::Right);
        assert_eq!((t.center.clone(), t.right.clone()), (vec![], vec![Widgets, Clock, Notifications]));
        t.edit(Widgets, BarEdit::Left);
        t.edit(Widgets, BarEdit::Left);
        assert_eq!((t.left.clone(), t.right.clone()), (vec![Stats, Widgets], vec![Clock, Notifications]));
        t.edit(Notifications, BarEdit::Right);
        assert_eq!(t.right, vec![Clock, Notifications]);
        t.edit(Notifications, BarEdit::OtherSide);
        assert_eq!(t.left, vec![Stats, Widgets, Notifications]);
        t.edit(Clock, BarEdit::Center);
        assert_eq!((t.center.clone(), t.right.clone()), (vec![Clock], vec![]));
        t.edit(Stats, BarEdit::Remove);
        assert!(t.unused().contains(&Stats));
        t.add(Stats, BarPart::Right);
        assert_eq!(t.right, vec![Stats]);
        t.add(Stats, BarPart::Left);
        assert_eq!(t.left, vec![Widgets, Notifications]);
        t.add(Disk, BarPart::Center);
        assert_eq!(t.center, vec![Clock, Disk]);
    }

    #[test]
    fn clock_pictures_follow_the_options() {
        let mut t = TopBarConfig::default();
        assert_eq!(t.date_picture().as_deref(), Some("ddd d MMM"));
        assert_eq!(t.time_picture(), "HH:mm");
        t.clock_long_names = true;
        t.clock_year = true;
        t.clock_hours = ClockHours::H12;
        t.show_seconds = true;
        assert_eq!(t.date_picture().as_deref(), Some("dddd d MMMM yyyy"));
        assert_eq!(t.time_picture(), "h:mm:ss tt");
        (t.clock_weekday, t.clock_day, t.clock_month, t.clock_year) = (false, false, false, false);
        assert_eq!(t.date_picture(), None);
        t.clock_format = "dd/MM".into();
        assert_eq!(t.date_picture().as_deref(), Some("dd/MM"));
        let read: TopBarConfig = toml::from_str("clock_hours = \"12\"\ncenter = [\"clock\"]").unwrap();
        assert_eq!((read.clock_hours, read.center), (ClockHours::H12, vec![BarItem::Clock]));
        let island: IslandConfig = toml::from_str("media_place = \"widgets\"").unwrap();
        assert!(!island.media_place.in_bar() && island.media_place.in_widgets());
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let cfg = Config::from_toml("[dock]\nmagnification = 9.0\nicon_size = 2.0\n").unwrap();
        assert_eq!(cfg.dock.magnification, 3.0);
        assert_eq!(cfg.dock.icon_size, 16.0);
    }

    #[test]
    fn colors_parse() {
        assert_eq!(parse_color("#FF0080"), (255, 255, 0, 128));
        assert_eq!(parse_color("80102030"), (0x80, 0x10, 0x20, 0x30));
        assert_eq!(parse_color("nope"), (255, 0x16, 0x18, 0x1D));
    }

    #[test]
    fn version_1_files_are_migrated() {
        let mut cfg = Config::from_toml("[shell]\nwin_key = \"start\"\n[dock]\nreserve_space = true\n").unwrap();
        assert_eq!(cfg.version, 0);
        assert!(cfg.migrate());
        assert!(!cfg.dock.reserve_space);
        assert_eq!(cfg.shell.win_key, WinKeyAction::Launcher);
        assert_eq!(cfg.version, CONFIG_VERSION);
        assert!(!cfg.migrate());
    }

    #[test]
    fn current_files_keep_user_choices() {
        let text = format!("version = {CONFIG_VERSION}\n[shell]\nwin_key = \"start\"\n[dock]\nreserve_space = true\n");
        let mut cfg = Config::from_toml(&text).unwrap();
        assert!(!cfg.migrate());
        assert!(cfg.dock.reserve_space);
        assert_eq!(cfg.shell.win_key, WinKeyAction::Start);
    }

    #[test]
    fn pinned_stubs_match_packaged_apps() {
        let pin = |p: &str| PinnedApp { path: p.into(), args: None, name: None };
        let store = r"c:\program files\windowsapps\microsoft.windowsnotepad_11.2410.21.0_x64__8wekyb3d8bbwe\notepad\notepad.exe";
        assert!(pin(r"C:\Windows\System32\notepad.exe").matches(store));
        assert!(pin(r"C:\Users\ana\AppData\Local\Microsoft\WindowsApps\notepad.exe").matches(store));
        assert!(pin(r"C:\Windows\System32\notepad.exe").matches(r"c:\windows\system32\notepad.exe"));
        assert!(!pin(r"C:\Windows\System32\notepad.exe").matches(r"c:\tools\notepad.exe"));
        assert!(!pin(r"D:\Apps\notepad.exe").matches(store));
        assert!(!pin(r"C:\Windows\System32\calc.exe").matches(store));
    }

    #[test]
    fn apps_pinned_from_all_apps_match_their_windows() {
        let pin = |path: &str| PinnedApp { path: path.into(), args: None, name: None };
        let claude = pin(r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude");
        let exe = r"c:\program files\windowsapps\claude_1.0.3218.0_x64__pzs8sxrjxfjjc\app\claude.exe";
        assert!(claude.matches_window(exe, None));
        assert!(claude.matches_window(r"c:\tools\claude.exe", Some("claude_pzs8sxrjxfjjc!claude")));
        assert!(!claude.matches_window(r"c:\tools\claude.exe", None));
        assert!(!claude.matches_window(r"c:\program files\windowsapps\other_1.0.0.0_x64__pzs8sxrjxfjjc\o.exe", None));
        // A plain program pin still matches by path only.
        assert!(pin(r"C:\Apps\a.exe").matches_window(r"c:\apps\a.exe", None));
        assert!(!pin(r"C:\Apps\a.exe").matches_window(r"c:\apps\b.exe", Some("a")));
        assert_eq!(
            package_family(
                r"C:\Program Files\WindowsApps\OpenAI.ChatGPT-Desktop_1.2025.1.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe"
            ),
            Some("OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0".into())
        );
        assert_eq!(
            package_family(r"C:\Program Files\WindowsApps\Microsoft.UI.Xaml.2.8_8.0.0.0_x64__8wekyb3d8bbwe\a.dll"),
            Some("Microsoft.UI.Xaml.2.8_8wekyb3d8bbwe".into())
        );
        assert_eq!(package_family(r"c:\windows\notepad.exe"), None);
    }

    #[test]
    fn start_pins_of_an_earlier_build_become_favorites() {
        let cfg = Config::from_toml("[start]\npinned = ['a', 'b']\ncolumns = 6\n").unwrap();
        assert_eq!(cfg.start.collections[0].apps, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(cfg.start.collections.len(), 2);
        assert!(!cfg.to_toml().contains("pinned = ['a'"));
        let bad = Config::from_toml("[[start.collections]]\nname = ''\ncolor = 'red'\n").unwrap();
        assert_eq!(bad.start.collections[0].color, COLLECTION_COLORS[0]);
        assert_eq!(bad.start.collections[0].name, "1");
    }
}
