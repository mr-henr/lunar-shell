//! A frame clock for animations driven by the UI thread: while running, it
//! posts one message per display refresh, never more than one at a time.
//! Idle, its thread sleeps and costs nothing.
//!
//! Ticks are paced by a high-resolution waitable timer at the display's
//! refresh period, not by `DwmFlush`: on a static screen DWM may skip
//! composing, and `DwmFlush` then waits far longer than a frame, which made
//! the dock's slide crawl in visible steps on a real Windows 10 PC.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::Thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A tick not answered within this long is posted again.
const LOST_AFTER: Duration = Duration::from_millis(250);

pub struct FrameClock {
    active: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
    thread: Thread,
}

/// The display's refresh period, 60 Hz when DWM does not say.
fn refresh_period() -> Duration {
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let hz = match unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) } {
        Ok(()) if info.rateRefresh.uiDenominator != 0 => {
            info.rateRefresh.uiNumerator as f64 / info.rateRefresh.uiDenominator as f64
        }
        _ => 60.0,
    };
    Duration::from_secs_f64(1.0 / hz.clamp(30.0, 240.0))
}

/// Sleeps `d` precisely: a high-resolution waitable timer where Windows has
/// one (Windows 10 1803 and later), else `sleep`.
struct Pacer(Option<HANDLE>);

impl Pacer {
    fn new() -> Self {
        let timer =
            unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) };
        Self(timer.ok())
    }

    fn sleep(&self, d: Duration) {
        if let Some(timer) = self.0 {
            // Relative due time, in 100 ns units.
            let due = -((d.as_nanos() / 100) as i64).max(1);
            if unsafe { SetWaitableTimer(timer, &due, 0, None, None, false) }.is_ok() {
                unsafe { WaitForSingleObject(timer, INFINITE) };
                return;
            }
        }
        std::thread::sleep(d);
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        if let Some(timer) = self.0 {
            let _ = unsafe { CloseHandle(timer) };
        }
    }
}

impl FrameClock {
    /// Ticks arrive at `hwnd` as `message`; answer each with [`Self::frame_done`].
    pub fn new(hwnd: HWND, message: u32) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(AtomicBool::new(false));
        let (a, p, target) = (active.clone(), pending.clone(), hwnd.0 as isize);
        let handle = std::thread::Builder::new()
            .name("dock-frames".into())
            .spawn(move || {
                let pacer = Pacer::new();
                let mut period = refresh_period();
                let mut next = Instant::now();
                let mut last_post = Instant::now();
                loop {
                    if !a.load(Ordering::Acquire) {
                        std::thread::park();
                        // The refresh rate may have changed while idle.
                        period = refresh_period();
                        next = Instant::now();
                        continue;
                    }
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        pacer.sleep(next - now);
                    } else {
                        // Fell behind (the UI thread was busy): start over
                        // from now instead of firing a burst of ticks.
                        next = now;
                    }
                    if !a.load(Ordering::Acquire) {
                        continue;
                    }
                    // A tick unanswered for a while was lost (or the UI thread
                    // was stuck): post again rather than stall forever.
                    let overdue = last_post.elapsed() > LOST_AFTER;
                    if !p.swap(true, Ordering::AcqRel) || overdue {
                        let posted =
                            unsafe { PostMessageW(Some(HWND(target as *mut _)), message, WPARAM(0), LPARAM(0)) };
                        if posted.is_err() {
                            p.store(false, Ordering::Release);
                        } else {
                            last_post = Instant::now();
                        }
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
