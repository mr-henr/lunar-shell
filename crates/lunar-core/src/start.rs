//! The Lunar Start menu's model: organizing pinned apps, grouping "All
//! apps" by letter and placing the menu next to the dock. The window itself
//! lives in `lunar-ui`.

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

/// Where a `size` menu goes: next to the dock's plate `dock` on the side
/// facing the screen, centered on `anchor` (the Windows button's center
/// along the dock) when the dock has one, else centered on the work area.
/// Always inside `work`. Returns the top-left corner.
pub fn place(work: Rect, dock: Option<Rect>, anchor: Option<i32>, size: (i32, i32), margin: i32) -> (i32, i32) {
    let (w, h) = size;
    let (wl, wt, wr, wb) = work;
    let clamp = |v: i32, lo: i32, hi: i32| v.min(hi - margin).max(lo + margin).max(lo);
    let center_x = (wl + wr - w) / 2;
    let Some((dl, dt, dr, db)) = dock else {
        return (center_x.max(wl), (wt + wb - h) / 2);
    };
    let wide = dr - dl >= db - dt;
    if wide {
        let x = anchor.map_or(center_x, |a| a - w / 2);
        let x = clamp(x + w, wl + w, wr) - w;
        let bottom_dock = (dt + db) / 2 > (wt + wb) / 2;
        let y = if bottom_dock { dt.min(wb) - margin - h } else { db.max(wt) + margin };
        (x, y.max(wt).min(wb - h).max(wt))
    } else {
        let y = anchor.map_or((wt + wb - h) / 2, |a| a - h / 2);
        let y = clamp(y + h, wt + h, wb) - h;
        let left_dock = (dl + dr) / 2 < (wl + wr) / 2;
        let x = if left_dock { dr.max(wl) + margin } else { dl.min(wr) - margin - w };
        (x.max(wl).min(wr - w).max(wl), y)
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
        // No button: the middle of the screen.
        assert_eq!(place(work, dock, None, (640, 700), 12), (640, 308));
        // Near the right edge.
        assert_eq!(place(work, dock, Some(1910), (640, 700), 12), (1268, 308));
    }

    #[test]
    fn menu_sits_beside_side_docks_and_under_top_ones() {
        let work = (0, 0, 1920, 1080);
        assert_eq!(place(work, Some((0, 200, 70, 880)), Some(240), (640, 700), 12), (82, 12));
        assert_eq!(place(work, Some((1850, 200, 1920, 880)), Some(540), (640, 700), 12), (1198, 190));
        assert_eq!(place(work, Some((400, 0, 1520, 70)), Some(420), (640, 700), 12), (100, 82));
        assert_eq!(place(work, None, None, (640, 700), 12), (640, 190));
    }
}
