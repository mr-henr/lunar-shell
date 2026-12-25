//! Lunar's screen saver: `lunar-ui /s`, started by Windows when nobody uses
//! the PC, in a process that ends when someone is back.
//!
//! The scene is a handful of still pictures in the Visual Layer; a timer
//! moves them a few times a second (see
//! [`lunar_core::screensaver::frame_ms`]) and nothing is drawn again but the
//! clock, once a minute. The timer stops while Windows has the display off
//! or, unless the settings say otherwise, on battery. Locking is Windows'
//! own: it runs the screen saver on a desktop apart and asks for the PIN
//! when this process ends.
//!
//! `/p <window>` draws in the small monitor of Windows' screen saver dialog
//! and `/c` opens Lunar's settings. `--at <seconds>` starts later in the
//! scene, to check one moment of it.

use lunar_core::config::{self, Config, ScreensaverStyle};
use lunar_core::i18n::Lang;
use lunar_core::screensaver::{self as scene, Request};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{argb, Color, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY, POWERBROADCAST_SETTING,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, SetFocus, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE,
    HWND_TOPMOST, MSG, PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, SW_SHOWNOACTIVATE,
    WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POINTERDOWN,
    WM_POINTERUP, WM_POWERBROADCAST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_CHILD, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_POPUP,
};
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};

const CLASS: PCWSTR = w!("LunarShell.ScreenSaver");
const FONT: &str = "Segoe UI Variable Display";
/// `SC_SCREENSAVE`: Windows wants to open the screen saver.
const SCREENSAVE: u32 = 0xF140;
const TIMER_FRAME: usize = 1;
/// Once a second: the clock's minute, and keys that went to another window.
const TIMER_SECOND: usize = 2;
/// Pixels the mouse may move without anyone being back (a bumped desk).
const MOUSE_SLACK: i32 = 8;
/// The hand that clicked "Lock" or "Try" is still on the mouse: moving it
/// closes nothing this soon after opening. Keys and buttons always do.
const HAND_LEAVES: Duration = Duration::from_secs(2);
/// Set in a key message's `lparam` when the key was already down.
const KEY_REPEATS: isize = 1 << 30;

const CORONA: &[u8] = include_bytes!("../res/screensaver/corona.jpg");
const MOON: (&[u8], &[u8]) =
    (include_bytes!("../res/screensaver/moon.jpg"), include_bytes!("../res/screensaver/moon-mask.png"));
const EARTH: (&[u8], &[u8]) =
    (include_bytes!("../res/screensaver/earth.jpg"), include_bytes!("../res/screensaver/earth-mask.png"));
const TERRAIN: (&[u8], &[u8]) =
    (include_bytes!("../res/screensaver/terrain.jpg"), include_bytes!("../res/screensaver/terrain-mask.png"));
/// A little larger than the screen, which it must fill also when the scene
/// is moved to spare the pixels.
const CORONA_SCALE: f32 = 1.03;
/// Width and height of the pictures of the corona and of the ground, in
/// percent of the screen's height.
const CORONA_SIZE: (f32, f32) = (100.0 * 16.0 / 9.0 * CORONA_SCALE, 100.0 * CORONA_SCALE);
const GROUND_SIZE: (f32, f32) = (100.0 * 16.0 / 9.0, 100.0 * 580.0 / 1080.0);
/// The sun's center from the top.
const SUN_Y: f32 = 43.0;

thread_local! {
    static SAVER: RefCell<Option<Saver>> = const { RefCell::new(None) };
}

/// The parts of a scene that move.
enum Parts {
    Eclipse { sun: [SpriteVisual; 2], moon: SpriteVisual, corona: SpriteVisual, beads: [SpriteVisual; 2] },
    Orbit { light: SpriteVisual, moon: SpriteVisual },
    Horizon { earth: SpriteVisual },
}

struct Scene {
    parts: Parts,
    /// Everything but the background, moved a little each minute.
    layer: ContainerVisual,
    /// The clock and the date.
    texts: [SpriteVisual; 2],
    minute: u64,
}

/// Where a scene is drawn: the middle of the screen, across and down, and
/// the pixels in one percent of its height.
#[derive(Clone, Copy)]
struct Place {
    w: f32,
    h: f32,
    unit: f32,
}

impl Place {
    fn new(area: RECT) -> Self {
        let (w, h) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
        // An upright monitor is narrower than the scenes need.
        Self { w, h, unit: h.min(w / 1.2).max(1.0) / 100.0 }
    }

    /// Pixels of a point `x` percent from the middle and `y` from the top.
    fn at(&self, x: f32, y: f32) -> Vector3 {
        Vector3 { x: self.w / 2.0 + x * self.unit, y: self.h / 2.0 + (y - 50.0) * self.unit, z: 0.0 }
    }
}

struct Saver {
    hwnd: HWND,
    comp: Composition,
    root: WindowRoot,
    cfg: Config,
    lang: Lang,
    scene: Option<Scene>,
    place: Place,
    started: Instant,
    /// Seconds into the scene at the start (`--at`).
    ahead: f64,
    /// Inside Windows' dialog: nobody ends it but the dialog.
    preview: bool,
    display_on: bool,
    mouse: POINT,
    last_input: u32,
    notify: Option<HPOWERNOTIFY>,
    /// A key or a button went down: it closes when it comes up, so that the
    /// window under it does not get the rest of the press.
    leaving: bool,
}

fn lang(cfg: &Config) -> Lang {
    cfg.shell.language.resolve(&shell_win::sysinfo::locale_name())
}

fn last_input() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let _ = unsafe { GetLastInputInfo(&mut info) };
    info.dwTime
}

/// Does what Windows asks. `args` are all of the process' arguments.
pub fn run(request: Request, args: &[String]) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let parent = match request {
        Request::Configure => {
            if let Ok(dock) = unsafe { FindWindowW(crate::window::CLASS_DOCK, None) } {
                unsafe {
                    let _ = SetForegroundWindow(dock);
                    let _ = PostMessageW(Some(dock), crate::window::WM_SAVER_SETTINGS, WPARAM(0), LPARAM(0));
                }
            }
            return 0;
        }
        Request::Preview(window) => Some(HWND(window as *mut _)),
        Request::Show => None,
    };
    let name = if parent.is_some() { w!("Local\\LunarShell.SaverPreview") } else { shell_win::screensaver::RUNNING };
    let _mutex = unsafe { CreateMutexW(None, false, name) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS && parent.is_none() {
        return 0;
    }
    let mut cfg = std::fs::read_to_string(config::config_path())
        .ok()
        .and_then(|t| Config::from_toml(&t).map_err(|e| log::warn!("settings not read: {e}")).ok())
        .unwrap_or_default();
    cfg.sanitize();
    let ahead =
        args.iter().position(|a| a == "--at").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    shell_win::monitors::set_choice(cfg.shell.display);
    if let Err(e) = open(cfg, parent, ahead) {
        log::error!("screen saver: {e}");
        return 1;
    }
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    SAVER.with(|s| s.borrow_mut().take());
    let used = shell_win::sysinfo::process_usage();
    log::info!(
        "screen saver closed: cpu {:.2} s, private {:.1} MB",
        used.cpu_time as f64 / 1e7,
        used.private as f64 / 1_048_576.0
    );
    0
}

/// Every monitor together.
fn whole_screen() -> (i32, i32, i32, i32) {
    let get = |m| unsafe { GetSystemMetrics(m) };
    (get(SM_XVIRTUALSCREEN), get(SM_YVIRTUALSCREEN), get(SM_CXVIRTUALSCREEN), get(SM_CYVIRTUALSCREEN))
}

fn open(cfg: Config, parent: Option<HWND>, ahead: f64) -> Result<()> {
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
    let ((x, y, w, h), style, ex) = match parent {
        Some(p) => {
            let mut r = RECT::default();
            unsafe { GetClientRect(p, &mut r)? };
            ((0, 0, r.right, r.bottom), WS_CHILD, WS_EX_NOREDIRECTIONBITMAP)
        }
        None => (whole_screen(), WS_POPUP, WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST),
    };
    // Windows with an owner stay out of the dock and of Alt + Tab. A tool
    // window would too, but the dock would not see it as full screen.
    let owner = match parent {
        Some(p) => p,
        None => unsafe {
            let hidden = WINDOW_EX_STYLE(0);
            CreateWindowExW(hidden, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None)?
        },
    };
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(ex.0),
            CLASS,
            w!("Lunar Screen Saver"),
            WINDOW_STYLE(style.0),
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(instance.into()),
            None,
        )?
    };
    let comp = Composition::new()?;
    let root = comp.attach(hwnd)?;
    let mut mouse = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut mouse);
    }
    let mut saver = Saver {
        hwnd,
        root,
        lang: lang(&cfg),
        scene: None,
        place: Place::new(RECT::default()),
        started: Instant::now(),
        ahead,
        preview: parent.is_some(),
        display_on: true,
        mouse,
        last_input: last_input(),
        notify: None,
        leaving: false,
        comp,
        cfg,
    };
    saver.build()?;
    if !saver.preview {
        let to = windows::Win32::Foundation::HANDLE(hwnd.0);
        saver.notify = unsafe {
            RegisterPowerSettingNotification(to, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE).ok()
        };
    }
    let preview = saver.preview;
    SAVER.with(|s| *s.borrow_mut() = Some(saver));
    unsafe {
        let _ = ShowWindow(hwnd, if preview { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !preview {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }
    Ok(())
}

impl Saver {
    fn style(&self) -> ScreensaverStyle {
        self.cfg.screensaver.style
    }

    /// Only black: on battery, unless the settings say otherwise.
    fn dark(&self) -> bool {
        !self.preview && !self.cfg.screensaver.on_battery && shell_win::desktop::on_battery()
    }

    /// Draws everything again: at the start, and when the monitors or the
    /// power source change.
    fn build(&mut self) -> Result<()> {
        self.scene = None;
        let c = &self.comp.compositor;
        let children = self.root.root.Children()?;
        children.RemoveAll()?;
        let black = c.CreateSpriteVisual()?;
        black.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        black.SetBrush(&c.CreateColorBrushWithColor(argb(255, 0, 0, 0))?)?;
        children.InsertAtTop(&black)?;
        let area = if self.preview {
            let mut r = RECT::default();
            unsafe { GetClientRect(self.hwnd, &mut r)? };
            r
        } else {
            // The scene is on the monitor of the dock; the others are black.
            let (x, y, ..) = whole_screen();
            let r = shell_win::monitors::chosen().rect;
            RECT { left: r.left - x, top: r.top - y, right: r.right - x, bottom: r.bottom - y }
        };
        self.place = Place::new(area);
        let dark = self.dark();
        if !dark {
            let screen = c.CreateContainerVisual()?;
            screen.SetOffset(Vector3 { x: area.left as f32, y: area.top as f32, z: 0.0 })?;
            screen.SetSize(Vector2 { x: self.place.w, y: self.place.h })?;
            screen.SetClip(&c.CreateInsetClip()?)?;
            children.InsertAtTop(&screen)?;
            let layer = c.CreateContainerVisual()?;
            let parts = self.parts(&screen, &layer)?;
            let texts = [c.CreateSpriteVisual()?, c.CreateSpriteVisual()?];
            for t in &texts {
                layer.Children()?.InsertAtTop(t)?;
            }
            self.scene = Some(Scene { parts, layer, texts, minute: u64::MAX });
            self.frame()?;
            self.clock()?;
        }
        // Decoding the pictures needed more than showing them does.
        self.comp.graphics.trim();
        shell_win::sysinfo::compact_heap();
        self.run_timers();
        log::info!(
            "screen saver: {:?} on {}x{}{}{}",
            self.style(),
            self.place.w,
            self.place.h,
            if self.preview { ", preview" } else { "" },
            if dark { ", only black (on battery)" } else { "" },
        );
        Ok(())
    }

    /// Timers run only while there is something to move and someone could
    /// see it.
    fn run_timers(&self) {
        let moving = self.scene.is_some() && self.display_on;
        let frame = scene::frame_ms(self.style(), crate::theme::animations());
        unsafe {
            if moving {
                SetTimer(Some(self.hwnd), TIMER_FRAME, frame, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_FRAME);
            }
            if moving || !self.preview {
                SetTimer(Some(self.hwnd), TIMER_SECOND, 1000, None);
            }
        }
    }

    /// A sprite `w` x `h` percent, turning around its middle.
    fn sprite(&self, brush: &CompositionSurfaceBrush, (w, h): (f32, f32)) -> Result<SpriteVisual> {
        let s = self.comp.compositor.CreateSpriteVisual()?;
        s.SetBrush(brush)?;
        s.SetSize(Vector2 { x: w * self.place.unit, y: h * self.place.unit })?;
        s.SetAnchorPoint(Vector2 { x: 0.5, y: 0.5 })?;
        Ok(s)
    }

    /// A picture of the program at the size it is shown, cut out by its mask.
    fn cut_out(&self, (picture, mask): (&[u8], &[u8]), (w, h): (f32, f32)) -> Result<CompositionSurfaceBrush> {
        let (pw, ph) = self.pixels((w, h));
        let missing = || windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL);
        let mut px = shell_win::picture::cover(picture, pw, ph).ok_or_else(missing)?;
        let mask = shell_win::picture::cover(mask, pw, ph).ok_or_else(missing)?;
        scene::cut_out(&mut px, &mask);
        self.surface(&px, pw, ph)
    }

    fn pixels(&self, (w, h): (f32, f32)) -> (u32, u32) {
        (((w * self.place.unit).round() as u32).max(1), ((h * self.place.unit).round() as u32).max(1))
    }

    fn surface(&self, px: &[u8], w: u32, h: u32) -> Result<CompositionSurfaceBrush> {
        let brush = self.comp.graphics.image_brush_sized(w, h, px, w, h)?;
        brush.SetStretch(windows::UI::Composition::CompositionStretch::Fill)?;
        Ok(brush)
    }

    fn disc(&self, size: f32, stops: &[(f32, Color)]) -> Result<SpriteVisual> {
        // Wide glows are smooth enough at half the size.
        let most = if size > 60.0 { 0.5 } else { 1.0 };
        let px = ((size * self.place.unit * most).round() as u32).max(4);
        self.sprite(&self.comp.graphics.disc(px, stops)?, (size, size))
    }

    fn stars(&self, screen: &ContainerVisual, count: usize) -> Result<()> {
        let star = self.comp.graphics.disc(8, &[(0.0, argb(255, 255, 255, 255)), (1.0, argb(255, 255, 255, 255))])?;
        for (x, y, size, light) in scene::stars(count) {
            let s = self.sprite(&star, (size.max(1.6 / self.place.unit), size.max(1.6 / self.place.unit)))?;
            s.SetOffset(Vector3 { x: x * self.place.w, y: y * self.place.h, z: 0.0 })?;
            s.SetOpacity(light)?;
            screen.Children()?.InsertAtTop(&s)?;
        }
        Ok(())
    }

    /// Puts the pictures of the scene in place, from back to front: what
    /// fills the screen in `screen`, the rest in `layer`, which goes over it.
    fn parts(&self, screen: &ContainerVisual, layer: &ContainerVisual) -> Result<Parts> {
        let c = &self.comp.compositor;
        let on_screen = |v: &SpriteVisual| screen.Children()?.InsertAtTop(v);
        let on_layer = |v: &SpriteVisual| layer.Children()?.InsertAtTop(v);
        let middle = self.place.at(0.0, 50.0);
        Ok(match self.style() {
            ScreensaverStyle::Eclipse => {
                screen.Children()?.InsertAtTop(layer)?;
                let glow = self.disc(
                    150.0,
                    &[
                        (0.0, argb(170, 255, 122, 69)),
                        (0.17, argb(170, 255, 122, 69)),
                        (0.34, argb(85, 176, 50, 26)),
                        (0.59, argb(34, 64, 16, 8)),
                        (0.88, argb(0, 64, 16, 8)),
                    ],
                )?;
                let (w, h) = self.pixels(CORONA_SIZE);
                let mut px = shell_win::picture::cover(CORONA, w, h).unwrap_or_else(|| vec![0; (w * h * 4) as usize]);
                if self.place.w > w as f32 + 2.0 {
                    // A wider screen shows where the picture ends.
                    scene::fade_sides(&mut px, w, w / 6);
                }
                let corona = self.sprite(&self.surface(&px, w, h)?, CORONA_SIZE)?;
                let sun = self.disc(
                    39.4,
                    &[
                        (0.0, argb(255, 255, 246, 232)),
                        (0.55, argb(255, 255, 246, 232)),
                        (0.82, argb(255, 255, 220, 176)),
                        (1.0, argb(255, 255, 156, 92)),
                    ],
                )?;
                let moon = self.disc(40.6, &[(0.0, argb(255, 5, 3, 4)), (1.0, argb(255, 5, 3, 4))])?;
                let bead = || {
                    self.disc(
                        36.0,
                        &[
                            (0.0, argb(255, 255, 255, 255)),
                            (0.08, argb(255, 255, 255, 255)),
                            (0.16, argb(204, 255, 226, 196)),
                            (0.37, argb(85, 255, 148, 92)),
                            (0.93, argb(0, 255, 148, 92)),
                        ],
                    )
                };
                let beads = [bead()?, bead()?];
                let sun_at = self.place.at(0.0, SUN_Y);
                for v in [&glow, &sun] {
                    v.SetOffset(sun_at)?;
                }
                // The sun in the picture stays over the sun.
                corona.SetOffset(self.place.at(0.0, SUN_Y + (50.0 - SUN_Y) * CORONA_SCALE))?;
                beads[0].SetOffset(self.place.at(19.4, SUN_Y - 3.0))?;
                beads[1].SetOffset(self.place.at(-19.4, SUN_Y + 3.0))?;
                for v in [&glow, &corona, &sun, &moon, &beads[0], &beads[1]] {
                    on_layer(v)?;
                }
                Parts::Eclipse { sun: [glow, sun], moon, corona, beads }
            }
            ScreensaverStyle::Orbit => {
                let warm = c.CreateRadialGradientBrush()?;
                let stops = warm.ColorStops()?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, argb(255, 23, 10, 10))?)?;
                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, argb(255, 5, 3, 4))?)?;
                let sky = c.CreateSpriteVisual()?;
                sky.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
                sky.SetBrush(&warm)?;
                on_screen(&sky)?;
                self.stars(screen, 70)?;
                screen.Children()?.InsertAtTop(layer)?;
                let dot =
                    self.comp.graphics.disc(16, &[(0.0, argb(255, 255, 217, 202)), (1.0, argb(255, 255, 217, 202))])?;
                for i in 0..12u8 {
                    let a = f32::from(i) * std::f32::consts::TAU / 12.0;
                    let d = self.sprite(&dot, (0.8, 0.8))?;
                    d.SetOffset(self.place.at(32.0 * a.sin(), 50.0 - 32.0 * a.cos()))?;
                    d.SetOpacity(if i % 3 == 0 { 0.95 } else { 0.35 })?;
                    on_layer(&d)?;
                }
                let u = self.place.unit;
                let (side, _) = self.pixels((76.0, 76.0));
                let light = scene::orbit_pixels(side, 36.9 * u, (0.22 * u).max(1.4));
                let light = self.sprite(&self.surface(&light, side, side)?, (76.0, 76.0))?;
                light.SetOffset(middle)?;
                on_layer(&light)?;
                let moon = self.sprite(&self.cut_out(MOON, (11.0, 11.0))?, (11.0, 11.0))?;
                on_layer(&moon)?;
                Parts::Orbit { light, moon }
            }
            ScreensaverStyle::Horizon => {
                self.stars(screen, 90)?;
                let earth = self.sprite(&self.cut_out(EARTH, (36.0, 36.0))?, (36.0, 36.0))?;
                on_screen(&earth)?;
                // The ground reaches both sides of wider screens too.
                let ground = self.sprite(&self.cut_out(TERRAIN, GROUND_SIZE)?, GROUND_SIZE)?;
                let (w, h) = (GROUND_SIZE.0 * self.place.unit, GROUND_SIZE.1 * self.place.unit);
                ground.SetSize(Vector2 { x: w.max(self.place.w), y: h })?;
                ground.SetAnchorPoint(Vector2 { x: 0.5, y: 1.0 })?;
                ground.SetOffset(Vector3 { x: self.place.w / 2.0, y: self.place.h, z: 0.0 })?;
                on_screen(&ground)?;
                screen.Children()?.InsertAtTop(layer)?;
                Parts::Horizon { earth }
            }
        })
    }

    /// Seconds into the scene; one good moment of it when Windows'
    /// animations are off.
    fn seconds(&self) -> f64 {
        if crate::theme::animations() || self.ahead > 0.0 {
            return self.started.elapsed().as_secs_f64() + self.ahead;
        }
        match self.style() {
            ScreensaverStyle::Eclipse => scene::ECLIPSE_S * 0.23,
            _ => scene::EARTH_RISE_S * 0.62,
        }
    }

    /// Moves the parts to where they are now.
    fn frame(&self) -> Result<()> {
        let Some(s) = &self.scene else { return Ok(()) };
        match &s.parts {
            Parts::Eclipse { sun, moon, corona, beads } => {
                let e = scene::eclipse(self.seconds());
                moon.SetOffset(self.place.at(e.moon.0, SUN_Y + e.moon.1))?;
                for v in sun {
                    v.SetOpacity(e.sun)?;
                }
                corona.SetOpacity(e.corona)?;
                beads[0].SetOpacity(e.beads.0)?;
                beads[1].SetOpacity(e.beads.1)?;
            }
            Parts::Orbit { light, moon } => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                // Every time zone changes the minute at the same moment.
                let a = scene::orbit_angle((now.as_millis() % 60_000) as u32);
                light.SetRotationAngleInDegrees(a)?;
                let r = a.to_radians();
                moon.SetOffset(self.place.at(36.9 * r.sin(), 50.0 - 36.9 * r.cos()))?;
            }
            Parts::Horizon { earth } => {
                let (x, y) = scene::earth(self.seconds());
                // Its middle, at 63% of a 16:9 screen when it is highest.
                earth.SetOffset(self.place.at(41.0 + x, 27.0 + y))?;
            }
        }
        Ok(())
    }

    /// Writes the time and the date again when the minute changed.
    fn clock(&mut self) -> Result<()> {
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let minute = unix.as_secs() / 60;
        let (place, style, lang) = (self.place, self.style(), self.lang);
        let mut time = self.cfg.topbar.time_picture().replace(":ss", "");
        if self.cfg.topbar.clock_hours == lunar_core::config::ClockHours::H12 {
            time = "h:mm".into();
        }
        let Some(s) = self.scene.as_mut().filter(|s| s.minute != minute) else { return Ok(()) };
        s.minute = minute;
        let (dx, dy) = scene::drift(minute);
        let time = shell_win::sysinfo::time_picture(&time);
        let date = if lang == Lang::PtBr { "dddd, d 'de' MMMM" } else { "dddd, MMMM d" };
        let date = crate::window::local_date(date, lang);
        // Size and top of each line, and whether they are centered.
        let (clock, day, centered) = match style {
            ScreensaverStyle::Eclipse => ((13.0, 73.5), (3.1, 88.5), true),
            ScreensaverStyle::Orbit => ((19.0, 38.5), (3.1, 60.0), true),
            ScreensaverStyle::Horizon => ((19.0, 12.0), (3.1, 33.0), false),
        };
        for (sprite, text, (size, top), weight, alpha) in
            [(&s.texts[0], time, clock, Weight::Light, 255), (&s.texts[1], date, day, Weight::Regular, 209)]
        {
            let image = self.comp.graphics.text(
                &text,
                &TextStyle {
                    font: FONT,
                    size: size * place.unit,
                    weight,
                    color: argb(alpha, 255, 255, 255),
                    max_width: place.w,
                },
            )?;
            sprite.SetBrush(&image.brush)?;
            sprite.SetSize(Vector2 { x: image.width, y: image.height })?;
            let x = if centered { (place.w - image.width) / 2.0 } else { place.w * 0.07 };
            // The digits are as tall as 0.7 of the size, in the middle of a
            // line as tall as the size.
            let y = place.at(0.0, top + 0.85 * size).y - image.baseline;
            sprite.SetOffset(Vector3 { x: x.round(), y: y.round(), z: 0.0 })?;
        }
        let still = matches!(s.parts, Parts::Horizon { .. });
        let k = if still { 1.0 } else { 0.8 };
        s.layer.SetSize(Vector2 { x: place.w, y: place.h })?;
        s.layer.SetOffset(Vector3 { x: (dx * k * place.unit).round(), y: (dy * k * place.unit).round(), z: 0.0 })?;
        // The picture of the minute before is given back.
        self.comp.graphics.trim();
        Ok(())
    }

    fn on_timer(&mut self, id: usize) -> bool {
        let drawn = match id {
            TIMER_FRAME => self.frame(),
            _ => self.clock(),
        };
        if let Err(e) = drawn {
            // The graphics driver was restarted, for example.
            log::warn!("screen saver: {e}; drawing again");
            match self.new_graphics().and_then(|_| self.build()) {
                Ok(()) => {}
                Err(e) => {
                    log::error!("screen saver: {e}");
                    return true;
                }
            }
        }
        if id == TIMER_SECOND && !self.preview {
            if self.leaving {
                // Still held, or its end went to another window.
                return true;
            }
            // Another window may have kept the keyboard, or come over it.
            if unsafe { GetForegroundWindow() } != self.hwnd {
                if last_input() != self.last_input && self.started.elapsed().as_secs() >= 2 {
                    return true;
                }
                unsafe {
                    let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, keep);
                }
            }
        }
        false
    }

    fn new_graphics(&mut self) -> Result<()> {
        self.comp.graphics = ui_kit::surface::Graphics::new(&self.comp.compositor, false)?;
        Ok(())
    }

    fn mouse_moved(&self, by: i32) -> bool {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.is_ok() && (p.x - self.mouse.x).abs().max((p.y - self.mouse.y).abs()) > by
    }

    /// Handles a message; true closes the screen saver.
    fn on_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        match msg {
            WM_TIMER => return self.on_timer(wparam.0),
            WM_POWERBROADCAST if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 => {
                // SAFETY: Windows passes a POWERBROADCAST_SETTING with this
                // event, valid during the message.
                let change = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
                if change.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                    let on = change.Data[0] != 0;
                    if on != self.display_on {
                        self.display_on = on;
                        log::info!("screen saver: display {}", if on { "on" } else { "off" });
                        self.run_timers();
                    }
                }
            }
            WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE => {
                if self.dark() == self.scene.is_some() {
                    self.rebuild();
                }
            }
            WM_DISPLAYCHANGE => {
                let (x, y, w, h) = whole_screen();
                if !self.preview {
                    unsafe {
                        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
                    }
                }
                self.rebuild();
            }
            _ if self.preview => {}
            WM_MOUSEMOVE if self.started.elapsed() < HAND_LEAVES => {
                self.last_input = last_input();
                let _ = unsafe { GetCursorPos(&mut self.mouse) };
            }
            WM_MOUSEMOVE => return self.mouse_moved(MOUSE_SLACK),
            WM_ACTIVATE => return (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE,
            // The key that pressed "Try" may still be down and repeating.
            WM_KEYDOWN | WM_SYSKEYDOWN if lparam.0 & KEY_REPEATS != 0 => {}
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_POINTERDOWN => {
                self.leaving = true;
            }
            WM_KEYUP | WM_SYSKEYUP | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_POINTERUP => return self.leaving,
            WM_MOUSEWHEEL => return true,
            _ => {}
        }
        false
    }

    fn rebuild(&mut self) {
        if let Err(e) = self.build() {
            log::error!("screen saver: {e}");
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        if let Some(n) = self.notify.take() {
            unsafe {
                let _ = UnregisterPowerSettingNotification(n);
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        // Never a second one over this one.
        WM_SYSCOMMAND if (wparam.0 & 0xFFF0) as u32 == SCREENSAVE => return LRESULT(0),
        _ => {}
    }
    let (close, preview) = SAVER.with(|s| match s.try_borrow_mut().as_deref_mut() {
        Ok(Some(saver)) => (saver.on_message(msg, wparam, lparam), saver.preview),
        _ => (false, true),
    });
    if close {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    if msg == WM_SETCURSOR && !preview {
        unsafe { SetCursor(None) };
        return LRESULT(1);
    }
    if msg == WM_CLOSE {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
