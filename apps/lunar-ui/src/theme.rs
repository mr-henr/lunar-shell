//! The theme in effect: accent, glass, ink and motion, resolved from
//! `[theme]` and the Windows preferences (see `lunar_core::theme::resolve`).

use lunar_core::config::ThemeConfig;
use lunar_core::theme::{resolve, Look, System, DEFAULT_ACCENT};
use std::cell::{Cell, RefCell};
use ui_kit::{argb, Color};

thread_local! {
    static LOOK: Cell<Look> = const {
        Cell::new(Look { accent: DEFAULT_ACCENT, dark_ink: false, tint: None, glass: 1.0, animations: true })
    };
    static SETTING: RefCell<ThemeConfig> = RefCell::new(ThemeConfig::default());
    static PREFS: Cell<shell_win::prefs::Prefs> = Cell::new(shell_win::prefs::Prefs::default());
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// Applies `[theme]` with the current Windows preferences and re-tints
/// every glass plate.
pub fn apply(cfg: &ThemeConfig) {
    SETTING.with(|s| *s.borrow_mut() = cfg.clone());
    let prefs = shell_win::prefs::read();
    PREFS.with(|p| p.set(prefs));
    recompute(prefs);
}

fn recompute(prefs: shell_win::prefs::Prefs) {
    let cfg = SETTING.with(|s| s.borrow().clone());
    let system = if cfg.accent.trim().eq_ignore_ascii_case("auto") || cfg.follow_windows {
        prefs.accent.or_else(shell_win::accent::system_accent)
    } else {
        None
    };
    let sys = System {
        light: prefs.light,
        transparency: prefs.transparency,
        animations: prefs.animations,
        high_contrast: prefs.high_contrast,
        accent: system,
    };
    let look = resolve(&cfg, &sys);
    LOOK.with(|l| l.set(look));
    ui_kit::glass::set_glass_color(look.tint);
    ui_kit::glass::set_glass_strength(look.glass);
    ui_kit::anim::set_animations(look.animations);
}

/// Reads the Windows preferences again after a system change. Returns
/// true when anything that affects drawing changed, so the caller can
/// redraw every surface.
pub fn refresh() -> bool {
    let before = LOOK.with(|l| l.get());
    let prefs = shell_win::prefs::read();
    PREFS.with(|p| p.set(prefs));
    recompute(prefs);
    let changed = LOOK.with(|l| l.get()) != before;
    if changed {
        CHANGED.with(|c| c.set(true));
    }
    changed
}

/// True once after [`refresh`] saw a change: every surface must redraw.
pub fn take_changed() -> bool {
    CHANGED.with(|c| c.replace(false))
}

/// The accent color as (r, g, b).
pub fn accent_rgb() -> (u8, u8, u8) {
    LOOK.with(|l| l.get().accent)
}

/// The accent color with `alpha`.
pub fn accent(alpha: u8) -> Color {
    let (r, g, b) = accent_rgb();
    argb(alpha, r, g, b)
}

/// The text and icon color with `alpha`: white on dark glass, near black
/// on light glass.
pub fn ink(alpha: u8) -> Color {
    if dark_ink() {
        argb(alpha, 0x1A, 0x1A, 0x1A)
    } else {
        argb(alpha, 255, 255, 255)
    }
}

/// Text and icons are dark.
pub fn dark_ink() -> bool {
    LOOK.with(|l| l.get().dark_ink)
}

/// Animations are allowed (Windows' animation effects are on).
pub fn animations() -> bool {
    LOOK.with(|l| l.get().animations)
}
