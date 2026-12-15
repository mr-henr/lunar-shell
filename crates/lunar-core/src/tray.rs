//! Notification-area (tray) icons as apps report them.
//!
//! `Shell_NotifyIcon` reaches the taskbar as a `WM_COPYDATA` message
//! (`dwData` 1) carrying a fixed 32-bit layout: a signature, the command
//! and a `NOTIFYICONDATA` whose handles are 32-bit values. This module
//! parses that payload and keeps the list of icons, so the parsing and the
//! bookkeeping are unit tested; the window that receives the messages
//! lives in `shell_win::tray`.

/// Signature at the start of the tray payload.
pub const SIGNATURE: u32 = 0x3475_3423;

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETVERSION: u32 = 4;

pub const NIF_MESSAGE: u32 = 0x01;
pub const NIF_ICON: u32 = 0x02;
pub const NIF_TIP: u32 = 0x04;
pub const NIF_STATE: u32 = 0x08;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x01;

// Offsets in the payload (after the 8-byte header comes NOTIFYICONDATA).
const HEADER: usize = 8;
const O_HWND: usize = HEADER + 4;
const O_UID: usize = HEADER + 8;
const O_FLAGS: usize = HEADER + 12;
const O_CALLBACK: usize = HEADER + 16;
const O_ICON: usize = HEADER + 20;
const O_TIP: usize = HEADER + 24;
const TIP_CHARS: usize = 128;
const O_STATE: usize = O_TIP + TIP_CHARS * 2;
const O_STATE_MASK: usize = O_STATE + 4;
const O_VERSION: usize = O_STATE_MASK + 4 + 256 * 2;
const O_GUID: usize = O_VERSION + 4 + 64 * 2 + 4;

/// One `Shell_NotifyIcon` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub message: u32,
    pub hwnd: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: Option<[u8; 16]>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn text_at(data: &[u8], at: usize, chars: usize) -> String {
    let Some(bytes) = data.get(at..(at + chars * 2).min(data.len())) else { return String::new() };
    let units: Vec<u16> =
        bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// Parses a tray payload, or `None` if it is not one.
pub fn parse(data: &[u8]) -> Option<Command> {
    if u32_at(data, 0)? != SIGNATURE {
        return None;
    }
    let flags = u32_at(data, O_FLAGS)?;
    let guid = (flags & NIF_GUID != 0)
        .then(|| data.get(O_GUID..O_GUID + 16).map(|g| <[u8; 16]>::try_from(g).unwrap_or_default()))
        .flatten()
        .filter(|g| g.iter().any(|&b| b != 0));
    Some(Command {
        message: u32_at(data, 4)?,
        hwnd: u32_at(data, O_HWND)?,
        uid: u32_at(data, O_UID)?,
        flags,
        callback: u32_at(data, O_CALLBACK).unwrap_or(0),
        icon: u32_at(data, O_ICON).unwrap_or(0),
        tip: if flags & NIF_TIP != 0 { text_at(data, O_TIP, TIP_CHARS) } else { String::new() },
        state: u32_at(data, O_STATE).unwrap_or(0),
        state_mask: u32_at(data, O_STATE_MASK).unwrap_or(0),
        version: u32_at(data, O_VERSION).unwrap_or(0),
        guid,
    })
}

/// A tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub hwnd: u32,
    pub uid: u32,
    pub guid: Option<[u8; 16]>,
    pub callback: u32,
    /// 32-bit icon handle (zero-extended to use it).
    pub icon: u32,
    pub tip: String,
    pub hidden: bool,
    /// `NOTIFYICON_VERSION` the app asked for (0, 3 or 4).
    pub version: u32,
}

impl Icon {
    fn same(&self, c: &Command) -> bool {
        match (self.guid, c.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.hwnd == c.hwnd && self.uid == c.uid,
        }
    }

    fn update(&mut self, c: &Command) {
        if c.flags & NIF_MESSAGE != 0 {
            self.callback = c.callback;
        }
        if c.flags & NIF_ICON != 0 {
            self.icon = c.icon;
        }
        if c.flags & NIF_TIP != 0 {
            self.tip = c.tip.clone();
        }
        if c.flags & NIF_STATE != 0 && c.state_mask & NIS_HIDDEN != 0 {
            self.hidden = c.state & NIS_HIDDEN != 0;
        }
        if c.guid.is_some() {
            self.guid = c.guid;
        }
    }
}

/// The icons, in the order they were added.
#[derive(Debug, Default, Clone)]
pub struct Tray {
    pub icons: Vec<Icon>,
}

impl Tray {
    /// Applies a command. Returns whether the call succeeded, as the
    /// sending app expects.
    pub fn apply(&mut self, c: &Command) -> bool {
        let found = self.icons.iter().position(|i| i.same(c));
        match (c.message, found) {
            (NIM_ADD, Some(_)) => false,
            // Apps that already added their icon to Explorer's tray only
            // send changes to a host started later (the forwarded call
            // succeeds, so they never re-add): a change with an icon for an
            // unknown entry adds it.
            (NIM_ADD, None) | (NIM_MODIFY, None) if c.message == NIM_ADD || c.flags & NIF_ICON != 0 => {
                let mut icon = Icon {
                    hwnd: c.hwnd,
                    uid: c.uid,
                    guid: c.guid,
                    callback: 0,
                    icon: 0,
                    tip: String::new(),
                    hidden: false,
                    version: 0,
                };
                icon.update(c);
                self.icons.push(icon);
                true
            }
            (NIM_MODIFY, Some(i)) => {
                self.icons[i].update(c);
                true
            }
            (NIM_DELETE, Some(i)) => {
                self.icons.remove(i);
                true
            }
            (NIM_SETVERSION, Some(i)) => {
                self.icons[i].version = c.version;
                true
            }
            _ => false,
        }
    }

    /// Drops icons whose window no longer exists.
    pub fn retain_alive(&mut self, alive: impl Fn(u32) -> bool) -> bool {
        let before = self.icons.len();
        self.icons.retain(|i| alive(i.hwnd));
        self.icons.len() != before
    }

    pub fn visible(&self) -> impl Iterator<Item = (usize, &Icon)> {
        self.icons.iter().enumerate().filter(|(_, i)| !i.hidden && i.icon != 0)
    }
}

pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_CONTEXTMENU: u32 = 0x007B;
/// `NIN_SELECT`: a left click, for version 4 icons.
pub const NIN_SELECT: u32 = 0x0400;

/// The callback messages a click sends, as (wparam, lparam) pairs, for an
/// icon of `version` clicked at screen point (`x`, `y`).
pub fn click_messages(icon: &Icon, right: bool, x: i32, y: i32) -> Vec<(usize, isize)> {
    let events: &[u32] = match (right, icon.version >= 4) {
        (false, true) => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        (true, true) => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        // The version is often unknown (the icon was first seen in a
        // change, not an add): the version 4 event follows too, which
        // older apps ignore and newer ones need for menus.
        (false, false) => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        (true, false) => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
    };
    events
        .iter()
        .map(|&e| {
            if icon.version >= 4 {
                let wparam = ((y as u16 as usize) << 16) | (x as u16 as usize);
                let lparam = ((icon.uid as u16 as isize) << 16) | (e as u16 as isize);
                (wparam, lparam)
            } else {
                (icon.uid as usize, e as isize)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(message: u32, hwnd: u32, uid: u32, flags: u32, icon: u32, tip: &str) -> Vec<u8> {
        let mut d = vec![0u8; O_GUID + 16 + 4];
        let put = |d: &mut Vec<u8>, at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut d, 0, SIGNATURE);
        put(&mut d, 4, message);
        put(&mut d, O_HWND, hwnd);
        put(&mut d, O_UID, uid);
        put(&mut d, O_FLAGS, flags);
        put(&mut d, O_CALLBACK, 0x8001);
        put(&mut d, O_ICON, icon);
        for (k, u) in tip.encode_utf16().enumerate() {
            d[O_TIP + k * 2..O_TIP + k * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        d
    }

    #[test]
    fn parses_an_add() {
        let c = parse(&payload(NIM_ADD, 0x1234, 7, NIF_MESSAGE | NIF_ICON | NIF_TIP, 0x55, "Volume")).unwrap();
        assert_eq!((c.message, c.hwnd, c.uid, c.icon, c.callback), (NIM_ADD, 0x1234, 7, 0x55, 0x8001));
        assert_eq!(c.tip, "Volume");
        assert_eq!(c.guid, None);
        assert!(parse(&[0u8; 16]).is_none());
        assert!(parse(&payload(NIM_ADD, 1, 1, 0, 0, "")[..12]).is_none());
    }

    #[test]
    fn add_modify_hide_delete() {
        let mut t = Tray::default();
        let all = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        assert!(t.apply(&parse(&payload(NIM_ADD, 1, 1, all, 10, "a")).unwrap()));
        assert!(!t.apply(&parse(&payload(NIM_ADD, 1, 1, all, 10, "a")).unwrap()));
        assert!(t.apply(&parse(&payload(NIM_ADD, 2, 1, all, 20, "b")).unwrap()));
        assert!(t.apply(&parse(&payload(NIM_MODIFY, 1, 1, NIF_ICON, 11, "")).unwrap()));
        assert_eq!(t.icons[0].icon, 11);
        assert_eq!(t.icons[0].tip, "a", "tip kept when not in flags");
        let mut hide = parse(&payload(NIM_MODIFY, 2, 1, NIF_STATE, 0, "")).unwrap();
        hide.state = NIS_HIDDEN;
        hide.state_mask = NIS_HIDDEN;
        t.apply(&hide);
        assert_eq!(t.visible().count(), 1);
        let mut v = parse(&payload(NIM_SETVERSION, 1, 1, 0, 0, "")).unwrap();
        v.version = 4;
        assert!(t.apply(&v));
        assert_eq!(t.icons[0].version, 4);
        assert!(t.apply(&parse(&payload(NIM_DELETE, 1, 1, 0, 0, "")).unwrap()));
        assert!(!t.apply(&parse(&payload(NIM_DELETE, 1, 1, 0, 0, "")).unwrap()));
        assert!(t.retain_alive(|h| h != 2));
        assert!(t.icons.is_empty());
    }

    #[test]
    fn a_change_with_an_icon_adds_an_unknown_entry() {
        let mut tray = Tray::default();
        let modify = parse(&payload(NIM_MODIFY, 0x10, 7, NIF_TIP, 0, "tip")).unwrap();
        assert!(!tray.apply(&modify));
        let modify = parse(&payload(NIM_MODIFY, 0x10, 7, NIF_ICON | NIF_TIP, 0x55, "tip")).unwrap();
        assert!(tray.apply(&modify));
        assert_eq!(tray.visible().count(), 1);
        assert_eq!(tray.icons[0].tip, "tip");
    }

    #[test]
    fn guid_identifies_icons() {
        let mut t = Tray::default();
        let mut a = parse(&payload(NIM_ADD, 1, 1, NIF_ICON | NIF_GUID, 5, "")).unwrap();
        a.guid = Some([9; 16]);
        assert!(t.apply(&a));
        let mut m = parse(&payload(NIM_MODIFY, 99, 42, NIF_ICON | NIF_GUID, 6, "")).unwrap();
        m.guid = Some([9; 16]);
        assert!(t.apply(&m));
        assert_eq!(t.icons[0].icon, 6);
    }

    #[test]
    fn click_messages_by_version() {
        let mut icon = Icon {
            hwnd: 1,
            uid: 3,
            guid: None,
            callback: 0x8001,
            icon: 1,
            tip: String::new(),
            hidden: false,
            version: 0,
        };
        assert_eq!(click_messages(&icon, false, 10, 20), vec![(3, 0x0201), (3, 0x0202), (3, 0x0400)]);
        icon.version = 4;
        let m = click_messages(&icon, true, 10, 20);
        assert_eq!(m.len(), 3);
        assert_eq!(m[2], ((20 << 16) | 10, (3 << 16) | 0x007B));
    }
}
