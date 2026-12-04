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
    fn glass_strength_scales_and_clamps() {
        assert_eq!(scale_alpha(200, 1.0), 200);
        assert_eq!(scale_alpha(200, 0.5), 100);
        assert_eq!(scale_alpha(200, 2.0), 255);
        assert_eq!(scale_alpha(0, 1.5), 0);
    }
}
