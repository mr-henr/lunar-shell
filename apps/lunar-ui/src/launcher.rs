//! Launcher: the search panel that replaces Start. Finds apps, Windows
//! settings, folders and files, and evaluates simple math.
//!
//! The catalog of apps and the file index are built on worker threads and
//! handed back to the UI thread with a posted message, so typing never waits
//! for the disk.

use crate::text::{BODY, CAPTION, FAINT, HEADING, SOFT, STRONG, TITLE};
use lunar_core::calc;
use lunar_core::clipboard::{age, ClipContent, ClipHistory};
use lunar_core::config::{self, ClipboardConfig, LauncherConfig};
use lunar_core::files::{self, FileIndex};
use lunar_core::i18n::{tr, Lang, Text};
use lunar_core::launcher::{
    app_keywords, is_excluded, is_web_url, parse_query, query_words, search, search_by, settings_entries,
    web_search_url, Entry, History, Kind, Query, LUNAR_DIAGNOSTICS, LUNAR_SETTINGS,
};
use lunar_core::run::{self, Recent};
use shell_win::clipboard::{Captured, WM_CLIPBOARDUPDATE};
use shell_win::launch::Started;
use shell_win::{apps, clipboard, icons, launch, recent, windows_list};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{h, Result};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, IsWindowVisible, KillTimer, PostMessageW, SetTimer, SetWindowPos, ShowWindow,
    HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOW, WM_ACTIVATE, WM_ACTIVATEAPP, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionRoundedRectangleGeometry, CompositionSurfaceBrush, Compositor,
    ContainerVisual, SpriteVisual,
};

/// A worker thread finished listing installed apps (`lparam`: `Box<Vec<Entry>>`).
pub const WM_LAUNCHER_APPS: u32 = WM_APP + 10;
/// A worker thread finished indexing files (`lparam`: `Box<FileIndex>`).
pub const WM_LAUNCHER_FILES: u32 = WM_APP + 11;
/// Posted by the recent items reader with a `Box<Vec<Entry>>`.
pub const WM_LAUNCHER_RECENT: u32 = WM_APP + 12;

/// While open, how often the launcher checks that it still has the focus.
const TIMER_FOCUS: usize = 20;
const FOCUS_POLL_MS: u32 = 150;
/// How long the launcher may wait to receive the focus after opening.
const FOCUS_GRACE: Duration = Duration::from_millis(1000);

const APPS_TTL: Duration = Duration::from_secs(120);
const FILES_TTL: Duration = Duration::from_secs(300);
/// Recent items read from Windows, and the bonus they get while typing.
const RECENT_MAX: usize = 40;
const RECENT_BOOST: u32 = 80;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
const GLYPH_SEARCH: char = '\u{E721}';
const GLYPH_SETTINGS: char = '\u{E713}';
const GLYPH_CALC: char = '\u{E8EF}';
const GLYPH_WEB: char = '\u{E774}';
const GLYPH_RUN: char = '\u{E756}';

// Layout in device-independent pixels; multiplied by the DPI scale.
const PAD: f32 = 12.0;
const SEARCH_H: f32 = 54.0;
const CHIPS_H: f32 = 38.0;
const GAP: f32 = 6.0;
const ROW_H: f32 = 46.0;
const ICON: f32 = 28.0;
/// The heading above a group of results.
const HEAD_H: f32 = 24.0;
/// Groups the panel keeps room for; past that, fewer rows show.
const HEADS_ROOM: usize = 4;
/// The line of shortcuts at the bottom.
const FOOTER_H: f32 = 30.0;
/// The tallest the panel gets, as a share of the screen.
const MAX_SHARE: f32 = 0.74;

/// Chips shown under the search box. `None` is "All".
const CHIPS: [Option<Kind>; 6] =
    [None, Some(Kind::Apps), Some(Kind::Settings), Some(Kind::Folders), Some(Kind::Files), Some(Kind::Clipboard)];
const CLIPBOARD_CHIP: usize = 5;
/// Win+R: no chip of the row is on, and only commands are listed.
const RUN_CHIP: usize = CHIPS.len();
/// Delay between giving the focus back and pressing Ctrl+V.
const TIMER_PASTE: usize = 21;
const PASTE_DELAY_MS: u32 = 90;
/// Typing waits this long before searching a large file index, so a burst
/// of keys costs one search instead of one per key.
const TIMER_SEARCH: usize = 22;
/// After this long closed, the file index, app list and icons are let go
/// (they are read again, in the background, on the next opening).
const TIMER_IDLE: usize = 23;
const IDLE_RELEASE_MS: u32 = 3 * 60 * 1000;
const SEARCH_DEBOUNCE_MS: u32 = 90;
/// Indexes smaller than this are searched on every key.
const DEBOUNCE_ABOVE: usize = 20_000;
const GLYPH_CLIP_TEXT: char = '\u{E8C8}';
/// Side of the square thumbnail made for copied images, in pixels.
const THUMB_PX: u32 = 64;

#[derive(Clone)]
struct ResultItem {
    kind: Kind,
    name: String,
    subtitle: String,
    target: String,
    /// Clipboard history item shown by this row.
    clip: Option<u64>,
    /// Listed because it was opened lately, not for what was typed.
    recent: bool,
    /// The first of its group, with a heading above.
    starts: bool,
}

#[derive(Clone)]
enum Icon {
    Image(CompositionSurfaceBrush),
    Glyph(CompositionSurfaceBrush, f32, f32),
}

struct Pill {
    visual: SpriteVisual,
    geometry: CompositionRoundedRectangleGeometry,
}

impl Pill {
    /// A pill in the ink color (follows light and dark changes).
    fn new(c: &Compositor, alpha: u8) -> Result<Self> {
        let visual = c.CreateSpriteVisual()?;
        visual.SetBrush(&ui_kit::ink::brush(c, alpha)?)?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
        Ok(Self { visual, geometry })
    }

    fn set_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) -> Result<()> {
        self.visual.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })?;
        self.geometry.SetSize(Vector2 { x: w, y: h })?;
        self.geometry.SetCornerRadius(Vector2 { x: radius, y: radius })
    }

    fn set_color(&self, c: &Compositor, color: Color) -> Result<()> {
        self.visual.SetBrush(&c.CreateColorBrushWithColor(color)?)
    }
}

struct Row {
    /// The heading of the group that starts here.
    head: SpriteVisual,
    icon: SpriteVisual,
    name: SpriteVisual,
    subtitle: SpriteVisual,
}

struct Visuals {
    glass: Glass,
    search_icon: SpriteVisual,
    query: SpriteVisual,
    caret: SpriteVisual,
    chips: Vec<(Pill, SpriteVisual)>,
    separator: SpriteVisual,
    highlight: Rounded,
    rows: Vec<Row>,
    empty: SpriteVisual,
    /// The line above the shortcuts, and the shortcuts.
    footer_line: SpriteVisual,
    footer: SpriteVisual,
}

pub struct Launcher {
    hwnd: HWND,
    comp: Rc<Composition>,
    win: WindowRoot,
    cfg: LauncherConfig,
    lang: Lang,
    v: Visuals,
    scale: f32,
    width: f32,
    visible: bool,
    /// A result's right-click menu is open: losing focus to it keeps the
    /// panel.
    in_menu: bool,
    /// "Pin to dock" (true) or "Unpin from dock" (false) was chosen:
    /// (pin, target, name) for the host.
    pin_request: Option<(bool, String, String)>,
    /// What the dock has pinned (paths in lower case), so a result's menu
    /// offers to unpin it.
    dock_pins: Vec<String>,
    query: String,
    high_surrogate: Option<u16>,
    chip: usize,
    selected: usize,
    results: Vec<ResultItem>,
    apps: Vec<Entry>,
    settings: Vec<Entry>,
    files: FileIndex,
    apps_at: Option<Instant>,
    apps_loading: bool,
    files_at: Option<Instant>,
    files_loading: bool,
    /// Recently opened files and folders, newest first.
    recent: Vec<Entry>,
    recent_loading: bool,
    history: History,
    /// The commands run with Win+R.
    runs: Recent,
    /// The command Windows could not open, until the text changes.
    run_failed: Option<String>,
    icons: HashMap<String, Option<Icon>>,
    chip_zones: Vec<(f32, f32, f32, f32)>,
    rows_top: f32,
    /// The top of each result's row at the last render.
    row_tops: Vec<f32>,
    /// Height for the results and their headings, in pixels.
    room: f32,
    last_mouse: (i32, i32),
    shown_at: Instant,
    had_focus: bool,
    clip: ClipHistory,
    /// Counts captures, so the widgets know when to refresh their list.
    clip_changes: u64,
    clip_cfg: ClipboardConfig,
    clip_thumbs: HashMap<u64, CompositionSurfaceBrush>,
    /// Window that had the focus before the launcher opened; pasting goes there.
    previous: HWND,
    /// A search is waiting for typing to pause.
    search_pending: bool,
    /// The user picked "Lunar settings".
    settings_requested: bool,
    /// The last file prefilter: its query and the matching items, reused
    /// while the query only grows.
    file_candidates: Option<(String, Vec<u32>)>,
}

impl Launcher {
    pub fn new(
        hwnd: HWND,
        comp: Rc<Composition>,
        cfg: LauncherConfig,
        clip_cfg: ClipboardConfig,
        lang: Lang,
    ) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let v = Self::create_visuals(&comp, &win, &cfg)?;
        let mut launcher = Self {
            hwnd,
            comp,
            win,
            settings: settings_entries(lang),
            cfg,
            lang,
            v,
            scale: 1.0,
            width: 0.0,
            visible: false,
            in_menu: false,
            pin_request: None,
            dock_pins: Vec::new(),
            query: String::new(),
            high_surrogate: None,
            chip: 0,
            selected: 0,
            results: Vec::new(),
            apps: Vec::new(),
            files: FileIndex::default(),
            apps_at: None,
            apps_loading: false,
            files_at: None,
            files_loading: false,
            recent: Vec::new(),
            recent_loading: false,
            history: History::load(&config::history_path()),
            runs: Recent::load(&config::run_history_path()),
            run_failed: None,
            icons: HashMap::new(),
            chip_zones: Vec::new(),
            rows_top: 0.0,
            row_tops: Vec::new(),
            room: f32::MAX,
            last_mouse: (i32::MIN, i32::MIN),
            shown_at: Instant::now(),
            had_focus: false,
            clip: ClipHistory::load(&config::clipboard_path()),
            clip_changes: 0,
            clip_cfg,
            clip_thumbs: HashMap::new(),
            previous: HWND::default(),
            search_pending: false,
            settings_requested: false,
            file_candidates: None,
        };
        launcher.watch_clipboard();
        // Warm the catalogs so the first Win press is instant.
        launcher.load_apps();
        launcher.load_files();
        // Ready before the first open, so the list does not jump when they arrive.
        launcher.load_recent();
        Ok(launcher)
    }

    fn create_visuals(comp: &Composition, win: &WindowRoot, cfg: &LauncherConfig) -> Result<Visuals> {
        let c = &comp.compositor;
        let (_, r, g, b) = config::parse_color(&cfg.tint);
        let style = GlassStyle {
            corner_radius: cfg.corner_radius,
            tint: argb((cfg.tint_opacity * 255.0) as u8, r, g, b),
            edge_light: 0.3,
        };
        let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
        let children = win.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&glass.visual)?;

        let content: ContainerVisual = c.CreateContainerVisual()?;
        content.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        children.InsertAtTop(&content)?;
        let layer = content.Children()?;
        let sprite = || -> Result<SpriteVisual> {
            let s = c.CreateSpriteVisual()?;
            layer.InsertAtTop(&s)?;
            Ok(s)
        };

        let highlight = Rounded::filled_ink(c, &content, 34)?;
        highlight.visual.SetImplicitAnimations(&anim::implicit(c, anim::FAST_MS, &["Offset"], &[])?)?;

        let search_icon = sprite()?;
        let query = sprite()?;
        let caret = sprite()?;
        caret.SetBrush(&ui_kit::ink::brush(c, 230)?)?;
        let blink = c.CreateScalarKeyFrameAnimation()?;
        blink.InsertKeyFrame(0.0, 1.0)?;
        blink.InsertKeyFrame(0.48, 1.0)?;
        blink.InsertKeyFrame(0.52, 0.0)?;
        blink.InsertKeyFrame(0.96, 0.0)?;
        blink.InsertKeyFrame(1.0, 1.0)?;
        blink.SetDuration(TimeSpan { duration: 10_600_000 })?;
        blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        caret.StartAnimation(h!("Opacity"), &blink)?;

        let mut chips = Vec::new();
        for _ in CHIPS {
            let pill = Pill::new(c, 18)?;
            layer.InsertAtTop(&pill.visual)?;
            chips.push((pill, sprite()?));
        }
        let separator = sprite()?;
        separator.SetBrush(&ui_kit::ink::brush(c, 28)?)?;

        let mut rows = Vec::new();
        for _ in 0..cfg.max_results {
            rows.push(Row { head: sprite()?, icon: sprite()?, name: sprite()?, subtitle: sprite()? });
        }
        let empty = sprite()?;
        let footer_line = sprite()?;
        footer_line.SetBrush(&ui_kit::ink::brush(c, 28)?)?;
        let footer = sprite()?;
        Ok(Visuals { glass, search_icon, query, caret, chips, separator, highlight, rows, empty, footer_line, footer })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    // ------------------------------------------------------------ show/hide

    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn take_settings_request(&mut self) -> bool {
        std::mem::take(&mut self.settings_requested)
    }

    /// Opens the clipboard history (Win+V), or closes it if it is open.
    pub fn toggle_clipboard(&mut self) {
        if self.visible && self.chip == CLIPBOARD_CHIP {
            self.hide();
        } else {
            self.show_with(CLIPBOARD_CHIP);
        }
    }

    /// Opens the run box (Win+R), or closes it if it is open.
    pub fn toggle_run(&mut self) {
        if self.visible && self.chip == RUN_CHIP {
            self.hide();
        } else {
            self.show_with(RUN_CHIP);
        }
    }

    pub fn show(&mut self) {
        self.show_with(0);
    }

    /// Opens with `text` already typed (the Start menu hands its typing over).
    pub fn show_query(&mut self, text: &str) {
        self.show_with(0);
        if !text.is_empty() {
            self.set_query(text.to_string());
        }
    }

    fn show_with(&mut self, chip: usize) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_IDLE);
        }
        if !self.visible {
            self.previous = unsafe { GetForegroundWindow() };
        }
        self.query.clear();
        self.high_surrogate = None;
        self.chip = chip;
        self.run_failed = None;
        self.selected = 0;
        self.load_apps();
        self.load_files();
        self.load_recent();
        self.place_window();
        self.update_results();
        self.render();
        self.visible = true;
        self.shown_at = Instant::now();
        self.had_focus = false;
        crate::motion::open(self.hwnd, &self.win.root);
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
            let _ = KillTimer(Some(self.hwnd), TIMER_SEARCH);
            SetTimer(Some(self.hwnd), TIMER_IDLE, IDLE_RELEASE_MS, None);
        }
        if crate::motion::close(self.hwnd, &self.win.root) {
            self.release();
        }
    }

    /// Closed for a while: gives back the memory of the file index, the
    /// app list, the recent files and every icon.
    fn release_idle(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_IDLE);
        }
        if self.visible || self.files_loading || self.apps_loading || self.recent_loading {
            return;
        }
        self.files = FileIndex::default();
        self.files_at = None;
        self.apps = Vec::new();
        self.apps_at = None;
        self.recent = Vec::new();
        self.icons = HashMap::new();
        self.comp.graphics.trim();
        shell_win::sysinfo::compact_heap();
        log::info!("launcher: closed for a while, search data released");
    }

    /// Frees what only an open panel needs: the results and their row
    /// images, the search state, file-type icons and clipboard thumbnails.
    /// App icons stay cached, since the next opening shows them at once.
    fn release(&mut self) {
        self.search_pending = false;
        self.file_candidates = None;
        self.query = String::new();
        self.results = Vec::new();
        self.selected = 0;
        let apps = &self.apps;
        self.icons.retain(|key, _| apps.iter().any(|a| &a.target == key));
        self.icons.shrink_to_fit();
        self.clip_thumbs = HashMap::new();
        self.render();
        self.comp.graphics.trim();
        shell_win::sysinfo::compact_heap();
    }

    /// Closes the panel once another window has the focus. Activation
    /// messages alone are not reliable here: the focus was taken with
    /// `AttachThreadInput`, and some deactivations never arrive.
    fn check_focus(&mut self) {
        if self.in_menu {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd {
            self.had_focus = true;
        } else if self.had_focus || self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide();
        }
    }

    fn place_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let s = self.scale;
        // The monitor under the mouse, like Spotlight.
        let mut pt = POINT::default();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mut info);
        }
        let mon = info.rcWork;
        let mon_w = mon.right - mon.left;
        let w = ((self.cfg.width * s) as i32).min(mon_w - 32);
        let h = self.max_height().min((mon.bottom - mon.top) as f32 * MAX_SHARE).ceil() as i32;
        self.room = h as f32 - (PAD + SEARCH_H + CHIPS_H + GAP + FOOTER_H + PAD) * s;
        let x = mon.left + (mon_w - w) / 2;
        let y = mon.top + ((mon.bottom - mon.top) as f32 * 0.18) as i32;
        self.width = w as f32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
    }

    fn max_height(&self) -> f32 {
        (PAD + SEARCH_H
            + CHIPS_H
            + GAP
            + self.cfg.max_results as f32 * ROW_H
            + HEADS_ROOM as f32 * HEAD_H
            + FOOTER_H
            + PAD)
            * self.scale
    }

    // ---------------------------------------------------------------- data

    fn load_apps(&mut self) {
        if self.apps_loading || self.apps_at.is_some_and(|t| t.elapsed() < APPS_TTL) {
            return;
        }
        self.apps_loading = true;
        let (target, lang) = (self.hwnd.0 as isize, self.lang);
        std::thread::spawn(move || {
            let started = Instant::now();
            let installed = apps::enumerate();
            let tools = apps::windows_tools(lang, &installed);
            let mut entries: Vec<Entry> = installed
                .into_iter()
                .filter(|a| !is_noise(&a.name))
                .map(|a| Entry {
                    kind: Kind::Apps,
                    keywords: app_keywords(&a.target),
                    name: a.name,
                    target: a.target,
                    subtitle: String::new(),
                })
                .collect();
            entries.extend(tools.into_iter().map(|t| Entry {
                kind: Kind::Apps,
                name: t.name,
                target: t.target,
                subtitle: tr(lang, Text::WindowsTool).to_string(),
                keywords: t.keywords,
            }));
            log::info!("launcher: {} apps listed in {:?}", entries.len(), started.elapsed());
            post_box(target, WM_LAUNCHER_APPS, entries);
        });
    }

    fn load_files(&mut self) {
        if self.files_loading || self.files_at.is_some_and(|t| t.elapsed() < FILES_TTL) {
            return;
        }
        if !self.cfg.default_kinds.iter().any(|k| matches!(k, Kind::Files | Kind::Folders))
            && self.cfg.file_roots.is_empty()
            && self.files_at.is_some()
        {
            return;
        }
        self.files_loading = true;
        let roots: Vec<PathBuf> = if self.cfg.file_roots.is_empty() {
            std::env::var_os("USERPROFILE").map(|h| files::default_roots(&PathBuf::from(h))).unwrap_or_default()
        } else {
            self.cfg.file_roots.iter().map(|r| PathBuf::from(expand_env(r))).collect()
        };
        let (dirs, exts, max) =
            (self.cfg.exclude_dirs.clone(), self.cfg.exclude_extensions.clone(), self.cfg.max_indexed);
        let target = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let started = Instant::now();
            let entries = files::index(&roots, &dirs, &exts, max);
            log::info!(
                "launcher: {} files and folders indexed in {:?} ({} KB)",
                entries.len(),
                started.elapsed(),
                entries.bytes() / 1024
            );
            post_box(target, WM_LAUNCHER_FILES, entries);
        });
    }

    /// Re-reads the recent items each time the launcher opens: Windows
    /// updates them as files are opened anywhere.
    fn load_recent(&mut self) {
        if !self.cfg.recent_files || self.recent_loading {
            return;
        }
        self.recent_loading = true;
        let (dirs, exts) = (self.cfg.exclude_dirs.clone(), self.cfg.exclude_extensions.clone());
        let target = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let entries: Vec<Entry> = recent::list(RECENT_MAX)
                .into_iter()
                .filter(|i| !is_excluded(&i.path, &dirs, &exts))
                .map(|i| {
                    let (parent, name) = i.path.rsplit_once('\\').unwrap_or(("", i.path.as_str()));
                    Entry {
                        kind: if i.is_dir { Kind::Folders } else { Kind::Files },
                        name: name.to_string(),
                        subtitle: parent.to_string(),
                        target: i.path.clone(),
                        keywords: String::new(),
                    }
                })
                .collect();
            post_box(target, WM_LAUNCHER_RECENT, entries);
        });
    }

    /// The web search row for `text`, when enabled and the address is a web one.
    fn web_row(&self, text: &str) -> Option<ResultItem> {
        if !self.cfg.web_search || text.is_empty() || !is_web_url(&self.cfg.search_url) {
            return None;
        }
        let url = web_search_url(&self.cfg.search_url, text);
        let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?']).next()).unwrap_or("");
        let host = host.strip_prefix("www.").unwrap_or(host);
        Some(ResultItem {
            kind: Kind::Web,
            name: text.to_string(),
            subtitle: host.to_string(),
            target: url,
            clip: None,
            recent: false,
            starts: false,
        })
    }

    /// What is typed and the kind it searches, from its prefix or the active
    /// chip. The run box has no prefixes: `F:\` is a drive there.
    fn parsed(&self) -> Query {
        if self.chip == RUN_CHIP {
            return Query { kind: Some(Kind::Run), text: self.query.trim().to_string() };
        }
        let mut q = parse_query(&self.query);
        q.kind = q.kind.or(CHIPS[self.chip]);
        q
    }

    /// What is typed, to run, and the commands run before.
    fn run_results(&self, typed: &str, limit: usize) -> Vec<ResultItem> {
        self.runs
            .rows(typed, limit)
            .into_iter()
            .enumerate()
            .map(|(i, line)| {
                let hint = if self.run_failed.as_ref() == Some(&line) {
                    Text::RunNotFound
                } else if i == 0 && !typed.is_empty() {
                    Text::RunCommand
                } else {
                    Text::RunBefore
                };
                ResultItem {
                    kind: Kind::Run,
                    name: line.clone(),
                    subtitle: tr(self.lang, hint).to_string(),
                    target: line,
                    clip: None,
                    recent: false,
                    starts: false,
                }
            })
            .collect()
    }

    /// Runs a typed line. The panel stays, saying so, when Windows cannot
    /// open it.
    fn run_line(&mut self, line: &str, admin: bool) {
        let typed = expand_env(line);
        let Some(command) = run::parse(&typed, |p| std::path::Path::new(p).exists()) else { return };
        // Declining the administrator prompt takes the focus for a moment.
        self.in_menu = true;
        let started = launch::run(&command.file, command.args.as_deref(), admin, launch::home().as_deref());
        self.in_menu = false;
        match started {
            Started::Yes => {
                self.runs.record(line);
                self.runs.save(&config::run_history_path());
                self.hide();
            }
            Started::Declined | Started::No => {
                self.run_failed = (started == Started::No).then(|| line.to_string());
                self.update_results();
                self.render();
                windows_list::force_foreground(self.hwnd);
            }
        }
    }

    /// The command of the selected row, in the run box.
    fn selected_run(&self) -> Option<String> {
        self.results.get(self.selected).filter(|r| r.kind == Kind::Run).map(|r| r.target.clone())
    }

    /// Finds the results, puts those of a type together and keeps as many as
    /// the panel has room for.
    fn update_results(&mut self) {
        self.find_results();
        // One type was asked for: its chip or prefix says so already.
        if self.parsed().kind.is_none() {
            let found = std::mem::take(&mut self.results);
            let rows = lunar_core::launcher::grouped(found, |r| (r.kind, r.recent));
            self.results = rows.into_iter().map(|(r, starts)| ResultItem { starts, ..r }).collect();
        }
        let starts: Vec<bool> = self.results.iter().map(|r| r.starts).collect();
        let s = self.scale;
        let fit = lunar_core::launcher::rows_that_fit(&starts, self.room, ROW_H * s, HEAD_H * s);
        if fit < self.results.len() {
            // The web search is the way out when nothing else is right.
            let web = self.results.pop().filter(|r| r.kind == Kind::Web);
            self.results.truncate(fit.saturating_sub(usize::from(web.is_some())));
            self.results.extend(web);
        }
        self.selected = self.selected.min(self.results.len().saturating_sub(1));
    }

    /// The heading above the group that `item` starts.
    fn heading(&self, item: &ResultItem) -> &'static str {
        match item.kind {
            _ if item.recent => tr(self.lang, Text::Recent),
            Kind::Web => tr(self.lang, Text::SearchWeb),
            kind => kind.label(self.lang),
        }
    }

    /// The keys that act on the selected result.
    fn shortcuts(&self) -> String {
        let pt = self.lang == Lang::PtBr;
        let w = |en: &'static str, p: &'static str| if pt { p } else { en };
        let filter = w("Tab filter", "Tab filtrar");
        let keys: Vec<&str> = match self.results.get(self.selected).map(|r| r.kind) {
            Some(Kind::Files | Kind::Folders) => {
                vec![
                    w("Enter open", "Enter abrir"),
                    w("Shift+Enter show in folder", "Shift+Enter mostrar na pasta"),
                    filter,
                ]
            }
            Some(Kind::Clipboard) => vec![
                w("Enter paste", "Enter colar"),
                w("Shift+Enter copy", "Shift+Enter copiar"),
                w("Ctrl+P pin", "Ctrl+P fixar"),
                w("Delete remove", "Delete remover"),
            ],
            Some(Kind::Run) => vec![
                w("Enter run", "Enter executar"),
                w("Ctrl+Shift+Enter as administrator", "Ctrl+Shift+Enter como administrador"),
                w("Tab complete", "Tab completar"),
            ],
            Some(Kind::Calculator) => vec![w("Enter copy", "Enter copiar"), filter],
            Some(Kind::Web) => vec![w("Enter search", "Enter pesquisar"), filter],
            _ => vec![w("Enter open", "Enter abrir"), w("Shift+F10 menu", "Shift+F10 menu"), filter],
        };
        keys.join("   ·   ")
    }

    fn find_results(&mut self) {
        let q = self.parsed();
        let limit = self.cfg.max_results;
        if q.kind == Some(Kind::Run) {
            self.results = self.run_results(&q.text, limit);
            self.selected = self.selected.min(self.results.len().saturating_sub(1));
            return;
        }
        if q.kind == Some(Kind::Clipboard) {
            self.results = self.clipboard_results(&q.text, limit);
            self.selected = self.selected.min(self.results.len().saturating_sub(1));
            return;
        }
        if q.kind == Some(Kind::Web) {
            self.results = self.web_row(&q.text).into_iter().collect();
            self.selected = 0;
            return;
        }
        let web = if q.kind.is_none() { self.web_row(&q.text) } else { None };
        let limit = limit.saturating_sub(usize::from(web.is_some()));
        let defaults = &self.cfg.default_kinds;
        let mut out = Vec::new();

        let calc_allowed = match q.kind {
            Some(k) => k == Kind::Calculator,
            None => defaults.contains(&Kind::Calculator),
        };
        if calc_allowed && limit > 0 && !q.text.is_empty() {
            if let Some(value) = calc::evaluate(&q.text) {
                let shown = calc::format(value);
                out.push(ResultItem {
                    kind: Kind::Calculator,
                    name: format!("= {shown}"),
                    subtitle: format!("{}  ·  {}", q.text, tr(self.lang, Text::CopyResult)),
                    target: shown,
                    clip: None,
                    recent: false,
                    starts: false,
                });
            }
        }

        let mut found: Vec<(u32, Cow<Entry>)> = Vec::new();
        for list in [&self.apps, &self.settings] {
            found.extend(
                search(list, &q, defaults, &self.history, limit)
                    .into_iter()
                    .map(|h| (h.score, Cow::Borrowed(&list[h.index]))),
            );
        }
        let recent = self.cfg.recent_files;
        let is_recent = |target: &str| recent && self.recent.iter().any(|r| r.target == target);
        let boost = |target: &str| if is_recent(target) { RECENT_BOOST } else { 0 };
        let files_wanted = match q.kind {
            Some(k) => matches!(k, Kind::Files | Kind::Folders),
            None => defaults.iter().any(|k| matches!(k, Kind::Files | Kind::Folders)),
        };
        if !q.text.is_empty() && files_wanted && !self.files.is_empty() {
            // A cheap literal prefilter first, narrowed from the previous
            // one while the query only grows; then full scoring on the few
            // items left.
            let words = query_words(&q.text);
            let within = match &self.file_candidates {
                Some((prev, list)) if q.text.starts_with(prev.as_str()) => Some(list.as_slice()),
                _ => None,
            };
            let candidates = self.files.candidates(&words, within);
            let files = &self.files;
            found.extend(
                search_by(
                    candidates.iter().map(|&i| i as usize),
                    |i| files.view(i),
                    &q,
                    defaults,
                    &self.history,
                    limit,
                )
                .into_iter()
                .map(|h| {
                    let e = files.entry(h.index);
                    (h.score + boost(&e.target), Cow::Owned(e))
                }),
            );
            self.file_candidates = Some((q.text.clone(), candidates));
            if recent {
                found.extend(search(&self.recent, &q, defaults, &self.history, limit).into_iter().map(|h| {
                    let e = &self.recent[h.index];
                    (h.score + boost(&e.target), Cow::Borrowed(e))
                }));
            }
        }
        let mut hits: Vec<(u32, &Entry)> = found.iter().map(|(score, e)| (*score, e.as_ref())).collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())));
        let mut seen: Vec<&str> = Vec::new();
        hits.retain(|(_, e)| {
            let fresh = !seen.contains(&e.target.as_str());
            seen.push(&e.target);
            fresh
        });
        // With nothing typed: the most used apps, then recent files.
        let mut shown: Vec<(&Entry, bool)> = Vec::new();
        if q.text.is_empty() && recent && !self.recent.is_empty() {
            let wanted = |k: Kind| match q.kind {
                Some(only) => k == only,
                None => defaults.contains(&k),
            };
            let recent_rows: Vec<&Entry> = self.recent.iter().filter(|e| wanted(e.kind)).collect();
            let apps_room = if recent_rows.is_empty() { limit } else { limit / 2 };
            shown.extend(hits.iter().take(apps_room).map(|(_, e)| (*e, false)));
            shown.extend(recent_rows.into_iter().map(|e| (e, true)));
        } else {
            shown.extend(hits.iter().map(|(_, e)| (*e, is_recent(&e.target))));
        }
        for (e, was_recent) in shown.into_iter().take(limit.saturating_sub(out.len())) {
            let mut subtitle = if e.subtitle.is_empty() { String::new() } else { e.subtitle.clone() };
            // Under its own heading it need not say so.
            if was_recent && !q.text.is_empty() {
                let recent = tr(self.lang, Text::Recent);
                subtitle = if subtitle.is_empty() { recent.to_string() } else { format!("{recent}  ·  {subtitle}") };
            }
            out.push(ResultItem {
                kind: e.kind,
                name: e.name.clone(),
                subtitle,
                target: e.target.clone(),
                clip: None,
                recent: was_recent && q.text.is_empty(),
                starts: false,
            });
        }
        out.extend(web);
        self.results = out;
        self.selected = self.selected.min(self.results.len().saturating_sub(1));
    }

    fn icon_for(&mut self, item: &ResultItem) -> Option<Icon> {
        if item.kind == Kind::Clipboard {
            return self.clip_icon(item);
        }
        let key = match item.kind {
            Kind::Clipboard => unreachable!(),
            Kind::Apps => item.target.clone(),
            Kind::Settings => "#settings".into(),
            Kind::Calculator => "#calc".into(),
            Kind::Web => "#web".into(),
            Kind::Run => "#run".into(),
            Kind::Folders => "#folder".into(),
            Kind::Files => {
                let ext = item.target.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
                // These carry their own icon; everything else shares one per type.
                if matches!(ext.as_str(), "exe" | "ico" | "lnk" | "url" | "msc" | "cpl" | "appref-ms") || ext.is_empty()
                {
                    item.target.clone()
                } else {
                    format!(".{ext}")
                }
            }
        };
        if let Some(icon) = self.icons.get(&key) {
            return icon.clone();
        }
        let s = self.scale;
        let px = (ICON * s).round() as u32;
        let g = &self.comp.graphics;
        let glyph = |ch: char| -> Option<Icon> {
            let style = TextStyle {
                font: ICON_FONT,
                size: TITLE * s,
                weight: Weight::Regular,
                color: crate::theme::ink(235),
                max_width: 64.0 * s,
            };
            g.text(&ch.to_string(), &style).ok().map(|t| Icon::Glyph(t.brush, t.width, t.height))
        };
        let icon = match item.kind {
            Kind::Settings => glyph(GLYPH_SETTINGS),
            Kind::Clipboard => None,
            Kind::Calculator => glyph(GLYPH_CALC),
            Kind::Web => glyph(GLYPH_WEB),
            Kind::Run => glyph(GLYPH_RUN),
            Kind::Apps => icons::for_shell_item(&item.target, 64)
                .or_else(|| icons::for_path(&item.target))
                .and_then(|p| g.image_brush(p.width, p.height, &p.bgra, px).ok().map(Icon::Image)),
            Kind::Files | Kind::Folders => icons::for_path(&item.target)
                .and_then(|p| g.image_brush(p.width, p.height, &p.bgra, px).ok().map(Icon::Image)),
        };
        self.icons.insert(key, icon.clone());
        icon
    }

    // -------------------------------------------------------------- render

    fn render(&mut self) {
        if let Err(e) = self.try_render() {
            log::warn!("launcher render: {e}");
        }
    }

    fn text(
        &self,
        sprite: &SpriteVisual,
        text: &str,
        size: f32,
        weight: Weight,
        alpha: u8,
        max: f32,
    ) -> Result<(f32, f32)> {
        let img = self.comp.graphics.text(
            text,
            &TextStyle {
                font: TEXT_FONT,
                size: size * self.scale,
                weight,
                color: crate::theme::ink(alpha),
                max_width: max,
            },
        )?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn try_render(&mut self) -> Result<()> {
        let s = self.scale;
        let w = self.width;
        let c = self.comp.compositor.clone();
        let pad = PAD * s;
        let at =
            |sprite: &SpriteVisual, x: f32, y: f32| sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 });

        // Search row.
        let icon_style = TextStyle {
            font: ICON_FONT,
            size: 16.0 * s,
            weight: Weight::Regular,
            color: crate::theme::ink(170),
            max_width: 40.0 * s,
        };
        let glyph = self.comp.graphics.text(&GLYPH_SEARCH.to_string(), &icon_style)?;
        self.v.search_icon.SetBrush(&glyph.brush)?;
        self.v.search_icon.SetSize(Vector2 { x: glyph.width, y: glyph.height })?;
        at(&self.v.search_icon, pad + 14.0 * s, pad + (SEARCH_H * s - glyph.height) / 2.0)?;

        let text_x = pad + 46.0 * s;
        let max_text = w - text_x - pad - 16.0 * s;
        let placeholder = match self.chip {
            CLIPBOARD_CHIP => Text::ClipboardPlaceholder,
            RUN_CHIP => Text::RunPlaceholder,
            _ => Text::SearchPlaceholder,
        };
        let (shown, alpha) = if self.query.is_empty() {
            (tr(self.lang, placeholder).to_string(), 110)
        } else {
            (self.query.clone(), 245)
        };
        let (qw, qh) = self.text(&self.v.query.clone(), &shown, TITLE, Weight::Regular, alpha, max_text)?;
        let qy = pad + (SEARCH_H * s - qh) / 2.0;
        at(&self.v.query, text_x, qy)?;
        let caret_h = 22.0 * s;
        let caret_x = if self.query.is_empty() { text_x } else { text_x + qw + 1.0 * s };
        self.v.caret.SetSize(Vector2 { x: (1.5 * s).max(1.0), y: caret_h })?;
        at(&self.v.caret, caret_x, pad + (SEARCH_H * s - caret_h) / 2.0)?;

        // Kind chips.
        self.chip_zones.clear();
        let chip_h = 26.0 * s;
        let chip_y = pad + SEARCH_H * s + (CHIPS_H * s - chip_h) / 2.0;
        let mut x = pad + 8.0 * s;
        for (i, kind) in CHIPS.iter().enumerate() {
            let label = match kind {
                None => tr(self.lang, Text::AllKinds),
                Some(k) => k.label(self.lang),
            };
            let active = i == self.chip;
            let (pill, sprite) = &self.v.chips[i];
            let (tw, th) =
                self.text(sprite, label, BODY, Weight::SemiBold, if active { STRONG } else { SOFT }, w / 3.0)?;
            let cw = tw + 24.0 * s;
            pill.set_color(&c, crate::theme::ink(if active { 64 } else { 16 }))?;
            pill.set_rect(x, chip_y, cw, chip_h, chip_h / 2.0)?;
            at(sprite, x + 12.0 * s, chip_y + (chip_h - th) / 2.0)?;
            self.chip_zones.push((x, chip_y, x + cw, chip_y + chip_h));
            x += cw + 6.0 * s;
        }

        // Results.
        let sep_y = pad + (SEARCH_H + CHIPS_H) * s + 2.0 * s;
        self.v.separator.SetSize(Vector2 { x: w - 2.0 * pad, y: 1.0 })?;
        at(&self.v.separator, pad, sep_y)?;
        self.rows_top = pad + (SEARCH_H + CHIPS_H + GAP) * s;
        let row_h = ROW_H * s;
        let name_x = pad + 54.0 * s;
        let max_name = w - name_x - pad - 12.0 * s;
        let results = self.results.clone();
        for (i, row) in self.v.rows.iter().enumerate() {
            let visible = i < results.len();
            row.head.SetIsVisible(visible && results[i].starts)?;
            row.icon.SetIsVisible(visible)?;
            row.name.SetIsVisible(visible)?;
            row.subtitle.SetIsVisible(visible)?;
            if !visible {
                // Drop the unused rows' text and icon surfaces.
                for sprite in [&row.head, &row.icon, &row.name, &row.subtitle] {
                    sprite.SetBrush(None::<&windows::UI::Composition::CompositionBrush>)?;
                }
            }
        }
        self.row_tops.clear();
        let mut next = self.rows_top;
        for (i, item) in results.iter().enumerate().take(self.v.rows.len()) {
            if item.starts {
                let head = self.v.rows[i].head.clone();
                let (_, hh) = self.text(&head, self.heading(item), CAPTION, Weight::SemiBold, FAINT, w / 2.0)?;
                at(&head, pad + 14.0 * s, next + (HEAD_H * s - hh) / 2.0)?;
                next += HEAD_H * s;
            }
            let y = next;
            next += row_h;
            self.row_tops.push(y);
            let (icon_sprite, name, subtitle) =
                (self.v.rows[i].icon.clone(), self.v.rows[i].name.clone(), self.v.rows[i].subtitle.clone());
            let box_x = pad + 14.0 * s;
            let box_y = y + (row_h - ICON * s) / 2.0;
            match self.icon_for(item) {
                Some(Icon::Image(brush)) => {
                    icon_sprite.SetBrush(&brush)?;
                    icon_sprite.SetSize(Vector2 { x: ICON * s, y: ICON * s })?;
                    at(&icon_sprite, box_x, box_y)?;
                }
                Some(Icon::Glyph(brush, gw, gh)) => {
                    icon_sprite.SetBrush(&brush)?;
                    icon_sprite.SetSize(Vector2 { x: gw, y: gh })?;
                    at(&icon_sprite, box_x + (ICON * s - gw) / 2.0, box_y + (ICON * s - gh) / 2.0)?;
                }
                None => icon_sprite.SetIsVisible(false)?,
            }
            let (_, nh) = self.text(&name, &item.name, HEADING, Weight::Regular, STRONG, max_name)?;
            // A name alone sits in the middle of its row.
            subtitle.SetIsVisible(!item.subtitle.is_empty())?;
            let sh = if item.subtitle.is_empty() {
                0.0
            } else {
                self.text(&subtitle, &item.subtitle, CAPTION, Weight::Regular, FAINT, max_name)?.1
            };
            let top = y + (row_h - nh - sh) / 2.0;
            at(&name, name_x, top)?;
            at(&subtitle, name_x, top + nh)?;
        }

        let no_results = results.is_empty() && !self.query.trim().is_empty();
        self.v.empty.SetIsVisible(no_results)?;
        if no_results {
            let (_, eh) = self.text(
                &self.v.empty.clone(),
                tr(self.lang, Text::NoResults),
                BODY,
                Weight::Regular,
                FAINT,
                max_name,
            )?;
            at(&self.v.empty, name_x, self.rows_top + (row_h - eh) / 2.0)?;
        }

        // Highlight behind the selected row.
        let has_rows = !results.is_empty();
        self.v.highlight.visual.SetIsVisible(has_rows)?;
        if has_rows {
            let y = self.row_tops.get(self.selected).copied().unwrap_or(self.rows_top);
            self.v.highlight.set_fill(&c, crate::theme::row(34))?;
            self.v.highlight.set_rect(pad + 4.0 * s, y, w - 2.0 * pad - 8.0 * s, row_h, 10.0 * s)?;
        }

        // Panel and input region follow the content.
        let mut height = match (has_rows, no_results) {
            (true, _) => next + pad / 2.0,
            (_, true) => self.rows_top + row_h + pad,
            _ => sep_y + pad,
        };
        self.v.footer.SetIsVisible(has_rows)?;
        self.v.footer_line.SetIsVisible(has_rows)?;
        if has_rows {
            self.v.footer_line.SetSize(Vector2 { x: w - 2.0 * pad, y: 1.0 })?;
            at(&self.v.footer_line, pad, height)?;
            let keys = self.shortcuts();
            let (_, fh) =
                self.text(&self.v.footer.clone(), &keys, CAPTION, Weight::Regular, FAINT, w - 2.0 * pad - 28.0 * s)?;
            at(&self.v.footer, pad + 14.0 * s, height + (FOOTER_H * s - fh) / 2.0)?;
            height += FOOTER_H * s;
        }
        self.v.glass.set_bounds(0.0, 0.0, w, height)?;
        self.v.glass.set_corner_radius(self.cfg.corner_radius * s)?;
        crate::motion::shape(self.hwnd, (0, 0), (w as i32, height.ceil() as i32), self.cfg.corner_radius * s);
        Ok(())
    }

    // --------------------------------------------------------------- input

    fn set_query(&mut self, query: String) {
        self.query = query;
        self.run_failed = None;
        self.selected = 0;
        if !self.query.is_empty() && self.files.len() > DEBOUNCE_ABOVE && !self.showing_clipboard() {
            // Show the typed text now; the results follow when typing pauses.
            self.search_pending = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_SEARCH, SEARCH_DEBOUNCE_MS, None);
            }
            self.render();
            return;
        }
        self.search_pending = false;
        self.update_results();
        self.render();
    }

    fn on_char(&mut self, unit: u16) {
        match unit {
            0x08 => {
                let mut q = self.query.clone();
                q.pop();
                self.set_query(q);
            }
            // Ctrl+Backspace: delete the last word.
            0x7F => {
                let trimmed = self.query.trim_end();
                let cut = trimmed.rfind(|c: char| c.is_whitespace() || "\\/.-_".contains(c)).map_or(0, |i| i + 1);
                self.set_query(trimmed[..cut].to_string());
            }
            // Ctrl+V.
            0x16 => {
                if let Some(text) = clipboard::get_text(self.hwnd) {
                    let line = text.lines().next().unwrap_or_default().to_string();
                    self.set_query(format!("{}{line}", self.query));
                }
            }
            // Ctrl+A / Ctrl+U: clear.
            0x01 | 0x15 => self.set_query(String::new()),
            u if u < 0x20 => {}
            0xD800..=0xDBFF => self.high_surrogate = Some(unit),
            0xDC00..=0xDFFF => {
                if let Some(high) = self.high_surrogate.take() {
                    let s = String::from_utf16_lossy(&[high, unit]);
                    self.set_query(format!("{}{s}", self.query));
                }
            }
            u => {
                if let Some(ch) = char::from_u32(u as u32) {
                    let mut q = self.query.clone();
                    q.push(ch);
                    self.set_query(q);
                }
            }
        }
    }

    /// Runs a search that is waiting for typing to pause, so keys that act
    /// on the results (Enter, arrows, clicks) see the current query.
    fn flush_search(&mut self) {
        if !self.search_pending {
            return;
        }
        self.search_pending = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SEARCH);
        }
        self.update_results();
        self.render();
    }

    fn move_selection(&mut self, delta: isize) {
        let n = self.results.len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n as isize) as usize;
        self.render();
    }

    fn cycle_chip(&mut self, delta: isize) {
        // From the run box, to the first or the last chip.
        let from = if self.chip == RUN_CHIP && delta > 0 { -1 } else { self.chip as isize };
        self.chip = (from + delta).rem_euclid(CHIPS.len() as isize) as usize;
        self.selected = 0;
        self.update_results();
        self.render();
    }

    fn on_key(&mut self, vk: u16) -> bool {
        let acts_on_results =
            [VK_RETURN.0, VK_UP.0, VK_DOWN.0, VK_PRIOR.0, VK_NEXT.0, VK_HOME.0, VK_END.0, VK_DELETE.0];
        if acts_on_results.contains(&vk) {
            self.flush_search();
        }
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        match vk {
            k if k == VK_ESCAPE.0 => {
                if self.query.is_empty() {
                    // The window that was in front gets the focus back, even
                    // when a menu shown meanwhile changed the window order.
                    let previous = self.previous;
                    self.hide();
                    if !previous.is_invalid() && unsafe { IsWindowVisible(previous) }.as_bool() {
                        windows_list::force_foreground(previous);
                    }
                } else {
                    self.set_query(String::new());
                }
            }
            k if k == VK_DOWN.0 => self.move_selection(1),
            k if k == VK_UP.0 => self.move_selection(-1),
            k if k == VK_NEXT.0 || k == VK_END.0 => {
                self.selected = self.results.len().saturating_sub(1);
                self.render();
            }
            k if k == VK_PRIOR.0 || k == VK_HOME.0 => {
                self.selected = 0;
                self.render();
            }
            // In the run box, Tab writes the selected command, to change it.
            k if k == VK_TAB.0 && !shift && self.selected_run().is_some_and(|r| r != self.query.trim()) => {
                let command = self.selected_run().unwrap_or_default();
                let prefix = if self.chip == RUN_CHIP { "" } else { Kind::Run.prefix() };
                self.set_query(format!("{prefix}{command}"));
            }
            k if k == VK_TAB.0 => self.cycle_chip(if shift { -1 } else { 1 }),
            // The menu key, or Shift+F10: the selected result's menu.
            k if k == 0x5D || (k == 0x79 && shift) => {
                self.flush_search();
                let top = self.row_tops.get(self.selected).copied().unwrap_or(self.rows_top);
                let y = top + 0.5 * ROW_H * self.scale;
                self.row_menu((0, y as i32));
            }
            k if k == VK_DELETE.0 && self.selected_clip().is_some() => {
                if let Some(id) = self.selected_clip() {
                    self.clip.remove(id);
                    self.clip_thumbs.remove(&id);
                    self.save_clipboard();
                    self.update_results();
                    self.render();
                }
            }
            k if k == VK_DELETE.0 && self.selected_run().is_some() => {
                if let Some(command) = self.selected_run() {
                    self.runs.remove(&command);
                    self.runs.save(&config::run_history_path());
                    self.update_results();
                    self.render();
                }
            }
            k if k == VK_RETURN.0 && ctrl && shift && self.selected_run().is_some() => {
                if let Some(command) = self.selected_run() {
                    self.run_line(&command, true);
                }
            }
            k if k == b'P' as u16 && ctrl && self.selected_clip().is_some() => {
                if let Some(id) = self.selected_clip() {
                    self.clip.toggle_pin(id);
                    self.save_clipboard();
                    self.update_results();
                    // Keep the selection on the item, which moved with its pin.
                    if let Some(i) = self.results.iter().position(|r| r.clip == Some(id)) {
                        self.selected = i;
                    }
                    self.render();
                }
            }
            k if k == VK_RETURN.0 => self.open(self.selected, shift),
            _ => return false,
        }
        true
    }

    /// Opens result `index`. With `reveal`, files and folders are shown in
    /// Explorer instead.
    fn open(&mut self, index: usize, reveal: bool) {
        let Some(item) = self.results.get(index).cloned() else { return };
        if let Some(id) = item.clip {
            // Put the item back on the clipboard and paste it where the user
            // was typing; Shift+Enter only copies.
            self.restore_clip(id, !reveal);
            return;
        }
        if item.kind == Kind::Run {
            self.run_line(&item.target, false);
            return;
        }
        self.hide();
        if item.target == LUNAR_SETTINGS {
            self.settings_requested = true;
            return;
        }
        if item.target == LUNAR_DIAGNOSTICS {
            crate::diagnostics::write_report();
            return;
        }
        let ok = match item.kind {
            Kind::Calculator => {
                clipboard::set_text(self.hwnd, &item.target);
                return;
            }
            Kind::Web => {
                // Not recorded: searches are not things to rank.
                if !launch::open(&item.target, None) {
                    log::warn!("launcher: could not open the web search");
                }
                return;
            }
            Kind::Run => unreachable!("handled above"),
            Kind::Files | Kind::Folders if reveal => launch::show_in_folder(&item.target),
            _ => launch::open(&item.target, None),
        };
        if ok {
            self.history.record(&item.target);
            self.history.save(&config::history_path());
        } else {
            log::warn!("launcher: could not open {}", item.target);
        }
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        self.row_tops.iter().position(|top| y >= *top && y < top + ROW_H * self.scale)
    }

    fn on_mouse_move(&mut self, pt: (i32, i32)) {
        // Ignore the synthetic move sent when the panel appears under a still mouse.
        if pt == self.last_mouse {
            return;
        }
        let first = self.last_mouse.0 == i32::MIN;
        self.last_mouse = pt;
        if first {
            return;
        }
        if let Some(i) = self.row_at(pt.1 as f32) {
            if i != self.selected {
                self.selected = i;
                self.render();
            }
        }
    }

    fn on_click(&mut self, pt: (i32, i32)) {
        self.flush_search();
        let (x, y) = (pt.0 as f32, pt.1 as f32);
        if let Some(i) = self.chip_zones.iter().position(|&(x0, y0, x1, y1)| x >= x0 && x <= x1 && y >= y0 && y <= y1) {
            self.chip = i;
            self.selected = 0;
            self.update_results();
            self.render();
            return;
        }
        if let Some(i) = self.row_at(y) {
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            self.open(i, shift);
        }
    }

    /// Right click on a result: open, run as administrator, open its
    /// location, pin it to the dock, copy its path or uninstall it.
    fn row_menu(&mut self, pt: (i32, i32)) {
        use crate::menu::Entry;
        use lunar_core::launcher::{row_commands, RowCommand};
        self.flush_search();
        let Some(i) = self.row_at(pt.1 as f32) else { return };
        let Some(item) = self.results.get(i).cloned() else { return };
        if item.clip.is_some() || item.target == LUNAR_SETTINGS || item.target == LUNAR_DIAGNOSTICS {
            return;
        }
        // An app of "All apps" opens by its id; its file, when it has one,
        // runs as administrator, has a location and a path.
        let file = if item.kind == Kind::Apps { apps::file_of(&item.target) } else { Some(item.target.clone()) };
        let path = file.clone().unwrap_or_else(|| item.target.clone());
        let commands = row_commands(item.kind, &path);
        let pinned = [Some(&item.target), file.as_ref()]
            .into_iter()
            .flatten()
            .any(|p| self.dock_pins.contains(&p.to_lowercase()));
        if commands.is_empty() {
            return;
        }
        if i != self.selected {
            self.selected = i;
            self.render();
        }
        let pt_br = self.lang == Lang::PtBr;
        let w = |en: &'static str, pt: &'static str| if pt_br { pt } else { en };
        let mut entries = vec![
            Entry::Header {
                icon: None,
                title: item.name.clone(),
                note: Some(item.subtitle.clone()).filter(|s| !s.is_empty()),
            },
            Entry::Line,
        ];
        for (n, c) in commands.iter().enumerate() {
            let (glyph, label) = match c {
                RowCommand::Open => ('\u{E8A7}', w("Open", "Abrir")),
                RowCommand::RunAsAdmin => ('\u{E7EF}', w("Run as administrator", "Executar como administrador")),
                RowCommand::OpenLocation => ('\u{E838}', w("Open file location", "Abrir local do arquivo")),
                RowCommand::PinToDock if pinned => ('\u{E77A}', w("Unpin from dock", "Desafixar da dock")),
                RowCommand::PinToDock => ('\u{E718}', w("Pin to dock", "Fixar na dock")),
                RowCommand::CopyPath => ('\u{E8C8}', w("Copy path", "Copiar caminho")),
                RowCommand::Uninstall => ('\u{E74D}', w("Uninstall…", "Desinstalar…")),
            };
            if *c == RowCommand::Uninstall {
                entries.push(Entry::Line);
                entries.push(Entry::danger(n, glyph, label));
            } else {
                entries.push(Entry::item(n, glyph, label));
            }
        }
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let work = shell_win::monitors::chosen().work;
        self.in_menu = true;
        let chosen = crate::menu::show(&self.comp, entries, at, crate::menu::Side::Right, work);
        self.in_menu = false;
        let Some(command) = chosen.and_then(|n| commands.get(n).copied()) else {
            // Back to typing.
            if self.visible {
                windows_list::force_foreground(self.hwnd);
            }
            return;
        };
        match command {
            RowCommand::PinToDock if pinned => log::info!("launcher: unpin from a result's menu"),
            _ => log::info!("launcher: {command:?} from a result's menu"),
        }
        match command {
            RowCommand::Open => self.open(i, false),
            RowCommand::OpenLocation => {
                self.hide();
                launch::show_in_folder(&path);
            }
            RowCommand::RunAsAdmin => {
                self.hide();
                if launch::run_as_admin(&path) {
                    self.history.record(&item.target);
                    self.history.save(&config::history_path());
                }
            }
            RowCommand::PinToDock => {
                self.pin_request = Some((!pinned, item.target.clone(), item.name.clone()));
                windows_list::force_foreground(self.hwnd);
            }
            RowCommand::CopyPath => {
                clipboard::set_text(self.hwnd, &path);
                self.hide();
            }
            RowCommand::Uninstall => {
                self.hide();
                launch::open("ms-settings:appsfeatures", None);
            }
        }
    }

    /// "Pin to dock" or "Unpin from dock" was chosen in a result's menu:
    /// (pin, target, name).
    pub fn take_pin_request(&mut self) -> Option<(bool, String, String)> {
        self.pin_request.take()
    }

    /// The dock's pinned paths, for the results' menus.
    pub fn set_dock_pins(&mut self, pins: impl Iterator<Item = String>) {
        self.dock_pins.clear();
        self.dock_pins.extend(pins.map(|p| p.to_lowercase()));
    }

    // ------------------------------------------------------------ clipboard

    fn watch_clipboard(&mut self) {
        if self.clip_cfg.enabled && !clipboard::listen(self.hwnd) {
            log::warn!("clipboard: could not start listening");
        }
    }

    /// Records whatever was just copied.
    fn capture_clipboard(&mut self) {
        if !self.clip_cfg.enabled {
            return;
        }
        let Some(captured) = clipboard::read(self.hwnd, self.clip_cfg.images) else { return };
        let content = match captured {
            Captured::Text(text) => ClipContent::Text { text },
            Captured::Files(paths) => ClipContent::Files { paths },
            Captured::Image { width, height, bgra } => {
                let hash = hash_pixels(width, height, &bgra);
                ClipContent::Image { width, height, bgra, hash }
            }
        };
        if self.clip.push(content, unix_now(), self.clip_cfg.max_items).is_none() {
            return;
        }
        self.clip_changes += 1;
        // Forget thumbnails of images that fell off the history.
        let alive: Vec<u64> = self.clip.items.iter().map(|i| i.id).collect();
        self.clip_thumbs.retain(|id, _| alive.contains(id));
        if self.clip_cfg.persist {
            self.save_clipboard();
        }
        if self.visible && self.showing_clipboard() {
            self.place_window();
            self.update_results();
            self.render();
        }
    }

    /// How many times something was copied since start.
    pub fn clip_changes(&self) -> u64 {
        self.clip_changes
    }

    /// The newest copied texts, for the Clipboard widget.
    pub fn recent_clips(&self, n: usize) -> Vec<String> {
        if self.clip_cfg.enabled {
            self.clip.recent_texts(n)
        } else {
            Vec::new()
        }
    }

    fn showing_clipboard(&self) -> bool {
        self.parsed().kind == Some(Kind::Clipboard)
    }

    fn save_clipboard(&self) {
        self.clip.save(&config::clipboard_path(), self.clip_cfg.persist);
    }

    fn clipboard_results(&self, text: &str, limit: usize) -> Vec<ResultItem> {
        let now = unix_now();
        self.clip
            .search(text, limit)
            .into_iter()
            .map(|item| {
                let kind = match item.content {
                    ClipContent::Text { .. } => Text::ClipText,
                    ClipContent::Image { .. } => Text::ClipImage,
                    ClipContent::Files { .. } => Text::ClipFiles,
                };
                let mut subtitle = format!("{}  ·  {}", tr(self.lang, kind), age(item.time, now, self.lang));
                if item.pinned {
                    subtitle.push_str("  ·  ");
                    subtitle.push_str(tr(self.lang, Text::Pinned));
                }
                ResultItem {
                    kind: Kind::Clipboard,
                    name: item.content.title(),
                    subtitle,
                    target: String::new(),
                    clip: Some(item.id),
                    recent: false,
                    starts: false,
                }
            })
            .collect()
    }

    fn selected_clip(&self) -> Option<u64> {
        self.results.get(self.selected).and_then(|r| r.clip)
    }

    fn clip_icon(&mut self, item: &ResultItem) -> Option<Icon> {
        let id = item.clip?;
        let s = self.scale;
        let px = (ICON * s).round() as u32;
        let g = &self.comp.graphics;
        match &self.clip.get(id)?.content {
            ClipContent::Text { .. } => {
                let key = "#clip-text".to_string();
                if let Some(icon) = self.icons.get(&key) {
                    return icon.clone();
                }
                let style = TextStyle {
                    font: ICON_FONT,
                    size: TITLE * s,
                    weight: Weight::Regular,
                    color: crate::theme::ink(235),
                    max_width: 64.0 * s,
                };
                let icon =
                    g.text(&GLYPH_CLIP_TEXT.to_string(), &style).ok().map(|t| Icon::Glyph(t.brush, t.width, t.height));
                self.icons.insert(key, icon.clone());
                icon
            }
            ClipContent::Files { paths } => {
                let first = paths.first()?.clone();
                if let Some(icon) = self.icons.get(&first) {
                    return icon.clone();
                }
                let icon = icons::for_path(&first)
                    .and_then(|p| g.image_brush(p.width, p.height, &p.bgra, px).ok().map(Icon::Image));
                self.icons.insert(first, icon.clone());
                icon
            }
            ClipContent::Image { width, height, bgra, .. } => {
                if let Some(brush) = self.clip_thumbs.get(&id) {
                    return Some(Icon::Image(brush.clone()));
                }
                let thumb = thumbnail(*width, *height, bgra, THUMB_PX);
                let brush = g.image_brush(THUMB_PX, THUMB_PX, &thumb, px).ok()?;
                self.clip_thumbs.insert(id, brush.clone());
                Some(Icon::Image(brush))
            }
        }
    }

    /// Puts a history item back on the clipboard, returns the focus to the
    /// window that had it and, if asked, pastes there.
    fn restore_clip(&mut self, id: u64, paste: bool) {
        let Some(item) = self.clip.get(id) else { return };
        let captured = match &item.content {
            ClipContent::Text { text } => Captured::Text(text.clone()),
            ClipContent::Files { paths } => Captured::Files(paths.clone()),
            ClipContent::Image { width, height, bgra, .. } => {
                Captured::Image { width: *width, height: *height, bgra: bgra.clone() }
            }
        };
        if !clipboard::write(self.hwnd, &captured) {
            log::warn!("clipboard: could not restore item {id}");
            return;
        }
        let previous = self.previous;
        self.hide();
        if !previous.is_invalid() {
            windows_list::force_foreground(previous);
        }
        if paste {
            // The panel is hidden but its window still gets WM_TIMER.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_PASTE, PASTE_DELAY_MS, None);
            }
        }
    }

    /// Saves the history and stops listening; called when the shell exits.
    pub fn shutdown(&mut self) {
        if self.clip_cfg.enabled {
            clipboard::stop_listening(self.hwnd);
            self.save_clipboard();
        }
    }

    // ------------------------------------------------------------- plumbing

    pub fn apply_config(&mut self, cfg: LauncherConfig, clip_cfg: ClipboardConfig, lang: Lang) {
        if clip_cfg.enabled != self.clip_cfg.enabled {
            if clip_cfg.enabled {
                clipboard::listen(self.hwnd);
            } else {
                clipboard::stop_listening(self.hwnd);
            }
        }
        if !clip_cfg.images {
            self.clip.items.retain(|i| !matches!(i.content, ClipContent::Image { .. }));
            self.clip_thumbs.clear();
        }
        self.clip_cfg = clip_cfg;
        self.save_clipboard();
        let reindex = cfg.file_roots != self.cfg.file_roots
            || cfg.exclude_dirs != self.cfg.exclude_dirs
            || cfg.exclude_extensions != self.cfg.exclude_extensions
            || cfg.max_indexed != self.cfg.max_indexed;
        self.cfg = cfg;
        if lang != self.lang {
            self.lang = lang;
            self.settings = settings_entries(lang);
            // Windows' tools are named in Lunar's language.
            self.apps_at = None;
            self.load_apps();
        }
        match Self::create_visuals(&self.comp, &self.win, &self.cfg) {
            Ok(v) => self.v = v,
            Err(e) => log::error!("launcher visuals: {e}"),
        }
        self.icons.clear();
        if !self.cfg.recent_files {
            self.recent.clear();
        }
        if reindex {
            self.files_at = None;
            self.load_files();
        }
        if self.visible {
            self.place_window();
            self.update_results();
            self.render();
        }
    }

    pub fn on_display_change(&mut self) {
        self.icons.clear();
        if self.visible {
            self.place_window();
            self.render();
        }
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_CHAR => self.on_char(wparam.0 as u16),
            WM_KEYDOWN => {
                if !self.on_key(wparam.0 as u16) {
                    return None;
                }
            }
            WM_ACTIVATE | WM_ACTIVATEAPP => {
                // Clicking elsewhere or switching apps closes the panel.
                let lost = if msg == WM_ACTIVATE { wparam.0 & 0xFFFF == 0 } else { wparam.0 == 0 };
                if lost && self.visible && !self.in_menu {
                    self.hide();
                }
                return None;
            }
            WM_TIMER if wparam.0 == TIMER_FOCUS => self.check_focus(),
            WM_TIMER if wparam.0 == crate::motion::TIMER_CLOSED => {
                if crate::motion::finish(self.hwnd) {
                    self.release();
                }
            }
            WM_TIMER if wparam.0 == TIMER_SEARCH => self.flush_search(),
            WM_TIMER if wparam.0 == TIMER_IDLE => self.release_idle(),
            WM_MOUSEMOVE => self.on_mouse_move(point(lparam)),
            WM_LBUTTONDOWN => {}
            WM_LBUTTONUP => self.on_click(point(lparam)),
            WM_RBUTTONUP => self.row_menu(point(lparam)),
            WM_CLIPBOARDUPDATE => self.capture_clipboard(),
            WM_TIMER if wparam.0 == TIMER_PASTE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_PASTE);
                }
                clipboard::paste();
            }
            WM_LAUNCHER_RECENT => {
                // SAFETY: posted by `post_box` with a leaked `Box<Vec<Entry>>`.
                self.recent = *unsafe { Box::from_raw(lparam.0 as *mut Vec<Entry>) };
                self.recent_loading = false;
                if self.visible {
                    self.update_results();
                    self.render();
                }
            }
            WM_LAUNCHER_APPS | WM_LAUNCHER_FILES => {
                if msg == WM_LAUNCHER_APPS {
                    // SAFETY: posted by `post_box` with a leaked `Box<Vec<Entry>>`.
                    self.apps = *unsafe { Box::from_raw(lparam.0 as *mut Vec<Entry>) };
                    self.apps_at = Some(Instant::now());
                    self.apps_loading = false;
                } else {
                    // SAFETY: posted by `post_box` with a leaked `Box<FileIndex>`.
                    self.files = *unsafe { Box::from_raw(lparam.0 as *mut FileIndex) };
                    self.file_candidates = None;
                    self.files_at = Some(Instant::now());
                    self.files_loading = false;
                }
                if self.visible {
                    self.update_results();
                    self.render();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32)
}

/// Hands `value` to the UI thread through a posted message. If the window is
/// gone, the value is dropped here instead of leaking.
fn post_box<T>(hwnd: isize, msg: u32, value: T) {
    let raw = Box::into_raw(Box::new(value));
    let posted = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
    if posted.is_err() {
        // SAFETY: the message was not queued, so nobody else owns `raw`.
        drop(unsafe { Box::from_raw(raw) });
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// FNV-1a over the size and pixels, enough to spot the same image copied twice.
fn hash_pixels(width: u32, height: u32, bgra: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in width.to_le_bytes().iter().chain(height.to_le_bytes().iter()).chain(bgra.iter()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Scales a straight-BGRA image to fit a `side`-pixel square, centered on a
/// transparent background, and premultiplies it for Direct2D.
fn thumbnail(width: u32, height: u32, bgra: &[u8], side: u32) -> Vec<u8> {
    let mut out = vec![0u8; (side * side * 4) as usize];
    if width == 0 || height == 0 || bgra.len() < (width * height * 4) as usize {
        return out;
    }
    let scale = (side as f32 / width as f32).min(side as f32 / height as f32);
    let w = ((width as f32 * scale).round() as u32).clamp(1, side);
    let h = ((height as f32 * scale).round() as u32).clamp(1, side);
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    for y in 0..h {
        let sy = (y * height / h).min(height - 1);
        for x in 0..w {
            let sx = (x * width / w).min(width - 1);
            let src = ((sy * width + sx) * 4) as usize;
            let dst = (((oy + y) * side + ox + x) * 4) as usize;
            let a = u32::from(bgra[src + 3]);
            for c in 0..3 {
                out[dst + c] = (u32::from(bgra[src + c]) * a / 255) as u8;
            }
            out[dst + 3] = a as u8;
        }
    }
    out
}

/// Start menu entries that are not apps: uninstallers, readmes, web links.
pub(crate) fn is_noise(name: &str) -> bool {
    let n = name.to_lowercase();
    ["uninstall", "desinstalar", "readme", "leia-me", "release notes", "website"].iter().any(|w| n.contains(w))
}

/// Expands `%VAR%` references, e.g. `%USERPROFILE%\Projects`.
fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}
