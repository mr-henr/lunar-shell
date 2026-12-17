//! Reminders and countdowns for the widgets: "15:30 call Ana", "amanhã 9h
//! dentista", "25/12 Natal", "em 20 min tirar o bolo". Times are local
//! wall-clock minutes since 1970-01-01, so no time zone is involved.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    /// Local minutes since 1970-01-01.
    pub at: i64,
    /// A date without a time: a countdown, announced in the morning.
    #[serde(default)]
    pub all_day: bool,
    /// Already announced.
    #[serde(default)]
    pub fired: bool,
}

/// Local date and time: year, month, day, hour, minute.
pub type Now = (i32, u32, u32, u32, u32);

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count from 1970-01-01.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + i64::from(m <= 2)) as i32, m, d)
}

pub fn minutes(now: Now) -> i64 {
    days_from_civil(now.0, now.1, now.2) * 1440 + i64::from(now.3) * 60 + i64::from(now.4)
}

/// Reads "HH:MM", "HHh", "HHhMM" or "HH:MMh".
fn time_of(word: &str) -> Option<(u32, u32)> {
    let w = word.trim_end_matches(['h', 'H']);
    let (h, m) = match w.split_once([':', 'h', 'H']) {
        Some((h, m)) => (h.parse().ok()?, if m.is_empty() { 0 } else { m.parse().ok()? }),
        None if word.len() > w.len() => (w.parse().ok()?, 0),
        None => return None,
    };
    (h < 24 && m < 60).then_some((h, m))
}

/// Reads "dd/mm" or "dd/mm/yyyy".
fn date_of(word: &str) -> Option<(Option<i32>, u32, u32)> {
    let parts: Vec<&str> = word.split('/').collect();
    let (d, m): (u32, u32) = match parts.as_slice() {
        [d, m] | [d, m, _] => (d.parse().ok()?, m.parse().ok()?),
        _ => return None,
    };
    let y = match parts.get(2) {
        Some(y) => {
            let y: i32 = y.parse().ok()?;
            Some(if y < 100 { 2000 + y } else { y })
        }
        None => None,
    };
    ((1..=31).contains(&d) && (1..=12).contains(&m)).then_some((y, m, d))
}

/// Reads a reminder typed in one line. `None` when it names no time or
/// says nothing.
pub fn parse(input: &str, now: Now) -> Option<(String, i64, bool)> {
    const FILLERS: [&str; 8] = ["às", "as", "at", "on", "no", "dia", "de", "the"];
    let words: Vec<&str> = input.split_whitespace().collect();
    let mut used = vec![false; words.len()];
    let mut time: Option<(u32, u32)> = None;
    let mut date: Option<(Option<i32>, u32, u32)> = None;
    let mut tomorrow = false;
    let mut after: Option<i64> = None;
    let mut i = 0;
    while i < words.len() {
        let w = words[i].to_lowercase();
        let next = words.get(i + 1).map(|n| n.to_lowercase());
        let unit = words.get(i + 2).map(|n| n.to_lowercase());
        if (w == "em" || w == "in") && next.as_deref().and_then(|n| n.parse::<i64>().ok()).is_some() {
            let n: i64 = next.as_deref().unwrap_or("0").parse().unwrap_or(0);
            let per = match unit.as_deref() {
                Some(u) if u.starts_with("min") => Some(1),
                Some(u) if u.starts_with('h') || u.starts_with("hora") => Some(60),
                Some(u) if u.starts_with("dia") || u.starts_with("day") => Some(1440),
                _ => None,
            };
            if let Some(per) = per {
                after = Some(n * per);
                used[i] = true;
                used[i + 1] = true;
                used[i + 2] = true;
                i += 3;
                continue;
            }
        }
        if w == "amanhã" || w == "amanha" || w == "tomorrow" {
            tomorrow = true;
            used[i] = true;
        } else if time.is_none() && time_of(&w).is_some() {
            time = time_of(&w);
            used[i] = true;
        } else if date.is_none() && date_of(&w).is_some() {
            date = date_of(&w);
            used[i] = true;
        }
        i += 1;
    }
    // Words around a time or date ("às", "dia") go with it.
    for (k, w) in words.iter().enumerate() {
        let near = (k + 1 < words.len() && used[k + 1]) || (k > 0 && used[k - 1]);
        if !used[k] && near && FILLERS.contains(&w.to_lowercase().as_str()) {
            used[k] = true;
        }
    }
    let text = words.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    let now_min = minutes(now);
    if let Some(after) = after {
        return Some((text, now_min + after, false));
    }
    let today = days_from_civil(now.0, now.1, now.2);
    let (day, all_day) = match date {
        Some((y, m, d)) => {
            let mut day = days_from_civil(y.unwrap_or(now.0), m, d);
            if y.is_none() && day < today {
                day = days_from_civil(now.0 + 1, m, d);
            }
            (day, time.is_none())
        }
        None if tomorrow => (today + 1, false),
        None if time.is_some() => (today, false),
        None => return None,
    };
    let (h, m) = time.unwrap_or((9, 0));
    let mut at = day * 1440 + i64::from(h) * 60 + i64::from(m);
    if date.is_none() && !tomorrow && at <= now_min {
        at += 1440;
    }
    Some((text, at, all_day))
}

/// "15:30", "amanhã 09:00", "25/12" or "25/12 08:00", as shown in the list.
pub fn when_text(at: i64, all_day: bool, now: Now, tomorrow_word: &str) -> String {
    let day = at.div_euclid(1440);
    let (h, m) = ((at.rem_euclid(1440) / 60) as u32, (at.rem_euclid(60)) as u32);
    let today = days_from_civil(now.0, now.1, now.2);
    let (_, mo, d) = civil_from_days(day);
    let date = if day == today {
        String::new()
    } else if day == today + 1 {
        format!("{tomorrow_word} ")
    } else {
        format!("{d:02}/{mo:02} ")
    };
    if all_day {
        date.trim_end().to_string()
    } else {
        format!("{date}{h:02}:{m:02}")
    }
}

/// Whole days from today until a countdown's date.
pub fn days_left(at: i64, now: Now) -> i64 {
    at.div_euclid(1440) - days_from_civil(now.0, now.1, now.2)
}

/// The timed reminder due within `window` minutes of `now` (minutes since
/// 1970), soonest first, for the island: its text and the minutes left.
/// All-day countdowns and reminders already past are left out.
pub fn upcoming(list: &[Reminder], now: i64, window: i64) -> Option<(&str, i64)> {
    list.iter()
        .filter(|r| !r.all_day && r.at >= now && r.at - now <= window)
        .min_by_key(|r| r.at)
        .map(|r| (r.text.as_str(), r.at - now))
}

/// The island's reminder label, such as "Dentista · 5 min" or
/// "Dentista · agora".
pub fn island_label(text: &str, left: i64, now_word: &str, max_chars: usize) -> String {
    let mut name: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        name.push('…');
    }
    if left <= 0 {
        format!("{name} · {now_word}")
    } else {
        format!("{name} · {left} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_island_shows_the_next_timed_reminder() {
        let r = |id, text: &str, at, all_day| Reminder { id, text: text.into(), at, all_day, fired: false };
        let now = at(2026, 12, 10, 14, 0);
        let list = vec![
            r(1, "Later", now + 40, false),
            r(2, "Dentista", now + 5, false),
            r(3, "Trip", now + 3, true),
            r(4, "Past", now - 1, false),
        ];
        assert_eq!(upcoming(&list, now, 15), Some(("Dentista", 5)));
        assert_eq!(upcoming(&list[..1], now, 15), None);
        assert_eq!(island_label("Dentista", 5, "agora", 20), "Dentista · 5 min");
        assert_eq!(island_label("Dentista", 0, "agora", 20), "Dentista · agora");
        assert_eq!(island_label("Consulta longa", 2, "now", 8), "Consulta… · 2 min");
    }

    const NOW: Now = (2026, 12, 10, 14, 0);

    fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> i64 {
        minutes((y, m, d, h, mi))
    }

    #[test]
    fn dates_round_trip() {
        for day in [-1000, 0, 19_000, 20_432, 40_000] {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn times_today_or_tomorrow() {
        assert_eq!(
            parse("15:30 ligar para Ana", NOW),
            Some(("ligar para Ana".into(), at(2026, 12, 10, 15, 30), false))
        );
        assert_eq!(parse("dentista às 9h", NOW), Some(("dentista".into(), at(2026, 12, 11, 9, 0), false)));
        assert_eq!(parse("amanhã 8h30 reunião", NOW), Some(("reunião".into(), at(2026, 12, 11, 8, 30), false)));
        assert_eq!(parse("tomorrow call mom", NOW), Some(("call mom".into(), at(2026, 12, 11, 9, 0), false)));
    }

    #[test]
    fn dates_and_countdowns() {
        assert_eq!(parse("25/12 Natal", NOW), Some(("Natal".into(), at(2026, 12, 25, 9, 0), true)));
        assert_eq!(parse("dia 05/01 viagem", NOW), Some(("viagem".into(), at(2027, 1, 5, 9, 0), true)));
        assert_eq!(parse("20/12/2026 18:00 festa", NOW), Some(("festa".into(), at(2026, 12, 20, 18, 0), false)));
        assert_eq!(days_left(at(2026, 12, 25, 9, 0), NOW), 15);
    }

    #[test]
    fn in_some_minutes() {
        assert_eq!(
            parse("em 20 min tirar o bolo", NOW),
            Some(("tirar o bolo".into(), at(2026, 12, 10, 14, 20), false))
        );
        assert_eq!(parse("stretch in 2 hours", NOW), Some(("stretch".into(), at(2026, 12, 10, 16, 0), false)));
    }

    #[test]
    fn nothing_to_remind() {
        assert_eq!(parse("comprar pão", NOW), None);
        assert_eq!(parse("15:30", NOW), None);
        assert_eq!(parse("", NOW), None);
    }

    #[test]
    fn when_reads_naturally() {
        assert_eq!(when_text(at(2026, 12, 10, 15, 30), false, NOW, "amanhã"), "15:30");
        assert_eq!(when_text(at(2026, 12, 11, 9, 0), false, NOW, "amanhã"), "amanhã 09:00");
        assert_eq!(when_text(at(2026, 12, 25, 9, 0), true, NOW, "amanhã"), "25/12");
    }
}
