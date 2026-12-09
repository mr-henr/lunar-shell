//! The Lunar Start menu's model: organizing collections of apps, grouping
//! "All apps" by letter, the moon of the day and placing the menu next to
//! the dock. The window itself lives in `lunar-ui`.

use crate::config::{StartCollection, COLLECTION_COLORS};

/// What the pinned app menu can do with one pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinMove {
    /// Move to the first place.
    First,
    Left,
    Right,
    /// Take it out of the menu.
    Unpin,
}

/// Applies `edit` to the pin at `index`. Returns false if nothing changed.
pub fn move_pin(pins: &mut Vec<String>, index: usize, edit: PinMove) -> bool {
    if index >= pins.len() {
        return false;
    }
    match edit {
        PinMove::First if index > 0 => {
            let pin = pins.remove(index);
            pins.insert(0, pin);
        }
        PinMove::Left if index > 0 => pins.swap(index, index - 1),
        PinMove::Right if index + 1 < pins.len() => pins.swap(index, index + 1),
        PinMove::Unpin => {
            pins.remove(index);
        }
        _ => return false,
    }
    true
}

/// Adds `target` at the end, unless it is already pinned (letter case is
/// ignored, as Windows does for paths and app ids). Returns true if added.
pub fn pin(pins: &mut Vec<String>, target: &str) -> bool {
    if is_pinned(pins, target) {
        return false;
    }
    pins.push(target.to_string());
    true
}

pub fn is_pinned(pins: &[String], target: &str) -> bool {
    pins.iter().any(|p| p.eq_ignore_ascii_case(target))
}

/// Applies `edit` to app `index` of collection `c`.
pub fn move_app(cols: &mut [StartCollection], c: usize, index: usize, edit: PinMove) -> bool {
    cols.get_mut(c).is_some_and(|col| move_pin(&mut col.apps, index, edit))
}

/// Puts `target` into collection `to` before its app `before` (the end
/// when `None`), as a drag and drop does. With `from` (collection, index)
/// the app moves from there; without it (dragged from "All apps") it is
/// added, or moved if `to` already has it. Returns whether anything changed.
pub fn place_at(
    cols: &mut [StartCollection],
    from: Option<(usize, usize)>,
    target: &str,
    to: usize,
    before: Option<usize>,
) -> bool {
    if to >= cols.len() {
        return false;
    }
    let mut before = before.map(|b| b.min(cols[to].apps.len()));
    // Where the app is now in `to`, if it is there.
    let existing = match from {
        Some((c, i)) if c == to => Some(i),
        Some(_) => None,
        None => cols[to].apps.iter().position(|a| a.eq_ignore_ascii_case(target)),
    };
    if let Some((c, i)) = from.filter(|(c, _)| *c != to) {
        if cols.get(c).is_none_or(|col| i >= col.apps.len()) {
            return false;
        }
        cols[c].apps.remove(i);
        if is_pinned(&cols[to].apps, target) {
            // Already there: only the move out happened.
            return true;
        }
    }
    let app = match existing {
        Some(i) => {
            if i >= cols[to].apps.len() || before == Some(i) || before == Some(i + 1) {
                return false;
            }
            let app = cols[to].apps.remove(i);
            if let Some(b) = before.as_mut() {
                if *b > i {
                    *b -= 1;
                }
            }
            app
        }
        None => target.to_string(),
    };
    let at = before.unwrap_or(cols[to].apps.len()).min(cols[to].apps.len());
    cols[to].apps.insert(at, app);
    true
}

/// Moves app `index` of collection `from` to the end of collection `to`.
pub fn move_to(cols: &mut [StartCollection], from: usize, index: usize, to: usize) -> bool {
    if from == to || to >= cols.len() || cols.get(from).is_none_or(|c| index >= c.apps.len()) {
        return false;
    }
    let app = cols[from].apps.remove(index);
    pin(&mut cols[to].apps, &app);
    true
}

/// Adds `target` to the end of collection `c`, unless it is there.
pub fn add_to(cols: &mut [StartCollection], c: usize, target: &str) -> bool {
    cols.get_mut(c).is_some_and(|col| pin(&mut col.apps, target))
}

/// Adds an empty collection named `name`, with the next color; returns
/// its index.
pub fn new_collection(cols: &mut Vec<StartCollection>, name: &str) -> usize {
    let color = COLLECTION_COLORS[cols.len() % COLLECTION_COLORS.len()];
    cols.push(StartCollection::new(name, color, &[]));
    cols.len() - 1
}

/// Moves collection `c` one place earlier (`-1`) or later (`1`).
pub fn move_collection(cols: &mut [StartCollection], c: usize, delta: isize) -> bool {
    let Some(to) = c.checked_add_signed(delta).filter(|&t| t < cols.len()) else { return false };
    if c >= cols.len() || to == c {
        return false;
    }
    cols.swap(c, to);
    true
}

/// Length of the moon's cycle, in seconds.
const SYNODIC: f64 = 29.530_588_853 * 86_400.0;
/// A new moon: 2000-01-06 18:14 UTC.
const NEW_MOON: f64 = 947_182_440.0;

/// The moon's phase at `unix` seconds: 0 is new, 0.25 first quarter, 0.5
/// full, 0.75 last quarter.
pub fn moon_phase(unix: i64) -> f64 {
    ((unix as f64 - NEW_MOON) / SYNODIC).rem_euclid(1.0)
}

/// A `size` square picture of the moon at `phase`, lit side `lit`, dark
/// side `dark` (RGB), as premultiplied BGRA. Seen as from the northern
/// hemisphere: it waxes from the right.
pub fn moon_pixels(size: u32, phase: f64, lit: (u8, u8, u8), dark: (u8, u8, u8)) -> Vec<u8> {
    let n = size as usize;
    let mut px = vec![0u8; n * n * 4];
    let r = size as f64 / 2.0;
    let k = (2.0 * std::f64::consts::PI * phase).cos();
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = ((x as f64 + 0.5 - r) / r, (y as f64 + 0.5 - r) / r);
            let d = (fx * fx + fy * fy).sqrt();
            // Soft one-pixel rim.
            let cover = ((1.0 - d) * r + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let half = (1.0 - fy * fy).max(0.0).sqrt();
            // Signed distance (in pixels) into the lit part.
            let edge = if phase < 0.5 { fx - k * half } else { -k * half - fx };
            // A faint earthshine rim keeps a new moon readable as a moon.
            let rim = ((d - 1.0) * r / 3.0 + 1.0).clamp(0.0, 1.0) * 0.7;
            let light = (edge * r + 0.5).clamp(0.0, 1.0).max(rim);
            let mix = |l: u8, dk: u8| f64::from(l) * light + f64::from(dk) * (1.0 - light);
            let i = (y * n + x) * 4;
            px[i] = (mix(lit.2, dark.2) * cover).round() as u8;
            px[i + 1] = (mix(lit.1, dark.1) * cover).round() as u8;
            px[i + 2] = (mix(lit.0, dark.0) * cover).round() as u8;
            px[i + 3] = (255.0 * cover).round() as u8;
        }
    }
    px
}

/// Morning (5 to 11 h), afternoon (12 to 17 h) or evening.
pub fn greeting(hour: u32) -> crate::i18n::Text {
    use crate::i18n::Text;
    match hour {
        5..=11 => Text::GoodMorning,
        12..=17 => Text::GoodAfternoon,
        _ => Text::GoodEvening,
    }
}

/// The heading an app is listed under in "All apps": its first letter
/// without accents, `#` for digits and symbols.
pub fn letter_of(name: &str) -> char {
    let Some(first) = name.chars().find(|c| !c.is_whitespace()) else { return '#' };
    let base = match first.to_lowercase().next().unwrap_or(first) {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    if base.is_alphabetic() {
        base.to_uppercase().next().unwrap_or(base)
    } else {
        '#'
    }
}

/// Sort key for app names: by heading, then by name ignoring case.
fn sort_key(name: &str) -> (u8, char, String) {
    let letter = letter_of(name);
    (u8::from(letter != '#'), letter, crate::launcher::fold(name))
}

/// One line of the "All apps" list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListLine {
    Header(char),
    /// Index into the names given to [`group_by_letter`].
    App(usize),
}

/// The "All apps" list: names sorted with `#` first, then A to Z, each
/// group under its letter.
pub fn group_by_letter(names: &[&str]) -> Vec<ListLine> {
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by_cached_key(|&i| sort_key(names[i]));
    let mut out = Vec::with_capacity(names.len() + 27);
    let mut current = None;
    for i in order {
        let letter = letter_of(names[i]);
        if current != Some(letter) {
            current = Some(letter);
            out.push(ListLine::Header(letter));
        }
        out.push(ListLine::App(i));
    }
    out
}

/// A rectangle in screen pixels: left, top, right, bottom.
pub type Rect = (i32, i32, i32, i32);

/// Where a `size` menu goes, always inside `work`; returns its top-left
/// corner.
///
/// - Dock at the bottom or top: next to its plate, centered on `anchor`
///   (the Windows button's center along the dock) when the dock has one,
///   else on the dock's middle.
/// - Dock at a side: in the middle of the screen (it slides in from the
///   dock, see [`slide_from`]).
/// - No dock: in the middle of the screen.
pub fn place(work: Rect, dock: Option<Rect>, anchor: Option<i32>, size: (i32, i32), margin: i32) -> (i32, i32) {
    let (w, h) = size;
    let (wl, wt, wr, wb) = work;
    let middle = (((wl + wr - w) / 2).max(wl), ((wt + wb - h) / 2).max(wt));
    let Some((dl, dt, dr, db)) = dock else { return middle };
    if dr - dl < db - dt {
        return middle;
    }
    let x = anchor.unwrap_or((dl + dr) / 2) - w / 2;
    let x = x.min(wr - margin - w).max(wl + margin).max(wl);
    let bottom_dock = (dt + db) / 2 > (wt + wb) / 2;
    let y = if bottom_dock { dt.min(wb) - margin - h } else { db.max(wt) + margin };
    (x, y.min(wb - h).max(wt))
}

/// The direction the menu slides in from: toward the dock, as a unit step
/// (x, y). `(0, 1)` comes up from a bottom dock; no dock: from below.
pub fn slide_from(work: Rect, dock: Option<Rect>) -> (i32, i32) {
    let Some((dl, dt, dr, db)) = dock else { return (0, 1) };
    let (wl, wt, wr, wb) = work;
    if dr - dl >= db - dt {
        if (dt + db) / 2 > (wt + wb) / 2 {
            (0, 1)
        } else {
            (0, -1)
        }
    } else if (dl + dr) / 2 < (wl + wr) / 2 {
        (-1, 0)
    } else {
        (1, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pins_move_and_leave() {
        let mut p = pins(&["a", "b", "c"]);
        assert!(move_pin(&mut p, 2, PinMove::First));
        assert_eq!(p, pins(&["c", "a", "b"]));
        assert!(move_pin(&mut p, 0, PinMove::Right));
        assert_eq!(p, pins(&["a", "c", "b"]));
        assert!(move_pin(&mut p, 1, PinMove::Left));
        assert_eq!(p, pins(&["c", "a", "b"]));
        assert!(!move_pin(&mut p, 0, PinMove::Left));
        assert!(!move_pin(&mut p, 2, PinMove::Right));
        assert!(!move_pin(&mut p, 0, PinMove::First));
        assert!(!move_pin(&mut p, 9, PinMove::Unpin));
        assert!(move_pin(&mut p, 1, PinMove::Unpin));
        assert_eq!(p, pins(&["c", "b"]));
    }

    #[test]
    fn pinning_twice_keeps_one() {
        let mut p = pins(&[r"shell:AppsFolder\MSEdge"]);
        assert!(!pin(&mut p, r"SHELL:appsfolder\msedge"));
        assert!(pin(&mut p, r"C:\Tools\app.exe"));
        assert_eq!(p.len(), 2);
    }

    fn cols() -> Vec<StartCollection> {
        vec![StartCollection::new("A", "#7AA2FF", &["a", "b"]), StartCollection::new("B", "#F2C14E", &["c"])]
    }

    #[test]
    fn collections_are_arranged() {
        let mut c = cols();
        assert!(move_to(&mut c, 0, 0, 1));
        assert_eq!(c[1].apps, pins(&["c", "a"]));
        assert!(!move_to(&mut c, 0, 0, 0));
        assert!(add_to(&mut c, 0, "x"));
        assert!(!add_to(&mut c, 0, "X"));
        assert!(move_app(&mut c, 1, 1, PinMove::First));
        assert_eq!(c[1].apps, pins(&["a", "c"]));
        let n = new_collection(&mut c, "Novos");
        assert_eq!((n, c[n].color.as_str()), (2, COLLECTION_COLORS[2]));
        assert!(move_collection(&mut c, 2, -1));
        assert_eq!(c[1].name, "Novos");
        assert!(!move_collection(&mut c, 0, -1));
        assert!(!move_collection(&mut c, 2, 1));
    }

    #[test]
    fn moon_phases_follow_the_calendar() {
        // Full moon of 2024-01-25 17:54 UTC, new moon of 2024-02-09 22:59 UTC.
        assert!((moon_phase(1_706_205_240) - 0.5).abs() < 0.03);
        let new = moon_phase(1_707_519_540);
        assert!(new < 0.03 || new > 0.97);
    }

    #[test]
    fn the_moon_is_lit_on_the_right_side_while_waxing() {
        let px = moon_pixels(32, 0.25, (255, 255, 255), (0, 0, 0));
        let at = |x: usize, y: usize| px[(y * 32 + x) * 4 + 2];
        assert!(at(26, 16) > 200);
        assert!(at(5, 16) < 40);
        // Outside the disc: transparent.
        assert_eq!(px[3], 0);
        let full = moon_pixels(32, 0.5, (255, 255, 255), (0, 0, 0));
        assert!(full[(16 * 32 + 5) * 4 + 2] > 200);
    }

    #[test]
    fn greetings_follow_the_hour() {
        use crate::i18n::Text;
        assert_eq!(greeting(8), Text::GoodMorning);
        assert_eq!(greeting(14), Text::GoodAfternoon);
        assert_eq!(greeting(22), Text::GoodEvening);
        assert_eq!(greeting(3), Text::GoodEvening);
    }

    #[test]
    fn letters_fold_accents_and_symbols() {
        assert_eq!(letter_of("Édition"), 'E');
        assert_eq!(letter_of("çalc"), 'C');
        assert_eq!(letter_of("7-Zip"), '#');
        assert_eq!(letter_of("  word"), 'W');
        assert_eq!(letter_of(""), '#');
    }

    #[test]
    fn all_apps_are_grouped_under_letters() {
        let names = ["Word", "7-Zip", "calculadora", "Ácrobat", "Câmera", "Access"];
        let lines = group_by_letter(&names);
        use ListLine::*;
        assert_eq!(
            lines,
            vec![Header('#'), App(1), Header('A'), App(5), App(3), Header('C'), App(2), App(4), Header('W'), App(0)]
        );
    }

    #[test]
    fn menu_sits_above_a_bottom_dock_on_its_button() {
        let work = (0, 0, 1920, 1080);
        let dock = Some((0, 1020, 1920, 1080));
        // Windows 10 layout: the button at the far left.
        assert_eq!(place(work, dock, Some(30), (640, 700), 12), (12, 308));
        // Centered layouts.
        assert_eq!(place(work, dock, Some(960), (640, 700), 12), (640, 308));
        // Near the right edge.
        assert_eq!(place(work, dock, Some(1910), (640, 700), 12), (1268, 308));
        // No button: centered on the dock, wherever it is.
        assert_eq!(place(work, Some((200, 1020, 800, 1080)), None, (400, 700), 12), (300, 308));
    }

    #[test]
    fn side_docks_open_the_menu_in_the_middle() {
        let work = (0, 0, 1920, 1080);
        assert_eq!(place(work, Some((0, 200, 70, 880)), Some(240), (640, 700), 12), (640, 190));
        assert_eq!(place(work, Some((1850, 200, 1920, 880)), None, (640, 700), 12), (640, 190));
        assert_eq!(place(work, Some((400, 0, 1520, 70)), Some(420), (640, 700), 12), (100, 82));
        assert_eq!(place(work, None, None, (640, 700), 12), (640, 190));
    }

    #[test]
    fn the_menu_slides_from_the_dock() {
        let work = (0, 0, 1920, 1080);
        assert_eq!(slide_from(work, Some((0, 1020, 1920, 1080))), (0, 1));
        assert_eq!(slide_from(work, Some((400, 0, 1520, 70))), (0, -1));
        assert_eq!(slide_from(work, Some((0, 200, 70, 880))), (-1, 0));
        assert_eq!(slide_from(work, Some((1850, 200, 1920, 880))), (1, 0));
        assert_eq!(slide_from(work, None), (0, 1));
    }

    #[test]
    fn drag_and_drop_places_apps() {
        let mk = || {
            vec![StartCollection::new("A", "#7AA2FF", &["a", "b", "c"]), StartCollection::new("B", "#F2C14E", &["x"])]
        };
        let names = |c: &StartCollection| c.apps.join("");
        // Within a collection, forward and back.
        let mut cols = mk();
        assert!(place_at(&mut cols, Some((0, 0)), "a", 0, Some(2)));
        assert_eq!(names(&cols[0]), "bac");
        let mut cols = mk();
        assert!(place_at(&mut cols, Some((0, 2)), "c", 0, Some(0)));
        assert_eq!(names(&cols[0]), "cab");
        let mut cols = mk();
        assert!(place_at(&mut cols, Some((0, 0)), "a", 0, None));
        assert_eq!(names(&cols[0]), "bca");
        // Onto itself: nothing.
        let mut cols = mk();
        assert!(!place_at(&mut cols, Some((0, 1)), "b", 0, Some(1)));
        assert!(!place_at(&mut cols, Some((0, 1)), "b", 0, Some(2)));
        // To another collection, at a place.
        let mut cols = mk();
        assert!(place_at(&mut cols, Some((0, 1)), "b", 1, Some(0)));
        assert_eq!((names(&cols[0]).as_str(), names(&cols[1]).as_str()), ("ac", "bx"));
        // From "All apps": added where dropped, or moved if already there.
        let mut cols = mk();
        assert!(place_at(&mut cols, None, "z", 0, Some(1)));
        assert_eq!(names(&cols[0]), "azbc");
        let mut cols = mk();
        assert!(place_at(&mut cols, None, "C", 0, Some(0)));
        assert_eq!(names(&cols[0]), "cab");
        assert!(!place_at(&mut cols, None, "a", 5, None));
    }
}
