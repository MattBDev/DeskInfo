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
- is one program that starts like BgInfo: double-click `DeskInfo.exe` and its settings window
  opens with BgInfo's 10-second countdown; `DeskInfo.exe /timer:0` just draws. BgInfo's
  command lines work unchanged (see [below](#replacing-bginfo-in-a-script));
- is one file, about 4.5 MB, like `Bginfo.exe`. The settings window is packed inside it and
  uses the Windows App Runtime that Windows 11 PCs already have;
- is light: the always-running part uses about 1.5 MB of memory and no CPU while idle. The
  settings window's code is only unpacked and loaded while the window is open (details in
  [docs/NOTES.md](docs/NOTES.md)).

## Install

1. Download `DeskInfo-win-x64.exe` (or `-arm64`) from the
   [releases](https://github.com/MattBDev/DeskInfo/releases), rename it `DeskInfo.exe` if you
   like, and put it somewhere permanent, for example `%LOCALAPPDATA%\Programs\DeskInfo\` or
   next to your BgInfo files.
2. If BgInfo was running, remove it from Startup and set your real wallpaper again.
3. Double-click `DeskInfo.exe`. As with BgInfo, the settings window opens and counts down from
   10: if you leave it alone, DeskInfo draws and closes. Click anywhere to stop the countdown,
   choose what to show, then on the **Behavior** page turn on **Draw the info when I sign in**
   and **Keep it up to date**. (Later, `DeskInfo.exe --settings` or the tray icon's
   **Settings…** opens the window with no countdown.)

That one file is all of DeskInfo. Nothing else needs installing, and no administrator rights are
needed.

**The settings window** needs Windows 11 and the Windows App Runtime 2.7 or later, which
Windows installs for Store apps, so most PCs already have it. If a PC doesn't, everything else
still works: a double-click draws straight away (no countdown), `--settings` opens the config
file in Notepad, the log says what's missing, and
[Microsoft's installer](https://aka.ms/windowsappsdk) adds it. The first time a window opens,
DeskInfo unpacks it into `%LOCALAPPDATA%\DeskInfo\ui\` (about 15 MB); drawing and the
watcher never do.

Windows may warn the first time you run it, because the files aren't code-signed. Choose
**More info → Run anyway**.

## Using the settings window

- **Content**: the title and the lines, edited like a document: each line is a label, Tab,
  then its value. The toolbar sets the font, size, bold, italic, underline, colour, bullets and
  alignment of any word, and inserts fields (**Insert field** searches them), pictures and
  separators. Pictures can be resized and can sit inside a line of text.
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

### Replacing BgInfo in a script

DeskInfo understands BgInfo's command line: a `.bgi` file named on its own, `/timer:N`,
`/popup`, `/silent`, `/log:<file>`, `/nolicprompt` and `/accepteula`. So a logon script only
needs the exe's path changed:

```bat
@echo off
CALL "C:\DeskInfo\DeskInfo.exe" "C:\BGInfo\default.bgi" /timer:0 /nolicprompt
```

draws `default.bgi` with no window and exits, as `Bginfo64.exe` did. The `.bgi` file is read
as it is, never changed. Without `/timer:0` the settings window opens with the countdown, as
BgInfo's dialog does. `/taskbar`, `/all` and `/rtf` aren't supported; DeskInfo exits with an
error rather than doing something else. The full mapping is in
[docs/commands.md](docs/commands.md#bginfos-command-line).

All commands are listed in [docs/commands.md](docs/commands.md). All settings, and how BgInfo
features map to DeskInfo, are in [docs/configuration.md](docs/configuration.md).

## FAQ

**I double-clicked DeskInfo.exe, the window counted down, the wallpaper changed, and then it disappeared. Is that right?**
Yes. Run on its own, it shows its settings for 10 seconds, then draws the info once and exits,
like BgInfo. The wallpaper stays. Click in the window to stop the countdown. To keep
it up to date when you dock, undock or change networks, turn on **Keep it up to date** on the
settings window's **Behavior** page (or run `DeskInfo.exe --install --watch`). Then one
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
Yes. On the command line it works as it did with BgInfo: `DeskInfo.exe file.bgi /timer:0`.
In the settings window, click **Open…** and choose it. It's converted (your `.bgi` isn't
changed) and saved as a DeskInfo profile, with any pictures it holds saved next to it. Details are in
[docs/configuration.md](docs/configuration.md#using-your-bginfo-bgi-files).

**Can I deploy one config to many PCs?**
Yes. Put `config.json` next to `DeskInfo.exe`, and every PC running that copy uses it.

## Building from source

You need, on Windows:

- [Rust](https://rustup.rs) (stable, 1.95 or newer) with the MSVC toolchain, for the engine.
- The [.NET 10 SDK](https://dotnet.microsoft.com/download), for the settings window. Its Native
  AOT compile also needs Visual Studio's "Desktop development with C++" workload.

One command builds the whole app into `dist\DeskInfo\DeskInfo.exe`, the single file:

```bat
cd settings
dotnet publish -c Release -r win-x64 -o ..\dist\DeskInfo
```

It compiles the settings window to `DeskInfo.dll`, then runs `cargo build` for `DeskInfo.exe`,
which packs the DLL and its XAML files inside. How the two fit together is in
[docs/guide/09-one-program.md](docs/guide/09-one-program.md). (If the link step fails with
"'vswhere.exe' is not recognized", add `%ProgramFiles(x86)%\Microsoft Visual Studio\Installer`
to `PATH`, or build from a Developer PowerShell.)

### Running it from source

After the publish above, `dist\DeskInfo\DeskInfo.exe` is the real app: no flags opens the
window with BgInfo's countdown, `--settings` opens it without, `/timer:0` draws once, `--watch`
stays running.

While working on one half, there are quicker loops:

```bat
:: the engine on its own: draw once and exit (add --watch to stay running and redraw on dock/undock)
cd engine
cargo run -- --watch

:: the settings window on its own (a Debug build, quick to rebuild)
cd settings
winapp run
:: or: dotnet run
```

`cargo run -- <flags>` passes the flags to DeskInfo; the full list is in
[docs/commands.md](docs/commands.md). Use `--preview --out test.png` to draw to a file without
touching your real wallpaper. This engine-only exe has no window packed in, so its `--settings`
opens Notepad and no flags draws straight away.

The Debug build of the settings window is a normal .NET program with only the windows. It runs
the engine for the preview and for **Save and apply** from a source checkout's
`engine\target\debug` or `engine\target\release`, so build the engine once with `cargo build`.
If it can't find it, the preview says so and how to build it. Both commands open your real
profile; to try changes on a copy, pass one after `--`, e.g.
`winapp run . -- --config %TEMP%\test.json`. It uses the installed Windows App Runtime too.
Close the window before rebuilding: Windows won't let the build overwrite a running exe.

CI builds and tests both architectures in
[`.github/workflows/build.yml`](.github/workflows/build.yml). Design notes and memory
measurements are in [docs/NOTES.md](docs/NOTES.md).

## Want to understand or change the code?

Start at [docs/guide/](docs/guide/README.md). It's written for students who know Java or Python
and explains the Rust, the C pointers and strings, and the Windows ideas the code uses, then
walks through a redraw step by step.

## BgInfo

DeskInfo is an independent program, not made, supported or endorsed by Microsoft or
Sysinternals. BgInfo is Microsoft's. DeskInfo contains no BgInfo code or files and doesn't need
BgInfo installed; it reads `.bgi` files, whose format was worked out only by saving files in
BgInfo and comparing them ([docs/bgi-format.md](docs/bgi-format.md)), never by taking BgInfo
apart, which its licence forbids.
