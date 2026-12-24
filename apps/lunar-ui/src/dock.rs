//! Dock state, layout and input handling.

use crate::previews::PreviewRequest;
use crate::stack_panel::{Action as StackAction, Cell as StackCell, Source as StackSource};
use crate::text::{BODY, STRONG};
use crate::window::request_exit;
use lunar_core::config::{
    self, Config, DockLayoutStyle, DockMode, DockPosition, DockShape, DockTile, Highlight, Indicator, PinnedApp,
    ThemeLook, WinKeyAction,
};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::layout::{self, DockLayout, DockMetrics, DragOutcome, ItemLayout};
use lunar_core::programs;
use shell_win::access::{self, Node, Role};
use shell_win::appbar::{AppBar, Edge};
use shell_win::dragdrop::{self, DropEvent, DropKind, ACCEPT, REFUSE};
use shell_win::frames::FrameClock;
use shell_win::monitors;
use shell_win::windows_list::{self, AppWindow};
use shell_win::{apps, icons, keyboard, launch, recycle, taskbar};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{h, Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey, HOT_KEY_MODIFIERS,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, IsIconic, IsZoomed, KillTimer, SetTimer,
    SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_APP,
};
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionBrush, CompositionColorBrush, CompositionSurfaceBrush, ContainerVisual,
    ImplicitAnimationCollection, SpriteVisual, Visual,
};

/// Posted by the keyboard hook when the Windows key is tapped alone.
pub const WM_WINKEY: u32 = WM_APP + 1;
/// AppBar notifications from the system.
pub const WM_APPBAR: u32 = WM_APP + 2;
/// Files dragged over the dock from other apps (see [`dragdrop`]).
pub const WM_DOCK_DROP: u32 = WM_APP + 4;
/// One display frame while the dock animates (see [`FrameClock`]).
pub const WM_DOCK_FRAME: u32 = WM_APP + 5;
/// A window finished moving (see `monitors::watch_moves`).
pub const WM_DOCK_MOVED: u32 = WM_APP + 6;
/// A window of another app moved, resized, appeared or closed (see
/// `desktop::watch_layout`); checked for overlap with the dock.
pub const WM_DOCK_LAYOUT: u32 = WM_APP + 7;

const TIMER_REFRESH: usize = 1;
pub const TIMER_WATCH: usize = 2;
/// Runs only while the mouse is over the dock: a safety net for missed leave events.
const TIMER_HOVER: usize = 3;
/// Shrinks the input region once the un-magnify animation has finished.
const TIMER_SHRINK: usize = 4;
/// Hover time before window previews appear.
const TIMER_PREVIEW: usize = 5;
/// Rest on another icon before open previews switch to it.
const PREVIEW_SWITCH_MS: u32 = 300;
/// Clears away the icons that finished leaving.
const TIMER_LEAVE: usize = 9;
/// One slow breath of the icon of an app that is starting, and how many
/// there are at most: with a window to wait for, and without one (a web
/// address, a document).
const LAUNCH_PULSE_MS: u32 = 900;
const LAUNCH_PULSES: (i32, i32) = (12, 3);
/// One flash of the dot of an app asking for attention.
const ATTENTION_PULSE_MS: u32 = 700;
const ATTENTION_PULSES: i32 = 4;
/// Dots under one icon, at most, and the space between them.
const MAX_DOTS: usize = 3;
const DOT_GAP: f32 = 3.0;
/// Room the divider adds to the space between two icons, in logical pixels.
const DIVIDER_ROOM: f32 = 6.0;
/// Hides the dock a moment after the pointer leaves, with `autohide`.
const TIMER_AUTOHIDE: usize = 6;
/// Checks whether a window overlaps the dock once window changes settle.
const TIMER_COVER: usize = 7;
const COVER_SETTLE_MS: u32 = 120;
/// Files held over an open app bring its window forward.
const TIMER_SPRING: usize = 8;
const SPRING_MS: u32 = 500;
/// Growth of the app icon that files are held over, with `highlight` set to
/// one of the magnifying effects.
const SPRING_SCALE: f32 = 1.2;
/// Width of the strip at the screen edge that brings a hidden dock back.
const REVEAL_STRIP: i32 = 2;
const HOVER_POLL_MS: u32 = 40;
const REFRESH_DELAY_MS: u32 = 60;
const WATCH_INTERVAL_MS: u32 = 2000;
const HOTKEY_EMERGENCY: i32 = 1;
const HOTKEY_LAUNCHER: i32 = 2;

const ABN_POSCHANGED: u32 = 1;
const ABN_FULLSCREENAPP: u32 = 2;

const CMD_PIN: usize = 1;
const CMD_CLOSE: usize = 2;
const CMD_NEW_WINDOW: usize = 3;
const CMD_EDIT_CONFIG: usize = 10;
const CMD_RELOAD: usize = 11;
const CMD_SETTINGS: usize = 13;
const CMD_QUIT: usize = 12;
const CMD_ADD_SPACER: usize = 14;
const CMD_ADD_SEPARATOR: usize = 15;
const CMD_OPEN_TRASH: usize = 16;
const CMD_EMPTY_TRASH: usize = 17;
const CMD_ADD_WEATHER: usize = 19;
const CMD_ADD_FOCUS: usize = 20;
/// A new, empty app group on the dock.
const CMD_ADD_GROUP: usize = 21;
/// A new group holding the app clicked.
const CMD_NEW_GROUP_WITH: usize = 22;
const CMD_UNGROUP: usize = 23;
const CMD_ADD_CLOCK: usize = 24;
/// "Add to group": this plus the group's index in the settings.
const CMD_GROUP: usize = 600;
/// Shows window n of the item (n up to [`CMD_WINDOW_MAX`]).
const CMD_WINDOW: usize = 400;
/// Closes window n of the item.
const CMD_CLOSE_ONE: usize = 500;
const CMD_WINDOW_MAX: usize = 50;
/// Items shown in a folder's stack.
const STACK_ITEMS: usize = 120;

/// A stack panel the dock asks the host to open.
pub struct StackRequest {
    pub title: String,
    pub source: StackSource,
    pub cells: Vec<StackCell>,
    pub by_name: bool,
    /// Items of the folder left out of the stack.
    pub more: usize,
    pub anchor: (i32, i32),
    pub side: DockPosition,
}

const DOT: f32 = 5.0;

const LABEL_FONT: &str = "Segoe UI Variable Text";
/// Label text size, horizontal and vertical padding, and gap to the icon,
/// in logical pixels.
const LABEL_SIZE: f32 = BODY;
const LABEL_PAD: (f32, f32) = (10.0, 5.0);
const LABEL_GAP: f32 = 6.0;
/// Room past each end of the plate, while hovered, for an end icon's name.
const LABEL_ROOM: f32 = 90.0;
/// Widest label on a side dock, in logical pixels.
const LABEL_MAX_WIDTH: f32 = 240.0;

/// Pointer travel, in logical pixels, before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 6.0;
/// How far beyond the dock, in logical pixels, a pinned icon must be pulled
/// to be removed.
const PULL_OUT: f32 = 24.0;

/// An icon pressed with the left button, possibly being dragged.
struct Press {
    index: usize,
    start: (i32, i32),
    dragging: bool,
    /// Pointer along the dock axis and its distance from the screen edge.
    main: f32,
    depth: f32,
    /// Foreground window when the press began; a change (Alt+Tab) cancels.
    foreground: isize,
}

/// Files from another app being dragged over the dock.
struct Incoming {
    paths: Vec<PathBuf>,
    /// Pointer along the dock axis, while over the dock.
    pos: Option<f32>,
    /// Over the Recycle Bin: dropping sends the files there.
    on_trash: bool,
    /// Key of the open app under the files: its window comes forward so they
    /// can be dropped in it.
    on_app: Option<String>,
}

/// The app name shown next to the icon under the cursor.
struct Label {
    /// A light hairline around the pill, so it stands out on dark windows.
    border: Rounded,
    bg: Rounded,
    text: SpriteVisual,
}

impl Label {
    /// Created on top of everything else in the window.
    fn new(comp: &Composition, win: &WindowRoot) -> Result<Self> {
        let c = &comp.compositor;
        let (edge, fill) = if ui_kit::ink::dark() {
            (argb(46, 0, 0, 0), argb(245, 250, 250, 252))
        } else {
            (argb(110, 255, 255, 255), argb(240, 52, 54, 62))
        };
        let border = Rounded::filled(c, &win.root, edge)?;
        let bg = Rounded::filled(c, &win.root, fill)?;
        let text = c.CreateSpriteVisual()?;
        win.root.Children()?.InsertAtTop(&text)?;
        let fade = anim::implicit_scalar(c, anim::FAST_MS, &["Opacity"])?;
        for v in [border.visual.cast::<Visual>()?, bg.visual.cast()?, text.cast()?] {
            v.SetImplicitAnimations(&fade)?;
        }
        let label = Self { border, bg, text };
        label.hide()?;
        Ok(label)
    }

    fn hide(&self) -> Result<()> {
        self.border.visual.SetOpacity(0.0)?;
        self.bg.visual.SetOpacity(0.0)?;
        self.text.SetOpacity(0.0)
    }
}
const DOT_ACTIVE: f32 = 14.0;
/// The line indicator: a running app's, the app in front's, and how thick.
const LINE: f32 = 14.0;
const LINE_ACTIVE: f32 = 26.0;
const LINE_THICK: f32 = 3.0;

/// How far the icon under the cursor rises with `highlight = "lift"`, as a
/// fraction of the icon size.
const LIFT: f32 = 0.22;
/// Scale of a pressed icon with the Windows hover effect.
const PRESS_DIP: f32 = 0.86;
/// Time constant of the glow following the cursor, in seconds.
const GLOW_FOLLOW: f32 = 0.03;
/// Time for Windows to apply a widened window region (about two frames).
const REGION_DELAY: std::time::Duration = std::time::Duration::from_millis(35);

/// Moves `value` toward `goal` by `k` (0 to 1), snapping when close.
/// Diagnostics switches read once from the environment:
/// `LUNAR_DOCK_TRACE=1` logs every animation frame, `LUNAR_DOCK_NO_REGION=1`
/// leaves the window region alone (clicks beside the dock are then caught).
fn env_flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v != "0")
}

thread_local! {
    static TRACE: bool = env_flag("LUNAR_DOCK_TRACE");
    static NO_REGION: bool = env_flag("LUNAR_DOCK_NO_REGION");
}

/// The dock item that opens the power menu (`dock.power_button`).
const POWER_KEY: &str = "lunar:power";
const TRASH_KEY: &str = "lunar:trash";
/// The Recycle Bin is asked whether it is empty at most this often.
const TRASH_POLL: Duration = Duration::from_secs(2);
/// A shortcut or app whose program was not found is looked up again after this.
const PIN_RETRY: Duration = Duration::from_secs(30);

/// Today's moon phase, in percent of a cycle.
fn moon_phase_now() -> u32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    (lunar_core::start::moon_phase(now as i64) * 100.0).round() as u32
}

/// The power button's icon: a rounded tile in `tile` color holding a 2 x 2
/// grid of white panes, as premultiplied BGRA pixels, `size` x `size`.
fn power_icon(size: u32, tile: (u8, u8, u8)) -> Vec<u8> {
    let n = size.max(8) as f32;
    let radius = n * 0.22;
    let (inner, gap) = (n * 0.46, n * 0.04);
    let pane = (inner - gap) / 2.0;
    let start = (n - inner) / 2.0;
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Distance outside the rounded tile, for a soft edge.
            let qx = (fx - n / 2.0).abs() - (n / 2.0 - radius);
            let qy = (fy - n / 2.0).abs() - (n / 2.0 - radius);
            let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let a = (0.5 - outside).clamp(0.0, 1.0);
            let in_pane = |v: f32| {
                let t = v - start;
                (0.0..pane).contains(&t) || (pane + gap..inner).contains(&t)
            };
            let white = in_pane(fx) && in_pane(fy);
            let (r, g, b) = if white { (255, 255, 255) } else { tile };
            let pm = |c: u8| (c as f32 * a).round() as u8;
            px.extend_from_slice(&[pm(b), pm(g), pm(r), (a * 255.0).round() as u8]);
        }
    }
    px
}

/// A dock separator: a thin rounded line across the middle of a square
/// `size` image, upright for a horizontal dock. Premultiplied BGRA.
fn separator_icon(size: u32, vertical_dock: bool, ink: (u8, u8, u8, u8)) -> Vec<u8> {
    let n = size.max(8) as f32;
    let (half_w, half_l) = ((n * 0.03).max(1.0), n * 0.30);
    let (r, g, b, alpha) = ink;
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5 - n / 2.0, y as f32 + 0.5 - n / 2.0);
            // Across and along the line.
            let (across, along) = if vertical_dock { (fy, fx) } else { (fx, fy) };
            // A capsule: distance to the segment minus its half width.
            let d = across.hypot((along.abs() - half_l).max(0.0)) - half_w;
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha as f32 / 255.0;
            let pm = |c: u8| (c as f32 * a).round() as u8;
            px.extend_from_slice(&[pm(b), pm(g), pm(r), (a * 255.0).round() as u8]);
        }
    }
    px
}

/// The newest `max` items of `folder` (hidden ones left out), newest first:
/// display name and path.
fn folder_entries(folder: &std::path::Path, max: usize, by_name: bool) -> (usize, Vec<(String, PathBuf)>) {
    let Ok(dir) = std::fs::read_dir(folder) else { return (0, Vec::new()) };
    let mut items: Vec<(std::time::SystemTime, String, PathBuf)> = dir
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter(|e| {
            use std::os::windows::fs::MetadataExt;
            const HIDDEN: u32 = 0x2;
            const SYSTEM: u32 = 0x4;
            e.metadata().is_ok_and(|m| m.file_attributes() & (HIDDEN | SYSTEM) == 0)
        })
        .map(|e| {
            let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            (modified, e.file_name().to_string_lossy().into_owned(), e.path())
        })
        .collect();
    // Sorted over the whole folder, then cut: "by name" starts at its
    // first name, not at the first name among the newest.
    if by_name {
        items.sort_by_key(|a| a.1.to_lowercase());
    } else {
        items.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    let total = items.len();
    items.truncate(max);
    (total, items.into_iter().map(|(_, name, path)| (name, path)).collect())
}

/// A group's icon: up to four of its apps' icons in a 2 × 2 grid on a
/// soft rounded plate, like a folder of apps on a phone. Premultiplied
/// BGRA, `size` square.
fn group_icon(size: u32, icons: &[shell_win::icons::IconPixels], plate: (u8, u8, u8, u8)) -> Vec<u8> {
    let n = size.max(8) as usize;
    let mut px = vec![0u8; n * n * 4];
    let nf = n as f32;
    // The plate: a rounded square, antialiased at its edge.
    let radius = nf * lunar_core::plate::BASE_RADIUS;
    let (pr, pg, pb, pa) = plate;
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (radius - fx).max(fx - (nf - radius)).max(0.0);
            let dy = (radius - fy).max(fy - (nf - radius)).max(0.0);
            let d = dx.hypot(dy) - radius;
            let a = (0.5 - d).clamp(0.0, 1.0) * pa as f32 / 255.0;
            let pm = |c: u8| (c as f32 * a).round() as u8;
            let o = (y * n + x) * 4;
            px[o..o + 4].copy_from_slice(&[pm(pb), pm(pg), pm(pr), (a * 255.0).round() as u8]);
        }
    }
    // The minis, scaled with a bilinear filter and laid over the plate.
    let mini = (nf * 0.36).round() as usize;
    let gap = nf * 0.08;
    let start = (nf - 2.0 * mini as f32 - gap) / 2.0;
    for (k, icon) in icons.iter().take(4).enumerate() {
        let (w, h) = (icon.width as usize, icon.height as usize);
        if w == 0 || h == 0 || icon.bgra.len() < w * h * 4 {
            continue;
        }
        let ox = (start + (k % 2) as f32 * (mini as f32 + gap)).round() as usize;
        let oy = (start + (k / 2) as f32 * (mini as f32 + gap)).round() as usize;
        for y in 0..mini {
            for x in 0..mini {
                let sx = ((x as f32 + 0.5) * w as f32 / mini as f32 - 0.5).clamp(0.0, (w - 1) as f32);
                let sy = ((y as f32 + 0.5) * h as f32 / mini as f32 - 0.5).clamp(0.0, (h - 1) as f32);
                let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
                let at = |xx: usize, yy: usize, c: usize| icon.bgra[(yy * w + xx) * 4 + c] as f32;
                let mut src = [0f32; 4];
                for (c, v) in src.iter_mut().enumerate() {
                    let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                    let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                    *v = top * (1.0 - ty) + bottom * ty;
                }
                let (dx, dy) = (ox + x, oy + y);
                if dx >= n || dy >= n {
                    continue;
                }
                let o = (dy * n + dx) * 4;
                let ia = src[3] / 255.0;
                for c in 0..4 {
                    let d = px[o + c] as f32;
                    px[o + c] = (src[c] + d * (1.0 - ia)).round().min(255.0) as u8;
                }
            }
        }
    }
    px
}

/// An app's icon pixels, from its path (or `shell:` name).
pub(crate) fn app_pixels(path: &str) -> Option<shell_win::icons::IconPixels> {
    let shell_item = path.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:"));
    if shell_item {
        icons::for_shell_item(path, 64)
    } else {
        icons::for_path(path)
    }
}

/// The hide and show slide lasts this many times `animation_ms`.
const HIDE_SLIDE: f32 = 2.0;

/// Cubic ease-in-out over 0..1.
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn approach(value: &mut f32, goal: f32, k: f32, epsilon: f32) -> bool {
    *value += (goal - *value) * k;
    if (goal - *value).abs() < epsilon {
        *value = goal;
        false
    } else {
        true
    }
}

struct Item {
    key: String,
    path: String,
    args: Option<String>,
    name: String,
    pinned: bool,
    windows: Vec<AppWindow>,
    visual: SpriteVisual,
    dot: SpriteVisual,
    /// The dot's own color, and whether it wears the accent instead
    /// (the app in front, with the line indicator).
    dot_ink: CompositionColorBrush,
    dot_accent: std::cell::Cell<bool>,
    /// Dots of its second and third windows.
    more_dots: Vec<SpriteVisual>,
    /// The app flashed one of its windows: its dot wears the accent until
    /// the app comes to the front.
    attention: std::cell::Cell<bool>,
    /// Started from the dock, no window yet: the icon pulses.
    launching: bool,
    /// Opacity last given to the icon; setting it again would stop a pulse.
    opacity: std::cell::Cell<f32>,
    /// Where the icon is drawn now; eases toward its layout target.
    shown: Option<ItemLayout>,
    /// Lift highlight, 0 (rest) to 1 (raised).
    lift: f32,
    /// Notification count and its badge visuals, once it had one.
    badge: Option<Badge>,
}

/// A red circle with a white count over an icon's corner.
struct Badge {
    count: u32,
    disc: Rounded,
    text: SpriteVisual,
    /// Text size in pixels.
    size: (f32, f32),
}

/// What the dock's small widgets show, from the widgets panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveTiles {
    /// The weather emoji and temperature ("24°"), once known.
    pub weather: Option<(String, String)>,
    /// The focus countdown ("24:58") while a session is under way.
    pub focus: Option<String>,
    /// The date ("15 dez") and time ("17:54") for the clock tile.
    pub clock: Option<(String, String)>,
}

/// Everything needed to create the visuals of a dock item.
struct ItemSpec {
    key: String,
    path: String,
    args: Option<String>,
    name: String,
    pinned: bool,
    hwnd: Option<HWND>,
}

pub struct Dock {
    hwnd: HWND,
    cfg: Config,
    lang: Lang,
    comp: Rc<Composition>,
    win: WindowRoot,
    /// Set when the dock changed and saved the settings (pin/unpin).
    saved: Option<Config>,
    /// Set when the user asked to reload the settings from the menu.
    reload_requested: bool,
    settings_requested: bool,
    /// The Windows button asked for the Start menu.
    start_requested: bool,
    glass: Glass,
    label: Label,
    /// Rendered app names: brush, width and height.
    label_cache: HashMap<String, (CompositionSurfaceBrush, f32, f32)>,
    /// What the badges were last computed from.
    badge_items: Vec<String>,
    badge_counts: Vec<lunar_core::badges::AppCount>,
    badge_on: bool,
    /// Recycle Bin state, and when it was last asked.
    trash_empty: Option<bool>,
    trash_checked: Option<Instant>,
    /// The moon phase the power button was drawn with, in percent.
    power_phase: u32,
    /// Extra window thickness, beyond the magnified icons, for the label.
    label_room: f32,
    press: Option<Press>,
    incoming: Option<Incoming>,
    /// App whose window comes forward when [`TIMER_SPRING`] fires.
    spring: Option<String>,
    /// Empty band between the content and the screen edge: the floating
    /// margin when the window must touch the edge (autohide), else 0.
    gap: f32,
    /// Corner radius of the glass, in pixels.
    radius: f32,
    /// How hidden the dock is now, 0 (shown) to 1 (off screen), and the goal.
    /// Linear progress of the hide slide, 0 (shown) to 1 (hidden).
    hide_t: f32,
    hidden: f32,
    hide_goal: bool,
    /// Kept on screen whatever would hide it; see [`Dock::hold`].
    held: bool,
    /// Explorer started or restarted; see [`Dock::take_explorer_restart`].
    explorer_restarted: bool,
    /// A window overlaps the dock (with `hide_when_covered`).
    covered: bool,
    /// A Lunar window open over the dock's area (the settings window),
    /// which the desktop check skips as Lunar's own.
    own_cover: Option<RECT>,
    /// App with windows under the pointer, for the previews.
    preview_hover: Option<String>,
    /// Previews to show, for the app to pick up.
    preview_request: Option<PreviewRequest>,
    stack_request: Option<StackRequest>,
    /// Folders whose stack is sorted by name (lowercase paths), this session.
    stacks_by_name: Vec<String>,
    /// App whose previews are on screen.
    previews_open: Option<String>,
    /// A stack panel is open: no label over it, and the dock stays.
    stack_open: bool,
    /// The Start menu is open beside the dock, where the names would show.
    start_open: bool,
    /// When a widened input region is surely in effect; growing waits for it.
    region_ready: Instant,
    /// A drag was cancelled with the button still down: its release is not a click.
    swallow_release: bool,
    /// The programs each pin starts, by lowercase pin path, and when they
    /// were looked up.
    pin_programs: HashMap<String, (Vec<String>, Instant)>,
    /// Magnification strength now, 0 to 1; eases in and out on hover.
    amount: f32,
    /// Last pointer position along the axis, kept while magnification fades.
    last_cursor: Option<f32>,
    /// Plate start and length as drawn now.
    shown_plate: Option<(f32, f32)>,
    glow: Rounded,
    /// Glow center along the axis and its opacity, as drawn now.
    glow_at: Option<f32>,
    glow_alpha: f32,
    /// Rise of a lifted icon, in pixels (0 unless `highlight = "lift"`).
    lift_px: f32,
    clock: FrameClock,
    last_frame: Instant,
    divider: SpriteVisual,
    icons_layer: ContainerVisual,
    item_anim: ImplicitAnimationCollection,
    items: Vec<Item>,
    /// Icons fading out after their app closed.
    leaving: Vec<Item>,
    icon_cache: HashMap<String, CompositionBrush>,
    /// What the small widgets show.
    live: LiveTiles,
    /// A small widget was clicked: the host opens the widgets panel.
    widgets_requested: bool,
    metrics: DockMetrics,
    /// Window size in pixels: (length along the dock axis, thickness).
    axis_len: f32,
    thickness: f32,
    cursor: Option<f32>,
    tracking: bool,
    taskbar_hidden: bool,
    /// Input region spans the whole window thickness (while magnified).
    expanded: bool,
    /// The last render left something still moving.
    animating: bool,
    /// A full-screen app is in the foreground; the dock is hidden.
    fullscreen: bool,
    last_region: (i32, i32, i32, i32),
    appbar: Option<AppBar>,
    /// Where the window was last put, in screen pixels.
    placed: RECT,
    shell_msg: u32,
    taskbar_created_msg: u32,
}

fn edge_of(p: DockPosition) -> Edge {
    match p {
        DockPosition::Bottom => Edge::Bottom,
        DockPosition::Left => Edge::Left,
        DockPosition::Right => Edge::Right,
    }
}

impl Dock {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: Config, lang: Lang) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let (glass, divider, icons_layer, item_anim) = Self::create_layers(&comp, &win, &cfg)?;
        let label = Label::new(&comp, &win)?;
        let glow = Self::create_glow(&comp, &icons_layer)?;
        let dock = Self {
            hwnd,
            cfg,
            lang,
            comp,
            win,
            saved: None,
            reload_requested: false,
            settings_requested: false,
            start_requested: false,
            glass,
            label,
            label_cache: HashMap::new(),
            badge_items: Vec::new(),
            badge_counts: Vec::new(),
            badge_on: false,
            trash_empty: None,
            trash_checked: None,
            power_phase: 0,
            label_room: 0.0,
            press: None,
            incoming: None,
            spring: None,
            swallow_release: false,
            region_ready: Instant::now(),
            gap: 0.0,
            radius: 0.0,
            hidden: 0.0,
            hide_t: 0.0,
            hide_goal: false,
            held: false,
            explorer_restarted: false,
            covered: false,
            own_cover: None,
            preview_hover: None,
            preview_request: None,
            previews_open: None,
            stack_open: false,
            start_open: false,
            pin_programs: HashMap::new(),
            amount: 0.0,
            last_cursor: None,
            shown_plate: None,
            glow,
            glow_at: None,
            glow_alpha: 0.0,
            lift_px: 0.0,
            clock: FrameClock::new(hwnd, WM_DOCK_FRAME),
            last_frame: Instant::now(),
            divider,
            icons_layer,
            item_anim,
            items: Vec::new(),
            leaving: Vec::new(),
            icon_cache: HashMap::new(),
            live: LiveTiles::default(),
            widgets_requested: false,
            stack_request: None,
            stacks_by_name: Vec::new(),
            metrics: DockMetrics { icon: 48.0, spacing: 6.0, padding: 8.0, max_scale: 1.6, range: 2.5, gap: (0, 0.0) },
            axis_len: 0.0,
            thickness: 0.0,
            cursor: None,
            tracking: false,
            taskbar_hidden: false,
            expanded: false,
            animating: false,
            fullscreen: false,
            last_region: (0, 0, 0, 0),
            appbar: None,
            placed: RECT::default(),
            shell_msg: windows_list::register_shell_hook(hwnd),
            taskbar_created_msg: windows_list::taskbar_created_message(),
        };
        Ok(dock)
    }

    fn create_layers(
        comp: &Composition,
        win: &WindowRoot,
        cfg: &Config,
    ) -> Result<(Glass, SpriteVisual, ContainerVisual, ImplicitAnimationCollection)> {
        let c = &comp.compositor;
        let d = &cfg.dock;
        let (_, r, g, b) = config::parse_color(&d.tint);
        let style = GlassStyle {
            corner_radius: d.corner_radius,
            tint: argb((d.tint_opacity * 255.0) as u8, r, g, b),
            edge_light: d.edge_light,
        };
        // Plate and icons are animated frame by frame (see `try_render`), so
        // they always move together; implicit animations would lag apart.
        let plate_anim = anim::implicit(c, 0, &["Offset"], &["Size"])?;
        let glass = Glass::new(c, &style, &plate_anim)?;

        let divider = c.CreateSpriteVisual()?;
        // Light enough to read on dark glass too.
        divider.SetBrush(&ui_kit::ink::brush(c, 150)?)?;
        divider.SetImplicitAnimations(&anim::implicit(c, 0, &["Offset"], &[])?)?;

        let icons_layer = c.CreateContainerVisual()?;
        icons_layer.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;

        let children = win.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&glass.visual)?;
        children.InsertAtTop(&divider)?;
        children.InsertAtTop(&icons_layer)?;

        let item_anim = anim::implicit(c, 0, &["Offset", "Scale"], &["Size"])?;
        Ok((glass, divider, icons_layer, item_anim))
    }

    /// The soft light behind the hovered icon, below the icons.
    fn create_glow(comp: &Composition, icons_layer: &ContainerVisual) -> Result<Rounded> {
        let glow = Rounded::filled(&comp.compositor, icons_layer, argb(255, 255, 255, 255))?;
        let children = icons_layer.Children()?;
        children.Remove(&glow.visual)?;
        children.InsertAtBottom(&glow.visual)?;
        glow.visual.SetOpacity(0.0)?;
        Ok(glow)
    }

    // ---------------------------------------------------------------- setup

    pub fn show(&mut self) {
        if let Err(e) = self.apply_shell_settings() {
            log::error!("shell settings: {e}");
        }
        self.layout_window();
        self.sync_items();
        self.render();
        if let Err(e) = dragdrop::register(self.hwnd, WM_DOCK_DROP) {
            log::warn!("dock: dropping files to pin them is unavailable: {e}");
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SetTimer(Some(self.hwnd), TIMER_WATCH, WATCH_INTERVAL_MS, None);
            if RegisterHotKey(
                Some(self.hwnd),
                HOTKEY_EMERGENCY,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                VK_ESCAPE.0 as u32,
            )
            .is_err()
            {
                log::warn!("emergency hotkey Ctrl+Alt+Shift+Esc is taken by another app");
            }
        }
        self.schedule_autohide();
        log::info!("dock started with {} items", self.items.len());
    }

    fn apply_shell_settings(&mut self) -> Result<()> {
        if self.cfg.dock.this_display_only {
            monitors::watch_moves(self.hwnd, WM_DOCK_MOVED);
        } else {
            monitors::stop_watching_moves();
        }
        if self.cfg.dock.hide_when_covered && !self.cfg.dock.autohide {
            shell_win::desktop::watch_layout(self.hwnd, WM_DOCK_LAYOUT);
        } else {
            shell_win::desktop::stop_watching_layout();
        }
        if self.cfg.shell.hide_taskbar {
            taskbar::hide();
            taskbar::start_guard();
            self.taskbar_hidden = true;
        } else if self.taskbar_hidden {
            taskbar::restore();
            self.taskbar_hidden = false;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_LAUNCHER);
        }
        let text = self.cfg.launcher.hotkey.trim();
        if !text.is_empty() {
            match lunar_core::hotkey::parse(text) {
                Some(key) => {
                    let mods = HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT;
                    if unsafe { RegisterHotKey(Some(self.hwnd), HOTKEY_LAUNCHER, mods, key.vk) }.is_err() {
                        log::warn!("launcher hotkey {text} is taken by Windows or another app");
                    } else {
                        log::info!("launcher hotkey {text} ready");
                    }
                }
                None => log::warn!("launcher hotkey {text:?} is not a valid shortcut"),
            }
        }
        keyboard::uninstall();
        let capture = keyboard::Capture {
            win_tap: self.cfg.shell.win_key != WinKeyAction::Start,
            win_v: self.cfg.clipboard.enabled && self.cfg.clipboard.win_v,
            win_w: self.cfg.widgets.enabled && self.cfg.widgets.win_w,
            win_p: self.cfg.shell.hide_taskbar,
            win_r: self.cfg.shell.win_r,
            win_tab: self.cfg.shell.win_tab,
            win_arrows: self.cfg.shell.snap && shell_win::snap::wanted(),
            win_x: self.cfg.shell.win_x,
            alt_tab: self.cfg.shell.alt_tab,
        };
        if capture != keyboard::Capture::default() {
            keyboard::install(self.hwnd, WM_WINKEY, capture)?;
        }
        Ok(())
    }

    pub fn shutdown(mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_WATCH);
            self.clock.stop();
            let _ = KillTimer(Some(self.hwnd), TIMER_REFRESH);
            let _ = KillTimer(Some(self.hwnd), TIMER_HOVER);
            let _ = KillTimer(Some(self.hwnd), TIMER_SHRINK);
            let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW);
            let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
            let _ = KillTimer(Some(self.hwnd), TIMER_COVER);
            let _ = KillTimer(Some(self.hwnd), TIMER_SPRING);
            let _ = KillTimer(Some(self.hwnd), TIMER_LEAVE);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_EMERGENCY);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_LAUNCHER);
        }
        keyboard::uninstall();
        shell_win::desktop::stop_watching_layout();
        dragdrop::revoke(self.hwnd);
        if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }
        if self.taskbar_hidden {
            taskbar::restore();
        }
    }

    // ------------------------------------------------------------- geometry

    fn dpi_scale(&self) -> f32 {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    /// Bounds of the monitor chosen in `[shell] display`.
    pub(crate) fn monitor_rect() -> RECT {
        monitors::chosen().rect
    }

    fn vertical(&self) -> bool {
        self.cfg.dock.position.is_vertical()
    }

    fn plate_thickness(&self) -> f32 {
        self.metrics.icon + self.metrics.padding * 2.0
    }

    /// Sizes and positions the window and reserves screen space.
    fn layout_window(&mut self) {
        let dpi = self.dpi_scale();
        let d = &self.cfg.dock;
        // DPI and the user's size choice scale everything together.
        let s = dpi * d.scale;
        self.metrics = DockMetrics {
            icon: (d.icon_size * s).round(),
            spacing: (d.spacing * s).round(),
            padding: (d.padding * s).round(),
            max_scale: d.highlight.max_scale(d.magnification),
            range: d.highlight.range(d.magnify_range),
            gap: (0, 0.0),
        };
        self.lift_px = if d.highlight == Highlight::Lift { (self.metrics.icon * LIFT).round() } else { 0.0 };
        let margin = if d.mode == DockMode::Attached { 0 } else { (d.margin * s).round() as i32 };
        self.label_room = match (d.labels, d.position.is_vertical()) {
            (false, _) => 0.0,
            (true, false) => ((LABEL_SIZE * 1.4 + LABEL_PAD.1 * 2.0 + LABEL_GAP) * dpi).ceil(),
            (true, true) => ((LABEL_MAX_WIDTH + LABEL_GAP) * dpi).ceil(),
        };
        let plate = self.plate_thickness();
        self.radius = match d.shape {
            DockShape::Pill => plate / 2.0,
            DockShape::Rounded => (d.corner_radius * s).min(plate / 2.0),
            DockShape::Square => 0.0,
        };
        let _ = self.glass.set_corner_radius(self.radius);
        // A hidden dock comes back when the pointer touches the screen edge,
        // so the window must reach it; the margin becomes an empty band.
        let autohide = d.autohide || d.hide_when_covered;
        self.gap = if autohide { margin as f32 } else { 0.0 };
        let margin = if autohide { 0 } else { margin };
        let content = (self.metrics.thickness() + self.lift_px + self.label_room).ceil() as i32;
        let thick = content + self.gap as i32;
        let reserve = (plate as i32) + margin;
        let mon = Self::monitor_rect();
        let edge = edge_of(d.position);

        if d.reserve_space && !autohide {
            if self.appbar.is_none() {
                self.appbar = Some(AppBar::register(self.hwnd, WM_APPBAR));
            }
            if let Some(bar) = &mut self.appbar {
                bar.reserve(edge, mon, reserve);
            }
        } else if let Some(mut bar) = self.appbar.take() {
            bar.remove();
        }

        let (x, y, w, h) = match d.position {
            DockPosition::Bottom => (mon.left, mon.bottom - margin - thick, mon.right - mon.left, thick),
            DockPosition::Left => (mon.left + margin, mon.top, thick, mon.bottom - mon.top),
            DockPosition::Right => (mon.right - margin - thick, mon.top, thick, mon.bottom - mon.top),
        };
        self.axis_len = if self.vertical() { h as f32 } else { w as f32 };
        self.thickness = content as f32;
        self.update_gap();
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        self.placed = RECT { left: x, top: y, right: x + w, bottom: y + h };
    }

    /// Whether the window is no longer where [`Dock::layout_window`] put it
    /// (restored from minimized into the corner, say).
    fn moved_away(&self) -> bool {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() && self.placed != RECT::default() && r != self.placed
    }

    // ---------------------------------------------------------------- items

    fn brush_for(&mut self, key: &str, path: &str, hwnd: Option<HWND>) -> Option<CompositionBrush> {
        if let Some(b) = self.icon_cache.get(key) {
            return Some(b.clone());
        }
        if key == POWER_KEY {
            let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
            let accent = crate::theme::accent_rgb();
            self.power_phase = moon_phase_now();
            let pixels = match crate::theme::style() {
                ThemeLook::Classic => power_icon(size, accent),
                ThemeLook::Luar => lunar_core::moon::textured(size, f64::from(self.power_phase) / 100.0),
                ThemeLook::Eclipse => lunar_core::moon::corona(size, accent, lunar_core::theme::CORONA),
            };
            let brush: Option<CompositionBrush> =
                self.comp.graphics.image_brush(size, size, &pixels, size).and_then(|b| b.cast()).ok();
            if let Some(b) = &brush {
                self.icon_cache.insert(key.to_string(), b.clone());
            }
            return brush;
        }
        if key == TRASH_KEY {
            let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
            let brush: Option<CompositionBrush> = icons::for_shell_item(recycle::PARSING_NAME, size as i32)
                .map(|px| self.on_base(px, size))
                .and_then(|px| self.comp.graphics.image_brush(px.width, px.height, &px.bgra, size).ok())
                .and_then(|b| b.cast().ok());
            if let Some(b) = &brush {
                self.icon_cache.insert(key.to_string(), b.clone());
            }
            return brush;
        }
        match config::tile_of(path) {
            Some(DockTile::Spacer) => return None,
            Some(DockTile::Group) => {
                let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
                let apps = self.cfg.group(path).map(|g| g.apps.clone()).unwrap_or_default();
                let icons: Vec<_> =
                    apps.iter().take(4).filter_map(|a| app_pixels(&a.path)).map(|px| self.styled(px)).collect();
                let ink = crate::theme::ink(60);
                let pixels = group_icon(size, &icons, (ink.R, ink.G, ink.B, ink.A));
                let brush: Option<CompositionBrush> =
                    self.comp.graphics.image_brush(size, size, &pixels, size).and_then(|b| b.cast()).ok();
                if let Some(b) = &brush {
                    self.icon_cache.insert(key.to_string(), b.clone());
                }
                return brush;
            }
            Some(t @ (DockTile::Weather | DockTile::Focus | DockTile::Clock)) => {
                let brush = self.live_brush(t);
                if let Some(b) = &brush {
                    self.icon_cache.insert(key.to_string(), b.clone());
                }
                return brush;
            }
            Some(DockTile::Separator) => {
                let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
                let ink = crate::theme::ink(110);
                let pixels = separator_icon(size, self.vertical(), (ink.R, ink.G, ink.B, ink.A));
                let brush: Option<CompositionBrush> =
                    self.comp.graphics.image_brush(size, size, &pixels, size).and_then(|b| b.cast()).ok();
                if let Some(b) = &brush {
                    self.icon_cache.insert(key.to_string(), b.clone());
                }
                return brush;
            }
            None => {}
        }
        // Apps pinned from the Start menu are named by the "All apps" folder.
        let shell_item = path.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:"));
        let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
        let pixels = (!path.is_empty())
            .then(|| {
                if shell_item {
                    // Twice the size drawn: a Store app's logo is cropped
                    // out of the middle of its picture.
                    icons::for_shell_item(path, (size as i32 * 2).clamp(64, 256))
                } else {
                    icons::for_path(path)
                }
            })
            .flatten()
            .or_else(|| hwnd.and_then(icons::for_window));
        let brush: Option<CompositionBrush> = match pixels.map(|px| self.on_base(self.styled(px), size)) {
            Some(px) => self
                .comp
                .graphics
                .image_brush(px.width, px.height, &px.bgra, size)
                .and_then(|b| b.cast())
                .map_err(|e| log::warn!("icon for {key}: {e}"))
                .ok(),
            None => self.comp.compositor.CreateColorBrushWithColor(argb(160, 90, 96, 110)).and_then(|b| b.cast()).ok(),
        };
        if let Some(b) = &brush {
            self.icon_cache.insert(key.to_string(), b.clone());
        }
        brush
    }

    /// The icon on the rounded base every icon shares, unless it is off
    /// (`[dock] icon_base`).
    fn on_base(&self, px: shell_win::icons::IconPixels, size: u32) -> shell_win::icons::IconPixels {
        if !self.cfg.dock.icon_base {
            return px;
        }
        let (dark, light) = ((52, 55, 64), (244, 245, 248));
        let (plate, other) = if ui_kit::ink::dark() { (light, dark) } else { (dark, light) };
        let px = lunar_core::plate::Pixels { width: px.width, height: px.height, bgra: px.bgra };
        let px = lunar_core::plate::on_base(&px, size, plate, other).unwrap_or(px);
        shell_win::icons::IconPixels { width: px.width, height: px.height, bgra: px.bgra }
    }

    /// An app icon in the dock's icon colors (`[dock] icon_style`).
    fn styled(&self, mut px: shell_win::icons::IconPixels) -> shell_win::icons::IconPixels {
        match self.cfg.dock.icon_style {
            config::IconStyle::Normal => {}
            config::IconStyle::Tinted => {
                lunar_core::theme::recolor_icon(&mut px.bgra, Some(crate::theme::accent_rgb()));
            }
            config::IconStyle::Mono => lunar_core::theme::recolor_icon(&mut px.bgra, None),
        }
        px
    }

    /// The picture of a small widget: an emoji over its value.
    fn live_brush(&self, tile: DockTile) -> Option<CompositionBrush> {
        let size = (self.metrics.icon * self.metrics.max_scale).ceil() as u32;
        let n = size as f32;
        let (plate, top, bottom) = match tile {
            DockTile::Weather => {
                let (emoji, temp) = self.live.weather.clone().unwrap_or(("🌤️".into(), "—".into()));
                (argb(255, 52, 118, 210), emoji, temp)
            }
            DockTile::Clock => {
                let (date, time) = self.live.clock.clone().unwrap_or_default();
                (argb(255, 38, 40, 48), date, time)
            }
            _ => {
                let label = self.live.focus.clone().unwrap_or_else(|| tr(self.lang, Text::Focus).to_string());
                (argb(255, 214, 72, 60), "🍅".to_string(), label)
            }
        };
        // The clock's date is text, not an emoji.
        let top_font = if tile == DockTile::Clock { LABEL_FONT } else { "Segoe UI Emoji" };
        let top_size = if tile == DockTile::Clock { n * 0.2 } else { n * 0.34 };
        let emoji = TextStyle {
            font: top_font,
            size: top_size,
            weight: Weight::Regular,
            color: argb(255, 255, 255, 255),
            max_width: n,
        };
        let value = TextStyle {
            font: LABEL_FONT,
            size: if bottom.chars().count() > 4 { n * 0.22 } else { n * 0.28 },
            weight: Weight::SemiBold,
            color: argb(255, 255, 255, 255),
            max_width: n,
        };
        self.comp
            .graphics
            .live_tile(size, plate, (&top, &emoji), (&bottom, &value))
            .and_then(|b| b.cast())
            .map_err(|e| log::warn!("dock widget: {e}"))
            .ok()
    }

    /// New values for the small widgets; redraws the ones on the dock.
    pub fn set_live(&mut self, live: LiveTiles) {
        if live == self.live {
            return;
        }
        self.live = live;
        self.icon_cache.retain(|k, _| !config::tile_of(k).is_some_and(DockTile::is_widget));
        for i in 0..self.items.len() {
            let key = self.items[i].key.clone();
            if let Some(tile) = config::tile_of(&key).filter(|t| t.is_widget()) {
                if let Some(brush) = self.live_brush(tile) {
                    self.icon_cache.insert(key, brush.clone());
                    let _ = self.items[i].visual.SetBrush(&brush);
                }
            }
        }
    }

    /// A small widget on the dock was clicked, once.
    pub fn take_widgets_request(&mut self) -> bool {
        std::mem::take(&mut self.widgets_requested)
    }

    fn new_dot(&self, ink: &CompositionColorBrush) -> Result<SpriteVisual> {
        let c = &self.comp.compositor;
        let dot = c.CreateSpriteVisual()?;
        dot.SetBrush(ink)?;
        dot.SetSize(Vector2 { x: DOT, y: DOT })?;
        dot.SetImplicitAnimations(&self.item_anim)?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        geometry.SetCornerRadius(Vector2 { x: DOT / 2.0, y: DOT / 2.0 })?;
        let follow = c.CreateExpressionAnimationWithExpression(h!("host.Size"))?;
        follow.SetReferenceParameter(h!("host"), &dot)?;
        geometry.StartAnimation(h!("Size"), &follow)?;
        dot.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
        Ok(dot)
    }

    fn new_item(&mut self, spec: ItemSpec) -> Result<Item> {
        let ItemSpec { key, path, args, name, pinned, hwnd } = spec;
        let c = &self.comp.compositor;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(Vector2 { x: self.metrics.icon, y: self.metrics.icon })?;
        visual.SetImplicitAnimations(&self.item_anim)?;
        let dot_ink = ui_kit::ink::brush(c, 220)?;
        let layer = self.icons_layer.Children()?;
        layer.InsertAtTop(&visual)?;
        let dot = self.new_dot(&dot_ink)?;
        layer.InsertAtTop(&dot)?;
        let mut more_dots = Vec::new();
        for _ in 1..MAX_DOTS {
            let d = self.new_dot(&dot_ink)?;
            d.SetOpacity(0.0)?;
            layer.InsertAtTop(&d)?;
            more_dots.push(d);
        }
        if let Some(brush) = self.brush_for(&key, &path, hwnd) {
            visual.SetBrush(&brush)?;
        }
        Ok(Item {
            key,
            path,
            args,
            name,
            pinned,
            windows: Vec::new(),
            visual,
            dot,
            dot_ink,
            dot_accent: std::cell::Cell::new(false),
            more_dots,
            attention: std::cell::Cell::new(false),
            launching: false,
            opacity: std::cell::Cell::new(1.0),
            shown: None,
            lift: 0.0,
            badge: None,
        })
    }

    fn drop_item(&self, item: &Item) {
        if let Ok(layer) = self.icons_layer.Children() {
            if let Ok(v) = item.visual.cast::<Visual>() {
                let _ = layer.Remove(&v);
            }
            for d in std::iter::once(&item.dot).chain(&item.more_dots) {
                let _ = layer.Remove(d);
            }
            if let Some(b) = &item.badge {
                let _ = layer.Remove(&b.disc.visual);
                if let Ok(t) = b.text.cast::<Visual>() {
                    let _ = layer.Remove(&t);
                }
            }
        }
    }

    /// An icon leaves the dock: it shrinks away while the others close in.
    fn let_go(&mut self, item: Item) {
        if !crate::theme::animations() || !item.visual.IsVisible().unwrap_or(false) {
            self.drop_item(&item);
            return;
        }
        let shrink = || -> Result<()> {
            let c = &self.comp.compositor;
            let ease = anim::ease(c)?;
            let scale = c.CreateVector3KeyFrameAnimation()?;
            scale.InsertKeyFrameWithEasingFunction(1.0, Vector3 { x: 0.3, y: 0.3, z: 1.0 }, &ease)?;
            scale.SetDuration(anim::duration(anim::CLOSE_MS))?;
            let fade = c.CreateScalarKeyFrameAnimation()?;
            fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
            fade.SetDuration(anim::duration(anim::CLOSE_MS))?;
            item.visual.StartAnimation(h!("Scale"), &scale)?;
            item.visual.StartAnimation(h!("Opacity"), &fade)?;
            for d in std::iter::once(&item.dot).chain(&item.more_dots) {
                d.SetOpacity(0.0)?;
            }
            if let Some(b) = &item.badge {
                b.disc.visual.SetOpacity(0.0)?;
                b.text.SetOpacity(0.0)?;
            }
            Ok(())
        };
        if let Err(e) = shrink() {
            log::warn!("dock: {e}");
        }
        self.leaving.push(item);
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_LEAVE, anim::CLOSE_MS + 40, None);
        }
    }

    /// The icon of an app just started breathes until its window appears.
    fn pulse_launch(&mut self, i: usize) {
        let it = &mut self.items[i];
        if !crate::theme::animations() || !it.windows.is_empty() || it.launching {
            return;
        }
        // Without a program to watch for, no window ever counts as its own.
        let known = !it.pinned
            || it.path.to_lowercase().ends_with(".exe")
            || self.pin_programs.get(&it.key).is_some_and(|(found, _)| !found.is_empty());
        let count = if known { LAUNCH_PULSES.0 } else { LAUNCH_PULSES.1 };
        let pulse = || -> Result<()> {
            let c = &self.comp.compositor;
            let ease = c.CreateCubicBezierEasingFunction(Vector2 { x: 0.4, y: 0.0 }, Vector2 { x: 0.6, y: 1.0 })?;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 1.0)?;
            a.InsertKeyFrameWithEasingFunction(0.5, 0.4, &ease)?;
            a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
            a.SetDuration(anim::duration(LAUNCH_PULSE_MS))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Count)?;
            a.SetIterationCount(count)?;
            it.visual.StartAnimation(h!("Opacity"), &a)
        };
        match pulse() {
            Ok(()) => it.launching = true,
            Err(e) => log::warn!("dock: {e}"),
        }
    }

    /// Brings a pulsing icon back to rest from wherever the pulse is.
    fn end_launch(&self, it: &mut Item) {
        if !std::mem::take(&mut it.launching) {
            return;
        }
        let settle = || -> Result<()> {
            let c = &self.comp.compositor;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &anim::ease(c)?)?;
            a.SetDuration(anim::duration(anim::OPEN_MS))?;
            it.visual.StartAnimation(h!("Opacity"), &a)
        };
        if let Err(e) = settle() {
            log::warn!("dock: {e}");
        }
    }

    /// An app flashed its window `hwnd` to call the user: its dot pulses a
    /// few times and keeps the accent until the app comes to the front.
    fn on_flash(&mut self, hwnd: isize) {
        if windows_list::foreground() == hwnd {
            return;
        }
        let Some(it) = self.items.iter().find(|it| it.windows.iter().any(|w| w.hwnd == hwnd)) else { return };
        // Windows repeats this at every blink of the taskbar button.
        if it.attention.replace(true) {
            return;
        }
        log::info!("dock: {} asks for attention", it.name);
        if crate::theme::animations() {
            let pulse = || -> Result<()> {
                let c = &self.comp.compositor;
                let a = c.CreateVector3KeyFrameAnimation()?;
                a.InsertKeyFrame(0.0, Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
                a.InsertKeyFrame(0.5, Vector3 { x: 1.9, y: 1.9, z: 1.0 })?;
                a.InsertKeyFrame(1.0, Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
                a.SetDuration(anim::duration(ATTENTION_PULSE_MS))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Count)?;
                a.SetIterationCount(ATTENTION_PULSES)?;
                it.dot.StartAnimation(h!("Scale"), &a)
            };
            if let Err(e) = pulse() {
                log::warn!("dock: {e}");
            }
        }
        self.render();
    }

    /// Room for the divider between the pinned apps and the others.
    fn update_gap(&mut self) {
        let split = self.items.iter().position(|i| !i.pinned).unwrap_or(0);
        let room = (DIVIDER_ROOM * self.dpi_scale() * self.cfg.dock.scale).round();
        self.metrics.gap = if self.cfg.dock.divider { (split, room) } else { (0, 0.0) };
    }

    /// What a screen reader finds here: one button per icon.
    fn access_nodes(&self) -> Vec<Node> {
        let pt = self.lang == Lang::PtBr;
        let m = self.metrics;
        let (near, far) = match self.cfg.dock.position {
            DockPosition::Left => (self.gap, self.gap + self.plate_thickness()),
            _ => (self.thickness - self.plate_thickness(), self.thickness),
        };
        let shown = self.shown_layout();
        let icons = self.items.iter().zip(&shown.items).filter(|(it, _)| !it.name.is_empty());
        icons
            .map(|(it, lay)| {
                let half = m.icon * lay.scale / 2.0;
                let (l, t) = self.to_window(lay.center - half, near);
                let (r, b) = self.to_window(lay.center + half, far);
                let mut help = match (it.windows.len(), pt) {
                    (0, _) => String::new(),
                    (1, true) => "1 janela aberta".to_string(),
                    (1, false) => "1 window open".to_string(),
                    (n, true) => format!("{n} janelas abertas"),
                    (n, false) => format!("{n} windows open"),
                };
                if it.attention.get() {
                    help.push_str(if pt { ", pede atenção" } else { ", asks for attention" });
                }
                if let Some(n) = it.badge.as_ref().map(|b| b.count).filter(|n| *n > 0) {
                    help.push_str(&format!(", {n} {}", if pt { "notificações" } else { "notifications" }));
                }
                Node {
                    id: access::id_of(&it.key),
                    role: Role::Button,
                    name: it.name.clone(),
                    help: help.trim_start_matches(", ").to_string(),
                    area: (l, t, r, b),
                    state: false,
                    focused: false,
                    hidden: self.hidden > 0.5 || self.fullscreen,
                }
            })
            .collect()
    }

    /// Answers a screen reader's question (`WM_GETOBJECT`).
    pub fn answer_reader(&self, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        access::answer(self.hwnd, wparam, lparam, "Dock", || self.access_nodes())
    }

    /// A screen reader pressed the icon with this id.
    pub fn on_reader_press(&mut self, id: i32) {
        if let Some(i) = self.items.iter().position(|it| access::id_of(&it.key) == id) {
            self.press_item(i, false);
        }
    }

    /// Rebuilds the item list: pinned apps first (in config order), then
    /// running apps that are not pinned (in order of appearance).
    fn sync_items(&mut self) {
        let lang = self.lang;
        let windows = windows_list::enumerate();
        let mut groups: Vec<(String, Vec<AppWindow>)> = Vec::new();
        // Each pin with the programs it really starts.
        let mut pins: Vec<(String, PinnedApp)> = Vec::new();
        for p in &self.cfg.pinned {
            let key = p.path.to_lowercase();
            pins.push((key.clone(), p.clone()));
            if p.tile().is_some() {
                continue;
            }
            // An app or shortcut with nothing found is asked again later: at
            // sign-in the Start menu's apps may not be listed yet.
            let retry = key.starts_with("shell:") || key.ends_with(".lnk");
            let known = self
                .pin_programs
                .get(&key)
                .is_some_and(|(found, at)| !retry || !found.is_empty() || at.elapsed() < PIN_RETRY);
            if !known {
                self.pin_programs.insert(key.clone(), (apps::programs_of(&p.path), Instant::now()));
            }
            for path in &self.pin_programs[&key].0 {
                pins.push((key.clone(), PinnedApp { path: path.clone(), args: None, name: None }));
            }
        }
        let here = self.cfg.dock.this_display_only.then(|| monitors::of_window(self.hwnd));
        for w in windows {
            if here.is_some_and(|m| monitors::of_window(w.handle()) != m) {
                continue;
            }
            // Windows of a pinned app group under the pin.
            let key = programs::pin_of_window(&pins, &w.app_key, w.app_id.as_deref()).unwrap_or(&w.app_key).to_string();
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(w),
                None => groups.push((key, vec![w])),
            }
        }

        let mut old: Vec<Item> = std::mem::take(&mut self.items);
        let previous_order: Vec<String> = old.iter().map(|i| i.key.clone()).collect();
        let mut next: Vec<Item> = Vec::new();
        let power_old = old.iter().position(|i| i.key == POWER_KEY).map(|i| old.remove(i));
        let trash_old = old.iter().position(|i| i.key == TRASH_KEY).map(|i| old.remove(i));
        let mut take_old = |key: &str| old.iter().position(|i| i.key == key).map(|i| old.remove(i));

        let pinned = self.cfg.pinned.clone();
        let mut fresh: Vec<ItemSpec> = Vec::new();
        for p in &pinned {
            let key = p.path.to_lowercase();
            match take_old(&key) {
                Some(mut it) => {
                    // A running app that was just pinned keeps its name
                    // unless the settings give one.
                    if let Some(g) = self.cfg.group(&p.path) {
                        it.name = g.name.clone();
                    } else if let Some(t) = p.tile() {
                        it.name = tile_name(t, lang);
                    } else if let Some(name) = &p.name {
                        it.name = name.clone();
                    } else if !it.pinned {
                        it.name = app_name(&p.path);
                    }
                    it.pinned = true;
                    it.args = p.args.clone();
                    next.push(it);
                }
                None => fresh.push(ItemSpec {
                    key,
                    path: p.path.clone(),
                    args: p.args.clone(),
                    // Tiles have no name, so no label shows over them.
                    name: if let Some(g) = self.cfg.group(&p.path) {
                        g.name.clone()
                    } else if let Some(t) = p.tile() {
                        tile_name(t, lang)
                    } else {
                        p.name.clone().unwrap_or_else(|| app_name(&p.path))
                    },
                    pinned: true,
                    hwnd: None,
                }),
            }
        }
        // Running, not pinned: keep previous order, append new ones.
        let pinned_keys: Vec<String> = pinned.iter().map(|p| p.path.to_lowercase()).collect();
        let mut running: Vec<&(String, Vec<AppWindow>)> =
            groups.iter().filter(|(k, _)| !pinned_keys.contains(k)).collect();
        running.sort_by_key(|(k, _)| previous_order.iter().position(|o| o == k).unwrap_or(usize::MAX));
        let running_keys: Vec<String> = running.iter().map(|(k, _)| k.clone()).collect();
        for (key, list) in running {
            match take_old(key) {
                Some(mut it) => {
                    it.pinned = false;
                    next.push(it);
                }
                None => {
                    let first = &list[0];
                    // Tells why an app that looks pinned got a second icon.
                    log::info!(
                        "dock: {} is open and not pinned (id {})",
                        first.exe_path,
                        first.app_id.as_deref().unwrap_or("none")
                    );
                    fresh.push(ItemSpec {
                        key: key.clone(),
                        path: first.exe_path.clone(),
                        args: None,
                        // A packaged app is named by its window (Settings,
                        // Calculator), not by the frame host that runs it.
                        name: if first.exe_path.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:")) {
                            first.title.clone()
                        } else {
                            apps::exe_description(&first.exe_path).unwrap_or_else(|| first.title.clone())
                        },
                        pinned: false,
                        hwnd: Some(first.handle()),
                    });
                }
            }
        }
        for it in old {
            self.let_go(it);
        }

        // Create the new items, keeping the intended order.
        let order: Vec<String> = pinned_keys.iter().cloned().chain(running_keys).collect();
        for spec in fresh {
            match self.new_item(spec) {
                Ok(it) => next.push(it),
                Err(e) => log::warn!("could not create dock item: {e}"),
            }
        }
        next.sort_by_key(|it| order.iter().position(|k| *k == it.key).unwrap_or(usize::MAX));

        for it in &mut next {
            it.windows = groups.iter().find(|(k, _)| *k == it.key).map(|(_, l)| l.clone()).unwrap_or_default();
            if it.windows.is_empty() {
                it.attention.set(false);
            } else {
                self.end_launch(it);
            }
        }
        // The power button leads the dock, before the pins.
        let power = match (self.cfg.dock.power_button, power_old) {
            (true, Some(mut it)) => {
                it.name = self.power_name();
                // Luar's moon moves on to the next phase, checked with the
                // clock the dock already looks at.
                let phase = moon_phase_now();
                if crate::theme::style() == ThemeLook::Luar && self.power_phase != phase {
                    self.icon_cache.remove(POWER_KEY);
                    if let Some(b) = self.brush_for(POWER_KEY, "", None) {
                        let _ = it.visual.SetBrush(&b);
                    }
                }
                Some(it)
            }
            (true, None) => self
                .new_item(ItemSpec {
                    key: POWER_KEY.to_string(),
                    path: String::new(),
                    args: None,
                    name: self.power_name(),
                    pinned: true,
                    hwnd: None,
                })
                .map_err(|e| log::warn!("could not create the power button: {e}"))
                .ok(),
            (false, Some(it)) => {
                self.drop_item(&it);
                None
            }
            (false, None) => None,
        };
        if let Some(it) = power {
            next.insert(0, it);
        }
        if let Some(it) = self.trash_item(trash_old) {
            next.push(it);
        }
        self.items = next;
        self.update_gap();
    }

    /// The Recycle Bin item when it is on, with its icon following whether
    /// the bin is empty.
    fn trash_item(&mut self, old: Option<Item>) -> Option<Item> {
        if !self.cfg.dock.trash {
            if let Some(it) = old {
                self.drop_item(&it);
            }
            self.trash_empty = None;
            return None;
        }
        let due = self.trash_checked.is_none_or(|t| t.elapsed() >= TRASH_POLL);
        let mut changed = false;
        if due {
            self.trash_checked = Some(Instant::now());
            let empty = recycle::is_empty();
            changed = self.trash_empty.is_some_and(|e| e != empty);
            self.trash_empty = Some(empty);
        }
        let name = tr(self.lang, Text::RecycleBin).to_string();
        match old {
            Some(mut it) => {
                it.name = name;
                if changed {
                    self.icon_cache.remove(TRASH_KEY);
                    if let Some(b) = self.brush_for(TRASH_KEY, "", None) {
                        let _ = it.visual.SetBrush(&b);
                    }
                }
                Some(it)
            }
            None => self
                .new_item(ItemSpec {
                    key: TRASH_KEY.into(),
                    path: String::new(),
                    args: None,
                    name,
                    pinned: false,
                    hwnd: None,
                })
                .map_err(|e| log::warn!("could not create the Recycle Bin: {e}"))
                .ok(),
        }
    }

    /// Whether main-axis position `pos` is over the Recycle Bin at rest.
    fn over_trash(&self, pos: f32) -> bool {
        let n = self.items.len();
        if n == 0 || self.items[n - 1].key != TRASH_KEY {
            return false;
        }
        let l = layout::compute_aligned(n, &self.metrics, self.axis_len, None, self.align());
        (pos - l.items[n - 1].center).abs() <= self.metrics.slot() / 2.0
    }

    /// The open app whose icon is at main-axis position `pos`, at rest.
    fn app_at(&self, pos: f32) -> Option<usize> {
        let l = layout::compute_aligned(self.items.len(), &self.metrics, self.axis_len, None, self.align());
        l.hit_core(pos, &self.metrics).filter(|&i| !self.items[i].windows.is_empty())
    }

    /// The app icon that dragged files are held over.
    fn drop_app(&self) -> Option<usize> {
        let key = self.incoming.as_ref()?.on_app.as_ref()?;
        self.items.iter().position(|it| it.key == *key)
    }

    // --------------------------------------------------------------- render

    /// Where the icons sit along the dock, from the layout setting.
    fn align(&self) -> layout::Align {
        let d = &self.cfg.dock;
        if !d.full_width() {
            return layout::Align::Center;
        }
        let s = self.dpi_scale() * d.scale;
        let margin = if d.mode == DockMode::Attached { 0.0 } else { (d.margin * s).round() };
        let inset = margin + (4.0 * s).round();
        match d.layout {
            DockLayoutStyle::Lunar | DockLayoutStyle::Windows11 => layout::Align::Center,
            DockLayoutStyle::Windows10 => layout::Align::Start { inset },
            DockLayoutStyle::Windows10Centered => {
                let lead = usize::from(self.items.first().is_some_and(|i| i.key == POWER_KEY));
                layout::Align::LeadThenCenter { lead, inset }
            }
        }
    }

    /// The target layout: magnified around the pointer by the current
    /// strength, so it eases in and out instead of jumping.
    fn current_layout(&self) -> DockLayout {
        let mut m = self.metrics;
        m.max_scale = 1.0 + (m.max_scale - 1.0) * self.amount;
        let cursor = if self.amount > 0.0 { self.last_cursor } else { None };
        layout::compute_aligned(self.items.len(), &m, self.axis_len, cursor, self.align())
    }

    /// The layout as drawn now.
    fn shown_layout(&self) -> DockLayout {
        let fallback = self.current_layout();
        let (plate_start, plate_length) = self.shown_plate.unwrap_or((fallback.plate_start, fallback.plate_length));
        let items = self.items.iter().zip(&fallback.items).map(|(it, target)| it.shown.unwrap_or(*target)).collect();
        DockLayout { items, plate_start, plate_length }
    }

    /// Eases everything drawn toward its target for one frame. Returns true
    /// while something still moves.
    fn advance(&mut self) -> bool {
        let now = Instant::now();
        // Coming from rest, the time since the last render is not animation
        // time: count one display frame, or the first step would jump.
        let dt = if self.animating { (now - self.last_frame).as_secs_f32().min(0.05) } else { 1.0 / 60.0 };
        self.last_frame = now;
        // No motion at all when Windows' animation effects are off.
        let tau = if crate::theme::animations() { self.cfg.dock.animation_ms as f32 / 1000.0 / 3.0 } else { 0.0 };
        let ease = |tau: f32| if tau <= 0.0 { 1.0 } else { 1.0 - (-dt / tau).exp() };
        let k = ease(tau);
        let dragging = self.press.as_ref().is_some_and(|p| p.dragging);
        let hovering = self.cursor.is_some() && !dragging && self.incoming.is_none();
        let mut moving = false;

        let grow = hovering && now >= self.region_ready;
        if hovering && !grow {
            moving = true;
        }
        if self.cfg.dock.highlight.magnifies() {
            moving |= approach(&mut self.amount, if grow { 1.0 } else { 0.0 }, k, 0.002);
        } else {
            self.amount = 0.0;
        }
        let (l, placed) = self.placement();
        // While the pointer is over the dock, icons and plate follow it at
        // once (the strength eases in); otherwise they glide.
        let follow = hovering;
        for (it, target) in self.items.iter_mut().zip(&placed) {
            let shown = it.shown.get_or_insert(ItemLayout { center: target.center, scale: 0.0 });
            if follow {
                *shown = *target;
            } else {
                moving |= approach(&mut shown.center, target.center, k, 0.05);
                moving |= approach(&mut shown.scale, target.scale, k, 0.001);
            }
        }
        let plate = self.shown_plate.get_or_insert((l.plate_start, l.plate_length));
        if follow {
            *plate = (l.plate_start, l.plate_length);
        } else {
            moving |= approach(&mut plate.0, l.plate_start, k, 0.05);
            moving |= approach(&mut plate.1, l.plate_length, k, 0.05);
        }
        // The glass always holds every icon as drawn, whatever the timing.
        let (m, dragged) = (self.metrics, self.press.as_ref().filter(|p| p.dragging).map(|p| p.index));
        let extents = self
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != dragged)
            .filter_map(|(_, it)| it.shown)
            .map(|s| (s.center - m.icon * s.scale / 2.0 - m.padding, s.center + m.icon * s.scale / 2.0 + m.padding))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        if let (Some((lo, hi)), Some(plate)) = (extents, self.shown_plate.as_mut()) {
            let end = (plate.0 + plate.1).max(hi);
            plate.0 = plate.0.min(lo);
            plate.1 = end - plate.0;
        }

        let hovered = if grow {
            let shown = self.shown_layout();
            self.cursor.and_then(|c| shown.hit(c, &self.metrics))
        } else {
            self.drop_app()
        };
        let lift_k = ease(tau * 1.2);
        for (i, it) in self.items.iter_mut().enumerate() {
            let goal = if hovered == Some(i) && self.lift_px > 0.0 { 1.0 } else { 0.0 };
            moving |= approach(&mut it.lift, goal, lift_k, 0.002);
        }
        let glowing = matches!(self.cfg.dock.highlight, Highlight::Glow | Highlight::Windows);
        // The Windows plate jumps to the icon; the glow glides after it.
        let glides = self.cfg.dock.highlight == Highlight::Glow;
        let glow_target = hovered.filter(|_| glowing).and_then(|i| self.items[i].shown).map(|s| s.center);
        if let Some(goal) = glow_target {
            match self.glow_at.as_mut() {
                Some(at) if glides && self.glow_alpha > 0.01 => moving |= approach(at, goal, ease(GLOW_FOLLOW), 0.05),
                _ => self.glow_at = Some(goal),
            }
        }
        moving |= approach(&mut self.glow_alpha, if glow_target.is_some() { 1.0 } else { 0.0 }, k, 0.002);
        let hide = self.hides() && self.hide_goal && !hovering && !dragging;
        // Sliding away and back runs on a fixed duration with an ease-in-out
        // curve, so it glides evenly instead of lunging on the first frame.
        let goal = if hide { 1.0 } else { 0.0 };
        let slide = tau * 3.0 * HIDE_SLIDE;
        if slide <= 0.0 {
            self.hide_t = goal;
        } else if self.hide_t != goal {
            let step = dt / slide;
            self.hide_t =
                if goal > self.hide_t { (self.hide_t + step).min(1.0) } else { (self.hide_t - step).max(0.0) };
        }
        self.hidden = ease_in_out(self.hide_t);
        moving |= self.hide_t != goal;
        moving
    }

    /// Maps (along-axis, across-axis) to window coordinates.
    fn to_window(&self, main: f32, cross: f32) -> (f32, f32) {
        if self.vertical() {
            (cross, main)
        } else {
            (main, cross)
        }
    }

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("render: {e}");
        }
    }

    fn pinned_count(&self) -> usize {
        self.items.iter().take_while(|i| i.pinned).count()
    }

    /// The dragged item and the slot it would land in.
    fn drag_slots(&self) -> Option<(usize, usize)> {
        let p = self.press.as_ref().filter(|p| p.dragging)?;
        Some((
            p.index,
            layout::slot_at_aligned(self.items.len(), &self.metrics.even(), self.axis_len, p.main, self.align()),
        ))
    }

    /// Where dropped files would be pinned: a slot within the pinned group.
    fn incoming_slot(&self) -> Option<usize> {
        let incoming = self.incoming.as_ref()?;
        if incoming.on_trash || incoming.on_app.is_some() {
            return None;
        }
        let pos = incoming.pos?;
        let slot =
            layout::slot_at_aligned(self.items.len() + 1, &self.metrics.even(), self.axis_len, pos, self.align());
        Some(slot.min(self.pinned_count()))
    }

    /// The plate and each item's place, making room for a drag in progress.
    fn placement(&self) -> (DockLayout, Vec<ItemLayout>) {
        let n = self.items.len();
        if let Some((from, to)) = self.drag_slots() {
            let l = layout::compute_aligned(n, &self.metrics.even(), self.axis_len, None, self.align());
            let mut order: Vec<usize> = (0..n).filter(|&i| i != from).collect();
            order.insert(to.min(order.len()), from);
            let mut placed = l.items.clone();
            for (k, &i) in order.iter().enumerate() {
                placed[i] = l.items[k];
            }
            return (l, placed);
        }
        if let Some(gap) = self.incoming_slot() {
            let l = layout::compute_aligned(n + 1, &self.metrics.even(), self.axis_len, None, self.align());
            let placed = (0..n).map(|i| l.items[if i < gap { i } else { i + 1 }]).collect();
            return (l, placed);
        }
        let l = self.current_layout();
        let mut placed = l.items.clone();
        if let Some(i) = self.drop_app().filter(|_| self.cfg.dock.highlight.magnifies()) {
            placed[i].scale = SPRING_SCALE.min(self.metrics.max_scale);
        }
        (l, placed)
    }

    fn try_render(&mut self) -> Result<()> {
        let moving = self.advance();
        self.animating = moving;
        if moving {
            self.clock.start();
        } else {
            self.clock.stop();
            // At rest: give the space beside the dock back to the windows.
            if self.expanded && self.cursor.is_none() && self.press.is_none() && self.incoming.is_none() {
                self.expanded = false;
            }
        }
        let m = self.metrics;
        let l = self.shown_layout();
        let placed = l.items.clone();
        let dragged = self.press.as_ref().filter(|p| p.dragging).map(|p| (p.index, p.main, p.depth));
        let pull_out = m.thickness() + PULL_OUT * self.dpi_scale();
        let pt = self.plate_thickness();
        let t = self.thickness;
        let pos = self.cfg.dock.position;
        let fg = windows_list::foreground();

        // Across-axis position of the plate, the icons and the running dots.
        let (plate_cross, icon_cross, dot_cross) = match pos {
            DockPosition::Bottom => (t - pt, t - m.padding - m.icon, t - m.padding / 2.0 - DOT / 2.0),
            DockPosition::Left => (0.0, m.padding, m.padding / 2.0 - DOT / 2.0),
            DockPosition::Right => (t - pt, t - m.padding - m.icon, t - m.padding / 2.0 - DOT / 2.0),
        };
        // Icons grow away from the screen edge.
        let center = match pos {
            DockPosition::Bottom => Vector3 { x: m.icon / 2.0, y: m.icon, z: 0.0 },
            DockPosition::Left => Vector3 { x: 0.0, y: m.icon / 2.0, z: 0.0 },
            DockPosition::Right => Vector3 { x: m.icon, y: m.icon / 2.0, z: 0.0 },
        };

        // Whole content: shifted past the edge band, and slid off screen
        // while hidden.
        let away = (pt + self.gap + 2.0) * self.hidden;
        let root = match pos {
            DockPosition::Bottom => Vector3 { x: 0.0, y: away, z: 0.0 },
            DockPosition::Left => Vector3 { x: self.gap - away, y: 0.0, z: 0.0 },
            DockPosition::Right => Vector3 { x: away, y: 0.0, z: 0.0 },
        };
        self.win.root.SetOffset(root)?;
        if TRACE.with(|t| *t) {
            log::info!(
                "dock frame: hidden={:.3} goal={} away={:.1} amount={:.3} moving={} region={:?}",
                self.hidden,
                self.hide_goal,
                away,
                self.amount,
                self.animating,
                self.last_region
            );
        }

        let d = &self.cfg.dock;
        let attached = d.mode == DockMode::Attached;
        let (mut plate_main, mut plate_len) = (l.plate_start, l.plate_length);
        if d.full_width() {
            // Along the whole edge; attached, the ends go past the screen
            // so only the inner corners show.
            let inset = if attached { -self.radius } else { (d.margin * self.dpi_scale() * d.scale).round() };
            plate_main = inset;
            plate_len = self.axis_len - inset * 2.0;
        }
        // Attached: the glass runs past the screen edge, which hides the
        // corners on that side.
        let (mut cross_at, mut cross_len) = (plate_cross, pt);
        if attached {
            cross_len += self.radius;
            if pos == DockPosition::Left {
                cross_at -= self.radius;
            }
        }
        let (px, py) = self.to_window(plate_main, cross_at);
        let (pw, ph) = self.to_window(plate_len, cross_len);
        self.glass.set_bounds(px, py, pw, ph)?;

        for (i, (it, lay)) in self.items.iter().zip(&placed).enumerate() {
            let mut main = lay.center;
            let rise = it.lift * self.lift_px;
            let mut cross = match pos {
                DockPosition::Left => icon_cross + rise,
                _ => icon_cross - rise,
            };
            let mut opacity = 1.0;
            if let Some((index, pointer, depth)) = dragged.filter(|d| d.0 == i) {
                // The dragged icon follows the pointer, lifted off the plate;
                // faded when letting go would remove it.
                main = pointer.clamp(m.icon / 2.0, self.axis_len - m.icon / 2.0);
                let lift = m.padding;
                cross = match pos {
                    DockPosition::Left => cross + lift,
                    _ => cross - lift,
                };
                if self.items[index].pinned && depth > pull_out {
                    opacity = 0.4;
                }
            }
            if it.opacity.replace(opacity) != opacity {
                it.visual.SetOpacity(opacity)?;
            }
            let (x, y) = self.to_window(main - m.icon / 2.0, cross);
            it.visual.SetSize(Vector2 { x: m.icon, y: m.icon })?;
            it.visual.SetCenterPoint(center)?;
            it.visual.SetOffset(Vector3 { x, y, z: 0.0 })?;
            // Windows style: the pressed icon dips, as on the taskbar.
            let pressed = self.cfg.dock.highlight == Highlight::Windows
                && self.press.as_ref().is_some_and(|p| p.index == i && !p.dragging);
            let scale = if pressed { lay.scale * PRESS_DIP } else { lay.scale };
            it.visual.SetScale(Vector3 { x: scale, y: scale, z: 1.0 })?;

            let active = it.windows.iter().any(|w| w.hwnd == fg);
            if active {
                it.attention.set(false);
            }
            let line = self.cfg.dock.indicator == Indicator::Line;
            let (len, thick) = match (line, active) {
                (false, false) => (DOT, DOT),
                (false, true) => (DOT_ACTIVE, DOT),
                (true, false) => (LINE, LINE_THICK),
                (true, true) => (LINE_ACTIVE, LINE_THICK),
            };
            let (dw, dh) = self.to_window(len, thick);
            // One dot per window; the line stands for all of them.
            let dots = if line { 1 } else { it.windows.len().clamp(1, MAX_DOTS) };
            let start = lay.center - (len + (dots - 1) as f32 * (DOT + DOT_GAP)) / 2.0;
            let (dx, dy) = self.to_window(start, dot_cross + (DOT - thick) / 2.0);
            let accent = (line && active) || it.attention.get();
            if accent != it.dot_accent.get() {
                it.dot_accent.set(accent);
                let brush = if accent {
                    let (r, g, b) = crate::theme::accent_rgb();
                    self.comp.compositor.CreateColorBrushWithColor(argb(255, r, g, b))?
                } else {
                    it.dot_ink.clone()
                };
                it.dot.SetBrush(&brush)?;
            }
            it.dot.SetSize(Vector2 { x: dw, y: dh })?;
            it.dot.SetOffset(Vector3 { x: dx, y: dy, z: 0.0 })?;
            let hide_dot = it.windows.is_empty() || dragged.is_some_and(|d| d.0 == i);
            it.dot.SetOpacity(if hide_dot { 0.0 } else { 1.0 })?;
            it.dot.SetCenterPoint(Vector3 { x: dw / 2.0, y: dh / 2.0, z: 0.0 })?;
            for (k, dot) in it.more_dots.iter().enumerate() {
                let show = !hide_dot && k + 1 < dots;
                dot.SetOpacity(if show { 1.0 } else { 0.0 })?;
                if show {
                    let (x, y) = self.to_window(start + len + DOT_GAP + k as f32 * (DOT + DOT_GAP), dot_cross);
                    dot.SetOffset(Vector3 { x, y, z: 0.0 })?;
                }
            }
            if let Some(b) = it.badge.as_ref() {
                let show = b.count > 0 && dragged.is_none_or(|d| d.0 != i);
                b.disc.visual.SetOpacity(if show { 1.0 } else { 0.0 })?;
                b.text.SetOpacity(if show { 1.0 } else { 0.0 })?;
                if show {
                    // The icon's corner away from the screen edge and the
                    // start, after scaling about its center point.
                    let size = m.icon * scale;
                    let left = x + center.x * (1.0 - scale);
                    let top = y + center.y * (1.0 - scale);
                    let d = (m.icon * 0.36).max(b.size.1 + 2.0);
                    let w = d.max(b.size.0 + d * 0.5);
                    let (bx, by) = (left + size - w * 0.75, top - d * 0.2);
                    b.disc.set_rect(bx, by, w, d, d / 2.0)?;
                    b.text.SetOffset(Vector3 {
                        x: (bx + (w - b.size.0) / 2.0).round(),
                        y: (by + (d - b.size.1) / 2.0).round(),
                        z: 0.0,
                    })?;
                }
            }
        }

        self.render_glow(icon_cross)?;
        self.render_label(&l)?;

        // Thin divider between pinned and running-only apps.
        let moving = dragged.is_some() || self.incoming.is_some();
        let split = self
            .items
            .iter()
            .position(|i| !i.pinned)
            .filter(|_| self.cfg.dock.divider && !moving && l.items.len() == self.items.len());
        match split {
            Some(k) if k > 0 => {
                let a = &l.items[k - 1];
                let b = &l.items[k];
                let mid = (a.center + m.icon * a.scale / 2.0 + b.center - m.icon * b.scale / 2.0) / 2.0;
                let len = m.icon * 0.6;
                let cross = plate_cross + (pt - len) / 2.0;
                let (x, y) = self.to_window(mid - 0.5, cross);
                let (w, h) = self.to_window(1.0, len);
                self.divider.SetOffset(Vector3 { x, y, z: 0.0 })?;
                self.divider.SetSize(Vector2 { x: w, y: h })?;
                self.divider.SetOpacity(1.0)?;
            }
            _ => self.divider.SetOpacity(0.0)?,
        }

        self.update_region();
        if !self.animating {
            access::update(self.hwnd, || self.access_nodes());
        }
        Ok(())
    }

    fn label_image(&mut self, name: &str) -> Result<(CompositionSurfaceBrush, f32, f32)> {
        if let Some(found) = self.label_cache.get(name) {
            return Ok(found.clone());
        }
        let s = self.dpi_scale();
        let max_width = if self.vertical() { LABEL_MAX_WIDTH - LABEL_PAD.0 * 2.0 } else { 320.0 } * s;
        let img = self.comp.graphics.text(
            name,
            &TextStyle {
                font: LABEL_FONT,
                size: LABEL_SIZE * s,
                weight: Weight::Regular,
                color: crate::theme::ink(STRONG),
                max_width,
            },
        )?;
        let entry = (img.brush, img.width, img.height);
        self.label_cache.insert(name.to_string(), entry.clone());
        Ok(entry)
    }

    fn render_glow(&self, icon_cross: f32) -> Result<()> {
        let Some(at) = self.glow_at.filter(|_| self.glow_alpha > 0.0) else {
            return self.glow.visual.SetOpacity(0.0);
        };
        let m = self.metrics;
        let size = m.icon + m.padding * 1.2;
        let (x, y) = self.to_window(at - size / 2.0, icon_cross + (m.icon - size) / 2.0);
        // Windows' taskbar plate is fainter and less round than the glow.
        let (round, strength) = if self.cfg.dock.highlight == Highlight::Windows { (0.16, 0.11) } else { (0.28, 0.16) };
        self.glow.set_rect(x, y, size, size, size * round)?;
        self.glow.visual.SetOpacity(strength * self.glow_alpha)
    }

    /// Shows the name of the icon under the cursor beside it, on the side
    /// away from the screen edge.
    fn render_label(&mut self, l: &DockLayout) -> Result<()> {
        let hovered = self.cursor.and_then(|c| l.hit(c, &self.metrics)).or_else(|| self.drop_app());
        let hovered = hovered.filter(|_| self.cfg.dock.labels);
        // The previews show the titles; the label would sit under them.
        let hovered = hovered.filter(|&i| self.previews_open.as_deref() != Some(self.items[i].key.as_str()));
        let hovered = hovered.filter(|_| !self.stack_open && !self.start_open);
        let Some(i) = hovered.filter(|&i| !self.items[i].name.is_empty()) else {
            return self.label.hide();
        };
        let name = self.items[i].name.clone();
        let (brush, w, h) = self.label_image(&name)?;
        let s = self.dpi_scale();
        let (pad_x, pad_y, gap) = (LABEL_PAD.0 * s, LABEL_PAD.1 * s, LABEL_GAP * s);
        let (bw, bh) = ((w + pad_x * 2.0).round(), (h + pad_y * 2.0).round());
        let lay = &l.items[i];
        let m = self.metrics;
        let t = self.thickness;
        // Distance from the screen-side edge of the window to the icon's far side.
        let reach = m.padding + m.icon * lay.scale + self.items[i].lift * self.lift_px;
        let (along, across) = if self.vertical() { (bh, bw) } else { (bw, bh) };
        // Kept inside the window region along the axis, so it is never cut.
        let (lo, hi) = if self.vertical() {
            (self.last_region.1 as f32, self.last_region.3 as f32)
        } else {
            (self.last_region.0 as f32, self.last_region.2 as f32)
        };
        let (lo, hi) = if hi - lo >= along { (lo, hi) } else { (0.0, self.axis_len) };
        let main = (lay.center - along / 2.0).min(hi - along).max(lo).round();
        let cross = match self.cfg.dock.position {
            DockPosition::Bottom | DockPosition::Right => t - reach - gap - across,
            DockPosition::Left => reach + gap,
        }
        .round();
        let (x, y) = self.to_window(main, cross);
        let radius = (bh / 2.0).min(10.0 * s);
        let line = s.round().max(1.0);
        self.label.border.set_rect(x - line, y - line, bw + line * 2.0, bh + line * 2.0, radius + line)?;
        self.label.bg.set_rect(x, y, bw, bh, radius)?;
        self.label.text.SetBrush(&brush)?;
        self.label.text.SetSize(Vector2 { x: w, y: h })?;
        self.label.text.SetOffset(Vector3 { x: x + pad_x, y: y + pad_y, z: 0.0 })?;
        self.label.border.visual.SetOpacity(1.0)?;
        self.label.bg.visual.SetOpacity(1.0)?;
        self.label.text.SetOpacity(1.0)
    }

    /// Limits mouse input to the dock so clicks elsewhere reach the windows
    /// behind it. Along the dock axis the region covers the largest size the
    /// plate can reach, so the window region never clips the animated plate.
    /// Across the axis it covers the plate at rest and the full window
    /// thickness while icons are magnified.
    fn update_region(&mut self) {
        let rest = layout::compute_aligned(self.items.len(), &self.metrics, self.axis_len, None, self.align());
        // While hovered (and until the shrink animation ends) the plate can
        // grow past its resting size; the region must not clip it. At rest it
        // matches the plate, so clicks beside the dock reach the windows below.
        let grow = if self.expanded { self.metrics.max_growth() } else { 0.0 };
        // Hovered, an end icon's name pill can reach past the plate: leave
        // it room, or the window region cuts it off.
        let grow = grow + if self.expanded && self.cfg.dock.labels { LABEL_ROOM * self.dpi_scale() } else { 0.0 };
        let mut start = (rest.plate_start - grow).max(0.0).floor() as i32;
        let mut end = (rest.plate_start + rest.plate_length + grow).min(self.axis_len).ceil() as i32;
        if self.cfg.dock.full_width() {
            (start, end) = (0, self.axis_len.ceil() as i32);
        }
        let t = self.thickness as i32;
        let gap = self.gap as i32;
        let pt = self.plate_thickness().ceil() as i32;
        let hidden = self.hidden >= 0.999 && self.hide_goal;
        let (c0, c1) = if hidden {
            // Only a strip on the screen edge, to bring the dock back.
            match self.cfg.dock.position {
                DockPosition::Left => (0, REVEAL_STRIP),
                _ => (t + gap - REVEAL_STRIP, t + gap),
            }
        } else if self.expanded {
            // The band between the dock and the screen edge counts as the
            // dock, so resting the pointer on the edge does not hide it.
            match self.cfg.dock.position {
                DockPosition::Left => (0, t + gap),
                _ => (0, t + gap),
            }
        } else {
            match self.cfg.dock.position {
                DockPosition::Left => (0, gap + pt),
                _ => (t - pt, t + gap),
            }
        };
        let region = if self.vertical() { (c0, start, c1, end) } else { (start, c0, end, c1) };
        if region == self.last_region || NO_REGION.with(|n| *n) {
            return;
        }
        self.last_region = region;
        unsafe {
            let rgn = CreateRectRgn(region.0, region.1, region.2, region.3);
            SetWindowRgn(self.hwnd, Some(rgn), true);
        }
    }

    // ---------------------------------------------------------------- input

    fn main_axis(&self, (x, y): (i32, i32)) -> f32 {
        if self.vertical() {
            y as f32
        } else {
            x as f32
        }
    }

    /// Distance of a window point from the screen-side edge of the window.
    fn depth(&self, pt: (i32, i32)) -> f32 {
        match self.cfg.dock.position {
            DockPosition::Bottom => self.thickness - pt.1 as f32,
            DockPosition::Right => self.thickness - pt.0 as f32,
            DockPosition::Left => pt.0 as f32 - self.gap,
        }
    }

    pub fn on_press(&mut self, pt: (i32, i32)) {
        self.swallow_release = false;
        let Some(index) = self.hit(pt) else { return };
        // Clears the "pressed since" bit, so only a press during the drag counts.
        unsafe {
            GetAsyncKeyState(i32::from(VK_ESCAPE.0));
        }
        self.press = Some(Press {
            index,
            start: pt,
            dragging: false,
            main: self.main_axis(pt),
            depth: self.depth(pt),
            foreground: unsafe { GetForegroundWindow() }.0 as isize,
        });
        unsafe {
            SetCapture(self.hwnd);
        }
        if self.cfg.dock.highlight == Highlight::Windows {
            self.render();
        }
    }

    /// Mouse moves while an icon is pressed. Returns false when the press
    /// is not (yet) a drag, so the move is handled as hover.
    fn drag_move(&mut self, pt: (i32, i32)) -> bool {
        let threshold = DRAG_THRESHOLD * self.dpi_scale();
        let (main, depth) = (self.main_axis(pt), self.depth(pt));
        let Some(p) = self.press.as_mut() else { return false };
        if !p.dragging {
            let (dx, dy) = ((pt.0 - p.start.0) as f32, (pt.1 - p.start.1) as f32);
            if dx.hypot(dy) < threshold {
                return false;
            }
            p.dragging = true;
            self.preview_hover = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW);
            }
            // Keeps checking for Esc while the pointer rests.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_HOVER, HOVER_POLL_MS, None);
            }
        }
        p.main = main;
        p.depth = depth;
        self.cursor = None;
        self.expanded = true;
        if self.drag_cancelled() {
            self.cancel_drag();
        } else {
            self.render();
        }
        true
    }

    /// Esc (seen even though the dock never has the keyboard focus, and
    /// also when injected by remote tools) or a change of foreground window
    /// cancels a drag.
    fn drag_cancelled(&self) -> bool {
        let Some(p) = self.press.as_ref().filter(|p| p.dragging) else { return false };
        let esc = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } as u16 & 0x8001 != 0;
        esc || unsafe { GetForegroundWindow() }.0 as isize != p.foreground
    }

    fn cancel_drag(&mut self) {
        if self.press.take().is_none() {
            return;
        }
        log::info!("dock: drag cancelled");
        self.swallow_release = true;
        unsafe {
            let _ = ReleaseCapture();
        }
        self.render();
        self.settle();
    }

    pub fn on_release(&mut self, pt: (i32, i32)) {
        if std::mem::take(&mut self.swallow_release) {
            return;
        }
        if self.drag_cancelled() {
            self.cancel_drag();
            return;
        }
        let press = self.press.take();
        unsafe {
            let _ = ReleaseCapture();
        }
        match press {
            Some(p) if p.dragging => {
                self.finish_drag(&p);
                self.render();
                self.settle();
            }
            _ => self.on_click(pt, false),
        }
        self.on_mouse_move(pt);
    }

    /// The mouse capture was taken away (Esc, another window): cancel.
    pub fn on_capture_lost(&mut self) {
        if self.press.take().is_some_and(|p| p.dragging) {
            self.render();
            self.settle();
        }
    }

    /// After a drag: shrink the input region back once the icons are at
    /// rest, unless the mouse is over the dock again by then.
    fn settle(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SHRINK, self.cfg.dock.animation_ms + 80, None);
        }
    }

    fn finish_drag(&mut self, p: &Press) {
        let n = self.items.len();
        if p.index >= n {
            return;
        }
        if self.items[p.index].key == POWER_KEY || self.items[p.index].key == TRASH_KEY {
            return;
        }
        let to = layout::slot_at_aligned(n, &self.metrics, self.axis_len, p.main, self.align());
        let pulled_out = p.depth > self.metrics.thickness() + PULL_OUT * self.dpi_scale();
        let outcome = layout::drag_outcome(self.pinned_count(), p.index, to, pulled_out);
        log::info!("dock: drag of {} ends with {outcome:?}", self.items[p.index].name);
        let mut order: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
        let key = order.remove(p.index);
        match outcome {
            DragOutcome::Stay => return,
            DragOutcome::Unpin => self.cfg.pinned.retain(|a| a.path.to_lowercase() != key),
            DragOutcome::Reorder { to, .. } => order.insert(to, key),
            DragOutcome::Pin { at } => {
                let it = &self.items[p.index];
                if it.path.is_empty() {
                    return;
                }
                let pin = new_pin(it);
                order.insert(at, pin.path.to_lowercase());
                self.cfg.pinned.push(pin);
            }
            DragOutcome::MoveRunning { to } => {
                let item = self.items.remove(p.index);
                self.items.insert(to.min(self.items.len()), item);
                self.render();
                return;
            }
        }
        // The pinned list follows the new order on screen.
        self.cfg.pinned.sort_by_key(|a| order.iter().position(|k| *k == a.path.to_lowercase()).unwrap_or(usize::MAX));
        self.save_pins();
    }

    fn save_pins(&mut self) {
        // Group icons show their apps: draw them again.
        self.icon_cache.retain(|k, _| config::tile_of(k) != Some(DockTile::Group));
        if let Err(e) = self.cfg.save(&config::config_path()) {
            log::error!("could not save settings: {e}");
        }
        self.saved = Some(self.cfg.clone());
        self.sync_items();
        // Existing group items keep their visual: give it the new picture.
        for i in 0..self.items.len() {
            if config::tile_of(&self.items[i].key) == Some(DockTile::Group) {
                let (key, path) = (self.items[i].key.clone(), self.items[i].path.clone());
                if let Some(b) = self.brush_for(&key, &path, None) {
                    let _ = self.items[i].visual.SetBrush(&b);
                }
            }
        }
        self.render();
    }

    /// Files dragged from other apps. A hidden dock comes back for them.
    /// Held over an open app, they bring its window forward, to be dropped
    /// there; dropped between icons, they are pinned where the gap opens;
    /// dropped on the Recycle Bin, they go to it. Called synchronously by the
    /// drop target.
    pub fn on_drop_event(&mut self, kind: DropKind, event: &DropEvent) -> isize {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let local = (event.x - rc.left, event.y - rc.top);
        match kind {
            DropKind::Enter => {
                let paths: Vec<PathBuf> = event.paths.iter().filter(|p| p.exists()).cloned().collect();
                if paths.is_empty() {
                    return REFUSE;
                }
                self.incoming = Some(Incoming { paths, pos: None, on_trash: false, on_app: None });
                self.drop_over(local)
            }
            DropKind::Over => self.drop_over(local),
            DropKind::Leave => {
                self.incoming = None;
                self.set_spring(None);
                self.render();
                self.drop_done();
                REFUSE
            }
            DropKind::Drop => {
                if self.incoming.as_ref().is_some_and(|i| i.on_trash) {
                    let paths = self.incoming.take().map(|i| i.paths).unwrap_or_default();
                    recycle::move_to_bin(self.hwnd, &paths);
                    self.trash_checked = None;
                    self.sync_items();
                    self.render();
                    self.drop_done();
                    return ACCEPT;
                }
                if self.incoming.as_ref().is_some_and(|i| i.on_app.is_some()) {
                    // Let go before the window came forward: show it now. The
                    // files stay where they are. The timer runs after this
                    // call, so the source app is not kept waiting.
                    self.incoming = None;
                    if self.spring.is_some() {
                        unsafe {
                            SetTimer(Some(self.hwnd), TIMER_SPRING, 1, None);
                        }
                    }
                    self.render();
                    self.drop_done();
                    return REFUSE;
                }
                let at = self.incoming_slot();
                let incoming = self.incoming.take();
                let (Some(at), Some(incoming)) = (at, incoming) else {
                    self.render();
                    self.drop_done();
                    return REFUSE;
                };
                // Slots count the power button; the pinned list does not.
                let lead = usize::from(self.items.first().is_some_and(|i| i.key == POWER_KEY));
                let mut at = at.saturating_sub(lead).min(self.cfg.pinned.len());
                for path in incoming.paths {
                    let path = path.to_string_lossy().into_owned();
                    if self.cfg.pinned.iter().any(|a| a.path.eq_ignore_ascii_case(&path)) {
                        continue;
                    }
                    log::info!("dock: pinned {path} by drop");
                    self.cfg.pinned.insert(at, PinnedApp { path, args: None, name: None });
                    at += 1;
                }
                self.save_pins();
                self.drop_done();
                ACCEPT
            }
        }
    }

    /// The files left or were dropped: the dock may shrink and hide again.
    fn drop_done(&self) {
        self.settle();
        self.schedule_autohide();
    }

    /// Starts the wait before the window of app `key` comes forward, or
    /// cancels it.
    fn set_spring(&mut self, key: Option<String>) {
        unsafe {
            if key.is_some() {
                SetTimer(Some(self.hwnd), TIMER_SPRING, SPRING_MS, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_SPRING);
            }
        }
        self.spring = key;
    }

    /// Brings the app that files are held over to the front, restoring it
    /// when minimized.
    fn spring_open(&mut self) {
        let Some(key) = self.spring.take() else { return };
        let Some(it) = self.items.iter().find(|it| it.key == key) else { return };
        let fg = windows_list::foreground();
        if it.windows.iter().any(|w| w.hwnd == fg) {
            return;
        }
        if let Some(w) = it.windows.first() {
            log::info!("dock: files held over {}: bringing its window forward", it.name);
            windows_list::activate(w.handle());
            self.schedule_refresh();
        }
    }

    fn drop_over(&mut self, local: (i32, i32)) -> isize {
        let main = self.main_axis(local);
        let on_trash = self.over_trash(main);
        let app = if on_trash { None } else { self.app_at(main) };
        let on_app = app.map(|i| self.items[i].key.clone());
        let Some(incoming) = self.incoming.as_mut() else { return REFUSE };
        incoming.pos = Some(main);
        incoming.on_trash = on_trash;
        if incoming.on_app != on_app {
            incoming.on_app = on_app.clone();
            self.set_spring(on_app);
        }
        self.cursor = None;
        // Mouse messages stop during a drag, so a hidden dock learns here
        // that the pointer reached the screen edge.
        if self.hide_goal {
            self.hide_goal = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
            }
        }
        self.expanded = true;
        self.render();
        ACCEPT
    }

    pub fn on_mouse_move(&mut self, pt: (i32, i32)) {
        if self.drag_move(pt) {
            return;
        }
        let pos = self.main_axis(pt);
        let l = self.shown_layout();
        // Distance from the screen edge: the label band above the magnified
        // icons does not count as the dock.
        let depth = self.depth(pt);
        let off_plate = !self.cfg.dock.full_width() && (pos < l.plate_start || pos > l.plate_start + l.plate_length);
        if off_plate || depth > self.metrics.thickness() + self.lift_px {
            self.on_mouse_leave();
            return;
        }
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
                let _ = KillTimer(Some(self.hwnd), TIMER_SHRINK);
                SetTimer(Some(self.hwnd), TIMER_HOVER, HOVER_POLL_MS, None);
            }
            self.tracking = true;
        }
        if !self.expanded {
            // Widen the input region first: Windows applies it a frame or
            // two after the visuals, so growing at once clips the icons.
            self.expanded = true;
            self.update_region();
            self.region_ready = Instant::now() + REGION_DELAY;
        }
        self.cursor = Some(pos);
        self.last_cursor = Some(pos);
        if self.hide_goal {
            self.hide_goal = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
            }
        }
        self.render();
        self.update_preview_hover();
    }

    // ------------------------------------------------------------- previews

    /// Tracks the app under the pointer; its previews appear after a delay,
    /// or at once when previews are already open.
    fn update_preview_hover(&mut self) {
        let dragging = self.press.as_ref().is_some_and(|p| p.dragging);
        let index = if self.cfg.dock.previews && !dragging && self.incoming.is_none() {
            let shown = self.shown_layout();
            self.cursor.and_then(|c| shown.hit(c, &self.metrics)).filter(|&i| !self.items[i].windows.is_empty())
        } else {
            None
        };
        let key = index.map(|i| self.items[i].key.clone());
        if key == self.preview_hover {
            return;
        }
        self.preview_hover = key;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW);
        }
        if self.preview_hover.is_some() {
            // With previews open, switch only once the pointer rests on the
            // new icon: crossing icons on the way to the panel must not.
            let delay = if self.previews_open.is_some() { PREVIEW_SWITCH_MS } else { self.cfg.dock.preview_delay_ms };
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_PREVIEW, delay.max(1), None);
            }
        }
    }

    fn make_preview_request(&mut self) {
        let Some(key) = self.preview_hover.clone() else { return };
        let Some(i) = self.items.iter().position(|it| it.key == key) else { return };
        if self.items[i].windows.is_empty() {
            return;
        }
        let shown = self.shown_layout();
        let Some(lay) = shown.items.get(i).copied() else { return };
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let m = self.metrics;
        let s = self.dpi_scale();
        let gap = 6.0 * s;
        // From the screen edge to the far side of the icon at full size.
        let reach = m.padding + m.icon * m.max_scale.max(lay.scale) + self.lift_px + gap;
        let t = self.thickness;
        let center = lay.center.round() as i32;
        let anchor = match self.cfg.dock.position {
            DockPosition::Bottom => (rc.left + center, rc.top + (t - reach).round() as i32),
            DockPosition::Left => (rc.left + (self.gap + reach).round() as i32, rc.top + center),
            DockPosition::Right => (rc.left + (t - reach).round() as i32, rc.top + center),
        };
        self.preview_request = Some(PreviewRequest {
            key,
            windows: self.items[i].windows.clone(),
            anchor,
            position: self.cfg.dock.position,
            scale: s,
        });
    }

    pub fn take_preview_request(&mut self) -> Option<PreviewRequest> {
        self.preview_request.take()
    }

    /// The app with windows under the pointer, if any.
    pub fn hovered_app(&self) -> Option<&str> {
        self.preview_hover.as_deref()
    }

    /// Whether the Start menu is open (see [`Dock::start_open`]).
    pub fn set_start_open(&mut self, open: bool) {
        if open && !self.start_open {
            let _ = self.label.hide();
        }
        self.start_open = open;
    }

    /// Whether a stack panel is open (see [`Dock::stack_open`]).
    pub fn set_stack_open(&mut self, open: bool) {
        if open != self.stack_open {
            self.stack_open = open;
            if open {
                let _ = self.label.hide();
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
                }
            } else {
                self.schedule_autohide();
            }
        }
    }

    pub fn set_previews_open(&mut self, key: Option<String>) {
        if key != self.previews_open {
            self.previews_open = key;
            self.render();
        }
    }

    pub fn on_mouse_leave(&mut self) {
        if self.press.as_ref().is_some_and(|p| p.dragging) {
            return;
        }
        if self.preview_hover.take().is_some() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW);
            }
        }
        self.schedule_autohide();
        if !self.tracking && self.cursor.is_none() {
            return;
        }
        self.tracking = false;
        self.cursor = None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_HOVER);
            SetTimer(Some(self.hwnd), TIMER_SHRINK, self.cfg.dock.animation_ms + 80, None);
        }
        self.render();
    }

    /// Checks the real cursor position while hovered. Leave notifications can
    /// be lost when the window region changes, which left icons magnified.
    fn poll_hover(&mut self) {
        if self.drag_cancelled() {
            self.cancel_drag();
            return;
        }
        if self.press.is_some() || self.incoming.is_some() {
            return;
        }
        let mut p = POINT::default();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let inside = p.x >= rc.left && p.x < rc.right && p.y >= rc.top && p.y < rc.bottom;
        if inside {
            self.on_mouse_move((p.x - rc.left, p.y - rc.top));
        } else {
            self.on_mouse_leave();
        }
    }

    fn hit(&self, pt: (i32, i32)) -> Option<usize> {
        self.shown_layout().hit(self.main_axis(pt), &self.metrics)
    }

    /// The dock may slide away now: always with `autohide`, or while a
    /// window overlaps it with `hide_when_covered`.
    fn hides(&self) -> bool {
        !self.held && (self.cfg.dock.autohide || self.covered)
    }

    /// Keeps the dock on screen (the Start menu is open, with
    /// `[start] show_dock`) or lets it hide again.
    pub fn hold(&mut self, on: bool) {
        if on == self.held {
            return;
        }
        self.held = on;
        if on {
            self.hide_goal = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
            }
            self.update_region();
        } else {
            self.schedule_autohide();
        }
        self.render();
    }

    fn schedule_autohide(&self) {
        if self.hides() {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_AUTOHIDE, self.cfg.dock.autohide_delay_ms.max(1), None);
            }
        }
    }

    /// A display frame while animating.
    pub fn on_frame(&mut self) {
        self.clock.frame_done();
        self.render();
    }

    pub fn on_click(&mut self, pt: (i32, i32), middle: bool) {
        if let Some(i) = self.hit(pt) {
            self.press_item(i, middle);
        }
    }

    /// What a click on icon `i` does.
    fn press_item(&mut self, i: usize, middle: bool) {
        let it = &self.items[i];
        if it.key == POWER_KEY {
            self.power_menu();
            return;
        }
        if config::tile_of(&it.key) == Some(DockTile::Group) {
            let id = it.key.clone();
            self.request_stack(i, StackSource::Group(id));
            return;
        }
        if let Some(tile) = config::tile_of(&it.key) {
            self.widgets_requested = tile.is_widget();
            return;
        }
        if it.key == TRASH_KEY {
            launch::open("explorer.exe", Some("shell:RecycleBinFolder"));
            return;
        }
        if !middle && it.windows.is_empty() && std::path::Path::new(&it.path).is_dir() {
            let folder = it.path.clone();
            self.request_stack(i, StackSource::Folder(folder));
            return;
        }
        if middle || it.windows.is_empty() {
            if !it.path.is_empty() {
                launch::open(&it.path, it.args.as_deref());
                self.pulse_launch(i);
            }
            return;
        }
        let fg = windows_list::foreground();
        match it.windows.iter().position(|w| w.hwnd == fg) {
            // Focused app with one window: minimize. Several windows: bring the
            // one at the bottom of the stack forward, which cycles through all.
            Some(_) if it.windows.len() == 1 => windows_list::minimize(it.windows[0].handle()),
            Some(_) => windows_list::activate(it.windows[it.windows.len() - 1].handle()),
            None => windows_list::activate(it.windows[0].handle()),
        }
        self.schedule_refresh();
    }

    pub fn on_context_menu(&mut self, pt: (i32, i32)) {
        use crate::menu::{glyph, Entry};
        let target = self.hit(pt);
        let _ = self.label.hide();
        let lang = self.lang;
        let t = |text| tr(lang, text);
        let customize = Entry::Page {
            glyph: Some(glyph::PERSONALIZE),
            label: t(Text::CustomizeDock).to_string(),
            entries: vec![
                Entry::item(CMD_ADD_SPACER, glyph::ADD, t(Text::AddSpacer)),
                Entry::item(CMD_ADD_SEPARATOR, glyph::ADD, t(Text::AddSeparator)),
                Entry::item(CMD_ADD_WEATHER, glyph::ADD, t(Text::AddWeatherTile)),
                Entry::item(CMD_ADD_FOCUS, glyph::ADD, t(Text::AddFocusTile)),
                Entry::item(CMD_ADD_GROUP, glyph::ADD, add_group_word(lang)),
                Entry::item(CMD_ADD_CLOCK, glyph::ADD, add_clock_word(lang)),
                Entry::Line,
                Entry::item(CMD_SETTINGS, glyph::SETTINGS, t(Text::LunarSettings)),
                Entry::item(CMD_EDIT_CONFIG, glyph::EDIT, t(Text::EditSettings)),
                Entry::item(CMD_RELOAD, glyph::REFRESH, t(Text::ReloadSettings)),
            ],
        };
        let mut entries = Vec::new();
        match target {
            Some(i) if self.items[i].key == TRASH_KEY => {
                let it = &self.items[i];
                entries.push(Entry::Header {
                    icon: it.visual.Brush().ok(),
                    title: t(Text::RecycleBin).to_string(),
                    note: None,
                });
                entries.push(Entry::item(CMD_OPEN_TRASH, glyph::FOLDER, t(Text::OpenRecycleBin)));
                entries.push(
                    Entry::danger(CMD_EMPTY_TRASH, glyph::DELETE, t(Text::EmptyRecycleBin))
                        .disabled(self.trash_empty == Some(true)),
                );
                entries.push(Entry::Line);
                entries.push(customize);
            }
            Some(i) if self.items[i].key != POWER_KEY => {
                let it = &self.items[i];
                let tile = config::tile_of(&it.key).is_some();
                let open = it.windows.len();
                let note = match open {
                    0 if it.pinned => t(Text::PinnedNotOpen).to_string(),
                    0 => String::new(),
                    1 => t(Text::OneWindowOpen).to_string(),
                    n => t(Text::WindowsOpen).replace("{n}", &n.to_string()),
                };
                entries.push(Entry::Header {
                    icon: it.visual.Brush().ok(),
                    title: it.name.clone(),
                    note: (!note.is_empty()).then_some(note),
                });
                // Its windows: a click shows one, its X closes it.
                if open > 0 {
                    entries.push(Entry::Line);
                    let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                    for (n, w) in it.windows.iter().enumerate().take(CMD_WINDOW_MAX) {
                        let title = if w.title.trim().is_empty() { it.name.clone() } else { w.title.clone() };
                        entries.push(Entry::Window {
                            id: CMD_WINDOW + n,
                            close: CMD_CLOSE_ONE + n,
                            label: title,
                            active: w.handle() == front,
                        });
                    }
                }
                entries.push(Entry::Line);
                if !it.path.is_empty() && !tile {
                    entries.push(Entry::item(CMD_NEW_WINDOW, glyph::NEW_WINDOW, t(Text::NewWindow)));
                }
                let (pin_glyph, pin_text) = match (tile, it.pinned) {
                    (true, _) => (glyph::UNPIN, Text::RemoveFromDock),
                    (false, true) => (glyph::UNPIN, Text::Unpin),
                    (false, false) => (glyph::PIN, Text::Pin),
                };
                entries.push(Entry::item(CMD_PIN, pin_glyph, t(pin_text)));
                if config::tile_of(&it.key) == Some(DockTile::Group) {
                    entries.push(Entry::item(CMD_UNGROUP, glyph::UNPIN, ungroup_word(lang)));
                } else if !tile && !it.path.is_empty() {
                    // Into an app group: one of the dock's, or a new one.
                    let mut page: Vec<Entry> = self
                        .cfg
                        .groups
                        .iter()
                        .enumerate()
                        .filter(|(_, g)| self.cfg.pinned.iter().any(|p| p.path.eq_ignore_ascii_case(&g.id)))
                        .map(|(k, g)| Entry::item(CMD_GROUP + k, glyph::FOLDER, &g.name))
                        .collect();
                    if !page.is_empty() {
                        page.push(Entry::Line);
                    }
                    page.push(Entry::item(CMD_NEW_GROUP_WITH, glyph::ADD, new_group_word(lang)));
                    entries.push(Entry::Page {
                        glyph: Some(glyph::FOLDER),
                        label: add_to_group_word(lang).to_string(),
                        entries: page,
                    });
                }
                if open > 0 {
                    let close = if open > 1 { Text::CloseAllWindows } else { Text::CloseWindow };
                    entries.push(Entry::danger(CMD_CLOSE, glyph::CLOSE, t(close)));
                }
                entries.push(Entry::Line);
                entries.push(customize);
            }
            _ => {
                // The dock itself.
                entries.push(Entry::Header {
                    icon: None,
                    title: t(Text::DockTitle).to_string(),
                    note: Some(t(Text::DockNote).to_string()),
                });
                entries.push(Entry::Line);
                entries.push(Entry::item(CMD_ADD_SPACER, glyph::ADD, t(Text::AddSpacer)));
                entries.push(Entry::item(CMD_ADD_SEPARATOR, glyph::ADD, t(Text::AddSeparator)));
                entries.push(Entry::item(CMD_ADD_WEATHER, glyph::ADD, t(Text::AddWeatherTile)));
                entries.push(Entry::item(CMD_ADD_FOCUS, glyph::ADD, t(Text::AddFocusTile)));
                entries.push(Entry::item(CMD_ADD_GROUP, glyph::ADD, add_group_word(lang)));
                entries.push(Entry::item(CMD_ADD_CLOCK, glyph::ADD, add_clock_word(lang)));
                entries.push(Entry::Line);
                entries.push(Entry::item(CMD_SETTINGS, glyph::SETTINGS, t(Text::LunarSettings)));
                entries.push(Entry::item(CMD_EDIT_CONFIG, glyph::EDIT, t(Text::EditSettings)));
                entries.push(Entry::item(CMD_RELOAD, glyph::REFRESH, t(Text::ReloadSettings)));
                entries.push(Entry::Line);
                entries.push(Entry::danger(CMD_QUIT, glyph::POWER, t(Text::Quit)));
            }
        }
        let (at, side) = self.menu_anchor();
        let work = shell_win::monitors::chosen().work;
        if let Some(cmd) = crate::menu::show(&self.comp, entries, at, side, work) {
            self.run_command(cmd, target);
        }
    }

    /// Where a dock menu opens: from the pointer, on the side away from
    /// the screen edge the dock sits on.
    fn menu_anchor(&self) -> (POINT, crate::menu::Side) {
        use crate::menu::Side;
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let plate = self.footprint();
        match self.cfg.dock.position {
            config::DockPosition::Bottom => (POINT { x: cursor.x, y: plate.top }, Side::Above),
            config::DockPosition::Left => (POINT { x: plate.right, y: cursor.y }, Side::Right),
            config::DockPosition::Right => (POINT { x: plate.left, y: cursor.y }, Side::Left),
        }
    }

    /// A pinned folder or an app group opens as a stack: a panel of big
    /// icons next to the dock icon, like the stacks of the macOS dock.
    fn request_stack(&mut self, i: usize, source: StackSource) {
        let mut more = 0;
        let (title, cells) = match &source {
            StackSource::Folder(folder) => {
                let by_name = self.stacks_by_name.contains(&folder.to_lowercase());
                let (total, entries) = folder_entries(std::path::Path::new(folder), STACK_ITEMS, by_name);
                more = total.saturating_sub(entries.len());
                let cells = entries
                    .into_iter()
                    .map(|(name, path)| StackCell { name, path: path.to_string_lossy().into_owned(), args: None })
                    .collect();
                (self.items[i].name.clone(), cells)
            }
            StackSource::Group(id) => {
                let Some(g) = self.cfg.group(id) else { return };
                let cells = g
                    .apps
                    .iter()
                    .map(|a| StackCell {
                        name: a.name.clone().unwrap_or_else(|| app_name(&a.path)),
                        path: a.path.clone(),
                        args: a.args.clone(),
                    })
                    .collect();
                (g.name.clone(), cells)
            }
            StackSource::Shelf => return,
        };
        let by_name = match &source {
            StackSource::Folder(f) => self.stacks_by_name.contains(&f.to_lowercase()),
            _ => false,
        };
        let Some(anchor) = self.anchor_of(i) else { return };
        let _ = self.label.hide();
        self.stack_request =
            Some(StackRequest { title, source, cells, by_name, more, anchor, side: self.cfg.dock.position });
    }

    pub fn take_stack_request(&mut self) -> Option<StackRequest> {
        self.stack_request.take()
    }

    /// Carries out what was done in a stack panel. Returns a fresh request
    /// when the open panel should show the change.
    pub fn on_stack_action(&mut self, source: StackSource, action: StackAction, cell: Option<StackCell>) {
        let reopen = |dock: &mut Self, source: StackSource| {
            let key = match &source {
                StackSource::Folder(f) => f.to_lowercase(),
                StackSource::Group(g) => g.to_lowercase(),
                StackSource::Shelf => return,
            };
            if let Some(i) = dock.items.iter().position(|it| it.key == key) {
                dock.request_stack(i, source);
            }
        };
        match action {
            StackAction::Open(_) => {
                if let Some(c) = cell {
                    // An app of a group that is already open comes to the
                    // front instead of starting again.
                    let key = c.path.to_lowercase();
                    let open = matches!(source, StackSource::Group(_))
                        .then(|| self.items.iter().find(|it| it.key == key && !it.windows.is_empty()))
                        .flatten()
                        .map(|it| it.windows[0].handle());
                    match open {
                        Some(w) => windows_list::activate(w),
                        None => {
                            launch::open(&c.path, c.args.as_deref());
                        }
                    }
                }
            }
            StackAction::Reveal(_) => {
                if let Some(c) = cell {
                    launch::show_in_folder(&c.path);
                }
            }
            StackAction::OpenFolder => {
                if let StackSource::Folder(f) = &source {
                    launch::open(f, None);
                }
            }
            StackAction::SortByName(by_name) => {
                if let StackSource::Folder(f) = &source {
                    let key = f.to_lowercase();
                    self.stacks_by_name.retain(|k| *k != key);
                    if by_name {
                        self.stacks_by_name.push(key);
                    }
                }
                reopen(self, source);
            }
            StackAction::TakeOut(n) => {
                if let StackSource::Group(id) = &source {
                    log::info!("dock: took an app out of {id}");
                    self.cfg.take_from_group(id, n);
                    self.icon_cache.remove(&id.to_lowercase());
                    self.save_pins();
                }
                reopen(self, source);
            }
            StackAction::Ungroup => {
                if let StackSource::Group(id) = &source {
                    log::info!("dock: undid {id}");
                    self.cfg.remove_group(id);
                    self.save_pins();
                }
            }
            // The shelf's own actions are the host's.
            StackAction::Copy(_) | StackAction::CopyAll | StackAction::Remove(_) | StackAction::Clear => {}
        }
    }

    /// Screen point at the far side of item `i` from the dock's edge, where
    /// panels about it point.
    fn anchor_of(&self, i: usize) -> Option<(i32, i32)> {
        let shown = self.shown_layout();
        let lay = shown.items.get(i).copied()?;
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let m = self.metrics;
        let s = self.dpi_scale();
        let reach = m.padding + m.icon * m.max_scale.max(lay.scale) + self.lift_px + 6.0 * s;
        let t = self.thickness;
        let center = lay.center.round() as i32;
        Some(match self.cfg.dock.position {
            DockPosition::Bottom => (rc.left + center, rc.top + (t - reach).round() as i32),
            DockPosition::Left => (rc.left + (self.gap + reach).round() as i32, rc.top + center),
            DockPosition::Right => (rc.left + (t - reach).round() as i32, rc.top + center),
        })
    }

    /// The name over the Windows button: what a click on it opens.
    fn power_name(&self) -> String {
        let text = match self.cfg.shell.win_key {
            WinKeyAction::Menu => Text::StartMenu,
            _ => Text::PowerButton,
        };
        tr(self.lang, text).to_string()
    }

    /// The Windows button: the Lunar Start menu when the Windows key opens
    /// it, the power options otherwise.
    fn power_menu(&mut self) {
        if self.cfg.shell.win_key == WinKeyAction::Menu {
            self.start_requested = true;
            return;
        }
        // The menu opens at the cursor, over the button's name: hide it.
        let _ = self.label.hide();
        let (at, side) = self.menu_anchor();
        if crate::start::power_menu(&self.comp, self.lang, true, at, side) {
            self.settings_requested = true;
        }
    }

    fn run_command(&mut self, cmd: usize, target: Option<usize>) {
        match (cmd, target) {
            (CMD_PIN, Some(i)) => self.toggle_pin(i),
            (CMD_NEW_WINDOW, Some(i)) => {
                launch::open(&self.items[i].path, self.items[i].args.as_deref());
                self.pulse_launch(i);
            }
            (c, Some(i)) if (CMD_WINDOW..CMD_WINDOW + CMD_WINDOW_MAX).contains(&c) => {
                if let Some(w) = self.items[i].windows.get(c - CMD_WINDOW) {
                    windows_list::activate(w.handle());
                }
            }
            (c, Some(i)) if (CMD_CLOSE_ONE..CMD_CLOSE_ONE + CMD_WINDOW_MAX).contains(&c) => {
                if let Some(w) = self.items[i].windows.get(c - CMD_CLOSE_ONE) {
                    windows_list::close(w.handle());
                }
                self.schedule_refresh();
            }
            (CMD_CLOSE, Some(i)) => {
                for w in &self.items[i].windows {
                    windows_list::close(w.handle());
                }
                self.schedule_refresh();
            }
            (CMD_OPEN_TRASH, _) => {
                launch::open("explorer.exe", Some("shell:RecycleBinFolder"));
            }
            (CMD_EMPTY_TRASH, _) => {
                recycle::empty(self.hwnd);
                self.trash_checked = None;
                self.schedule_refresh();
            }
            (CMD_ADD_SPACER, _) => self.add_tile(DockTile::Spacer, target),
            (CMD_ADD_SEPARATOR, _) => self.add_tile(DockTile::Separator, target),
            (CMD_ADD_WEATHER, _) => self.add_tile(DockTile::Weather, target),
            (CMD_ADD_FOCUS, _) => self.add_tile(DockTile::Focus, target),
            (CMD_ADD_CLOCK, _) => self.add_tile(DockTile::Clock, target),
            (CMD_ADD_GROUP, _) => {
                let at = target.and_then(|i| self.pin_index(i));
                let id = self.cfg.new_group(at, group_word(self.lang));
                log::info!("dock: added {id}");
                self.save_pins();
            }
            (CMD_NEW_GROUP_WITH, Some(i)) => {
                let at = self.pin_index(i);
                let id = self.cfg.new_group(at, group_word(self.lang));
                let app = self.pin_of(i);
                self.cfg.add_to_group(&id, app);
                log::info!("dock: added {id} with an app");
                self.save_pins();
            }
            (CMD_UNGROUP, Some(i)) => {
                let id = self.items[i].key.clone();
                self.cfg.remove_group(&id);
                self.save_pins();
            }
            (c, Some(i)) if (CMD_GROUP..CMD_GROUP + 100).contains(&c) => {
                if let Some(id) = self.cfg.groups.get(c - CMD_GROUP).map(|g| g.id.clone()) {
                    let app = self.pin_of(i);
                    self.cfg.add_to_group(&id, app);
                    self.icon_cache.remove(&id.to_lowercase());
                    log::info!("dock: moved an app into {id}");
                    self.save_pins();
                }
            }
            (CMD_EDIT_CONFIG, _) => {
                launch::open(&config::config_path().to_string_lossy(), None);
            }
            (CMD_RELOAD, _) => self.reload_requested = true,
            (CMD_SETTINGS, _) => self.settings_requested = true,
            (CMD_QUIT, _) => request_exit(self.hwnd, 0, "Quit chosen in the dock menu"),
            _ => {}
        }
    }

    /// Updates the notification counts on the icons from the action
    /// center's list; redraws only when a count changed.
    pub fn set_badges(&mut self, counts: &[lunar_core::badges::AppCount]) {
        let on = self.cfg.dock.badges;
        // Called after every message: skip when nothing it depends on moved.
        let same_items = self.badge_items.len() == self.items.len()
            && self.badge_items.iter().zip(&self.items).all(|(k, it)| *k == it.key);
        if same_items && self.badge_counts == counts && self.badge_on == on {
            return;
        }
        self.badge_items = self.items.iter().map(|it| it.key.clone()).collect();
        self.badge_counts = counts.to_vec();
        self.badge_on = on;
        let mut changed = false;
        for i in 0..self.items.len() {
            let it = &self.items[i];
            let n = if on && it.key != POWER_KEY && it.key != TRASH_KEY && config::tile_of(&it.key).is_none() {
                lunar_core::badges::count_for(&it.name, &it.path, counts)
            } else {
                0
            };
            if it.badge.as_ref().map_or(0, |b| b.count) == n {
                continue;
            }
            changed = true;
            if let Err(e) = self.set_badge(i, n) {
                log::warn!("dock badge: {e}");
            }
        }
        if changed {
            self.render();
        }
    }

    fn set_badge(&mut self, i: usize, count: u32) -> Result<()> {
        if count == 0 {
            if let Some(b) = self.items[i].badge.as_mut() {
                b.count = 0;
            }
            return Ok(());
        }
        let s = self.dpi_scale() * self.cfg.dock.scale;
        let img = self.comp.graphics.text(
            &lunar_core::badges::label(count),
            &TextStyle {
                font: LABEL_FONT,
                size: 10.5 * s,
                weight: Weight::SemiBold,
                color: argb(255, 255, 255, 255),
                max_width: 60.0 * s,
            },
        )?;
        if self.items[i].badge.is_none() {
            let c = &self.comp.compositor;
            let disc = Rounded::filled(c, &self.icons_layer, argb(255, 232, 64, 64))?;
            let text = c.CreateSpriteVisual()?;
            self.icons_layer.Children()?.InsertAtTop(&text)?;
            self.items[i].badge = Some(Badge { count: 0, disc, text, size: (0.0, 0.0) });
        }
        let b = self.items[i].badge.as_mut().expect("badge just created");
        b.count = count;
        b.text.SetBrush(&img.brush)?;
        b.text.SetSize(Vector2 { x: img.width, y: img.height })?;
        b.size = (img.width, img.height);
        Ok(())
    }

    /// Adds a spacer or separator after the pinned item `target`, or at the
    /// end of the pins. It is then dragged like any pin.
    fn add_tile(&mut self, kind: DockTile, target: Option<usize>) {
        let lead = usize::from(self.items.first().is_some_and(|i| i.key == POWER_KEY));
        let pins = self.cfg.pinned.len();
        let at = match target {
            Some(i) if i < lead => 0,
            Some(i) if self.items[i].pinned => (i - lead + 1).min(pins),
            _ => pins,
        };
        let tile = PinnedApp::new_tile(kind, &self.cfg.pinned);
        log::info!("dock: added {}", tile.path);
        self.cfg.pinned.insert(at, tile);
        self.save_pins();
    }

    /// Index in the pinned list of dock item `i`, if it is pinned.
    fn pin_index(&self, i: usize) -> Option<usize> {
        let key = &self.items.get(i)?.key;
        self.cfg.pinned.iter().position(|p| p.path.to_lowercase() == *key)
    }

    /// Dock item `i` as a pin: its settings entry, or a new one for an app
    /// that is only running.
    fn pin_of(&self, i: usize) -> PinnedApp {
        let it = &self.items[i];
        self.pin_index(i).map(|n| self.cfg.pinned[n].clone()).unwrap_or_else(|| new_pin(it))
    }

    /// Pins `path` at the end of the dock, from the launcher. False when
    /// it is already there.
    pub fn pin_app(&mut self, path: String, name: String) -> bool {
        let key = path.to_lowercase();
        if self.cfg.pinned.iter().any(|p| p.path.to_lowercase() == key) {
            return false;
        }
        self.cfg.pinned.push(PinnedApp { path, args: None, name: Some(name) });
        self.save_pins();
        true
    }

    /// Takes `paths` (any of them, letter case ignored) off the dock, from
    /// the launcher. False when none was pinned.
    pub fn unpin_app(&mut self, paths: &[String]) -> bool {
        let before = self.cfg.pinned.len();
        self.cfg.pinned.retain(|p| !paths.iter().any(|q| q.eq_ignore_ascii_case(&p.path)));
        if self.cfg.pinned.len() == before {
            return false;
        }
        self.save_pins();
        true
    }

    fn toggle_pin(&mut self, i: usize) {
        let it = &self.items[i];
        if it.key == POWER_KEY || it.key == TRASH_KEY {
            return;
        }
        if config::tile_of(&it.key) == Some(DockTile::Group) {
            let id = it.key.clone();
            self.cfg.remove_group(&id);
        } else if it.pinned {
            let key = it.key.clone();
            self.cfg.pinned.retain(|p| p.path.to_lowercase() != key);
        } else if !it.path.is_empty() {
            let pin = new_pin(it);
            self.cfg.pinned.push(pin);
        }
        self.save_pins();
    }

    // ------------------------------------------------------- system events

    /// Re-reads the open windows shortly (after a window was switched or
    /// closed elsewhere).
    pub fn refresh_soon(&self) {
        self.schedule_refresh();
    }

    fn schedule_refresh(&self) {
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_REFRESH, REFRESH_DELAY_MS, None);
        }
    }

    pub fn on_timer(&mut self, id: usize) {
        match id {
            TIMER_REFRESH => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_REFRESH);
                }
                self.sync_items();
                self.render();
            }
            TIMER_HOVER => self.poll_hover(),
            TIMER_AUTOHIDE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
                }
                let busy =
                    self.press.is_some() || self.incoming.is_some() || self.previews_open.is_some() || self.stack_open;
                if busy {
                    self.schedule_autohide();
                } else if self.cursor.is_none() && self.hides() {
                    self.hide_goal = true;
                    self.render();
                }
            }
            TIMER_PREVIEW => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW);
                }
                self.make_preview_request();
            }
            TIMER_SHRINK => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_SHRINK);
                }
                // Still sliding back: the region must not clip the plate yet;
                // the render that comes to rest shrinks it.
                if self.cursor.is_none() && self.press.is_none() && self.incoming.is_none() && !self.animating {
                    self.expanded = false;
                    self.update_region();
                }
            }
            TIMER_LEAVE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_LEAVE);
                }
                for it in std::mem::take(&mut self.leaving) {
                    self.drop_item(&it);
                }
            }
            TIMER_SPRING => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_SPRING);
                }
                self.spring_open();
            }
            TIMER_COVER => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_COVER);
                }
                self.update_covered();
            }
            TIMER_WATCH => {
                // "Minimize all" (Win + M) or an app can minimize the dock,
                // parking it in a corner: it is never meant to be.
                if unsafe { IsIconic(self.hwnd) }.as_bool() {
                    log::info!("dock was minimized by something else: restoring it");
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    }
                    self.layout_window();
                    self.render();
                } else if !self.fullscreen && self.moved_away() {
                    log::info!("dock was moved by something else: putting it back");
                    self.layout_window();
                    self.render();
                }
                self.update_fullscreen();
                self.update_covered();
                // Explorer sometimes brings its taskbar back (updates, restarts).
                if self.taskbar_hidden && taskbar::any_visible() {
                    taskbar::hide();
                }
            }
            _ => {}
        }
    }

    /// Handles a registered shortcut. Returns true for the launcher one.
    pub fn on_hotkey(&mut self, id: i32) -> bool {
        if id == HOTKEY_EMERGENCY {
            log::warn!("emergency hotkey: restoring the native taskbar and quitting");
            request_exit(self.hwnd, 0, "emergency hotkey");
        }
        id == HOTKEY_LAUNCHER
    }

    pub fn on_appbar_notify(&mut self, code: u32, lparam: LPARAM) {
        match code {
            ABN_POSCHANGED => {
                self.layout_window();
                self.render();
            }
            ABN_FULLSCREENAPP => {
                log::debug!("system full-screen notification: {}", lparam.0 != 0);
                self.update_fullscreen();
            }
            _ => {}
        }
    }

    /// Hides the dock while a full-screen app (game, video, F11 browser) is in
    /// the foreground, like the macOS dock, and keeps it above every other
    /// window the rest of the time.
    fn update_fullscreen(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            return;
        }
        let now = !fg.is_invalid() && covers_monitor(fg, Self::monitor_rect());
        if now != self.fullscreen {
            self.fullscreen = now;
            log::info!("full-screen app {}", if now { "entered: hiding dock" } else { "left: showing dock" });
            unsafe {
                let _ = ShowWindow(self.hwnd, if now { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
        if !self.fullscreen {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    pub fn on_display_change(&mut self) {
        self.layout_window();
        self.render();
        // Windows may now sit on another monitor than the dock.
        if self.cfg.dock.this_display_only {
            self.schedule_refresh();
        }
    }

    /// Logs where the dock sits and at what scale, after a monitor change.
    pub fn log_place(&self) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        log::info!(
            "dock: {},{},{},{} at {}% on monitor {}%",
            r.left,
            r.top,
            r.right,
            r.bottom,
            (self.dpi_scale() * 100.0).round(),
            monitors::chosen().dpi * 100 / 96
        );
    }

    /// A window was moved or resized by the user.
    /// A window of another app changed (see `WM_DOCK_LAYOUT`).
    pub fn on_layout_changed(&mut self) {
        shell_win::desktop::layout_handled();
        self.settle_cover();
    }

    /// Checks for overlap shortly, once a burst of window changes (a drag,
    /// a maximize animation) settles.
    fn settle_cover(&self) {
        if self.cfg.dock.hide_when_covered && !self.cfg.dock.autohide {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_COVER, COVER_SETTLE_MS, None);
            }
        }
    }

    /// Where the dock rests on screen, for windows that should open
    /// beside it rather than under it.
    pub fn footprint(&self) -> RECT {
        self.plate_screen_rect()
    }

    /// The dock's resting plate, with the band to the screen edge, in
    /// screen coordinates.
    fn plate_screen_rect(&self) -> RECT {
        let rest = layout::compute_aligned(self.items.len(), &self.metrics, self.axis_len, None, self.align());
        let (mut start, mut end) =
            (rest.plate_start.floor() as i32, (rest.plate_start + rest.plate_length).ceil() as i32);
        if self.cfg.dock.full_width() {
            (start, end) = (0, self.axis_len.ceil() as i32);
        }
        let t = self.thickness as i32;
        let gap = self.gap as i32;
        let pt = self.plate_thickness().ceil() as i32;
        let (c0, c1) = match self.cfg.dock.position {
            DockPosition::Left => (0, gap + pt),
            _ => (t - pt, t + gap),
        };
        let mut win = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut win);
        }
        if self.vertical() {
            RECT { left: win.left + c0, top: win.top + start, right: win.left + c1, bottom: win.top + end }
        } else {
            RECT { left: win.left + start, top: win.top + c0, right: win.left + end, bottom: win.top + c1 }
        }
    }

    /// Hides the dock while a window overlaps it and brings it back when
    /// none does (with `hide_when_covered`).
    fn update_covered(&mut self) {
        let smart = self.cfg.dock.hide_when_covered && !self.cfg.dock.autohide;
        let plate = self.plate_screen_rect();
        let own = self.own_cover.is_some_and(|r| intersects(r, plate));
        let now = smart && !self.fullscreen && (own || shell_win::desktop::overlaps(plate));
        if now == self.covered {
            return;
        }
        self.covered = now;
        log::debug!("dock {}", if now { "covered: hiding" } else { "uncovered: showing" });
        if now {
            self.schedule_autohide();
        } else if !self.cfg.dock.autohide {
            self.hide_goal = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
            }
            self.update_region();
            self.render();
        }
    }

    /// Tells the dock that one of Lunar's own windows covers `rect`, or
    /// none does, so it can step aside like it does for other windows.
    pub fn set_own_cover(&mut self, rect: Option<RECT>) {
        if rect != self.own_cover {
            self.own_cover = rect;
            self.update_covered();
            // Lunar's own window opened on purpose: step aside now rather
            // than after the autohide delay.
            if self.covered && rect.is_some() && self.cursor.is_none() {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_AUTOHIDE);
                }
                self.hide_goal = true;
                self.render();
            }
        }
    }

    pub fn on_window_moved(&mut self) {
        if self.cfg.dock.this_display_only {
            self.schedule_refresh();
        }
    }

    /// Messages whose ids are assigned at runtime (shell hook, TaskbarCreated).
    pub fn on_registered_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<()> {
        if msg == self.shell_msg && msg != 0 && wparam.0 == windows_list::SHELL_FLASH {
            self.on_flash(lparam.0);
            return Some(());
        }
        if msg == self.shell_msg && msg != 0 {
            self.update_fullscreen();
            self.settle_cover();
            self.schedule_refresh();
            return Some(());
        }
        if msg == self.taskbar_created_msg && msg != 0 && shell_win::tray::broadcast_recently() {
            // Our own tray host asked apps to re-add their icons.
            return Some(());
        }
        if msg == self.taskbar_created_msg && msg != 0 {
            log::info!("Explorer restarted; re-applying shell settings");
            self.explorer_restarted = true;
            self.appbar = None;
            if let Err(e) = self.apply_shell_settings() {
                log::error!("shell settings: {e}");
            }
            self.layout_window();
            self.render();
            return Some(());
        }
        None
    }

    /// Applies new settings: rebuilds the visuals and re-applies shell options.
    pub fn apply_config(&mut self, cfg: Config, lang: Lang) {
        self.cfg = cfg;
        self.lang = lang;
        match Self::create_layers(&self.comp, &self.win, &self.cfg) {
            Ok((glass, divider, layer, anim)) => {
                self.glass = glass;
                self.divider = divider;
                self.icons_layer = layer;
                self.item_anim = anim;
                match Label::new(&self.comp, &self.win) {
                    Ok(label) => self.label = label,
                    Err(e) => log::error!("could not rebuild the label: {e}"),
                }
                match Self::create_glow(&self.comp, &self.icons_layer) {
                    Ok(glow) => self.glow = glow,
                    Err(e) => log::error!("could not rebuild the glow: {e}"),
                }
                self.shown_plate = None;
                self.glow_at = None;
            }
            Err(e) => log::error!("could not rebuild visuals: {e}"),
        }
        self.label_cache.clear();
        self.items.clear();
        self.leaving.clear();
        self.icon_cache.clear();
        self.last_region = (0, 0, 0, 0);
        if let Err(e) = self.apply_shell_settings() {
            log::error!("shell settings: {e}");
        }
        self.layout_window();
        self.sync_items();
        if !self.cfg.dock.autohide {
            self.hide_goal = false;
        }
        self.covered = false;
        self.update_covered();
        self.schedule_autohide();
        self.render();
    }

    /// Settings the dock changed and saved itself, if any.
    pub fn take_saved_config(&mut self) -> Option<Config> {
        self.saved.take()
    }

    pub fn take_settings_request(&mut self) -> bool {
        std::mem::take(&mut self.settings_requested)
    }

    pub fn take_start_request(&mut self) -> bool {
        std::mem::take(&mut self.start_requested)
    }

    /// The Windows button's center along the dock, in screen pixels, when
    /// the dock has one: the Start menu opens over it.
    pub fn start_anchor(&self) -> Option<i32> {
        if self.items.first().is_none_or(|i| i.key != POWER_KEY) {
            return None;
        }
        let rest = layout::compute_aligned(self.items.len(), &self.metrics, self.axis_len, None, self.align());
        let center = rest.items.first()?.center.round() as i32;
        let mut win = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut win);
        }
        Some(if self.vertical() { win.top + center } else { win.left + center })
    }

    /// Explorer (re)started since the last call: other surfaces reserve
    /// their screen space again.
    pub fn take_explorer_restart(&mut self) -> bool {
        std::mem::take(&mut self.explorer_restarted)
    }

    pub fn take_reload_request(&mut self) -> bool {
        std::mem::take(&mut self.reload_requested)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }
}

/// True when `hwnd` is a full-screen app: it covers the whole monitor and is
/// not merely maximized, and it is not the desktop itself.
fn covers_monitor(hwnd: HWND, mon: RECT) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return false;
    }
    if unsafe { IsZoomed(hwnd) }.as_bool() || is_overlay(hwnd) || is_shell_surface(hwnd) {
        return false;
    }
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return false;
    }
    rc.left <= mon.left && rc.top <= mon.top && rc.right >= mon.right && rc.bottom >= mon.bottom
}

/// A window of Windows' own shell that takes the foreground without being an
/// app: the touch keyboard and emoji panel (TextInputHost), the Start and
/// Search hosts, and the like. Some of them cover the whole monitor while
/// invisible or cloaked, and must not hide the dock.
fn is_shell_surface(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || shell_win::windows_list::is_cloaked(hwnd) {
        return true;
    }
    let Some(exe) = shell_win::windows_list::exe_path_of(hwnd) else { return false };
    let file = exe.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        file.as_str(),
        "textinputhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchapp.exe"
            | "searchhost.exe"
            | "lockapp.exe"
    )
}

/// A window drawn over the screen that is not an app in use: clicks pass
/// through it, or it never takes focus, or it is a tool window (such as an
/// app's screen-sharing or recording frame). It covers the monitor without
/// being a full-screen app.
fn is_overlay(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    ex & (WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) != 0
}

/// The pin for an open app that is not pinned yet.
fn new_pin(it: &Item) -> PinnedApp {
    let app_id = it.windows.first().and_then(|w| w.app_id.as_deref());
    PinnedApp { path: programs::lasting_target(&it.path, app_id), args: None, name: Some(it.name.clone()) }
}

/// What to call a pinned app with no name in the settings: the program's
/// own description, else its file name.
fn app_name(path: &str) -> String {
    apps::exe_description(path).unwrap_or_else(|| file_stem(path))
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// The label over a tile: spacers and separators have none.
fn tile_name(tile: DockTile, lang: Lang) -> String {
    match tile {
        DockTile::Weather => tr(lang, Text::Weather).to_string(),
        DockTile::Focus => tr(lang, Text::Focus).to_string(),
        DockTile::Group => group_word(lang).to_string(),
        DockTile::Clock => match lang {
            Lang::PtBr => "Relógio".to_string(),
            _ => "Clock".to_string(),
        },
        _ => String::new(),
    }
}

fn group_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Grupo",
        _ => "Group",
    }
}

fn add_clock_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Adicionar relógio",
        _ => "Add a clock",
    }
}

fn add_group_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Adicionar grupo de apps",
        _ => "Add an app group",
    }
}

fn new_group_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Novo grupo",
        _ => "New group",
    }
}

fn add_to_group_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Adicionar ao grupo",
        _ => "Add to group",
    }
}

fn ungroup_word(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "Desfazer grupo",
        _ => "Ungroup",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_icon_draws_a_plate_and_minis() {
        let red = shell_win::icons::IconPixels { width: 2, height: 2, bgra: [0, 0, 255, 255].repeat(4) };
        let px = group_icon(40, &[red], (255, 255, 255, 60));
        assert_eq!(px.len(), 40 * 40 * 4);
        // Corner outside the plate: clear. Middle of the first mini: red.
        assert_eq!(&px[0..4], &[0, 0, 0, 0]);
        let o = (10 * 40 + 10) * 4;
        assert_eq!(&px[o..o + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn ease_in_out_starts_and_ends_gently() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        // The first display frame of a 220 ms slide moves under 0.2%.
        assert!(ease_in_out(16.7 / 220.0) < 0.002);
    }

    #[test]
    fn separator_icon_is_a_thin_line_across_the_dock() {
        let size = 48u32;
        let alpha = |px: &[u8], x: u32, y: u32| px[((y * size + x) * 4 + 3) as usize];
        let up = separator_icon(size, false, (255, 255, 255, 200));
        assert!(alpha(&up, 24, 24) > 150 && alpha(&up, 24, 12) > 150);
        assert_eq!(alpha(&up, 30, 24), 0);
        assert_eq!(alpha(&up, 24, 2), 0);
        let flat = separator_icon(size, true, (255, 255, 255, 200));
        assert!(alpha(&flat, 12, 24) > 150);
        assert_eq!(alpha(&flat, 24, 30), 0);
    }

    #[test]
    fn power_icon_is_a_rounded_tile_with_white_panes() {
        let size = 48u32;
        let px = power_icon(size, (0, 120, 212));
        assert_eq!(px.len(), (size * size * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        // The corner is outside the rounded tile.
        assert_eq!(at(0, 0)[3], 0);
        // Inside the tile, away from the panes: the tile color.
        assert_eq!(at(size / 2, 3), [212, 120, 0, 255]);
        // Inside the top-left pane: white.
        assert_eq!(at(size * 3 / 10, size * 3 / 10), [255, 255, 255, 255]);
        // The gap between panes keeps the tile color.
        assert_eq!(at(size / 2, size * 3 / 10), [212, 120, 0, 255]);
    }
}
