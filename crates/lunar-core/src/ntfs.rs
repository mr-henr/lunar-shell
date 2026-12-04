//! Turns the raw file list of an NTFS volume (read from its master file
//! table) into launcher entries: rebuilds full paths from parent
//! references, keeps what lies under the configured roots, and drops
//! hidden, system and excluded items. Platform independent; the Windows
//! side reads the records.

use crate::launcher::{is_excluded, Entry, Kind};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;
const REPARSE_POINT: u32 = 0x400;

/// MFT record number of a volume's root directory.
pub const ROOT_RECORD: u64 = 5;

/// One file or folder as the volume lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MftRecord {
    /// File reference number: record number in the low 48 bits, sequence
    /// number in the high 16.
    pub frn: u64,
    pub parent: u64,
    pub name: String,
    pub attributes: u32,
}

impl MftRecord {
    pub fn is_dir(&self) -> bool {
        self.attributes & DIRECTORY != 0
    }

    fn skipped(&self) -> bool {
        self.attributes & (HIDDEN | SYSTEM | REPARSE_POINT) != 0
            || self.name.starts_with('.')
            || self.name.starts_with('$')
    }
}

fn record_number(frn: u64) -> u64 {
    frn & 0x0000_FFFF_FFFF_FFFF
}

/// Normalized lowercase folder prefix ending in a backslash.
fn prefix(path: &str) -> String {
    let mut p = path.replace('/', "\\").to_lowercase();
    if !p.ends_with('\\') {
        p.push('\\');
    }
    p
}

/// Where a directory stands relative to the roots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// A root or inside one: its children are kept.
    Inside,
    /// Above a root: only children that are inside a root are kept.
    Above,
    /// Unrelated to every root: its whole subtree is skipped.
    Outside,
}

#[derive(Debug)]
struct Dir {
    path: Rc<str>,
    scope: Scope,
}

/// Builds launcher entries for the records of volume `drive` (like `"C:"`).
/// Only items under `roots` are kept (all of them when `roots` is empty),
/// at most `max`. Directories are resolved once and whole subtrees outside
/// the roots are skipped without building their paths, so a volume of a
/// million records takes a fraction of a second.
pub fn entries(
    records: &[MftRecord],
    drive: &str,
    roots: &[PathBuf],
    exclude_dirs: &[String],
    exclude_extensions: &[String],
    max: usize,
) -> Vec<Entry> {
    let drive_prefix = prefix(drive);
    let any_roots = !roots.is_empty();
    let roots: Vec<String> =
        roots.iter().map(|r| prefix(&r.to_string_lossy())).filter(|r| r.starts_with(&drive_prefix)).collect();
    if any_roots && roots.is_empty() {
        return Vec::new();
    }
    let scope_of = |lower: &str| -> Scope {
        if roots.is_empty() || roots.iter().any(|r| lower.starts_with(r.as_str())) {
            Scope::Inside
        } else if roots.iter().any(|r| r.starts_with(lower)) {
            Scope::Above
        } else {
            Scope::Outside
        }
    };

    let by_number: HashMap<u64, usize> =
        records.iter().enumerate().filter(|(_, r)| r.is_dir()).map(|(i, r)| (record_number(r.frn), i)).collect();
    // Each directory once; None when it is skipped (hidden, system) or orphaned.
    let mut dirs: HashMap<u64, Option<Rc<Dir>>> = HashMap::with_capacity(by_number.len());
    let root_path = format!("{}\\", drive.trim_end_matches('\\'));
    let root_scope = scope_of(&prefix(&root_path));
    dirs.insert(ROOT_RECORD, Some(Rc::new(Dir { path: root_path.into(), scope: root_scope })));

    let resolve = |number: u64, dirs: &mut HashMap<u64, Option<Rc<Dir>>>| -> Option<Rc<Dir>> {
        // Walk up to a known directory, then fill in the way back down.
        let mut chain = Vec::new();
        let mut current = number;
        let mut base = loop {
            if let Some(known) = dirs.get(&current) {
                break known.clone();
            }
            let Some(&i) = by_number.get(&current) else { break None };
            let r = &records[i];
            if r.skipped() || chain.len() > 512 {
                break None;
            }
            chain.push(current);
            current = record_number(r.parent);
        };
        for n in chain.into_iter().rev() {
            base = base.map(|parent| {
                if parent.scope == Scope::Outside {
                    // Everything below stays outside; no path needed.
                    return parent;
                }
                let name = &records[by_number[&n]].name;
                let path = join(&parent.path, name);
                let scope = scope_of(&prefix(&path));
                Rc::new(Dir { path: path.into(), scope })
            });
            dirs.insert(n, base.clone());
        }
        base
    };

    let mut out = Vec::new();
    for r in records {
        if out.len() >= max {
            break;
        }
        if r.skipped() || record_number(r.frn) == ROOT_RECORD {
            continue;
        }
        let Some(parent) = resolve(record_number(r.parent), &mut dirs) else { continue };
        let path = match parent.scope {
            Scope::Outside => continue,
            Scope::Inside => join(&parent.path, &r.name),
            Scope::Above => {
                // Kept only when strictly inside a root.
                let path = join(&parent.path, &r.name);
                let lower = prefix(&path);
                if !roots.iter().any(|root| lower.starts_with(root.as_str()) && lower.len() > root.len()) {
                    continue;
                }
                path
            }
        };
        // A root itself is not an entry.
        if parent.scope == Scope::Inside && !roots.is_empty() && r.is_dir() && roots.contains(&prefix(&path)) {
            continue;
        }
        if is_excluded(&path, exclude_dirs, exclude_extensions) {
            continue;
        }
        out.push(Entry {
            kind: if r.is_dir() { Kind::Folders } else { Kind::Files },
            name: r.name.clone(),
            subtitle: parent.path.trim_end_matches('\\').to_string(),
            target: path,
            keywords: String::new(),
        });
    }
    out
}

fn join(parent: &str, name: &str) -> String {
    if parent.ends_with('\\') {
        format!("{parent}{name}")
    } else {
        format!("{parent}\\{name}")
    }
}

/// The roots grouped by drive letter (`"C:"`), for reading each volume once.
pub fn drives_of(roots: &[PathBuf]) -> Vec<String> {
    let mut drives: Vec<String> = roots
        .iter()
        .filter_map(|r| {
            let s = r.to_string_lossy();
            let b = s.as_bytes();
            (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic())
                .then(|| format!("{}:", (b[0] as char).to_ascii_uppercase()))
        })
        .collect();
    drives.sort();
    drives.dedup();
    drives
}

/// Whether the elevated index helper may read the names under `root`.
///
/// The helper reads the whole volume with administrator rights, so it would
/// otherwise list names the user cannot see (other profiles, protected
/// system folders). On the system drive it serves only the user's own
/// profile; on other drives anything but the volume's system folders.
/// Relative, UNC and device paths, and `.`/`..` segments, are refused.
pub fn helper_may_index(root: &str, system_drive: &str, profile: &str) -> bool {
    let (Some(path), Some(system), Some(profile)) = (absolute(root), absolute(system_drive), absolute(profile)) else {
        return false;
    };
    if path[..2] != system[..2] {
        return true;
    }
    profile.len() > 3 && (path == profile || path.starts_with(&format!("{profile}\\")))
}

/// A lowercase `x:\...` path without trailing backslash, or None when the
/// path is not a plain absolute one.
fn absolute(p: &str) -> Option<String> {
    let path = p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let b = path.as_bytes();
    if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b.len() > 2 && b[2] != b'\\') {
        return None;
    }
    let parts: Vec<&str> = path.get(3..).unwrap_or("").split('\\').filter(|_| path.len() > 3).collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(':')) {
        return None;
    }
    if parts.first().is_some_and(|p| *p == "system volume information" || *p == "$recycle.bin") {
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(n: u64, parent: u64, name: &str, attributes: u32) -> MftRecord {
        // Sequence numbers in the high bits must not matter.
        MftRecord { frn: (3 << 48) | n, parent: (7 << 48) | parent, name: name.into(), attributes }
    }

    fn sample() -> Vec<MftRecord> {
        vec![
            rec(5, 5, ".", DIRECTORY),
            rec(10, 5, "Users", DIRECTORY),
            rec(11, 10, "ana", DIRECTORY),
            rec(12, 11, "Documents", DIRECTORY),
            rec(13, 12, "report.pdf", 0x20),
            rec(14, 12, "node_modules", DIRECTORY),
            rec(15, 14, "index.js", 0x20),
            rec(16, 11, "AppData", DIRECTORY | HIDDEN),
            rec(17, 16, "secret.txt", 0x20),
            rec(18, 5, "$MFT", SYSTEM | HIDDEN),
            rec(19, 5, "Windows", DIRECTORY),
            rec(20, 19, "notepad.exe", 0x20),
            rec(21, 999, "orphan.txt", 0x20),
            rec(22, 12, "cache.tmp", 0x20),
        ]
    }

    #[test]
    fn rebuilds_paths_under_roots() {
        let roots = vec![PathBuf::from(r"C:\Users\Ana")];
        let dirs = vec!["node_modules".to_string()];
        let exts = vec!["tmp".to_string()];
        let e = entries(&sample(), "C:", &roots, &dirs, &exts, 100);
        let mut targets: Vec<&str> = e.iter().map(|e| e.target.as_str()).collect();
        targets.sort();
        assert_eq!(targets, vec![r"C:\Users\ana\Documents", r"C:\Users\ana\Documents\report.pdf"]);
        let report = e.iter().find(|e| e.name == "report.pdf").unwrap();
        assert_eq!(report.subtitle, r"C:\Users\ana\Documents");
        assert_eq!(report.kind, Kind::Files);
    }

    #[test]
    fn whole_volume_skips_hidden_and_orphans() {
        let e = entries(&sample(), "C:", &[], &[], &[], 100);
        let names: Vec<&str> = e.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"notepad.exe"));
        assert!(names.contains(&"Users"));
        assert!(!names.contains(&"secret.txt"));
        assert!(!names.contains(&"$MFT"));
        assert!(!names.contains(&"orphan.txt"));
        assert!(e.iter().any(|e| e.target == r"C:\Windows\notepad.exe"));
    }

    #[test]
    fn roots_on_other_drives_are_ignored() {
        let roots = vec![PathBuf::from(r"D:\Projects")];
        assert!(entries(&sample(), "C:", &roots, &[], &[], 100).is_empty());
        assert_eq!(
            drives_of(&[PathBuf::from(r"d:\x"), PathBuf::from(r"C:\y"), PathBuf::from(r"D:\z")]),
            vec!["C:", "D:"]
        );
        assert!(drives_of(&[PathBuf::from(r"\\server\share")]).is_empty());
    }

    #[test]
    fn respects_the_cap() {
        assert_eq!(entries(&sample(), "C:", &[], &[], &[], 2).len(), 2);
    }

    #[test]
    fn helper_roots_are_limited() {
        let ok = |r| helper_may_index(r, "C:", r"C:\Users\ana");
        assert!(ok(r"C:\Users\ana"));
        assert!(ok(r"c:\users\ANA\Documents\"));
        assert!(ok(r"D:\"));
        assert!(ok(r"D:\Projects"));
        assert!(!ok(r"C:\"));
        assert!(!ok(r"C:\Users"));
        assert!(!ok(r"C:\Users\anabel"));
        assert!(!ok(r"C:\Users\bob\Documents"));
        assert!(!ok(r"C:\Windows"));
        assert!(!ok(r"C:\Users\ana\..\bob"));
        assert!(!ok(r"C:\Users\ana\\x"));
        assert!(!ok(r"D:\System Volume Information"));
        assert!(!ok(r"D:\$Recycle.Bin\S-1-5-21"));
        assert!(!ok(r"\\server\share"));
        assert!(!ok(r"\\?\C:\Users\ana"));
        assert!(!ok(r"Users\ana"));
        assert!(!ok(r"C:foo"));
        assert!(!helper_may_index(r"C:\Users\ana", "C:", ""));
        assert!(!helper_may_index(r"C:\Users\ana", "", r"C:\Users\ana"));
        assert!(!helper_may_index(r"C:\Users\ana", "C:", r"C:\"));
    }
}
