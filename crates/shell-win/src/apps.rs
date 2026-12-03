//! Installed apps, as listed by the shell's "All apps" folder
//! (`shell:AppsFolder`). Covers classic programs and Store apps alike.

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
    SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    /// Opens the app when passed to the shell, e.g. `shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`.
    pub target: String,
}

fn take_string(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

fn display(item: &IShellItem, kind: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    unsafe { item.GetDisplayName(kind) }.ok().map(take_string)
}

/// Display name of the app with this AppUserModelID or app id, as shown in
/// the Start menu (localized), e.g. `Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic`
/// gives "Reprodutor Multimídia" on a Portuguese system. Needs COM.
pub fn display_name(app_id: &str) -> Option<String> {
    let path = crate::wide(&format!("shell:AppsFolder\\{app_id}"));
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.ok()?;
    display(&item, SIGDN_NORMALDISPLAY).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(app_id))
}

/// Lists every app in the Start menu's "All apps". Safe to call from a
/// worker thread (it initializes COM for the calling thread).
pub fn enumerate() -> Vec<InstalledApp> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut out = Vec::new();
    let folder: IShellItem = match unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) } {
        Ok(f) => f,
        Err(e) => {
            log::warn!("cannot open the apps folder: {e}");
            return out;
        }
    };
    let items: IEnumShellItems = match unsafe { folder.BindToHandler(None, &BHID_EnumItems) } {
        Ok(i) => i,
        Err(e) => {
            log::warn!("cannot enumerate apps: {e}");
            return out;
        }
    };
    loop {
        let mut batch = [None];
        let mut fetched = 0u32;
        if unsafe { items.Next(&mut batch, Some(&mut fetched)) }.is_err() || fetched == 0 {
            break;
        }
        let Some(item) = batch[0].take() else { break };
        let (Some(name), Some(parsing)) =
            (display(&item, SIGDN_NORMALDISPLAY), display(&item, SIGDN_PARENTRELATIVEPARSING))
        else {
            continue;
        };
        if name.is_empty() || parsing.is_empty() {
            continue;
        }
        out.push(InstalledApp { name, target: format!("shell:AppsFolder\\{parsing}") });
    }
    out
}
