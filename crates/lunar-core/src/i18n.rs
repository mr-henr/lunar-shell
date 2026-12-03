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
