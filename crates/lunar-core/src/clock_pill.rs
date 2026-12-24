//! Sizes of the island when it wraps the top bar's clock: two wings of the
//! same width, so the clock keeps the exact center of the screen, inside a
//! ring that shows how much has played. All in pixels, free of Windows.

/// Share of the track already played, 0 to 1. Players that give no length
/// (a radio, a live stream) get the whole ring.
pub fn played(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 1.0;
    }
    (position_ms as f64 / duration_ms as f64).clamp(0.0, 1.0) as f32
}

/// Height of the pill in a bar `bar` tall, with `margin` above and below.
/// None is left when the bar goes away before its clock does.
pub fn height(bar: f32, margin: f32) -> f32 {
    (bar - 2.0 * margin).max(0.0)
}

/// Width of both wings: the wider content decides, at least `least`, and no
/// more than the `room` left beside the clock.
pub fn wing(left: f32, right: f32, least: f32, room: f32) -> f32 {
    left.max(right).min(room).max(least).ceil()
}

/// Width kept for a clock `now` pixels wide, in steps of `step`. Digits
/// differ in width, so a clock with seconds changes size all the time; the
/// room already kept (`before`) stays while it fits and is not far too wide.
pub fn steady(before: f32, now: f32, step: f32) -> f32 {
    if now <= before && before - now < 2.0 * step {
        return before;
    }
    (now / step).ceil() * step
}

/// Space free on the narrower side of a center group that spans `from` to
/// `to`, between items that end at `left` and start again at `right`.
pub fn room(from: f32, to: f32, left: f32, right: f32) -> f32 {
    (from - left).min(right - to).max(0.0)
}

/// Where the ring starts on the outline of a pill `w` by `h`, as a share of
/// that outline: at the middle of the top edge. The outline itself starts
/// where the top edge leaves the left corner.
pub fn ring_start(w: f32, h: f32) -> f32 {
    let r = h.min(w) / 2.0;
    let straight = (w - 2.0 * r).max(0.0);
    let outline = 2.0 * straight + std::f32::consts::TAU * r;
    if outline <= 0.0 {
        return 0.0;
    }
    straight / 2.0 / outline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_follows_the_track() {
        assert_eq!(played(0, 200_000), 0.0);
        assert_eq!(played(50_000, 200_000), 0.25);
        // Players report a position past the end now and then.
        assert_eq!(played(210_000, 200_000), 1.0);
    }

    #[test]
    fn a_live_stream_lights_the_whole_ring() {
        assert_eq!(played(0, 0), 1.0);
        assert_eq!(played(90_000, 0), 1.0);
    }

    #[test]
    fn no_bar_leaves_no_height() {
        assert_eq!(height(30.0, 3.0), 24.0);
        assert_eq!(height(0.0, 3.0), 0.0);
    }

    #[test]
    fn both_wings_take_the_wider_side() {
        assert_eq!(wing(120.0, 60.0, 34.0, 400.0), 120.0);
        assert_eq!(wing(20.0, 60.2, 34.0, 400.0), 61.0);
        assert_eq!(wing(10.0, 12.0, 34.0, 400.0), 34.0);
    }

    #[test]
    fn wings_stop_before_the_items_beside_them() {
        assert_eq!(wing(180.0, 90.0, 34.0, 140.0), 140.0);
        // Never narrower than the picture and the waves need.
        assert_eq!(wing(180.0, 90.0, 34.0, 10.0), 34.0);
        assert_eq!(room(900.0, 1020.0, 300.0, 1500.0), 480.0);
        assert_eq!(room(900.0, 1020.0, 950.0, 1500.0), 0.0);
    }

    #[test]
    fn seconds_do_not_shake_the_pill() {
        let first = steady(0.0, 121.0, 8.0);
        assert_eq!(first, 128.0);
        for width in [118.0, 124.5, 127.9, 116.0] {
            assert_eq!(steady(first, width, 8.0), first);
        }
        assert_eq!(steady(first, 131.0, 8.0), 136.0);
        // A shorter clock (the date turned off) gives the space back.
        assert_eq!(steady(first, 60.0, 8.0), 64.0);
    }

    #[test]
    fn the_ring_starts_at_the_top_middle() {
        // A circle's outline already starts there.
        assert_eq!(ring_start(24.0, 24.0), 0.0);
        let (w, h) = (200.0_f32, 24.0_f32);
        let outline = 2.0 * (w - h) + std::f32::consts::PI * h;
        assert!((ring_start(w, h) * outline - (w - h) / 2.0).abs() < 0.001);
        assert_eq!(ring_start(0.0, 0.0), 0.0);
    }
}
