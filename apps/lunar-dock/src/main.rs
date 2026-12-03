//! Lunar dock.
//!
//! Usage:
//!   lunar-dock                   start the dock
//!   lunar-dock --restore-taskbar gives the native taskbar back and exits
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod dock;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    lunar_core::logging::init(&lunar_core::config::log_dir(), "dock");
    if std::env::args().any(|a| a == "--restore-taskbar") {
        shell_win::taskbar::restore();
        return;
    }
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
        shell_win::taskbar::restore();
    }));
    let code = match window::run() {
        Ok(code) => code,
        Err(e) => {
            log::error!("fatal error: {e}");
            shell_win::taskbar::restore();
            1
        }
    };
    log::info!("dock exited with code {code}");
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("lunar-dock only runs on Windows.");
}
