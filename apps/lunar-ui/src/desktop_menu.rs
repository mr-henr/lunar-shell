//! The menu of a right click on the empty desktop, in place of Explorer's:
//! icon size and order, refresh, paste, new items, the display and Lunar's
//! settings. "More options" opens Explorer's own, with what other programs
//! add to it.

use crate::menu::{Entry, Side};
use lunar_core::i18n::Lang;
use shell_win::desktop_view::{self, Arrange, Sort};
use shell_win::{desktop_click, launch};
use std::rc::Rc;
use ui_kit::Composition;
use windows::Win32::Foundation::{HWND, POINT};

const CHECK: char = '\u{E73E}';

#[derive(Clone, Copy)]
enum Command {
    Size(i32),
    Arrange(Arrange, bool),
    Sort(Sort),
    Refresh,
    Paste,
    New { text_file: bool },
    Open(&'static str),
    Terminal,
    LunarSettings,
    More,
}

/// Answers a right click on the desktop at `at`. True when Lunar's settings
/// were asked for.
pub fn show(comp: &Rc<Composition>, owner: HWND, at: POINT, lang: Lang) -> bool {
    if desktop_click::on_icon(at.x, at.y) {
        desktop_click::replay();
        return false;
    }
    // Explorer does not answer: its own menu, when it does.
    let Some(look) = desktop_view::look() else {
        desktop_click::replay();
        return false;
    };
    let w = |en: &'static str, pt: &'static str| if lang == Lang::PtBr { pt } else { en };
    let mut commands: Vec<Command> = Vec::new();
    let mut item = |command: Command, glyph: Option<char>, label: &str| {
        commands.push(command);
        Entry::Item { id: commands.len() - 1, glyph, label: label.to_string(), enabled: true, danger: false }
    };
    let on = |yes: bool| yes.then_some(CHECK);

    let [large, medium, small] = desktop_view::SIZES;
    // Ctrl + wheel makes sizes in between.
    let nearest = desktop_view::SIZES.into_iter().min_by_key(|s| (s - look.icon).abs());
    let view = vec![
        item(Command::Size(large), on(nearest == Some(large)), w("Large icons", "Ícones grandes")),
        item(Command::Size(medium), on(nearest == Some(medium)), w("Medium icons", "Ícones médios")),
        item(Command::Size(small), on(nearest == Some(small)), w("Small icons", "Ícones pequenos")),
        Entry::Line,
        item(
            Command::Arrange(Arrange::Auto, !look.auto),
            on(look.auto),
            w("Auto arrange icons", "Organizar ícones automaticamente"),
        ),
        item(
            Command::Arrange(Arrange::Grid, !look.grid),
            on(look.grid),
            w("Align icons to grid", "Alinhar ícones à grade"),
        ),
        item(
            Command::Arrange(Arrange::Icons, !look.icons),
            on(look.icons),
            w("Show desktop icons", "Mostrar ícones da área de trabalho"),
        ),
    ];
    let order = Sort::ALL
        .into_iter()
        .map(|by| {
            let label = match by {
                Sort::Name => w("Name", "Nome"),
                Sort::Size => w("Size", "Tamanho"),
                Sort::Type => w("Item type", "Tipo de item"),
                Sort::Date => w("Date modified", "Data de modificação"),
            };
            item(Command::Sort(by), on(look.sort == Some(by)), label)
        })
        .collect();
    let new = vec![
        item(Command::New { text_file: false }, Some('\u{E8F4}'), w("Folder", "Pasta")),
        item(Command::New { text_file: true }, Some('\u{E8A5}'), w("Text document", "Documento de texto")),
    ];
    let page = |glyph: char, label: &str, entries: Vec<Entry>| Entry::Page {
        glyph: Some(glyph),
        label: label.to_string(),
        entries,
    };
    let entries = vec![
        page('\u{E8A9}', w("View", "Exibir"), view),
        page('\u{E8CB}', w("Sort by", "Classificar por"), order),
        item(Command::Refresh, Some('\u{E72C}'), w("Refresh", "Atualizar")),
        Entry::Line,
        item(Command::Paste, Some('\u{E77F}'), w("Paste", "Colar")).disabled(!desktop_view::can_paste()),
        page('\u{E710}', w("New", "Novo"), new),
        Entry::Line,
        item(Command::Terminal, Some('\u{E756}'), w("Open in Terminal", "Abrir no Terminal")),
        item(
            Command::Open("ms-settings:display"),
            Some('\u{E7F4}'),
            w("Display settings", "Configurações de exibição"),
        ),
        item(Command::Open("ms-settings:personalization"), Some('\u{E771}'), w("Personalize", "Personalizar")),
        item(Command::LunarSettings, Some('\u{E713}'), w("Lunar settings", "Configurações do Lunar")),
        Entry::Line,
        item(Command::More, Some('\u{E712}'), w("More options (Windows)", "Mais opções (Windows)")),
    ];
    let work = shell_win::monitors::at(at.x, at.y).unwrap_or_else(shell_win::monitors::chosen).work;
    let picked = crate::menu::show(comp, entries, at, Side::Right, work).and_then(|n| commands.get(n).copied());
    match picked {
        None => {}
        Some(Command::Size(size)) => desktop_view::set_icon_size(size),
        Some(Command::Arrange(what, on)) => desktop_view::arrange(what, on),
        Some(Command::Sort(by)) => desktop_view::sort(by),
        Some(Command::Refresh) => desktop_view::refresh(),
        Some(Command::Paste) => desktop_view::paste(owner),
        Some(Command::New { text_file }) => {
            let name = if text_file {
                w("New text document", "Novo documento de texto")
            } else {
                w("New folder", "Nova pasta")
            };
            desktop_view::create(name, text_file);
        }
        Some(Command::Open(target)) => {
            launch::open(target, None);
        }
        Some(Command::Terminal) => {
            let folder = shell_win::desktop::desktop_folder().map(|p| p.to_string_lossy().into_owned());
            launch::run(&crate::quick_menu::terminal().1, None, false, folder.as_deref());
        }
        Some(Command::LunarSettings) => return true,
        Some(Command::More) => desktop_click::replay(),
    }
    false
}
