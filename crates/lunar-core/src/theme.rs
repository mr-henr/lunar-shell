//! Theme settings shared by every surface: the accent color and how
//! strongly the glass is tinted.

use crate::config::{parse_color, ThemeLook};

/// The accent used when Windows does not report one.
pub const DEFAULT_ACCENT: (u8, u8, u8) = (76, 141, 255);

/// The accent for setting `accent`: `"auto"` follows Windows and
/// `"wallpaper"` the desktop picture (either one given as `system` by the
/// caller), a `#RRGGBB` value is used as is, anything else falls back to
/// the default blue.
pub fn resolve_accent(accent: &str, system: Option<(u8, u8, u8)>) -> (u8, u8, u8) {
    let accent = accent.trim();
    if accent.eq_ignore_ascii_case("auto") || accent.eq_ignore_ascii_case("wallpaper") {
        return system.map(readable).unwrap_or(DEFAULT_ACCENT);
    }
    let s = accent.trim_start_matches('#');
    if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        let (_, r, g, b) = parse_color(accent);
        return (r, g, b);
    }
    DEFAULT_ACCENT
}

/// Lifts a very dark system accent so white text and dark glass keep
/// contrast with it.
fn readable((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let luma = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    const MIN: f32 = 70.0;
    if luma >= MIN {
        return (r, g, b);
    }
    // Mix toward white until the luminance reaches the floor.
    let t = (MIN - luma) / (255.0 - luma);
    let mix = |c: u8| (c as f32 + (255.0 - c as f32) * t).round() as u8;
    (mix(r), mix(g), mix(b))
}

/// The accent a picture suggests: the hue that covers the most of it among
/// its lively pixels (neither grey, nearly black nor nearly white),
/// weighted by how vivid they are, as the average color of that hue.
/// `bgra` holds `width * height` pixels, 4 bytes each (blue, green, red,
/// alpha). `None` for a picture with no lively color, such as a black and
/// white photo.
pub fn picture_accent(bgra: &[u8]) -> Option<(u8, u8, u8)> {
    const BINS: usize = 24;
    let mut weight = [0f32; BINS];
    let mut sum = [[0f32; 3]; BINS];
    let mut total = 0usize;
    for px in bgra.chunks_exact(4) {
        let (b, g, r) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
        total += 1;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let sat = if max > 0.0 { d / max } else { 0.0 };
        if sat < 0.25 || max < 0.2 || (min > 0.85) {
            continue;
        }
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } * 60.0;
        let bin = ((h / 360.0 * BINS as f32) as usize).min(BINS - 1);
        let w = sat * max;
        weight[bin] += w;
        sum[bin][0] += r * w;
        sum[bin][1] += g * w;
        sum[bin][2] += b * w;
    }
    // Neighbouring bins count too, so a hue split across a bin edge wins
    // over a narrow spike.
    let score = |i: usize| weight[(i + BINS - 1) % BINS] * 0.5 + weight[i] + weight[(i + 1) % BINS] * 0.5;
    let best = (0..BINS).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    // Too little color to speak for the picture.
    if total == 0 || weight[best] < total as f32 * 0.01 {
        return None;
    }
    let to = |v: f32| (v / weight[best] * 255.0).round().clamp(0.0, 255.0) as u8;
    Some(lively((to(sum[best][0]), to(sum[best][1]), to(sum[best][2]))))
}

/// Brings a color from a picture to an accent's strength: enough
/// saturation to read as a color, and not too dark or too pale.
fn lively((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let (rf, gf, bf) = (r as f32, g as f32, b as f32);
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    if max == 0.0 {
        return DEFAULT_ACCENT;
    }
    // Value to at least 0.75 and saturation to at least 0.55, keeping hue.
    let v = (max / 255.0).max(0.75);
    let s = ((max - min) / max).max(0.55);
    let scale = |c: f32| {
        let t = if max > min { (c - min) / (max - min) } else { 0.0 };
        ((v * (1.0 - s) + v * s * t) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (scale(rf), scale(gf), scale(bf))
}

/// Recolors an icon (BGRA bytes with premultiplied alpha)
/// by its lightness: in shades of `accent`, or in grey with `None`. Dark
/// parts keep some depth, light parts go toward white, and the shape and
/// transparency stay as they were.
pub fn recolor_icon(bgra: &mut [u8], accent: Option<(u8, u8, u8)>) {
    for px in bgra.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        // Lightness of the color itself, undoing premultiplication.
        let un = |c: u8| (c as f32 * 255.0 / a as f32).min(255.0) / 255.0;
        let l = 0.2126 * un(px[2]) + 0.7152 * un(px[1]) + 0.0722 * un(px[0]);
        // Contrast lifted a little so flat icons do not turn into blobs.
        let l = ((l - 0.5) * 1.2 + 0.5).clamp(0.0, 1.0);
        let (r, g, b) = match accent {
            Some((ar, ag, ab)) => {
                // Dark: the accent at 45% brightness; light: toward white.
                let shade = |c: u8| {
                    let c = c as f32 / 255.0;
                    if l < 0.6 {
                        c * (0.45 + l / 0.6 * 0.55)
                    } else {
                        c + (1.0 - c) * (l - 0.6) / 0.4 * 0.85
                    }
                };
                (shade(ar), shade(ag), shade(ab))
            }
            None => {
                let v = 0.18 + l * 0.8;
                (v, v, v)
            }
        };
        let to = |v: f32| (v * a as f32).round().clamp(0.0, 255.0) as u8;
        px[0] = to(b);
        px[1] = to(g);
        px[2] = to(r);
    }
}

/// Glass color presets for `[theme] tint`, as (value, red, green, blue).
pub const TINTS: &[(&str, (u8, u8, u8))] = &[
    ("graphite", (0x16, 0x18, 0x1D)),
    ("midnight", (0x10, 0x16, 0x2C)),
    ("plum", (0x22, 0x14, 0x2A)),
    ("forest", (0x0F, 0x20, 0x1A)),
    ("espresso", (0x24, 0x1A, 0x14)),
];

/// The glass color for setting `tint`: `"default"` keeps each surface's
/// own tint (`None`), a preset name or `#RRGGBB` gives one color for all.
pub fn resolve_tint(tint: &str) -> Option<(u8, u8, u8)> {
    let t = tint.trim();
    if let Some((_, rgb)) = TINTS.iter().find(|(name, _)| name.eq_ignore_ascii_case(t)) {
        return Some(*rgb);
    }
    let hex = t.trim_start_matches('#');
    if t.starts_with('#') && hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let (_, r, g, b) = parse_color(t);
        return Some((r, g, b));
    }
    None
}

/// `rgb` with its hue turned by `degrees`, keeping lightness and
/// saturation; used to derive companion colors from the accent.
pub fn rotate_hue((r, g, b): (u8, u8, u8), degrees: f32) -> (u8, u8, u8) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    h = (h + degrees).rem_euclid(360.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to(r1), to(g1), to(b1))
}

/// What Windows reports about the user's look and motion preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct System {
    pub light: bool,
    pub transparency: bool,
    pub animations: bool,
    pub high_contrast: bool,
    pub accent: Option<(u8, u8, u8)>,
    /// Windows blurs behind windows now (not in battery saver or a remote
    /// session).
    pub blur: bool,
}

/// The look every surface uses, resolved from `[theme]` and the system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The visual style in effect (classic while high contrast is on).
    pub style: ThemeLook,
    pub accent: (u8, u8, u8),
    /// Text and icons are dark (on light glass).
    pub dark_ink: bool,
    /// One glass color for every surface, or each surface's own.
    pub tint: Option<(u8, u8, u8)>,
    /// Multiplies every glass tint's alpha; large values make it opaque.
    pub glass: f32,
    pub animations: bool,
}

/// Glass colors of the Windows-integrated look.
const LIGHT_GLASS: (u8, u8, u8) = (0xF3, 0xF3, 0xF3);
const DARK_GLASS: (u8, u8, u8) = (0x20, 0x20, 0x20);
/// Glass strength that makes any tint fully opaque.
const OPAQUE: f32 = 50.0;

/// Moonlight, the accent of the Luar look.
pub const MOONLIGHT: (u8, u8, u8) = (0xEB, 0xE6, 0xDA);
/// The bright line of an eclipse's ring.
pub const CORONA: (u8, u8, u8) = (0xFF, 0xE3, 0xD3);
/// Glass colors of the lunar looks, and how much more solid than the
/// classic glass they are.
const LUAR_GLASS: ((u8, u8, u8), f32) = ((0x13, 0x16, 0x1B), 1.25);
const ECLIPSE_GLASS: ((u8, u8, u8), f32) = ((0x07, 0x05, 0x06), 1.4);

/// Contrast between two colors, 1 (the same) to 21 (black on white), as
/// the web's accessibility guidelines measure it.
pub fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f32 {
    let linear = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let light = |(r, g, b): (u8, u8, u8)| 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) + 0.05;
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// White is what people expect on a colored fill: it stays down to this
/// contrast, and dark text takes over below it.
const WHITE_ENOUGH: f32 = 4.0;

/// Whether text over a fill of `rgb` reads better dark.
pub fn wants_dark_text(rgb: (u8, u8, u8)) -> bool {
    contrast(rgb, (255, 255, 255)) < WHITE_ENOUGH
}

/// Resolves the look. Animations always follow Windows, so a user who
/// turned them off gets none anywhere; high contrast always makes the
/// glass opaque.
pub fn resolve(cfg: &crate::config::ThemeConfig, sys: &System) -> Look {
    let mut look = if cfg.follow_windows {
        Look {
            style: ThemeLook::Classic,
            accent: sys.accent.map(readable).unwrap_or(DEFAULT_ACCENT),
            dark_ink: sys.light,
            tint: Some(if sys.light { LIGHT_GLASS } else { DARK_GLASS }),
            // Windows' own surfaces are more solid than Lunar's default glass.
            glass: if sys.transparency { 2.2 } else { OPAQUE },
            animations: sys.animations,
        }
    } else {
        Look {
            style: ThemeLook::Classic,
            accent: resolve_accent(&cfg.accent, sys.accent),
            dark_ink: false,
            tint: resolve_tint(&cfg.tint),
            glass: cfg.glass,
            animations: sys.animations,
        }
    };
    if cfg.look != ThemeLook::Classic && !sys.high_contrast {
        let ((tint, solidity), follow) =
            (if cfg.look == ThemeLook::Luar { LUAR_GLASS } else { ECLIPSE_GLASS }, cfg.follow_windows);
        // Both are night looks: they stay dark in Windows' light mode. The
        // colors the user picked still win over the look's own.
        look.style = cfg.look;
        look.dark_ink = false;
        look.tint = Some(if follow { tint } else { resolve_tint(&cfg.tint).unwrap_or(tint) });
        look.glass = if follow { solidity } else { cfg.glass * solidity };
        if cfg.look == ThemeLook::Luar && (follow || cfg.accent.trim().eq_ignore_ascii_case("auto")) {
            look.accent = MOONLIGHT;
        }
    }
    // Transparency effects off is an accessibility choice: solid glass
    // with any theme. Without the blur behind (battery saver, remote
    // desktop) glass would show black, and `solid` asks for it always.
    if !sys.transparency || !sys.blur || cfg.solid {
        look.glass = OPAQUE;
    }
    if sys.high_contrast {
        look.glass = OPAQUE;
        look.tint = Some(if look.dark_ink { (255, 255, 255) } else { (0, 0, 0) });
    }
    look
}

/// A glass tint alpha scaled by the theme's glass strength (1.0 keeps it).
pub fn scale_alpha(alpha: u8, strength: f32) -> u8 {
    (alpha as f32 * strength).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_reads_on_any_accent() {
        assert!((contrast((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 0.01);
        assert!(!wants_dark_text((0, 120, 215)), "Windows' blue takes white");
        assert!(!wants_dark_text((200, 30, 60)));
        assert!(wants_dark_text((255, 185, 0)), "yellow takes dark");
        assert!(wants_dark_text(MOONLIGHT));
        // Whatever the choice, it is readable.
        for (r, g, b) in [(255, 136, 0), (0, 200, 120), (120, 120, 120), (0, 183, 195), DEFAULT_ACCENT] {
            let ink = if wants_dark_text((r, g, b)) { (0x17, 0x19, 0x1D) } else { (255, 255, 255) };
            assert!(contrast((r, g, b), ink) >= 4.0, "{r} {g} {b}");
        }
    }

    #[test]
    fn accent_choices() {
        assert_eq!(resolve_accent("auto", Some((0, 120, 215))), (0, 120, 215));
        assert_eq!(resolve_accent("AUTO", None), DEFAULT_ACCENT);
        assert_eq!(resolve_accent("#FF8800", Some((1, 2, 3))), (255, 136, 0));
        assert_eq!(resolve_accent("orange", None), DEFAULT_ACCENT);
        assert_eq!(resolve_accent("#12345", None), DEFAULT_ACCENT);
    }

    #[test]
    fn a_picture_gives_its_main_lively_hue() {
        let px = |r: u8, g: u8, b: u8, n: usize| [b, g, r, 255].repeat(n);
        // Mostly grey sky with a lot of orange and a little blue.
        let mut pic = px(120, 120, 120, 600);
        pic.extend(px(230, 120, 40, 300));
        pic.extend(px(30, 60, 200, 100));
        let (r, g, b) = picture_accent(&pic).unwrap();
        assert!(r > g && g > b, "orange, got {r} {g} {b}");
        // A dark navy picture comes out light enough for an accent.
        let (r, g, b) = picture_accent(&px(10, 20, 70, 100)).unwrap();
        assert!(b as f32 >= 0.75 * 255.0 - 1.0 && b > r && b > g, "{r} {g} {b}");
        // Black and white: nothing to take.
        let mut bw = px(0, 0, 0, 50);
        bw.extend(px(255, 255, 255, 50));
        assert_eq!(picture_accent(&bw), None);
        assert_eq!(resolve_accent("wallpaper", Some((1, 200, 3))), (1, 200, 3));
    }

    #[test]
    fn icons_are_recolored_by_lightness() {
        // A dark and a light opaque pixel, and a clear one.
        let mut px = vec![20, 20, 20, 255, 240, 240, 240, 255, 9, 9, 9, 0];
        recolor_icon(&mut px, Some((0, 100, 200)));
        assert!(px[0] > px[1] && px[1] >= px[2], "accent hue kept: {:?}", &px[..4]);
        assert!(px[4] > px[0] && px[6] > 180, "light goes toward white: {:?}", &px[4..8]);
        assert_eq!(&px[8..], &[9, 9, 9, 0], "clear pixels untouched");
        let mut half = vec![0, 0, 128, 128];
        recolor_icon(&mut half, None);
        assert!(half[0] == half[1] && half[1] == half[2] && half[0] <= 128, "grey, premultiplied: {half:?}");
    }

    #[test]
    fn dark_system_accent_is_lifted() {
        let (r, g, b) = resolve_accent("auto", Some((10, 10, 40)));
        let luma = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
        assert!(luma >= 69.0, "luma {luma}");
        assert!(b > r, "keeps its hue");
    }

    #[test]
    fn tint_presets_and_hex() {
        assert_eq!(resolve_tint("default"), None);
        assert_eq!(resolve_tint("Midnight"), Some((0x10, 0x16, 0x2C)));
        assert_eq!(resolve_tint("#102030"), Some((0x10, 0x20, 0x30)));
        assert_eq!(resolve_tint("102030"), None);
    }

    #[test]
    fn hue_rotation() {
        assert_eq!(rotate_hue((255, 0, 0), 120.0), (0, 255, 0));
        assert_eq!(rotate_hue((255, 0, 0), -120.0), (0, 0, 255));
        assert_eq!(rotate_hue((128, 128, 128), 90.0), (128, 128, 128));
        assert_eq!(rotate_hue((76, 141, 255), 360.0), (76, 141, 255));
    }

    fn sys(light: bool, transparency: bool) -> System {
        System { light, transparency, animations: true, high_contrast: false, accent: Some((0, 120, 215)), blur: true }
    }

    #[test]
    fn no_blur_or_solid_setting_makes_glass_opaque() {
        let cfg = crate::config::ThemeConfig::default();
        let mut s = sys(false, true);
        assert!(scale_alpha(170, resolve(&cfg, &s).glass) < 255);
        s.blur = false;
        assert_eq!(scale_alpha(90, resolve(&cfg, &s).glass), 255, "battery saver: solid");
        let solid = crate::config::ThemeConfig { solid: true, ..Default::default() };
        assert_eq!(scale_alpha(90, resolve(&solid, &sys(false, true)).glass), 255);
    }

    #[test]
    fn integrated_look_follows_windows() {
        let cfg = crate::config::ThemeConfig { follow_windows: true, ..Default::default() };
        let light = resolve(&cfg, &sys(true, true));
        assert!(light.dark_ink);
        assert_eq!(light.tint, Some(LIGHT_GLASS));
        assert_eq!(light.accent, (0, 120, 215));
        let solid = resolve(&cfg, &sys(false, false));
        assert!(!solid.dark_ink);
        assert_eq!(scale_alpha(90, solid.glass), 255, "no transparency means opaque glass");
    }

    #[test]
    fn own_look_and_system_overrides() {
        let cfg = crate::config::ThemeConfig { tint: "plum".into(), glass: 0.5, ..Default::default() };
        let mut s = sys(true, true);
        s.animations = false;
        let look = resolve(&cfg, &s);
        assert!(!look.dark_ink, "Lunar's own look stays dark");
        assert_eq!(look.glass, 0.5);
        assert!(!look.animations, "animations always follow Windows");
        let mut off = sys(true, false);
        off.animations = false;
        assert_eq!(scale_alpha(10, resolve(&cfg, &off).glass), 255, "transparency off is solid here too");
        s.high_contrast = true;
        assert_eq!(scale_alpha(10, resolve(&cfg, &s).glass), 255);
    }

    #[test]
    fn lunar_looks_are_dark_and_keep_the_users_colors() {
        let luar = crate::config::ThemeConfig { look: ThemeLook::Luar, ..Default::default() };
        let look = resolve(&luar, &sys(true, true));
        assert_eq!((look.style, look.accent, look.dark_ink), (ThemeLook::Luar, MOONLIGHT, false));
        assert!(wants_dark_text(look.accent));
        // Following Windows keeps the look, dark even in light mode.
        let follow = crate::config::ThemeConfig { follow_windows: true, ..luar.clone() };
        assert!(!resolve(&follow, &sys(true, true)).dark_ink);
        // A picked accent and glass color win over the look's own.
        let own = crate::config::ThemeConfig { accent: "#2BB673".into(), tint: "plum".into(), ..luar.clone() };
        let look = resolve(&own, &sys(false, true));
        assert_eq!((look.accent, look.tint), ((0x2B, 0xB6, 0x73), resolve_tint("plum")));
        // Eclipse takes the Windows accent for its ring.
        let eclipse = crate::config::ThemeConfig { look: ThemeLook::Eclipse, ..Default::default() };
        assert_eq!(resolve(&eclipse, &sys(false, true)).accent, (0, 120, 215));
        // Accessibility first: high contrast drops the look, and no
        // transparency means solid plates.
        let mut hc = sys(false, true);
        hc.high_contrast = true;
        assert_eq!(resolve(&luar, &hc).style, ThemeLook::Classic);
        assert_eq!(scale_alpha(90, resolve(&eclipse, &sys(false, false)).glass), 255);
    }

    #[test]
    fn glass_strength_scales_and_clamps() {
        assert_eq!(scale_alpha(200, 1.0), 200);
        assert_eq!(scale_alpha(200, 0.5), 100);
        assert_eq!(scale_alpha(200, 2.0), 255);
        assert_eq!(scale_alpha(0, 1.5), 0);
    }
}
