//! The Windows clipboard: change notifications, reading text, files and
//! images, writing them back, and pasting into the focused app.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

/// Sent to listening windows when the clipboard changes.
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;

/// Content read from the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    Text(String),
    Files(Vec<String>),
    /// Straight BGRA, top-down rows.
    Image {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
}

/// Starts sending [`WM_CLIPBOARDUPDATE`] to `hwnd`.
pub fn listen(hwnd: HWND) -> bool {
    unsafe { AddClipboardFormatListener(hwnd) }.is_ok()
}

pub fn stop_listening(hwnd: HWND) {
    unsafe {
        let _ = RemoveClipboardFormatListener(hwnd);
    }
}

fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// True when the app that copied asked not to be recorded (password
/// managers, private windows), following the formats Windows' own
/// clipboard history honors.
fn excluded() -> bool {
    let monitor = format(w!("ExcludeClipboardContentFromMonitorProcessing"));
    let ignore = format(w!("Clipboard Viewer Ignore"));
    if [monitor, ignore].iter().any(|&f| f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()) {
        return true;
    }
    // "CanIncludeInClipboardHistory" holds a DWORD; 0 means "do not keep".
    let can_include = format(w!("CanIncludeInClipboardHistory"));
    if can_include != 0 && unsafe { IsClipboardFormatAvailable(can_include) }.is_ok() {
        if let Some(bytes) = unsafe { global_bytes(can_include) } {
            if bytes.len() >= 4 && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == 0 {
                return true;
            }
        }
    }
    false
}

/// Copies the clipboard data of `fmt` out of its global memory block.
/// The clipboard must be open.
unsafe fn global_bytes(fmt: u32) -> Option<Vec<u8>> {
    let handle = unsafe { GetClipboardData(fmt) }.ok()?;
    let mem = HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(mem) };
    let ptr = unsafe { GlobalLock(mem) } as *const u8;
    if ptr.is_null() || size == 0 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
    let _ = unsafe { GlobalUnlock(mem) };
    Some(bytes)
}

/// Reads the clipboard: files first, then text, then an image. Returns
/// `None` when it is empty, busy, excluded from history or in another format.
pub fn read(owner: HWND, images: bool) -> Option<Captured> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
    }
    let result = (|| {
        if excluded() {
            return None;
        }
        if unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok() {
            let handle = unsafe { GetClipboardData(CF_HDROP.0 as u32) }.ok()?;
            let drop = HDROP(handle.0);
            let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
            let mut paths = Vec::new();
            for i in 0..count {
                let len = unsafe { DragQueryFileW(drop, i, None) } as usize;
                let mut buf = vec![0u16; len + 1];
                let n = unsafe { DragQueryFileW(drop, i, Some(&mut buf)) } as usize;
                paths.push(String::from_utf16_lossy(&buf[..n]));
            }
            if !paths.is_empty() {
                return Some(Captured::Files(paths));
            }
        }
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32) }.is_ok() {
            let bytes = unsafe { global_bytes(CF_UNICODETEXT.0 as u32) }?;
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            return Some(Captured::Text(String::from_utf16_lossy(&units[..end])));
        }
        if images && unsafe { IsClipboardFormatAvailable(CF_DIB.0 as u32) }.is_ok() {
            let bytes = unsafe { global_bytes(CF_DIB.0 as u32) }?;
            return dib_to_bgra(&bytes).map(|(width, height, bgra)| Captured::Image { width, height, bgra });
        }
        None
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

/// Converts a packed DIB (header, optional masks, pixels) to top-down
/// straight BGRA. Handles 24 and 32 bits per pixel, the formats screenshots
/// and browsers use.
fn dib_to_bgra(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let header_size = size_of::<BITMAPINFOHEADER>();
    if dib.len() < header_size {
        return None;
    }
    // SAFETY: length checked; read_unaligned copes with any alignment.
    let h: BITMAPINFOHEADER = unsafe { std::ptr::read_unaligned(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let width = h.biWidth.unsigned_abs();
    let height = h.biHeight.unsigned_abs();
    let bottom_up = h.biHeight > 0;
    let bpp = h.biBitCount as u32;
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    let mut offset = h.biSize as usize;
    if h.biCompression == BI_BITFIELDS.0 && h.biSize as usize == header_size {
        offset += 12; // three DWORD masks follow the header
    } else if h.biCompression != BI_RGB.0 && h.biCompression != BI_BITFIELDS.0 {
        return None;
    }
    let stride = ((width * bpp).div_ceil(32) * 4) as usize;
    if dib.len() < offset + stride * height as usize {
        return None;
    }
    let mut out = vec![0u8; (width * height * 4) as usize];
    let mut any_alpha = false;
    for y in 0..height as usize {
        let src_row = if bottom_up { height as usize - 1 - y } else { y };
        let src = &dib[offset + src_row * stride..];
        for x in 0..width as usize {
            let d = (y * width as usize + x) * 4;
            let s = x * (bpp as usize / 8);
            out[d..d + 3].copy_from_slice(&src[s..s + 3]);
            let a = if bpp == 32 { src[s + 3] } else { 255 };
            any_alpha |= a != 0;
            out[d + 3] = a;
        }
    }
    // Many apps leave the alpha byte at zero: treat such images as opaque.
    if !any_alpha {
        out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    Some((width, height, out))
}

fn put(fmt: u32, bytes: &[u8]) -> Option<()> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(mem);
        SetClipboardData(fmt, Some(HANDLE(mem.0))).ok()?;
    }
    Some(())
}

/// Replaces the clipboard content. Returns false on failure.
pub fn write(owner: HWND, content: &Captured) -> bool {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
    }
    let ok = (|| {
        unsafe { EmptyClipboard().ok()? };
        match content {
            Captured::Text(text) => {
                let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                put(CF_UNICODETEXT.0 as u32, &bytes)
            }
            Captured::Files(paths) => {
                let header = DROPFILES {
                    pFiles: size_of::<DROPFILES>() as u32,
                    pt: POINT::default(),
                    fNC: false.into(),
                    fWide: true.into(),
                };
                let mut bytes = unsafe {
                    std::slice::from_raw_parts(&header as *const DROPFILES as *const u8, size_of::<DROPFILES>())
                }
                .to_vec();
                for p in paths {
                    bytes.extend(p.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
                }
                bytes.extend([0, 0]);
                put(CF_HDROP.0 as u32, &bytes)
            }
            Captured::Image { width, height, bgra } => {
                let header = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: *width as i32,
                    biHeight: -(*height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: bgra.len() as u32,
                    ..Default::default()
                };
                let mut bytes = unsafe {
                    std::slice::from_raw_parts(
                        &header as *const BITMAPINFOHEADER as *const u8,
                        size_of::<BITMAPINFOHEADER>(),
                    )
                }
                .to_vec();
                bytes.extend_from_slice(bgra);
                put(CF_DIB.0 as u32, &bytes)
            }
        }
    })()
    .is_some();
    unsafe {
        let _ = CloseClipboard();
    }
    ok
}

/// Replaces the clipboard content with `text`. Returns false on failure.
pub fn set_text(owner: HWND, text: &str) -> bool {
    write(owner, &Captured::Text(text.to_string()))
}

/// Plain text currently on the clipboard, if any.
pub fn get_text(owner: HWND) -> Option<String> {
    unsafe {
        IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).ok()?;
        OpenClipboard(Some(owner)).ok()?;
    }
    let text = unsafe { global_bytes(CF_UNICODETEXT.0 as u32) }.map(|bytes| {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    });
    unsafe {
        let _ = CloseClipboard();
    }
    text
}

/// Presses Ctrl+V in the focused window.
pub fn paste() {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                dwExtraInfo: crate::keyboard::LUNAR_INPUT_TAG,
                ..Default::default()
            },
        },
    };
    let inputs = [key(VK_CONTROL.0, false), key(b'V' as u16, false), key(b'V' as u16, true), key(VK_CONTROL.0, true)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_up_24_bit_dib() {
        // 2x2, bottom-up, 24 bpp, rows padded to 8 bytes.
        let mut dib = vec![0u8; size_of::<BITMAPINFOHEADER>()];
        let h = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 2,
            biHeight: 2,
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        unsafe { std::ptr::write_unaligned(dib.as_mut_ptr() as *mut BITMAPINFOHEADER, h) };
        dib.extend([1, 1, 1, 2, 2, 2, 0, 0]); // bottom row
        dib.extend([3, 3, 3, 4, 4, 4, 0, 0]); // top row
        let (w, hgt, px) = dib_to_bgra(&dib).unwrap();
        assert_eq!((w, hgt), (2, 2));
        assert_eq!(&px[0..4], &[3, 3, 3, 255]);
        assert_eq!(&px[12..16], &[2, 2, 2, 255]);
    }
}
