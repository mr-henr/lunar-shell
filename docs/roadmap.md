# Roadmap

Each phase starts only after the previous one meets its exit criteria.

| Phase | Scope | Exit criteria | State |
| --- | --- | --- | --- |
| 0. Foundation | Workspace, Visual Layer window with glass, hide native taskbar, Windows key capture, supervisor | Empty glass dock at full refresh rate, 0% CPU idle, native taskbar hides and comes back on quit | Implemented, pending validation on hardware |
| 1. Dock | Pinned and running apps, magnification, positions, divider, context menu, TOML settings | One week of daily use without freezes or memory growth | Implemented, pending validation on hardware |
| 2. Top bar and launcher (MVP) | Clock, tray, CPU/RAM, launcher for apps and settings with type filters and exclusions | Daily use without the native taskbar and Start | Planned |
| 3. Dynamic island and control center | Media, notifications (listener with sparse package), Wi-Fi, Bluetooth, volume, brightness | | Planned |
| 4. Productivity | Clipboard history, radial file converter (Ctrl + drag), widgets (tasks, notes, kanban, weather, pomodoro), NTFS MFT/USN file index | | Planned |
| 5. Wallpaper and themes | `.lwp` light wallpaper format and converter, hardware video playback, shader wallpapers, theme editor, settings app | | Planned |
| 6. Full shell mode and distribution | Own system tray host (`Shell_TrayWnd`), installer, auto-update, signed builds | | Planned |

## Next up in phase 1

- Hover labels with app names (DirectWrite text surfaces)
- Drag to reorder and drag to pin
- Window previews with DWM thumbnails
- Multi-monitor support
- Localized context menu (English and Portuguese)
