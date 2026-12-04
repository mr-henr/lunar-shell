//! User interface language. Lunar ships English and Brazilian Portuguese.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    PtBr,
}

/// Language setting in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LanguageSetting {
    /// Follow the Windows display language.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "pt-BR")]
    PtBr,
}

impl LanguageSetting {
    /// Resolves `auto` using the Windows UI language tag (for example `pt-BR`).
    pub fn resolve(self, system_tag: &str) -> Lang {
        match self {
            LanguageSetting::En => Lang::En,
            LanguageSetting::PtBr => Lang::PtBr,
            LanguageSetting::Auto if system_tag.to_ascii_lowercase().starts_with("pt") => Lang::PtBr,
            LanguageSetting::Auto => Lang::En,
        }
    }
}

/// Every user-visible string outside the launcher's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Pin,
    Unpin,
    NewWindow,
    CloseWindow,
    CloseAllWindows,
    EditSettings,
    ReloadSettings,
    Quit,
    SearchPlaceholder,
    AllKinds,
    NoResults,
    CopyResult,
    On,
    Off,
    NotConnected,
    Bluetooth,
    MoreSettings,
    NoRadio,
    ClipText,
    ClipImage,
    ClipFiles,
    Pinned,
    JustNow,
    ClipboardPlaceholder,
    Converter,
    Converting,
    Converted,
    ConvertFailed,
    Files,
    File,
    Widgets,
    Tasks,
    AddTask,
    ClearDone,
    Note,
    NotePlaceholder,
    Board,
    ColTodo,
    ColDoing,
    ColDone,
    AddCard,
    Weather,
    ChooseCity,
    TypeCity,
    CityNotFound,
    Offline,
    FeelsLike,
    Humidity,
    Focus,
    ShortBreak,
    LongBreak,
    Start,
    Pause,
    Reset,
    Skip,
    Today,
    FocusDone,
    BreakDone,
    WidgetsHint,
    BoardHint,
    Paused,
}

pub fn tr(lang: Lang, text: Text) -> &'static str {
    use Text::*;
    match (lang, text) {
        (Lang::En, Pin) => "Pin to dock",
        (Lang::PtBr, Pin) => "Fixar na dock",
        (Lang::En, Unpin) => "Unpin from dock",
        (Lang::PtBr, Unpin) => "Desafixar da dock",
        (Lang::En, NewWindow) => "New window",
        (Lang::PtBr, NewWindow) => "Nova janela",
        (Lang::En, CloseWindow) => "Close window",
        (Lang::PtBr, CloseWindow) => "Fechar janela",
        (Lang::En, CloseAllWindows) => "Close all windows",
        (Lang::PtBr, CloseAllWindows) => "Fechar todas as janelas",
        (Lang::En, EditSettings) => "Edit settings (config.toml)",
        (Lang::PtBr, EditSettings) => "Editar configurações (config.toml)",
        (Lang::En, ReloadSettings) => "Reload settings",
        (Lang::PtBr, ReloadSettings) => "Recarregar configurações",
        (Lang::En, Quit) => "Quit Lunar",
        (Lang::PtBr, Quit) => "Sair do Lunar",
        (Lang::En, SearchPlaceholder) => "Search apps, files, settings...",
        (Lang::PtBr, SearchPlaceholder) => "Buscar apps, arquivos, configurações...",
        (Lang::En, AllKinds) => "All",
        (Lang::PtBr, AllKinds) => "Tudo",
        (Lang::En, NoResults) => "No results",
        (Lang::PtBr, NoResults) => "Nenhum resultado",
        (Lang::En, CopyResult) => "Enter copies the result",
        (Lang::PtBr, CopyResult) => "Enter copia o resultado",
        (Lang::En, On) => "On",
        (Lang::PtBr, On) => "Ligado",
        (Lang::En, Off) => "Off",
        (Lang::PtBr, Off) => "Desligado",
        (Lang::En, NotConnected) => "Not connected",
        (Lang::PtBr, NotConnected) => "Desconectado",
        (_, Bluetooth) => "Bluetooth",
        (Lang::En, MoreSettings) => "More settings",
        (Lang::PtBr, MoreSettings) => "Mais configurações",
        (Lang::En, NoRadio) => "Unavailable",
        (Lang::PtBr, NoRadio) => "Indisponível",
        (Lang::En, ClipText) => "Text",
        (Lang::PtBr, ClipText) => "Texto",
        (Lang::En, ClipImage) => "Image",
        (Lang::PtBr, ClipImage) => "Imagem",
        (Lang::En, ClipFiles) => "Files",
        (Lang::PtBr, ClipFiles) => "Arquivos",
        (Lang::En, Pinned) => "Pinned",
        (Lang::PtBr, Pinned) => "Fixado",
        (Lang::En, JustNow) => "now",
        (Lang::PtBr, JustNow) => "agora",
        (Lang::En, ClipboardPlaceholder) => "Search copied items · Enter pastes · Ctrl+P pins · Del removes",
        (Lang::PtBr, ClipboardPlaceholder) => "Buscar no que foi copiado · Enter cola · Ctrl+P fixa · Del apaga",
        (Lang::En, Converter) => "Lunar converter",
        (Lang::PtBr, Converter) => "Conversor do Lunar",
        (Lang::En, Converting) => "Converting",
        (Lang::PtBr, Converting) => "Convertendo",
        (Lang::En, Converted) => "Converted",
        (Lang::PtBr, Converted) => "Convertido",
        (Lang::En, ConvertFailed) => "Could not convert",
        (Lang::PtBr, ConvertFailed) => "Não foi possível converter",
        (Lang::En, Files) => "files",
        (Lang::PtBr, Files) => "arquivos",
        (Lang::En, File) => "file",
        (Lang::PtBr, File) => "arquivo",
        (Lang::En, Widgets) => "Widgets",
        (Lang::PtBr, Widgets) => "Widgets",
        (Lang::En, Tasks) => "Tasks",
        (Lang::PtBr, Tasks) => "Tarefas",
        (Lang::En, AddTask) => "Add a task",
        (Lang::PtBr, AddTask) => "Adicionar tarefa",
        (Lang::En, ClearDone) => "Clear done",
        (Lang::PtBr, ClearDone) => "Limpar concluídas",
        (Lang::En, Note) => "Note",
        (Lang::PtBr, Note) => "Nota",
        (Lang::En, NotePlaceholder) => "Click to write a note",
        (Lang::PtBr, NotePlaceholder) => "Clique para escrever uma nota",
        (Lang::En, Board) => "Board",
        (Lang::PtBr, Board) => "Quadro",
        (Lang::En, ColTodo) => "To do",
        (Lang::PtBr, ColTodo) => "A fazer",
        (Lang::En, ColDoing) => "Doing",
        (Lang::PtBr, ColDoing) => "Fazendo",
        (Lang::En, ColDone) => "Done",
        (Lang::PtBr, ColDone) => "Feito",
        (Lang::En, AddCard) => "Add a card",
        (Lang::PtBr, AddCard) => "Adicionar cartão",
        (Lang::En, Weather) => "Weather",
        (Lang::PtBr, Weather) => "Clima",
        (Lang::En, ChooseCity) => "Click to choose a city",
        (Lang::PtBr, ChooseCity) => "Clique para escolher a cidade",
        (Lang::En, TypeCity) => "Type a city and press Enter",
        (Lang::PtBr, TypeCity) => "Digite a cidade e tecle Enter",
        (Lang::En, CityNotFound) => "City not found",
        (Lang::PtBr, CityNotFound) => "Cidade não encontrada",
        (Lang::En, Offline) => "No connection",
        (Lang::PtBr, Offline) => "Sem conexão",
        (Lang::En, FeelsLike) => "Feels like",
        (Lang::PtBr, FeelsLike) => "Sensação",
        (Lang::En, Humidity) => "Humidity",
        (Lang::PtBr, Humidity) => "Umidade",
        (Lang::En, Focus) => "Focus",
        (Lang::PtBr, Focus) => "Foco",
        (Lang::En, ShortBreak) => "Short break",
        (Lang::PtBr, ShortBreak) => "Pausa curta",
        (Lang::En, LongBreak) => "Long break",
        (Lang::PtBr, LongBreak) => "Pausa longa",
        (Lang::En, Start) => "Start",
        (Lang::PtBr, Start) => "Iniciar",
        (Lang::En, Pause) => "Pause",
        (Lang::PtBr, Pause) => "Pausar",
        (Lang::En, Reset) => "Reset",
        (Lang::PtBr, Reset) => "Zerar",
        (Lang::En, Skip) => "Skip",
        (Lang::PtBr, Skip) => "Pular",
        (Lang::En, Today) => "today",
        (Lang::PtBr, Today) => "hoje",
        (Lang::En, FocusDone) => "Focus session done, time for a break",
        (Lang::PtBr, FocusDone) => "Sessão de foco concluída, hora da pausa",
        (Lang::En, BreakDone) => "Break is over, back to focus",
        (Lang::PtBr, BreakDone) => "Fim da pausa, de volta ao foco",
        (Lang::En, WidgetsHint) => "Enter adds · Click checks · Right click removes",
        (Lang::PtBr, WidgetsHint) => "Enter adiciona · Clique marca · Botão direito apaga",
        (Lang::En, BoardHint) => "Click moves right · Right click moves left · Click in Done removes",
        (Lang::PtBr, BoardHint) => "Clique avança · Botão direito volta · Clique em Feito apaga",
        (Lang::En, Paused) => "paused",
        (Lang::PtBr, Paused) => "pausado",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_system() {
        assert_eq!(LanguageSetting::Auto.resolve("pt-BR"), Lang::PtBr);
        assert_eq!(LanguageSetting::Auto.resolve("en-US"), Lang::En);
        assert_eq!(LanguageSetting::En.resolve("pt-BR"), Lang::En);
    }
}
