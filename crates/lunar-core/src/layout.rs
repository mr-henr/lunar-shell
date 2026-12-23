//! Dock layout with macOS-style magnification.
//!
//! Everything is computed along a single axis (the dock's main axis): X for a
//! horizontal dock, Y for a side dock. Coordinate 0 is the start of the dock
//! window.

/// Dock metrics in physical pixels (already scaled for DPI).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockMetrics {
    pub icon: f32,
    pub spacing: f32,
    pub padding: f32,
    pub max_scale: f32,
    /// Magnification reach, in icon slots on each side.
    pub range: f32,
    /// Extra room before one icon, for the divider: the icon's index (0 for
    /// none) and the width.
    pub gap: (usize, f32),
}

impl DockMetrics {
    /// Distance between the centers of two neighboring icons at rest.
    pub fn slot(&self) -> f32 {
        self.icon + self.spacing
    }

    /// Extra room before icon `i` of `n`, added up from the start.
    fn gap_before(&self, i: usize, n: usize) -> f32 {
        let (at, width) = self.gap;
        if (1..n).contains(&at) && i >= at {
            width
        } else {
            0.0
        }
    }

    /// These metrics with every icon the same distance apart, as while icons
    /// make room for a drag.
    pub fn even(&self) -> Self {
        Self { gap: (0, 0.0), ..*self }
    }

    /// Plate length without magnification.
    pub fn rest_length(&self, n: usize) -> f32 {
        if n == 0 {
            return self.padding * 2.0 + self.icon;
        }
        self.padding * 2.0 + n as f32 * self.icon + (n as f32 - 1.0) * self.spacing + self.gap_before(n, n)
    }

    /// Worst-case plate growth. The raised-cosine curve integrates to `range`
    /// slots over [-range, range].
    pub fn max_growth(&self) -> f32 {
        (self.max_scale - 1.0) * self.icon * (self.range + 1.0)
    }

    /// Window thickness: magnified icon plus room for the running indicator.
    pub fn thickness(&self) -> f32 {
        self.icon * self.max_scale + self.padding * 2.0
    }

    /// Scale of an icon whose center is `distance` pixels from the cursor.
    pub fn scale_at(&self, distance: f32) -> f32 {
        let d = distance.abs() / self.slot();
        if d >= self.range || self.max_scale <= 1.0 {
            return 1.0;
        }
        let f = ((std::f32::consts::PI * d / self.range).cos() + 1.0) / 2.0;
        1.0 + (self.max_scale - 1.0) * f
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemLayout {
    /// Icon center on the main axis.
    pub center: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DockLayout {
    pub items: Vec<ItemLayout>,
    /// Start of the glass plate on the main axis.
    pub plate_start: f32,
    pub plate_length: f32,
}

/// Corner radius of the window region around glass with corners of `radius`:
/// smaller, so that the region's stair-stepped corner stays at least a pixel
/// outside the glass's smooth one.
pub fn region_radius(radius: f32) -> f32 {
    // Between two arcs of the same corner the gap is widest on the diagonal:
    // (R - r) * (sqrt(2) - 1).
    (radius - 1.5 / (std::f32::consts::SQRT_2 - 1.0)).max(0.0)
}

/// Share of an icon's slot that takes files for the app itself.
const CORE: f32 = 0.6;

impl DockLayout {
    /// Index of the icon under `pos` (main axis), if any.
    pub fn hit(&self, pos: f32, m: &DockMetrics) -> Option<usize> {
        let half = |it: &ItemLayout| (m.icon * it.scale + m.spacing) / 2.0;
        let (first, last) = (self.items.first()?, self.items.last()?);
        if pos < first.center - half(first) || pos >= last.center + half(last) {
            return None;
        }
        // The nearest icon: the room around the divider belongs to the one
        // on each side.
        let away = |it: &ItemLayout| (pos - it.center).abs() - half(it);
        (0..self.items.len()).min_by(|&a, &b| away(&self.items[a]).total_cmp(&away(&self.items[b])))
    }

    /// Index of the icon whose middle part ([`CORE`] of its slot) is under
    /// `pos`. Files dragged there are meant for the app; nearer to the
    /// space between two icons, they are meant for a new pin.
    pub fn hit_core(&self, pos: f32, m: &DockMetrics) -> Option<usize> {
        let half = (m.icon + m.spacing) * CORE / 2.0;
        self.items.iter().position(|it| (pos - it.center).abs() <= half * it.scale)
    }
}

/// Computes position and scale of `n` icons in a window `window_len` long.
/// At rest the plate is centered; with the cursor at `cursor` the icons grow
/// and the point under the cursor stays put, as on macOS.
pub fn compute(n: usize, m: &DockMetrics, window_len: f32, cursor: Option<f32>) -> DockLayout {
    let rest_len = m.rest_length(n);
    let rest_start = ((window_len - rest_len) / 2.0).max(0.0);
    let rest_center = |i: usize| rest_start + m.padding + m.icon / 2.0 + i as f32 * m.slot() + m.gap_before(i, n);

    let Some(cursor) = cursor.filter(|_| n > 0 && m.max_scale > 1.0) else {
        return DockLayout {
            items: (0..n).map(|i| ItemLayout { center: rest_center(i), scale: 1.0 }).collect(),
            plate_start: rest_start,
            plate_length: rest_len,
        };
    };

    let scales: Vec<f32> = (0..n).map(|i| m.scale_at(cursor - rest_center(i))).collect();

    // Magnified positions from 0, one slot after another.
    let mut starts = Vec::with_capacity(n);
    let mut x = m.padding;
    for (i, s) in scales.iter().enumerate() {
        if i > 0 {
            x += m.gap_before(i, n) - m.gap_before(i - 1, n);
        }
        starts.push(x);
        x += m.icon * s + m.spacing;
    }
    let total = x - m.spacing + m.padding;

    // Where the point under the cursor lands after magnification.
    let rel = cursor - rest_start;
    let mapped = if rel <= m.padding {
        rel
    } else {
        let edge = |i: usize| m.padding + i as f32 * m.slot() + m.gap_before(i, n);
        let i = (0..n).rfind(|&i| edge(i) <= rel).unwrap_or(0);
        let u = rel - edge(i);
        if u < m.icon {
            starts[i] + u * scales[i]
        } else {
            starts[i] + m.icon * scales[i] + (u - m.icon)
        }
    };

    let mut shift = cursor - mapped;
    // Keep the plate inside the window.
    shift = shift.min(window_len - total).max(0.0_f32.min(window_len - total));
    if total <= window_len {
        shift = shift.clamp(0.0, window_len - total);
    }

    DockLayout {
        items: scales
            .iter()
            .zip(&starts)
            .map(|(s, st)| ItemLayout { center: shift + st + m.icon * s / 2.0, scale: *s })
            .collect(),
        plate_start: shift,
        plate_length: total,
    }
}

/// Where the icons sit along a full-width dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    /// All icons centered (Lunar, Windows 11).
    Center,
    /// All icons from the start, `inset` pixels in (Windows 10).
    Start { inset: f32 },
    /// The first `lead` icons at the start, the others centered on the
    /// window (Windows 10 with centered apps).
    LeadThenCenter { lead: usize, inset: f32 },
}

/// [`compute`] a group of `n` icons whose resting plate starts at `start`
/// instead of the center. Layout is the same under a shift, so the group is
/// computed centered with the cursor moved by the shift, then moved back.
fn compute_from(n: usize, m: &DockMetrics, window_len: f32, cursor: Option<f32>, start: f32) -> DockLayout {
    let centered = ((window_len - m.rest_length(n)) / 2.0).max(0.0);
    let shift = centered - start;
    let mut l = compute(n, m, window_len, cursor.map(|c| c + shift));
    for it in &mut l.items {
        it.center -= shift;
    }
    l.plate_start -= shift;
    l
}

/// [`compute`] with the icons aligned by `align`.
pub fn compute_aligned(n: usize, m: &DockMetrics, window_len: f32, cursor: Option<f32>, align: Align) -> DockLayout {
    match align {
        Align::Center => compute(n, m, window_len, cursor),
        Align::Start { inset } => compute_from(n, m, window_len, cursor, inset),
        Align::LeadThenCenter { lead, inset } if lead > 0 && lead < n => {
            let first = compute_from(lead, &m.even(), window_len, cursor, inset);
            let m = &DockMetrics { gap: (m.gap.0.saturating_sub(lead), m.gap.1), ..*m };
            let mut rest = compute(n - lead, m, window_len, cursor);
            // The centered group never slides under the lead one.
            let lead_end = first.plate_start + first.plate_length;
            let overlap = (lead_end - rest.plate_start).max(0.0);
            if overlap > 0.0 {
                rest = compute_from(n - lead, m, window_len, cursor, lead_end);
            }
            let end = (rest.plate_start + rest.plate_length).max(lead_end);
            DockLayout {
                items: first.items.into_iter().chain(rest.items).collect(),
                plate_start: first.plate_start,
                plate_length: end - first.plate_start,
            }
        }
        Align::LeadThenCenter { inset, .. } => compute_from(n, m, window_len, cursor, inset),
    }
}

/// The slot whose resting icon is nearest `pos`, among `n` icons aligned by
/// `align`: where a dragged icon would land.
pub fn slot_at_aligned(n: usize, m: &DockMetrics, window_len: f32, pos: f32, align: Align) -> usize {
    if n <= 1 {
        return 0;
    }
    let l = compute_aligned(n, m, window_len, None, align);
    l.items
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1.center - pos).abs().total_cmp(&(b.1.center - pos).abs()))
        .map_or(0, |(i, _)| i)
}

/// The slot under `pos` among `n` icons at rest in a window `window_len`
/// long, clamped to the ends: where a dragged icon would land.
pub fn slot_at(n: usize, m: &DockMetrics, window_len: f32, pos: f32) -> usize {
    if n <= 1 {
        return 0;
    }
    let start = (window_len - m.rest_length(n)) / 2.0 + m.padding + m.icon / 2.0;
    let k = ((pos - start) / m.slot()).round();
    k.clamp(0.0, (n - 1) as f32) as usize
}

/// What dropping a dragged dock icon does. Pinned icons come first, in the
/// order of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutcome {
    /// Nothing changes.
    Stay,
    /// Move pinned app `from` to pinned position `to`.
    Reorder { from: usize, to: usize },
    /// Pin the running app at pinned position `at`.
    Pin { at: usize },
    /// Remove the pinned app.
    Unpin,
    /// Move a running (unpinned) app to item position `to`; not saved.
    MoveRunning { to: usize },
}

/// Decides the outcome of dragging item `from` to slot `to`, with
/// `pinned` pinned items at the start. `pulled_out`: dropped well away
/// from the dock.
pub fn drag_outcome(pinned: usize, from: usize, to: usize, pulled_out: bool) -> DragOutcome {
    if from < pinned {
        if pulled_out {
            return DragOutcome::Unpin;
        }
        let to = to.min(pinned - 1);
        return if to == from { DragOutcome::Stay } else { DragOutcome::Reorder { from, to } };
    }
    if pulled_out || to == from {
        return DragOutcome::Stay;
    }
    // Landing in the pinned group, or right after it, pins the app.
    if to <= pinned {
        DragOutcome::Pin { at: to }
    } else {
        DragOutcome::MoveRunning { to }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_leaves_room_for_the_smooth_corner() {
        for radius in [8.0, 14.0, 18.0, 27.0] {
            let gap = (radius - region_radius(radius)) * (std::f32::consts::SQRT_2 - 1.0);
            assert!((1.0..2.0).contains(&gap), "{radius}: {gap}");
        }
        assert_eq!(region_radius(0.0), 0.0);
    }

    fn metrics() -> DockMetrics {
        DockMetrics { icon: 48.0, spacing: 6.0, padding: 8.0, max_scale: 1.6, range: 2.5, gap: (0, 0.0) }
    }

    #[test]
    fn the_divider_gets_room_of_its_own() {
        let m = DockMetrics { gap: (3, 6.0), ..metrics() };
        let w = window(&m, 5);
        let rest = compute(5, &m, w, None);
        assert!((rest.items[2].center - rest.items[1].center - m.slot()).abs() < 0.01);
        assert!((rest.items[3].center - rest.items[2].center - m.slot() - 6.0).abs() < 0.01);
        assert!((rest.plate_length - m.even().rest_length(5) - 6.0).abs() < 0.01);
        // Magnified, the same room stays and the icon under the pointer does
        // not run from it.
        for (i, it) in rest.items.iter().enumerate() {
            let l = compute(5, &m, w, Some(it.center));
            assert!((l.items[i].center - it.center).abs() < 0.5, "icon {i}");
            let edge = |k: usize, side: f32| l.items[k].center + side * m.icon * l.items[k].scale / 2.0;
            assert!((edge(3, -1.0) - edge(2, 1.0) - 12.0).abs() < 0.01);
        }
        // No dead spot around it.
        let middle = (rest.items[2].center + rest.items[3].center) / 2.0;
        assert_eq!(rest.hit(middle - 1.0, &m), Some(2));
        assert_eq!(rest.hit(middle + 1.0, &m), Some(3));
        // A gap past the ends is no gap.
        assert_eq!(compute(3, &m, w, None), compute(3, &m.even(), w, None));
    }

    fn window(m: &DockMetrics, n: usize) -> f32 {
        m.rest_length(n) + 2.0 * m.max_growth()
    }

    #[test]
    fn rest_layout_is_centered_and_unscaled() {
        let m = metrics();
        let w = window(&m, 5);
        let l = compute(5, &m, w, None);
        assert!(l.items.iter().all(|i| i.scale == 1.0));
        let left = l.plate_start;
        let right = w - (l.plate_start + l.plate_length);
        assert!((left - right).abs() < 0.01);
    }

    #[test]
    fn icon_under_cursor_gets_max_scale() {
        let m = metrics();
        let w = window(&m, 5);
        let rest = compute(5, &m, w, None);
        let c = rest.items[2].center;
        let l = compute(5, &m, w, Some(c));
        assert!((l.items[2].scale - m.max_scale).abs() < 1e-4);
        assert!(l.items[1].scale > 1.0 && l.items[1].scale < m.max_scale);
        // The icon under the cursor stays under the cursor.
        assert!((l.items[2].center - c).abs() < 0.5);
    }

    #[test]
    fn magnified_plate_fits_window() {
        let m = metrics();
        for n in [1, 3, 8, 20] {
            let w = window(&m, n);
            let rest = compute(n, &m, w, None);
            for probe in
                [rest.plate_start, rest.items[0].center, rest.items[n - 1].center, rest.plate_start + rest.plate_length]
            {
                let l = compute(n, &m, w, Some(probe));
                assert!(l.plate_start >= -0.01, "n={n} start={}", l.plate_start);
                assert!(l.plate_start + l.plate_length <= w + 0.01, "n={n}");
            }
        }
    }

    #[test]
    fn icons_never_overlap() {
        let m = metrics();
        let w = window(&m, 6);
        let rest = compute(6, &m, w, None);
        let l = compute(6, &m, w, Some(rest.items[1].center + 13.0));
        for pair in l.items.windows(2) {
            let gap = (pair[1].center - m.icon * pair[1].scale / 2.0) - (pair[0].center + m.icon * pair[0].scale / 2.0);
            assert!((gap - m.spacing).abs() < 0.01);
        }
    }

    #[test]
    fn hit_test_finds_icon() {
        let m = metrics();
        let w = window(&m, 4);
        let l = compute(4, &m, w, None);
        assert_eq!(l.hit(l.items[3].center, &m), Some(3));
        assert_eq!(l.hit(l.plate_start - 50.0, &m), None);
    }

    #[test]
    fn no_magnification_when_disabled() {
        let mut m = metrics();
        m.max_scale = 1.0;
        let w = window(&m, 3);
        let l = compute(3, &m, w, Some(w / 2.0));
        assert!(l.items.iter().all(|i| i.scale == 1.0));
    }

    #[test]
    fn slot_under_the_pointer() {
        let m = metrics();
        let w = window(&m, 5);
        let rest = compute(5, &m, w, None);
        for (k, it) in rest.items.iter().enumerate() {
            assert_eq!(slot_at(5, &m, w, it.center), k);
            assert_eq!(slot_at(5, &m, w, it.center + m.slot() * 0.4), k);
        }
        assert_eq!(slot_at(5, &m, w, -100.0), 0);
        assert_eq!(slot_at(5, &m, w, w + 100.0), 4);
        assert_eq!(slot_at(1, &m, w, 0.0), 0);
    }

    #[test]
    fn drag_outcomes() {
        use DragOutcome::*;
        // Three pinned (0..3), two running (3, 4).
        assert_eq!(drag_outcome(3, 0, 2, false), Reorder { from: 0, to: 2 });
        assert_eq!(drag_outcome(3, 0, 4, false), Reorder { from: 0, to: 2 });
        assert_eq!(drag_outcome(3, 1, 1, false), Stay);
        assert_eq!(drag_outcome(3, 1, 1, true), Unpin);
        assert_eq!(drag_outcome(3, 4, 1, false), Pin { at: 1 });
        assert_eq!(drag_outcome(3, 3, 3, false), Stay);
        assert_eq!(drag_outcome(3, 4, 3, false), Pin { at: 3 });
        assert_eq!(drag_outcome(3, 3, 4, false), MoveRunning { to: 4 });
        assert_eq!(drag_outcome(3, 4, 4, false), Stay);
        assert_eq!(drag_outcome(3, 4, 0, true), Stay);
        assert_eq!(drag_outcome(0, 1, 0, false), Pin { at: 0 });
    }

    #[test]
    fn files_go_to_an_icon_or_between_two() {
        let m = metrics();
        let l = compute(4, &m, window(&m, 4), None);
        let (a, b) = (l.items[1].center, l.items[2].center);
        assert_eq!(l.hit_core(a, &m), Some(1));
        assert_eq!(l.hit_core(a + m.slot() * 0.25, &m), Some(1));
        assert_eq!(l.hit_core((a + b) / 2.0, &m), None, "between two icons a pin gap opens");
        assert_eq!(l.hit_core(b - m.slot() * 0.25, &m), Some(2));
        assert_eq!(l.hit_core(l.plate_start - 1.0, &m), None);
        assert_eq!(compute(0, &m, 500.0, None).hit_core(250.0, &m), None);
    }

    #[test]
    fn aligned_layouts_start_or_split() {
        let m = metrics();
        let win = 1000.0;
        let start = compute_aligned(3, &m, win, None, Align::Start { inset: 4.0 });
        assert!((start.plate_start - 4.0).abs() < 0.01);
        assert!((start.items[0].center - (4.0 + m.padding + m.icon / 2.0)).abs() < 0.01);
        let split = compute_aligned(4, &m, win, None, Align::LeadThenCenter { lead: 1, inset: 0.0 });
        assert!((split.items[0].center - (m.padding + m.icon / 2.0)).abs() < 0.01);
        let rest = compute(3, &m, win, None);
        assert!((split.items[1].center - rest.items[0].center).abs() < 0.01, "the apps stay centered");
        // Magnified under the cursor, the icon under it still grows most.
        let c = split.items[2].center;
        let hover = compute_aligned(4, &m, win, Some(c), Align::LeadThenCenter { lead: 1, inset: 0.0 });
        let biggest = hover.items.iter().enumerate().max_by(|a, b| a.1.scale.total_cmp(&b.1.scale)).unwrap().0;
        assert_eq!(biggest, 2);
        let hover = compute_aligned(3, &m, win, Some(start.items[1].center), Align::Start { inset: 4.0 });
        assert!(hover.items[1].scale > hover.items[0].scale);
        assert_eq!(slot_at_aligned(4, &m, win, 0.0, Align::LeadThenCenter { lead: 1, inset: 0.0 }), 0);
        assert_eq!(slot_at_aligned(4, &m, win, rest.items[2].center, Align::LeadThenCenter { lead: 1, inset: 0.0 }), 3);
    }
}
