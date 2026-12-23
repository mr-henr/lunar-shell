# Roadmap

Each phase starts only after the previous one meets its exit criteria.

| Phase | Scope | Exit criteria | State |
| --- | --- | --- | --- |
| 0. Foundation | Workspace, Visual Layer window with glass, hide native taskbar, Windows key capture, supervisor | Empty glass dock at full refresh rate, 0% CPU idle, native taskbar hides and comes back on quit | Implemented and validated on hardware |
| 1. Dock | Pinned and running apps, magnification, positions, divider, context menu, TOML settings | One week of daily use without freezes or memory growth | Implemented and validated on hardware; the week of daily use is under way |
| 2. Top bar and launcher (MVP) | Clock, tray, CPU/RAM, launcher for apps and settings with type filters and exclusions | Daily use without the native taskbar and Start | Implemented and validated on hardware (own tray icons moved to phase 6) |
| 3. Dynamic island and control center | Media, notifications (listener with sparse package), Wi-Fi, Bluetooth, volume, brightness | | Implemented and validated on hardware |
| 4. Productivity | Clipboard history, radial file converter (Ctrl + drag), widgets (tasks, notes, kanban, weather, pomodoro) | | Implemented and validated on hardware (clipboard history, radial file converter, widgets). An NTFS fast file index was dropped: it needed an elevated helper that Microsoft Defender flags, and the folder walk is fast enough |
| 5. Wallpaper and themes | Live wallpaper (video, animated styles, light copies), themes (accent, glass color and strength), settings app | | Implemented and validated on hardware (video, Aurora and Gradient styles, accent from the wallpaper). Custom shaders were replaced by compositor-animated styles, which cost no CPU; the `.lwp` format by cached MP4 copies tuned for the monitor; the theme editor is the Appearance section of the settings app |
| 6. Full shell mode and distribution | Own system tray host (`Shell_TrayWnd`), installer, auto-update, signed builds | | Validated on hardware: per-user installer (install, sign-in start, uninstall without a UAC prompt), release workflow and tray icons in the top bar. Code signing and auto-update are deferred until a complete release is validated as stable |

## Toward a stable release

Decided: builds stay unsigned and Lunar does not update itself until a
complete release has been validated as stable on hardware. Signing and
auto-update come after that. The path to the first stable release:

1. Done (December 2026): every feature validated on hardware with the
   consolidated test plan (functional checks plus CPU, GPU and RAM of Lunar
   alone in each state).
2. Fix what that finds (done), then one week of daily use without freezes, crashes
   or memory growth (the phase 1 exit criterion).
3. Done: the license is GPL-3.0-only (decided December 2026).
4. Tag `v1.0.0`; the release workflow publishes the installer.

## Next up

Integration and media (done and validated in daily use):

- *Integrated with Windows*: light or dark mode, accent, transparency,
  animation effects and high contrast followed live
- Smart dock hiding: the dock hides only while a window overlaps it
- Media card with progress, seeking, pinning and synced lyrics (LRCLIB)
- Do Not Disturb respected by the island; game mode yields the CPU to
  full-screen games
- Windows 10: explicit Segoe UI fallback; the Windows build in the log

Phase 2:

- Done and validated on hardware: tray icons of other apps in the top bar
  (`[topbar] tray_icons`), with their names under the mouse
- Done and validated on hardware: a configurable launcher hotkey besides
  the Windows key

Carried over from phase 1:

- Done and validated in daily use: drag to reorder, drag to pin and
  unpin, and dropping files from Explorer to pin them
- Done and validated in daily use: window previews with DWM thumbnails
- Done and validated on hardware: multi-monitor support (monitor choice for
  the shell surfaces, windows of the dock's monitor only, a Win+P display
  menu while the taskbar is hidden). Lunar shows on one monitor only; the
  others have no bar, by choice

## After v1.0.0

Requested after daily use, to be planned later:

- Done and validated on hardware: safely remove USB drives from the top bar
  (external hard disks still to be tried)
- Implemented, awaiting validation on hardware: the hidden dock shows while
  a file is dragged to the screen edge, and holding the file over an open
  app brings its window forward to drop it there
- Done and validated on hardware: "Send to the tray" in the right-click
  menu of top bar items (the clipboard item, for example), for a cleaner bar
- Done, to be validated on hardware: "Remove from the bar" in the same menu,
  bar icons on one middle line, and no brightness item on a screen without
  brightness control
- Done, to be validated on hardware: brightness only in the control center,
  with a sun that the moon covers as the screen dims
