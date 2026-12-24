//! Launcher search: query parsing, ranking, usage history and the built-in
//! list of Windows settings pages. Platform independent and unit tested; the
//! Windows side only feeds entries in and draws the results.

use crate::i18n::Lang;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

/// What a search result is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Apps,
    Settings,
    Folders,
    Files,
    Calculator,
    /// Clipboard history. Only searched with its prefix, its chip or Win+V.
    Clipboard,
    /// Search the web for the query. Offered as the last row, or alone
    /// with its prefix.
    Web,
    /// Run what is typed (Win+R). Only with its prefix or Win+R.
    Run,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Apps,
        Kind::Settings,
        Kind::Folders,
        Kind::Files,
        Kind::Calculator,
        Kind::Clipboard,
        Kind::Web,
        Kind::Run,
    ];

    /// Kinds searched by default: not the clipboard history, the web or commands.
    pub const SEARCH: [Kind; 5] = [Kind::Apps, Kind::Settings, Kind::Folders, Kind::Files, Kind::Calculator];

    /// Ranking bonus: apps first, then settings, folders, files.
    fn weight(self) -> u32 {
        match self {
            Kind::Calculator => 400,
            Kind::Apps => 120,
            Kind::Settings => 60,
            Kind::Folders => 30,
            Kind::Files | Kind::Clipboard | Kind::Web | Kind::Run => 0,
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Kind::Apps, Lang::En) => "Apps",
            (Kind::Apps, Lang::PtBr) => "Apps",
            (Kind::Settings, Lang::En) => "Settings",
            (Kind::Settings, Lang::PtBr) => "Configurações",
            (Kind::Folders, Lang::En) => "Folders",
            (Kind::Folders, Lang::PtBr) => "Pastas",
            (Kind::Files, Lang::En) => "Files",
            (Kind::Files, Lang::PtBr) => "Arquivos",
            (Kind::Calculator, Lang::En) => "Calculator",
            (Kind::Calculator, Lang::PtBr) => "Calculadora",
            (Kind::Clipboard, Lang::En) => "Clipboard",
            (Kind::Clipboard, Lang::PtBr) => "Área de transferência",
            (Kind::Web, Lang::En) => "Web",
            (Kind::Web, Lang::PtBr) => "Web",
            (Kind::Run, Lang::En) => "Run",
            (Kind::Run, Lang::PtBr) => "Executar",
        }
    }

    /// Short prefix that restricts a query to this kind, e.g. `a: chrome`.
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Apps => "a:",
            Kind::Settings => "s:",
            Kind::Folders => "p:",
            Kind::Files => "f:",
            Kind::Calculator => "=",
            Kind::Clipboard => "v:",
            Kind::Web => "w:",
            Kind::Run => ">",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    /// Text shown and matched.
    pub name: String,
    /// What to open: a path, a URI or `shell:AppsFolder\<AppUserModelID>`.
    pub target: String,
    /// Second line: folder of a file, or a hint.
    pub subtitle: String,
    /// Extra words that match but are not shown (synonyms, other language).
    pub keywords: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// Restricts the search to one kind (from a prefix or a chip).
    pub kind: Option<Kind>,
    pub text: String,
}

/// Splits an optional kind prefix (`a:`, `s:`, `>`, ...) from the text.
pub fn parse_query(raw: &str) -> Query {
    let trimmed = raw.trim_start();
    for kind in Kind::ALL {
        let p = kind.prefix();
        if trimmed.len() >= p.len() && trimmed[..p.len()].eq_ignore_ascii_case(p) {
            return Query { kind: Some(kind), text: trimmed[p.len()..].trim().to_string() };
        }
    }
    Query { kind: None, text: raw.trim().to_string() }
}

/// The address that searches the web for `text`: `{query}` in `template`
/// is replaced by the text, percent-encoded (spaces as `+`).
pub fn web_search_url(template: &str, text: &str) -> String {
    let mut q = String::new();
    for b in text.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => q.push(b as char),
            b' ' => q.push('+'),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    if template.contains("{query}") {
        template.replace("{query}", &q)
    } else {
        format!("{template}{q}")
    }
}

/// Whether `url` may be opened as a web search: http or https only, so a
/// setting cannot turn the row into a launcher for local programs.
pub fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// How often each target was opened. Saved between sessions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub counts: HashMap<String, u32>,
}

impl History {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = toml::to_string(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn record(&mut self, target: &str) {
        *self.counts.entry(target.to_string()).or_default() += 1;
    }

    fn boost(&self, target: &str) -> u32 {
        // Grows fast at first, then flattens: 1 use = 40, 10 = 133, 100 = 266.
        self.counts.get(target).map(|&n| (40.0 * (1.0 + n as f32).log2()) as u32).unwrap_or(0)
    }
}

/// Where an app of the "All apps" folder (`shell:AppsFolder\<id>`) lives
/// on disk. Classic programs have their file as id, sometimes under a
/// known folder given by its GUID (`{1AC14E77-…}\notepad.exe` is
/// System32); Store apps (`Package!App`) have no file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppFile {
    /// A full path.
    Path(String),
    /// A known folder (its GUID as a number) and the rest of the path.
    InKnownFolder(u128, String),
    /// A Store app or anything else without a file.
    None,
}

pub fn app_file(target: &str) -> AppFile {
    let id = match target.get(..17) {
        Some(p) if p.eq_ignore_ascii_case("shell:AppsFolder\\") => &target[17..],
        _ => return AppFile::None,
    };
    if id.contains('!') {
        return AppFile::None;
    }
    let b = id.as_bytes();
    if b.len() > 3 && b[1] == b':' && b[2] == b'\\' {
        return AppFile::Path(id.to_string());
    }
    if let (Some(rest), true) = (id.get(39..), id.starts_with('{') && id.get(37..39) == Some("}\\")) {
        let hex: String = id[1..37].chars().filter(|c| *c != '-').collect();
        if let (32, Ok(guid)) = (hex.len(), u128::from_str_radix(&hex, 16)) {
            if !rest.is_empty() {
                return AppFile::InKnownFolder(guid, rest.to_string());
            }
        }
    }
    AppFile::None
}

/// A command of a result's right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowCommand {
    Open,
    RunAsAdmin,
    OpenLocation,
    PinToDock,
    CopyPath,
    Uninstall,
}

/// The commands that fit a result of `kind` opening `target`, in menu
/// order. Only programs and scripts run as administrator; only files on
/// disk have a location and a path to copy; apps can be uninstalled, except
/// the tools that are part of Windows.
pub fn row_commands(kind: Kind, target: &str) -> Vec<RowCommand> {
    use RowCommand::*;
    let lower = target.to_ascii_lowercase();
    let on_disk = lower.len() > 2 && (lower.as_bytes()[1] == b':' || lower.starts_with("\\\\"));
    let runs = on_disk && [".exe", ".lnk", ".bat", ".cmd", ".msc"].iter().any(|e| lower.ends_with(e));
    let mut list = match kind {
        Kind::Apps | Kind::Files | Kind::Folders => vec![Open],
        _ => return Vec::new(),
    };
    if runs {
        list.push(RunAsAdmin);
    }
    if on_disk {
        list.push(OpenLocation);
    }
    list.push(PinToDock);
    if on_disk {
        list.push(CopyPath);
    }
    if kind == Kind::Apps && !crate::windows_tools::is_windows_tool(target) {
        list.push(Uninstall);
    }
    list
}

/// One ranked result: index into the entry list and its score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub index: usize,
    pub score: u32,
}

/// Ranks `entries` for `query`. With an empty query it returns the most used
/// entries. `default_kinds` applies when the query has no kind prefix.
pub fn search(entries: &[Entry], query: &Query, default_kinds: &[Kind], history: &History, limit: usize) -> Vec<Hit> {
    search_by(0..entries.len(), |i| entries[i].view(), query, default_kinds, history, limit)
}

/// A borrowed view of an entry, so large lists can store entries compactly
/// (see [`crate::files::FileIndex`]) and still be searched.
#[derive(Debug, Clone)]
pub struct EntryView<'a> {
    pub kind: Kind,
    pub name: &'a str,
    pub keywords: &'a str,
    /// Borrowed for plain entries; built on demand for compact lists.
    pub target: Cow<'a, str>,
}

impl Entry {
    pub fn view(&self) -> EntryView<'_> {
        EntryView { kind: self.kind, name: &self.name, keywords: &self.keywords, target: Cow::Borrowed(&self.target) }
    }
}

/// [`search`] over `n` entries read through `get`.
///
/// `indices` selects the entries to consider, so a caller can pass a
/// prefiltered subset (see [`crate::files::FileIndex::candidates`]).
pub fn search_by<'a>(
    indices: impl IntoIterator<Item = usize>,
    get: impl Fn(usize) -> EntryView<'a>,
    query: &Query,
    default_kinds: &[Kind],
    history: &History,
    limit: usize,
) -> Vec<Hit> {
    let allowed = |k: Kind| match query.kind {
        Some(only) => k == only,
        None => default_kinds.contains(&k),
    };
    // Each hit keeps its name length for the tie-break.
    let mut hits: Vec<(Hit, usize)> = Vec::new();

    if query.text.is_empty() {
        hits = indices
            .into_iter()
            .map(|i| (i, get(i)))
            .filter(|(_, e)| allowed(e.kind) && e.kind == Kind::Apps)
            .map(|(i, e)| (Hit { index: i, score: history.boost(&e.target) }, e.name.len()))
            .filter(|(h, _)| h.score > 0)
            .collect();
    } else {
        let pattern = Pattern::parse(&query.text, CaseMatching::Ignore, Normalization::Smart);
        let mut matcher = Matcher::new(nucleo_matcher::Config::DEFAULT);
        let mut buf = Vec::new();
        let q = Folded::query(&query.text);
        for i in indices {
            let e = get(i);
            if !allowed(e.kind) {
                continue;
            }
            let literal = literal_score(&Folded::new(e.name), &q)
                .max(literal_score(&Folded::new(e.keywords), &q).map(|s| s * 3 / 4));
            let files = matches!(e.kind, Kind::Files | Kind::Folders);
            // Files are many and their names arbitrary: scattered fuzzy
            // matches there are noise, so they need the text as typed.
            if files && literal.is_none() {
                continue;
            }
            let name_score = pattern.score(Utf32Str::new(e.name, &mut buf), &mut matcher);
            let key_score = if e.keywords.is_empty() {
                None
            } else {
                pattern.score(Utf32Str::new(e.keywords, &mut buf), &mut matcher).map(|s| s * 3 / 4)
            };
            let fuzzy = name_score.max(key_score);
            if fuzzy.is_none() && literal.is_none() {
                continue;
            }
            let literal = literal.unwrap_or(0);
            let literal = if files { literal / 2 } else { literal };
            let score = fuzzy.unwrap_or(0) + literal + e.kind.weight() + history.boost(&e.target);
            hits.push((Hit { index: i, score }, e.name.len()));
        }
    }
    hits.sort_by(|a, b| b.0.score.cmp(&a.0.score).then_with(|| a.1.cmp(&b.1)));
    hits.truncate(limit);
    hits.into_iter().map(|(h, _)| h).collect()
}

/// The query's words as compared literally (see [`fold`]).
pub fn query_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(fold).filter(|w| !w.is_empty()).collect()
}

/// True if folded `name` contains every word of `words`. Every literal
/// match passes this test, so it can skip most of a large list cheaply
/// before the full scoring. `buf` is reused between calls.
pub fn may_contain(name: &str, words: &[String], buf: &mut String) -> bool {
    buf.clear();
    fold_into(name, buf);
    words.iter().all(|w| buf.contains(w.as_str()))
}

/// Text reduced for literal comparison: lower case, accents removed, and
/// only letters and digits kept, so "Wi-Fi" and "wifi" are equal.
struct Folded {
    joined: String,
    words: Vec<String>,
}

impl Folded {
    /// Words split on spaces and punctuation and at camelCase boundaries.
    fn new(text: &str) -> Self {
        let words: Vec<String> = split_words(text).iter().map(|w| fold(w)).filter(|w| !w.is_empty()).collect();
        Self { joined: words.concat(), words }
    }

    /// The query keeps its own word breaks only (no camelCase split).
    fn query(text: &str) -> Self {
        let words = query_words(text);
        Self { joined: words.concat(), words }
    }
}

pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(text, &mut out);
    out
}

fn fold_into(text: &str, out: &mut String) {
    if text.is_ascii() {
        out.extend(text.bytes().filter(u8::is_ascii_alphanumeric).map(|b| b.to_ascii_lowercase() as char));
        return;
    }
    out.extend(
        text.chars()
            .flat_map(char::to_lowercase)
            .map(|c| match c {
                'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'ç' => 'c',
                'ñ' => 'n',
                c => c,
            })
            .filter(|c| c.is_alphanumeric()),
    );
}

fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for c in text.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Bonus for how literally the text contains the query, or `None`.
fn literal_score(text: &Folded, q: &Folded) -> Option<u32> {
    if q.joined.is_empty() || text.joined.is_empty() {
        return None;
    }
    if text.joined == q.joined {
        return Some(400);
    }
    if text.joined.starts_with(&q.joined) {
        return Some(250);
    }
    let word_prefix = |qw: &String| text.words.iter().any(|w| w.starts_with(qw.as_str()));
    if q.words.iter().all(word_prefix) {
        return Some(160);
    }
    if text.joined.contains(&q.joined) {
        return Some(90);
    }
    if q.words.iter().all(|qw| text.joined.contains(qw.as_str())) {
        return Some(60);
    }
    None
}

/// Searchable words hidden in an app target, so an app is found by its
/// English or technical name even when its display name is translated:
/// `shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App` gives
/// "Microsoft Windows Notepad" and `...\notepad.exe` gives "notepad".
pub fn app_keywords(target: &str) -> String {
    let last = target.rsplit(['\\', '/']).next().unwrap_or(target);
    let last = last.split('!').next().unwrap_or(last);
    let last = last.split('_').next().unwrap_or(last);
    let last = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    if last.starts_with('{') {
        return String::new();
    }
    split_words(last).join(" ")
}

/// True if `path` sits inside an excluded folder name or has an excluded
/// extension. Comparisons ignore case. Works with `/` and `\`.
pub fn is_excluded(path: &str, exclude_dirs: &[String], exclude_extensions: &[String]) -> bool {
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    if let Some((file, dirs)) = parts.split_last() {
        if dirs.iter().any(|d| exclude_dirs.iter().any(|x| x.eq_ignore_ascii_case(d))) {
            return true;
        }
        if exclude_dirs.iter().any(|x| x.eq_ignore_ascii_case(file)) {
            return true;
        }
        if let Some((_, ext)) = file.rsplit_once('.') {
            return exclude_extensions.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(ext));
        }
    }
    false
}

/// Windows settings pages, searchable in English and Portuguese.
/// Launcher target that opens Lunar's own settings window.
pub const LUNAR_SETTINGS: &str = "lunar:settings";
/// Target of the "Lunar diagnostics report" entry.
pub const LUNAR_DIAGNOSTICS: &str = "lunar:diagnostics";

pub fn settings_entries(lang: Lang) -> Vec<Entry> {
    const PAGES: &[(&str, &str, &str, &str)] = &[
        ("Display", "Tela", "ms-settings:display", "monitor resolution brightness resolucao brilho escala scale"),
        ("Sound", "Som", "ms-settings:sound", "audio volume speakers alto-falantes microfone microphone"),
        ("Notifications", "Notificações", "ms-settings:notifications", "alerts alertas do not disturb nao perturbe"),
        ("Power and battery", "Energia e bateria", "ms-settings:powersleep", "power sleep suspender bateria battery"),
        ("Storage", "Armazenamento", "ms-settings:storagesense", "disk disco space espaco cleanup limpeza"),
        ("Multitasking", "Multitarefa", "ms-settings:multitasking", "snap desktops areas de trabalho"),
        ("About this PC", "Sobre este PC", "ms-settings:about", "system info sistema rename renomear specs"),
        ("Bluetooth and devices", "Bluetooth e dispositivos", "ms-settings:bluetooth", "pair parear devices"),
        ("Printers and scanners", "Impressoras e scanners", "ms-settings:printers", "print imprimir"),
        ("Mouse", "Mouse", "ms-settings:mousetouchpad", "cursor pointer ponteiro"),
        ("Touchpad", "Touchpad", "ms-settings:devices-touchpad", "gestures gestos"),
        ("Wi-Fi", "Wi-Fi", "ms-settings:network-wifi", "wireless rede sem fio internet"),
        ("Network and internet", "Rede e internet", "ms-settings:network", "ethernet vpn proxy ip"),
        ("VPN", "VPN", "ms-settings:network-vpn", "network rede"),
        ("Personalization", "Personalização", "ms-settings:personalization", "theme tema colors cores wallpaper"),
        ("Background", "Plano de fundo", "ms-settings:personalization-background", "wallpaper papel de parede"),
        ("Colors", "Cores", "ms-settings:colors", "dark mode modo escuro accent destaque"),
        ("Themes", "Temas", "ms-settings:themes", "personalization personalizacao"),
        ("Fonts", "Fontes", "ms-settings:fonts", "typeface tipografia"),
        (
            "Installed apps",
            "Aplicativos instalados",
            "ms-settings:appsfeatures",
            "uninstall desinstalar programs programas",
        ),
        ("Default apps", "Aplicativos padrão", "ms-settings:defaultapps", "browser navegador open with abrir com"),
        ("Startup apps", "Aplicativos de inicialização", "ms-settings:startupapps", "boot inicializacao autostart"),
        ("Accounts", "Contas", "ms-settings:yourinfo", "user usuario profile perfil"),
        ("Sign-in options", "Opções de entrada", "ms-settings:signinoptions", "password senha pin hello"),
        ("Date and time", "Data e hora", "ms-settings:dateandtime", "clock relogio timezone fuso horario"),
        ("Language and region", "Idioma e região", "ms-settings:regionlanguage", "language idioma keyboard teclado"),
        ("Typing", "Digitação", "ms-settings:typing", "keyboard teclado autocorrect"),
        ("Gaming", "Jogos", "ms-settings:gaming-gamebar", "game bar xbox"),
        ("Accessibility", "Acessibilidade", "ms-settings:easeofaccess", "narrator narrador magnifier lupa contrast"),
        (
            "Privacy and security",
            "Privacidade e segurança",
            "ms-settings:privacy",
            "permissions permissoes camera location",
        ),
        ("Windows Security", "Segurança do Windows", "ms-settings:windowsdefender", "antivirus defender firewall"),
        ("Windows Update", "Windows Update", "ms-settings:windowsupdate", "updates atualizacoes"),
        ("Recovery", "Recuperação", "ms-settings:recovery", "reset restaurar reinstall"),
        ("Night light", "Luz noturna", "ms-settings:nightlight", "blue light luz azul"),
        ("Focus", "Foco", "ms-settings:quiethours", "focus assist concentracao"),
        ("Clipboard", "Área de transferência", "ms-settings:clipboard", "copy paste copiar colar history historico"),
        ("Control Panel", "Painel de Controle", "control.exe", "classic classico"),
        ("Task Manager", "Gerenciador de Tarefas", "taskmgr.exe", "processes processos cpu memory memoria"),
        (
            "Lunar settings",
            "Configurações do Lunar",
            LUNAR_SETTINGS,
            "dock theme tema wallpaper papel de parede preferences preferencias",
        ),
        (
            "Lunar diagnostics report",
            "Relatório de diagnóstico do Lunar",
            LUNAR_DIAGNOSTICS,
            "bug problema erro error log logs suporte support",
        ),
    ];
    PAGES
        .iter()
        .map(|&(en, pt, uri, keys)| {
            let (name, other) = match lang {
                Lang::En => (en, pt),
                Lang::PtBr => (pt, en),
            };
            Entry {
                kind: Kind::Settings,
                name: name.to_string(),
                target: uri.to_string(),
                subtitle: Kind::Settings.label(lang).to_string(),
                keywords: format!("{other} {keys}"),
            }
        })
        .collect()
}

/// Puts results of one group together, keeping their order: the groups come
/// in the order of their best result, so the first result stays first. Each
/// comes back with whether it starts its group.
pub fn grouped<T, G: PartialEq>(items: Vec<T>, group: impl Fn(&T) -> G) -> Vec<(T, bool)> {
    let mut groups: Vec<(G, Vec<T>)> = Vec::new();
    for item in items {
        let g = group(&item);
        match groups.iter_mut().find(|(k, _)| *k == g) {
            Some((_, list)) => list.push(item),
            None => groups.push((g, vec![item])),
        }
    }
    groups.into_iter().flat_map(|(_, list)| list.into_iter().enumerate().map(|(i, t)| (t, i == 0))).collect()
}

/// How many of `starts.len()` rows fit in `room`, each `row` tall with a
/// heading of `head` above those that start a group.
pub fn rows_that_fit(starts: &[bool], room: f32, row: f32, head: f32) -> usize {
    let mut used = 0.0;
    starts
        .iter()
        .take_while(|s| {
            used += row + if **s { head } else { 0.0 };
            used <= room
        })
        .count()
}

#[cfg(test)]
mod tests {
    #[test]
    fn results_come_together_by_group() {
        let items = vec![("a", 1), ("b", 2), ("a", 3), ("c", 4), ("b", 5)];
        let out = super::grouped(items, |i| i.0);
        let flat: Vec<(i32, bool)> = out.iter().map(|(i, s)| (i.1, *s)).collect();
        assert_eq!(flat, [(1, true), (3, false), (2, true), (5, false), (4, true)]);
        assert!(super::grouped(Vec::<i32>::new(), |i| *i).is_empty());
    }

    #[test]
    fn rows_stop_at_the_room_there_is() {
        let starts = [true, false, true, false];
        assert_eq!(super::rows_that_fit(&starts, 1000.0, 40.0, 20.0), 4);
        assert_eq!(super::rows_that_fit(&starts, 159.0, 40.0, 20.0), 2, "the heading needs room too");
        assert_eq!(super::rows_that_fit(&starts, 160.0, 40.0, 20.0), 3);
        assert_eq!(super::rows_that_fit(&starts, 10.0, 40.0, 20.0), 0);
    }

    use super::*;

    #[test]
    fn apps_are_found_on_disk() {
        assert_eq!(
            app_file(r"shell:AppsFolder\D:\HWMonitor\HWMonitor.exe"),
            AppFile::Path(r"D:\HWMonitor\HWMonitor.exe".into())
        );
        assert_eq!(
            app_file(r"shell:AppsFolder\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"),
            AppFile::InKnownFolder(0x1AC14E77_02E7_4E5D_B744_2EB1AE5198B7, "notepad.exe".into())
        );
        assert_eq!(app_file(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), AppFile::None);
        assert_eq!(app_file(r"shell:AppsFolder\{bad}\x.exe"), AppFile::None);
        assert_eq!(app_file(r"C:\x.exe"), AppFile::None);
    }

    #[test]
    fn right_click_commands_fit_the_result() {
        use RowCommand::*;
        let lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Brave.lnk";
        assert_eq!(row_commands(Kind::Apps, lnk), vec![Open, RunAsAdmin, OpenLocation, PinToDock, CopyPath, Uninstall]);
        assert_eq!(
            row_commands(Kind::Apps, r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            vec![Open, PinToDock, Uninstall]
        );
        assert_eq!(
            row_commands(Kind::Apps, r"C:\Windows\System32\diskmgmt.msc"),
            vec![Open, RunAsAdmin, OpenLocation, PinToDock, CopyPath]
        );
        assert_eq!(row_commands(Kind::Files, r"D:\notes\a.txt"), vec![Open, OpenLocation, PinToDock, CopyPath]);
        assert_eq!(row_commands(Kind::Folders, r"D:\Projects"), vec![Open, OpenLocation, PinToDock, CopyPath]);
        assert!(row_commands(Kind::Web, "https://example.com").is_empty());
        assert!(row_commands(Kind::Settings, "ms-settings:display").is_empty());
    }

    fn entry(kind: Kind, name: &str) -> Entry {
        Entry { kind, name: name.into(), target: format!("t:{name}"), subtitle: String::new(), keywords: String::new() }
    }

    #[test]
    fn prefixes_select_a_kind() {
        assert_eq!(parse_query("a: chrome"), Query { kind: Some(Kind::Apps), text: "chrome".into() });
        assert_eq!(parse_query("F:report"), Query { kind: Some(Kind::Files), text: "report".into() });
        assert_eq!(parse_query("=2+2"), Query { kind: Some(Kind::Calculator), text: "2+2".into() });
        assert_eq!(parse_query("  notes "), Query { kind: None, text: "notes".into() });
    }

    #[test]
    fn apps_rank_above_files_with_the_same_name() {
        let entries = vec![entry(Kind::Files, "chrome.txt"), entry(Kind::Apps, "Chrome")];
        let hits = search(&entries, &parse_query("chrome"), &Kind::ALL, &History::default(), 5);
        assert_eq!(hits[0].index, 1);
    }

    #[test]
    fn default_kinds_are_respected_unless_a_prefix_is_used() {
        let entries = vec![entry(Kind::Files, "notes.md"), entry(Kind::Apps, "Notepad")];
        let only_apps = [Kind::Apps];
        let hits = search(&entries, &parse_query("note"), &only_apps, &History::default(), 5);
        assert_eq!(hits.len(), 1);
        let hits = search(&entries, &parse_query("f: note"), &only_apps, &History::default(), 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(entries[hits[0].index].kind, Kind::Files);
    }

    #[test]
    fn history_promotes_frequent_targets() {
        let entries = vec![entry(Kind::Apps, "Code"), entry(Kind::Apps, "Codec Tool")];
        let mut h = History::default();
        for _ in 0..20 {
            h.record("t:Codec Tool");
        }
        let hits = search(&entries, &parse_query("code"), &Kind::ALL, &h, 5);
        assert_eq!(hits[0].index, 1);
    }

    #[test]
    fn empty_query_shows_most_used_apps() {
        let entries = vec![entry(Kind::Apps, "A"), entry(Kind::Apps, "B"), entry(Kind::Files, "C")];
        let mut h = History::default();
        h.record("t:B");
        h.record("t:C");
        let hits = search(&entries, &parse_query(""), &Kind::ALL, &h, 5);
        assert_eq!(hits.iter().map(|x| x.index).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn exclusions() {
        let dirs = vec!["node_modules".to_string(), ".git".to_string()];
        let exts = vec!["tmp".to_string(), ".log".to_string()];
        assert!(is_excluded(r"C:\code\app\node_modules\x\index.js", &dirs, &exts));
        assert!(is_excluded("C:/code/app/.git", &dirs, &exts));
        assert!(is_excluded(r"C:\Users\me\a.TMP", &dirs, &exts));
        assert!(is_excluded(r"C:\Users\me\b.log", &dirs, &exts));
        assert!(!is_excluded(r"C:\Users\me\report.pdf", &dirs, &exts));
    }

    #[test]
    fn settings_match_in_both_languages() {
        let entries = settings_entries(Lang::En);
        let hits = search(&entries, &parse_query("papel de parede"), &Kind::ALL, &History::default(), 3);
        assert_eq!(entries[hits[0].index].target, "ms-settings:personalization-background");
    }

    #[test]
    fn literal_matches_beat_scattered_ones() {
        let mut wifi = entry(Kind::Settings, "Wi-Fi");
        wifi.keywords = "wireless rede sem fio internet".into();
        let mut security = entry(Kind::Settings, "Windows Security");
        security.keywords = "antivirus defender firewall".into();
        let entries = vec![entry(Kind::Apps, "Windows Defender Firewall"), security, wifi];
        let hits = search(&entries, &parse_query("wifi"), &Kind::ALL, &History::default(), 5);
        assert_eq!(entries[hits[0].index].name, "Wi-Fi");
    }

    #[test]
    fn translated_apps_are_found_by_their_technical_name() {
        let mut notepad = entry(Kind::Apps, "Bloco de Notas");
        notepad.keywords = app_keywords("shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App");
        let entries = vec![entry(Kind::Files, "notes.md"), entry(Kind::Apps, "Calculadora"), notepad];
        let hits = search(&entries, &parse_query("note"), &Kind::ALL, &History::default(), 5);
        assert_eq!(entries[hits[0].index].name, "Bloco de Notas");
    }

    #[test]
    fn files_need_the_text_as_typed() {
        let entries = vec![
            entry(Kind::Apps, "Google Chrome"),
            entry(Kind::Files, "cash-hero-memo.txt"),
            entry(Kind::Files, "Characters_overview_meeting.docx"),
            entry(Kind::Files, "chrome-setup.exe"),
        ];
        let hits = search(&entries, &parse_query("chrome"), &Kind::ALL, &History::default(), 5);
        let names: Vec<&str> = hits.iter().map(|h| entries[h.index].name.as_str()).collect();
        assert_eq!(names, ["Google Chrome", "chrome-setup.exe"]);
    }

    #[test]
    fn app_keywords_from_targets() {
        assert_eq!(
            app_keywords("shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
            "Microsoft Windows Notepad"
        );
        assert_eq!(app_keywords("shell:AppsFolder\\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe"), "notepad");
        assert_eq!(app_keywords("shell:AppsFolder\\{6D809377-6AF0-444B-8957-A3773F02200E}"), "");
        assert_eq!(app_keywords("Chrome"), "Chrome");
    }

    #[test]
    fn accents_and_punctuation_are_ignored() {
        let entries = vec![entry(Kind::Settings, "Configurações de Rede")];
        let hits = search(&entries, &parse_query("configuracoes"), &Kind::ALL, &History::default(), 5);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn web_search_urls() {
        let t = "https://www.google.com/search?q={query}";
        assert_eq!(web_search_url(t, " rust lang "), "https://www.google.com/search?q=rust+lang");
        assert_eq!(web_search_url(t, "a&b=c/ç"), "https://www.google.com/search?q=a%26b%3Dc%2F%C3%A7");
        assert_eq!(web_search_url("https://duckduckgo.com/?q=", "x y"), "https://duckduckgo.com/?q=x+y");
        assert!(is_web_url("HTTPS://example.com"));
        assert!(!is_web_url("file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_web_url("C:\\Windows\\notepad.exe"));
    }

    #[test]
    fn web_prefix() {
        assert_eq!(parse_query("w: rust").kind, Some(Kind::Web));
    }
}
