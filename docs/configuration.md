# Configuration reference

The settings app edits all of this for you. This page is for editing `config.json` by hand or
pushing a config to many PCs.

## Where the config lives

1. `config.json` next to `DeskInfo.exe` (portable mode, handy for deploying to many PCs)
2. otherwise `%APPDATA%\DeskInfo\config.json`, created with the defaults on first run

`--config file.json` picks any other file. Only include what you want to change: every setting
has a default. Configs from DeskInfo version 1 still work (`wallpaperOverride` and
`fallbackBackgroundColor` are converted automatically).

## Example

```json
{
  "position": "BottomRight",
  "lines": [
    { "label": "Host", "value": "{ComputerName}" },
    { "label": "IP",   "value": "{IPv4}", "maxValues": 2 },
    { "type": "Separator" },
    { "label": "Asset", "value": "{reg:HKLM\\SOFTWARE\\Contoso\\AssetTag}" },
    { "label": "", "value": "Support: call x4357", "style": { "align": "Center", "color": "#FFFFD54F", "underline": true } }
  ],
  "background": { "mode": "Wallpaper" },
  "export": { "enabled": true, "path": "\\\\server\\share\\inventory.csv", "format": "Csv", "mode": "Append" }
}
```

## Settings

| Setting | Default | Notes |
|---|---|---|
| `position` | `TopRight` | `TopLeft`, `TopCenter`, `TopRight`, `CenterLeft`, `Center`, `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight` |
| `margin` | `24` | Gap from the screen edge (inside the taskbar), in pixels at 100 % scaling |
| `monitors` | `All` | `All` or `Primary`. Other monitors still get a correctly sized wallpaper |
| `textWidthLimit` | `0` | Maximum width of the text, in pixels at 100 %. Longer values end in "…". `0` = no limit |
| `font`, `fontSize`, `titleFontSize` | `Segoe UI`, `10`, `20` | Sizes in points, scaled per monitor |
| `titleColor`, `labelColor`, `valueColor` | white | `#RRGGBB`, `#AARRGGBB` or a colour name |
| `titleAlign`, `valueBold`, `textShadow` | `Left`, `true`, `true` | |
| `panelColor`, `panelPadding`, `panelCornerRadius` | `#73000000`, `16`, `10` | Alpha `00` turns the panel off |
| `title` | `{ComputerName}` | `""` for none |
| `lines[]` | 15 common fields | See below |
| `hideEmptyLines` | `true` | Hide a line whose fields are all empty |
| `hideVirtualAdapters` | `true` | Leave out Hyper-V switches, WSL, VMware/VirtualBox host adapters, Bluetooth, VPN taps, Docker... |
| `background` | Wallpaper | `mode` (`Wallpaper`, `Color` or `Image`), `color`, `image`, `imagePosition` (`Fill`, `Fit`, `Stretch`, `Center`, `Tile`, `Span`) |
| `refreshMinutes` | `0` | With `--watch`, also redraw every N minutes (to keep `{Uptime}` current, say) |
| `trayIcon` | `false` | With `--watch`, show a notification-area icon |
| `export` | off | `enabled`, `path`, `format` (`Csv` or `Json`), `mode` (`Append` or `Overwrite`) |

### Lines

Each entry in `lines` has:

| Key | Meaning |
|---|---|
| `label` | Text on the left |
| `value` | Text with `{Fields}`, e.g. `"{OS} {OSVersion}"` |
| `type` | `Line` (default), `Separator` (a horizontal rule) or `Spacer` (a blank gap) |
| `maxValues` | Show at most this many values of a multi-value field (IPs, disks...). `0` = all |
| `style` | Optional per-line overrides: `font`, `fontSize`, `bold`, `italic`, `underline`, `color`, `labelColor`, `align` (`Left`, `Center`, `Right`) |

## Fields

`DeskInfo.exe --tokens` lists them all (37 built in). The custom ones:

| Field | Value |
|---|---|
| `{env:NAME}` | Environment variable |
| `{reg:HKLM\Path\To\Key\ValueName}` | Registry value (HKLM, HKCU, HKU, HKCR) |
| `{wmi:Win32_Class.Property}` | WMI property of every instance |
| `{wmiq:SELECT Prop FROM Class WHERE ...}` | Full WMI query; prefix `namespace\|` for another namespace |
| `{file:C:\path\file.txt}` | Contents of a text file (up to 64 KB) |
| `{fileversion:C:\path\app.exe}` | File version |
| `{filetime:C:\path\file}` | File last-modified time |
| `{script:C:\path\script.ps1}` | Output of a `.ps1`, `.vbs`, `.js`, `.cmd` or `.bat` script (10 s limit) |

`{{` and `}}` give a literal brace. A field DeskInfo doesn't know stays visible as `{Name}`, so
typos are easy to spot.

Network values are sorted so the adapter with a default gateway comes first. That's the one
carrying traffic, so on a dock it's usually the dock's Ethernet.

## Coming from BgInfo

| BgInfo | DeskInfo |
|---|---|
| Fields (IP, DNS, disks, OS...) | 37 built-in fields |
| Custom fields: environment, registry, WMI, file, file version/time, VBScript | `{env:}`, `{reg:}`, `{wmi:}`, `{wmiq:}`, `{file:}`, `{fileversion:}`, `{filetime:}`, `{script:}` |
| Rich text editor | Per-line `style`, separators and spacers |
| Position, monitors, text width | 9 positions, all or primary monitor, `maxValues`, `textWidthLimit` |
| Background: wallpaper, colour, image + fit | `background.mode` with Fill, Fit, Stretch, Center, Tile or Span |
| Timer | `--watch` (event-driven) plus `refreshMinutes` |
| Database | `export`: CSV or JSON, append or overwrite, network paths fine |
| `.bgi` profiles | JSON profiles: **Open…** / **Save as…** in the app, `--config` on the command line. Your `.bgi` files can be read too: see below |
| Popup window | Tray icon **Show info**, or `DeskInfo.exe --info` |
| Logon screen background | Not included |

### Using your BgInfo `.bgi` files

DeskInfo can read BgInfo's `.bgi` files. It never changes them.

- **In the settings app:** **Open…** and pick the `.bgi` file. It's converted, and a message
  lists anything to check. **Save** writes the result next to it as a `.json` file with the
  same name.
- **On the command line:** `DeskInfo.exe --config C:\path\file.bgi` converts it each time it
  runs. Anything that couldn't be converted is written to the log.

What's converted:

| BgInfo | DeskInfo |
|---|---|
| Each line of text | A line: the text before the first tab is the label, the rest is the value |
| Built-in fields such as `<IP Address>` | The matching field, such as `{IPv4}` |
| Custom fields: registry value, environment variable, WMI query, file contents, file version, file time stamp | `{reg:...}`, `{env:...}`, `{wmiq:...}`, `{file:...}`, `{fileversion:...}`, `{filetime:...}` |
| Position: top left, top center, top right, center, center right, bottom left | `position` |
| Limit lines to N inches wide (when not the default 22) | `textWidthLimit` |
| Font, size, colour, bold (from the first line) | `font`, `fontSize`, `labelColor`, `valueColor`, `valueBold` |
| Lines styled differently from the first | A per-line `style` |
| Empty lines | Spacers |
| Copy user's wallpaper / image / colour (Wallpaper Position "None" = colour only, "Center" = centred picture) | `background` |
| Opaque text box | An opaque panel in the background colour (otherwise no panel) |

Not converted yet: the other three positions (a note tells you to set it on the Layout page),
BgInfo's multi-monitor setting (DeskInfo draws on all monitors unless you change it), the other
wallpaper positions (fill, fit, tile...), database logging, and VB Script custom fields. If you
have `.bgi` files that use those, sending one along helps add them. BgInfo's "compensate for the
taskbar" option isn't needed: DeskInfo always keeps the text clear of the taskbar.
