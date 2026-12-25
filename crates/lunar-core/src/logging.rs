//! Minimal file logger with no heavy dependencies.

use log::{Level, LevelFilter, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

struct FileLogger {
    file: Mutex<Option<File>>,
    name: &'static str,
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info || cfg!(debug_assertions)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let line = format!("{secs} [{}] {}: {}\n", self.name, record.level(), record.args());
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Ok(mut guard) = self.file.lock() {
            if let Some(f) = guard.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(f) = guard.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

/// Starts logging to `dir/<name>.log`. A file over 1 MB is kept as
/// `<name>.old.log` (replacing the one before) and started over.
pub fn init(dir: &Path, name: &'static str) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join(format!("{name}.log"));
    roll(&path, &dir.join(format!("{name}.old.log")), 1_000_000);
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let logger = Box::leak(Box::new(FileLogger { file: Mutex::new(file), name }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(if cfg!(debug_assertions) { LevelFilter::Debug } else { LevelFilter::Info });
    }
}

/// Moves `path` to `old` once it is over `limit` bytes.
fn roll(path: &Path, old: &Path, limit: u64) {
    if std::fs::metadata(path).map(|m| m.len() > limit).unwrap_or(false) {
        let _ = std::fs::remove_file(old);
        if std::fs::rename(path, old).is_err() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_is_kept_as_the_old_one() {
        let dir = std::env::temp_dir().join(format!("lunar-log-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (path, old) = (dir.join("ui.log"), dir.join("ui.old.log"));
        std::fs::write(&old, "older").unwrap();
        std::fs::write(&path, "small").unwrap();
        roll(&path, &old, 10);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "small");
        std::fs::write(&path, "more than ten bytes").unwrap();
        roll(&path, &old, 10);
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "more than ten bytes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
