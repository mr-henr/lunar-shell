//! Lunar UI: the dock, the top bar, the dynamic island and the launcher, in
//! one process.
//!
//! Usage:
//!   lunar-ui                   start the shell surfaces
//!   lunar-ui --restore-taskbar gives the native taskbar back and exits
//!   lunar-ui --install-autostart start Lunar at sign-in (logon task, or
//!                               the Run key where tasks are not allowed)
//!   lunar-ui --remove-autostart stop that, when it starts this copy
//!   lunar-ui --check <seconds>  runs as usual and follows the settings check
//!                               (`.github/scripts/settings_check.py`)
//!   lunar-ui --smoke <seconds>  starts, exercises every surface, measures
//!                               itself and exits (used by CI on Windows);
//!                               with --music the island plays a song instead
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod canvas;
#[cfg(windows)]
mod clock_pill;
#[cfg(windows)]
mod control;
#[cfg(windows)]
mod desktop_menu;
#[cfg(windows)]
mod diagnostics;
#[cfg(windows)]
mod dock;
#[cfg(windows)]
mod island;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod motion;
#[cfg(windows)]
mod notices;
#[cfg(windows)]
mod pairing;
#[cfg(windows)]
mod previews;
mod projection;
#[cfg(windows)]
mod quick_menu;
#[cfg(windows)]
mod radial;
#[cfg(windows)]
mod satellite;
#[cfg(windows)]
mod screens;
#[cfg(windows)]
mod screensaver;
mod settings;
mod settings_art;
#[cfg(windows)]
mod smoke;
#[cfg(windows)]
mod snap;
#[cfg(windows)]
mod stack_panel;
#[cfg(windows)]
mod start;
#[cfg(windows)]
mod switcher;
#[cfg(windows)]
mod text;
mod theme;
mod tip;
#[cfg(windows)]
mod topbar;
mod tray_panel;
#[cfg(windows)]
mod wallpaper;
#[cfg(windows)]
mod wallpaper_host;
#[cfg(windows)]
mod widgets;
#[cfg(windows)]
mod window;

/// Puts back what Lunar hid of the Windows shell, when it cannot close
/// normally.
#[cfg(windows)]
fn give_back() {
    shell_win::taskbar::restore();
    shell_win::flyout::restore();
    shell_win::snap::restore();
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(wallpaper::LIGHT_ARG) {
        // The short-lived process that makes a wallpaper's light copy.
        lunar_core::logging::init(&lunar_core::config::log_dir(), "wallpaper");
        std::process::exit(wallpaper::light_main(&args[1..]));
    }
    if args.first().map(String::as_str) == Some(wallpaper_host::ARG) {
        // The live wallpaper's own process.
        lunar_core::logging::init(&lunar_core::config::log_dir(), "wallpaper");
        std::process::exit(wallpaper_host::run(&args[1..]));
    }
    if let Some(request) = lunar_core::screensaver::request(&args) {
        // Windows opens Lunar's screen saver, in a process of its own.
        lunar_core::logging::init(&lunar_core::config::log_dir(), "screensaver");
        std::process::exit(screensaver::run(request, &args));
    }
    lunar_core::logging::init(&lunar_core::config::log_dir(), "ui");
    if std::env::args().any(|a| a == "--restore-taskbar") {
        give_back();
        return;
    }
    if std::env::args().any(|a| a == "--restore-screens") {
        // Uninstalling: the screen saver and the lock screen from before.
        shell_win::screensaver::restore();
        shell_win::lock_screen::restore();
        shell_win::curtain::remove(false);
        return;
    }
    if std::env::args().any(|a| a == "--install-autostart") {
        std::process::exit(if shell_win::startup::set(true) { 0 } else { 1 });
    }
    if std::env::args().any(|a| a == "--remove-autostart") {
        std::process::exit(if shell_win::startup::remove_if_here() { 0 } else { 1 });
    }
    log::info!("Lunar UI {} starting", env!("CARGO_PKG_VERSION"));
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
        give_back();
    }));
    let code = match window::run() {
        Ok(code) => code,
        Err(e) => {
            log::error!("fatal error: {e}");
            give_back();
            1
        }
    };
    log::info!("Lunar UI exited with code {code}");
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("lunar-ui only runs on Windows.");
}
