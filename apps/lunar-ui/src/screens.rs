//! What Windows shows while the user is away, kept as the settings ask: the
//! screen saver and the lock screen's picture. Windows answers these calls
//! when every program has heard of the change, so they are made on a thread
//! of their own that ends right after.

use lunar_core::config::{Config, ScreensaverConfig};
use std::sync::Mutex;

type Wanted = (ScreensaverConfig, Option<&'static str>);

static LATEST: Mutex<Option<Wanted>> = Mutex::new(None);
static WORKING: Mutex<()> = Mutex::new(());

/// The picture called `name` in `lunar_core::lock_screen`, a JPEG.
fn picture(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "ring" => include_bytes!("../res/lockscreen/ring.jpg"),
        "blood" => include_bytes!("../res/lockscreen/blood.jpg"),
        "crescent" => include_bytes!("../res/lockscreen/crescent.jpg"),
        "earth" => include_bytes!("../res/lockscreen/earth.jpg"),
        "aurora" => include_bytes!("../res/lockscreen/aurora.jpg"),
        "tide" => include_bytes!("../res/lockscreen/tide.jpg"),
        _ => return None,
    })
}

fn wanted(cfg: &Config) -> Wanted {
    (cfg.screensaver.clone(), lunar_core::lock_screen::name(cfg.lockscreen.picture, cfg.theme.look))
}

/// Turns the picture before the PIN off or on. Windows asks for the
/// administrator: a refusal turns the option back.
fn follow_curtain(straight: bool) {
    let spawned = std::thread::Builder::new().name("curtain".into()).spawn(move || {
        if shell_win::curtain::remove(straight) {
            return;
        }
        let path = lunar_core::config::config_path();
        let read = std::fs::read_to_string(&path).ok().and_then(|t| Config::from_toml(&t).ok());
        let Some(mut cfg) = read else { return };
        cfg.lockscreen.straight_to_pin = !straight;
        if let Err(e) = cfg.save(&path) {
            log::error!("could not save settings: {e}");
        }
    });
    if let Err(e) = spawned {
        log::error!("lock screen not followed: {e}");
    }
}

/// Makes Windows follow `cfg`. `before` is what it followed until now.
pub fn follow(cfg: &Config, before: Option<&Config>) {
    // Only when it changes: nobody is asked for the administrator at sign-in.
    let straight = cfg.lockscreen.straight_to_pin;
    if !crate::smoke::running() && before.is_some_and(|b| b.lockscreen.straight_to_pin != straight) {
        follow_curtain(straight);
    }
    let now = wanted(cfg);
    // A smoke run leaves Windows' settings alone.
    if crate::smoke::running() || before.is_some_and(|b| wanted(b) == now) {
        return;
    }
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    let spawned = std::thread::Builder::new().name("screens".into()).spawn(|| {
        // One at a time; after a quick series of changes only the last counts.
        let _working = WORKING.lock().unwrap_or_else(|e| e.into_inner());
        let latest = LATEST.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some((saver, lock)) = latest else { return };
        shell_win::screensaver::apply(&saver);
        match lock.and_then(|name| Some((name, picture(name)?))) {
            Some((name, file)) => shell_win::lock_screen::set(name, file),
            None => shell_win::lock_screen::restore(),
        }
    });
    if let Err(e) = spawned {
        log::error!("screen saver and lock screen not followed: {e}");
    }
}

/// Shows the screen saver now, as Windows would.
pub fn show_saver() {
    let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("/s").spawn());
    if let Err(e) = started {
        log::error!("screen saver not started: {e}");
    }
}
