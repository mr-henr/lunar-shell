//! Clipboard history: what was copied, most recent first, with pinning,
//! search and persistence. Platform independent; the Windows side captures
//! and restores clipboard content.

use crate::i18n::{tr, Lang, Text};
use crate::launcher::fold;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What was copied. Images live in memory only (see [`ClipHistory::save`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ClipContent {
    Text {
        text: String,
    },
    Files {
        paths: Vec<String>,
    },
    Image {
        width: u32,
        height: u32,
        /// Straight (not premultiplied) BGRA, top-down rows.
        #[serde(skip)]
        bgra: Vec<u8>,
        /// Hash of the pixels, to recognize the same image copied again.
        hash: u64,
    },
}

impl ClipContent {
    fn same_as(&self, other: &ClipContent) -> bool {
        match (self, other) {
            (ClipContent::Image { hash: a, .. }, ClipContent::Image { hash: b, .. }) => a == b,
            _ => self == other,
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            ClipContent::Text { text } => text.trim().is_empty(),
            ClipContent::Files { paths } => paths.is_empty(),
            ClipContent::Image { width, height, .. } => *width == 0 || *height == 0,
        }
    }

    /// Text that search matches against.
    fn searchable(&self) -> String {
        match self {
            ClipContent::Text { text } => text.clone(),
            ClipContent::Files { paths } => paths.join(" "),
            ClipContent::Image { .. } => String::new(),
        }
    }

    /// One-line summary for a list row.
    pub fn title(&self) -> String {
        match self {
            ClipContent::Text { text } => {
                let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                let mut out: String = line.chars().take(160).collect();
                if line.chars().count() > 160 {
                    out.push('…');
                }
                out
            }
            ClipContent::Files { paths } => {
                let names: Vec<&str> =
                    paths.iter().map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p.as_str())).take(3).collect();
                let mut out = names.join(", ");
                if paths.len() > 3 {
                    out.push_str(&format!(" +{}", paths.len() - 3));
                }
                out
            }
            ClipContent::Image { width, height, .. } => format!("{width} × {height}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: u64,
    pub content: ClipContent,
    #[serde(default)]
    pub pinned: bool,
    /// Seconds since the Unix epoch.
    pub time: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipHistory {
    #[serde(default)]
    pub items: Vec<ClipItem>,
    #[serde(default)]
    next_id: u64,
}

/// Images kept at most, newest first; they are large.
const MAX_IMAGES: usize = 12;
/// Pixels of unpinned images kept in memory, in bytes. The newest image is
/// always kept; older ones beyond this are dropped.
const IMAGE_BUDGET: usize = 48 << 20;

impl ClipHistory {
    /// Adds `content` at the top. Copying something already in the history
    /// moves it to the top (keeping its pin) instead of duplicating it.
    /// Unpinned items beyond `max` are dropped. Returns the item's id.
    pub fn push(&mut self, content: ClipContent, now: u64, max: usize) -> Option<u64> {
        if content.is_empty() {
            return None;
        }
        let pinned = match self.items.iter().position(|i| i.content.same_as(&content)) {
            Some(pos) => self.items.remove(pos).pinned,
            None => false,
        };
        self.next_id += 1;
        let id = self.next_id;
        self.items.insert(0, ClipItem { id, content, pinned, time: now });
        self.trim(max);
        Some(id)
    }

    fn trim(&mut self, max: usize) {
        let mut unpinned = 0;
        let mut images = 0;
        let mut bytes = 0usize;
        self.items.retain(|i| {
            if let ClipContent::Image { bgra, .. } = &i.content {
                images += 1;
                bytes += bgra.len();
                if !i.pinned && images > 1 && (images > MAX_IMAGES || bytes > IMAGE_BUDGET) {
                    return false;
                }
            }
            if i.pinned {
                return true;
            }
            unpinned += 1;
            unpinned <= max
        });
    }

    /// The newest copied texts, pinned ones included, for the widget.
    pub fn recent_texts(&self, n: usize) -> Vec<String> {
        let mut items: Vec<&ClipItem> = self.items.iter().collect();
        items.sort_by_key(|i| std::cmp::Reverse(i.time));
        items
            .into_iter()
            .filter_map(|i| match &i.content {
                ClipContent::Text { text } if !text.trim().is_empty() => Some(text.chars().take(2000).collect()),
                _ => None,
            })
            .take(n)
            .collect()
    }

    pub fn get(&self, id: u64) -> Option<&ClipItem> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.pinned = !i.pinned;
        }
    }

    /// Unpinned items are cleared; pinned ones stay.
    pub fn clear(&mut self) {
        self.items.retain(|i| i.pinned);
    }

    /// Items matching `query` (all words, ignoring case and accents):
    /// pinned first, then most recent.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&ClipItem> {
        let words: Vec<String> = query.split_whitespace().map(fold).filter(|w| !w.is_empty()).collect();
        let mut out: Vec<&ClipItem> = self
            .items
            .iter()
            .filter(|i| {
                if words.is_empty() {
                    return true;
                }
                let text = fold(&i.content.searchable());
                words.iter().all(|w| text.contains(w.as_str()))
            })
            .collect();
        out.sort_by_key(|i| !i.pinned);
        out.truncate(limit);
        out
    }

    /// Loads saved items. Missing or invalid files give an empty history.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    /// Saves pinned items, plus the rest when `everything` is set. Images
    /// are never written to disk.
    pub fn save(&self, path: &Path, everything: bool) {
        let kept = ClipHistory {
            items: self
                .items
                .iter()
                .filter(|i| (everything || i.pinned) && !matches!(i.content, ClipContent::Image { .. }))
                .cloned()
                .collect(),
            next_id: self.next_id,
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = toml::to_string(&kept) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Short age for a list row: "now" ("agora"), "5 min", "2 h", "3 d".
pub fn age(then: u64, now: u64, lang: Lang) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..=59 => tr(lang, Text::JustNow).into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> ClipContent {
        ClipContent::Text { text: t.into() }
    }

    #[test]
    fn newest_first_without_duplicates() {
        let mut h = ClipHistory::default();
        h.push(text("a"), 1, 10);
        h.push(text("b"), 2, 10);
        h.push(text("a"), 3, 10);
        let titles: Vec<String> = h.items.iter().map(|i| i.content.title()).collect();
        assert_eq!(titles, ["a", "b"]);
        assert!(h.push(text("   "), 4, 10).is_none());
    }

    #[test]
    fn pinned_items_survive_trimming_and_clearing() {
        let mut h = ClipHistory::default();
        let keep = h.push(text("keep"), 1, 2).unwrap();
        h.toggle_pin(keep);
        for (n, t) in ["x", "y", "z"].iter().enumerate() {
            h.push(text(t), 2 + n as u64, 2);
        }
        assert_eq!(h.items.len(), 3);
        assert!(h.get(keep).is_some());
        // Copying a pinned item again keeps it pinned.
        h.push(text("keep"), 9, 2);
        assert!(h.items[0].pinned);
        h.clear();
        assert_eq!(h.items.len(), 1);
    }

    #[test]
    fn search_ignores_case_accents_and_puts_pins_first() {
        let mut h = ClipHistory::default();
        h.push(text("Relatório de vendas"), 1, 10);
        let pin = h.push(text("relatorio antigo"), 2, 10).unwrap();
        h.push(text("outra coisa"), 3, 10);
        h.toggle_pin(pin);
        let found: Vec<String> = h.search("RELATORIO", 10).iter().map(|i| i.content.title()).collect();
        assert_eq!(found, ["relatorio antigo", "Relatório de vendas"]);
        assert_eq!(h.search("", 10).len(), 3);
    }

    #[test]
    fn images_are_capped_and_not_saved() {
        let mut h = ClipHistory::default();
        for n in 0..(MAX_IMAGES as u64 + 3) {
            h.push(ClipContent::Image { width: 2, height: 2, bgra: vec![0; 16], hash: n }, n, 100);
        }
        assert_eq!(h.items.len(), MAX_IMAGES);
        let dir = std::env::temp_dir().join(format!("lunar-clip-{}", std::process::id()));
        let path = dir.join("clipboard.toml");
        h.push(text("saved"), 99, 100);
        h.save(&path, true);
        let loaded = ClipHistory::load(&path);
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].content.title(), "saved");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_pinned_items_are_saved_by_default() {
        let mut h = ClipHistory::default();
        let pin = h.push(text("pinned"), 1, 10).unwrap();
        h.push(text("secret"), 2, 10);
        h.toggle_pin(pin);
        let dir = std::env::temp_dir().join(format!("lunar-clip2-{}", std::process::id()));
        let path = dir.join("clipboard.toml");
        h.save(&path, false);
        let loaded = ClipHistory::load(&path);
        assert_eq!(loaded.items.len(), 1);
        assert!(loaded.items[0].pinned);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn titles() {
        assert_eq!(text("\n  first line\nsecond").title(), "first line");
        let files = ClipContent::Files { paths: vec![r"C:\a\one.txt".into(), r"C:\b\two.png".into()] };
        assert_eq!(files.title(), "one.txt, two.png");
        assert_eq!(age(0, 30, Lang::PtBr), "agora");
        assert_eq!(age(0, 30, Lang::En), "now");
        assert_eq!(age(0, 300, Lang::En), "5 min");
    }

    #[test]
    fn image_memory_is_bounded() {
        let mut h = ClipHistory::default();
        let big =
            |n: u8| ClipContent::Image { width: 2000, height: 2000, bgra: vec![n; 2000 * 2000 * 4], hash: n as u64 };
        for n in 0..5 {
            h.push(big(n), n as u64, 200);
        }
        // 16 MB each: three fit in the budget, the rest are dropped.
        let kept = h.items.iter().filter(|i| matches!(i.content, ClipContent::Image { .. })).count();
        assert_eq!(kept, 3);
        assert!(matches!(&h.items[0].content, ClipContent::Image { hash: 4, .. }));
    }

    #[test]
    fn recent_texts_skip_other_kinds() {
        let mut h = ClipHistory::default();
        h.push(ClipContent::Text { text: "one".into() }, 1, 50);
        h.push(ClipContent::Files { paths: vec!["C:\\a".into()] }, 2, 50);
        h.push(ClipContent::Text { text: "two".into() }, 3, 50);
        assert_eq!(h.recent_texts(5), vec!["two".to_string(), "one".to_string()]);
        assert_eq!(h.recent_texts(1), vec!["two".to_string()]);
    }
}
