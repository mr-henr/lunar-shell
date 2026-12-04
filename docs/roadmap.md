# Roadmap

Each phase starts only after the previous one meets its exit criteria.

| Phase | Scope | Exit criteria | State |
| --- | --- | --- | --- |
| 0. Foundation | Workspace, Visual Layer window with glass, hide native taskbar, Windows key capture, supervisor | Empty glass dock at full refresh rate, 0% CPU idle, native taskbar hides and comes back on quit | Implemented, pending validation on hardware |
| 1. Dock | Pinned and running apps, magnification, positions, divider, context menu, TOML settings | One week of daily use without freezes or memory growth | Implemented, pending validation on hardware |
| 2. Top bar and launcher (MVP) | Clock, tray, CPU/RAM, launcher for apps and settings with type filters and exclusions | Daily use without the native taskbar and Start | Implemented and validated on hardware (own tray icons moved to phase 6) |
| 3. Dynamic island and control center | Media, notifications (listener with sparse package), Wi-Fi, Bluetooth, volume, brightness | | Implemented and validated on hardware |
| 4. Productivity | Clipboard history, radial file converter (Ctrl + drag), widgets (tasks, notes, kanban, weather, pomodoro) | | In progress: clipboard history implemented and validated on hardware; radial file converter implemented and validated on hardware; widgets implemented and validated on hardware; NTFS fast file index dropped (needed an elevated helper that Microsoft Defender flags, and the folder walk is fast enough) |
| 5. Wallpaper and themes | `.lwp` light wallpaper format and converter, hardware video playback, shader wallpapers, theme editor, settings app | | Planned |
| 6. Full shell mode and distribution | Own system tray host (`Shell_TrayWnd`), installer, auto-update, signed builds | | Planned |

## Next up

Phase 2:

- Own tray icons in the top bar (today the bar opens the native Quick Settings
  and notification center, which hold the Wi-Fi, volume and battery controls)
- Launcher: web search fallback, recent files, a configurable hotkey besides
  the Windows key
- Hover labels with app names on the dock

Carried over from phase 1:

- Drag to reorder and drag to pin
- Window previews with DWM thumbnails
- Multi-monitor support
