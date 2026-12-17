# Configuration reference

The settings window edits all of this for you. This page is for editing `config.json` by hand or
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
| `style` | Optional per-line overrides: `font`, `fontSize`, `bold`, `italic`, `underline`, `color`, `labelColor`, `align` (`Left`, `Center`, `Right`), `bullet` (`true` puts a • before the line) |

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
| `{picture:logo.png\|width=120\|transparent}` | A picture: see [Pictures](#pictures) |

`{{` and `}}` give a literal brace.

### Formatting part of a line

`{style:...}` ... `{/style}` formats the text between them, in a label or a value. This is what
the settings window's Content editor writes when you make a word bold or change its colour:

```text
{style:b}User{/style}                         bold
{style:i|color=#FFFF0000}{OS}{/style}         italic and red
{style:font=Consolas|size=12}{IPv4}{/style}   another font and size (points)
{style:b=0}plain{/style}                      not bold, in a value that is bold
```

Options are separated by `|`: `b`, `i` and `u` (bold, italic, underline; `=0` turns one off),
`font=`, `size=` and `color=#AARRGGBB`. Anything not given keeps the line's own look. Spans can
cross fields, but not line breaks: a multi-line value is split into one span per line. A field DeskInfo doesn't know stays visible as `{Name}`, so
typos are easy to spot.

Network values are sorted so the adapter with a default gateway comes first. That's the one
carrying traffic, so on a dock it's usually the dock's Ethernet.

## Pictures

A `{picture:...}` field draws a picture where it is: on a line of its own (a logo above the
information, say), or inside a label or value, between words. In the settings window, use **Add
picture** on the Content page, or **Insert picture…** in a line's editor.

```text
{picture:logo.png}                          the picture at its own size
{picture:logo.png|width=120}                120 pixels wide at 100 % scaling; the height follows
{picture:logo.png|width=120|transparent}    and the background colour made see-through
{picture:%ProgramData%\Corp\logo.png}        environment variables work too
```

- **Where the file is:** a path without a drive is looked up in the **profile's folder**. Keep
  a profile and its pictures in one folder and they can be copied to another PC together. The
  settings window stores a picture from that folder this way.
- **Formats:** PNG, JPEG, BMP, GIF and TIFF always. WebP and HEIC need Windows' codec for them,
  which is built into Windows 11; on Windows 10 install "WebP Image Extensions" or "HEIF Image
  Extensions" from the Microsoft Store.
- **Transparency:** transparent parts of a PNG, WebP, GIF or TIFF stay transparent. For a logo
  saved without transparency (on a white background, say), `transparent` makes the colour of its
  top-left pixel see-through.
- **Size and sharpness:** `width` is in pixels at 100 % scaling, like every size in DeskInfo, so
  the picture is the same size on every screen. It's shrunk once, with a high-quality filter, to
  exactly the pixels drawn, so it stays sharp on 4K and 150 % screens. It's never wider than
  the panel.
- **A line with only a picture** starts at the panel's left edge (or its centre or right, with
  the line's alignment), not in the value column.
- **Text outputs** (the inventory export, `--info`, `--info-json`) leave pictures out.
- A picture that can't be read is left out and noted in the log; the rest of the line still
  shows.

### Compared with BgInfo's pictures

| | BgInfo | DeskInfo |
|---|---|---|
| Storage | An uncompressed bitmap written out as text inside the `.bgi` file and the registry. A 831×831 logo takes 4.15 MB, in every profile that uses it | A normal picture file. The same logo imported from BgInfo is a 352 KB PNG, and profiles share it |
| Size limit | Registry limits; large pictures fail | None |
| Memory and speed | Reads and decodes all of it on every run, then shrinks it while drawing | Decodes it once per run, keeps only the pixels drawn, and shares it between monitors |
| Appearance | Scaled by GDI, not aware of display scaling | High-quality scaling to each monitor's DPI |
| Transparency | None | PNG/WebP/GIF/TIFF transparency, plus `transparent` for other pictures |
| Formats | Bitmaps | PNG, JPEG, BMP, GIF, TIFF, WebP, HEIC |
| Pictures inside text | Yes | Yes |
| Changing a picture | Insert it again in BgInfo's editor | Replace the file, or pick another |

Where DeskInfo is not better:

- It doesn't draw **vector** WMF or EMF drawings (pictures made of shapes rather than pixels).
  They're legacy formats; SVG is their modern successor. Pictures inserted into BgInfo from image
  files are pixel pictures, and are converted.
- A profile with pictures is a **folder** rather than one file. Relative paths keep it together.
- **`--config file.bgi`** re-reads the whole `.bgi` on every run, as BgInfo does. Open it in the
  settings window and save it as `.json` instead: that's the recommended way.
- **Memory between runs:** both programs draw the wallpaper and exit, so there's no difference.

## Coming from BgInfo

| BgInfo | DeskInfo |
|---|---|
| Fields (IP, DNS, disks, OS...) | 37 built-in fields |
| Custom fields: environment, registry, WMI, file, file version/time, VBScript | `{env:}`, `{reg:}`, `{wmi:}`, `{wmiq:}`, `{file:}`, `{fileversion:}`, `{filetime:}`, `{script:}` |
| Rich text editor, Insert Image | Per-line `style`, separators, spacers and [pictures](#pictures) |
| Position, monitors, text width | 9 positions, all or primary monitor, `maxValues`, `textWidthLimit` |
| Background: wallpaper, colour, image + fit | `background.mode` with Fill, Fit, Stretch, Center, Tile or Span |
| Starting `Bginfo.exe` (dialog with a 10 s countdown) | The same: `DeskInfo.exe` opens the settings window with the countdown |
| Command line: `file.bgi /timer:0 /silent /nolicprompt /popup /log:` | The same switches work ([commands.md](commands.md#bginfos-command-line)) |
| Re-running on a schedule to stay current | `--watch` (event-driven) plus `refreshMinutes` |
| Database | `export`: CSV or JSON, append or overwrite, network paths fine |
| `.bgi` profiles | JSON profiles: **Open…** / **Save as…** in the app, `--config` on the command line. Your `.bgi` files can be read too: see below |
| Popup window (`/popup`) | `/popup` works too; also the tray icon's **Show info**, or `DeskInfo.exe --info` |
| Logon screen background | Not included |

### Using your BgInfo `.bgi` files

DeskInfo can read BgInfo's `.bgi` files. It never changes them.

- **In the settings window:** **Open…** and pick the `.bgi` file. It's converted, and a message
  lists anything to check. **Save** writes the result next to it as a `.json` file with the
  same name.
- **On the command line:** `DeskInfo.exe C:\path\file.bgi /timer:0`, the same line BgInfo
  takes, or `DeskInfo.exe --config C:\path\file.bgi`. It's converted each time it runs. Anything that couldn't be converted is written to the log. Opening it in the settings
  app and saving it as `.json` is the recommended way: the profile then loads faster and can be
  edited.

What's converted:

| BgInfo | DeskInfo |
|---|---|
| Each line of text | A line: the text before the first tab is the label, the rest is the value |
| Built-in fields such as `<IP Address>` | The matching field, such as `{IPv4}` |
| Custom fields: registry value, environment variable, WMI query, file contents, file version, file time stamp | `{reg:...}`, `{env:...}`, `{wmiq:...}`, `{file:...}`, `{fileversion:...}`, `{filetime:...}` |
| Position: all nine | `position` |
| Multiple monitors: primary only, or all | `monitors` |
| Limit lines to N inches wide (when not the default 22) | `textWidthLimit` |
| Font, size, colour, bold (from the first line) | `font`, `fontSize`, `labelColor`, `valueColor`, `valueBold` |
| Lines styled differently from the first, italic or underlined lines, and centred or right-aligned lines | A per-line `style` |
| Empty lines | Spacers |
| Copy user's wallpaper / image / colour, and every Wallpaper Position ("None" = colour only, center, tile, stretch, fit, fill, span) | `background` |
| Opaque text box | An opaque panel in the background colour (otherwise no panel) |
| Inserted pictures, on their own line or inside text | `{picture:...}` fields. The picture is saved as a PNG (JPEG pictures stay JPEG); see [Pictures](#pictures) |
| Bulleted lines | A "• " in front of the label |

Not converted, with a note telling you what to do instead:

- **A monitor picked by its location** ("monitor located at..."): DeskInfo draws on all
  monitors or only the primary one, so it's set to all.
- **Database logging:** DeskInfo writes a CSV or JSON file instead of an Access, Excel or text
  log. Turn it on on the Behavior page.
- **VB Script custom fields:** an imported file never runs a script by itself. Rewrite the
  script in PowerShell and add it with `{script:...}`.
- **Vector pictures** (WMF or EMF drawings made of shapes): legacy formats DeskInfo doesn't
  draw. Add the picture again from a PNG, JPEG or WebP file.

Imported pictures wait in `%LOCALAPPDATA%\DeskInfo\pictures`. When you save the profile, the
settings window copies them next to it.

Ignored because DeskInfo doesn't need them: BgInfo's desktop and bitmap settings, and "compensate
for the taskbar" (DeskInfo always keeps the text clear of the taskbar). Every setting in a
`.bgi` file, and what DeskInfo does with it, is in [The `.bgi` file format](bgi-format.md).
