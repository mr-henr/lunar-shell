<div align="center">

# Lunar Shell

**A fast, native, beautiful desktop shell for Windows 10 and 11, written in Rust.**

macOS-style dock · customizable top bar · dynamic island · instant launcher

[Português (Brasil)](README.pt-BR.md) · [Architecture](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [User guide](docs/user-guide.md) · [Configuration](docs/configuration.md) · [Contributing](CONTRIBUTING.md)

![status](https://img.shields.io/badge/status-pre--alpha-orange)
![platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-blue)
![language](https://img.shields.io/badge/language-Rust-b7410e)

</div>

---

## Why Lunar

Existing Windows shell customizers are either heavy (a full web browser engine
per widget) or run *next to* the native taskbar and Start menu instead of
replacing them. Lunar takes a different path:

- **Native rendering.** Every surface is drawn with the Windows Visual Layer
  (`Windows.UI.Composition`). No WebView, no Electron.
- **Zero work at rest.** Animations run inside the system compositor (DWM), so
  the Lunar process sleeps while nothing changes.
- **Really replaces the shell.** The native taskbar and Start menu are hidden and
  taken over, and the Windows key can be routed to Lunar.
- **Never leaves you stranded.** A tiny supervisor restarts crashed modules and
  gives the native taskbar back if something keeps failing.

## Status

Lunar is in **pre-alpha**. Phases 0 to 5 (foundation, dock, top bar and
launcher, dynamic island and control center, productivity, wallpaper and
themes) are implemented;
see the [roadmap](docs/roadmap.md).

| Feature | State |
| --- | --- |
| Glass dock with macOS-style magnification or lift, glow or no highlight (bottom, left or right) | Implemented |
| Dock size, floating or attached, pill/rounded/square shape, full-width bar, auto-hide | Implemented |
| Pinned apps, running apps, window cycling, running indicators, app names on hover, live window previews | Implemented |
| Multiple monitors: pick the monitor for the dock, top bar and island; optionally show only that monitor's windows | Implemented |
| Drag to reorder, pin and unpin on the dock; drop programs or files from Explorer between icons to pin them, or hold files over an open app to bring its window forward (a hidden dock comes back for them) | Implemented |
| Hide native taskbar, reserve screen space, survive Explorer restarts | Implemented |
| Stay above windows, hide during full-screen apps | Implemented |
| Windows key capture (Start, nothing, or Lunar launcher) | Implemented |
| Supervisor with crash recovery and autostart | Implemented |
| Live-reloaded `config.toml`, English and Portuguese (Brazil) interface | Implemented |
| Top bar: clock, date, CPU and RAM, Quick Settings and notifications | Implemented |
| Top bar layout like a KDE panel: pick, order and remove items on the left, center (beside the island) and right, plus a disk usage item; spaces and separators in the dock | Implemented |
| Clock of your own: weekday, day, month, year, spelled out or short, 12 or 24 hours, seconds, or a date format of your own; now playing in the top bar, the widgets or both | Implemented |
| Lunar Start menu (optional, on the Windows key and the dock button), Orbit, Phases or Bismuth look, with its own glass color: collections you create, name, color, arrange by dragging and compact, a profile picture, all apps by letter, recent files, the moon of the day, lock and power | Implemented |
| Launcher on the Windows key: apps, Windows tools (Disk Management, Device Manager, Services…), settings, folders, files, recent files, calculator, web search, type filters and exclusions; optional extra hotkey | Implemented |
| Window switcher on Alt + Tab, with live previews by last use | Implemented, to be validated on hardware |
| Task view on Win + Tab: open windows and virtual desktops (go to, create, close) | Implemented, to be validated on hardware |
| Window snapping by dragging to an edge or with Win + arrows, offering the other windows for the empty part | Implemented, to be validated on hardware |
| Run box on Win + R (arguments, folders, addresses, as administrator, past commands) and quick menu on Win + X | Implemented, to be validated on hardware |
| Desktop menu: icon size and order, refresh, paste, new items, settings; Windows' own one click away | Implemented, to be validated on hardware |
| Dynamic island: now playing from any app, media controls, volume and brightness (in place of Windows 10's own indicator) | Implemented |
| Island around a centered clock: the clock stays put, a ring shows how much of the song has played | Implemented |
| Laptop battery as a moon in the top bar: the lit part is the charge, waxing while plugged in and waning on battery, with plug, unplug, full and low moments in the island | Implemented |
| Power modes in the battery's menu: High performance, Performance, Balanced and Power saver, also on laptops where Windows lists only the Balanced plan | Implemented, not yet tested on a laptop |
| Island activities: file shelf (drop files on the bar, drag them out later), stopwatch, next reminder | Implemented |
| Media card: progress bar with seeking, synced lyrics (LRCLIB) or, without timing, lyrics to scroll, video thumbnails, a button to pin it open and widen it with more lyrics | Implemented |
| Integrated with Windows: light or dark mode, accent, transparency, animation effects and high contrast followed live | Implemented |
| Keyboard in the Start menu, launcher, control center and Settings; dock and Settings readable by screen readers (UI Automation) | Implemented, to be validated on hardware |
| Smart dock hiding: hides only while a window overlaps it | Implemented |
| Respects Do Not Disturb; game mode yields the CPU to full-screen games | Implemented |
| Control center: Wi-Fi, Bluetooth, volume and brightness | Implemented |
| Pair and remove Bluetooth devices, also from the notification | Implemented, to be validated on hardware |
| Look: accent from the wallpaper, tinted or grey dock icons, quick buttons of the control center chosen and ordered | Implemented |
| Notifications in the dynamic island | Implemented |
| Clipboard history on Win + V: text, images and files, search, pin, paste | Implemented |
| Radial file converter on Ctrl + drag: images to PNG, JPG, PDF, ICO, BMP, TIFF; audio and video to MP3, M4A, WAV, FLAC, MP4, WMV | Implemented |
| Widgets in a central panel with tabs (clock, Win + W or the top bar), set up by a question on first use, with a gallery that explains and searches them; edit mode, stacks, side panel or desktop; weather, focus timer, tasks with due days, notes, kanban, calendar, world clocks, photos, devices, system monitor, shortcuts, reminders, clipboard, agenda (iCal), music | Implemented |
| Themes: Windows or custom accent color, glass color presets and one transparency setting for every surface | Implemented |
| Live wallpaper behind the desktop icons: video decoded by the GPU, animated aurora and gradient styles drawn by the compositor, or the still Moon and Eclipse pictures; paused while covered, locked, on battery or on battery saver | Implemented |
| Screen savers opened by Windows itself (live eclipse, orbit clock and Earthrise), with the PIN on the way back, and six original pictures for the lock screen, one of which can follow the visual style | Implemented, to be validated on hardware |
| Settings window: every common option as pictures, color samples, switches and sliders, with search, applied live | Implemented |
| Visual styles: Classic, Moonlight (Luar) and Eclipse, one choice for every surface | Implemented |
| `Win + Esc` turns Lunar off (back to the Windows taskbar) and on again; optional start with Windows | Implemented |
| Per-user installer (no admin rights) and release pipeline | Implemented |
| Tray icons of other apps in the top bar (experimental) | Implemented |
| Top bar items sent to the tray drawer with a right click | Implemented |
| Safe removal of USB drives and other devices from the top bar | Implemented |
| Auto-update, signed builds | Planned |

## Getting started

### Install

Run `LunarShell-Setup-<version>.exe` from the
[releases](https://github.com/mr-henr/lunar-shell/releases). It installs for
your user only, needs no administrator rights, and can start Lunar when you
sign in. See [installing and releasing](docs/releasing.md).

### Requirements (to build from source)

- Windows 10 1903 or later (Windows 11 recommended for the best glass effect)
- [Rust](https://rustup.rs) stable (MSVC toolchain)

### Build and run

```powershell
git clone https://github.com/mr-henr/lunar-shell
cd lunar-shell
cargo build --release
.\target\release\lunar.exe
```

`lunar.exe` is the supervisor; it starts `lunar-ui.exe` (dock, top bar and launcher) from
the same folder.

To start Lunar when you sign in:

```powershell
.\target\release\lunar.exe --install-autostart   # enable
.\target\release\lunar.exe --remove-autostart    # disable
```

### Safety switches

| Situation | What to do |
| --- | --- |
| Something looks wrong | Press **Ctrl + Alt + Shift + Esc**: Lunar restores the native taskbar and quits |
| Lunar is not running and the taskbar is still hidden | Run `lunar-ui.exe --restore-taskbar` |
| Lunar keeps crashing | The supervisor restores the taskbar automatically after 3 crashes in 60 s |

## Configuration

Settings live in `%APPDATA%\Lunar\config.toml` and are created on first run.
Changes are applied live. Right-click the dock and choose **Edit settings** to
open the file. See [docs/configuration.md](docs/configuration.md) for every option.

To report a problem, use **Diagnostics report…** in the settings window: it
saves a text file on the Desktop with the Windows version, the preferences
Lunar sees, the monitors, `config.toml` and the end of the logs.

```toml
[shell]
hide_taskbar = true
win_key = "launcher"     # "launcher" | "menu" | "start" | "none"
language = "auto"        # "auto" | "en" | "pt-BR"

[dock]
position = "bottom"      # "bottom" | "left" | "right"
icon_size = 48
magnification = 1.6
corner_radius = 18
tint = "#16181D"
tint_opacity = 0.45

[topbar]
enabled = true
show_seconds = false

[launcher]
default_kinds = ["apps", "settings", "folders", "files", "calculator"]
exclude_dirs = ["node_modules", ".git", "AppData"]

[[pinned]]
path = 'C:\Windows\explorer.exe'
name = "File Explorer"
```

Logs are written to `%LOCALAPPDATA%\Lunar\logs`.

## Launcher

Tap the **Windows key** to open the launcher, type, and press **Enter**.

| Input | Action |
| --- | --- |
| `a:` `s:` `p:` `f:` prefix | Search only apps, settings, folders or files |
| `=` prefix, or any expression like `12*(3+4)` | Calculator; Enter copies the result |
| `>` prefix, or Win + R | Runs a command, with its arguments |
| Up / Down, Page Up / Page Down | Move the selection |
| Tab / Shift + Tab | Switch the type filter (All, Apps, Settings, Folders, Files) |
| Shift + Enter | Show a file or folder in Explorer |
| Esc | Clear the query, then close |

Results you open often rank higher. Types left out of `default_kinds` stay
reachable with their prefix.

## Project layout

```text
apps/
  lunar/          supervisor: starts modules, restarts them, autostart
  lunar-ui/       dock, top bar and launcher (one process, one UI thread)
crates/
  lunar-core/     settings, layout math, search, calculator, i18n, logging (platform independent, tested)
  shell-win/      Windows shell plumbing: taskbar, AppBar, windows, hooks, icons, apps, system info
  ui-kit/         UI toolkit on the Windows Visual Layer: glass, text, surfaces, animation
docs/             architecture, roadmap, user guide, configuration, development guides
```

## Documentation

- [Architecture](docs/architecture.md): processes, crates and rendering
- [Roadmap](docs/roadmap.md): phases and exit criteria
- [User guide](docs/user-guide.md): how to use every feature day to day
- [Configuration](docs/configuration.md): every setting
- [Development](docs/development.md): building, testing, debugging, releasing
- [Contributing](CONTRIBUTING.md) and [Security policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

## License

Lunar Shell is free software, licensed under the
[GNU General Public License version 3](LICENSE) (GPL-3.0-only). You may use,
study, share and change it; anyone who distributes a modified version must
publish its source under the same license. Copyright © 2026 Flavio Henrique.
