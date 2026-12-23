//! Bluetooth devices, apart from Windows: which entries are the same
//! device, what kind of device it is, and which notifications offer to pair
//! one.

/// The kind of a device, for its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    Computer,
    Phone,
    Audio,
    Keyboard,
    Mouse,
    Gamepad,
    Watch,
    #[default]
    Other,
}

impl Kind {
    /// From a classic device's Class of Device: its major and minor class.
    pub fn from_class(major: i32, minor: i32) -> Self {
        match (major, minor) {
            (1, _) => Kind::Computer,
            (2, _) => Kind::Phone,
            (4, _) => Kind::Audio,
            // Bits 4 and 5 say keyboard and pointer, the low ones the rest.
            (5, m) if m & 0x10 != 0 => Kind::Keyboard,
            (5, m) if m & 0x20 != 0 => Kind::Mouse,
            (5, 1 | 2) => Kind::Gamepad,
            (7, _) => Kind::Watch,
            _ => Kind::Other,
        }
    }

    /// From a Low Energy device's appearance: its category and subcategory.
    pub fn from_appearance(category: u16, sub: u16) -> Self {
        match (category, sub) {
            (1, _) => Kind::Phone,
            (2, _) => Kind::Computer,
            (3, _) => Kind::Watch,
            (15, 1) => Kind::Keyboard,
            (15, 2) => Kind::Mouse,
            (15, 3 | 4) => Kind::Gamepad,
            // Audio sink, audio source and wearable audio.
            (0x21 | 0x22 | 0x25, _) => Kind::Audio,
            _ => Kind::Other,
        }
    }
}

/// A paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    /// Battery percent, for devices that report it.
    pub battery: Option<u8>,
    pub kind: Kind,
    /// Windows' ids of it: one for each radio (classic, Low Energy).
    pub ids: Vec<String>,
}

/// The device's address in a Windows id such as
/// `Bluetooth#Bluetooth<this PC>-<device>`.
fn address(id: &str) -> &str {
    id.rsplit_once('-').map_or(id, |(_, a)| a)
}

fn low_energy(id: &str) -> bool {
    id.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("BluetoothLE"))
}

/// Whether two ids belong to one device: the same address, or one name on
/// both radios. Two devices of one model on the same radio stay apart, so
/// that removing one never removes the other.
pub fn same_device(a: (&str, &str), b: (&str, &str)) -> bool {
    let ((name_a, id_a), (name_b, id_b)) = (a, b);
    address(id_a).eq_ignore_ascii_case(address(id_b)) || (name_a == name_b && low_energy(id_a) != low_energy(id_b))
}

/// Adds a device to the list, or merges it into its other radio's entry.
pub fn add(list: &mut Vec<Device>, mut device: Device) {
    device.name = device.name.trim().to_string();
    if device.name.is_empty() {
        return;
    }
    let same = |d: &&mut Device| {
        let all = |f: &dyn Fn(&str, &str) -> bool| d.ids.iter().any(|a| device.ids.iter().any(|b| f(a, b)));
        all(&|a, b| address(a).eq_ignore_ascii_case(address(b)))
            || (d.name == device.name
                && d.ids.iter().all(|a| device.ids.iter().all(|b| low_energy(a) != low_energy(b))))
    };
    match list.iter_mut().find(same) {
        Some(d) => {
            d.connected |= device.connected;
            if d.kind == Kind::Other {
                d.kind = device.kind;
            }
            d.ids.extend(device.ids);
        }
        None => list.push(device),
    }
}

/// Whether a notification is Windows' own about a Bluetooth device nearby
/// ("New Bluetooth mouse found"). Windows sends those as system toasts, not
/// under an app; which text or id each version uses is not documented, so
/// either one may mention Bluetooth.
pub fn is_pairing_notice(app_id: &str, title: &str, body: &str) -> bool {
    let id = app_id.to_lowercase();
    let Some(sender) = id.strip_prefix("windows.systemtoast.") else { return false };
    ["bth", "bluetooth", "quickpair"].iter().any(|k| sender.contains(k))
        || format!("{title} {body}").to_lowercase().contains("bluetooth")
}

/// Words Windows itself writes in those notifications: a device nearby that
/// calls itself "Mouse" must not be taken for the one being offered.
const GENERIC: [&str; 22] = [
    "bluetooth",
    "new",
    "novo",
    "nova",
    "device",
    "dispositivo",
    "mouse",
    "keyboard",
    "teclado",
    "headset",
    "headphones",
    "fone",
    "fones",
    "ouvido",
    "de",
    "speaker",
    "audio",
    "áudio",
    "phone",
    "pen",
    "found",
    "connect",
];

/// The device among `names` that a notification's text is about: the
/// longest name in it. `None` when no name is there, or two fit as well.
pub fn named_in(text: &str, names: &[String]) -> Option<usize> {
    let text = text.to_lowercase();
    let whole = |name: &str| {
        text.match_indices(name).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + name.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    };
    let mut best: Option<(usize, usize)> = None;
    let mut tie = false;
    for (i, name) in names.iter().enumerate() {
        let name = name.trim().to_lowercase();
        if name.chars().count() < 2 || name.split_whitespace().all(|w| GENERIC.contains(&w)) || !whole(&name) {
            continue;
        }
        match best {
            Some((len, _)) if len > name.len() => {}
            Some((len, _)) if len == name.len() => tie = true,
            _ => (best, tie) = (Some((name.len(), i)), false),
        }
    }
    best.filter(|_| !tie).map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC: &str = "Bluetooth#Bluetooth00:11:22:33:44:55-aa:bb:cc:dd:ee:01";
    const LE_SAME: &str = "BluetoothLE#BluetoothLE00:11:22:33:44:55-AA:BB:CC:DD:EE:01";
    const LE_OTHER: &str = "BluetoothLE#BluetoothLE00:11:22:33:44:55-aa:bb:cc:dd:ee:02";
    const LE_THIRD: &str = "BluetoothLE#BluetoothLE00:11:22:33:44:55-aa:bb:cc:dd:ee:03";

    fn dev(name: &str, id: &str, connected: bool) -> Device {
        Device { name: name.into(), connected, battery: None, kind: Kind::Other, ids: vec![id.into()] }
    }

    #[test]
    fn both_radios_of_a_device_are_one_entry() {
        let mut list = Vec::new();
        add(&mut list, dev("M10", CLASSIC, false));
        add(&mut list, dev("M10 LE", LE_SAME, true));
        add(&mut list, dev(" ", LE_OTHER, true));
        assert_eq!(list.len(), 1);
        assert!(list[0].connected);
        assert_eq!(list[0].ids, [CLASSIC, LE_SAME]);
        // Another address for Low Energy, but the same name.
        let mut list = Vec::new();
        add(&mut list, dev("M10", CLASSIC, false));
        add(&mut list, dev("M10", LE_OTHER, false));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn two_devices_of_one_model_stay_apart() {
        let mut list = Vec::new();
        add(&mut list, dev("Mouse X", LE_OTHER, false));
        add(&mut list, dev("Mouse X", LE_THIRD, false));
        assert_eq!(list.len(), 2);
        assert!(!same_device(("Mouse X", LE_OTHER), ("Mouse X", LE_THIRD)));
        assert!(same_device(("M10", CLASSIC), ("M10", LE_OTHER)));
        assert!(same_device(("a", CLASSIC), ("b", LE_SAME)));
    }

    #[test]
    fn kinds() {
        assert_eq!(Kind::from_class(4, 6), Kind::Audio);
        assert_eq!(Kind::from_class(5, 0x10), Kind::Keyboard);
        assert_eq!(Kind::from_class(5, 0x20), Kind::Mouse);
        assert_eq!(Kind::from_class(5, 2), Kind::Gamepad);
        assert_eq!(Kind::from_class(0, 0), Kind::Other);
        assert_eq!(Kind::from_appearance(15, 2), Kind::Mouse);
        assert_eq!(Kind::from_appearance(0x25, 1), Kind::Audio);
    }

    #[test]
    fn pairing_notices_come_from_windows_only() {
        assert!(is_pairing_notice("Windows.SystemToast.BthQuickPair", "X", ""));
        assert!(is_pairing_notice("Windows.SystemToast.Other", "Novo mouse Bluetooth encontrado", ""));
        assert!(!is_pairing_notice("Windows.SystemToast.Other", "Update ready", ""));
        assert!(!is_pairing_notice("Some.App!App", "New Bluetooth mouse found", ""));
    }

    #[test]
    fn the_device_in_a_notice() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let text = "New Bluetooth mouse found\nConnect to M10 Pro?";
        assert_eq!(named_in(text, &names(&["M10", "TV", "m10 pro"])), Some(2));
        // Nothing there, part of a word, or a name made of Windows' own words.
        assert_eq!(named_in(text, &names(&["M1", "Onn", "Mouse", "Bluetooth Mouse"])), None);
        // Two devices with that name: the person picks.
        assert_eq!(named_in(text, &names(&["M10 Pro", "M10 Pro"])), None);
        assert_eq!(named_in(text, &[]), None);
    }
}
