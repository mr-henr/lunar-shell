//! The theme in effect: accent, glass, ink and motion, resolved from
//! `[theme]` and the Windows preferences (see `lunar_core::theme::resolve`).

use lunar_core::config::ThemeConfig;
use lunar_core::theme::{resolve, Look, System, DEFAULT_ACCENT};
use std::cell::{Cell, RefCell};
use ui_kit::{argb, Color};

/// A picture's key (path, size and time) and the accent it gave.
type WallpaperAccent = (String, Option<(u8, u8, u8)>);

thread_local! {
    static LOOK: Cell<Look> = const {
        Cell::new(Look { accent: DEFAULT_ACCENT, dark_ink: false, tint: None, glass: 1.0, animations: true })
    };
    static SETTING: RefCell<ThemeConfig> = RefCell::new(ThemeConfig::default());
    static PREFS: Cell<shell_win::prefs::Prefs> = Cell::new(shell_win::prefs::Prefs::default());
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    /// The desktop picture's accent, by the picture's path, size and time.
    static WALLPAPER: RefCell<Option<WallpaperAccent>> = const { RefCell::new(None) };
}

/// The accent the desktop picture suggests, worked out again only when
/// the picture changes (a 48-pixel copy is read, then dropped).
fn wallpaper_accent() -> Option<(u8, u8, u8)> {
    let path = shell_win::accent::wallpaper_path()?;
    let meta = path.metadata().ok()?;
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let key = format!("{}|{}|{:?}", path.display(), meta.len(), modified);
    if let Some(found) = WALLPAPER.with(|w| w.borrow().as_ref().filter(|(k, _)| *k == key).map(|(_, a)| *a)) {
        return found;
    }
    let accent = shell_win::accent::small_picture(&path, 48).and_then(|px| lunar_core::theme::picture_accent(&px));
    match accent {
        Some((r, g, b)) => log::info!("theme: accent from the wallpaper #{r:02X}{g:02X}{b:02X}"),
        None => log::info!("theme: the wallpaper has no lively color, the Windows accent is used"),
    }
    WALLPAPER.with(|w| *w.borrow_mut() = Some((key, accent)));
    accent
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
    let from_wallpaper = cfg.accent.trim().eq_ignore_ascii_case("wallpaper") && !cfg.follow_windows;
    let system = if from_wallpaper {
        // A picture with no lively color falls back to Windows' accent.
        wallpaper_accent().or_else(|| prefs.accent.or_else(shell_win::accent::system_accent))
    } else if cfg.accent.trim().eq_ignore_ascii_case("auto") || cfg.follow_windows {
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
        blur: prefs.blur,
    };
    let look = resolve(&cfg, &sys);
    LOOK.with(|l| l.set(look));
    ui_kit::glass::set_glass_color(look.tint);
    ui_kit::glass::set_glass_strength(look.glass);
    ui_kit::anim::set_animations(look.animations);
    ui_kit::ink::set_dark(look.dark_ink);
    shell_win::menus::set_dark(!look.dark_ink);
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
    ui_kit::ink::color(alpha)
}

/// Colors of the battery's moon on the current glass; red when `low`.
pub fn battery_palette(low: bool) -> lunar_core::battery::Palette {
    let ink = ink(255);
    let light_ink = ink.R > 128;
    let with = |alpha: u8| (ink.R, ink.G, ink.B, alpha);
    let (r, g, b) = if light_ink { (240, 104, 80) } else { (200, 52, 34) };
    lunar_core::battery::Palette {
        lit: if low { (r, g, b, 255) } else { with(235) },
        // The whole disc reddens, as in an eclipse: a thin crescent alone
        // would be easy to miss.
        dark: if low { (r, g, b, 95) } else { with(64) },
        orbit: with(90),
        satellite: if light_ink { (84, 169, 240, 255) } else { (0, 103, 192, 255) },
    }
}

/// Animations are allowed (Windows' animation effects are on).
pub fn animations() -> bool {
    LOOK.with(|l| l.get().animations)
}
