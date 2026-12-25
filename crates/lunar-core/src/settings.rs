//! The settings app's model: which options it shows, how, and in which
//! words. Values are read and written by key path (`"dock.autohide"`)
//! through the TOML form of [`Config`], so the app needs no code per
//! option, and every change goes through the same sanitizing as a file
//! edited by hand.

use crate::config::{BarEdit, BarItem, Config};
use crate::host::{Host, Requirement};
use crate::i18n::Lang;
pub use toml::Value;

/// Text in both interface languages.
#[derive(Debug, Clone, Copy)]
pub struct Words {
    pub en: &'static str,
    pub pt: &'static str,
}

impl Words {
    pub fn get(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::PtBr => self.pt,
        }
    }
}

const fn w(en: &'static str, pt: &'static str) -> Words {
    Words { en, pt }
}

#[derive(Debug, Clone, Copy)]
pub enum Control {
    Toggle,
    /// One of a few values, shown as segments.
    Choice(&'static [(&'static str, Words)]),
    /// A number changed in steps with − and +.
    Number {
        min: f64,
        max: f64,
        step: f64,
        integer: bool,
    },
    /// A part of the top bar: its items in order, each opening a menu to
    /// move or remove it, and a button to add the unused ones.
    Order,
    /// A title over the rows that follow (no setting).
    Heading,
    /// A button that does something at once (no setting). The row's key says
    /// what.
    Action(Words),
    /// A drawing of the top bar as the parts place its items (no setting).
    BarPreview,
}

impl Control {
    /// Whether the row reads and writes a setting.
    pub fn has_value(&self) -> bool {
        !matches!(self, Control::Heading | Control::BarPreview | Control::Action(_))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub key: &'static str,
    pub label: Words,
    pub control: Control,
    /// One line under the label saying what the option does.
    pub hint: Option<Words>,
    /// How a choice shows its options, or a number its value.
    pub show: Show,
    /// Settings (key, value) without which this one has no effect. The row
    /// stays usable, but is dimmed and says what to change.
    pub needs: &'static [(&'static str, &'static str)],
    /// What the PC must have for the option to work. Where it lacks it, the
    /// option is shown turned off with the reason, and can only be turned
    /// off.
    pub requires: &'static [Requirement],
}

/// How a setting's value is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// Words on segments, or the number as it is.
    Plain,
    /// A small drawing of each option.
    Pictures,
    /// Large pictures, for the options that change the whole look.
    Gallery,
    /// Round color samples.
    Swatches,
    /// 1.2 is "120%".
    Percent,
    /// 1.2 is "1.2×".
    Times,
    /// 0 is the main monitor.
    Monitor,
}

impl Row {
    /// The row with a line explaining it.
    const fn about(self, hint: Words) -> Row {
        Row { hint: Some(hint), ..self }
    }

    const fn show(self, show: Show) -> Row {
        Row { show, ..self }
    }

    const fn needs(self, needs: &'static [(&'static str, &'static str)]) -> Row {
        Row { needs, ..self }
    }

    pub const fn requires(self, requires: &'static [Requirement]) -> Row {
        Row { requires, ..self }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Section {
    pub title: Words,
    /// Its icon in Segoe MDL2 Assets.
    pub icon: char,
    /// A sentence under the title saying what the section is about.
    pub intro: Words,
    pub rows: &'static [Row],
}

const fn toggle(key: &'static str, label: Words) -> Row {
    Row { key, label, control: Control::Toggle, hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

const fn number(key: &'static str, label: Words, min: f64, max: f64, step: f64) -> Row {
    Row {
        key,
        label,
        control: Control::Number { min, max, step, integer: false },
        hint: None,
        show: Show::Plain,
        needs: &[],
        requires: &[],
    }
}

const fn integer(key: &'static str, label: Words, min: f64, max: f64, step: f64) -> Row {
    Row {
        key,
        label,
        control: Control::Number { min, max, step, integer: true },
        hint: None,
        show: Show::Plain,
        needs: &[],
        requires: &[],
    }
}

const fn order(key: &'static str, label: Words) -> Row {
    Row { key, label, control: Control::Order, hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

const fn heading(label: Words) -> Row {
    Row { key: "", label, control: Control::Heading, hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

const fn preview(label: Words) -> Row {
    Row { key: "", label, control: Control::BarPreview, hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

const fn action(key: &'static str, label: Words, button: Words) -> Row {
    Row { key, label, control: Control::Action(button), hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

const fn choice(key: &'static str, label: Words, options: &'static [(&'static str, Words)]) -> Row {
    Row { key, label, control: Control::Choice(options), hint: None, show: Show::Plain, needs: &[], requires: &[] }
}

/// The key of the button that shows the screen saver at once.
/// The option that leaves out the picture before the PIN.
pub const STRAIGHT_TO_PIN: &str = "lockscreen.straight_to_pin";
pub const TRY_SCREENSAVER: &str = "screensaver.try";

/// Every section of the settings app, in order. Options that take free
/// text (paths, colors, lists) stay in `config.toml`, opened from the app.
pub const SECTIONS: &[Section] = &[
    Section {
        title: w("Appearance", "Aparência"),
        icon: '\u{E790}',
        intro: w("Colors and glass of every Lunar surface.", "Cores e vidro de todas as partes do Lunar."),
        rows: &[
            choice(
                "theme.look",
                w("Visual style", "Estilo visual"),
                &[
                    ("classic", w("Classic", "Clássico")),
                    ("luar", w("Moonlight", "Luar")),
                    ("eclipse", w("Eclipse", "Eclipse")),
                ],
            )
            .show(Show::Gallery)
            .about(w(
                "Changes the bar, the dock, the menus and every panel at once.",
                "Muda a barra, a dock, os menus e todos os painéis de uma vez.",
            )),
            heading(w("Colors", "Cores")),
            toggle("theme.follow_windows", w("Integrated with Windows", "Integrado ao Windows")).about(w(
                "Follows Windows' light or dark mode and accent color.",
                "Segue o modo claro/escuro e a cor de destaque do Windows.",
            )),
            choice(
                "theme.accent",
                w("Accent color", "Cor de destaque"),
                &[
                    ("auto", w("Windows", "Windows")),
                    ("wallpaper", w("From the wallpaper", "Do papel de parede")),
                    ("#4C8DFF", w("Blue", "Azul")),
                    ("#8E6CFF", w("Violet", "Violeta")),
                    ("#2BB673", w("Green", "Verde")),
                    ("#FF8A3D", w("Orange", "Laranja")),
                    ("#FF4F7B", w("Pink", "Rosa")),
                ],
            )
            .show(Show::Swatches)
            .needs(&[("theme.follow_windows", "false")]),
            choice(
                "theme.tint",
                w("Glass color", "Cor do vidro"),
                &[
                    ("default", w("Default", "Padrão")),
                    ("graphite", w("Graphite", "Grafite")),
                    ("midnight", w("Midnight", "Meia-noite")),
                    ("plum", w("Plum", "Ameixa")),
                    ("forest", w("Forest", "Floresta")),
                    ("espresso", w("Espresso", "Café")),
                ],
            )
            .show(Show::Swatches)
            .needs(&[("theme.follow_windows", "false")]),
            heading(w("Glass", "Vidro")),
            toggle("theme.solid", w("Solid surfaces (no glass)", "Superfícies sólidas (sem vidro)")),
            number("theme.glass", w("Glass strength", "Intensidade do vidro"), 0.2, 2.0, 0.1)
                .show(Show::Percent)
                .needs(&[("theme.follow_windows", "false"), ("theme.solid", "false")])
                .about(w(
                    "How much the glass blurs and tints what is behind it.",
                    "Quanto o vidro desfoca e tinge o que está atrás dele.",
                )),
        ],
    },
    Section {
        title: w("Dock", "Dock"),
        icon: '\u{E90E}',
        intro: w("The bar of apps at the edge of the screen.", "A barra de apps na borda da tela."),
        rows: &[
            heading(w("Place and shape", "Lugar e formato")),
            choice(
                "dock.position",
                w("Position", "Posição"),
                &[
                    ("bottom", w("Bottom", "Embaixo")),
                    ("left", w("Left", "Esquerda")),
                    ("right", w("Right", "Direita")),
                ],
            )
            .show(Show::Pictures),
            choice(
                "dock.mode",
                w("Placement", "Posicionamento"),
                &[("floating", w("Floating", "Flutuante")), ("attached", w("Attached", "Colada"))],
            )
            .show(Show::Pictures),
            choice(
                "dock.shape",
                w("Shape", "Formato"),
                &[
                    ("pill", w("Pill", "Pílula")),
                    ("rounded", w("Rounded", "Arredondado")),
                    ("square", w("Square", "Quadrado")),
                ],
            )
            .show(Show::Pictures),
            choice(
                "dock.layout",
                w("Layout", "Layout"),
                &[
                    ("lunar", w("Lunar", "Lunar")),
                    ("windows10", w("Windows 10", "Windows 10")),
                    ("windows10-centered", w("Win 10 centered", "Win 10 centralizado")),
                    ("windows11", w("Windows 11", "Windows 11")),
                ],
            )
            .show(Show::Pictures),
            number("dock.scale", w("Size", "Tamanho"), 0.5, 2.0, 0.1).show(Show::Percent),
            toggle("dock.stretch", w("Full-width bar", "Barra na largura toda")).needs(&[("dock.layout", "lunar")]),
            heading(w("Icons", "Ícones")),
            choice(
                "dock.icon_style",
                w("Icon colors", "Cores dos ícones"),
                &[
                    ("normal", w("App colors", "Cores do app")),
                    ("tinted", w("Accent shades", "Tons do destaque")),
                    ("mono", w("Grey", "Cinza")),
                ],
            )
            .show(Show::Pictures)
            .about(w("App icons in the accent color or grey.", "Ícones na cor de destaque ou em cinza.")),
            toggle("dock.icon_base", w("Same base for every icon", "Mesma base em todos os ícones")).about(w(
                "Icons of any shape line up on a rounded square.",
                "Ícones de qualquer formato alinhados num quadrado arredondado.",
            )),
            choice(
                "dock.highlight",
                w("Hover effect", "Efeito ao passar o mouse"),
                &[
                    ("magnify", w("Magnify", "Ampliar")),
                    ("subtle", w("Subtle", "Sutil")),
                    ("lift", w("Lift", "Erguer")),
                    ("glow", w("Glow", "Brilho")),
                    ("windows", w("Windows", "Windows")),
                    ("none", w("None", "Nenhum")),
                ],
            )
            .show(Show::Pictures),
            number("dock.magnification", w("Magnification", "Ampliação"), 1.0, 3.0, 0.1)
                .show(Show::Times)
                .needs(&[("dock.highlight", "magnify")])
                .about(w("How much icons grow under the mouse.", "Quanto os ícones crescem sob o mouse.")),
            choice(
                "dock.indicator",
                w("Running apps", "Apps abertos"),
                &[("dot", w("Dot", "Ponto")), ("line", w("Line", "Traço"))],
            )
            .show(Show::Pictures),
            toggle("dock.labels", w("App names on hover", "Nome do app ao passar o mouse")),
            toggle("dock.previews", w("Window previews", "Miniaturas das janelas")),
            toggle("dock.badges", w("Notification counts on icons", "Contador de notificações nos ícones")),
            heading(w("When it hides", "Quando ela some")),
            toggle("dock.hide_when_covered", w("Hide when a window covers it", "Esconder quando uma janela cobrir"))
                .needs(&[("dock.autohide", "false")])
                .about(w(
                    "Hides under windows; point at the edge to bring it back.",
                    "Some sob janelas; volta ao levar o mouse à borda.",
                )),
            toggle("dock.autohide", w("Always hide automatically", "Sempre esconder automaticamente")),
            toggle("dock.reserve_space", w("Reserve screen space", "Reservar espaço na tela"))
                .needs(&[("dock.autohide", "false"), ("dock.hide_when_covered", "false")])
                .about(w(
                    "Maximized windows stop above the dock instead of under it.",
                    "Janelas maximizadas param acima da dock, sem ficar por baixo.",
                )),
            heading(w("What it shows", "O que ela mostra")),
            toggle("dock.power_button", w("Windows button with power options", "Botão Windows com opções de energia")),
            toggle("dock.trash", w("Recycle Bin at the end", "Lixeira no fim")),
            toggle("dock.divider", w("Divider", "Separador")),
            toggle("dock.this_display_only", w("Only windows on this monitor", "Só janelas deste monitor")).about(w(
                "Each monitor's dock shows only the windows open on it.",
                "A dock de cada monitor mostra só as janelas abertas nele.",
            )),
        ],
    },
    Section {
        title: w("Top bar", "Barra superior"),
        icon: '\u{E737}',
        intro: w(
            "The bar at the top of the screen. Click an item to move it.",
            "A barra no topo da tela. Clique num item para movê-lo.",
        ),
        rows: &[
            toggle("topbar.enabled", w("Top bar", "Barra superior")),
            toggle("topbar.background", w("Bar background (glass)", "Fundo da barra (vidro)"))
                .needs(&[("topbar.enabled", "true")])
                .about(w(
                    "Off: the bar is see-through and only its items show.",
                    "Desligado: a barra fica transparente e só os itens aparecem.",
                )),
            heading(w("Items on the bar", "Itens da barra")),
            preview(w("Preview", "Prévia")),
            order("topbar.left", w("Left side", "Lado esquerdo")).needs(&[("topbar.enabled", "true")]),
            order("topbar.center", w("Center (beside the island)", "Centro (junto da ilha)"))
                .needs(&[("topbar.enabled", "true")]),
            order("topbar.right", w("Right side", "Lado direito")).needs(&[("topbar.enabled", "true")]),
            order("topbar.clock_with", w("Joined to the clock", "Junto ao relógio"))
                .needs(&[("topbar.enabled", "true")])
                .about(w(
                    "These items show right after the time, as one group with the clock.",
                    "Aparecem logo depois da hora, num grupo só com o relógio.",
                )),
            toggle(
                "topbar.clock_with_hover",
                w("Show them only with the mouse over the clock", "Mostrar só com o mouse sobre o relógio"),
            )
            .needs(&[("topbar.enabled", "true")])
            .about(w(
                "Just the time shows; the rest appears when you point at it.",
                "Só a hora fica na barra; o resto aparece ao apontar o mouse.",
            )),
            heading(w("Clock", "Relógio")),
            choice(
                "topbar.clock_hours",
                w("Clock hours", "Horas do relógio"),
                &[("24", w("24 hours", "24 horas")), ("12", w("12 hours (AM/PM)", "12 horas (AM/PM)"))],
            )
            .needs(&[("topbar.enabled", "true")]),
            toggle("topbar.show_seconds", w("Seconds on the clock", "Segundos no relógio"))
                .needs(&[("topbar.enabled", "true")]),
            toggle("topbar.clock_weekday", w("Weekday on the clock", "Dia da semana no relógio"))
                .needs(&[("topbar.enabled", "true")]),
            toggle("topbar.clock_day", w("Day on the clock", "Dia no relógio")).needs(&[("topbar.enabled", "true")]),
            toggle("topbar.clock_month", w("Month on the clock", "Mês no relógio"))
                .needs(&[("topbar.enabled", "true")]),
            toggle("topbar.clock_year", w("Year on the clock", "Ano no relógio")).needs(&[("topbar.enabled", "true")]),
            toggle("topbar.clock_long_names", w("Weekday and month in full", "Dia da semana e mês por extenso"))
                .needs(&[("topbar.enabled", "true")]),
            heading(w("CPU and memory", "CPU e memória")),
            toggle("topbar.show_cpu", w("CPU usage", "Uso de CPU")).needs(&[("topbar.enabled", "true")]),
            toggle("topbar.show_ram", w("Memory usage", "Uso de memória")).needs(&[("topbar.enabled", "true")]),
            toggle("topbar.stats_graph", w("Graphs beside CPU and memory", "Gráficos ao lado de CPU e memória"))
                .needs(&[("topbar.enabled", "true")])
                .about(w(
                    "Small bars with the last 24 seconds of use.",
                    "Barrinhas com o uso dos últimos 24 segundos.",
                )),
            heading(w("Tray", "Bandeja")),
            toggle("topbar.tray_icons", w("App icons (tray)", "Ícones dos apps (bandeja)"))
                .needs(&[("topbar.enabled", "true")])
                .about(w(
                    "Apps running in the background, like the Windows tray.",
                    "Apps em segundo plano, como na bandeja do Windows.",
                )),
            toggle("topbar.tray_drawer", w("Tray drawer (arrow)", "Gaveta da bandeja (seta)"))
                .needs(&[("topbar.enabled", "true"), ("topbar.tray_icons", "true")])
                .about(w(
                    "Icons wait behind an arrow. Right-click it to arrange.",
                    "Ícones atrás de uma seta. Botão direito nela organiza.",
                )),
            toggle(
                "topbar.tray_reveal",
                w("Show changed drawer icons for a moment", "Mostrar por instantes ícones da gaveta que mudam"),
            )
            .needs(&[
                ("topbar.enabled", "true"),
                ("topbar.tray_icons", "true"),
                ("topbar.tray_drawer", "true"),
            ]),
            order("topbar.tray_items", w("Lunar items in the drawer", "Itens do Lunar na gaveta"))
                .needs(&[("topbar.enabled", "true")])
                .about(w(
                    "Kept behind the arrow, for a cleaner bar.",
                    "Guardados atrás da seta, para uma barra mais limpa.",
                )),
        ],
    },
    Section {
        title: w("Island", "Ilha"),
        icon: '\u{E91F}',
        intro: w(
            "The black pill in the middle of the top bar, with what is happening now.",
            "A pílula preta no meio da barra superior, com o que está acontecendo agora.",
        ),
        rows: &[
            toggle("island.enabled", w("Dynamic island", "Ilha dinâmica")).about(w(
                "A pill mid-bar for music, timers and notifications.",
                "Pílula no meio da barra: música, timers e notificações.",
            )),
            heading(w("Music", "Música")),
            toggle("island.show_media", w("Now playing", "Tocando agora")).needs(&[("island.enabled", "true")]),
            choice(
                "island.media_place",
                w("Now playing shows in", "Tocando agora aparece em"),
                &[
                    ("bar", w("Top bar", "Barra superior")),
                    ("widgets", w("Widgets", "Widgets")),
                    ("both", w("Both", "Os dois")),
                ],
            )
            .needs(&[("island.enabled", "true"), ("island.show_media", "true")]),
            toggle("island.lyrics", w("Synced lyrics (LRCLIB)", "Letras sincronizadas (LRCLIB)"))
                .needs(&[("island.enabled", "true"), ("island.show_media", "true")])
                .about(w(
                    "Shows the lyrics of the song playing, when LRCLIB has them.",
                    "Mostra a letra da música tocando, quando o LRCLIB tem.",
                )),
            heading(w("Clock in the middle of the bar", "Relógio no meio da barra")),
            toggle("island.around_clock", w("Island around the clock", "Ilha ao redor do relógio"))
                .needs(&[("island.enabled", "true")])
                .about(w(
                    "The clock stays centered and a ring shows how much has played.",
                    "O relógio fica no centro e um anel mostra quanto já tocou.",
                )),
            toggle("island.names_always", w("Song name always in sight", "Nome da música sempre à vista"))
                .needs(&[("island.enabled", "true"), ("island.show_media", "true"), ("island.around_clock", "true")])
                .about(w(
                    "Off: it shows for a moment when the song changes.",
                    "Desligado: aparece por um instante ao trocar de música.",
                )),
            heading(w("Levels", "Níveis")),
            toggle("island.show_volume", w("Volume and brightness", "Volume e brilho"))
                .needs(&[("island.enabled", "true")])
                .about(w(
                    "Takes the place of Windows' own indicator.",
                    "Fica no lugar do indicador original do Windows.",
                )),
            toggle("island.show_battery", w("Battery", "Bateria"))
                .needs(&[("island.enabled", "true")])
                .requires(&[Requirement::Battery])
                .about(w(
                    "Shows when the charger goes in or out, a full and a low charge.",
                    "Avisa ao ligar ou tirar o carregador, carga cheia e baixa.",
                )),
            heading(w("Notifications", "Notificações")),
            toggle("island.show_notifications", w("Notifications", "Notificações"))
                .needs(&[("island.enabled", "true")]),
            toggle(
                "island.replace_banners",
                w("Only the island shows notifications", "Só a ilha mostra as notificações"),
            )
            .needs(&[("island.enabled", "true"), ("island.show_notifications", "true")])
            .about(w(
                "Turns off Windows' corner banner: no double notifications.",
                "Desliga o aviso do Windows no canto, sem notificação dupla.",
            )),
        ],
    },
    Section {
        title: w("Start menu", "Menu Iniciar"),
        icon: '\u{E80A}',
        intro: w("The menu the Windows button opens.", "O menu que o botão Windows abre."),
        rows: &[
            choice(
                "start.style",
                w("Look", "Visual"),
                &[
                    ("orbit", w("Orbit", "Órbita")),
                    ("phases", w("Phases", "Fases")),
                    ("bismuth", w("Bismuth", "Bismuth")),
                ],
            )
            .show(Show::Gallery),
            choice(
                "start.tint",
                w("Glass color", "Cor do vidro"),
                &[
                    ("default", w("Theme", "Do tema")),
                    ("graphite", w("Graphite", "Grafite")),
                    ("midnight", w("Midnight", "Meia-noite")),
                    ("#7A121A", w("Crimson", "Carmim")),
                    ("plum", w("Plum", "Ameixa")),
                    ("forest", w("Forest", "Floresta")),
                    ("espresso", w("Espresso", "Café")),
                ],
            )
            .show(Show::Swatches),
            number(
                "start.tint_opacity",
                w("Glass opacity (own color)", "Opacidade do vidro (cor própria)"),
                0.15,
                1.0,
                0.05,
            )
            .show(Show::Percent)
            .about(w("Works with a color chosen above.", "Vale quando há uma cor escolhida acima.")),
            toggle("start.recommended", w("Recent files (Continue)", "Arquivos recentes (Continuar)")).about(w(
                "Files you opened recently, under the apps.",
                "Arquivos que você abriu recentemente, abaixo dos apps.",
            )),
            toggle("start.show_dock", w("Show the dock with the menu", "Mostrar a dock junto com o menu")),
        ],
    },
    Section {
        title: w("Wallpaper", "Papel de parede"),
        icon: '\u{E91B}',
        intro: w("A background of Lunar's own behind your windows.", "Um fundo do próprio Lunar atrás das janelas."),
        rows: &[
            toggle("wallpaper.enabled", w("Lunar wallpaper", "Papel de parede do Lunar")),
            choice(
                "wallpaper.style",
                w("Style", "Estilo"),
                &[
                    ("aurora", w("Aurora", "Aurora")),
                    ("gradient", w("Gradient", "Gradiente")),
                    ("moon", w("Moon", "Lua")),
                    ("eclipse", w("Eclipse", "Eclipse")),
                    ("video", w("Your video", "Seu vídeo")),
                ],
            )
            .show(Show::Gallery)
            .about(w(
                "Moon and Eclipse are still pictures; the others move.",
                "Lua e Eclipse são imagens paradas; os outros se mexem.",
            ))
            .needs(&[("wallpaper.enabled", "true")]),
            number("wallpaper.speed", w("Animation speed", "Velocidade da animação"), 0.25, 4.0, 0.25)
                .show(Show::Times)
                .needs(&[("wallpaper.enabled", "true")]),
            choice(
                "wallpaper.fit",
                w("Fit", "Ajuste"),
                &[
                    ("fill", w("Fill", "Preencher")),
                    ("fit", w("Fit", "Ajustar")),
                    ("stretch", w("Stretch", "Esticar")),
                    ("center", w("Center", "Centralizar")),
                ],
            )
            .show(Show::Pictures)
            .needs(&[("wallpaper.enabled", "true"), ("wallpaper.style", "video")]),
            heading(w("Saving power", "Economia")),
            toggle("wallpaper.pause_when_covered", w("Pause when covered", "Pausar quando coberto"))
                .needs(&[("wallpaper.enabled", "true")])
                .about(w(
                    "Saves CPU and battery while windows cover it.",
                    "Poupa CPU e bateria com janelas cobrindo a tela.",
                )),
            toggle("wallpaper.pause_on_battery_saver", w("Pause on battery saver", "Pausar na economia de bateria"))
                .needs(&[("wallpaper.enabled", "true")])
                .requires(&[Requirement::Battery]),
            toggle("wallpaper.pause_on_battery", w("Pause on battery", "Pausar na bateria"))
                .needs(&[("wallpaper.enabled", "true")])
                .requires(&[Requirement::Battery]),
            toggle("wallpaper.optimize", w("Light copy of heavy videos", "Cópia leve de vídeos pesados"))
                .needs(&[("wallpaper.enabled", "true"), ("wallpaper.style", "video")])
                .about(w(
                    "Plays a lighter copy of 4K or very large videos.",
                    "Toca uma cópia mais leve de vídeos 4K ou muito pesados.",
                )),
        ],
    },
    Section {
        title: w("Screen saver and lock", "Descanso e bloqueio"),
        icon: '\u{E708}',
        intro: w("What the screen shows while you are away.", "O que a tela mostra enquanto você está longe."),
        rows: &[
            heading(w("Screen saver", "Descanso de tela")),
            toggle("screensaver.enabled", w("Lunar screen saver", "Descanso de tela do Lunar")).about(w(
                "Takes the place of Windows' own. Runs only while it shows.",
                "Entra no lugar do descanso do Windows. Só roda enquanto aparece.",
            )),
            choice(
                "screensaver.style",
                w("Scene", "Cena"),
                &[
                    ("eclipse", w("Live eclipse", "Eclipse ao vivo")),
                    ("orbit", w("Orbit", "Órbita")),
                    ("horizon", w("Horizon", "Horizonte")),
                ],
            )
            .show(Show::Gallery)
            .needs(&[("screensaver.enabled", "true")]),
            action(TRY_SCREENSAVER, w("See it now", "Ver agora"), w("Try", "Testar"))
                .about(w("Move the mouse or press a key to leave.", "Mexa o mouse ou aperte uma tecla para sair.")),
            integer("screensaver.minutes", w("Minutes until it shows", "Minutos até aparecer"), 1.0, 60.0, 1.0)
                .needs(&[("screensaver.enabled", "true")])
                .about(w("Before Windows turns the display off.", "Antes de o Windows desligar a tela.")),
            toggle("screensaver.lock", w("Ask for the PIN when coming back", "Pedir o PIN na volta"))
                .needs(&[("screensaver.enabled", "true")])
                .about(w("Windows locks the PC as usual.", "O Windows bloqueia o PC como sempre.")),
            toggle("screensaver.on_battery", w("Show the scene on battery", "Mostrar a cena na bateria"))
                .needs(&[("screensaver.enabled", "true")])
                .requires(&[Requirement::Battery])
                .about(w("When off, the screen is only black.", "Desligado, a tela só fica preta.")),
            heading(w("Lock screen", "Tela de bloqueio")),
            choice(
                "lockscreen.picture",
                w("Picture", "Imagem"),
                &[
                    ("windows", w("Windows' own", "A do Windows")),
                    ("match", w("Match the style", "Combinar com o estilo")),
                    ("ring", w("Ring of fire", "Anel de fogo")),
                    ("blood", w("Red moon", "Lua vermelha")),
                    ("crescent", w("Earthshine", "Luz cinérea")),
                    ("earth", w("Earthrise", "Nascer da Terra")),
                    ("aurora", w("Aurora", "Aurora")),
                    ("tide", w("High tide", "Maré alta")),
                ],
            )
            .show(Show::Gallery)
            .about(w(
                "The clock and the PIN over it stay Windows' own.",
                "O relógio e o PIN por cima continuam os do Windows.",
            )),
            toggle(STRAIGHT_TO_PIN, w("Straight to the PIN", "Ir direto ao PIN"))
                .about(w(
                    "Without the picture that lifts first, also with Win + L. Asks for the administrator.",
                    "Sem a imagem que sobe antes, também no Win + L. Pede o administrador.",
                ))
                .requires(&[Requirement::Proven(STRAIGHT_TO_PIN)]),
        ],
    },
    Section {
        title: w("Widgets and converter", "Widgets e conversor"),
        icon: '\u{E71D}',
        intro: w("The widgets panel and the file converter.", "O painel de widgets e o conversor de arquivos."),
        rows: &[
            heading(w("Widgets", "Widgets")),
            toggle("widgets.enabled", w("Widgets", "Widgets")),
            toggle("widgets.win_w", w("Open with Win + W", "Abrir com Win + W")).needs(&[("widgets.enabled", "true")]),
            toggle("widgets.central", w("Wide panel with tabs", "Painel largo com abas"))
                .needs(&[("widgets.enabled", "true"), ("widgets.on_desktop", "false")])
                .about(w(
                    "It opens in the middle, below the top bar. Off, a narrow panel opens at the side.",
                    "Abre no meio, embaixo da barra. Desligado, um painel estreito abre na lateral.",
                )),
            toggle("widgets.on_desktop", w("Keep on the desktop", "Fixar na área de trabalho"))
                .needs(&[("widgets.enabled", "true")])
                .about(w(
                    "The widgets stay on the desktop, behind your windows.",
                    "Os widgets ficam na área de trabalho, atrás das janelas.",
                )),
            toggle("widgets.fahrenheit", w("Fahrenheit", "Fahrenheit")).needs(&[("widgets.enabled", "true")]),
            heading(w("Converter", "Conversor")),
            toggle("converter.enabled", w("File converter (Ctrl + drag)", "Conversor de arquivos (Ctrl + arrastar)"))
                .about(w(
                    "Hold Ctrl while dragging a file to convert it.",
                    "Segure Ctrl ao arrastar um arquivo para convertê-lo.",
                )),
        ],
    },
    Section {
        title: w("Search and clipboard", "Busca e copiados"),
        icon: '\u{E721}',
        intro: w(
            "Quick search for apps and files, and the history of what you copy.",
            "A busca rápida de apps e arquivos, e o histórico do que você copia.",
        ),
        rows: &[
            heading(w("Launcher", "Launcher")),
            toggle("launcher.web_search", w("Web search row", "Linha de busca na web")),
            toggle("launcher.recent_files", w("Recent files", "Arquivos recentes")),
            integer("launcher.max_results", w("Results shown", "Resultados exibidos"), 4.0, 12.0, 1.0),
            heading(w("Clipboard", "Área de transferência")),
            toggle("clipboard.enabled", w("Clipboard history", "Histórico da área de transferência")),
            toggle("clipboard.win_v", w("Open with Win + V", "Abrir com Win + V"))
                .needs(&[("clipboard.enabled", "true")])
                .about(w(
                    "Opens Lunar's history instead of Windows' one.",
                    "Abre o histórico do Lunar no lugar do Windows.",
                )),
            toggle("clipboard.images", w("Keep images", "Guardar imagens")).needs(&[("clipboard.enabled", "true")]),
            toggle("clipboard.persist", w("Keep after restart", "Manter após reiniciar"))
                .needs(&[("clipboard.enabled", "true")])
                .about(w(
                    "Keeps the history when you restart the PC.",
                    "Mantém o histórico quando você reinicia o PC.",
                )),
        ],
    },
    Section {
        title: w("General", "Geral"),
        icon: '\u{E713}',
        intro: w("How Lunar starts and works with Windows.", "Como o Lunar inicia e convive com o Windows."),
        rows: &[
            choice(
                "shell.language",
                w("Language", "Idioma"),
                &[
                    ("auto", w("Automatic", "Automático")),
                    ("en", w("English", "Inglês")),
                    ("pt-BR", w("Portuguese", "Português")),
                ],
            ),
            toggle("shell.start_with_windows", w("Start with Windows", "Iniciar com o Windows")),
            toggle("shell.hide_taskbar", w("Hide the Windows taskbar", "Esconder a barra do Windows")).about(w(
                "The Windows taskbar hides while Lunar runs and returns on exit.",
                "A barra do Windows some enquanto o Lunar roda e volta ao fechar.",
            )),
            toggle("shell.respect_do_not_disturb", w("Respect Do Not Disturb", "Respeitar o Não perturbe")).about(w(
                "Notifications stay quiet during Windows' Do Not Disturb.",
                "Notificações ficam quietas com o Não perturbe do Windows.",
            )),
            toggle("shell.game_mode", w("Game mode: yield the PC to games", "Modo jogo: liberar o PC para jogos"))
                .about(w(
                    "While a full-screen game runs, Lunar uses less CPU.",
                    "Com um jogo em tela cheia, o Lunar usa menos CPU.",
                )),
            choice(
                "shell.win_key",
                w("Windows key opens", "A tecla Windows abre"),
                &[
                    ("menu", w("Lunar Start", "Iniciar do Lunar")),
                    ("launcher", w("Launcher", "Launcher")),
                    ("start", w("Windows Start", "Iniciar do Windows")),
                    ("none", w("Nothing", "Nada")),
                ],
            ),
            toggle(
                "shell.alt_tab",
                w("Lunar window switcher (Alt + Tab)", "Alternador de janelas do Lunar (Alt + Tab)"),
            )
            .about(w("Off, Alt + Tab opens Windows' own.", "Desligado, o Alt + Tab abre o do Windows.")),
            toggle("shell.win_tab", w("Lunar task view (Win + Tab)", "Visão de tarefas do Lunar (Win + Tab)"))
                .about(w("Off, Win + Tab opens Windows' own.", "Desligado, o Win + Tab abre a do Windows.")),
            toggle("shell.snap", w("Lunar window snapping", "Encaixe de janelas do Lunar")).about(w(
                "Drag a window to an edge, or press Win + arrows. Off, Windows' own does it.",
                "Arraste uma janela até a borda ou use Win + setas. Desligado, fica o do Windows.",
            )),
            toggle("shell.win_r", w("Lunar run box (Win + R)", "Executar do Lunar (Win + R)"))
                .about(w("Off, Win + R opens Windows' own.", "Desligado, o Win + R abre o do Windows.")),
            toggle("shell.win_x", w("Lunar quick menu (Win + X)", "Menu rápido do Lunar (Win + X)"))
                .about(w("Off, Win + X opens Windows' own.", "Desligado, o Win + X abre o do Windows.")),
            toggle("shell.desktop_menu", w("Lunar desktop menu", "Menu da área de trabalho do Lunar")).about(w(
                "A right click on the desktop. Windows' own stays one click away.",
                "Clique direito na área de trabalho. O do Windows fica a um clique.",
            )),
            integer("shell.display", w("Monitor", "Monitor"), 0.0, 6.0, 1.0).show(Show::Monitor).about(w(
                "Which monitor shows the dock and the top bar.",
                "Em qual monitor ficam a dock e a barra superior.",
            )),
        ],
    },
];

/// Name of a top bar item in the settings app.
pub fn bar_item_label(item: BarItem) -> Words {
    match item {
        BarItem::Widgets => w("Widgets", "Widgets"),
        BarItem::Pomodoro => w("Focus timer", "Pomodoro"),
        BarItem::Stats => w("CPU and memory", "CPU e memória"),
        BarItem::Disk => w("Disk", "Disco"),
        BarItem::Tray => w("Tray icons", "Bandeja"),
        BarItem::Clock => w("Clock", "Relógio"),
        BarItem::Quick => w("Wi-Fi and volume", "Wi-Fi e volume"),
        BarItem::Notifications => w("Notifications", "Notificações"),
        BarItem::Brightness => w("Brightness", "Brilho"),
        BarItem::Weather => w("Weather", "Clima"),
        BarItem::Agenda => w("Next event", "Próximo compromisso"),
        BarItem::Clipboard => w("Clipboard", "Área de transferência"),
        BarItem::Focused => w("App in front", "App em foco"),
        BarItem::Clocks => w("World clocks", "Relógios mundiais"),
        BarItem::Eject => w("Safely remove devices", "Remover com segurança"),
        BarItem::Battery => w("Battery", "Bateria"),
    }
}

/// The menu of a top bar item, in order.
pub const BAR_EDITS: [(BarEdit, Words); 7] = [
    (BarEdit::Left, w("Move left", "Mover para a esquerda")),
    (BarEdit::Right, w("Move right", "Mover para a direita")),
    (BarEdit::Center, w("Move to the center", "Mover para o centro")),
    (BarEdit::OtherSide, w("Move to the other side", "Mover para o outro lado")),
    (BarEdit::IntoClock, w("Join to the clock", "Juntar ao relógio")),
    (BarEdit::IntoTray, BAR_TO_TRAY),
    (BarEdit::Remove, BAR_REMOVE),
];

/// The menu entry that takes an item out of the clock group.
pub const BAR_LEAVE_CLOCK: Words = w("Separate from the clock", "Separar do relógio");

/// The menu entry that keeps an item in the tray drawer.
pub const BAR_TO_TRAY: Words = w("Send to the tray", "Enviar para a bandeja");
/// The menu entry that takes an item off the bar.
pub const BAR_REMOVE: Words = w("Remove from the bar", "Remover da barra");
/// The menu entry that takes an item out of the tray drawer.
pub const BAR_LEAVE_TRAY: Words = w("Show on the bar", "Mostrar na barra");

/// Heading of the menu that adds unused items.
pub const BAR_ADD: Words = w("Add to the bar", "Adicionar à barra");
/// Shown in the add menu when every item is in use.
pub const BAR_ALL_USED: Words = w("Every item is already on the bar", "Todos os itens já estão na barra");

/// All settings as one TOML value, for reading many keys with [`lookup`].
pub fn snapshot(cfg: &Config) -> Option<Value> {
    Value::try_from(cfg).ok()
}

/// The value of `key` in a [`snapshot`].
pub fn lookup<'a>(root: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(root, |v, part| v.get(part))
}

/// The current value of `key`.
pub fn get(cfg: &Config, key: &str) -> Option<Value> {
    let root = Value::try_from(cfg).ok()?;
    lookup(&root, key).cloned()
}

/// `cfg` with `key` set to `value`, sanitized like a loaded file. Fails
/// when the key does not exist or the value does not fit it.
pub fn set(cfg: &Config, key: &str, value: Value) -> Result<Config, String> {
    let mut root = Value::try_from(cfg).map_err(|e| e.to_string())?;
    let (parents, last) = key.rsplit_once('.').map_or(("", key), |(p, l)| (p, l));
    let mut table = &mut root;
    for part in parents.split('.').filter(|p| !p.is_empty()) {
        table = table.get_mut(part).ok_or_else(|| format!("unknown setting {key}"))?;
    }
    let slot = table.as_table_mut().ok_or_else(|| format!("unknown setting {key}"))?;
    if !slot.contains_key(last) {
        return Err(format!("unknown setting {key}"));
    }
    slot.insert(last.to_string(), value);
    let mut out: Config = root.try_into().map_err(|e: toml::de::Error| e.to_string())?;
    out.sanitize();
    Ok(out)
}

/// The value one step from `current` (`up` or down), kept in range.
/// Floats are rounded to the step to avoid drift like 1.2000000001.
pub fn step(control: &Control, current: &Value, up: bool) -> Option<Value> {
    let Control::Number { min, max, step, integer } = *control else { return None };
    let now = current.as_float().or_else(|| current.as_integer().map(|i| i as f64))?;
    let next = (now + if up { step } else { -step }).clamp(min, max);
    let next = (next / step).round() * step;
    Some(if integer { Value::Integer(next.round() as i64) } else { Value::Float((next * 1000.0).round() / 1000.0) })
}

/// Text for a number: no needless decimals.
pub fn format_number(v: &Value) -> String {
    match v {
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => {
            let s = format!("{f:.2}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        other => other.to_string(),
    }
}

/// The value of a number setting as its row shows it ("120%", "1.6×").
pub fn show_number(show: Show, v: &Value, lang: Lang) -> String {
    match (show, v.as_float(), v.as_integer()) {
        (Show::Percent, Some(f), _) => format!("{}%", (f * 100.0).round()),
        (Show::Times, ..) => format!("{}×", format_number(v)),
        (Show::Monitor, _, Some(0)) => w("Main", "Principal").get(lang).to_string(),
        _ => format_number(v),
    }
}

/// How far along its range a number is, 0 to 1.
pub fn fraction(control: &Control, v: &Value) -> f64 {
    let Control::Number { min, max, .. } = *control else { return 0.0 };
    let now = v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).unwrap_or(min);
    ((now - min) / (max - min)).clamp(0.0, 1.0)
}

/// The value `fraction` of the way along a number's range, on a step.
pub fn at_fraction(control: &Control, fraction: f64) -> Option<Value> {
    let Control::Number { min, max, step, integer } = *control else { return None };
    let raw = min + (max - min) * fraction.clamp(0.0, 1.0);
    let v = ((raw / step).round() * step).clamp(min, max);
    Some(if integer { Value::Integer(v.round() as i64) } else { Value::Float((v * 1000.0).round() / 1000.0) })
}

/// The row of `key`.
pub fn row(key: &str) -> Option<&'static Row> {
    SECTIONS.iter().flat_map(|s| s.rows).find(|r| r.key == key)
}

/// Whether the setting `key` is `wanted` in a [`snapshot`].
fn is(root: &Value, key: &str, wanted: &str) -> bool {
    match lookup(root, key) {
        Some(Value::Boolean(b)) => wanted == if *b { "true" } else { "false" },
        Some(Value::String(s)) => s.eq_ignore_ascii_case(wanted),
        _ => false,
    }
}

/// What to change before `row` has an effect, in words; `None` when it
/// already has one.
pub fn missing(row: &Row, root: &Value, lang: Lang) -> Option<String> {
    let (key, wanted) = row.needs.iter().find(|(k, v)| !is(root, k, v))?;
    let other = self::row(key)?;
    let label = other.label.get(lang);
    Some(match (other.control, *wanted) {
        (Control::Choice(options), _) => {
            let option = options.iter().find(|(o, _)| o == wanted).map_or(*wanted, |(_, w)| w.get(lang));
            match lang {
                Lang::En => format!("Only with \u{201c}{label}\u{201d} set to {option}"),
                Lang::PtBr => format!("Só vale com \u{201c}{label}\u{201d} em {option}"),
            }
        }
        (_, "false") => match lang {
            Lang::En => format!("Turn off \u{201c}{label}\u{201d} to use this"),
            Lang::PtBr => format!("Desligue \u{201c}{label}\u{201d} para usar"),
        },
        _ => match lang {
            Lang::En => format!("Turn on \u{201c}{label}\u{201d} to use this"),
            Lang::PtBr => format!("Ligue \u{201c}{label}\u{201d} para usar"),
        },
    })
}

/// Why `row` cannot work on this PC, in words; `None` when it can.
pub fn unavailable(row: &Row, host: &Host, lang: Lang) -> Option<String> {
    crate::host::unavailable(row.requires, host, lang)
}

/// Lowercase without accents, for searching.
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
            c => c,
        })
        .collect()
}

/// The rows that match every word of `query`, as (section, row): by their
/// label, explanation, options or section title, in either language.
pub fn search(query: &str) -> Vec<(usize, usize)> {
    let query = plain(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (si, section) in SECTIONS.iter().enumerate() {
        let mut group = "";
        for (ri, row) in section.rows.iter().enumerate() {
            if !row.control.has_value() {
                group = row.label.en;
                continue;
            }
            let mut text = format!("{} {} {group}", section.title.en, section.title.pt);
            let mut add = |w: &Words| {
                text.push(' ');
                text.push_str(w.en);
                text.push(' ');
                text.push_str(w.pt);
            };
            add(&row.label);
            row.hint.iter().for_each(&mut add);
            if let Control::Choice(options) = row.control {
                options.iter().for_each(|(_, w)| add(w));
            }
            let text = plain(&text);
            if words.iter().all(|w| text.contains(w)) {
                found.push((si, ri));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_options_are_refused_without_one() {
        use crate::host::Edition;
        let desktop = Host { build: 19045, edition: Edition::Home, battery: false, refused: Vec::new() };
        for key in [
            "island.show_battery",
            "screensaver.on_battery",
            "wallpaper.pause_on_battery",
            "wallpaper.pause_on_battery_saver",
        ] {
            let why = unavailable(row(key).unwrap(), &desktop, Lang::PtBr);
            assert_eq!(why.as_deref(), Some("Indisponível: este PC não tem bateria."), "{key}");
        }
        assert_eq!(unavailable(row("dock.autohide").unwrap(), &desktop, Lang::PtBr), None);
    }

    /// Settings shown by earlier versions: none may disappear.
    const SHOWN: &[&str] = &[
        "shell.language",
        "shell.start_with_windows",
        "shell.hide_taskbar",
        "shell.respect_do_not_disturb",
        "shell.game_mode",
        "shell.win_key",
        "shell.alt_tab",
        "shell.win_tab",
        "shell.snap",
        "shell.win_r",
        "shell.win_x",
        "shell.desktop_menu",
        "shell.display",
        "theme.follow_windows",
        "theme.solid",
        "theme.glass",
        "theme.tint",
        "theme.accent",
        "dock.position",
        "dock.scale",
        "dock.mode",
        "dock.shape",
        "dock.icon_style",
        "dock.icon_base",
        "dock.indicator",
        "dock.highlight",
        "dock.magnification",
        "dock.labels",
        "dock.previews",
        "dock.divider",
        "dock.layout",
        "dock.stretch",
        "dock.hide_when_covered",
        "dock.autohide",
        "dock.reserve_space",
        "dock.this_display_only",
        "dock.power_button",
        "dock.trash",
        "dock.badges",
        "topbar.enabled",
        "topbar.background",
        "topbar.left",
        "topbar.center",
        "topbar.right",
        "topbar.clock_with",
        "topbar.clock_with_hover",
        "topbar.clock_hours",
        "topbar.show_seconds",
        "topbar.clock_weekday",
        "topbar.clock_day",
        "topbar.clock_month",
        "topbar.clock_year",
        "topbar.clock_long_names",
        "topbar.show_cpu",
        "topbar.show_ram",
        "topbar.stats_graph",
        "topbar.tray_icons",
        "topbar.tray_drawer",
        "topbar.tray_reveal",
        "island.enabled",
        "island.show_media",
        "island.media_place",
        "island.around_clock",
        "island.names_always",
        "island.lyrics",
        "island.show_notifications",
        "island.replace_banners",
        "start.style",
        "start.tint",
        "start.tint_opacity",
        "start.recommended",
        "start.show_dock",
        "launcher.web_search",
        "launcher.recent_files",
        "launcher.max_results",
        "clipboard.enabled",
        "clipboard.win_v",
        "clipboard.images",
        "clipboard.persist",
        "wallpaper.enabled",
        "wallpaper.style",
        "wallpaper.speed",
        "wallpaper.fit",
        "wallpaper.pause_when_covered",
        "wallpaper.pause_on_battery_saver",
        "wallpaper.pause_on_battery",
        "wallpaper.optimize",
        "screensaver.enabled",
        "screensaver.style",
        "screensaver.try",
        "screensaver.minutes",
        "screensaver.lock",
        "screensaver.on_battery",
        "lockscreen.picture",
        "lockscreen.straight_to_pin",
        "widgets.enabled",
        "widgets.win_w",
        "widgets.central",
        "widgets.on_desktop",
        "widgets.fahrenheit",
        "converter.enabled",
    ];

    #[test]
    fn no_setting_was_lost_or_doubled() {
        let mut keys: Vec<&str> =
            SECTIONS.iter().flat_map(|s| s.rows).map(|r| r.key).filter(|k| !k.is_empty()).collect();
        for key in SHOWN {
            assert!(keys.contains(key), "{key} is no longer in the settings");
        }
        let all = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), all, "a setting shows twice");
    }

    #[test]
    fn needs_name_real_settings_and_values() {
        let cfg = Config::default();
        for row in SECTIONS.iter().flat_map(|s| s.rows) {
            for (key, value) in row.needs {
                let other = super::row(key).unwrap_or_else(|| panic!("{}: needs unknown {key}", row.key));
                match other.control {
                    Control::Toggle => assert!(["true", "false"].contains(value), "{} needs {key}={value}", row.key),
                    Control::Choice(options) => assert!(options.iter().any(|(o, _)| o == value), "{key}={value}"),
                    _ => panic!("{}: {key} cannot be needed", row.key),
                }
            }
        }
        let root = snapshot(&cfg).unwrap();
        let glass = super::row("theme.glass").unwrap();
        assert_eq!(missing(glass, &root, Lang::En), None);
        let solid = snapshot(&set(&cfg, "theme.solid", Value::Boolean(true)).unwrap()).unwrap();
        let why = missing(glass, &solid, Lang::PtBr).unwrap();
        assert!(why.starts_with("Desligue") && why.contains("Superfícies sólidas"), "{why}");
    }

    #[test]
    fn numbers_read_naturally_and_sliders_land_on_steps() {
        assert_eq!(show_number(Show::Percent, &Value::Float(1.2), Lang::En), "120%");
        assert_eq!(show_number(Show::Times, &Value::Float(1.6), Lang::En), "1.6×");
        assert_eq!(show_number(Show::Monitor, &Value::Integer(0), Lang::PtBr), "Principal");
        for row in SECTIONS.iter().flat_map(|s| s.rows).filter(|r| matches!(r.control, Control::Number { .. })) {
            let (lo, hi) = (at_fraction(&row.control, 0.0).unwrap(), at_fraction(&row.control, 1.0).unwrap());
            assert_eq!((fraction(&row.control, &lo), fraction(&row.control, &hi)), (0.0, 1.0), "{}", row.key);
            // The whole range is accepted as it is.
            for v in [lo, hi] {
                let cfg = set(&Config::default(), row.key, v.clone()).unwrap();
                let read = get(&cfg, row.key).unwrap();
                assert_eq!(format_number(&read), format_number(&v), "{}", row.key);
            }
        }
    }

    #[test]
    fn search_finds_rows_without_accents_and_in_both_languages() {
        let keys = |q: &str| -> Vec<&str> { search(q).iter().map(|&(s, r)| SECTIONS[s].rows[r].key).collect() };
        assert!(keys("relogio").contains(&"topbar.show_seconds"));
        assert!(keys("LIXEIRA").contains(&"dock.trash"));
        assert!(keys("eclipse").contains(&"theme.look") && keys("eclipse").contains(&"wallpaper.style"));
        assert!(keys("recycle").contains(&"dock.trash"));
        assert!(keys("  ").is_empty() && keys("zzzz").is_empty());
    }

    #[test]
    fn every_row_points_at_a_real_setting_of_the_right_type() {
        let cfg = Config::default();
        for section in SECTIONS {
            for row in section.rows.iter().filter(|r| r.control.has_value()) {
                let v = get(&cfg, row.key).unwrap_or_else(|| panic!("missing {}", row.key));
                match row.control {
                    Control::Toggle => assert!(v.is_bool(), "{} is not a bool", row.key),
                    Control::Order => assert!(v.is_array(), "{} is not a list", row.key),
                    Control::Number { integer, .. } => {
                        assert!(if integer { v.is_integer() } else { v.is_float() }, "{} number type", row.key)
                    }
                    Control::Heading | Control::BarPreview | Control::Action(_) => {}
                    Control::Choice(options) => {
                        let s = v.as_str().unwrap_or_else(|| panic!("{} is not text", row.key));
                        assert!(options.iter().any(|(o, _)| *o == s), "{}: default {s} not offered", row.key);
                        for (o, _) in options {
                            set(&cfg, row.key, Value::String(o.to_string()))
                                .unwrap_or_else(|e| panic!("{} = {o}: {e}", row.key));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn set_changes_one_value_and_sanitizes() {
        let cfg = Config::default();
        let out = set(&cfg, "dock.autohide", Value::Boolean(true)).unwrap();
        assert!(out.dock.autohide);
        assert_eq!(out.dock.icon_size, cfg.dock.icon_size);
        let out = set(&cfg, "theme.glass", Value::Float(9.0)).unwrap();
        assert_eq!(out.theme.glass, 2.0);
        assert!(set(&cfg, "dock.nope", Value::Boolean(true)).is_err());
        assert!(set(&cfg, "dock.autohide", Value::String("x".into())).is_err());
    }

    #[test]
    fn steps_stay_in_range_without_drift() {
        let c = Control::Number { min: 0.5, max: 2.0, step: 0.1, integer: false };
        let mut v = Value::Float(1.0);
        for _ in 0..3 {
            v = step(&c, &v, true).unwrap();
        }
        assert_eq!(v, Value::Float(1.3));
        assert_eq!(step(&c, &Value::Float(2.0), true), Some(Value::Float(2.0)));
        let i = Control::Number { min: 0.0, max: 6.0, step: 1.0, integer: true };
        assert_eq!(step(&i, &Value::Integer(0), false), Some(Value::Integer(0)));
        assert_eq!(format_number(&Value::Float(1.30)), "1.3");
        assert_eq!(format_number(&Value::Float(2.0)), "2");
    }
}
