//! Win+R: how a typed line splits into what to open and its arguments, and
//! the commands run before. Platform independent and unit tested.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Commands remembered between sessions, like the 26 of Windows' own box.
const REMEMBERED: usize = 26;

/// What a typed line opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub file: String,
    pub args: Option<String>,
}

/// Splits `line` into a program (or folder, document, address) and its
/// arguments. `exists` tells whether a path is on disk, so unquoted paths
/// with spaces work: `C:\Program Files\App\app.exe /x`. `None` when there
/// is nothing to open.
pub fn parse(line: &str, exists: impl Fn(&str) -> bool) -> Option<Command> {
    let line = line.trim();
    let whole = |file: &str| Some(Command { file: file.to_string(), args: None });
    let with = |file: &str, args: &str| {
        let args = args.trim();
        Some(Command { file: file.trim().to_string(), args: (!args.is_empty()).then(|| args.to_string()) })
    };
    if line.is_empty() {
        return None;
    }
    if let Some(rest) = line.strip_prefix('"') {
        let (file, args) = rest.split_once('"').unwrap_or((rest, ""));
        return if file.trim().is_empty() { None } else { with(file, args) };
    }
    let lower = line.to_ascii_lowercase();
    // Browsers get addresses typed without the scheme, too.
    if lower.starts_with("www.") {
        return whole(&format!("https://{line}"));
    }
    if lower.starts_with("shell:") || lower.contains("://") || exists(line) {
        return whole(line);
    }
    let spaces = || line.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i);
    if line.contains('\\') {
        // The shortest beginning that is on disk; ".exe" may be left out. A
        // folder only counts whole, or `C:\Program Files\...` would open it.
        let on_disk = |p: &str| exists(&format!("{p}.exe")) || (exists(p) && has_extension(p));
        if let Some(i) = spaces().find(|&i| on_disk(&line[..i])) {
            return with(&line[..i], &line[i..]);
        }
        if exists(&format!("{line}.exe")) {
            return whole(line);
        }
    }
    match spaces().next() {
        Some(i) => with(&line[..i], &line[i..]),
        None => whole(line),
    }
}

fn has_extension(path: &str) -> bool {
    path.rsplit('\\').next().is_some_and(|name| name.trim_start_matches('.').contains('.'))
}

/// The commands run before, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    #[serde(default)]
    pub commands: Vec<String>,
}

impl Recent {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        let Ok(text) = toml::to_string_pretty(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(path, text) {
            log::warn!("run history: {e}");
        }
    }

    /// Puts `line` first; the same command is not kept twice.
    pub fn record(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        self.remove(line);
        self.commands.insert(0, line.to_string());
        self.commands.truncate(REMEMBERED);
    }

    pub fn remove(&mut self, line: &str) {
        self.commands.retain(|c| c.to_lowercase() != line.to_lowercase());
    }

    /// The rows for what is typed: the line itself, then earlier commands,
    /// those that start with it before those that only contain it.
    pub fn rows(&self, typed: &str, limit: usize) -> Vec<String> {
        let typed = typed.trim();
        let find = typed.to_lowercase();
        let mut rows = Vec::new();
        if !typed.is_empty() {
            rows.push(typed.to_string());
        }
        let others = || self.commands.iter().filter(|c| c.to_lowercase() != find);
        rows.extend(others().filter(|c| c.to_lowercase().starts_with(&find)).cloned());
        rows.extend(
            others()
                .filter(|c| {
                    let c = c.to_lowercase();
                    !c.starts_with(&find) && c.contains(&find)
                })
                .cloned(),
        );
        rows.truncate(limit);
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISK: &[&str] = &[
        r"C:\Program Files",
        r"C:\Program Files\App\app.exe",
        r"C:\Windows",
        r"C:\My Notes\to do.txt",
        r"D:\tools\run.bat",
    ];

    fn split(line: &str) -> Option<(String, Option<String>)> {
        parse(line, |p| DISK.iter().any(|d| d.eq_ignore_ascii_case(p))).map(|c| (c.file, c.args))
    }

    fn open(file: &str, args: &str) -> Option<(String, Option<String>)> {
        Some((file.to_string(), (!args.is_empty()).then(|| args.to_string())))
    }

    #[test]
    fn programs_and_arguments() {
        assert_eq!(split("  notepad "), open("notepad", ""));
        assert_eq!(split("cmd /k  dir C:\\"), open("cmd", r"/k  dir C:\"));
        assert_eq!(split("control printers"), open("control", "printers"));
        assert_eq!(split("   "), None);
        assert_eq!(split("\"\""), None);
    }

    #[test]
    fn paths_with_spaces() {
        assert_eq!(split(r"C:\Program Files"), open(r"C:\Program Files", ""));
        assert_eq!(split(r"C:\Program Files\App\app.exe /x 1"), open(r"C:\Program Files\App\app.exe", "/x 1"));
        assert_eq!(split(r"C:\Program Files\App\app -v"), open(r"C:\Program Files\App\app", "-v"));
        assert_eq!(split(r"C:\Program Files\App\app"), open(r"C:\Program Files\App\app", ""));
        assert_eq!(split(r"C:\My Notes\to do.txt"), open(r"C:\My Notes\to do.txt", ""));
        assert_eq!(split(r#""C:\Program Files\App\app.exe" "a b""#), open(r"C:\Program Files\App\app.exe", "\"a b\""));
        assert_eq!(split(r"D:\tools\run.bat now"), open(r"D:\tools\run.bat", "now"));
        // An argument with a path does not become part of the program.
        assert_eq!(split(r"notepad C:\My Notes\to do.txt"), open("notepad", r"C:\My Notes\to do.txt"));
    }

    #[test]
    fn addresses_stay_whole() {
        assert_eq!(split("www.example.com/a"), open("https://www.example.com/a", ""));
        assert_eq!(split("https://example.com/a b"), open("https://example.com/a b", ""));
        assert_eq!(split("shell:My Video"), open("shell:My Video", ""));
        assert_eq!(split("ms-settings:display"), open("ms-settings:display", ""));
    }

    #[test]
    fn recent_commands() {
        let mut r = Recent::default();
        for c in ["regedit", "cmd", "notepad", "CMD", " "] {
            r.record(c);
        }
        assert_eq!(r.commands, ["CMD", "notepad", "regedit"]);
        assert_eq!(r.rows("", 8), ["CMD", "notepad", "regedit"]);
        // What starts with the text comes first; the text itself, once.
        assert_eq!(r.rows("ed", 8), ["ed", "regedit"]);
        assert_eq!(r.rows("cmd", 8), ["cmd"]);
        r.record("edit");
        assert_eq!(r.rows("ed", 8), ["ed", "edit", "regedit"]);
        assert_eq!(r.rows("ed", 2), ["ed", "edit"]);
        r.remove("cmd");
        assert_eq!(r.commands, ["edit", "notepad", "regedit"]);
        for n in 0..40 {
            r.record(&n.to_string());
        }
        assert_eq!(r.commands.len(), REMEMBERED);
        assert_eq!(r.commands[0], "39");
    }

    #[test]
    fn recent_commands_are_kept() {
        let path = std::env::temp_dir().join(format!("lunar-run-{}.toml", std::process::id()));
        let mut r = Recent::default();
        r.record(r#""C:\a b\c.exe" /x"#);
        r.save(&path);
        assert_eq!(Recent::load(&path), r);
        let _ = std::fs::remove_file(&path);
        assert_eq!(Recent::load(&path), Recent::default());
    }
}
