//! Which picture goes on Windows' lock screen, and the record of what was
//! there before.

use crate::config::{LockPicture, ThemeLook};

/// The name of the picture `picture` stands for with the visual style
/// `look`; `None` leaves Windows' own.
pub fn name(picture: LockPicture, look: ThemeLook) -> Option<&'static str> {
    Some(match (picture, look) {
        (LockPicture::Windows, _) => return None,
        (LockPicture::Ring, _) | (LockPicture::Match, ThemeLook::Eclipse) => "ring",
        (LockPicture::Crescent, _) | (LockPicture::Match, ThemeLook::Luar) => "crescent",
        (LockPicture::Tide, _) | (LockPicture::Match, ThemeLook::Classic) => "tide",
        (LockPicture::Blood, _) => "blood",
        (LockPicture::Earth, _) => "earth",
        (LockPicture::Aurora, _) => "aurora",
    })
}

/// What Lunar put on the lock screen and what was there before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// The name of Lunar's picture there now.
    pub now: String,
    /// The copy of the picture there before, if it could be read.
    pub before: Option<String>,
    /// Windows was showing a new picture each day (Spotlight).
    pub spotlight: bool,
}

impl Record {
    /// The record as text, one `name=value` a line.
    pub fn to_text(&self) -> String {
        let before = self.before.as_ref().map(|b| format!("before={b}\n")).unwrap_or_default();
        format!("now={}\n{before}spotlight={}\n", self.now, u8::from(self.spotlight))
    }

    /// `None` when `text` is not a record.
    pub fn from_text(text: &str) -> Option<Self> {
        let value = |name: &str| text.lines().filter_map(|l| l.split_once('=')).find(|(n, _)| *n == name);
        Some(Self {
            now: value("now")?.1.to_string(),
            before: value("before").map(|(_, v)| v.to_string()),
            spotlight: value("spotlight").is_some_and(|(_, v)| v == "1"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_follows_the_look() {
        assert_eq!(name(LockPicture::Match, ThemeLook::Eclipse), Some("ring"));
        assert_eq!(name(LockPicture::Match, ThemeLook::Luar), Some("crescent"));
        assert_eq!(name(LockPicture::Match, ThemeLook::Classic), Some("tide"));
        assert_eq!(name(LockPicture::Blood, ThemeLook::Classic), Some("blood"));
        assert_eq!(name(LockPicture::Windows, ThemeLook::Eclipse), None);
    }

    #[test]
    fn the_record_round_trips() {
        let full = Record { now: "ring".into(), before: Some(r"C:\a=b\x.jpg".into()), spotlight: true };
        assert_eq!(Record::from_text(&full.to_text()), Some(full));
        let bare = Record { now: "tide".into(), ..Default::default() };
        assert_eq!(Record::from_text(&bare.to_text()), Some(bare));
        assert_eq!(Record::from_text(""), None);
    }
}
