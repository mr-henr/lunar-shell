//! Synced lyrics from LRCLIB (<https://lrclib.net>), a free lyrics database
//! that needs no key: request URLs, response parsing, LRC timing and the
//! title clean-up that lets video titles match songs.
//!
//! Network and cache live in `shell-win`; this module is pure and tested.

use crate::launcher::fold as fold_name;
use serde::Deserialize;

/// One timed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Start, in milliseconds from the beginning of the track.
    pub at_ms: u64,
    pub text: String,
}

/// What LRCLIB knows about a track.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lyrics {
    /// Timed lines, sorted; empty when only plain lyrics exist.
    pub lines: Vec<Line>,
    /// Plain lyrics, used when no timing exists.
    pub plain: String,
    pub instrumental: bool,
}

impl Lyrics {
    pub fn synced(&self) -> bool {
        !self.lines.is_empty()
    }
}

/// The track to look up.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Track length in whole seconds, 0 when unknown.
    pub duration_s: u32,
}

impl Query {
    /// Builds a query from what the player reports, cleaning video-style
    /// titles ("Artist - Song (Official Video)") and channel names.
    pub fn from_player(title: &str, artist: &str, album: &str, duration_ms: u64) -> Option<Self> {
        let mut title = clean_title(title);
        let mut artist = clean_artist(artist);
        // "Artist - Song" with the channel as artist (or no artist).
        if let Some((a, t)) = title.split_once(" - ") {
            let (a, t) = (a.trim(), t.trim());
            let channel_is_artist = !artist.is_empty() && fold(a).contains(&fold(&artist));
            if !a.is_empty() && !t.is_empty() && (artist.is_empty() || channel_is_artist || looks_like_channel(&artist))
            {
                artist = a.to_string();
                title = t.to_string();
            }
        }
        if title.is_empty() || artist.is_empty() {
            return None;
        }
        Some(Self {
            title,
            artist,
            album: album.trim().to_string(),
            duration_s: ((duration_ms + 500) / 1000).min(3600) as u32,
        })
    }

    /// A stable key for caches.
    pub fn key(&self) -> u64 {
        // FNV-1a: stable across runs and builds, unlike `DefaultHasher`.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for part in [fold(&self.title), "\u{1}".into(), fold(&self.artist), "\u{1}".into()] {
            for b in part.bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100_0000_01b3);
            }
        }
        // Durations within the ±2 s LRCLIB tolerance share a key.
        h ^ (self.duration_s / 5) as u64
    }

    /// `GET /api/get`: the best record for this exact track.
    pub fn get_url(&self) -> String {
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            encode(&self.title),
            encode(&self.artist)
        );
        if !self.album.is_empty() {
            url.push_str(&format!("&album_name={}", encode(&self.album)));
        }
        if self.duration_s > 0 {
            url.push_str(&format!("&duration={}", self.duration_s));
        }
        url
    }

    /// `GET /api/search`: candidates when the exact lookup finds nothing.
    pub fn search_url(&self) -> String {
        format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&self.title), encode(&self.artist))
    }
}

/// Percent-encodes a query value (RFC 3986 unreserved characters kept).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn fold(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn looks_like_channel(artist: &str) -> bool {
    let a = artist.to_lowercase();
    a.ends_with("vevo") || a.ends_with(" - topic") || a.ends_with("official") || a.ends_with("records")
}

fn clean_artist(artist: &str) -> String {
    let mut a = artist.trim();
    for suffix in [" - Topic", "VEVO", "Vevo", " Official"] {
        if let Some(rest) = a.strip_suffix(suffix) {
            a = rest.trim();
        }
    }
    a.to_string()
}

/// Words that mark a bracketed part of a title as video decoration.
const NOISE: [&str; 14] = [
    "lyrics",
    "videoclipe",
    "official",
    "video",
    "lyric",
    "audio",
    "visualizer",
    "remaster",
    "hd",
    "4k",
    "mv",
    "clipe",
    "letra",
    "live",
];

/// Removes "(Official Video)", "[Lyrics]", "- Remastered 2011" and similar.
pub fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut chars = title.chars().peekable();
    while let Some(c) = chars.next() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            _ => {
                out.push(c);
                continue;
            }
        };
        let mut inner = String::new();
        for d in chars.by_ref() {
            if d == close {
                break;
            }
            inner.push(d);
        }
        let lower = inner.to_lowercase();
        let noisy = NOISE.iter().any(|w| lower.split(|c: char| !c.is_alphanumeric()).any(|word| word == *w));
        if !noisy {
            out.push(c);
            out.push_str(&inner);
            out.push(close);
        }
    }
    let mut t = out.trim().to_string();
    for marker in [" - Remaster", " - remaster", " | "] {
        if let Some(i) = t.find(marker) {
            t.truncate(i);
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses LRC text: `[mm:ss.xx]` stamps (several per line allowed) and an
/// optional `[offset:±ms]` tag. Other tags are ignored. Sorted by time.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut offset: i64 = 0;
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            let tag = &body[..end];
            rest = &body[end + 1..];
            if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
            } else if let Some(ms) = stamp_ms(tag) {
                stamps.push(ms);
            }
        }
        let text = rest.trim();
        for ms in stamps {
            lines.push((ms, text.to_string()));
        }
    }
    // A positive offset shows lyrics earlier.
    let mut out: Vec<Line> =
        lines.into_iter().map(|(ms, text)| Line { at_ms: (ms as i64 - offset).max(0) as u64, text }).collect();
    out.sort_by_key(|l| l.at_ms);
    out
}

fn stamp_ms(tag: &str) -> Option<u64> {
    let (m, s) = tag.split_once(':')?;
    let minutes: u64 = m.trim().parse().ok()?;
    let (secs, frac) = s.split_once(['.', ':']).unwrap_or((s, ""));
    let secs: u64 = secs.trim().parse().ok()?;
    let frac_ms = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac[..3].parse::<u64>().ok()?,
    };
    Some(minutes * 60_000 + secs * 1000 + frac_ms)
}

/// Index of the line sung at `ms`, or None before the first one.
pub fn current(lines: &[Line], ms: u64) -> Option<usize> {
    lines.partition_point(|l| l.at_ms <= ms).checked_sub(1)
}

/// Plain lyrics as verses to read: trimmed, with a single blank line between
/// stanzas and none at either end.
pub fn verses(plain: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in plain.lines().map(str::trim) {
        if !line.is_empty() || out.last().is_some_and(|l| !l.is_empty()) {
            out.push(line.to_string());
        }
    }
    if out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

/// Where a song without timing probably is: the row sung at `pos_ms`, by the
/// share of the text above it. Songs open and close without singing, so a
/// little time is left out at both ends. None when the length is unknown.
pub fn estimate(rows: &[String], pos_ms: u64, duration_ms: u64) -> Option<usize> {
    if rows.is_empty() || duration_ms == 0 {
        return None;
    }
    let edge = (duration_ms as f64 * 0.06).min(15_000.0);
    let sung = (duration_ms as f64 - 2.0 * edge).max(1.0);
    let share = ((pos_ms as f64 - edge) / sung).clamp(0.0, 1.0);
    // Every row takes a moment of its own, however short; so does the pause
    // of a blank one.
    let weight = |row: &String| row.chars().count() as f64 + 10.0;
    let target = share * rows.iter().map(weight).sum::<f64>();
    let mut passed = 0.0;
    for (i, row) in rows.iter().enumerate() {
        passed += weight(row);
        if passed > target {
            return Some(i);
        }
    }
    Some(rows.len() - 1)
}

/// The part of plain lyrics on screen: it moves along with the song's
/// estimated position, and scrolling corrects it from there on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reading {
    /// First row on screen.
    pub first: usize,
    /// How far the reader moved it from the estimate.
    shift: i64,
}

impl Reading {
    fn base(row: Option<usize>, visible: usize) -> i64 {
        row.map_or(0, |r| r as i64 - visible as i64 / 2)
    }

    /// Follows the song to `row`, in a view of `visible` out of `total` rows.
    pub fn follow(&mut self, row: Option<usize>, visible: usize, total: usize) {
        let max = total.saturating_sub(visible) as i64;
        self.first = (Self::base(row, visible) + self.shift).clamp(0, max) as usize;
    }

    /// Forgets the scrolling: the next [`Self::follow`] goes back to the song.
    pub fn recenter(&mut self) {
        self.shift = 0;
    }

    /// Moves the view by `rows` (down when positive); it goes on from there.
    pub fn scroll(&mut self, rows: i64, row: Option<usize>, visible: usize, total: usize) {
        let max = total.saturating_sub(visible) as i64;
        let first = (self.first as i64 + rows).clamp(0, max);
        self.shift = first - Self::base(row, visible);
        self.first = first as usize;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

impl Record {
    fn into_lyrics(self) -> Lyrics {
        Lyrics {
            lines: self.synced_lyrics.as_deref().map(parse_lrc).unwrap_or_default(),
            plain: self.plain_lyrics.unwrap_or_default(),
            instrumental: self.instrumental,
        }
    }
}

/// Parses an `/api/get` response.
pub fn parse_record(json: &str) -> Option<Lyrics> {
    serde_json::from_str::<Record>(json).ok().map(Record::into_lyrics)
}

impl Record {
    /// The record is about the song asked for: LRCLIB's search also returns
    /// other songs that share a few words.
    fn matches(&self, query: &Query) -> bool {
        let title = self.track_name.as_deref().is_none_or(|t| {
            let (a, b) = (fold_name(t), fold_name(&query.title));
            a.is_empty() || b.is_empty() || a.contains(&b) || b.contains(&a)
        });
        let words = |s: &str| -> Vec<String> {
            s.split(|c: char| !c.is_alphanumeric()).map(fold_name).filter(|w| !w.is_empty()).collect()
        };
        let artist = self.artist_name.as_deref().is_none_or(|a| {
            let (a, b) = (words(a), words(&query.artist));
            let joined = (a.concat(), b.concat());
            a.is_empty()
                || b.is_empty()
                || joined.0.contains(&joined.1)
                || joined.1.contains(&joined.0)
                || a.iter().any(|w| w.chars().count() > 2 && b.contains(w))
        });
        title && artist
    }
}

/// A timed record of the same song among `/api/search` results, for when the
/// exact one has no timing. The length must be nearly the same, or the lines
/// would show at the wrong moment.
pub fn pick_synced(json: &str, query: &Query) -> Option<Lyrics> {
    let records: Vec<Record> = serde_json::from_str(json).ok()?;
    let distance = |r: &Record| r.duration.map_or(f64::MAX, |d| (d - f64::from(query.duration_s)).abs());
    records
        .into_iter()
        .filter(|r| query.duration_s > 0 && distance(r) <= 3.0 && r.matches(query))
        .filter(|r| r.synced_lyrics.as_deref().is_some_and(|l| !parse_lrc(l).is_empty()))
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .map(Record::into_lyrics)
}

/// Picks the best `/api/search` result: synced lyrics first, then the
/// closest duration (within 10 s when the duration is known).
pub fn pick_search(json: &str, query: &Query) -> Option<Lyrics> {
    let duration_s = query.duration_s;
    let records: Vec<Record> = serde_json::from_str(json).ok()?;
    let distance = |r: &Record| match (duration_s, r.duration) {
        (0, _) | (_, None) => 0.0,
        (d, Some(rd)) => (rd - d as f64).abs(),
    };
    records
        .into_iter()
        .filter(|r| distance(r) <= 10.0 && r.matches(query))
        .filter(|r| r.instrumental || r.synced_lyrics.is_some() || r.plain_lyrics.is_some())
        .min_by(|a, b| {
            let rank = |r: &Record| (r.synced_lyrics.is_none() as u8, distance(r));
            rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(Record::into_lyrics)
}

/// The cache stores the LRC text itself; this marks "LRCLIB has nothing".
pub const NOT_FOUND: &str = "#lunar:not-found";
/// The cache marks instrumental tracks with this.
pub const INSTRUMENTAL: &str = "#lunar:instrumental";

/// The cache marks lyrics without timing with this. Files marked `#plain`
/// come from versions that did not look for a timed record too, and are
/// asked for again.
const PLAIN: &str = "#lunar:plain";

/// Serializes lyrics for the disk cache.
pub fn to_cache(lyrics: Option<&Lyrics>) -> String {
    match lyrics {
        None => NOT_FOUND.to_string(),
        Some(l) if l.instrumental => INSTRUMENTAL.to_string(),
        Some(l) if l.synced() => l
            .lines
            .iter()
            .map(|line| {
                format!(
                    "[{:02}:{:02}.{:03}]{}\n",
                    line.at_ms / 60_000,
                    line.at_ms / 1000 % 60,
                    line.at_ms % 1000,
                    line.text
                )
            })
            .collect(),
        Some(l) => format!("{PLAIN}\n{}", l.plain),
    }
}

/// Reads the disk cache format back: `Some(None)` is a cached miss.
pub fn from_cache(text: &str) -> Option<Option<Lyrics>> {
    if text.starts_with(NOT_FOUND) {
        return Some(None);
    }
    if text.starts_with(INSTRUMENTAL) {
        return Some(Some(Lyrics { instrumental: true, ..Default::default() }));
    }
    if let Some(plain) = text.strip_prefix(PLAIN).and_then(|t| t.strip_prefix('\n')) {
        return Some(Some(Lyrics { plain: plain.to_string(), ..Default::default() }));
    }
    let lines = parse_lrc(text);
    (!lines.is_empty()).then_some(Some(Lyrics { lines, ..Default::default() }))
}

/// Formats milliseconds as m:ss (or h:mm:ss).
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parsing() {
        let lines = parse_lrc("[ar:Someone]\n[00:12.34]Hello\n[00:05.5][01:00.000]Twice\n[00:20]\nno stamp");
        assert_eq!(
            lines,
            vec![
                Line { at_ms: 5500, text: "Twice".into() },
                Line { at_ms: 12340, text: "Hello".into() },
                Line { at_ms: 20000, text: String::new() },
                Line { at_ms: 60000, text: "Twice".into() },
            ]
        );
        let shifted = parse_lrc("[offset:+500]\n[00:01.00]a");
        assert_eq!(shifted[0].at_ms, 500);
    }

    #[test]
    fn current_line() {
        let lines = parse_lrc("[00:01.00]a\n[00:03.00]b\n[00:05.00]c");
        assert_eq!(current(&lines, 0), None);
        assert_eq!(current(&lines, 1000), Some(0));
        assert_eq!(current(&lines, 4999), Some(1));
        assert_eq!(current(&lines, 99_000), Some(2));
    }

    #[test]
    fn video_titles_become_songs() {
        assert_eq!(clean_title("BLUE (Official Video)"), "BLUE");
        assert_eq!(clean_title("Song [Lyrics] (feat. X)"), "Song (feat. X)");
        assert_eq!(clean_title("Let It Be - Remastered 2009"), "Let It Be");
        let q =
            Query::from_player("Billie Eilish - BLUE (Official Music Video)", "BillieEilishVEVO", "", 343_400).unwrap();
        assert_eq!((q.title.as_str(), q.artist.as_str(), q.duration_s), ("BLUE", "Billie Eilish", 343));
        let plain = Query::from_player("Daylight - Remastered", "David Kushner", "Daylight", 0).unwrap();
        assert_eq!((plain.title.as_str(), plain.artist.as_str()), ("Daylight", "David Kushner"));
        // A dash inside a normal title with a real artist is kept.
        let kept = Query::from_player("Up - Down", "Some Band", "", 0).unwrap();
        assert_eq!(kept.title, "Up - Down");
        assert!(Query::from_player("", "x", "", 0).is_none());
    }

    #[test]
    fn urls_are_encoded() {
        let q = Query {
            title: "BLUE".into(),
            artist: "Billie Eilish".into(),
            album: "HIT ME HARD AND SOFT".into(),
            duration_s: 343,
        };
        assert_eq!(
            q.get_url(),
            "https://lrclib.net/api/get?track_name=BLUE&artist_name=Billie%20Eilish&album_name=HIT%20ME%20HARD%20AND%20SOFT&duration=343"
        );
        assert_eq!(encode("ação&"), "a%C3%A7%C3%A3o%26");
    }

    #[test]
    fn keys_are_stable_and_tolerant() {
        let a = Query { title: "Blue".into(), artist: "Billie Eilish".into(), album: String::new(), duration_s: 343 };
        let b = Query { title: "BLUE".into(), artist: "billie eilish".into(), album: "x".into(), duration_s: 344 };
        assert_eq!(a.key(), b.key());
    }

    #[test]
    fn responses() {
        let rec = r#"{"id":1,"trackName":"BLUE","duration":343.0,"instrumental":false,
            "plainLyrics":"a\nb","syncedLyrics":"[00:01.00]a\n[00:02.00]b"}"#;
        let l = parse_record(rec).unwrap();
        assert!(l.synced());
        assert_eq!(l.lines[1].text, "b");
        let search = r#"[{"duration":200.0,"plainLyrics":"x","syncedLyrics":null},
            {"duration":344.0,"plainLyrics":"y","syncedLyrics":"[00:01.00]y"},
            {"duration":500.0,"syncedLyrics":"[00:01.00]z"}]"#;
        let blue = query("BLUE", "Billie Eilish", 343);
        assert_eq!(pick_search(search, &blue).unwrap().lines[0].text, "y");
        assert!(pick_search("[]", &blue).is_none());
    }

    fn query(title: &str, artist: &str, duration_s: u32) -> Query {
        Query { title: title.into(), artist: artist.into(), album: String::new(), duration_s }
    }

    #[test]
    fn search_results_about_other_songs_are_left_out() {
        let record = |title: &str, artist: &str, duration: f64| {
            format!(
                r#"[{{"trackName":"{title}","artistName":"{artist}","duration":{duration},"plainLyrics":"x","syncedLyrics":"[00:01.00]x"}}]"#
            )
        };
        let q = query("Ação", "Banda Um feat. Outra", 200);
        assert!(pick_search(&record("Acao (Ao Vivo)", "banda um", 205.0), &q).is_some());
        assert!(pick_search(&record("Ação", "Outra & Banda Um", 200.0), &q).is_some());
        assert!(pick_search(&record("Reação em cadeia", "Ninguém", 200.0), &q).is_none());
        assert!(pick_search(&record("Outra coisa", "Banda Um", 200.0), &q).is_none());
        // Names in other scripts still compare.
        assert!(pick_search(&record("アイドル", "YOASOBI", 213.0), &query("アイドル", "YOASOBI", 213)).is_some());
        // Timing is only borrowed from a recording of the same length.
        assert!(pick_synced(&record("Ação", "Banda Um", 202.0), &q).is_some());
        assert!(pick_synced(&record("Ação", "Banda Um", 206.0), &q).is_none());
        assert!(pick_synced(&record("Ação", "Banda Um", 202.0), &query("Ação", "Banda Um", 0)).is_none());
    }

    #[test]
    fn plain_lyrics_become_verses() {
        assert_eq!(verses("\n\n a \nb\n\n\nc\n\n"), ["a", "b", "", "c"]);
        assert!(verses(" \n").is_empty());
    }

    #[test]
    fn the_estimate_goes_through_the_whole_text() {
        let rows: Vec<String> = (0..10).map(|i| format!("row number {i}")).collect();
        let at = |s: u64| estimate(&rows, s * 1000, 200_000).unwrap();
        assert_eq!((at(0), at(100), at(200)), (0, 5, 9));
        assert!((0..200).all(|s| at(s) <= at(s + 1)));
        assert_eq!(estimate(&rows, 5000, 0), None);
        assert_eq!(estimate(&[], 5000, 1000), None);
    }

    #[test]
    fn scrolling_corrects_the_reading() {
        let mut r = Reading::default();
        r.follow(Some(10), 5, 40);
        assert_eq!(r.first, 8);
        r.scroll(3, Some(10), 5, 40);
        assert_eq!(r.first, 11);
        // The song goes on: the correction stays.
        r.follow(Some(12), 5, 40);
        assert_eq!(r.first, 13);
        r.follow(Some(39), 5, 40);
        assert_eq!(r.first, 35);
        r.scroll(-100, Some(39), 5, 40);
        assert_eq!(r.first, 0);
        r.recenter();
        r.follow(Some(12), 5, 40);
        assert_eq!(r.first, 10);
        // Fewer rows than fit, or no position: nothing moves by itself.
        let mut short = Reading::default();
        short.scroll(2, None, 5, 3);
        assert_eq!(short.first, 0);
        short.scroll(2, None, 5, 30);
        short.follow(None, 5, 30);
        assert_eq!(short.first, 2);
    }

    #[test]
    fn cache_round_trip() {
        assert_eq!(from_cache(&to_cache(None)), Some(None));
        let synced = Lyrics { lines: parse_lrc("[00:01.00]a"), ..Default::default() };
        assert_eq!(from_cache(&to_cache(Some(&synced))), Some(Some(synced)));
        let plain = Lyrics { plain: "a\nb".into(), ..Default::default() };
        assert_eq!(from_cache(&to_cache(Some(&plain))), Some(Some(plain)));
        assert_eq!(from_cache("#plain\na"), None);
        let inst = Lyrics { instrumental: true, ..Default::default() };
        assert_eq!(from_cache(&to_cache(Some(&inst))), Some(Some(inst)));
        assert_eq!(clock(48_000), "00:48");
        assert_eq!(clock(3_725_000), "1:02:05");
    }
}
