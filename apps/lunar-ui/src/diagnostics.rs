//! "Diagnostics report" in the settings window: one text file on the
//! Desktop with the Windows version, the Windows look and attention state
//! Lunar sees, the monitors, `config.toml` and the end of both logs, ready
//! to attach to a bug report.

use lunar_core::config;
use lunar_core::diagnostics::{file_name, report, tail};
use shell_win::{desktop, focus, monitors, prefs, sysinfo};

/// Log lines kept from each log.
const LOG_LINES: usize = 300;

fn read_tail(path: &std::path::Path) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) => tail(&text, LOG_LINES).to_string(),
        Err(e) => format!("({}: {e})", path.display()),
    }
}

/// Writes the report to the Desktop and opens it. Returns its path.
pub fn write_report() -> Option<std::path::PathBuf> {
    let dir = desktop::desktop_folder().unwrap_or_else(config::log_dir);
    let path = write_report_to(&dir)?;
    shell_win::launch::open(&path.to_string_lossy(), None);
    Some(path)
}

/// Writes the report into `dir` without opening it. Returns its path.
pub fn write_report_to(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let (y, mo, d, h, mi) = sysinfo::local_now();
    let monitors = monitors::list()
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let r = m.rect;
            let w = m.work;
            format!(
                "{i}: {}x{} at ({}, {}), work area {}x{}{}",
                r.right - r.left,
                r.bottom - r.top,
                r.left,
                r.top,
                w.right - w.left,
                w.bottom - w.top,
                if m.primary { ", primary" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let cfg_path = config::config_path();
    let logs = config::log_dir();
    let sections = [
        ("Lunar", format!("version {}\ngenerated {y:04}-{mo:02}-{d:02} {h:02}:{mi:02}", env!("CARGO_PKG_VERSION"))),
        ("Windows", sysinfo::os_description()),
        ("Look and motion", format!("{:#?}", prefs::read())),
        ("Attention (Do Not Disturb, games)", format!("{:#?}", focus::read())),
        ("Battery saver or low battery", desktop::battery_saver().to_string()),
        ("Monitors", monitors),
        ("config.toml", std::fs::read_to_string(&cfg_path).unwrap_or_else(|e| format!("({e})"))),
        ("ui.log (end)", read_tail(&logs.join("ui.log"))),
        ("supervisor.log (end)", read_tail(&logs.join("supervisor.log"))),
    ];
    let text = report("Lunar Shell diagnostics", &sections);
    let path = dir.join(file_name(y, mo, d, h, mi));
    match std::fs::write(&path, text) {
        Ok(()) => {
            log::info!("diagnostics report written to {}", path.display());
            Some(path)
        }
        Err(e) => {
            log::error!("diagnostics report not written: {e}");
            None
        }
    }
}
