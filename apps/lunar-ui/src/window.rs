//! Win32 plumbing shared by every Lunar surface: window classes, the message
//! loop, and the [`App`] that owns the dock, the top bar, the dynamic island
//! and the launcher and routes each window message to the right one.
//!
//! All surfaces live on one UI thread and share one compositor, so the
//! process stays small and idle when nothing moves.

use crate::control::ControlCenter;
use crate::dock::{
    Dock, TIMER_WATCH, WM_APPBAR, WM_DOCK_DROP, WM_DOCK_FRAME, WM_DOCK_LAYOUT, WM_DOCK_MOVED, WM_WINKEY,
};
use crate::island::Island;
use crate::launcher::Launcher;
use crate::notices::NoticePanel;
use crate::previews::Previews;
use crate::radial::Radial;
use crate::settings::SettingsWindow;
use crate::snap::Snap;
use crate::start::StartMenu;
use crate::switcher::Switcher;
use crate::topbar::TopBar;
use crate::widgets::Widgets;
use lunar_core::config::{self, Config, WinKeyAction};
use lunar_core::i18n::Lang;
use shell_win::dragdrop::{DropEvent, DropKind, REFUSE};
use shell_win::sysinfo;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;
use ui_kit::Composition;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EndMenu, FindWindowW, GetMessageW, KillTimer,
    LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage, CS_DBLCLKS,
    ENDSESSION_CLOSEAPP, IDC_ARROW, MA_ACTIVATE, MA_NOACTIVATE, MSG, WINDOW_EX_STYLE, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DESTROY, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_GETOBJECT, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_QUERYENDSESSION,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the `windows` crate under this feature set.
const WM_MOUSELEAVE: u32 = 0x02A3;

pub const CLASS_DOCK: PCWSTR = w!("LunarShell.Dock");
const CLASS_TOPBAR: PCWSTR = w!("LunarShell.TopBar");
const CLASS_SETTINGS: PCWSTR = w!("LunarShell.Settings");
const CLASS_LAUNCHER: PCWSTR = w!("LunarShell.Launcher");
const CLASS_START: PCWSTR = w!("LunarShell.Start");
const CLASS_ISLAND: PCWSTR = w!("LunarShell.Island");
const CLASS_CONTROLS: PCWSTR = w!("LunarShell.Controls");
const CLASS_RADIAL: PCWSTR = w!("LunarShell.Radial");
const CLASS_WIDGETS: PCWSTR = w!("LunarShell.Widgets");
const CLASS_PREVIEWS: PCWSTR = w!("LunarShell.Previews");
const CLASS_NOTICES: PCWSTR = w!("LunarShell.Notices");
const CLASS_TRAY_PANEL: PCWSTR = w!("LunarShell.TrayIcons");
const CLASS_STACK: PCWSTR = w!("LunarShell.Stack");
const CLASS_SWITCHER: PCWSTR = w!("LunarShell.Switcher");
/// A right click on the desktop; `wparam` counts the tries while a menu closes.
const WM_DESKTOP_MENU: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 91;
/// Windows' screen saver dialog asked for the options (`lunar-ui /c`).
pub const WM_SAVER_SETTINGS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 92;
const MENU_RETRIES: usize = 20;
const CLASS_SNAP: PCWSTR = w!("LunarShell.Snap");

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static EXIT_CODE: Cell<i32> = const { Cell::new(0) };
    /// Set when Lunar itself asked to quit, so an outside close is told apart.
    static EXIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
    /// Raw handles, readable while the app is borrowed (e.g. during WM_DESTROY).
    static DOCK_HWND: Cell<isize> = const { Cell::new(0) };
    static LAUNCHER_HWND: Cell<isize> = const { Cell::new(0) };
    static START_HWND: Cell<isize> = const { Cell::new(0) };
    static CONTROLS_HWND: Cell<isize> = const { Cell::new(0) };
    static WIDGETS_HWND: Cell<isize> = const { Cell::new(0) };
    static SETTINGS_HWND: Cell<isize> = const { Cell::new(0) };
}

/// Closes every Lunar window; the process then exits with `code`.
/// Safe to call from inside a handler: the close is posted, not sent.
/// `reason` goes to the log, so every exit can be traced.
pub fn request_exit(hwnd: HWND, code: i32, reason: &str) {
    log::info!("exit requested: {reason} (code {code})");
    EXIT_CODE.with(|c| c.set(code));
    EXIT_REQUESTED.with(|r| r.set(true));
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Keeps "Start with Windows" and the `Run` key in step. A change made in
/// the settings (`before` differs) is written to the key; otherwise the key
/// wins, so the installer's choice shows in the settings. The smoke run
/// never touches the key.
fn sync_startup(cfg: &mut Config, before: Option<bool>) {
    if std::env::args().any(|a| a == "--smoke") {
        return;
    }
    let want = cfg.shell.start_with_windows;
    match before {
        Some(prev) if prev != want => {
            shell_win::startup::set(want);
        }
        // On, but for a copy of Lunar in another folder (an older
        // version): point it at this one.
        None if want && !(shell_win::startup::enabled() && shell_win::startup::points_here()) => {
            shell_win::startup::set(true);
        }
        _ => {}
    }
    cfg.shell.start_with_windows = shell_win::startup::enabled();
}

/// The mouse or the keyboard.
fn is_input(msg: u32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYFIRST, WM_KEYLAST, WM_MOUSEFIRST, WM_MOUSELAST};
    (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg) || (WM_KEYFIRST..=WM_KEYLAST).contains(&msg)
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

fn resolve_lang(cfg: &Config) -> Lang {
    cfg.shell.language.resolve(&sysinfo::locale_name())
}

/// The date in Lunar's language: as Windows writes it when both speak the
/// same one, so that other languages and regional formats stay as they are.
pub fn local_date(picture: &str, lang: Lang) -> String {
    use lunar_core::i18n::LanguageSetting;
    if LanguageSetting::Auto.resolve(&sysinfo::locale_name()) == lang {
        return sysinfo::date_picture(picture);
    }
    sysinfo::date_with(picture, if lang == Lang::PtBr { "pt-BR" } else { "en-US" })
}

fn create_window(class: PCWSTR, title: PCWSTR, ex: WINDOW_EX_STYLE) -> Result<HWND> {
    let instance = unsafe { GetModuleHandleW(None)? };
    unsafe { CreateWindowExW(ex, class, title, WS_POPUP, 0, 0, 1, 1, None, None, Some(instance.into()), None) }
}

fn surface_style() -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0)
}

fn create_topbar(comp: &Rc<Composition>, cfg: &Config) -> Option<TopBar> {
    let hwnd = match create_window(CLASS_TOPBAR, w!("Lunar Top Bar"), surface_style()) {
        Ok(h) => h,
        Err(e) => {
            log::error!("top bar window: {e}");
            return None;
        }
    };
    match TopBar::new(hwnd, comp.clone(), cfg.topbar.clone()) {
        Ok(mut bar) => {
            bar.set_lang(resolve_lang(cfg));
            Some(bar)
        }
        Err(e) => {
            log::error!("top bar: {e}");
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            None
        }
    }
}

fn bar_height(cfg: &Config) -> f32 {
    if cfg.topbar.enabled {
        cfg.topbar.height
    } else {
        0.0
    }
}

fn create_island(comp: &Rc<Composition>, cfg: &Config) -> Option<Island> {
    let hwnd = match create_window(CLASS_ISLAND, w!("Lunar Island"), surface_style()) {
        Ok(h) => h,
        Err(e) => {
            log::error!("island window: {e}");
            return None;
        }
    };
    match Island::new(hwnd, comp.clone(), cfg.island.clone(), bar_height(cfg)) {
        Ok(mut island) => {
            island.set_lang(resolve_lang(cfg));
            Some(island)
        }
        Err(e) => {
            log::error!("island: {e}");
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            None
        }
    }
}

/// Starts the wallpaper's own process (see `wallpaper_host`). It reads
/// the settings itself and ends when the wallpaper is turned off or this
/// process is gone.
fn start_wallpaper() -> Option<std::process::Child> {
    let exe = std::env::current_exe().ok()?;
    match std::process::Command::new(exe).args([crate::wallpaper_host::ARG, &std::process::id().to_string()]).spawn() {
        Ok(child) => {
            log::info!("wallpaper process started (pid {})", child.id());
            Some(child)
        }
        Err(e) => {
            log::error!("cannot start the wallpaper process: {e}");
            None
        }
    }
}

fn create_radial(comp: &Rc<Composition>, cfg: &Config, lang: Lang) -> Option<Radial> {
    let hwnd = match create_window(CLASS_RADIAL, w!("Lunar Converter"), surface_style()) {
        Ok(h) => h,
        Err(e) => {
            log::error!("converter window: {e}");
            return None;
        }
    };
    match Radial::new(hwnd, comp.clone(), cfg.converter.clone(), lang) {
        Ok(radial) => Some(radial),
        Err(e) => {
            log::error!("converter: {e}");
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            None
        }
    }
}

/// Every surface of the shell plus the settings they share.
/// Reads the Windows look again after a settings broadcast (dock timer).
const TIMER_THEME: usize = 41;
const THEME_RECHECK_MS: u32 = 600;
/// Gives memory back once the surfaces have settled after a settings change.
const TIMER_TRIM: usize = 42;
const TRIM_AFTER_MS: u32 = 3000;
/// Lays everything out again once a change of monitors (Win+P, a
/// monitor plugged in or out) has settled: Windows moves windows and
/// changes scales over a second or so after the first message.
const TIMER_DISPLAY: usize = 43;
const DISPLAY_SETTLE_MS: u32 = 1500;
/// Renews the glass backdrops a while after a start at sign-in, when DWM
/// can still hand out a black one, and creates the top bar window again
/// the first time: its glass stayed black for good when it was created a
/// second after Explorer started.
const TIMER_BACKDROP: usize = 44;
const BACKDROP_RENEW_MS: [u32; 2] = [15_000, 60_000];
/// Lunar started this soon after sign-in counts as a start at sign-in.
const SIGN_IN_WINDOW_MS: u64 = 5 * 60_000;
/// After a start at sign-in Lunar starts once more, this long after the
/// sign-in: windows created earlier can keep a black glass for good (the
/// dock and the bar alike), and a window created 33 s after was right.
const RELAUNCH_AFTER_SIGN_IN_MS: u64 = 35_000;

/// The sign-in Lunar already started again for, so it does so once.
fn relaunch_record() -> std::path::PathBuf {
    lunar_core::config::config_dir().join("signin.txt")
}

fn relaunched_for(logon: i64) -> bool {
    std::fs::read_to_string(relaunch_record()).is_ok_and(|t| t.trim() == logon.to_string())
}
/// Dock watch ticks (2 s each) between memory log lines: 5 minutes.
const MEMORY_LOG_TICKS: u32 = 150;

struct App {
    comp: Rc<Composition>,
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    dock: Dock,
    topbar: Option<TopBar>,
    island: Option<Island>,
    /// The wallpaper's own process, while the wallpaper is on.
    wallpaper: Option<std::process::Child>,
    settings: SettingsWindow,
    launcher: Launcher,
    start: StartMenu,
    controls: ControlCenter,
    radial: Option<Radial>,
    widgets: Widgets,
    previews: Previews,
    switcher: Switcher,
    snap: Snap,
    /// The notification center under the bell.
    notices: NoticePanel,
    /// Where each tray icon goes, from the drawer arrow's right click.
    tray_panel: crate::tray_panel::TrayPanel,
    stack: crate::stack_panel::StackPanel,
    /// Notification counts last seen, to refresh the open list on a change.
    notice_counts: Vec<(String, u32)>,
    /// Do Not Disturb and game state last seen.
    quiet: shell_win::focus::Quiet,
    /// Lunar runs at low priority while a game plays.
    background: bool,
    /// Do Not Disturb or presentation mode is on (the bell shows a moon).
    do_not_disturb: bool,
    /// The launcher's clipboard count last handed to the widgets.
    clips_seen: u64,
    /// The island's media update last handed to the widgets.
    media_seen: u64,
    /// Lunar's own Do Not Disturb, from the control center.
    lunar_quiet: bool,
    /// The bell asked for the notification list; it shows once it arrives.
    notifications_pending: bool,
    /// The list asked for only refreshes the open notification center.
    notices_refresh: bool,
    /// When the top bar last got the weather and the next event.
    bar_fed: std::time::Instant,
    /// The stack panel acted: the dock's next stack request refreshes it
    /// rather than closing it.
    stack_refresh: bool,
    /// Files waiting on the island's shelf, kept in `shelf.txt`.
    shelf: lunar_core::shelf::Shelf,
    /// When the island's reminder was last looked up (once a second).
    reminder_fed: std::time::Instant,
    /// A panel (notifications, tray icons, settings, widgets) was open at
    /// the last check; once all close, memory is handed back.
    panels_open: bool,
    /// Watch ticks since memory use was last logged.
    memory_ticks: u32,
    /// Glass backdrop renewals done after a start at sign-in.
    backdrop_renewals: usize,
    /// The sign-in (its `FILETIME`) to start again for, at the backdrop timer.
    relaunch_logon: Option<i64>,
    /// `--smoke` self-test in progress.
    smoke: Option<crate::smoke::Smoke>,
}

impl App {
    fn dispatch(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        // A panel on its way out still shows, but no longer answers.
        if is_input(msg) && crate::motion::closing(hwnd) {
            return Some(LRESULT(0));
        }
        let display = matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE);
        // The dock and the bar never take focus, so clicking them does not
        // deactivate the launcher: close it explicitly.
        if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            if hwnd != self.launcher.hwnd() {
                self.launcher.hide();
            }
            if hwnd != self.start.hwnd() {
                self.start.hide();
            }
            if hwnd != self.previews.hwnd() {
                self.previews.hide();
            }
            // The top bar toggles the control center itself.
            let topbar = self.topbar.as_ref().is_some_and(|b| b.hwnd() == hwnd);
            if hwnd != self.controls.hwnd() && !topbar {
                self.controls.hide();
            }
            if hwnd != self.widgets.hwnd() && !topbar {
                self.widgets.hide();
            }
            if hwnd != self.notices.hwnd() && !topbar {
                self.notices.hide();
            }
            if hwnd != self.tray_panel.hwnd() && !topbar {
                self.tray_panel.hide();
            }
            // The dock toggles its stacks itself.
            if hwnd != self.stack.hwnd() && hwnd != self.dock.hwnd() {
                self.stack.hide();
            }
        }
        let result = if hwnd == self.dock.hwnd() {
            self.dock_message(msg, wparam, lparam)
        } else if hwnd == self.launcher.hwnd() {
            if display {
                self.launcher.on_display_change();
            }
            self.launcher.handle(msg, wparam, lparam)
        } else if hwnd == self.start.hwnd() {
            if display {
                self.start.on_display_change();
            }
            self.start.handle(msg, wparam, lparam)
        } else if hwnd == self.controls.hwnd() {
            if display {
                self.controls.on_display_change();
            }
            self.controls.handle(msg, wparam, lparam)
        } else if let Some(bar) = self.topbar.as_mut().filter(|b| b.hwnd() == hwnd) {
            if display {
                bar.on_display_change();
            }
            bar.handle(msg, wparam, lparam)
        } else if hwnd == self.previews.hwnd() {
            self.previews.handle(msg, wparam, lparam)
        } else if hwnd == self.switcher.hwnd() {
            self.switcher.handle(msg, wparam, lparam)
        } else if hwnd == self.snap.hwnd() {
            self.snap.handle(msg, wparam, lparam)
        } else if hwnd == self.widgets.hwnd() {
            if display {
                self.widgets.on_display_change();
            }
            self.widgets.handle(msg, wparam, lparam)
        } else if hwnd == self.tray_panel.hwnd() {
            self.tray_panel.handle(msg, wparam, lparam)
        } else if hwnd == self.stack.hwnd() {
            self.stack.handle(msg, wparam, lparam)
        } else if hwnd == self.notices.hwnd() {
            if display {
                self.notices.on_display_change();
            }
            self.notices.handle(msg, wparam, lparam)
        } else if hwnd == self.settings.hwnd() {
            self.settings.handle(msg, wparam, lparam)
        } else if let Some(radial) = self.radial.as_mut().filter(|r| r.hwnd() == hwnd) {
            radial.handle(msg, wparam, lparam)
        } else if let Some(island) = self.island.as_mut().filter(|i| i.hwnd() == hwnd) {
            if display {
                island.on_display_change();
            }
            island.handle(msg, wparam, lparam)
        } else {
            None
        };
        self.after_message();
        result
    }

    fn dock_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let d = &mut self.dock;
        match msg {
            WM_MOUSEMOVE => d.on_mouse_move(lparam_point(lparam)),
            WM_MOUSELEAVE => d.on_mouse_leave(),
            WM_LBUTTONDOWN => d.on_press(lparam_point(lparam)),
            WM_LBUTTONUP => d.on_release(lparam_point(lparam)),
            WM_CAPTURECHANGED => d.on_capture_lost(),
            WM_GETOBJECT => return d.answer_reader(wparam, lparam),
            shell_win::access::WM_ACCESS_INVOKE => d.on_reader_press(wparam.0 as i32),
            WM_DOCK_FRAME => d.on_frame(),
            WM_DOCK_MOVED => d.on_window_moved(),
            WM_DOCK_LAYOUT => d.on_layout_changed(),
            WM_DOCK_DROP => {
                let Some(kind) = DropKind::from_wparam(wparam) else { return Some(LRESULT(REFUSE)) };
                // SAFETY: sent synchronously by the drop target with a
                // pointer to a live event.
                let event = unsafe { &*(lparam.0 as *const DropEvent) };
                return Some(LRESULT(d.on_drop_event(kind, event)));
            }
            WM_MBUTTONUP => d.on_click(lparam_point(lparam), true),
            WM_RBUTTONUP => d.on_context_menu(lparam_point(lparam)),
            WM_TIMER if wparam.0 == crate::smoke::TIMER_SMOKE => self.smoke_tick(),
            WM_TIMER if wparam.0 == TIMER_TRIM => {
                unsafe {
                    let _ = KillTimer(Some(d.hwnd()), TIMER_TRIM);
                }
                // Old surfaces of a relaid dock or bar are gone by now:
                // let the driver and the heap release their memory.
                self.comp.graphics.trim();
                shell_win::sysinfo::compact_heap();
            }
            WM_TIMER if wparam.0 == TIMER_BACKDROP && self.relaunch_logon.is_some() => {
                let dock_hwnd = d.hwnd();
                unsafe {
                    let _ = KillTimer(Some(dock_hwnd), TIMER_BACKDROP);
                }
                if let Some(logon) = self.relaunch_logon.take() {
                    if let Err(e) = std::fs::write(relaunch_record(), logon.to_string()) {
                        log::warn!("sign-in: cannot note the new start ({e}); not starting again");
                        return None;
                    }
                    request_exit(
                        dock_hwnd,
                        lunar_core::RELAUNCH_EXIT_CODE,
                        "starting again after sign-in, for real glass",
                    );
                }
            }
            WM_TIMER if wparam.0 == TIMER_BACKDROP => {
                let dock_hwnd = d.hwnd();
                let renewed = ui_kit::glass::renew_backdrops(&self.comp.compositor);
                log::info!("glass: {renewed} backdrops renewed after sign-in");
                // A top bar created while Explorer is still starting can keep
                // a black glass for good; a new window gets the real one
                // (seen on a laptop at most sign-ins). Once, the first time.
                if self.backdrop_renewals == 0 && self.cfg.topbar.enabled && self.topbar.is_some() {
                    self.close_topbar();
                    self.topbar = create_topbar(&self.comp, &self.cfg);
                    log::info!("top bar: window created again after sign-in");
                }
                self.backdrop_renewals += 1;
                unsafe {
                    let _ = KillTimer(Some(dock_hwnd), TIMER_BACKDROP);
                    if let Some(&ms) = BACKDROP_RENEW_MS.get(self.backdrop_renewals) {
                        SetTimer(Some(dock_hwnd), TIMER_BACKDROP, ms, None);
                    }
                }
            }
            WM_TIMER if wparam.0 == TIMER_DISPLAY => {
                unsafe {
                    let _ = KillTimer(Some(d.hwnd()), TIMER_DISPLAY);
                }
                log::info!("displays: {}", shell_win::monitors::describe());
                self.on_display_change();
                self.dock.log_place();
            }
            WM_TIMER if wparam.0 == TIMER_THEME => {
                unsafe {
                    let _ = KillTimer(Some(d.hwnd()), TIMER_THEME);
                }
                crate::theme::refresh();
            }
            WM_TIMER => {
                d.on_timer(wparam.0);
                if wparam.0 == TIMER_WATCH {
                    self.check_config_file();
                    self.check_quiet();
                    self.check_battery();
                    self.check_memory();
                }
            }
            WM_WTSSESSION_CHANGE => {
                d.on_session_change();
                if shell_win::session::locked() {
                    shell_win::curtain::watch();
                    self.close_panels();
                } else {
                    self.settings.check_host();
                }
            }
            // Pressed just before, or at, the lock screen.
            WM_WINKEY | WM_DESKTOP_MENU if shell_win::session::locked() => {}
            WM_HOTKEY => {
                if d.on_hotkey(wparam.0 as i32) && !shell_win::session::locked() {
                    self.widgets.hide();
                    self.launcher.toggle();
                }
            }
            WM_WINKEY => {
                if let Some(action) = lunar_core::switcher::Action::from_code(wparam.0) {
                    self.previews.hide();
                    self.switcher.on_action(action);
                } else if wparam.0 == shell_win::keyboard::WIN_V {
                    self.widgets.hide();
                    self.launcher.toggle_clipboard();
                } else if wparam.0 == shell_win::keyboard::WIN_W {
                    self.toggle_widgets();
                } else if shell_win::keyboard::WIN_ARROWS.contains(&wparam.0) {
                    use lunar_core::snap::Arrow;
                    // Offering windows for the empty part took the focus.
                    self.switcher.cancel();
                    let arrows = [Arrow::Left, Arrow::Up, Arrow::Right, Arrow::Down];
                    self.snap.on_arrow(arrows[wparam.0 - shell_win::keyboard::WIN_ARROWS.start]);
                } else if wparam.0 == shell_win::keyboard::WIN_TAB {
                    self.previews.hide();
                    self.start.hide();
                    self.widgets.hide();
                    self.launcher.hide();
                    self.switcher.toggle_view(resolve_lang(&self.cfg));
                } else if wparam.0 == shell_win::keyboard::WIN_R {
                    self.start.hide();
                    self.widgets.hide();
                    self.launcher.toggle_run();
                } else if wparam.0 == shell_win::keyboard::WIN_X {
                    self.start.hide();
                    self.widgets.hide();
                    self.launcher.hide();
                    match crate::quick_menu::show(&self.comp, resolve_lang(&self.cfg)) {
                        Some(crate::quick_menu::Request::Search) => self.launcher.show(),
                        Some(crate::quick_menu::Request::Run) => self.launcher.toggle_run(),
                        None => {}
                    }
                } else if wparam.0 == shell_win::keyboard::WIN_P {
                    if crate::projection::show(&self.comp, resolve_lang(&self.cfg)) {
                        // Windows sends no display message when the new
                        // screen has the old one's size and scale.
                        unsafe {
                            SetTimer(Some(self.dock.hwnd()), TIMER_DISPLAY, DISPLAY_SETTLE_MS, None);
                        }
                    }
                } else if self.cfg.shell.win_key == WinKeyAction::Launcher {
                    self.start.hide();
                    self.launcher.toggle();
                } else if self.cfg.shell.win_key == WinKeyAction::Menu {
                    self.toggle_start();
                }
            }
            WM_DESKTOP_MENU => {
                let at = windows::Win32::Foundation::POINT {
                    x: i32::from((lparam.0 & 0xFFFF) as u16 as i16),
                    y: i32::from(((lparam.0 >> 16) & 0xFFFF) as u16 as i16),
                };
                let owner = d.hwnd();
                self.start.hide();
                self.widgets.hide();
                self.launcher.hide();
                if crate::desktop_menu::show(&self.comp, owner, at, resolve_lang(&self.cfg)) {
                    self.settings.show(Some(self.dock.footprint()));
                }
            }
            WM_SAVER_SETTINGS => {
                self.settings.show(Some(self.dock.footprint()));
                self.settings.open_at("screensaver.enabled");
            }
            WM_APPBAR => d.on_appbar_notify(wparam.0 as u32, lparam),
            // Battery saver on or off changes whether Windows blurs behind
            // the glass (see `prefs::blur_available`).
            windows::Win32::UI::WindowsAndMessaging::WM_POWERBROADCAST => {
                crate::theme::refresh();
                self.check_battery();
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                if msg == WM_SETTINGCHANGE {
                    // Light or dark mode, the accent, transparency or
                    // animations may have changed: redrawn after the message.
                    // Some values settle a moment after the broadcast:
                    // read them again shortly.
                    crate::theme::refresh();
                    unsafe {
                        SetTimer(Some(d.hwnd()), TIMER_THEME, THEME_RECHECK_MS, None);
                    }
                }
                if msg == WM_DISPLAYCHANGE {
                    unsafe {
                        SetTimer(Some(d.hwnd()), TIMER_DISPLAY, DISPLAY_SETTLE_MS, None);
                    }
                }
                d.on_display_change();
            }
            _ => d.on_registered_message(msg, wparam, lparam)?,
        }
        Some(LRESULT(0))
    }

    /// Closes everything that opens for a moment; the lock screen comes.
    fn close_panels(&mut self) {
        self.previews.hide();
        self.switcher.close();
        self.launcher.hide();
        self.start.hide();
        self.controls.hide();
        self.widgets.hide();
        self.stack.hide();
        self.tray_panel.hide();
        self.notices.hide();
        if let Some(radial) = self.radial.as_mut() {
            radial.hide();
        }
    }

    /// Work that follows any message: settings changed by a surface, and
    /// hiding the top bar with the dock while a full-screen app runs.
    fn after_message(&mut self) {
        self.switcher.note_front();
        if let Some((window, zone, work)) = self.switcher.take_choice() {
            let window = HWND(window as *mut _);
            let before = shell_win::snap::normal_bounds(window);
            self.snap.place(window, zone, work, before);
        }
        if let Some(fill) = self.snap.take_fill() {
            self.switcher.offer(fill, resolve_lang(&self.cfg));
        }
        self.dock.set_own_cover(self.settings.open_rect());
        if self.dock.take_reload_request() | self.settings.take_changed() | crate::theme::take_changed() {
            self.reload();
        }
        if self.dock.take_explorer_restart() {
            if let Some(bar) = self.topbar.as_mut() {
                bar.on_explorer_restart();
            }
        }
        if self.dock.take_start_request() {
            self.toggle_start();
        }
        self.start_requests();
        self.dock.hold(self.cfg.start.show_dock && self.start.is_visible());
        if self.dock.take_settings_request() | self.launcher.take_settings_request() {
            self.launcher.hide();
            self.start.hide();
            self.controls.hide();
            self.widgets.hide();
            self.settings.show(Some(self.dock.footprint()));
        }
        if let Some((pin, target, name)) = self.launcher.take_pin_request() {
            if pin {
                if self.dock.pin_app(target, name.clone()) {
                    log::info!("launcher: {name} pinned to the dock");
                }
            } else {
                let file = shell_win::apps::file_of(&target);
                if self.dock.unpin_app(&[Some(target), file].into_iter().flatten().collect::<Vec<_>>()) {
                    log::info!("launcher: {name} unpinned from the dock");
                }
            }
        }
        if self.launcher.is_visible() {
            self.launcher.set_dock_pins(self.cfg.pinned.iter().map(|p| p.path.clone()));
        }
        if let Some(cfg) = self.dock.take_saved_config() {
            self.cfg = cfg;
            self.cfg_mtime = mtime(&config::config_path());
        }
        let fullscreen = self.dock.is_fullscreen();
        self.previews.set_middle_click_close(self.cfg.dock.preview_middle_click_close);
        if let Some(request) = self.dock.take_preview_request() {
            self.previews.show(request);
        }
        if let Some(r) = self.dock.take_stack_request() {
            // A second click on the same icon closes its stack; a change made
            // in the open stack shows at once.
            let refresh = self.stack_refresh;
            if self.stack.source() == Some(&r.source) && !refresh {
                self.stack.hide();
            } else {
                self.previews.hide();
                self.stack.show(r.title, r.source, r.cells, r.by_name, r.more, r.anchor, r.side.into());
            }
        }
        self.stack_refresh = false;
        let mut shelf_acted = false;
        for (source, action, cell) in self.stack.take_actions() {
            if source == crate::stack_panel::Source::Shelf {
                shelf_acted |= self.on_shelf_action(action, cell);
            } else {
                self.stack_refresh = true;
                self.dock.on_stack_action(source, action, cell);
            }
        }
        if shelf_acted {
            self.shelf_changed(true);
        }
        self.feed_island();
        self.dock.set_stack_open(self.stack.is_visible());
        self.dock.set_start_open(self.start.is_visible());
        let hovering = self.previews.key().is_some_and(|k| self.dock.hovered_app() == Some(k));
        self.previews.keep_alive(hovering && !fullscreen);
        self.dock.set_previews_open(self.previews.key().map(String::from));
        let counts = self.island.as_ref().map(|i| i.notification_counts()).unwrap_or(&[]);
        self.dock.set_badges(counts);
        let unread: u32 = counts.iter().map(|c| c.count).sum();
        if let Some(quiet) = self.controls.take_quiet_request() {
            self.lunar_quiet = quiet;
            self.check_quiet();
        }
        self.controls.set_quiet(self.lunar_quiet);
        if let Some(tiles) = self.controls.take_tiles_change() {
            self.cfg.controls.tiles = tiles;
            if let Err(e) = self.cfg.save(&config::config_path()) {
                log::error!("could not save settings: {e}");
            }
            self.cfg_mtime = mtime(&config::config_path());
        }
        self.controls.set_tiles(self.cfg.controls.tiles.clone());
        if self.previews.take_acted() {
            self.dock.refresh_soon();
        }
        if let Some(bar) = self.topbar.as_mut() {
            bar.set_hidden(fullscreen);
            if bar.take_controls_request() {
                self.launcher.hide();
                self.widgets.hide();
                self.controls.toggle();
            }
            let mut open_widgets = bar.take_widgets_request();
            let mut ask_notifications = bar.take_notifications_request();
            // Without widgets the clock shows the notifications instead.
            if open_widgets && !self.cfg.widgets.enabled {
                (open_widgets, ask_notifications) = (false, true);
            }
            bar.set_widgets_button(self.cfg.widgets.enabled);
            bar.set_panel_open(self.widgets.is_open());
            bar.set_covered(
                self.widgets.is_open()
                    || self.controls.is_visible()
                    || self.notices.is_visible()
                    || self.tray_panel.is_visible(),
            );
            bar.set_pomodoro(self.widgets.topbar_label());
            // Weather and agenda change slowly: looked at once a second.
            if self.bar_fed.elapsed() >= std::time::Duration::from_secs(1) {
                self.bar_fed = std::time::Instant::now();
                bar.set_weather(self.widgets.bar_weather());
                bar.set_event(self.widgets.bar_event());
                bar.set_clocks(self.widgets.bar_clocks());
            }
            bar.check_focused();
            bar.check_devices(self.island.is_some());
            if bar.take_brightness_refresh() {
                self.controls.refresh();
            }
            let steps = bar.take_brightness_steps();
            if steps != 0 {
                self.controls.adjust_brightness(steps * 5);
            }
            bar.set_brightness(self.controls.brightness());
            if let (Some(name), Some(island)) = (bar.take_power_picked(), self.island.as_mut()) {
                island.show_power_mode(name);
            }
            bar.set_link(self.controls.link());
            bar.set_network_text(self.controls.network_text());
            bar.set_notifications(unread, self.do_not_disturb);
            if open_widgets {
                self.toggle_widgets();
            }
            if ask_notifications {
                self.request_notifications();
            }
        }
        self.sync_notices();
        if self.notifications_pending {
            if let Some(list) = self.island.as_mut().and_then(|i| i.take_listing()) {
                self.notifications_pending = false;
                // A refresh only redraws a list that still shows.
                if !std::mem::take(&mut self.notices_refresh) || self.notices.is_visible() {
                    self.show_notifications(Some(list));
                }
            }
        }
        if let Some(bar) = self.topbar.as_mut() {
            if let Some((entries, anchor)) = bar.take_tray_panel_request() {
                // A second right click on the arrow closes it.
                if self.tray_panel.is_visible() {
                    self.tray_panel.hide();
                } else {
                    self.tray_panel.show(entries, self.cfg.topbar.tray_drawer, anchor);
                }
            }
            let choices = self.tray_panel.take_choices();
            let drawer = self.tray_panel.take_drawer_change();
            if !choices.is_empty() || drawer.is_some() {
                bar.place_tray_icons(&choices, drawer);
            }
        }
        if let Some(topbar) = self.topbar.as_mut().and_then(|b| b.take_config_change()) {
            // A tray icon moved with the drawer arrow's menu.
            self.cfg.topbar = topbar;
            if let Err(e) = self.cfg.save(&config::config_path()) {
                log::error!("could not save settings: {e}");
            }
            self.reload();
        }
        if let Some(widgets) = self.widgets.take_config_change() {
            // A widget's own settings (its right-click menu).
            self.cfg.widgets = widgets;
            if let Err(e) = self.cfg.save(&config::config_path()) {
                log::error!("could not save settings: {e}");
            }
            self.reload();
        }
        let mut live = self.widgets.dock_live();
        live.clock = Some((
            local_date("d MMM", resolve_lang(&self.cfg)),
            shell_win::sysinfo::time_picture(self.cfg.topbar.time_picture()),
        ));
        self.dock.set_live(live);
        if self.dock.take_widgets_request() {
            self.toggle_widgets();
        }
        self.widgets.set_dock(self.dock.footprint());
        self.widgets.set_media_here(self.cfg.island.media_place.in_widgets());
        let island_width = self.island.as_ref().and_then(|i| i.media_width());
        if let Some(bar) = self.topbar.as_mut() {
            bar.set_island_width(island_width);
        }
        self.join_clock();
        if let Some(island) = self.island.as_mut() {
            if island.media_revision() != self.media_seen {
                self.media_seen = island.media_revision();
                self.widgets.set_media(island.media().cloned());
            }
            for action in self.widgets.take_media_actions() {
                match action {
                    crate::widgets::MediaAction::Command(c) => island.media_command(c),
                    crate::widgets::MediaAction::Source => island.show_media_source(),
                }
            }
        }
        if self.launcher.clip_changes() != self.clips_seen {
            self.clips_seen = self.launcher.clip_changes();
            self.widgets.set_clips(self.launcher.recent_clips(8));
            if let Some(bar) = self.topbar.as_mut() {
                bar.set_clips(self.launcher.recent_clips(10));
            }
        }
        let mut notices = self.widgets.take_notices();
        if let Some(bar) = self.topbar.as_mut() {
            notices.extend(bar.take_notices());
        }
        for notice in notices {
            match self.island.as_mut() {
                Some(island) => island.notify_local(notice),
                None => log::info!("{}: {}", notice.title, notice.body),
            }
        }
        for (title, body) in self.controls.take_notices() {
            match self.island.as_mut() {
                Some(island) => island.notify_local(shell_win::notifications::Toast {
                    id: u32::MAX - 1,
                    app_name: "Bluetooth".into(),
                    app_id: String::new(),
                    title,
                    body,
                    icon: None,
                    reveal: None,
                    created: 0,
                }),
                None => log::info!("bluetooth: {title}: {body}"),
            }
        }
        if let Some(text) = self.island.as_mut().and_then(|i| i.take_pair_request()) {
            self.pair_from(text);
        }
        if let Some(island) = self.island.as_mut() {
            island.set_hidden(fullscreen);
        }
        if let Some(radial) = self.radial.as_mut() {
            let retracted = radial.take_retracted();
            if let (false, Some(island)) = (retracted.is_empty(), self.island.as_mut()) {
                island.retract_local(retracted);
            }
            for notice in radial.take_notices() {
                match self.island.as_mut() {
                    Some(island) => island.notify_local(notice),
                    None => log::info!("{}: {}", notice.title, notice.body),
                }
            }
        }
    }

    /// Opens the Lunar Start menu over the dock's Windows button, or
    /// closes it.
    fn toggle_start(&mut self) {
        if !self.start.is_visible() {
            self.launcher.hide();
            self.controls.hide();
            self.widgets.hide();
        }
        let plate = self.dock.footprint();
        self.start.set_centered(self.cfg.dock.layout == config::DockLayoutStyle::Lunar);
        self.start.toggle(Some(plate), self.dock.start_anchor());
    }

    /// Searches, pins and settings asked for by the Start menu.
    fn start_requests(&mut self) {
        use crate::start::Request;
        let mut save = false;
        for request in self.start.take_requests() {
            match request {
                Request::Search(text) => self.launcher.show_query(&text),
                Request::SaveCollections(cols) => {
                    self.cfg.start.collections = cols;
                    save = true;
                }
                Request::SetAvatar(path) => {
                    self.cfg.start.avatar = path;
                    save = true;
                }
                Request::PinToDock { path, name } => {
                    if !self.cfg.pinned.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) {
                        self.cfg.pinned.push(config::PinnedApp { path, args: None, name: Some(name) });
                        save = true;
                    }
                }
                Request::Settings => {
                    self.launcher.hide();
                    self.controls.hide();
                    self.widgets.hide();
                    self.settings.show(Some(self.dock.footprint()));
                }
            }
        }
        if save {
            if let Err(e) = self.cfg.save(&config::config_path()) {
                log::error!("could not save settings: {e}");
            }
            self.reload();
        }
    }

    /// The bell: asks the island's listener for every notification.
    fn request_notifications(&mut self) {
        if self.notices.is_visible() {
            self.notices.hide();
            return;
        }
        self.launcher.hide();
        self.widgets.hide();
        self.controls.hide();
        self.notices_refresh = false;
        if self.island.as_ref().is_some_and(|i| i.request_list()) {
            self.notifications_pending = true;
        } else {
            self.show_notifications(None);
        }
    }

    /// Lunar's own notification center, under the bell: Windows 10 does
    /// not open its Action Center while its taskbar is hidden. `None` when
    /// Lunar cannot read notifications.
    fn show_notifications(&mut self, list: Option<Vec<shell_win::notifications::Toast>>) {
        self.notices.set_quiet(self.lunar_quiet);
        self.notices.show(list);
        self.notice_counts = self.current_counts();
    }

    fn current_counts(&self) -> Vec<(String, u32)> {
        self.island
            .as_ref()
            .map(|i| i.notification_counts().iter().map(|c| (c.app_id.clone(), c.count)).collect())
            .unwrap_or_default()
    }

    /// Carries out what the notification center asked for, and keeps its
    /// list in step with Windows while it shows.
    fn sync_notices(&mut self) {
        for action in self.notices.take_actions() {
            match action {
                crate::notices::Action::Open(toast) => {
                    if let Some(island) = &self.island {
                        island.open_notification(&toast);
                    }
                }
                crate::notices::Action::Dismiss(id) => {
                    if let Some(island) = &self.island {
                        island.dismiss_notification(id);
                    }
                }
                crate::notices::Action::ClearAll => {
                    if let Some(island) = &self.island {
                        island.clear_notifications();
                    }
                }
                crate::notices::Action::Pair(text) => self.pair_from(text),
                crate::notices::Action::Quiet(on) => {
                    self.lunar_quiet = on;
                    self.check_quiet();
                    self.controls.set_quiet(on);
                }
            }
        }
        if !self.notices.is_visible() {
            self.notice_counts.clear();
            return;
        }
        self.notices.set_quiet(self.lunar_quiet);
        let counts = self.current_counts();
        if counts != self.notice_counts {
            self.notice_counts = counts;
            if self.island.as_ref().is_some_and(|i| i.request_list()) {
                self.notifications_pending = true;
                self.notices_refresh = true;
            }
        }
    }

    /// Carries out what the user did in the shelf panel. True when the
    /// shelf changed.
    fn on_shelf_action(&mut self, action: crate::stack_panel::Action, cell: Option<crate::stack_panel::Cell>) -> bool {
        use crate::stack_panel::Action;
        match action {
            Action::Open(_) => {
                if let Some(c) = cell {
                    shell_win::launch::open(&c.path, None);
                }
                false
            }
            Action::Reveal(_) => {
                if let Some(c) = cell {
                    shell_win::launch::show_in_folder(&c.path);
                }
                false
            }
            Action::Copy(_) => {
                if let Some(c) = cell {
                    let files = shell_win::clipboard::Captured::Files(vec![c.path]);
                    shell_win::clipboard::write(self.stack.hwnd(), &files);
                }
                false
            }
            Action::CopyAll => {
                let files = shell_win::clipboard::Captured::Files(self.shelf.files().to_vec());
                shell_win::clipboard::write(self.stack.hwnd(), &files);
                log::info!("shelf: {} files copied", self.shelf.len());
                false
            }
            Action::Remove(n) => {
                self.shelf.remove(n);
                log::info!("shelf: a file taken off, {} left", self.shelf.len());
                true
            }
            Action::Clear => {
                self.shelf.clear();
                log::info!("shelf: cleared");
                true
            }
            _ => false,
        }
    }

    /// Saves the shelf, updates the island's count and, with `refresh`,
    /// redraws an open shelf panel (or closes it once empty).
    fn shelf_changed(&mut self, refresh: bool) {
        save_shelf(&self.shelf);
        if let Some(island) = self.island.as_mut() {
            island.set_shelf_count(self.shelf.len());
        }
        if refresh && self.stack.source() == Some(&crate::stack_panel::Source::Shelf) {
            if self.shelf.is_empty() {
                self.stack.hide();
            } else {
                self.show_shelf();
            }
        }
    }

    /// Pairs the Bluetooth device a notification offers, under the island.
    fn pair_from(&mut self, text: String) {
        let work = shell_win::monitors::chosen().work;
        let (x, y) = self.island.as_ref().map_or(((work.left + work.right) / 2, work.top), |i| i.shelf_anchor());
        self.launcher.hide();
        self.start.hide();
        self.widgets.hide();
        self.controls.hide();
        self.notices.hide();
        let place = crate::pairing::Place {
            at: windows::Win32::Foundation::POINT { x, y },
            side: crate::menu::Side::Below,
            work,
        };
        self.controls.pair(place, Some(text));
    }

    /// Opens the shelf panel under the island.
    fn show_shelf(&mut self) {
        let Some(anchor) = self.island.as_ref().map(|i| i.shelf_anchor()) else {
            return;
        };
        let cells = self
            .shelf
            .files()
            .iter()
            .map(|p| crate::stack_panel::Cell {
                name: Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone()),
                path: p.clone(),
                args: None,
            })
            .collect();
        let title = match resolve_lang(&self.cfg) {
            Lang::PtBr => "Prateleira",
            _ => "Shelf",
        };
        self.previews.hide();
        self.stack.show(
            title.into(),
            crate::stack_panel::Source::Shelf,
            cells,
            false,
            0,
            anchor,
            crate::stack_panel::Side::Below,
        );
    }

    /// The island goes around a clock in the middle of the bar: the bar says
    /// where the clock is and hosts the island's pill under it.
    fn join_clock(&mut self) {
        let clock = self.topbar.as_ref().and_then(|b| b.clock_spot());
        let events = self.topbar.as_mut().map(|b| b.take_wing_events()).unwrap_or_default();
        if let Some(island) = self.island.as_mut() {
            island.set_clock(clock);
            for event in events {
                island.on_wing(event);
            }
        }
        if let Some(bar) = self.topbar.as_mut() {
            match self.island.as_ref().map(|i| i.pill()) {
                Some((pill, span)) => bar.set_pill(Some(pill), span),
                None => bar.set_pill(None, None),
            }
        }
    }

    /// The island's activities: files dropped on the bar, the stopwatch
    /// and bar commands, the shelf and the next reminder.
    fn feed_island(&mut self) {
        let mut dropped = Vec::new();
        let mut command = None;
        let mut raised = false;
        if let Some(bar) = self.topbar.as_mut() {
            dropped = bar.take_dropped();
            command = bar.take_command();
            raised = bar.take_raised();
        }
        if let (true, Some(island)) = (raised, self.island.as_ref()) {
            island.raise();
        }
        if !dropped.is_empty() {
            let added = self.shelf.add(dropped);
            log::info!("shelf: {added} files added, {} on the shelf", self.shelf.len());
            self.shelf_changed(true);
        }
        let mut open_shelf = false;
        let mut open_widgets = false;
        if let Some(island) = self.island.as_mut() {
            use crate::topbar::BarCommand;
            match command {
                Some(BarCommand::StartStopwatch) => island.start_stopwatch(),
                Some(BarCommand::StopStopwatch) => island.reset_stopwatch(),
                Some(BarCommand::OpenShelf) => open_shelf = true,
                Some(BarCommand::NewReminder) => open_widgets = true,
                None => {}
            }
            open_shelf |= island.take_shelf_request();
            open_widgets |= island.take_widgets_request();
            island.set_shelf_count(self.shelf.len());
            if self.reminder_fed.elapsed() >= std::time::Duration::from_secs(1) {
                self.reminder_fed = std::time::Instant::now();
                island.set_reminder(self.widgets.island_reminder());
            }
            let on = island.stopwatch_on();
            if let Some(bar) = self.topbar.as_mut() {
                bar.set_stopwatch_on(on);
            }
        }
        if open_shelf {
            if self.stack.source() == Some(&crate::stack_panel::Source::Shelf) {
                self.stack.hide();
            } else if !self.shelf.is_empty() {
                self.show_shelf();
            }
        }
        if open_widgets && self.cfg.widgets.enabled {
            self.launcher.hide();
            self.start.hide();
            self.controls.hide();
            self.widgets.open_reminders();
        }
    }

    fn toggle_widgets(&mut self) {
        if !self.cfg.widgets.enabled {
            return;
        }
        if !self.widgets.is_visible() {
            self.launcher.hide();
            self.start.hide();
            self.controls.hide();
        }
        self.widgets.toggle();
    }

    /// One second of the `--smoke` self-test.
    fn smoke_tick(&mut self) {
        use crate::smoke::Step;
        let Some(step) = self.smoke.as_mut().map(|s| s.next()) else { return };
        if step != Step::Nothing {
            log::info!("smoke step: {step:?}");
        }
        match step {
            Step::ShowLauncher => self.launcher.show(),
            Step::HideLauncher => self.launcher.hide(),
            Step::ShowSettings => self.settings.show(Some(self.dock.footprint())),
            Step::HideSettings => self.settings.hide(),
            Step::ShowControls => {
                // The runner's screen has no brightness to show.
                self.controls.pretend_brightness(45);
                self.controls.show();
            }
            Step::HideControls => self.controls.hide(),
            Step::ShowWidgets => self.widgets.show(),
            Step::SetUpWidgets => self.widgets.answer_first_run(),
            Step::HideWidgets => self.widgets.hide(),
            Step::ShowStart => self.toggle_start(),
            Step::StartAllApps => self.start.show_all_apps(),
            Step::HideStart => self.start.hide(),
            Step::Diagnostics => {
                crate::diagnostics::write_report_to(&config::log_dir());
            }
            step @ (Step::Notify | Step::NotifyApp) => {
                if let Some(island) = self.island.as_mut() {
                    let toast = shell_win::notifications::Toast {
                        id: u32::MAX,
                        app_name: "Lunar".into(),
                        app_id: String::new(),
                        title: "Lunar".into(),
                        body: "Smoke test notice".into(),
                        icon: None,
                        reveal: None,
                        created: 0,
                    };
                    if matches!(step, Step::Notify) {
                        island.notify_local(toast);
                    } else {
                        island.notify_app(toast);
                    }
                }
            }
            Step::NotifyPairing => {
                if let Some(island) = self.island.as_mut() {
                    island.notify_local(shell_win::notifications::Toast {
                        id: u32::MAX - 2,
                        app_name: "Bluetooth".into(),
                        app_id: "Windows.SystemToast.BthQuickPair".into(),
                        title: "New Bluetooth device".into(),
                        body: "Smoke test headphones".into(),
                        icon: None,
                        reveal: None,
                        created: 0,
                    });
                }
            }
            // Closes by itself during a smoke run.
            Step::ShowPairing => self.pair_from("Smoke test headphones".into()),
            Step::ShowSwitcher => self.switcher.show_for_test(),
            Step::HideSwitcher => self.switcher.close(),
            Step::PlugIn | Step::BatteryLow => self.check_battery(),
            // Closes by itself during a smoke run.
            Step::ShowPower => {
                if let Some(bar) = self.topbar.as_mut() {
                    bar.power_menu();
                }
            }
            Step::PowerPicked => {
                let name = lunar_core::power_mode::Mode::Saver.label(resolve_lang(&self.cfg));
                if let Some(island) = self.island.as_mut() {
                    island.show_power_mode(name.into());
                }
            }
            Step::MusicNames | Step::MusicPaused | Step::MusicLive => {
                if let Some(island) = self.island.as_mut() {
                    island.smoke_media(Some(crate::smoke::Smoke::song(step)));
                }
            }
            Step::MusicVolume => {
                if let Some(island) = self.island.as_mut() {
                    island.smoke_volume(64);
                }
            }
            Step::MusicCard | Step::MusicNotice => {
                if let Some(island) = self.island.as_mut() {
                    island.smoke_card(step == Step::MusicCard);
                    if step == Step::MusicNotice {
                        island.notify_local(shell_win::notifications::Toast {
                            id: u32::MAX - 3,
                            app_name: "Lunar".into(),
                            app_id: String::new(),
                            title: "Lunar".into(),
                            body: "Notice while music plays".into(),
                            icon: None,
                            reveal: None,
                            created: 0,
                        });
                    }
                }
            }
            Step::MusicStop | Step::StopwatchOn | Step::StopwatchOff => {
                if let Some(island) = self.island.as_mut() {
                    match step {
                        Step::MusicStop => island.smoke_media(None),
                        Step::StopwatchOn => island.start_stopwatch(),
                        _ => island.reset_stopwatch(),
                    }
                }
            }
            Step::Finish => {
                if let Some(smoke) = &self.smoke {
                    smoke.report();
                }
                unsafe {
                    let _ = KillTimer(Some(self.dock.hwnd()), crate::smoke::TIMER_SMOKE);
                }
                request_exit(self.dock.hwnd(), 0, "smoke run finished");
            }
            Step::Nothing | Step::MusicPlaying | Step::StartIdle => {}
        }
    }

    /// Follows Do Not Disturb and full-screen games (every watch tick, 2 s).
    /// Hands the battery's state to the bar and the island: on Windows'
    /// power messages, and every watch tick for the percentage.
    fn check_battery(&mut self) {
        // The CI runners have no battery: the self-test plays one.
        let battery = match &self.smoke {
            Some(smoke) => Some(smoke.battery()),
            None => shell_win::power::battery(),
        };
        if let Some(bar) = self.topbar.as_mut() {
            bar.set_battery(battery);
        }
        if let Some(island) = self.island.as_mut() {
            island.set_battery(battery);
            island.sync_flyout();
        }
    }

    /// Hands memory back once every panel has closed, and logs this
    /// process's memory use every few minutes, so growth shows in the log.
    fn check_memory(&mut self) {
        let open = self.notices.is_visible()
            || self.tray_panel.is_visible()
            || self.stack.is_visible()
            || self.settings.is_visible()
            || self.widgets.is_visible();
        if self.panels_open && !open {
            unsafe {
                SetTimer(Some(self.dock.hwnd()), TIMER_TRIM, TRIM_AFTER_MS, None);
            }
        }
        self.panels_open = open;
        self.memory_ticks += 1;
        if self.memory_ticks >= MEMORY_LOG_TICKS {
            self.memory_ticks = 0;
            let u = shell_win::sysinfo::process_usage();
            log::info!(
                "memory: private {:.1} MB, working set {:.1} MB",
                u.private as f64 / 1_048_576.0,
                u.working_set as f64 / 1_048_576.0
            );
            // Text images redrawn every few seconds (clock, stats) leave
            // freed surfaces behind: hand them back now and then.
            self.comp.graphics.trim();
            shell_win::sysinfo::compact_heap();
        }
    }

    fn check_quiet(&mut self) {
        let q = shell_win::focus::read();
        self.do_not_disturb = q.do_not_disturb || q.presentation || self.lunar_quiet;
        let hold = self.lunar_quiet || (self.cfg.shell.respect_do_not_disturb && q.hold_notifications());
        if let Some(island) = self.island.as_mut() {
            island.set_quiet(hold);
        }
        let background = self.cfg.shell.game_mode && q.game;
        if background != self.background {
            self.background = background;
            log::info!("game mode {}", if background { "on: yielding the CPU" } else { "off" });
            shell_win::focus::set_background_mode(background);
        }
        if q != self.quiet {
            log::debug!("quiet state: {q:?}");
            self.quiet = q;
        }
    }

    fn check_config_file(&mut self) {
        if mtime(&config::config_path()) != self.cfg_mtime {
            self.reload();
        }
    }

    fn reload(&mut self) {
        let path = config::config_path();
        self.cfg_mtime = mtime(&path);
        let cfg = match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| Config::from_toml(&t).map_err(|e| e.to_string()))
        {
            Ok(c) => c,
            Err(e) => {
                log::error!("settings not reloaded: {e}");
                return;
            }
        };
        log::info!("settings reloaded");
        let mut cfg = cfg;
        sync_startup(&mut cfg, Some(self.cfg.shell.start_with_windows));
        let lang = resolve_lang(&cfg);
        let moved = cfg.shell.display != self.cfg.shell.display;
        shell_win::monitors::set_choice(cfg.shell.display);
        crate::theme::apply(&cfg.theme);
        self.dock.apply_config(cfg.clone(), lang);
        match (cfg.topbar.enabled, self.topbar.as_mut()) {
            (true, Some(bar)) => bar.apply_config(cfg.topbar.clone()),
            (true, None) => self.topbar = create_topbar(&self.comp, &cfg),
            (false, Some(_)) => self.close_topbar(),
            (false, None) => {}
        }
        if let Some(bar) = self.topbar.as_mut() {
            bar.set_lang(lang);
        }
        match (cfg.island.enabled, self.island.as_mut()) {
            (true, Some(island)) => {
                island.set_lang(lang);
                island.apply_config(cfg.island.clone(), bar_height(&cfg));
            }
            (true, None) => self.island = create_island(&self.comp, &cfg),
            (false, Some(_)) => self.close_island(),
            (false, None) => {}
        }
        // The wallpaper process follows the settings by itself; start it
        // again when it is turned on (or ended).
        let running = self.wallpaper.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if !cfg.wallpaper.enabled {
            self.wallpaper = None;
        } else if !running {
            self.wallpaper = start_wallpaper();
        }
        self.snap.set_enabled(cfg.shell.snap);
        watch_desktop_clicks(cfg.shell.desktop_menu);
        self.launcher.apply_config(cfg.launcher.clone(), cfg.clipboard.clone(), lang);
        self.start.apply_config(cfg.start.clone(), lang);
        self.controls.set_lang(lang);
        self.notices.set_lang(lang);
        self.tray_panel.set_lang(lang);
        self.stack.set_lang(lang);
        if let Some(radial) = self.radial.as_mut() {
            radial.apply_config(cfg.converter.clone(), lang);
        }
        if !cfg.widgets.enabled {
            self.widgets.hide();
        }
        self.widgets.apply_config(cfg.widgets.clone(), lang);
        self.settings.set_config(cfg.clone(), lang);
        crate::screens::follow(&cfg, Some(&self.cfg));
        self.cfg = cfg;
        if moved {
            self.on_display_change();
        }
        unsafe {
            SetTimer(Some(self.dock.hwnd()), TIMER_TRIM, TRIM_AFTER_MS, None);
        }
    }

    /// Lays every surface out again, on the monitor now chosen.
    fn on_display_change(&mut self) {
        self.dock.on_display_change();
        if let Some(bar) = self.topbar.as_mut() {
            bar.on_display_change();
        }
        if let Some(island) = self.island.as_mut() {
            island.on_display_change();
        }
        self.controls.on_display_change();
        self.widgets.on_display_change();
        self.notices.on_display_change();
        self.launcher.hide();
        self.start.hide();
        self.previews.hide();
    }

    fn close_topbar(&mut self) {
        if let Some(mut bar) = self.topbar.take() {
            bar.shutdown();
            unsafe {
                let _ = DestroyWindow(bar.hwnd());
            }
        }
    }

    fn close_island(&mut self) {
        if let Some(mut island) = self.island.take() {
            island.shutdown();
            unsafe {
                let _ = DestroyWindow(island.hwnd());
            }
        }
    }

    fn shutdown(mut self) {
        if let Some(mut radial) = self.radial.take() {
            radial.shutdown();
            unsafe {
                let _ = DestroyWindow(radial.hwnd());
            }
        }
        self.previews.hide();
        unsafe {
            let _ = DestroyWindow(self.previews.hwnd());
        }
        self.switcher.close();
        unsafe {
            let _ = DestroyWindow(self.switcher.hwnd());
        }
        watch_desktop_clicks(false);
        self.snap.shutdown();
        unsafe {
            let _ = DestroyWindow(self.snap.hwnd());
        }
        self.widgets.shutdown();
        unsafe {
            let _ = DestroyWindow(self.widgets.hwnd());
        }
        self.launcher.hide();
        self.launcher.shutdown();
        self.controls.shutdown();
        unsafe {
            let _ = DestroyWindow(self.controls.hwnd());
        }
        self.close_island();
        self.close_topbar();
        self.settings.hide();
        unsafe {
            let _ = DestroyWindow(self.settings.hwnd());
        }
        self.start.hide();
        unsafe {
            let _ = DestroyWindow(self.launcher.hwnd());
            let _ = DestroyWindow(self.start.hwnd());
        }
        self.dock.shutdown();
    }
}

/// Takes right clicks on the desktop, or leaves them to Windows.
fn watch_desktop_clicks(on: bool) {
    if on {
        shell_win::desktop_click::start(HWND(DOCK_HWND.with(|h| h.get()) as *mut _), WM_DESKTOP_MENU);
    } else {
        shell_win::desktop_click::stop();
    }
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => {
            // Only the launcher takes focus; the dock and bar never steal it.
            let raw = hwnd.0 as isize;
            let launcher = LAUNCHER_HWND.with(|h| h.get()) == raw
                || START_HWND.with(|h| h.get()) == raw
                || CONTROLS_HWND.with(|h| h.get()) == raw
                || WIDGETS_HWND.with(|h| h.get()) == raw
                || SETTINGS_HWND.with(|h| h.get()) == raw;
            return LRESULT(if launcher { MA_ACTIVATE } else { MA_NOACTIVATE } as isize);
        }
        WM_CLOSE if DOCK_HWND.with(|h| h.get()) == hwnd.0 as isize => {
            if wparam.0 == lunar_core::TOGGLE_CLOSE_TAG {
                log::info!("Win+Esc: turning Lunar off and giving the Windows taskbar back");
            } else if !EXIT_REQUESTED.with(|r| r.get()) {
                log::warn!("the dock window was closed from outside Lunar (another program sent WM_CLOSE); quitting");
            }
        }
        WM_QUERYENDSESSION if DOCK_HWND.with(|h| h.get()) == hwnd.0 as isize => {
            log::info!("Windows is signing out or shutting down (flags {:#x})", lparam.0);
        }
        WM_ENDSESSION if DOCK_HWND.with(|h| h.get()) == hwnd.0 as isize && wparam.0 != 0 => {
            // ENDSESSION_CLOSEAPP: an installer asked running apps to close;
            // the session goes on, so the supervisor starts Lunar again.
            let installer = lparam.0 as u32 & ENDSESSION_CLOSEAPP != 0;
            if installer {
                log::info!("an installer asked Lunar to close; restoring the native taskbar until it starts again");
            } else {
                log::info!("session ending; restoring the native taskbar");
            }
            if let Some(app) = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take())) {
                app.shutdown();
            }
            if installer {
                std::process::exit(lunar_core::RESTART_EXIT_CODE);
            }
            return LRESULT(0);
        }
        WM_DESTROY if DOCK_HWND.with(|h| h.get()) == hwnd.0 as isize => {
            log::info!("dock window destroyed; shutting down");
            // When the app is busy (the close came from inside one of its
            // handlers), it is shut down after the message loop instead.
            if let Some(app) = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take())) {
                app.shutdown();
            }
            unsafe { PostQuitMessage(EXIT_CODE.with(|c| c.get())) };
            return LRESULT(0);
        }
        // Noted even while a menu is open, which closes: a menu keeps the
        // keyboard.
        WM_WTSSESSION_CHANGE => {
            shell_win::session::note(wparam.0);
            if shell_win::session::locked() {
                unsafe {
                    let _ = EndMenu();
                    if let Ok(menu) = FindWindowW(w!("LunarShell.Menu"), None) {
                        let _ = PostMessageW(Some(menu), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
        // Noted even while a menu is open; the top bar looks at it later.
        WM_DEVICECHANGE => shell_win::eject::note_change(),
        _ => {}
    }
    // While the app is busy in a modal loop (a menu opened from the dock)
    // messages land here undelivered; the frame clock re-sends a lost tick.
    match with_app(|app| app.dispatch(hwnd, msg, wparam, lparam)) {
        Some(Some(result)) => return result,
        // The click closed a menu that is still going away: ask again.
        None if msg == WM_DESKTOP_MENU && wparam.0 < MENU_RETRIES => {
            let (target, tries) = (hwnd.0 as isize, wparam.0 + 1);
            std::thread::spawn(move || unsafe {
                std::thread::sleep(std::time::Duration::from_millis(30));
                let _ = PostMessageW(Some(HWND(target as *mut _)), WM_DESKTOP_MENU, WPARAM(tries), lparam);
            });
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn register_class(name: PCWSTR) -> Result<()> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: name,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    Ok(())
}

/// Creates every surface and runs the shell until it quits. Returns the exit code.
pub fn run() -> Result<i32> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single instance per user session.
    let _mutex = unsafe { CreateMutexW(None, true, w!("Local\\LunarShell.UI"))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        log::info!("Lunar UI already running; exiting");
        return Ok(0);
    }

    log::info!("running on {}", shell_win::sysinfo::os_description());
    let cfg_path = config::config_path();
    let mut cfg = Config::load_or_create(&cfg_path).unwrap_or_else(|e| {
        log::error!("{e}; using defaults");
        Config::default()
    });
    sync_startup(&mut cfg, None);
    let lang = resolve_lang(&cfg);
    shell_win::monitors::set_choice(cfg.shell.display);
    crate::theme::apply(&cfg.theme);

    for class in [
        CLASS_DOCK,
        CLASS_TOPBAR,
        CLASS_ISLAND,
        CLASS_LAUNCHER,
        CLASS_START,
        CLASS_CONTROLS,
        CLASS_RADIAL,
        CLASS_WIDGETS,
        CLASS_PREVIEWS,
        CLASS_NOTICES,
        CLASS_TRAY_PANEL,
        CLASS_STACK,
        CLASS_SWITCHER,
        CLASS_SNAP,
        CLASS_SETTINGS,
    ] {
        register_class(class)?;
    }
    let software = cfg.shell.renderer == config::Renderer::Software;
    log::info!("renderer: {}", if software { "software (WARP)" } else { "gpu" });
    let comp = Rc::new(Composition::with_renderer(software)?);

    let dock_hwnd = create_window(CLASS_DOCK, w!("Lunar Dock"), surface_style())?;
    DOCK_HWND.with(|h| h.set(dock_hwnd.0 as isize));
    let dock = Dock::new(dock_hwnd, comp.clone(), cfg.clone(), lang)?;

    let launcher_ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0);
    let launcher_hwnd = create_window(CLASS_LAUNCHER, w!("Lunar Launcher"), launcher_ex)?;
    LAUNCHER_HWND.with(|h| h.set(launcher_hwnd.0 as isize));
    let launcher = Launcher::new(launcher_hwnd, comp.clone(), cfg.launcher.clone(), cfg.clipboard.clone(), lang)?;

    let start_hwnd = create_window(CLASS_START, w!("Lunar Start"), launcher_ex)?;
    START_HWND.with(|h| h.set(start_hwnd.0 as isize));
    let start = StartMenu::new(start_hwnd, comp.clone(), cfg.start.clone(), lang)?;

    let controls_hwnd = create_window(CLASS_CONTROLS, w!("Lunar Control Center"), launcher_ex)?;
    CONTROLS_HWND.with(|h| h.set(controls_hwnd.0 as isize));
    let controls = ControlCenter::new(controls_hwnd, comp.clone(), lang)?;

    let topbar = if cfg.topbar.enabled { create_topbar(&comp, &cfg) } else { None };
    // Created after the top bar so it sits above it.
    let island = if cfg.island.enabled { create_island(&comp, &cfg) } else { None };

    let widgets_hwnd = create_window(CLASS_WIDGETS, w!("Lunar Widgets"), launcher_ex)?;
    WIDGETS_HWND.with(|h| h.set(widgets_hwnd.0 as isize));
    let widgets = Widgets::new(widgets_hwnd, comp.clone(), cfg.widgets.clone(), lang)?;

    let notices_hwnd = create_window(CLASS_NOTICES, w!("Lunar Notifications"), launcher_ex)?;
    let notices = NoticePanel::new(notices_hwnd, comp.clone(), lang)?;
    let tray_panel_hwnd = create_window(CLASS_TRAY_PANEL, w!("Lunar Tray Icons"), launcher_ex)?;
    let tray_panel = crate::tray_panel::TrayPanel::new(tray_panel_hwnd, comp.clone(), lang)?;
    let stack_hwnd = create_window(CLASS_STACK, w!("Lunar Stack"), launcher_ex)?;
    let stack = crate::stack_panel::StackPanel::new(stack_hwnd, comp.clone(), lang)?;

    let radial = create_radial(&comp, &cfg, lang);
    let wallpaper = if cfg.wallpaper.enabled { start_wallpaper() } else { None };

    let settings_ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_APPWINDOW.0);
    let settings_hwnd = create_window(CLASS_SETTINGS, w!("Lunar Settings"), settings_ex)?;
    // A minimize box (never drawn: the window has no caption) lets Show
    // desktop (Win + D) minimize the settings like any other window.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, GWL_STYLE, WS_MINIMIZEBOX, WS_SYSMENU,
        };
        let style = GetWindowLongPtrW(settings_hwnd, GWL_STYLE);
        SetWindowLongPtrW(settings_hwnd, GWL_STYLE, style | (WS_MINIMIZEBOX.0 | WS_SYSMENU.0) as isize);
    }
    SETTINGS_HWND.with(|h| h.set(settings_hwnd.0 as isize));
    let settings = SettingsWindow::new(settings_hwnd, comp.clone(), cfg.clone(), lang)?;

    let previews_hwnd = create_window(CLASS_PREVIEWS, w!("Lunar Window Previews"), surface_style())?;
    let previews = Previews::new(previews_hwnd, comp.clone())?;
    let switcher_hwnd = create_window(CLASS_SWITCHER, w!("Lunar Window Switcher"), surface_style())?;
    let switcher = Switcher::new(switcher_hwnd, comp.clone())?;
    // Not topmost: it shows right behind the window being dragged.
    let snap_ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0);
    let snap_hwnd = create_window(CLASS_SNAP, w!("Lunar Snap Preview"), snap_ex)?;
    let snap = Snap::new(snap_hwnd, &comp, cfg.shell.snap)?;
    // Inside a menu the app is busy and would miss the key.
    shell_win::keyboard::set_ready(|| APP.with(|a| a.try_borrow_mut().is_ok()));

    watch_desktop_clicks(cfg.shell.desktop_menu);

    let app = App {
        comp,
        cfg_mtime: mtime(&cfg_path),
        cfg,
        dock,
        topbar,
        island,
        wallpaper,
        settings,
        launcher,
        start,
        controls,
        radial,
        widgets,
        previews,
        switcher,
        snap,
        notices,
        tray_panel,
        stack,
        stack_refresh: false,
        shelf: load_shelf(),
        reminder_fed: std::time::Instant::now(),
        notice_counts: Vec::new(),
        quiet: shell_win::focus::Quiet::default(),
        background: false,
        do_not_disturb: false,
        clips_seen: u64::MAX,
        media_seen: u64::MAX,
        lunar_quiet: false,
        notifications_pending: false,
        notices_refresh: false,
        bar_fed: std::time::Instant::now() - std::time::Duration::from_secs(5),
        panels_open: false,
        memory_ticks: 0,
        backdrop_renewals: 0,
        relaunch_logon: None,
        smoke: crate::smoke::Smoke::from_args(),
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    with_app(|app| {
        app.dock.show();
        crate::screens::follow(&app.cfg, None);
        app.check_battery();
        // SAFETY: plain call, no arguments.
        let uptime = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let signed_in = shell_win::session::signed_in();
        // Windows can keep running under a sign-out or a shutdown with Fast
        // Startup: the time since sign-in tells, not the time since start.
        let age = signed_in.map_or(uptime, |(_, age)| age);
        if age < SIGN_IN_WINDOW_MS && app.smoke.is_none() {
            let first = signed_in.filter(|(logon, _)| !relaunched_for(*logon));
            app.relaunch_logon = first.map(|(logon, _)| logon);
            let ms = match first {
                Some(_) => RELAUNCH_AFTER_SIGN_IN_MS.saturating_sub(age).max(1000) as u32,
                None => BACKDROP_RENEW_MS[0],
            };
            log::info!(
                "sign-in {} s ago: {}",
                age / 1000,
                if first.is_some() { "starting again once Windows has settled" } else { "renewing the glass" }
            );
            unsafe {
                SetTimer(Some(app.dock.hwnd()), TIMER_BACKDROP, ms, None);
            }
        }
        if app.smoke.is_some() {
            log::info!("smoke run started");
            unsafe {
                SetTimer(Some(app.dock.hwnd()), crate::smoke::TIMER_SMOKE, 1000, None);
            }
        }
    });

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Hooks, the tray host, the AppBar and the hidden taskbar must be put
    // back before the process ends, or Windows may fault while unloading.
    if let Some(app) = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take())) {
        log::info!("shutting down after the message loop");
        app.shutdown();
    }
    Ok(EXIT_CODE.with(|c| c.get()))
}

fn shelf_path() -> std::path::PathBuf {
    config::config_path().with_file_name("shelf.txt")
}

/// The shelf as it was left, without files that have gone since.
fn load_shelf() -> lunar_core::shelf::Shelf {
    let text = std::fs::read_to_string(shelf_path()).unwrap_or_default();
    let mut shelf = lunar_core::shelf::Shelf::parse(&text);
    if shelf.prune(|p| Path::new(p).exists()) {
        save_shelf(&shelf);
    }
    if !shelf.is_empty() {
        log::info!("shelf: {} files kept from the last session", shelf.len());
    }
    shelf
}

fn save_shelf(shelf: &lunar_core::shelf::Shelf) {
    if let Err(e) = std::fs::write(shelf_path(), shelf.to_text()) {
        log::error!("could not save the shelf: {e}");
    }
}
