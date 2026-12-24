//! Moving a selection over boxes on a panel with the arrow keys and Tab.

/// Left, top, right and bottom of a box.
pub type Area = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// How much a step sideways costs next to a step ahead.
const SIDEWAYS: f32 = 2.5;

/// The box an arrow key goes to from `areas[from]`: the nearest one ahead,
/// those in line with it first. `None` when there is nothing that way.
pub fn towards(areas: &[Area], from: usize, direction: Direction) -> Option<usize> {
    let (l, t, r, b) = *areas.get(from)?;
    let center = |a: &Area| ((a.0 + a.2) / 2.0, (a.1 + a.3) / 2.0);
    let (cx, cy) = center(&(l, t, r, b));
    let mut best: Option<(f32, usize)> = None;
    for (i, a) in areas.iter().enumerate() {
        let (x, y) = center(a);
        // How far ahead the box starts, and the gap between the two across
        // that direction (none when they overlap).
        let (forward, ahead, across) = match direction {
            Direction::Right => (x > cx, a.0 - r, gap(t, b, a.1, a.3)),
            Direction::Left => (x < cx, l - a.2, gap(t, b, a.1, a.3)),
            Direction::Down => (y > cy, a.1 - b, gap(l, r, a.0, a.2)),
            Direction::Up => (y < cy, t - a.3, gap(l, r, a.0, a.2)),
        };
        // A box beside this one is not ahead of it, however tall.
        let size = match direction {
            Direction::Left | Direction::Right => (r - l).min(a.2 - a.0),
            Direction::Up | Direction::Down => (b - t).min(a.3 - a.1),
        };
        let inside = |a: &Area, b: &Area| a.0 >= b.0 && a.1 >= b.1 && a.2 <= b.2 && a.3 <= b.3;
        let nested = inside(a, &areas[from]) || inside(&areas[from], a);
        if i == from || !forward || (ahead < -size / 2.0 && !nested) {
            continue;
        }
        let drift = match direction {
            Direction::Left | Direction::Right => (y - cy).abs(),
            Direction::Up | Direction::Down => (x - cx).abs(),
        };
        // The distance between centers only settles a tie.
        let cost = ahead.max(0.0) + across * SIDEWAYS + drift * 0.1 + (x - cx).abs().max((y - cy).abs()) * 0.01;
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The space between two spans, 0 when they overlap.
fn gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (b0 - a1).max(a0 - b1).max(0.0)
}

/// The first box of the next group after `groups[from]`'s, in the order the
/// groups first appear, around the end: where Tab goes. `None` with a single
/// group.
pub fn next_group(groups: &[u8], from: Option<usize>, back: bool) -> Option<usize> {
    let mut order: Vec<u8> = Vec::new();
    for g in groups {
        if !order.contains(g) {
            order.push(*g);
        }
    }
    let n = order.len();
    let now = from.and_then(|i| groups.get(i)).and_then(|g| order.iter().position(|o| o == g));
    let next = match (now, back) {
        _ if n == 0 => return None,
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(_), _) if n == 1 => return None,
        (Some(k), false) => (k + 1) % n,
        (Some(k), true) => (k + n - 1) % n,
    };
    groups.iter().position(|g| *g == order[next])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three columns by two rows of tiles, and a wide button below.
    fn grid() -> Vec<Area> {
        let mut areas: Vec<Area> = (0..6)
            .map(|i| {
                let (x, y) = ((i % 3) as f32 * 110.0, (i / 3) as f32 * 60.0);
                (x, y, x + 100.0, y + 50.0)
            })
            .collect();
        areas.push((0.0, 130.0, 80.0, 150.0));
        areas
    }

    #[test]
    fn arrows_follow_rows_and_columns() {
        let g = grid();
        use Direction::*;
        assert_eq!(towards(&g, 0, Right), Some(1));
        assert_eq!(towards(&g, 1, Left), Some(0));
        assert_eq!(towards(&g, 1, Down), Some(4));
        assert_eq!(towards(&g, 4, Up), Some(1));
        assert_eq!(towards(&g, 2, Right), None);
        assert_eq!(towards(&g, 0, Up), None);
        assert_eq!(towards(&g, 5, Down), Some(6), "the only thing below");
        assert_eq!(towards(&g, 6, Up), Some(3));
        assert_eq!(towards(&g, 9, Up), None);
    }

    #[test]
    fn a_button_inside_a_tile_is_reached_sideways() {
        // A tile and the arrow at its right end.
        let areas = [(0.0, 0.0, 140.0, 50.0), (110.0, 0.0, 140.0, 50.0), (150.0, 0.0, 290.0, 50.0)];
        assert_eq!(towards(&areas, 0, Direction::Right), Some(1));
        assert_eq!(towards(&areas, 1, Direction::Right), Some(2));
        assert_eq!(towards(&areas, 2, Direction::Left), Some(1));
        assert_eq!(towards(&areas, 1, Direction::Left), Some(0));
    }

    #[test]
    fn tab_goes_from_group_to_group() {
        let groups = [0, 1, 1, 2, 2, 0];
        assert_eq!(next_group(&groups, None, false), Some(0));
        assert_eq!(next_group(&groups, Some(0), false), Some(1));
        assert_eq!(next_group(&groups, Some(2), false), Some(3));
        assert_eq!(next_group(&groups, Some(4), false), Some(0));
        assert_eq!(next_group(&groups, Some(0), true), Some(3));
        assert_eq!(next_group(&groups, None, true), Some(3));
        assert_eq!(next_group(&[4, 4], Some(1), false), None);
        assert_eq!(next_group(&[], None, false), None);
    }
}
