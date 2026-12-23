//! What the desktop's menu changes: the size and arrangement of the icons,
//! their order, pasting and new items. Goes through Explorer's own view of
//! the desktop (`IFolderView2`), as Windows documents it. Needs COM.

use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result, HSTRING, PCSTR};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{PKEY_DateModified, PKEY_ItemNameDisplay, PKEY_ItemTypeText, PKEY_Size};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_LOCAL_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    BHID_SFObject, IContextMenu, IFolderView2, IShellBrowser, IShellFolder, IShellItem, IShellView, IShellWindows,
    SHChangeNotify, SHCreateItemFromParsingName, SID_STopLevelBrowser, ShellWindows, CMF_NORMAL, CMINVOKECOMMANDINFO,
    FOLDERFLAGS, FVM_ICON, FWF_AUTOARRANGE, FWF_NOICONS, FWF_SNAPTOGRID, SHCNE_CREATE, SHCNE_MKDIR, SHCNF_PATHW,
    SORTCOLUMN, SORT_ASCENDING, SORT_DESCENDING, SVSI_DESELECTOTHERS, SVSI_EDIT, SVSI_ENSUREVISIBLE, SVSI_FOCUSED,
    SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, FindWindowW, IsHungAppWindow, SetForegroundWindow, SW_SHOWNORMAL,
};

/// Icon sizes of the menu, in logical pixels.
pub const SIZES: [i32; 3] = [96, 48, 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Size,
    Type,
    Date,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Name, Sort::Size, Sort::Type, Sort::Date];

    fn key(self) -> PROPERTYKEY {
        match self {
            Sort::Name => PKEY_ItemNameDisplay,
            Sort::Size => PKEY_Size,
            Sort::Type => PKEY_ItemTypeText,
            Sort::Date => PKEY_DateModified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    Auto,
    Grid,
    /// Hides the icons when off.
    Icons,
}

/// How the desktop shows its icons.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub icon: i32,
    pub auto: bool,
    pub grid: bool,
    pub icons: bool,
    pub sort: Option<Sort>,
}

/// Explorer's desktop window, unless Explorer hangs.
fn progman() -> Option<HWND> {
    unsafe { FindWindowW(w!("Progman"), None) }.ok().filter(|h| !unsafe { IsHungAppWindow(*h) }.as_bool())
}

fn view() -> Result<IFolderView2> {
    const CSIDL_DESKTOP: i32 = 0;
    if progman().is_none() {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (place, root) = (VARIANT::from(CSIDL_DESKTOP), VARIANT::default());
        let mut hwnd = 0;
        let desktop = windows.FindWindowSW(&place, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        browser.QueryActiveShellView()?.cast()
    }
}

pub fn look() -> Option<Look> {
    let read = || -> Result<Look> {
        let view = view()?;
        unsafe {
            let (mut mode, mut icon) = (FVM_ICON, 0);
            view.GetViewModeAndIconSize(&mut mode, &mut icon)?;
            let flags = view.GetCurrentFolderFlags()?;
            let has = |f: FOLDERFLAGS| flags & f.0 as u32 != 0;
            Ok(Look {
                icon,
                auto: has(FWF_AUTOARRANGE),
                grid: has(FWF_SNAPTOGRID),
                icons: !has(FWF_NOICONS),
                sort: sorted(&view).and_then(|(key, _)| Sort::ALL.into_iter().find(|s| s.key() == key)),
            })
        }
    };
    read().map_err(|e| log::warn!("desktop view: {e}")).ok()
}

/// The first column the icons are sorted by and whether it goes up.
fn sorted(view: &IFolderView2) -> Option<(PROPERTYKEY, bool)> {
    unsafe {
        let count = view.GetSortColumnCount().ok().filter(|n| (1..=16).contains(n))?;
        let mut columns = vec![SORTCOLUMN::default(); count as usize];
        view.GetSortColumns(&mut columns).ok()?;
        columns.first().map(|c| (c.propkey, c.direction == SORT_ASCENDING))
    }
}

fn report(what: &str, done: Result<()>) {
    match done {
        Ok(()) => log::info!("desktop: {what}"),
        Err(e) => log::warn!("desktop: {what}: {e}"),
    }
}

pub fn set_icon_size(size: i32) {
    report("icon size", view().and_then(|v| unsafe { v.SetViewModeAndIconSize(FVM_ICON, size) }));
}

pub fn arrange(what: Arrange, on: bool) {
    let (flag, on) = match what {
        Arrange::Auto => (FWF_AUTOARRANGE, on),
        Arrange::Grid => (FWF_SNAPTOGRID, on),
        Arrange::Icons => (FWF_NOICONS, !on),
    };
    let flag = flag.0 as u32;
    report("arrangement", view().and_then(|v| unsafe { v.SetCurrentFolderFlags(flag, if on { flag } else { 0 }) }));
}

/// Sorts the icons; a second time by the same column, backwards.
pub fn sort(by: Sort) {
    let run = || -> Result<()> {
        let view = view()?;
        let again = sorted(&view) == Some((by.key(), true));
        let direction = if again { SORT_DESCENDING } else { SORT_ASCENDING };
        unsafe { view.SetSortColumns(&[SORTCOLUMN { propkey: by.key(), direction }]) }
    };
    report("order", run());
}

pub fn refresh() {
    report("refresh", view().and_then(|v| unsafe { v.cast::<IShellView>()?.Refresh() }));
}

/// Whether the clipboard holds files.
pub fn can_paste() -> bool {
    unsafe {
        let shell_items = RegisterClipboardFormatW(w!("Shell IDList Array"));
        IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_ok() || IsClipboardFormatAvailable(shell_items).is_ok()
    }
}

/// Copies or moves the clipboard's files to the desktop, with Windows' own
/// progress and questions.
pub fn paste(owner: HWND) {
    let run = || -> Result<()> {
        let folder = crate::desktop::desktop_folder().ok_or_else(windows::core::Error::empty)?;
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder.as_path()), None)?;
            let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
            let menu: IContextMenu = folder.CreateViewObject(owner)?;
            let popup = CreatePopupMenu()?;
            let filled = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL).ok();
            let info = CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd: owner,
                lpVerb: PCSTR(c"paste".as_ptr() as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let done = filled.and_then(|()| menu.InvokeCommand(&info));
            let _ = DestroyMenu(popup);
            done
        }
    };
    report("paste", run());
}

/// `name.ext`, or `name (2).ext` and so on when it is taken.
fn free_name(folder: &Path, name: &str, extension: &str) -> PathBuf {
    (1..)
        .map(|n| folder.join(if n == 1 { format!("{name}{extension}") } else { format!("{name} ({n}){extension}") }))
        .find(|p| !p.exists())
        .unwrap_or_default()
}

/// Makes a folder, or an empty text file, on the desktop and starts renaming
/// it, as Windows does.
pub fn create(name: &str, text_file: bool) {
    let Some(folder) = crate::desktop::desktop_folder() else { return };
    let path = free_name(&folder, name, if text_file { ".txt" } else { "" });
    let made = if text_file { std::fs::File::create_new(&path).map(|_| ()) } else { std::fs::create_dir(&path) };
    if let Err(e) = made {
        log::warn!("desktop: new item: {e}");
        return;
    }
    log::info!("desktop: new {}", if text_file { "text file" } else { "folder" });
    let wide = HSTRING::from(path.as_path());
    unsafe {
        let event = if text_file { SHCNE_CREATE } else { SHCNE_MKDIR };
        SHChangeNotify(event, SHCNF_PATHW, Some(wide.as_ptr() as *const _), None);
    }
    // Explorer shows it a moment later.
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if rename(&path).unwrap_or(false) {
                break;
            }
        }
        if com {
            CoUninitialize();
        }
    });
}

/// Starts renaming the desktop's item at `path`; false while it is not there.
fn rename(path: &Path) -> Result<bool> {
    let view = view()?;
    unsafe {
        let count = view.ItemCount(windows::Win32::UI::Shell::SVGIO_ALLVIEW)?;
        for i in 0..count {
            let item: IShellItem = view.GetItem(i)?;
            let name = item.GetDisplayName(windows::Win32::UI::Shell::SIGDN_FILESYSPATH);
            let Ok(name) = name else { continue };
            let same = name.to_string().is_ok_and(|n| Path::new(&n) == path);
            CoTaskMemFree(Some(name.0 as *const _));
            if same {
                if let Some(desktop) = progman() {
                    let _ = SetForegroundWindow(desktop);
                }
                let how = SVSI_SELECT.0 | SVSI_EDIT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0;
                view.SelectItem(i, how as u32)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}
