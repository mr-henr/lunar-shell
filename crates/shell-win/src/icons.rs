//! High-resolution icons (up to 256 px) so magnified icons stay sharp.

use crate::wide;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList, SHFILEINFOW,
    SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_JUMBO, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, HICON, ICONINFO, ICON_BIG,
    SMTO_ABORTIFHUNG, WM_GETICON,
};

/// Premultiplied BGRA pixels, rows top to bottom.
#[derive(Clone)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl IconPixels {
    /// Side of the smallest square (from the top-left corner) holding every
    /// visible pixel. Old icons only ship 32 or 48 px sizes, and Windows puts
    /// them in the corner of a 256 px image.
    fn content_extent(&self) -> u32 {
        let mut max = 0;
        for y in 0..self.height {
            for x in 0..self.width {
                let a = self.bgra[((y * self.width + x) * 4 + 3) as usize];
                if a > 8 {
                    max = max.max(x + 1).max(y + 1);
                }
            }
        }
        max
    }
}

/// Converts an HICON to pixels. Does not destroy the icon.
pub fn hicon_to_pixels(icon: HICON) -> Option<IconPixels> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info).ok()? };
    let color = info.hbmColor;
    let mask = info.hbmMask;
    let result = (|| {
        if color.is_invalid() {
            return None;
        }
        let mut bmp = BITMAP::default();
        let got =
            unsafe { GetObjectW(HGDIOBJ(color.0), size_of::<BITMAP>() as i32, Some(&mut bmp as *mut _ as *mut _)) };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (bmp.bmWidth as u32, bmp.bmHeight as u32);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = unsafe { CreateCompatibleDC(None) };
        let lines = unsafe { GetDIBits(dc, color, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) };
        unsafe {
            let _ = DeleteDC(dc);
        }
        if lines == 0 {
            return None;
        }
        // Icons without an alpha channel: fully opaque.
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        // Direct2D expects premultiplied alpha.
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        Some(IconPixels { width: w, height: h, bgra: px })
    })();
    unsafe {
        if !color.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color.0));
        }
        if !mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(mask.0));
        }
    }
    result
}

fn from_image_list(list_id: i32, index: i32) -> Option<IconPixels> {
    let list: IImageList = unsafe { SHGetImageList(list_id) }.ok()?;
    let icon = unsafe { list.GetIcon(index, ILD_TRANSPARENT.0) }.ok()?;
    let px = hicon_to_pixels(icon);
    unsafe {
        let _ = DestroyIcon(icon);
    }
    px
}

/// Largest icon available for a file or executable.
pub fn for_path(path: &str) -> Option<IconPixels> {
    let p = wide(path);
    let mut sfi = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(p.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        )
    };
    if ok == 0 {
        return None;
    }
    let jumbo = from_image_list(SHIL_JUMBO as i32, sfi.iIcon);
    match jumbo {
        // Small icon lost in the corner of a 256 px image: use the 48 px version.
        Some(j) if j.content_extent() <= 64 => from_image_list(SHIL_EXTRALARGE as i32, sfi.iIcon).or(Some(j)),
        Some(j) => Some(j),
        None => from_image_list(SHIL_EXTRALARGE as i32, sfi.iIcon),
    }
}

/// Icon reported by the window itself (for apps without a known path).
pub fn for_window(hwnd: HWND) -> Option<IconPixels> {
    let mut result = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        );
    }
    if result == 0 {
        result = unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) };
    }
    (result != 0).then(|| hicon_to_pixels(HICON(result as *mut _))).flatten()
}

/// Reads a 32-bit `HBITMAP` from the shell image factory (premultiplied
/// alpha) and deletes it.
fn take_shell_bitmap(bitmap: HBITMAP) -> Option<IconPixels> {
    let result = (|| {
        let mut bmp = BITMAP::default();
        let got =
            unsafe { GetObjectW(HGDIOBJ(bitmap.0), size_of::<BITMAP>() as i32, Some(&mut bmp as *mut _ as *mut _)) };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
            return None;
        }
        let (w, h) = (bmp.bmWidth as u32, bmp.bmHeight.unsigned_abs());
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = unsafe { CreateCompatibleDC(None) };
        let lines = unsafe { GetDIBits(dc, bitmap, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) };
        unsafe {
            let _ = DeleteDC(dc);
        }
        (lines != 0).then_some(IconPixels { width: w, height: h, bgra: px })
    })();
    unsafe {
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
    }
    result
}

/// Icon of any shell item by parsing name: a path, or a
/// `shell:AppsFolder\...` app target (Store apps included).
pub fn for_shell_item(parsing_name: &str, size: i32) -> Option<IconPixels> {
    let name = wide(parsing_name);
    let factory: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()?;
    // Windows 10 gives Store apps as a small logo on a colored tile: asked
    // for at a larger size so the logo, cropped out, stays sharp.
    let app = parsing_name.get(..17).is_some_and(|p| p.eq_ignore_ascii_case("shell:AppsFolder\\"));
    let ask = if app { size.max(128) } else { size };
    let bitmap = unsafe { factory.GetImage(SIZE { cx: ask, cy: ask }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) }.ok()?;
    let px = take_shell_bitmap(bitmap)?;
    if !app {
        return Some(px);
    }
    let plated = lunar_core::plate::Pixels { width: px.width, height: px.height, bgra: px.bgra };
    // A plated logo is cropped out of its tile; a bare logo loses the wide
    // margin Store apps draw around it, so it is as big as a program's.
    let p = lunar_core::plate::unplate(&plated).or_else(|| lunar_core::plate::trim(&plated)).unwrap_or(plated);
    Some(IconPixels { width: p.width, height: p.height, bgra: p.bgra })
}

/// A picture file's thumbnail, at most `size` pixels on its longer side,
/// opaque unless the picture has transparency. Uses Windows' thumbnail
/// cache, so any format Explorer previews works and big photos are not
/// decoded in full. When Windows gives no thumbnail (Explorer set to always
/// show icons, for one), the file itself is decoded. `None` when it is not a
/// picture Windows can read: never the icon of the file's type.
pub fn thumbnail(path: &str, size: i32) -> Option<IconPixels> {
    let px = shell_thumbnail(path, size).or_else(|| {
        crate::convert::scaled_picture(std::path::Path::new(path), size.max(1) as u32)
            .map_err(|e| log::warn!("no thumbnail and {e}"))
            .ok()
    });
    px.map(opaque_without_alpha)
}

/// The thumbnail Windows keeps or makes for a file, without its fallback to
/// the icon of the file's type.
fn shell_thumbnail(path: &str, size: i32) -> Option<IconPixels> {
    let name = wide(path);
    let factory: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()?;
    let flags = SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY;
    let bitmap = unsafe { factory.GetImage(SIZE { cx: size, cy: size }, flags) }.ok()?;
    take_shell_bitmap(bitmap)
}

/// Photos come from the shell without alpha (all zero): makes them opaque.
fn opaque_without_alpha(mut px: IconPixels) -> IconPixels {
    if px.bgra.chunks_exact(4).all(|p| p[3] == 0) {
        for p in px.bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    /// A file in the temporary folder, removed at the end of the test.
    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("lunar-{}-{name}", std::process::id()));
            std::fs::write(&path, bytes).expect("temporary file");
            Self(path)
        }

        fn path(&self) -> &str {
            self.0.to_str().expect("UTF-8 path")
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn init_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    /// A `w`×`h` 24-bit BMP file of one color.
    fn bmp(w: u32, h: u32, bgr: [u8; 3]) -> Vec<u8> {
        let stride = (w * 3).div_ceil(4) * 4;
        let size = stride * h;
        let mut out = b"BM".to_vec();
        for v in [54 + size, 0, 54, 40, w, h, 1 | (24 << 16), 0, size, 0, 0, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for _ in 0..h {
            let row = out.len();
            for _ in 0..w {
                out.extend_from_slice(&bgr);
            }
            out.resize(row + stride as usize, 0);
        }
        out
    }

    fn assert_picture(px: &IconPixels) {
        assert_eq!((px.width, px.height), (64, 32));
        let mid = ((16 * px.width + 32) * 4) as usize;
        for (got, want) in px.bgra[mid..mid + 4].iter().zip([200u8, 40, 20, 255]) {
            assert!(got.abs_diff(want) <= 3, "{:?}", &px.bgra[mid..mid + 4]);
        }
    }

    #[test]
    fn a_picture_gives_its_own_pixels() {
        init_com();
        let file = TempFile::new("picture.bmp", &bmp(256, 128, [200, 40, 20]));
        assert_picture(&thumbnail(file.path(), 64).expect("thumbnail"));
    }

    #[test]
    fn a_picture_is_decoded_when_the_shell_has_no_thumbnail() {
        init_com();
        // An extension Windows has no thumbnails for: only the decoder, which
        // goes by the content, can read it.
        let file = TempFile::new("picture.lunartest", &bmp(256, 128, [200, 40, 20]));
        assert!(shell_thumbnail(file.path(), 64).is_none());
        assert_picture(&thumbnail(file.path(), 64).expect("decoded"));
    }

    #[test]
    fn a_file_that_is_not_a_picture_never_gives_its_type_icon() {
        init_com();
        for name in ["broken.png", "broken.jpg"] {
            let file = TempFile::new(name, b"not a picture");
            assert!(thumbnail(file.path(), 64).is_none(), "{name}");
        }
    }
}
