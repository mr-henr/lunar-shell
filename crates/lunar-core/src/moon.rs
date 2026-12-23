//! Pictures of the moon and of an eclipse, drawn pixel by pixel for the
//! lunar looks. All are square, premultiplied BGRA.

use crate::start::moon_pixels;

/// The full moon's disc in grey, `FACE` pixels a side (drawn for Lunar from
/// generated terrain, not a photograph).
const FACE_PIXELS: &[u8; FACE * FACE] = include_bytes!("moon.gray");
const FACE: usize = 160;

/// The brightness of the moon's face at (`x`, `y`), both 0 to 1.
fn face(x: f64, y: f64) -> f64 {
    let at = |v: f64| (v * FACE as f64 - 0.5).clamp(0.0, FACE as f64 - 1.0);
    let (fx, fy) = (at(x), at(y));
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(FACE - 1), (y0 + 1).min(FACE - 1));
    let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
    let px = |x: usize, y: usize| f64::from(FACE_PIXELS[y * FACE + x]) / 255.0;
    (px(x0, y0) * (1.0 - tx) + px(x1, y0) * tx) * (1.0 - ty) + (px(x0, y1) * (1.0 - tx) + px(x1, y1) * tx) * ty
}

/// The moon at `phase` with its seas and craters, `size` pixels a side.
pub fn textured(size: u32, phase: f64) -> Vec<u8> {
    let n = size as usize;
    let mut px = moon_pixels(size, phase, (255, 252, 242), (22, 26, 34));
    for y in 0..n {
        for x in 0..n {
            let i = (y * n + x) * 4;
            if px[i + 3] == 0 {
                continue;
            }
            // Averaged over the pixel, so small moons do not shimmer.
            let mut light = 0.0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                light += face((x as f64 + sx) / n as f64, (y as f64 + sy) / n as f64) / 4.0;
            }
            for c in &mut px[i..i + 3] {
                *c = (f64::from(*c) * (0.28 + light * 0.8).min(1.0)).round() as u8;
            }
        }
    }
    px
}

/// Paints each pixel of a `size` square with `at`, given its offset from
/// the center in units of half a side; `at` returns RGB and opacity.
fn paint(size: u32, at: impl Fn(f64, f64) -> ([f64; 3], f64)) -> Vec<u8> {
    let half = f64::from(size) / 2.0;
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let ([r, g, b], a) = at((f64::from(x) + 0.5 - half) / half, (f64::from(y) + 0.5 - half) / half);
            let a = a.clamp(0.0, 1.0);
            let to = |c: f64| (c.min(255.0) * a).round() as u8;
            px.extend_from_slice(&[to(b), to(g), to(r), (a * 255.0).round() as u8]);
        }
    }
    px
}

fn channels((r, g, b): (u8, u8, u8)) -> [f64; 3] {
    [f64::from(r), f64::from(g), f64::from(b)]
}

/// A total eclipse: a black disc inside a bright `core` ring, with a halo
/// in `glow` fading to the edge of the picture.
pub fn corona(size: u32, glow: (u8, u8, u8), core: (u8, u8, u8)) -> Vec<u8> {
    const DISC: f64 = 0.66;
    let (glow, core) = (channels(glow), channels(core));
    let line = (2.2 / f64::from(size)).max(0.045);
    paint(size, |x, y| {
        let d = x.hypot(y);
        // The ring is the line right outside the disc.
        let ring =
            (1.0 - ((d - DISC - line / 2.0).abs() - line / 2.0).max(0.0) * f64::from(size) / 2.0).clamp(0.0, 1.0);
        if d < DISC && ring <= 0.0 {
            return ([5.0, 3.0, 4.0], 1.0);
        }
        let halo = ((1.0 - d) / (1.0 - DISC)).clamp(0.0, 1.0).powf(1.6) * 0.95;
        if d < DISC {
            return (core.map(|c| c * ring), 1.0);
        }
        let mix = |i: usize| core[i] * ring + glow[i] * (1.0 - ring);
        ([mix(0), mix(1), mix(2)], halo.max(ring))
    })
}

/// A partial eclipse: a disc of `light` with the shadow over it, its center
/// moved by `shift` radii (0 covers it all, 2 leaves it whole; negative
/// comes from the left).
pub fn partial(size: u32, shift: f64, light: (u8, u8, u8)) -> Vec<u8> {
    const DISC: f64 = 0.74;
    let light = channels(light);
    let half = f64::from(size) / 2.0;
    let (sx, sy) = (shift * DISC, -shift.abs() * DISC * 0.3);
    paint(size, |x, y| {
        let disc = ((DISC - x.hypot(y)) * half + 0.5).clamp(0.0, 1.0);
        let shadow = ((DISC - (x - sx).hypot(y - sy)) * half + 0.5).clamp(0.0, 1.0);
        // What the shadow covers stays faintly visible.
        let lit = 1.0 - shadow * 0.86;
        (light, disc * lit)
    })
}

/// How far [`sun_eclipse`] reaches from its center, in hundredths of the
/// icon's side: the moon starts outside the icon proper.
pub const ECLIPSE_REACH: f64 = 64.0;

/// The brightness icon: a sun in `ink` with the moon passing over it. At
/// `light` 1 the sun shines whole with long rays; the moon comes in from the
/// upper right and covers it down to a crescent, and at 0 only the ring of a
/// total eclipse is left.
pub fn sun_eclipse(size: u32, light: f64, ink: (u8, u8, u8)) -> Vec<u8> {
    const SUN: f64 = 23.0;
    const MOON: f64 = 20.5;
    const RAY_FROM: f64 = 30.0;
    const RAY_HALF_WIDTH: f64 = 2.0;
    let light = light.clamp(0.0, 1.0);
    let ink = channels(ink);
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    // The moon's center, from the sun's.
    let (mx, my) = (mix(0.0, 46.0, smooth(light)), mix(0.0, -16.0, light));
    // Seen faintly over the glass, and gone when it leaves the sun alone.
    let veil = 0.16 * smooth(((1.0 - light) / 0.15).min(1.0));
    let (ray, ray_ink) = (mix(3.0, 12.0, light), mix(0.55, 1.0, light));
    let pixel = 2.0 * ECLIPSE_REACH / f64::from(size);
    // How much of a pixel lies inside an edge `d` away (negative inside).
    let inside = |d: f64| (0.5 - d / pixel).clamp(0.0, 1.0);
    paint(size, |x, y| {
        let (x, y) = (x * ECLIPSE_REACH, y * ECLIPSE_REACH);
        let sun = inside(x.hypot(y) - SUN);
        let moon = inside((x - mx).hypot(y - my) - MOON);
        // Folded onto one ray: they are alike, an eighth of a turn apart.
        let step = std::f64::consts::FRAC_PI_4;
        let turn = y.atan2(x);
        let turn = turn - (turn / step).round() * step;
        let (along, across) = (x.hypot(y) * turn.cos(), x.hypot(y) * turn.sin());
        let past = along - along.clamp(RAY_FROM, RAY_FROM + ray);
        let rays = inside(past.hypot(across) - RAY_HALF_WIDTH) * ray_ink;
        (ink, (sun * (1.0 - moon)).max(rays).max(moon * veil))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    fn premultiplied(px: &[u8]) -> bool {
        px.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    }

    #[test]
    fn the_textured_moon_keeps_its_phase() {
        let px = textured(48, 0.25);
        assert_eq!(px.len(), 48 * 48 * 4);
        assert!(premultiplied(&px));
        assert_eq!(at(&px, 48, 0, 0)[3], 0, "clear outside the disc");
        assert!(at(&px, 48, 38, 24)[1] > 90, "first quarter: lit on the right");
        assert!(at(&px, 48, 10, 24)[1] < 40, "dark on the left");
        // The face is not flat.
        let full = textured(48, 0.5);
        let row: Vec<u8> = (12..36).map(|x| at(&full, 48, x, 24)[1]).collect();
        assert!(row.iter().max().unwrap() - row.iter().min().unwrap() > 25, "{row:?}");
    }

    #[test]
    fn a_corona_is_black_inside_and_glows_outside() {
        let px = corona(64, (200, 30, 40), (255, 227, 211));
        assert!(premultiplied(&px));
        assert_eq!(at(&px, 64, 32, 32), [4, 3, 5, 255]);
        assert_eq!(at(&px, 64, 0, 0)[3], 0);
        let brightest = (32..64).map(|x| at(&px, 64, x, 32)[1]).max().unwrap();
        assert!(brightest > 180, "the core line shows: {brightest}");
        let halo = at(&px, 64, 58, 32);
        assert!(halo[3] > 0 && halo[2] > halo[0], "the halo has the accent's hue: {halo:?}");
    }

    #[test]
    fn the_shadow_bites_the_side_it_comes_from() {
        let px = partial(64, 0.8, (243, 221, 208));
        assert!(premultiplied(&px));
        assert!(at(&px, 64, 14, 32)[3] > 200, "left stays lit");
        assert!(at(&px, 64, 50, 32)[3] < 60, "right is in the shadow");
        let whole = partial(64, 2.5, (243, 221, 208));
        assert_eq!(at(&whole, 64, 50, 32)[3], 255);
    }

    #[test]
    fn the_sun_is_eclipsed_as_the_level_falls() {
        let side = 128;
        // Light left inside the sun, its middle row and all of it.
        let lit = |light: f64| {
            let px = sun_eclipse(side, light, (255, 255, 255));
            assert!(premultiplied(&px));
            let inside = |x: &u32, y: &u32| (f64::from(*x) - 63.5).hypot(f64::from(*y) - 63.5) < 22.0;
            (0..side)
                .flat_map(|y| (0..side).map(move |x| (x, y)))
                .filter(|(x, y)| inside(x, y) && at(&px, side, *x, *y)[3] > 128)
                .count()
        };
        let steps: Vec<usize> = (0..=10).map(|n| lit(f64::from(n) / 10.0)).collect();
        // Around totality the ring's pixels shift a little.
        assert!(steps.windows(2).all(|w| w[0] <= w[1] + 20), "{steps:?}");
        assert!(steps[10] > 1400 && steps[0] < steps[10] / 6, "whole at 100%, a ring at 0: {steps:?}");
        // The ring closes around the moon, which stays faintly visible.
        let total = sun_eclipse(side, 0.0, (255, 255, 255));
        for (x, y) in [(63 + 22, 63), (63 - 21, 63), (63, 63 + 22), (63, 63 - 21)] {
            assert!(at(&total, side, x, y)[3] > 200, "ring at {x},{y}");
        }
        assert!((30..60).contains(&at(&total, side, 63, 63)[3]));
        // The moon comes from the right.
        let half = sun_eclipse(side, 0.5, (255, 255, 255));
        assert!(at(&half, side, 63 - 15, 63)[3] == 255 && at(&half, side, 63 + 15, 55)[3] < 60);
    }
}
