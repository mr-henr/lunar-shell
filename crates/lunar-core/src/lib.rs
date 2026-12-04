//! Platform-independent parts of Lunar: settings, dock layout math, search,
//! clipboard history, the file converter model, widgets and logging. Everything here is testable on any OS.

pub mod calc;
pub mod clipboard;
pub mod config;
pub mod convert;
pub mod files;
pub mod i18n;
pub mod launcher;
pub mod layout;
pub mod logging;
pub mod ntfs;
pub mod widgets;
pub mod winkey;
