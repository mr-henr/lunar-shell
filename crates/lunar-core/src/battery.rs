//! The laptop's battery, drawn as a moon: the lit share of the disc is the
//! charge. Plugged in, the moon waxes (lit from the right) with a small
//! satellite on its orbit; on battery it wanes (lit from the left). Plugging
//! in sweeps the light through a full moon, unplugging through an eclipse.

use crate::i18n::Lang;
use std::f64::consts::{PI, TAU};

/// Charge at which the battery counts as low, and the last warning.
pub const LOW: u8 = 20;
pub const CRITICAL: u8 = 10;

/// Where the satellite rests on its orbit, in radians (up and to the right).
pub const ORBIT_REST: f64 = -PI / 4.0;

/// Radius of the moon and of the orbit, as shares of the picture's side.
const MOON_R: f64 = 0.33;
const ORBIT_R: f64 = 0.44;

/// The battery's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    /// On mains power.
    pub plugged: bool,
    /// The charge is going up (a full or limited battery is plugged but not
    /// charging).
    pub charging: bool,
    /// What Windows estimates is left, on battery.
    pub minutes_left: Option<u32>,
}

/// A change worth telling the user about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Plugged,
    Unplugged,
    Full,
    Low,
}

impl Battery {
    /// Reads the fields of Windows' `SYSTEM_POWER_STATUS`; `None` without a
    /// battery or while its charge is unknown.
    pub fn from_windows(ac_line: u8, flag: u8, percent: u8, seconds_left: u32) -> Option<Self> {
        const CHARGING: u8 = 8;
        const NO_BATTERY: u8 = 128;
        const UNKNOWN: u8 = 255;
        if flag == UNKNOWN || flag & NO_BATTERY != 0 || percent > 100 {
            return None;
        }
        let plugged = ac_line == 1;
        Some(Self {
            percent,
            plugged,
            charging: plugged && flag & CHARGING != 0,
            minutes_left: (!plugged && seconds_left != u32::MAX).then_some(seconds_left / 60),
        })
    }

    pub fn is_low(&self) -> bool {
        !self.plugged && self.percent <= LOW
    }

    /// What changed since `before`.
    pub fn change_from(&self, before: &Battery) -> Option<Change> {
        let crossed = |limit: u8| before.percent > limit && self.percent <= limit;
        match (before.plugged, self.plugged) {
            (false, true) => Some(Change::Plugged),
            (true, false) => Some(Change::Unplugged),
            (true, true) if before.percent < 100 && self.percent == 100 => Some(Change::Full),
            (false, false) if crossed(LOW) || crossed(CRITICAL) => Some(Change::Low),
            _ => None,
        }
    }

    /// The moon's phase at rest: 0 is new, 0.5 full, below it waxing.
    pub fn phase(&self) -> f64 {
        let waxing = lit_phase(self.percent);
        if self.plugged {
            waxing
        } else {
            1.0 - waxing
        }
    }

    /// The phase `t` (0 to 1) of the way through the plug or unplug sweep:
    /// from the other side, through full when plugged, through new when not.
    pub fn sweep(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        let waxing = lit_phase(self.percent);
        let from = if self.plugged { 1.0 - waxing } else { 1.0 + waxing };
        (from + (self.phase() - from) * eased).rem_euclid(1.0)
    }

    /// Two short lines for the island: what is going on, and the figures.
    pub fn lines(&self, lang: Lang) -> (&'static str, String) {
        let pt = lang == Lang::PtBr;
        let title = match (self.plugged, self.charging) {
            (true, _) if self.percent == 100 => ["Fully charged", "Carga completa"],
            (true, true) => ["Charging", "Carregando"],
            (true, false) => ["Plugged in", "Conectado à energia"],
            _ if self.is_low() => ["Battery low", "Bateria baixa"],
            _ => ["On battery", "Usando a bateria"],
        }[usize::from(pt)];
        let mut detail = format!("{}%", self.percent);
        if let Some(m) = self.minutes_left.filter(|m| *m > 0) {
            let time = match (m / 60, m % 60) {
                (0, m) => format!("{m} min"),
                (h, 0) => format!("{h} h"),
                (h, m) => format!("{h} h {m} min"),
            };
            detail += &if pt { format!(" · cerca de {time}") } else { format!(" · about {time} left") };
        }
        (title, detail)
    }
}

/// The waxing phase (0 to 0.5) whose lit area is `percent` of the disc.
fn lit_phase(percent: u8) -> f64 {
    (1.0 - 2.0 * f64::from(percent.min(100)) / 100.0).acos() / TAU
}

/// A color with its opacity: red, green, blue, alpha.
pub type Rgba = (u8, u8, u8, u8);

/// Colors of the battery's moon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub lit: Rgba,
    pub dark: Rgba,
    pub orbit: Rgba,
    pub satellite: Rgba,
}

/// What [`pixels`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// The moon alone, on battery.
    Moon,
    /// The moon and its orbit, for a satellite drawn apart.
    Orbit,
    /// The satellite alone at [`ORBIT_REST`]; turned about the center of the
    /// picture it stays on the orbit.
    Satellite,
    /// All of it, standing still.
    Whole,
}

/// The moon at `phase` in a `size` square picture, as premultiplied BGRA,
/// or the parts of it that `picture` asks for.
pub fn pixels(size: u32, phase: f64, picture: Picture, colors: &Palette) -> Vec<u8> {
    /// Samples per pixel along each side.
    const SUB: usize = 4;
    let n = size as usize;
    let side = f64::from(size);
    let (r, orbit) = (side * MOON_R, side * ORBIT_R);
    let line = (side * 0.018).max(0.5);
    let dot = (orbit * ORBIT_REST.cos(), orbit * ORBIT_REST.sin());
    let dot_r = (side * 0.06).max(1.8);
    let k = (TAU * phase).cos();
    let waxing = phase < 0.5;
    let color_at = |x: f64, y: f64| -> Option<Rgba> {
        let d = x.hypot(y);
        if matches!(picture, Picture::Satellite | Picture::Whole) && (x - dot.0).hypot(y - dot.1) <= dot_r {
            return Some(colors.satellite);
        }
        if matches!(picture, Picture::Orbit | Picture::Whole) && (d - orbit).abs() <= line {
            return Some(colors.orbit);
        }
        if d > r || picture == Picture::Satellite {
            return None;
        }
        // The terminator is half an ellipse as tall as the disc.
        let edge = k * (r * r - y * y).max(0.0).sqrt();
        let lit = if waxing { x > edge } else { -x > edge };
        Some(if lit { colors.lit } else { colors.dark })
    };
    let mut px = vec![0u8; n * n * 4];
    for (i, out) in px.chunks_exact_mut(4).enumerate() {
        let (col, row) = ((i % n) as f64, (i / n) as f64);
        let mut sum = [0.0f64; 4];
        for s in 0..SUB * SUB {
            let at = |v: usize| (v as f64 + 0.5) / SUB as f64 - side / 2.0;
            if let Some((cr, cg, cb, ca)) = color_at(col + at(s % SUB), row + at(s / SUB)) {
                let a = f64::from(ca) / 255.0;
                for (total, c) in sum.iter_mut().zip([cb, cg, cr]) {
                    *total += f64::from(c) * a;
                }
                sum[3] += f64::from(ca);
            }
        }
        for (o, total) in out.iter_mut().zip(sum) {
            *o = (total / (SUB * SUB) as f64).round() as u8;
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: Palette = Palette {
        lit: (255, 255, 255, 255),
        dark: (0, 0, 0, 255),
        orbit: (90, 90, 90, 255),
        satellite: (0, 0, 255, 255),
    };

    fn on(percent: u8, plugged: bool) -> Battery {
        Battery { percent, plugged, charging: plugged && percent < 100, minutes_left: None }
    }

    #[test]
    fn windows_status_is_read() {
        assert_eq!(Battery::from_windows(1, 128, 255, u32::MAX), None, "desktop PC");
        assert_eq!(Battery::from_windows(255, 255, 255, u32::MAX), None, "unknown");
        let b = Battery::from_windows(0, 1, 68, 12_000).unwrap();
        assert_eq!((b.percent, b.plugged, b.charging, b.minutes_left), (68, false, false, Some(200)));
        let b = Battery::from_windows(1, 9, 68, u32::MAX).unwrap();
        assert_eq!((b.plugged, b.charging, b.minutes_left), (true, true, None));
        assert!(!Battery::from_windows(1, 1, 80, u32::MAX).unwrap().charging, "charge limit");
    }

    #[test]
    fn changes_are_told_once() {
        assert_eq!(on(68, true).change_from(&on(68, false)), Some(Change::Plugged));
        assert_eq!(on(68, false).change_from(&on(68, true)), Some(Change::Unplugged));
        assert_eq!(on(100, true).change_from(&on(99, true)), Some(Change::Full));
        assert_eq!(on(20, false).change_from(&on(21, false)), Some(Change::Low));
        assert_eq!(on(19, false).change_from(&on(20, false)), None);
        assert_eq!(on(10, false).change_from(&on(11, false)), Some(Change::Low));
        assert_eq!(on(67, false).change_from(&on(68, false)), None);
    }

    #[test]
    fn the_lit_area_is_the_charge() {
        for plugged in [false, true] {
            for percent in [0u8, 12, 35, 50, 68, 90, 100] {
                let px = pixels(120, on(percent, plugged).phase(), Picture::Moon, &COLORS);
                let lit: f64 = px.chunks(4).map(|p| f64::from(p[0])).sum();
                let disc: f64 = px.chunks(4).map(|p| f64::from(p[3])).sum();
                assert!((lit / disc * 100.0 - f64::from(percent)).abs() < 1.5, "{percent}% drew {}", lit / disc);
            }
        }
    }

    #[test]
    fn it_waxes_on_mains_and_wanes_on_battery() {
        let half = |plugged| {
            let px = pixels(40, on(50, plugged).phase(), Picture::Moon, &COLORS);
            let at = |x: usize| px[(20 * 40 + x) * 4];
            (at(12), at(28))
        };
        assert_eq!(half(true), (0, 255));
        assert_eq!(half(false), (255, 0));
    }

    #[test]
    fn sweeps_pass_through_full_and_through_an_eclipse() {
        for percent in [5, 50, 95] {
            for (plugged, middle) in [(true, 0.5), (false, 0.0)] {
                let b = on(percent, plugged);
                assert!((b.sweep(0.0) - on(percent, !plugged).phase()).abs() < 1e-9);
                assert!((b.sweep(1.0) - b.phase()).abs() < 1e-9);
                let mid = b.sweep(0.5);
                assert!((mid - middle).abs().min(1.0 - (mid - middle).abs()) < 1e-9);
            }
        }
    }

    #[test]
    fn each_picture_has_its_parts() {
        let corner = |picture| {
            let px = pixels(100, 0.5, picture, &COLORS);
            let at = (50.0 + 44.0 * ORBIT_REST.cos()) as usize;
            let up = (50.0 + 44.0 * ORBIT_REST.sin()) as usize;
            px[(up * 100 + at) * 4..][..4].to_vec()
        };
        let (blue, grey) = (vec![255, 0, 0, 255], vec![90, 90, 90, 255]);
        assert_eq!(corner(Picture::Whole), blue);
        assert_eq!(corner(Picture::Satellite), blue);
        assert_eq!(corner(Picture::Orbit), grey);
        assert_eq!(corner(Picture::Moon), vec![0; 4]);
        let middle = |picture| pixels(100, 0.5, picture, &COLORS)[(50 * 100 + 50) * 4 + 3];
        assert_eq!((middle(Picture::Orbit), middle(Picture::Satellite)), (255, 0));
    }

    #[test]
    fn lines_say_what_is_going_on() {
        let mut b = on(68, false);
        b.minutes_left = Some(200);
        assert_eq!(b.lines(Lang::PtBr), ("Usando a bateria", "68% · cerca de 3 h 20 min".to_string()));
        assert_eq!(b.lines(Lang::En), ("On battery", "68% · about 3 h 20 min left".to_string()));
        assert_eq!(on(68, true).lines(Lang::PtBr).0, "Carregando");
        assert_eq!(on(100, true).lines(Lang::En), ("Fully charged", "100%".to_string()));
        assert_eq!(on(12, false).lines(Lang::PtBr).0, "Bateria baixa");
    }
}
