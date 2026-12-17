//! The island's file shelf: files dropped on the top bar wait there, to be
//! dragged, copied or opened later (like a desk tray). Only paths are
//! kept, never copies; the list survives a restart in `shelf.txt`.

/// Files kept on the shelf at most.
pub const MAX_FILES: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shelf {
    files: Vec<String>,
}

impl Shelf {
    /// A shelf from `shelf.txt`: one path a line, blank lines skipped.
    pub fn parse(text: &str) -> Self {
        let mut shelf = Self::default();
        shelf.add(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from));
        shelf
    }

    /// The text of `shelf.txt`.
    pub fn to_text(&self) -> String {
        self.files.iter().map(|f| format!("{f}\n")).collect()
    }

    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Adds `paths` at the end, skipping ones already there (case aside);
    /// the oldest go once the shelf is full. Returns how many were added.
    pub fn add(&mut self, paths: impl IntoIterator<Item = String>) -> usize {
        let mut added = 0;
        for p in paths {
            if !self.files.iter().any(|f| f.eq_ignore_ascii_case(&p)) {
                self.files.push(p);
                added += 1;
            }
        }
        let extra = self.files.len().saturating_sub(MAX_FILES);
        self.files.drain(..extra);
        added
    }

    /// Takes file `n` off the shelf.
    pub fn remove(&mut self, n: usize) {
        if n < self.files.len() {
            self.files.remove(n);
        }
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    /// Drops files that no longer exist (`exists` answers for a path).
    /// Returns whether any went.
    pub fn prune(&mut self, exists: impl Fn(&str) -> bool) -> bool {
        let before = self.files.len();
        self.files.retain(|f| exists(f));
        self.files.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_without_repeats_and_round_trips() {
        let mut s = Shelf::default();
        assert_eq!(s.add(["C:\\a.txt".to_string(), "C:\\B.png".to_string()]), 2);
        assert_eq!(s.add(["c:\\A.TXT".to_string()]), 0);
        assert_eq!(s.len(), 2);
        let back = Shelf::parse(&s.to_text());
        assert_eq!(back, s);
        s.remove(0);
        assert_eq!(s.files(), ["C:\\B.png"]);
        assert!(s.prune(|_| false));
        assert!(s.is_empty());
    }

    #[test]
    fn keeps_the_newest_when_full() {
        let mut s = Shelf::default();
        s.add((0..MAX_FILES + 3).map(|i| format!("f{i}")));
        assert_eq!(s.len(), MAX_FILES);
        assert_eq!(s.files()[0], "f3");
    }
}
