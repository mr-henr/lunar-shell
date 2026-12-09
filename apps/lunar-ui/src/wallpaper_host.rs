//! The live wallpaper's own process: `lunar-ui --wallpaper <pid>`.
//!
//! Video decoding loads Media Foundation and keeps decoded frames around,
//! which is most of what a live wallpaper costs in memory. Running it in a
//! separate process keeps that out of the shell, shows its cost on its own
//! line in the Task Manager, and gives every byte back when the wallpaper
//! is turned off: the process simply ends.
//!
//! The process follows `config.toml` by itself (every 2 s) and ends when
//! the wallpaper is turned off or the Lunar process that started it is
//! gone, repainting the normal Windows wallpaper on the way out.

use crate::wallpaper::Wallpaper;
use lunar_core::config::{self, Config, WallpaperStyle};
use std::cell::RefCell;
use std::path::Path;
use std::time::SystemTime;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostQuitMessage, RegisterClassW,
    SetTimer, TranslateMessage, MSG, WINDOW_EX_STYLE, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// Command-line switch that starts this process.
pub const ARG: &str = "--wallpaper";
const CLASS: PCWSTR = w!("LunarShell.Wallpaper");
const TIMER_WATCH: usize = 10;
const WATCH_MS: u32 = 2000;

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

struct Host {
    hwnd: HWND,
    wallpaper: Wallpaper,
    /// The Lunar process that started this one.
    parent: HANDLE,
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    monitor: RECT,
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read_config() -> Option<Config> {
    let text = std::fs::read_to_string(config::config_path()).ok()?;
    Config::from_toml(&text).map_err(|e| log::warn!("wallpaper: settings not read: {e}")).ok()
}

/// Runs the wallpaper until it is turned off or Lunar is gone. `args` are
/// the arguments after [`ARG`]: the parent's process id.
pub fn run(args: &[String]) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // One wallpaper per session. A wallpaper process of a Lunar that just
    // quit (or crashed and is being restarted) ends within a few seconds,
    // so wait for it rather than giving up.
    let Ok(mutex) = (unsafe { CreateMutexW(None, false, w!("Local\\LunarShell.Wallpaper")) }) else { return 1 };
    let owned = unsafe { WaitForSingleObject(mutex, 6000) };
    if owned != WAIT_OBJECT_0 && owned != WAIT_ABANDONED {
        log::info!("wallpaper already running; exiting");
        return 0;
    }
    let Some(pid) = args.first().and_then(|p| p.parse::<u32>().ok()) else {
        log::error!("wallpaper: no parent process id");
        return 2;
    };
    let Ok(parent) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        log::error!("wallpaper: Lunar (pid {pid}) is not running");
        return 1;
    };
    let path = config::config_path();
    let cfg_mtime = mtime(&path);
    let Some(cfg) = read_config().filter(|c| c.wallpaper.enabled) else {
        unsafe {
            let _ = CloseHandle(parent);
        }
        return 0;
    };
    shell_win::monitors::set_choice(cfg.shell.display);
    crate::theme::apply(&cfg.theme);
    let hwnd = match create_window() {
        Ok(h) => h,
        Err(e) => {
            log::error!("wallpaper window: {e}");
            return 1;
        }
    };
    let wallpaper = match Wallpaper::new(hwnd, cfg.wallpaper.clone()) {
        Ok(w) => w,
        Err(e) => {
            log::error!("wallpaper: {e}");
            return 1;
        }
    };
    log::info!("wallpaper process started for Lunar (pid {pid})");
    let monitor = shell_win::monitors::chosen().rect;
    HOST.with(|h| *h.borrow_mut() = Some(Host { hwnd, wallpaper, parent, cfg, cfg_mtime, monitor }));
    unsafe {
        SetTimer(Some(hwnd), TIMER_WATCH, WATCH_MS, None);
    }
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    HOST.with(|h| {
        if let Some(host) = h.borrow_mut().take() {
            unsafe {
                let _ = CloseHandle(host.parent);
            }
        }
    });
    log::info!("wallpaper process ended");
    0
}

fn create_window() -> windows::core::Result<HWND> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    let ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0);
    unsafe {
        CreateWindowExW(ex, CLASS, w!("Lunar Wallpaper"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance.into()), None)
    }
}

impl Host {
    /// Follows the settings, the accent and the monitor; quits when the
    /// wallpaper is turned off or Lunar is gone.
    fn watch(&mut self) {
        if unsafe { WaitForSingleObject(self.parent, 0) } == WAIT_OBJECT_0 {
            log::info!("wallpaper: Lunar has quit");
            self.quit();
            return;
        }
        let path = config::config_path();
        let now = mtime(&path);
        if now != self.cfg_mtime {
            self.cfg_mtime = now;
            if let Some(cfg) = read_config() {
                if !cfg.wallpaper.enabled {
                    log::info!("wallpaper: turned off");
                    self.quit();
                    return;
                }
                shell_win::monitors::set_choice(cfg.shell.display);
                crate::theme::apply(&cfg.theme);
                self.wallpaper.apply_config(cfg.wallpaper.clone());
                self.cfg = cfg;
                self.monitor = shell_win::monitors::chosen().rect;
                return;
            }
        }
        // The animated styles take the accent color: follow it.
        let recolor = self.cfg.wallpaper.style != WallpaperStyle::Video && crate::theme::refresh();
        let monitor = shell_win::monitors::chosen().rect;
        if recolor || monitor != self.monitor {
            self.monitor = monitor;
            self.wallpaper.on_display_change();
        }
    }

    fn quit(&mut self) {
        self.wallpaper.shutdown();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    let handled = HOST.with(|h| {
        let Ok(mut slot) = h.try_borrow_mut() else { return false };
        let Some(host) = slot.as_mut() else { return false };
        if msg == WM_TIMER && wparam.0 == TIMER_WATCH {
            host.watch();
            return true;
        }
        host.wallpaper.handle(msg, wparam, lparam)
    });
    if handled {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
