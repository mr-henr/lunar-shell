//! What the widgets panel says about each widget: its name and icon, what
//! it is for, the group it belongs to and the words people look for it by.
//! The gallery, the titles and the empty widgets all read from here.

use crate::i18n::Lang;
use crate::widget_layout::{PageKind, WidgetKind};

/// A text in both languages.
type Words = (&'static str, &'static str);

fn pick(words: Words, lang: Lang) -> &'static str {
    match lang {
        Lang::En => words.0,
        Lang::PtBr => words.1,
    }
}

impl WidgetKind {
    /// Its icon, from Segoe MDL2 Assets.
    pub fn glyph(self) -> char {
        match self {
            WidgetKind::Weather => '\u{E706}',
            WidgetKind::Focus => '\u{E916}',
            WidgetKind::Calendar => '\u{E787}',
            WidgetKind::Clocks => '\u{E774}',
            WidgetKind::Devices => '\u{E83F}',
            WidgetKind::Photos => '\u{EB9F}',
            WidgetKind::Tasks => '\u{E73A}',
            WidgetKind::Note => '\u{E70B}',
            WidgetKind::Board => '\u{E8A9}',
            WidgetKind::System => '\u{E9D9}',
            WidgetKind::Shortcuts => '\u{E71B}',
            WidgetKind::Reminders => '\u{EA8F}',
            WidgetKind::Clipboard => '\u{E77F}',
            WidgetKind::Agenda => '\u{E8BF}',
            WidgetKind::Media => '\u{E8D6}',
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        pick(
            match self {
                WidgetKind::Weather => ("Weather", "Clima"),
                WidgetKind::Focus => ("Focus", "Foco"),
                WidgetKind::Calendar => ("Calendar", "Calendário"),
                WidgetKind::Clocks => ("World clocks", "Relógios mundiais"),
                WidgetKind::Devices => ("Device batteries", "Bateria dos aparelhos"),
                WidgetKind::Photos => ("Photos", "Fotos"),
                WidgetKind::Tasks => ("Tasks", "Tarefas"),
                WidgetKind::Note => ("Notes", "Notas"),
                WidgetKind::Board => ("Board", "Quadro"),
                WidgetKind::System => ("PC performance", "Desempenho do PC"),
                WidgetKind::Shortcuts => ("Shortcuts", "Atalhos"),
                WidgetKind::Reminders => ("Reminders", "Lembretes"),
                WidgetKind::Clipboard => ("Clipboard", "Área de transferência"),
                WidgetKind::Agenda => ("Upcoming events", "Próximos compromissos"),
                WidgetKind::Media => ("Now playing", "Tocando agora"),
            },
            lang,
        )
    }

    /// What it is for, in one line.
    pub fn about(self, lang: Lang) -> &'static str {
        pick(
            match self {
                WidgetKind::Weather => {
                    ("Temperature and rain in the next hours", "Temperatura e chuva das próximas horas")
                }
                WidgetKind::Focus => ("A work timer with breaks", "Cronômetro de trabalho com pausas"),
                WidgetKind::Calendar => ("The month at a glance", "O mês inteiro, com o dia de hoje marcado"),
                WidgetKind::Clocks => ("The time in other cities", "A hora certa em outras cidades"),
                WidgetKind::Devices => ("Charge of headsets, mice and keyboards", "Carga do fone, mouse e teclado"),
                WidgetKind::Photos => ("Your pictures, one at a time", "Suas fotos, uma de cada vez"),
                WidgetKind::Tasks => ("A to-do list, with due dates", "Lista do que fazer, com prazo"),
                WidgetKind::Note => ("Quick notes, even as a list", "Anotações rápidas, até em lista"),
                WidgetKind::Board => ("Cards: to do, doing and done", "Cartões: a fazer, fazendo e feito"),
                WidgetKind::System => ("Processor, memory and disk use", "Uso do processador, memória e disco"),
                WidgetKind::Shortcuts => ("Favorite apps, folders and sites", "Apps, pastas e sites favoritos"),
                WidgetKind::Reminders => ("Lunar tells you at the right time", "O Lunar avisa você na hora marcada"),
                WidgetKind::Clipboard => ("The last texts you copied", "Os últimos textos que você copiou"),
                WidgetKind::Agenda => ("Your Google or Outlook calendar", "Sua agenda do Google ou do Outlook"),
                WidgetKind::Media => ("The song or video, with controls", "A música ou o vídeo, com os controles"),
            },
            lang,
        )
    }

    /// The button that sets up the widget while it has nothing to show.
    /// `None` when it fills by itself.
    pub fn setup(self, lang: Lang) -> Option<&'static str> {
        Some(pick(
            match self {
                WidgetKind::Weather => ("Choose city", "Escolher cidade"),
                WidgetKind::Clocks => ("Add city", "Adicionar cidade"),
                WidgetKind::Photos => ("Choose folder", "Escolher pasta"),
                WidgetKind::Reminders => ("Create reminder", "Criar lembrete"),
                WidgetKind::Agenda => ("Connect calendar", "Conectar agenda"),
                WidgetKind::Shortcuts => ("Add shortcut", "Adicionar atalho"),
                _ => return None,
            },
            lang,
        ))
    }

    /// What an empty widget waits for, when no button can fill it.
    pub fn waiting(self, lang: Lang) -> &'static str {
        match self {
            WidgetKind::Devices => {
                pick(("No device reports its charge right now", "Nenhum aparelho informa a carga agora"), lang)
            }
            WidgetKind::Media => {
                pick(("Play something in any player or browser", "Toque algo em qualquer player ou navegador"), lang)
            }
            WidgetKind::Clipboard => pick(("What you copy shows up here", "O que você copiar aparece aqui"), lang),
            _ => self.about(lang),
        }
    }

    /// The gallery's group for it, named after a tab.
    pub fn group(self) -> PageKind {
        match self {
            WidgetKind::Weather
            | WidgetKind::Calendar
            | WidgetKind::Agenda
            | WidgetKind::Clocks
            | WidgetKind::Reminders => PageKind::Agenda,
            WidgetKind::Focus | WidgetKind::Tasks | WidgetKind::Note | WidgetKind::Board => PageKind::Focus,
            WidgetKind::System | WidgetKind::Devices | WidgetKind::Shortcuts | WidgetKind::Clipboard => PageKind::Pc,
            WidgetKind::Media | WidgetKind::Photos => PageKind::Media,
        }
    }

    /// Other words people use for it, in both languages.
    fn keywords(self) -> &'static str {
        match self {
            WidgetKind::Weather => "tempo previsao chuva temperatura forecast rain",
            WidgetKind::Focus => "pomodoro timer temporizador cronometro estudo study work trabalho",
            WidgetKind::Calendar => "mes data dia month date",
            WidgetKind::Clocks => "hora fuso horario time zone cidade city",
            WidgetKind::Devices => "bateria battery bluetooth fone headset mouse teclado keyboard carga",
            WidgetKind::Photos => "imagem picture foto album galeria slideshow",
            WidgetKind::Tasks => "todo afazeres lista list checklist",
            WidgetKind::Note => "anotacao texto text bloco sticky",
            WidgetKind::Board => "kanban projeto project cartao",
            WidgetKind::System => "cpu ram gpu memoria memory processador disco disk rede network sistema system",
            WidgetKind::Shortcuts => "app programa pasta folder site link favorito",
            WidgetKind::Reminders => "alarme alarm aviso lembrar remind",
            WidgetKind::Clipboard => "copiar colar copy paste ctrl c",
            WidgetKind::Agenda => "reuniao meeting evento event google outlook ical compromisso agenda",
            WidgetKind::Media => "musica music spotify youtube som video player",
        }
    }

    /// Whether what was typed in the gallery's search finds it: every word
    /// must be part of its name, description or keywords, in any case and
    /// with or without accents.
    pub fn matches(self, query: &str, lang: Lang) -> bool {
        let all = plain(&format!("{} {} {}", self.name(lang), self.about(lang), self.keywords()));
        plain(query).split_whitespace().all(|word| all.contains(word))
    }
}

/// Lower case, without the accents of Portuguese.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

impl PageKind {
    /// The tab's icon, from Segoe MDL2 Assets.
    pub fn glyph(self) -> char {
        match self {
            PageKind::Today => '\u{E80F}',
            PageKind::Agenda => '\u{E787}',
            PageKind::Focus => '\u{E916}',
            PageKind::Pc => '\u{E7F4}',
            PageKind::Media => '\u{E8D6}',
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        pick(
            match self {
                PageKind::Today => ("Today", "Hoje"),
                PageKind::Agenda => ("Agenda", "Agenda"),
                PageKind::Focus => ("Focus", "Foco"),
                PageKind::Pc => ("My PC", "Meu PC"),
                PageKind::Media => ("Media", "Mídia"),
            },
            lang,
        )
    }

    /// Its name as a group of the gallery.
    pub fn group_name(self, lang: Lang) -> &'static str {
        match self {
            PageKind::Agenda => pick(("Day and agenda", "Dia e agenda"), lang),
            other => other.name(lang),
        }
    }
}

/// What someone can ask to see when the panel opens for the first time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interest {
    Day,
    Work,
    Pc,
    Media,
}

impl Interest {
    pub const ALL: [Interest; 4] = [Interest::Day, Interest::Work, Interest::Pc, Interest::Media];

    /// The tabs it brings.
    pub fn pages(self) -> &'static [PageKind] {
        match self {
            Interest::Day => &[PageKind::Today, PageKind::Agenda],
            Interest::Work => &[PageKind::Focus],
            Interest::Pc => &[PageKind::Pc],
            Interest::Media => &[PageKind::Media],
        }
    }

    pub fn glyph(self) -> char {
        self.pages()[0].glyph()
    }

    pub fn name(self, lang: Lang) -> &'static str {
        pick(
            match self {
                Interest::Day => ("My day", "Meu dia"),
                Interest::Work => ("Work and study", "Trabalho e estudo"),
                Interest::Pc => ("My PC", "Meu PC"),
                Interest::Media => ("Music and photos", "Música e fotos"),
            },
            lang,
        )
    }

    pub fn about(self, lang: Lang) -> &'static str {
        pick(
            match self {
                Interest::Day => ("Calendar, weather, events and tasks", "Calendário, clima, compromissos e tarefas"),
                Interest::Work => {
                    ("Focus timer, tasks, notes and a board", "Cronômetro de foco, tarefas, notas e quadro")
                }
                Interest::Pc => ("Performance, batteries and shortcuts", "Desempenho, baterias e atalhos"),
                Interest::Media => ("What is playing and your pictures", "O que está tocando e suas fotos"),
            },
            lang,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<WidgetKind> {
        WidgetKind::ALL.into_iter().filter(|k| k.matches(query, Lang::PtBr)).collect()
    }

    #[test]
    fn search_finds_widgets_by_what_they_do() {
        assert_eq!(found("bateria"), vec![WidgetKind::Devices]);
        assert_eq!(found("MEMÓRIA"), vec![WidgetKind::System]);
        assert_eq!(found("memoria"), vec![WidgetKind::System]);
        assert_eq!(found("pomodoro"), vec![WidgetKind::Focus]);
        assert_eq!(found("google agenda"), vec![WidgetKind::Agenda]);
        assert_eq!(found("spotify"), vec![WidgetKind::Media]);
        assert_eq!(found("").len(), WidgetKind::ALL.len());
        assert!(found("xyz").is_empty());
    }

    #[test]
    fn every_widget_explains_itself() {
        for lang in [Lang::En, Lang::PtBr] {
            for kind in WidgetKind::ALL {
                assert!(!kind.name(lang).is_empty());
                assert!(kind.about(lang).chars().count() <= 42, "{kind:?} does not fit in the gallery");
            }
        }
    }

    #[test]
    fn every_group_has_widgets() {
        for group in [PageKind::Agenda, PageKind::Focus, PageKind::Pc, PageKind::Media] {
            assert!(WidgetKind::ALL.into_iter().any(|k| k.group() == group));
        }
    }
}
