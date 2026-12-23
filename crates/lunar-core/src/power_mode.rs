//! The four power modes in the menu of the bar's battery, and what each one
//! is in Windows on this PC.
//!
//! Windows has two switches: the *power plan* (High performance, Balanced,
//! Power saver and the ones PC makers add) and, over Balanced, the *power
//! mode* of the slider in its own battery menu. Many laptops list only the
//! Balanced plan, and those with Modern Standby cannot have another, so a
//! mode whose plan is missing uses the matching power mode over Balanced.
//! Between Balanced and High performance many of them have nothing, so
//! Performance is then a plan of Lunar's own, a copy of Balanced made the
//! first time it is picked. No other plan is created, changed or deleted.

use crate::i18n::Lang;

/// Windows' own plans.
pub const PLAN_HIGH: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;
pub const PLAN_BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;
pub const PLAN_SAVER: u128 = 0xa1841308_3541_4fab_bc81_f71556f20b4a;

/// Lunar's Performance plan.
pub const PLAN_LUNAR: u128 = 0x4c554e41_5250_4552_8a11_9d3c5e0b7f21;
pub const PLAN_LUNAR_NAME: &str = "Performance (Lunar)";

/// Windows' own plans and Lunar's: none of them is listed by name.
const KNOWN: [u128; 3] = [PLAN_HIGH, PLAN_SAVER, PLAN_LUNAR];

/// How much the processor prefers saving energy (0 to 100, lower is faster)
/// in Lunar's plan: halfway from `balanced` to `best`, the value of Windows'
/// Best performance, or an eighth below Balanced where that is no faster.
pub fn preference(balanced: u32, best: Option<u32>) -> u32 {
    match best {
        Some(best) if best + 1 < balanced => (balanced + best) / 2,
        _ => balanced - balanced / 8,
    }
}

/// The positions of Windows' power mode slider.
pub const SLIDER_BEST: u128 = 0xded574b5_45a0_4f42_8737_46345c09c238;
pub const SLIDER_BETTER: u128 = 0x3af9b8d9_7c97_431d_ad78_34a8bfea439f;
pub const SLIDER_NONE: u128 = 0;
pub const SLIDER_SAVER: u128 = 0x961cc777_2547_4f9d_8174_7d86181b8a7a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    High,
    Performance,
    Balanced,
    Saver,
}

impl Mode {
    /// In menu order, from the fastest to the most economical.
    pub const ALL: [Mode; 4] = [Mode::High, Mode::Performance, Mode::Balanced, Mode::Saver];

    /// Its name in `power-mode.txt`.
    fn key(self) -> &'static str {
        match self {
            Mode::High => "high",
            Mode::Performance => "performance",
            Mode::Balanced => "balanced",
            Mode::Saver => "saver",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        let (en, pt) = match self {
            Mode::High => ("High performance", "Alto desempenho"),
            Mode::Performance => ("Performance", "Performance"),
            Mode::Balanced => ("Balanced", "Equilibrado"),
            Mode::Saver => ("Power saver", "Economia de energia"),
        };
        if lang == Lang::PtBr {
            pt
        } else {
            en
        }
    }
}

/// The mode picked in Lunar. Windows keeps its power slider apart for mains
/// power and for the battery, so the pick is set again when the PC changes
/// from one to the other. It is kept in `power-mode.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub mode: Mode,
    /// Where the PC was running when the mode was last set.
    pub plugged: bool,
}

impl Pick {
    pub fn parse(text: &str) -> Option<Self> {
        let (mode, source) = text.trim().split_once(' ')?;
        let mode = Mode::ALL.into_iter().find(|m| m.key() == mode)?;
        let plugged = match source {
            "mains" => true,
            "battery" => false,
            _ => return None,
        };
        Some(Self { mode, plugged })
    }

    pub fn to_text(self) -> String {
        format!("{} {}\n", self.mode.key(), if self.plugged { "mains" } else { "battery" })
    }

    /// The PC now runs from the other source: the mode has to be set there.
    pub fn is_due(&self, plugged: bool) -> bool {
        self.plugged != plugged
    }

    /// The mode was changed outside Lunar, which then no longer keeps it.
    pub fn is_outdated(&self, now: Option<Mode>, plugged: bool) -> bool {
        !self.is_due(plugged) && now != Some(self.mode)
    }
}

/// A power plan Windows lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub id: u128,
    pub name: String,
}

/// What to set in Windows for a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub plan: u128,
    /// The slider's position; `None` leaves it alone.
    pub slider: Option<u128>,
}

/// The power settings of this PC, as Windows has them now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Power {
    pub plans: Vec<Plan>,
    pub active: u128,
    /// The slider's position; `None` where Windows has no slider (before
    /// Windows 10 1709).
    pub slider: Option<u128>,
}

impl Power {
    fn has(&self, id: u128) -> bool {
        self.plans.iter().any(|p| p.id == id)
    }

    /// The plan the slider works over: Balanced, or the PC maker's plan
    /// where Balanced was taken away.
    pub fn base(&self) -> Option<u128> {
        if self.has(PLAN_BALANCED) {
            return Some(PLAN_BALANCED);
        }
        self.plans.iter().map(|p| p.id).find(|id| !KNOWN.contains(id))
    }

    /// How to get `mode` on this PC; `None` when Windows cannot do it here.
    /// Lunar's plan may be asked for before it exists.
    pub fn route(&self, mode: Mode) -> Option<Route> {
        let plan = |id: u128| self.has(id).then_some(Route { plan: id, slider: None });
        let over_base = |position: u128| {
            self.slider?;
            Some(Route { plan: self.base()?, slider: Some(position) })
        };
        match mode {
            Mode::High => plan(PLAN_HIGH).or_else(|| over_base(SLIDER_BEST)),
            // One step below High performance, whichever that is here.
            Mode::Performance if self.has(PLAN_HIGH) && self.slider.is_some() => over_base(SLIDER_BEST),
            Mode::Performance => {
                self.base().map(|_| Route { plan: PLAN_LUNAR, slider: self.slider.map(|_| SLIDER_NONE) })
            }
            Mode::Balanced => Some(Route { plan: self.base()?, slider: self.slider.map(|_| SLIDER_NONE) }),
            Mode::Saver => plan(PLAN_SAVER).or_else(|| over_base(SLIDER_SAVER)),
        }
    }

    /// The mode in use; `None` on a plan that is not one of the four.
    pub fn mode(&self) -> Option<Mode> {
        match self.active {
            PLAN_HIGH => Some(Mode::High),
            PLAN_SAVER => Some(Mode::Saver),
            id if id == PLAN_LUNAR || Some(id) == self.base() => Some(match self.slider {
                Some(SLIDER_BEST) if !self.has(PLAN_HIGH) => Mode::High,
                Some(SLIDER_BEST | SLIDER_BETTER) => Mode::Performance,
                Some(SLIDER_SAVER) => Mode::Saver,
                _ if id == PLAN_LUNAR => Mode::Performance,
                _ => Mode::Balanced,
            }),
            _ => None,
        }
    }

    /// The modes this PC can use, in menu order.
    pub fn modes(&self) -> Vec<Mode> {
        Mode::ALL.into_iter().filter(|m| self.route(*m).is_some()).collect()
    }

    /// Plans that are none of the four modes, such as a PC maker's.
    pub fn others(&self) -> Vec<&Plan> {
        let base = self.base();
        self.plans.iter().filter(|p| !KNOWN.contains(&p.id) && Some(p.id) != base).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAKER: u128 = 7;

    fn power(plans: &[u128], active: u128, slider: Option<u128>) -> Power {
        Power { plans: plans.iter().map(|&id| Plan { id, name: format!("{id:x}") }).collect(), active, slider }
    }

    /// The state after Windows applies `mode`.
    fn after(mut p: Power, mode: Mode) -> Power {
        let route = p.route(mode).unwrap();
        if !p.has(route.plan) {
            assert_eq!(route.plan, PLAN_LUNAR);
            p.plans.push(Plan { id: PLAN_LUNAR, name: PLAN_LUNAR_NAME.into() });
        }
        p.active = route.plan;
        p.slider = route.slider.or(p.slider);
        p
    }

    const CLASSIC: [u128; 3] = [PLAN_BALANCED, PLAN_HIGH, PLAN_SAVER];

    #[test]
    fn windows_plans_are_used_when_present() {
        let p = power(&CLASSIC, PLAN_BALANCED, Some(SLIDER_NONE));
        assert_eq!(p.modes(), Mode::ALL);
        assert_eq!(p.route(Mode::High), Some(Route { plan: PLAN_HIGH, slider: None }));
        assert_eq!(p.route(Mode::Performance), Some(Route { plan: PLAN_BALANCED, slider: Some(SLIDER_BEST) }));
        assert_eq!(p.route(Mode::Saver), Some(Route { plan: PLAN_SAVER, slider: None }));
    }

    #[test]
    fn a_pc_with_only_balanced_has_all_four() {
        let p = power(&[PLAN_BALANCED], PLAN_BALANCED, Some(SLIDER_NONE));
        assert_eq!(p.modes(), Mode::ALL);
        let routes = Mode::ALL.map(|m| p.route(m).unwrap()).map(|r| (r.plan, r.slider.unwrap()));
        let expected = [
            (PLAN_BALANCED, SLIDER_BEST),
            (PLAN_LUNAR, SLIDER_NONE),
            (PLAN_BALANCED, SLIDER_NONE),
            (PLAN_BALANCED, SLIDER_SAVER),
        ];
        assert_eq!(routes, expected);
    }

    #[test]
    fn lunars_plan_is_a_step_between_balanced_and_best() {
        // Read on an HP 250 G8, plugged in and on battery.
        assert_eq!(preference(33, Some(25)), 29);
        assert_eq!(preference(50, Some(33)), 41);
        assert_eq!(preference(50, None), 44);
        assert_eq!(preference(33, Some(33)), 29);
        assert_eq!(preference(0, Some(0)), 0);
        // It is not offered as one more plan, nor taken for Balanced.
        let p = power(&[PLAN_LUNAR, PLAN_BALANCED], PLAN_LUNAR, Some(SLIDER_NONE));
        assert_eq!(p.mode(), Some(Mode::Performance));
        assert!(p.others().is_empty());
        assert_eq!(power(&[PLAN_LUNAR, MAKER], MAKER, None).mode(), Some(Mode::Balanced));
    }

    #[test]
    fn every_mode_reads_back_as_itself() {
        let sets: [&[u128]; 5] = [
            &CLASSIC,
            &[PLAN_BALANCED],
            &[PLAN_BALANCED, PLAN_HIGH],
            &[PLAN_SAVER, PLAN_BALANCED, MAKER],
            &[MAKER, PLAN_HIGH],
        ];
        for plans in sets {
            let mut p = power(plans, plans[0], Some(SLIDER_NONE));
            // Also from one mode to the next, not only from a fresh state.
            for mode in Mode::ALL.into_iter().chain(Mode::ALL.into_iter().rev()) {
                p = after(p, mode);
                assert_eq!(p.mode(), Some(mode), "{plans:x?}");
            }
        }
    }

    #[test]
    fn without_the_slider_only_plans_are_used() {
        let p = power(&CLASSIC, PLAN_BALANCED, None);
        assert_eq!(p.modes(), Mode::ALL);
        assert_eq!(p.route(Mode::Performance), Some(Route { plan: PLAN_LUNAR, slider: None }));
        assert_eq!(p.route(Mode::Balanced), Some(Route { plan: PLAN_BALANCED, slider: None }));
        assert_eq!(power(&[PLAN_BALANCED], PLAN_BALANCED, None).modes(), [Mode::Performance, Mode::Balanced]);
        assert!(Power::default().modes().is_empty());
    }

    #[test]
    fn a_pick_survives_a_restart() {
        for mode in Mode::ALL {
            for plugged in [true, false] {
                let pick = Pick { mode, plugged };
                assert_eq!(Pick::parse(&pick.to_text()), Some(pick));
            }
        }
        for bad in ["", "saver", "saver moon", "fast mains"] {
            assert_eq!(Pick::parse(bad), None);
        }
    }

    #[test]
    fn a_pick_follows_the_charger_but_not_a_change_made_elsewhere() {
        let pick = Pick { mode: Mode::Saver, plugged: false };
        assert!(pick.is_due(true) && !pick.is_due(false));
        // Another mode after the charger went in is Windows' own switch.
        assert!(!pick.is_outdated(Some(Mode::Balanced), true));
        assert!(!pick.is_outdated(Some(Mode::Saver), false));
        assert!(pick.is_outdated(Some(Mode::High), false));
        assert!(pick.is_outdated(None, false));
    }

    #[test]
    fn a_makers_plan_is_listed_apart() {
        let p = power(&[PLAN_BALANCED, MAKER], MAKER, Some(SLIDER_BEST));
        assert_eq!(p.mode(), None);
        assert_eq!(p.others().iter().map(|p| p.id).collect::<Vec<_>>(), [MAKER]);
        // It stands in for Balanced where that one is gone.
        let p = power(&[MAKER, PLAN_HIGH], MAKER, Some(SLIDER_NONE));
        assert_eq!(p.mode(), Some(Mode::Balanced));
        assert!(p.others().is_empty());
    }
}
