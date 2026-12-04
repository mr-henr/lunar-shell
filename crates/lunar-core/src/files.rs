//! A simple file and folder index for the launcher: walks the configured
//! roots and keeps names in memory.

use crate::launcher::{is_excluded, Entry, EntryView, Kind};
use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 12;

/// The user folders indexed when no roots are configured.
pub fn default_roots(home: &Path) -> Vec<PathBuf> {
    ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive"]
        .iter()
        .map(|d| home.join(d))
        .filter(|p| p.is_dir())
        .collect()
}

#[cfg(windows)]
fn is_hidden(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn is_hidden(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Files and folders kept compactly: every path in one string buffer, plus
/// offsets. A walk of the user folders can list a few hundred thousand
/// items; as separate `Entry` values (name, path and folder as three
/// strings each) they took three times the memory.
#[derive(Debug, Default, Clone)]
pub struct FileIndex {
    paths: String,
    items: Vec<Item>,
}

#[derive(Debug, Clone, Copy)]
struct Item {
    start: u32,
    len: u32,
    /// Offset of the name within the path.
    name: u32,
    dir: bool,
}

impl FileIndex {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn push(&mut self, path: &str, dir: bool) {
        let start = self.paths.len() as u32;
        let name = path.rfind(['\\', '/']).map(|i| i + 1).unwrap_or(0) as u32;
        self.paths.push_str(path);
        self.items.push(Item { start, len: path.len() as u32, name, dir });
    }

    fn path(&self, it: &Item) -> &str {
        &self.paths[it.start as usize..(it.start + it.len) as usize]
    }

    /// Entry `i` as a search view (no allocation).
    pub fn view(&self, i: usize) -> EntryView<'_> {
        let it = &self.items[i];
        let path = self.path(it);
        EntryView {
            kind: if it.dir { Kind::Folders } else { Kind::Files },
            name: &path[it.name as usize..],
            keywords: "",
            target: path,
        }
    }

    /// Entry `i` as an owned launcher entry, for showing it.
    pub fn entry(&self, i: usize) -> Entry {
        let it = &self.items[i];
        let path = self.path(it);
        let parent = path[..it.name as usize].trim_end_matches(['\\', '/']);
        Entry {
            kind: if it.dir { Kind::Folders } else { Kind::Files },
            name: path[it.name as usize..].to_string(),
            target: path.to_string(),
            subtitle: parent.to_string(),
            keywords: String::new(),
        }
    }

    /// Memory held, in bytes (for the log).
    pub fn bytes(&self) -> usize {
        self.paths.capacity() + self.items.capacity() * std::mem::size_of::<Item>()
    }
}

/// Walks `roots` and indexes up to `max` files and folders, skipping hidden
/// items, links and anything excluded.
pub fn index(roots: &[PathBuf], exclude_dirs: &[String], exclude_extensions: &[String], max: usize) -> FileIndex {
    let mut out = FileIndex::default();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    'walk: while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            if out.len() >= max {
                break 'walk;
            }
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            let Ok(meta) = item.metadata() else { continue };
            if is_hidden(&meta) {
                continue;
            }
            let path = item.path();
            let path_str = path.to_string_lossy();
            if is_excluded(&path_str, exclude_dirs, exclude_extensions) {
                continue;
            }
            if item.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let is_dir = kind.is_dir();
            out.push(&path_str, is_dir);
            if is_dir && depth < MAX_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
    out.paths.shrink_to_fit();
    out.items.shrink_to_fit();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_and_excludes() {
        let root = std::env::temp_dir().join(format!("lunar-index-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("docs/sub")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("docs/report.pdf"), b"x").unwrap();
        std::fs::write(root.join("docs/sub/notes.md"), b"x").unwrap();
        std::fs::write(root.join("docs/cache.tmp"), b"x").unwrap();
        std::fs::write(root.join("node_modules/pkg/index.js"), b"x").unwrap();
        std::fs::write(root.join(".hidden"), b"x").unwrap();

        let dirs = vec!["node_modules".to_string()];
        let exts = vec!["tmp".to_string()];
        let found = index(std::slice::from_ref(&root), &dirs, &exts, 100);
        let entries: Vec<Entry> = (0..found.len()).map(|i| found.entry(i)).collect();
        let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["docs", "notes.md", "report.pdf", "sub"]);
        assert!(entries.iter().any(|e| e.name == "docs" && e.kind == Kind::Folders));
        let report = entries.iter().find(|e| e.name == "report.pdf").unwrap();
        assert_eq!(report.subtitle, root.join("docs").to_string_lossy());
        assert_eq!(report.target, root.join("docs").join("report.pdf").to_string_lossy());
        let views: Vec<&str> = (0..found.len()).map(|i| found.view(i).name).collect();
        assert!(views.contains(&"notes.md"));

        let capped = index(std::slice::from_ref(&root), &dirs, &exts, 2);
        assert_eq!(capped.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
