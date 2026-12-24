//! The lunar screen savers: what each scene shows at a moment, how Windows
//! asks for them, and the record of the screen saver Windows had before.
//!
//! Positions and sizes are percentages of the screen's height, so a scene
//! looks the same on every monitor.

use crate::config::{ScreensaverConfig, ScreensaverStyle};

/// One eclipse, from the moon's first touch to its last, in seconds.
pub const ECLIPSE_S: f64 = 600.0;
/// The Earth's way up (and down again) over the horizon, in seconds.
pub const EARTH_RISE_S: f64 = 480.0;

/// What Windows asks a screen saver to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Cover the screen until someone is back.
    Show,
    /// Draw inside the window with this handle (the small monitor of
    /// Windows' own screen saver dialog).
    Preview(isize),
    /// Open the options.
    Configure,
}

/// Reads the arguments Windows starts a screen saver with: `/s`,
/// `/p <window>` and `/c[:window]`, in any case. `None` when they are not a
/// screen saver's.
pub fn request(args: &[String]) -> Option<Request> {
    let first = args.first()?.to_lowercase();
    let rest = first.strip_prefix('/')?;
    let (verb, window) = match rest.split_once(':') {
        Some((v, w)) => (v, Some(w.to_string())),
        None => (rest, args.get(1).cloned()),
    };
    match verb {
        "s" => Some(Request::Show),
        "p" => window.and_then(|w| w.parse().ok()).filter(|w| *w != 0).map(Request::Preview),
        "c" => Some(Request::Configure),
        _ => None,
    }
}

/// The value at `x` of a line through `points` (x ascending), flat outside.
fn line(points: &[(f32, f32)], x: f32) -> f32 {
    let Some(first) = points.first() else { return 0.0 };
    if x <= first.0 {
        return first.1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    points[points.len() - 1].1
}

/// A moment of the eclipse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eclipse {
    /// The moon's center, from the sun's.
    pub moon: (f32, f32),
    /// Opacity of the sun's disc and of the glow around it.
    pub sun: f32,
    /// Opacity of the corona.
    pub corona: f32,
    /// Opacity of the last point of light before totality and of the first
    /// one after it (the "diamond ring").
    pub beads: (f32, f32),
}

/// The eclipse `seconds` after the screen saver opened. It opens with the
/// moon already over part of the sun, and totality follows soon.
pub fn eclipse(seconds: f64) -> Eclipse {
    eclipse_at(((seconds / ECLIPSE_S + 0.27).rem_euclid(1.0)) as f32)
}

/// The eclipse at `t` of its way, from 0 to 1. Totality is in the middle.
pub fn eclipse_at(t: f32) -> Eclipse {
    Eclipse {
        moon: (
            line(&[(0.0, -44.0), (0.38, -0.9), (0.62, 0.9), (1.0, 44.0)], t),
            line(&[(0.0, 6.0), (0.38, 0.12), (0.62, -0.12), (1.0, -6.0)], t),
        ),
        sun: line(&[(0.365, 1.0), (0.395, 0.0), (0.605, 0.0), (0.635, 1.0)], t),
        corona: line(&[(0.35, 0.0), (0.405, 1.0), (0.595, 1.0), (0.65, 0.0)], t),
        beads: (
            line(&[(0.33, 0.0), (0.375, 1.0), (0.415, 0.0)], t),
            line(&[(0.585, 0.0), (0.625, 1.0), (0.67, 0.0)], t),
        ),
    }
}

/// How far the Earth is from its highest point (right, down), `seconds`
/// after the screen saver opened: it opens partly risen, goes up, and sets.
pub fn earth(seconds: f64) -> (f32, f32) {
    let way = (seconds / EARTH_RISE_S + 0.38).rem_euclid(2.0);
    let t = if way > 1.0 { 2.0 - way } else { way } as f32;
    let eased = t * t * (3.0 - 2.0 * t);
    (-9.0 + 12.0 * eased, 46.0 * (1.0 - eased))
}

/// Where the moon of the orbit is, in degrees clockwise from the top: once
/// around each minute, on the clock's seconds.
pub fn orbit_angle(millis_of_minute: u32) -> f32 {
    (millis_of_minute % 60_000) as f32 * 0.006
}

/// How far everything is moved in minute `minute`, a slow walk of up to
/// about one percent of the screen's height, so nothing is left printed on
/// screens that keep still pictures.
pub fn drift(minute: u64) -> (f32, f32) {
    let m = (minute % 100_000) as f32;
    ((m * 0.37).sin() * 1.1, (m * 0.23).sin() * 0.9)
}

/// Milliseconds between two drawings of `style`. The slow scenes move less
/// than a pixel at a time, so a few drawings a second look continuous.
/// With Windows' animations off only the clock changes.
pub fn frame_ms(style: ScreensaverStyle, animations: bool) -> u32 {
    match style {
        _ if !animations => 1000,
        ScreensaverStyle::Orbit => 33,
        ScreensaverStyle::Eclipse => 125,
        ScreensaverStyle::Horizon => 200,
    }
}

/// The light following the moon on its orbit, with the thin line of the
/// whole orbit under it, as premultiplied BGRA of `size` x `size` pixels.
/// The moon is at the top and the light fades counterclockwise. `radius`
/// and `width` are the line's, in pixels.
pub fn orbit_pixels(size: u32, radius: f32, width: f32) -> Vec<u8> {
    const TRACK: (f32, f32, f32, f32) = (255.0, 157.0, 122.0, 0.33);
    const LIGHT: (f32, f32, f32) = (255.0, 122.0, 80.0);
    /// Share of the way around that stays dark.
    const DARK: f32 = 0.55;
    let c = size as f32 / 2.0;
    let mut out = vec![0u8; (size * size * 4) as usize];
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % size) as f32 + 0.5 - c, (i as u32 / size) as f32 + 0.5 - c);
        let off = ((x * x + y * y).sqrt() - radius).abs();
        let cover = (width / 2.0 + 0.5 - off).clamp(0.0, 1.0);
        if cover <= 0.0 {
            continue;
        }
        let turn = (x.atan2(-y) / std::f32::consts::TAU).rem_euclid(1.0);
        let light = ((turn - DARK) / (1.0 - DARK)).clamp(0.0, 1.0);
        let under = TRACK.3 * (1.0 - light);
        let mix = |a: f32, b: f32| ((a * light + b * under) * cover).round() as u8;
        px[0] = mix(LIGHT.2, TRACK.2);
        px[1] = mix(LIGHT.1, TRACK.1);
        px[2] = mix(LIGHT.0, TRACK.0);
        px[3] = ((light + under) * cover * 255.0).round() as u8;
    }
    out
}

/// Turns a picture over black into premultiplied pixels with the opacity of
/// `mask`, another picture of the same size. Both are BGRA.
pub fn cut_out(picture: &mut [u8], mask: &[u8]) {
    for (px, m) in picture.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
        let a = m[0];
        for v in &mut px[..3] {
            *v = (*v).min(a);
        }
        px[3] = a;
    }
}

/// Darkens an opaque BGRA picture `width` pixels wide to black over its
/// first and last `edge` columns.
pub fn fade_sides(picture: &mut [u8], width: u32, edge: u32) {
    let (width, edge) = (width.max(1) as usize, edge.max(1) as usize);
    for row in picture.chunks_exact_mut(width * 4) {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let near = x.min(width - 1 - x);
            if near < edge {
                for v in &mut px[..3] {
                    *v = (usize::from(*v) * near / edge) as u8;
                }
            }
        }
    }
}

/// `count` stars as (x, y, diameter, opacity): places are shares of the
/// screen, diameters percentages of its height. Always the same sky.
pub fn stars(count: usize) -> Vec<(f32, f32, f32, f32)> {
    let mut seed = 77u64;
    let mut next = || {
        seed = seed * 16_807 % 2_147_483_647;
        seed as f32 / 2_147_483_647.0
    };
    (0..count).map(|_| (next(), next(), 0.11 + next().powi(4) * 0.29, 0.2 + next() * 0.6)).collect()
}

/// The minutes after which Windows turns the display off, when that comes
/// before the screen saver of `minutes` could show. `display_off` is in
/// seconds, 0 for never.
pub fn display_off_first(minutes: u32, display_off: u32) -> Option<u32> {
    (display_off > 0 && display_off <= minutes * 60).then(|| display_off.div_ceil(60))
}

/// Windows' own screen saver settings, as its registry keeps them. `None`
/// is a value that is not there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Before {
    pub program: Option<String>,
    pub active: Option<String>,
    pub secure: Option<String>,
    pub timeout: Option<String>,
}

/// The values Windows needs to open the screen saver of `cfg` in `program`.
pub fn wanted(cfg: &ScreensaverConfig, program: String) -> Before {
    Before {
        program: Some(program),
        active: Some("1".into()),
        secure: Some(if cfg.lock { "1" } else { "0" }.into()),
        timeout: Some((cfg.minutes * 60).to_string()),
    }
}

impl Before {
    /// The record as text, one `name=value` a line.
    pub fn to_text(&self) -> String {
        [("program", &self.program), ("active", &self.active), ("secure", &self.secure), ("timeout", &self.timeout)]
            .iter()
            .filter_map(|(name, value)| value.as_ref().map(|v| format!("{name}={v}\n")))
            .collect()
    }

    pub fn from_text(text: &str) -> Self {
        let value = |name: &str| {
            text.lines().filter_map(|l| l.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v.to_string())
        };
        Self { program: value("program"), active: value("active"), secure: value("secure"), timeout: value("timeout") }
    }

    /// The program is a copy of Lunar, whichever folder it is in.
    pub fn is_lunar(&self) -> bool {
        self.program.as_deref().is_some_and(is_lunar_program)
    }
}

/// `program` is Lunar's, also in the short form (`C:\...\LUNAR-~1.EXE`).
pub fn is_lunar_program(program: &str) -> bool {
    let name = program.trim_matches('"').rsplit('\\').next().unwrap_or_default().to_lowercase();
    name == "lunar-ui.exe" || (name.starts_with("lunar-~") && name.ends_with(".exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_what_windows_asks() {
        assert_eq!(request(&args(&["/s"])), Some(Request::Show));
        assert_eq!(request(&args(&["/S"])), Some(Request::Show));
        assert_eq!(request(&args(&["/p", "1234"])), Some(Request::Preview(1234)));
        assert_eq!(request(&args(&["/P:1234"])), Some(Request::Preview(1234)));
        assert_eq!(request(&args(&["/c:98"])), Some(Request::Configure));
        assert_eq!(request(&args(&["/c"])), Some(Request::Configure));
        assert_eq!(request(&args(&["/p"])), None);
        assert_eq!(request(&args(&["--smoke", "45"])), None);
        assert_eq!(request(&[]), None);
    }

    #[test]
    fn the_moon_covers_the_whole_sun_only_in_totality() {
        // Radii: sun 19.7, moon 20.3 (percent of the height).
        let apart = |e: Eclipse| (e.moon.0.powi(2) + e.moon.1.powi(2)).sqrt();
        let middle = eclipse_at(0.5);
        assert!(apart(middle) < 0.6 && middle.corona == 1.0 && middle.sun == 0.0);
        let start = eclipse_at(0.0);
        assert!(apart(start) > 40.0 && start.corona == 0.0 && start.sun == 1.0);
        assert_eq!(eclipse_at(0.375).beads, (1.0, 0.0));
        assert_eq!(eclipse_at(0.625).beads, (0.0, 1.0));
    }

    #[test]
    fn an_eclipse_opens_partial_and_reaches_totality_within_two_minutes() {
        assert_eq!(eclipse(0.0).sun, 1.0);
        assert!(eclipse(0.0).moon.0 < -8.0);
        assert_eq!(eclipse(120.0).corona, 1.0);
        assert_eq!(eclipse(0.0), eclipse(ECLIPSE_S));
    }

    #[test]
    fn slow_scenes_move_smoothly_between_drawings() {
        // Percent of the height; a 4K screen has 21.6 pixels in each.
        let step = f64::from(frame_ms(ScreensaverStyle::Eclipse, true)) / 1000.0;
        for i in 0..5000 {
            let (a, b) = (eclipse(i as f64 * step), eclipse((i + 1) as f64 * step));
            if b.moon.0 > a.moon.0 {
                assert!((b.moon.0 - a.moon.0) * 21.6 < 1.0);
            }
            assert!((b.corona - a.corona).abs() < 0.01 && (b.sun - a.sun).abs() < 0.01);
        }
        let step = f64::from(frame_ms(ScreensaverStyle::Horizon, true)) / 1000.0;
        for i in 0..5000 {
            let (a, b) = (earth(i as f64 * step), earth((i + 1) as f64 * step));
            assert!((b.1 - a.1).abs() * 21.6 < 1.0);
        }
    }

    #[test]
    fn the_earth_rises_and_sets() {
        assert!(earth(0.0).1 < 40.0 && earth(0.0).1 > 15.0);
        assert!(earth(EARTH_RISE_S * 0.62).1 < 0.01);
        assert!(earth(EARTH_RISE_S * 1.62).1 > 45.9);
    }

    #[test]
    fn the_orbit_follows_the_seconds() {
        assert_eq!(orbit_angle(0), 0.0);
        assert_eq!(orbit_angle(15_000), 90.0);
        assert_eq!(orbit_angle(60_000), 0.0);
    }

    #[test]
    fn drift_moves_every_minute_and_stays_small() {
        for m in 0..500 {
            let (a, b) = (drift(m), drift(m + 1));
            assert!(a.0.abs() <= 1.1 && a.1.abs() <= 0.9);
            assert!(a != b);
        }
    }

    #[test]
    fn the_light_is_strongest_behind_the_moon() {
        let px = orbit_pixels(100, 40.0, 2.0);
        let alpha = |x: usize, y: usize| px[(y * 100 + x) * 4 + 3];
        // Just before the top (the moon goes clockwise), then the right side.
        assert!(alpha(48, 10) > 240);
        assert!((60..110).contains(&alpha(89, 50)));
        assert_eq!(alpha(50, 50), 0);
        assert!(px.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }

    #[test]
    fn cut_out_never_leaves_light_outside_the_mask() {
        let mut px = vec![9, 200, 30, 255, 50, 60, 70, 255];
        cut_out(&mut px, &[100, 100, 100, 255, 0, 0, 0, 255]);
        assert_eq!(px, [9, 100, 30, 100, 0, 0, 0, 0]);
    }

    #[test]
    fn sides_fade_to_black_and_the_middle_stays() {
        let mut px = [200, 200, 200, 255].repeat(20);
        fade_sides(&mut px, 10, 4);
        let light: Vec<u8> = px[..40].chunks_exact(4).map(|p| p[0]).collect();
        assert_eq!(light, [0, 50, 100, 150, 200, 200, 150, 100, 50, 0]);
        assert!(px.chunks_exact(4).all(|p| p[3] == 255) && px[..40] == px[40..]);
    }

    #[test]
    fn the_record_of_windows_settings_round_trips() {
        let b = Before {
            program: Some(r"C:\Windows\system32\Mystify.scr".into()),
            active: Some("1".into()),
            secure: None,
            timeout: Some("900".into()),
        };
        assert_eq!(Before::from_text(&b.to_text()), b);
        assert_eq!(Before::from_text(&Before::default().to_text()), Before::default());
        assert!(!b.is_lunar());
    }

    #[test]
    fn knows_its_own_program() {
        assert!(is_lunar_program(r"C:\Users\Me\AppData\Local\Programs\Lunar\lunar-ui.exe"));
        assert!(is_lunar_program(r"C:\Users\Me\AppData\Local\Programs\Lunar\LUNAR-~1.EXE"));
        assert!(!is_lunar_program(r"C:\Windows\system32\Ribbons.scr"));
    }

    #[test]
    fn tells_when_the_display_goes_off_first() {
        assert_eq!(display_off_first(5, 240), Some(4));
        assert_eq!(display_off_first(5, 300), Some(5));
        assert_eq!(display_off_first(5, 600), None);
        assert_eq!(display_off_first(5, 0), None);
    }

    #[test]
    fn windows_gets_the_time_in_seconds() {
        let cfg = ScreensaverConfig { minutes: 7, lock: false, ..Default::default() };
        let w = wanted(&cfg, "x.exe".into());
        assert_eq!((w.timeout.as_deref(), w.secure.as_deref()), (Some("420"), Some("0")));
    }
}
