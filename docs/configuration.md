# Configuration

Lunar reads `%APPDATA%\Lunar\config.toml`. The file is created with defaults
on first run and reloaded automatically when it changes. Missing keys use their
defaults and out-of-range values are clamped, so a partial file is fine.

## `[shell]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `hide_taskbar` | bool | `true` | Hide the native taskbar while Lunar runs |
| `win_key` | `"start"` \| `"none"` \| `"launcher"` | `"start"` | What tapping the Windows key does. `launcher` opens "All apps" until the Lunar launcher ships in phase 2 |

## `[dock]`

| Key | Type | Default | Range | Description |
| --- | --- | --- | --- | --- |
| `position` | `"bottom"` \| `"left"` \| `"right"` | `"bottom"` | | Screen edge |
| `icon_size` | number | `48` | 16 to 256 | Icon size at rest, in logical pixels |
| `spacing` | number | `6` | 0 to 64 | Gap between icons |
| `padding` | number | `8` | 0 to 64 | Gap between plate edge and icons |
| `margin` | number | `8` | 0 to 128 | Distance from the screen edge |
| `magnification` | number | `1.6` | 1.0 to 3.0 | Scale of the icon under the cursor; `1.0` turns it off |
| `magnify_range` | number | `2.5` | 0.5 to 8 | Icons affected on each side of the cursor |
| `corner_radius` | number | `18` | 0 to 128 | Plate corner radius |
| `tint` | string | `"#16181D"` | `#RRGGBB` | Glass tint color |
| `tint_opacity` | number | `0.45` | 0 to 1 | Tint opacity over the blur |
| `edge_light` | number | `0.35` | 0 to 1 | Brightness of the 1 px edge light |
| `reserve_space` | bool | `true` | | Keep maximized windows off the dock |
| `animation_ms` | integer | `110` | 0 to 1000 | Animation duration; `0` disables animations |

## `[[pinned]]`

One table per pinned app, in dock order.

| Key | Required | Description |
| --- | --- | --- |
| `path` | yes | Executable, shortcut or any file Windows can open |
| `args` | no | Command-line arguments |
| `name` | no | Display name (defaults to the file name) |

Use single quotes for Windows paths so backslashes need no escaping:

```toml
[[pinned]]
path = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
name = "Chrome"
```
