# DeskInfo

DeskInfo writes information about your computer (name, IP address, Windows version, disks and
more) onto your desktop wallpaper, like Microsoft's BgInfo. Unlike BgInfo, it doesn't break your
wallpaper when you dock or undock a laptop.

## Why not just use BgInfo?

BgInfo makes **one** image and stretches or tiles it across all your monitors. When you plug into
a dock, the screens change size but the image doesn't, so you get a small repeating picture
until the next logon.

DeskInfo makes **one image per monitor, at that monitor's exact size**, and redraws automatically
about 2 seconds after your monitors change. It also:

- keeps your own wallpaper underneath the text, and can put it back (`--restore`);
- scales the text for each monitor, so it's the same size on a 4K laptop and a 1080p monitor;
- keeps the text clear of the taskbar;
- updates when your IP address changes (Wi-Fi to Ethernet, VPN);
- is small: about 550 KB, and the always-running part uses about 1.4 MB of memory and no CPU
  while idle (details in [docs/NOTES.md](docs/NOTES.md)).

## Install

1. Download `DeskInfo-win-x64.zip` (or `-arm64`) from the
   [releases](https://github.com/MattBDev/DeskInfo/releases) and extract it somewhere permanent,
   for example `%LOCALAPPDATA%\Programs\DeskInfo\`.
2. If BgInfo was running, remove it from Startup and set your real wallpaper again.
3. Open `Settings\DeskInfoSettings.exe`, choose what to show, then on the **Behavior** page turn
   on **Draw the info when I sign in** and **Keep it up to date**.

Nothing else needs installing, and no administrator rights are needed.

Windows may warn the first time you run it, because the files aren't code-signed. Choose
**More info → Run anyway**.

## Using the settings app

- **Content**: the title and the lines. Click **All fields** to see everything you can show, or
  search for a field while editing a line. **Add picture** puts a logo in the panel; pictures
  can also go inside a line of text.
- **Appearance**, **Layout**, **Background**: fonts, colours, position, and what goes behind
  the text.
- **Behavior**: start at sign-in, the tray icon, timed refresh, and the inventory export.

The preview on the right updates as you type. **Save and apply** puts it on your desktop.

## From the command line

```bat
DeskInfo.exe --install --watch
```

starts DeskInfo at every sign-in and keeps it up to date. To remove it and get your wallpaper
back:

```bat
DeskInfo.exe --uninstall
```

All commands are listed in [docs/commands.md](docs/commands.md). All settings, and how BgInfo
features map to DeskInfo, are in [docs/configuration.md](docs/configuration.md).

## FAQ

**I double-clicked DeskInfo.exe, the wallpaper changed, and then it disappeared. Is that right?**
Yes. Run on its own, it draws the info once and exits, like BgInfo. The wallpaper stays. To keep
it up to date when you dock, undock or change networks, turn on **Keep it up to date** on the
settings app's **Behavior** page (or run `DeskInfo.exe --install --watch`). Then one
`DeskInfo.exe` stays running, using about 1.4 MB of memory, and a second one appears for a
moment each time it redraws.

**My Windows Spotlight or slideshow stopped changing.**
Any fixed wallpaper turns those off, whether from BgInfo or DeskInfo. DeskInfo uses the picture
that was showing when it first ran.

**DeskInfo is drawing on top of an old BgInfo image.**
Set your real wallpaper again, then run `DeskInfo.exe --recapture`.

**Does it change the lock screen?**
No, only the desktop wallpaper.

**Something isn't working.**
Look in `%LOCALAPPDATA%\DeskInfo\deskinfo.log`. Every redraw and error is logged there.

**Can I use my BgInfo `.bgi` file?**
Yes. In the settings app, click **Open…** and choose it. It's converted (your `.bgi` isn't
changed) and saved as a DeskInfo profile, with any pictures it holds saved next to it. Details are in
[docs/configuration.md](docs/configuration.md#using-your-bginfo-bgi-files).

**Can I deploy one config to many PCs?**
Yes. Put `config.json` next to `DeskInfo.exe`, and every PC running that copy uses it.

## Building from source

You need [Rust](https://rustup.rs) (stable, 1.95 or newer) with the MSVC toolchain, on Windows:

```bat
cd engine
cargo build --release
cd ..\settings
cargo build --release
```

### Running it from source

DeskInfo is two programs. Build both once (above), then:

| Program | What it is | Run it from the repo root |
|---|---|---|
| **DeskInfo** (the normal app) | Draws the info on your wallpaper | `engine\target\release\DeskInfo.exe` |
| **DeskInfo Settings** | The window where you choose what to show | `settings\target\release\DeskInfoSettings.exe` |

Or without building a release first:

```bat
:: the normal app: draw once and exit (add --watch to stay running and redraw on dock/undock)
cd engine
cargo run -- --watch

:: the settings app
cd settings
cargo run
```

`cargo run -- <flags>` passes the flags to DeskInfo; the full list is in
[docs/commands.md](docs/commands.md). Use `--preview --out test.png` to draw to a file without
touching your real wallpaper.

The settings app runs `DeskInfo.exe` for the preview and for **Save and apply**. It looks in its
own folder, then the one above it (the zip layout). In a source checkout the two exes are in
different `target` folders, so copy `engine\target\release\DeskInfo.exe` into
`settings\target\release\` before using those. Likewise `DeskInfo.exe --settings` only works from the
zip layout, where `Settings\DeskInfoSettings.exe` sits next to `DeskInfo.exe`.

Don't use `winapp run` for the settings app; see [docs/NOTES.md](docs/NOTES.md) for why.

The settings build downloads the Windows App Runtime from NuGet and puts it next to
`DeskInfoSettings.exe`. To package it, copy the exe and those runtime files from
`settings\target\release` into a `Settings` folder next to `DeskInfo.exe`. CI does this in
[`.github/workflows/build.yml`](.github/workflows/build.yml). Design notes and memory
measurements are in [docs/NOTES.md](docs/NOTES.md).

## Want to understand or change the code?

Start at [docs/guide/](docs/guide/README.md). It's written for students who know Java or Python
and explains the Rust, the C pointers and strings, and the Windows ideas the code uses, then
walks through a redraw step by step.
