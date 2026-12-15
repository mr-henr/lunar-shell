//! Weather for the widgets panel, from Open-Meteo (free, no key). Requests
//! run on a short-lived thread and the result is posted back to a window.
//!
//! Requests go through WinHTTP, which uses the system proxy and does not
//! fail when a certificate's revocation list cannot be reached (WinRT's
//! `HttpClient` does, with 0x80072F8F, on some machines). `HttpClient` is
//! kept as a fallback.

use lunar_core::i18n::Lang;
use lunar_core::widgets::{
    forecast_url, geocode_url, offset_url, parse_forecast, parse_geocode, parse_offset, Place, Weather, WorldClock,
};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Foundation::Uri;
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// No connection, TLS or server trouble (details are logged).
    Network(String),
    /// The service answered, but found nothing (unknown city).
    NotFound,
}

/// What a request produced; posted as `Box<Reply>` in `lparam`.
#[derive(Debug, Clone)]
pub enum Reply {
    Forecast(Result<Weather, Failure>),
    /// A city name was looked up.
    Place(Result<Place, Failure>),
    /// A world clock was added or checked again.
    Clock(Result<WorldClock, Failure>),
    /// A calendar (.ics) was downloaded.
    Calendar(Result<String, Failure>),
}

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> windows::core::Result<Self> {
        if raw.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Handle(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// HTTPS GET with WinHTTP. Only `https://host/path?query` URLs.
pub(crate) fn get_winhttp(url: &str) -> windows::core::Result<String> {
    let rest = url.strip_prefix("https://").ok_or_else(windows::core::Error::empty)?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = HSTRING::from(host);
    let path = HSTRING::from(if path.is_empty() { "/" } else { path });
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("LunarShell/0.1 (+https://github.com/mr-henr/lunar-shell)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        // TLS 1.2 and 1.3 where the system has it (older builds refuse 1.3).
        let both = (WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3).to_le_bytes();
        if WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&both)).is_err() {
            let tls12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_le_bytes();
            let _ = WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&tls12));
        }
        let connect = Handle::new(WinHttpConnect(session.0, &host, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut len,
            std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available)?;
            if available == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut _, available, &mut read)?;
            body.truncate(start + read as usize);
            if body.len() > 4 << 20 {
                break;
            }
        }
        if status != 200 {
            return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, format!("HTTP {status}")));
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

pub(crate) fn get_winrt(url: &str) -> windows::core::Result<String> {
    let client = HttpClient::new()?;
    let _ = client
        .DefaultRequestHeaders()?
        .UserAgent()?
        .TryParseAdd(&HSTRING::from("LunarShell/0.1 (+https://github.com/mr-henr/lunar-shell)"));
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    Ok(client.GetStringAsync(&uri)?.join()?.to_string_lossy())
}

fn get(url: &str) -> Result<String, Failure> {
    match get_winhttp(url) {
        Ok(body) => Ok(body),
        Err(first) => {
            log::warn!("weather: WinHTTP failed ({:#010x}: {}); trying HttpClient", first.code().0, first.message());
            get_winrt(url).map_err(|e| {
                log::warn!("weather: HttpClient failed ({:#010x}: {})", e.code().0, e.message());
                Failure::Network(format!("{:#010x}", first.code().0))
            })
        }
    }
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
        let result = get(&forecast_url(&place, fahrenheit)).and_then(|json| {
            parse_forecast(&json).ok_or_else(|| {
                log::warn!("weather: unexpected forecast data");
                Failure::Network("unexpected data".into())
            })
        });
        Reply::Forecast(result)
    });
}

/// Finds where the PC is through Windows' location service, for the
/// weather when no city was typed. Windows asks once for permission; when
/// location is off or refused, nothing is sent and the widget keeps asking
/// for a city. `name` labels the place found ("Local atual").
pub fn locate(hwnd: HWND, message: u32, name: String) {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    run(hwnd, message, move || {
        let found = (|| -> windows::core::Result<Option<Place>> {
            if Geolocator::RequestAccessAsync()?.join()? != GeolocationAccessStatus::Allowed {
                return Ok(None);
            }
            let pos = Geolocator::new()?.GetGeopositionAsync()?.join()?.Coordinate()?.Point()?.Position()?;
            Ok(Some(Place { name, latitude: pos.Latitude, longitude: pos.Longitude }))
        })();
        match found {
            Ok(Some(place)) => {
                log::info!("weather: place found through Windows location");
                Reply::Place(Ok(place))
            }
            Ok(None) => {
                log::info!("weather: Windows location is off or not allowed; type a city in the Weather widget");
                Reply::Place(Err(Failure::NotFound))
            }
            Err(e) => {
                log::info!("weather: Windows location failed ({:#010x})", e.code().0);
                Reply::Place(Err(Failure::NotFound))
            }
        }
    });
}

/// Looks up a city by name.
pub fn find_place(hwnd: HWND, message: u32, name: String, lang: Lang) {
    run(hwnd, message, move || {
        // The service answers without "results" when nothing matches.
        let result = get(&geocode_url(&name, lang)).and_then(|json| parse_geocode(&json).ok_or(Failure::NotFound));
        if result == Err(Failure::NotFound) {
            log::info!("weather: no place named {name:?}");
        }
        Reply::Place(result)
    });
}

/// The UTC offset of `place` today.
fn clock_for(place: Place, today: String) -> Result<WorldClock, Failure> {
    let offset = get(&offset_url(&place))?;
    let utc_offset_seconds = parse_offset(&offset).ok_or(Failure::NotFound)?;
    Ok(WorldClock { place, utc_offset_seconds, checked: today })
}

/// Looks up a city for a world clock. `today` is stored as the check date.
pub fn find_clock(hwnd: HWND, message: u32, name: String, lang: Lang, today: String) {
    run(hwnd, message, move || {
        let place = get(&geocode_url(&name, lang)).and_then(|json| parse_geocode(&json).ok_or(Failure::NotFound));
        Reply::Clock(place.and_then(|p| clock_for(p, today)))
    });
}

/// Downloads a calendar shared as an .ics address. The address is secret:
/// it is never logged.
pub fn fetch_calendar(hwnd: HWND, message: u32, url: String) {
    run(hwnd, message, move || Reply::Calendar(get(&url)));
}

/// Checks a world clock's offset again (summer time may have changed).
pub fn check_clock(hwnd: HWND, message: u32, place: Place, today: String) {
    run(hwnd, message, move || Reply::Clock(clock_for(place, today)));
}
