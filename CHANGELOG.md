# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Workspace with `lunar-core`, `shell-win` and `ui-kit` crates and the `lunar`
  and `lunar-dock` apps.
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
