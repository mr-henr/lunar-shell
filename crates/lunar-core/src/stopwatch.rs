//! The island's stopwatch: start, pause, resume and reset, on a clock of
//! milliseconds the caller passes in (so it is testable and never drifts).

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stopwatch {
    /// Time counted before the current run.
    banked_ms: u64,
    /// When the current run started, while running.
    since: Option<u64>,
    /// Started at least once since the last reset.
    on: bool,
}

impl Stopwatch {
    /// Starts from zero, or resumes when paused.
    pub fn start(&mut self, now: u64) {
        if self.since.is_none() {
            self.since = Some(now);
            self.on = true;
        }
    }

    pub fn pause(&mut self, now: u64) {
        if let Some(t) = self.since.take() {
            self.banked_ms += now.saturating_sub(t);
        }
    }

    /// Pauses a running stopwatch, resumes a paused one.
    pub fn toggle(&mut self, now: u64) {
        if self.running() {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    /// Back to zero, stopped and put away.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// Started and not reset: the island shows it, running or paused.
    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn elapsed_ms(&self, now: u64) -> u64 {
        self.banked_ms + self.since.map_or(0, |t| now.saturating_sub(t))
    }
}

/// "0:07", "12:34" or "1:02:03".
pub fn format(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_runs_and_skips_pauses() {
        let mut w = Stopwatch::default();
        assert!(!w.is_on());
        w.start(1_000);
        assert_eq!(w.elapsed_ms(4_000), 3_000);
        w.pause(4_000);
        assert_eq!(w.elapsed_ms(60_000), 3_000);
        w.toggle(10_000);
        assert!(w.running());
        assert_eq!(w.elapsed_ms(12_500), 5_500);
        w.reset();
        assert!(!w.is_on() && w.elapsed_ms(99_000) == 0);
    }

    #[test]
    fn formats_like_a_clock() {
        assert_eq!(format(7_900), "0:07");
        assert_eq!(format(754_000), "12:34");
        assert_eq!(format(3_723_000), "1:02:03");
    }
}
