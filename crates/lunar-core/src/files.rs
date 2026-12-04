//! A simple file and folder index for the launcher: walks the configured
//! roots and keeps names in memory.

use crate::launcher::{is_excluded, may_contain, Entry, EntryView, Kind};
use std::borrow::Cow;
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

/// Files and folders kept compactly. Each folder path is stored once and
/// each item keeps only its own name plus the number of its folder, so a
/// few hundred thousand items take a few megabytes. Full paths are built
/// only for the rows that are shown.
#[derive(Debug, Default, Clone)]
pub struct FileIndex {
    dirs: String,
    dir_spans: Vec<(u32, u32)>,
    names: String,
    items: Vec<Item>,
}

#[derive(Debug, Clone, Copy)]
struct Item {
    dir: u32,
    name: u32,
    name_len: u16,
    is_dir: bool,
}

impl FileIndex {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn add_dir(&mut self, path: &str) -> u32 {
        let start = self.dirs.len() as u32;
        self.dirs.push_str(path);
        self.dir_spans.push((start, path.len() as u32));
        (self.dir_spans.len() - 1) as u32
    }

    fn push(&mut self, dir: u32, name: &str, is_dir: bool) {
        let start = self.names.len() as u32;
        self.names.push_str(name);
        self.items.push(Item { dir, name: start, name_len: name.len() as u16, is_dir });
    }

    fn name(&self, it: &Item) -> &str {
        &self.names[it.name as usize..it.name as usize + it.name_len as usize]
    }

    fn dir(&self, it: &Item) -> &str {
        let (start, len) = self.dir_spans[it.dir as usize];
        &self.dirs[start as usize..(start + len) as usize]
    }

    fn path(&self, it: &Item) -> String {
        let dir = self.dir(it);
        let name = self.name(it);
        let mut path = String::with_capacity(dir.len() + 1 + name.len());
        path.push_str(dir);
        if !dir.ends_with(['\\', '/']) {
            path.push(std::path::MAIN_SEPARATOR);
        }
        path.push_str(name);
        path
    }

    fn kind(it: &Item) -> Kind {
        if it.is_dir {
            Kind::Folders
        } else {
            Kind::Files
        }
    }

    /// Entry `i` as a search view.
    pub fn view(&self, i: usize) -> EntryView<'_> {
        let it = &self.items[i];
        EntryView { kind: Self::kind(it), name: self.name(it), keywords: "", target: Cow::Owned(self.path(it)) }
    }

    /// Entry `i` as an owned launcher entry, for showing it.
    pub fn entry(&self, i: usize) -> Entry {
        let it = &self.items[i];
        Entry {
            kind: Self::kind(it),
            name: self.name(it).to_string(),
            target: self.path(it),
            subtitle: self.dir(it).trim_end_matches(['\\', '/']).to_string(),
            keywords: String::new(),
        }
    }

    /// Items whose name can match `words` literally (see
    /// [`crate::launcher::may_contain`]), taken from `within` when given.
    /// When a query only grows, the previous result is a valid `within`,
    /// so typing narrows an ever smaller list.
    pub fn candidates(&self, words: &[String], within: Option<&[u32]>) -> Vec<u32> {
        let mut buf = String::new();
        let mut keep = |i: u32| may_contain(self.name(&self.items[i as usize]), words, &mut buf);
        match within {
            Some(list) => list.iter().copied().filter(|&i| keep(i)).collect(),
            None => (0..self.items.len() as u32).filter(|&i| keep(i)).collect(),
        }
    }

    /// Memory held, in bytes (for the log).
    pub fn bytes(&self) -> usize {
        self.dirs.capacity()
            + self.names.capacity()
            + self.dir_spans.capacity() * std::mem::size_of::<(u32, u32)>()
            + self.items.capacity() * std::mem::size_of::<Item>()
    }
}

/// Walks `roots` and indexes up to `max` files and folders, skipping hidden
/// items, links and anything excluded.
pub fn index(roots: &[PathBuf], exclude_dirs: &[String], exclude_extensions: &[String], max: usize) -> FileIndex {
    let mut out = FileIndex::default();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    'walk: while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        // The folder is stored once, when its first item is kept.
        let mut dir_id = None;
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
            if is_excluded(&path.to_string_lossy(), exclude_dirs, exclude_extensions) {
                continue;
            }
            let name = item.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.len() > u16::MAX as usize {
                continue;
            }
            let id = *dir_id.get_or_insert_with(|| out.add_dir(&dir.to_string_lossy()));
            let is_dir = kind.is_dir();
            out.push(id, &name, is_dir);
            if is_dir && depth < MAX_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
    out.dirs.shrink_to_fit();
    out.dir_spans.shrink_to_fit();
    out.names.shrink_to_fit();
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
        let words = crate::launcher::query_words("NOTES");
        let hits = found.candidates(&words, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(found.entry(hits[0] as usize).name, "notes.md");
        // Narrowing within an earlier result gives the same answer.
        let wider = found.candidates(&crate::launcher::query_words("no"), None);
        assert_eq!(found.candidates(&words, Some(&wider)), hits);

        let capped = index(std::slice::from_ref(&root), &dirs, &exts, 2);
        assert_eq!(capped.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
