//! The window switcher (Alt+Tab): which keys it takes, the order of the
//! windows and where their cards go. No Windows calls, so all of it is unit
//! tested on any OS.

use crate::winkey::Decision;

pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_DELETE: u16 = 0x2E;

/// What the hook reports to the switcher. The numbers follow the ones of
/// [`crate::winkey`], since both arrive in the same message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Tab: opens the switcher, then the next window.
    Next,
    /// Shift+Tab.
    Previous,
    Left,
    Right,
    Up,
    Down,
    /// Alt released, or Enter: go to the chosen window.
    Commit,
    /// Esc: stay where it was.
    Cancel,
    /// Delete: close the chosen window.
    Close,
}

const ACTIONS: [Action; 9] = [
    Action::Next,
    Action::Previous,
    Action::Left,
    Action::Right,
    Action::Up,
    Action::Down,
    Action::Commit,
    Action::Cancel,
    Action::Close,
];
const FIRST_CODE: usize = 100;

impl Action {
    pub fn code(self) -> usize {
        FIRST_CODE + ACTIONS.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn from_code(code: usize) -> Option<Self> {
        ACTIONS.get(code.checked_sub(FIRST_CODE)?).copied()
    }
}

/// The modifiers down during a key event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub alt: bool,
    pub shift: bool,
    /// Ctrl or a Windows key: those combinations stay with Windows
    /// (Ctrl+Alt+Tab, and AltGr, which is Ctrl+Alt).
    pub other: bool,
}

/// State across one Alt press.
#[derive(Debug, Clone, Default)]
pub struct AltTab {
    active: bool,
    /// Taken keys still down: their release is taken too.
    swallowed: Vec<u16>,
}

fn is_alt(vk: u16) -> bool {
    matches!(vk, 0x12 | 0xA4 | 0xA5)
}

fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0xA0..=0xA3 | 0x5B | 0x5C) || is_alt(vk)
}

impl AltTab {
    /// `enabled`: the switcher is on and Lunar can answer now.
    pub fn on_key(&mut self, vk: u16, down: bool, held: Held, enabled: bool) -> Decision {
        let pass = Decision::default();
        let take = |notify: Option<Action>| Decision { swallow: true, notify: notify.map(Action::code), mask: false };
        if !down {
            if let Some(i) = self.swallowed.iter().position(|k| *k == vk) {
                self.swallowed.remove(i);
                return take(None);
            }
            if is_alt(vk) && std::mem::take(&mut self.active) {
                return Decision { notify: Some(Action::Commit.code()), ..pass };
            }
            return pass;
        }
        if self.active && !held.alt && !is_modifier(vk) {
            // Alt went up where the hook could not see it (a window run as
            // administrator).
            self.active = false;
        }
        if !self.active {
            if !(enabled && vk == VK_TAB && held.alt && !held.other) {
                return pass;
            }
            self.active = true;
            self.swallow(vk);
            // The app in front saw Alt go down and will see it go up: the
            // mask key keeps it from opening its menu.
            return Decision { mask: true, ..take(Some(if held.shift { Action::Previous } else { Action::Next })) };
        }
        if is_modifier(vk) {
            return pass;
        }
        self.swallow(vk);
        // Nothing else reaches the app behind the switcher.
        let action = action_of(vk, held.shift);
        if matches!(action, Some(Action::Commit | Action::Cancel)) {
            self.active = false;
        }
        take(action)
    }

    /// The switcher closed by itself (a click).
    pub fn reset(&mut self) {
        self.active = false;
    }

    fn swallow(&mut self, vk: u16) {
        if !self.swallowed.contains(&vk) {
            self.swallowed.push(vk);
        }
    }
}

/// What a key does in an open switcher.
pub fn action_of(vk: u16, shift: bool) -> Option<Action> {
    Some(match vk {
        VK_TAB if shift => Action::Previous,
        VK_TAB => Action::Next,
        VK_LEFT => Action::Left,
        VK_RIGHT => Action::Right,
        VK_UP => Action::Up,
        VK_DOWN => Action::Down,
        VK_RETURN | VK_SPACE => Action::Commit,
        VK_ESCAPE => Action::Cancel,
        VK_DELETE => Action::Close,
        _ => return None,
    })
}

/// Windows in the order they were last used: `recent` first (newest first),
/// then the rest as `windows` has them (the z-order).
pub fn order(windows: &[isize], recent: &[isize]) -> Vec<isize> {
    let used = recent.iter().filter(|w| windows.contains(w));
    let rest = windows.iter().filter(|w| !recent.contains(w));
    used.chain(rest).copied().collect()
}

/// Notes that `window` came to the front.
pub fn note(recent: &mut Vec<isize>, window: isize) {
    if window == 0 || recent.first() == Some(&window) {
        return;
    }
    recent.retain(|w| *w != window);
    recent.insert(0, window);
    recent.truncate(64);
}

/// The card chosen first: the window used before the one in front, or the
/// last one with Shift. From the desktop, the newest window.
pub fn first_choice(windows: &[isize], front: isize, backward: bool) -> usize {
    if backward {
        windows.len().saturating_sub(1)
    } else {
        usize::from(windows.first() == Some(&front) && windows.len() > 1)
    }
}

/// Card sizes, in logical pixels.
pub const PAD: f32 = 10.0;
pub const HEADER: f32 = 26.0;
pub const HEADER_GAP: f32 = 6.0;
pub const MARGIN: f32 = 14.0;
const THUMB_WIDTHS: [f32; 6] = [272.0, 240.0, 208.0, 176.0, 148.0, 120.0];
const THUMB_RATIO: f32 = 0.6;

/// Where the cards go: rows of equal cards, the last row centered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub count: usize,
    pub columns: usize,
    pub thumb: (f32, f32),
}

impl Grid {
    /// The biggest cards that fit `count` windows in `area`; fewer windows
    /// when not even the smallest cards fit all of them.
    pub fn new(count: usize, area: (f32, f32)) -> Self {
        let mut best = Self { count: 0, columns: 1, thumb: (0.0, 0.0) };
        for w in THUMB_WIDTHS {
            let mut g = Self { count, columns: 1, thumb: (w, (w * THUMB_RATIO).round()) };
            let (cw, ch) = g.card();
            let fit = (((area.0 - MARGIN * 2.0) / cw) as usize).max(1);
            let rows = (((area.1 - MARGIN * 2.0) / ch) as usize).max(1);
            // Rows of about the same length instead of a full one and a rest.
            let needed = count.div_ceil(fit).max(1);
            g.columns = count.div_ceil(needed).clamp(1, fit);
            g.count = count.min(fit * rows);
            if g.count == count {
                return g;
            }
            g.columns = fit;
            best = g;
        }
        best
    }

    pub fn card(&self) -> (f32, f32) {
        (self.thumb.0 + PAD * 2.0, self.thumb.1 + HEADER + HEADER_GAP + PAD * 2.0)
    }

    pub fn rows(&self) -> usize {
        self.count.div_ceil(self.columns)
    }

    /// Size of the whole panel.
    pub fn size(&self) -> (f32, f32) {
        let (w, h) = self.card();
        (w * self.columns as f32 + MARGIN * 2.0, h * self.rows() as f32 + MARGIN * 2.0)
    }

    /// Top left corner of card `i`.
    pub fn at(&self, i: usize) -> (f32, f32) {
        let (w, h) = self.card();
        let (row, col) = (i / self.columns, i % self.columns);
        let in_row = (self.count - row * self.columns).min(self.columns);
        let indent = (self.columns - in_row) as f32 * w / 2.0;
        (MARGIN + indent + col as f32 * w, MARGIN + row as f32 * h)
    }

    /// The card reached from `i`.
    pub fn step(&self, i: usize, action: Action) -> usize {
        let n = self.count;
        if n == 0 {
            return 0;
        }
        match action {
            Action::Next | Action::Right => (i + 1) % n,
            Action::Previous | Action::Left => (i + n - 1) % n,
            Action::Down if i / self.columns + 1 < self.rows() => (i + self.columns).min(n - 1),
            Action::Up if i >= self.columns => i - self.columns,
            _ => i,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALT: u16 = 0xA4;
    const ALT_HELD: Held = Held { alt: true, shift: false, other: false };

    fn action(d: Decision) -> Option<Action> {
        d.notify.and_then(Action::from_code)
    }

    #[test]
    fn alt_tab_opens_steps_and_commits() {
        let mut k = AltTab::default();
        assert_eq!(k.on_key(ALT, true, Held::default(), true), Decision::default());
        let d = k.on_key(VK_TAB, true, ALT_HELD, true);
        assert_eq!((action(d), d.swallow, d.mask), (Some(Action::Next), true, true));
        assert!(k.on_key(VK_TAB, false, ALT_HELD, true).swallow);
        let d = k.on_key(VK_TAB, true, Held { shift: true, ..ALT_HELD }, true);
        assert_eq!((action(d), d.mask), (Some(Action::Previous), false));
        k.on_key(VK_TAB, false, ALT_HELD, true);
        let d = k.on_key(ALT, false, Held::default(), true);
        assert_eq!((action(d), d.swallow), (Some(Action::Commit), false));
        // The next Alt alone is the app's.
        k.on_key(ALT, true, Held::default(), true);
        assert_eq!(k.on_key(ALT, false, Held::default(), true), Decision::default());
    }

    #[test]
    fn esc_cancels_and_releases_stay_hidden() {
        let mut k = AltTab::default();
        k.on_key(VK_TAB, true, ALT_HELD, true);
        assert_eq!(action(k.on_key(VK_ESCAPE, true, ALT_HELD, true)), Some(Action::Cancel));
        assert!(k.on_key(VK_ESCAPE, false, ALT_HELD, true).swallow);
        assert!(k.on_key(VK_TAB, false, ALT_HELD, true).swallow);
        assert_eq!(k.on_key(ALT, false, Held::default(), true), Decision::default());
    }

    #[test]
    fn other_keys_do_not_reach_the_app_behind() {
        let mut k = AltTab::default();
        k.on_key(VK_TAB, true, ALT_HELD, true);
        let d = k.on_key(u16::from(b'F'), true, ALT_HELD, true);
        assert_eq!((d.swallow, d.notify), (true, None));
        assert!(!k.on_key(0xA0, true, ALT_HELD, true).swallow, "Shift passes");
    }

    #[test]
    fn windows_keeps_what_is_not_ours() {
        let mut k = AltTab::default();
        let pass = Decision::default();
        assert_eq!(k.on_key(VK_TAB, true, Held::default(), true), pass);
        assert_eq!(k.on_key(VK_TAB, true, ALT_HELD, false), pass);
        assert_eq!(k.on_key(VK_TAB, true, Held { other: true, ..ALT_HELD }, true), pass);
    }

    #[test]
    fn a_lost_alt_release_does_not_trap_the_keyboard() {
        let mut k = AltTab::default();
        k.on_key(VK_TAB, true, ALT_HELD, true);
        k.on_key(VK_TAB, false, ALT_HELD, true);
        assert_eq!(k.on_key(u16::from(b'A'), true, Held::default(), true), Decision::default());
    }

    #[test]
    fn codes_round_trip_and_stay_apart_from_the_windows_key() {
        for a in ACTIONS {
            assert_eq!(Action::from_code(a.code()), Some(a));
        }
        assert_eq!(Action::from_code(crate::winkey::WIN_P), None);
        assert_eq!(Action::from_code(FIRST_CODE + ACTIONS.len()), None);
    }

    #[test]
    fn windows_come_by_last_use() {
        let mut recent = Vec::new();
        for w in [1, 2, 3, 2, 2, 0] {
            note(&mut recent, w);
        }
        assert_eq!(recent, [2, 3, 1]);
        // 9 is always on top but was never used; 3 is gone.
        assert_eq!(order(&[9, 2, 1, 7], &recent), [2, 1, 9, 7]);
    }

    #[test]
    fn the_previous_window_is_chosen_first() {
        assert_eq!(first_choice(&[5, 6, 7], 5, false), 1);
        assert_eq!(first_choice(&[5, 6, 7], 5, true), 2);
        assert_eq!(first_choice(&[5, 6, 7], 99, false), 0, "from the desktop");
        assert_eq!(first_choice(&[5], 5, false), 0);
        assert_eq!(first_choice(&[], 5, true), 0);
    }

    #[test]
    fn cards_always_fit() {
        for area in [(1280.0, 600.0), (1632.0, 900.0), (800.0, 480.0)] {
            for n in 1..150 {
                let g = Grid::new(n, area);
                let (w, h) = g.size();
                assert!(g.count >= 1 && g.count <= n);
                assert!(w <= area.0 && h <= area.1, "{n} in {area:?}: {w}x{h}");
                let (cw, ch) = g.card();
                for i in 0..g.count {
                    let (x, y) = g.at(i);
                    assert!(x >= 0.0 && y >= 0.0 && x + cw <= w && y + ch <= h);
                }
            }
        }
        assert_eq!(Grid::new(3, (1632.0, 900.0)).thumb.0, THUMB_WIDTHS[0]);
        assert_eq!(Grid::new(30, (1632.0, 900.0)).count, 30);
    }

    #[test]
    fn steps_wrap_and_rows_stay_inside() {
        let g = Grid { count: 5, columns: 3, thumb: (120.0, 72.0) };
        assert_eq!(g.step(4, Action::Next), 0);
        assert_eq!(g.step(0, Action::Previous), 4);
        assert_eq!(g.step(2, Action::Down), 4);
        assert_eq!(g.step(4, Action::Down), 4);
        assert_eq!(g.step(4, Action::Up), 1);
        assert_eq!(g.step(1, Action::Up), 1);
    }
}
