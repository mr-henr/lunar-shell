//! Weather for the widgets panel, from Open-Meteo (free, no key). Requests
//! run on a short-lived thread and the result is posted back to a window.

use lunar_core::i18n::Lang;
use lunar_core::widgets::{forecast_url, geocode_url, parse_forecast, parse_geocode, Place, Weather};
use windows::core::HSTRING;
use windows::Foundation::Uri;
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// What a request produced; posted as `Box<Reply>` in `lparam`.
#[derive(Debug, Clone)]
pub enum Reply {
    Forecast(Result<Weather, String>),
    /// A city name was looked up.
    Place(Result<Place, String>),
}

fn get(url: &str) -> windows::core::Result<String> {
    let client = HttpClient::new()?;
    let _ = client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("LunarShell/0.1"));
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    Ok(client.GetStringAsync(&uri)?.join()?.to_string_lossy())
}

fn run(hwnd: HWND, message: u32, job: impl FnOnce() -> Reply + Send + 'static) {
    let raw = hwnd.0 as isize;
    let spawned = std::thread::Builder::new().name("lunar-weather".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let ptr = Box::into_raw(Box::new(job()));
        let posted = unsafe { PostMessageW(Some(HWND(raw as *mut _)), message, WPARAM(0), LPARAM(ptr as isize)) };
        if posted.is_err() {
            // SAFETY: not queued, so still owned here.
            drop(unsafe { Box::from_raw(ptr) });
        }
    });
    if let Err(e) = spawned {
        log::error!("weather thread: {e}");
    }
}

/// Fetches the current weather for `place`.
pub fn fetch(hwnd: HWND, message: u32, place: Place, fahrenheit: bool) {
    run(hwnd, message, move || {
        let result = get(&forecast_url(&place, fahrenheit))
            .map_err(|e| e.message())
            .and_then(|json| parse_forecast(&json).ok_or_else(|| "unexpected weather data".to_string()));
        if let Err(e) = &result {
            log::warn!("weather: {e}");
        }
        Reply::Forecast(result)
    });
}

/// Looks up a city by name.
pub fn find_place(hwnd: HWND, message: u32, name: String, lang: Lang) {
    run(hwnd, message, move || {
        let result = get(&geocode_url(&name, lang))
            .map_err(|e| e.message())
            .and_then(|json| parse_geocode(&json).ok_or_else(|| "not found".to_string()));
        Reply::Place(result)
    });
}
