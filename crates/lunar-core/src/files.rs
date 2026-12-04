//! A simple file and folder index for the launcher: walks the configured
//! roots and keeps names in memory. Used where the NTFS master file table
//! cannot be read (see [`crate::ntfs`]).

use crate::launcher::{is_excluded, Entry, Kind};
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

/// Walks `roots` and returns up to `max` entries for files and folders,
/// skipping hidden items, links and anything excluded.
pub fn index(roots: &[PathBuf], exclude_dirs: &[String], exclude_extensions: &[String], max: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let parent = dir.to_string_lossy().into_owned();
        for item in read.flatten() {
            if out.len() >= max {
                return out;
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
            let path_str = path.to_string_lossy().into_owned();
            if is_excluded(&path_str, exclude_dirs, exclude_extensions) {
                continue;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let is_dir = kind.is_dir();
            out.push(Entry {
                kind: if is_dir { Kind::Folders } else { Kind::Files },
                name,
                target: path_str,
                subtitle: parent.clone(),
                keywords: String::new(),
            });
            if is_dir && depth < MAX_DEPTH {
                stack.push((path, depth + 1));
            }
        }
    }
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
        let entries = index(std::slice::from_ref(&root), &dirs, &exts, 100);
        let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["docs", "notes.md", "report.pdf", "sub"]);
        assert!(entries.iter().any(|e| e.name == "docs" && e.kind == Kind::Folders));

        let capped = index(std::slice::from_ref(&root), &dirs, &exts, 2);
        assert_eq!(capped.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
