# DeskInfo

A BgInfo-style tool: it draws system information onto your desktop wallpaper. Unlike BgInfo, it doesn't break the wallpaper when you dock or undock a laptop.

It's a single ~60 KB `.exe` for .NET Framework 4.8, which ships with every Windows 10 and Windows 11 install, so you don't need to install anything.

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

## Quick start

1. Set the wallpaper you want in **Settings → Personalization → Background** as usual. If BgInfo was running, set your real wallpaper again first and remove BgInfo from Startup.
2. Copy `DeskInfo.exe` somewhere permanent, for example `%LOCALAPPDATA%\Programs\DeskInfo\`.
3. Open a terminal there and run:

```bat
DeskInfo.exe --install --watch
```

This adds DeskInfo to your logon (HKCU Run key, no admin needed) and starts the watcher.

To remove it and get your wallpaper back:

```bat
DeskInfo.exe --uninstall
```

### Run-once mode, like BgInfo

If you'd rather nothing stays running, use `DeskInfo.exe --install` without `--watch`. It renders at logon and exits. It still fixes the tiling problem, because each image matches its monitor and uses Fill. The text just won't refresh until the next logon or a manual run when you change monitors.

### What `--watch` costs

The watcher doesn't poll. It sleeps on Windows messages: display change, network address change, session unlock/resume, wallpaper change, and config file save. It uses 0% CPU and roughly 15–25 MB of RAM. You can set `refreshMinutes` if you also want a timed refresh, for example to keep uptime current.

## Commands

```
DeskInfo.exe                    Render once and exit
DeskInfo.exe --watch            Stay resident and redraw on dock/undock/DPI/network/unlock/wallpaper change
DeskInfo.exe --install [--watch]  Run at logon
DeskInfo.exe --uninstall        Remove from logon, stop watcher, restore wallpaper
DeskInfo.exe --restore          Restore original wallpaper (stays installed)
DeskInfo.exe --stop             Stop the watcher
DeskInfo.exe --recapture        Treat whatever is on screen now as the new original
DeskInfo.exe --preview C:\tmp   Write the per-monitor PNGs to a folder; don't touch the desktop
DeskInfo.exe --edit             Open the config in Notepad (the watcher redraws when you save)
DeskInfo.exe --tokens           List available {Tokens}
DeskInfo.exe --config file.json Use a specific config file
```

If you change your wallpaper in Settings while the watcher is running, it picks up the new picture automatically. Without the watcher, the next run picks it up.

## Configuration

DeskInfo looks for the config in two places, in this order:

1. `config.json` next to the exe (portable mode; handy for pushing to many PCs)
2. `%APPDATA%\DeskInfo\config.json`, which is created with defaults on first run

You only need to include the settings you want to change. Anything missing uses the default:

```json
{
  "position": "BottomRight",
  "fontSize": 9,
  "panelColor": "#00000000",
  "lines": [
    { "label": "Host",    "value": "{ComputerName}" },
    { "label": "IP",      "value": "{IPv4}" },
    { "label": "Asset",   "value": "{reg:HKLM\\SOFTWARE\\Contoso\\AssetTag}" },
    { "label": "Support", "value": "Call x4357" }
  ]
}
```

| Setting | Default | Notes |
|---|---|---|
| `position` | `TopRight` | `TopLeft`, `TopRight`, `BottomLeft`, `BottomRight`, `Center` |
| `margin` | `24` | Gap from the work-area edge, in DIPs (scaled per monitor) |
| `monitors` | `All` | `All` or `Primary`. The other monitors still get a correctly sized wallpaper |
| `font` | `Segoe UI` | Any installed font |
| `fontSize` / `titleFontSize` | `10` / `20` | Points at 100% scaling. Scaled automatically per monitor |
| `titleColor`, `labelColor`, `valueColor` | white | `#RRGGBB` or `#AARRGGBB` |
| `textShadow` | `true` | |
| `panelColor` | `#73000000` | Translucent panel behind the text. `#00000000` turns it off |
| `panelPadding`, `panelCornerRadius` | `16`, `10` | |
| `title` | `{ComputerName}` | Large heading. Use `""` for none |
| `lines` | (see `--edit`) | `label` and `value`. Values can contain several tokens and plain text |
| `hideEmptyLines` | `true` | Hide a line when all of its tokens are empty (for example, no domain) |
| `hideVirtualAdapters` | `true` | Hide Hyper-V/WSL/VMware/VirtualBox/Bluetooth/VPN-TAP adapters |
| `wallpaperOverride` | `""` | Always use this image instead of your wallpaper (for example, a corporate background) |
| `fallbackBackgroundColor` | `#FF1F2A44` | Used if there's no picture |
| `refreshMinutes` | `0` | Timed redraw in `--watch` mode (0 = events only) |

### Tokens

`{ComputerName} {UserName} {Domain} {DnsDomain} {LogonServer} {OS} {OSVersion} {OSBuild} {Architecture}
{BootTime} {Uptime} {CPU} {Cores} {Memory} {FreeMemory} {Disks} {IPv4} {IPv6} {Subnet} {Gateway} {DNS} {MAC}
{Manufacturer} {Model} {BIOS} {Serial} {TimeZone} {Timestamp}`

Tokens that read from the system:

- `{env:NAME}` – environment variable
- `{reg:HKLM\Path\To\Key\ValueName}` – registry value (HKLM or HKCU)
- `{wmi:Win32_Class.Property}` – WMI query, for example `{wmi:Win32_ComputerSystem.TotalPhysicalMemory}`

Network values are sorted so the adapter that has a default gateway comes first. That's the one actually carrying traffic, so on a dock it's usually the dock's Ethernet.

## Notes and limits

- **Windows Spotlight and slideshow** wallpapers change by themselves. Setting any static wallpaper, whether from BgInfo or DeskInfo, turns them off. DeskInfo captures the picture that's showing when it first runs.
- The first run captures whatever wallpaper is showing. If that's an old BgInfo bitmap, set your real wallpaper again and run `DeskInfo.exe --recapture`.
- DeskInfo only changes the desktop wallpaper, not the lock screen.
- Files: rendered images are in `%LOCALAPPDATA%\DeskInfo\rendered` (old ones are cleaned up automatically). Backups of your originals are in `%LOCALAPPDATA%\DeskInfo\originals`. The log is `%LOCALAPPDATA%\DeskInfo\deskinfo.log`.
- The exe isn't code-signed, so SmartScreen may warn the first time you run it ("More info → Run anyway"). You can build it yourself instead (see below).

## Building from source

You need the .NET SDK (6 or newer), on Windows or Linux:

```
cd src
dotnet build -c Release
```

The output is `src/bin/Release/net48/DeskInfo.exe`. The reference assemblies come from NuGet, so you don't need the .NET Framework targeting pack.

### Source layout

- `Program.cs` – command line, install/uninstall, `--watch` event loop with debounce
- `Engine.cs` – enumerates monitors, remembers originals, renders each monitor, applies it with `IDesktopWallpaper`
- `Renderer.cs` – GDI+ drawing (wallpaper fit modes including Span, the DPI-scaled text panel)
- `SystemInfo.cs` – token expansion and the system information gathering
- `Config.cs` – settings, paths, logging
- `Native.cs` – Win32/COM interop
