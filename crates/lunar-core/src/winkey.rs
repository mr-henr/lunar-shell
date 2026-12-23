//! Decisions of the Windows key hook, kept apart from the hook itself so
//! the key sequences can be unit tested on any OS.
//!
//! A lone tap of the Windows key opens Lunar's launcher instead of Start;
//! Win+V, Win+W, Win+R and Win+X open Lunar's clipboard history, widgets,
//! run box and quick menu instead of the Windows ones. Every other Win+<key> shortcut reaches Windows unchanged.

pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;

/// What to report: the Windows key was tapped alone.
pub const WIN_TAP: usize = 0;
/// What to report: Win+V was pressed.
pub const WIN_V: usize = 1;
/// What to report: Win+W was pressed.
pub const WIN_W: usize = 2;
/// What to report: Win+P was pressed.
pub const WIN_P: usize = 3;
/// What to report: Win+R was pressed.
pub const WIN_R: usize = 4;
/// What to report: Win+X was pressed.
pub const WIN_X: usize = 5;
/// What to report: Win+Tab was pressed.
pub const WIN_TAB: usize = 6;
/// What to report: Win and an arrow, in the order of their key codes (left,
/// up, right, down).
pub const WIN_ARROWS: std::ops::Range<usize> = 7..11;

/// What the hook takes over from Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capture {
    /// A lone Windows key tap (instead of Start).
    pub win_tap: bool,
    /// Win+V (instead of Windows' clipboard history).
    pub win_v: bool,
    /// Win+W (instead of Windows' widgets).
    pub win_w: bool,
    /// Win+P (Windows' own menu does not open while its taskbar is hidden).
    pub win_p: bool,
    /// Win+R (instead of Windows' run box).
    pub win_r: bool,
    /// Win+X (instead of Windows' quick link menu).
    pub win_x: bool,
    /// Win+Tab (instead of Windows' task view).
    pub win_tab: bool,
    /// Win+arrows (instead of Windows' snapping). The hook leaves them alone
    /// with Ctrl (virtual desktops) or Shift (monitors) down.
    pub win_arrows: bool,
    /// Alt+Tab (instead of Windows' switcher; see [`crate::switcher`]).
    pub alt_tab: bool,
}

/// What the hook does with one key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decision {
    /// Keep the event from Windows.
    pub swallow: bool,
    /// Report this to Lunar ([`WIN_TAP`], [`WIN_V`], ...).
    pub notify: Option<usize>,
    /// Send the mask key first, so Windows does not open Start on release.
    pub mask: bool,
}

/// State across the events of one Windows key press.
#[derive(Debug, Clone, Default)]
pub struct WinKey {
    win_down: bool,
    /// A Win+<key> shortcut that Windows handles was pressed.
    combo: bool,
    /// A Win+<key> shortcut was taken by Lunar during this press.
    taken: bool,
    /// The taken key, swallowed until it is released.
    swallowed: Option<u16>,
}

impl WinKey {
    pub fn on_key(&mut self, vk: u16, down: bool, up: bool, capture: Capture) -> Decision {
        let pass = Decision::default();
        let is_win = vk == VK_LWIN || vk == VK_RWIN;
        if self.swallowed == Some(vk) {
            // Repeats and the release of a taken key.
            if up {
                self.swallowed = None;
            }
            return Decision { swallow: true, ..pass };
        }
        if is_win && down {
            if !self.win_down {
                self.win_down = true;
                self.combo = false;
                self.taken = false;
            }
            return pass;
        }
        if !is_win && down && self.win_down {
            let kind = match vk {
                k if k == u16::from(b'V') && capture.win_v => Some(WIN_V),
                k if k == u16::from(b'W') && capture.win_w => Some(WIN_W),
                k if k == u16::from(b'P') && capture.win_p => Some(WIN_P),
                k if k == u16::from(b'R') && capture.win_r => Some(WIN_R),
                k if k == u16::from(b'X') && capture.win_x => Some(WIN_X),
                crate::switcher::VK_TAB if capture.win_tab => Some(WIN_TAB),
                0x25..=0x28 if capture.win_arrows => Some(WIN_ARROWS.start + usize::from(vk - 0x25)),
                _ => None,
            };
            return match kind {
                Some(kind) => {
                    self.swallowed = Some(vk);
                    self.taken = true;
                    Decision { swallow: true, notify: Some(kind), mask: false }
                }
                None => {
                    // A shortcut Windows handles (Win+E, Win+D, ...).
                    self.combo = true;
                    pass
                }
            };
        }
        if is_win && up {
            self.win_down = false;
            let taken = std::mem::take(&mut self.taken);
            if self.combo {
                return pass;
            }
            // Windows saw the Windows key alone (a tap, or Win+V/W with the
            // letter swallowed): mask it, or Start would open.
            return Decision {
                swallow: false,
                notify: (!taken && capture.win_tap).then_some(WIN_TAP),
                mask: taken || capture.win_tap,
            };
        }
        pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Capture = Capture {
        win_tap: true,
        win_v: true,
        win_w: true,
        win_p: true,
        win_r: true,
        win_x: true,
        win_tab: true,
        win_arrows: true,
        alt_tab: false,
    };
    const V: u16 = b'V' as u16;
    const W: u16 = b'W' as u16;
    const E: u16 = b'E' as u16;

    fn down(k: &mut WinKey, vk: u16, c: Capture) -> Decision {
        k.on_key(vk, true, false, c)
    }

    fn up(k: &mut WinKey, vk: u16, c: Capture) -> Decision {
        k.on_key(vk, false, true, c)
    }

    #[test]
    fn win_p_is_taken_only_when_asked() {
        let p = b'P' as u16;
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, ALL);
        assert_eq!(down(&mut k, p, ALL).notify, Some(WIN_P));
        let none = Capture { win_p: false, ..ALL };
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, none);
        assert_eq!(down(&mut k, p, none), Decision::default());
    }

    #[test]
    fn each_shortcut_is_taken_on_its_own() {
        for (letter, code, without) in [
            (b'R', WIN_R, Capture { win_r: false, ..ALL }),
            (b'\t', WIN_TAB, Capture { win_tab: false, ..ALL }),
            (0x25, WIN_ARROWS.start, Capture { win_arrows: false, ..ALL }),
            (0x28, WIN_ARROWS.end - 1, Capture { win_arrows: false, ..ALL }),
            (b'X', WIN_X, Capture { win_x: false, ..ALL }),
        ] {
            let vk = u16::from(letter);
            let mut k = WinKey::default();
            down(&mut k, VK_LWIN, ALL);
            assert_eq!(down(&mut k, vk, ALL), Decision { swallow: true, notify: Some(code), mask: false });
            assert!(up(&mut k, vk, ALL).swallow);
            // Neither Start nor the launcher opens when Win goes up.
            assert_eq!(up(&mut k, VK_LWIN, ALL), Decision { swallow: false, notify: None, mask: true });
            let mut k = WinKey::default();
            down(&mut k, VK_LWIN, without);
            assert_eq!(down(&mut k, vk, without), Decision::default());
        }
    }

    #[test]
    fn tap_opens_launcher() {
        let mut k = WinKey::default();
        assert_eq!(down(&mut k, VK_LWIN, ALL), Decision::default());
        assert_eq!(up(&mut k, VK_LWIN, ALL), Decision { swallow: false, notify: Some(WIN_TAP), mask: true });
    }

    #[test]
    fn win_v_released_in_order() {
        // Win down, V down, V up, Win up: only WIN_V, never a tap.
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, ALL);
        assert_eq!(down(&mut k, V, ALL), Decision { swallow: true, notify: Some(WIN_V), mask: false });
        assert!(up(&mut k, V, ALL).swallow);
        assert_eq!(up(&mut k, VK_LWIN, ALL), Decision { swallow: false, notify: None, mask: true });
    }

    #[test]
    fn win_w_released_win_first() {
        // Win down, W down, Win up, W up.
        let mut k = WinKey::default();
        down(&mut k, VK_RWIN, ALL);
        assert_eq!(down(&mut k, W, ALL).notify, Some(WIN_W));
        assert_eq!(up(&mut k, VK_RWIN, ALL), Decision { swallow: false, notify: None, mask: true });
        assert!(up(&mut k, W, ALL).swallow);
        // The next lone tap works again.
        down(&mut k, VK_LWIN, ALL);
        assert_eq!(up(&mut k, VK_LWIN, ALL).notify, Some(WIN_TAP));
    }

    #[test]
    fn key_repeat_is_swallowed_once_reported() {
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, ALL);
        assert_eq!(down(&mut k, V, ALL).notify, Some(WIN_V));
        // Auto-repeat of both keys.
        assert_eq!(down(&mut k, V, ALL), Decision { swallow: true, notify: None, mask: false });
        assert_eq!(down(&mut k, VK_LWIN, ALL), Decision::default());
        up(&mut k, V, ALL);
        assert_eq!(up(&mut k, VK_LWIN, ALL).notify, None);
    }

    #[test]
    fn other_shortcuts_reach_windows() {
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, ALL);
        assert_eq!(down(&mut k, E, ALL), Decision::default());
        up(&mut k, E, ALL);
        assert_eq!(up(&mut k, VK_LWIN, ALL), Decision::default());
    }

    #[test]
    fn untaken_keys_pass() {
        let only_tap = Capture { win_tap: true, ..Default::default() };
        let mut k = WinKey::default();
        down(&mut k, VK_LWIN, only_tap);
        assert_eq!(down(&mut k, V, only_tap), Decision::default());
        up(&mut k, V, only_tap);
        assert_eq!(up(&mut k, VK_LWIN, only_tap), Decision::default());
        // Start mode: a tap is left to Windows.
        let none = Capture::default();
        down(&mut k, VK_LWIN, none);
        assert_eq!(up(&mut k, VK_LWIN, none), Decision::default());
    }

    #[test]
    fn letters_without_win_pass() {
        let mut k = WinKey::default();
        assert_eq!(down(&mut k, V, ALL), Decision::default());
        assert_eq!(up(&mut k, V, ALL), Decision::default());
    }
}
