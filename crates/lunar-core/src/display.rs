//! Choosing the monitor that holds the dock, the top bar and the island.
//!
//! Monitors are numbered from 1, left to right (then top to bottom), the
//! way people point at them on the desk. Display 0 means the primary one.

/// A monitor's bounds in virtual-screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Monitor indices in user order: by left edge, then by top edge.
pub fn user_order(monitors: &[Bounds]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..monitors.len()).collect();
    order.sort_by_key(|&i| (monitors[i].left, monitors[i].top));
    order
}

/// Index of the monitor for setting `display`: 0 is `primary`, N is the
/// Nth monitor in [`user_order`]. A number past the connected monitors
/// falls back to the primary one, so unplugging a screen never loses the
/// dock.
pub fn pick(monitors: &[Bounds], primary: usize, display: u32) -> usize {
    if display == 0 {
        return primary;
    }
    user_order(monitors).get(display as usize - 1).copied().unwrap_or(primary)
}

/// Whether the work area keeps a top bar `thickness` pixels tall free:
/// maximized windows then start below it. One pixel of rounding is allowed.
/// Another AppBar above the bar only moves the work area further down.
pub fn top_reserved(monitor: Bounds, work: Bounds, thickness: i32) -> bool {
    thickness <= 0 || work.top >= monitor.top + thickness - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(left: i32, top: i32, w: i32, h: i32) -> Bounds {
        Bounds { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn numbers_left_to_right() {
        // Primary in the middle, one on each side, enumerated out of order.
        let mons = [b(0, 0, 1920, 1080), b(1920, 0, 2560, 1440), b(-1280, 200, 1280, 1024)];
        assert_eq!(user_order(&mons), vec![2, 0, 1]);
        assert_eq!(pick(&mons, 0, 0), 0);
        assert_eq!(pick(&mons, 0, 1), 2);
        assert_eq!(pick(&mons, 0, 2), 0);
        assert_eq!(pick(&mons, 0, 3), 1);
    }

    #[test]
    fn missing_display_falls_back_to_primary() {
        let mons = [b(0, 0, 1920, 1080)];
        assert_eq!(pick(&mons, 0, 2), 0);
        assert_eq!(pick(&[], 0, 0), 0);
    }

    #[test]
    fn stacked_monitors_order_top_to_bottom() {
        let mons = [b(0, 1080, 1920, 1080), b(0, 0, 1920, 1080)];
        assert_eq!(user_order(&mons), vec![1, 0]);
    }

    #[test]
    fn top_bar_space_is_checked_against_the_work_area() {
        let mon = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
        let work = |top| Bounds { left: 0, top, right: 1920, bottom: 1080 };
        // Reserved: windows start below the 32 px bar.
        assert!(top_reserved(mon, work(32), 32));
        assert!(top_reserved(mon, work(31), 32));
        // Lost: maximized windows go under the bar.
        assert!(!top_reserved(mon, work(0), 32));
        // Another AppBar above ours: still free.
        assert!(top_reserved(mon, work(64), 32));
        // No bar height: nothing to keep.
        assert!(top_reserved(mon, work(0), 0));
        // A second monitor above the first.
        let upper = Bounds { left: 0, top: -1080, right: 1920, bottom: 0 };
        assert!(top_reserved(upper, Bounds { top: -1048, ..upper }, 32));
        assert!(!top_reserved(upper, upper, 32));
    }
}
