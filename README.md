<div align="center">

# Lunar Shell

**A fast, native, beautiful desktop shell for Windows 10 and 11, written in Rust.**

macOS-style dock · customizable top bar · dynamic island · instant launcher

[Português (Brasil)](README.pt-BR.md) · [Architecture](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [Configuration](docs/configuration.md) · [Contributing](CONTRIBUTING.md)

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

Lunar is in **pre-alpha**. Phase 0 (foundation) and phase 1 (dock) are
implemented; see the [roadmap](docs/roadmap.md).

| Feature | State |
| --- | --- |
| Glass dock with macOS-style magnification (bottom, left or right) | Implemented |
| Pinned apps, running apps, window cycling, running indicators | Implemented |
| Hide native taskbar, reserve screen space, survive Explorer restarts | Implemented |
| Stay above windows, hide during full-screen apps | Implemented |
| Windows key capture (Start, nothing, or Lunar launcher) | Implemented |
| Supervisor with crash recovery and autostart | Implemented |
| Live-reloaded `config.toml` | Implemented |
| Top bar, tray, dynamic island, launcher, widgets, wallpapers | Planned |

## Getting started

### Requirements

- Windows 10 1903 or later (Windows 11 recommended for the best glass effect)
- [Rust](https://rustup.rs) stable (MSVC toolchain)

### Build and run

```powershell
git clone https://github.com/mr-henr/lunar-shell
cd lunar-shell
cargo build --release
.\target\release\lunar.exe
```

`lunar.exe` is the supervisor; it starts `lunar-dock.exe` from the same folder.

To start Lunar when you sign in:

```powershell
.\target\release\lunar.exe --install-autostart   # enable
.\target\release\lunar.exe --remove-autostart    # disable
```

### Safety switches

| Situation | What to do |
| --- | --- |
| Something looks wrong | Press **Ctrl + Alt + Shift + Esc**: Lunar restores the native taskbar and quits |
| Lunar is not running and the taskbar is still hidden | Run `lunar-dock.exe --restore-taskbar` |
| The dock keeps crashing | The supervisor restores the taskbar automatically after 3 crashes in 60 s |

## Configuration

Settings live in `%APPDATA%\Lunar\config.toml` and are created on first run.
Changes are applied live. Right-click the dock and choose **Edit settings** to
open the file. See [docs/configuration.md](docs/configuration.md) for every option.

```toml
[shell]
hide_taskbar = true
win_key = "start"        # "start" | "none" | "launcher"

[dock]
position = "bottom"      # "bottom" | "left" | "right"
icon_size = 48
magnification = 1.6
corner_radius = 18
tint = "#16181D"
tint_opacity = 0.45

[[pinned]]
path = 'C:\Windows\explorer.exe'
name = "File Explorer"
```

Logs are written to `%LOCALAPPDATA%\Lunar\logs`.

## Project layout

```text
apps/
  lunar/          supervisor: starts modules, restarts them, autostart
  lunar-dock/     the dock
crates/
  lunar-core/     settings, layout math, logging (platform independent, tested)
  shell-win/      Windows shell plumbing: taskbar, AppBar, windows, hooks, icons
  ui-kit/         UI toolkit on the Windows Visual Layer: glass, surfaces, animation
docs/             architecture, roadmap, configuration, development guides
```

## Documentation

- [Architecture](docs/architecture.md): processes, crates and rendering
- [Roadmap](docs/roadmap.md): phases and exit criteria
- [Configuration](docs/configuration.md): every setting
- [Development](docs/development.md): building, testing, debugging, releasing
- [Contributing](CONTRIBUTING.md) and [Security policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

## License

The license has not been chosen yet. Until it is, all rights are reserved by the
project owner.
