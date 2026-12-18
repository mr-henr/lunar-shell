//! A small glass label under a point of the top bar, like a tooltip: the
//! name of a tray icon under the mouse. It never takes focus or clicks,
//! and its window exists only while it shows.

use std::cell::Cell;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS: PCWSTR = w!("LunarShell.Tip");
const FONT: &str = "Segoe UI Variable Text";
const SIZE: f32 = 12.5;
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 6.0;
const RADIUS: f32 = 8.0;
const GAP: f32 = 6.0;
const MAX_WIDTH: f32 = 320.0;

thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

struct Shown {
    hwnd: HWND,
    _win: WindowRoot,
    _glass: Glass,
}

/// One label at a time; [`Tip::show`] replaces the last one.
#[derive(Default)]
pub struct Tip {
    shown: Option<Shown>,
    text: String,
}

impl Tip {
    /// Shows `text` centered under `x` (screen pixels), its top `y`, kept
    /// inside `work`.
    pub fn show(&mut self, comp: &Rc<Composition>, text: &str, x: i32, y: i32, work: RECT) {
        if self.shown.is_some() && self.text == text {
            return;
        }
        self.hide();
        match open(comp, text, x, y, work) {
            Ok(shown) => {
                self.shown = Some(shown);
                self.text = text.to_string();
            }
            Err(e) => log::warn!("tip: {e}"),
        }
    }

    pub fn hide(&mut self) {
        if let Some(shown) = self.shown.take() {
            unsafe {
                let _ = DestroyWindow(shown.hwnd);
            }
        }
        self.text.clear();
    }
}

impl Drop for Tip {
    fn drop(&mut self) {
        self.hide();
    }
}

fn register() -> Result<()> {
    if REGISTERED.with(|r| r.get()) {
        return Ok(());
    }
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    REGISTERED.with(|r| r.set(true));
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn open(comp: &Rc<Composition>, text: &str, x: i32, y: i32, work: RECT) -> Result<Shown> {
    register()?;
    let instance = unsafe { GetModuleHandleW(None)? };
    let ex = WINDOW_EX_STYLE(
        WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0,
    );
    let hwnd = unsafe {
        CreateWindowExW(ex, CLASS, w!("Lunar Tip"), WS_POPUP, x, y, 1, 1, None, None, Some(instance.into()), None)?
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let s = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    ui_kit::backdrop::enable(hwnd);
    let win = comp.attach(hwnd)?;
    let c = &comp.compositor;
    let style = GlassStyle { corner_radius: RADIUS, tint: argb(210, 24, 26, 32), edge_light: 0.3 };
    let glass = Glass::new(c, &style, &c.CreateImplicitAnimationCollection()?)?;
    win.root.Children()?.InsertAtTop(&glass.visual)?;
    let style = TextStyle {
        font: FONT,
        size: SIZE * s,
        weight: Weight::Regular,
        color: crate::theme::ink(235),
        max_width: MAX_WIDTH * s,
    };
    let img = comp.graphics.text(text, &style)?;
    let (px, py) = (PAD_X * s, PAD_Y * s);
    let w = (img.width + 2.0 * px).ceil();
    let h = (img.height + 2.0 * py).ceil();
    glass.set_bounds(0.0, 0.0, w, h)?;
    glass.set_corner_radius(RADIUS * s)?;
    let v = c.CreateSpriteVisual()?;
    v.SetBrush(&img.brush)?;
    v.SetSize(Vector2 { x: img.width, y: img.height })?;
    v.SetOffset(Vector3 { x: px.round(), y: py.round(), z: 0.0 })?;
    win.root.Children()?.InsertAtTop(&v)?;
    let (wi, hi) = (w as i32, h as i32);
    let gap = (GAP * s) as i32;
    let left = (x - wi / 2).clamp(work.left + gap, (work.right - wi - gap).max(work.left));
    let top = y + gap;
    let r = (RADIUS * s * 2.0) as i32;
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), left, top, wi, hi, SWP_NOACTIVATE);
        let rgn = CreateRoundRectRgn(0, 0, wi + 1, hi + 1, r, r);
        SetWindowRgn(hwnd, Some(rgn), true);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(Shown { hwnd, _win: win, _glass: glass })
}
