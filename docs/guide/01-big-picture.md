# 1. The big picture

## One program, many commands

`DeskInfo.exe` is a single program that does different jobs depending on its command-line flags,
like `git commit` and `git push` are one program. The full list is in
[`docs/commands.md`](../commands.md); the important ones are:

| Command | What happens |
|---|---|
| `DeskInfo.exe` | Open the settings window with a 10-second countdown, then draw and exit, as `Bginfo.exe` does. |
| `DeskInfo.exe /timer:0` | Draw the wallpaper once and exit, no window (BgInfo's switch, for logon scripts). |
| `DeskInfo.exe --watch` | Stay running, and redraw whenever something changes. |
| `DeskInfo.exe --install --watch` | Start the watcher every time you sign in. |
| `DeskInfo.exe --preview <folder>` | Draw the images into a folder without touching the desktop. |
| `DeskInfo.exe --settings` | Open the settings window. |
| `DeskInfo.exe --restore` | Put your own wallpaper back. |

How a command line becomes an action:

```mermaid
flowchart LR
    A["args: --preview shots --size 1920x1080"] --> B["cli::parse<br/>(cli.rs)"]
    B --> C["Command::Preview(PreviewArgs{...})"]
    C --> D["commands::run<br/>(commands.rs)"]
    D --> E["engine::apply<br/>(engine.rs)"]
```

- [`cli.rs`](../../engine/src/cli.rs) turns the text into a `Command` value. It knows nothing about
  Windows, so its unit tests run anywhere.
- [`commands.rs`](../../engine/src/commands.rs) `run` matches on the `Command` and calls the code
  that does the work. Read this function first; it tells you where everything is.

## One program, two languages

Like BgInfo, DeskInfo is one program: the settings window is `DeskInfo.exe --settings`, not a
separate app. Inside, it's two languages:

- the **engine** (Rust, `engine/`) is `DeskInfo.exe` itself: every command, the drawing and the
  watcher;
- the **settings and info windows** (C#, `settings/`) are compiled to `DeskInfo.dll`, which is
  packed inside `DeskInfo.exe` and unpacked and loaded only when a window opens.

The windows use WinUI 3, from the Windows App Runtime that Windows keeps installed for Store
apps, so DeskInfo is one ~4.5 MB file, like `Bginfo.exe`. Chapter 9,
[One program](09-one-program.md), explains how the two halves are joined and why it's a DLL.

## Three processes

A *process* is a running program with its own memory. DeskInfo deliberately uses several:

1. **The watcher** (`--watch`) runs all day, so it must be tiny. It never draws anything. It
   only waits for Windows to say "something changed", and then starts...
2. **a redraw process** (`--redraw <reasons>`). This one loads the graphics libraries, draws, sets
   the wallpaper, and exits. All its memory goes back to Windows when it exits.
3. **The settings window** (`DeskInfo.exe --settings`, from the tray's **Settings…** too) is a
   process of its own that loads `DeskInfo.dll` (from the copy of DeskInfo.exe it unpacks the
   window into, chapter 9). When it needs anything done (a preview,
   installing at logon, the font list) it runs another `DeskInfo.exe` with the right flags and
   reads the output, so each job has exactly one implementation, and the drawing libraries never
   load into the window's process.

Why not draw inside the watcher? The graphics, COM and WMI libraries add several megabytes to a
process once they're loaded, and they never unload. By drawing in a short-lived child process,
the watcher stays around 1.5 MB. [`docs/NOTES.md`](../NOTES.md) has the measurements.

## Files on disk

| File | Where | What |
|---|---|---|
| `config.json` | `%APPDATA%\DeskInfo\` (or next to the exe: "portable mode") | Your settings. Defined in [`config.rs`](../../engine/src/config.rs). |
| `state.json` | `%LOCALAPPDATA%\DeskInfo\` | Your original wallpaper on each monitor, so DeskInfo can draw on top of it and put it back. Defined in [`engine.rs`](../../engine/src/engine.rs) (`State`). |
| `rendered\*.png` | `%LOCALAPPDATA%\DeskInfo\` | The finished images, one per monitor. Old ones are deleted. |
| `originals\*` | `%LOCALAPPDATA%\DeskInfo\` | Private copies of your own wallpapers, in case the originals move. |
| `pictures\*` | `%LOCALAPPDATA%\DeskInfo\` | Pictures taken out of BgInfo files, waiting until their profile is saved (then they're copied next to it). |
| `deskinfo.log` | `%LOCALAPPDATA%\DeskInfo\` | What happened and when. The first place to look when something's wrong. |

`%APPDATA%` and `%LOCALAPPDATA%` are environment variables; [`win.rs`](../../engine/src/win.rs)
`Paths` turns them into real folders.

## The engine's files

```
engine/src/
├── main.rs        start here: parse → set up → run
├── cli.rs         command line → Command
├── commands.rs    Command → action (one match arm each)
├── engine.rs      the redraw: monitors, originals, draw, set wallpaper
├── config.rs      config.json format (the settings window has a C# copy)
├── template.rs    "{OS} {OSVersion}" → "Windows 11 Pro 24H2", and {picture:...} fields
├── bgi.rs         BgInfo's .bgi files → a DeskInfo config
├── picture.rs     pictures inside .bgi files → PNG files
├── layout.rs      rectangle maths: where the panel and picture go
├── export.rs      the CSV/JSON inventory file
├── install.rs     start at logon (registry Run key)
├── launch.rs      open the settings or info window, or fall back to Notepad
├── ui.rs          load DeskInfo.dll (the C# windows) and call into it
├── unpack.rs      the window's files packed in the exe: unpack them, run the window from there
├── runtime.rs     use the Windows App Runtime installed on the PC
├── win.rs         string conversion, registry, time, folders, log
├── sysinfo/       where every {Token}'s value comes from
├── render/        drawing an image:
│   ├── mod.rs         the steps of one image, and the rows of text
│   ├── images.rs      reading pictures, fitting the wallpaper, saving PNGs
│   ├── text.rs        fonts and lines of text
│   ├── pictures.rs    pictures inside lines of text
│   └── panel.rs       arranging the rows into the panel
└── watch/         the watcher: event loop, hidden window, tray icon
```

Files without Windows calls (`cli`, `config`, `template`, `layout`, `export`, `bgi`,
`picture`) have unit tests that run on any computer with `cargo test`. That's a deliberate design choice: keep the logic
that's easy to get wrong separate from the code that talks to Windows.

Next: [Rust for Java and Python programmers](02-rust-for-java-and-python.md).
