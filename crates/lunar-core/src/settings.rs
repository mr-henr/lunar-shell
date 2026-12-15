//! The settings app's model: which options it shows, how, and in which
//! words. Values are read and written by key path (`"dock.autohide"`)
//! through the TOML form of [`Config`], so the app needs no code per
//! option, and every change goes through the same sanitizing as a file
//! edited by hand.

use crate::config::{BarEdit, BarItem, Config};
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
}

#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub key: &'static str,
    pub label: Words,
    pub control: Control,
}

#[derive(Debug, Clone, Copy)]
pub struct Section {
    pub title: Words,
    pub rows: &'static [Row],
}

const fn toggle(key: &'static str, label: Words) -> Row {
    Row { key, label, control: Control::Toggle }
}

const fn number(key: &'static str, label: Words, min: f64, max: f64, step: f64) -> Row {
    Row { key, label, control: Control::Number { min, max, step, integer: false } }
}

const fn integer(key: &'static str, label: Words, min: f64, max: f64, step: f64) -> Row {
    Row { key, label, control: Control::Number { min, max, step, integer: true } }
}

const fn order(key: &'static str, label: Words) -> Row {
    Row { key, label, control: Control::Order }
}

const fn choice(key: &'static str, label: Words, options: &'static [(&'static str, Words)]) -> Row {
    Row { key, label, control: Control::Choice(options) }
}

/// Every section of the settings app, in order. Options that take free
/// text (paths, colors, lists) stay in `config.toml`, opened from the app.
pub const SECTIONS: &[Section] = &[
    Section {
        title: w("General", "Geral"),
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
            toggle("shell.hide_taskbar", w("Hide the Windows taskbar", "Esconder a barra do Windows")),
            toggle("shell.respect_do_not_disturb", w("Respect Do Not Disturb", "Respeitar o Não incomodar")),
            toggle("shell.game_mode", w("Game mode: yield the PC to games", "Modo jogo: liberar o PC para jogos")),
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
            integer("shell.display", w("Monitor (0 = main)", "Monitor (0 = principal)"), 0.0, 6.0, 1.0),
        ],
    },
    Section {
        title: w("Appearance", "Aparência"),
        rows: &[
            toggle("theme.follow_windows", w("Integrated with Windows", "Integrado ao Windows")),
            toggle("theme.solid", w("Solid surfaces (no glass)", "Superfícies sólidas (sem vidro)")),
            number("theme.glass", w("Glass strength", "Intensidade do vidro"), 0.2, 2.0, 0.1),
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
            ),
            choice(
                "theme.accent",
                w("Accent color", "Cor de destaque"),
                &[
                    ("auto", w("Windows", "Windows")),
                    ("#4C8DFF", w("Blue", "Azul")),
                    ("#8E6CFF", w("Violet", "Violeta")),
                    ("#2BB673", w("Green", "Verde")),
                    ("#FF8A3D", w("Orange", "Laranja")),
                    ("#FF4F7B", w("Pink", "Rosa")),
                ],
            ),
        ],
    },
    Section {
        title: w("Dock", "Dock"),
        rows: &[
            choice(
                "dock.position",
                w("Position", "Posição"),
                &[
                    ("bottom", w("Bottom", "Embaixo")),
                    ("left", w("Left", "Esquerda")),
                    ("right", w("Right", "Direita")),
                ],
            ),
            number("dock.scale", w("Size", "Tamanho"), 0.5, 2.0, 0.1),
            choice(
                "dock.mode",
                w("Placement", "Posicionamento"),
                &[("floating", w("Floating", "Flutuante")), ("attached", w("Attached", "Colada"))],
            ),
            choice(
                "dock.shape",
                w("Shape", "Formato"),
                &[
                    ("pill", w("Pill", "Pílula")),
                    ("rounded", w("Rounded", "Arredondado")),
                    ("square", w("Square", "Quadrado")),
                ],
            ),
            choice(
                "dock.indicator",
                w("Running apps", "Apps abertos"),
                &[("dot", w("Dot", "Ponto")), ("line", w("Line", "Traço"))],
            ),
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
            ),
            number("dock.magnification", w("Magnification", "Ampliação"), 1.0, 3.0, 0.1),
            toggle("dock.labels", w("App names on hover", "Nome do app ao passar o mouse")),
            toggle("dock.previews", w("Window previews", "Miniaturas das janelas")),
            toggle("dock.divider", w("Divider", "Separador")),
            choice(
                "dock.layout",
                w("Layout", "Layout"),
                &[
                    ("lunar", w("Lunar", "Lunar")),
                    ("windows10", w("Windows 10", "Windows 10")),
                    ("windows10-centered", w("Win 10 centered", "Win 10 centralizado")),
                    ("windows11", w("Windows 11", "Windows 11")),
                ],
            ),
            toggle("dock.stretch", w("Full-width bar", "Barra na largura toda")),
            toggle("dock.hide_when_covered", w("Hide when a window covers it", "Esconder quando uma janela cobrir")),
            toggle("dock.autohide", w("Always hide automatically", "Sempre esconder automaticamente")),
            toggle("dock.reserve_space", w("Reserve screen space", "Reservar espaço na tela")),
            toggle("dock.this_display_only", w("Only windows on this monitor", "Só janelas deste monitor")),
            toggle("dock.power_button", w("Windows button with power options", "Botão Windows com opções de energia")),
            toggle("dock.trash", w("Recycle Bin at the end", "Lixeira no fim")),
            toggle("dock.badges", w("Notification counts on icons", "Contador de notificações nos ícones")),
        ],
    },
    Section {
        title: w("Top bar and island", "Barra e ilha"),
        rows: &[
            toggle("topbar.enabled", w("Top bar", "Barra superior")),
            order("topbar.left", w("Left side", "Lado esquerdo")),
            order("topbar.center", w("Center (beside the island)", "Centro (junto da ilha)")),
            order("topbar.right", w("Right side", "Lado direito")),
            choice(
                "topbar.clock_hours",
                w("Clock hours", "Horas do relógio"),
                &[("24", w("24 hours", "24 horas")), ("12", w("12 hours (AM/PM)", "12 horas (AM/PM)"))],
            ),
            toggle("topbar.show_seconds", w("Seconds on the clock", "Segundos no relógio")),
            toggle("topbar.clock_weekday", w("Weekday on the clock", "Dia da semana no relógio")),
            toggle("topbar.clock_day", w("Day on the clock", "Dia no relógio")),
            toggle("topbar.clock_month", w("Month on the clock", "Mês no relógio")),
            toggle("topbar.clock_year", w("Year on the clock", "Ano no relógio")),
            toggle("topbar.clock_long_names", w("Weekday and month in full", "Dia da semana e mês por extenso")),
            toggle("topbar.show_cpu", w("CPU usage", "Uso de CPU")),
            toggle("topbar.show_ram", w("Memory usage", "Uso de memória")),
            toggle("topbar.stats_graph", w("Graphs beside CPU and memory", "Gráficos ao lado de CPU e memória")),
            toggle("topbar.background", w("Bar background (glass)", "Fundo da barra (vidro)")),
            toggle("topbar.tray_icons", w("App icons (tray)", "Ícones dos apps (bandeja)")),
            toggle("topbar.tray_drawer", w("Tray drawer (arrow)", "Gaveta da bandeja (seta)")),
            toggle(
                "topbar.tray_reveal",
                w("Show changed drawer icons for a moment", "Mostrar por instantes ícones da gaveta que mudam"),
            ),
            toggle("island.enabled", w("Dynamic island", "Ilha dinâmica")),
            toggle("island.show_media", w("Now playing", "Tocando agora")),
            choice(
                "island.media_place",
                w("Now playing shows in", "Tocando agora aparece em"),
                &[
                    ("bar", w("Top bar", "Barra superior")),
                    ("widgets", w("Widgets", "Widgets")),
                    ("both", w("Both", "Os dois")),
                ],
            ),
            toggle("island.lyrics", w("Synced lyrics (LRCLIB)", "Letras sincronizadas (LRCLIB)")),
            toggle("island.show_notifications", w("Notifications", "Notificações")),
            toggle(
                "island.replace_banners",
                w("Only the island shows notifications", "Só a ilha mostra as notificações"),
            ),
        ],
    },
    Section {
        title: w("Start menu", "Menu Iniciar"),
        rows: &[
            choice(
                "start.style",
                w("Look", "Visual"),
                &[
                    ("orbit", w("Orbit", "Órbita")),
                    ("phases", w("Phases", "Fases")),
                    ("bismuth", w("Bismuth", "Bismuth")),
                ],
            ),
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
            ),
            number(
                "start.tint_opacity",
                w("Glass opacity (own color)", "Opacidade do vidro (cor própria)"),
                0.15,
                1.0,
                0.05,
            ),
            toggle("start.recommended", w("Recent files (Continue)", "Arquivos recentes (Continuar)")),
            toggle("start.show_dock", w("Show the dock with the menu", "Mostrar a dock junto com o menu")),
        ],
    },
    Section {
        title: w("Launcher and clipboard", "Launcher e área de transferência"),
        rows: &[
            toggle("launcher.web_search", w("Web search row", "Linha de busca na web")),
            toggle("launcher.recent_files", w("Recent files", "Arquivos recentes")),
            integer("launcher.max_results", w("Results shown", "Resultados exibidos"), 4.0, 12.0, 1.0),
            toggle("clipboard.enabled", w("Clipboard history", "Histórico da área de transferência")),
            toggle("clipboard.win_v", w("Open with Win + V", "Abrir com Win + V")),
            toggle("clipboard.images", w("Keep images", "Guardar imagens")),
            toggle("clipboard.persist", w("Keep after restart", "Manter após reiniciar")),
        ],
    },
    Section {
        title: w("Wallpaper", "Papel de parede"),
        rows: &[
            toggle("wallpaper.enabled", w("Live wallpaper", "Papel de parede animado")),
            choice(
                "wallpaper.style",
                w("Style", "Estilo"),
                &[
                    ("video", w("Video", "Vídeo")),
                    ("aurora", w("Aurora", "Aurora")),
                    ("gradient", w("Gradient", "Gradiente")),
                ],
            ),
            number("wallpaper.speed", w("Animation speed", "Velocidade da animação"), 0.25, 4.0, 0.25),
            choice(
                "wallpaper.fit",
                w("Fit", "Ajuste"),
                &[
                    ("fill", w("Fill", "Preencher")),
                    ("fit", w("Fit", "Ajustar")),
                    ("stretch", w("Stretch", "Esticar")),
                    ("center", w("Center", "Centralizar")),
                ],
            ),
            toggle("wallpaper.pause_when_covered", w("Pause when covered", "Pausar quando coberto")),
            toggle("wallpaper.pause_on_battery_saver", w("Pause on battery saver", "Pausar na economia de bateria")),
            toggle("wallpaper.pause_on_battery", w("Pause on battery", "Pausar na bateria")),
            toggle("wallpaper.optimize", w("Light copy of heavy videos", "Cópia leve de vídeos pesados")),
        ],
    },
    Section {
        title: w("Widgets and converter", "Widgets e conversor"),
        rows: &[
            toggle("widgets.enabled", w("Widgets", "Widgets")),
            toggle("widgets.win_w", w("Open with Win + W", "Abrir com Win + W")),
            toggle("widgets.on_desktop", w("Keep on the desktop", "Fixar na área de trabalho")),
            toggle("widgets.fahrenheit", w("Fahrenheit", "Fahrenheit")),
            toggle("converter.enabled", w("File converter (Ctrl + drag)", "Conversor de arquivos (Ctrl + arrastar)")),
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
    }
}

/// The menu of a top bar item, in order.
pub const BAR_EDITS: [(BarEdit, Words); 5] = [
    (BarEdit::Left, w("Move left", "Mover para a esquerda")),
    (BarEdit::Right, w("Move right", "Mover para a direita")),
    (BarEdit::Center, w("Move to the center", "Mover para o centro")),
    (BarEdit::OtherSide, w("Move to the other side", "Mover para o outro lado")),
    (BarEdit::Remove, w("Remove from the bar", "Remover da barra")),
];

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_points_at_a_real_setting_of_the_right_type() {
        let cfg = Config::default();
        for section in SECTIONS {
            for row in section.rows {
                let v = get(&cfg, row.key).unwrap_or_else(|| panic!("missing {}", row.key));
                match row.control {
                    Control::Toggle => assert!(v.is_bool(), "{} is not a bool", row.key),
                    Control::Order => assert!(v.is_array(), "{} is not a list", row.key),
                    Control::Number { integer, .. } => {
                        assert!(if integer { v.is_integer() } else { v.is_float() }, "{} number type", row.key)
                    }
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
