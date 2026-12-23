//! Answers a click on a notification Windows keeps, without Lunar's UI:
//! `click_notification <id> <app id>`. The *Notification check* uses it where
//! Windows gives no access to notifications.

#[cfg(windows)]
fn main() {
    use shell_win::activation;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    let mut args = std::env::args().skip(1);
    let (Some(id), Some(app)) = (args.next().and_then(|a| a.parse().ok()), args.next()) else {
        eprintln!("usage: click_notification <id> <app id>");
        std::process::exit(2);
    };
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let launch = activation::launch_of(id, &app);
    println!("{launch:?} -> {:?}", activation::open(&app, launch.as_ref()));
}

#[cfg(not(windows))]
fn main() {}
