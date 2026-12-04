//! Lunar UI: the dock, the top bar, the dynamic island and the launcher, in
//! one process.
//!
//! Usage:
//!   lunar-ui                   start the shell surfaces
//!   lunar-ui --restore-taskbar gives the native taskbar back and exits
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod control;
#[cfg(windows)]
mod dock;
#[cfg(windows)]
mod island;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod radial;
#[cfg(windows)]
mod topbar;
#[cfg(windows)]
mod widgets;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    use shell_win::index_helper;
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // Elevated helper modes: short-lived, no windows. They write no log
    // file: an elevated process must not write into folders the user can
    // redirect. Errors reach the shell through the pipe or the exit code.
    if has(index_helper::HELPER_ARG) || has(index_helper::INSTALL_ARG) || has(index_helper::UNINSTALL_ARG) {
        let code = if has(index_helper::HELPER_ARG) {
            index_helper::serve()
        } else if !index_helper::elevated() {
            // Run by hand from a normal prompt: ask for elevation once.
            let arg =
                if has(index_helper::INSTALL_ARG) { index_helper::INSTALL_ARG } else { index_helper::UNINSTALL_ARG };
            if index_helper::run_elevated(arg) {
                0
            } else {
                1
            }
        } else {
            let result =
                if has(index_helper::INSTALL_ARG) { index_helper::install() } else { index_helper::uninstall() };
            match result {
                Ok(()) => 0,
                Err(_) => 1,
            }
        };
        std::process::exit(code);
    }
    lunar_core::logging::init(&lunar_core::config::log_dir(), "ui");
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
    log::info!("Lunar UI exited with code {code}");
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("lunar-ui only runs on Windows.");
}
