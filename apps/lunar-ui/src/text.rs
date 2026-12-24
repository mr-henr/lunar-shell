//! The type scale every surface shares: five sizes, three tones, three
//! corner radii. Sizes and radii are in logical pixels, tones are the alpha
//! of [`crate::theme::ink`].

/// Details under a name: a time, a source, a hint.
pub const CAPTION: f32 = 11.0;
/// Names, rows, buttons and running text.
pub const BODY: f32 = 12.5;
/// The name of a panel, a card or the thing being shown.
pub const HEADING: f32 = 15.0;
/// The name of a page, what is being typed in the launcher.
pub const TITLE: f32 = 20.0;
/// A clock, a temperature.
pub const DISPLAY: f32 = 30.0;

/// What is read first.
pub const STRONG: u8 = 235;
/// What explains it.
pub const SOFT: u8 = 180;
/// What can be skipped. The lowest tone that keeps a contrast of 4.5 on
/// light glass; only something turned off goes below it.
pub const FAINT: u8 = 160;

/// Corners of what sits in a card: rows, tips, small buttons.
pub const SMALL_RADIUS: f32 = 8.0;
/// Corners of a card or a menu.
pub const CARD_RADIUS: f32 = 14.0;
/// Corners of a panel.
pub const PANEL_RADIUS: f32 = 18.0;

#[cfg(test)]
mod tests {
    use super::*;
    use lunar_core::theme::contrast;

    /// `ink` at `alpha` over `glass`.
    fn over(ink: u8, alpha: u8, glass: u8) -> (u8, u8, u8) {
        let k = f32::from(alpha) / 255.0;
        let c = (f32::from(ink) * k + f32::from(glass) * (1.0 - k)).round() as u8;
        (c, c, c)
    }

    #[test]
    fn every_tone_reads_on_light_and_dark_glass() {
        for tone in [STRONG, SOFT, FAINT] {
            assert!(contrast(over(0x1A, tone, 0xF3), (0xF3, 0xF3, 0xF3)) >= 4.5, "light, {tone}");
            assert!(contrast(over(0xFF, tone, 0x20), (0x20, 0x20, 0x20)) >= 4.5, "dark, {tone}");
        }
    }
}
