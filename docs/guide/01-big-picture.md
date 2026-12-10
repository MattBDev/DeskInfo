# 1. The big picture

## One program, many commands

`DeskInfo.exe` is a single program that does different jobs depending on its command-line flags,
like `git commit` and `git push` are one program. The full list is in
[`docs/commands.md`](../commands.md); the important ones are:

| Command | What happens |
|---|---|
| `DeskInfo.exe` | Draw the wallpaper once and exit (what BgInfo does). |
| `DeskInfo.exe --watch` | Stay running, and redraw whenever something changes. |
| `DeskInfo.exe --install --watch` | Start the watcher every time you sign in. |
| `DeskInfo.exe --preview <folder>` | Draw the images into a folder without touching the desktop. |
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

## Three processes

A *process* is a running program with its own memory. DeskInfo deliberately uses several:

1. **The watcher** (`--watch`) runs all day, so it must be tiny. It never draws anything. It
   only waits for Windows to say "something changed", and then starts...
2. **a redraw process** (`--redraw <reasons>`). This one loads the graphics libraries, draws, sets
   the wallpaper, and exits. All its memory goes back to Windows when it exits.
3. **The settings app** (`DeskInfoSettings.exe`) is a separate program. When it needs anything
   done (a preview, installing at logon, the font list) it runs `DeskInfo.exe` with the right
   flags and reads the output, so each job has exactly one implementation.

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
├── config.rs      config.json format (shared with the settings app)
├── template.rs    "{OS} {OSVersion}" → "Windows 11 Pro 24H2", and {picture:...} fields
├── bgi.rs         BgInfo's .bgi files → a DeskInfo config
├── picture.rs     pictures inside .bgi files → PNG files
├── layout.rs      rectangle maths: where the panel and picture go
├── export.rs      the CSV/JSON inventory file
├── install.rs     start at logon (registry Run key)
├── launch.rs      open the settings app, Notepad, or the info window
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
