//! Keyboard shortcuts written in the settings, like `"Alt+Space"` or
//! `"Ctrl+Shift+K"`, turned into what `RegisterHotKey` takes.

/// Modifier flags as `RegisterHotKey` expects them.
pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    /// Windows virtual-key code.
    pub vk: u32,
}

fn key_code(name: &str) -> Option<u32> {
    let upper = name.to_ascii_uppercase();
    let b = upper.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(u32::from(b[0]));
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    Some(match upper.as_str() {
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "`" | "BACKQUOTE" => 0xC0,
        "'" | "QUOTE" => 0xDE,
        ";" => 0xBA,
        "," => 0xBC,
        "." => 0xBE,
        "/" => 0xBF,
        _ => return None,
    })
}

/// Parses `"Mod+Mod+Key"` (case and spaces ignored). Needs at least one
/// modifier, except for F13 to F24, which no app uses alone. Returns None
/// for an empty or unknown text.
pub fn parse(text: &str) -> Option<Hotkey> {
    let parts: Vec<String> = text.split('+').map(|p| p.trim().to_string()).collect();
    let (key, mods) = parts.split_last()?;
    let mut modifiers = 0;
    for m in mods {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "windows" | "super" => MOD_WIN,
            _ => return None,
        };
    }
    let vk = key_code(key)?;
    if modifiers == 0 && !(0x7C..=0x87).contains(&vk) {
        return None;
    }
    Some(Hotkey { modifiers, vk })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_shortcuts() {
        assert_eq!(parse("Alt+Space"), Some(Hotkey { modifiers: MOD_ALT, vk: 0x20 }));
        assert_eq!(parse(" ctrl + shift + k "), Some(Hotkey { modifiers: MOD_CONTROL | MOD_SHIFT, vk: 0x4B }));
        assert_eq!(parse("Win+F2"), Some(Hotkey { modifiers: MOD_WIN, vk: 0x71 }));
        assert_eq!(parse("Ctrl+`"), Some(Hotkey { modifiers: MOD_CONTROL, vk: 0xC0 }));
        assert_eq!(parse("F13"), Some(Hotkey { modifiers: 0, vk: 0x7C }));
    }

    #[test]
    fn rejects_bad_shortcuts() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("K"), None);
        assert_eq!(parse("F5"), None);
        assert_eq!(parse("Hyper+K"), None);
        assert_eq!(parse("Ctrl+"), None);
        assert_eq!(parse("Ctrl+F25"), None);
        assert_eq!(parse("Ctrl+Banana"), None);
    }
}
