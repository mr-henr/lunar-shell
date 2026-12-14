//! Theme settings shared by every surface: the accent color and how
//! strongly the glass is tinted.

use crate::config::parse_color;

/// The accent used when Windows does not report one.
pub const DEFAULT_ACCENT: (u8, u8, u8) = (76, 141, 255);

/// The accent for setting `accent`: `"auto"` follows Windows (`system`),
/// a `#RRGGBB` value is used as is, anything else falls back to the
/// default blue.
pub fn resolve_accent(accent: &str, system: Option<(u8, u8, u8)>) -> (u8, u8, u8) {
    let accent = accent.trim();
    if accent.eq_ignore_ascii_case("auto") {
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

/// Resolves the look. Animations always follow Windows, so a user who
/// turned them off gets none anywhere; high contrast always makes the
/// glass opaque.
pub fn resolve(cfg: &crate::config::ThemeConfig, sys: &System) -> Look {
    let mut look = if cfg.follow_windows {
        Look {
            accent: sys.accent.map(readable).unwrap_or(DEFAULT_ACCENT),
            dark_ink: sys.light,
            tint: Some(if sys.light { LIGHT_GLASS } else { DARK_GLASS }),
            // Windows' own surfaces are more solid than Lunar's default glass.
            glass: if sys.transparency { 2.2 } else { OPAQUE },
            animations: sys.animations,
        }
    } else {
        Look {
            accent: resolve_accent(&cfg.accent, sys.accent),
            dark_ink: false,
            tint: resolve_tint(&cfg.tint),
            glass: cfg.glass,
            animations: sys.animations,
        }
    };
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
    fn accent_choices() {
        assert_eq!(resolve_accent("auto", Some((0, 120, 215))), (0, 120, 215));
        assert_eq!(resolve_accent("AUTO", None), DEFAULT_ACCENT);
        assert_eq!(resolve_accent("#FF8800", Some((1, 2, 3))), (255, 136, 0));
        assert_eq!(resolve_accent("orange", None), DEFAULT_ACCENT);
        assert_eq!(resolve_accent("#12345", None), DEFAULT_ACCENT);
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
    fn glass_strength_scales_and_clamps() {
        assert_eq!(scale_alpha(200, 1.0), 200);
        assert_eq!(scale_alpha(200, 0.5), 100);
        assert_eq!(scale_alpha(200, 2.0), 255);
        assert_eq!(scale_alpha(0, 1.5), 0);
    }
}
