//! Store app icons on Windows 10 come as a tile: a small logo in the middle
//! of a square of the app's color. [`unplate`] crops such a tile around the
//! logo and rounds its corners, so the logo fills the icon like a program's.

/// Pixels in BGRA order, premultiplied alpha, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Share of the cropped icon the logo spans.
const LOGO_SHARE: f32 = 0.66;
/// A tile whose logo spans more than this share needs no crop.
const SMALL_LOGO: f32 = 0.6;
/// Color distance (sum over B, G, R) still counted as the plate.
const TOLERANCE: u32 = 36;
/// Corner radius of the cropped tile, as a share of its side.
const RADIUS: f32 = 0.22;

/// The cropped tile, or `None` when `px` is not a plated logo (corners not
/// opaque and alike, or the logo already large).
pub fn unplate(px: &Pixels) -> Option<Pixels> {
    let (w, h) = (px.width as usize, px.height as usize);
    if w < 8 || h < 8 || px.bgra.len() < w * h * 4 {
        return None;
    }
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [px.bgra[i], px.bgra[i + 1], px.bgra[i + 2], px.bgra[i + 3]]
    };
    let plate = at(0, 0);
    let differs =
        |p: [u8; 4]| p[3] < 250 || (0..3).map(|c| u32::from(p[c].abs_diff(plate[c]))).sum::<u32>() > TOLERANCE;
    if plate[3] < 250 || [at(w - 1, 0), at(0, h - 1), at(w - 1, h - 1)].into_iter().any(differs) {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if differs(at(x, y)) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    // A logo that is a filled tile of its own (Claude's orange square on
    // the accent color, say) is cut out whole, whatever its size.
    if let Some(tile) = solid_logo(px, (x0, y0, x1, y1), &differs) {
        return Some(tile);
    }
    let logo = (x1 - x0).max(y1 - y0) as f32;
    if logo > SMALL_LOGO * w.min(h) as f32 {
        return None;
    }
    let side = ((logo / LOGO_SHARE).round() as usize).clamp(1, w.min(h));
    let cx = (x0 + x1) as f32 / 2.0;
    let cy = (y0 + y1) as f32 / 2.0;
    let left = ((cx - side as f32 / 2.0).round().max(0.0) as usize).min(w - side);
    let top = ((cy - side as f32 / 2.0).round().max(0.0) as usize).min(h - side);
    let r = side as f32 * RADIUS;
    let mut out = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let p = at(left + x, top + y);
            let k = coverage(x as f32 + 0.5, y as f32 + 0.5, side as f32, r);
            let o = (y * side + x) * 4;
            for c in 0..4 {
                out[o + c] = (f32::from(p[c]) * k).round() as u8;
            }
        }
    }
    Some(Pixels { width: side as u32, height: side as u32, bgra: out })
}

/// Share of its box a logo must cover to count as a tile of its own.
const SOLID: f32 = 0.85;

/// A logo that is itself a filled tile (say an orange rounded square) on a
/// plate of another color: cut out of the plate, with the plate around its
/// corners made clear, so only the app's own tile shows.
fn solid_logo(
    px: &Pixels,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    differs: &dyn Fn([u8; 4]) -> bool,
) -> Option<Pixels> {
    let w = px.width as usize;
    let (bw, bh) = (x1 - x0, y1 - y0);
    if bw.abs_diff(bh) > bw.max(bh) / 10 {
        return None;
    }
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [px.bgra[i], px.bgra[i + 1], px.bgra[i + 2], px.bgra[i + 3]]
    };
    let covered = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| differs(at(x, y))).count();
    if (covered as f32) < SOLID * (bw * bh) as f32 {
        return None;
    }
    let mut out = Vec::with_capacity(bw * bh * 4);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = at(x, y);
            out.extend_from_slice(if differs(p) { &p } else { &[0, 0, 0, 0] });
        }
    }
    Some(Pixels { width: bw as u32, height: bh as u32, bgra: out })
}

/// Share of the icon a trimmed logo spans, about what program icons use.
const TRIM_SHARE: f32 = 0.9;
/// A transparent icon whose drawing spans less than this share is trimmed.
const SMALL_DRAWING: f32 = 0.8;
/// Alpha below which a pixel counts as empty margin.
const CLEAR: u8 = 16;

/// The icon cropped to a square around its drawing, or `None` when `px`
/// has no wide transparent margin. Store apps ship their logo with a large
/// margin, so without this they look smaller than program icons.
pub fn trim(px: &Pixels) -> Option<Pixels> {
    let (w, h) = (px.width as usize, px.height as usize);
    if w < 8 || h < 8 || px.bgra.len() < w * h * 4 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if px.bgra[(y * w + x) * 4 + 3] >= CLEAR {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let drawing = (x1 - x0).max(y1 - y0) as f32;
    if drawing >= SMALL_DRAWING * w.min(h) as f32 {
        return None;
    }
    let side = ((drawing / TRIM_SHARE).round() as usize).clamp(1, w.min(h));
    let cx = (x0 + x1) as f32 / 2.0;
    let cy = (y0 + y1) as f32 / 2.0;
    let left = ((cx - side as f32 / 2.0).round().max(0.0) as usize).min(w - side);
    let top = ((cy - side as f32 / 2.0).round().max(0.0) as usize).min(h - side);
    let mut out = Vec::with_capacity(side * side * 4);
    for y in top..top + side {
        let row = (y * w + left) * 4;
        out.extend_from_slice(&px.bgra[row..row + side * 4]);
    }
    Some(Pixels { width: side as u32, height: side as u32, bgra: out })
}

/// How much of the pixel centered at `x, y` lies inside a `side` square
/// with corners rounded by `r` (soft one-pixel edge).
fn coverage(x: f32, y: f32, side: f32, r: f32) -> f32 {
    let cx = x.clamp(r, side - r);
    let cy = y.clamp(r, side - r);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (r - d + 0.5).clamp(0.0, 1.0)
}

/// The middle square of an opaque `w`×`h` BGRA picture, cut to a circle
/// with a soft edge (premultiplied alpha): a profile picture. Returns the
/// pixels and the side.
pub fn circle(bgra: &[u8], w: u32, h: u32) -> (Vec<u8>, u32) {
    let side = w.min(h);
    if side == 0 || bgra.len() < (w * h * 4) as usize {
        return (Vec::new(), 0);
    }
    let (ox, oy) = ((w - side) / 2, (h - side) / 2);
    let r = side as f32 / 2.0;
    let mut out = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let src = (((y + oy) * w + x + ox) * 4) as usize;
            let dst = ((y * side + x) * 4) as usize;
            for k in 0..3 {
                out[dst + k] = (f32::from(bgra[src + k]) * cover).round() as u8;
            }
            out[dst + 3] = (255.0 * cover).round() as u8;
        }
    }
    (out, side)
}

/// Rounds the corners of a premultiplied BGRA picture by `radius` pixels.
pub fn round_corners(bgra: &mut [u8], w: u32, h: u32, radius: f32) {
    let r = radius.min(w.min(h) as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            // Only pixels inside a corner's square are cut.
            let dx = (r - (x as f32 + 0.5)).max(x as f32 + 0.5 - (w as f32 - r)).max(0.0);
            let dy = (r - (y as f32 + 0.5)).max(y as f32 + 0.5 - (h as f32 - r)).max(0.0);
            let cover = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            if (dx > 0.0 && dy > 0.0) && cover < 1.0 {
                let i = ((y * w + x) * 4) as usize;
                for c in bgra.iter_mut().skip(i).take(4) {
                    *c = (f32::from(*c) * cover).round() as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_cut_and_the_rest_stays() {
        let mut px = vec![200u8; 20 * 10 * 4];
        round_corners(&mut px, 20, 10, 4.0);
        let alpha = |x: usize, y: usize| px[(y * 20 + x) * 4 + 3];
        for (x, y) in [(0, 0), (19, 0), (0, 9), (19, 9)] {
            assert!(alpha(x, y) < 20);
        }
        assert_eq!((alpha(10, 0), alpha(0, 5), alpha(19, 5), alpha(6, 5)), (200, 200, 200, 200));
    }

    /// A `size` tile of `plate` color with a white square logo of `logo`
    /// pixels in the middle.
    fn tile(size: u32, logo: u32) -> Pixels {
        let mut bgra = Vec::new();
        let start = (size - logo) / 2;
        for y in 0..size {
            for x in 0..size {
                let inside = (start..start + logo).contains(&x) && (start..start + logo).contains(&y);
                bgra.extend_from_slice(if inside { &[255, 255, 255, 255] } else { &[215, 120, 0, 255] });
            }
        }
        Pixels { width: size, height: size, bgra }
    }

    #[test]
    fn small_logo_on_a_plate_is_cropped_and_rounded() {
        // A logo that is not a filled square: a 20px ring.
        let mut ring = tile(64, 20);
        for y in 26..38 {
            for x in 26..38 {
                ring.bgra[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4].copy_from_slice(&[215, 120, 0, 255]);
            }
        }
        let out = unplate(&ring).expect("cropped");
        assert_eq!(out.width, 30);
        assert_eq!(out.height, 30);
        // Corners are cut away; the ring is kept, its middle shows the plate.
        assert_eq!(out.bgra[3], 0);
        let ring_at = ((15 * 30 + 6) * 4) as usize;
        assert_eq!(&out.bgra[ring_at..ring_at + 4], &[255, 255, 255, 255]);
        let mid = ((15 * 30 + 15) * 4) as usize;
        assert_eq!(&out.bgra[mid..mid + 4], &[215, 120, 0, 255]);
    }

    #[test]
    fn large_logos_and_transparent_icons_stay() {
        // A large logo that is not a filled tile, here a 50px outline.
        let mut outline = tile(64, 50);
        for y in 14..50 {
            for x in 14..50 {
                outline.bgra[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4].copy_from_slice(&[215, 120, 0, 255]);
            }
        }
        assert_eq!(unplate(&outline), None);
        let clear = Pixels { width: 16, height: 16, bgra: vec![0; 16 * 16 * 4] };
        assert_eq!(unplate(&clear), None);
        // Plain plate with no logo.
        assert_eq!(unplate(&tile(32, 0)), None);
    }

    #[test]
    fn a_tile_shaped_logo_is_cut_out_of_its_plate() {
        // Orange 48x48 square on a red 64x64 plate, one corner pixel red.
        let size = 64usize;
        let mut bgra = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let logo = (8..56).contains(&x) && (8..56).contains(&y) && (x, y) != (8, 8);
                bgra.extend_from_slice(if logo { &[80, 120, 220, 255] } else { &[40, 30, 230, 255] });
            }
        }
        let out = unplate(&Pixels { width: 64, height: 64, bgra }).expect("cut out");
        assert_eq!((out.width, out.height), (48, 48));
        assert_eq!(&out.bgra[0..4], &[0, 0, 0, 0]);
        assert_eq!(&out.bgra[4..8], &[80, 120, 220, 255]);
    }

    #[test]
    fn a_logo_with_a_wide_margin_is_trimmed() {
        // 64x64, transparent but for an 18x18 square at 20..38.
        let size = 64usize;
        let mut bgra = vec![0u8; size * size * 4];
        for y in 20..38 {
            for x in 20..38 {
                bgra[(y * size + x) * 4..(y * size + x) * 4 + 4].copy_from_slice(&[9, 9, 9, 255]);
            }
        }
        let out = trim(&Pixels { width: 64, height: 64, bgra }).expect("trimmed");
        assert_eq!(out.width, 20);
        assert_eq!(out.height, 20);
        assert_eq!(out.bgra[3], 0);
        let mid = (10 * 20 + 10) * 4;
        assert_eq!(&out.bgra[mid..mid + 4], &[9, 9, 9, 255]);
        // An icon that already fills its square stays as it is.
        assert_eq!(trim(&tile(32, 0)), None);
        let clear = Pixels { width: 16, height: 16, bgra: vec![0; 16 * 16 * 4] };
        assert_eq!(trim(&clear), None);
    }

    #[test]
    fn a_profile_picture_is_a_centered_circle() {
        // 6x4 picture: red on the sides, white in the middle square.
        let (w, h) = (6u32, 4u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let c = if (1..5).contains(&x) { [255, 255, 255, 255] } else { [0, 0, 255, 255] };
                px[i..i + 4].copy_from_slice(&c);
            }
        }
        let (out, side) = circle(&px, w, h);
        assert_eq!(side, 4);
        let at = |x: u32, y: u32| &out[((y * side + x) * 4) as usize..((y * side + x) * 4 + 4) as usize];
        // Corners are outside the circle, the middle is the white square.
        assert!(at(0, 0)[3] < 128);
        assert_eq!(at(1, 1), &[255, 255, 255, 255]);
        assert_eq!(at(2, 2), &[255, 255, 255, 255]);
        assert_eq!(circle(&[], 0, 0).1, 0);
    }
}
