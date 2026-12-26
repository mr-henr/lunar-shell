//! Platform-independent parts of Lunar: settings, dock layout math, search,
//! clipboard history, the file converter model, widgets and logging. Everything here is testable on any OS.

pub mod badges;
pub mod battery;
pub mod bluetooth;
pub mod calc;
pub mod clipboard;
pub mod clock_pill;
pub mod config;
pub mod convert;
pub mod curtain;
pub mod desktops;
pub mod diagnostics;
pub mod display;
pub mod eject;
pub mod files;
pub mod focus;
pub mod host;
pub mod hotkey;
pub mod i18n;
pub mod ical;
pub mod launcher;
pub mod layout;
pub mod lock_screen;
pub mod logging;
pub mod lyrics;
pub mod moon;
pub mod notices;
pub mod plate;
pub mod power_mode;
pub mod programs;
pub mod reminders;
pub mod run;
pub mod screensaver;
pub mod settings;
pub mod shelf;
pub mod snap;
pub mod start;
pub mod stopwatch;
pub mod switcher;
pub mod theme;
pub mod tray;
pub mod tray_drawer;
pub mod wallpaper;
pub mod widget_catalog;
pub mod widget_layout;
pub mod widgets;
pub mod windows_tools;
pub mod winkey;

/// Exit code with which the UI tells the supervisor that an installer
/// (Windows Restart Manager) closed it, so it should be started again.
pub const RESTART_EXIT_CODE: i32 = 75;

/// Exit code with which the UI asks the supervisor to start it again at
/// once: right after sign-in, so its windows are created anew once Windows
/// draws glass properly.
pub const RELAUNCH_EXIT_CODE: i32 = 76;

/// `wparam` of the `WM_CLOSE` the supervisor posts to the dock window when
/// Win+Esc turns Lunar off, so the UI can tell it from a stray close.
pub const TOGGLE_CLOSE_TAG: usize = 0x4C55_4E41;
