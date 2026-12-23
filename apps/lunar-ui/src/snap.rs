//! Window snapping in place of Windows' own: a window dragged to an edge of
//! the screen, or sent there with Win+arrows, fills that part of it. While
//! dragging, a pane of glass behind the window shows where it will go. Then
//! the switcher offers the other windows for the part still empty.

use lunar_core::snap::{self, Area, Arrow, Step, Zone};
use shell_win::monitors::{self, Monitor};
use shell_win::snap as win;
use shell_win::windows_list;
use std::collections::HashMap;
use std::rc::Rc;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::{anim, argb, Composition, WindowRoot};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, IsWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_APP, WM_TIMER,
};

/// A window started or stopped being dragged; see [`win::watch`].
const WM_SNAP_MOVE: u32 = WM_APP + 90;
/// Follows the pointer during a drag.
const TIMER_DRAG: usize = 92;
const DRAG_MS: u32 = 15;
/// Places the window again once its animation ended.
const TIMER_SETTLE: usize = 93;
const SETTLE_MS: u32 = 260;
/// How near an edge counts, in logical pixels.
const EDGE: f32 = 6.0;
/// Nearer than this to a border, in logical pixels, a drag resizes.
const BORDER: f32 = 9.0;
/// Space between the pane of glass and the zone's edges.
const INSET: i32 = 8;
const RADIUS: f32 = 14.0;

struct Drag {
    window: isize,
    start: Area,
    maximized: bool,
    /// Where the pointer took it, when Windows draws only an outline until
    /// the window is dropped.
    outline_from: Option<(i32, i32)>,
    /// Where it would go if dropped now.
    target: Option<(Zone, Area)>,
}

/// A window Lunar snapped.
struct Snapped {
    zone: Zone,
    /// Its bounds in the zone.
    placed: Area,
    /// And before.
    before: Area,
}

/// The part of the screen still empty and the windows already in place.
pub struct Fill {
    pub zone: Zone,
    pub work: Area,
    pub placed: Vec<isize>,
}

pub struct Snap {
    hwnd: HWND,
    _win: WindowRoot,
    glass: Glass,
    on: bool,
    drag: Option<Drag>,
    snapped: HashMap<isize, Snapped>,
    settling: Option<(isize, Area)>,
    fill: Option<Fill>,
}

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn handle_of(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

fn monitor_at((x, y): (i32, i32)) -> Option<Monitor> {
    monitors::list().into_iter().find(|m| {
        let r = m.rect;
        (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
    })
}

impl Snap {
    pub fn new(hwnd: HWND, comp: &Rc<Composition>, on: bool) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let style = GlassStyle { corner_radius: RADIUS, tint: argb(110, 40, 44, 54), edge_light: 0.4 };
        let glass = Glass::new(c, &style, &anim::implicit(c, 140, &["Offset"], &["Size"])?)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;
        let mut snap =
            Self { hwnd, _win: win, glass, on: false, drag: None, snapped: HashMap::new(), settling: None, fill: None };
        snap.set_enabled(on);
        Ok(snap)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn set_enabled(&mut self, on: bool) {
        // Turned off in Windows, it stays off.
        let on = on && win::wanted();
        if on {
            win::watch(self.hwnd, WM_SNAP_MOVE);
            win::set_windows_own(false);
        } else if self.on {
            self.end_drag();
            win::stop_watching();
            win::restore();
        }
        self.on = on;
    }

    /// The part of the screen to offer the other windows for, once.
    pub fn take_fill(&mut self) -> Option<Fill> {
        self.fill.take()
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_SNAP_MOVE if wparam.0 == 1 => self.start(lparam.0),
            WM_SNAP_MOVE => self.drop_window(lparam.0),
            WM_TIMER if wparam.0 == TIMER_DRAG => self.follow(),
            WM_TIMER if wparam.0 == TIMER_SETTLE => self.settle(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ------------------------------------------------------------ dragging

    fn start(&mut self, window: isize) {
        let hwnd = handle_of(window);
        // Moves with the arrow keys (Alt+Space, M) do not snap.
        let button = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        if !self.on || !button || !(win::can_snap(hwnd, false) || win::can_snap(hwnd, true)) {
            return;
        }
        self.drag = Some(Drag {
            window,
            start: win::bounds(hwnd),
            maximized: win::is_maximized(hwnd),
            outline_from: (!win::moves_while_dragged()).then(pointer),
            target: None,
        });
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_DRAG, DRAG_MS, None);
        }
    }

    /// Whether the dragged window moved, and was not resized.
    fn moved(drag: &Drag) -> bool {
        let now = win::bounds(handle_of(drag.window));
        now != drag.start && (drag.maximized || now.same_size(&drag.start))
    }

    /// The same for the outline of a window that has not moved yet.
    fn outline_moved(drag: &Drag, now: (i32, i32)) -> bool {
        let Some((x, y)) = drag.outline_from else { return false };
        let border = (BORDER * monitor_at((x, y)).map_or(1.0, |m| m.scale())) as i32;
        let s = drag.start;
        let inside = x >= s.left + border && x < s.right - border && y >= s.top + border && y < s.bottom - border;
        (inside || drag.maximized) && ((now.0 - x).abs() > border || (now.1 - y).abs() > border)
    }

    fn target(drag: &Drag) -> Option<(Zone, Area)> {
        let at = pointer();
        if !(Self::moved(drag) || Self::outline_moved(drag, at)) {
            return None;
        }
        let monitor = monitor_at(at)?;
        let zone = snap::under_pointer(at, area(monitor.work), (EDGE * monitor.scale()) as i32)?;
        win::can_snap(handle_of(drag.window), zone == Zone::Full).then_some((zone, area(monitor.work)))
    }

    fn follow(&mut self) {
        let Some(drag) = &mut self.drag else { return };
        if unsafe { !IsWindow(Some(handle_of(drag.window))).as_bool() } {
            self.end_drag();
            return;
        }
        let target = Self::target(drag);
        if target == drag.target {
            return;
        }
        drag.target = target;
        let window = drag.window;
        match target {
            Some((zone, work)) => {
                if let Err(e) = self.show(zone.area(work), window) {
                    log::warn!("snap: {e}");
                }
            }
            None => self.hide(),
        }
    }

    /// The pane of glass over `zone`, right behind the dragged window.
    fn show(&self, zone: Area, window: isize) -> Result<()> {
        let (w, h) = (zone.width() - INSET * 2, zone.height() - INSET * 2);
        self.glass.set_bounds(0.0, 0.0, w as f32, h as f32)?;
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(handle_of(window)),
                zone.left + INSET,
                zone.top + INSET,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }

    fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn end_drag(&mut self) -> Option<Drag> {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_DRAG);
        }
        self.hide();
        self.drag.take()
    }

    fn drop_window(&mut self, window: isize) {
        let Some(mut drag) = self.end_drag().filter(|d| d.window == window) else { return };
        // Dropped: the window itself says whether it moved.
        drag.outline_from = None;
        let hwnd = handle_of(window);
        if let Some((zone, work)) = Self::target(&drag) {
            log::info!("snap: dropped on {zone:?}");
            // Restoring it later brings it back to where the drag began.
            let before = if drag.maximized { win::normal_bounds(hwnd) } else { drag.start };
            self.place(hwnd, zone, work, before);
        } else if !win::is_maximized(hwnd) && Self::moved(&drag) {
            // Dragged away from its zone: the size it had before.
            if let Some(old) = self.snapped.remove(&window).filter(|s| s.placed.same_size(&drag.start)) {
                win::set_bounds(hwnd, snap::loosened(win::bounds(hwnd), old.before, pointer()));
            }
        } else if win::bounds(hwnd) != drag.start {
            // Resized: its own size from now on.
            self.snapped.remove(&window);
        }
    }

    // ------------------------------------------------------------- arrows

    /// Win+arrow on the window in front.
    pub fn on_arrow(&mut self, arrow: Arrow) {
        let window = windows_list::foreground();
        let hwnd = handle_of(window);
        let resizable = win::can_snap(hwnd, false);
        if !self.on || self.drag.is_some() || !(resizable || win::can_snap(hwnd, true)) {
            return;
        }
        let shown = win::visible_bounds(hwnd);
        let list = monitors::list();
        let Some(monitor) = monitor_at(shown.center()).or_else(|| list.first().copied()) else { return };
        let work = area(monitor.work);
        let zone = self.zone_of(hwnd, work);
        let before = win::normal_bounds(hwnd);
        let step = snap::step(zone, arrow);
        log::info!("snap: {arrow:?} from {zone:?}: {step:?}");
        match step {
            Step::Snap(zone) if zone == Zone::Full || resizable => self.place(hwnd, zone, work, before),
            Step::Cross(side, zone) if resizable => {
                let center = shown.center().1;
                let beside = list.iter().find(|m| match side {
                    Arrow::Left => m.rect.right == monitor.rect.left,
                    _ => m.rect.left == monitor.rect.right,
                } && (m.rect.top..m.rect.bottom).contains(&center));
                if let Some(m) = beside {
                    self.place(hwnd, zone, area(m.work), before);
                }
            }
            Step::Restore => {
                let old = self.snapped.remove(&window);
                if win::is_maximized(hwnd) {
                    win::unmaximize(hwnd);
                } else {
                    win::set_bounds(hwnd, old.map_or_else(|| snap::default_area(work), |s| s.before));
                }
            }
            Step::Minimize => windows_list::minimize(hwnd),
            _ => {}
        }
    }

    /// The zone the window is in now.
    fn zone_of(&self, hwnd: HWND, work: Area) -> Option<Zone> {
        if win::is_maximized(hwnd) {
            return Some(Zone::Full);
        }
        let now = win::bounds(hwnd);
        if let Some(s) = self.snapped.get(&(hwnd.0 as isize)).filter(|s| s.placed == now) {
            return Some(s.zone);
        }
        let shown = win::visible_bounds(hwnd);
        Zone::ALL.into_iter().find(|z| *z != Zone::Full && shown.near(&z.area(work), 2))
    }

    // ------------------------------------------------------------ placing

    /// Puts the window in `zone`. `before` is where it goes back to, unless
    /// it was in a zone already.
    pub fn place(&mut self, hwnd: HWND, zone: Zone, work: Area, before: Area) {
        let window = hwnd.0 as isize;
        self.snapped.retain(|w, _| unsafe { IsWindow(Some(handle_of(*w))) }.as_bool());
        let before = self.snapped.remove(&window).map_or(before, |s| s.before);
        if zone == Zone::Full {
            if !win::is_maximized(hwnd) {
                win::set_bounds(hwnd, before);
            }
            win::maximize(hwnd);
            return;
        }
        win::unmaximize(hwnd);
        let to = zone.area(work);
        if !win::fit(hwnd, to) {
            return;
        }
        self.snapped.insert(window, Snapped { zone, placed: win::bounds(hwnd), before });
        self.settling = Some((window, to));
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SETTLE, SETTLE_MS, None);
        }
        self.fill = self.look_for_room(window, zone, work);
    }

    /// Leaving the maximized state is animated, and a monitor with another
    /// scale resizes the window: fit it again after that.
    fn settle(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SETTLE);
        }
        let Some((window, to)) = self.settling.take() else { return };
        let hwnd = handle_of(window);
        let Some(s) = self.snapped.get_mut(&window).filter(|s| s.placed == win::bounds(hwnd)) else { return };
        if !win::visible_bounds(hwnd).near(&to, 1) && win::fit(hwnd, to) {
            s.placed = win::bounds(hwnd);
        }
    }

    fn look_for_room(&self, window: isize, zone: Zone, work: Area) -> Option<Fill> {
        if !win::assist_wanted() {
            log::info!("snap: Windows' settings ask for no windows beside it");
            return None;
        }
        let mut taken = vec![zone];
        let mut placed = vec![window];
        for w in windows_list::enumerate_all() {
            if w.hwnd == window || w.minimized {
                continue;
            }
            let Some(z) = self.zone_of(w.handle(), work) else { continue };
            // A maximized window behind is not in the way.
            if z != Zone::Full && win::shows_at(w.handle(), z.area(work).center()) {
                taken.push(z);
                placed.push(w.hwnd);
            }
        }
        let room = snap::to_fill(&taken);
        log::info!("snap: taken {taken:?}, room in {room:?}");
        room.map(|zone| Fill { zone, work, placed })
    }

    pub fn shutdown(&mut self) {
        self.set_enabled(false);
    }
}
