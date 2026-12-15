//! Reading a calendar shared as an iCalendar (`.ics`) address, such as the
//! secret address Google Calendar and Outlook give for a calendar. Only
//! what the Agenda widget shows is read: the title, the start and end and
//! whether the event takes the whole day. Repeating events (`RRULE` with
//! `FREQ` daily, weekly, monthly or yearly, `INTERVAL`, `COUNT`, `UNTIL`
//! and weekly `BYDAY`) are expanded inside the window asked for.
//!
//! Times are kept as minutes since 1970-01-01 in local time, like the
//! reminders. UTC times (`...Z`) are moved by the local offset; times with
//! a `TZID` and floating times are read as local.

use crate::reminders::days_from_civil;

/// One occurrence of an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    /// Local minutes since 1970-01-01.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

/// Most occurrences returned.
pub const MAX_EVENTS: usize = 60;

/// Turns `webcal://` into `https://`; `None` for anything that is not an
/// https or webcal address.
pub fn normalize_url(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(rest) = url.strip_prefix("webcal://") {
        return Some(format!("https://{rest}"));
    }
    (url.starts_with("https://") && url.len() > 12).then(|| url.to_string())
}

#[derive(Default, Clone)]
struct Raw {
    uid: String,
    title: String,
    start: Option<(i64, bool)>,
    end: Option<(i64, bool)>,
    rrule: Option<String>,
    exdates: Vec<i64>,
    recurrence_id: Option<i64>,
    cancelled: bool,
}

/// Reads a time value: `20261224`, `20261224T150000` or `...Z`. Returns
/// local minutes and whether it is a whole day.
fn time(params: &str, value: &str, offset_min: i32) -> Option<(i64, bool)> {
    let v = value.trim();
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let date = v.get(..8).filter(|d| digits(d))?;
    let (y, m, d) = (date[..4].parse::<i32>().ok()?, date[4..6].parse::<u32>().ok()?, date[6..8].parse::<u32>().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let day = days_from_civil(y, m, d);
    let all_day = params.to_ascii_uppercase().contains("VALUE=DATE")
        && !params.to_ascii_uppercase().contains("DATE-TIME")
        || v.len() == 8;
    if all_day {
        return Some((day * 1440, true));
    }
    let t = v.get(9..15).filter(|t| digits(t))?;
    let (h, mi) = (t[..2].parse::<i64>().ok()?, t[2..4].parse::<i64>().ok()?);
    let mut at = day * 1440 + h * 60 + mi;
    if v.ends_with('Z') {
        at += i64::from(offset_min);
    }
    Some((at, false))
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Weekday of a day number, 0 = Monday.
fn weekday(day: i64) -> i64 {
    // 1970-01-01 was a Thursday.
    (day + 3).rem_euclid(7)
}

fn add_months(day: i64, months: i64) -> Option<i64> {
    let (y, m, d) = crate::reminders::civil_from_days(day);
    let total = i64::from(y) * 12 + i64::from(m) - 1 + months;
    let (ny, nm) = (total.div_euclid(12) as i32, (total.rem_euclid(12) + 1) as u32);
    // Months without that day (the 31st) are skipped, as calendars do.
    let back = days_from_civil(ny, nm, d);
    (crate::reminders::civil_from_days(back) == (ny, nm, d)).then_some(back)
}

/// Starts of the occurrences of `raw` in `[from, to)`.
fn occurrences(raw: &Raw, rule: &str, from: i64, to: i64, offset_min: i32) -> Vec<i64> {
    let Some((start, _)) = raw.start else { return Vec::new() };
    let mut freq = "";
    let mut interval = 1i64;
    let mut count: Option<usize> = None;
    let mut until: Option<i64> = None;
    let mut by_day: Vec<i64> = Vec::new();
    for part in rule.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => freq = v,
            "INTERVAL" => interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => count = v.parse().ok(),
            "UNTIL" => until = time("", v, offset_min).map(|(t, all)| if all { t + 1439 } else { t }),
            "BYDAY" => {
                for d in v.split(',') {
                    let code = d.trim_start_matches(|c: char| c == '-' || c == '+' || c.is_ascii_digit());
                    let i =
                        ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| x.eq_ignore_ascii_case(code));
                    if let Some(i) = i {
                        by_day.push(i as i64);
                    }
                }
            }
            _ => {}
        }
    }
    let day0 = start.div_euclid(1440);
    let minute = start.rem_euclid(1440);
    let mut out = Vec::new();
    let mut seen = 0usize;
    let limit_end = until.map_or(to, |u| u.min(to - 1) + 1);
    // Candidate days in order; stop well after the window.
    let mut push = |day: i64, out: &mut Vec<i64>| -> bool {
        let at = day * 1440 + minute;
        if at < start {
            return true;
        }
        if count.is_some_and(|c| seen >= c) || at >= limit_end {
            return false;
        }
        seen += 1;
        if at + 1 > from && !raw.exdates.contains(&at) {
            out.push(at);
        }
        true
    };
    match freq.to_ascii_uppercase().as_str() {
        "DAILY" => {
            let mut day = day0;
            for _ in 0..5000 {
                if !push(day, &mut out) {
                    break;
                }
                day += interval;
            }
        }
        "WEEKLY" => {
            let days = if by_day.is_empty() { vec![weekday(day0)] } else { by_day };
            let week0 = day0 - weekday(day0);
            'weeks: for k in 0..2000 {
                let week = week0 + k * 7 * interval;
                let mut list: Vec<i64> = days.iter().map(|d| week + d).collect();
                list.sort_unstable();
                for day in list {
                    if !push(day, &mut out) {
                        break 'weeks;
                    }
                }
            }
        }
        "MONTHLY" | "YEARLY" => {
            let step = if freq.eq_ignore_ascii_case("MONTHLY") { interval } else { 12 * interval };
            for k in 0..1200 {
                let Some(day) = add_months(day0, k * step) else { continue };
                if !push(day, &mut out) {
                    break;
                }
            }
        }
        _ => {
            let _ = push(day0, &mut out);
        }
    }
    out
}

/// Events of `ics` that overlap `[from, to)` (local minutes), sorted by
/// start. `offset_min` is the local offset from UTC.
pub fn parse(ics: &str, offset_min: i32, from: i64, to: i64) -> Vec<Event> {
    // Unfold: a line starting with a space or tab continues the previous.
    let mut lines: Vec<String> = Vec::new();
    for line in ics.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(line.to_string());
    }
    let mut raws: Vec<Raw> = Vec::new();
    let mut current: Option<Raw> = None;
    let mut depth = 0;
    for line in &lines {
        match line.as_str() {
            "BEGIN:VEVENT" => {
                current = Some(Raw::default());
                depth = 0;
                continue;
            }
            "END:VEVENT" => {
                if let Some(raw) = current.take() {
                    raws.push(raw);
                }
                continue;
            }
            _ => {}
        }
        let Some(raw) = current.as_mut() else { continue };
        // Alarms and other parts inside an event are skipped.
        if line.starts_with("BEGIN:") {
            depth += 1;
            continue;
        }
        if line.starts_with("END:") {
            depth -= 1;
            continue;
        }
        if depth > 0 {
            continue;
        }
        let Some((head, value)) = line.split_once(':') else { continue };
        let (name, params) = head.split_once(';').unwrap_or((head, ""));
        match name.to_ascii_uppercase().as_str() {
            "UID" => raw.uid = value.to_string(),
            "SUMMARY" => raw.title = unescape(value),
            "DTSTART" => raw.start = time(params, value, offset_min),
            "DTEND" => raw.end = time(params, value, offset_min),
            "RRULE" => raw.rrule = Some(value.to_string()),
            "EXDATE" => {
                raw.exdates.extend(value.split(',').filter_map(|v| time(params, v, offset_min)).map(|(t, _)| t));
            }
            "RECURRENCE-ID" => raw.recurrence_id = time(params, value, offset_min).map(|(t, _)| t),
            "STATUS" => raw.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    // A changed or cancelled occurrence replaces the repeating one.
    let moved: Vec<(String, i64)> = raws.iter().filter_map(|r| r.recurrence_id.map(|t| (r.uid.clone(), t))).collect();
    let mut events = Vec::new();
    for raw in &raws {
        let Some((start, all_day)) = raw.start else { continue };
        if raw.cancelled {
            continue;
        }
        let length = match raw.end {
            Some((end, _)) if end > start => end - start,
            _ if all_day => 1440,
            _ => 0,
        };
        let starts = match (&raw.rrule, raw.recurrence_id) {
            (Some(rule), None) => {
                let mut raw = raw.clone();
                raw.exdates.extend(moved.iter().filter(|(uid, _)| *uid == raw.uid).map(|(_, t)| *t));
                // Occurrences that started before `from` but still run.
                occurrences(&raw, rule, from - length, to, offset_min)
            }
            _ => vec![start],
        };
        for at in starts {
            if at < to && at + length.max(1) > from {
                let title = if raw.title.is_empty() { "—".to_string() } else { raw.title.clone() };
                events.push(Event { title, start: at, end: at + length, all_day });
            }
        }
    }
    events.sort_by(|a, b| (a.start, !a.all_day, &a.title).cmp(&(b.start, !b.all_day, &b.title)));
    events.truncate(MAX_EVENTS);
    events
}

/// What the top bar shows beside the clock: the event under way, else the
/// next one starting within `within` minutes. All-day events are left out:
/// they say nothing about the next hours. `now` and the events are in local
/// minutes since 1970-01-01.
pub fn next_up(events: &[Event], now: i64, within: i64) -> Option<&Event> {
    events
        .iter()
        .filter(|e| !e.all_day && e.end > now && e.start <= now + within)
        .min_by_key(|e| (e.start.max(now), e.start))
}

/// "14:30 Title" for an event to come, "Now: Title" (`now_word`) for one
/// under way; the title is cut to `max_chars` with an ellipsis.
pub fn bar_label(e: &Event, now: i64, now_word: &str, max_chars: usize) -> String {
    let title: String = if e.title.chars().count() > max_chars {
        e.title.chars().take(max_chars.saturating_sub(1)).collect::<String>().trim_end().to_string() + "…"
    } else {
        e.title.clone()
    };
    if e.start <= now {
        format!("{now_word}: {title}")
    } else {
        let m = e.start.rem_euclid(1440);
        format!("{:02}:{:02} {title}", m / 60, m % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reminders::minutes;

    fn cal(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n")
    }

    #[test]
    fn reads_single_and_all_day_events() {
        let ics = cal(concat!(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Dentista\\, consulta\r\nDTSTART:20261211T130000Z\r\n",
            "DTEND:20261211T140000Z\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nSUMMARY:x\r\nEND:VALARM\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Natal\r\nDTSTART;VALUE=DATE:20261225\r\nDTEND;VALUE=DATE:20261226\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Long title that\r\n  continues\r\nDTSTART;TZID=America/Sao_Paulo:20261212T090000\r\nEND:VEVENT\r\n",
        ));
        let from = minutes((2026, 12, 10, 0, 0));
        let to = from + 30 * 1440;
        let ev = parse(&ics, -180, from, to);
        assert_eq!(ev.len(), 3);
        assert_eq!(ev[0].title, "Dentista, consulta");
        // 13:00 UTC is 10:00 at UTC-3.
        assert_eq!(ev[0].start, minutes((2026, 12, 11, 10, 0)));
        assert_eq!(ev[0].end - ev[0].start, 60);
        assert_eq!(ev[1].title, "Long title that continues");
        assert_eq!(ev[1].start, minutes((2026, 12, 12, 9, 0)));
        assert!(ev[2].all_day && ev[2].title == "Natal");
    }

    #[test]
    fn expands_weekly_rules_with_exceptions() {
        let ics = cal(concat!(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Aula\r\nDTSTART:20261201T190000\r\nDTEND:20261201T200000\r\n",
            "RRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261231T235959Z\r\nEXDATE:20261215T190000\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:w\r\nRECURRENCE-ID:20261217T190000\r\nSUMMARY:Aula (sala 2)\r\n",
            "DTSTART:20261217T200000\r\nDTEND:20261217T210000\r\nEND:VEVENT\r\n",
        ));
        let from = minutes((2026, 12, 10, 0, 0));
        let to = minutes((2026, 12, 20, 0, 0));
        let ev = parse(&ics, 0, from, to);
        let shown: Vec<(&str, i64)> = ev.iter().map(|e| (e.title.as_str(), e.start)).collect();
        assert_eq!(
            shown,
            vec![("Aula", minutes((2026, 12, 10, 19, 0))), ("Aula (sala 2)", minutes((2026, 12, 17, 20, 0))),]
        );
    }

    #[test]
    fn expands_daily_monthly_and_counts() {
        let ics = cal(concat!(
            "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Remédio\r\nDTSTART:20261208T080000\r\nRRULE:FREQ=DAILY;COUNT=4\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:m\r\nSUMMARY:Aluguel\r\nDTSTART;VALUE=DATE:20260531\r\nRRULE:FREQ=MONTHLY\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:x\r\nSTATUS:CANCELLED\r\nSUMMARY:Off\r\nDTSTART:20261212T080000\r\nEND:VEVENT\r\n",
        ));
        let from = minutes((2026, 12, 10, 0, 0));
        let to = minutes((2027, 2, 1, 0, 0));
        let ev = parse(&ics, 0, from, to);
        let daily = ev.iter().filter(|e| e.title == "Remédio").count();
        // 8, 9, 10, 11 December: two are before the window.
        assert_eq!(daily, 2);
        // The 31st: December and January have one, so two in the window.
        let rent: Vec<i64> = ev.iter().filter(|e| e.title == "Aluguel").map(|e| e.start).collect();
        assert_eq!(rent, vec![minutes((2026, 12, 31, 0, 0)), minutes((2027, 1, 31, 0, 0))]);
        assert!(!ev.iter().any(|e| e.title == "Off"));
    }

    #[test]
    fn only_https_and_webcal_addresses() {
        assert_eq!(normalize_url(" webcal://example.com/a.ics "), Some("https://example.com/a.ics".into()));
        assert_eq!(
            normalize_url("https://calendar.google.com/x/basic.ics").as_deref(),
            Some("https://calendar.google.com/x/basic.ics")
        );
        assert_eq!(normalize_url("http://example.com/a.ics"), None);
        assert_eq!(normalize_url("ligar Ana"), None);
    }

    #[test]
    fn next_up_picks_the_event_under_way_then_the_next() {
        let ev = |title: &str, start: i64, end: i64, all_day: bool| Event { title: title.into(), start, end, all_day };
        let day = 20_000 * 1440;
        let list = vec![
            ev("Feriado", day, day + 1440, true),
            ev("Almoço", day + 12 * 60, day + 13 * 60, false),
            ev("Reunião", day + 15 * 60 + 30, day + 16 * 60, false),
        ];
        // 12:20: lunch is under way.
        let now = day + 12 * 60 + 20;
        assert_eq!(next_up(&list, now, 12 * 60).map(|e| e.title.as_str()), Some("Almoço"));
        assert_eq!(bar_label(next_up(&list, now, 720).unwrap(), now, "Agora", 30), "Agora: Almoço");
        // 13:10: the meeting at 15:30 is next.
        let now = day + 13 * 60 + 10;
        let e = next_up(&list, now, 12 * 60).unwrap();
        assert_eq!(bar_label(e, now, "Agora", 30), "15:30 Reunião");
        // Too far ahead: nothing.
        assert!(next_up(&list, now, 60).is_none());
        // After the last one: nothing (the all-day event is left out).
        assert!(next_up(&list, day + 17 * 60, 720).is_none());
    }

    #[test]
    fn bar_label_cuts_long_titles() {
        let e = Event { title: "Planejamento trimestral com a equipe".into(), start: 600, end: 660, all_day: false };
        assert_eq!(bar_label(&e, 0, "Now", 12), "10:00 Planejament…");
    }
}
