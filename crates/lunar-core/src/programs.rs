//! Which pin of the dock an open window belongs to.
//!
//! A pin and a window name the same app in different ways. An app pinned
//! from the Start menu is `shell:AppsFolder\<AppUserModelID>`, a shortcut
//! may start a launcher, and a program that updates itself moves to a new
//! folder; the window only tells the file it runs from and, sometimes, an
//! AppUserModelID of its own. Each pin is therefore compared together with
//! the programs it starts.

use crate::config::{package_family, PinnedApp};

/// Programs that run whatever their arguments say: a shortcut to one of
/// them with arguments is an app of its own, not the program.
const HOSTS: [&str; 16] = [
    "cmd.exe",
    "conhost.exe",
    "cscript.exe",
    "explorer.exe",
    "java.exe",
    "javaw.exe",
    "mmc.exe",
    "msiexec.exe",
    "mshta.exe",
    "powershell.exe",
    "pwsh.exe",
    "python.exe",
    "pythonw.exe",
    "rundll32.exe",
    "wscript.exe",
    "wt.exe",
];

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Whether a folder is named by a version: `1.2.3`, `v1.2` or the
/// `app-1.2.3` of apps that install with Squirrel (Discord, Slack).
fn is_version(folder: &str) -> bool {
    let number = folder.strip_prefix("app-").or_else(|| folder.strip_prefix('v')).unwrap_or(folder);
    number.starts_with(|c: char| c.is_ascii_digit())
        && number.contains('.')
        && number.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
}

/// Whether two executable paths are the same program, letter case ignored,
/// even when they are in folders named by different versions, or one is the
/// starter beside those folders (`Discord\Discord.exe` starts
/// `Discord\app-1.0.9275\Discord.exe`).
pub fn same_program(a: &str, b: &str) -> bool {
    let (a, b) = (a.replace('/', "\\").to_lowercase(), b.replace('/', "\\").to_lowercase());
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    if let (Some(x), Some(y)) = (package_family(&a), package_family(&b)) {
        return x == y && file_name(&a) == file_name(&b);
    }
    let folders = |path: &str| -> Vec<String> {
        let parts: Vec<&str> = path.split('\\').collect();
        let last = parts.len() - 1;
        parts.iter().enumerate().filter(|(i, p)| *i == last || !is_version(p)).map(|(_, p)| p.to_string()).collect()
    };
    folders(&a) == folders(&b)
}

/// The program whose windows belong to a shortcut to `target` with `args`.
/// None when the shortcut opens something else inside a shared program: a
/// web app of a browser, or a script.
pub fn started_program(target: &str, args: &str) -> Option<String> {
    let args = args.trim();
    let target = target.trim().trim_matches('"').replace('/', "\\");
    if target.is_empty() {
        return None;
    }
    if args.is_empty() {
        return Some(target);
    }
    let lower = args.to_ascii_lowercase();
    let file = file_name(&target).to_ascii_lowercase();
    // Squirrel: `Update.exe --processStart Discord.exe` starts the copy in
    // the newest `app-<version>` folder beside it.
    const START: &str = "--processstart";
    if let Some(at) = lower.find(START) {
        let rest = args[at + START.len()..].trim_start_matches([' ', '=']);
        let exe = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => rest.split_whitespace().next(),
        };
        let dir = &target[..target.len() - file.len()];
        return exe.filter(|e| !e.is_empty()).map(|e| format!("{dir}{e}"));
    }
    let own_app = lower.split_whitespace().any(|a| a.starts_with("--app=") || a.starts_with("--app-id="));
    (!own_app && !HOSTS.contains(&file.as_str())).then_some(target)
}

/// The key of the pin a window belongs to. `pins` holds each pin's key with
/// the pin itself and with every program it starts, in dock order.
///
/// A pin of the window's own app id (a web app, say) wins over a pin of the
/// program that hosts it, and the exact program over another version of it.
pub fn pin_of_window<'a>(pins: &'a [(String, PinnedApp)], app_key: &str, app_id: Option<&str>) -> Option<&'a str> {
    let find = |test: &dyn Fn(&PinnedApp) -> bool| pins.iter().find(|(_, p)| test(p)).map(|(k, _)| k.as_str());
    app_id
        .and_then(|id| find(&|p| p.matches_window("", Some(id))))
        .or_else(|| find(&|p| p.matches_window(app_key, app_id)))
        .or_else(|| find(&|p| same_program(&p.path, app_key)))
}

/// What to pin for an open app: a packaged app by its AppUserModelID, as
/// its folder changes name with every update, and any other by its program.
pub fn lasting_target(exe_path: &str, app_id: Option<&str>) -> String {
    match app_id {
        Some(id) if id.contains('!') && package_family(exe_path).is_some() => format!("shell:AppsFolder\\{id}"),
        _ => exe_path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins with the programs they start, as the dock lists them.
    fn pins(list: &[(&str, Option<&str>)]) -> Vec<(String, PinnedApp)> {
        let app = |path: &str| PinnedApp { path: path.into(), args: None, name: None };
        list.iter()
            .flat_map(|(path, starts)| {
                let key = path.to_lowercase();
                std::iter::once((key.clone(), app(path))).chain(starts.map(|s| (key.clone(), app(s))))
            })
            .collect()
    }

    #[test]
    fn a_classic_app_pinned_from_the_start_menu_owns_its_windows() {
        const CODE: &str = r"C:\Users\ana\AppData\Local\Programs\Microsoft VS Code\Code.exe";
        let key = CODE.to_lowercase();
        let pin = r"shell:AppsFolder\Microsoft.VisualStudioCode";
        // The pin alone does not say which program it is: two icons.
        assert_eq!(pin_of_window(&pins(&[(pin, None)]), &key, None), None);
        let list = pins(&[(r"C:\Windows\explorer.exe", None), (pin, Some(CODE))]);
        assert_eq!(pin_of_window(&list, &key, None), Some(pin.to_lowercase().as_str()));
        // Also when the window has an id that is not the pin's.
        assert_eq!(pin_of_window(&list, &key, Some("Other.Id")), Some(pin.to_lowercase().as_str()));
        assert_eq!(pin_of_window(&list, r"c:\tools\code.exe", None), None);
    }

    #[test]
    fn web_apps_and_their_browser_keep_their_own_pins() {
        const BRAVE: &str = r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe";
        let key = BRAVE.to_lowercase();
        let web = r"shell:AppsFolder\Brave._crx_abc";
        assert_eq!(started_program(BRAVE, "--profile-directory=Default --app-id=abc"), None);
        let list = pins(&[(r"shell:AppsFolder\Brave", Some(BRAVE)), (web, None)]);
        assert_eq!(pin_of_window(&list, &key, Some("Brave._crx_abc")), Some(web.to_lowercase().as_str()));
        assert_eq!(pin_of_window(&list, &key, Some("Brave")), Some(r"shell:appsfolder\brave"));
        assert_eq!(pin_of_window(&list, &key, None), Some(r"shell:appsfolder\brave"));
    }

    #[test]
    fn shortcuts_name_the_program_they_start() {
        assert_eq!(started_program(r"C:\A\a.exe", "").as_deref(), Some(r"C:\A\a.exe"));
        assert_eq!(started_program(r"C:\A\a.exe", "--minimized").as_deref(), Some(r"C:\A\a.exe"));
        assert_eq!(started_program(r"C:\Windows\System32\cmd.exe", "/k vars.bat"), None);
        assert_eq!(started_program("", ""), None);
        for args in ["--processStart Discord.exe", "--processStart \"Discord.exe\" --process-start-args x"] {
            let started = started_program(r"C:\Users\ana\AppData\Local\Discord\Update.exe", args).unwrap();
            assert!(same_program(&started, r"c:\users\ana\appdata\local\discord\app-1.0.9175\discord.exe"));
        }
        // Newer installs start it through a Discord.exe of their own.
        let started = started_program(r"C:\L\Discord\Discord.exe", "--processStart Discord.exe").unwrap();
        assert!(same_program(&started, r"c:\l\discord\app-1.0.9275\discord.exe"));
        assert!(!same_program(&started, r"c:\l\discord\app-1.0.9275\update.exe"));
        assert_eq!(started_program(r"C:\D\Update.exe", "--processStart"), None);
    }

    #[test]
    fn an_update_does_not_split_a_pin() {
        let old = r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.2025.1.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
        let new = r"c:\program files\windowsapps\openai.chatgpt_1.2026.9.0_x64__2p2nqsd0c76g0\app\chatgpt.exe";
        assert!(same_program(old, new));
        assert_eq!(pin_of_window(&pins(&[(old, None)]), new, None), Some(old.to_lowercase().as_str()));
        assert!(same_program(r"C:\Slack\app-4.41.98\slack.exe", r"c:\slack\app-4.42.1\slack.exe"));
        assert!(!same_program(r"C:\Slack\app-4.41.98\slack.exe", r"c:\slack\app-4.42.1\other.exe"));
        assert!(!same_program(r"C:\One\a.exe", r"c:\two\a.exe"));
        assert!(!same_program("", ""));
        // Two versions pinned side by side keep their own windows.
        let both = pins(&[(r"C:\Py\3.11\idle.exe", None), (r"C:\Py\3.12\idle.exe", None)]);
        assert_eq!(pin_of_window(&both, r"c:\py\3.12\idle.exe", None), Some(r"c:\py\3.12\idle.exe"));
    }

    #[test]
    fn packaged_apps_are_pinned_by_id() {
        let exe = r"C:\Program Files\WindowsApps\Claude_1.0.0.0_x64__pzs8sxrjxfjjc\app\claude.exe";
        let id = "Claude_pzs8sxrjxfjjc!Claude";
        assert_eq!(lasting_target(exe, Some(id)), format!("shell:AppsFolder\\{id}"));
        assert_eq!(lasting_target(exe, None), exe);
        assert_eq!(lasting_target(r"C:\A\a.exe", Some("Company.A")), r"C:\A\a.exe");
    }
}
