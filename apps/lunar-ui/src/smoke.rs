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
const STEPS_END: u32 = 49;
/// The same with `--music`, a run of its own for the island around a clock
/// in the middle of the bar.
const MUSIC_END: u32 = 38;
const MUSIC_PLUG_IN: u32 = 24;
const MUSIC_BATTERY_LOW: u32 = 29;
/// The charger goes in, then out with little charge left (after the
/// pairing steps have closed).
const PLUG_IN: u32 = 28;
const BATTERY_LOW: u32 = 33;
/// The battery's menu, then the island after a pick in it.
const SHOW_POWER: u32 = 38;
const POWER_PICKED: u32 = 42;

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
    /// Answers the panel's first question, to see its tabs.
    SetUpWidgets,
    HideWidgets,
    Diagnostics,
    Notify,
    /// A notification as another app would send it (settings check).
    NotifyApp,
    ShowStart,
    StartAllApps,
    HideStart,
    /// A notification that offers to pair a device, then the search it opens.
    NotifyPairing,
    ShowPairing,
    PlugIn,
    BatteryLow,
    ShowPower,
    PowerPicked,
    /// A song begins, plays, pauses and gives way to a radio (`--music`).
    MusicNames,
    MusicPlaying,
    MusicVolume,
    MusicCard,
    MusicNotice,
    MusicPaused,
    MusicLive,
    MusicStop,
    /// No music: the stopwatch has the island, then nothing.
    StopwatchOn,
    StopwatchOff,
    /// The window switcher, as Alt+Tab opens it.
    ShowSwitcher,
    HideSwitcher,
    StartIdle,
    Finish,
}

/// The file the settings check writes commands to (see `--check`).
const COMMANDS: &str = "check-command.txt";
/// Where the settings window writes what can be clicked during a check.
const MAP: &str = "settings-map.txt";

pub struct Smoke {
    seconds: u32,
    tick: u32,
    started: Instant,
    idle_from: Option<(Instant, ProcessUsage)>,
    peak_private: u64,
    /// Follow the commands of the settings check instead of the schedule.
    check: bool,
    /// Play music instead of the usual steps.
    music: bool,
}

impl Smoke {
    /// The `--smoke` argument, if present: run length in seconds (at least
    /// enough for the steps and 10 s of idle).
    pub fn from_args() -> Option<Self> {
        let args: Vec<String> = std::env::args().collect();
        let check = args.iter().any(|a| a == "--check");
        let i = args.iter().position(|a| a == "--smoke" || a == "--check")?;
        let seconds = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(45u32);
        let music = args.iter().any(|a| a == "--music");
        let seconds = seconds.max(if music { MUSIC_END } else { STEPS_END } + 10);
        Some(Self { seconds, tick: 0, started: Instant::now(), idle_from: None, peak_private: 0, check, music })
    }

    /// Advances one second and says what to do now.
    pub fn next(&mut self) -> Step {
        self.tick += 1;
        self.peak_private = self.peak_private.max(process_usage().private);
        if self.check {
            return if self.tick >= self.seconds { Step::Finish } else { command() };
        }
        let step = if self.music { self.music_step() } else { self.usual_step() };
        if step == Step::StartIdle {
            self.idle_from = Some((Instant::now(), process_usage()));
        }
        step
    }

    fn music_step(&self) -> Step {
        match self.tick {
            2 => Step::MusicNames,
            // The names have closed by now.
            8 => Step::MusicPlaying,
            10 => Step::MusicVolume,
            13 => Step::MusicCard,
            15 => Step::MusicNotice,
            21 => Step::MusicPaused,
            22 => Step::MusicLive,
            MUSIC_PLUG_IN => Step::PlugIn,
            MUSIC_BATTERY_LOW => Step::BatteryLow,
            34 => Step::MusicStop,
            35 => Step::StopwatchOn,
            37 => Step::StopwatchOff,
            MUSIC_END => Step::StartIdle,
            t if t >= self.seconds => Step::Finish,
            _ => Step::Nothing,
        }
    }

    fn usual_step(&self) -> Step {
        match self.tick {
            // The launcher stays open longer: the CI script types a query.
            2 => Step::ShowLauncher,
            5 => Step::HideLauncher,
            6 => Step::ShowSettings,
            8 => Step::HideSettings,
            9 => Step::ShowControls,
            11 => Step::HideControls,
            12 => Step::ShowWidgets,
            13 => Step::SetUpWidgets,
            14 => Step::HideWidgets,
            15 => Step::Diagnostics,
            16 => Step::Notify,
            17 => Step::ShowStart,
            18 => Step::StartAllApps,
            19 => Step::HideStart,
            // The first notice has left the island by now.
            22 => Step::NotifyPairing,
            24 => Step::ShowPairing,
            PLUG_IN => Step::PlugIn,
            BATTERY_LOW => Step::BatteryLow,
            SHOW_POWER => Step::ShowPower,
            POWER_PICKED => Step::PowerPicked,
            46 => Step::ShowSwitcher,
            48 => Step::HideSwitcher,
            STEPS_END => Step::StartIdle,
            t if t >= self.seconds => Step::Finish,
            _ => Step::Nothing,
        }
    }

    /// The battery the run pretends to have.
    pub fn battery(&self) -> Battery {
        let (plug_in, low) = if self.music { (MUSIC_PLUG_IN, MUSIC_BATTERY_LOW) } else { (PLUG_IN, BATTERY_LOW) };
        let plugged = (plug_in..low).contains(&self.tick);
        let percent = if self.tick < low { 68 } else { 12 };
        Battery { percent, plugged, charging: plugged, minutes_left: (!plugged).then_some(u32::from(percent) * 3) }
    }

    /// The song the run pretends to play: a minute into it, paused, or a
    /// radio that gives no length.
    pub fn song(step: Step) -> shell_win::media::MediaInfo {
        const SIDE: u32 = 64;
        let art = (0..SIDE * SIDE).flat_map(|i| {
            let (x, y) = ((i % SIDE * 4) as u8, (i / SIDE * 4) as u8);
            [90, y / 2, 255 - x / 2, 255]
        });
        let live = step == Step::MusicLive;
        shell_win::media::MediaInfo {
            title: if live { "Radio Lunar" } else { "Bohemian Rhapsody" }.into(),
            artist: if live { "" } else { "Queen" }.into(),
            app_id: "Lunar".into(),
            playing: step != Step::MusicPaused,
            can_play_pause: true,
            can_previous: !live,
            can_next: !live,
            artwork: Some(shell_win::media::Artwork { size: SIDE, height: SIDE, bgra: art.collect(), key: 1 }),
            position_ms: 124_000,
            duration_ms: if live { 0 } else { 355_000 },
            read_at: Some(Instant::now()),
            ..Default::default()
        }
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

/// The step the settings check asks for, taken from its file.
fn command() -> Step {
    let path = lunar_core::config::log_dir().join(COMMANDS);
    let Ok(text) = std::fs::read_to_string(&path) else { return Step::Nothing };
    let _ = std::fs::remove_file(&path);
    match text.trim() {
        "settings" => Step::ShowSettings,
        "settings-hide" => Step::HideSettings,
        "launcher" => Step::ShowLauncher,
        "launcher-hide" => Step::HideLauncher,
        "controls" => Step::ShowControls,
        "controls-hide" => Step::HideControls,
        "widgets" => Step::ShowWidgets,
        "widgets-hide" => Step::HideWidgets,
        "start" => Step::ShowStart,
        "start-hide" => Step::HideStart,
        "notify" => Step::Notify,
        "notify-app" => Step::NotifyApp,
        "switcher" => Step::ShowSwitcher,
        "switcher-hide" => Step::HideSwitcher,
        "finish" => Step::Finish,
        other => {
            log::warn!("settings check: unknown command {other:?}");
            Step::Nothing
        }
    }
}

/// True when this process was started for the settings check
/// (`--check <seconds>`): Lunar runs as usual, and
/// `.github/scripts/settings_check.py` works its settings window with the
/// real mouse and looks at what each change does.
pub fn checking() -> bool {
    use std::sync::OnceLock;
    static CHECK: OnceLock<bool> = OnceLock::new();
    *CHECK.get_or_init(|| std::env::args().any(|a| a == "--check"))
}

/// Writes what the settings window shows and where, for the check.
pub fn write_map(text: &str) {
    let path = lunar_core::config::log_dir().join(MAP);
    if let Err(e) = std::fs::write(&path, text) {
        log::warn!("settings map not written: {e}");
    }
}

/// True when this process was started for a smoke run. Global settings
/// such as banner suppression stay untouched during those runs.
pub fn running() -> bool {
    std::env::args().any(|a| a == "--smoke")
}
