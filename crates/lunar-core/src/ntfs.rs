//! Turns the raw file list of an NTFS volume (read from its master file
//! table) into launcher entries: rebuilds full paths from parent
//! references, keeps what lies under the configured roots, and drops
//! hidden, system and excluded items. Platform independent; the Windows
//! side reads the records.

use crate::launcher::{is_excluded, Entry, Kind};
use std::collections::HashMap;
use std::path::PathBuf;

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

/// Builds launcher entries for the records of volume `drive` (like `"C:"`).
/// Only items under `roots` are kept (all of them when `roots` is empty),
/// at most `max`.
pub fn entries(
    records: &[MftRecord],
    drive: &str,
    roots: &[PathBuf],
    exclude_dirs: &[String],
    exclude_extensions: &[String],
    max: usize,
) -> Vec<Entry> {
    let by_number: HashMap<u64, usize> =
        records.iter().enumerate().filter(|(_, r)| r.is_dir()).map(|(i, r)| (record_number(r.frn), i)).collect();
    // Full path of each directory, or None when it is skipped or orphaned.
    let mut dir_paths: HashMap<u64, Option<String>> = HashMap::new();
    dir_paths.insert(ROOT_RECORD, Some(format!("{}\\", drive.trim_end_matches('\\'))));

    fn dir_path(
        number: u64,
        records: &[MftRecord],
        by_number: &HashMap<u64, usize>,
        memo: &mut HashMap<u64, Option<String>>,
    ) -> Option<String> {
        // Walk up until a known directory, then fill the memo on the way down.
        let mut chain = Vec::new();
        let mut current = number;
        let base = loop {
            if let Some(known) = memo.get(&current) {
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
        let mut path = base;
        for n in chain.into_iter().rev() {
            path = path.map(|p| {
                let name = &records[by_number[&n]].name;
                if p.ends_with('\\') {
                    format!("{p}{name}")
                } else {
                    format!("{p}\\{name}")
                }
            });
            memo.insert(n, path.clone());
        }
        path
    }

    let drive_prefix = prefix(drive);
    let any_roots = !roots.is_empty();
    let roots: Vec<String> =
        roots.iter().map(|r| prefix(&r.to_string_lossy())).filter(|r| r.starts_with(&drive_prefix)).collect();
    if any_roots && roots.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for r in records {
        if out.len() >= max {
            break;
        }
        if r.skipped() || record_number(r.frn) == ROOT_RECORD {
            continue;
        }
        let Some(parent) = dir_path(record_number(r.parent), records, &by_number, &mut dir_paths) else { continue };
        let path = if parent.ends_with('\\') { format!("{parent}{}", r.name) } else { format!("{parent}\\{}", r.name) };
        if !roots.is_empty() {
            let lower = prefix(&path);
            // Inside a root, but not the root itself.
            if !roots.iter().any(|root| lower.starts_with(root.as_str()) && lower.len() > root.len()) {
                continue;
            }
        }
        if is_excluded(&path, exclude_dirs, exclude_extensions) {
            continue;
        }
        out.push(Entry {
            kind: if r.is_dir() { Kind::Folders } else { Kind::Files },
            name: r.name.clone(),
            target: path,
            subtitle: parent.trim_end_matches('\\').to_string(),
            keywords: String::new(),
        });
    }
    out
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
}
