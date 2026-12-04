//! The theme in effect: accent color and glass strength, from `[theme]`.

use lunar_core::config::ThemeConfig;
use lunar_core::theme::{resolve_accent, DEFAULT_ACCENT};
use std::cell::{Cell, RefCell};
use ui_kit::{argb, Color};

thread_local! {
    static ACCENT: Cell<(u8, u8, u8)> = const { Cell::new(DEFAULT_ACCENT) };
    static SETTING: RefCell<ThemeConfig> = RefCell::new(ThemeConfig::default());
}

/// Applies `[theme]`: resolves the accent and re-tints every glass plate.
pub fn apply(cfg: &ThemeConfig) {
    SETTING.with(|s| *s.borrow_mut() = cfg.clone());
    refresh_accent();
    ui_kit::glass::set_glass_color(lunar_core::theme::resolve_tint(&cfg.tint));
    ui_kit::glass::set_glass_strength(cfg.glass);
}

/// Reads the Windows accent again (after a system color change).
pub fn refresh_accent() {
    let setting = SETTING.with(|s| s.borrow().accent.clone());
    let system = if setting.trim().eq_ignore_ascii_case("auto") { shell_win::accent::system_accent() } else { None };
    ACCENT.with(|a| a.set(resolve_accent(&setting, system)));
}

/// The accent color as (r, g, b).
pub fn accent_rgb() -> (u8, u8, u8) {
    ACCENT.with(|a| a.get())
}

/// The accent color with `alpha`.
pub fn accent(alpha: u8) -> Color {
    let (r, g, b) = ACCENT.with(|a| a.get());
    argb(alpha, r, g, b)
}
