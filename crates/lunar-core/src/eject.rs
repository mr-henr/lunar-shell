//! Which connected devices need a safe removal, and how they are named.
//!
//! The device tree is read in `shell_win::eject`; the choices made from it
//! live here, so they are unit tested.

/// `CM_DEVCAP_REMOVABLE`: the device can be unplugged from its parent.
pub const CAP_REMOVABLE: u32 = 0x4;
/// `CM_DEVCAP_SURPRISEREMOVALOK`: it can be unplugged without a warning.
pub const CAP_SURPRISE_OK: u32 = 0x80;

/// A device in the tree that unplugs and needs a safe removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The device's handle (`DEVINST`).
    pub id: u32,
    pub parent: u32,
    pub name: String,
}

/// A disk: its place in the tree and the drive letters on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// The disk's own handle, then its parents up to the root.
    pub path: Vec<u32>,
    pub name: String,
    pub drives: Vec<char>,
    /// What unplugs to take the disk away, when it needs a safe removal
    /// (see [`unplug_point`]).
    pub unplugs: Option<Node>,
}

/// A device the user can remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub drives: Vec<char>,
}

impl Device {
    /// The name with the drive letters, such as "SanDisk Ultra (E:)".
    pub fn label(&self) -> String {
        if self.drives.is_empty() {
            return self.name.clone();
        }
        let letters: Vec<String> = self.drives.iter().map(|d| format!("{d}:")).collect();
        format!("{} ({})", self.name, letters.join(", "))
    }
}

/// Whether a device is offered by itself: it is the part that unplugs
/// (not something inside it) and Windows says it needs a safe removal.
/// Disks are asked about apart, with [`unplug_point`].
/// `required` is `DEVPKEY_Device_SafeRemovalRequired`, when it is known.
pub fn needs_removal(capabilities: u32, required: Option<bool>) -> bool {
    capabilities & CAP_REMOVABLE != 0 && required.unwrap_or(capabilities & CAP_SURPRISE_OK == 0)
}

/// Where to unplug a disk that needs a safe removal: the nearest part that
/// unplugs, from the disk up. `path` is the capabilities of the disk and
/// of each parent. A USB stick is two devices: the disk needs the care but
/// does not unplug, and its USB side unplugs but says it needs no care.
pub fn unplug_point(path: &[u32], required: bool) -> Option<usize> {
    if !required {
        return None;
    }
    path.iter().position(|capabilities| capabilities & CAP_REMOVABLE != 0)
}

/// What a check of a drive for open files found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveUse {
    /// No file is open on it.
    Free,
    /// A program has something open on it.
    Busy,
    /// Windows does not let Lunar check (some external hard disks, without
    /// administrator rights).
    Unknown,
}

/// What to do next about a removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Ask Windows to remove the device.
    Ask,
    /// Check again in a moment.
    Wait,
    /// Tell the user it is in use.
    Refuse,
}

/// The next step after checking a device's drives. `refused` says whether
/// Windows already refused this removal and `last` whether this is the last
/// check.
///
/// Windows can accept a second request while a file is still open, so a
/// request is only ever repeated when every drive was seen free again.
pub fn next_step(drives: &[DriveUse], refused: bool, last: bool) -> Step {
    if drives.contains(&DriveUse::Busy) {
        return if last { Step::Refuse } else { Step::Wait };
    }
    if refused && drives.contains(&DriveUse::Unknown) {
        return Step::Refuse;
    }
    Step::Ask
}

/// A disk's name without the words Windows adds to every one.
pub fn disk_name(name: &str) -> &str {
    let name = name.trim();
    [" USB Device", " SCSI Disk Device", " ATA Device"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name)
        .trim()
}

/// The devices to offer, in the order found. Parts right under a device
/// already offered go with it, and the device holding the `system` drive is
/// never offered.
pub fn devices(nodes: &[Node], disks: &[Disk], system: char) -> Vec<Device> {
    let system = system.to_ascii_uppercase();
    let mut all = nodes.to_vec();
    for node in disks.iter().filter_map(|d| d.unplugs.as_ref()) {
        if !all.iter().any(|n| n.id == node.id) {
            all.push(node.clone());
        }
    }
    all.iter()
        .filter(|n| !all.iter().any(|other| other.id == n.parent))
        .filter_map(|n| {
            let inside: Vec<&Disk> = disks.iter().filter(|d| d.path.contains(&n.id)).collect();
            let mut drives: Vec<char> =
                inside.iter().flat_map(|d| d.drives.iter().map(char::to_ascii_uppercase)).collect();
            drives.sort_unstable();
            drives.dedup();
            if drives.contains(&system) {
                return None;
            }
            // The disk's name says more than "USB Mass Storage Device".
            let name = match inside.as_slice() {
                [disk] if !disk_name(&disk.name).is_empty() => disk_name(&disk.name),
                _ => n.name.trim(),
            };
            Some(Device { id: n.id, name: name.to_string(), drives })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u32, parent: u32, name: &str) -> Node {
        Node { id, parent, name: name.into() }
    }

    fn disk(path: &[u32], name: &str, drives: &[char]) -> Disk {
        Disk { path: path.to_vec(), name: name.into(), drives: drives.to_vec(), unplugs: None }
    }

    #[test]
    fn a_usb_stick_is_offered_by_the_part_that_unplugs() {
        // Read from a Kingston DataTraveler 3.0: the disk (0x10) needs a
        // safe removal, its USB side (0x94) unplugs and says it needs none.
        assert!(!needs_removal(0x94, Some(false)) && !needs_removal(0x10, Some(true)));
        assert_eq!(unplug_point(&[0x10, 0x94, 0, 0], true), Some(1));
        let mut stick = disk(&[11, 10, 1], "Kingston DataTraveler 3.0 USB Device", &['E', 'F']);
        stick.unplugs = Some(node(10, 1, "USB Mass Storage Device"));
        let found = devices(&[], &[stick.clone(), stick], 'C');
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, 10);
        // Internal disks need no care, or have nothing to unplug.
        assert_eq!(unplug_point(&[0x10, 0x94], false), None);
        assert_eq!(unplug_point(&[0x10, 0, 0], true), None);
        // Behind a dock, the stick is what unplugs, not the dock.
        assert_eq!(unplug_point(&[0x10, 0x94, 0, 0x4], true), Some(1));
    }

    #[test]
    fn nothing_is_asked_while_a_file_is_open() {
        use DriveUse::*;
        for refused in [false, true] {
            assert_eq!(next_step(&[Free, Busy], refused, false), Step::Wait);
            assert_eq!(next_step(&[Unknown, Busy], refused, true), Step::Refuse);
            assert_eq!(next_step(&[Free, Free], refused, true), Step::Ask);
        }
        // Not checkable: Windows decides, and is asked only once.
        assert_eq!(next_step(&[Free, Unknown], false, false), Step::Ask);
        assert_eq!(next_step(&[Free, Unknown], true, false), Step::Refuse);
        assert_eq!(next_step(&[], false, false), Step::Ask);
    }

    #[test]
    fn only_what_unplugs_and_needs_care_is_offered() {
        assert!(needs_removal(CAP_REMOVABLE, None));
        assert!(needs_removal(CAP_REMOVABLE, Some(true)));
        // A mouse or a hub: fine to pull out.
        assert!(!needs_removal(CAP_REMOVABLE | CAP_SURPRISE_OK, None));
        assert!(!needs_removal(CAP_REMOVABLE, Some(false)));
        // A disk inside a USB case needs care, but the case is what unplugs.
        assert!(!needs_removal(0, Some(true)));
    }

    #[test]
    fn a_stick_is_named_after_its_disk_with_its_drives() {
        let nodes = [node(10, 1, "USB Mass Storage Device"), node(11, 10, "Disk drive")];
        let disks =
            [disk(&[11, 10, 1], "SanDisk Ultra USB Device", &['f', 'E']), disk(&[90, 80, 1], "Samsung SSD", &['C'])];
        let found = devices(&nodes, &disks, 'C');
        assert_eq!(found, vec![Device { id: 10, name: "SanDisk Ultra".into(), drives: vec!['E', 'F'] }]);
        assert_eq!(found[0].label(), "SanDisk Ultra (E:, F:)");
    }

    #[test]
    fn a_stick_behind_a_dock_keeps_its_own_entry() {
        let nodes = [node(5, 1, "Dock"), node(10, 7, "USB Mass Storage Device")];
        let disks = [disk(&[11, 10, 7, 5, 1], "Kingston USB Device", &['E'])];
        let found = devices(&nodes, &disks, 'C');
        assert_eq!(found.iter().map(|d| d.id).collect::<Vec<_>>(), vec![5, 10]);
    }

    #[test]
    fn the_system_drive_is_never_offered() {
        let nodes = [node(10, 1, "Hot-plug SSD")];
        assert!(devices(&nodes, &[disk(&[11, 10, 1], "SSD", &['C', 'D'])], 'c').is_empty());
    }

    #[test]
    fn card_readers_and_diskless_devices_use_their_own_name() {
        let nodes = [node(10, 1, " Card Reader "), node(20, 1, "Camera")];
        let disks = [disk(&[11, 10, 1], "SD USB Device", &['E']), disk(&[12, 10, 1], "CF USB Device", &[])];
        let labels: Vec<String> = devices(&nodes, &disks, 'C').iter().map(Device::label).collect();
        assert_eq!(labels, vec!["Card Reader (E:)", "Camera"]);
    }
}
