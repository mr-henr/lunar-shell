//! How panels come and go. A panel grows a little and fades in from the
//! item that opened it, and leaves the same way, faster. Everything runs in
//! the system compositor; Lunar only sets a one-shot timer to hide the
//! window at the end. With Windows' animations off, nothing moves.

use std::any::Any;
use std::cell::RefCell;
use ui_kit::anim::{duration, ease, CLOSE_MS, OPEN_MS};
use ui_kit::Vector3;
use windows::core::{h, Result};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetCursorPos, GetWindowRect, KillTimer, SetTimer, ShowWindow, SW_HIDE,
};
use windows::UI::Composition::ContainerVisual;

/// Fires on a panel's window when it has finished closing: the panel calls
/// [`finish`] and lets go of what it kept drawn until then.
pub const TIMER_CLOSED: usize = 0x4C43;
/// Destroys a window retired with [`retire`].
const TIMER_RETIRED: usize = 0x4C44;

/// Size a panel opens from and closes to.
const SMALL: f32 = 0.96;
/// How close to a panel the pointer must be to count as what opened it, in
/// physical pixels.
const NEAR: i32 = 90;

thread_local! {
    /// Windows on their way out: they still show, but take no input.
    static CLOSING: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// Retired windows with what keeps their visuals alive.
    static RETIRED: RefCell<Vec<(isize, Box<dyn Any>)>> = const { RefCell::new(Vec::new()) };
}

fn forget(hwnd: HWND) -> bool {
    CLOSING.with(|c| {
        let mut list = c.borrow_mut();
        let before = list.len();
        list.retain(|h| *h != hwnd.0 as isize);
        list.len() != before
    })
}

/// The window is on its way out: input on it must be ignored.
pub fn closing(hwnd: HWND) -> bool {
    CLOSING.with(|c| c.borrow().contains(&(hwnd.0 as isize)))
}

/// Takes back a close under way, because the window opens again.
pub fn cancel_close(hwnd: HWND) {
    if forget(hwnd) {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_CLOSED);
        }
    }
}

/// The point of the window nearest the pointer when it is close by (the
/// item just clicked), else the middle of the top edge.
fn origin(hwnd: HWND) -> (f32, f32) {
    let mut p = POINT::default();
    let mut r = RECT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let (x, y) = (p.x.clamp(r.left, r.right.max(r.left)), p.y.clamp(r.top, r.bottom.max(r.top)));
    if (x - p.x).abs() <= NEAR && (y - p.y).abs() <= NEAR {
        ((x - r.left) as f32, (y - r.top) as f32)
    } else {
        ((r.right - r.left) as f32 / 2.0, 0.0)
    }
}

/// Brings in a panel whose window already has its size and place. Call it
/// just before the window shows.
pub fn open(hwnd: HWND, root: &ContainerVisual) {
    cancel_close(hwnd);
    if let Err(e) = try_open(hwnd, root) {
        log::warn!("opening animation: {e}");
    }
}

fn try_open(hwnd: HWND, root: &ContainerVisual) -> Result<()> {
    for p in [h!("Scale"), h!("Opacity")] {
        root.StopAnimation(p)?;
    }
    root.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
    root.SetOpacity(1.0)?;
    if !crate::theme::animations() {
        return Ok(());
    }
    let (ox, oy) = origin(hwnd);
    root.SetCenterPoint(Vector3 { x: ox, y: oy, z: 0.0 })?;
    let c = root.Compositor()?;
    let ease = ease(&c)?;
    let scale = c.CreateVector3KeyFrameAnimation()?;
    scale.InsertKeyFrame(0.0, Vector3 { x: SMALL, y: SMALL, z: 1.0 })?;
    scale.InsertKeyFrameWithEasingFunction(1.0, Vector3 { x: 1.0, y: 1.0, z: 1.0 }, &ease)?;
    scale.SetDuration(duration(OPEN_MS))?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.InsertKeyFrame(0.0, 0.0)?;
    fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
    fade.SetDuration(duration(OPEN_MS))?;
    root.StartAnimation(h!("Scale"), &scale)?;
    root.StartAnimation(h!("Opacity"), &fade)
}

fn try_close(root: &ContainerVisual) -> Result<()> {
    let c = root.Compositor()?;
    let ease = ease(&c)?;
    let scale = c.CreateVector3KeyFrameAnimation()?;
    scale.InsertKeyFrameWithEasingFunction(1.0, Vector3 { x: SMALL, y: SMALL, z: 1.0 }, &ease)?;
    scale.SetDuration(duration(CLOSE_MS))?;
    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
    fade.SetDuration(duration(CLOSE_MS))?;
    root.StartAnimation(h!("Scale"), &scale)?;
    root.StartAnimation(h!("Opacity"), &fade)
}

/// Starts the closing animation, and gives the keyboard back to the window
/// behind at once. Returns true when the window is hidden already
/// (animations are off): nothing more will come. Otherwise
/// [`TIMER_CLOSED`] fires on the window at the end.
#[must_use]
pub fn close(hwnd: HWND, root: &ContainerVisual) -> bool {
    let animated = crate::theme::animations() && try_close(root).is_ok();
    if !animated {
        hide_now(hwnd);
        return true;
    }
    if !closing(hwnd) {
        CLOSING.with(|c| c.borrow_mut().push(hwnd.0 as isize));
    }
    if unsafe { SetTimer(Some(hwnd), TIMER_CLOSED, CLOSE_MS, None) } == 0 {
        hide_now(hwnd);
        return true;
    }
    shell_win::windows_list::give_focus_back(hwnd);
    false
}

/// Hides the window with no animation, also in the middle of one.
pub fn hide_now(hwnd: HWND) {
    cancel_close(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Answers [`TIMER_CLOSED`]: hides the window. True when it was closing.
pub fn finish(hwnd: HWND) -> bool {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_CLOSED);
    }
    let was = forget(hwnd);
    if was {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    was
}

/// Fades a one-time window (a menu, a tip) out and destroys it. `keep` holds
/// its visuals until then.
pub fn retire(hwnd: HWND, root: &ContainerVisual, keep: Box<dyn Any>) {
    let animated = crate::theme::animations()
        && try_close(root).is_ok()
        && unsafe { SetTimer(Some(hwnd), TIMER_RETIRED, CLOSE_MS, Some(retired)) } != 0;
    if !animated {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    CLOSING.with(|c| c.borrow_mut().push(hwnd.0 as isize));
    RETIRED.with(|r| r.borrow_mut().push((hwnd.0 as isize, keep)));
    shell_win::windows_list::give_focus_back(hwnd);
}

unsafe extern "system" fn retired(hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_RETIRED);
        let _ = DestroyWindow(hwnd);
    }
    forget(hwnd);
    let kept = RETIRED.with(|r| {
        let mut list = r.borrow_mut();
        list.iter().position(|(h, _)| *h == hwnd.0 as isize).map(|i| list.swap_remove(i))
    });
    drop(kept);
}

/// Gives a window the shape of the glass inside it, so clicks outside the
/// corners reach what is behind. Windows cuts a region in whole pixels:
/// its corners are left a little fuller than the glass, whose own smooth
/// edge is then the one that shows.
pub fn shape(hwnd: HWND, (x, y): (i32, i32), (w, h): (i32, i32), radius: f32) {
    let r = lunar_core::layout::region_radius(radius);
    let d = (r * 2.0) as i32;
    unsafe {
        let rgn = CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, d, d);
        SetWindowRgn(hwnd, Some(rgn), true);
    }
}
