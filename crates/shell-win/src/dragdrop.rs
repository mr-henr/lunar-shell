//! OLE drop target that forwards drag events to a window procedure, with
//! the dragged file paths.
//!
//! Callbacks arrive on the thread that registered the window (the UI
//! thread), so events are handed over synchronously with `SendMessageW`; the
//! handler's return value is the drop effect to report.

use std::path::PathBuf;
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{HWND, LPARAM, POINTL, WPARAM};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

/// What happened; sent as `wparam`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum DropKind {
    Enter = 0,
    Over = 1,
    Leave = 2,
    Drop = 3,
}

impl DropKind {
    pub fn from_wparam(w: WPARAM) -> Option<Self> {
        Some(match w.0 {
            0 => DropKind::Enter,
            1 => DropKind::Over,
            2 => DropKind::Leave,
            3 => DropKind::Drop,
            _ => return None,
        })
    }
}

/// A drag event; `lparam` points at it for the duration of the message.
#[derive(Debug, Clone, Default)]
pub struct DropEvent {
    /// Screen coordinates of the pointer.
    pub x: i32,
    pub y: i32,
    /// Dragged files; filled on `Enter` only.
    pub paths: Vec<PathBuf>,
}

/// Reply to a drag message: accept as a copy.
pub const ACCEPT: isize = DROPEFFECT_COPY.0 as isize;
/// Reply to a drag message: refuse.
pub const REFUSE: isize = DROPEFFECT_NONE.0 as isize;

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    message: u32,
}

impl Target {
    fn send(&self, kind: DropKind, event: &DropEvent) -> DROPEFFECT {
        let r = unsafe {
            SendMessageW(
                HWND(self.hwnd as *mut _),
                self.message,
                Some(WPARAM(kind as usize)),
                Some(LPARAM(event as *const DropEvent as isize)),
            )
        };
        DROPEFFECT(r.0 as u32)
    }
}

fn files_of(data: &IDataObject) -> Vec<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = (unsafe { data.GetData(&format) }) else { return Vec::new() };
    let mut out = Vec::new();
    unsafe {
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..count {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let n = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..n])));
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let paths = data.as_ref().map(files_of).unwrap_or_default();
        let e = self.send(DropKind::Enter, &DropEvent { x: pt.x, y: pt.y, paths });
        if !effect.is_null() {
            unsafe { *effect = e };
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let e = self.send(DropKind::Over, &DropEvent { x: pt.x, y: pt.y, paths: Vec::new() });
        if !effect.is_null() {
            unsafe { *effect = e };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.send(DropKind::Leave, &DropEvent::default());
        Ok(())
    }

    fn Drop(
        &self,
        _data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let e = self.send(DropKind::Drop, &DropEvent { x: pt.x, y: pt.y, paths: Vec::new() });
        if !effect.is_null() {
            unsafe { *effect = e };
        }
        Ok(())
    }
}

/// Makes `hwnd` a drop target; drag events arrive as `message`, with a
/// [`DropKind`] in `wparam` and a `*const DropEvent` in `lparam`. The
/// handler returns [`ACCEPT`] or [`REFUSE`]. Must run on the UI thread.
pub fn register(hwnd: HWND, message: u32) -> Result<()> {
    unsafe {
        // Initializes OLE on this (already single-threaded) apartment.
        let _ = OleInitialize(None);
        let target: IDropTarget = Target { hwnd: hwnd.0 as isize, message }.into();
        RegisterDragDrop(hwnd, &target)
    }
}

pub fn revoke(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}

/// Starts dragging `paths` out of a Lunar window, as Explorer would: they
/// can be dropped in a folder, a mail or a chat. Blocks until the drop
/// ends. Returns false when nothing could be dragged.
pub fn drag_files(hwnd: HWND, paths: &[String]) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Ole::{DROPEFFECT_LINK, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, IShellItemArray, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
    };
    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        let name = crate::wide(p);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null() {
            pidls.push(pidl);
        }
    }
    if pidls.is_empty() {
        return false;
    }
    let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
    let dragged = (|| -> Result<()> {
        let array: IShellItemArray = unsafe { SHCreateShellItemArrayFromIDLists(&list) }?;
        let data: IDataObject = unsafe { array.BindToHandler(None, &BHID_DataObject) }?;
        unsafe { SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) }?;
        Ok(())
    })();
    for p in pidls {
        unsafe { CoTaskMemFree(Some(p as *const _)) };
    }
    if let Err(e) = &dragged {
        log::warn!("drag out: {e}");
    }
    dragged.is_ok()
}
