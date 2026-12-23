//! Clicks on other apps' notifications.
//!
//! Windows gives [`crate::notifications`] a notification's text but not
//! where it leads, and has no call to click it. Windows does keep the whole
//! notification in its own database, with the text the app wants back
//! (`launch`: for a browser, the site, the tab and the conversation), and
//! apps register the callback Windows would call. Lunar reads one and calls
//! the other, so the app answers as if Windows' banner had been clicked.
//!
//! The database is only ever read, through the SQLite that comes with
//! Windows. What it says goes nowhere but to the app that wrote it.

use lunar_core::config::PinnedApp;
use lunar_core::notices::{route, Launch, Route};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use windows::core::{h, w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToGUID, PropVariantToString};
use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::Notifications::INotificationActivationCallback;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT};
use windows::Win32::UI::Shell::{ApplicationActivationManager, IApplicationActivationManager, AO_NONE};

/// Where a notification leads, and the name it was sent under. That name can
/// differ from the app's own: Edge sends as `MSEdge` and is installed as a
/// package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub sender: String,
    pub launch: Launch,
}

/// Where the notification `id` of `app_id` leads, while Windows keeps it.
/// One sent under another name must carry the same `title`.
pub fn origin_of(id: u32, app_id: &str, title: &str) -> Option<Origin> {
    let (sender, xml) = kept(id)?;
    let content =
        Content::read(&xml).inspect_err(|e| log::info!("notification: its content cannot be read: {e}")).ok()?;
    if !sender.eq_ignore_ascii_case(app_id) && !content.texts.iter().any(|t| t == title) {
        log::info!("notification: {id} is kept for {sender}, not {app_id}");
        return None;
    }
    Some(Origin { sender, launch: content.launch })
}

struct Content {
    launch: Launch,
    texts: Vec<String>,
}

impl Content {
    fn read(xml: &str) -> windows::core::Result<Self> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = doc.DocumentElement()?;
        let args = toast.GetAttribute(h!("launch"))?.to_string_lossy();
        let kind = toast.GetAttribute(h!("activationType"))?.to_string_lossy();
        let texts = toast.GetElementsByTagName(h!("text"))?;
        let texts = texts.into_iter().filter_map(|t| t.InnerText().ok()).map(|t| t.to_string_lossy()).collect();
        Ok(Self { launch: Launch::new(&args, &kind), texts })
    }
}

/// Answers a click on a notification of `app_id`. Needs a single-threaded
/// COM apartment (Windows refuses to open some addresses from others) and
/// blocks until the app replies: call it from a worker thread. Returns how it
/// was answered.
pub fn open(app_id: &str, origin: Option<&Origin>) -> Route {
    if app_id.is_empty() {
        return Route::Window;
    }
    let launch = origin.map(|o| &o.launch);
    let sender = origin.map_or(app_id, |o| o.sender.as_str());
    let mut app = App::read(sender);
    if app.callback.is_none() && !sender.eq_ignore_ascii_case(app_id) {
        app = App::read(app_id);
    }
    let route = route(launch, app.callback.is_some(), app.store);
    // The text itself can name people and conversations: it stays out of
    // the log.
    let (how, done) = match &route {
        // Settings opens and still reports a failure at times, so a refusal
        // (already in the log) does not bring the app up as well.
        Route::Address(address) => {
            crate::launch::open(address, None);
            ("its address", true)
        }
        Route::Callback(args) => ("its callback", app.callback.is_some_and(|c| logged(call_back(c, sender, args)))),
        Route::StoreApp(args) => ("its start text", logged(start_store_app(app_id, args))),
        Route::Window => ("its window", false),
    };
    if done {
        log::info!("notification: {app_id} answered a click through {how}");
        return route;
    }
    let shown = show_app(app_id);
    log::info!(
        "notification: {app_id} {} ({})",
        shown,
        match (launch, &route) {
            (None, _) => "Windows no longer has where it leads",
            (_, Route::Window) => "only Windows can tell the app about the click",
            _ => "the app did not take the click",
        }
    );
    Route::Window
}

fn logged(result: windows::core::Result<()>) -> bool {
    result.inspect_err(|e| log::warn!("notification: click refused: {e}")).is_ok()
}

fn call_back(clsid: GUID, app_id: &str, args: &str) -> windows::core::Result<()> {
    unsafe {
        let app: INotificationActivationCallback = CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)?;
        // The person clicked in Lunar, so only Lunar may let the app come
        // to the front.
        if let Err(e) = CoAllowSetForegroundWindow(&app, None) {
            log::debug!("notification: foreground not handed over: {e}");
        }
        app.Activate(&HSTRING::from(app_id), &HSTRING::from(args), &[])
    }
}

fn start_store_app(app_id: &str, args: &str) -> windows::core::Result<()> {
    unsafe {
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        let _ = CoAllowSetForegroundWindow(&manager, None);
        manager.ActivateApplication(&HSTRING::from(app_id), &HSTRING::from(args), AO_NONE).map(|_| ())
    }
}

/// Brings the app's last used window forward; without one, opens the app.
/// Opening an app that already runs would give a browser one more window.
fn show_app(app_id: &str) -> &'static str {
    let target = format!("shell:AppsFolder\\{app_id}");
    let exe = crate::apps::file_of(&target);
    let app = PinnedApp { path: target.clone(), args: None, name: None };
    let windows = crate::windows_list::enumerate();
    let own = windows.iter().find(|w| w.app_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(app_id)));
    let found = own.or_else(|| {
        windows.iter().find(|w| {
            app.matches_window(&w.app_key, w.app_id.as_deref())
                || exe.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(&w.exe_path))
        })
    });
    if let Some(window) = found {
        crate::windows_list::activate(window.handle());
        return "came forward";
    }
    // Senders inside Windows ("Windows.SystemToast...") are not apps.
    if crate::apps::display_name(app_id).is_some() && crate::launch::open(&target, None) {
        "was opened"
    } else {
        "has nothing to open"
    }
}

/// What Windows knows of an app that sends notifications.
#[derive(Debug, Default)]
struct App {
    /// The class of its [`INotificationActivationCallback`].
    callback: Option<GUID>,
    /// A UWP app.
    store: bool,
}

impl App {
    fn read(app_id: &str) -> Self {
        if let Some((family, name)) = app_id.split_once('!') {
            if let Some(app) = manifest_of(family).and_then(|xml| Self::in_manifest(&xml, name).ok()) {
                if app.store || app.callback.is_some() {
                    return app;
                }
            }
        }
        Self { callback: registered_callback(app_id).or_else(|| shortcut_callback(app_id)), store: false }
    }

    fn in_manifest(xml: &str, name: &str) -> windows::core::Result<Self> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml.trim_start_matches('\u{feff}')))?;
        for node in doc.SelectNodes(h!("//*[local-name()='Application']"))? {
            let app: windows::Data::Xml::Dom::XmlElement = node.cast()?;
            if !app.GetAttribute(h!("Id"))?.to_string_lossy().eq_ignore_ascii_case(name) {
                continue;
            }
            let entry = app.GetAttribute(h!("EntryPoint"))?.to_string_lossy();
            let callback = app
                .SelectSingleNode(h!(".//*[local-name()='ToastNotificationActivation']/@ToastActivatorCLSID"))
                .and_then(|n| n.InnerText())
                .ok()
                .and_then(|t| guid(&t.to_string_lossy()));
            // Packaged desktop apps have no entry point of their own.
            let store = !entry.is_empty() && !entry.to_ascii_lowercase().starts_with("windows.");
            return Ok(Self { callback, store });
        }
        Ok(Self::default())
    }
}

/// `{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}`, with or without braces.
fn guid(text: &str) -> Option<GUID> {
    let hex: String = text.trim().trim_matches(['{', '}']).split('-').collect();
    (hex.len() == 32).then(|| u128::from_str_radix(&hex, 16).ok()).flatten().map(GUID::from_u128)
}

/// The callback of an app that registered its id by hand.
fn registered_callback(app_id: &str) -> Option<GUID> {
    let key = crate::wide(&format!("Software\\Classes\\AppUserModelId\\{app_id}"));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let mut buf = [0u16; 64];
        let mut size = size_of_val(&buf) as u32;
        let read = unsafe {
            RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                w!("CustomActivator"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        (read == ERROR_SUCCESS).then(|| guid(String::from_utf16_lossy(&buf).trim_end_matches('\0'))).flatten()
    })
}

/// The callback named by the app's Start menu shortcut, as browsers and most
/// desktop apps do.
fn shortcut_callback(app_id: &str) -> Option<GUID> {
    let mut folders: Vec<PathBuf> = ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|dir| PathBuf::from(dir).join("Microsoft\\Windows\\Start Menu\\Programs"))
        .collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                if let Some(callback) = callback_in(&path, app_id) {
                    return Some(callback);
                }
            }
        }
    }
    None
}

/// The callback in one shortcut, when it belongs to `app_id`.
fn callback_in(shortcut: &Path, app_id: &str) -> Option<GUID> {
    unsafe {
        let store: IPropertyStore =
            SHGetPropertyStoreFromParsingName(&HSTRING::from(shortcut), None, GPS_DEFAULT).ok()?;
        let mut id = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let mut buf = [0u16; 256];
        let own = PropVariantToString(&id, &mut buf).is_ok()
            && String::from_utf16_lossy(&buf).trim_end_matches('\0').eq_ignore_ascii_case(app_id);
        let _ = PropVariantClear(&mut id);
        if !own {
            return None;
        }
        let mut callback = store.GetValue(&PKEY_AppUserModel_ToastActivatorCLSID).ok()?;
        let clsid = PropVariantToGUID(&callback).ok().filter(|c| *c != GUID::zeroed());
        let _ = PropVariantClear(&mut callback);
        clsid
    }
}

/// The manifest of the installed package of this family.
fn manifest_of(family: &str) -> Option<String> {
    let family = crate::wide(family);
    let (mut count, mut len) = (0u32, 0u32);
    unsafe {
        let family = PCWSTR(family.as_ptr());
        let _ = GetPackagesByPackageFamily(family, &mut count, None, &mut len, None);
        if count == 0 {
            return None;
        }
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buf = vec![0u16; len as usize];
        GetPackagesByPackageFamily(
            family,
            &mut count,
            Some(names.as_mut_ptr()),
            &mut len,
            Some(PWSTR(buf.as_mut_ptr())),
        )
        .ok()
        .ok()?;
        names.iter().take(count as usize).find_map(|name| {
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            GetPackagePathByFullName(PCWSTR(name.0), &mut len, Some(PWSTR(path.as_mut_ptr()))).ok().ok()?;
            let dir = String::from_utf16_lossy(&path[..(len as usize).saturating_sub(1)]);
            std::fs::read_to_string(format!("{dir}\\AppxManifest.xml")).ok()
        })
    }
}

// ------------------------------------------------------------- database

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        statement: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_bind_int64(statement: *mut c_void, index: c_int, value: i64) -> c_int;
    fn sqlite3_step(statement: *mut c_void) -> c_int;
    fn sqlite3_column_blob(statement: *mut c_void, column: c_int) -> *const c_void;
    fn sqlite3_column_bytes(statement: *mut c_void, column: c_int) -> c_int;
    fn sqlite3_finalize(statement: *mut c_void) -> c_int;
}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_OPEN_READONLY: c_int = 1;

struct Database(*mut c_void);

impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: opened by `payload`, closed once.
        unsafe { sqlite3_close(self.0) };
    }
}

struct Statement(*mut c_void);

impl Drop for Statement {
    fn drop(&mut self) {
        // SAFETY: prepared by `payload`, finalized once.
        unsafe { sqlite3_finalize(self.0) };
    }
}

/// The sender and the XML of a notification, from Windows' notification
/// database.
fn kept(id: u32) -> Option<(String, String)> {
    let file = format!("{}\\Microsoft\\Windows\\Notifications\\wpndatabase.db", std::env::var("LOCALAPPDATA").ok()?);
    let file = CString::new(file).ok()?;
    // SAFETY: every string outlives its call, handles are closed by their
    // guards (the statement first), and the row's bytes are copied before
    // the next step.
    unsafe {
        let mut db = std::ptr::null_mut();
        let opened = sqlite3_open_v2(file.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null());
        let db = Database(db);
        if opened != SQLITE_OK {
            log::info!("notification: Windows' database did not open ({opened})");
            return None;
        }
        sqlite3_busy_timeout(db.0, 500);
        let sql = c"SELECT h.PrimaryId, n.Payload FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
            WHERE n.Id = ?1";
        let mut statement = std::ptr::null_mut();
        let prepared = sqlite3_prepare_v2(db.0, sql.as_ptr(), -1, &mut statement, std::ptr::null_mut());
        let statement = Statement(statement);
        if prepared != SQLITE_OK {
            log::info!("notification: Windows' database is not as expected ({prepared})");
            return None;
        }
        sqlite3_bind_int64(statement.0, 1, i64::from(id));
        if sqlite3_step(statement.0) != SQLITE_ROW {
            return None;
        }
        let text = |column| {
            let blob = sqlite3_column_blob(statement.0, column) as *const u8;
            let len = sqlite3_column_bytes(statement.0, column);
            (!blob.is_null() && len > 0).then(|| {
                let bytes = std::slice::from_raw_parts(blob, len as usize);
                String::from_utf8_lossy(bytes).trim_end_matches('\0').to_string()
            })
        };
        Some((text(0)?, text(1)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_where_a_notification_leads() {
        let xml = r#"<toast launch="a=1&amp;b=2" activationType="protocol"><visual><text>Ana</text></visual></toast>"#;
        let content = Content::read(xml).unwrap();
        assert_eq!(content.launch, Launch::new("a=1&b=2", "protocol"));
        assert_eq!(content.texts, ["Ana"]);
        assert_eq!(Content::read("<toast><visual/></toast>").unwrap().launch, Launch::new("", ""));
        assert!(Content::read("not xml").is_err());
    }

    #[test]
    fn reads_callbacks_from_manifests() {
        let xml = r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
            xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"><Applications>
            <Application Id="Uwp" EntryPoint="Chat.App"/>
            <Application Id="Win32" EntryPoint="Windows.FullTrustApplication"><Extensions>
            <desktop:Extension Category="windows.toastNotificationActivation"><desktop:ToastNotificationActivation
            ToastActivatorCLSID="1AC14E77-02E7-4E5D-B744-2EB1AE5198B7"/></desktop:Extension>
            </Extensions></Application></Applications></Package>"#;
        let uwp = App::in_manifest(xml, "uwp").unwrap();
        assert!(uwp.store && uwp.callback.is_none());
        let win32 = App::in_manifest(xml, "Win32").unwrap();
        assert!(!win32.store);
        assert_eq!(win32.callback, guid("{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}"));
        assert!(win32.callback.is_some());
        assert!(guid("not a guid").is_none());
    }
}
