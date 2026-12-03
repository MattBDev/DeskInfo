# DeskInfo

A BgInfo-style tool: it draws system information onto your desktop wallpaper. Unlike BgInfo, it doesn't break the wallpaper when you dock or undock a laptop.

It comes in two parts:

- **`DeskInfo.exe`**: the engine. It's a ~550 KB native Rust exe with no runtime to install. It draws the info, and with `--watch` it stays resident using about 1.4 MB of private memory, a 1 MB working set and 0% CPU while idle.
- **`Settings\DeskInfoSettings.exe`**: an optional WinUI 3 settings app with a live preview. It only runs while it's open, and it carries its own Windows App Runtime, so nothing needs to be installed.

## Why BgInfo breaks your wallpaper

BgInfo makes one bitmap at the resolution of one screen and applies it to every monitor with the "Tile" or "Center" style. It also overwrites your real wallpaper setting. When you plug into monitors with a different resolution or DPI, Windows gets one image of the wrong size for each screen, so it shrinks it and tiles it. You get the small repeating picture.

DeskInfo works differently:

| | BgInfo | DeskInfo |
|---|---|---|
| Image size | one bitmap for everything | **one image per monitor, at that monitor's exact native resolution** |
| How it's applied | Tile/Center, one wallpaper for all monitors | **per-monitor wallpaper (`IDesktopWallpaper`) with "Fill"** |
| Original wallpaper | overwritten and lost | **remembered** (plus a private backup copy) and redrawn under the text each time. You can get it back with `--restore` |
| Dock/undock, resolution change | stays wrong until next logon | `--watch` mode **redraws automatically** about 2 seconds after the displays settle |
| High-DPI laptop + 1080p monitor | text is tiny on one, huge on the other | **text is scaled per monitor DPI**, so it's the same physical size everywhere |
| Taskbar | text can sit underneath it | placed inside the **work area** |
| IP changes when you dock (Ethernet, VPN) | stale | redrawn on network change |
| Windows 11 "Windows 10" ProductName bug | shows wrong OS | fixed using the build number |

Even if Windows re-applies the wallpaper before DeskInfo redraws (for example in the second right after docking), the style is "Fill". The worst case is a slightly scaled image for a moment, never tiling.

## Install

1. Download `DeskInfo-win-x64.zip` (or `-arm64`) from the [releases](https://github.com/MattBDev/DeskInfo/releases) or from the latest [build](https://github.com/MattBDev/DeskInfo/actions), and extract it somewhere permanent, for example `%LOCALAPPDATA%\Programs\DeskInfo\`.
2. If BgInfo was running, remove it from Startup and set your real wallpaper again.
3. Open `Settings\DeskInfoSettings.exe`, arrange the info, then go to **Behavior** and turn on **Draw the info when I sign in** and **Keep it up to date**.

You can do the same from a terminal:

```bat
DeskInfo.exe --install --watch
```

To remove it and get your wallpaper back:

```bat
DeskInfo.exe --uninstall
```

The settings app is optional. `DeskInfo.exe` on its own does everything, and you can edit `config.json` by hand.

### Run-once mode, like BgInfo

`DeskInfo.exe --install` without `--watch` renders at logon and exits. It still fixes the tiling, because each image matches its monitor and uses Fill. The text just isn't refreshed when you dock until the next logon or a manual run.

### What `--watch` costs

The watcher doesn't poll. It sleeps on Windows events: display change, DPI/work-area change, network address change, unlock/reconnect, resume, wallpaper change, and config file save. Redraws are debounced by 2 seconds.

The watcher never draws anything itself. Each redraw runs a short-lived `DeskInfo.exe` that loads Direct2D, DirectWrite, WIC and WMI, sets the wallpapers and exits. The resident process only keeps the window it listens with, and the drawing DLLs are delay-loaded so they're never mapped into it. CI measures it on every build, next to an empty program that does nothing but create a hidden window:

| | Private memory | Working set | Threads |
|---|---|---|---|
| Empty windowed program (the Windows floor) | 1,224 KB | 7,112 KB | 4 |
| `DeskInfo.exe --watch`, idle | 1,448 KB | 1,000 KB | 4 |

So DeskInfo adds about 220 KB to what Windows charges any windowed process. That floor comes from the system DLLs every GUI process loads (user32, gdi32, advapi32, and COM, which `sechost.dll` pulls in), and three of the four threads are Windows' own loader workers. Idle CPU over 10 s measures as 0. Turning on the tray icon also loads the shell (`shell32.dll`) into the watcher. `refreshMinutes` adds a timed redraw, for example to keep `{Uptime}` current. `trayIcon: true` adds a notification-area icon with Show info, Refresh now, Settings…, Stop watching, and Restore wallpaper.

## BgInfo features and how DeskInfo does them

| BgInfo | DeskInfo |
|---|---|
| Fields (IP, DNS, disks, OS, …) | 37 built-in fields: see the **All fields** list on the Content page, or `DeskInfo.exe --tokens` |
| Custom fields: environment, registry, WMI, file, file version/time, VBScript | `{env:}`, `{reg:}`, `{wmi:Class.Prop}`, `{wmiq:[namespace\|]SELECT … WHERE …}`, `{file:}`, `{fileversion:}`, `{filetime:}`, and `{script:}` for `.ps1`, `.vbs`, `.js`, `.cmd` and `.bat` (stdout, 10 s limit) |
| Rich text editor (fonts, sizes, bold/italic/underline, colors, alignment per line) | Per-line `style` with font, size, bold, italic, underline, value and label colors, and left/center/right alignment, plus separators and blank lines |
| Position (9 spots), monitors, limit lines / text width | 9 positions, all or primary monitor, `maxValues` per line, `textWidthLimit` with ellipsis |
| Background: wallpaper, color, image + fit | `background.mode` Wallpaper / Color / Image with Fill, Fit, Stretch, Center, Tile or Span |
| Timer / refresh | `--watch` (event-driven) + `refreshMinutes` |
| Database (inventory to a file) | `export`: CSV or JSON (JSON Lines when appending), append or overwrite, UNC paths fine |
| `.bgi` profiles | JSON profiles: **Open…** / **Save as…** in the app, `--config file.json` on the command line |
| Popup window with the values | Tray icon **Show info**, or `DeskInfoSettings.exe --info` (with Copy) |
| Logon screen background | Not included (by request) |

## Commands

```
DeskInfo.exe                      Render once and exit
DeskInfo.exe --watch              Stay resident and redraw on dock/undock/DPI/network/unlock/wallpaper change
DeskInfo.exe --install [--watch]  Run at logon (HKCU Run key, no admin)
DeskInfo.exe --uninstall          Remove from logon, stop the watcher, restore the wallpaper
DeskInfo.exe --restore            Restore the original wallpaper (stays installed)
DeskInfo.exe --stop               Stop the watcher
DeskInfo.exe --recapture          Treat whatever is on screen now as the new original
DeskInfo.exe --preview [dir] [--out file.png] [--monitor primary|N] [--size WxH --dpi N]
                                  Render PNGs without touching the desktop
DeskInfo.exe --export             Write the inventory row only
DeskInfo.exe --settings | --edit  Open the settings app | the config in Notepad
DeskInfo.exe --info | --info-json Show the current values | print them as JSON
DeskInfo.exe --tokens [--json] | --fonts
DeskInfo.exe --config file.json   Use a specific config (profile)
```

## Configuration

The config is looked up in this order:

1. `config.json` next to `DeskInfo.exe` (portable mode, handy for pushing to many PCs)
2. `%APPDATA%\DeskInfo\config.json`, which is created with defaults on first run

Only include what you want to change. Configs from DeskInfo v1 still work (`wallpaperOverride` and `fallbackBackgroundColor` are migrated).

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

| Setting | Default | Notes |
|---|---|---|
| `position` | `TopRight` | `TopLeft`, `TopCenter`, `TopRight`, `CenterLeft`, `Center`, `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight` |
| `margin` | `24` | Gap from the work-area edge, in DIPs (scaled per monitor) |
| `monitors` | `All` | `All` or `Primary`. Other monitors still get a correctly sized wallpaper |
| `textWidthLimit` | `0` | Max value width in DIPs. Longer values end in "…" |
| `font`, `fontSize`, `titleFontSize` | `Segoe UI`, `10`, `20` | Points at 100% scaling, scaled per monitor DPI |
| `titleColor`, `labelColor`, `valueColor` | white | `#RRGGBB`, `#AARRGGBB` or a color name |
| `titleAlign`, `valueBold`, `textShadow` | `Left`, `true`, `true` | |
| `panelColor`, `panelPadding`, `panelCornerRadius` | `#73000000`, `16`, `10` | Alpha 0 turns the panel off |
| `title` | `{ComputerName}` | `""` for none |
| `lines[]` | 15 common fields | `label`, `value`, `type` (`Line`/`Separator`/`Spacer`), `maxValues`, `style` {`font`, `fontSize`, `bold`, `italic`, `underline`, `color`, `labelColor`, `align`} |
| `hideEmptyLines`, `hideVirtualAdapters` | `true`, `true` | Virtual = Hyper-V switches, WSL, VMware/VirtualBox host adapters, Bluetooth, VPN taps, Docker, … |
| `background` | Wallpaper | `mode` `Wallpaper`/`Color`/`Image`, `color`, `image`, `imagePosition` |
| `refreshMinutes`, `trayIcon` | `0`, `false` | `--watch` only |
| `export` | off | `enabled`, `path`, `format` `Csv`/`Json`, `mode` `Append`/`Overwrite` |

Network values are sorted so the adapter with a default gateway comes first. That's the one carrying traffic, so on a dock it's usually the dock's Ethernet.

## Notes and limits

- **Windows Spotlight and slideshows** change the wallpaper by themselves. Any static wallpaper, from BgInfo or DeskInfo, turns them off. DeskInfo captures the picture that's showing when it first runs.
- If the captured picture is an old BgInfo bitmap, set your real wallpaper again and run `DeskInfo.exe --recapture`.
- Only the desktop wallpaper is changed, not the lock or logon screen.
- Files: rendered images are in `%LOCALAPPDATA%\DeskInfo\rendered`, backups of your originals in `%LOCALAPPDATA%\DeskInfo\originals`, and the log is `%LOCALAPPDATA%\DeskInfo\deskinfo.log`.
- The binaries aren't code-signed, so SmartScreen may warn the first time ("More info → Run anyway").

## Building from source

You need Rust (stable, 1.95 or newer) with the MSVC toolchain, on Windows:

```bat
cd engine
cargo build --release
cd ..\settings
cargo build --release
```

The settings build downloads the Windows App Runtime from NuGet and stages it next to `DeskInfoSettings.exe` (`windows-reactor-setup`). To put a package together, copy the runtime files and the exe from `settings\target\release` into a `Settings` folder next to `DeskInfo.exe`. CI does this in `.github/workflows/build.yml`.

- `engine/`: config, templates, layout and export are platform-neutral and unit-tested (`cargo test`). `sysinfo`, `render` (Direct2D/DirectWrite/WIC), `engine` (IDesktopWallpaper), `watch` (event loop and tray) and `main` (CLI) are Windows-only.
- `settings/`: WinUI 3 app built with [windows-reactor](https://crates.io/crates/windows-reactor) (preview). It shares the engine's `config.rs` and calls `DeskInfo.exe` for previews, fields and fonts.
- `ci/`: smoke tests that run on the Windows runner (previews at 1080p/96 dpi and 4K/144 dpi, every field, export, apply/restore, watcher memory and CPU, settings screenshots).
- `docs/NOTES.md`: design notes (why MinGW shows up, Reactor, SHA-256 checkout, future MSIX).
