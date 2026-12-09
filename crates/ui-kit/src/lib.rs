//! Lunar UI toolkit.
//!
//! Everything is drawn as Windows Visual Layer visuals. Animations run inside
//! the system compositor (DWM), so the Lunar process stays idle while nothing
//! changes.
#![cfg(windows)]

pub mod anim;
pub mod backdrop;
pub mod glass;
pub mod ink;
pub mod rounded;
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

/// Composition resources shared by every window on one UI thread.
pub struct Composition {
    _queue: DispatcherQueueController,
    pub compositor: Compositor,
    pub graphics: surface::Graphics,
}

impl Composition {
    /// Sets up composition for the calling thread. Call once per UI thread,
    /// before creating any [`WindowRoot`].
    pub fn new() -> Result<Self> {
        Self::with_renderer(false)
    }

    /// Like [`Self::new`]; `software` draws surfaces with WARP instead of
    /// the graphics driver.
    pub fn with_renderer(software: bool) -> Result<Self> {
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let compositor = Compositor::new()?;
        let graphics = surface::Graphics::new(&compositor, software)?;
        Ok(Self { _queue: queue, compositor, graphics })
    }

    /// Binds a visual tree to `hwnd`. The window needs
    /// `WS_EX_NOREDIRECTIONBITMAP` to be transparent.
    pub fn attach(&self, hwnd: HWND) -> Result<WindowRoot> {
        attach_to(&self.compositor, hwnd)
    }
}

/// Composition without drawing resources (no Direct3D or Direct2D
/// device): enough for a process that only shows visuals and video.
pub struct LiteComposition {
    _queue: DispatcherQueueController,
    pub compositor: Compositor,
}

impl LiteComposition {
    /// Sets up composition for the calling thread, once per UI thread.
    pub fn new() -> Result<Self> {
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        Ok(Self { _queue: queue, compositor: Compositor::new()? })
    }

    /// Binds a visual tree to `hwnd`, like [`Composition::attach`].
    pub fn attach(&self, hwnd: HWND) -> Result<WindowRoot> {
        attach_to(&self.compositor, hwnd)
    }
}

fn attach_to(compositor: &Compositor, hwnd: HWND) -> Result<WindowRoot> {
    let interop: ICompositorDesktopInterop = compositor.cast()?;
    let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, true)? };
    let root = compositor.CreateContainerVisual()?;
    root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
    target.SetRoot(&root)?;
    Ok(WindowRoot { _target: target, root })
}

/// The visual tree of one window.
pub struct WindowRoot {
    _target: DesktopWindowTarget,
    pub root: ContainerVisual,
}

/// Color from (a, r, g, b).
pub fn argb(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color { A: a, R: r, G: g, B: b }
}
