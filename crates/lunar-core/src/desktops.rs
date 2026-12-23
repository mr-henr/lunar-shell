//! Windows' virtual desktops, as the registry lists them, and how the task
//! view (Win+Tab) walks between their buttons and the window cards.

use crate::switcher::{Action, Grid};

/// A desktop's id: a GUID in its binary form.
pub type Id = [u8; 16];

/// The desktops from left to right and the one in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desktops {
    pub ids: Vec<Id>,
    pub current: usize,
}

impl Desktops {
    /// From the registry's list (16 bytes each) and current id. With only
    /// one desktop Windows may write neither.
    pub fn parse(list: &[u8], current: &[u8]) -> Self {
        let mut ids: Vec<Id> = list.chunks_exact(16).filter_map(|c| c.try_into().ok()).collect();
        if ids.is_empty() {
            ids.push(current.try_into().unwrap_or_default());
        }
        let current = ids.iter().position(|id| id == current).unwrap_or(0);
        Self { ids, current }
    }

    /// How many desktops to move, to the right when positive.
    pub fn distance(&self, to: usize) -> isize {
        to.min(self.ids.len() - 1) as isize - self.current as isize
    }

    /// The moves to close desktop `i`: how far to go to it first and, once it
    /// is closed, to come back to the desktop in use. Closing one lands on
    /// the desktop to its left, or on the next one for the first.
    pub fn close_moves(&self, i: usize) -> (isize, isize) {
        let to = self.distance(i);
        if to == 0 {
            return (0, 0);
        }
        let home = self.current - usize::from(i < self.current);
        (to, home as isize - i.saturating_sub(1) as isize)
    }
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, as registry keys spell it.
pub fn braced(id: &Id) -> String {
    let hex = |range: &[u8]| range.iter().map(|b| format!("{b:02X}")).collect::<String>();
    let swapped =
        |range: std::ops::Range<usize>| id[range].iter().rev().map(|b| format!("{b:02X}")).collect::<String>();
    format!("{{{}-{}-{}-{}-{}}}", swapped(0..4), swapped(4..6), swapped(6..8), hex(&id[8..10]), hex(&id[10..16]))
}

/// What is chosen in the task view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Card(usize),
    /// A desktop's button; the last one makes a new desktop.
    Tab(usize),
}

/// Where `action` leads: the buttons are a row above the cards. `home` is
/// the button of the desktop in use.
pub fn walk(grid: &Grid, tabs: usize, home: usize, from: Spot, action: Action) -> Spot {
    match (from, action) {
        (Spot::Tab(i), Action::Next | Action::Right) => Spot::Tab((i + 1) % tabs.max(1)),
        (Spot::Tab(i), Action::Previous | Action::Left) => Spot::Tab((i + tabs.max(1) - 1) % tabs.max(1)),
        (Spot::Tab(_), Action::Down) if grid.count > 0 => Spot::Card(0),
        (Spot::Card(i), Action::Up) if i < grid.columns && tabs > 0 => Spot::Tab(home.min(tabs - 1)),
        (Spot::Card(i), _) => Spot::Card(grid.step(i, action)),
        (tab, _) => tab,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        [n; 16]
    }

    #[test]
    fn the_registry_list() {
        let list = [id(1), id(2), id(3)].concat();
        let d = Desktops::parse(&list, &id(2));
        assert_eq!((d.ids.len(), d.current), (3, 1));
        assert_eq!((d.distance(0), d.distance(2), d.distance(1), d.distance(9)), (-1, 1, 0, 1));
        // Closing one: the desktop in use stays in use.
        let at = |current| Desktops { current, ..d.clone() };
        assert_eq!((at(1).close_moves(0), at(1).close_moves(1), at(1).close_moves(2)), ((-1, 0), (0, 0), (1, 0)));
        assert_eq!((at(2).close_moves(0), at(0).close_moves(2)), ((-2, 1), (2, -1)));
        // An id Windows no longer lists, or none at all.
        assert_eq!(Desktops::parse(&list, &id(9)).current, 0);
        assert_eq!(Desktops::parse(&[], &[]), Desktops { ids: vec![id(0)], current: 0 });
        assert_eq!(Desktops::parse(&[], &id(4)).ids, [id(4)]);
    }

    #[test]
    fn ids_are_spelled_as_registry_keys() {
        let bytes = [0xFF, 0xAE, 0x73, 0x08, 0xA1, 0xB2, 0xC3, 0x4D, 0x80, 0x01, 1, 2, 3, 4, 5, 6];
        assert_eq!(braced(&bytes), "{0873AEFF-B2A1-4DC3-8001-010203040506}");
    }

    #[test]
    fn keys_walk_between_desktops_and_windows() {
        let g = Grid { count: 5, columns: 3, thumb: (120.0, 72.0) };
        let go = |from, action| walk(&g, 3, 1, from, action);
        assert_eq!(go(Spot::Card(2), Action::Up), Spot::Tab(1));
        assert_eq!(go(Spot::Card(4), Action::Up), Spot::Card(1));
        assert_eq!(go(Spot::Tab(2), Action::Right), Spot::Tab(0));
        assert_eq!(go(Spot::Tab(0), Action::Left), Spot::Tab(2));
        assert_eq!(go(Spot::Tab(2), Action::Down), Spot::Card(0));
        assert_eq!(go(Spot::Tab(2), Action::Up), Spot::Tab(2));
        assert_eq!(go(Spot::Card(4), Action::Next), Spot::Card(0));
        let empty = Grid { count: 0, columns: 1, thumb: (272.0, 163.0) };
        assert_eq!(walk(&empty, 2, 0, Spot::Tab(0), Action::Down), Spot::Tab(0));
    }
}
