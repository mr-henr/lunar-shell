//! Notification counts on dock icons: which app in the action center a
//! dock item stands for.

/// Unread notifications of one app, as the action center lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCount {
    /// Display name, such as "WhatsApp".
    pub name: String,
    /// AppUserModelID: a packaged app's family name and app id, or for a
    /// desktop app often its executable path or a company-style id.
    pub app_id: String,
    pub count: u32,
}

/// Lowercase file name of `path` without its extension.
fn stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let file = file.rsplit_once('.').map_or(file, |(s, _)| s);
    file.to_lowercase()
}

/// Notifications for the dock item named `name` that starts `path`: the
/// apps whose display name is the item's name, or whose id contains the
/// item's executable name (at least 3 letters, to avoid chance matches).
/// An app of the "All apps" folder is known by its whole id instead.
pub fn count_for(name: &str, path: &str, counts: &[AppCount]) -> u32 {
    let name = name.trim().to_lowercase();
    const APPS: &str = "shell:appsfolder\\";
    let own_id = path.to_lowercase().strip_prefix(APPS).map(String::from);
    // An id that is a path (`{GUID}\notepad.exe`) still names its program.
    let exe = if own_id.as_ref().is_some_and(|id| !id.contains('\\')) { String::new() } else { stem(path) };
    counts
        .iter()
        .filter(|c| {
            let id = c.app_id.to_lowercase();
            (!name.is_empty() && c.name.trim().to_lowercase() == name)
                || own_id.as_ref() == Some(&id)
                || (exe.len() >= 3 && (stem(&id) == exe || id.split(['!', '.', '_', '\\']).any(|p| p == exe)))
        })
        .map(|c| c.count)
        .sum()
}

/// Text of a badge: the count, or "99+".
pub fn label(count: u32) -> String {
    if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, app_id: &str, count: u32) -> AppCount {
        AppCount { name: name.into(), app_id: app_id.into(), count }
    }

    #[test]
    fn items_match_by_name_or_executable() {
        let counts = [
            c("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", 3),
            c("Discord", "com.squirrel.Discord.Discord", 2),
            c("Outlook", r"C:\Program Files\Microsoft Office\root\Office16\OUTLOOK.EXE", 5),
        ];
        assert_eq!(count_for("WhatsApp", r"C:\x\WhatsApp.exe", &counts), 3);
        assert_eq!(count_for("Discord", r"C:\Users\f\AppData\Local\Discord\Update.exe", &counts), 2);
        assert_eq!(count_for("Microsoft Outlook", r"C:\Office16\outlook.exe", &counts), 5);
        assert_eq!(count_for("Notepad", r"C:\Windows\notepad.exe", &counts), 0);
        assert_eq!(count_for("", "", &counts), 0);
        // An app pinned from the Start menu: its own id, not any "Microsoft.*".
        let counts = [c("Code", "Microsoft.VisualStudioCode", 1), c("Teams", "Microsoft.Teams", 4)];
        assert_eq!(count_for("Visual Studio Code", r"shell:AppsFolder\Microsoft.VisualStudioCode", &counts), 1);
        assert_eq!(label(7), "7");
        assert_eq!(label(150), "99+");
    }
}
