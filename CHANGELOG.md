# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Options that need something this PC or its Windows does not have (a battery, Windows 11, a given edition, or something Windows refused when tried) show turned off in Settings, with the reason, and can only be turned off. The battery options use it on desktop PCs.
- Three lunar screen savers, chosen in Settings > Screen saver and lock: a live eclipse, a clock with the moon going around it once a minute, and the Earth rising over the moon's horizon. Windows opens them after the idle time and asks for the PIN on the way back; Lunar runs nothing until then, and on battery the screen is only black unless you choose otherwise (`[screensaver]`).
- Lock, in Lunar's menus, opens the lunar screen saver when it asks for the PIN, and locks the PC as soon as it closes, however soon.
- Straight to the PIN (`[lockscreen] straight_to_pin`, off by default) leaves out the picture Windows shows before the PIN. Where Windows ignores it, the option turns unavailable and says why.
- Six original pictures for Windows' lock screen, or the one that goes with the visual style (`[lockscreen] picture`). The screen saver and the picture from before come back when the options are turned off or Lunar is uninstalled.
- Screen readers (Narrator, NVDA) can read and use the dock and the Settings window: each icon with its open windows and notifications, each option with its state.
- Settings with the keyboard: Tab and Shift + Tab go from option to option with a ring around the current one, Enter or Space changes it.
- The Start menu and the control center with the keyboard: the arrows move between apps, buttons and sliders, Enter opens or toggles, Tab goes to the next group.
- The dock answers a click at once: the icon pulses until the app's window shows. An app that asks for attention has a dot in the accent color that beats a few times and then stays.
- Up to three dots under an icon, one per open window. With one window there is a single dot, as before.
- Uniform icons (`[dock] icon_base`, on by default): icons with odd shapes sit on a base with the same rounded corners, so every icon has the same size to the eye.
- The launcher groups its results by type, with headings, and shows the keys that act on the selected one at the bottom.
- The island shows "+N" when more notifications are waiting.
- With the clock in the center of the top bar, the island goes around it: the clock no longer moves when music plays. A ring shows how much has played, the song's name shows for 4 seconds when it changes, the volume, brightness and battery use the same ring for a moment, and the media card and notifications open below the bar. Settings > Island keeps the name always in sight (`[island] names_always`) or goes back to the clock beside the island (`around_clock = false`).
- The sun beside the brightness slider in the control center is eclipsed as the screen dims: whole at 100%, a crescent on the way down and a ring of light at 0.
- The widgets open in a wide panel in the middle of the screen, below the top bar, with the tabs Today, Agenda, Focus, My PC and Media (`[widgets] central`). The clock is highlighted while it is open. The narrow panel at the side stays available in Settings > Widgets and converter, and in the panel's edit mode.
- The first time, the widgets panel asks what you want to see (your day, work and study, the PC, music and photos) and sets up the tabs. A panel you had already arranged can stay as it is, or be kept in a tab of its own.
- Every widget has an icon and a name, and an empty one takes a single line that says what it is for, with the button that sets it up.
- The widgets gallery says what each widget does, in groups, with a search that understands other words ("battery", "pomodoro", "spotify").
- Pinning the media card widens it, with a page of seven lyric rows beside the controls: synced, the line being sung is bright in the middle of the lines around it, and the mouse wheel over the page looks ahead or back for a moment.
- Songs whose lyrics have no timing can be read in the media card: up to five lines that move along with the song's estimated position, and the mouse wheel over them adjusts it. No line is highlighted, since the position is approximate. Before, only the first line showed.
- The island shows the screen brightness when its keys change it on a laptop, and shows the volume and the brightness over full-screen apps too. Settings > Top bar and island > "Volume and brightness" turns both off (`[island] show_volume`).
- Lunar's own window switcher on Alt + Tab: a live picture of each window with its icon and title, by last use. A quick Alt + Tab goes to the previous window without showing it; Shift, the arrows and the mouse choose, Delete closes a window and Esc stays. Settings > General turns it off and gives Windows' back (`[shell] alt_tab`).
- Lunar's own task view on Win + Tab: the open windows as live pictures and a button for each virtual desktop, to go to it, make a new one or close one. Settings > General gives Windows' back (`[shell] win_tab`).
- Lunar's own window snapping: drag a window to an edge or a corner, with a pane of glass showing where it goes, or use Win + arrows; the other windows are offered for the empty part. Settings > General gives Windows' back (`[shell] snap`).
- Lunar's own run box on Win + R: programs with arguments, folders, documents and addresses, `%VARIABLES%`, as administrator with Ctrl + Shift + Enter, and the commands run before. A name Windows cannot open says so and stays to be fixed. The launcher does the same with the `>` prefix.
- Lunar's own quick menu on Win + X, with Windows' tools, a terminal, Task Manager and the power options. Settings > General gives Windows' own back for each (`[shell] win_r`, `win_x`).
- Lunar's own menu for a right click on the desktop: icon size, arrangement and order, refresh, paste, new folder or text document, terminal and settings. "More options" opens Windows' own, and Settings > General gives it back for good (`[shell] desktop_menu`).
- Windows' administration tools in the launcher and in the Start menu's "All apps": Disk Management, Device Manager, Services, Event Viewer, Registry Editor, Programs and Features and about 30 more, found by name in English or Portuguese, by synonyms or by file name (`diskmgmt.msc`).
- Hold dragged files over an open app on the dock for half a second and its window comes forward, even when minimized, so the files can be dropped in it. Dropping files between icons still pins them.
- Pair Bluetooth devices without leaving Lunar: the Bluetooth list has "Pair a device", a live list of the devices in range, with the code to compare or type when the device asks for one. "Remove a device" unpairs one, and each paired device shows an icon for its kind.
- Windows' notifications about a new Bluetooth device have a "Pair" button on the island: a click pairs the device they name, or opens the list when it is not certain which one it is.
- Two visual styles beside the current one (`[theme] look`, Settings > Appearance): **Luar** (Moonlight), dark glass lit from the right with today's textured moon on the dock, and **Eclipse**, black glass with rings of light in the accent color. Each has a still wallpaper of its own (`[wallpaper] style = "moon"` or `"eclipse"`).
- The Settings window is more visual: options shown as pictures, color samples and sliders, grouped in cards, with an icon per section and the top bar and the island in sections of their own. Typing searches every option, one with no effect right now says what to change first, and an arrow puts a changed one back to its default.
- Safely remove USB drives and other devices from the top bar (`eject` item): a USB icon shows while a device that needs it is connected, a click lists each one with its drive letters, and the island says when it can be unplugged or that it is still in use. Existing settings get the item beside the tray once; take it out in Settings like any other.
- "Send to the tray" in the right-click menu of the top bar's items (the clipboard, for example): the item waits in the tray drawer, behind the arrow, and "Show on the bar" brings it back. "Remove from the bar" in the same menu takes the item off until it is added again in Settings. The drawer's items are also in Settings > Top bar and island > Lunar items in the drawer (`[topbar] tray_items`).
- Laptop battery as a moon (`battery` top bar item): the lit share of the disc is the charge. Plugged in, the moon waxes, lit from the right, with a small satellite on its orbit, going around while the battery charges; on battery it wanes, lit from the left; at 20% or less it turns red. Hidden on PCs without a battery. Settings files from earlier versions get the item once, before `quick`.
- The island shows the battery for a few seconds when the charger goes in (the light passes through a full moon) or out (through an eclipse), at 100%, and at 20% and 10% (`[island] show_battery`).
- Power modes one click away: the bar's moon opens a menu with the charge, the time left that Windows estimates, and High performance, Performance, Balanced and Power saver, the one in use checked. The island confirms the change, and the mode stays when the charger goes in or out. Laptops where Windows lists only the Balanced plan use the positions of Windows' power slider instead, and Performance, which Windows leaves empty on many of them, is a plan that Lunar creates the first time it is picked. Plans added by the PC maker are listed by name.
- Tray icons in the top bar show their app's name or status under the mouse, and the tray drawer stays open while the mouse is on it.
- Win+P opens Lunar's own display menu (PC screen only, Duplicate, Extend, Second screen only) while the Windows taskbar is hidden, since Windows' menu does not open then.
- User guide in English (`docs/user-guide.md`) and Portuguese (`docs/guia-do-usuario.md`).
- Right-click menu on launcher results: open, run as administrator, open file location, pin to dock, copy path and uninstall, with only the commands that fit each result. The menu key opens it for the selected result.
- Accent from the wallpaper (`[theme] accent = "wallpaper"`): the main lively color of the desktop picture, updated when the picture changes.
- Tinted dock icons (`[dock] icon_style`): every app icon in shades of the accent or in grey.
- Editable control center (`[controls] tiles`): right-click the panel to choose the quick buttons and their order, with new ones for Windows' dark mode, staying awake and a screen snip.
- Island activities while nothing plays: a file shelf (drop files on the top bar, open them as a grid under the island, drag them out, copy or remove them; kept in `shelf.txt`), a stopwatch (started from the top bar's right-click menu, paused with a click) and the next timed reminder with the minutes left.
- Folder stacks on the dock: a pinned folder opens a glass panel beside its icon with its newest items as big icons and thumbnails, sorted by date or name, with "Show in folder" on a right click.
- App groups on the dock (`[[groups]]`): several apps under one icon that shows four of them, opened as a small dock of their own. "Add to group" in an app's menu, "Take out of the group" and "Ungroup" in the group.
- A clock tile for the dock (`lunar:clock:N`), next to the weather and focus widgets.
- Notifications on the island have a × in the corner: it dismisses the notification without opening the app that sent it.
- Join items to the clock (`[topbar] clock_with`): weather, the next event, world clocks or any other item show right after the time as one group, and with `clock_with_hover` they appear only while the mouse is over the clock. In Settings, an item's menu has "Join to the clock".
- `clocks` top bar item: the World clocks widget's cities with their time.
- Settings explain themselves: each section opens with a sentence about it, rows are grouped under headings, many options have a line saying what they do, the top bar has a live preview, the row under the mouse is lit, and a change shows "Saved and applied" with the changed row highlighted for a moment.
- Top bar modules: `weather` (emoji and temperature; with no city typed, the place comes from Windows' location service when it is on and allowed), `agenda` (the event under way or the next one), `clipboard` (the newest copied texts in a click) and `focused` (the app in front, with minimize and close). CPU and memory get small graphs of the last 24 seconds (`stats_graph`), and the bar can drop its glass (`background = false`).
- Tray drawer on the top bar: tray icons wait in a drawer that an arrow slides open, and it closes by itself after a few seconds. Right-click the arrow for the "Tray icons" panel: each app with its icon and a switch for Bar, Drawer or Hidden, plus a line explaining the drawer (`[topbar] tray_drawer`, `tray_bar`, `tray_hidden`). A drawer icon that changes shows in the bar for a moment (`tray_reveal`).
- A new notification center under the bell: notifications grouped by app with the app's icon, title, text and time, a close button on each, "Clear all", folding of long groups and Do Not Disturb in the header.
- Only the island shows notifications, if you want (`[island] replace_banners`, Settings > Island): Windows' banner in the corner is turned off for every app, so a notification no longer shows twice. Lunar records what it changed and puts it back when the option is turned off or Lunar exits.
- Top bar, more to choose: a `center` part (items in the middle, or right beside the island while music plays, as one group), the clock's date parts (weekday, day, month, year, spelled out or short), 12- or 24-hour time, and a date format of your own. Everything is in Settings > Top bar and island, and each item's menu now has "Move to the center".
- Choose where what is playing shows: the island on the top bar, the widgets panel's Music widget, or both (`[island] media_place`).
- Widgets rebuilt around a two-column grid with pages. Each widget comes
  in small, medium or large; edit mode drags them, removes them, changes
  their size and adds more from a gallery. Widgets can be stacked (the
  mouse wheel turns them), and right click opens each widget's own
  settings. First use offers three ready-made sets.
- New widgets: System (CPU, memory, GPU, disk, network, with a CPU
  history; sampled only while on screen), Shortcuts (apps, folders and
  sites), Reminders (typed in one line, such as "call Ana 15:30" or "trip
  25/12" as a countdown, with a notice when due) and Clipboard (the newest
  copied texts, one click copies again).
- Tasks take a due day from their text ("amanhã", "25/12"), can be marked
  important, and overdue ones are announced once a day. Notes are now
  several, with bullets for lines starting with "- ".
- Bluetooth device names drop Windows' suffixes such as "Hands-Free AG".
- Widgets appearance and place: a panel color (theme, graphite, midnight,
  plum, forest, espresso), the panel on the left or the right, widgets on
  the desktop dragged anywhere, and a compact look per widget (no title).
- Weather and focus as small widgets on the dock (right-click the dock to
  add them); a click opens the widgets panel.
- Music widget, on the panel or the desktop: artwork, title and artist,
  the app it plays in (YouTube and YouTube Music named from the browser's
  window), a timeline to click and the controls.
- The file converter's ring is made of rounded glass slices with gaps;
  the slice under the pointer lights up whole.
- Widgets dragged on the desktop snap to the screen edges, the top bar
  and the dock.
- Panels turn solid instead of showing black where Windows stops blurring
  behind them (battery saver, remote desktop), and `[theme] solid` asks
  for solid surfaces always.
- Agenda widget: the next 14 days of a Google or Outlook calendar, from
  its secret iCal address (no sign-in, read-only), with repeating events,
  changed and cancelled occurrences, and the event under way marked.
- Widget keys: Ctrl + 1 to 9 open a page, Ctrl + T adds a task, Ctrl + F
  starts or pauses the focus timer, Ctrl + E edits.
- Lunar's own notification list: the bell lists the notifications waiting
  in Windows (app, title, first line, how long ago); a click opens the app
  and clears it, with "Clear all" and the notification settings below.
  Windows 10 does not open its Action Center while its taskbar is hidden,
  so the bell no longer relies on it. The clock opens the widgets and their
  calendar (or the list, when widgets are off).
- Joining a Wi-Fi network that needs a password asks for it right in the
  control center (typed as dots, Enter joins, Esc cancels) and says when it
  was wrong. The password goes straight to Windows; Lunar keeps and logs
  nothing of it.
- Paired Bluetooth headphones and speakers connect or disconnect from the
  Bluetooth list; other devices still open Windows' Bluetooth settings.
- A second row of tiles in the control center: mobile hotspot (its arrow
  shows the network name and password to copy, and how many devices are on
  it), airplane mode (every radio off) and Lunar's own Do Not Disturb, which
  holds the island's notifications and turns the bell into a moon.
- Sound list: the arrow beside the volume lists the sound outputs (speakers,
  headphones, HDMI) to switch with one click, and the volume of each app
  playing sound (100% to mute). Paired Bluetooth devices show their battery.
- The top bar's bell shows how many notifications are waiting, and turns
  into a moon while Do Not Disturb or presentation mode is on.
- The network is shown as it is: the top bar's icon is a cable on
  Ethernet, Wi-Fi with its real signal on Wi-Fi, and carries a warning when
  the internet does not answer. The control center's first tile names the
  connection in use (Ethernet or the Wi-Fi network) and whether it reaches
  the internet, and opens the network list. The list starts with every
  connection (cable, Wi-Fi with its on/off switch, VPN) and says when a
  network wants a sign-in page or has no internet. Both follow network
  changes as they happen, from Windows' own change notice.
- Control center lists: the arrow of the Wi-Fi tile lists the networks in
  range (join one, disconnect, turn the mobile hotspot on or off, Windows'
  own list for networks that need a password); the Bluetooth tile's lists
  the paired devices and which are connected.
- **Bismuth**, a third Start menu look (`[start] style = "bismuth"`): search
  and the user on top, the chosen collection as a grid of apps with the
  collections listed beside it, "Applications" or "Places" and the power
  actions at the bottom. The Start menu can have a glass color and opacity
  of its own (`[start] tint`, `tint_opacity`), and the dock can mark running
  apps with a line, the one in front in the accent color
  (`[dock] indicator = "line"`).
- `Win + Esc` turns Lunar off, giving the Windows taskbar and Start back
  (handy if something misbehaves), and on again. Starting Lunar while it is
  off turns it back on too.
- "Start with Windows" in Settings > General (`[shell] start_with_windows`):
  a logon task starts Lunar right at sign-in, ahead of the startup delay
  that Windows applies to programs in the `Run` key.
- Start menu: apps are dragged to a new place in their collection, into
  another collection, from "All apps" into a collection, or onto the dock
  to pin them. Collections can be compacted to one row of small icons that
  opens on a click, and each Orbit card now shows one row of three apps,
  with "+N" opening the rest.
- The dock stays on screen while the Start menu is open, even when it
  autohides or a window covers it (`[start] show_dock`, on by default, also
  in Settings > Start menu).
- Start menu profile picture: the Windows account picture by default, or a
  photo chosen with a click on it (`[start] avatar`).
- The dock's right-click menu is Lunar's own (glass, icons, rounded
  rows) and clearer: the app's name and how many windows it has on top,
  its open windows to switch to or close one by one, then its actions
  (new window, pin, close in red), and the dock's own settings in a
  "Customize the dock" page. "Quit Lunar" is only in the menu of the
  dock's empty space.
- Lunar Start menu (`shell.win_key = "menu"`, Settings > General >
  "Windows key opens" > Lunar Start), in two looks over the same
  collections (`[start] style`): **Orbit** (default), with the moon in
  today's phase, the clock, a greeting, recent files, lock and power beside
  the collections as cards and a letter rail into "All apps"; and
  **Phases**, a compact panel with one moon phase per collection on a rail.
  Collections are created, renamed, colored, ordered and filled from the
  right-click menus. Typing hands the text to the launcher. The menu grows
  out of the dock's Windows button (or the dock's middle), and slides in
  from a side dock to the middle of the screen; with Windows' animations
  off it simply appears. Settings in `[start]`: `style`, `collections`,
  `recommended`.
- Apps pinned to the dock from the Start menu show their own icons.
- Dock layouts (`[dock] layout`, also in Settings > Dock): Lunar,
  Windows 10 (button and apps at the start), Windows 10 centered (button
  at the start, apps centered) and Windows 11 (all centered), full width,
  floating or attached.
- Pinned folders open as a menu of their newest items, like dock stacks.
- Bluetooth device batteries in the widgets (`[widgets] device_batteries`).
- World clocks (`[widgets] world_clocks`) and a photo frame
  (`[widgets] photos`, `photo_minutes`) in the widgets. The panel scrolls
  with the wheel when it is taller than the screen.
- Month calendar in the widgets (`[widgets] calendar`), today marked.
- Widgets on the desktop (`[widgets] on_desktop`): always visible at the
  right, behind the windows; `Win + W` or a click brings them forward.
- Recycle Bin at the end of the dock (`[dock] trash`, on by default):
  shows whether it is empty, opens on click, takes dropped files and
  empties from its menu.
- `brightness` top bar item: the screen brightness, changed with the
  mouse wheel; read every 30 s while it is on the bar.
- Widgets: the weather card is followed by the next six hours (time,
  sky and temperature), fetched in the same Open-Meteo request.
- Notification counts on dock icons (`[dock] badges`, on by default):
  a red badge with the number of the app's notifications in the action
  center, matched by app name or executable.
- Arrange the top bar like a KDE panel: `[topbar] left` and `right` list
  its items in order, and Settings > Top bar and island moves, removes and
  adds them with a click. New `disk` item shows the system drive's use.
- Two more dock hover effects (`[dock] highlight`, also in Settings >
  Dock): `subtle`, a gentle growth of the icon and its nearest neighbors,
  and `windows`, a plate under the icon that dips while pressed, like the
  Windows taskbar. `magnify` stays the default.
- Settings: choice rows shrink their text to fit beside the label.
- Spaces and separators in the dock (right-click > Add a space / Add a
  separator), moved and removed like pins.
- Power button at the start of the dock (`[dock] power_button`, on by
  default, also in Settings > Dock): lock, sign out, sleep, hibernate,
  restart and shut down, like the Start menu.
- `[shell] renderer`: Lunar's surfaces are drawn with WARP (`"software"`,
  the default) instead of the graphics driver (`"gpu"`), which keeps the
  driver's shader compiler out of the process: 18 MB of private memory
  instead of 94 MB on a Windows 10 PC with Intel graphics.
- Power menu offers Sleep on Modern Standby PCs.
- `LUNAR_DOCK_TRACE=1` and `LUNAR_DOCK_NO_REGION=1` environment switches
  to diagnose the dock's animation.
- License: GNU GPL version 3 (GPL-3.0-only), in `LICENSE`, the crate
  manifests, the installer (shown before installing) and the portable zip.
- CI smoke job captures the screen at each step (launcher with a typed
  query, settings, control center, widgets, an island notice, idle) in
  three scenarios (dark English, light Portuguese, dock on the left) and
  keeps the pictures in the artifact and the job log.

- `lunar-ui --smoke <seconds>` self-test, run by CI on a GitHub Windows
  runner after every push, with Lunar's own memory and idle CPU in the job
  summary. The diagnostics report is also offered by the launcher.

- Diagnostics report (settings window > *Diagnostics report…*): one text
  file on the Desktop with the Windows version, the look and attention
  state Lunar sees, the monitors, `config.toml` and the last 300 lines of
  both logs, for bug reports.

- Do Not Disturb (`[shell] respect_do_not_disturb`, on by default): the
  island holds notifications from other apps while Do Not Disturb,
  presentation mode or a full-screen game is on; Lunar's own notices
  still show.
- Game mode (`[shell] game_mode`, on by default): while a full-screen game
  runs, Lunar drops to below-normal CPU priority and efficiency mode
  (EcoQoS), and returns to normal afterwards.

- *Integrated with Windows* (`[theme] follow_windows`): light or dark glass
  and text, the system accent and solid glass when transparency effects
  are off, all followed live. Lunar always respects Windows' animation
  effects (nothing animates when they are off, including the wallpaper)
  and high contrast (opaque glass).
- Smart dock hiding (`[dock] hide_when_covered`, on by default): the dock
  stays on a clear desktop and slides away only while a window overlaps
  it; event driven, with no extra polling.
- Media card: elapsed and remaining time with a progress bar you can
  click to seek, 16:9 thumbnails for videos, double-click to pin it open,
  and synced lyrics from LRCLIB (`[island] lyrics`), looked up only when
  the card opens and cached on disk.
- The live wallpaper also pauses on battery at 20% or less.

- Tray icons in the top bar (`[topbar] tray_icons`, experimental, off by
  default): Lunar hosts a `Shell_TrayWnd` next to Explorer's, shows the
  icons apps add with `Shell_NotifyIcon` and sends their clicks the way the
  native tray does. Every message is passed on to Explorer, so AppBars keep
  working and the icons are still there when Lunar quits.
- Per-user installer (Inno Setup, `installer/lunar-shell.iss`): installs in
  `%LOCALAPPDATA%\Programs\Lunar Shell` without administrator rights, with
  an optional sign-in start through the user's `Run` key, Start menu
  entries (including *Restore taskbar*), and an uninstaller that closes
  Lunar and restores the native taskbar. A release workflow builds the
  installer, a portable zip and checksums for every version tag. See
  `docs/releasing.md`.
- Animated wallpapers (`[wallpaper] style = "aurora"` or `"gradient"`):
  colors from the accent, moved by key-frame animations in the system
  compositor, so the Lunar process does no per-frame work; paused like the
  video when the desktop is hidden. Media Foundation is only loaded for the
  video style.
- Glass color for every surface (`[theme] tint`): five presets or any
  color, applied live; chosen in the settings window with the accent and
  the glass strength.
- Settings window (dock menu *Settings…* or "Lunar settings" in the
  launcher): sections for general, appearance, dock, top bar and island,
  launcher and clipboard, wallpaper, widgets and converter. Toggles,
  segmented choices and − / + steppers save to `config.toml` at once and
  apply live; a link opens the file for the remaining options.
- Light wallpapers: a heavy video (larger than the monitor or above 30 fps)
  is re-encoded once in the background, at low priority, into a cached
  copy sized for the monitor, at most 30 fps and without audio, which
  costs the GPU less to play (`[wallpaper] optimize`).
- Live video wallpaper (`[wallpaper]`): a looping, muted video behind the
  desktop icons, decoded by the GPU into a composition surface. It pauses
  while a maximized or full-screen window hides the desktop and while the
  battery saver is on, re-attaches after Explorer restarts, and repaints
  the Windows wallpaper when turned off.
- Themes (`[theme]`): `accent` follows the Windows accent color or takes a
  custom `#RRGGBB`, and `glass` sets the tint strength of every glass
  surface at once. Both apply live, and a change of the Windows accent is
  picked up without a restart.
- Multiple monitors: `[shell] display` picks the monitor for the dock, top
  bar, island, control center and widgets (0 = primary, then 1, 2, ... from
  left to right), with a fallback to the primary monitor when it is
  unplugged. `[dock] this_display_only` shows only windows on the dock's
  monitor and follows windows dragged between monitors.
- Workspace with `lunar-core`, `shell-win` and `ui-kit` crates and the `lunar`
  and `lunar-ui` apps.
- Glass dock on the Windows Visual Layer: backdrop blur, tint, rounded corners
  and edge light.
- macOS-style magnification with cursor-anchored layout, for bottom, left and
  right docks.
- Pinned and running apps grouped by executable, running and focus indicators,
  click to focus, minimize or cycle windows, middle click for a new window.
- Context menu: pin or unpin, new window, close windows, edit or reload
  settings, quit.
- Native taskbar hiding with saved state, AppBar space reservation, recovery
  after Explorer restarts, hiding during full-screen apps.
- Windows key capture with `start`, `none` and `launcher` modes.
- Supervisor with crash back-off, automatic taskbar restore after repeated
  crashes, and sign-in autostart.
- Live-reloaded `config.toml`, file logging, emergency hotkey
  Ctrl + Alt + Shift + Esc.
- Top bar: glass AppBar with date and time in the user's locale, CPU and RAM
  usage, and buttons for Quick Settings and the notification center. Hides
  with the dock during full-screen apps. Configured in `[topbar]`.
- Launcher on the Windows key: fuzzy search over installed apps (classic and
  Store), about 40 Windows settings pages, folders and files, plus a
  calculator. Type chips and `a:`, `s:`, `p:`, `f:`, `=` prefixes, default
  kinds and folder and extension exclusions, ranking by launch history,
  keyboard and mouse navigation, Shift + Enter to reveal in Explorer.
  Configured in `[launcher]`.
- Dynamic island at the top center: follows the current media session of any
  app (title, artist, artwork, animated equalizer), expands on hover into a
  media card with previous, play/pause and next, shows the volume when it
  changes, has a volume row in the card (click to set), changes the volume
  with the mouse wheel, and brings the playing app
  to the front when its artwork is clicked. Configured in `[island]`.
- Notifications in the dynamic island: new toasts from any app appear with
  the app's icon, title and text; click opens the app, right click dismisses,
  hovering keeps them. Works unpackaged on current Windows 11; older builds
  can get package identity from a sparse package (`packaging/`,
  `scripts/register-identity.ps1`); `lunar-ui.exe` now embeds
  an application manifest (identity, per-monitor DPI, common controls v6).
- Control center, opened from the Wi-Fi and volume icons in the top bar:
  Wi-Fi and Bluetooth toggles with the connected network's name, volume
  slider with mute, brightness slider (laptop panels through WMI, external
  monitors through DDC/CI), mouse wheel on the sliders, and links to the
  native Quick Settings and to Settings.
- Clipboard history on Win + V (replacing the Windows one): text, files and
  images copied in any app, newest first, with search, pinning (Ctrl + P),
  removal (Delete), Enter to paste into the app that was in front and
  Shift + Enter to copy only. Also reachable from the launcher's Clipboard
  chip and the `v:` prefix. Content that password managers mark as private
  is skipped. Text and files can be kept across restarts; images stay in
  memory. Configured in `[clipboard]`.
- Radial file converter: drag files with Ctrl held and a glass ring opens
  under the pointer with the formats they can become. Images convert to PNG,
  JPG, BMP, TIFF and multi-size ICO, or join into one PDF (photos are turned
  upright from their EXIF orientation); audio converts to MP3, M4A, WAV and
  FLAC; video converts to MP4 and WMV or has its audio extracted. Results go
  next to the originals without overwriting anything, and the dynamic island
  reports them (click shows the file in Explorer). Dropping in the middle or
  leaving the ring cancels. Configured in `[converter]`.
- Widgets panel, opened with Win + W (replacing the Windows widgets) or the
  button at the left of the top bar: current weather from Open-Meteo for a
  city typed in the panel, a pomodoro timer (focus, short and long breaks,
  sessions counted per day, notices in the dynamic island, countdown in the
  top bar), a task list, a quick note and a three-column kanban board.
  Everything is saved to `%APPDATA%\Lunar\widgets.toml`. Configured in
  `[widgets]`.
- Dock labels: the app name appears beside the icon under the cursor, on
  the side away from the screen edge. Running apps and unnamed pinned apps
  use the program's own description. `dock.labels` turns it off.
- Dock appearance options, all live-reloaded: `scale` (whole dock size),
  `mode` (`floating` or `attached` to the screen edge), `shape` (`pill`,
  `rounded`, `square`), `stretch` (glass along the whole edge), `divider`,
  and `autohide` with `autohide_delay_ms`. None of them costs anything at
  rest: animations run only while something moves.
- Window previews: hovering a dock icon whose app has windows shows a live
  thumbnail (drawn by DWM) and the title of each, above or beside the icon.
  Click one to switch to it, or the × on the hovered card to close it.
  While open, the panel switches apps only after the pointer rests 300 ms
  on another icon, so crossing icons on the way to it does not. Optional
  middle-click close (`dock.preview_middle_click_close`, off) needs the
  pointer to rest on the card first. `dock.previews` and
  `dock.preview_delay_ms` configure it.
- Dock highlight styles: `dock.highlight` picks `magnify` (default),
  `lift`, `glow` or `none`.
- Dock drag and drop: drag an icon to reorder the pinned apps, drag a
  running app into the pinned group to pin it there, or pull a pinned icon
  away from the dock (it fades) and let go to unpin it. Programs, shortcuts
  or any file or folder dragged from Explorer onto the dock are pinned where
  the gap opens. The order is saved to `config.toml`.
- Launcher hotkey: `launcher.hotkey` (for example `"Alt+Space"`) opens the
  launcher besides the Windows key.
- Launcher web search: the last row searches the web for the typed text
  (`w:` searches only the web). The address is set with
  `launcher.search_url`; only http and https addresses are used.
- Launcher recent files: with an empty search box, the files and folders
  opened recently in any app (Windows' Recent items) follow the most used
  apps, and they rank higher while typing. `launcher.recent_files` turns it
  off.
- English and Portuguese (Brazil) interface, following the Windows language or
  set with `shell.language`.

### Changed

- Every menu of the Start menu, and the power menu of the dock's Windows button, is drawn like Lunar's other menus, with icons, and opens over its button instead of on it.
- Panels open from the item that was clicked and fade out when they close, with three durations for the whole shell (`[dock] animation_ms` stays for the dock). Nothing moves when Windows' animation effects are off.
- The top bar's items light up under the mouse and say what they are, and the volume icon follows the level.
- The CPU and memory numbers have a fixed width, so the bar no longer moves as they change.
- One scale of text sizes, tones and corner radii for every surface, with smooth corners. Secondary text in the light theme is darker (at least 4.5:1 against the glass), and text on the accent color is white or dark, whichever reads better.
- The dock's name labels follow the light or dark theme, the divider has room of its own, and a closed app's icon shrinks away instead of vanishing.
- The date in the Orbit Start menu is short, and its empty letters are dimmed.
- "Do Not Disturb" is "Não perturbe" everywhere in Portuguese.
- The brightness left the top bar: it is in the control center, and existing settings lose the `brightness` item once. It can be added again in Settings > Top bar.
- The media card's pin is a button that is always there: it lights up under the mouse, says what a click does, fills with the accent while the card is pinned, and one click pins or releases it. Double-clicking the card still does the same.
- The top bar shows other apps' tray icons by default (`[topbar] tray_icons = true`), now that they are read from Explorer's tray and clicks reach the apps. Turn it off in Settings > Top bar and island.

### Fixed

- The dock and the top bar could stay black after signing in, when Windows had not really restarted (signing out and in, or shutting down with Fast Startup): the fix for a black bar only counted the time since the PC started. Lunar now goes by the time since sign-in, and starts once more 35 seconds after it, so both windows are created again once Windows draws glass properly.
- The label under a top bar item (the full date under the clock, for example) could stay on the screen after the mouse left, and did so for every item once the mouse had left the bar while one of its menus was open. It now always goes away with the mouse, and so does the light behind the item.
- A log that reaches 1 MB is kept as `ui.old.log` (or `supervisor.old.log`, `screensaver.old.log`) instead of being deleted, so the hours before are still there for a report.
- The top bar's tray could lose every app and stay empty even after Lunar started again: Windows 10 can leave its own taskbar in a higher window layer (seen while a game's installer opened), where Lunar no longer found it. Lunar now finds it in any layer, and keeps the icons up to date with the CPU, memory and brightness figures off too.
- Lunar keeps out of the way while the PC is locked: the dock and the bar hide, shortcuts and clicks are all left to the lock screen, and no window is brought to the front.
- The top bar's tips no longer show over an open panel, nor the dock's names over the Start menu.
- The moon in the notification center says what it does under the mouse.
- A song without artwork shows a note in its place on the island instead of an empty square.
- The media card names a browser opened with a profile of its own ("Microsoft Edge" instead of "msedge").
- The top bar was often all black after a restart, until Lunar was turned off and on (Win + Esc): created a second after Explorer started, its glass never got the picture behind it. Started at sign-in, Lunar now creates the bar's window again 15 seconds later, and gives every glass a new backdrop then and after a minute.
- The dock and the top bar hide under the lock screen again. A test build left them above it, and Win + L could leave the PC stuck on the lock picture.
- The dock and the top bar no longer hide when Windows' own touch keyboard or emoji panel, or the Start and Search hosts, take the foreground: Lunar took their invisible full-screen windows for a full-screen app. The top bar keeps the last app's name while they are in front, instead of "textinputhost".
- Long lines of synced lyrics were cut with an ellipsis in the media card. They now wrap and show whole, and the card is as tall as the song's longest lines need, so it does not change size while the song plays.
- The dock's first button said "Power" under the mouse while a click opened the Start menu. It now says "Start menu", and "Power" only when it opens the power options.
- An app pinned to the dock from the Start menu, such as Visual Studio Code or Discord, got a second icon while it was open. Lunar now finds the program behind each pin, so any app and its windows share one icon, also after the app updates itself into a new folder.
- Dock badges of an app pinned from the Start menu could count another app's notifications when both ids start with the same company name.
- A click on a notification, in the island or in the notification center, leads to what it is about: the browser tab, the conversation or the page, as Windows' own banner does. Before, Lunar only opened the app again, which gave browsers a new window. An app that gives Windows no way to pass the click on has its open window brought forward instead.
- Lyrics: when LRCLIB's exact record has no timing, a timed record of the same song and length is used if there is one; search results about other songs are left out; and lyrics saved without timing are asked for again after three days.
- On Windows 10 the volume showed twice, in the island and in Windows' own indicator. Lunar now keeps Windows' one hidden and gives it back when it exits.
- The island follows the volume of the new device when headphones or a speaker become the default output.
- The brightness item showed nothing on laptops: Windows refused Lunar's request for the built-in screen's brightness. The log now says once whether a screen reports its brightness.
- The top bar's app name shows the name the Start menu uses: Store apps such as Calculator no longer read "Application Frame Host", and File Explorer no longer reads "Windows Explorer".
- The Start menu's profile picture and the Photos widget showed the icon of the file's type instead of the picture when Windows gave no thumbnail for it. Lunar now reads the picture itself, and a chosen photo that cannot be read leaves the Windows account picture.
- A video wallpaper follows its fit (fill, fit, stretch, center) while paused too, such as on battery or with Windows' animations off; it always showed whole, with bars.
- The date on the top bar follows Lunar's language when it differs from Windows' language.
- With "Only the island shows notifications" on, apps Lunar had silenced before whose Windows banners came back stayed unsilenced, so their notifications showed twice; they are silenced again at start.
- Turning Lunar off could skip its clean-up (hooks, tray host, the hidden taskbar) and crash on the way out, so the supervisor started it again; the clean-up now always runs.
- Putting back Windows' notification banners counted apps whose setting was already gone as failures and tried them again at every start.
- Media on the island stopped for the whole session when Lunar started before Windows' media service right after sign-in; Lunar now tries again for a few minutes.
- The installer and Lunar's settings now make one sign-in start between them (a logon task, or the Run key where tasks are not allowed) instead of both; uninstalling removes it only when it starts that install, and keeps the logs.
- The release workflow failed to build the portable zip when the Rust cache brought back an earlier run's folder.
- Settings: the items of a top bar part take a line of their own under its name, so a long list no longer covers the name.
- The notification count sits on the bell's corner as a badge, so the items beside it no longer move when it appears or goes.
- Memory no longer creeps up with use: the notification center, the tray icons panel and every menu let go of their images when they close, memory is handed back once all panels are closed and every few minutes, and the log records Lunar's memory use every 5 minutes.
- "Clear all" in the notification center removes every notification for good; before, they came back as soon as the panel closed.
- Clicking an administrator confirmation (UAC) or a program run as administrator on the dock now brings it to the front: when Windows refuses the plain switch, Lunar tries the Alt + Tab switch and then an Alt tap.
- The top bar and the dock come back by themselves when "minimize all" (Win + M) or another app minimizes them; before, they stayed parked in a corner while their space stayed reserved. Both are also put back where they belong if something moves them.
- The settings window no longer runs past the bottom of the screen: it fits the free area and its rows scroll with the mouse wheel, with a thin scrollbar.
- The brightness item hides while no screen lets Lunar read its brightness (a monitor without DDC/CI) and comes back with one that does, instead of showing a dash.
- Top bar icons share one size and one middle line: each is centered by what it draws, not by its font's line, so Wi-Fi no longer sits lower than the volume beside it. Text is centered by its capitals and digits.
- Maximized windows covered the top bar (and could cover the dock) while the tray icons were on: the space Lunar reserves went to its own tray host instead of Explorer. Lunar's AppBar calls now always reach Explorer, and the top bar checks every 3 seconds that the space is still reserved and reserves it again if not.
- Dock: the name pill of an icon at either end (such as "Energia" over the Windows button) is no longer cut off at the dock's edge; the hovered dock leaves room for it and keeps it inside.
- Dock previews and window lists leave out see-through overlays (click-through or never focused windows, such as an app's screen-sharing frame), so Claude no longer shows a second, blank window while its screen control is on.
- A see-through overlay that covers the screen (an app's screen-sharing or recording frame: click-through, never focused, or a tool window) no longer counts as a full-screen app, which hid the dock, top bar and island and flipped game mode on and off. The top bar also shows itself again if anything else hid it.
- Widgets panel: its glass background follows the panel's height at once, so the gallery or a removed page no longer shows widgets past the glass, straight on the wallpaper.
- Top bar tray (experimental): the icons are read from Explorer's tray, which gets every call first and keeps the full list with the message a click sends, shortly after apps change them and every 2 seconds. Icons added before Lunar started, and apps such as Claude and ChatGPT that remove and re-add theirs, now show and respond to clicks. Lunar keeps its own copy of each icon, so it still draws after the app frees its own.
- Apps pinned from "All apps" that are packaged, such as Claude and ChatGPT, are one dock item with their open windows, matched by AppUserModelID or package, instead of a pin plus a second running item. Their icon drops the wide transparent margin Store logos carry, so it is as big as other app icons. A Store logo that is a filled tile of its own (Claude's orange square) is cut out of the accent-colored plate Windows 10 puts behind it, whatever its size, and a web app's window groups under its own pin before the browser's.
- With the dock on a side of the screen, the widgets panel opens beside
  it instead of over it.
- Lunar's settings window is an ordinary window again: Show desktop
  (`Win + D`) minimizes it, and on small screens it no longer stays above
  the dock.
- The Windows taskbar stayed visible when the PC clock moved back after
  Explorer started (time sync at boot): Explorer looked newer than "now",
  so Lunar waited forever. The wait now also uses a clock that never jumps.
- The bell and the clock open the notification center through
  `ms-actioncenter:`, with the key chord only as a fallback.
- The Bluetooth tile keeps its arrow while Bluetooth is off, so paired
  devices and "Add a device" are still reachable; the wired subtitle is
  short enough to fit ("Via cabo").
- The top bar's bell and clock open the Action Center on Windows 10 (Win+A);
  Win+N, used before, only exists on Windows 11. The Wi-Fi tile says when
  the PC is online through a cable.
- Control center: when Windows' privacy settings keep apps from the radios,
  the Wi-Fi and Bluetooth tiles say so ("Allow in Settings") and open that
  settings page, instead of "Unavailable".
- Sign-in: Lunar waits until Explorer has finished setting up its taskbar
  (10 s after Explorer starts) before hiding it. Hiding it earlier could
  make Explorer crash, leaving a black desktop. The supervisor now starts
  Explorer again if it ends and Windows does not bring it back (not while
  signing out).
- When Lunar starts before Explorer (at sign-in), the top bar reserves its
  space once Explorer is up, so maximized windows no longer slide under it
  and hide their title bar buttons. The smoke test covers this start order.
- Started at sign-in before Explorer, Lunar now hides the Windows taskbar
  the moment it appears instead of up to two seconds later.
- Packaged apps that run inside Application Frame Host, such as Settings,
  show their own icon and name on the dock.
- The live wallpaper uses even less: it pauses while the PC is locked or
  a UAC prompt is in front, on battery (new `pause_on_battery`, on by
  default) and when several windows together hide the desktop, not only
  a maximized one; videos in VP9, AV1 or HEVC are re-encoded to H.264,
  which every GPU decodes in hardware.
- The live wallpaper runs in a process of its own: turning it off gives
  all of its memory back (Media Foundation and the decoded frames stay
  out of the shell), and the Task Manager shows its cost apart.
- A video wallpaper hidden for more than 10 seconds (a game, a maximized
  window, the lock screen) gives its decoder and frames back (about 10 MB
  left instead of 180), and when the desktop shows again it goes on from
  where it was.
- The light copy of a wallpaper video works while the video plays: it
  opens the video sharing it with the player, which the transcoder's own
  file access did not. It is also smaller (about 2.5 Mbps at 1080p30
  instead of 4.4), as a wallpaper needs no more.
- The title of a window preview stops before its close button.
- The aurora and gradient wallpapers move 12 times a second instead of
  60, a fifth of the work for the system compositor.
- A video's sound track is dropped by the light copy (a muted track is
  still decoded), fewer frames are queued ahead, and a light copy the
  hardware encoder refuses is made by the software encoder.
- The light copy of a wallpaper video is made in a separate, short-lived
  process at idle priority, so the encoder's memory is given back as soon
  as the copy is ready instead of staying in Lunar.
- Ctrl+Esc opens Lunar's Start menu (or the launcher) like the Windows
  key, instead of the Windows Start menu, when Lunar takes the key.
- Rounded panels (Start, launcher, widgets, control center, settings)
  have glass corners that match their window shape on scaled displays
  (125%, 150%, ...), where the corners looked cut.
- With Lunar's own centered dock, the Start menu is centered on the dock
  (it still grows out of the Windows button) instead of sitting off
  center over the button.
- "Close window" in the dock menu and the X of a window preview close
  windows the way their own X does (`SC_CLOSE`), which apps that ignored
  a bare close message also follow.
- When an installer asks running apps to close (Windows Restart Manager,
  for example while another app updates), Lunar gives the taskbar back,
  then starts again by itself a few seconds later instead of staying
  closed until the next sign-in.
- The settings window no longer flashes a black frame when it opens.
- The dock's power and context menus no longer open over the hovered
  icon's name.
- Tray icons whose protocol version Lunar never saw (they were first seen
  in a change) now also get the version 4 click events, which newer apps
  need to open their menus; each click is logged with its target.
- Store app icons on Windows 10 (Settings, Calculator, Photos, ...) no
  longer show as a tiny logo on a colored square in the Start menu, the
  launcher and the dock: the logo is cropped out of its tile, sharp.
- Closing the Start menu or the launcher gives back the memory their
  images used (the renderer's caches are trimmed and the heap compacted).
- Windows' "Transparency effects" off now makes every surface solid with
  any theme, not only with "Integrated with Windows".
- Tray icons: the host asks apps to add their icons again once it is the
  tray they find, and Explorer's own icons (volume, network), which repeat
  Lunar's controls, are left out.
- Tray icons: apps that had already added their icon to Explorer's tray
  only send changes to Lunar's host; a change that carries an icon for an
  unknown entry now adds it.

- Glass strength and color changes reach every panel at once (settings,
  widgets and others kept the old tint until Lunar restarted), and a weak
  glass setting keeps a minimum tint so text stays readable over a light
  wallpaper.
- The dock's animations no longer freeze after a menu: a frame tick that
  arrived while a menu was open was lost, and the frame clock waited for
  its answer forever, so the dock only moved on other events (found on a
  Windows 10 PC: the dock froze half hidden under the settings window).
- The dock glides away and back on a fixed 220 ms ease-in-out instead of
  lunging on the first frame: an animation starting from rest no longer
  counts the idle time as its first step (measured frame by frame on a
  Windows 10 PC: a 44 px jump, now gone).
- Dock animations run at the display's refresh rate on a still screen.
  The frame clock waited on `DwmFlush`, which on a real Windows 10 PC
  returned about once a second while nothing else moved, so the dock slid
  away in visible steps (recorded frame by frame).
- The dock's glass is no longer clipped to a square while it shrinks back
  from magnification.
- The dock steps aside at once when the settings window opens over it.
- Game mode no longer starts for a maximized window that Windows reports
  as "busy" while the native taskbar is hidden.
- Settings: section names fit the sidebar on Windows 10, where plain
  Segoe UI is wider than Segoe UI Variable (found on a real Windows 10 PC).
- The dock's right-click menu follows dark mode instead of staying light.
- The dock steps aside while the settings window covers it (with "Hide
  when a window covers it"), like it does for other apps' windows.
- Lunar's own notices in the island show Lunar's icon instead of an empty
  square.
- The settings window opens clear of the dock; on a screen too short for
  that (such as 1024 x 768) it goes above the dock instead of under it, so
  its footer links stay visible. Found in the CI screenshots.
- Lyrics: a lookup that failed because the PC was offline (or LRCLIB was
  busy) is no longer remembered as "not found" for the session; the next
  time the card opens it asks again.
- Windows 10: text asked for in Segoe UI Variable (Windows 11 only) now
  falls back to Segoe UI explicitly instead of whatever DirectWrite picks.
- Text-colored line art (equalizer bars, sliders, progress bars, dock dots,
  launcher pills) follows light and dark mode live, without a restart.
- The log records the Windows version and build at startup.
- Auto-hide no longer flickers when the pointer rests on the screen edge
  under a revealed dock: the edge band counts as part of the dock.
- The dock divider is easier to see on light and busy wallpapers.
- Previews of minimized windows are dimmed, since Windows only offers their
  last frame.
- Esc or switching windows (Alt+Tab) during a dock drag cancels it, and
  the button release that follows is not taken as a click.
- A pin made from a shortcut (`.lnk`) matches the program the shortcut
  starts, so its windows show under the pin instead of as a second icon.
- Dock magnification is smooth and consistent with a fast pointer: plate
  and icons now move from one layout per display frame, instead of
  separate animations that left the plate grown while the icons were not.
  Growth waits for the widened input region, so the first frames of an
  entry no longer clip the icons.
- A pinned Windows stub such as `C:\Windows\System32\notepad.exe` now
  matches the packaged app it starts (Notepad, Paint), so clicking the pin
  focuses the open window instead of starting a new one, and no second
  icon appears.
- Win + V and Win + W no longer also count as a lone Windows key tap when
  the letter is released first, which opened the launcher over (and closed)
  the clipboard history or the widgets. The hook's decisions now live in
  `lunar_core::winkey` with unit tests for each key order.
- The Windows key, Win + V and Win + W now work over remote access tools
  (RDP, AnyDesk), which deliver every key as injected input; only the keys
  Lunar sends itself are ignored by the keyboard hook.
- A notification arriving while Lunar was still starting could be skipped;
  only notifications created before Lunar started are now ignored.
- Notifications whose sender has no listener logo now show the app's shell
  icon instead of an empty square.
- At rest, the dock's input area now matches the glass plate exactly, so
  clicks just beside the dock reach the windows below; it still grows with
  the plate while hovered.
- Clicking the island artwork now restores and focuses a minimized player,
  including Store apps such as Media Player.
- The island card shows the app's localized name (for example "Reprodutor
  Multimídia") instead of its internal id.
- The launcher could stay open after a click outside it; it now closes when
  another window takes the focus or when the dock or top bar is clicked.
- Launcher ranking: exact and word-start matches now beat scattered fuzzy
  ones (`wifi` finds Wi-Fi before Firewall), accents and punctuation are
  ignored, translated apps are also found by their technical name (`note`
  finds Bloco de Notas), and files only match when they contain the text as
  typed.
- Icons could stay magnified after the mouse left the dock; the cursor is now
  also checked while the dock is hovered.
- The ends of the glass plate could be cut off while moving across icons; the
  input region now always covers the largest size the plate can reach.
- The dock could end up behind other windows; it re-asserts its topmost
  position whenever the foreground window changes.
- The native taskbar could pop up when the mouse touched the screen edge; it is
  now hidden again the moment Explorer shows it.
- A hidden dock now comes back when files are dragged to the screen edge, and hides again after they leave or are dropped; before, it only answered to the mouse without files.

### Changed

- Every exit path is logged: Quit in the dock menu, the emergency hotkey, a
  close sent by another program, and Windows sign-out or shutdown (which
  now also restores the native taskbar).
- Faster file search in the launcher: a literal prefilter over pre-folded
  names, narrowed from the previous result while the query grows, and a
  short typing debounce on large indexes.
- The file index stores each folder path once, and closing the launcher
  frees its results, row images, file-type icons and clipboard thumbnails.
- Lower memory use: the launcher's file index stores paths in one compact
  buffer, and clipboard history keeps image data within a fixed budget
  (48 MB), dropping the oldest unpinned images first.
- The top bar shows the date and time on the right, leaving the center to the
  dynamic island.
- The `lunar-dock` app is now `lunar-ui` and hosts the dock, the top bar and
  the launcher in one process.
- `shell.win_key` defaults to `launcher`.
- The dock floats over windows by default (`dock.reserve_space = false`), so
  maximized windows reach the bottom of the screen, like macOS.
- Settings files carry a `version` and are migrated at startup, so files
  written by older builds pick up the new defaults above.

- The dock hides while a full-screen app (game, video, F11 browser) is in the
  foreground and comes back when it leaves. Maximized windows do not count.
