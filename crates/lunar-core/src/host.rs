//! What the Windows Lunar runs on can do: its version, its edition and
//! whether the PC has a battery. Options that depend on one of these say
//! so with a [`Requirement`]; where it is not met, the settings app shows
//! the option turned off with the reason, instead of an option that does
//! nothing.

use crate::i18n::Lang;

/// The first build of Windows 11.
pub const WINDOWS_11: u32 = 22000;

/// The edition of Windows, from `EditionID` in the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// Home, Home Single Language, Home China.
    Home,
    /// Pro, Pro for Workstations, Pro Education.
    Pro,
    Enterprise,
    Education,
    Server,
    /// An edition this build does not know; nothing is refused for it.
    Unknown,
}

impl Edition {
    /// Reads `EditionID` (`"Core"`, `"CoreSingleLanguage"`, `"Professional"`, …).
    pub fn from_id(id: &str) -> Edition {
        let id = id.to_ascii_lowercase();
        if id.starts_with("server") {
            Edition::Server
        } else if id.starts_with("core") {
            Edition::Home
        } else if id.starts_with("enterprise") || id.starts_with("iot") {
            Edition::Enterprise
        } else if id.starts_with("professionaleducation") || id.starts_with("professional") {
            Edition::Pro
        } else if id.starts_with("education") {
            Edition::Education
        } else {
            Edition::Unknown
        }
    }

    fn name(self) -> &'static str {
        match self {
            Edition::Home => "Home",
            Edition::Pro => "Pro",
            Edition::Enterprise => "Enterprise",
            Edition::Education => "Education",
            Edition::Server => "Server",
            Edition::Unknown => "?",
        }
    }
}

/// Something Windows refused when Lunar tried it, found out at run time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The name a [`Requirement::Proven`] gives.
    pub check: &'static str,
    pub en: String,
    pub pt: String,
}

/// The PC Lunar runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// `CurrentBuildNumber`; 0 when it could not be read.
    pub build: u32,
    pub edition: Edition,
    /// Windows reports a system battery.
    pub battery: bool,
    /// What failed when tried on this PC.
    pub refused: Vec<Refusal>,
}

impl Default for Host {
    /// A host that can do everything: used where nothing was read, so no
    /// option is refused by mistake.
    fn default() -> Self {
        Host { build: 0, edition: Edition::Unknown, battery: true, refused: Vec::new() }
    }
}

impl Host {
    /// Records that `check` failed on this PC, with the reason in both
    /// languages (without the "Unavailable:" in front).
    pub fn refuse(&mut self, check: &'static str, en: impl Into<String>, pt: impl Into<String>) {
        self.refused.retain(|r| r.check != check);
        self.refused.push(Refusal { check, en: en.into(), pt: pt.into() });
    }

    fn refusal(&self, check: &str) -> Option<&Refusal> {
        self.refused.iter().find(|r| r.check == check)
    }

    pub fn windows11(&self) -> bool {
        self.build >= WINDOWS_11
    }

    fn name(&self) -> String {
        let version = if self.windows11() { "Windows 11" } else { "Windows 10" };
        match self.edition {
            Edition::Unknown => version.to_string(),
            e => format!("{version} {}", e.name()),
        }
    }
}

/// What an option needs from the PC to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    /// Windows 11.
    Windows11,
    /// At least this build (its release name for the message).
    Build(u32, &'static str),
    /// One of these editions.
    Editions(&'static [Edition]),
    /// A battery.
    Battery,
    /// Works unless trying it failed on this PC ([`Host::refuse`] with
    /// this name): for limits that no version or edition tells in advance.
    Proven(&'static str),
}

impl Requirement {
    fn met(self, host: &Host) -> bool {
        match self {
            // An unread build refuses nothing.
            Requirement::Windows11 => host.build == 0 || host.windows11(),
            Requirement::Build(b, _) => host.build == 0 || host.build >= b,
            Requirement::Editions(list) => host.edition == Edition::Unknown || list.contains(&host.edition),
            Requirement::Battery => host.battery,
            Requirement::Proven(check) => host.refusal(check).is_none(),
        }
    }

    fn reason(self, host: &Host, lang: Lang) -> String {
        let pt = lang == Lang::PtBr;
        match self {
            Requirement::Windows11 if pt => {
                format!("Indisponível: precisa do Windows 11, e este PC tem {}.", host.name())
            }
            Requirement::Windows11 => format!("Unavailable: needs Windows 11, and this PC has {}.", host.name()),
            Requirement::Build(_, release) if pt => {
                format!(
                    "Indisponível: precisa do Windows {release} ou mais novo, e este PC tem a build {}.",
                    host.build
                )
            }
            Requirement::Build(_, release) => {
                format!("Unavailable: needs Windows {release} or later, and this PC has build {}.", host.build)
            }
            Requirement::Editions(list) => {
                let names: Vec<&str> = list.iter().map(|e| e.name()).collect();
                let names = names.join(", ");
                if pt {
                    format!("Indisponível: o {} não permite isso (só {names}).", host.name())
                } else {
                    format!("Unavailable: {} does not allow this (only {names}).", host.name())
                }
            }
            Requirement::Battery if pt => "Indisponível: este PC não tem bateria.".to_string(),
            Requirement::Battery => "Unavailable: this PC has no battery.".to_string(),
            Requirement::Proven(check) => match (host.refusal(check), pt) {
                (Some(r), true) => format!("Indisponível: {}", r.pt),
                (Some(r), false) => format!("Unavailable: {}", r.en),
                (None, _) => String::new(),
            },
        }
    }
}

/// Why an option with these requirements cannot work on `host`, in words;
/// `None` when it can.
pub fn unavailable(requires: &[Requirement], host: &Host, lang: Lang) -> Option<String> {
    requires.iter().find(|r| !r.met(host)).map(|r| r.reason(host, lang))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home10() -> Host {
        Host { build: 19045, edition: Edition::Home, battery: false, refused: Vec::new() }
    }

    #[test]
    fn editions_are_read_from_their_ids() {
        assert_eq!(Edition::from_id("CoreSingleLanguage"), Edition::Home);
        assert_eq!(Edition::from_id("Core"), Edition::Home);
        assert_eq!(Edition::from_id("Professional"), Edition::Pro);
        assert_eq!(Edition::from_id("ProfessionalWorkstation"), Edition::Pro);
        assert_eq!(Edition::from_id("Enterprise"), Edition::Enterprise);
        assert_eq!(Edition::from_id("IoTEnterprise"), Edition::Enterprise);
        assert_eq!(Edition::from_id("Education"), Edition::Education);
        assert_eq!(Edition::from_id("ServerDatacenter"), Edition::Server);
        assert_eq!(Edition::from_id("SomethingNew"), Edition::Unknown);
    }

    #[test]
    fn unmet_requirements_say_why_in_both_languages() {
        let pt = unavailable(&[Requirement::Windows11], &home10(), Lang::PtBr).unwrap();
        assert_eq!(pt, "Indisponível: precisa do Windows 11, e este PC tem Windows 10 Home.");
        let en = unavailable(&[Requirement::Battery], &home10(), Lang::En).unwrap();
        assert_eq!(en, "Unavailable: this PC has no battery.");
        let only = &[Edition::Enterprise, Edition::Education];
        let pt = unavailable(&[Requirement::Editions(only)], &home10(), Lang::PtBr).unwrap();
        assert_eq!(pt, "Indisponível: o Windows 10 Home não permite isso (só Enterprise, Education).");
        let pt = unavailable(&[Requirement::Build(22621, "11 22H2")], &home10(), Lang::PtBr).unwrap();
        assert!(pt.contains("19045"));
    }

    #[test]
    fn met_or_unknown_refuses_nothing() {
        let laptop11 = Host { build: 26100, edition: Edition::Pro, battery: true, refused: Vec::new() };
        let all = [Requirement::Windows11, Requirement::Battery, Requirement::Editions(&[Edition::Pro])];
        assert_eq!(unavailable(&all, &laptop11, Lang::En), None);
        assert_eq!(unavailable(&all, &Host::default(), Lang::En), None);
        assert_eq!(unavailable(&[], &home10(), Lang::En), None);
    }

    #[test]
    fn a_refusal_found_in_use_turns_its_option_off() {
        let mut host = home10();
        let needs = [Requirement::Proven("lock_curtain")];
        assert_eq!(unavailable(&needs, &host, Lang::PtBr), None);
        host.refuse("lock_curtain", "Windows ignored the setting.", "o Windows ignorou a configuração.");
        let pt = unavailable(&needs, &host, Lang::PtBr).unwrap();
        assert_eq!(pt, "Indisponível: o Windows ignorou a configuração.");
    }
}
