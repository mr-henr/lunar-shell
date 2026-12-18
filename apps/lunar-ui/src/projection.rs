//! Lunar's Win+P menu: Windows opens its own from the taskbar, which is
//! hidden while Lunar runs.

use crate::menu::{Entry, Side};
use lunar_core::i18n::Lang;
use shell_win::projection::{self, Mode};
use std::rc::Rc;
use ui_kit::Composition;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};

/// Shows the four display modes in the middle of the screen, with a
/// check on the one in use, and switches to the choice. The window that
/// was in front gets the focus back when the menu closes. True when the
/// mode changed.
pub fn show(comp: &Rc<Composition>, lang: Lang) -> bool {
    let pt = lang == Lang::PtBr;
    let w = |en: &'static str, p: &'static str| if pt { p } else { en };
    let now = projection::current();
    let mut entries = vec![
        Entry::Header {
            icon: None,
            title: w("Project", "Projetar").to_string(),
            note: Some(w("How to use the screens", "Como usar as telas").to_string()),
        },
        Entry::Line,
    ];
    for (n, mode) in Mode::ALL.iter().enumerate() {
        let (glyph, label) = match mode {
            Mode::PcOnly => ('\u{E7F4}', w("PC screen only", "Somente tela do PC")),
            Mode::Duplicate => ('\u{E7F9}', w("Duplicate", "Duplicar")),
            Mode::Extend => ('\u{E7FA}', w("Extend", "Estender")),
            Mode::SecondOnly => ('\u{E7F8}', w("Second screen only", "Somente segunda tela")),
        };
        let glyph = if now == Some(*mode) { '\u{E73E}' } else { glyph };
        entries.push(Entry::item(n, glyph, label));
    }
    let previous = unsafe { GetForegroundWindow() };
    let work = shell_win::monitors::chosen().work;
    let at = POINT { x: (work.left + work.right) / 2, y: (work.top + work.bottom) / 2 };
    let picked = crate::menu::show(comp, entries, at, Side::Center, work).and_then(|n| Mode::ALL.get(n).copied());
    if !previous.is_invalid() && unsafe { IsWindowVisible(previous) }.as_bool() {
        shell_win::windows_list::force_foreground(previous);
    }
    match picked {
        Some(mode) if now != Some(mode) && projection::set(mode) => {
            log::info!("display mode: {mode:?}");
            true
        }
        _ => false,
    }
}
