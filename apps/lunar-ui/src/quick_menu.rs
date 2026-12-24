//! Lunar's Win+X menu: Windows' quick links (Disk Management, Device
//! Manager, a terminal...) and the power options, in the middle of the
//! screen. Windows' own belongs to its Start button, hidden with the taskbar.

use crate::menu::{Entry, Side};
use lunar_core::i18n::{tr, Lang, Text};
use shell_win::launch;
use shell_win::power::{self, Action};
use std::rc::Rc;
use ui_kit::Composition;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};

/// What the app itself answers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Search,
    Run,
}

#[derive(Clone, Copy)]
enum Command {
    Open(&'static str),
    /// Windows Terminal or PowerShell; `true` as administrator.
    Terminal(bool),
    Ask(Request),
    Power(Action),
}

/// Explorer's "Show desktop".
const DESKTOP: &str = "shell:::{3080F90D-D7AD-11D9-BD98-0000947B0257}";

/// Windows Terminal where it is installed, PowerShell otherwise.
pub fn terminal() -> (&'static str, String) {
    let alias =
        std::env::var_os("LOCALAPPDATA").map(|d| std::path::Path::new(&d).join(r"Microsoft\WindowsApps\wt.exe"));
    // The alias is a link of its own kind: only its own data can be read.
    match alias.filter(|p| p.symlink_metadata().is_ok()) {
        Some(p) => ("Terminal", p.to_string_lossy().into_owned()),
        None => ("Windows PowerShell", "powershell.exe".to_string()),
    }
}

/// Icon and words of a power action, the same in every menu.
pub fn power_words(action: Action) -> (char, Text) {
    match action {
        Action::Lock => ('\u{E72E}', Text::Lock),
        Action::SignOut => ('\u{F3B1}', Text::SignOut),
        Action::Sleep => ('\u{E708}', Text::Sleep),
        Action::Hibernate => ('\u{E823}', Text::Hibernate),
        Action::Restart => ('\u{E777}', Text::Restart),
        Action::ShutDown => ('\u{E7E8}', Text::ShutDown),
    }
}

/// Shows the menu and does what is chosen; what belongs to the app is
/// returned. The window that was in front gets the focus back first.
pub fn show(comp: &Rc<Composition>, lang: Lang) -> Option<Request> {
    let w = |en: &'static str, pt: &'static str| if lang == Lang::PtBr { pt } else { en };
    let mut commands: Vec<Command> = Vec::new();
    let mut item = |command: Command, glyph: char, label: &str| {
        commands.push(command);
        Entry::item(commands.len() - 1, glyph, label)
    };
    let (shell, shell_path) = terminal();
    let admin = format!("{shell} ({})", w("Admin", "Administrador"));
    let power_page = power::available()
        .into_iter()
        .map(|action| {
            let (glyph, text) = power_words(action);
            item(Command::Power(action), glyph, tr(lang, text))
        })
        .collect();
    let entries = vec![
        item(Command::Open("ms-settings:appsfeatures"), '\u{E71D}', w("Apps and Features", "Aplicativos e Recursos")),
        item(Command::Open("ms-settings:powersleep"), '\u{E945}', w("Power Options", "Opções de Energia")),
        item(Command::Open("eventvwr.msc"), '\u{E7BA}', w("Event Viewer", "Visualizador de Eventos")),
        item(Command::Open("ms-settings:about"), '\u{E946}', w("System", "Sistema")),
        item(Command::Open("devmgmt.msc"), '\u{E772}', w("Device Manager", "Gerenciador de Dispositivos")),
        item(Command::Open("ms-settings:network"), '\u{E774}', w("Network Connections", "Conexões de Rede")),
        item(Command::Open("diskmgmt.msc"), '\u{EDA2}', w("Disk Management", "Gerenciamento de Disco")),
        item(Command::Open("compmgmt.msc"), '\u{E7F4}', w("Computer Management", "Gerenciamento do Computador")),
        item(Command::Terminal(false), '\u{E756}', shell),
        item(Command::Terminal(true), '\u{E7EF}', &admin),
        Entry::Line,
        item(Command::Open("taskmgr.exe"), '\u{E9D9}', w("Task Manager", "Gerenciador de Tarefas")),
        item(Command::Open("ms-settings:"), '\u{E713}', w("Settings", "Configurações")),
        item(Command::Open("explorer.exe"), '\u{E8B7}', w("File Explorer", "Explorador de Arquivos")),
        item(Command::Ask(Request::Search), '\u{E721}', w("Search", "Pesquisar")),
        item(Command::Ask(Request::Run), '\u{E768}', w("Run", "Executar")),
        Entry::Line,
        Entry::Page {
            glyph: Some('\u{E7E8}'),
            label: w("Shut down or sign out", "Desligar ou sair").to_string(),
            entries: power_page,
        },
        item(Command::Open(DESKTOP), '\u{E8FC}', w("Desktop", "Área de Trabalho")),
    ];
    let previous = unsafe { GetForegroundWindow() };
    let work = shell_win::monitors::chosen().work;
    let at = POINT { x: (work.left + work.right) / 2, y: (work.top + work.bottom) / 2 };
    let picked = crate::menu::show(comp, entries, at, Side::Center, work).and_then(|n| commands.get(n).copied());
    if !previous.is_invalid() && unsafe { IsWindowVisible(previous) }.as_bool() {
        shell_win::windows_list::force_foreground(previous);
    }
    match picked? {
        Command::Open(target) => {
            log::info!("quick menu: {target}");
            launch::open(target, None);
        }
        Command::Terminal(admin) => {
            log::info!("quick menu: terminal, administrator: {admin}");
            let home = launch::home();
            launch::run(&shell_path, None, admin, home.as_deref());
        }
        Command::Power(action) => power::run(action),
        Command::Ask(request) => return Some(request),
    }
    None
}
