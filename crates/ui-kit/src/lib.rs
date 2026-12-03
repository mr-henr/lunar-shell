//! Lunar UI toolkit.
//!
//! Everything is drawn as Windows Visual Layer visuals. Animations run inside
//! the system compositor (DWM), so the Lunar process stays idle while nothing
//! changes.
#![cfg(windows)]

pub mod anim;
pub mod backdrop;
pub mod glass;
pub mod surface;

use windows::core::{Interface, Result};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, ContainerVisual};

pub use windows::UI::Color;
pub use windows_numerics::{Vector2, Vector3};

/// A compositor bound to a Win32 window.
pub struct Ui {
    _queue: DispatcherQueueController,
    pub compositor: Compositor,
    _target: DesktopWindowTarget,
    pub root: ContainerVisual,
    pub graphics: surface::Graphics,
}

impl Ui {
    /// Sets up composition for `hwnd`. Call once, on the window's thread.
    /// The window needs `WS_EX_NOREDIRECTIONBITMAP` to be transparent.
    pub fn new(hwnd: HWND) -> Result<Self> {
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, true)? };
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        target.SetRoot(&root)?;
        let graphics = surface::Graphics::new(&compositor)?;
        Ok(Self { _queue: queue, compositor, _target: target, root, graphics })
    }
}

/// Color from (a, r, g, b).
pub fn argb(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color { A: a, R: r, G: g, B: b }
}
