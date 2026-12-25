//! Dynamic island: a black pill at the top center of the screen that shows
//! what is playing, grows into a media card on hover, and briefly shows the
//! volume when it changes.
//!
//! The pill is one glass plate whose size and position are animated by the
//! compositor; each content layer lives inside it, so the rounded clip masks
//! the content while it morphs.
//!
//! With the clock in the middle of the top bar the pill goes around it
//! instead (see `clock_pill`), and this window only opens the cards, below
//! the bar.

use crate::clock_pill::{ClockPill, Content, Part, Spot, WingEvent};
use crate::satellite::Satellite;
use crate::text::{BODY, CAPTION, FAINT, HEADING, SOFT, STRONG};
use lunar_core::battery::{self, Battery, Picture};
use lunar_core::clock_pill;
use lunar_core::config::{self, IslandConfig};
use lunar_core::i18n::Lang;
use lunar_core::lyrics::{self, Lyrics, Query, Reading};
use shell_win::audio::{DefaultDevice, Volume};
use shell_win::media::{Command, MediaInfo, MediaService};
use shell_win::notifications::{Access, Event, NotificationService, Toast};
use shell_win::{launch, windows_list};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;
use ui_kit::glass::{Glass, GlassStyle};
use ui_kit::rounded::Rounded;
use ui_kit::surface::{TextStyle, Weight};
use ui_kit::{anim, argb, Composition, Vector2, Vector3, WindowRoot};
use windows::core::{h, Interface, Result};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER,
};
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionStretch, CompositionSurfaceBrush, Compositor, ContainerVisual,
    ImplicitAnimationCollection, SpriteVisual,
};

/// New media state from the media thread (`lparam`: `Box<Option<MediaInfo>>`).
pub const WM_ISLAND_MEDIA: u32 = WM_APP + 20;
/// Volume changed (`wparam`: level in thousandths, `lparam`: 1 if muted).
pub const WM_ISLAND_VOLUME: u32 = WM_APP + 21;
/// Notification event (`lparam`: `Box<Event>`).
pub const WM_ISLAND_NOTIFY: u32 = WM_APP + 22;
/// Lyrics found (`lparam`: `Box<shell_win::lyrics::Found>`).
pub const WM_ISLAND_LYRICS: u32 = WM_APP + 23;
/// The laptop panel's brightness changed (`wparam`: percent).
pub const WM_ISLAND_BRIGHTNESS: u32 = WM_APP + 24;
/// Another playback device is the default one now.
pub const WM_ISLAND_DEVICE: u32 = WM_APP + 25;

const TIMER_POLL: usize = 30;
const TIMER_EXPAND: usize = 31;
const TIMER_SETTLE: usize = 32;
const TIMER_VOLUME: usize = 33;
const TIMER_NOTIFY: usize = 34;
/// Moves the progress bar and the lyrics while the card is open.
const TIMER_PROGRESS: usize = 35;
/// Redraws the running stopwatch every second.
const TIMER_STOPWATCH: usize = 36;
/// Closes the battery card.
const TIMER_BATTERY: usize = 37;
/// Moves the moon's light after the charger went in or out.
const TIMER_SWEEP: usize = 38;
/// Moves the ring around the clock while music plays.
const TIMER_RING: usize = 39;
/// Closes the wings that show the song's name.
const TIMER_NAMES: usize = 40;
const RING_MS: u32 = 1000;
const NAMES_SHOW_MS: u32 = 4000;
/// Space between the top bar and a card that opens below it.
const CARD_GAP: f32 = 6.0;
const BATTERY_SHOW_MS: u32 = 4200;
const SWEEP_FRAME_MS: u32 = 30;
/// The light starts to move once the plate has opened.
const SWEEP_DELAY_MS: f64 = 250.0;
const SWEEP_MS: f64 = 1300.0;
const PROGRESS_MS: u32 = 150;
/// Lyrics kept in memory (the disk cache keeps everything).
const LYRICS_MEMORY: usize = 32;
const POLL_MS: u32 = 50;
const EXPAND_DELAY_MS: u32 = 140;
pub const MORPH_MS: u32 = anim::MORPH_MS;
const VOLUME_SHOW_MS: u32 = 1600;
const COLLAPSE_AFTER_MS: u128 = 300;

const TEXT_FONT: &str = "Segoe UI Variable Text";
const ICON_FONT: &str = "Segoe MDL2 Assets";
pub const GLYPH_NOTE: &str = "\u{E8D6}";
/// The close button of a notification, in logical pixels.
const CLOSE_SIZE: f32 = 22.0;
const GLYPH_PREV: char = '\u{E892}';
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_NEXT: char = '\u{E893}';
const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_BRIGHTNESS: char = '\u{E706}';
const GLYPH_PIN: char = '\u{E718}';
const GLYPH_PINNED: char = '\u{E841}';
const GLYPH_LYRICS: char = '\u{E8E4}';
const GLYPH_VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];

// Sizes in logical pixels. The media card, top to bottom: header (art,
// title, artist), progress row, controls, lyrics (optional), volume.
const CARD_M: f32 = 16.0;
const ART: f32 = 64.0;
const PROGRESS_ROW: f32 = 16.0;
const CONTROLS_ROW: f32 = 44.0;
const LYRICS_H: f32 = 54.0;
/// Lyrics without timing: a line saying so, then up to this many rows.
const READING_ROWS: usize = 5;
const READING_ROW: f32 = 21.0;
const READING_NOTE: f32 = 20.0;
const READING_GAP: f32 = 8.0;
/// Synced lyrics: a long line takes up to this many rows, the next one fewer.
const NOW_ROWS: usize = 3;
const NOW_ROW: f32 = 21.0;
const NEXT_ROWS: usize = 2;
const NEXT_ROW: f32 = 17.5;
/// The tallest the lyrics area gets under the controls.
const LYRICS_MAX_H: f32 = READING_NOTE + READING_ROWS as f32 * READING_ROW + READING_GAP;
/// Pinned, the card widens by this much, with a page of lyrics on the right.
const SIDE_W: f32 = 460.0;
/// The least room worth widening for, on small screens.
const SIDE_MIN: f32 = 260.0;
const SIDE_ROWS: usize = 7;
/// A row of that page when the lyrics are synced.
const SUNG_ROW: f32 = 23.0;
/// Synced lyrics scrolled by hand go back to the song after this long.
const PEEK_MS: u128 = 4000;
/// Rows kept beyond each end of a page, seen while it slides.
const SPARE_ROWS: usize = 3;
/// The button that keeps the card open, in the top right corner.
const PIN_SIZE: f32 = 26.0;
const PIN_M: f32 = 10.0;
const VOLUME_ROW: f32 = 24.0;
/// The card without lyrics.
const EXPANDED_H: f32 = CARD_M + ART + 12.0 + PROGRESS_ROW + 4.0 + CONTROLS_ROW + 4.0 + VOLUME_ROW + 12.0;
const VOLUME_W: f32 = 236.0;
const COMPACT_TITLE_MAX: f32 = 200.0;
const NOTIFY_H: f32 = 72.0;
const BATTERY_W: f32 = 264.0;
const BATTERY_H: f32 = 68.0;
/// Side of the moon's picture in the battery card.
const BATTERY_MOON: f32 = 54.0;

/// Font, size in logical pixels, weight and alpha of a text run.
#[derive(Clone, Copy)]
struct Style(&'static str, f32, Weight, u8);

/// Synced lyrics: the line sung now and the next one.
const NOW_STYLE: Style = Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG);
const NEXT_STYLE: Style = Style(TEXT_FONT, BODY, Weight::Regular, FAINT);
/// Lyrics without timing.
const READING_STYLE: Style = Style(TEXT_FONT, HEADING, Weight::Regular, STRONG);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Compact,
    Expanded,
    Volume,
    /// The battery, after the charger went in or out or the charge ran low.
    Battery,
    Notification,
    /// The stopwatch, a reminder coming up or files on the shelf, while
    /// nothing plays.
    Activity,
}

/// One part of the activity pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Stopwatch,
    Reminder,
    Shelf,
}

struct ActivityLayer {
    root: ContainerVisual,
    /// Icon and text of each part.
    parts: Vec<(SpriteVisual, SpriteVisual)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    /// Keeps the card open when the pointer leaves, or stops doing so.
    Pin,
    Lyrics,
    Seek,
    Previous,
    PlayPause,
    Next,
    Source,
    VolumeTrack,
}

struct NotifyLayer {
    root: ContainerVisual,
    icon: Rounded,
    app: SpriteVisual,
    title: SpriteVisual,
    body: SpriteVisual,
    /// "Pair", on Windows' notifications about a Bluetooth device.
    action_back: Rounded,
    action: SpriteVisual,
    /// Bluetooth's symbol, when such a notification comes without an icon.
    symbol: SpriteVisual,
    /// The × that dismisses the notification without opening it.
    close_back: Rounded,
    close: SpriteVisual,
    /// "+2": how many more wait behind this one.
    more: SpriteVisual,
}

struct CompactLayer {
    root: ContainerVisual,
    art: Rounded,
    /// A note in the artwork's place when the song has none.
    art_note: SpriteVisual,
    title: SpriteVisual,
    bars: Vec<SpriteVisual>,
}

struct ExpandedLayer {
    root: ContainerVisual,
    art: Rounded,
    /// A note in the artwork's place when the song has none.
    art_note: SpriteVisual,
    title: SpriteVisual,
    artist: SpriteVisual,
    app: SpriteVisual,
    pin_back: Rounded,
    pin: SpriteVisual,
    elapsed: SpriteVisual,
    remaining: SpriteVisual,
    bar_track: Rounded,
    bar_fill: Rounded,
    lyrics_btn: SpriteVisual,
    line_now: SpriteVisual,
    line_next: SpriteVisual,
    reading: ReadingLayer,
    /// Between the controls and the lyrics, on the wide card.
    divider: SpriteVisual,
    prev: SpriteVisual,
    play: SpriteVisual,
    next: SpriteVisual,
    vol_icon: SpriteVisual,
    vol_track: Rounded,
    vol_fill: Rounded,
    vol_pct: SpriteVisual,
}

/// A page of lyrics whose rows slide behind a window.
struct ReadingLayer {
    view: ContainerVisual,
    page: ContainerVisual,
    slide: ImplicitAnimationCollection,
    /// Reused as the page moves: row `i` is drawn on slot `i % slots`.
    slots: Vec<SpriteVisual>,
}

struct BatteryLayer {
    root: ContainerVisual,
    moon: SpriteVisual,
    satellite: Satellite,
    title: SpriteVisual,
    detail: SpriteVisual,
}

struct VolumeLayer {
    root: ContainerVisual,
    icon: SpriteVisual,
    track: Rounded,
    fill: Rounded,
    percent: SpriteVisual,
}

pub struct Island {
    hwnd: HWND,
    comp: Rc<Composition>,
    win: WindowRoot,
    cfg: IslandConfig,
    /// Height of the top bar the island sits in, or 0 without one.
    bar_height: f32,
    glass: Glass,
    compact: CompactLayer,
    expanded: ExpandedLayer,
    volume_layer: VolumeLayer,
    battery_layer: BatteryLayer,
    notify_layer: NotifyLayer,
    activity_layer: ActivityLayer,
    stopwatch: lunar_core::stopwatch::Stopwatch,
    /// The stopwatch's clock starts here.
    epoch: Instant,
    shelf_count: usize,
    /// The next reminder, when it is due soon ("Dentista · 5 min").
    reminder: Option<String>,
    activity_w: f32,
    /// Parts of the activity pill, from x to x in plate coordinates.
    activity_hits: Vec<(f32, f32, Activity)>,
    shelf_requested: bool,
    /// Text of a clicked notification that offers to pair a device.
    pair_request: Option<String>,
    widgets_requested: bool,
    notifications: Option<NotificationService>,
    /// Notifications waiting to be shown; the first one is on screen.
    toasts: std::collections::VecDeque<Toast>,
    media_service: Option<MediaService>,
    media_revision: u64,
    volume: Option<Volume>,
    media: Option<MediaInfo>,
    art_key: u64,
    art_brush: Option<CompositionSurfaceBrush>,
    level: f32,
    muted: bool,
    mode: Mode,
    want_expanded: bool,
    /// Shrinking back into the bar; the window hides when that ends.
    leaving: bool,
    volume_flash: bool,
    /// The level pill shows this brightness instead of the volume.
    brightness: Option<u32>,
    /// Follows changes of the default playback device.
    device: Option<DefaultDevice>,
    battery: Option<Battery>,
    battery_flash: bool,
    /// Title of the battery card after a change of power mode.
    power_mode: Option<String>,
    /// When the light began to move to the other side of the moon.
    battery_sweep: Option<Instant>,
    hidden_for_fullscreen: bool,
    scale: f32,
    win_w: f32,
    /// Current plate rectangle in window coordinates.
    plate: (f32, f32, f32, f32),
    compact_w: f32,
    buttons: Vec<(f32, f32, f32, f32, Button)>,
    outside_since: Option<Instant>,
    polling: bool,
    lang: Lang,
    /// Notifications from other apps are held.
    quiet: bool,
    /// Notifications in the action center per app, for the dock's badges.
    counts: Vec<lunar_core::badges::AppCount>,
    /// The answer to [`Island::request_list`], until the host takes it.
    listing: Option<Vec<Toast>>,
    /// Notifications whose arrival turned their app's banner off: a removal
    /// that follows is Windows reacting to the setting, not the person.
    keep_shown: Vec<u32>,
    /// Pinned with the card's button or a double-click: stays open when the
    /// pointer leaves.
    pinned: bool,
    /// The pointer is on the pin button.
    pin_hover: bool,
    last_click: Option<(Instant, f32, f32)>,
    /// The lyrics area is open (the button in the card toggles it).
    show_lyrics: bool,
    lyrics_key: u64,
    lyrics: LyricsState,
    lyrics_memory: HashMap<u64, Option<Lyrics>>,
    /// Line drawn now, to redraw only when it changes.
    lyric_drawn: Option<Option<usize>>,
    /// Lyrics as rows of a page: those without timing, and the synced ones on
    /// the wide card. Empty otherwise.
    rows: Vec<String>,
    /// The line each row belongs to, for synced lyrics.
    row_lines: Vec<usize>,
    /// Height of the lines sung now and next, whatever the moment.
    verse_height: f32,
    /// What `rows` and `verse_height` were measured for: wide, text width.
    measured: Option<(bool, f32)>,
    /// Room for the lyrics beside the controls when the card is pinned.
    side: f32,
    reading: Reading,
    /// First row on screen with the line sung, and the row each slot holds.
    rows_drawn: Option<(usize, Option<usize>)>,
    slots_drawn: Vec<Option<usize>>,
    /// When the wheel last moved synced lyrics away from the line sung.
    peeked: Option<Instant>,
    /// Part of a wheel notch not scrolled yet (touchpads send small ones).
    wheel_rest: f32,
    /// Second drawn in the time labels.
    second_drawn: Option<(u64, u64)>,
    /// Progress bar track in plate coordinates (x, y, width, height).
    bar: (f32, f32, f32, f32),
    progress_running: bool,
    /// The pill around the clock, drawn in the top bar's window.
    pill: ClockPill,
    /// Where the bar has the clock, when it is in the middle.
    clock: Option<Spot>,
    around: Around,
    /// The wings are open with the song's name.
    names_open: bool,
    ring_running: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum LyricsState {
    Idle,
    Loading,
    Ready(Lyrics),
    Missing,
}

/// What the wings around the clock show (see [`Content`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Around {
    Nothing,
    Media,
    Level,
    Battery,
    Activity,
}

/// Equalizer bars dance while `on` (animated by the compositor).
pub fn dance(c: &Compositor, bars: &[SpriteVisual], on: bool) -> Result<()> {
    for (i, bar) in bars.iter().enumerate() {
        bar.StopAnimation(h!("Scale"))?;
        if on && crate::theme::animations() {
            let a = c.CreateVector3KeyFrameAnimation()?;
            let lo = Vector3 { x: 1.0, y: 0.3, z: 1.0 };
            let hi = Vector3 { x: 1.0, y: 1.0, z: 1.0 };
            a.InsertKeyFrame(0.0, lo)?;
            a.InsertKeyFrame(0.5, hi)?;
            a.InsertKeyFrame(1.0, lo)?;
            a.SetDuration(TimeSpan { duration: [4_600_000, 6_100_000, 5_300_000][i % 3] })?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            bar.StartAnimation(h!("Scale"), &a)?;
        } else {
            bar.SetScale(Vector3 { x: 1.0, y: 0.3, z: 1.0 })?;
        }
    }
    Ok(())
}

/// Windows' own notification about a Bluetooth device ready to pair.
pub fn offers_pairing(t: &Toast) -> bool {
    lunar_core::bluetooth::is_pairing_notice(&t.app_id, &t.title, &t.body)
}

/// What to show for a synced line: a note while nobody sings.
fn sung(line: &lyrics::Line) -> String {
    if line.text.is_empty() {
        "♪".into()
    } else {
        line.text.clone()
    }
}

fn volume_key_held() -> bool {
    [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0)
}

fn words(lang: Lang, en: &'static str, pt: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::PtBr => pt,
    }
}

impl Island {
    pub fn new(hwnd: HWND, comp: Rc<Composition>, cfg: IslandConfig, bar_height: f32) -> Result<Self> {
        ui_kit::backdrop::enable(hwnd);
        let win = comp.attach(hwnd)?;
        let c = &comp.compositor;
        let glass = Self::make_glass(c, &cfg)?;
        win.root.Children()?.InsertAtTop(&glass.visual)?;

        let layer = |parent: &ContainerVisual| -> Result<ContainerVisual> {
            let v = c.CreateContainerVisual()?;
            v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            v.SetOpacity(0.0)?;
            v.SetImplicitAnimations(&anim::implicit_scalar(c, anim::OPEN_MS, &["Opacity"])?)?;
            parent.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let sprite = |parent: &ContainerVisual| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            parent.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };

        let reading = |parent: &ContainerVisual| -> Result<ReadingLayer> {
            let view = c.CreateContainerVisual()?;
            view.SetClip(&c.CreateInsetClip()?)?;
            parent.Children()?.InsertAtTop(&view)?;
            let page = c.CreateContainerVisual()?;
            view.Children()?.InsertAtTop(&page)?;
            let slide = anim::implicit(c, anim::MORPH_MS, &["Offset"], &[])?;
            page.SetImplicitAnimations(&slide)?;
            let fade = anim::implicit_scalar(c, anim::MORPH_MS, &["Opacity"])?;
            let mut slots = Vec::new();
            for _ in 0..SIDE_ROWS + 2 * SPARE_ROWS {
                let slot = sprite(&page)?;
                slot.SetImplicitAnimations(&fade)?;
                slots.push(slot);
            }
            Ok(ReadingLayer { view, page, slide, slots })
        };

        let root = layer(&glass.visual)?;
        let art = Rounded::new(c, &root)?;
        let title = sprite(&root)?;
        let mut bars = Vec::new();
        for _ in 0..3 {
            let b = sprite(&root)?;
            b.SetBrush(&ui_kit::ink::brush(c, 235)?)?;
            bars.push(b);
        }
        let art_note = sprite(&art.visual.cast()?)?;
        let compact = CompactLayer { root, art, art_note, title, bars };

        let root = layer(&glass.visual)?;
        let art = Rounded::new(c, &root)?;
        let expanded = ExpandedLayer {
            art_note: sprite(&art.visual.cast()?)?,
            art,
            title: sprite(&root)?,
            artist: sprite(&root)?,
            app: sprite(&root)?,
            pin_back: Rounded::new(c, &root)?,
            pin: sprite(&root)?,
            elapsed: sprite(&root)?,
            remaining: sprite(&root)?,
            bar_track: Rounded::new(c, &root)?,
            bar_fill: Rounded::new(c, &root)?,
            lyrics_btn: sprite(&root)?,
            line_now: sprite(&root)?,
            line_next: sprite(&root)?,
            reading: reading(&root)?,
            divider: sprite(&root)?,
            prev: sprite(&root)?,
            play: sprite(&root)?,
            next: sprite(&root)?,
            vol_icon: sprite(&root)?,
            vol_track: Rounded::new(c, &root)?,
            vol_fill: Rounded::new(c, &root)?,
            vol_pct: sprite(&root)?,
            root,
        };
        expanded.vol_track.visual.SetBrush(&ui_kit::ink::brush(c, 60)?)?;
        expanded.vol_fill.visual.SetBrush(&ui_kit::ink::brush(c, 240)?)?;
        expanded.vol_fill.visual.SetImplicitAnimations(&anim::implicit(c, anim::FAST_MS, &[], &["Size"])?)?;
        expanded.bar_track.visual.SetBrush(&ui_kit::ink::brush(c, 60)?)?;
        expanded.bar_fill.visual.SetBrush(&ui_kit::ink::brush(c, 235)?)?;
        expanded.divider.SetBrush(&ui_kit::ink::brush(c, 30)?)?;
        expanded.line_now.SetImplicitAnimations(&anim::implicit_scalar(c, anim::OPEN_MS, &["Opacity"])?)?;

        let root = layer(&glass.visual)?;
        let icon = sprite(&root)?;
        let track = Rounded::new(c, &root)?;
        track.visual.SetBrush(&ui_kit::ink::brush(c, 60)?)?;
        let fill = Rounded::new(c, &root)?;
        fill.visual.SetBrush(&ui_kit::ink::brush(c, 240)?)?;
        fill.visual.SetImplicitAnimations(&anim::implicit(c, anim::FAST_MS, &[], &["Size"])?)?;
        let percent = sprite(&root)?;
        let volume_layer = VolumeLayer { root, icon, track, fill, percent };

        let root = layer(&glass.visual)?;
        let moon = sprite(&root)?;
        let satellite = Satellite::new(&comp, &moon)?;
        let battery_layer = BatteryLayer { moon, satellite, title: sprite(&root)?, detail: sprite(&root)?, root };

        let root = layer(&glass.visual)?;
        let notify_layer = NotifyLayer {
            icon: Rounded::new(c, &root)?,
            app: sprite(&root)?,
            title: sprite(&root)?,
            body: sprite(&root)?,
            action_back: Rounded::new(c, &root)?,
            action: sprite(&root)?,
            symbol: sprite(&root)?,
            close_back: Rounded::new(c, &root)?,
            close: sprite(&root)?,
            more: sprite(&root)?,
            root,
        };

        let root = layer(&glass.visual)?;
        let mut parts = Vec::new();
        for _ in 0..3 {
            parts.push((sprite(&root)?, sprite(&root)?));
        }
        let activity_layer = ActivityLayer { root, parts };

        let pill = ClockPill::new(&comp, Self::pill_glass(c, &cfg)?)?;
        let mut island = Self {
            hwnd,
            comp: comp.clone(),
            win,
            cfg,
            bar_height,
            glass,
            compact,
            expanded,
            volume_layer,
            battery_layer,
            notify_layer,
            activity_layer,
            stopwatch: Default::default(),
            epoch: Instant::now(),
            shelf_count: 0,
            reminder: None,
            activity_w: 0.0,
            activity_hits: Vec::new(),
            shelf_requested: false,
            pair_request: None,
            widgets_requested: false,
            notifications: None,
            toasts: std::collections::VecDeque::new(),
            media_service: None,
            media_revision: 0,
            volume: None,
            media: None,
            art_key: 0,
            art_brush: None,
            level: 0.0,
            muted: false,
            mode: Mode::Hidden,
            want_expanded: false,
            leaving: false,
            volume_flash: false,
            brightness: None,
            device: None,
            battery: None,
            battery_flash: false,
            power_mode: None,
            battery_sweep: None,
            hidden_for_fullscreen: false,
            scale: 1.0,
            win_w: 0.0,
            plate: (0.0, 0.0, 0.0, 0.0),
            compact_w: 0.0,
            buttons: Vec::new(),
            outside_since: None,
            polling: false,
            lang: Lang::En,
            quiet: false,
            counts: Vec::new(),
            listing: None,
            keep_shown: Vec::new(),
            pinned: false,
            pin_hover: false,
            last_click: None,
            show_lyrics: true,
            lyrics_key: 0,
            lyrics: LyricsState::Idle,
            lyrics_memory: HashMap::new(),
            lyric_drawn: None,
            rows: Vec::new(),
            row_lines: Vec::new(),
            verse_height: LYRICS_H,
            measured: None,
            side: 0.0,
            reading: Reading::default(),
            rows_drawn: None,
            slots_drawn: vec![None; SIDE_ROWS + 2 * SPARE_ROWS],
            peeked: None,
            wheel_rest: 0.0,
            second_drawn: None,
            bar: (0.0, 0.0, 0.0, 0.0),
            progress_running: false,
            pill,
            clock: None,
            around: Around::Nothing,
            names_open: false,
            ring_running: false,
        };
        island.show_lyrics = island.cfg.lyrics;
        island.start_services();
        island.layout_window();
        Ok(island)
    }

    fn make_glass(c: &Compositor, cfg: &IslandConfig) -> Result<Glass> {
        Ok(Self::plate(c, cfg, 0.12)?.lead())
    }

    /// The plate around the clock: its ring takes the place of the edge.
    fn pill_glass(c: &Compositor, cfg: &IslandConfig) -> Result<Glass> {
        Self::plate(c, cfg, 0.0)
    }

    fn plate(c: &Compositor, cfg: &IslandConfig, edge_light: f32) -> Result<Glass> {
        let (_, r, g, b) = config::parse_color(&cfg.tint);
        let style =
            GlassStyle { corner_radius: 16.0, tint: argb((cfg.tint_opacity * 255.0) as u8, r, g, b), edge_light };
        Glass::new(c, &style, &anim::implicit(c, MORPH_MS, &["Offset"], &["Size"])?)
    }

    /// Whether Windows' own banners are turned off for the island.
    fn replaces_banners(&self) -> bool {
        self.cfg.enabled && self.cfg.show_notifications && self.cfg.replace_banners && !crate::smoke::running()
    }

    /// Turns Windows' notification banners off while the island shows the
    /// notifications instead, and back on otherwise.
    fn sync_banners(&self) {
        if self.replaces_banners() {
            shell_win::banners::silence(None);
        } else if !crate::smoke::running() {
            shell_win::banners::restore();
        }
    }

    /// Keeps Windows' own volume and brightness indicator hidden while the
    /// island shows both, and gives it back otherwise. Called on every watch
    /// tick too, since Explorer may restart.
    pub fn sync_flyout(&self) {
        if self.shows_levels() {
            shell_win::flyout::hide();
        }
    }

    fn shows_levels(&self) -> bool {
        self.cfg.enabled && self.cfg.show_volume
    }

    /// Follows the volume and the brightness, or stops.
    fn sync_levels(&mut self) {
        if !self.shows_levels() {
            self.device = None;
            shell_win::brightness::stop_watching();
            shell_win::flyout::restore();
            return;
        }
        if self.device.is_none() {
            self.device = DefaultDevice::watch(self.hwnd, WM_ISLAND_DEVICE)
                .map_err(|e| log::warn!("changes of the playback device unavailable: {e}"))
                .ok();
        }
        shell_win::power::follow_display();
        shell_win::brightness::watch(self.hwnd, WM_ISLAND_BRIGHTNESS);
        self.sync_flyout();
    }

    fn start_services(&mut self) {
        self.sync_banners();
        self.sync_levels();
        if self.cfg.show_media && self.media_service.is_none() {
            self.media_service = Some(MediaService::start(self.hwnd, WM_ISLAND_MEDIA));
        } else if !self.cfg.show_media {
            self.media_service = None;
            self.media = None;
        }
        if self.cfg.show_notifications && self.notifications.is_none() {
            self.notifications = Some(NotificationService::start(self.hwnd, WM_ISLAND_NOTIFY));
        } else if !self.cfg.show_notifications {
            self.notifications = None;
            self.toasts.clear();
        }
        if self.volume.is_none() {
            match Volume::open() {
                Ok(mut v) => {
                    self.level = v.level();
                    self.muted = v.muted();
                    if self.cfg.show_volume {
                        v.watch(self.hwnd, WM_ISLAND_VOLUME);
                    }
                    self.volume = Some(v);
                }
                Err(e) => log::warn!("volume control unavailable: {e}"),
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    // ------------------------------------------------------------ geometry

    fn layout_window(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let s = self.scale;
        let mon = crate::dock::Dock::monitor_rect();
        let room = (mon.right - mon.left) as f32 / s - self.cfg.expanded_width - 2.0 * CARD_M;
        self.side = if room >= SIDE_MIN { room.min(SIDE_W) } else { 0.0 };
        let w = ((self.cfg.expanded_width + self.side) * s).ceil() as i32 + 2;
        let card = EXPANDED_H + LYRICS_H.max(LYRICS_MAX_H);
        let h = ((self.top().max(self.bar_height + CARD_GAP) + card) * s).ceil() as i32 + 2;
        let x = mon.left + (mon.right - mon.left - w) / 2;
        self.win_w = w as f32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, mon.top, w, h, SWP_NOACTIVATE);
        }
        self.render_media();
        self.render_volume();
        self.render_battery();
        self.apply_mode(true);
    }

    /// Gap between the screen top and the plate, in logical pixels.
    fn top(&self) -> f32 {
        if self.wraps() {
            self.bar_height + CARD_GAP
        } else if self.bar_height > 0.0 {
            3.0
        } else {
            6.0
        }
    }

    fn compact_height(&self) -> f32 {
        if self.bar_height > 0.0 {
            (self.bar_height - 6.0).max(22.0)
        } else {
            32.0
        }
    }

    fn target_mode(&self) -> Mode {
        if !self.cfg.enabled {
            return Mode::Hidden;
        }
        if self.hidden_for_fullscreen {
            // Over a film, a volume or brightness key still shows its level:
            // Windows' own indicator is hidden.
            return if self.volume_flash { Mode::Volume } else { Mode::Hidden };
        }
        let has_media = self.media.is_some() && self.cfg.media_place.in_bar();
        if self.want_expanded && has_media {
            Mode::Expanded
        } else if !self.toasts.is_empty() {
            Mode::Notification
        } else if self.battery_flash && (!self.wraps() || self.power_mode.is_some()) {
            Mode::Battery
        } else if self.wraps() {
            // The rest shows around the clock.
            Mode::Hidden
        } else if self.volume_flash {
            Mode::Volume
        } else if has_media {
            Mode::Compact
        } else if self.has_activity() {
            Mode::Activity
        } else {
            Mode::Hidden
        }
    }

    fn has_activity(&self) -> bool {
        self.stopwatch.is_on() || self.reminder.is_some() || self.shelf_count > 0
    }

    /// Size of the plate for `mode`, in pixels.
    fn plate_size(&self, mode: Mode) -> (f32, f32) {
        let s = self.scale;
        match mode {
            // Cards grow out of the pill above them.
            Mode::Hidden if self.wraps() => {
                let (from, to) = self.pill.span().unwrap_or_default();
                ((to - from).max(self.compact_height() * s), self.compact_height() * s)
            }
            Mode::Hidden => (self.compact_height() * s, self.compact_height() * s),
            Mode::Compact => (self.compact_w, self.compact_height() * s),
            Mode::Volume => (VOLUME_W * s, self.compact_height() * s),
            Mode::Notification => (self.cfg.expanded_width * s, NOTIFY_H * s),
            Mode::Battery => (BATTERY_W * s, BATTERY_H * s),
            Mode::Expanded => (self.card_width() * s, self.card_height() * s),
            Mode::Activity => (self.activity_w, self.compact_height() * s),
        }
    }

    /// Lyrics are on in the settings and in the card.
    fn lyrics_open(&self) -> bool {
        self.cfg.lyrics && self.show_lyrics
    }

    /// The pinned card is wider, with the lyrics beside the controls. Not
    /// when the song has none.
    fn wide(&self) -> bool {
        let words = match &self.lyrics {
            LyricsState::Idle | LyricsState::Loading => true,
            LyricsState::Ready(l) => !l.instrumental,
            LyricsState::Missing => false,
        };
        self.pinned && self.side > 0.0 && self.lyrics_open() && words
    }

    /// Width of the media card, in logical pixels.
    fn card_width(&self) -> f32 {
        self.cfg.expanded_width + if self.wide() { self.side } else { 0.0 }
    }

    /// Left, top and width of the lyrics, in logical pixels.
    fn lyrics_place(&self) -> (f32, f32, f32) {
        if self.wide() {
            let left = self.cfg.expanded_width + CARD_M;
            (left, CARD_M, self.card_width() - left - PIN_M - PIN_SIZE - 6.0)
        } else {
            (CARD_M, self.lyrics_top(), self.cfg.expanded_width - 2.0 * CARD_M)
        }
    }

    /// Height of the lyrics area under the controls, in logical pixels: none
    /// when closed or beside them, taller for long lines and for lyrics to
    /// read along.
    fn lyrics_height(&self) -> f32 {
        if !self.lyrics_open() || self.wide() {
            0.0
        } else if self.rows.is_empty() {
            self.verse_height
        } else {
            READING_NOTE + self.rows_visible() as f32 * READING_ROW + READING_GAP
        }
    }

    /// Top of the lyrics area, in logical pixels.
    fn lyrics_top(&self) -> f32 {
        CARD_M + ART + 12.0 + PROGRESS_ROW + 4.0 + CONTROLS_ROW
    }

    /// Rows of the lyrics' page on screen at once.
    fn rows_visible(&self) -> usize {
        self.rows.len().min(if self.wide() { SIDE_ROWS } else { READING_ROWS })
    }

    /// Height of the media card, in logical pixels.
    fn card_height(&self) -> f32 {
        EXPANDED_H + self.lyrics_height()
    }

    /// Top of the volume row, in logical pixels.
    fn volume_row_top(&self) -> f32 {
        self.lyrics_top() + 4.0 + self.lyrics_height()
    }

    fn apply_mode(&mut self, force: bool) {
        self.sync_pill();
        let mode = self.target_mode();
        if mode == self.mode && !force {
            return;
        }
        let previous = self.mode;
        self.mode = mode;
        if let Err(e) = self.try_apply(previous) {
            log::warn!("island: {e}");
        }
    }

    fn try_apply(&mut self, previous: Mode) -> Result<()> {
        let s = self.scale;
        if self.mode == Mode::Activity {
            self.render_activity()?;
        }
        if self.mode == Mode::Expanded {
            // First: the lyrics decide the card's height.
            self.ensure_lyrics();
        }
        // The card may have had another size in the same mode.
        let before = if previous == self.mode { (self.plate.2, self.plate.3) } else { self.plate_size(previous) };
        let (w, h) = self.plate_size(self.mode);
        let x = ((self.win_w - w) / 2.0).round();
        let y = (self.top() * s).round();
        self.plate = (x, y, w, h);
        let radius = match self.mode {
            Mode::Expanded => 28.0 * s,
            Mode::Notification | Mode::Battery => 22.0 * s,
            _ => h / 2.0,
        };
        if previous == Mode::Hidden && !self.leaving {
            self.glass.set_corner_radius(radius)?;
        } else {
            self.glass.morph_corner_radius(radius, MORPH_MS)?;
        }
        self.glass.set_bounds(x, y, w, h)?;
        self.compact.root.SetOpacity(if self.mode == Mode::Compact { 1.0 } else { 0.0 })?;
        self.expanded.root.SetOpacity(if self.mode == Mode::Expanded { 1.0 } else { 0.0 })?;
        self.volume_layer.root.SetOpacity(if self.mode == Mode::Volume { 1.0 } else { 0.0 })?;
        self.battery_layer.root.SetOpacity(if self.mode == Mode::Battery { 1.0 } else { 0.0 })?;
        self.notify_layer.root.SetOpacity(if self.mode == Mode::Notification { 1.0 } else { 0.0 })?;
        self.activity_layer.root.SetOpacity(if self.mode == Mode::Activity { 1.0 } else { 0.0 })?;
        if self.mode == Mode::Battery && previous != Mode::Battery {
            // Its whole time on screen, also after waiting behind a notice.
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_BATTERY, BATTERY_SHOW_MS, None);
            }
        }
        self.turn_satellite()?;
        self.set_bars_playing(self.mode == Mode::Compact && self.media.as_ref().is_some_and(|m| m.playing))?;
        if self.mode == Mode::Expanded {
            self.start_progress();
        } else {
            self.stop_progress();
        }

        if self.mode == Mode::Hidden {
            // It shrinks back into the bar and fades; the window hides once
            // that ends. Over a full-screen app it goes at once.
            self.leaving = previous != Mode::Hidden && !self.hidden_for_fullscreen && crate::theme::animations();
            if self.leaving {
                self.fade_to(0.0)?;
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_SETTLE, MORPH_MS, None);
                }
            } else {
                self.leave();
            }
            return Ok(());
        }
        if std::mem::take(&mut self.leaving) {
            self.fade_to(1.0)?;
        }
        if previous == Mode::Hidden {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
        // While the plate morphs, accept input over the larger of the two
        // shapes; the exact shape follows when the animation ends.
        let (pw, ph) = before;
        let (uw, uh) = (w.max(pw), h.max(ph));
        let ux = ((self.win_w - uw) / 2.0).round();
        unsafe {
            let rgn = CreateRectRgn(ux as i32, y as i32, (ux + uw) as i32 + 1, (y + uh) as i32 + 1);
            SetWindowRgn(self.hwnd, Some(rgn), true);
            SetTimer(Some(self.hwnd), TIMER_SETTLE, MORPH_MS + 20, None);
        }
        Ok(())
    }

    /// Fades the whole island from where it is.
    fn fade_to(&self, opacity: f32) -> Result<()> {
        let c = &self.comp.compositor;
        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrameWithEasingFunction(1.0, opacity, &anim::ease(c)?)?;
        fade.SetDuration(anim::duration(if opacity > 0.0 { anim::FAST_MS } else { MORPH_MS }))?;
        self.win.root.StartAnimation(windows::core::h!("Opacity"), &fade)
    }

    /// Hides the window, ready to show again.
    fn leave(&mut self) {
        self.leaving = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        let _ = self.win.root.StopAnimation(windows::core::h!("Opacity"));
        let _ = self.win.root.SetOpacity(1.0);
    }

    fn settle_region(&mut self) {
        if self.mode == Mode::Hidden {
            self.leave();
            return;
        }
        let (x, y, w, h) = self.plate;
        let r = match self.mode {
            Mode::Expanded => 28.0 * self.scale,
            Mode::Notification | Mode::Battery => 22.0 * self.scale,
            _ => h / 2.0,
        };
        crate::motion::shape(self.hwnd, (x as i32, y as i32), (w as i32, h as i32), r);
    }

    // ------------------------------------------------------------- content

    fn text(&self, sprite: &SpriteVisual, text: &str, style: Style, max: f32) -> Result<(f32, f32)> {
        self.text_colored(sprite, text, style, crate::theme::ink(style.3), max)
    }

    /// Same, in `color` instead of the ink.
    fn text_colored(
        &self,
        sprite: &SpriteVisual,
        text: &str,
        style: Style,
        color: windows::UI::Color,
        max: f32,
    ) -> Result<(f32, f32)> {
        let Style(font, size, weight, _) = style;
        let img = self
            .comp
            .graphics
            .text(text, &TextStyle { font, size: size * self.scale, weight, color, max_width: max.max(1.0) })?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok((img.width, img.height))
    }

    fn render_media(&mut self) {
        if let Err(e) = self.try_render_media() {
            log::warn!("island media: {e}");
        }
    }

    fn try_render_media(&mut self) -> Result<()> {
        let Some(media) = self.media.clone() else { return Ok(()) };
        let s = self.scale;
        let c = self.comp.compositor.clone();

        // Artwork, shared by both layers.
        let key = media.artwork.as_ref().map_or(0, |a| a.key);
        if key != self.art_key {
            self.art_key = key;
            self.art_brush = match &media.artwork {
                Some(a) => {
                    let out_h = (ART * s) as u32;
                    let out_w = out_h * a.size / a.height.max(1);
                    let brush = self.comp.graphics.image_brush_sized(a.size, a.height, &a.bgra, out_w, out_h)?;
                    // The compact pill shows a square: crop wide thumbnails.
                    brush.SetStretch(CompositionStretch::UniformToFill)?;
                    Some(brush)
                }
                None => None,
            };
        }
        let placeholder = c.CreateColorBrushWithColor(crate::theme::ink(50))?;
        for art in [&self.compact.art.visual, &self.expanded.art.visual] {
            match &self.art_brush {
                Some(b) => art.SetBrush(b)?,
                None => art.SetBrush(&placeholder)?,
            }
        }

        // Compact: [art] title [bars]
        let h = self.compact_height() * s;
        let pad = (h - 4.0 * s) / 2.0 - 2.0 * s;
        let art = h - 8.0 * s;
        self.compact.art.set_rect(4.0 * s + pad / 2.0, 4.0 * s, art, art, 6.0 * s)?;
        self.note(&self.compact.art_note, (art, art), 11.0)?;
        let title =
            if media.artist.is_empty() { media.title.clone() } else { format!("{} · {}", media.title, media.artist) };
        let tx = 4.0 * s + pad / 2.0 + art + 9.0 * s;
        let (tw, th) = self.text(
            &self.compact.title,
            &title,
            Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG),
            COMPACT_TITLE_MAX * s,
        )?;
        self.compact.title.SetOffset(Vector3 { x: tx.round(), y: ((h - th) / 2.0).round(), z: 0.0 })?;
        let bars_x = tx + tw + 10.0 * s;
        let (bw, bh, gap) = (2.5 * s, 12.0 * s, 2.5 * s);
        for (i, bar) in self.compact.bars.iter().enumerate() {
            bar.SetSize(Vector2 { x: bw, y: bh })?;
            bar.SetCenterPoint(Vector3 { x: bw / 2.0, y: bh, z: 0.0 })?;
            bar.SetOffset(Vector3 {
                x: (bars_x + i as f32 * (bw + gap)).round(),
                y: ((h - bh) / 2.0).round(),
                z: 0.0,
            })?;
        }
        self.compact_w = (bars_x + 3.0 * bw + 2.0 * gap + 14.0 * s).ceil();

        // Expanded: header (art, title, artist, app), progress, controls.
        let ew = self.cfg.expanded_width * s;
        let m = CARD_M * s;
        let art_h = ART * s;
        let art_w = if media.is_video() { (art_h * 16.0 / 9.0).round() } else { art_h };
        self.expanded.art.set_rect(m, m, art_w, art_h, 10.0 * s)?;
        self.note(&self.expanded.art_note, (art_w, art_h), 24.0)?;
        let col = m + art_w + 14.0 * s;
        let col_w = self.header_width();
        let (_, t1) =
            self.text(&self.expanded.title, &media.title, Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG), col_w)?;
        self.expanded.title.SetOffset(Vector3 { x: col, y: m + 2.0 * s, z: 0.0 })?;
        let artist = if media.album.is_empty() || media.album == media.title {
            media.artist.clone()
        } else {
            format!("{} — {}", media.artist, media.album)
        };
        let (_, t2) =
            self.text(&self.expanded.artist, &artist, Style(TEXT_FONT, BODY, Weight::Regular, SOFT), col_w)?;
        self.expanded.artist.SetOffset(Vector3 { x: col, y: m + 2.0 * s + t1 + 1.0 * s, z: 0.0 })?;
        self.expanded.app.SetOffset(Vector3 { x: col, y: m + 4.0 * s + t1 + t2, z: 0.0 })?;
        self.render_pin()?;

        self.buttons.retain(|b| matches!(b.4, Button::VolumeTrack | Button::Pin));
        self.buttons.push((m, m, m + art_w, m + art_h, Button::Source));

        // Progress: elapsed, bar, remaining.
        let row = m + art_h + 12.0 * s;
        let cy = row + PROGRESS_ROW * s / 2.0;
        let label_w = 44.0 * s;
        let th = 4.0 * s;
        let bx = m + label_w;
        let bw = ew - 2.0 * m - 2.0 * label_w;
        self.bar = (bx, (cy - th / 2.0).round(), bw, th);
        self.expanded.bar_track.set_rect(bx, self.bar.1, bw, th, th / 2.0)?;
        let has_timeline = media.duration_ms > 0;
        for v in [&self.expanded.bar_track.visual, &self.expanded.bar_fill.visual] {
            v.SetIsVisible(has_timeline)?;
        }
        self.expanded.elapsed.SetIsVisible(has_timeline)?;
        self.expanded.remaining.SetIsVisible(has_timeline)?;
        if has_timeline {
            self.buttons.push((bx - 4.0 * s, cy - 9.0 * s, bx + bw + 4.0 * s, cy + 9.0 * s, Button::Seek));
        }
        self.second_drawn = None;

        // Controls: lyrics toggle on the left, transport in the middle.
        let row = row + PROGRESS_ROW * s + 4.0 * s;
        let row_center = row + CONTROLS_ROW * s / 2.0;
        let slot = 56.0 * s;
        let mid = ew / 2.0;
        let glyphs = [
            (&self.expanded.prev, GLYPH_PREV, media.can_previous, Button::Previous, 16.0, mid - slot),
            (
                &self.expanded.play,
                if media.playing { GLYPH_PAUSE } else { GLYPH_PLAY },
                media.can_play_pause,
                Button::PlayPause,
                22.0,
                mid,
            ),
            (&self.expanded.next, GLYPH_NEXT, media.can_next, Button::Next, 16.0, mid + slot),
        ];
        for (sprite, glyph, enabled, button, size, cx) in glyphs {
            let alpha = if enabled { 240 } else { 70 };
            let (gw, gh) =
                self.text(sprite, &glyph.to_string(), Style(ICON_FONT, size, Weight::Regular, alpha), 64.0 * s)?;
            sprite.SetOffset(Vector3 { x: (cx - gw / 2.0).round(), y: (row_center - gh / 2.0).round(), z: 0.0 })?;
            if enabled {
                self.buttons.push((
                    cx - slot / 2.0,
                    row_center - 20.0 * s,
                    cx + slot / 2.0,
                    row_center + 20.0 * s,
                    button,
                ));
            }
        }
        let lyrics_btn = &self.expanded.lyrics_btn;
        lyrics_btn.SetIsVisible(self.cfg.lyrics)?;
        if self.cfg.lyrics {
            let alpha = if self.show_lyrics { 240 } else { 110 };
            let (gw, gh) = self.text(
                lyrics_btn,
                &GLYPH_LYRICS.to_string(),
                Style(ICON_FONT, 15.0, Weight::Regular, alpha),
                40.0 * s,
            )?;
            let cx = m + 14.0 * s;
            lyrics_btn.SetOffset(Vector3 { x: (cx - gw / 2.0).round(), y: (row_center - gh / 2.0).round(), z: 0.0 })?;
            self.buttons.push((
                cx - 20.0 * s,
                row_center - 20.0 * s,
                cx + 20.0 * s,
                row_center + 20.0 * s,
                Button::Lyrics,
            ));
        }
        self.break_rows()?;
        self.lyric_drawn = None;
        self.render_card_volume()?;
        self.update_progress();
        Ok(())
    }

    /// The pin button in plate coordinates: left, top and side.
    fn pin_rect(&self) -> (f32, f32, f32) {
        let s = self.scale;
        let side = (PIN_SIZE * s).round();
        ((self.card_width() * s - PIN_M * s - side).round(), (PIN_M * s).round(), side)
    }

    /// Draws the note that stands for a missing artwork, in a box `w` by `h`.
    fn note(&self, sprite: &SpriteVisual, (w, h): (f32, f32), size: f32) -> Result<()> {
        sprite.SetIsVisible(self.art_brush.is_none())?;
        if self.art_brush.is_some() {
            return Ok(());
        }
        let (gw, gh) = self.text(sprite, GLYPH_NOTE, Style(ICON_FONT, size, Weight::Regular, SOFT), w)?;
        sprite.SetOffset(Vector3 { x: ((w - gw) / 2.0).round(), y: ((h - gh) / 2.0).round(), z: 0.0 })
    }

    /// Room for the title, between the artwork and the pin button (its place
    /// on the narrow card, so the title does not change with the width).
    fn header_width(&self) -> f32 {
        let s = self.scale;
        let video = self.media.as_ref().is_some_and(|m| m.is_video());
        let art_h = ART * s;
        let art_w = if video { (art_h * 16.0 / 9.0).round() } else { art_h };
        (self.cfg.expanded_width - PIN_M - PIN_SIZE - 8.0) * s - (CARD_M * s + art_w + 14.0 * s)
    }

    /// Draws the pin button: a faint plate, lit under the pointer and filled
    /// while the card is pinned. The app's line says what a click does.
    fn render_pin(&mut self) -> Result<()> {
        let (x, y, side) = self.pin_rect();
        let slack = 4.0 * self.scale;
        self.buttons.retain(|b| b.4 != Button::Pin);
        self.buttons.push((x - slack, y - slack, x + side + slack, y + side + slack, Button::Pin));
        let Some(media) = self.media.as_ref() else { return Ok(()) };
        let e = &self.expanded;
        let c = &self.comp.compositor;
        let fill = match (self.pinned, self.pin_hover) {
            (true, _) => crate::theme::active(255),
            (false, true) => crate::theme::hover(56),
            (false, false) => crate::theme::ink(20).into(),
        };
        e.pin_back.set_fill(c, fill)?;
        e.pin_back.set_rect(x, y, side, side, side / 2.0)?;
        let (glyph, color) = if self.pinned {
            (GLYPH_PINNED, crate::theme::on_active())
        } else {
            (GLYPH_PIN, crate::theme::ink(if self.pin_hover { 250 } else { 190 }))
        };
        let style = Style(ICON_FONT, 11.5, Weight::Regular, 255);
        let (gw, gh) = self.text_colored(&e.pin, &glyph.to_string(), style, color, side)?;
        e.pin.SetOffset(Vector3 { x: (x + (side - gw) / 2.0).round(), y: (y + (side - gh) / 2.0).round(), z: 0.0 })?;
        let hint = match (self.pin_hover, self.pinned) {
            (true, true) => words(self.lang, "Pinned · click to release", "Fixado · clique para soltar"),
            (true, false) => words(self.lang, "Click to keep this open", "Clique para manter aberto"),
            _ => "",
        };
        let (line, alpha) = if hint.is_empty() { (media.app_name(), 120) } else { (hint.to_string(), 215) };
        self.text(&e.app, &line, Style(TEXT_FONT, CAPTION, Weight::Regular, alpha), self.header_width())?;
        Ok(())
    }

    fn set_pin_hover(&mut self, hover: bool) {
        if hover != self.pin_hover {
            self.pin_hover = hover;
            if let Err(e) = self.render_pin() {
                log::warn!("island pin: {e}");
            }
        }
    }

    // -------------------------------------------------- progress and lyrics

    fn start_progress(&mut self) {
        if !self.progress_running {
            self.progress_running = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_PROGRESS, PROGRESS_MS, None);
            }
        }
        self.update_progress();
    }

    fn stop_progress(&mut self) {
        if self.progress_running {
            self.progress_running = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_PROGRESS);
            }
        }
    }

    /// Moves the bar, the time labels and the lyric line to the position
    /// now. Redraws text only when the second or the line changes.
    fn update_progress(&mut self) {
        if let Err(e) = self.try_update_progress() {
            log::debug!("island progress: {e}");
        }
    }

    fn try_update_progress(&mut self) -> Result<()> {
        let Some(media) = self.media.as_ref() else { return Ok(()) };
        let pos = media.position_now();
        let dur = media.duration_ms;
        if dur > 0 {
            let s = self.scale;
            let (bx, by, bw, th) = self.bar;
            let fill = (bw * pos as f32 / dur as f32).clamp(th, bw);
            self.expanded.bar_fill.set_rect(bx, by, fill, th, th / 2.0)?;
            let seconds = (pos / 1000, dur.saturating_sub(pos) / 1000);
            if self.second_drawn != Some(seconds) {
                self.second_drawn = Some(seconds);
                let ew = self.cfg.expanded_width * s;
                let m = CARD_M * s;
                let style = Style(TEXT_FONT, CAPTION, Weight::SemiBold, SOFT);
                let (_, eh) = self.text(&self.expanded.elapsed, &lyrics::clock(pos), style, 44.0 * s)?;
                let remaining = format!("-{}", lyrics::clock(dur.saturating_sub(pos)));
                let (rw, _) = self.text(&self.expanded.remaining, &remaining, style, 44.0 * s)?;
                let cy = by + th / 2.0;
                self.expanded.elapsed.SetOffset(Vector3 { x: m, y: (cy - eh / 2.0).round(), z: 0.0 })?;
                self.expanded.remaining.SetOffset(Vector3 {
                    x: (ew - m - rw).round(),
                    y: (cy - eh / 2.0).round(),
                    z: 0.0,
                })?;
            }
        }
        let line = match &self.lyrics {
            LyricsState::Ready(l) if l.synced() => lyrics::current(&l.lines, pos),
            _ => None,
        };
        if !self.rows.is_empty() {
            let row = self.page_row(line, pos, dur);
            if self.peeked.is_some_and(|at| at.elapsed().as_millis() >= PEEK_MS) {
                self.peeked = None;
                self.reading.recenter();
            }
            self.reading.follow(row, self.rows_visible(), self.rows.len());
        }
        if self.lyric_drawn != Some(line) {
            self.lyric_drawn = Some(line);
            self.render_lyrics(line)?;
        }
        self.render_rows(line)
    }

    /// The row of the page the song is at: that of the line sung, or an
    /// estimate without timing.
    fn page_row(&self, line: Option<usize>, pos: u64, dur: u64) -> Option<usize> {
        if self.row_lines.is_empty() {
            lyrics::estimate(&self.rows, pos, dur)
        } else {
            line.and_then(|line| self.row_lines.iter().position(|l| *l == line))
        }
    }

    /// Draws the lyrics area: the line sung now in bold, the next one dim, or
    /// what goes with a page of rows.
    fn render_lyrics(&self, line: Option<usize>) -> Result<()> {
        let e = &self.expanded;
        let open = self.lyrics_open();
        let reading = !self.rows.is_empty();
        let wide = self.wide();
        // A synced page needs no note.
        e.line_now.SetIsVisible(open && self.row_lines.is_empty())?;
        e.line_next.SetIsVisible(open && !reading)?;
        e.reading.view.SetIsVisible(open && reading)?;
        e.divider.SetIsVisible(wide)?;
        if !open {
            return Ok(());
        }
        let s = self.scale;
        let (left, top, max) = self.lyrics_place();
        let (left, top, max) = ((left * s).round(), (top * s).round(), max * s);
        let lang = self.lang;
        if wide {
            e.divider.SetOffset(Vector3 { x: (self.cfg.expanded_width * s).round(), y: top, z: 0.0 })?;
            e.divider.SetSize(Vector2 { x: s.round().max(1.0), y: ((EXPANDED_H - 2.0 * CARD_M) * s).round() })?;
        }
        if !self.row_lines.is_empty() {
            return Ok(());
        }
        if reading {
            let has_position = self.media.as_ref().is_some_and(|m| m.duration_ms > 0);
            let note = match (self.rows.len() > self.rows_visible(), has_position) {
                (false, _) => words(lang, "Lyrics without timing", "Letra sem sincronização"),
                (true, true) => {
                    words(lang, "No timing for this song · scroll to adjust", "Sem sincronização · role para ajustar")
                }
                (true, false) => {
                    words(lang, "No timing for this song · scroll to read", "Sem sincronização · role para ler")
                }
            };
            self.text(&e.line_now, note, Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT), max)?;
            e.line_now.SetOffset(Vector3 { x: left, y: top, z: 0.0 })?;
            return Ok(());
        }
        let (now, next): (String, String) = match &self.lyrics {
            LyricsState::Idle | LyricsState::Loading => {
                (words(lang, "Looking for lyrics…", "Procurando a letra…").into(), String::new())
            }
            LyricsState::Ready(l) if l.instrumental => {
                (words(lang, "Instrumental", "Instrumental").into(), String::new())
            }
            LyricsState::Ready(l) if l.synced() => {
                let text = |i: usize| l.lines.get(i).map(sung).unwrap_or_default();
                line.map_or_else(|| ("♪".into(), text(0)), |i| (text(i), text(i + 1)))
            }
            // Without timing they are rows to read, drawn above.
            LyricsState::Missing | LyricsState::Ready(_) => (
                words(lang, "No lyrics found", "Letra não encontrada").into(),
                words(lang, "Lyrics come from LRCLIB", "As letras vêm do LRCLIB").into(),
            ),
        };
        let synced = matches!(&self.lyrics, LyricsState::Ready(l) if l.synced());
        let now_style = if synced { NOW_STYLE } else { Style(TEXT_FONT, BODY, Weight::Regular, SOFT) };
        let nh = self.lines(&e.line_now, &now, now_style, max, NOW_ROWS as f32 * (NOW_ROW + 1.0) * s)?;
        e.line_now.SetOffset(Vector3 { x: left, y: top, z: 0.0 })?;
        self.lines(&e.line_next, &next, NEXT_STYLE, max, NEXT_ROWS as f32 * (NEXT_ROW + 1.0) * s)?;
        e.line_next.SetOffset(Vector3 { x: left, y: (top + nh + 3.0 * s).round(), z: 0.0 })?;
        Ok(())
    }

    /// Text wrapped at `max`, at most `max_height` tall; returns its height.
    fn lines(&self, sprite: &SpriteVisual, text: &str, style: Style, max: f32, max_height: f32) -> Result<f32> {
        let img = self.comp.graphics.paragraph(text, &self.text_style(style, max), max_height)?;
        sprite.SetBrush(&img.brush)?;
        sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
        Ok(img.height)
    }

    fn text_style(&self, Style(font, size, weight, alpha): Style, max: f32) -> TextStyle<'static> {
        TextStyle { font, size: size * self.scale, weight, color: crate::theme::ink(alpha), max_width: max.max(1.0) }
    }

    /// Breaks the lyrics into the rows of a page as wide as their place, or
    /// measures how tall the longest synced lines get.
    fn break_rows(&mut self) -> Result<()> {
        self.rows_drawn = None;
        self.slots_drawn.fill(None);
        let (_, _, max) = self.lyrics_place();
        let max = max * self.scale;
        let measured = Some((self.wide(), max));
        if self.measured == measured {
            return Ok(());
        }
        let (mut rows, mut row_lines, mut height) = (Vec::new(), Vec::new(), LYRICS_H);
        let graphics = &self.comp.graphics;
        match &self.lyrics {
            LyricsState::Ready(l) if l.instrumental => {}
            LyricsState::Ready(l) if l.synced() && self.wide() => {
                let style = self.text_style(NOW_STYLE, max);
                for (i, line) in l.lines.iter().enumerate() {
                    let split = graphics.wrap(&sung(line), &style)?;
                    row_lines.extend(split.iter().map(|_| i));
                    rows.extend(split);
                }
            }
            LyricsState::Ready(l) if l.synced() => {
                // As tall as the longest pair of lines needs, all along the
                // song, so the card keeps its size.
                let (now, next) = (self.text_style(NOW_STYLE, max), self.text_style(NEXT_STYLE, max));
                let mut before = 1;
                for line in &l.lines {
                    let text = sung(line);
                    let below = graphics.wrap(&text, &next)?.len().min(NEXT_ROWS);
                    height = height.max(before as f32 * NOW_ROW + 3.0 + below as f32 * NEXT_ROW + 12.0);
                    before = graphics.wrap(&text, &now)?.len().min(NOW_ROWS);
                }
                height = height.max(before as f32 * NOW_ROW + 12.0);
            }
            LyricsState::Ready(l) => {
                let style = self.text_style(READING_STYLE, max);
                for verse in lyrics::verses(&l.plain) {
                    if verse.is_empty() {
                        rows.push(verse);
                    } else {
                        rows.extend(graphics.wrap(&verse, &style)?);
                    }
                }
            }
            _ => {}
        }
        self.rows = rows;
        self.row_lines = row_lines;
        self.verse_height = height;
        self.measured = measured;
        Ok(())
    }

    /// Slides the page to the first row on screen. Synced, the line sung now
    /// is bright and the others dim. Without timing none is marked, since the
    /// position is an estimate; the rows at the edges are dimmer when there
    /// is more beyond them.
    fn render_rows(&mut self, line: Option<usize>) -> Result<()> {
        let first = self.reading.first;
        if self.rows.is_empty() || !self.lyrics_open() || self.rows_drawn == Some((first, line)) {
            return Ok(());
        }
        let s = self.scale;
        let synced = !self.row_lines.is_empty();
        let (style, row_h, note) =
            if synced { (NOW_STYLE, SUNG_ROW, 0.0) } else { (READING_STYLE, READING_ROW, READING_NOTE) };
        let (left, top, max) = self.lyrics_place();
        let style = self.text_style(style, max * s);
        let row_h = (row_h * s).round();
        let (visible, total) = (self.rows_visible(), self.rows.len());
        let layer = &self.expanded.reading;
        if self.rows_drawn.is_none() {
            layer.view.SetOffset(Vector3 { x: (left * s).round(), y: ((top + note) * s).round(), z: 0.0 })?;
            layer.view.SetSize(Vector2 { x: style.max_width, y: row_h * visible as f32 })?;
        }
        let near = first.saturating_sub(SPARE_ROWS)..(first + visible + SPARE_ROWS).min(total);
        for row in near.clone() {
            let slot = row % layer.slots.len();
            let sprite = &layer.slots[slot];
            if self.slots_drawn[slot] != Some(row) {
                self.slots_drawn[slot] = Some(row);
                let img = self.comp.graphics.text(&self.rows[row], &style)?;
                sprite.SetBrush(&img.brush)?;
                sprite.SetSize(Vector2 { x: img.width, y: img.height })?;
                sprite.SetOffset(Vector3 { x: 0.0, y: row as f32 * row_h, z: 0.0 })?;
            }
            let bright = if synced {
                line == Some(self.row_lines[row])
            } else {
                let more_above = row <= first && first > 0;
                let more_below = row + 1 >= first + visible && first + visible < total;
                !more_above && !more_below
            };
            sprite.SetOpacity(if bright { 1.0 } else { 0.4 })?;
        }
        for (slot, row) in self.slots_drawn.iter_mut().enumerate() {
            // Left over from another place in the text.
            if row.is_some_and(|r| !near.contains(&r)) {
                *row = None;
                layer.slots[slot].SetOpacity(0.0)?;
            }
        }
        // A step slides; a jump (a new song, a seek) does not.
        let step = self.rows_drawn.is_some_and(|(before, _)| before.abs_diff(first) <= SPARE_ROWS);
        if !step {
            layer.page.SetImplicitAnimations(None)?;
        }
        layer.page.SetOffset(Vector3 { x: 0.0, y: -(first as f32 * row_h), z: 0.0 })?;
        if !step {
            layer.page.SetImplicitAnimations(&layer.slide)?;
        }
        self.rows_drawn = Some((first, line));
        Ok(())
    }

    /// Scrolls the lyrics under the pointer. False when there is nothing to
    /// scroll there, and the wheel is for the volume.
    fn scroll_lyrics(&mut self, delta: i16) -> bool {
        let (px, py) = self.pointer();
        let s = self.scale;
        let (left, top, _) = self.lyrics_place();
        let bottom = if self.wide() { EXPANDED_H } else { top + self.lyrics_height() };
        let over = self.mode == Mode::Expanded
            && self.lyrics_open()
            && self.rows.len() > self.rows_visible()
            && ((left - CARD_M) * s..=self.plate.2).contains(&px)
            && (top * s..=bottom * s).contains(&py);
        if !over {
            return false;
        }
        self.wheel_rest -= f32::from(delta) / 120.0;
        let rows = self.wheel_rest.trunc();
        self.wheel_rest -= rows;
        if rows != 0.0 {
            let (pos, dur) = self.media.as_ref().map_or((0, 0), |m| (m.position_now(), m.duration_ms));
            let line = match &self.lyrics {
                LyricsState::Ready(l) if l.synced() => lyrics::current(&l.lines, pos),
                _ => None,
            };
            let row = self.page_row(line, pos, dur);
            // Without timing the reader knows better; synced, it is a look
            // ahead or back.
            self.peeked = (!self.row_lines.is_empty()).then(Instant::now);
            self.reading.scroll(rows as i64, row, self.rows_visible(), self.rows.len());
            if let Err(e) = self.render_rows(line) {
                log::warn!("island lyrics: {e}");
            }
        }
        true
    }

    /// Looks the playing track's lyrics up when the card is open: from
    /// memory, else on a background thread (disk cache, then LRCLIB).
    fn ensure_lyrics(&mut self) {
        if !self.lyrics_open() {
            return;
        }
        let Some(m) = self.media.as_ref() else { return };
        let Some(query) = Query::from_player(&m.title, &m.artist, &m.album, m.duration_ms) else {
            if self.lyrics != LyricsState::Missing {
                self.lyrics_key = 0;
                self.set_lyrics(LyricsState::Missing);
            }
            return;
        };
        let key = query.key();
        if key == self.lyrics_key {
            return;
        }
        self.lyrics_key = key;
        match self.lyrics_memory.get(&key).cloned() {
            Some(found) => self.set_lyrics(found.map_or(LyricsState::Missing, LyricsState::Ready)),
            None => {
                self.set_lyrics(LyricsState::Loading);
                shell_win::lyrics::fetch(self.hwnd, WM_ISLAND_LYRICS, query);
            }
        }
    }

    fn on_lyrics(&mut self, found: shell_win::lyrics::Found) {
        let shell_win::lyrics::Found { key, lyrics, settled } = found;
        if settled {
            if self.lyrics_memory.len() >= LYRICS_MEMORY {
                self.lyrics_memory.clear();
            }
            self.lyrics_memory.insert(key, lyrics.clone());
        }
        if key == self.lyrics_key {
            if !settled {
                // Offline: the next time the card opens asks again.
                self.lyrics_key = 0;
            }
            let before = self.plate_size(Mode::Expanded);
            self.set_lyrics(lyrics.map_or(LyricsState::Missing, LyricsState::Ready));
            if self.mode == Mode::Expanded && self.plate_size(Mode::Expanded) != before {
                self.apply_mode(true);
            }
        }
    }

    /// Changes what the lyrics area shows. The caller resizes the card.
    fn set_lyrics(&mut self, state: LyricsState) {
        self.lyrics = match state {
            LyricsState::Ready(l) if !l.synced() && !l.instrumental && l.plain.trim().is_empty() => {
                LyricsState::Missing
            }
            state => state,
        };
        self.measured = None;
        self.reading = Reading::default();
        self.peeked = None;
        self.wheel_rest = 0.0;
        self.lyric_drawn = None;
        // The volume row sits under the lyrics, whatever their height, and the
        // pin in the corner, whatever the width.
        if let Err(e) = self.break_rows().and_then(|()| self.render_card_volume()).and_then(|()| self.render_pin()) {
            log::warn!("island lyrics: {e}");
        }
        self.update_progress();
    }

    /// Opens or closes the lyrics area; the card grows or shrinks.
    fn toggle_lyrics(&mut self) {
        self.show_lyrics = !self.show_lyrics;
        self.render_media();
        self.render_lyrics(None).ok();
        self.ensure_lyrics();
        self.apply_mode(true);
    }

    fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
        log::info!("island: media card {}", if pinned { "pinned" } else { "released" });
        if pinned {
            self.want_expanded = true;
        }
        // The card changes its width.
        self.render_media();
        self.apply_mode(self.mode == Mode::Expanded);
        // The pin moved away from the pointer; released, the card closes if
        // the pointer is not on it any more.
        let (px, py) = self.pointer();
        self.set_pin_hover(self.pin_at(px, py));
        self.start_polling();
    }

    fn pin_at(&self, px: f32, py: f32) -> bool {
        self.button_at(px + self.plate.0, py + self.plate.1).is_some_and(|b| b.4 == Button::Pin)
    }

    /// Language of the card's own words.
    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.lyric_drawn = None;
            self.update_progress();
            let _ = self.render_pin();
        }
    }

    fn set_bars_playing(&self, playing: bool) -> Result<()> {
        dance(&self.comp.compositor, &self.compact.bars, playing)
    }

    fn volume_glyph(&self) -> char {
        if self.muted || self.level <= 0.0 {
            GLYPH_MUTE
        } else {
            GLYPH_VOLUME[((self.level * 3.0).ceil() as usize).min(3)]
        }
    }

    /// Volume row at the bottom of the media card; click the bar to set it.
    fn render_card_volume(&mut self) -> Result<()> {
        let s = self.scale;
        let ew = self.cfg.expanded_width * s;
        let m = CARD_M * s;
        let cy = (self.volume_row_top() + VOLUME_ROW / 2.0) * s;
        let e = &self.expanded;
        let (gw, gh) = self.text(
            &e.vol_icon,
            &self.volume_glyph().to_string(),
            Style(ICON_FONT, 13.0, Weight::Regular, 220),
            40.0 * s,
        )?;
        e.vol_icon.SetOffset(Vector3 { x: m, y: (cy - gh / 2.0).round(), z: 0.0 })?;
        let pct = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
        let (pw, ph) =
            self.text(&e.vol_pct, &pct.to_string(), Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG), 40.0 * s)?;
        e.vol_pct.SetOffset(Vector3 { x: (ew - m - pw).round(), y: (cy - ph / 2.0).round(), z: 0.0 })?;
        let tx = m + gw.max(16.0 * s) + 10.0 * s;
        let tw = ew - m - 30.0 * s - tx;
        let th = 4.0 * s;
        e.vol_track.set_rect(tx, (cy - th / 2.0).round(), tw, th, th / 2.0)?;
        e.vol_fill.set_rect(tx, (cy - th / 2.0).round(), (tw * pct as f32 / 100.0).max(th), th, th / 2.0)?;
        self.buttons.retain(|b| b.4 != Button::VolumeTrack);
        self.buttons.push((tx - 6.0 * s, cy - 10.0 * s, tx + tw + 6.0 * s, cy + 10.0 * s, Button::VolumeTrack));
        Ok(())
    }

    fn render_volume(&mut self) {
        if let Err(e) = self.try_render_volume() {
            log::warn!("island volume: {e}");
        }
        if self.around == Around::Level {
            self.sync_pill();
        }
    }

    fn try_render_volume(&mut self) -> Result<()> {
        self.render_card_volume()?;
        let s = self.scale;
        let h = self.compact_height() * s;
        let glyph = if self.brightness.is_some() { GLYPH_BRIGHTNESS } else { self.volume_glyph() };
        let (gw, gh) = self.text(
            &self.volume_layer.icon,
            &glyph.to_string(),
            Style(ICON_FONT, 14.0, Weight::Regular, 240),
            40.0 * s,
        )?;
        let x0 = 14.0 * s;
        self.volume_layer.icon.SetOffset(Vector3 { x: x0, y: ((h - gh) / 2.0).round(), z: 0.0 })?;
        let volume = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
        let pct = self.brightness.unwrap_or(volume);
        let (pw, ph) = self.text(
            &self.volume_layer.percent,
            &pct.to_string(),
            Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG),
            40.0 * s,
        )?;
        let w = VOLUME_W * s;
        self.volume_layer.percent.SetOffset(Vector3 {
            x: (w - 14.0 * s - pw).round(),
            y: ((h - ph) / 2.0).round(),
            z: 0.0,
        })?;
        let tx = x0 + gw.max(16.0 * s) + 10.0 * s;
        let tw = w - tx - 14.0 * s - 26.0 * s - 8.0 * s;
        let th = 4.0 * s;
        let ty = ((h - th) / 2.0).round();
        self.volume_layer.track.set_rect(tx, ty, tw, th, th / 2.0)?;
        self.volume_layer.fill.set_rect(tx, ty, (tw * pct as f32 / 100.0).max(th), th, th / 2.0)?;
        Ok(())
    }

    // ------------------------------------------------------------- battery

    /// The battery now. The charger going in or out, a full charge and a
    /// low one open the card for a few seconds.
    pub fn set_battery(&mut self, now: Option<Battery>) {
        if now == self.battery {
            return;
        }
        let change = self.battery.zip(now).and_then(|(before, now)| now.change_from(&before));
        self.battery = now;
        if now.is_none() {
            self.battery_flash = false;
            self.apply_mode(false);
        }
        match change.filter(|_| self.cfg.show_battery) {
            Some(change) => {
                let turned = matches!(change, battery::Change::Plugged | battery::Change::Unplugged);
                self.power_mode = None;
                self.show_battery(turned);
            }
            // The card follows the figures while it is open.
            None if self.mode == Mode::Battery => self.render_battery(),
            None if self.around == Around::Battery => self.sync_pill(),
            None => {}
        }
    }

    /// Opens the battery card, with the light moving to the other side of
    /// the moon when `sweep` is set.
    fn show_battery(&mut self, sweep: bool) {
        if self.battery.is_none() {
            return;
        }
        self.battery_sweep = (sweep && crate::theme::animations()).then(Instant::now);
        self.render_battery();
        self.battery_flash = true;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_BATTERY, BATTERY_SHOW_MS, None);
            if self.battery_sweep.is_some() {
                SetTimer(Some(self.hwnd), TIMER_SWEEP, SWEEP_FRAME_MS, None);
            }
        }
        self.apply_mode(false);
    }

    /// Tells that the PC changed to the power mode called `name`.
    pub fn show_power_mode(&mut self, name: String) {
        self.power_mode = Some(name);
        self.show_battery(false);
    }

    fn on_battery_timeout(&mut self) {
        // Behind a notification or the media card a low charge waits for its
        // turn, and an open card stays while the pointer is on it.
        let shows = self.mode == Mode::Battery || self.around == Around::Battery;
        let waiting = !shows && self.battery.is_some_and(|b| b.is_low());
        if waiting || (self.mode == Mode::Battery && self.cursor_inside()) {
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_BATTERY);
        }
        self.battery_flash = false;
        self.apply_mode(false);
    }

    fn on_sweep_tick(&mut self) {
        let done = self.battery_sweep.is_none_or(|t| t.elapsed().as_secs_f64() * 1000.0 >= SWEEP_DELAY_MS + SWEEP_MS);
        if done {
            self.battery_sweep = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_SWEEP);
            }
        }
        if let Err(e) = self.render_moon() {
            log::warn!("island battery: {e}");
        }
    }

    fn render_battery(&mut self) {
        if let Err(e) = self.render_moon().and_then(|()| self.render_battery_text()) {
            log::warn!("island battery: {e}");
        }
    }

    /// Draws the moon where its light is now. While it moves, the satellite
    /// goes once around it.
    fn render_moon(&self) -> Result<()> {
        let Some(b) = self.battery else { return Ok(()) };
        let s = self.scale;
        let t = self
            .battery_sweep
            .map_or(1.0, |at| ((at.elapsed().as_secs_f64() * 1000.0 - SWEEP_DELAY_MS) / SWEEP_MS).clamp(0.0, 1.0));
        let side = (BATTERY_MOON * s).round();
        let turn = (1.0 - t).powi(2) * std::f64::consts::TAU;
        let colors = crate::theme::battery_palette(b.is_low());
        let picture = if b.plugged { Picture::Orbit } else { Picture::Moon };
        let pixels = battery::pixels(side as u32, b.sweep(t), picture, &colors);
        let brush = self.comp.graphics.image_brush(side as u32, side as u32, &pixels, side as u32)?;
        let moon = &self.battery_layer.moon;
        moon.SetBrush(&brush)?;
        moon.SetSize(Vector2 { x: side, y: side })?;
        let satellite = &self.battery_layer.satellite;
        satellite.draw(&self.comp, side as u32, &colors, b.plugged)?;
        if self.battery_sweep.is_some() {
            satellite.set_angle(-turn as f32)?;
        } else {
            self.turn_satellite()?;
        }
        moon.SetOffset(Vector3 { x: (12.0 * s).round(), y: ((BATTERY_H * s - side) / 2.0).round(), z: 0.0 })
    }

    /// The satellite goes around while the card shows a charging battery.
    fn turn_satellite(&self) -> Result<()> {
        let charging = self.battery.is_some_and(|b| b.charging) && self.battery_sweep.is_none();
        self.battery_layer.satellite.turn(charging && self.mode == Mode::Battery)
    }

    fn render_battery_text(&self) -> Result<()> {
        let Some(b) = self.battery else { return Ok(()) };
        let s = self.scale;
        let (state, detail) = b.lines(self.lang);
        let title = self.power_mode.as_deref().unwrap_or(state);
        let x = ((12.0 + BATTERY_MOON + 12.0) * s).round();
        let max = BATTERY_W * s - x - 14.0 * s;
        let l = &self.battery_layer;
        let (_, th) = self.text(&l.title, title, Style(TEXT_FONT, HEADING, Weight::SemiBold, STRONG), max)?;
        let (_, dh) = self.text(&l.detail, &detail, Style(TEXT_FONT, BODY, Weight::Regular, SOFT), max)?;
        let top = ((BATTERY_H * s - th - dh) / 2.0).round();
        l.title.SetOffset(Vector3 { x, y: top, z: 0.0 })?;
        l.detail.SetOffset(Vector3 { x, y: top + th, z: 0.0 })
    }

    // --------------------------------------------------------------- input

    /// The pointer in plate coordinates.
    fn pointer(&self) -> (f32, f32) {
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        ((pt.x - rc.left) as f32 - self.plate.0, (pt.y - rc.top) as f32 - self.plate.1)
    }

    fn cursor_inside(&self) -> bool {
        let (px, py) = self.pointer();
        px >= 0.0 && px <= self.plate.2 && py >= -2.0 && py <= self.plate.3
    }

    fn start_polling(&mut self) {
        if !self.polling {
            self.polling = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_POLL, POLL_MS, None);
            }
        }
    }

    /// The mouse is on the pill around the clock or, with a card open, in
    /// the gap between them.
    fn cursor_on_pill(&self) -> bool {
        let Some((from, to)) = self.pill.span().filter(|_| self.wraps()) else { return false };
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = GetWindowRect(self.hwnd, &mut rc);
        }
        let x = (pt.x - crate::dock::Dock::monitor_rect().left) as f32;
        let y = (pt.y - rc.top) as f32;
        let bar = self.bar_height * self.scale;
        if y < 0.0 || y > self.plate.1 {
            return false;
        }
        let under = (pt.x - rc.left) as f32;
        let over_card = self.mode != Mode::Hidden && under >= self.plate.0 && under <= self.plate.0 + self.plate.2;
        (x >= from && x <= to) || (y >= bar && over_card)
    }

    /// The mouse is on a wing of the pill, off the clock itself.
    fn cursor_on_wing(&self) -> bool {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let x = (pt.x - crate::dock::Dock::monitor_rect().left) as f32;
        self.cursor_on_pill() && self.clock.is_some_and(|c| x < c.x || x > c.x + c.width)
    }

    fn poll(&mut self) {
        if self.cursor_inside() || self.cursor_on_pill() {
            self.outside_since = None;
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_EXPAND);
        }
        self.set_pin_hover(false);
        if self.want_expanded && !self.pinned {
            let since = *self.outside_since.get_or_insert_with(Instant::now);
            if since.elapsed().as_millis() < COLLAPSE_AFTER_MS {
                return;
            }
            self.want_expanded = false;
            self.apply_mode(false);
        }
        self.outside_since = None;
        self.polling = false;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_POLL);
        }
    }

    fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.start_polling();
        self.set_pin_hover(self.button_at(x, y).is_some_and(|b| b.4 == Button::Pin));
        if self.mode == Mode::Compact && !self.want_expanded {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_EXPAND, EXPAND_DELAY_MS, None);
            }
        }
    }

    /// The media card's button at a point of the window.
    fn button_at(&self, x: f32, y: f32) -> Option<(f32, f32, f32, f32, Button)> {
        let (px, py) = (x - self.plate.0, y - self.plate.1);
        (self.mode == Mode::Expanded)
            .then(|| self.buttons.iter().find(|(x0, y0, x1, y1, _)| px >= *x0 && px <= *x1 && py >= *y0 && py <= *y1))
            .flatten()
            .copied()
    }

    fn on_click(&mut self, x: f32, y: f32) {
        if self.mode == Mode::Activity {
            self.activity_click(self.activity_at(x), false);
            return;
        }
        if self.mode == Mode::Battery {
            launch::open("ms-settings:powersleep", None);
            self.battery_flash = false;
            self.apply_mode(false);
            return;
        }
        if self.mode == Mode::Notification {
            // The × dismisses it without opening the sender.
            let s = self.scale;
            let (px, py) = (x - self.plate.0, y - self.plate.1);
            let cb = CLOSE_SIZE * s;
            let cx = self.plate.2 - 14.0 * s - cb;
            let slack = 6.0 * s;
            if px >= cx - slack && px <= cx + cb + slack && py >= 10.0 * s - slack && py <= 10.0 * s + cb + slack {
                if let Some(t) = self.toasts.pop_front() {
                    if t.reveal.is_none() {
                        if let Some(n) = &self.notifications {
                            n.dismiss(t.id);
                        }
                    }
                    log::info!("island: notification dismissed with its close button");
                }
                self.next_toast();
                return;
            }
            // Open the sender and clear the notification.
            if let Some(t) = self.toasts.pop_front() {
                if let Some(path) = &t.reveal {
                    launch::show_in_folder(path);
                } else {
                    if offers_pairing(&t) {
                        log::info!("island: pairing from a notification of {}", t.app_id);
                        self.pair_request = Some(format!("{}\n{}", t.title, t.body));
                        self.dismiss_notification(t.id);
                    } else {
                        self.open_notification(&t);
                    }
                }
            }
            self.next_toast();
            return;
        }
        let px = x - self.plate.0;
        let hit = self.button_at(x, y);
        // A double-click outside the buttons does the same as the pin.
        if hit.is_none() && self.media.is_some() && self.pinned_by_click(x, y) {
            return;
        }
        if self.mode != Mode::Expanded {
            if self.media.is_some() {
                self.want_expanded = true;
                self.apply_mode(false);
            }
            return;
        }
        let Some((x0, _, x1, _, button)) = hit else { return };
        let send = |c| {
            if let Some(m) = &self.media_service {
                m.send(c);
            }
        };
        match button {
            Button::Previous => send(Command::Previous),
            Button::PlayPause => send(Command::PlayPause),
            Button::Next => send(Command::Next),
            Button::Source => self.activate_source(),
            Button::Pin => self.set_pinned(!self.pinned),
            Button::Lyrics => self.toggle_lyrics(),
            Button::Seek => {
                if let Some(m) = self.media.as_mut().filter(|m| m.duration_ms > 0) {
                    let at = ((px - self.bar.0) / self.bar.2.max(1.0)).clamp(0.0, 1.0);
                    let ms = (at as f64 * m.duration_ms as f64) as u64;
                    // Show it at once; the player confirms through the timeline.
                    m.position_ms = ms;
                    m.read_at = Some(Instant::now());
                    if let Some(service) = &self.media_service {
                        service.send(Command::Seek(ms));
                    }
                    self.update_progress();
                }
            }
            Button::VolumeTrack => {
                let track = (x1 - x0 - 12.0 * self.scale).max(1.0);
                let level = ((px - x0 - 6.0 * self.scale) / track).clamp(0.0, 1.0);
                if let Some(v) = &self.volume {
                    v.set_level(level);
                }
            }
        }
    }

    /// Pins the card, or unpins it, when this click makes a double-click.
    fn pinned_by_click(&mut self, x: f32, y: f32) -> bool {
        let limit = unsafe { GetDoubleClickTime() } as u128;
        let near = |(t, cx, cy): (Instant, f32, f32)| {
            t.elapsed().as_millis() <= limit && (cx - x).abs() < 8.0 * self.scale && (cy - y).abs() < 8.0 * self.scale
        };
        if self.last_click.take().is_some_and(near) {
            self.set_pinned(!self.pinned);
            return true;
        }
        self.last_click = Some((Instant::now(), x, y));
        false
    }

    /// Brings the playing app to the front, restoring it if minimized.
    fn activate_source(&self) {
        let Some(media) = &self.media else { return };
        let id = media.app_id.to_lowercase();
        let stem = id.strip_suffix(".exe").unwrap_or(&id).to_string();
        let found = windows_list::enumerate().into_iter().find(|w| {
            let exe = std::path::Path::new(&w.exe_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            !exe.is_empty() && exe != "applicationframehost" && (exe == stem || id.contains(&exe))
        });
        match found {
            Some(w) => {
                windows_list::activate(w.handle());
                windows_list::force_foreground(w.handle());
            }
            // Store apps (and anything else Windows knows by app id): asking
            // the shell to open the app activates and restores its window.
            None => {
                launch::open(&format!("shell:AppsFolder\\{}", media.app_id), None);
            }
        }
    }

    fn on_wheel(&mut self, delta: i16) {
        if self.scroll_lyrics(delta) {
            return;
        }
        let Some(v) = &self.volume else { return };
        let notches = delta as f32 / 120.0;
        v.set_level(v.level() + notches * self.cfg.volume_step);
    }

    fn on_volume(&mut self, level: f32, muted: bool) {
        // Louder at 100% changes nothing, but the key still gets an answer.
        let same = (level - self.level).abs() < 0.001 && muted == self.muted;
        if same && !volume_key_held() {
            return;
        }
        self.level = level;
        self.muted = muted;
        self.brightness = None;
        self.render_volume();
        if !self.cfg.show_volume || self.mode == Mode::Expanded {
            // The open card shows the level in its own row.
            return;
        }
        self.flash_level();
    }

    fn on_brightness(&mut self, percent: u32) {
        if !self.shows_levels() {
            return;
        }
        if !shell_win::power::display_steady() {
            // Windows dims an idle screen by itself, and undoes it.
            log::debug!("island: brightness {percent}% while the screen dims");
            return;
        }
        self.brightness = Some(percent.min(100));
        self.render_volume();
        self.flash_level();
    }

    /// Another output is the default: its volume is the one to show.
    fn on_device(&mut self) {
        self.volume = None;
        self.start_services();
        self.render_volume();
    }

    /// Opens the level pill for a moment.
    fn flash_level(&mut self) {
        self.volume_flash = true;
        if self.hidden_for_fullscreen {
            // The full-screen window may have come in front since.
            self.raise();
        }
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_VOLUME, VOLUME_SHOW_MS, None);
        }
        self.apply_mode(false);
    }

    fn on_notification(&mut self, event: Event) {
        match event {
            Event::Access(Access::Allowed) => log::info!("island: notification access granted"),
            Event::Access(other) => {
                log::info!("island: notifications off ({other:?})");
                self.notifications = None;
            }
            Event::Arrived(_) if self.quiet => {
                // Do Not Disturb: Windows keeps it in the notification center.
                log::debug!("island: notification held (do not disturb)");
            }
            Event::Arrived(toast) => {
                // An app new to Windows' settings showed its banner too:
                // turn it off for the next ones.
                // Windows may take that notification back from the action
                // center when its banner setting changes; the island still
                // shows it.
                if self.replaces_banners() && shell_win::banners::silence(Some(&toast.app_id)) > 0 {
                    self.keep_shown.push(toast.id);
                    if self.keep_shown.len() > 16 {
                        self.keep_shown.remove(0);
                    }
                }
                self.toasts.push_back(toast);
                if self.toasts.len() == 1 {
                    self.next_toast();
                } else if let Err(e) = self.render_toast() {
                    log::warn!("island notification: {e}");
                }
            }
            Event::Counts(counts) => self.counts = counts,
            Event::All(list) => self.listing = Some(list),
            Event::Removed(ids) => {
                let showing = self.toasts.front().map(|t| t.id);
                let (kept, gone): (Vec<u32>, Vec<u32>) = ids.into_iter().partition(|id| self.keep_shown.contains(id));
                if !kept.is_empty() {
                    self.keep_shown.retain(|id| !kept.contains(id));
                    log::info!("island: kept a notification Windows took back when its banner was turned off");
                }
                self.toasts.retain(|t| !gone.contains(&t.id));
                if showing != self.toasts.front().map(|t| t.id) {
                    self.next_toast();
                } else if let Err(e) = self.render_toast() {
                    log::warn!("island notification: {e}");
                }
            }
        }
    }

    /// Asks for every notification in the action center; the answer comes
    /// back through [`Island::take_listing`]. False without access.
    pub fn request_list(&self) -> bool {
        self.notifications.as_ref().map(|n| n.list()).is_some()
    }

    /// The notifications asked for, once they have arrived.
    pub fn take_listing(&mut self) -> Option<Vec<Toast>> {
        self.listing.take()
    }

    /// Goes where a notification leads and removes it from the action center.
    pub fn open_notification(&self, toast: &Toast) {
        if let Some(n) = &self.notifications {
            n.open(toast);
        }
    }

    /// Removes one notification from the action center.
    pub fn dismiss_notification(&self, id: u32) {
        if let Some(n) = &self.notifications {
            n.dismiss(id);
        }
    }

    /// Removes every notification from the action center.
    pub fn clear_notifications(&self) {
        if let Some(n) = &self.notifications {
            n.clear_all();
        }
    }

    /// Notifications in the action center per app (empty without access).
    pub fn notification_counts(&self) -> &[lunar_core::badges::AppCount] {
        if self.notifications.is_some() {
            &self.counts
        } else {
            &[]
        }
    }

    /// Holds notifications from other apps (Do Not Disturb, presentation
    /// or a game); Lunar's own notices, which the user asked for, still show.
    pub fn set_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
    }

    /// Removes notices from Lunar itself that are out of date.
    pub fn retract_local(&mut self, ids: Vec<u32>) {
        self.on_notification(Event::Removed(ids));
    }

    /// Queues a notice from Lunar itself (for example a finished conversion).
    pub fn notify_local(&mut self, toast: Toast) {
        // Asked for by the user (a finished conversion, a timer): shown even
        // while notifications from other apps are held.
        let quiet = std::mem::replace(&mut self.quiet, false);
        self.on_notification(Event::Arrived(toast));
        self.quiet = quiet;
    }

    /// A notification as another app would send it, for the settings check.
    pub fn notify_app(&mut self, toast: Toast) {
        self.on_notification(Event::Arrived(toast));
    }

    /// Shows the first queued notification, or returns to the usual mode.
    fn next_toast(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_NOTIFY);
        }
        if !self.toasts.is_empty() {
            if let Err(e) = self.render_toast() {
                log::warn!("island notification: {e}");
            }
            let ms = (self.cfg.notification_seconds * 1000.0) as u32;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_NOTIFY, ms, None);
            }
        }
        self.apply_mode(true);
    }

    fn render_toast(&mut self) -> Result<()> {
        let Some(t) = self.toasts.front().cloned() else { return Ok(()) };
        let s = self.scale;
        let w = self.cfg.expanded_width * s;
        let h = NOTIFY_H * s;
        let m = 14.0 * s;
        let icon = 40.0 * s;
        let n = &self.notify_layer;
        // The listener's logo is missing for many desktop apps: fall back to
        // the icon the shell shows for the sender's app id. Lunar's own
        // notices (no app id) show Lunar's icon.
        let fallback = || {
            if t.app_id.is_empty() {
                std::env::current_exe().ok().and_then(|p| shell_win::icons::for_path(&p.to_string_lossy()))
            } else {
                shell_win::icons::for_shell_item(&format!("shell:AppsFolder\\{}", t.app_id), 64)
            }
            .map(|p| (p.width, p.height, p.bgra))
        };
        let pixels = t.icon.as_ref().map(|a| (a.size, a.size, a.bgra.clone())).or_else(fallback);
        let symbol = pixels.is_none() && offers_pairing(&t);
        match pixels {
            Some((pw, ph, bgra)) => {
                let brush = self.comp.graphics.image_brush(pw, ph, &bgra, icon as u32)?;
                n.icon.visual.SetBrush(&brush)?;
            }
            None => n.icon.visual.SetBrush(&self.comp.compositor.CreateColorBrushWithColor(crate::theme::ink(50))?)?,
        }
        n.icon.set_rect(m, (h - icon) / 2.0, icon, icon, 10.0 * s)?;
        n.symbol.SetIsVisible(symbol)?;
        if symbol {
            let (gw, gh) = self.text(&n.symbol, "\u{E702}", Style(ICON_FONT, 18.0, Weight::Regular, 235), icon)?;
            n.symbol.SetOffset(Vector3 { x: (m + (icon - gw) / 2.0).round(), y: ((h - gh) / 2.0).round(), z: 0.0 })?;
        }
        let x = m + icon + 12.0 * s;
        // The × sits in the top right corner, clear of the text.
        let cb = CLOSE_SIZE * s;
        let (cx, cy) = (w - m - cb, 10.0 * s);
        n.close_back.visual.SetBrush(&ui_kit::ink::brush(&self.comp.compositor, 28)?)?;
        n.close_back.set_rect(cx, cy, cb, cb, cb / 2.0)?;
        let (gw, gh) = self.text(&n.close, "\u{E711}", Style(ICON_FONT, 9.0, Weight::Regular, 220), cb)?;
        n.close.SetOffset(Vector3 { x: (cx + (cb - gw) / 2.0).round(), y: (cy + (cb - gh) / 2.0).round(), z: 0.0 })?;
        // How many more wait behind it, before the ×.
        let waiting = self.toasts.len() - 1;
        n.more.SetIsVisible(waiting > 0)?;
        let mut more_w = 0.0;
        if waiting > 0 {
            let label = format!("+{}", waiting.min(99));
            let (mw, mh) = self.text(&n.more, &label, Style(TEXT_FONT, CAPTION, Weight::SemiBold, SOFT), 40.0 * s)?;
            n.more.SetOffset(Vector3 { x: (cx - 8.0 * s - mw).round(), y: (cy + (cb - mh) / 2.0).round(), z: 0.0 })?;
            more_w = 8.0 * s + mw;
        }
        // "Pair" under the ×; a click anywhere on the notification does it.
        let mut side = cb + more_w;
        let pairs = offers_pairing(&t);
        n.action_back.visual.SetIsVisible(pairs)?;
        n.action.SetIsVisible(pairs)?;
        if pairs {
            let label = words(self.lang, "Pair", "Emparelhar");
            let (lw, lh) =
                self.text(&n.action, label, Style(TEXT_FONT, CAPTION, Weight::SemiBold, STRONG), 110.0 * s)?;
            let (bw, bh) = (lw + 20.0 * s, 24.0 * s);
            let (bx, by) = (w - m - bw, h - bh - 9.0 * s);
            let fill = self.comp.compositor.CreateColorBrushWithColor(crate::theme::accent(235))?;
            n.action_back.visual.SetBrush(&fill)?;
            n.action_back.set_rect(bx, by, bw, bh, bh / 2.0)?;
            n.action.SetOffset(Vector3 { x: (bx + 10.0 * s).round(), y: (by + (bh - lh) / 2.0).round(), z: 0.0 })?;
            side = side.max(bw);
        }
        let max = w - x - m - side - 8.0 * s;
        let (_, ah) = self.text(&n.app, &t.app_name, Style(TEXT_FONT, CAPTION, Weight::Regular, FAINT), max)?;
        let (_, th) = self.text(&n.title, &t.title, Style(TEXT_FONT, BODY, Weight::SemiBold, STRONG), max)?;
        let body = t.body.replace('\n', "  ·  ");
        let (_, bh) = self.text(&n.body, &body, Style(TEXT_FONT, BODY, Weight::Regular, SOFT), max)?;
        n.body.SetIsVisible(!body.is_empty())?;
        let total = ah + th + if body.is_empty() { 0.0 } else { bh };
        let top = ((h - total) / 2.0).round();
        n.app.SetOffset(Vector3 { x, y: top, z: 0.0 })?;
        n.title.SetOffset(Vector3 { x, y: top + ah, z: 0.0 })?;
        n.body.SetOffset(Vector3 { x, y: top + ah + th, z: 0.0 })?;
        Ok(())
    }

    /// What is playing, for the Music widget.
    /// Width in pixels of the pill while it shows what is playing (also
    /// while its card is open, so the bar does not move with it).
    pub fn media_width(&self) -> Option<f32> {
        match self.mode {
            // The clock keeps the center.
            _ if self.wraps() => None,
            Mode::Compact | Mode::Expanded => Some(self.compact_w),
            Mode::Activity => Some(self.activity_w),
            _ => None,
        }
    }

    // ---------------------------------------------------------- activities

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// What goes on besides music: the stopwatch, a reminder coming up and
    /// the files on the shelf, each with an icon, a short text and its alpha.
    fn activities(&self) -> Vec<(Activity, char, String, u8)> {
        let lang = self.lang;
        let mut parts = Vec::new();
        if self.stopwatch.is_on() {
            let running = self.stopwatch.running();
            let text = lunar_core::stopwatch::format(self.stopwatch.elapsed_ms(self.now_ms()));
            let glyph = if running { '\u{E916}' } else { '\u{E769}' };
            parts.push((Activity::Stopwatch, glyph, text, if running { 245 } else { 170 }));
        }
        if let Some(r) = &self.reminder {
            parts.push((Activity::Reminder, '\u{EA8F}', r.clone(), 240));
        }
        if self.shelf_count > 0 {
            let text = match (lang, self.shelf_count) {
                (Lang::PtBr, 1) => "1 arquivo".to_string(),
                (Lang::PtBr, n) => format!("{n} arquivos"),
                (_, 1) => "1 file".to_string(),
                (_, n) => format!("{n} files"),
            };
            parts.push((Activity::Shelf, '\u{E8B7}', text, 240));
        }
        parts
    }

    /// Lays out the activity pill.
    fn render_activity(&mut self) -> Result<()> {
        let s = self.scale;
        let h = self.compact_height() * s;
        let parts = self.activities();
        let pad = 14.0 * s;
        let gap = 16.0 * s;
        let mut x = pad;
        self.activity_hits.clear();
        for (k, (icon, text)) in self.activity_layer.parts.iter().enumerate() {
            let Some((what, glyph, label, alpha)) = parts.get(k) else {
                icon.SetOpacity(0.0)?;
                text.SetOpacity(0.0)?;
                continue;
            };
            let (gw, gh) =
                self.text(icon, &glyph.to_string(), Style(ICON_FONT, 11.5, Weight::Regular, *alpha), 40.0 * s)?;
            let (tw, th) = self.text(text, label, Style(TEXT_FONT, BODY, Weight::SemiBold, *alpha), 220.0 * s)?;
            icon.SetOffset(Vector3 { x: x.round(), y: ((h - gh) / 2.0).round(), z: 0.0 })?;
            text.SetOffset(Vector3 { x: (x + gw + 6.0 * s).round(), y: ((h - th) / 2.0).round(), z: 0.0 })?;
            icon.SetOpacity(1.0)?;
            text.SetOpacity(1.0)?;
            let end = x + gw + 6.0 * s + tw;
            self.activity_hits.push((x - gap / 2.0, end + gap / 2.0, *what));
            x = end + gap;
        }
        self.activity_w = (x - gap + pad).max(h);
        Ok(())
    }

    /// Redraws the pill after a change, and resizes it when it grows.
    fn activity_changed(&mut self) {
        unsafe {
            if self.stopwatch.running() {
                SetTimer(Some(self.hwnd), TIMER_STOPWATCH, 1000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_STOPWATCH);
            }
        }
        if self.mode == Mode::Activity {
            let before = self.activity_w;
            if let Err(e) = self.render_activity() {
                log::warn!("island activity: {e}");
            }
            if (self.activity_w - before).abs() > 0.5 {
                self.apply_mode(true);
            }
        } else {
            self.apply_mode(false);
        }
    }

    /// Starts the stopwatch from zero (or resumes it).
    pub fn start_stopwatch(&mut self) {
        let now = self.now_ms();
        self.stopwatch.start(now);
        log::info!("island: stopwatch started");
        self.activity_changed();
    }

    /// Puts the island back above the top bar, which can come to the
    /// front when it is placed again.
    pub fn raise(&self) {
        if self.mode != Mode::Hidden {
            unsafe {
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }

    pub fn stopwatch_on(&self) -> bool {
        self.stopwatch.is_on()
    }

    /// Stops the stopwatch and puts it away.
    pub fn reset_stopwatch(&mut self) {
        self.stopwatch.reset();
        self.activity_changed();
    }

    /// How many files wait on the shelf.
    pub fn set_shelf_count(&mut self, n: usize) {
        if n != self.shelf_count {
            self.shelf_count = n;
            self.activity_changed();
        }
    }

    /// The reminder coming up, shown while nothing plays.
    pub fn set_reminder(&mut self, reminder: Option<String>) {
        if reminder != self.reminder {
            self.reminder = reminder;
            self.activity_changed();
        }
    }

    /// A click on a notification about a Bluetooth device asked to pair it:
    /// the notification's text, which names the device.
    pub fn take_pair_request(&mut self) -> Option<String> {
        self.pair_request.take()
    }

    /// The pill's shelf part was clicked: the host opens the shelf.
    pub fn take_shelf_request(&mut self) -> bool {
        std::mem::take(&mut self.shelf_requested)
    }

    pub fn take_widgets_request(&mut self) -> bool {
        std::mem::take(&mut self.widgets_requested)
    }

    /// Screen point under the middle of the island, where the shelf opens.
    pub fn shelf_anchor(&self) -> (i32, i32) {
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        if self.wraps() && self.mode == Mode::Hidden {
            return ((r.left + r.right) / 2, r.top + (self.bar_height * self.scale) as i32);
        }
        let (x, y, w, h) = self.plate;
        (r.left + (x + w / 2.0) as i32, r.top + (y + h) as i32)
    }

    fn activity_at(&self, x: f32) -> Option<Activity> {
        let px = x - self.plate.0;
        self.activity_hits.iter().find(|(a, b, _)| px >= *a && px <= *b).map(|h| h.2)
    }

    fn activity_click(&mut self, what: Option<Activity>, right: bool) {
        let Some(what) = what else { return };
        match (what, right) {
            (Activity::Stopwatch, false) => {
                let now = self.now_ms();
                self.stopwatch.toggle(now);
                self.activity_changed();
            }
            (Activity::Stopwatch, true) => self.stopwatch_menu(),
            (Activity::Reminder, _) => self.widgets_requested = true,
            (Activity::Shelf, _) => self.shelf_requested = true,
        }
    }

    fn stopwatch_menu(&mut self) {
        use crate::menu::{Entry, Side};
        let lang = self.lang;
        let pause =
            if self.stopwatch.running() { words(lang, "Pause", "Pausar") } else { words(lang, "Resume", "Continuar") };
        let entries = vec![
            Entry::item(1, '\u{E769}', pause),
            Entry::item(2, '\u{E72C}', words(lang, "Restart from zero", "Recomeçar do zero")),
            Entry::Line,
            Entry::danger(3, '\u{E71A}', words(lang, "Stop and hide", "Parar e esconder")),
        ];
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        // Under the bar, beside the pointer (as the bar's own menus open).
        let work = shell_win::monitors::chosen().work;
        let at = POINT { x: pt.x + 150, y: work.top };
        let now = self.now_ms();
        match crate::menu::show(&self.comp, entries, at, Side::Left, work) {
            Some(1) => self.stopwatch.toggle(now),
            Some(2) => {
                self.stopwatch.reset();
                self.stopwatch.start(now);
            }
            Some(3) => self.stopwatch.reset(),
            _ => return,
        }
        self.activity_changed();
    }

    // --------------------------------------------------- around the clock

    /// The island goes around the clock: the clock is in the middle of the
    /// bar and no full-screen app hides it.
    fn wraps(&self) -> bool {
        self.cfg.enabled
            && self.cfg.around_clock
            && self.bar_height > 0.0
            && self.clock.is_some()
            && !self.hidden_for_fullscreen
    }

    /// Where the bar has the clock; `None` when it is not in the middle.
    pub fn set_clock(&mut self, clock: Option<Spot>) {
        if clock == self.clock {
            return;
        }
        let before = self.wraps();
        self.clock = clock;
        if before == self.wraps() {
            self.sync_pill();
        } else {
            log::info!("island: {} the clock", if self.wraps() { "around" } else { "beside" });
            self.layout_window();
        }
    }

    /// The pill for the bar to show under its clock, and where it is.
    pub fn pill(&self) -> (&ContainerVisual, Option<(f32, f32)>) {
        (self.pill.visual(), self.pill.span())
    }

    /// The mouse over the wings, reported by the bar.
    pub fn on_wing(&mut self, event: WingEvent) {
        if !self.wraps() {
            return;
        }
        match event {
            WingEvent::Wheel(delta) => self.on_wheel(delta),
            WingEvent::Hover => {
                self.start_polling();
                if self.around == Around::Media && !self.want_expanded {
                    unsafe {
                        SetTimer(Some(self.hwnd), TIMER_EXPAND, EXPAND_DELAY_MS, None);
                    }
                }
            }
            WingEvent::Click(x, right) => match self.around {
                Around::Activity => {
                    let what = self.pill.part_at(x).and_then(|i| self.activities().get(i).map(|a| a.0));
                    self.activity_click(what, right);
                }
                Around::Battery if !right => {
                    launch::open("ms-settings:powersleep", None);
                    self.battery_flash = false;
                    self.apply_mode(false);
                }
                Around::Media | Around::Level if !right && self.media.is_some() => {
                    if self.pinned_by_click(x, 0.0) {
                        return;
                    }
                    self.want_expanded = true;
                    self.start_polling();
                    self.apply_mode(false);
                }
                _ => {}
            },
        }
    }

    fn what_goes_around(&self) -> Around {
        if !self.wraps() {
            Around::Nothing
        } else if self.battery_flash && self.power_mode.is_none() && self.battery.is_some() {
            Around::Battery
        } else if self.volume_flash {
            Around::Level
        } else if self.media.is_some() && self.cfg.media_place.in_bar() {
            Around::Media
        } else if self.has_activity() {
            Around::Activity
        } else {
            Around::Nothing
        }
    }

    /// Draws the pill around the clock as things are now.
    fn sync_pill(&mut self) {
        self.around = self.what_goes_around();
        if let Err(e) = self.try_sync_pill() {
            log::warn!("island around the clock: {e}");
        }
        let moving = self.media.as_ref().is_some_and(|m| m.playing && m.duration_ms > 0);
        let run = self.around == Around::Media && moving;
        if run != self.ring_running {
            self.ring_running = run;
            unsafe {
                if run {
                    SetTimer(Some(self.hwnd), TIMER_RING, RING_MS, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), TIMER_RING);
                }
            }
        }
    }

    fn try_sync_pill(&mut self) -> Result<()> {
        let Some(spot) = self.clock else {
            let nowhere = Spot { x: 0.0, width: 0.0, room: 0.0 };
            return self.pill.show(nowhere, 0.0, 0.0, self.scale, &Content::Empty);
        };
        let parts: Vec<Part>;
        let content = match (self.around, &self.media) {
            (Around::Media, Some(m)) => Content::Media {
                title: &m.title,
                artist: &m.artist,
                art: match &self.art_brush {
                    Some(brush) => Some(brush.cast()?),
                    None => None,
                },
                playing: m.playing,
                named: self.names_open || self.cfg.names_always,
                played: clock_pill::played(m.position_now(), m.duration_ms),
            },
            (Around::Level, _) => {
                let volume = if self.muted { 0 } else { (self.level * 100.0).round() as u32 };
                let glyph = if self.brightness.is_some() { GLYPH_BRIGHTNESS } else { self.volume_glyph() };
                Content::Level { glyph, percent: self.brightness.unwrap_or(volume) }
            }
            (Around::Battery, _) => self.battery.map_or(Content::Empty, Content::Battery),
            (Around::Activity, _) => {
                parts =
                    self.activities().into_iter().map(|(_, glyph, text, alpha)| Part { glyph, text, alpha }).collect();
                Content::Parts(&parts)
            }
            _ => Content::Empty,
        };
        // Whole pixels, so the ring's thin line stays sharp.
        let y = (3.0 * self.scale).round();
        let h = clock_pill::height((self.bar_height * self.scale).round(), y);
        self.pill.show(spot, y, h, self.scale, &content)
    }

    /// Plays the self-test's music, or ends it: the CI machines have no
    /// player.
    pub fn smoke_media(&mut self, media: Option<MediaInfo>) {
        self.on_media(media);
    }

    /// Shows `percent` as if the volume had just changed (no sound device).
    pub fn smoke_volume(&mut self, percent: u32) {
        self.on_volume(percent as f32 / 100.0, false);
    }

    /// Opens or closes the media card as the mouse over the island does.
    pub fn smoke_card(&mut self, open: bool) {
        self.want_expanded = open;
        self.apply_mode(false);
    }

    /// Another song: its name shows for a moment beside the clock.
    fn show_names(&mut self) {
        self.names_open = true;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_NAMES, NAMES_SHOW_MS, None);
        }
    }

    /// Moves the ring to where the song is now.
    fn on_ring_tick(&self) {
        let Some(m) = self.media.as_ref().filter(|_| self.around == Around::Media) else { return };
        if let Err(e) = self.pill.set_played(clock_pill::played(m.position_now(), m.duration_ms), false) {
            log::debug!("island ring: {e}");
        }
    }

    pub fn media(&self) -> Option<&MediaInfo> {
        self.media.as_ref()
    }

    /// Counts media updates, so the widgets know when to read again.
    pub fn media_revision(&self) -> u64 {
        self.media_revision
    }

    /// A control pressed in the Music widget.
    pub fn media_command(&mut self, command: Command) {
        if let Some(service) = &self.media_service {
            service.send(command);
        }
    }

    /// Brings the playing app to the front (the Music widget's source).
    pub fn show_media_source(&self) {
        self.activate_source();
    }

    fn on_media(&mut self, media: Option<MediaInfo>) {
        self.media_revision += 1;
        let had = self.media.is_some();
        // Only the timeline moved: no need to redraw the whole card.
        let strip = |m: &MediaInfo| MediaInfo { position_ms: 0, read_at: None, ..m.clone() };
        if let (Some(old), Some(new)) = (self.media.as_ref(), media.as_ref()) {
            if strip(old) == strip(new) {
                self.media = media;
                self.update_progress();
                self.on_ring_tick();
                return;
            }
        }
        let song = |m: &MediaInfo| (m.title.clone(), m.artist.clone());
        if media.is_some() && media.as_ref().map(song) != self.media.as_ref().map(song) {
            self.show_names();
        }
        self.media = media;
        if self.media.is_none() {
            self.want_expanded = false;
            self.pinned = false;
        }
        if self.mode == Mode::Expanded {
            self.ensure_lyrics();
        }
        self.render_media();
        // The compact width depends on the title: re-apply even in the same mode.
        self.apply_mode(had != self.media.is_some() || matches!(self.mode, Mode::Compact | Mode::Expanded));
    }

    // ------------------------------------------------------------ plumbing

    /// Hides the island while a full-screen app is in front.
    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden != self.hidden_for_fullscreen {
            self.hidden_for_fullscreen = hidden;
            // Forced: over a full-screen app the plate has another place.
            self.apply_mode(self.clock.is_some());
        }
    }

    pub fn apply_config(&mut self, cfg: IslandConfig, bar_height: f32) {
        let restart_volume = cfg.show_volume != self.cfg.show_volume;
        if cfg.lyrics != self.cfg.lyrics {
            self.show_lyrics = cfg.lyrics;
        }
        self.cfg = cfg;
        self.bar_height = bar_height;
        match Self::make_glass(&self.comp.compositor, &self.cfg) {
            Ok(glass) => {
                if let Ok(children) = self.win.root.Children() {
                    let _ = children.Remove(&self.glass.visual);
                    let _ = children.InsertAtBottom(&glass.visual);
                }
                for layer in [
                    &self.compact.root,
                    &self.expanded.root,
                    &self.volume_layer.root,
                    &self.battery_layer.root,
                    &self.notify_layer.root,
                    &self.activity_layer.root,
                ] {
                    let _ = self.glass.visual.Children().and_then(|c| c.Remove(layer));
                    let _ = glass.visual.Children().and_then(|c| c.InsertAtTop(layer));
                }
                self.glass = glass;
            }
            Err(e) => log::error!("island glass: {e}"),
        }
        // A new one, in the colors of now; the bar takes it in its turn.
        let c = &self.comp.compositor;
        match Self::pill_glass(c, &self.cfg).and_then(|glass| ClockPill::new(&self.comp, glass)) {
            Ok(pill) => self.pill = pill,
            Err(e) => log::error!("island around the clock: {e}"),
        }
        if restart_volume {
            self.volume = None;
        }
        self.start_services();
        self.layout_window();
    }

    pub fn on_display_change(&mut self) {
        self.art_key = 0;
        self.layout_window();
    }

    pub fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_ISLAND_MEDIA => {
                // SAFETY: posted by the media thread with a leaked box.
                let media = *unsafe { Box::from_raw(lparam.0 as *mut Option<MediaInfo>) };
                self.on_media(media);
            }
            WM_ISLAND_NOTIFY => {
                // SAFETY: posted by the notification thread with a leaked box.
                let event = *unsafe { Box::from_raw(lparam.0 as *mut Event) };
                self.on_notification(event);
            }
            WM_RBUTTONUP if self.mode == Mode::Activity => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
                self.activity_click(self.activity_at(x), true);
            }
            WM_RBUTTONUP if self.mode == Mode::Notification => {
                // Right click: dismiss without opening.
                if let Some(t) = self.toasts.pop_front() {
                    if let Some(n) = self.notifications.as_ref().filter(|_| t.reveal.is_none()) {
                        n.dismiss(t.id);
                    }
                }
                self.next_toast();
            }
            WM_ISLAND_LYRICS => {
                // SAFETY: posted by the lyrics thread with a leaked box.
                let found = *unsafe { Box::from_raw(lparam.0 as *mut shell_win::lyrics::Found) };
                self.on_lyrics(found);
            }
            WM_ISLAND_BRIGHTNESS => self.on_brightness(wparam.0 as u32),
            WM_ISLAND_DEVICE => self.on_device(),
            WM_ISLAND_VOLUME => self.on_volume(wparam.0 as f32 / 1000.0, lparam.0 != 0),
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                self.on_mouse_move(x, y);
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                self.on_click(x, y);
            }
            WM_MOUSEWHEEL => self.on_wheel(((wparam.0 >> 16) & 0xFFFF) as u16 as i16),
            WM_TIMER => match wparam.0 {
                TIMER_POLL => self.poll(),
                TIMER_PROGRESS => self.update_progress(),
                TIMER_STOPWATCH => {
                    if self.mode == Mode::Activity {
                        if let Err(e) = self.render_activity() {
                            log::warn!("island activity: {e}");
                        }
                    } else if self.around == Around::Activity {
                        self.sync_pill();
                    }
                }
                TIMER_RING => self.on_ring_tick(),
                TIMER_NAMES => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_NAMES);
                    }
                    self.names_open = false;
                    self.sync_pill();
                }
                TIMER_EXPAND => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_EXPAND);
                    }
                    let over = if self.wraps() { self.cursor_on_wing() } else { self.cursor_inside() };
                    if over && self.media.is_some() {
                        self.want_expanded = true;
                        self.apply_mode(false);
                    }
                }
                TIMER_SETTLE => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_SETTLE);
                    }
                    self.settle_region();
                }
                TIMER_NOTIFY => {
                    if self.cursor_inside() {
                        // Keep it while the user reads it.
                        return Some(LRESULT(0));
                    }
                    self.toasts.pop_front();
                    self.next_toast();
                }
                TIMER_SWEEP => self.on_sweep_tick(),
                TIMER_BATTERY => self.on_battery_timeout(),
                TIMER_VOLUME => {
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), TIMER_VOLUME);
                    }
                    self.volume_flash = false;
                    self.apply_mode(false);
                }
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn shutdown(&mut self) {
        unsafe {
            for t in [
                TIMER_POLL,
                TIMER_EXPAND,
                TIMER_SETTLE,
                TIMER_VOLUME,
                TIMER_BATTERY,
                TIMER_SWEEP,
                TIMER_NOTIFY,
                TIMER_PROGRESS,
                TIMER_STOPWATCH,
                TIMER_RING,
                TIMER_NAMES,
            ] {
                let _ = KillTimer(Some(self.hwnd), t);
            }
        }
        self.media_service = None;
        self.notifications = None;
        self.volume = None;
        self.device = None;
        shell_win::brightness::stop_watching();
        shell_win::flyout::restore();
        if !crate::smoke::running() {
            shell_win::banners::restore();
        }
    }
}
