//! Windows' administration tools (Disk Management, Device Manager, Services
//! and the like). The "All apps" folder leaves most of them out, so they are
//! listed here, with names and search words in English and Portuguese.

use crate::i18n::Lang;
use crate::launcher::{app_file, fold, AppFile};

/// `FOLDERID_System` and `FOLDERID_Windows`, as "All apps" ids carry them.
const SYSTEM32: u128 = 0x1AC14E77_02E7_4E5D_B744_2EB1AE5198B7;
const WINDOWS: u128 = 0xF38BF404_1D43_42F2_9305_67DE0B28FC23;

struct Tool {
    /// Path inside the Windows folder.
    file: &'static str,
    en: &'static str,
    pt: &'static str,
    /// Other words people type for it, without accents.
    words: &'static str,
}

const fn tool(file: &'static str, en: &'static str, pt: &'static str, words: &'static str) -> Tool {
    Tool { file, en, pt, words }
}

const TOOLS: &[Tool] = &[
    tool(
        r"System32\diskmgmt.msc",
        "Disk Management",
        "Gerenciamento de Disco",
        "gerenciador de discos disk manager partition particao particionar format formatar volume unidade drive letter letra",
    ),
    tool(
        r"System32\devmgmt.msc",
        "Device Manager",
        "Gerenciador de Dispositivos",
        "gerenciamento de dispositivos drivers hardware",
    ),
    tool(
        r"System32\compmgmt.msc",
        "Computer Management",
        "Gerenciamento do Computador",
        "gerenciador do computador administrative tools ferramentas administrativas",
    ),
    tool(r"System32\services.msc", "Services", "Serviços", "servicos do windows service"),
    tool(r"System32\eventvwr.msc", "Event Viewer", "Visualizador de Eventos", "logs registros erros errors"),
    tool(r"System32\taskschd.msc", "Task Scheduler", "Agendador de Tarefas", "scheduled tasks tarefas agendadas"),
    tool(
        "regedit.exe",
        "Registry Editor",
        "Editor do Registro",
        "editor de registro regedit32 chaves keys",
    ),
    tool(
        r"System32\gpedit.msc",
        "Local Group Policy Editor",
        "Editor de Política de Grupo Local",
        "gpo policies politicas diretiva",
    ),
    tool(
        r"System32\secpol.msc",
        "Local Security Policy",
        "Política de Segurança Local",
        "policies politicas diretiva",
    ),
    tool(
        r"System32\lusrmgr.msc",
        "Local Users and Groups",
        "Usuários e Grupos Locais",
        "contas accounts administrador administrator",
    ),
    tool(
        r"System32\WF.msc",
        "Windows Defender Firewall with Advanced Security",
        "Windows Defender Firewall com Segurança Avançada",
        "regras rules portas ports",
    ),
    tool(r"System32\fsmgmt.msc", "Shared Folders", "Pastas Compartilhadas", "shares compartilhamentos sessions"),
    tool(
        r"System32\certmgr.msc",
        "User Certificates",
        "Certificados do Usuário",
        "certificate manager gerenciador de certificados",
    ),
    tool(r"System32\printmanagement.msc", "Print Management", "Gerenciamento de Impressão", "printers impressoras"),
    tool(r"System32\msconfig.exe", "System Configuration", "Configuração do Sistema", "boot inicializacao safe mode modo de seguranca"),
    tool(r"System32\msinfo32.exe", "System Information", "Informações do Sistema", "hardware specs especificacoes bios"),
    tool(r"System32\resmon.exe", "Resource Monitor", "Monitor de Recursos", "cpu memory memoria disk disco network rede"),
    tool(r"System32\perfmon.exe", "Performance Monitor", "Monitor de Desempenho", "performance counters contadores"),
    tool(r"System32\cleanmgr.exe", "Disk Cleanup", "Limpeza de Disco", "limpar temporary files arquivos temporarios"),
    tool(
        r"System32\dfrgui.exe",
        "Defragment and Optimize Drives",
        "Desfragmentar e Otimizar Unidades",
        "desfragmentador de disco defrag trim ssd",
    ),
    tool(
        r"System32\mdsched.exe",
        "Windows Memory Diagnostic",
        "Diagnóstico de Memória do Windows",
        "ram test teste",
    ),
    tool(
        r"System32\rstrui.exe",
        "System Restore",
        "Restauração do Sistema",
        "restaurar restore point ponto de restauracao",
    ),
    tool(
        r"System32\SystemPropertiesProtection.exe",
        "Create a restore point",
        "Criar ponto de restauração",
        "system protection protecao do sistema",
    ),
    tool(
        r"System32\SystemPropertiesAdvanced.exe",
        "Advanced system settings",
        "Configurações avançadas do sistema",
        "environment variables variaveis de ambiente path system properties propriedades do sistema desempenho",
    ),
    tool(
        r"System32\OptionalFeatures.exe",
        "Turn Windows features on or off",
        "Ativar ou desativar recursos do Windows",
        "optional features recursos opcionais hyper-v wsl sandbox net framework",
    ),
    tool(
        r"System32\appwiz.cpl",
        "Programs and Features",
        "Programas e Recursos",
        "uninstall desinstalar remover programas add remove programs",
    ),
    tool(
        r"System32\ncpa.cpl",
        "Network Connections",
        "Conexões de Rede",
        "adapter adaptador de rede ethernet ip dns wi-fi",
    ),
    tool(r"System32\powercfg.cpl", "Power Options", "Opções de Energia", "power plan plano de energia"),
    tool(
        r"System32\mmsys.cpl",
        "Sound devices (classic)",
        "Dispositivos de som (clássico)",
        "playback recording reproducao gravacao audio microfone",
    ),
    tool(r"System32\inetcpl.cpl", "Internet Options", "Opções da Internet", "proxy internet properties propriedades"),
    tool(r"System32\firewall.cpl", "Windows Defender Firewall", "Firewall do Windows Defender", "permitir allow app"),
    tool(r"System32\cmd.exe", "Command Prompt", "Prompt de Comando", "terminal console dos"),
    tool(
        r"System32\WindowsPowerShell\v1.0\powershell.exe",
        "Windows PowerShell",
        "Windows PowerShell",
        "terminal console script",
    ),
    tool(r"System32\charmap.exe", "Character Map", "Mapa de Caracteres", "symbols simbolos special especiais"),
    tool(r"System32\dxdiag.exe", "DirectX Diagnostic Tool", "Ferramenta de Diagnóstico do DirectX", "gpu video placa"),
    tool(r"System32\winver.exe", "About Windows", "Sobre o Windows", "version versao build"),
];

/// One tool, ready to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsTool {
    pub name: String,
    /// Full path of its file.
    pub target: String,
    /// Extra words that find it: the name in the other language, synonyms
    /// and the file name ("diskmgmt.msc").
    pub keywords: String,
}

/// The tools under `windows_dir` that `exists` finds (some come only with
/// certain editions of Windows), leaving out those `apps`, as (name, target)
/// of "All apps", already has.
pub fn windows_tools(
    lang: Lang,
    windows_dir: &str,
    apps: &[(&str, &str)],
    exists: impl Fn(&str) -> bool,
) -> Vec<WindowsTool> {
    let dir = windows_dir.trim_end_matches('\\');
    let app_names: Vec<String> = apps.iter().map(|(name, _)| fold(name)).collect();
    let app_paths: Vec<String> = apps
        .iter()
        .filter_map(|(_, target)| match app_file(target) {
            AppFile::Path(p) => Some(p),
            AppFile::InKnownFolder(SYSTEM32, rest) => Some(format!(r"{dir}\System32\{rest}")),
            AppFile::InKnownFolder(WINDOWS, rest) => Some(format!(r"{dir}\{rest}")),
            _ => None,
        })
        .collect();
    TOOLS
        .iter()
        .filter_map(|t| {
            let target = format!(r"{dir}\{}", t.file);
            let listed = app_paths.iter().any(|p| p.eq_ignore_ascii_case(&target))
                || [t.en, t.pt].iter().any(|n| app_names.contains(&fold(n)));
            if listed || !exists(&target) {
                return None;
            }
            let (name, other) = match lang {
                Lang::En => (t.en, t.pt),
                Lang::PtBr => (t.pt, t.en),
            };
            let file = t.file.rsplit('\\').next().unwrap_or(t.file);
            Some(WindowsTool { name: name.into(), target, keywords: format!("{file} {other} {}", t.words) })
        })
        .collect()
}

/// Whether `path` is one of these tools: part of Windows, so there is
/// nothing to uninstall.
pub fn is_windows_tool(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    TOOLS.iter().any(|t| path.ends_with(&format!(r"\windows\{}", t.file.to_ascii_lowercase())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::{parse_query, search, settings_entries, Entry, History, Kind};

    const DIR: &str = r"C:\Windows";

    fn all(lang: Lang) -> Vec<WindowsTool> {
        windows_tools(lang, DIR, &[], |_| true)
    }

    /// Target of the first result for `query`, among the tools and the
    /// settings pages, as the launcher ranks them.
    fn first(lang: Lang, query: &str) -> String {
        let mut entries: Vec<Entry> = all(lang)
            .into_iter()
            .map(|t| Entry {
                kind: Kind::Apps,
                name: t.name,
                target: t.target,
                subtitle: String::new(),
                keywords: t.keywords,
            })
            .collect();
        entries.extend(settings_entries(lang));
        let hits = search(&entries, &parse_query(query), &Kind::SEARCH, &History::default(), 5);
        hits.first().map(|h| entries[h.index].target.clone()).unwrap_or_default()
    }

    #[test]
    fn disk_management_is_found_however_it_is_typed() {
        for lang in [Lang::En, Lang::PtBr] {
            for query in [
                "Gerenciamento de Disco",
                "gerenciamento de disco",
                "gerenciador de disco",
                "Disk Management",
                "diskmgmt",
                "diskmgmt.msc",
                "partição",
            ] {
                assert_eq!(first(lang, query), r"C:\Windows\System32\diskmgmt.msc", "{query} in {lang:?}");
            }
        }
    }

    #[test]
    fn common_tools_are_found_by_name() {
        for (query, file) in [
            ("gerenciador de dispositivos", r"System32\devmgmt.msc"),
            ("serviços", r"System32\services.msc"),
            ("visualizador de eventos", r"System32\eventvwr.msc"),
            ("agendador", r"System32\taskschd.msc"),
            ("regedit", "regedit.exe"),
            ("msconfig", r"System32\msconfig.exe"),
            ("limpeza de disco", r"System32\cleanmgr.exe"),
            ("variaveis de ambiente", r"System32\SystemPropertiesAdvanced.exe"),
            ("ncpa.cpl", r"System32\ncpa.cpl"),
            ("cmd", r"System32\cmd.exe"),
        ] {
            assert_eq!(first(Lang::PtBr, query), format!(r"{DIR}\{file}"), "{query}");
        }
    }

    #[test]
    fn settings_pages_keep_their_place() {
        assert_eq!(first(Lang::PtBr, "armazenamento"), "ms-settings:storagesense");
        assert_eq!(first(Lang::PtBr, "som"), "ms-settings:sound");
        assert_eq!(first(Lang::PtBr, "gerenciador de tarefas"), "taskmgr.exe");
        assert_eq!(first(Lang::En, "windows update"), "ms-settings:windowsupdate");
    }

    #[test]
    fn tools_all_apps_already_has_are_not_repeated() {
        let apps = [
            ("Prompt", r"shell:AppsFolder\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe"),
            ("Registro", r"shell:AppsFolder\{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe"),
            ("Servicos", r"shell:AppsFolder\Microsoft.AutoGenerated.{0D9C8F2B-7E11-4A5C-9A35-3C1B5E0F9A10}"),
        ];
        let tools = windows_tools(Lang::En, r"C:\WINDOWS\", &apps, |_| true);
        assert_eq!(tools.len(), TOOLS.len() - 3);
        assert!(!tools.iter().any(|t| ["Command Prompt", "Registry Editor", "Services"].contains(&t.name.as_str())));
    }

    #[test]
    fn tools_this_windows_lacks_are_left_out() {
        let tools = windows_tools(Lang::En, DIR, &[], |p| !p.ends_with("gpedit.msc"));
        assert_eq!(tools.len(), TOOLS.len() - 1);
    }

    #[test]
    fn tools_are_recognized_by_path() {
        assert!(is_windows_tool(r"c:\WINDOWS\system32\DISKMGMT.msc"));
        assert!(is_windows_tool(r"C:\Windows\regedit.exe"));
        assert!(!is_windows_tool(r"D:\Tools\regedit.exe"));
        assert!(!is_windows_tool("ms-settings:display"));
    }
}
