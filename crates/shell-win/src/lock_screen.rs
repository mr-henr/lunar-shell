//! The picture on Windows' lock screen, set the way any app may
//! (`Windows.System.UserProfile.LockScreen`). Windows draws the clock, the
//! notifications and the PIN over it. The picture that was there is copied
//! first and put back when Lunar's is no longer wanted.

use lunar_core::lock_screen::Record;
use std::path::{Path, PathBuf};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Storage::StorageFile;
use windows::Storage::Streams::DataReader;
use windows::System::UserProfile::LockScreen;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD};

const SPOTLIGHT: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager");
const ROTATING: PCWSTR = w!("RotatingLockScreenEnabled");
/// Larger than any lock screen picture; what is above is not copied.
const MOST: u64 = 64 << 20;

fn record_path() -> PathBuf {
    lunar_core::config::config_dir().join("lockscreen.txt")
}

/// Lunar's pictures are kept as files: Windows reads them again.
fn folder() -> PathBuf {
    lunar_core::config::log_dir().with_file_name("lockscreen")
}

fn spotlight() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let to = Some((&mut value as *mut u32).cast());
    let r =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, SPOTLIGHT, ROTATING, RRF_RT_REG_DWORD, None, to, Some(&mut size)) };
    r.is_ok() && value != 0
}

fn set_spotlight(on: bool) {
    let value = u32::from(on);
    let from = Some((&value as *const u32).cast());
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, SPOTLIGHT, ROTATING, REG_DWORD.0, from, 4) };
    if r.is_err() {
        log::warn!("lock screen: Windows Spotlight not set to {on}: {r:?}");
    }
}

/// Copies the picture on the lock screen now to `to`.
fn copy_current(to: &Path) -> Result<()> {
    let stream = LockScreen::GetImageStream()?;
    let size = stream.Size()?.min(MOST) as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let read = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0u8; read as usize];
    reader.ReadBytes(&mut bytes)?;
    std::fs::write(to, bytes).map_err(windows::core::Error::from)
}

/// The picture on the lock screen now, when it is one that comes with
/// Windows: it stays where it is and needs no copy.
fn windows_own() -> Option<PathBuf> {
    let uri = LockScreen::OriginalImageFile().and_then(|u| u.RawUri()).ok()?.to_string_lossy();
    let path = PathBuf::from(uri.trim_start_matches("file:///").replace("%20", " ").replace('/', "\\"));
    let web = PathBuf::from(std::env::var_os("WINDIR")?).join("Web").to_string_lossy().to_lowercase();
    (path.to_string_lossy().to_lowercase().starts_with(&web) && path.is_file()).then_some(path)
}

fn show(file: &Path) -> Result<()> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?;
    LockScreen::SetImageFileAsync(&file)?.join()
}

/// The picture on the lock screen is one of Lunar's.
fn ours() -> bool {
    let uri = LockScreen::OriginalImageFile().and_then(|u| u.RawUri()).map(|u| u.to_string_lossy());
    log::debug!("lock screen: the picture there is {uri:?}");
    // Unknown counts as ours: the record says so.
    uri.map_or(true, |u| u.is_empty() || u.replace('\\', "/").to_lowercase().contains("/lunar/lockscreen/"))
}

/// Shows the picture `file` (a JPEG), called `name`, on the lock screen.
/// Takes a moment and needs a thread of its own. Does nothing when it was
/// set before, so a picture chosen in Windows afterwards stays.
pub fn set(name: &str, file: &[u8]) {
    let recorded = std::fs::read_to_string(record_path()).ok().and_then(|t| Record::from_text(&t));
    if recorded.as_ref().is_some_and(|r| r.now == name) {
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let folder = folder();
    let picture = folder.join(format!("{name}.jpg"));
    if let Err(e) = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&picture, file)) {
        log::error!("lock screen: could not write {}: {e}", picture.display());
        return;
    }
    let mut record = recorded.unwrap_or_else(|| {
        let copy = lunar_core::config::config_dir().join("lockscreen-before.jpg");
        let before = windows_own().or_else(|| {
            copy_current(&copy).map_err(|e| log::warn!("lock screen: picture there not copied: {e}")).ok()?;
            Some(copy)
        });
        Record { now: String::new(), before: before.map(|p| p.to_string_lossy().into()), spotlight: spotlight() }
    });
    // Written first: whatever happens next, the way back is known.
    if let Err(e) = std::fs::write(record_path(), record.to_text()) {
        log::error!("lock screen: could not save the record: {e}");
        return;
    }
    if record.spotlight {
        set_spotlight(false);
    }
    match show(&picture) {
        Ok(()) => {
            log::info!("lock screen: now shows {name}");
            record.now = name.to_string();
            let _ = std::fs::write(record_path(), record.to_text());
        }
        Err(e) => log::error!("lock screen: Windows did not take the picture: {e}"),
    }
}

/// Puts back what the lock screen showed before Lunar's picture.
pub fn restore() {
    let path = record_path();
    let Some(record) = std::fs::read_to_string(&path).ok().and_then(|t| Record::from_text(&t)) else { return };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if !record.now.is_empty() && !ours() {
        log::info!("lock screen: another picture was chosen in Windows; left as it is");
    } else {
        if let Some(before) = &record.before {
            match show(Path::new(before)) {
                Ok(()) => log::info!("lock screen: the picture from before is back"),
                Err(e) => {
                    log::error!("lock screen: the picture from before is not back: {e}");
                    return;
                }
            }
        }
        if record.spotlight {
            set_spotlight(true);
        }
    }
    let _ = std::fs::remove_file(path);
}
