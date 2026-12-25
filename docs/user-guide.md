# Lunar Shell user guide

[Português](guia-do-usuario.md) · [README](../README.md) · [Configuration](configuration.md)

This guide shows how to use Lunar day to day. Every option has a name in
**Settings** (right-click the dock > **Settings**) and a key in
`%APPDATA%\Lunar\config.toml`, described in
[configuration.md](configuration.md). Changes apply immediately.

## Contents

1. [Getting started](#getting-started)
2. [Dock](#dock)
3. [Top bar](#top-bar)
4. [Dynamic island](#dynamic-island)
5. [Search (launcher) and Start menu](#search-launcher-and-start-menu)
6. [Control center](#control-center)
7. [Notifications](#notifications)
8. [Widgets](#widgets)
9. [Clipboard and converter](#clipboard-and-converter)
10. [Appearance and wallpaper](#appearance-and-wallpaper)
11. [Screen saver and lock screen](#screen-saver-and-lock-screen)
12. [Multiple monitors](#multiple-monitors)
13. [Keyboard shortcuts](#keyboard-shortcuts)
14. [Troubleshooting and safety](#troubleshooting-and-safety)

## Getting started

- **Install:** run the installer from the releases page. It installs for
  your user only and never asks for administrator rights. Tick **Start
  with Windows** to launch Lunar when you sign in.
- **Turn on and off:** **Win + Esc** toggles Lunar. When it is off, the
  Windows taskbar comes back.
- **Resource use:** Lunar stays idle while you are not using it, near
  0% CPU and about 25 MB of memory. The log records memory every 5
  minutes in `%LOCALAPPDATA%\Lunar\logs`.

## Dock

- **Open and switch apps:** click the icon. If the app is open, a click
  brings its window forward; another click minimizes it.
- **Pin and unpin:** right-click the icon > **Pin to dock** or
  **Unpin**. You can also drag a file or shortcut from Explorer to the
  space between two icons.
- **Take a file to an app:** drag it to the dock (if the dock is hidden,
  go to the screen edge and it appears) and hold it over an open app's
  icon. After half a second the app's window comes forward, even if it
  was minimized; drop the file in it.
- **Reorder:** drag an icon to its new place.
- **Previews:** hover an open app to see its windows; click one to go
  to it.
- **Folders in the dock:** pin a folder (Downloads, for example) and
  click it to see its items in a grid, by date or by name.
- **App groups:** right-click an app > **Add to group**. A group shows
  four icons and opens as a small dock.
- **Recycle Bin:** sits at the end of the dock. Drop files on it to
  delete them; right-click to empty it.
- **Widgets in the dock:** weather, focus and clock can become live
  icons (right-click the dock > **Add**).
- **Dots under an icon:** one per open window, up to three. A dot in the
  accent color that beats means the app asks for your attention.
- **Same-size icons:** icons with odd shapes sit on a rounded base. Turn
  it off in Settings > Dock.
- **Badges:** the red number on an icon shows how many notifications
  the app has.
- **Appearance:** Settings > Dock sets position (bottom, left, right),
  size, hover effect (Magnify, Subtle, Lift, Glow, Windows), the
  running-app indicator, icon colors (the app's own, accent tints or
  gray) and auto-hide.

## Top bar

- **Items:** clock, date, CPU and memory, disk, weather, agenda, world
  clocks, Wi-Fi, sound, notifications, tray and more. In
  Settings > Top bar, arrange the bar in three parts (left,
  center, right) and use each item's menu to move it, remove it or
  **Join the clock**.
- **Next to the clock:** weather, next event and world clocks can show
  right after the time, always or only on hover.
- **Battery (laptops):** a moon whose lit part is the charge. Plugged in,
  it is lit from the right and has a small satellite, which goes around it
  while the battery is charging; on battery it is
  lit from the left; at 20% or less it turns red. Click it for the time
  left and the **power modes**: High performance, Performance, Balanced and
  Power saver, with a check mark on the one in use. Picking one switches
  Windows at once, and the island confirms it. On laptops where Windows
  only has the Balanced plan, the modes are the positions of Windows' own
  power slider, and Performance is a plan that Lunar creates the first time
  you pick it ("Performance (Lunar)", between Balanced and High
  performance). To delete it, pick another mode and run
  `powercfg /delete 4c554e41-5250-4552-8a11-9d3c5e0b7f21`. The mode you pick stays when the charger goes in or out.
- **Tray:** tray icons live in a drawer that the arrow opens.
  Right-click the arrow to choose Bar, Drawer or Hidden for each app.
- **Cleaner bar:** right-click one of Lunar's items (the clipboard, for
  example) and pick **Send to the tray** to keep it in the drawer. Right-click
  it there and pick **Show on the bar** to bring it back. **Remove from the
  bar** takes it off; add it again in Settings > Top bar and island.
- **Brightness:** it is in the control center. To have it on the bar too,
  add the item in Settings > Top bar; it shows only while the screen lets
  Lunar change its brightness (most laptops, and monitors with DDC/CI on).
- **Safely remove devices:** a USB icon shows while a USB drive or another
  device that needs it is connected. Click it, pick the device and wait for
  **Safe to unplug**. With **Device in use**, close the files and programs
  using it and try again.
- **Bar menu:** right-click an empty spot on the bar to **Start
  stopwatch**, **Open the shelf** or **New reminder**.

## Dynamic island

The pill in the center of the bar.

- **Media:** shows what is playing in any app (Spotify, browsers,
  players). Hover for the card with artwork, progress, synced lyrics and
  controls. Scroll over it to change the volume. The pin in the corner
  keeps the card open and widens it to show more of the lyrics; another
  click releases it. Lyrics without timing
  follow the song roughly: scroll over them to adjust.
- **Around the clock:** with the clock in the center of the bar, the island
  goes around it and the clock never moves. The ring shows how much of the
  song has played, and the name shows for 4 seconds when the song changes.
  Hover either side for the card, which opens below the bar. In
  Settings > Island, keep the name always in sight or go back to the clock
  beside the island.
- **Volume and brightness:** their keys show the level in the island, also
  over full-screen apps. On Windows 10 they replace Windows' own indicator.
- **Notifications:** arrive in the island. The **×** in the corner
  dismisses one without opening the app.
- **Battery:** plugging in the charger sweeps the moon through full, and
  unplugging it through an eclipse. A full charge, 20% and 10% show too.
- **File shelf:** drag files from Explorer onto the top bar; they are
  kept (up to 50). Click the shelf icon in the island to open the grid:
  click to open, drag to a folder, email or chat, or right-click for
  **Show in folder**, **Copy** and **Remove from shelf**. Files stay
  where they were; the shelf only keeps their paths.
- **Stopwatch:** start it from the bar menu. A click pauses and resumes;
  right-click to restart or stop.
- **Next reminder:** a timed reminder shows 15 minutes ahead, with the
  minutes left.

## Search (launcher) and Start menu

- **Open:** tap the **Windows** key, type and press **Enter**.
- **Results by type:** apps, settings, folders and files come in groups
  with a heading; the line at the bottom says which keys act on the
  selected one.
- **Filter:** **Tab** cycles All, Apps, Settings, Folders and Files. The
  prefixes `a:` `s:` `p:` `f:` do the same.
- **Windows tools:** Disk Management, Device Manager, Services, Event
  Viewer, Registry Editor and others are found by name in English or
  Portuguese, or by file name (`diskmgmt.msc`). They are also in "All
  apps" of Lunar's Start menu.
- **Calculator:** type a sum (`12*(3+4)`); **Enter** copies the result.
- **Show in folder:** **Shift + Enter** on a file or folder.
- **Result menu:** right-click a result (or press the Menu key) for
  **Open**, **Run as administrator**, **Open file location**, **Pin** or
  **Unpin from dock**, **Copy path** and **Uninstall…**. Only the
  entries that make sense for that result are shown.
- **Close:** **Esc** clears the text and, pressed again, closes search;
  the window that was in front gets focus back.
- **Lunar Start menu:** in Settings you can make the Windows key open
  Lunar's Start menu, with app collections. The arrows move through it,
  **Tab** goes to the next group and **Enter** opens.
- **Memory:** three minutes after it closes, search releases the file
  index and icons, and loads them again next time.

## Control center

The button on the right of the top bar.

- **Wi-Fi and Bluetooth:** click to turn on or off; the arrow opens the
  list of networks or devices. Secured networks ask for the password in
  place.
- **Pair a Bluetooth device:** put it in pairing mode, open the Bluetooth
  arrow and choose **Pair a device**; click it when it shows up. If a
  code appears, check that the device shows the same one, or type it on
  the keyboard being paired. **Remove a device** unpairs one. Older
  devices that need a code typed on the PC are paired in Windows'
  settings, which the same list opens.
- **With the keyboard:** the arrows move between buttons and change the
  sliders, and **Enter** turns a button on or off.
- **Volume and brightness:** drag the sliders; the volume arrow picks
  the output device and per-app volume. The sun beside the brightness
  is eclipsed as the screen dims: whole at 100%, a ring of light at 0.
- **Quick tiles:** Hotspot, Airplane mode, Do not disturb, Dark mode,
  Keep awake and Screenshot. **Right-click the panel** to choose which
  tiles show; over a tile, you can also move it left or right.

## Notifications

- **Click a notification** to go to what it is about: the browser tab,
  the conversation or the page. A few apps have no way to receive the
  click from outside; then their window comes forward, or the app opens.
- When Windows notices a new Bluetooth device nearby, the notification on
  the island has a **Pair** button. Lunar pairs the device it names; when
  it cannot tell which one it is, it shows the list to choose from.
- The bell on the bar opens the notification center, grouped by app,
  with **Clear all** and **Do not disturb**.
- In Settings > Island, **Only the island shows notifications** turns
  off the Windows toast in the corner, so a notification does not show
  twice. Lunar reverts this when you turn the option off or quit.

## Widgets

- **Open:** click the clock, press **Win + W** or use the widgets button
  on the bar. The panel opens in the middle of the screen, below the bar.
- **First time:** the panel asks what you want to see. Leave marked what
  is useful to you and click **Set up my panel**. **Skip** shows
  everything.
- **Tabs:** **Today** (calendar, weather, upcoming events, tasks and
  focus), **Agenda** (calendar, events, reminders and world clocks),
  **Focus** (timer, tasks, notes and board), **My PC** (performance,
  device batteries, shortcuts and clipboard) and **Media** (what is
  playing and photos). **Ctrl + 1** to **5** changes tab.
- **Empty widgets:** they take one line that says what they are for, with
  the button to start, such as **Choose city** or **Create reminder**.
- **Add:** the **Add** button opens the gallery, with what each widget
  does. Search for what you need, such as `battery`.
- **Edit:** the pencil lets you drag, remove, change the width (1 to 3
  columns), stack, rename and create tabs. Right-click a widget for its
  options.
- **Side panel:** in Settings > Widgets and converter, turn off **Wide
  panel with tabs** to use the narrow one.
- **Reminders:** type one line, such as `Dentist tomorrow 3pm` or
  `Trip 12/20`.

## Clipboard and converter

- **History:** **Win + V** opens Lunar's history. **Enter** pastes the
  item where you were typing; **Shift + Enter** only copies it.
- **Converter:** hold **Ctrl** and drag a file; a ring of formats
  appears around the cursor. Drop on a slice and a converted copy is
  created next to the original (images, PDF, audio, video and ZIP), with
  nothing to install.

## Appearance and wallpaper

- **Settings:** options are pictures, color samples and sliders, by
  section. Just type to search all of them. A dimmed option says what to
  turn on first, and the arrow beside a name goes back to the default.
  An option your PC or its Windows edition cannot use (the battery
  options on a desktop PC, for example) is shown turned off, says why,
  and can only be turned off.
- **Visual style:** **Classic**, **Moonlight** (dark glass lit by the
  moon, with today's moon on the dock) or **Eclipse** (black glass with
  rings of light in your accent color). It changes everything at once.
- **Accent color:** the Windows one, a preset, or **From wallpaper**,
  which follows the main color of your background picture.
- **Glass:** color and strength of the glass on every surface, or
  **Match Windows**, which follows the system's light or dark mode,
  color and transparency.
- **Live wallpaper:** a looping video, the moving Aurora and
  Gradient, or the still Moon and Eclipse, made for the styles above.
  Video pauses when windows cover the desktop, on battery and in
  full-screen games, and Lunar makes a light copy of it.

## Screen saver and lock screen

In **Settings > Screen saver and lock**:

- **Lunar screen saver** takes the place of Windows' own. Choose **Live
  eclipse**, **Orbit** (the clock with a moon marking the seconds) or
  **Horizon** (the Earth rising over the moon), and press **Try** to see it.
- It shows after the minutes you choose, as long as Windows keeps the
  display on for longer than that; the option warns you when it does not.
  Moving the mouse or pressing a key
  leaves it, and Windows asks for your PIN or password.
- While it asks for the PIN, **Lock** in Lunar's menus opens it at once. The
  PC locks as soon as you leave it, however soon. Win + L stays Windows' own.
- On battery the screen is only black, to save power. **Show the scene on
  battery** changes that.
- **Picture** puts one of six Lunar pictures on Windows' lock screen, or the
  one that matches your visual style. The clock and the PIN over it are
  Windows' own. **Windows' own** brings your picture back.
- **Straight to the PIN** leaves out the picture that lifts before the PIN,
  also with Win + L. Windows asks for the administrator. Some editions of
  Windows may ignore it: the option then turns unavailable and says why.
- With the portable version, turn both off before deleting Lunar's folder.

## Multiple monitors

- **Win + P** opens the display menu: PC screen only, Duplicate, Extend
  or Second screen only.
- In Settings, choose the monitor for the dock, bar and island, and
  whether the dock lists only that monitor's windows. In the file, `0` is
  the primary monitor and `1`, `2`, ... count monitors from left to
  right: with the primary on the left, the second monitor is `2`.
- Lunar shows on one monitor only. The Windows taskbar stays hidden on
  the others, so in Extend mode they have no bar.

## Keyboard shortcuts

| Shortcut | What it does |
| --- | --- |
| Windows | Search (or Lunar's Start menu) |
| Alt + Tab | Switch windows: Shift or the arrows to move, Delete closes one, Esc stays |
| Win + Tab | All windows and virtual desktops: arrows and Enter, or click; Delete closes, and so does the cross on a desktop |
| Win + arrows | Snap the window to half or a quarter of the screen, maximize, restore, minimize. Dragging it to an edge works too |
| Win + V | Clipboard history |
| Win + R | Run a program, folder, document or website; Ctrl + Shift + Enter as administrator |
| Win + X | Quick menu: Windows' tools, a terminal and the power options |
| Right click on the desktop | Lunar's desktop menu: icon size and order, refresh, paste, new, settings. "More options" opens Windows' own |
| Win + W | Widgets |
| Win + P | Display mode |
| Win + Esc | Turn Lunar on or off |
| Ctrl + Alt + Shift + Esc | Emergency exit: restores the Windows taskbar and quits |
| Ctrl + drag a file | File converter |
| Tab, Enter in Settings | Go from option to option, change the current one. Up and Down change the section |

Other Win + key shortcuts stay with Windows.

## Troubleshooting and safety

- **Something looks wrong:** **Ctrl + Alt + Shift + Esc** closes Lunar
  and brings back the Windows taskbar.
- **Lunar closed and the taskbar is missing:** run
  `lunar-ui.exe --restore-taskbar`.
- **Screen readers:** Narrator and NVDA read the dock and Settings. The
  other surfaces are not described yet.
- **Report a problem:** in Settings, **Diagnostic report…** saves a text
  file on the Desktop with the Windows version, monitors, settings and
  the end of the logs.
- **Privacy:** Lunar sends no data. It goes online only for weather
  (Open-Meteo), lyrics (LRCLIB) and the agenda you set up.
