//! `lunar-ui --smoke <seconds>`: a self-test for CI on a real Windows
//! desktop. Lunar starts as usual, opens and closes every surface on a
//! schedule, writes a diagnostics report, shows a notice in the island,
//! then sits idle and measures its
//! own memory and CPU before exiting. The result goes to
//! `%LOCALAPPDATA%\Lunar\logs\smoke.txt`.

use lunar_core::battery::Battery;
use shell_win::sysinfo::{process_usage, processor_count, ProcessUsage};
use std::time::Instant;

/// Ticks once a second on the dock window.
pub const TIMER_SMOKE: usize = 42;
/// Seconds of steps before the idle measurement starts.
const STEPS_END: u32 = 34;
/// The charger goes in, then out with little charge left.
const PLUG_IN: u32 = 23;
const BATTERY_LOW: u32 = 28;

/// What the smoke run asks the app to do at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    ShowLauncher,
    HideLauncher,
    ShowSettings,
    HideSettings,
    ShowControls,
    HideControls,
    ShowWidgets,
    HideWidgets,
    Diagnostics,
    Notify,
    ShowStart,
    StartAllApps,
    HideStart,
    PlugIn,
    BatteryLow,
    StartIdle,
    Finish,
}

pub struct Smoke {
    seconds: u32,
    tick: u32,
    started: Instant,
    idle_from: Option<(Instant, ProcessUsage)>,
    peak_private: u64,
}

impl Smoke {
    /// The `--smoke` argument, if present: run length in seconds (at least
    /// enough for the steps and 10 s of idle).
    pub fn from_args() -> Option<Self> {
        let args: Vec<String> = std::env::args().collect();
        let i = args.iter().position(|a| a == "--smoke")?;
        let seconds = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(45u32).max(STEPS_END + 10);
        Some(Self { seconds, tick: 0, started: Instant::now(), idle_from: None, peak_private: 0 })
    }

    /// Advances one second and says what to do now.
    pub fn next(&mut self) -> Step {
        self.tick += 1;
        self.peak_private = self.peak_private.max(process_usage().private);
        match self.tick {
            // The launcher stays open longer: the CI script types a query.
            2 => Step::ShowLauncher,
            5 => Step::HideLauncher,
            6 => Step::ShowSettings,
            8 => Step::HideSettings,
            9 => Step::ShowControls,
            11 => Step::HideControls,
            12 => Step::ShowWidgets,
            14 => Step::HideWidgets,
            15 => Step::Diagnostics,
            16 => Step::Notify,
            17 => Step::ShowStart,
            18 => Step::StartAllApps,
            19 => Step::HideStart,
            PLUG_IN => Step::PlugIn,
            BATTERY_LOW => Step::BatteryLow,
            STEPS_END => {
                self.idle_from = Some((Instant::now(), process_usage()));
                Step::StartIdle
            }
            t if t >= self.seconds => Step::Finish,
            _ => Step::Nothing,
        }
    }

    /// The battery the run pretends to have.
    pub fn battery(&self) -> Battery {
        let plugged = (PLUG_IN..BATTERY_LOW).contains(&self.tick);
        let percent = if self.tick < BATTERY_LOW { 68 } else { 12 };
        Battery { percent, plugged, charging: plugged, minutes_left: (!plugged).then_some(u32::from(percent) * 3) }
    }

    /// Writes the measurements to `smoke.txt` and the log; returns the text.
    pub fn report(&self) -> String {
        let now = process_usage();
        let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
        let (idle_s, cpu_core, cpu_machine) = match self.idle_from {
            Some((at, before)) => {
                let wall = at.elapsed().as_secs_f64().max(0.001);
                let cpu = (now.cpu_time.saturating_sub(before.cpu_time)) as f64 / 1e7;
                let core = cpu / wall * 100.0;
                (wall, core, core / processor_count() as f64)
            }
            None => (0.0, 0.0, 0.0),
        };
        let text = format!(
            "windows={}\nrun_seconds={:.1}\nidle_seconds={idle_s:.1}\nprivate_mb={:.1}\npeak_private_mb={:.1}\n\
             working_set_mb={:.1}\nidle_cpu_percent_of_one_core={cpu_core:.2}\nidle_cpu_percent_of_machine={cpu_machine:.3}\n",
            shell_win::sysinfo::os_description(),
            self.started.elapsed().as_secs_f64(),
            mb(now.private),
            mb(self.peak_private.max(now.private)),
            mb(now.working_set),
        );
        let path = lunar_core::config::log_dir().join("smoke.txt");
        if let Err(e) = std::fs::write(&path, &text) {
            log::error!("smoke report not written: {e}");
        }
        log::info!("smoke run finished:\n{text}");
        text
    }
}

/// True when this process was started for a smoke run. Global settings
/// such as banner suppression stay untouched during those runs.
pub fn running() -> bool {
    std::env::args().any(|a| a == "--smoke")
}
