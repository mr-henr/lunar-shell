//! A frame clock for animations driven by the UI thread: while running, it
//! posts one message per display refresh (paced by `DwmFlush`), never more
//! than one at a time. Idle, its thread sleeps and costs nothing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::Thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub struct FrameClock {
    active: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
    thread: Thread,
}

impl FrameClock {
    /// Ticks arrive at `hwnd` as `message`; answer each with [`Self::frame_done`].
    pub fn new(hwnd: HWND, message: u32) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(AtomicBool::new(false));
        let (a, p, target) = (active.clone(), pending.clone(), hwnd.0 as isize);
        let handle = std::thread::Builder::new()
            .name("dock-frames".into())
            .spawn(move || loop {
                if !a.load(Ordering::Acquire) {
                    std::thread::park();
                    continue;
                }
                // Waits for the next composition frame; falls back to ~120 Hz.
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(8));
                }
                if a.load(Ordering::Acquire) && !p.swap(true, Ordering::AcqRel) {
                    let posted = unsafe { PostMessageW(Some(HWND(target as *mut _)), message, WPARAM(0), LPARAM(0)) };
                    if posted.is_err() {
                        p.store(false, Ordering::Release);
                    }
                }
            })
            .expect("frame clock thread");
        Self { active, pending, thread: handle.thread().clone() }
    }

    pub fn start(&self) {
        if !self.active.swap(true, Ordering::AcqRel) {
            self.thread.unpark();
        }
    }

    pub fn stop(&self) {
        self.active.store(false, Ordering::Release);
    }

    /// The UI thread handled a tick; the next one may be posted.
    pub fn frame_done(&self) {
        self.pending.store(false, Ordering::Release);
    }
}
