//! Installed apps, as listed by the shell's "All apps" folder
//! (`shell:AppsFolder`). Covers classic programs and Store apps alike.

use lunar_core::i18n::Lang;
use lunar_core::windows_tools::WindowsTool;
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

/// Windows' administration tools that `installed` does not list (see
/// [`lunar_core::windows_tools`]).
pub fn windows_tools(lang: Lang, installed: &[InstalledApp]) -> Vec<WindowsTool> {
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let known: Vec<(&str, &str)> = installed.iter().map(|a| (a.name.as_str(), a.target.as_str())).collect();
    lunar_core::windows_tools::windows_tools(lang, &dir, &known, |p| std::path::Path::new(p).exists())
}

/// Where the program `exe` (`msedge.exe`) is, for those that registered
/// themselves under "App Paths".
pub fn registered_path(exe: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key = crate::wide(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}"));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let mut buf = [0u16; 520];
        let mut size = (buf.len() * 2) as u32;
        let read = unsafe {
            RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buf[..len]).trim_matches('"').to_string();
        (read.is_ok() && !path.is_empty()).then_some(path)
    })
}

/// The "File description" of an executable (e.g. "Google Chrome" for
/// `chrome.exe`), in the first language its version resource lists.
pub fn exe_description(path: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let file = HSTRING::from(path);
    let size = unsafe { GetFileVersionInfoSizeW(&file, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as *mut _) }.ok()?;
    let query = |sub: &str| -> Option<(*const u8, u32)> {
        let sub = HSTRING::from(sub);
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe { VerQueryValueW(data.as_ptr() as *const _, &sub, &mut ptr, &mut len) }
            .as_bool()
            .then_some((ptr as *const u8, len))
            .filter(|(p, l)| !p.is_null() && *l > 0)
    };
    let (ptr, len) = query(r"\VarFileInfo\Translation")?;
    if len < 4 {
        return None;
    }
    // SAFETY: VerQueryValueW points into `data`, at least `len` bytes.
    let (lang, page) =
        unsafe { (std::ptr::read_unaligned(ptr as *const u16), std::ptr::read_unaligned(ptr.add(2) as *const u16)) };
    let (ptr, len) = query(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription"))?;
    // SAFETY: a string value: `len` UTF-16 units, NUL included.
    let units = unsafe { std::slice::from_raw_parts(ptr as *const u16, len as usize) };
    let text = String::from_utf16_lossy(units).trim_end_matches('\0').trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The file behind an app of the "All apps" folder, when it has one (see
/// [`lunar_core::launcher::app_file`]).
pub fn file_of(target: &str) -> Option<String> {
    use lunar_core::launcher::{app_file, AppFile};
    use windows::Win32::UI::Shell::SHGetKnownFolderPath;
    match app_file(target) {
        AppFile::Path(p) => Some(p),
        AppFile::InKnownFolder(guid, rest) => unsafe {
            let id = windows::core::GUID::from_u128(guid);
            let folder = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
            let base = folder.to_string().ok();
            CoTaskMemFree(Some(folder.0 as *const _));
            Some(format!("{}\\{rest}", base?))
        },
        // An id that is a name ("Brave", "com.squirrel.Discord.Discord"):
        // the Start menu shortcut behind it names the program.
        AppFile::None if !target.contains('!') => link_target(target).map(|(program, _)| program),
        AppFile::None => None,
    }
    .filter(|p| std::path::Path::new(p).exists())
}

/// The programs whose windows belong to the dock pin `path`, besides `path`
/// itself: what a shortcut or an app of the "All apps" folder starts, also
/// under its real path when a link on disk leads to it. Needs COM.
pub fn programs_of(path: &str) -> Vec<String> {
    use lunar_core::programs::started_program;
    let lower = path.to_lowercase();
    let explorer = format!("shell:appsfolder\\{}", crate::windows_list::EXPLORER_APP_ID.to_lowercase());
    let program = if lower.ends_with(".lnk") && !lower.starts_with("shell:") {
        crate::recent::link_target(std::path::Path::new(path))
            .and_then(|(target, args)| started_program(&target, &args).or(Some(target)))
    } else if lower == explorer {
        std::env::var("SystemRoot").ok().map(|dir| format!("{dir}\\explorer.exe"))
    } else if lower.starts_with("shell:") {
        match lunar_core::launcher::app_file(path) {
            lunar_core::launcher::AppFile::None if !path.contains('!') => {
                link_target(path).and_then(|(target, args)| started_program(&target, &args))
            }
            _ => file_of(path),
        }
    } else {
        None
    };
    let mut out: Vec<String> = program.into_iter().collect();
    // Scoop and others start programs through a junction, while a window
    // tells the real folder. Network paths could stall: left as they are.
    let file = out.first().map_or(path, |p| p.as_str());
    if file.as_bytes().get(1) == Some(&b':') {
        if let Ok(real) = std::fs::canonicalize(file) {
            let real = real.to_string_lossy().trim_start_matches(r"\\?\").to_string();
            if !real.eq_ignore_ascii_case(file) {
                out.push(real);
            }
        }
    }
    out
}

/// The program a Start menu entry's shortcut points to, and its arguments.
fn link_target(target: &str) -> Option<(String, String)> {
    use windows::core::Interface;
    use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
    use windows::Win32::UI::Shell::IShellItem2;
    let path = crate::wide(target);
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).ok()?;
        let item: IShellItem2 = item.cast().ok()?;
        let program = item.GetString(&PKEY_Link_TargetParsingPath).ok().map(take_string).filter(|t| !t.is_empty())?;
        let args = item.GetString(&PKEY_Link_Arguments).ok().map(take_string).unwrap_or_default();
        Some((program, args))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_windows_lists_its_tools_once() {
        let installed = enumerate();
        let tools = windows_tools(Lang::En, &installed);
        assert!(tools.iter().any(|t| t.target.to_ascii_lowercase().ends_with(r"\system32\diskmgmt.msc")));
        for t in &tools {
            assert!(std::path::Path::new(&t.target).exists(), "{} is not on this PC", t.target);
            assert!(!installed.iter().any(|a| a.name.eq_ignore_ascii_case(&t.name)), "{} is listed twice", t.name);
        }
    }
}
