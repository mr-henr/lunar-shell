//! Pairing a Bluetooth device without leaving Lunar: a live list of the
//! devices ready to pair, then the code to check or type, and the result,
//! all in Lunar's menu. It opens from the control center's Bluetooth list
//! and from Windows' own "new device found" notifications on the island.

use crate::menu::{glyph, show_live, Entry, Side, Update};
use lunar_core::bluetooth::named_in;
use lunar_core::i18n::Lang;
use shell_win::pairing::{Failure, Nearby, Pairing, Search, Step};
use std::rc::Rc;
use std::time::{Duration, Instant};
use ui_kit::Composition;
use windows::Win32::Foundation::{HWND, POINT, RECT};

const GLYPH_BLUETOOTH: char = '\u{E702}';
const GLYPH_YES: char = '\u{E73E}';
const GLYPH_NO: char = '\u{E711}';
const CMD_SETTINGS: usize = 1;
const CMD_AGAIN: usize = 2;
const CMD_YES: usize = 3;
const CMD_NO: usize = 4;
const CMD_CLOSE: usize = 5;
const CMD_DEVICE: usize = 100;
const MAX_DEVICES: usize = 12;
/// How long the device a notification named must stay the only one of that
/// name before it is paired without a click.
const SETTLE: Duration = Duration::from_millis(1500);
/// The result shows this long, then the menu closes.
const RESULT_SHOWS: Duration = Duration::from_millis(2500);

/// Where the menus open.
#[derive(Clone, Copy)]
pub struct Place {
    pub at: POINT,
    pub side: Side,
    pub work: RECT,
}

/// How the menus ended.
pub enum Outcome {
    /// Dismissed, or nothing was paired.
    Closed,
    Paired,
    /// Dismissed while Windows still works on it.
    Background(Pairing),
    /// The person asked for Windows' Bluetooth settings.
    Settings,
}

pub fn words(lang: Lang, en: &'static str, pt: &'static str) -> &'static str {
    if lang == Lang::PtBr {
        pt
    } else {
        en
    }
}

/// Looks for devices and pairs the one picked. With the text of a
/// notification in `notice`, the device it names is picked by itself.
/// Pairing steps are also posted to `hwnd` as `msg`.
pub fn search(
    comp: &Rc<Composition>,
    lang: Lang,
    place: Place,
    mut notice: Option<String>,
    hwnd: HWND,
    msg: u32,
) -> Outcome {
    loop {
        let search = Search::start();
        let opened = Instant::now();
        let mut shown: Vec<Nearby> = Vec::new();
        let mut was_done = false;
        let mut named: Option<(Instant, String)> = None;
        let mut feed = || {
            if crate::smoke::running() && opened.elapsed() > RESULT_SHOWS {
                return Update::Choose(CMD_CLOSE);
            }
            let (now, done) = (search.nearby(), search.done());
            let changed = now != shown || done != was_done;
            (shown, was_done) = (now, done);
            if let Some(text) = &notice {
                let names: Vec<String> = shown.iter().map(|d| d.name.clone()).collect();
                match named_in(text, &names).filter(|&i| i < MAX_DEVICES) {
                    Some(i) => match &named {
                        Some((since, id)) if *id == shown[i].id => {
                            if since.elapsed() >= SETTLE {
                                return Update::Choose(CMD_DEVICE + i);
                            }
                        }
                        _ => named = Some((Instant::now(), shown[i].id.clone())),
                    },
                    None => named = None,
                }
            }
            if changed {
                Update::Entries(list(lang, &shown, done))
            } else {
                Update::Keep
            }
        };
        let choice = show_live(comp, list(lang, &[], false), place.at, place.side, place.work, &mut feed);
        match choice {
            Some(CMD_AGAIN) => continue,
            Some(CMD_SETTINGS) => return Outcome::Settings,
            Some(n) if n >= CMD_DEVICE => {
                let picked = shown.get(n - CMD_DEVICE).and_then(|d| search.pair(&d.id, hwnd, msg));
                // Gone between the last look and the click: look again.
                let Some(pairing) = picked else { continue };
                match follow(comp, lang, place, pairing) {
                    Some(outcome) => return outcome,
                    None => notice = None,
                }
            }
            _ => return Outcome::Closed,
        }
    }
}

/// Shows a pairing until it ends or is dismissed. `None` to search again.
pub fn follow(comp: &Rc<Composition>, lang: Lang, place: Place, pairing: Pairing) -> Option<Outcome> {
    loop {
        let mut shown = pairing.step();
        let mut since = Instant::now();
        let first = progress(lang, &pairing.name, &shown);
        let mut feed = || {
            let now = pairing.step();
            if now != shown {
                (shown, since) = (now, Instant::now());
                return Update::Entries(progress(lang, &pairing.name, &shown));
            }
            if shown == Step::Done && since.elapsed() >= RESULT_SHOWS {
                return Update::Choose(CMD_CLOSE);
            }
            Update::Keep
        };
        let choice = show_live(comp, first, place.at, place.side, place.work, &mut feed);
        match (choice, pairing.step()) {
            (Some(CMD_YES), _) => pairing.answer(true),
            (Some(CMD_NO), _) => {
                pairing.answer(false);
                return Some(Outcome::Closed);
            }
            (Some(CMD_SETTINGS), _) => return Some(Outcome::Settings),
            (Some(CMD_AGAIN), _) => return None,
            (_, Step::Done) => return Some(Outcome::Paired),
            // Dismissed with the code on screen: not confirmed, so refused.
            (_, Step::Confirm(_)) if matches!(shown, Step::Confirm(_)) => {
                pairing.answer(false);
                return Some(Outcome::Closed);
            }
            // The code came as the menu closed: show it.
            (_, Step::Confirm(_) | Step::Show(_)) if shown == Step::Working => {}
            (_, Step::Failed(_)) => return Some(Outcome::Closed),
            (_, _) => return Some(Outcome::Background(pairing)),
        }
    }
}

fn header(title: &str, note: &str) -> Entry {
    Entry::Header { icon: None, title: title.to_string(), note: Some(note.to_string()) }
}

fn list(lang: Lang, devices: &[Nearby], done: bool) -> Vec<Entry> {
    let w = |en, pt| words(lang, en, pt);
    let mut entries = vec![header(
        w("Pair a device", "Emparelhar um dispositivo"),
        w("Turn on its pairing mode", "Ative o modo de emparelhamento nele"),
    )];
    for (i, d) in devices.iter().take(MAX_DEVICES).enumerate() {
        entries.push(Entry::item(CMD_DEVICE + i, GLYPH_BLUETOOTH, &d.name));
    }
    if !done {
        let label = w("Looking for devices…", "Procurando dispositivos…");
        entries.push(Entry::item(0, glyph::REFRESH, label).disabled(true));
    } else {
        if devices.is_empty() {
            let label = w("No device found", "Nenhum dispositivo encontrado");
            entries.push(Entry::item(0, GLYPH_BLUETOOTH, label).disabled(true));
        }
        entries.push(Entry::item(CMD_AGAIN, glyph::REFRESH, w("Search again", "Procurar de novo")));
    }
    entries.push(Entry::Line);
    entries.push(settings(lang));
    entries
}

fn settings(lang: Lang) -> Entry {
    let label = words(lang, "Windows' Bluetooth settings", "Configurações de Bluetooth");
    Entry::item(CMD_SETTINGS, glyph::SETTINGS, label)
}

fn progress(lang: Lang, name: &str, step: &Step) -> Vec<Entry> {
    let w = |en, pt| words(lang, en, pt);
    match step {
        Step::Working => vec![header(name, w("Pairing…", "Emparelhando…"))],
        Step::Done => vec![header(name, w("Paired", "Emparelhado"))],
        Step::Confirm(pin) => vec![
            header(pin, &format!("{} {name}?", w("Is this the code on", "É este o código em"))),
            Entry::Line,
            Entry::item(CMD_YES, GLYPH_YES, w("Yes, pair", "Sim, emparelhar")),
            Entry::item(CMD_NO, GLYPH_NO, w("No, cancel", "Não, cancelar")),
        ],
        Step::Show(pin) => {
            vec![header(pin, &format!("{} {name}", w("Type it, then Enter, on", "Digite e tecle Enter em")))]
        }
        Step::Failed(why) => vec![
            header(name, failure(lang, *why)),
            Entry::Line,
            Entry::item(CMD_AGAIN, glyph::REFRESH, w("Search again", "Procurar de novo")),
            settings(lang),
        ],
    }
}

fn failure(lang: Lang, why: Failure) -> &'static str {
    match why {
        Failure::NotReady => words(lang, "It is not in pairing mode", "Não está em modo de emparelhamento"),
        Failure::Refused => words(lang, "The code was not confirmed", "O código não foi confirmado"),
        Failure::NeedsWindows => words(lang, "Asks for a code: use Windows", "Pede um código: use o Windows"),
        Failure::Other => words(lang, "Could not pair", "Não foi possível emparelhar"),
    }
}

/// Title and text of the notice for a pairing that ended out of sight.
pub fn ended(lang: Lang, name: &str, step: &Step) -> Option<(String, String)> {
    let text = match step {
        Step::Done => words(lang, "Bluetooth device paired", "Dispositivo Bluetooth emparelhado"),
        Step::Failed(why) => failure(lang, *why),
        _ => return None,
    };
    Some((name.to_string(), text.to_string()))
}
