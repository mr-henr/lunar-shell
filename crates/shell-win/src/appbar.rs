//! AppBar registration: reserves a strip of the screen for the dock, the way
//! the Windows taskbar does, so maximized windows do not cover it. Every
//! call goes to Explorer itself, past Lunar's tray host (see
//! [`crate::tray::aside`]).

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    fn code(self) -> u32 {
        match self {
            Edge::Top => ABE_TOP,
            Edge::Bottom => ABE_BOTTOM,
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        }
    }
}

pub struct AppBar {
    hwnd: HWND,
    callback_msg: u32,
    registered: bool,
}

impl AppBar {
    /// Registers the window. `callback_msg` receives system notifications (full screen apps, layout changes).
    pub fn register(hwnd: HWND, callback_msg: u32) -> Self {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: callback_msg,
            ..Default::default()
        };
        let ok = unsafe { crate::tray::aside(|| SHAppBarMessage(ABM_NEW, &mut abd)) } != 0;
        if !ok {
            log::warn!("could not register an AppBar (is Explorer running yet?)");
        }
        Self { hwnd, callback_msg, registered: ok }
    }

    /// Reserves `thickness` pixels on `edge` of `monitor`.
    /// Returns the rectangle the system granted.
    /// Tries again when the registration failed (Explorer was not up yet).
    pub fn reserve(&mut self, edge: Edge, monitor: RECT, thickness: i32) -> RECT {
        if !self.registered {
            *self = Self::register(self.hwnd, self.callback_msg);
        }
        let mut rc = monitor;
        match edge {
            Edge::Top => rc.bottom = rc.top + thickness,
            Edge::Bottom => rc.top = rc.bottom - thickness,
            Edge::Left => rc.right = rc.left + thickness,
            Edge::Right => rc.left = rc.right - thickness,
        }
        if !self.registered {
            return rc;
        }
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: edge.code(),
            rc,
            lParam: LPARAM(0),
            ..Default::default()
        };
        unsafe {
            crate::tray::aside(|| SHAppBarMessage(ABM_QUERYPOS, &mut abd));
        }
        // The system may have moved the edge because of other AppBars.
        match edge {
            Edge::Top => abd.rc.bottom = abd.rc.top + thickness,
            Edge::Bottom => abd.rc.top = abd.rc.bottom - thickness,
            Edge::Left => abd.rc.right = abd.rc.left + thickness,
            Edge::Right => abd.rc.left = abd.rc.right - thickness,
        }
        unsafe {
            crate::tray::aside(|| SHAppBarMessage(ABM_SETPOS, &mut abd));
        }
        abd.rc
    }

    pub fn remove(&mut self) {
        if self.registered {
            let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
            unsafe {
                crate::tray::aside(|| SHAppBarMessage(ABM_REMOVE, &mut abd));
            }
            self.registered = false;
        }
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        self.remove();
    }
}
