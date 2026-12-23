//! Window snapping: the zones of a monitor, which one the pointer or
//! Win+arrows ask for, and what is left to fill. No Windows calls, so all of
//! it is unit tested on any OS.

pub use crate::display::Bounds as Area;

impl Area {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    pub fn same_size(&self, other: &Area) -> bool {
        self.width() == other.width() && self.height() == other.height()
    }

    /// Whether every side is within `by` pixels of `other`'s.
    pub fn near(&self, other: &Area, by: i32) -> bool {
        [self.left - other.left, self.top - other.top, self.right - other.right, self.bottom - other.bottom]
            .iter()
            .all(|d| d.abs() <= by)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    TopLeft,
    BottomLeft,
    TopRight,
    BottomRight,
    /// Maximized.
    Full,
}

impl Zone {
    pub const ALL: [Zone; 7] =
        [Zone::Left, Zone::Right, Zone::TopLeft, Zone::BottomLeft, Zone::TopRight, Zone::BottomRight, Zone::Full];

    /// Where the zone is in the work area `work`.
    pub fn area(self, work: Area) -> Area {
        let (x, y) = work.center();
        let (left, right) = match self {
            Zone::Left | Zone::TopLeft | Zone::BottomLeft => (work.left, x),
            Zone::Right | Zone::TopRight | Zone::BottomRight => (x, work.right),
            Zone::Full => (work.left, work.right),
        };
        let (top, bottom) = match self {
            Zone::TopLeft | Zone::TopRight => (work.top, y),
            Zone::BottomLeft | Zone::BottomRight => (y, work.bottom),
            _ => (work.top, work.bottom),
        };
        Area { left, top, right, bottom }
    }

    fn on_left(self) -> bool {
        matches!(self, Zone::Left | Zone::TopLeft | Zone::BottomLeft)
    }

    /// The same place on the other side.
    fn mirrored(self) -> Zone {
        match self {
            Zone::Left => Zone::Right,
            Zone::Right => Zone::Left,
            Zone::TopLeft => Zone::TopRight,
            Zone::TopRight => Zone::TopLeft,
            Zone::BottomLeft => Zone::BottomRight,
            Zone::BottomRight => Zone::BottomLeft,
            Zone::Full => Zone::Full,
        }
    }

    /// The half and its two quarters, on one side.
    fn column(left: bool) -> [Zone; 3] {
        if left {
            [Zone::Left, Zone::TopLeft, Zone::BottomLeft]
        } else {
            [Zone::Right, Zone::TopRight, Zone::BottomRight]
        }
    }
}

/// The zone a window dragged to `pointer` goes to: the sides for halves,
/// their ends for quarters, the top to maximize. `edge` is how near counts.
/// Counted from the work area: while a window is dragged, Windows keeps the
/// pointer off the bars, so it never reaches the edge of the screen there.
pub fn under_pointer(pointer: (i32, i32), work: Area, edge: i32) -> Option<Zone> {
    let (x, y) = pointer;
    let end = work.height() / 5;
    let (high, low) = (y < work.top + end, y >= work.bottom - end);
    if x < work.left + edge {
        Some(if high {
            Zone::TopLeft
        } else if low {
            Zone::BottomLeft
        } else {
            Zone::Left
        })
    } else if x >= work.right - edge {
        Some(if high {
            Zone::TopRight
        } else if low {
            Zone::BottomRight
        } else {
            Zone::Right
        })
    } else if y < work.top + edge {
        Some(Zone::Full)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// What Win+arrow does to a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Snap(Zone),
    /// To this zone of the monitor on that side, if there is one.
    Cross(Arrow, Zone),
    /// Back to the size it had before.
    Restore,
    Minimize,
}

/// `now` is the window's zone, `None` when it is loose.
pub fn step(now: Option<Zone>, arrow: Arrow) -> Step {
    use Zone::*;
    let Some(zone) = now else {
        return match arrow {
            Arrow::Left => Step::Snap(Left),
            Arrow::Right => Step::Snap(Right),
            Arrow::Up => Step::Snap(Full),
            Arrow::Down => Step::Minimize,
        };
    };
    match (zone, arrow) {
        (Full, Arrow::Left) => Step::Snap(Left),
        (Full, Arrow::Right) => Step::Snap(Right),
        (Full, Arrow::Up) => Step::Snap(Full),
        (Full, Arrow::Down) => Step::Restore,
        (Left, Arrow::Right) | (Right, Arrow::Left) => Step::Restore,
        (_, Arrow::Left | Arrow::Right) if zone.on_left() == (arrow == Arrow::Left) => {
            Step::Cross(arrow, zone.mirrored())
        }
        (_, Arrow::Left | Arrow::Right) => Step::Snap(zone.mirrored()),
        (Left, Arrow::Up) => Step::Snap(TopLeft),
        (Left, Arrow::Down) => Step::Snap(BottomLeft),
        (Right, Arrow::Up) => Step::Snap(TopRight),
        (Right, Arrow::Down) => Step::Snap(BottomRight),
        (TopLeft | TopRight, Arrow::Up) => Step::Snap(Full),
        (TopLeft, Arrow::Down) | (BottomLeft, Arrow::Up) => Step::Snap(Left),
        (TopRight, Arrow::Down) | (BottomRight, Arrow::Up) => Step::Snap(Right),
        (BottomLeft | BottomRight, Arrow::Down) => Step::Minimize,
    }
}

/// The zone still empty beside windows in `taken`, the last placed first:
/// the rest of its own side, then the other side.
pub fn to_fill(taken: &[Zone]) -> Option<Zone> {
    let last = *taken.first()?;
    if taken.contains(&Zone::Full) {
        return None;
    }
    [last.on_left(), !last.on_left()].into_iter().find_map(|left| {
        let [half, top, bottom] = Zone::column(left);
        match (taken.contains(&half), taken.contains(&top), taken.contains(&bottom)) {
            (true, ..) | (_, true, true) => None,
            (_, true, false) => Some(bottom),
            (_, false, true) => Some(top),
            _ => Some(half),
        }
    })
}

/// Where a snapped window dragged away goes with the size it had before:
/// under the pointer, at the same share of its width.
pub fn loosened(now: Area, before: Area, pointer: (i32, i32)) -> Area {
    let share = f64::from(pointer.0 - now.left) / f64::from(now.width().max(1));
    let left = pointer.0 - (share.clamp(0.0, 1.0) * f64::from(before.width())).round() as i32;
    Area { left, top: now.top, right: left + before.width(), bottom: now.top + before.height() }
}

/// The size a window without a remembered one gets: two thirds of the work
/// area, in its middle.
pub fn default_area(work: Area) -> Area {
    let (w, h) = (work.width() * 2 / 3, work.height() * 2 / 3);
    let (x, y) = work.center();
    Area { left: x - w / 2, top: y - h / 2, right: x - w / 2 + w, bottom: y - h / 2 + h }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Area = Area { left: 0, top: 32, right: 1367, bottom: 768 };
    const MONITOR: Area = Area { left: 0, top: 0, right: 1367, bottom: 768 };

    #[test]
    fn zones_cover_the_work_area_without_gaps() {
        let a = |z: Zone| z.area(WORK);
        assert_eq!(a(Zone::Full), WORK);
        assert_eq!(a(Zone::Left).right, a(Zone::Right).left);
        assert_eq!((a(Zone::Left).left, a(Zone::Right).right), (0, 1367));
        assert_eq!(a(Zone::TopLeft).bottom, a(Zone::BottomLeft).top);
        assert_eq!(a(Zone::TopRight).left, a(Zone::Right).left);
        assert_eq!(a(Zone::BottomRight).bottom, WORK.bottom);
    }

    #[test]
    fn the_pointer_picks_a_zone_at_the_edges_only() {
        let at = |x, y| under_pointer((x, y), MONITOR, 8);
        assert_eq!(at(3, 400), Some(Zone::Left));
        assert_eq!(at(1366, 400), Some(Zone::Right));
        assert_eq!(at(0, 0), Some(Zone::TopLeft));
        assert_eq!(at(1366, 767), Some(Zone::BottomRight));
        assert_eq!(at(700, 2), Some(Zone::Full));
        assert_eq!(at(700, 767), None, "the dock's edge");
        assert_eq!(at(9, 400), None);
        // Below a top bar, the pointer stops at the end of the bar.
        let below = Area { left: 0, top: 30, right: 1920, bottom: 1080 };
        assert_eq!(under_pointer((960, 30), below, 6), Some(Zone::Full));
        assert_eq!(under_pointer((960, 0), below, 6), Some(Zone::Full));
        assert_eq!(under_pointer((960, 42), below, 6), None);
        // A monitor to the left has its own edges.
        let second = Area { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert_eq!(under_pointer((-1, 500), second, 8), Some(Zone::Right));
    }

    #[test]
    fn arrows_walk_the_zones() {
        use Arrow::*;
        assert_eq!(step(None, Left), Step::Snap(Zone::Left));
        assert_eq!(step(None, Up), Step::Snap(Zone::Full));
        assert_eq!(step(None, Down), Step::Minimize);
        assert_eq!(step(Some(Zone::Left), Up), Step::Snap(Zone::TopLeft));
        assert_eq!(step(Some(Zone::Left), Right), Step::Restore);
        assert_eq!(step(Some(Zone::Left), Left), Step::Cross(Left, Zone::Right));
        assert_eq!(step(Some(Zone::TopLeft), Right), Step::Snap(Zone::TopRight));
        assert_eq!(step(Some(Zone::TopRight), Right), Step::Cross(Right, Zone::TopLeft));
        assert_eq!(step(Some(Zone::BottomRight), Up), Step::Snap(Zone::Right));
        assert_eq!(step(Some(Zone::BottomRight), Down), Step::Minimize);
        assert_eq!(step(Some(Zone::Full), Down), Step::Restore);
        assert_eq!(step(Some(Zone::TopRight), Up), Step::Snap(Zone::Full));
    }

    #[test]
    fn what_is_left_to_fill() {
        use Zone::*;
        assert_eq!(to_fill(&[Left]), Some(Right));
        assert_eq!(to_fill(&[Left, Right]), None);
        assert_eq!(to_fill(&[TopRight]), Some(BottomRight));
        assert_eq!(to_fill(&[TopRight, BottomRight]), Some(Left));
        assert_eq!(to_fill(&[TopRight, BottomRight, TopLeft]), Some(BottomLeft));
        assert_eq!(to_fill(&[Left, TopRight]), Some(BottomRight));
        assert_eq!(to_fill(&[Full]), None);
        assert_eq!(to_fill(&[Left, Full]), None);
        assert_eq!(to_fill(&[]), None);
    }

    #[test]
    fn a_window_dragged_away_gets_its_size_back_under_the_pointer() {
        let half = Area { left: 100, top: 50, right: 900, bottom: 700 };
        let before = Area { left: 5, top: 5, right: 405, bottom: 305 };
        let got = loosened(half, before, (700, 60));
        assert_eq!(got, Area { left: 400, top: 50, right: 800, bottom: 350 });
        assert!(got.same_size(&before));
        assert!(default_area(WORK).left > WORK.left && default_area(WORK).bottom < WORK.bottom);
        assert!(half.near(&Area { left: 102, ..half }, 2) && !half.near(&Area { left: 103, ..half }, 2));
    }
}
