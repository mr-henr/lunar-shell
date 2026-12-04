//! Live window previews drawn by DWM into one of our windows.

use windows::core::Result;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};

/// A registered thumbnail of `source`, shown in `dest`. Unregistered on drop.
pub struct Thumbnail(isize);

impl Thumbnail {
    pub fn new(dest: HWND, source: HWND) -> Result<Self> {
        Ok(Self(unsafe { DwmRegisterThumbnail(dest, source)? }))
    }

    /// Size of the source window in pixels; None for a minimized window,
    /// which DWM cannot draw.
    pub fn source_size(&self) -> Option<(f32, f32)> {
        let size = unsafe { DwmQueryThumbnailSourceSize(self.0) }.ok()?;
        (size.cx > 0 && size.cy > 0).then_some((size.cx as f32, size.cy as f32))
    }

    /// Draws the thumbnail into `rect` (client coordinates of the destination).
    pub fn place(&self, rect: RECT, opacity: u8) -> Result<()> {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: rect,
            opacity,
            fVisible: BOOL::from(true),
            fSourceClientAreaOnly: BOOL::from(false),
            ..Default::default()
        };
        unsafe { DwmUpdateThumbnailProperties(self.0, &props) }
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}
