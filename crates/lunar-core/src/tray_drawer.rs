//! The top bar's tray drawer: each tray icon sits in the bar, in a drawer
//! that slides open from an arrow, or is always hidden. Also the generic
//! slide used to animate any drawer, and the bookkeeping that shows a
//! drawer icon in the bar for a moment when it changes.

/// Where a tray icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Always in the bar.
    Bar,
    /// In the drawer, shown when it is open.
    Drawer,
    /// Never shown.
    Hidden,
}

/// A stable name for a tray icon across restarts: its GUID when it has
/// one, else its program's file name and the id the app gave it.
pub fn icon_key(exe_path: &str, uid: u32, guid: Option<[u8; 16]>) -> String {
    if let Some(g) = guid {
        return g.iter().map(|b| format!("{b:02x}")).collect();
    }
    let name = exe_path.rsplit(['\\', '/']).next().unwrap_or(exe_path).to_lowercase();
    format!("{name}:{uid}")
}

/// Where the icon `key` goes. With the drawer off, every icon not hidden
/// sits in the bar; with it on, icons not placed in the bar go in the
/// drawer, so a new app's icon does not crowd the bar.
pub fn place_of(key: &str, bar: &[String], hidden: &[String], drawer: bool) -> Place {
    let has = |list: &[String]| list.iter().any(|k| k.eq_ignore_ascii_case(key));
    if has(hidden) {
        Place::Hidden
    } else if !drawer || has(bar) {
        Place::Bar
    } else {
        Place::Drawer
    }
}

/// Moves the icon `key` to `place`, keeping each list free of repeats.
pub fn set_place(bar: &mut Vec<String>, hidden: &mut Vec<String>, key: &str, place: Place) {
    bar.retain(|k| !k.eq_ignore_ascii_case(key));
    hidden.retain(|k| !k.eq_ignore_ascii_case(key));
    match place {
        Place::Bar => bar.push(key.to_string()),
        Place::Hidden => hidden.push(key.to_string()),
        Place::Drawer => {}
    }
}

/// Icons whose picture or tooltip changed since `before`: `(key,
/// signature)` pairs. Icons that just appeared are not changes.
pub fn changed<'a>(before: &[(String, u64)], now: &'a [(String, u64)]) -> Vec<&'a str> {
    now.iter()
        .filter(|(key, sig)| before.iter().any(|(k, s)| k == key && s != sig))
        .map(|(key, _)| key.as_str())
        .collect()
}

/// A drawer opening or closing over `duration_ms`, eased. Drive it with
/// [`Slide::step`] from a timer while [`Slide::moving`] is true.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    open: bool,
    /// 0 closed, 1 open.
    progress: f32,
    duration_ms: f32,
}

impl Slide {
    pub fn new(duration_ms: u32) -> Self {
        Self { open: false, progress: 0.0, duration_ms: duration_ms.max(1) as f32 }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool, animate: bool) {
        self.open = open;
        if !animate {
            self.progress = if open { 1.0 } else { 0.0 };
        }
    }

    pub fn toggle(&mut self, animate: bool) {
        self.set_open(!self.open, animate);
    }

    /// Still on its way to open or closed.
    pub fn moving(&self) -> bool {
        self.progress != if self.open { 1.0 } else { 0.0 }
    }

    /// Advances by `elapsed_ms`; returns whether it is still moving.
    pub fn step(&mut self, elapsed_ms: f32) -> bool {
        let d = elapsed_ms.max(0.0) / self.duration_ms;
        self.progress = if self.open { (self.progress + d).min(1.0) } else { (self.progress - d).max(0.0) };
        self.moving()
    }

    /// How far open, eased (fast start, soft stop), 0 to 1.
    pub fn amount(&self) -> f32 {
        let t = self.progress;
        1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_stable_and_short() {
        assert_eq!(icon_key(r"C:\Program Files\Claude\Claude.exe", 1, None), "claude.exe:1");
        let guid = Some([0xab; 16]);
        assert_eq!(icon_key("x.exe", 7, guid), "ab".repeat(16));
    }

    #[test]
    fn places_follow_the_lists() {
        let bar = vec!["claude.exe:1".to_string()];
        let hidden = vec!["Updater.exe:0".to_string()];
        assert_eq!(place_of("claude.exe:1", &bar, &hidden, true), Place::Bar);
        assert_eq!(place_of("updater.exe:0", &bar, &hidden, true), Place::Hidden);
        assert_eq!(place_of("brave.exe:3", &bar, &hidden, true), Place::Drawer);
        // Drawer off: everything not hidden is in the bar.
        assert_eq!(place_of("brave.exe:3", &bar, &hidden, false), Place::Bar);
        assert_eq!(place_of("updater.exe:0", &bar, &hidden, false), Place::Hidden);
    }

    #[test]
    fn moving_an_icon_keeps_one_entry() {
        let (mut bar, mut hidden) = (vec!["a:1".to_string()], vec![]);
        set_place(&mut bar, &mut hidden, "a:1", Place::Hidden);
        assert!(bar.is_empty());
        assert_eq!(hidden, vec!["a:1"]);
        set_place(&mut bar, &mut hidden, "A:1", Place::Bar);
        assert_eq!((bar.len(), hidden.len()), (1, 0));
        set_place(&mut bar, &mut hidden, "a:1", Place::Drawer);
        assert!(bar.is_empty() && hidden.is_empty());
    }

    #[test]
    fn only_changed_icons_are_revealed() {
        let before = vec![("a".to_string(), 1), ("b".to_string(), 2)];
        let now = vec![("a".to_string(), 1), ("b".to_string(), 3), ("c".to_string(), 9)];
        assert_eq!(changed(&before, &now), vec!["b"]);
    }

    #[test]
    fn slide_opens_and_closes_over_its_duration() {
        let mut s = Slide::new(200);
        assert!(!s.moving());
        s.toggle(true);
        assert!(s.is_open() && s.moving());
        assert!(s.step(100.0));
        assert!(s.amount() > 0.5 && s.amount() < 1.0);
        assert!(!s.step(100.0));
        assert_eq!(s.amount(), 1.0);
        s.set_open(false, false);
        assert_eq!(s.amount(), 0.0);
        assert!(!s.moving());
    }
}
