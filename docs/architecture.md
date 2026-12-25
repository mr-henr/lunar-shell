# Architecture

Lunar is a set of small native processes that replace the visible parts of the
Windows shell while Explorer keeps running underneath as the system host.

## Shell mode: headless Explorer

Fully replacing `explorer.exe` (the `Winlogon\Shell` registry value) breaks
Store/UWP apps, toast notifications and the Wi-Fi and volume tray icons on Home
and Pro editions. Lunar therefore runs in **headless Explorer** mode by default:

1. The native taskbar windows (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`) are
   switched to auto-hide and hidden. The original state is saved to
   `%LOCALAPPDATA%\Lunar\taskbar_state` so it can be restored after a crash.
2. The dock registers itself as an AppBar, so maximized windows respect it.
3. A low-level keyboard hook can take over the Windows key (see below).
4. A WinEvent hook (`EVENT_OBJECT_SHOW`, out of context, scoped to the
   Explorer process) hides the taskbar again the moment Explorer shows it, for
   example when the mouse touches the screen edge with auto-hide on.
5. When Explorer restarts it broadcasts `TaskbarCreated`; Lunar re-applies all
   of the above. A 2-second watchdog is the last line of defense.

## Z-order and full-screen apps

The dock is a topmost tool window that never takes focus. Whenever the
foreground window changes (shell hook) and every 2 seconds, it re-asserts its
topmost position. If the foreground window covers the whole monitor and is not
maximized (games, videos, F11 browsers), the dock hides until it leaves.

A full shell-replacement mode is planned for phase 6.

## Themes

`[theme]` is resolved in `lunar_core::theme` (accent choice, lifting very
dark system accents for contrast, alpha scaling; unit tested) and applied
by `lunar-ui`'s `theme` module. The glass strength lives in `ui_kit::glass`:
each plate registers its tint brush there by weak reference, so a new
strength re-tints every live plate in place, without rebuilding visuals,
and dropped plates are pruned. The Windows accent is read from
`UISettings` at startup, on settings reload and on `WM_SETTINGCHANGE`.

**Integrated with Windows.** `shell_win::prefs` reads the app mode (light
or dark), transparency effects, animation effects (`UISettings` and
`SPI_GETCLIENTAREAANIMATION`) and high contrast. `lunar_core::theme::resolve`
turns `[theme]` and those preferences into one `Look` (accent, ink color,
glass color and strength, animations; unit tested). On `WM_SETTINGCHANGE`
the preferences are read again and, only when the look changed, every
surface is redrawn. Text uses `theme::ink`, dark on light glass.

**Looks.** `[theme] look` picks between three ways to draw the same
surfaces. The differences stay in three places, so surfaces do not test for
the look: `ui_kit::glass::Edge` (light on the top edge, light from the
right, or a ring), `ui_kit::rounded::Fill` (a color, a ring of light or a
gradient) and `lunar-ui`'s `theme::{active, row, hover, knob, link}`, which
return the fill for "on", "chosen" and so on. Text over an accent fill is
drawn inside `theme::over_accent`, which turns it dark on moonlight. The moon
and the corona are drawn pixel by pixel by `lunar_core::moon` (unit tested)
from a 160-pixel grey texture. The still wallpapers are JPEGs in the
executable, decoded by WIC at the monitor's size
(`shell_win::picture::cover`); they start no animation timer.

**Motion.** `ui_kit::anim` remembers every implicit animation collection
by weak reference, so turning animations off empties them all in place
(and on refills them) without rebuilding visuals. The dock's own easing
becomes instant, the equalizer bars stop and the wallpaper pauses.

**Smart dock hiding.** With `hide_when_covered`, a WinEvent hook
(`EVENT_OBJECT_DESTROY` to `EVENT_OBJECT_LOCATIONCHANGE`, out of context,
skipping Lunar's own windows) posts at most one pending message to the
dock when any top-level window moves, resizes, appears or closes; the dock
waits 120 ms for the burst to settle and asks `desktop::overlaps` whether a
visible, uncloaked, non-tool window of another app intersects its resting
plate. Nothing polls beyond the existing 2 s watch timer.

## Do Not Disturb and game mode

`shell_win::focus::read` combines `SHQueryUserNotificationState` (presentation
mode, Direct3D exclusive full screen, a busy full-screen app) with Windows
11's `NOC_GLOBAL_SETTING_TOASTS_ENABLED` notification setting, which is 0
while Do Not Disturb is on. The UI reads it on the dock's 2 s watch timer:
one shell call and one registry value. The island drops notifications
from other apps while quiet (Windows keeps them in its notification
center); during a game `set_background_mode` sets `BELOW_NORMAL_PRIORITY_CLASS`
and EcoQoS execution-speed throttling, and restores both afterwards.

## Bluetooth pairing

`shell_win::pairing::Search` runs two `DeviceWatcher`s (classic and Low
Energy, unpaired devices only) on a thread of its own and stops them when it
is dropped, so nothing scans while no list is open. `Pairing` uses
`DeviceInformationCustomPairing`: a device that only needs consent is
accepted, since the person picked it; a code to compare
(`ConfirmPinMatch`) is accepted only after a click, and refused when the menu
closes or after 60 seconds; a code to type on the device is shown. Devices
that need a code typed on the PC (`ProvidePin`) are left to Windows'
settings. Lunar does not register for pairing requests other devices start.

The menus (`apps/lunar-ui/src/pairing.rs`) use `menu::show_live`, which asks
for new rows on the menu's own timer. A pairing whose menu is dismissed goes
on and ends with a notice on the island.

Windows' notification of a device nearby (Swift Pair) reaches the island
through the notification listener. It does not carry the device's address, so
`lunar_core::bluetooth` recognizes the notification (a system toast that
mentions Bluetooth) and matches the names of the devices found against its
text. Only one clear match, stable for 1.5 seconds, is paired without another
click; otherwise the person picks from the list. Paired entries are merged by
address or by name across the two radios, so removing one device never removes
another of the same model.

## Notification banners and the notification center

With `[island] replace_banners`, `shell_win::banners::silence` sets
`ShowBanner = 0` under `HKCU\...\Notifications\Settings\<app>` for every app
that still shows banners, and for each new sender as its first notification
arrives. The previous value of each key it changes goes to `banners.txt`
(`lunar_core::notices`), and `banners::restore` puts them back when the
option is turned off or the UI exits, so Lunar never leaves Windows changed.
Notifications still reach the action center, where the island and the
notification center read them. The smoke run never touches these keys.

The notification center (`apps/lunar-ui/src/notices.rs`) is a glass panel
drawn from a pool of visuals, like the widgets. It asks the island's
listener for the whole list when it opens, groups it with
`lunar_core::notices::group`, and asks again only when the per-app counts
change while it is open. Icons and text images are dropped when it closes.

## Notification clicks

`UserNotificationListener` gives a notification's text, but not where it
leads, and has no call to click it. `shell_win::activation` does what Windows
does on a click:

1. It reads the notification's `launch` and `activationType` from Windows'
   own database (`%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`),
   read-only, with the SQLite that ships in Windows (`winsqlite3.dll`). The
   service also remembers the latest arrivals in memory, for when Windows
   takes one back while the island shows it. A sender's name can differ from
   its app's id (Edge sends as `MSEdge` from a package); then the title must
   match too. The text is never logged.
2. It finds the app's callback (`INotificationActivationCallback`): in the
   package's manifest, under `Software\Classes\AppUserModelId\<app>`, or in
   the Start menu shortcut (`System.AppUserModel.ToastActivatorCLSID`).
3. `lunar_core::notices::route` picks the way:

| The notification | The click |
|---|---|
| `protocol` with an address | opens the address |
| The app has a callback (browsers, most desktop apps) | calls it with `launch` |
| A UWP app without one | starts it with `launch`; whether it opens the exact page is up to the app |
| No callback, or no longer in the database | brings the app's last used window forward, or opens the app |

The last row covers apps that only listen while they run, through an event of
the notification object: only Windows can raise it. The notification is
removed 3 seconds after the click, because browsers read one that is gone as
closed and drop its click.

## Tray icons

`shell_win::tray` creates a window of class `Shell_TrayWnd`, kept topmost
so `FindWindow` (which `Shell_NotifyIcon` and `SHAppBarMessage` use) finds
it before Explorer's. Each `WM_COPYDATA` it receives is passed on to
Explorer's tray with `SendMessageTimeout` and Explorer's answer is
returned, so Explorer keeps its icons and keeps handling AppBars; messages
at or above `WM_USER` are forwarded too. Tray payloads (`dwData` 1) are
also parsed by `lunar_core::tray` (a fixed 32-bit `NOTIFYICONDATA` layout;
unit tested) into a list of icons keyed by window and id or by GUID,
honoring add, modify, delete, hidden state and version. When the host
starts it broadcasts `TaskbarCreated` so running apps add their icons
again; the dock ignores that broadcast instead of treating it as an
Explorer restart. Code that hides or restores Explorer's taskbar looks for
a `Shell_TrayWnd` of another process, never the host. It walks with
`FindWindowEx`: Windows 10 can leave Explorer's tray in a higher window
band, which `EnumWindows` skips. The host cannot go above it there, so apps'
calls go straight to Explorer; the bar reads Explorer's list every 2 seconds
all the same, and clicks still go to the apps.

The top bar draws the visible icons before the clock and turns a click
into the callback messages the app expects: button down and up, then
`NIN_SELECT` or `WM_CONTEXTMENU` for version 4 icons, with
`AllowSetForegroundWindow` so the app can bring its menu to the front.
Icons of windows that no longer exist are dropped every few seconds.

The drawer also holds Lunar's own items (`[topbar] tray_items`), drawn
after the app icons and faded with them while it slides.

Icon glyphs sit at different heights inside their font's line, so the bar
centers each icon by its ink (`TextImage::ink`, from DirectWrite's overhang
metrics) and text by its capitals (`TextImage::baseline`). The sprite's
center point keeps that height, and `TopBar::place` puts it on the bar's
middle line.

## Safe removal of devices

Windows' own "Safely Remove Hardware" icon belongs to Explorer, whose icons
Lunar leaves out, so the `eject` item does the job itself.
`shell_win::eject` reads the device tree and `lunar_core::eject` (unit
tested) decides what to offer: disks that Windows marks with
`DEVPKEY_Device_SafeRemovalRequired`, by the nearest parent that unplugs
(`CM_DEVCAP_REMOVABLE`; on a USB stick the disk has the mark and its USB
side unplugs), and other devices with both. The one holding the system
drive is never offered. Disks give them their names and drive letters.

A pick first checks that no file is open on the device's drives, by locking
each volume for an instant, and only then calls `CM_Request_Device_EjectW`.
The request is never simply repeated: on hardware, Windows refused one
while a file was open and accepted the next a moment later, with the file
still open. A drive Lunar is not allowed to lock gets a single request, and
Windows decides.

Nothing polls: `WM_DEVICECHANGE` starts one read, on a thread of its own,
once the change settles. Results wait in `shell_win::eject` until the top
bar collects them, so a change during an open menu is not lost.

## Settings window

The options shown are data, not code: `lunar_core::settings::SECTIONS`
lists each row's key path (`"dock.autohide"`), its words in English and
Portuguese, its control (toggle, choice, number with range and step), how
to show it (`Show`: pictures, color samples, percent) and the settings it
`needs` to have an effect.
A row can also say what the PC must have (`requires`: a
`lunar_core::host::Requirement` such as `Battery`, `Windows11`, a build, a
list of editions, or `Proven(name)` for a limit only found by trying).
`shell_win::sysinfo::host()` reads the build, `EditionID` and the battery
once; where a requirement is not met the row shows the reason in place of
its explanation and takes no clicks, except to turn off an option that was
on. A refusal found at run time is recorded with `Host::refuse`.
Values are read and written through the TOML form of `Config`, so a change
goes through the same deserializing and sanitizing as a hand-edited file,
and a unit test checks that every row points at a real setting of the
right type and that every choice is accepted. The window (`settings.rs`)
draws the rows on cards, saves each change to `config.toml` and asks the
app to reload, which applies it to every surface. The sidebar and the page
are two `Canvas`es: the page is drawn whole and scrolls by moving one visual
inside a clipped view, and the highlight under the mouse is a separate plate,
so neither draws anything again. The small drawings of options are
rectangles (`settings_art.rs`); the options that change the whole look show
captures from `res/thumbs`. It frees its images when closed.

Tab walks the same hit areas the mouse uses, so a new control gets the
keyboard for free.

`.github/scripts/settings_check.py` works every option with the real mouse in
CI and checks what each one does (see [development.md](development.md)).

## Live wallpaper

The wallpaper window sits behind the desktop icons. `shell_win::desktop::host`
asks Progman to create its WorkerW layer (message `0x052C`), then picks the
parent: on Windows 11 24H2 and later the layer is a child of Progman, so the
window becomes a Progman child placed just below the icons view
(`SHELLDLL_DefView`); on earlier versions it becomes a child of the
top-level WorkerW that follows the window holding the icons.

The video plays in a `Windows.Media.Playback.MediaPlayer` that renders into
a composition surface (`MediaPlayer.GetSurface`), so decoding and scaling
stay on the GPU and the UI thread does no per-frame work. Once a second the
window checks whether a maximized or monitor-sized window of another
process hides its monitor, whether the battery saver is on, and whether its
parent is gone (Explorer restarted, so it re-attaches). It pauses the player
whenever nothing can be seen. On close it asks Windows to repaint the
static wallpaper.

**Animated styles.** `aurora` and `gradient` are built from composition
brushes (radial and linear gradients) whose offsets or rotation run as
key-frame animations inside DWM, so there is no render loop in Lunar. Their
`AnimationController`s are paused whenever the video would be paused
(desktop hidden, battery saver), and the media player is not even created
for them. Colors are derived from the accent with
`lunar_core::theme::rotate_hue`.

**Light wallpapers.** Instead of a custom file format, Lunar makes a light
copy of a heavy video: `lunar_core::wallpaper::plan` (unit tested) decides
whether the source exceeds the monitor or 30 fps and picks the size (just
covering the monitor, aspect kept, even dimensions), frame rate and a
bitrate of about 0.07 bit per pixel. A background thread in background
mode (low CPU and disk priority) encodes it once with
`Windows.Media.Transcoding` (hardware accelerated, no audio track) into
`%LOCALAPPDATA%\Lunar\wallpapers`, named by a hash of the source path,
size and modification time, so an edited source is encoded again. Only the
current copy is kept. The original plays meanwhile, and the player switches
when the copy is ready.

## Screen saver and lock screen

Windows already counts the idle time, opens the screen saver and asks for
the PIN, so Lunar adds nothing that runs meanwhile.
`shell_win::screensaver` writes `lunar-ui.exe` and the options to
`HKCU\Control Panel\Desktop` and records what was there in
`%APPDATA%\Lunar\screensaver.txt`, to put it back when the option is turned
off or Lunar is uninstalled (`--restore-screens`).

Windows then starts `lunar-ui /s` (`apps/lunar-ui/src/screensaver.rs`), a
process that ends with the first key, click or real movement of the mouse.
When the PC is to be locked, Windows runs it on a desktop apart and shows
the PIN after it. `/p <window>` draws in the preview of Windows' dialog and
`/c` opens Lunar's settings; `--at <seconds>` starts later in the scene, for
checks.

A scene is a few pictures in the Visual Layer, decoded once at the size of
the monitor. Where each part is at a moment is pure code with unit tests
(`lunar_core::screensaver`), and a timer moves them: 8 times a second for
the eclipse, 5 for the horizon and 30 for the orbit, always less than a
pixel at a time in the slow ones. Only the clock is drawn again, once a
minute, when everything also moves a little to spare screens that keep still
pictures. The timer stops while Windows has the display off, and on battery
nothing is drawn unless `on_battery` is on.

The lock screen's picture is set with
`Windows.System.UserProfile.LockScreen`, on a short-lived thread
(`apps/lunar-ui/src/screens.rs`). `shell_win::lock_screen` first copies the
picture that was there to `%APPDATA%\Lunar\lockscreen-before.jpg`, unless it
is one that comes with Windows, whose path is enough. No API lets an app draw
on the lock screen, so the clock and the PIN stay Windows'.

`shell_win::curtain` turns Windows' `NoLockScreen` policy on and off through
`reg.exe`, run as administrator, since it lives under `HKLM`. After each lock
it checks that `LockApp.exe` is not in front, and keeps the finding in
`curtain.txt` for that build of Windows.

Lock, in Lunar's menus, opens the screen saver with `SC_SCREENSAVE`. Windows
skips the PIN when a screen saver closes in its first seconds, so
`shell_win::screensaver::lock` locks the PC itself once the screen saver is
gone, or when it does not show.

## While the PC is locked

While the PC is locked Lunar keeps out of the way (`shell_win::session`).
Windows shows the lock screen's picture on the user's own desktop, where
hooks still run and windows can still come to the front, so from
`WTS_SESSION_LOCK` to `WTS_SESSION_UNLOCK` the keyboard and mouse hooks let
everything through, no window is brought to the front, no key is simulated,
the dock, the bar and the island hide and open panels close. The dock's
watch timer asks Windows again, in case the unlock message is missed.

## Multiple monitors

The dock, top bar, island, control center and widgets all live on one
monitor, chosen by `[shell] display` (`shell_win::monitors::chosen`). The
numbering, primary for 0 and then left to right, is pure logic in
`lunar_core::display` and unit tested; a monitor that is gone falls back to
the primary one. Display, DPI and settings changes lay every surface out
again, and the AppBar reservation moves with the dock. Full-screen detection
looks only at the dock's monitor, so a video on another screen leaves the
dock alone. The native taskbar is hidden on every monitor.

With `[dock] this_display_only`, the dock lists only windows whose monitor
(`MonitorFromWindow`, which uses the restored position of a minimized
window) is its own. A `EVENT_SYSTEM_MOVESIZEEND` WinEvent hook, installed
only while the option is on, refreshes the list when a window is dragged
to another monitor; it is event driven and costs nothing at rest.

## Processes

```text
lunar.exe (supervisor)
 └── lunar-ui.exe     dock, top bar and launcher on one UI thread
                      (island and widgets join it in later phases)
```

- **Supervisor** (`apps/lunar`). Deliberately tiny and rarely changed. Starts
  each module, restarts it with back-off when it crashes, and after 3 crashes
  within 60 seconds restores the native taskbar. A clean exit (code 0) means
  the user quit. Either way the supervisor stays, with no window and about
  1 MB, listening for `Win + Esc` (a `RegisterHotKey`): it turns Lunar off
  (a tagged `WM_CLOSE` to the dock, so the UI shuts down cleanly and gives
  the Windows taskbar back) and on again. Starting `lunar.exe` a second time
  posts to the running supervisor's message-only window instead of starting
  another one.
- **UI** (`apps/lunar-ui`). Single-instance per user session. One `App`
  owns the dock, the top bar and the launcher, shares one compositor and one
  settings object between them, and routes each window message by handle. A
  settings change (file edit or a pin from the dock menu) is applied to every
  surface at once. Installs a panic hook that restores the native taskbar
  before the process dies.

Keeping the surfaces in one process saves the per-process cost of a
compositor, Direct2D device and DirectWrite factory (several MB each) and
makes cross-surface behavior trivial, such as hiding the top bar together with
the dock during a full-screen app.

## Crates

| Crate | Responsibility | Platform |
| --- | --- | --- |
| `lunar-core` | Settings model and TOML I/O, dock layout math, launcher search and ranking, file index, calculator, translations, logging | Any (unit tested) |
| `shell-win` | Taskbar hide/restore, AppBar, window enumeration, shell hook, Windows key hook, icon extraction, launching, installed apps, clipboard, CPU/RAM and locale | Windows |
| `ui-kit` | Visual Layer setup, glass plate, Direct2D drawing surfaces, DirectWrite text, implicit animations, backdrop | Windows |

Platform-independent logic lives in `lunar-core` on purpose: it runs in CI on
any OS and keeps the Windows-specific crates thin.

## Rendering

```text
Win32 popup window (WS_EX_NOREDIRECTIONBITMAP)
 └── DesktopWindowTarget
      └── root ContainerVisual
           ├── Glass plate (ContainerVisual, rounded geometric clip)
           │    ├── HostBackdropBrush sprite   blurred content behind the window
           │    ├── tint sprite                configurable color and opacity
           │    └── ShapeVisual                1 px edge light, vertical gradient
           ├── divider sprite                  between pinned and running apps
           └── icons layer
                ├── icon sprite + running dot  one pair per app
                └── ...
```

- Icons are extracted at up to 256 px (`SHIL_JUMBO`, falling back to 48 px for
  legacy icons) and resampled once with Direct2D high-quality cubic filtering
  to the largest size they can be shown at.
- Motion is driven frame by frame on the UI thread. A frame clock
  (`shell_win::frames`, paced by `DwmFlush`) ticks only while something
  moves. Each frame eases a magnification strength (0 to 1) toward its goal
  and computes the layout around the pointer with that strength. While the
  pointer is over the dock, icons and plate take that layout at once; when it
  leaves, or during a drag, every icon and the plate glide toward their
  targets with the same exponential easing. Because plate and icons come from
  one layout and one easing, they always agree, even with a fast pointer.
  Implicit composition animations were dropped for them: each property
  restarted its own animation on every mouse move, so a fast sweep grew the
  plate while the icons barely did.
- Window previews (`LunarShell.Previews`, a no-activate popup): after
  `preview_delay_ms` on an icon with windows the dock hands the app a
  request with the windows and an anchor point; the popup registers one DWM
  thumbnail per window (`shell_win::thumbnail`) over glass cards with the
  titles. After each message the app keeps it open while the pointer is on
  the same icon or on the popup, and hides it after a 350 ms grace.
- `highlight` picks the hover effect: `magnify` (above), `lift` (the hovered
  icon rises by 22% of its size), `glow` (a light that glides behind the
  hovered icon) or `none`.
- The window spans the monitor edge, but a window region limits input so
  clicks pass through the transparent area. Along the dock axis the region
  covers the largest size the plate can reach, so it never clips the animated
  plate. Across the axis it covers the plate at rest, and the full thickness
  while hovered and until the un-magnify animation ends.
- While hovered, a 40 ms timer double-checks the cursor position, because leave
  notifications can be lost when the window region changes. The timer stops as
  soon as the mouse leaves, so it costs nothing at rest.
- Pressing an icon captures the mouse; past a 6 px threshold it becomes a
  drag. The icons are laid out at rest with the dragged one moved to the slot
  under the pointer (`lunar_core::layout::slot_at`), and the dragged visual
  follows the pointer. On release `layout::drag_outcome` decides between
  reordering the pinned apps, pinning a running app, unpinning (pulled more
  than 24 px beyond the dock) or moving a running app for the session; the
  pinned list is re-sorted to match and saved. The dock is also an OLE drop
  target: files dragged from other apps bring a hidden dock back (its 2 px
  edge strip receives `DragEnter`; no mouse messages arrive during a drag),
  open a gap in the pinned group between two icons and are pinned there on
  drop. Over the middle of an open app's icon (`DockLayout::hit_core`)
  there is no gap: a one-shot 500 ms timer brings the app's window forward,
  and the drag goes on into it. Dropping on the icon itself brings the
  window forward at once and reports no effect, so the files stay put.
- A pin and its windows are one item. A window tells its executable and
  sometimes an AppUserModelID; a pin may be an executable, a shortcut or an
  app of the Start menu (`shell:AppsFolder\<id>`). `apps::programs_of` finds
  the program each pin starts (shortcut target, Squirrel's
  `--processStart`, the real folder behind a junction), and
  `lunar_core::programs::pin_of_window` picks the pin: first by the window's
  own id, then by program, then by the same program in another version's
  folder. Shortcuts to a web app or to a script do not claim the windows of
  the browser or interpreter that runs them. A packaged app pinned from its
  open icon is saved by id, since its folder changes with every update. The
  log names each open app that matched no pin.
- The app name under the cursor is drawn by DirectWrite into a cached
  surface and placed beside the magnified icon, away from the screen edge.
  The window is thicker by the label's room (a text line on a bottom dock,
  up to 240 px on a side dock); that band is outside the resting input
  region and does not count as hovering the dock.

## Motion, text and corners

- `ui_kit::anim` has the durations: `FAST` for hover and presses, `OPEN` and
  `CLOSE` for panels, `MORPH` for the island. `anim::duration` turns them
  into 0 when Windows' animation effects are off. `motion.rs` opens a panel
  from the item that was clicked and fades it out before hiding the window.
- `text.rs` has the five text sizes, the three tones and the three corner
  radii. Surfaces use these names, not numbers. A unit test checks the
  contrast of the tones on light glass.
- `lunar_core::theme::wants_dark_text` picks white or dark text for an
  accent color by contrast.
- Window previews, the window switcher and the snap panes open without a
  fade: DWM thumbnails do not take part in Lunar's compositor.

## Keyboard and screen readers

`lunar_core::focus` picks the next box in a direction (`towards`) or the
next group (`next_group`) from the rectangles on screen; the Start menu and
the control center share it.

Lunar draws its own controls, so Windows would show a screen reader an empty
window. `shell_win::access` implements UI Automation for a flat list of nodes
(name, role, state and area). The dock and Settings build the list when a
reader asks (`WM_GETOBJECT`) and renew it only while one is listening, so
nothing runs without one. Readers call from their own thread: they read a
copy of the list, and a press comes back as a posted message.

## Top bar

A second AppBar on the top edge with the same glass. Text is drawn once per
change with DirectWrite into a composition surface: the clock timer fires
exactly at the next minute (or second) boundary, and CPU and RAM are sampled
every 2 seconds from `GetSystemTimes` and `GlobalMemoryStatusEx`. The bar hides
together with the dock during full-screen apps.

The right side opens the native Quick Settings (`Win + A`) and notification
center (`Win + N`). Hosting tray icons directly needs Lunar to own a
`Shell_TrayWnd` window, which is planned for phase 6.

## Dynamic island

A third topmost, never-focused window centered at the top, above the top bar.
Its glass plate morphs between a compact pill (artwork, title, equalizer), a
media card and a volume pill; size, position and corner radius are animated by
the compositor and the content layers inside the plate cross-fade, so the
rounded clip masks content during the morph. The equalizer bars are
compositor key-frame animations, so a playing track costs no CPU in Lunar.

With the clock in the middle of the bar the pill goes around it instead
(`clock_pill`). That pill is drawn in the top bar's window, under the clock,
so the clock keeps its place and its own clicks and no second window has to
line up with it. The island owns the visual and decides what it shows; the
bar hosts it, reports where the clock is and how much room there is, and
passes on the mouse over the sides (`App::join_clock`). The island's window
then only opens cards, below the bar. The ring is the stroke of a rounded
rectangle trimmed to the share played: one property set a second while music
plays, and no timer otherwise. Its sizes are pure functions in
`lunar_core::clock_pill`.

- **Media** (`shell_win::media`). A background thread owns the
  `GlobalSystemMediaTransportControlsSessionManager`, subscribes to session,
  property and playback events, coalesces bursts, decodes the artwork with
  `BitmapDecoder` into a 192 px square and posts the result to the UI thread
  only when something visible changed. Play/pause, next and previous go back
  through a channel. Timeline properties (position, length, last update)
  are read with the rest; the card extrapolates the position from the
  reading time, so the progress bar moves without asking the player again.
  Wide thumbnails are kept 16:9 for videos. Seeking uses
  `TryChangePlaybackPositionAsync`.
- **Lyrics** (`lunar_core::lyrics`, `shell_win::lyrics`). When the card
  opens, the track becomes a `Query` (video titles cleaned up, length
  rounded to the LRCLIB ±2 s tolerance) whose stable key looks in memory,
  then in the disk cache on a worker thread, then asks LRCLIB
  (`/api/get`, falling back to `/api/search`) over WinHTTP with an
  identifying User-Agent. LRC parsing and line lookup are pure and unit
  tested. While open, a 150 ms timer moves the bar and redraws text only
  when the second or the sung line changes. When the exact record has no
  timing, `pick_synced` looks for a timed one of the same song and length.
  Failing that, `estimate` maps the position to a row by the share of the
  text above it, `Reading` adds the reader's own scrolling, and the card
  slides a page of reused sprites. The pinned card uses the same page for
  synced lines. Lines are measured once per song and width.
- **Volume** (`shell_win::audio`). `IAudioEndpointVolume` on the default
  playback device, with an `IAudioEndpointVolumeCallback` that posts every
  change (from any app or the keyboard) to the island. An `IMMNotificationClient` reopens it when another device becomes the
  default one.
- **Brightness** (`shell_win::brightness::watch`). A thread waits on WMI's
  `WmiMonitorBrightnessEvent`, so nothing polls. Changes made while Windows
  dims or wakes the screen (`GUID_CONSOLE_DISPLAY_STATE`), or by Lunar's own
  slider, are not shown.
- **Windows' own indicator** (`shell_win::flyout`). On Windows 10 one Explorer
  window (`NativeHWNDHost` with a `DirectUIHWND` child) shows the volume, the
  brightness and airplane mode. Explorer creates it on the first key and then
  only shows and hides it, so Lunar minimizes it once and it stays out of
  sight. A WinEvent hook waits for its creation and is removed after that; the
  2 s watch tick finds the new one when Explorer restarts. Leaving, a crash
  and `--restore-taskbar` give it back. Windows 11 22H2 and later draw it in
  a XAML window whose class Alt+Tab and Snap share, so it is left alone.
- **Battery** (`lunar_core::battery`, `shell_win::power::battery`). The state
  comes from `GetSystemPowerStatus`, read on `WM_POWERBROADCAST` and every
  2 s with the watch tick. The core crate holds the phase whose lit area
  equals the charge, the changes worth a card and the moon's pixels, all
  tested. The moon is a still picture, redrawn only for the 1.5 s sweep
  in the island after the charger goes in or out. The satellite is a sprite
  of its own (`satellite.rs`) that a Composition animation turns while the
  battery charges, so Lunar's process does no work for it. It stops when the
  bar is hidden, and nothing moves when Windows' animations are off.
- **Power modes** (`lunar_core::power_mode`, `shell_win::power_mode`). The
  menu of the bar's moon offers four modes. Each one is a *route* in Windows:
  a power plan (`PowerSetActiveScheme`) or, when the PC does not list that
  plan, a position of the power slider over Balanced. Modern Standby laptops
  allow only Balanced and plans copied from it, so there High performance,
  Balanced and Power saver are Best performance, no overlay and Better
  battery. Better performance is empty on many of them, so Performance is a
  plan of Lunar's own: a copy of Balanced, made on the first pick, whose
  processor energy preference is halfway to Best performance. Where Windows has the High
  performance and Power saver plans, those are used and Performance is Best
  performance over Balanced. No other plan is created, changed or deleted. The
  slider's functions (`PowerSetActiveOverlayScheme`,
  `PowerGetEffectiveOverlayScheme`) are not in the SDK: they are looked up at
  run time, and modes that need them are left out when missing. Windows keeps
  the slider apart for mains and battery, so the pick is kept in
  `power-mode.txt` and set again as soon as the source changes, and
  once more if Windows switched it while settling; a mode
  changed outside Lunar is left alone. After a
  change the state is read back, and the user is told if Windows did not
  take it. CI sets every mode on a real Windows, with all plans and with
  Balanced alone.

## Control center

A focusable popup under the top bar, closed like the launcher when another
window takes the focus. Radios (`Windows.Devices.Radios`), the connection
profile (`Windows.Networking.Connectivity`) and brightness are slow, blocking
APIs, so `shell_win::controls` runs them on one worker thread that coalesces
requests (a slider drag sends many values; only the last is applied) and
posts the resulting state back. `radios::link` looks at every connection
profile: the one that carries the internet and its connectivity level (none,
local, sign-in needed, internet), whether an Ethernet profile is connected,
the joined SSID with its signal bars, and VPN interfaces (PPP, tunnel,
virtual). `NetworkInformation::NetworkStatusChanged` asks the worker for a
network-only read, so the top bar's icon follows a cable pulled out without
any polling; an unchanged read posts nothing. Brightness uses WMI
(`WmiMonitorBrightnessMethods`) for laptop panels and DDC/CI through
`dxva2` for external monitors; the slider and the bar's
brightness item are hidden when neither answers.
The brightness slider's icon is `lunar_core::moon::sun_eclipse`, drawn
for the level it stands at and only when that changes; a timer eases it to a
new level and stops there (at once when Windows' animations are off).
Volume uses the same `IAudioEndpointVolume` as the island, on the UI thread.
`shell_win::sound` lists the active playback endpoints and switches the
default one through `IPolicyConfig`, the undocumented interface Windows'
Sound settings use (there is no public call); app volumes are the audio
sessions (`IAudioSessionManager2`, `ISimpleAudioVolume`) of the default
output, named by the executable's file description.

## Window switcher

`lunar_core::switcher` decides what the keyboard hook takes (`AltTab`), the
order of the windows and the grid of cards; `apps/lunar-ui/src/switcher.rs`
draws them, with one DWM thumbnail per window. The panel never takes the
focus: every key of an open switcher comes from the hook, and Alt going up
goes to the chosen window. The first Tab sends the same mask key as the
Windows key, so the app that saw Alt go down does not open its menu.

The order is by last use, noted from the foreground window as the shell hook
reports changes; the z-order would always put topmost windows first. The
panel shows after 90 ms, so a quick Alt+Tab only switches.

The hook leaves Alt+Tab to Windows while the UI thread is inside a menu
(`keyboard::set_ready`), since the message would be lost, and Windows itself
keeps the keys of elevated windows from the hook. A timer goes to the chosen
window if Alt went up unseen.

Win+Tab opens the same panel as a task view. This one takes the focus, so
its keys are ordinary messages, and closes when it loses it.
`shell_win::desktops` reads the virtual desktops from the registry and drives
them with Windows' own shortcuts (Ctrl+Win+arrows, D and F4): the COM
interfaces that do it are private and change with each Windows build.

## Window snapping

`lunar_core::snap` has the zones, what the pointer and Win+arrows ask for and
which zone is left to fill. `shell_win::snap` hears drags through WinEvents
(`EVENT_SYSTEM_MOVESIZESTART` and `END`), moves windows so that their visible
frame, not their invisible borders, fills a zone, and turns Windows' own
snapping of dragged windows off with `SPI_SETDOCKMOVING`. That is never
saved, so it lasts until Lunar closes (or gives the shell back after a crash)
or the user signs out. `apps/lunar-ui/src/snap.rs` follows the pointer with a
timer during a drag only, shows the pane of glass behind the window and
remembers the size each window had. The offer of the other windows is the
task view's panel, inside the empty zone.

## Run box and quick menu

`lunar_core::run` splits a typed line into what to open and its arguments
(quotes, unquoted paths with spaces, addresses) and keeps the past commands.
The run box is the launcher with only `Kind::Run` rows and no prefixes, since
`F:\` is a drive there; `launch::run` passes the line to `ShellExecuteW`,
which finds programs by name as Windows' own box does.

`apps/lunar-ui/src/quick_menu.rs` is the Win+X menu: a table of links shown
with `menu::show`. Both keys come from the keyboard hook like Win+V.

## Desktop menu

`shell_win::mouse_hook` is the only low-level mouse hook, on its own thread,
shared by the converter's Ctrl+drag and the desktop's right clicks.
`desktop_click` takes a right click on the desktop before Explorer sees it.
The UI thread then asks accessibility what is under the pointer; on an icon
the click is sent again, marked as Lunar's, and Explorer answers it. The menu
(`apps/lunar-ui/src/desktop_menu.rs`) works through Explorer's own view of
the desktop, `IFolderView2` (`shell_win::desktop_view`).

## Launcher

```text
Windows key tap ─► keyboard hook ─► WM_APP+1 ─► App ─► Launcher::toggle
                                                          │
             worker thread: shell:AppsFolder ─► WM_APP+10 ┤ catalog: apps + settings pages
             worker thread: file walk          ─► WM_APP+11 ┘ files and folders
```

- **Sources.** Installed apps come from the shell's `AppsFolder`, which lists
  classic programs and Store apps with their AppUserModelIDs. Settings are a
  built-in list of about 40 `ms-settings:` pages with English and Portuguese
  keywords. Windows' administration tools (Disk Management, Device Manager,
  Services…), which `AppsFolder` mostly leaves out, are a built-in list too
  (`lunar_core::windows_tools`): only those whose file exists on the PC are
  kept, and never one `AppsFolder` already lists. The Lunar Start menu's
  "All apps" shows the same tools. Files and folders come from a walk of the configured roots that
  skips hidden and system items, links, `exclude_dirs` and
  `exclude_extensions`. Both lists are built on worker threads and handed back
  with a posted message; apps refresh after 2 minutes and files after 5 when
  the launcher opens.
- **Ranking.** `nucleo-matcher` scores the query against names and keywords,
  plus a weight per kind (apps before settings, folders and files), a prefix
  bonus, and a history boost that grows with the log of the launch count.
- **Filters.** A query prefix (`a:`, `s:`, `p:`, `f:`, `v:`, `=`, `w:`, `>`) or a
  chip restricts the search to one kind; otherwise `default_kinds` applies.
- **Recent files.** Each time the launcher opens, a worker thread reads the
  newest shortcuts in the user's Recent items folder (`shell_win::recent`,
  `IShellLinkW` without resolving moved targets, network paths skipped).
  They fill the empty-query view after the most used apps and get a fixed
  bonus while typing.
- **Web search.** `lunar_core::launcher::web_search_url` percent-encodes the
  query into `search_url`; the row is offered last, and only for http and
  https addresses, so the setting cannot launch local programs.
- **Window.** A topmost popup that, unlike the dock, takes focus. A window
  region matches the panel so clicks outside reach the window below, which
  deactivates and closes the launcher. Icons are cached per app and per file
  extension.
- **File index.** The configured roots are walked once in the background
  (`lunar_core::files`), skipping excluded folders and extensions, and kept
  in memory as a compact `FileIndex`: each folder path is stored once and
  each item keeps only its name and the number of its folder, so a large
  home folder costs a few megabytes. Full paths are built only for the
  items that reach scoring.
- **Search cost.** A file search first runs a literal prefilter
  (`FileIndex::candidates`): the item's name, folded to lower case without
  accents, must contain every query word, which every literal match does.
  While the query only grows, the next prefilter runs over the previous
  candidates instead of the whole index. Full fuzzy scoring (`search_by`)
  then runs on the few items left. With a large index, typing is debounced
  (90 ms), and keys that act on the results run a waiting search first.
- **Closing.** Hiding the panel frees the results, the row images, the
  prefilter, file-type icons and clipboard thumbnails; app icons stay
  cached so the next opening is instant. A faster index read from the NTFS master file table was tried
  and dropped: reading a volume needs administrator rights, and the
  elevated helper it required was flagged by Microsoft Defender as a
  persistence behavior, while a plain walk of the user folders took about
  two seconds anyway.

## Clipboard history

- **Capture.** The launcher window registers with
  `AddClipboardFormatListener` and reads the clipboard on each
  `WM_CLIPBOARDUPDATE`: Unicode text, file lists (`CF_HDROP`) and images
  (`CF_DIB`, converted to straight BGRA). Content flagged with
  `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore` or
  `CanIncludeInClipboardHistory = 0` (password managers) is skipped.
- **Model.** `lunar_core::clipboard::ClipHistory` keeps items newest first,
  moves a repeated copy to the top (images compared by a pixel hash), keeps
  pinned items out of the size limit and holds at most 12 images. Only text
  and files are written to disk, and only pinned ones unless `persist` is on.
- **Win + V.** The keyboard hook swallows V while Windows is held and masks
  the Windows key release, so neither the native history nor Start opens; the
  hook posts `WIN_V` and the launcher opens on its Clipboard chip.
- **Paste.** Choosing an item writes it back to the clipboard, hides the
  launcher, returns the focus to the window that was in front when it opened
  and, after a short timer, sends Ctrl + V.

## Widgets panel

- **Surface.** `LunarShell.Widgets`, a focusable popup like the control
  center. Opened by `Win + W` (taken by the keyboard hook like `Win + V`),
  the clock or the top bar's widgets button. By default a wide panel with
  tabs in the middle of the work area (`widgets/central.rs`); the narrow
  one, at a side or on the desktop, shares its cards (`widgets.rs`).
- **Model.** `lunar_core::widgets` holds the tasks, note, kanban cards and
  weather place (`WidgetData`, saved atomically to `widgets.toml`), the
  pomodoro state machine (time is passed in, so it is unit tested) and the
  Open-Meteo request and response handling.
- **Layout.** `lunar_core::widget_layout` keeps pages of slots. For the
  central panel `grid` places them on up to three columns, and `row_heights`
  gives the cards of a row one height: each card is first laid out without
  drawing, then drawn as tall as its row. `lunar_core::widget_catalog` holds
  each widget's name, icon, description and search words.
- **Weather.** `shell_win::weather` runs each request on a short-lived
  thread with WinHTTP (system proxy, TLS 1.2 or 1.3), falling back to WinRT's
  `HttpClient`, and posts the parsed result back; a network failure and an
  unknown city are reported separately.
- **Rendering.** The panel redraws its whole content from the model on each
  change, reusing a pool of rounded rectangles (one layer) and text sprites
  (a layer above) and caching text surfaces, so the per-second pomodoro
  redraw stays cheap. The pomodoro timer runs while the panel is closed and
  feeds the top bar's countdown and the island's notices.

## Radial file converter

- **Detection.** A low-level mouse hook on its own thread (so a busy UI
  thread never slows the pointer) watches the left button. Once the pointer
  has moved past twice the system drag distance with Ctrl down, it posts a
  drag start to the converter window; it never blocks or changes input.
- **What is dragged.** The converter window (`LunarShell.Radial`, an OLE drop
  target) appears under the pointer with its visuals at zero opacity. If an
  OLE drag carrying files (`CF_HDROP`) enters it within 450 ms,
  `lunar_core::convert::targets_for` picks the formats every file can become
  and the ring fades in; otherwise (no OLE drag, or nothing convertible) the
  window hides and the drag continues untouched. The window region is a
  circle, so leaving the ring hands the drag back to the windows below.
- **Hit testing.** `lunar_core::convert::Radial` maps the pointer to a sector
  by angle and radius; the hub cancels. Because the hook's button-release
  notice can arrive before OLE's `Drop` call, the ring stays alive for 500 ms
  after the release.
- **Conversion.** Runs on a worker thread (`shell_win::convert::spawn`).
  Images go through WIC: decode, EXIF orientation, BGRA, then the PNG, JPEG,
  BMP or TIFF encoder; ICO files hold PNG images from 16 to 256 px; PDFs are
  written by `lunar_core::convert::jpeg_pdf` with one JPEG page per image.
  Audio and video use `Windows.Media.Transcoding.MediaTranscoder` with the
  system's hardware encoders; video keeps the source frame size. The
  outcome comes back to the UI thread and is shown as a Lunar notice in the
  dynamic island.

## Magnification math

`lunar_core::layout::compute` places `n` icons along one axis. Each icon's
scale follows a raised-cosine curve of its distance to the cursor, measured in
icon slots:

```text
scale(d) = 1 + (max_scale - 1) * (cos(pi * d / range) + 1) / 2   for d < range
```

Icons are then laid out one after another and the strip is shifted so that the
point under the cursor does not move, which is what makes the dock feel stable.
The unit tests cover centering, the anchor point, no overlap and window bounds.

## Windows key

The hook watches `LWin`/`RWin`. If the key is released with no other key
pressed in between, it injects an unassigned virtual key (`0xE8`) before the
release. Explorer then sees a shortcut instead of a tap and does not open
Start, while every `Win + <key>` shortcut keeps working. The tap is forwarded
as `WM_APP + 1` and opens or closes the launcher.

## Threading

`lunar-ui` has one UI thread: one Win32 message loop that also drives the
`DispatcherQueue` required by the Visual Layer. The keyboard hook runs on the
same thread, so the thread must never block. Slow work (listing apps, walking
folders) runs on short-lived worker threads that post their result back.
