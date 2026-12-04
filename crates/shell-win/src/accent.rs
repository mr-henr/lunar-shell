//! The Windows accent color (Settings > Personalization > Colors).

use windows::UI::ViewManagement::{UIColorType, UISettings};

/// The current accent color as (r, g, b), or `None` when Windows does not
/// report one.
pub fn system_accent() -> Option<(u8, u8, u8)> {
    let c = UISettings::new().ok()?.GetColorValue(UIColorType::Accent).ok()?;
    Some((c.R, c.G, c.B))
}
