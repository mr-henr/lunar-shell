//! Widgets model: tasks, a quick note, a kanban board, the pomodoro timer
//! and weather data. Platform independent; the panel draws them and the
//! Windows side fetches the weather.

use crate::i18n::Lang;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Longest text kept for a task or a card.
pub const MAX_ITEM_CHARS: usize = 200;
/// Longest quick note kept.
pub const MAX_NOTE_CHARS: usize = 4000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

/// Kanban columns, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    Todo,
    Doing,
    Done,
}

impl Column {
    pub const ALL: [Column; 3] = [Column::Todo, Column::Doing, Column::Done];

    pub fn next(self) -> Option<Column> {
        match self {
            Column::Todo => Some(Column::Doing),
            Column::Doing => Some(Column::Done),
            Column::Done => None,
        }
    }

    pub fn prev(self) -> Option<Column> {
        match self {
            Column::Todo => None,
            Column::Doing => Some(Column::Todo),
            Column::Done => Some(Column::Doing),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: u64,
    pub text: String,
    pub column: Column,
}

/// A place for the weather widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// Everything the widgets keep between sessions, in `widgets.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetData {
    pub tasks: Vec<Task>,
    pub note: String,
    pub cards: Vec<Card>,
    pub place: Option<Place>,
    /// Focus sessions finished on `pomodoro_day` (a `YYYY-MM-DD` date).
    pub pomodoros: u32,
    pub pomodoro_day: String,
    /// World clocks, in the order they were added.
    #[serde(default)]
    pub clocks: Vec<WorldClock>,
    /// Folder the photo widget shows pictures from.
    #[serde(default)]
    pub photo_folder: String,
    next_id: u64,
}

/// A city's clock: its offset from UTC, looked up once a day (so summer
/// time is followed) with Open-Meteo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldClock {
    pub place: Place,
    pub utc_offset_seconds: i32,
    /// `YYYY-MM-DD` of the last lookup.
    pub checked: String,
}

/// World clocks kept at most.
pub const MAX_CLOCKS: usize = 4;

impl WorldClock {
    /// Local time there as (hour, minute), from UTC minutes since midnight.
    pub fn time(&self, utc_minutes: i32) -> (u32, u32) {
        let m = (utc_minutes + self.utc_offset_seconds / 60).rem_euclid(24 * 60);
        ((m / 60) as u32, (m % 60) as u32)
    }

    /// Difference from local time, such as "+4h", "-3h30" or "".
    pub fn difference(&self, local_offset_seconds: i32) -> String {
        let d = (self.utc_offset_seconds - local_offset_seconds) / 60;
        if d == 0 {
            return String::new();
        }
        let sign = if d > 0 { '+' } else { '-' };
        let (h, m) = (d.abs() / 60, d.abs() % 60);
        if m == 0 {
            format!("{sign}{h}h")
        } else {
            format!("{sign}{h}h{m:02}")
        }
    }
}

/// Open-Meteo request whose answer carries the place's UTC offset.
pub fn offset_url(place: &Place) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=is_day&timezone=auto",
        place.latitude, place.longitude
    )
}

pub fn parse_offset(json: &str) -> Option<i32> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("utc_offset_seconds")?.as_i64().map(|s| s as i32)
}

fn clean(text: &str) -> Option<String> {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_ITEM_CHARS).collect();
    (!t.is_empty()).then_some(t)
}

impl WidgetData {
    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Adds a task at the end of the open ones; ignores blank text.
    pub fn add_task(&mut self, text: &str) -> Option<u64> {
        let text = clean(text)?;
        let id = self.new_id();
        let at = self.tasks.iter().position(|t| t.done).unwrap_or(self.tasks.len());
        self.tasks.insert(at, Task { id, text, done: false });
        Some(id)
    }

    /// Checks or unchecks a task; done tasks sink below the open ones.
    pub fn toggle_task(&mut self, id: u64) {
        let Some(pos) = self.tasks.iter().position(|t| t.id == id) else { return };
        let mut task = self.tasks.remove(pos);
        task.done = !task.done;
        let at = if task.done {
            self.tasks.len()
        } else {
            self.tasks.iter().position(|t| t.done).unwrap_or(self.tasks.len())
        };
        self.tasks.insert(at, task);
    }

    pub fn remove_task(&mut self, id: u64) {
        self.tasks.retain(|t| t.id != id);
    }

    pub fn clear_done(&mut self) {
        self.tasks.retain(|t| !t.done);
    }

    pub fn set_note(&mut self, text: &str) {
        self.note = text.chars().take(MAX_NOTE_CHARS).collect();
    }

    pub fn add_card(&mut self, text: &str, column: Column) -> Option<u64> {
        let text = clean(text)?;
        let id = self.new_id();
        self.cards.push(Card { id, text, column });
        Some(id)
    }

    /// Moves a card one column right (`forward`) or left.
    pub fn move_card(&mut self, id: u64, forward: bool) {
        let Some(pos) = self.cards.iter().position(|c| c.id == id) else { return };
        let col = self.cards[pos].column;
        if let Some(to) = if forward { col.next() } else { col.prev() } {
            // Arrive at the end of the new column.
            let mut card = self.cards.remove(pos);
            card.column = to;
            self.cards.push(card);
        }
    }

    pub fn remove_card(&mut self, id: u64) {
        self.cards.retain(|c| c.id != id);
    }

    pub fn cards_in(&self, column: Column) -> impl Iterator<Item = &Card> {
        self.cards.iter().filter(move |c| c.column == column)
    }

    /// Counts a finished focus session, restarting the count each day.
    pub fn count_pomodoro(&mut self, today: &str) {
        if self.pomodoro_day != today {
            self.pomodoro_day = today.to_string();
            self.pomodoros = 0;
        }
        self.pomodoros += 1;
    }

    /// Sessions finished today.
    pub fn pomodoros_on(&self, today: &str) -> u32 {
        if self.pomodoro_day == today {
            self.pomodoros
        } else {
            0
        }
    }

    pub fn load(path: &Path) -> Self {
        let mut data: WidgetData =
            std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        let max = data.tasks.iter().map(|t| t.id).chain(data.cards.iter().map(|c| c.id)).max().unwrap_or(0);
        data.next_id = data.next_id.max(max);
        data
    }

    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match toml::to_string(self) {
            Ok(text) => {
                // Write then rename, so a crash never leaves half a file.
                let tmp = path.with_extension("toml.tmp");
                if std::fs::write(&tmp, text).is_ok() {
                    let _ = std::fs::rename(&tmp, path);
                }
            }
            Err(e) => log::warn!("widgets not saved: {e}"),
        }
    }
}

// ---------------------------------------------------------------- pomodoro

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

/// Lengths of the pomodoro phases.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PomodoroTimes {
    pub focus_ms: u64,
    pub short_ms: u64,
    pub long_ms: u64,
    /// A long break after this many focus sessions.
    pub long_every: u32,
}

impl Default for PomodoroTimes {
    fn default() -> Self {
        Self { focus_ms: 25 * 60_000, short_ms: 5 * 60_000, long_ms: 15 * 60_000, long_every: 4 }
    }
}

/// Pomodoro timer. Time is passed in (milliseconds from any fixed origin)
/// so it can be tested without waiting.
#[derive(Debug, Clone, PartialEq)]
pub struct Pomodoro {
    pub times: PomodoroTimes,
    pub phase: Phase,
    /// When the running phase ends; `None` while paused or stopped.
    ends_at: Option<u64>,
    /// Time left while paused.
    left: u64,
    /// Focus sessions finished in the current cycle.
    pub done_in_cycle: u32,
}

impl Pomodoro {
    pub fn new(times: PomodoroTimes) -> Self {
        Self { times, phase: Phase::Focus, ends_at: None, left: times.focus_ms, done_in_cycle: 0 }
    }

    pub fn length(&self, phase: Phase) -> u64 {
        match phase {
            Phase::Focus => self.times.focus_ms,
            Phase::ShortBreak => self.times.short_ms,
            Phase::LongBreak => self.times.long_ms,
        }
    }

    pub fn running(&self) -> bool {
        self.ends_at.is_some()
    }

    /// True when nothing was started in this phase yet.
    pub fn untouched(&self) -> bool {
        !self.running() && self.left == self.length(self.phase)
    }

    pub fn remaining(&self, now: u64) -> u64 {
        match self.ends_at {
            Some(end) => end.saturating_sub(now),
            None => self.left,
        }
    }

    /// Share of the phase already gone, 0 to 1.
    pub fn progress(&self, now: u64) -> f32 {
        let len = self.length(self.phase).max(1);
        1.0 - self.remaining(now) as f32 / len as f32
    }

    pub fn start(&mut self, now: u64) {
        if self.ends_at.is_none() {
            self.ends_at = Some(now + self.left);
        }
    }

    pub fn pause(&mut self, now: u64) {
        if let Some(end) = self.ends_at.take() {
            self.left = end.saturating_sub(now);
        }
    }

    pub fn toggle(&mut self, now: u64) {
        if self.running() {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    /// Stops and rewinds the current phase.
    pub fn reset(&mut self) {
        self.ends_at = None;
        self.left = self.length(self.phase);
    }

    /// Jumps to the next phase, stopped.
    pub fn skip(&mut self) {
        self.advance(false);
    }

    fn advance(&mut self, finished_focus: bool) {
        self.phase = match self.phase {
            Phase::Focus => {
                if finished_focus {
                    self.done_in_cycle += 1;
                }
                if self.done_in_cycle >= self.times.long_every.max(1) {
                    self.done_in_cycle = 0;
                    Phase::LongBreak
                } else {
                    Phase::ShortBreak
                }
            }
            Phase::ShortBreak | Phase::LongBreak => Phase::Focus,
        };
        self.ends_at = None;
        self.left = self.length(self.phase);
    }

    /// Call periodically. When the running phase has ended, moves to the
    /// next one (stopped, or running when `auto_start`) and returns the
    /// phase that finished.
    pub fn tick(&mut self, now: u64, auto_start: bool) -> Option<Phase> {
        let end = self.ends_at?;
        if now < end {
            return None;
        }
        let finished = self.phase;
        self.advance(finished == Phase::Focus);
        if auto_start {
            self.start(end.max(now.saturating_sub(1000)));
        }
        Some(finished)
    }
}

/// "mm:ss" for a duration in milliseconds, rounding up so 0:00 only shows
/// when time is really up.
pub fn clock(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    format!("{:02}:{:02}", s / 60, s % 60)
}

// ---------------------------------------------------------------- calendar

/// Days in `month` (1 to 12) of `year`.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// Day of the week, 0 = Sunday, for a date in the Gregorian calendar.
pub fn weekday(year: i32, month: u32, day: u32) -> u32 {
    // Sakamoto's method.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    ((y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day as i32).rem_euclid(7)) as u32
}

/// The month as weeks starting on Sunday: each cell is a day of the month
/// or 0 for the days of the months around it.
pub fn month_grid(year: i32, month: u32) -> Vec<[u32; 7]> {
    let first = weekday(year, month, 1) as usize;
    let days = days_in_month(year, month);
    let mut weeks = vec![[0u32; 7]];
    let mut col = first;
    for d in 1..=days {
        if col == 7 {
            weeks.push([0; 7]);
            col = 0;
        }
        weeks.last_mut().expect("one week at least")[col] = d;
        col += 1;
    }
    weeks
}

/// Month name and weekday initials (Sunday first).
pub fn calendar_names(month: u32, lang: Lang) -> (&'static str, [&'static str; 7]) {
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const PT: [&str; 12] = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ];
    let i = (month.clamp(1, 12) - 1) as usize;
    match lang {
        Lang::En => (EN[i], ["S", "M", "T", "W", "T", "F", "S"]),
        Lang::PtBr => (PT[i], ["D", "S", "T", "Q", "Q", "S", "S"]),
    }
}

// ----------------------------------------------------------------- weather

/// Current weather from Open-Meteo.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub temperature: f32,
    pub apparent: f32,
    pub code: u32,
    pub is_day: bool,
    pub high: f32,
    pub low: f32,
    pub humidity: f32,
    pub wind: f32,
    /// The next hours, starting with the current one.
    pub hours: Vec<HourForecast>,
}

/// One hour of the forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct HourForecast {
    /// Local hour of day, 0 to 23.
    pub hour: u32,
    pub temperature: f32,
    pub code: u32,
    pub is_day: bool,
}

/// Hours of forecast fetched with the current weather.
pub const FORECAST_HOURS: usize = 6;

/// Open-Meteo forecast request (no key needed).
pub fn forecast_url(place: &Place, fahrenheit: bool) -> String {
    let unit = if fahrenheit { "&temperature_unit=fahrenheit" } else { "" };
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,is_day,weather_code,wind_speed_10m\
         &hourly=temperature_2m,weather_code,is_day&forecast_hours={FORECAST_HOURS}\
         &daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto{unit}",
        place.latitude, place.longitude
    )
}

/// Open-Meteo geocoding request for a city name.
pub fn geocode_url(name: &str, lang: Lang) -> String {
    let lang = match lang {
        Lang::PtBr => "pt",
        Lang::En => "en",
    };
    let mut q = String::new();
    for b in name.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => q.push(b as char),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=1&language={lang}&format=json")
}

pub fn parse_forecast(json: &str) -> Option<Weather> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let cur = v.get("current")?;
    let num = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_f64()).map(|x| x as f32);
    let first = |k: &str| v.get("daily")?.get(k)?.get(0)?.as_f64().map(|x| x as f32);
    Some(Weather {
        temperature: num(cur, "temperature_2m")?,
        apparent: num(cur, "apparent_temperature").unwrap_or(f32::NAN),
        code: cur.get("weather_code")?.as_u64()? as u32,
        is_day: cur.get("is_day").and_then(|x| x.as_u64()).unwrap_or(1) == 1,
        high: first("temperature_2m_max").unwrap_or(f32::NAN),
        low: first("temperature_2m_min").unwrap_or(f32::NAN),
        humidity: num(cur, "relative_humidity_2m").unwrap_or(f32::NAN),
        wind: num(cur, "wind_speed_10m").unwrap_or(f32::NAN),
        hours: parse_hours(&v),
    })
}

/// The `hourly` block: local times like "2026-12-09T13:00" with their
/// temperature and code. Missing or short blocks give fewer hours.
fn parse_hours(v: &serde_json::Value) -> Vec<HourForecast> {
    let Some(h) = v.get("hourly") else { return Vec::new() };
    let list = |k: &str| h.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let (times, temps, codes, days) = (list("time"), list("temperature_2m"), list("weather_code"), list("is_day"));
    times
        .iter()
        .zip(&temps)
        .zip(&codes)
        .enumerate()
        .filter_map(|(i, ((t, temp), code))| {
            Some(HourForecast {
                hour: t.as_str()?.get(11..13)?.parse().ok()?,
                temperature: temp.as_f64()? as f32,
                code: code.as_u64()? as u32,
                is_day: days.get(i).and_then(|d| d.as_u64()).unwrap_or(1) == 1,
            })
        })
        .take(FORECAST_HOURS)
        .collect()
}

/// First geocoding result, named "City, Region, Country" without repeats.
pub fn parse_geocode(json: &str) -> Option<Place> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let r = v.get("results")?.get(0)?;
    let mut parts: Vec<&str> = Vec::new();
    for key in ["name", "admin1", "country"] {
        if let Some(s) = r.get(key).and_then(|x| x.as_str()) {
            if !s.is_empty() && !parts.contains(&s) {
                parts.push(s);
            }
        }
    }
    Some(Place {
        name: parts.join(", "),
        latitude: r.get("latitude")?.as_f64()?,
        longitude: r.get("longitude")?.as_f64()?,
    })
}

/// Emoji and description for a WMO weather code.
pub fn describe(code: u32, is_day: bool, lang: Lang) -> (&'static str, &'static str) {
    let pt = lang == Lang::PtBr;
    let pick = |en: &'static str, ptbr: &'static str| if pt { ptbr } else { en };
    match code {
        0 => (if is_day { "☀️" } else { "🌙" }, pick("Clear", "Céu limpo")),
        1 => (if is_day { "🌤️" } else { "🌙" }, pick("Mostly clear", "Poucas nuvens")),
        2 => ("⛅", pick("Partly cloudy", "Parcialmente nublado")),
        3 => ("☁️", pick("Overcast", "Nublado")),
        45 | 48 => ("🌫️", pick("Fog", "Neblina")),
        51 | 53 | 55 | 56 | 57 => ("🌦️", pick("Drizzle", "Garoa")),
        61 | 63 | 66 => ("🌧️", pick("Rain", "Chuva")),
        65 | 67 => ("🌧️", pick("Heavy rain", "Chuva forte")),
        71 | 73 | 75 | 77 | 85 | 86 => ("🌨️", pick("Snow", "Neve")),
        80..=82 => ("🌦️", pick("Showers", "Pancadas de chuva")),
        95 => ("⛈️", pick("Thunderstorm", "Tempestade")),
        96 | 99 => ("⛈️", pick("Thunderstorm with hail", "Tempestade com granizo")),
        _ => ("🌡️", pick("Weather", "Tempo")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_keep_open_ones_first() {
        let mut d = WidgetData::default();
        let a = d.add_task("  buy   milk ").unwrap();
        let b = d.add_task("call").unwrap();
        assert!(d.add_task("   ").is_none());
        assert_eq!(d.tasks[0].text, "buy milk");
        d.toggle_task(a);
        assert_eq!(d.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, a]);
        let c = d.add_task("new").unwrap();
        assert_eq!(d.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, c, a]);
        d.toggle_task(a);
        assert_eq!(d.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, c, a]);
        assert!(!d.tasks[2].done);
        d.toggle_task(b);
        d.clear_done();
        assert_eq!(d.tasks.len(), 2);
    }

    #[test]
    fn kanban_moves_between_columns() {
        let mut d = WidgetData::default();
        let a = d.add_card("design", Column::Todo).unwrap();
        d.move_card(a, false);
        assert_eq!(d.cards[0].column, Column::Todo);
        d.move_card(a, true);
        d.move_card(a, true);
        d.move_card(a, true);
        assert_eq!(d.cards[0].column, Column::Done);
        assert_eq!(d.cards_in(Column::Done).count(), 1);
        d.remove_card(a);
        assert!(d.cards.is_empty());
    }

    #[test]
    fn ids_survive_a_reload() {
        let dir = std::env::temp_dir().join(format!("lunar-widgets-{}", std::process::id()));
        let path = dir.join("widgets.toml");
        let mut d = WidgetData::default();
        d.add_task("one");
        d.add_card("two", Column::Doing);
        d.set_note("line 1\nline 2");
        d.save(&path);
        let mut back = WidgetData::load(&path);
        assert_eq!(back.note, "line 1\nline 2");
        assert_eq!(back.cards[0].column, Column::Doing);
        let id = back.add_task("three").unwrap();
        assert!(id > 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pomodoro_cycle() {
        let times = PomodoroTimes { focus_ms: 1000, short_ms: 200, long_ms: 500, long_every: 2 };
        let mut p = Pomodoro::new(times);
        assert!(p.untouched());
        p.start(0);
        assert_eq!(p.remaining(400), 600);
        p.pause(400);
        assert_eq!(p.remaining(10_000), 600);
        p.start(10_000);
        assert_eq!(p.tick(10_500, false), None);
        assert_eq!(p.tick(10_600, false), Some(Phase::Focus));
        assert_eq!(p.phase, Phase::ShortBreak);
        assert!(!p.running());
        p.start(20_000);
        assert_eq!(p.tick(20_200, true), Some(Phase::ShortBreak));
        assert!(p.running());
        assert_eq!(p.tick(21_200, false), Some(Phase::Focus));
        // Second focus session in the cycle: long break.
        assert_eq!(p.phase, Phase::LongBreak);
        p.skip();
        assert_eq!(p.phase, Phase::Focus);
        assert_eq!(p.done_in_cycle, 0);
    }

    #[test]
    fn pomodoro_counts_per_day() {
        let mut d = WidgetData::default();
        d.count_pomodoro("2026-12-04");
        d.count_pomodoro("2026-12-04");
        assert_eq!(d.pomodoros_on("2026-12-04"), 2);
        assert_eq!(d.pomodoros_on("2026-12-05"), 0);
        d.count_pomodoro("2026-12-05");
        assert_eq!(d.pomodoros_on("2026-12-05"), 1);
    }

    #[test]
    fn clock_rounds_up() {
        assert_eq!(clock(25 * 60_000), "25:00");
        assert_eq!(clock(59_001), "01:00");
        assert_eq!(clock(1), "00:01");
        assert_eq!(clock(0), "00:00");
    }

    #[test]
    fn weather_parsing() {
        let json = r#"{"current":{"temperature_2m":23.4,"apparent_temperature":24.0,"relative_humidity_2m":61,
            "is_day":0,"weather_code":2,"wind_speed_10m":9.5},
            "daily":{"temperature_2m_max":[27.1],"temperature_2m_min":[18.2]}}"#;
        let w = parse_forecast(json).unwrap();
        assert_eq!(w.code, 2);
        assert!(!w.is_day);
        assert!((w.high - 27.1).abs() < 0.01);
        assert!(parse_forecast("{}").is_none());
        assert!(w.hours.is_empty());
        let with_hours = r#"{"current":{"temperature_2m":20,"weather_code":0},
            "hourly":{"time":["2026-12-09T13:00","2026-12-09T14:00"],"temperature_2m":[21.4,22.0],
            "weather_code":[1,61],"is_day":[1,0]}}"#;
        let h = parse_forecast(with_hours).unwrap().hours;
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].hour, h[1].code, h[1].is_day), (13, 61, false));
        assert!((h[0].temperature - 21.4).abs() < 0.01);
        let geo = r#"{"results":[{"name":"São Paulo","admin1":"São Paulo","country":"Brasil",
            "latitude":-23.55,"longitude":-46.63}]}"#;
        let p = parse_geocode(geo).unwrap();
        assert_eq!(p.name, "São Paulo, Brasil");
        assert!(parse_geocode(r#"{"generationtime_ms":0.5}"#).is_none());
    }

    #[test]
    fn world_clocks_follow_their_offset() {
        let place = Place { name: "Lisboa".into(), latitude: 38.7, longitude: -9.1 };
        let c = WorldClock { place, utc_offset_seconds: 0, checked: String::new() };
        assert_eq!(c.time(23 * 60 + 30), (23, 30));
        let tokyo = WorldClock { utc_offset_seconds: 9 * 3600, ..c.clone() };
        assert_eq!(tokyo.time(23 * 60 + 30), (8, 30));
        let behind = WorldClock { utc_offset_seconds: -3 * 3600, ..c.clone() };
        assert_eq!(behind.time(60), (22, 0));
        assert_eq!(c.difference(-3 * 3600), "+3h");
        assert_eq!(behind.difference(-3 * 3600), "");
        let india = WorldClock { utc_offset_seconds: 5 * 3600 + 1800, ..c };
        assert_eq!(india.difference(0), "+5h30");
        assert_eq!(parse_offset(r#"{"utc_offset_seconds":-10800}"#), Some(-10800));
    }

    #[test]
    fn month_grids_start_on_the_right_weekday() {
        assert_eq!(weekday(2026, 12, 9), 3); // a Wednesday
        assert_eq!(weekday(2024, 2, 29), 4);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        let g = month_grid(2026, 12);
        assert_eq!(g[0], [0, 0, 1, 2, 3, 4, 5]);
        assert_eq!(g.last().unwrap()[4], 31);
        assert_eq!(g.len(), 5);
        // February 2015 fills exactly four weeks.
        assert_eq!(month_grid(2015, 2).len(), 4);
        assert_eq!(calendar_names(12, Lang::PtBr).0, "dezembro");
    }

    #[test]
    fn urls_are_encoded() {
        let url = geocode_url("São Paulo", Lang::PtBr);
        assert!(url.contains("name=S%C3%A3o%20Paulo"));
        assert!(url.contains("language=pt"));
        let p = Place { name: "x".into(), latitude: -23.5505, longitude: -46.6333 };
        assert!(forecast_url(&p, false).contains("latitude=-23.5505&longitude=-46.6333"));
        assert!(forecast_url(&p, true).ends_with("temperature_unit=fahrenheit"));
    }

    #[test]
    fn weather_descriptions() {
        assert_eq!(describe(0, true, Lang::PtBr).1, "Céu limpo");
        assert_eq!(describe(95, true, Lang::En).1, "Thunderstorm");
        assert_eq!(describe(1234, true, Lang::En).1, "Weather");
    }
}
