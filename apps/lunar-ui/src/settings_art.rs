//! The pictures of the settings app: captures of Lunar for the options that
//! change the whole look, and small drawings made of rectangles for the
//! others.

use crate::canvas::Canvas;
use lunar_core::theme::resolve_tint;
use ui_kit::{argb, Color};
use windows::core::Result;

type Area = (f32, f32, f32, f32);

/// The capture shown for option `value` of setting `key`, a JPEG.
pub fn picture(key: &str, value: &str) -> Option<&'static [u8]> {
    Some(match (key, value) {
        ("theme.look", "classic") => include_bytes!("../res/thumbs/look-classic.jpg"),
        ("theme.look", "luar") => include_bytes!("../res/thumbs/look-luar.jpg"),
        ("theme.look", "eclipse") => include_bytes!("../res/thumbs/look-eclipse.jpg"),
        ("start.style", "orbit") => include_bytes!("../res/thumbs/start-orbit.jpg"),
        ("start.style", "phases") => include_bytes!("../res/thumbs/start-phases.jpg"),
        ("start.style", "bismuth") => include_bytes!("../res/thumbs/start-bismuth.jpg"),
        ("wallpaper.style", "aurora") => include_bytes!("../res/thumbs/wallpaper-aurora.jpg"),
        ("wallpaper.style", "gradient") => include_bytes!("../res/thumbs/wallpaper-gradient.jpg"),
        ("wallpaper.style", "moon") => include_bytes!("../res/thumbs/wallpaper-moon.jpg"),
        ("wallpaper.style", "eclipse") => include_bytes!("../res/thumbs/wallpaper-eclipse.jpg"),
        ("screensaver.style", "eclipse") => include_bytes!("../res/thumbs/saver-eclipse.jpg"),
        ("screensaver.style", "orbit") => include_bytes!("../res/thumbs/saver-orbit.jpg"),
        ("screensaver.style", "horizon") => include_bytes!("../res/thumbs/saver-horizon.jpg"),
        ("lockscreen.picture", "match") => include_bytes!("../res/thumbs/lock-match.jpg"),
        ("lockscreen.picture", "ring") => include_bytes!("../res/thumbs/lock-ring.jpg"),
        ("lockscreen.picture", "blood") => include_bytes!("../res/thumbs/lock-blood.jpg"),
        ("lockscreen.picture", "crescent") => include_bytes!("../res/thumbs/lock-crescent.jpg"),
        ("lockscreen.picture", "earth") => include_bytes!("../res/thumbs/lock-earth.jpg"),
        ("lockscreen.picture", "aurora") => include_bytes!("../res/thumbs/lock-aurora.jpg"),
        ("lockscreen.picture", "tide") => include_bytes!("../res/thumbs/lock-tide.jpg"),
        _ => return None,
    })
}

const SCREEN: Color = Color { A: 255, R: 44, G: 51, B: 68 };
const LIGHT: Color = Color { A: 255, R: 228, G: 231, B: 238 };
const GLASS: Color = Color { A: 255, R: 16, G: 18, B: 23 };
/// App icons in the drawings.
const APPS: [Color; 3] = [
    Color { A: 255, R: 240, G: 98, B: 90 },
    Color { A: 255, R: 72, G: 190, B: 128 },
    Color { A: 255, R: 86, G: 146, B: 250 },
];

/// Draws option `value` of setting `key` in `area`; `s` is the scale.
pub fn draw(c: &mut Canvas, key: &str, value: &str, area: Area, s: f32) -> Result<()> {
    let (x, y, w, h) = area;
    c.rect(x, y, w, h, 7.0 * s, SCREEN)?;
    // Positions in a 100 x 60 drawing.
    let (ux, uy) = (w / 100.0, h / 60.0);
    let mut put = |px: f32, py: f32, pw: f32, ph: f32, r: f32, color: Color| {
        c.rect(x + px * ux, y + py * uy, pw * ux, ph * uy, r * ux, color)
    };
    let accent = crate::theme::accent(255);
    match (key, value) {
        ("dock.position", "left") => {
            put(4.0, 14.0, 10.0, 32.0, 5.0, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(6.5, 18.0 + i as f32 * 9.0, 5.0, 5.0, 1.5, *app)?;
            }
        }
        ("dock.position", "right") => {
            put(86.0, 14.0, 10.0, 32.0, 5.0, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(88.5, 18.0 + i as f32 * 9.0, 5.0, 5.0, 1.5, *app)?;
            }
        }
        ("dock.position", _) => {
            put(32.0, 46.0, 36.0, 10.0, 5.0, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(38.5 + i as f32 * 9.0, 48.5, 5.0, 5.0, 1.5, *app)?;
            }
        }
        ("dock.mode", mode) => {
            let (py, r) = if mode == "attached" { (44.0, 3.0) } else { (36.0, 8.0) };
            put(20.0, py, 60.0, 16.0, r, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(31.0 + i as f32 * 14.0, py + 4.0, 8.0, 8.0, 2.0, *app)?;
            }
        }
        ("dock.shape", shape) => {
            let (r, icon) = match shape {
                "square" => (0.0, 0.0),
                "rounded" => (6.0, 2.5),
                _ => (12.0, 6.0),
            };
            put(14.0, 18.0, 72.0, 24.0, r, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(24.0 + i as f32 * 20.0, 24.0, 12.0, 12.0, icon, *app)?;
            }
        }
        ("dock.layout", "lunar") => {
            put(28.0, 43.0, 44.0, 12.0, 6.0, GLASS)?;
            for (i, app) in APPS.iter().enumerate() {
                put(36.0 + i as f32 * 11.0, 46.0, 6.0, 6.0, 2.0, *app)?;
            }
        }
        ("dock.layout", layout) => {
            // A full-width taskbar: the Windows button, then the apps.
            let eleven = layout == "windows11";
            put(0.0, 46.0, 100.0, 14.0, if eleven { 6.0 } else { 0.0 }, GLASS)?;
            // Only Windows 11 keeps its button beside centered apps.
            let start = if eleven { 31.0 } else { 4.0 };
            let apps = if layout == "windows10-centered" { 37.0 } else { start + 10.5 };
            for (dx, dy) in [(0.0, 0.0), (3.5, 0.0), (0.0, 3.5), (3.5, 3.5)] {
                put(start + dx, 49.6 + dy, 3.0, 3.0, 0.0, if eleven { accent } else { LIGHT })?;
            }
            for (i, app) in APPS.iter().enumerate() {
                put(apps + i as f32 * 9.5, 49.6, 6.5, 6.5, if eleven { 2.0 } else { 0.0 }, *app)?;
            }
        }
        ("dock.icon_style", style) => {
            for (i, app) in APPS.iter().enumerate() {
                let color = match style {
                    "tinted" => shade(accent, [1.0, 0.72, 0.5][i]),
                    "mono" => shade(LIGHT, [0.85, 0.65, 0.5][i]),
                    _ => *app,
                };
                put(15.0 + i as f32 * 25.0, 20.0, 20.0, 20.0, 5.0, color)?;
            }
        }
        ("dock.indicator", kind) => {
            put(38.0, 12.0, 24.0, 24.0, 6.0, APPS[2])?;
            if kind == "line" {
                put(36.0, 44.0, 28.0, 4.0, 2.0, accent)?;
            } else {
                put(47.0, 43.0, 6.0, 6.0, 3.0, LIGHT)?;
            }
        }
        ("dock.highlight", effect) => {
            // Three icons, the mouse on the middle one.
            match effect {
                "subtle" => put(36.0, 19.0, 28.0, 28.0, 6.0, argb(255, 74, 84, 108))?,
                "glow" => {
                    put(33.0, 16.0, 34.0, 34.0, 12.0, fade(accent, 70))?;
                    put(36.5, 19.5, 27.0, 27.0, 9.0, fade(accent, 130))?;
                }
                "windows" => {
                    put(36.0, 17.0, 28.0, 30.0, 3.0, argb(255, 74, 84, 108))?;
                    put(42.0, 44.0, 16.0, 2.5, 1.2, accent)?;
                }
                _ => {}
            }
            let (side, up) = match effect {
                "magnify" => (30.0, 8.0),
                "lift" => (18.0, 10.0),
                _ => (18.0, 0.0),
            };
            put(12.0, 24.0, 18.0, 18.0, 4.5, APPS[0])?;
            put(70.0, 24.0, 18.0, 18.0, 4.5, APPS[2])?;
            let top = if effect == "magnify" { 42.0 - side } else { 24.0 - up };
            put(50.0 - side / 2.0, top, side, side, side / 4.0, APPS[1])?;
            if effect == "lift" {
                put(43.0, 43.0, 14.0, 2.5, 1.2, GLASS)?;
            }
        }
        ("wallpaper.fit", fit) => {
            // A wide picture with a sun, on the screen.
            let (px, py, pw, ph) = match fit {
                "fit" => (0.0, 11.0, 100.0, 38.0),
                "center" => (24.0, 16.0, 52.0, 28.0),
                _ => (0.0, 0.0, 100.0, 60.0),
            };
            if fit != "fill" && fit != "stretch" {
                put(0.0, 0.0, 100.0, 60.0, 7.0, GLASS)?;
            }
            put(px, py, pw, ph, if ph > 59.0 { 7.0 } else { 0.0 }, argb(255, 78, 112, 178))?;
            let (sw, sh) = match fit {
                "fill" => (30.0, 30.0),
                "stretch" => (18.0, 32.0),
                "fit" => (18.0, 18.0),
                _ => (14.0, 14.0),
            };
            let (sx, sy) = (px + pw * 0.66 - sw / 2.0, py + ph * 0.42 - sh / 2.0);
            put(sx, sy, sw, sh, sw.min(sh) / 2.0, argb(255, 255, 206, 120))?;
            let hill = ph * 0.26;
            put(px, py + ph - hill, pw, hill, 0.0, argb(255, 40, 58, 96))?;
        }
        ("lockscreen.picture", _) => {
            // Windows' four panes.
            for (px, py) in [(37.0, 17.0), (51.0, 17.0), (37.0, 31.0), (51.0, 31.0)] {
                put(px, py, 12.0, 12.0, 1.0, argb(255, 108, 160, 226))?;
            }
        }
        ("wallpaper.style", _) => {
            // The user's own video.
            put(35.0, 15.0, 30.0, 30.0, 15.0, argb(255, 84, 96, 124))?;
            let glyph = "\u{E768}";
            let style = crate::canvas::Style("Segoe MDL2 Assets", w / s * 0.13, ui_kit::surface::Weight::Regular, 255);
            let (gw, gh) = c.measure(glyph, style, w)?;
            c.text(glyph, style, w, x + (w - gw) / 2.0 + 1.0 * s, y + (h - gh) / 2.0)?;
        }
        _ => {}
    }
    Ok(())
}

fn shade(c: Color, k: f32) -> Color {
    let by = |v: u8| (v as f32 * k) as u8;
    argb(c.A, by(c.R), by(c.G), by(c.B))
}

fn fade(c: Color, alpha: u8) -> Color {
    argb(alpha, c.R, c.G, c.B)
}

/// Draws the color of option `value` as a circle in `area`.
pub fn swatch(c: &mut Canvas, key: &str, value: &str, (x, y, side, _): Area) -> Result<()> {
    let mut dot = |dx: f32, dy: f32, size: f32, color: Color| {
        let d = side * size;
        c.rect(x + side * dx, y + side * dy, d, d, d / 2.0, color)
    };
    let rim = crate::theme::ink(70);
    match value {
        // Colors taken from a picture.
        "wallpaper" => {
            dot(0.0, 0.0, 1.0, argb(255, 52, 60, 80))?;
            dot(0.12, 0.30, 0.42, argb(255, 255, 138, 61))?;
            dot(0.46, 0.30, 0.42, argb(255, 142, 108, 255))?;
            dot(0.29, 0.50, 0.42, argb(255, 43, 182, 115))
        }
        "auto" => {
            let (r, g, b) = shell_win::accent::system_accent().unwrap_or(lunar_core::theme::DEFAULT_ACCENT);
            dot(0.0, 0.0, 1.0, argb(255, r, g, b))
        }
        _ => {
            // Dark glass needs a rim to show on dark glass.
            let (r, g, b) =
                resolve_tint(value).unwrap_or(if key == "theme.tint" { (24, 27, 33) } else { (46, 51, 63) });
            let glass = key.ends_with("tint");
            if glass {
                dot(0.0, 0.0, 1.0, rim)?;
                return dot(0.05, 0.05, 0.9, lift(r, g, b));
            }
            dot(0.0, 0.0, 1.0, argb(255, r, g, b))
        }
    }
}

/// A glass color lightened as light behind it would, so near-black tints
/// can be told apart. Strong colors keep close to what they are.
fn lift(r: u8, g: u8, b: u8) -> Color {
    let by = (130.0 / f32::from(r.max(g).max(b).max(1))).clamp(1.0, 2.1);
    let up = |v: u8| (f32::from(v) * by) as u8;
    argb(255, up(r), up(g), up(b))
}
