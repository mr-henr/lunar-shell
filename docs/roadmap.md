# Roadmap

Each phase starts only after the previous one meets its exit criteria.

| Phase | Scope | Exit criteria | State |
| --- | --- | --- | --- |
| 0. Foundation | Workspace, Visual Layer window with glass, hide native taskbar, Windows key capture, supervisor | Empty glass dock at full refresh rate, 0% CPU idle, native taskbar hides and comes back on quit | Implemented, pending validation on hardware |
| 1. Dock | Pinned and running apps, magnification, positions, divider, context menu, TOML settings | One week of daily use without freezes or memory growth | Implemented, pending validation on hardware |
| 2. Top bar and launcher (MVP) | Clock, tray, CPU/RAM, launcher for apps and settings with type filters and exclusions | Daily use without the native taskbar and Start | Implemented and validated on hardware (own tray icons moved to phase 6) |
| 3. Dynamic island and control center | Media, notifications (listener with sparse package), Wi-Fi, Bluetooth, volume, brightness | | Implemented and validated on hardware |
| 4. Productivity | Clipboard history, radial file converter (Ctrl + drag), widgets (tasks, notes, kanban, weather, pomodoro) | | Implemented and validated on hardware (clipboard history, radial file converter, widgets). An NTFS fast file index was dropped: it needed an elevated helper that Microsoft Defender flags, and the folder walk is fast enough |
| 5. Wallpaper and themes | Live wallpaper (video, animated styles, light copies), themes (accent, glass color and strength), settings app | | Implemented, pending validation on hardware. Custom shaders were replaced by compositor-animated styles, which cost no CPU; the `.lwp` format by cached MP4 copies tuned for the monitor; the theme editor is the Appearance section of the settings app |
| 6. Full shell mode and distribution | Own system tray host (`Shell_TrayWnd`), installer, auto-update, signed builds | | In progress (done, pending validation on hardware: per-user installer and release workflow, tray host with icons in the top bar; code signing awaits a certificate decision; auto-update needs public releases) |

## Next up

Phase 2:

- Done, pending validation on hardware: tray icons of other apps in the top
  bar (experimental, `[topbar] tray_icons`)
- Done, pending validation on hardware: a configurable launcher hotkey
  besides the Windows key

Carried over from phase 1:

- Done, pending validation on hardware: drag to reorder, drag to pin and
  unpin, and dropping files from Explorer to pin them
- Done, pending validation on hardware: window previews with DWM thumbnails
- Done, pending validation on hardware: multi-monitor support (monitor
  choice for the shell surfaces, windows of the dock's monitor only)
