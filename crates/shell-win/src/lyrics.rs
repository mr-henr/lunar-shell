//! Fetches synced lyrics from LRCLIB on a background thread, with a disk
//! cache in `%LOCALAPPDATA%\Lunar\lyrics` so a song is asked for once.
//!
//! Results are posted to a window as a `Box<Found>` in the `lparam`.

use lunar_core::lyrics::{from_cache, parse_record, pick_search, pick_synced, to_cache, Lyrics, Query};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A cached "not found", or lyrics without timing, are asked for again after
/// this long: LRCLIB fills in what is missing over time.
const RETRY_TTL: Duration = Duration::from_secs(3 * 24 * 3600);

fn cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Lunar")
        .join("lyrics")
}

fn cache_file(key: u64) -> PathBuf {
    cache_dir().join(format!("{key:016x}.lrc"))
}

/// The disk cache's answer, however old. `Some(None)` is a cached miss.
fn stored(key: u64) -> Option<Option<Lyrics>> {
    from_cache(&std::fs::read_to_string(cache_file(key)).ok()?)
}

/// The disk cache's answer, unless it is time to ask again.
fn cached(key: u64) -> Option<Option<Lyrics>> {
    let path = cache_file(key);
    let hit = stored(key)?;
    if hit.as_ref().is_none_or(|l| !l.synced() && !l.instrumental) {
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        if SystemTime::now().duration_since(age).unwrap_or_default() > RETRY_TTL {
            return None;
        }
    }
    Some(hit)
}

fn store(key: u64, lyrics: Option<&Lyrics>) {
    let _ = std::fs::create_dir_all(cache_dir());
    let _ = std::fs::write(cache_file(key), to_cache(lyrics));
}

enum Answer {
    Found(String),
    NotFound,
    Failed,
}

fn get(url: &str) -> Answer {
    match crate::weather::get_winhttp(url) {
        Ok(body) => Answer::Found(body),
        Err(e) if e.message().contains("HTTP 404") => Answer::NotFound,
        Err(e) if e.message().starts_with("HTTP ") => {
            log::debug!("lyrics: {}", e.message());
            Answer::Failed
        }
        Err(_) => match crate::weather::get_winrt(url) {
            Ok(body) => Answer::Found(body),
            Err(e) => {
                log::debug!("lyrics: {:#010x}", e.code().0);
                Answer::Failed
            }
        },
    }
}

/// Looks LRCLIB up: the exact record first, then a search. When the exact
/// record has no timing, another record of the same song may.
fn lookup(query: &Query) -> Result<Option<Lyrics>, ()> {
    match get(&query.get_url()) {
        Answer::Found(body) => {
            if let Some(l) = parse_record(&body) {
                if l.synced() || l.instrumental {
                    return Ok(Some(l));
                }
                let timed = match get(&query.search_url()) {
                    Answer::Found(body) => pick_synced(&body, query),
                    _ => None,
                };
                return Ok(Some(timed.unwrap_or(l)));
            }
        }
        Answer::NotFound => {}
        Answer::Failed => return Err(()),
    }
    match get(&query.search_url()) {
        Answer::Found(body) => Ok(pick_search(&body, query)),
        Answer::NotFound => Ok(None),
        Answer::Failed => Err(()),
    }
}

/// A finished lookup.
pub struct Found {
    /// The query's key.
    pub key: u64,
    /// The lyrics; None when LRCLIB has nothing or the lookup failed.
    pub lyrics: Option<Lyrics>,
    /// False when offline or LRCLIB failed: worth asking again later.
    pub settled: bool,
}

/// Finds lyrics for `query` and posts them to `hwnd` as `msg`.
pub fn fetch(hwnd: HWND, msg: u32, query: Query) {
    let target = hwnd.0 as isize;
    let spawned = std::thread::Builder::new().name("lunar-lyrics".into()).spawn(move || {
        let key = query.key();
        let (found, settled) = match cached(key) {
            Some(hit) => (hit, true),
            None => match lookup(&query) {
                Ok(found) => {
                    store(key, found.as_ref());
                    (found, true)
                }
                // Offline or LRCLIB busy: not cached, tried again next time.
                Err(()) => (stored(key).flatten(), false),
            },
        };
        log::debug!(
            "lyrics for {:?}: {}",
            query.title,
            match &found {
                Some(l) if l.synced() => "synced",
                Some(l) if l.instrumental => "instrumental",
                Some(_) => "plain",
                None => "none",
            }
        );
        let raw = Box::into_raw(Box::new(Found { key, lyrics: found, settled }));
        let posted = unsafe { PostMessageW(Some(HWND(target as *mut _)), msg, WPARAM(0), LPARAM(raw as isize)) };
        if posted.is_err() {
            // SAFETY: not queued, so still owned here.
            drop(unsafe { Box::from_raw(raw) });
        }
    });
    if let Err(e) = spawned {
        log::warn!("lyrics thread not started: {e}");
    }
}
