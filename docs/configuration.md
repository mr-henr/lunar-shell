# Configuration

Lunar reads `%APPDATA%\Lunar\config.toml`. The file is created with defaults
on first run and reloaded automatically when it changes. Missing keys use their
defaults and out-of-range values are clamped, so a partial file is fine.

Most options can also be changed in the **settings window**: right-click the
dock and choose *Settings…*, or search "Lunar settings" in the launcher.
Type in the window to search every option, in English or Portuguese. An
option with no effect right now is dimmed and says what to change first, and
the arrow beside a changed one puts its default back.
Each change is saved to this file at once and applied live. Options that
take free text (paths, colors, lists, hotkeys) stay in the file, which the
window opens.

The top-level `version` key records the settings format. Files written by
older builds are migrated once at startup and saved again; for example,
version 1 files get `dock.reserve_space = false` and `shell.win_key =
"launcher"`, the new defaults, and files before version 5 lose the
`brightness` item of the bar.

## `[shell]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `start_with_windows` | bool | `false` | Start Lunar when you sign in to Windows. Lunar registers a Task Scheduler task, "Lunar Shell", that runs at your sign-in with no delay, so the Windows taskbar does not show first; where tasks are not allowed it falls back to the `LunarShell` value of the current user's `Run` key (which the installer's "Start with Windows" option writes, and which Windows starts a few seconds later). The setting always shows whether either is in place |
| `hide_taskbar` | bool | `true` | Hide the native taskbar while Lunar runs. Windows opens its Win+P menu (how to use more than one screen) from the taskbar, so while it is hidden Lunar answers Win+P with its own menu: PC screen only, Duplicate, Extend or Second screen only, with a check on the mode in use |
| `win_key` | `"launcher"` \| `"menu"` \| `"start"` \| `"none"` | `"launcher"` | What tapping the Windows key does: open the Lunar launcher, the Lunar Start menu (see `[start]`), the native Start menu, or nothing. With `"menu"` the dock's Windows button opens the Lunar Start menu as well. `Win + <key>` shortcuts always keep working |
| `alt_tab` | bool | `true` | Alt + Tab opens Lunar's window switcher instead of Windows' one. Windows' switcher still answers while a window run as administrator is in front (Windows keeps its keys from Lunar) and while a Lunar menu is open. Ctrl + Alt + Tab stays with Windows |
| `win_tab` | bool | `true` | Win + Tab opens Lunar's task view instead of Windows' one: the open windows, by last use, and a button for each virtual desktop. Click a desktop to go to it, or "New desktop" to make one; the cross on a desktop's button closes it, and a middle click or Delete closes the chosen window or desktop (its windows go to the one beside it). Windows gives other programs no way to move windows between desktops, so for that turn this off; the three-finger touchpad gesture also still opens Windows' own |
| `snap` | bool | `true` | Lunar snaps windows instead of Windows: drag one to the left or right edge for half the screen, to a corner for a quarter, to the top to maximize; a pane of glass shows where it will go. Win + arrows do the same (Win + Down restores, then minimizes). The other windows are then offered for the empty part. A window dragged away gets its earlier size back. Windows' own settings are respected: with snapping, or the suggestion of windows beside it, turned off in Settings > System > Multitasking, Lunar does not do it either. A window run as administrator cannot be moved by Lunar: Win + arrows on it are still Windows' own, and dragging it does not snap |
| `win_r` | bool | `true` | Win + R opens Lunar's run box instead of Windows' one. It runs programs with arguments, folders, documents, `shell:` places and web addresses, expands `%VARIABLES%` and starts programs in your user folder. Ctrl + Shift + Enter runs as administrator, Tab writes the selected command to change it, Delete forgets it. The last 26 commands that worked are kept on this PC, in `%LOCALAPPDATA%\Lunar\run_history.toml` |
| `win_x` | bool | `true` | Win + X opens Lunar's quick menu instead of Windows' one: Device Manager, Disk Management, a terminal (Windows Terminal when installed, else PowerShell), Task Manager, the power options and the other quick links |
| `desktop_menu` | bool | `true` | A right click on the empty desktop opens Lunar's menu instead of Windows' one: icon size, arrangement and order, refresh, paste, new folder or text document, terminal, display settings, personalization and Lunar's settings. "More options (Windows)" opens Windows' own, with what other programs add to it. Icons and the keyboard's menu key keep Windows' menu |
| `language` | `"auto"` \| `"en"` \| `"pt-BR"` | `"auto"` | Interface language. `auto` follows the Windows display language |
| `display` | integer | `0` | Monitor for the dock, top bar and island. `0` is the primary monitor; `1`, `2`, ... count monitors from left to right (then top to bottom), so when the primary monitor is the leftmost, `1` is the primary too and `2` is the one to its right. A monitor that is not connected falls back to the primary one |
| `respect_do_not_disturb` | bool | `true` | Hold notifications from other apps in the island while Windows' Do Not Disturb, presentation mode or a full-screen game is on. They stay in the Windows notification center. Lunar's own notices (a finished conversion, a timer) still show. Do Not Disturb is detected on Windows 11; on Windows 10, Focus Assist is detected only through its full-screen and presentation rules |
| `game_mode` | bool | `true` | While a full-screen game (or another full-screen app) is in front, Lunar lowers its CPU priority and asks Windows to run it in efficiency mode (EcoQoS). Its surfaces are already hidden and the wallpaper paused meanwhile |
| `renderer` | string | `"software"` | What draws text and icons: `"software"` (Windows' WARP rasterizer) or `"gpu"` (the graphics driver). Some drivers load a large shader compiler into Lunar's process (about 70 MB with Intel's): on a Windows 10 PC with Intel Iris Xe, private memory was 18 MB with `"software"` and 94 MB with `"gpu"`, for about the same CPU. Applies at the next start |

## `[theme]`

Look shared by every surface. Changes apply live.

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `look` | `"classic"` \| `"luar"` \| `"eclipse"` | `"classic"` | | Visual style of every surface. `classic` is glass lit from above, in the accent color. `luar` (Moonlight) is dark glass with moonlight coming from the right, a textured moon in today's phase as the dock's button and the moon's own pale color as the accent. `eclipse` is black glass where whatever is on or chosen wears a ring of light in the accent color. Both lunar styles are always dark; `tint`, `glass`, `solid` and a chosen `accent` still apply over them, and a high contrast theme goes back to `classic` |
| `accent` | `"auto"` \| `"wallpaper"` \| `"#RRGGBB"` | `"auto"` | | Accent for toggles, sliders, the converter's hover and the kanban "doing" column. `auto` follows the Windows accent color (very dark accents are lifted for contrast), or is the moon's color with `look = "luar"`. `wallpaper` takes the main lively color of the Windows desktop picture (a 48-pixel copy is read once each time the picture changes, then dropped), and falls back to the Windows accent for a picture without one, such as a black and white photo. An invalid value falls back to blue `#4C8DFF` |
| `tint` | `"default"` \| preset \| `"#RRGGBB"` | `"default"` | | Glass color for every surface. `default` keeps each surface's own `tint`; presets are `graphite`, `midnight`, `plum`, `forest` and `espresso` |
| `glass` | number | `1.0` | 0.2 to 2.0 | Glass tint strength for every surface: lower is clearer, higher is more solid. Multiplies each surface's own `tint_opacity`. The blur itself comes from Windows and does not change |
| `solid` | bool | `false` | | Solid surfaces instead of glass, for PCs where the blur behind the panels shows black |
| `follow_windows` | bool | `false` | | *Integrated with Windows*: light or dark glass and text follow the Windows app mode, the accent follows the system accent and turning transparency effects off makes the glass solid. Overrides `accent`, `tint` and `glass` while on; follows changes live |

Whatever `follow_windows` says, Lunar always respects two Windows settings:
when **animation effects** are off (Settings > Accessibility > Visual
effects, or *Animate controls and elements inside windows* in Performance
Options) nothing in Lunar animates and the live wallpaper holds a still
frame; a **high contrast** theme makes every glass surface opaque. Glass
also turns solid on its own while **battery saver** is on and in a
**remote desktop** session, where Windows stops blurring behind windows
and the glass would show black.

## `[wallpaper]`

Live wallpaper behind the desktop icons. Off by default.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Show the live wallpaper |
| `style` | `"video"` \| `"aurora"` \| `"gradient"` \| `"moon"` \| `"eclipse"` | `"video"` | `video` plays `video`; `aurora` shows soft color clouds drifting slowly; `gradient` a slowly turning two-color gradient. The animated styles take their colors from the accent and run entirely in the system compositor. `moon` and `eclipse` are still pictures made for the lunar looks, cropped to fill the monitor; they cost nothing once drawn |
| `speed` | number | `1.0` | Speed of the animated styles, 0.25 to 4.0 |
| `video` | string | `""` | Full path to a video file (MP4, MKV, WebM, anything Windows plays). It loops, muted, decoded by the GPU |
| `fit` | `"fill"` \| `"fit"` \| `"stretch"` \| `"center"` | `"fill"` | Fill crops to cover the monitor, fit shows the whole video, stretch ignores the aspect ratio, center keeps the original size |
| `pause_when_covered` | bool | `true` | Pause while windows hide the desktop on that monitor: a maximized or full-screen window, or several windows that together leave less than 5% of it in sight |
| `pause_on_battery` | bool | `true` | Pause whenever the PC runs on battery |
| `pause_on_battery_saver` | bool | `true` | Pause while the Windows battery saver is on (or the battery is at 20% or less) |
| `optimize` | bool | `true` | When the video is larger than the monitor, above 30 fps or in another codec than H.264 (VP9, AV1 and HEVC may be decoded by the CPU on some PCs), re-encode it once in the background (H.264, scaled to cover the monitor, at most 30 fps, no audio) and play that light copy. The original plays until the copy is ready. One copy is kept in `%LOCALAPPDATA%\Lunar\wallpapers` |

The wallpaper runs in a process of its own (a second `lunar-ui.exe`,
started with `--wallpaper`), so the Task Manager shows its cost apart and
turning it off gives all of its memory back. The animated styles move
12 times a second, which looks the same for such slow motion and costs
the system compositor a fifth of 60.

A video hidden for more than 10 seconds (PC locked, or windows over the
whole desktop) also lets its decoder and frames go, so its memory is
given back; it comes back in under half a second when the desktop shows.

The wallpaper always pauses while the PC is locked or a UAC prompt is in
front, while a full-screen game runs, and when Windows' animation effects
are off. A paused video costs no CPU or GPU time.

The wallpaper uses the monitor chosen in `[shell] display`. When it is
turned off or Lunar quits, the normal Windows wallpaper is repainted.

## `[screensaver]`

Lunar's screen saver, in the place of Windows' own. Off by default.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Register Lunar's screen saver in Windows. Turning it off puts back the one that was there |
| `style` | `"eclipse"` \| `"orbit"` \| `"horizon"` | `"eclipse"` | `eclipse`: the moon crosses the sun in ten minutes, with the corona at totality; `orbit`: the clock with a small moon going around it once a minute; `horizon`: the Earth rising over the moon |
| `minutes` | integer | `5` | Minutes without mouse or keyboard before it shows, 1 to 60. It only shows when Windows keeps the display on for longer than this (Windows Settings > System > Power & sleep) |
| `lock` | bool | `true` | Windows locks the PC when the screen saver closes, so it asks for the PIN or password |
| `on_battery` | bool | `false` | Draw the scene on battery too. When off, the screen is only black on battery and nothing moves |

The screen saver keeps working while Lunar is closed, since Windows opens
it. The clock follows `[topbar] clock_hours`. The scene shows on the monitor
of `[shell] display`; the others are black. With Windows' animation effects
off, the scene stands still and only the clock changes. A screen saver set
by the administrator of a company PC wins over Lunar's.

## `[lockscreen]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `picture` | `"windows"` \| `"match"` \| `"ring"` \| `"blood"` \| `"crescent"` \| `"earth"` \| `"aurora"` \| `"tide"` | `"windows"` | The picture on Windows' lock screen. `windows` changes nothing; `match` follows `[theme] look` (`tide` for `classic`, `crescent` for `luar`, `ring` for `eclipse`) |
| `straight_to_pin` | bool | `false` | Leaves out the picture before the PIN, with Win + L and when the PC starts. Turning it on or off asks for the administrator |

The clock, the notifications and the PIN over the picture are Windows' own
and cannot be changed by an app. Windows Spotlight is turned off while a
Lunar picture is in use and comes back with `windows`. A picture chosen in
Windows afterwards is left alone until this setting changes.

`straight_to_pin` is Windows' own policy "Do not display the lock screen"
(`NoLockScreen`). Microsoft documents it for the Pro, Enterprise and
Education editions; it was also seen to work on Windows 10 Home Single
Language (build 19045). No edition is refused in advance: Lunar looks at the
lock screen the next time the PC is locked; if this Windows ignores the
policy, the option is unavailable and says so. A policy set by a company or by hand is never removed by Lunar.

## `[dock]`

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `position` | `"bottom"` \| `"left"` \| `"right"` | `"bottom"` | | Screen edge |
| `scale` | number | `1.0` | 0.5 to 2.0 | Overall dock size: multiplies icon size, spacing, padding, margin and corner radius, so the whole dock grows or shrinks in proportion |
| `mode` | `"floating"` \| `"attached"` | `"floating"` | | `floating` keeps the dock `margin` away from the edge; `attached` sets it on the edge with square corners on that side |
| `shape` | `"pill"` \| `"rounded"` \| `"square"` | `"rounded"` | | Glass outline: fully round ends, corners rounded by `corner_radius`, or square |
| `stretch` | bool | `false` | | The glass spans the whole screen edge, like a taskbar; the icons stay centered |
| `layout` | string | `"lunar"` | `lunar`, `windows10`, `windows10-centered`, `windows11` | Arrangement of the icons. `lunar` is the centered dock (full width with `stretch`); the Windows ones always span the edge: `windows10` puts the Windows button and the apps at the start, `windows10-centered` the button at the start and the apps centered, `windows11` the button and the apps centered together. Combine with `mode` (floating or attached) and any `highlight` |
| `divider` | bool | `true` | | Thin line between pinned and running-only apps |
| `hide_when_covered` | bool | `true` | | Smart hiding: the dock stays on a clear desktop and slides away only while a window overlaps it (maximized, full screen, or a small window moved onto it); windows elsewhere on the screen never hide it. Touching the screen edge, also while dragging files, brings it back; it returns by itself when nothing overlaps. Screen space is not reserved while it is on |
| `autohide` | bool | `false` | | Always slide the dock off screen when the pointer leaves, even on a clear desktop; touching the screen edge, also while dragging files, brings it back. Screen space is never reserved while it is on. Takes precedence over `hide_when_covered` |
| `autohide_delay_ms` | integer | `700` | 0 to 5000 | Wait after the pointer leaves before hiding |
| `this_display_only` | bool | `false` | | Show only windows on the dock's monitor. Apps whose windows are all on other monitors leave the dock; pinned apps stay without the running dot. The dock updates when a window is dragged to another monitor |
| `power_button` | bool | `true` | A button at the start of the dock (a tile in the accent color) that opens the Lunar Start menu when `[shell] win_key = "menu"`, and otherwise the power options: lock, sign out, sleep, hibernate (where Windows allows them), restart and shut down. Its label names what it opens |
| `badges` | bool | `true` | A red count on an app's icon for its notifications in the action center. Needs notification access, like the island's notifications |
| `icon_style` | string | `"normal"` | App icons in their own colors (`normal`), in shades of the accent (`tinted`) or in grey (`mono`). The recolored icons are made once when the dock loads them |
| `icon_base` | bool | `true` | Every icon on the same rounded square, so icons of any shape line up; one that is a full square already fills it. Off shows each app's own shape |
| `trash` | bool | `true` | The Recycle Bin at the end of the dock: its icon shows whether it is empty, a click opens it, files dropped on it go to it, and its menu empties it (with Windows' confirmation) |
| `icon_size` | number | `48` | 16 to 256 | Icon size at rest, in logical pixels |
| `spacing` | number | `6` | 0 to 64 | Gap between icons |
| `padding` | number | `8` | 0 to 64 | Gap between plate edge and icons |
| `margin` | number | `8` | 0 to 128 | Distance from the screen edge |
| `previews` | bool | `true` | | Show live previews of an app's windows when hovering its icon; click one to switch to it, or the × on the hovered card to close it |
| `preview_delay_ms` | integer | `450` | | Hover time before the previews appear. While they are open, resting 300 ms on another app switches to it, so crossing icons on the way to the panel does not |
| `preview_middle_click_close` | bool | `false` | | Middle-click on a card closes its window, once the pointer has rested on that card for 0.4 s |
| `highlight` | string | `"magnify"` | `magnify`, `subtle`, `lift`, `glow`, `windows`, `none` | Effect on the icon under the cursor: `magnify` grows it and its neighbors (macOS style), `subtle` grows only it and its nearest neighbors, by a third of `magnification` (at most 1.25×), `lift` raises only that icon, `glow` slides a soft light behind it, `windows` shows a rounded plate under it and dips it while pressed (Windows taskbar style), `none` does nothing |
| `indicator` | string | `"dot"` | `dot`, `line` | Mark under a running app: `dot`, longer for the app in front; `line`, a short line, longer and in the accent color for the app in front (the Bismuth look) |
| `magnification` | number | `1.6` | 1.0 to 3.0 | Scale of the icon under the cursor with `highlight = "magnify"`; `1.0` turns it off |
| `magnify_range` | number | `2.5` | 0.5 to 8 | Icons affected on each side of the cursor |
| `corner_radius` | number | `18` | 0 to 128 | Plate corner radius |
| `tint` | string | `"#16181D"` | `#RRGGBB` | Glass tint color |
| `tint_opacity` | number | `0.45` | 0 to 1 | Tint opacity over the blur |
| `edge_light` | number | `0.35` | 0 to 1 | Brightness of the 1 px edge light |
| `reserve_space` | bool | `false` | | Keep maximized windows off the dock. By default the dock floats over windows, which fill the screen to the bottom edge |
| `animation_ms` | integer | `100` | 0 to 1000 | Animation duration; `0` disables animations |
| `labels` | bool | `true` | | Show the app name beside the icon under the cursor. Unnamed pinned apps and running apps use the program's own description (for example "Google Chrome") |

## `[topbar]`

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `enabled` | bool | `true` | | Show the top bar |
| `height` | number | `30` | 20 to 64 | Bar height in logical pixels |
| `tint` | string | `"#0E1014"` | `#RRGGBB` | Glass tint color |
| `tint_opacity` | number | `0.35` | 0 to 1 | Tint opacity over the blur |
| `edge_light` | number | `0.15` | 0 to 1 | Brightness of the edge light |
| `show_cpu` | bool | `true` | | CPU usage in the `stats` item |
| `show_ram` | bool | `true` | | Memory usage in the `stats` item |
| `show_seconds` | bool | `false` | | Seconds in the clock |
| `clock_hours` | string | `"24"` | `24`, `12` | 24-hour time, or 12-hour time with AM/PM |
| `clock_weekday` | bool | `true` | | Weekday in the clock's date |
| `clock_day` | bool | `true` | | Day of the month in the clock's date |
| `clock_month` | bool | `true` | | Month in the clock's date |
| `clock_year` | bool | `false` | | Year in the clock's date |
| `clock_long_names` | bool | `false` | | Weekday and month spelled out ("segunda-feira", "dezembro") |
| `clock_format` | string | `""` | Windows date picture | A date of your own, such as `"dddd, d 'de' MMMM"` (`d`/`dd` day, `ddd`/`dddd` weekday, `M`/`MM`/`MMM`/`MMMM` month, `yy`/`yyyy` year, text in single quotes). Replaces the four date options; with all four off and this empty, the clock shows only the time |
| `reserve_space` | bool | `true` | | Keep maximized windows below the bar |
| `stats_graph` | bool | `true` | | Small graphs of the last 24 seconds beside the CPU and memory figures |
| `background` | bool | `true` | | The bar's glass. Off: the items float over the wallpaper and windows |
| `tray_icons` | bool | `true` | | Show the apps' notification-area (tray) icons in the bar (item `tray`), read from Explorer's tray. Left and right clicks reach the app as in the native tray. Windows' own battery, network, volume and Bluetooth icons are left out (Lunar has its own) |
| `tray_drawer` | bool | `true` | | Tray icons not placed in the bar wait in a drawer: an arrow beside the tray slides it open and it closes by itself after 8 seconds without use. Right-click the arrow to put each icon in the bar, in the drawer or always hidden. Off: every icon not hidden sits in the bar |
| `tray_bar` | list | `[]` | icon keys | Tray icons always in the bar. Keys are `program.exe:id` or the icon's GUID; the arrow's menu writes them |
| `tray_hidden` | list | `[]` | icon keys | Tray icons never shown |
| `tray_reveal` | bool | `true` | | A drawer icon that changes (a new message, a finished download) shows in the bar for 6 seconds |
| `tray_items` | list | `[]` | items below except `clock` and `tray` | Lunar's own items kept in the tray drawer, behind its arrow, even with `tray_drawer` off. They need the `tray` item on the bar. Right-click an item on the bar and pick "Send to the tray" to add it here |
| `left` | list | `["widgets", "pomodoro", "stats"]` | items below | Items on the left part, from the left edge inwards |
| `center` | list | `[]` | items below | Items in the middle of the bar, left to right. While the island shows what is playing they sit right beside it, so a centered clock and the music read as one group. With the clock among them the island goes around it instead and nothing moves (`[island] around_clock`) |
| `right` | list | `["eject", "tray", "clock", "battery", "quick", "notifications"]` | items below | Items on the right part, left to right (the last one sits at the right edge) |
| `clock_with` | list | `[]` | items below except `clock` and `tray` | Items joined to the clock: they show right after the time, as one group with it, wherever the clock is. Each keeps its own click |
| `clock_with_hover` | bool | `false` | | Show the items joined to the clock only while the mouse is over it; the rest of the time only the time shows |

Top bar items, each usable once across `left`, `center`, `right`,
`clock_with` and `tray_items` (a repeat is dropped: the first list in this
order wins);
an item left out of every list is hidden:

| Item | Shows | Click |
| --- | --- | --- |
| `widgets` | Widgets button, when widgets are on | Opens the widgets panel |
| `pomodoro` | The focus timer, only while it runs | Opens the widgets panel |
| `stats` | CPU and memory use (`show_cpu`, `show_ram`) | Opens Task Manager |
| `disk` | Use of the system drive, such as `C: 83%` | Opens This PC |
| `tray` | Other apps' tray icons (`tray_icons`) | Reaches the app |
| `clock` | Date and time | Widgets with the calendar (the notification list when widgets are off) |
| `quick` | The connection in use (cable, Wi-Fi with its signal, a warning without internet) and volume | Lunar control center |
| `notifications` | Bell, with the number of waiting notifications (a moon during Do Not Disturb) | Lunar's notification list |
| `battery` | The laptop's battery as a moon, with its percentage: the lit part is the charge, lit from the right with a satellite while plugged in (going around while it charges), from the left on battery, red at 20% or less. Hidden on PCs without a battery | Opens a menu with the charge, the time left, the power modes (High performance, Performance, Balanced, Power saver) and the PC maker's plans, if any |
| `brightness` | Not on the bar by default. Screen brightness, on laptops and DDC/CI monitors (read every 30 s); hidden while no screen reports it | Lunar control center; scroll to change by 5% |
| `weather` | The weather where you are (emoji and temperature), from the Weather widget's place | Opens the widgets panel |
| `agenda` | The calendar event under way ("Agora: Almoço") or the next one within 12 hours ("15:30 Reunião"), from the Agenda widget's calendar | Opens the widgets panel |
| `clipboard` | Clipboard icon | The newest copied texts; a pick copies it again |
| `focused` | The name of the app in front | Minimize or close its window |
| `clocks` | The World clocks widget's cities with their time ("Lisboa 20:54") | Opens the widgets panel |
| `eject` | USB icon, only while a device that needs a safe removal is connected | Lists the devices with their drive letters; a pick removes one safely |

Settings > Top bar arranges both lists: click an item to move it
left or right (past the inner end it crosses to the other part), send it to
the other side, join it to the clock, send it to the tray or remove it; **+** adds the items not
on the bar. A preview above the lists draws the bar as they place it, and
each change is saved and applied at once.

By default the date and time sit on the right, next to the network and volume
icons; the center always stays free for the dynamic island. Clicking the stats opens Task
Manager. Clicking the bell opens Lunar's notification center: the notifications waiting
in Windows, grouped by app with the app's icon, each with its title, up to
three lines of text and how long ago it came. A click goes to what the notification is
about (see [Notification clicks](architecture.md#notification-clicks)) and clears it; the × on a notification or on a group clears it, groups
longer than three fold behind "+N more", and the header holds "Clear all" and
Lunar's Do Not Disturb. Clicking the clock opens the
widgets with the calendar. The network icon shows the
connection in use: a cable for Ethernet, Wi-Fi with its real signal, and a
warning sign when the internet does not answer. Clicking it or the volume icon
opens the Lunar control center. Its network tile names the connection
(Ethernet or the Wi-Fi network) and whether it reaches the internet; it opens
the network list, which shows the cable, Wi-Fi (turned on or off there), any
VPN, a "Sign in to network" or "No internet" warning, the networks in range
and the mobile hotspot. The icon and the tile follow changes as they happen.
**More settings** opens the native Quick Settings.

## `[island]`

The dynamic island sits at the top center (inside the top bar when it is on).
It shows what any app that reports to Windows media controls is playing
(Spotify, browsers, media players), grows into a media card with artwork and
previous, play/pause and next buttons on hover, and briefly shows the volume
when it changes. Scrolling over it changes the volume. Clicking the artwork
brings the playing app to the front.

The media card shows the artwork (a 16:9 thumbnail for videos), title,
artist, a progress bar with elapsed and remaining time (click it to seek)
and, with `lyrics`, the line being sung in bold with the next one dimmed.
The pin in the corner keeps the card open when the mouse leaves: it is filled
while the card is pinned, and one click pins or releases it. Double-clicking
an empty part of the card does the same. Pinned, the card widens by up
to 460 pixels when the song has lyrics, and shows seven rows of them beside
the controls; on screens without room for that it keeps its width. Long lines
wrap instead of being cut. The mouse wheel over that page looks ahead or
back; synced lyrics return to the line being sung after four seconds.

**Lyrics** come from [LRCLIB](https://lrclib.net), a free, community-run
database that needs no account or key. They are looked up only when the
card opens, once per song, and kept in `%LOCALAPPDATA%\Lunar\lyrics`
(a "not found" is asked again after three days). Limitations:

- Only what the player reports is sent: title, artist, album and length.
  Video titles are cleaned up ("Artist - Song (Official Video)") before
  the lookup, but uncommon titles may not match.
- Timing follows the position the player reports to Windows. Most players
  report it; a few report none, and then the card shows no progress bar
  and the lyrics cannot follow the song.
- Songs missing from LRCLIB show a message.
- Songs present only without timing show up to five lines to read. They move
  along with an estimate (how far the song is, against how long the text is),
  so no line is marked as the one being sung. The mouse wheel over the lyrics
  adjusts the position, and they go on from there; elsewhere on the card it
  still changes the volume. LRCLIB is asked again after three days, in case
  someone added the timing.
- Video subtitles are not available: Windows media controls do not expose
  them, so the card shows the thumbnail and, when LRCLIB has the song,
  its lyrics.

**Around the clock.** With `clock` in the bar's `center`, the clock keeps the
exact middle of the screen and the island goes around it (`around_clock`):

- The artwork is on the left and the waves on the right. The lit part of the
  ring is how much has played, from the top middle clockwise; it moves once a
  second and dims with the song paused. Players that give no length, such as
  a radio, light the whole ring.
- When the song changes, both sides open for 4 seconds with its title and
  artist. `names_always` keeps them open. Long names are cut before they
  reach the items beside the clock.
- The volume, the brightness and the battery take the sides for a moment,
  with an icon and a number, and the ring shows the level in another color.
- The stopwatch, the next reminder and the shelf use the sides while nothing
  plays, without a ring. With nothing going on there is only the clock.
- The media card and the notifications open below the bar and never cover the
  clock. The mouse over a side opens the card, a double-click pins it and the
  wheel changes the volume; the clock keeps its own click.

Over a full-screen app, and with the clock anywhere else, the island is the
usual pill.

**Activities.** While nothing plays, the island shows what you have under
way, side by side in one pill:

- **File shelf.** Drag files from Explorer onto the top bar ("Drop to keep
  on the shelf" shows while you hold them) and they wait there, up to 50.
  Click the shelf icon on the island to open them as a grid under it: click
  a file to open it, drag it out to drop it in a folder, an email or a chat,
  or right-click for "Show in folder", "Copy" and "Take off the shelf".
  "Copy all" puts every file on the clipboard and "Clear" empties the shelf.
  The shelf is a list of paths in `shelf.txt` beside the config (the files
  themselves stay where they were), and files that no longer exist leave it
  when Lunar starts.
- **Stopwatch.** Right-click an empty spot of the top bar and choose "Start
  stopwatch". Click it on the island to pause or resume; right-click it for
  "Restart from zero" and "Stop and hide".
- **Next reminder.** A timed reminder from the Reminders widget due in the
  next 15 minutes shows with the minutes left ("Dentist · 5 min"); a click
  opens the widgets panel at the Reminders widget with its field ready to type
  in. "New reminder" in the bar's right-click menu does the same, and adds
  the Reminders widget at the top of the tab when the panel has none.

Media and notifications take the island's place while they show, and the
activities come back afterwards.

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `enabled` | bool | `true` | | Show the island |
| `show_media` | bool | `true` | | Follow the current media session |
| `media_place` | string | `"both"` | `bar`, `widgets`, `both` | Where what is playing shows: the island on the top bar, the widgets panel's Music widget, or both. While editing the panel, Music widgets always show so they can be moved or removed |
| `around_clock` | bool | `true` | | With the clock in the middle of the top bar, the island goes around it. Off: the clock moves to the island's side while something plays |
| `names_always` | bool | `false` | | Around the clock, keep the title and the artist in sight instead of showing them for 4 seconds when the song changes |
| `show_volume` | bool | `true` | | Show the volume and a laptop screen's brightness when they change, also over full-screen apps. While on, Windows 10's own indicator stays hidden; it comes back when this is off or Lunar exits. From Windows 11 22H2 on, Windows' indicator still shows |
| `show_battery` | bool | `true` | | Show the battery for 4 seconds when the charger goes in or out, at 100%, and at 20% and 10%. A click on it opens Windows' power settings |
| `tint` | string | `"#000000"` | `#RRGGBB` | Plate color |
| `tint_opacity` | number | `0.86` | 0 to 1 | Plate opacity over the blur |
| `expanded_width` | number | `380` | 300 to 640 | Width of the media card, before the lyrics that pinning it adds |
| `volume_step` | number | `0.02` | 0.005 to 0.2 | Volume change per wheel notch |
| `lyrics` | bool | `true` | | Synced lyrics from LRCLIB in the media card (the button in the card hides them for the session) |
| `show_notifications` | bool | `true` | | Show new notifications from other apps (Windows asks once for access; older builds need the registration in the development guide) |
| `replace_banners` | bool | `false` | | Only the island shows notifications: Lunar turns off Windows' banners (the pop-up in the corner) for every app, so a notification no longer shows twice. The notifications still reach the notification center. Lunar records what it changed in `banners.txt` beside the config and puts it back when the option is turned off or Lunar exits; apps whose banners were already off stay as they were |
| `notification_seconds` | number | `5` | 1 to 30 | How long a notification stays; hovering keeps it |

## `[controls]`

The control center (the button at the right of the top bar). Under Wi-Fi
and Bluetooth sit small quick buttons, three a row. Right-click the panel
to choose them ("Quick buttons" lists each one with a check when shown)
and, over a button, to move it left or right.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `tiles` | list | `["hotspot", "airplane", "quiet"]` | The quick buttons in order: `hotspot` (mobile hotspot, its arrow shows the network and password), `airplane`, `quiet` (Lunar's Do Not Disturb), `dark_mode` (Windows' dark mode for apps and the system), `keep_awake` (keeps the PC and screen awake until turned off or Lunar quits) and `screenshot` (Windows' screen snip) |

## `[launcher]`

Right-click a result (or press the menu key on the selected one) for its
commands, as in Windows' Start: **Open**, **Run as administrator**
(programs, shortcuts and scripts; Windows asks for consent), **Open file
location**, **Pin to dock**, **Copy path** and, for apps, **Uninstall…**
(opens Windows' installed apps). An app already on the dock offers
**Unpin from dock** instead. Only the commands that fit the result are
listed.

Classic programs are found on disk through their Start menu entry, so
they get every command; Store apps have no file and get Open, Pin and
Uninstall. Windows' own tools (Disk Management, Device Manager…) count as
apps, with every command but Uninstall; Control Panel items also have no
**Run as administrator**.

After three minutes closed, the launcher lets go of its file index, app
list and icons, and reads them again in the background the next time it
opens.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `default_kinds` | list | all kinds | Kinds searched without a prefix: `"apps"`, `"settings"`, `"folders"`, `"files"`, `"calculator"`. A kind left out is still reachable with its prefix |
| `file_roots` | list of paths | user folders | Folders indexed for files and folders. Empty means Desktop, Documents, Downloads, Pictures, Music, Videos and OneDrive. `%VAR%` references are expanded |
| `exclude_dirs` | list | `node_modules`, `.git`, `target`, `AppData`, ... | Folder names skipped anywhere in the tree (case-insensitive) |
| `exclude_extensions` | list | `tmp`, `temp`, `lnk`, `ini`, `db`, `log` | File extensions skipped, without the dot |
| `max_results` | integer | `8` | Rows shown (1 to 20) |
| `max_indexed` | integer | `200000` | Upper bound on indexed files and folders, to cap memory use |
| `hotkey` | string | `""` | Extra shortcut that opens the launcher, besides the Windows key, for example `"Alt+Space"` or `"Ctrl+Shift+K"`. Modifiers: `Ctrl`, `Alt`, `Shift`, `Win`; keys: letters, digits, `F1` to `F24`, `Space`, `Tab`, `Enter`, `Insert`, `Delete`, `Home`, `End`, `PageUp`, `PageDown` and `` ` ``. A modifier is required, except for `F13` to `F24`. If Windows or another app already uses it, the log says so |
| `web_search` | bool | `true` | Offer a web search for the typed text as the last row |
| `search_url` | string | `"https://www.google.com/search?q={query}"` | Search address; `{query}` is replaced by the encoded text. Only `http` and `https` addresses are used, for example `"https://duckduckgo.com/?q={query}"` or `"https://www.bing.com/search?q={query}"` |
| `recent_files` | bool | `true` | With an empty search box, show the files and folders opened recently (from Windows' Recent items) after the most used apps; while typing, rank them higher. `exclude_dirs` and `exclude_extensions` apply here too, so with the default `AppData` exclusion files opened from there do not show up |
| `width` | number | `640` | Panel width in logical pixels |
| `tint` | string | `"#14161B"` | Glass tint color |
| `tint_opacity` | number | `0.62` | Tint opacity over the blur |
| `corner_radius` | number | `16` | Panel corner radius |

Query prefixes: `a:` apps, `s:` settings, `p:` folders, `f:` files, `v:`
clipboard history, `=` calculator, `w:` web search only, `>` run a command (as in Win + R). Example that keeps files out of normal searches and indexes a
projects folder:

```toml
[launcher]
default_kinds = ["apps", "settings", "folders", "calculator"]
file_roots = ['%USERPROFILE%\Documents', 'D:\Projects']
exclude_dirs = ["node_modules", ".git", "target", "bin", "obj"]
```

The launch history used for ranking is stored in
`%APPDATA%\Lunar\launcher_history.toml`.

## `[start]`

The Lunar Start menu, opened by the Windows key with `shell.win_key =
"menu"` and by the dock's Windows button. Typing anything in it opens the
launcher with that text.

Where it opens follows the dock: with the dock at the bottom (or top) it
grows out of the Windows button, or out of the dock's middle when the dock
has no button, so with the Windows 10 layout it sits at the left and with
the Windows 11 one in the middle; with the dock at a side it slides in from
the dock to the middle of the screen. With Windows' animation effects off
it simply appears.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `style` | `"orbit"` \| `"phases"` \| `"bismuth"` | `"orbit"` | **Orbit**: a wide panel with the moon in today's phase, the clock, a greeting, recent files ("Continue"), lock and power on the left, and the search box, the collections as cards and a letter rail into "All apps" on the right. **Phases**: a compact panel with one moon phase per collection on a rail (plus "All" and "Continue") and the chosen one's apps as a list. **Bismuth**: the gear (Lunar settings), search and the user on top; the chosen collection's apps as a grid of four columns, with the collections listed on the right (the first one, then "All apps", an accent line, the others and "Continue"); at the bottom "Applications" or "Places" (Documents, Downloads, Pictures, Music, Videos, This PC, Recycle Bin and recent files) and Sleep, Restart, Shut down and a Session menu (lock, sign out) |
| `collections` | list | "Favoritos" (Edge, Explorer, Settings, Store, Photos, Calculator) and "Ferramentas" (Notepad, Terminal, Paint, Snipping Tool) | Named groups of apps, in order, each `{ name, color, apps }`: `color` is `#RRGGBB`, `apps` are targets as the "All apps" folder names them (`'shell:AppsFolder\<app id>'`) or paths to programs and files. Apps this PC does not have are not shown. Arranged from the menu itself, see below. A collection with `compact = true` shows as one row of small icons, like a folder, and opens on a click |
| `recommended` | bool | `true` | Show the files opened most recently (from Windows' Recent items) as "Continue"; their right-click menu opens the file location |
| `tint` | `"default"` \| preset \| `"#RRGGBB"` | `"default"` | Glass color of the menu. `default` follows `[theme]`; a preset of `[theme] tint` or a color gives the menu its own, which wins over the theme's |
| `tint_opacity` | number | `0.7` | How opaque the menu's own color is, 0.15 to 1.0 (only with a `tint` of its own) |
| `show_dock` | bool | `true` | Keep the dock on screen while the menu is open, even when it would hide (autohide, or a window over it). Also in Settings > Start menu |
| `avatar` | string | `""` | Profile picture: an image file (JPEG, PNG, BMP, GIF, WebP, HEIC). WebP and HEIC need Windows' own codecs, which Windows 10 may not have. Empty, or a file that cannot be read, uses the Windows account picture, or the user's initial when there is none. Chosen with a click on the picture in the menu |

In Orbit each collection card shows one row of three apps; with more, the
third cell reads "+N" and a click shows the whole collection until the next
click elsewhere.

Dragging, with the left mouse button: drag an app to another place in its
collection, into another collection (a card, or a tab of the Phases rail),
from "All apps" into a collection, or onto the dock to pin it there. A bar
shows where it will land; Esc cancels.

Organizing, all with the right mouse button:

- An app in a collection: move it to the front, left or right, move it to
  another collection or a new one, take it out, or pin it to the dock.
- A collection's title: rename it (a click on the title does too; Enter
  keeps the name, Esc drops it), compact or expand it (Orbit), pick its color, move it earlier or later,
  or delete it (its apps stay installed).
- An app in "All apps": add it to a collection or a new one, or pin it to
  the dock.
- "+ New collection" adds one and lets you name it at once.

Example:

```toml
[start]
style = "orbit"

[[start.collections]]
name = "Trabalho"
color = "#7AA2FF"
apps = ['shell:AppsFolder\MSEdge', 'C:\Program Files\Notion\Notion.exe']
```

Pins written by an earlier preview (`[start] pinned`) move into the first
collection on the next start.

## `[clipboard]`

Lunar keeps a history of what is copied in any app and shows it in the
launcher. `Win + V` opens it in place of the Windows clipboard history (also
reachable with the Clipboard chip or the `v:` prefix). Enter pastes the
selected item into the app that was in front, Shift + Enter only copies it,
Ctrl + P pins or unpins it and Delete removes it. Pinned items stay at the top
and are never dropped for space. Content that password managers and other apps
mark as private is not recorded.

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `enabled` | bool | `true` | | Record the clipboard history |
| `win_v` | bool | `true` | | Open Lunar's history with `Win + V` instead of the Windows one |
| `max_items` | integer | `200` | 10 to 5000 | Items kept, pinned ones not counted |
| `images` | bool | `true` | | Record copied images (the 12 newest, in memory only) |
| `persist` | bool | `false` | | Keep text and files across restarts in `%LOCALAPPDATA%\Lunar\clipboard.toml`. Pinned items are always kept |

## `[widgets]`

`Win + W`, the clock or the button at the left of the top bar opens the
widgets panel: a wide one in the middle of the screen, with the **tabs**
Today, Agenda, Focus, My PC and Media. On first use it asks what to show
and sets up the tabs; a panel arranged before can stay as it is, or goes
into a tab after the new ones.

Widgets sit on a grid of three columns (two on a narrow screen), the cards
of a row as tall as each other. A widget with nothing to show takes one line
with what it is for and the button that sets it up. **Add** opens the
gallery, which describes every widget, in groups and with a search.

**Edit mode** (the pencil at the top right) lets you drag widgets to new
places, remove them (−) and change their width (1 to 3 columns), and add,
rename (click the open tab) or delete tabs (right click). Right click on a
widget in edit mode stacks it with the next one: a **stack** shows one
widget at a time, with dots below, and the mouse wheel turns them. Outside
edit mode, right click on a widget opens its own settings (city and units
for the weather, focus and break lengths, photo interval, width, remove).

With `central = false`, and on the desktop, the panel is narrow: a
two-column grid where widgets are small (half the width), medium or large.

- **Weather**: city and the hours ahead (medium). Data comes from
  [Open-Meteo](https://open-meteo.com) (no account needed).
- **Focus** (pomodoro): start or pause, reset and skip. A notice appears in
  the dynamic island when a phase ends, and the countdown shows in the top
  bar while a session is under way.
- **Tasks**: type and press Enter to add. A day typed with the task ("hoje",
  "amanhã", "25/12") becomes its due day, shown as a label (red when
  overdue). Right click marks a task as important (a star, listed first) or
  deletes it. Overdue tasks are announced once a day, from 9:00.
- **Note**: several notes, turned with the arrows at the top (**+** adds
  one). Lines starting with "- " show as bullets. Enter starts a new line,
  Ctrl + Enter or Esc finishes.
- **Board**: Enter adds a card to *To do*; click moves a card right, right
  click moves it left, and clicking a card in *Done* removes it.
- **Calendar**, **World clocks**, **Photos** (from a folder) and
  **Device batteries** (Bluetooth devices).
- **PC performance**: CPU, memory, GPU and disk use, with the CPU history
  and network speed when there is room. It reads the counters only while it is on screen.
- **Shortcuts**: apps, files, folders and sites in a grid; **+** adds one,
  right click removes it.
- **Reminders**: one line such as "call Ana 15:30", "dentist amanhã 9h",
  "em 20 min" or "trip 25/12" (a date alone is a countdown, "12 days
  left"). A notice appears when one comes due; right click removes it.
- **Clipboard**: the newest copied texts from the clipboard history; a
  click copies one again.
- **Now playing**: what plays in any app that shows in Windows' media controls
  (Spotify, browsers, players): artwork, title, artist, the app it comes
  from (YouTube or YouTube Music when the browser's window says so), a
  timeline to click and the controls. A click on the app name brings it
  forward. It uses the dynamic island's media reader, so the island's
  media must be on (`[island] show_media`).
- **Upcoming events**: the next 14 days of a calendar, read from its secret iCal
  address, with no sign-in: in Google Calendar, *Settings › (your
  calendar) › Secret address in iCal format*; in Outlook, *Settings ›
  Calendar › Shared calendars › Publish a calendar › ICS*. Paste it into
  the widget and press Enter. It is read-only, refreshed every 30 minutes
  and when the panel opens (at most every 15 minutes), and repeating
  events are expanded. The address works like a password: it is kept only
  in `widgets.toml` and never written to the logs. Right click to refresh,
  change or forget it.

In edit mode the palette button next to **Done** picks the panel's color
(the theme's, or graphite, midnight, plum, forest, espresso), whether the
panel opens in the middle, on the left or on the right, and whether the widgets stay on the
desktop. On the desktop, drag any empty part of the widgets (between cards
or beside the tabs) to place them anywhere; near an edge of the screen,
the top bar or the dock they snap to it. **Back to the default place**
returns them to the right. Each widget's right-click menu has **Compact**,
which drops its title.

Keys while the panel is open: **Ctrl + 1** to **9** open a tab,
**Ctrl + T** goes to the tasks field (switching to the page that has it),
**Ctrl + F** starts or pauses the focus timer and **Ctrl + E** turns edit
mode on or off.

Typing with nothing selected adds a task; Tab moves between the fields and
Esc leaves the gallery, then edit mode, then closes the panel. The layout,
tasks, notes, cards, shortcuts, reminders and city are saved to
`%APPDATA%\Lunar\widgets.toml`.

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `enabled` | bool | `true` | | Show the widgets button and panel |
| `win_w` | bool | `true` | | Open Lunar's widgets with `Win + W` instead of the Windows ones |
| `fahrenheit` | bool | `false` | | Temperatures in °F |
| `weather_minutes` | integer | `30` | 10 to 240 | Minutes between weather updates |
| `focus_minutes` | integer | `25` | 1 to 180 | Pomodoro focus length |
| `short_break_minutes` | integer | `5` | 1 to 60 | Short break length |
| `long_break_minutes` | integer | `15` | 1 to 120 | Long break length |
| `long_break_every` | integer | `4` | 1 to 12 | Focus sessions before a long break |
| `auto_start` | bool | `false` | | Start the next phase on its own |
| `pomodoro_in_topbar` | bool | `true` | | Show the running pomodoro in the top bar |
| `calendar` | bool | `true` | | Read once, to fill the first page before a set is chosen; widgets are now added and removed in edit mode |
| `on_desktop` | bool | `false` | | Keep the widgets on the desktop, at the right and behind every window, instead of a panel; `Win + W` or a click brings them forward to type in |
| `world_clocks` | bool | `true` | | Read once, to fill the first page before a set is chosen; widgets are now added and removed in edit mode |
| `photos` | bool | `true` | | Read once, to fill the first page before a set is chosen; widgets are now added and removed in edit mode |
| `photo_minutes` | number | `10` | 1 to 1440 | Minutes between pictures |
| `device_batteries` | bool | `true` | | Read once, to fill the first page before a set is chosen; widgets are now added and removed in edit mode |
| `tint` | string | `"default"` | `default`, `graphite`, `midnight`, `plum`, `forest`, `espresso` or `#RRGGBB` | Glass color of the panel; `default` follows the theme |
| `central` | bool | `true` | | A wide panel with tabs in the middle of the screen; `false` opens a narrow one at `side` |
| `side` | string | `"left"` | `left`, `right` | The edge the narrow panel opens from |
| `desktop_x`, `desktop_y` | integer | none | | On the desktop: where the widgets were dragged to, in pixels from the top left of the work area; leave out to keep them at the right |

## `[converter]`

Drag one or more files with **Ctrl** held (before or during the drag) and a
ring of glass slices opens under the pointer with the formats they can
become; the slice under the pointer lights up. Drop on a
format to convert; drop in the middle, or move out of the ring, to carry on
with a normal drag. Converted files are written next to the originals with
the new extension, adding " (2)", " (3)"... instead of overwriting.

| Files | Formats offered |
| --- | --- |
| Images (PNG, JPG, BMP, GIF, TIFF, ICO, WebP, HEIC, AVIF, JXR...) | PNG, JPG, PDF (all images in one file), ICO (16 to 256 px), BMP, TIFF |
| Audio (MP3, M4A, WAV, WMA, FLAC, ...) | MP3, M4A, WAV, FLAC |
| Video (MP4, MOV, WMV, AVI, MKV, ...) | MP4 (H.264), WMV, MP3 or M4A (audio only) |

Reading WebP, HEIC and AVIF needs the matching extension from the Microsoft
Store; reading MKV and WebM depends on the codecs installed.

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `enabled` | bool | `true` | | Open the ring on Ctrl + drag |
| `jpeg_quality` | number | `0.9` | 0.1 to 1 | Quality of JPG files and of the pages of PDF files |
| `radius` | number | `150` | 100 to 260 | Ring radius in logical pixels |

## `[[pinned]]`

One table per pinned app, in dock order. The dock edits this list itself
when you drag icons to reorder, pin or unpin them, or drop files from
Explorer between its icons.

| Key | Required | Description |
| --- | --- | --- |
| `path` | yes | Executable, shortcut, Start menu app (`shell:AppsFolder\<id>`) or any file Windows can open. The app's open windows show under the same icon |
| `args` | no | Command-line arguments |
| `name` | no | Display name (defaults to the program's description, else the file name) |

Use single quotes for Windows paths so backslashes need no escaping:

```toml
[[pinned]]
path = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
name = "Chrome"
```

A pinned folder (drop one from Explorer onto the dock) opens as a stack,
like on the macOS dock: a glass panel beside the icon with its newest
items (up to 120, scrolled with the wheel) as big icons (pictures show a thumbnail). A click opens an item; a
right click offers **Show in folder**. The header sorts the stack by date or
by name and opens the folder in File Explorer; a middle click on the dock
icon opens the folder directly.

Spaces and separators group the dock's apps, as on a KDE panel or the macOS
dock. Right-click the dock and pick **Add a space** or **Add a separator**:
the tile appears after the icon you clicked (or at the end of the pins) and
then moves like any pin; drag it off the dock, or right-click it and pick
**Remove from dock**, to take it away. In the file they are pins with a
special path:

```toml
[[pinned]]
path = "lunar:separator:1"   # a thin line

[[pinned]]
path = "lunar:spacer:2"      # an empty slot
```

Two small widgets can sit on the dock the same way: **Add the weather
widget** (the weather emoji and temperature now, `lunar:weather:N`) and
**Add the focus widget** (a tomato, and the focus countdown while a session
is under way, `lunar:focus:N`). A click on either opens the widgets panel.
**Add a clock** shows the date and time (`lunar:clock:N`).

### App groups

An app group keeps several apps under one dock icon, which shows up to four
of their icons; a click opens them in a small dock of their own (the same
panel as a folder stack). Right-click an app on the dock and pick **Add to
group** and a group, or **New group** to start one with it; **Add an app
group** in the dock menu adds an empty one. In the group's panel, right-click
an app and pick **Take out of the group** to put it back on the dock;
**Ungroup** (in the panel or the icon's menu) puts all of them back.

Groups are pins with a `lunar:group:N` path, and their apps are listed in
`[[groups]]`, named "Group 1", "Group 2", ... (change `name` to rename one):

```toml
[[pinned]]
path = "lunar:group:3"

[[groups]]
id = "lunar:group:3"
name = "Games"

[[groups.apps]]
path = 'C:\Program Files (x86)\Steam\steam.exe'
name = "Steam"
```
