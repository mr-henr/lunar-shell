//! Win32 window plumbing for the dock: class registration, the message loop
//! and routing of window messages to [`Dock`].

use crate::dock::{Dock, WM_APPBAR, WM_WINKEY};
use std::cell::RefCell;
use windows::core::{w, Result};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, CS_DBLCLKS, IDC_ARROW, MA_NOACTIVATE, MSG, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the `windows` crate under this feature set.
const WM_MOUSELEAVE: u32 = 0x02A3;

thread_local! {
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
    static EXIT_CODE: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// Closes the dock window; the process then exits with `code`.
/// Safe to call while the dock is borrowed: the close is posted, not sent.
pub fn request_exit(hwnd: HWND, code: i32) {
    EXIT_CODE.with(|c| c.set(code));
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

fn with_dock<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    DOCK.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

fn lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => with_dock(|d| d.on_mouse_move(lparam_point(lparam))),
        WM_MOUSELEAVE => with_dock(|d| d.on_mouse_leave()),
        WM_LBUTTONUP => with_dock(|d| d.on_click(lparam_point(lparam), false)),
        WM_MBUTTONUP => with_dock(|d| d.on_click(lparam_point(lparam), true)),
        WM_RBUTTONUP => with_dock(|d| d.on_context_menu(lparam_point(lparam))),
        WM_TIMER => with_dock(|d| d.on_timer(wparam.0)),
        WM_HOTKEY => with_dock(|d| d.on_hotkey(wparam.0 as i32)),
        WM_WINKEY => with_dock(|d| d.on_win_key()),
        WM_APPBAR => with_dock(|d| d.on_appbar_notify(wparam.0 as u32, lparam)),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => with_dock(|d| d.on_display_change()),
        WM_DESTROY => {
            if let Some(dock) = DOCK.with(|d| d.borrow_mut().take()) {
                dock.shutdown();
            }
            unsafe { PostQuitMessage(EXIT_CODE.with(|c| c.get())) };
            Some(())
        }
        _ => with_dock(|d| d.on_registered_message(msg, wparam)).flatten(),
    };
    if handled.is_some() && msg != WM_DESTROY {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Creates the dock and runs it until it quits. Returns the exit code.
pub fn run() -> Result<i32> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single instance per user session.
    let _mutex = unsafe { CreateMutexW(None, true, w!("Local\\LunarShell.Dock"))? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        log::info!("dock already running; exiting");
        return Ok(0);
    }

    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: w!("LunarShell.Dock"),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }

    let ex = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0);
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            w!("LunarShell.Dock"),
            w!("Lunar Dock"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };

    let dock = Dock::new(hwnd)?;
    DOCK.with(|d| *d.borrow_mut() = Some(dock));
    with_dock(|d| d.show());

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(EXIT_CODE.with(|c| c.get()))
}
