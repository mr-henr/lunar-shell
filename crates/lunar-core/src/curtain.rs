//! What Lunar remembers about the picture Windows shows before the PIN.

/// Kept in `curtain.txt`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// Lunar turned Windows' policy on, so Lunar may turn it off.
    pub ours: bool,
    /// The build of Windows that was seen to ignore the policy. An update of
    /// Windows gets a new chance.
    pub ignored_by: Option<u32>,
}

impl Record {
    pub fn to_text(&self) -> String {
        let build = self.ignored_by.map_or(String::new(), |b| format!("ignored_by={b}\n"));
        format!("ours={}\n{build}", self.ours)
    }

    pub fn from_text(text: &str) -> Self {
        let mut record = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key.trim() {
                "ours" => record.ours = value.trim() == "true",
                "ignored_by" => record.ignored_by = value.trim().parse().ok(),
                _ => {}
            }
        }
        record
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_survives_the_file() {
        for record in [
            Record::default(),
            Record { ours: true, ignored_by: None },
            Record { ours: true, ignored_by: Some(19045) },
            Record { ours: false, ignored_by: Some(26200) },
        ] {
            assert_eq!(Record::from_text(&record.to_text()), record);
        }
    }

    #[test]
    fn a_damaged_file_claims_nothing() {
        assert_eq!(Record::from_text("ours\nignored_by=soon\n?"), Record::default());
    }
}
